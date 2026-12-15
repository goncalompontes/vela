//! Operator and assignment lowering.

use vela_ast::{AssignOp, BinOp, ExprId};
use vela_base::Span;

use super::body::Lowerer;
use crate::{Operand, Place, Rvalue, Terminator};

impl Lowerer<'_> {
    pub(super) fn lower_binary(
        &mut self,
        id: ExprId,
        op: BinOp,
        lhs: ExprId,
        rhs: ExprId,
        span: Span,
    ) -> Operand {
        if op == BinOp::Pipe {
            self.error(span, "the pipe operator is not yet supported in MIR");
            return self.unit_operand();
        }
        let lhs_ty = self.expr_ty(lhs);
        let left = self.lower_expr(lhs);
        if self.is_never(lhs_ty) {
            return self.unit_operand();
        }
        let rhs_ty = self.expr_ty(rhs);
        let right = self.lower_expr(rhs);
        if self.is_never(rhs_ty) {
            return self.unit_operand();
        }
        let ty = self.expr_ty(id);
        self.temp_rvalue(
            Rvalue::Binary {
                op,
                lhs: left,
                rhs: right,
            },
            ty,
            span,
        )
    }

    pub(super) fn lower_borrow(
        &mut self,
        id: ExprId,
        mutable: bool,
        operand: ExprId,
        span: Span,
    ) -> Operand {
        let Some(place) = self.place_from_expr(operand) else {
            self.error(span, "cannot borrow a non-place expression");
            return self.unit_operand();
        };
        let ty = self.expr_ty(id);
        let (loan, origin) = self.new_loan(mutable, place.clone(), span);
        self.temp_rvalue(
            Rvalue::Ref {
                mutable,
                place,
                loan,
                origin,
            },
            ty,
            span,
        )
    }

    pub(super) fn lower_assign(&mut self, target: ExprId, op: AssignOp, value: ExprId, span: Span) {
        let Some(place) = self.place_from_expr(target) else {
            self.error(span, "invalid assignment target");
            let _ = self.lower_expr(value);
            return;
        };
        if op == AssignOp::Assign {
            let rhs = self.lower_expr(value);
            self.emit_assign(place, Rvalue::Use(rhs), span);
            return;
        }
        let ty = self.place_type(&place);
        let rhs = self.lower_expr(value);
        let bin = match op {
            AssignOp::AddAssign => BinOp::Add,
            AssignOp::SubAssign => BinOp::Sub,
            AssignOp::MulAssign => BinOp::Mul,
            AssignOp::DivAssign => BinOp::Div,
            AssignOp::RemAssign => BinOp::Rem,
            AssignOp::Assign => unreachable!(),
        };
        let result = self.temp_rvalue(
            Rvalue::Binary {
                op: bin,
                lhs: Operand::Copy(place.clone()),
                rhs,
            },
            ty,
            span,
        );
        self.emit_assign(place, Rvalue::Use(result), span);
    }

    pub(super) fn lower_return(&mut self, value: Option<ExprId>, span: Span) {
        if let Some(value) = value {
            let place = Place::local(self.body.return_local());
            self.lower_to_place(value, place);
        } else {
            let place = Place::local(self.body.return_local());
            let unit = self.unit_operand();
            self.emit_assign(place, Rvalue::Use(unit), span);
        }
        self.emit_all_drops();
        self.set_terminator(Terminator::Return);
        let next = self.new_block();
        self.start_block(next);
    }
}
