//! Least-upper-bound joins used at control-flow merges.

use super::{TypeId, TypeKind, TypeStore};

impl TypeStore {
    pub fn join(&mut self, left: TypeId, right: TypeId) -> Result<TypeId, String> {
        let left = self.resolve_var(left);
        let right = self.resolve_var(right);
        if left == right {
            return Ok(left);
        }
        if matches!(self.kind(left), TypeKind::Error) {
            return Ok(right);
        }
        if matches!(self.kind(right), TypeKind::Error) {
            return Ok(left);
        }
        if matches!(self.kind(left), TypeKind::Never) {
            return Ok(right);
        }
        if matches!(self.kind(right), TypeKind::Never) {
            return Ok(left);
        }
        let left_kind = self.kind(left).clone();
        let right_kind = self.kind(right).clone();
        if let (
            TypeKind::Enum {
                def: d1,
                args: a1,
                tags: t1,
            },
            TypeKind::Enum {
                def: d2,
                args: a2,
                tags: t2,
            },
        ) = (left_kind.clone(), right_kind.clone())
            && d1 == d2
            && a1.len() == a2.len()
        {
            for (x, y) in a1.iter().copied().zip(a2.iter().copied()) {
                self.unify(x, y)?;
            }
            let tags = t1.union(&t2).copied().collect();
            return Ok(self.alloc(TypeKind::Enum {
                def: d1,
                args: a1,
                tags,
            }));
        }
        if let (
            TypeKind::Ref {
                kind: k1,
                inner: i1,
            },
            TypeKind::Ref {
                kind: k2,
                inner: i2,
            },
        ) = (left_kind, right_kind)
            && k1 == k2
        {
            let inner = self.join(i1, i2)?;
            return Ok(self.alloc(TypeKind::Ref { kind: k1, inner }));
        }
        self.unify(left, right)
    }
}
