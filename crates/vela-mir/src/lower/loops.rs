//! While, loop, for, break, and continue lowering.

use vela_ast::{BinOp, ExprId, Literal, PatId};
use vela_base::Span;

use super::body::{LoopCtx, Lowerer};
use crate::{Constant, Operand, Place, Projection, Rvalue, Terminator};

impl Lowerer<'_> {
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
            result: None,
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

    pub fn lower_loop(&mut self, id: ExprId, body: ExprId, span: Span) -> Operand {
        let result_ty = self.expr_ty(id);
        let result = if self.is_unit(result_ty) || self.is_never(result_ty) {
            None
        } else {
            Some(self.new_temp(result_ty, span))
        };
        let body_bb = self.new_block();
        let exit = self.new_block();
        self.goto(body_bb);
        self.start_block(body_bb);
        self.loops.push(LoopCtx {
            break_bb: exit,
            continue_bb: body_bb,
            scope_depth: self.scopes.len(),
            result,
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
        match result {
            Some(result) => self.operand_for_local(result, result_ty),
            None => self.unit_operand(),
        }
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
            result: None,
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

    pub fn lower_break(&mut self, value: Option<ExprId>, span: Span) {
        let Some(ctx) = self.loops.last() else {
            self.error(span, "`break` outside a loop");
            return;
        };
        let break_bb = ctx.break_bb;
        let depth = ctx.scope_depth;
        let result = ctx.result;
        if let Some(value) = value {
            let value_ty = self.expr_ty(value);
            if self.is_never(value_ty) {
                let _ = self.lower_expr(value);
                return;
            }
            if let Some(result) = result {
                self.lower_to_place(value, Place::local(result));
            } else {
                let _ = self.lower_expr(value);
            }
        }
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
}
