//! Literal type synthesis.

use vela_ast::Literal;

use super::TypeChecker;
use crate::types::{RefMode, TypeId, TypeKind};

impl TypeChecker<'_> {
    pub(crate) fn literal_type(&mut self, value: Literal) -> TypeId {
        match value {
            Literal::Int(_) => self.store.fresh_int_var(),
            Literal::Float(_) => self.store.fresh_float_var(),
            Literal::String(_) => self.store.alloc(TypeKind::Ref {
                kind: RefMode::Shared,
                inner: self.store.str_ty,
            }),
            Literal::Char(_) => self.store.char_ty,
            Literal::Bool(_) => self.store.bool_ty,
        }
    }
}
