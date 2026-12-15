//! Post-inference checks for unresolved type variables.

use std::collections::BTreeSet;

use vela_ast::ExprId;
use vela_base::{FileId, Span};

use super::TypeChecker;
use crate::types::{RowTail, TypeId, TypeKind};

impl TypeChecker<'_> {
    pub(crate) fn diagnose_unresolved_types(&mut self) {
        let entries: Vec<((usize, ExprId), TypeId)> = self
            .expr_types
            .iter()
            .map(|(key, ty)| (*key, *ty))
            .collect();
        let mut reported: BTreeSet<(FileId, u32, u32)> = BTreeSet::new();
        for ((unit, expr), ty) in entries {
            if !self.has_unresolved(ty, 0) {
                continue;
            }
            let span = self.program.units[unit].unit.expr(expr).span();
            if reported.insert(span_key(span)) {
                self.error_at(span, "type annotations needed: unresolved type variable");
            }
        }
    }

    fn has_unresolved(&self, ty: TypeId, depth: usize) -> bool {
        if depth > 64 {
            return false;
        }
        let ty = self.store.resolve_var(ty);
        match self.store.kind(ty).clone() {
            TypeKind::Var(_) => true,
            TypeKind::Fn { params, ret } => {
                params
                    .iter()
                    .any(|&param| self.has_unresolved(param, depth + 1))
                    || self.has_unresolved(ret, depth + 1)
            }
            TypeKind::Ref { inner, .. } => self.has_unresolved(inner, depth + 1),
            TypeKind::Tuple(elems) => elems
                .iter()
                .any(|&elem| self.has_unresolved(elem, depth + 1)),
            TypeKind::Array(elem) => self.has_unresolved(elem, depth + 1),
            TypeKind::Record(row) | TypeKind::Variant(row) => {
                let Ok(row) = self.store.normalize_row(&row) else {
                    return false;
                };
                if let RowTail::Var(var) = row.tail
                    && self.store.row_var(var).bound.is_none()
                {
                    return true;
                }
                row.fields
                    .values()
                    .any(|&field| self.has_unresolved(field, depth + 1))
            }
            TypeKind::Named { args, .. } | TypeKind::Enum { args, .. } => {
                args.iter().any(|&arg| self.has_unresolved(arg, depth + 1))
            }
            _ => false,
        }
    }
}

fn span_key(span: Span) -> (FileId, u32, u32) {
    (span.file, span.start, span.end)
}
