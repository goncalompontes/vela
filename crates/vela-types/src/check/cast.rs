//! Numeric and scalar `as` casts.

use vela_ast::{ExprId, TypeExprId};
use vela_base::Span;

use super::TypeChecker;
use crate::types::{TypeId, TypeKind, VarKind};

impl TypeChecker<'_> {
    pub(crate) fn check_cast(&mut self, operand: ExprId, ty: TypeExprId, span: Span) -> TypeId {
        let source = self.check_expr(operand, None);
        let target = self.resolve_body_type(ty);
        let source = self.store.resolve_var(source);
        let target = self.store.resolve_var(target);
        if matches!(self.store.kind(source), TypeKind::Error)
            || matches!(self.store.kind(target), TypeKind::Error)
        {
            return self.store.error;
        }
        if matches!(self.store.kind(source), TypeKind::Never) || self.can_cast(source, target) {
            return target;
        }
        let source_text = self.store.display(source);
        let target_text = self.store.display(target);
        self.error_at(span, format!("cannot cast {source_text} as {target_text}"));
        self.store.error
    }

    fn can_cast(&self, source: TypeId, target: TypeId) -> bool {
        if self.is_numeric(source) && self.is_numeric(target) {
            return true;
        }
        let source_kind = self.store.kind(self.store.resolve_var(source)).clone();
        let target_kind = self.store.kind(self.store.resolve_var(target)).clone();
        matches!(
            (source_kind, target_kind),
            (TypeKind::Char, TypeKind::Int(_))
                | (TypeKind::Int(_), TypeKind::Char)
                | (TypeKind::Bool, TypeKind::Int(_))
        )
    }

    fn is_numeric(&self, ty: TypeId) -> bool {
        let ty = self.store.resolve_var(ty);
        match self.store.kind(ty).clone() {
            TypeKind::Int(_) | TypeKind::Float(_) => true,
            TypeKind::Var(index) => matches!(
                self.store.type_var_kind(index),
                VarKind::Int | VarKind::Float
            ),
            _ => false,
        }
    }
}
