//! Branching, pattern matching, and loop lowering.

use vela_ast::{BinOp, ExprId, ExprKind, MatchArm, PatId, PatKind, UnOp};
use vela_base::{Idx, Span};
use vela_types::types::{RefMode, TypeId, TypeKind};

use super::body::Lowerer;
use crate::{BlockId, Constant, Operand, Place, Rvalue, Terminator};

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
                let variant = self
                    .checked
                    .patterns
                    .get(&(self.unit, pat))
                    .and_then(|info| info.variant);
                let (index, tag) = match variant {
                    Some(vela_types::PatternVariant::Nominal { def, index }) => {
                        (index, self.variant_tag(def, index))
                    }
                    Some(vela_types::PatternVariant::Structural { label }) => {
                        let ty = self.place_type(place);
                        let resolved = self.checked.types.resolve_var(ty);
                        let index = match self.checked.types.kind(resolved).clone() {
                            TypeKind::Variant(row) => self
                                .checked
                                .types
                                .normalize_row(&row)
                                .ok()
                                .and_then(|row| {
                                    row.fields.keys().position(|candidate| *candidate == label)
                                })
                                .unwrap_or(0),
                            _ => 0,
                        };
                        (index, label)
                    }
                    None => (0, vela_base::Symbol::from_usize(0)),
                };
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

    pub(super) fn emit_drops_above(&mut self, depth: usize) {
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
