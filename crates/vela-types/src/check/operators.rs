//! Unary and binary operator checking.

use vela_ast::{BinOp, ExprId, UnOp};
use vela_base::Span;

use super::TypeChecker;
use crate::types::{TypeId, TypeKind, VarKind};

impl TypeChecker<'_> {
    pub(crate) fn check_unary(&mut self, op: UnOp, operand: ExprId, span: Span) -> TypeId {
        let operand_ty = self.check_expr(operand, None);
        if self.is_never(operand_ty) {
            return self.store.never;
        }
        match op {
            UnOp::Neg => self.ensure_numeric(operand_ty, span),
            UnOp::Not => {
                if self.store.coerce(operand_ty, self.store.bool_ty).is_err() {
                    self.error_at(span, "`!` requires a bool operand");
                    self.store.error
                } else {
                    self.store.bool_ty
                }
            }
            UnOp::Deref => {
                let ty = self.store.resolve_var(operand_ty);
                match self.store.kind(ty).clone() {
                    TypeKind::Ref { inner, .. } => inner,
                    TypeKind::Error => self.store.error,
                    _ => {
                        self.error_at(span, "cannot dereference non-reference type");
                        self.store.error
                    }
                }
            }
        }
    }

    pub(crate) fn check_binary(
        &mut self,
        op: BinOp,
        lhs: ExprId,
        rhs: ExprId,
        span: Span,
    ) -> TypeId {
        match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => {
                self.check_numeric_binary(lhs, rhs, span)
            }
            BinOp::And | BinOp::Or => self.check_logical_binary(lhs, rhs),
            BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                self.check_ordering_binary(lhs, rhs, span)
            }
            BinOp::Eq | BinOp::Ne => self.check_equality_binary(lhs, rhs, span),
            BinOp::Pipe => self.check_pipe_binary(lhs, rhs, span),
        }
    }

    fn check_numeric_binary(&mut self, lhs: ExprId, rhs: ExprId, span: Span) -> TypeId {
        let left = self.check_expr(lhs, None);
        let right = self.check_expr(rhs, None);
        let left_never = self.is_never(left);
        let right_never = self.is_never(right);
        if left_never && right_never {
            return self.store.never;
        }
        let left = if left_never {
            self.store.never
        } else {
            self.ensure_numeric(left, span)
        };
        let right = if right_never {
            self.store.never
        } else {
            self.ensure_numeric(right, span)
        };
        if left_never || right_never {
            return self.store.never;
        }
        match self.store.unify(left, right) {
            Ok(ty) => self.store.resolve_var(ty),
            Err(error) => {
                self.error_at(span, error);
                self.store.error
            }
        }
    }

    fn check_logical_binary(&mut self, lhs: ExprId, rhs: ExprId) -> TypeId {
        let left = self.check_expr(lhs, Some(self.store.bool_ty));
        let right = self.check_expr(rhs, Some(self.store.bool_ty));
        if self.is_never(left) || self.is_never(right) {
            return self.store.never;
        }
        self.store.bool_ty
    }

    fn check_ordering_binary(&mut self, lhs: ExprId, rhs: ExprId, span: Span) -> TypeId {
        let left = self.check_expr(lhs, None);
        let right = self.check_expr(rhs, None);
        if self.is_never(left) || self.is_never(right) {
            return self.store.never;
        }
        let left_ty = self.store.resolve_var(left);
        let right_ty = self.store.resolve_var(right);
        let ordered = matches!(self.store.kind(left_ty), TypeKind::Char)
            && matches!(self.store.kind(right_ty), TypeKind::Char);
        if !ordered {
            let left = self.ensure_numeric(left, span);
            let right = self.ensure_numeric(right, span);
            if let Err(error) = self.store.unify(left, right) {
                self.error_at(span, error);
            }
        }
        self.store.bool_ty
    }

    fn check_equality_binary(&mut self, lhs: ExprId, rhs: ExprId, span: Span) -> TypeId {
        let left = self.check_expr(lhs, None);
        let right = self.check_expr(rhs, None);
        if self.is_never(left) || self.is_never(right) {
            return self.store.never;
        }
        if self.store.unify(left, right).is_err() {
            self.error_at(span, "comparison operands have incompatible types");
        }
        self.store.bool_ty
    }

    fn check_pipe_binary(&mut self, lhs: ExprId, rhs: ExprId, span: Span) -> TypeId {
        let left = self.check_expr(lhs, None);
        let right = self.check_expr(rhs, None);
        let right = self.store.resolve_var(right);
        match self.store.kind(right).clone() {
            TypeKind::Fn { params, ret } if params.len() == 1 => {
                if let Err(error) = self.store.coerce(left, params[0]) {
                    self.error_at(span, error);
                }
                ret
            }
            _ => {
                self.error_at(
                    span,
                    "`|>` requires a single-argument function on the right",
                );
                self.store.error
            }
        }
    }

    pub(crate) fn ensure_numeric(&mut self, ty: TypeId, span: Span) -> TypeId {
        let ty = self.store.resolve_var(ty);
        match self.store.kind(ty).clone() {
            TypeKind::Int(_) | TypeKind::Float(_) => ty,
            TypeKind::Var(index) => match self.store.type_var_kind(index) {
                VarKind::Int | VarKind::Float => ty,
                VarKind::Any => {
                    let fresh = self.store.fresh_int_var();
                    self.store.unify(ty, fresh).unwrap_or(self.store.error)
                }
            },
            TypeKind::Error => self.store.error,
            _ => {
                self.error_at(span, "expected numeric type");
                self.store.error
            }
        }
    }
}
