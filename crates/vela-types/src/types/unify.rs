//! Type versus type unification, coercion with variant subtyping, and joins.

use super::{RefMode, RowTail, TypeId, TypeKind, TypeStore, VarKind};

impl TypeStore {
    pub fn unify(&mut self, left: TypeId, right: TypeId) -> Result<TypeId, String> {
        let left = self.resolve_var(left);
        let right = self.resolve_var(right);
        if left == right {
            return Ok(left);
        }
        if matches!(self.kind(left), TypeKind::Error) || matches!(self.kind(right), TypeKind::Error)
        {
            return Ok(self.error);
        }
        if matches!(self.kind(left), TypeKind::Never) {
            return Ok(right);
        }
        if matches!(self.kind(right), TypeKind::Never) {
            return Ok(left);
        }
        if let TypeKind::Var(index) = self.kind(left).clone() {
            return self.bind_type_var(index, right);
        }
        if let TypeKind::Var(index) = self.kind(right).clone() {
            return self.bind_type_var(index, left);
        }
        let left_kind = self.kind(left).clone();
        let right_kind = self.kind(right).clone();
        self.unify_kinds(left, right, left_kind, right_kind)
    }

    fn unify_kinds(
        &mut self,
        left: TypeId,
        right: TypeId,
        left_kind: TypeKind,
        right_kind: TypeKind,
    ) -> Result<TypeId, String> {
        match (left_kind, right_kind) {
            (TypeKind::Param(a), TypeKind::Param(b)) if a == b => Ok(left),
            (TypeKind::Unit, TypeKind::Unit)
            | (TypeKind::Bool, TypeKind::Bool)
            | (TypeKind::Char, TypeKind::Char)
            | (TypeKind::String, TypeKind::String)
            | (TypeKind::Str, TypeKind::Str) => Ok(left),
            (TypeKind::Int(a), TypeKind::Int(b)) if a == b => Ok(left),
            (TypeKind::Float(a), TypeKind::Float(b)) if a == b => Ok(left),
            (
                TypeKind::Fn {
                    params: p1,
                    ret: r1,
                },
                TypeKind::Fn {
                    params: p2,
                    ret: r2,
                },
            ) => self.unify_fn(left, &p1, r1, &p2, r2),
            (
                TypeKind::Ref {
                    kind: k1,
                    inner: i1,
                },
                TypeKind::Ref {
                    kind: k2,
                    inner: i2,
                },
            ) if k1 == k2 => {
                self.unify(i1, i2)?;
                Ok(left)
            }
            (TypeKind::Tuple(a), TypeKind::Tuple(b)) => self.unify_all(left, a, b),
            (TypeKind::Array(a), TypeKind::Array(b)) => {
                self.unify(a, b)?;
                Ok(left)
            }
            (TypeKind::Record(a), TypeKind::Record(b))
            | (TypeKind::Variant(a), TypeKind::Variant(b)) => {
                self.unify_rows(&a, &b)?;
                Ok(left)
            }
            (TypeKind::Named { def: d1, args: a1 }, TypeKind::Named { def: d2, args: a2 })
                if d1 == d2 =>
            {
                self.unify_all(left, a1, a2)
            }
            (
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
            ) if d1 == d2 => {
                if t1 != t2 {
                    return Err(format!(
                        "enum refinement mismatch: {} vs {}",
                        self.display(left),
                        self.display(right)
                    ));
                }
                self.unify_all(left, a1, a2)
            }
            _ => Err(format!(
                "type mismatch: expected {}, found {}",
                self.display(left),
                self.display(right)
            )),
        }
    }

    fn unify_fn(
        &mut self,
        left: TypeId,
        left_params: &[TypeId],
        left_ret: TypeId,
        right_params: &[TypeId],
        right_ret: TypeId,
    ) -> Result<TypeId, String> {
        if left_params.len() != right_params.len() {
            return Err("function arity mismatch".to_owned());
        }
        for (&a, &b) in left_params.iter().zip(right_params) {
            self.unify(a, b)?;
        }
        self.unify(left_ret, right_ret)?;
        Ok(left)
    }

    fn unify_all(
        &mut self,
        left: TypeId,
        left_args: Vec<TypeId>,
        right_args: Vec<TypeId>,
    ) -> Result<TypeId, String> {
        if left_args.len() != right_args.len() {
            return Err("type argument length mismatch".to_owned());
        }
        for (a, b) in left_args.into_iter().zip(right_args) {
            self.unify(a, b)?;
        }
        Ok(left)
    }

    /// Checks that `actual` can be used where `expected` is required.
    pub fn coerce(&mut self, actual: TypeId, expected: TypeId) -> Result<TypeId, String> {
        let actual = self.resolve_var(actual);
        let expected = self.resolve_var(expected);
        if actual == expected {
            return Ok(expected);
        }
        if matches!(self.kind(actual), TypeKind::Error)
            || matches!(self.kind(expected), TypeKind::Error)
        {
            return Ok(expected);
        }
        if matches!(self.kind(actual), TypeKind::Never) {
            return Ok(expected);
        }
        if matches!(self.kind(expected), TypeKind::Never) {
            return Err(format!(
                "type mismatch: expected {}, found {}",
                self.display(expected),
                self.display(actual)
            ));
        }
        let actual_var = match self.kind(actual).clone() {
            TypeKind::Var(index) => Some(index),
            _ => None,
        };
        let expected_var = match self.kind(expected).clone() {
            TypeKind::Var(index) => Some(index),
            _ => None,
        };
        if let (Some(actual_index), Some(_)) = (actual_var, expected_var) {
            self.bind_type_var(actual_index, expected)?;
            return Ok(expected);
        }
        if let Some(index) = expected_var {
            self.bind_type_var(index, actual)?;
            return Ok(actual);
        }
        if let Some(index) = actual_var {
            self.bind_type_var(index, expected)?;
            return Ok(expected);
        }
        let actual_kind = self.kind(actual).clone();
        let expected_kind = self.kind(expected).clone();
        match (&actual_kind, &expected_kind) {
            (TypeKind::Enum { .. }, TypeKind::Enum { .. }) => self.coerce_enum(actual, expected),
            (TypeKind::Variant(_), TypeKind::Variant(_)) => self.coerce_variant(actual, expected),
            (TypeKind::Ref { .. }, TypeKind::Ref { .. }) => self.coerce_ref(actual, expected),
            _ => {
                self.unify(actual, expected)?;
                Ok(expected)
            }
        }
    }

    fn coerce_enum(&mut self, actual: TypeId, expected: TypeId) -> Result<TypeId, String> {
        let (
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
        ) = (self.kind(actual).clone(), self.kind(expected).clone())
        else {
            return Err("enum coercion mismatch".to_owned());
        };
        if d1 != d2 || a1.len() != a2.len() {
            return Err(format!(
                "variant mismatch: cannot use refined {} as {}",
                self.display(actual),
                self.display(expected)
            ));
        }
        for (x, y) in a1.into_iter().zip(a2) {
            self.unify(x, y)?;
        }
        if t1.is_subset(&t2) {
            Ok(expected)
        } else {
            Err(format!(
                "variant mismatch: cannot use refined {} as {}",
                self.display(actual),
                self.display(expected)
            ))
        }
    }

    fn coerce_variant(&mut self, actual: TypeId, expected: TypeId) -> Result<TypeId, String> {
        let (TypeKind::Variant(a), TypeKind::Variant(b)) =
            (self.kind(actual).clone(), self.kind(expected).clone())
        else {
            return Err("variant coercion mismatch".to_owned());
        };
        let a_row = self.normalize_row(&a)?;
        let b_row = self.normalize_row(&b)?;
        if a_row.tail == RowTail::Closed && b_row.tail == RowTail::Closed {
            for (label, &payload) in &a_row.fields {
                let Some(&expected_payload) = b_row.fields.get(label) else {
                    return Err("variant mismatch: missing label".to_owned());
                };
                self.coerce(payload, expected_payload)?;
            }
            return Ok(expected);
        }
        self.unify_rows(&a_row, &b_row)?;
        Ok(expected)
    }

    fn coerce_ref(&mut self, actual: TypeId, expected: TypeId) -> Result<TypeId, String> {
        let (
            TypeKind::Ref {
                kind: ak,
                inner: ai,
            },
            TypeKind::Ref {
                kind: ek,
                inner: ei,
            },
        ) = (self.kind(actual).clone(), self.kind(expected).clone())
        else {
            return Err("reference coercion mismatch".to_owned());
        };
        match (ak, ek) {
            (RefMode::Shared, RefMode::Shared)
            | (RefMode::Mutable, RefMode::Shared)
            | (RefMode::Own, RefMode::Shared) => {
                self.coerce(ai, ei)?;
                Ok(expected)
            }
            (RefMode::Mutable, RefMode::Mutable)
            | (RefMode::Own, RefMode::Own)
            | (RefMode::Out, RefMode::Out) => {
                if self.widen_enum_inner(ai, ei)? {
                    return Ok(expected);
                }
                self.unify(ai, ei)?;
                Ok(expected)
            }
            _ => Err(format!(
                "reference mode mismatch: {} vs {}",
                self.display(actual),
                self.display(expected)
            )),
        }
    }

    fn widen_enum_inner(&mut self, actual: TypeId, expected: TypeId) -> Result<bool, String> {
        let actual = self.resolve_var(actual);
        let expected = self.resolve_var(expected);
        let (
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
        ) = (self.kind(actual).clone(), self.kind(expected).clone())
        else {
            return Ok(false);
        };
        if d1 != d2 || a1.len() != a2.len() || !t1.is_subset(&t2) {
            return Ok(false);
        }
        for (x, y) in a1.into_iter().zip(a2) {
            self.unify(x, y)?;
        }
        Ok(true)
    }

    pub fn bind_type_var(&mut self, index: u32, ty: TypeId) -> Result<TypeId, String> {
        let ty = self.resolve_var(ty);
        if let TypeKind::Var(other) = self.kind(ty).clone() {
            if other == index {
                return Ok(ty);
            }
            let merged = merge_kinds(self.type_var_kind(index), self.type_var_kind(other))?;
            self.type_vars[other as usize].kind = merged;
            self.type_vars[index as usize].bound = Some(ty);
            return Ok(ty);
        }
        if self.occurs(index, ty) {
            return Err("infinite type".to_owned());
        }
        self.check_var_kind(index, ty)?;
        self.type_vars[index as usize].bound = Some(ty);
        Ok(ty)
    }

    fn check_var_kind(&self, index: u32, ty: TypeId) -> Result<(), String> {
        let ok = match self.type_var_kind(index) {
            VarKind::Any => true,
            VarKind::Int => matches!(
                self.kind(self.resolve_var(ty)),
                TypeKind::Int(_) | TypeKind::Error | TypeKind::Never
            ),
            VarKind::Float => matches!(
                self.kind(self.resolve_var(ty)),
                TypeKind::Float(_) | TypeKind::Error | TypeKind::Never
            ),
        };
        if ok {
            Ok(())
        } else {
            Err(format!(
                "numeric literal cannot have type {}",
                self.display(ty)
            ))
        }
    }
}

fn merge_kinds(left: VarKind, right: VarKind) -> Result<VarKind, String> {
    match (left, right) {
        (VarKind::Any, other) | (other, VarKind::Any) => Ok(other),
        (VarKind::Int, VarKind::Int) => Ok(VarKind::Int),
        (VarKind::Float, VarKind::Float) => Ok(VarKind::Float),
        _ => Err("cannot mix integer and float literals".to_owned()),
    }
}
