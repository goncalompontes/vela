//! Occurs checks for type variables.

use std::collections::BTreeSet;

use super::{Row, RowTail, TypeId, TypeKind, TypeStore};

impl TypeStore {
    pub(crate) fn occurs(&self, index: u32, ty: TypeId) -> bool {
        let mut visited = BTreeSet::new();
        self.occurs_type(index, ty, &mut visited)
    }

    fn occurs_type(&self, index: u32, ty: TypeId, visited: &mut BTreeSet<u32>) -> bool {
        match self.kind(self.resolve_var(ty)) {
            TypeKind::Var(other) => *other == index,
            TypeKind::Fn { params, ret } => {
                params
                    .iter()
                    .any(|&param| self.occurs_type(index, param, visited))
                    || self.occurs_type(index, *ret, visited)
            }
            TypeKind::Ref { inner, .. } | TypeKind::Array(inner) => {
                self.occurs_type(index, *inner, visited)
            }
            TypeKind::Tuple(elems) | TypeKind::Named { args: elems, .. } => elems
                .iter()
                .any(|&elem| self.occurs_type(index, elem, visited)),
            TypeKind::Enum { args, .. } => args
                .iter()
                .any(|&arg| self.occurs_type(index, arg, visited)),
            TypeKind::Record(row) | TypeKind::Variant(row) => self.occurs_row(index, row, visited),
            _ => false,
        }
    }

    fn occurs_row(&self, index: u32, row: &Row, visited: &mut BTreeSet<u32>) -> bool {
        if row
            .fields
            .values()
            .any(|&ty| self.occurs_type(index, ty, visited))
        {
            return true;
        }
        match row.tail {
            RowTail::Var(var) => {
                if !visited.insert(var.0) {
                    return false;
                }
                match &self.row_vars[var.0 as usize].bound {
                    Some(bound) => self.occurs_row(index, bound, visited),
                    None => false,
                }
            }
            RowTail::Closed | RowTail::Rigid(_) => false,
        }
    }
}
