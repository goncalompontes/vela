//! Branching, pattern matching, and loop lowering.

use vela_ast::{BinOp, ExprId, ExprKind, Literal, MatchArm, PatId, PatKind, UnOp};
use vela_base::Span;
use vela_types::types::{RefMode, TypeId, TypeKind};

use super::body::{LoopCtx, Lowerer};
use crate::{BlockId, Constant, Operand, Place, Projection, Rvalue, Terminator};

impl Lowerer<'_> {
    pub fn lower_if_expr(
        &mut self,
        id: ExprId,
        cond: ExprId,
        then_branch: ExprId,
        else_branch: Option<ExprId>,
        span: Span,
    ) -> Operand {
        let result_ty = self.expr_ty(id);
        let result = self.result_slot(result_ty, span);
        let condition = self.lower_expr(cond);
        let then_bb = self.new_block();
        let else_bb = self.new_block();
        let join = self.new_block();
        self.set_terminator(Terminator::Switch {
            cond: condition,
            then_bb,
            else_bb,
        });
        self.lower_branch(then_bb, then_branch, result, join, span);
        if let Some(else_branch) = else_branch {
            self.lower_branch(else_bb, else_branch, result, join, span);
        } else {
            self.start_block(else_bb);
            self.goto(join);
        }
        self.start_block(join);
        self.result_operand(result, result_ty)
    }

    fn lower_branch(
        &mut self,
        block: BlockId,
        expr: ExprId,
        result: Option<crate::LocalId>,
        join: BlockId,
        span: Span,
    ) {
        self.start_block(block);
        let _ = span;
        if let Some(result) = result {
            self.lower_to_place(expr, Place::local(result));
        } else {
            let _ = self.lower_expr(expr);
        }
        let ty = self.expr_ty(expr);
        if !self.is_never(ty) {
            self.goto(join);
        }
    }

    pub fn lower_match_expr(
        &mut self,
        id: ExprId,
        scrutinee: ExprId,
        arms: &[MatchArm<ExprId>],
        span: Span,
    ) -> Operand {
        let (place, view) = self.match_scrutinee_place(scrutinee, span);
        let result_ty = self.expr_ty(id);
        let result = self.result_slot(result_ty, span);
        let join = self.new_block();
        for arm in arms {
            let arm_bb = self.new_block();
            let next_bb = self.new_block();
            self.lower_pattern_test(arm.pat, &place, arm_bb, next_bb, arm.span);
            self.start_block(arm_bb);
            self.push_scope();
            self.bind_pattern(arm.pat, place.clone(), view);
            if let Some(result) = result {
                self.lower_to_place(arm.body, Place::local(result));
            } else {
                let _ = self.lower_expr(arm.body);
            }
            self.pop_scope();
            let ty = self.expr_ty(arm.body);
            if !self.is_never(ty) {
                self.goto(join);
            }
            self.start_block(next_bb);
        }
        self.set_terminator(Terminator::Unreachable);
        self.start_block(join);
        self.result_operand(result, result_ty)
    }

    fn match_scrutinee_place(&mut self, scrutinee: ExprId, span: Span) -> (Place, Option<RefMode>) {
        let ty = self.expr_ty(scrutinee);
        let resolved = self.checked.types.resolve_var(ty);
        let view = match self.checked.types.kind(resolved).clone() {
            TypeKind::Ref { kind, .. } => Some(kind),
            _ => self.deref_view(scrutinee),
        };
        let place = if let Some(place) = self.place_from_expr(scrutinee) {
            place
        } else {
            let temp = self.new_temp(ty, span);
            self.lower_to_place(scrutinee, Place::local(temp));
            Place::local(temp)
        };
        let place = self.auto_deref_place(place);
        (place, view)
    }

    fn deref_view(&mut self, scrutinee: ExprId) -> Option<RefMode> {
        let kind = self.checked.program.units[self.unit]
            .unit
            .expr(scrutinee)
            .kind
            .clone();
        let ExprKind::Unary {
            op: UnOp::Deref,
            operand,
            ..
        } = kind
        else {
            return None;
        };
        let ty = self.expr_ty(operand);
        let resolved = self.checked.types.resolve_var(ty);
        match self.checked.types.kind(resolved).clone() {
            TypeKind::Ref { kind, .. } => Some(kind),
            _ => None,
        }
    }

    fn lower_pattern_test(
        &mut self,
        pat: PatId,
        place: &Place,
        then_bb: BlockId,
        else_bb: BlockId,
        span: Span,
    ) {
        let kind = self.checked.program.units[self.unit]
            .unit
            .pat(pat)
            .kind
            .clone();
        match kind {
            PatKind::Variant { .. } => {
                let index = self
                    .checked
                    .patterns
                    .get(&(self.unit, pat))
                    .and_then(|info| info.variant)
                    .map_or(0, |(_, index)| index);
                let enum_def = self.pattern_enum(pat);
                let tag = self.variant_tag(enum_def, index);
                self.set_terminator(Terminator::SwitchVariant {
                    place: place.clone(),
                    variant_index: index,
                    tag,
                    then_bb,
                    else_bb,
                });
            }
            PatKind::Literal { value, span: lspan } => {
                let ty = self.place_type(place);
                let lhs = Operand::Copy(place.clone());
                let rhs = Operand::Constant(Constant::Literal { value, ty });
                let cond = self.temp_rvalue(
                    Rvalue::Binary {
                        op: BinOp::Eq,
                        lhs,
                        rhs,
                    },
                    self.checked.types.bool_ty,
                    lspan,
                );
                self.set_terminator(Terminator::Switch {
                    cond,
                    then_bb,
                    else_bb,
                });
            }
            PatKind::Error { .. } => {
                self.set_terminator(Terminator::Unreachable);
            }
            _ => {
                let _ = span;
                self.set_terminator(Terminator::Goto(then_bb));
            }
        }
    }

    fn pattern_enum(&self, pat: PatId) -> vela_types::DefId {
        self.checked
            .patterns
            .get(&(self.unit, pat))
            .and_then(|info| info.variant)
            .map_or(vela_types::DefId(0), |(def, _)| def)
    }

    pub fn lower_while(&mut self, cond: ExprId, body: ExprId, span: Span) {
        let header = self.new_block();
        let body_bb = self.new_block();
        let exit = self.new_block();
        self.goto(header);
        self.start_block(header);
        let condition = self.lower_expr(cond);
        self.set_terminator(Terminator::Switch {
            cond: condition,
            then_bb: body_bb,
            else_bb: exit,
        });
        self.loops.push(LoopCtx {
            break_bb: exit,
            continue_bb: header,
            scope_depth: self.scopes.len(),
        });
        self.start_block(body_bb);
        self.push_scope();
        let _ = self.lower_expr(body);
        self.pop_scope();
        let ty = self.expr_ty(body);
        if !self.is_never(ty) {
            self.goto(header);
        }
        self.loops.pop();
        self.start_block(exit);
        let _ = span;
    }

    pub fn lower_loop(&mut self, body: ExprId, span: Span) {
        let body_bb = self.new_block();
        let exit = self.new_block();
        self.goto(body_bb);
        self.start_block(body_bb);
        self.loops.push(LoopCtx {
            break_bb: exit,
            continue_bb: body_bb,
            scope_depth: self.scopes.len(),
        });
        self.push_scope();
        let _ = self.lower_expr(body);
        self.pop_scope();
        let ty = self.expr_ty(body);
        if !self.is_never(ty) {
            self.goto(body_bb);
        }
        self.loops.pop();
        self.start_block(exit);
        let _ = span;
    }

    pub fn lower_for(&mut self, pat: PatId, iter: ExprId, body: ExprId, span: Span) {
        let iter_ty = self.expr_ty(iter);
        let iter_local = self.new_temp(iter_ty, span);
        self.lower_to_place(iter, Place::local(iter_local));
        let i32_ty = self.checked.types.int_ty(vela_types::types::IntTy::I32);
        let index_local = self.new_local(None, i32_ty, span, true);
        self.emit(crate::StatementKind::StorageLive(index_local), span);
        self.emit_assign(
            Place::local(index_local),
            Rvalue::Use(Operand::Constant(Constant::Literal {
                value: Literal::Int(0),
                ty: i32_ty,
            })),
            span,
        );
        let header = self.new_block();
        let body_bb = self.new_block();
        let exit = self.new_block();
        self.goto(header);
        self.start_block(header);
        let len = self.temp_rvalue(Rvalue::Len(Place::local(iter_local)), i32_ty, span);
        let cond = self.temp_rvalue(
            Rvalue::Binary {
                op: BinOp::Lt,
                lhs: Operand::Copy(Place::local(index_local)),
                rhs: len,
            },
            self.checked.types.bool_ty,
            span,
        );
        self.set_terminator(Terminator::Switch {
            cond,
            then_bb: body_bb,
            else_bb: exit,
        });
        self.loops.push(LoopCtx {
            break_bb: exit,
            continue_bb: header,
            scope_depth: self.scopes.len(),
        });
        self.start_block(body_bb);
        self.push_scope();
        let elem_ty = self.index_type(iter_ty).unwrap_or(self.checked.types.error);
        let elem_place = Place::local(iter_local).with_projection(Projection::Index {
            index: index_local,
            ty: elem_ty,
        });
        self.bind_pattern(pat, elem_place, None);
        let _ = self.lower_expr(body);
        self.pop_scope();
        let next = self.temp_rvalue(
            Rvalue::Binary {
                op: BinOp::Add,
                lhs: Operand::Copy(Place::local(index_local)),
                rhs: Operand::Constant(Constant::Literal {
                    value: Literal::Int(1),
                    ty: i32_ty,
                }),
            },
            i32_ty,
            span,
        );
        self.emit_assign(Place::local(index_local), Rvalue::Use(next), span);
        self.goto(header);
        self.loops.pop();
        self.start_block(exit);
    }

    pub fn lower_break(&mut self, span: Span) {
        let Some(ctx) = self.loops.last() else {
            self.error(span, "`break` outside a loop");
            return;
        };
        let break_bb = ctx.break_bb;
        let depth = ctx.scope_depth;
        self.emit_drops_above(depth);
        self.goto(break_bb);
        let next = self.new_block();
        self.start_block(next);
    }

    pub fn lower_continue(&mut self, span: Span) {
        let Some(ctx) = self.loops.last() else {
            self.error(span, "`continue` outside a loop");
            return;
        };
        let continue_bb = ctx.continue_bb;
        let depth = ctx.scope_depth;
        self.emit_drops_above(depth);
        self.goto(continue_bb);
        let next = self.new_block();
        self.start_block(next);
    }

    fn emit_drops_above(&mut self, depth: usize) {
        for index in (depth..self.scopes.len()).rev() {
            self.emit_scope_drops(index);
        }
    }

    fn result_slot(&mut self, ty: TypeId, span: Span) -> Option<crate::LocalId> {
        if self.is_unit(ty) || self.is_never(ty) {
            None
        } else {
            Some(self.new_temp(ty, span))
        }
    }

    fn result_operand(&self, slot: Option<crate::LocalId>, ty: TypeId) -> Operand {
        slot.map_or(
            Operand::Constant(Constant::Unit {
                ty: self.checked.types.unit,
            }),
            |slot| self.operand_for_local(slot, ty),
        )
    }

    pub(super) fn is_never(&self, ty: TypeId) -> bool {
        matches!(
            self.checked.types.kind(self.checked.types.resolve_var(ty)),
            TypeKind::Never
        )
    }
}
