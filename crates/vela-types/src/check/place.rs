//! Places, assignments, field/index access, and variant construction helpers.

use std::collections::BTreeMap;

use vela_ast::{AssignOp, ExprId};
use vela_base::{Span, Symbol};

use super::flow::Place;
use super::{DataKindInfo, TypeChecker};
use crate::program::DefDecl;
use crate::types::{RefMode, Row, RowTail, TypeId, TypeKind};

impl TypeChecker<'_> {
    pub(crate) fn check_borrow(&mut self, mutable: bool, operand: ExprId, span: Span) -> TypeId {
        let Some(place) = self.resolve_place(operand) else {
            self.error_at(span, "cannot borrow non-place expression");
            return self.store.error;
        };
        if let Some(root) = place.root_local()
            && self.flow.uninit.contains(&root)
        {
            self.error_at(span, "cannot borrow uninitialized place");
            return self.store.error;
        }
        if mutable && let Err(error) = self.place_writable(&place) {
            self.error_at(span, error);
            return self.store.error;
        }
        let inner = match self.place_type(&place) {
            Ok(ty) => ty,
            Err(error) => {
                self.error_at(span, error);
                return self.store.error;
            }
        };
        let kind = if mutable {
            RefMode::Mutable
        } else {
            RefMode::Shared
        };
        self.store.alloc(TypeKind::Ref { kind, inner })
    }

    pub(crate) fn check_assign(
        &mut self,
        target: ExprId,
        op: AssignOp,
        value: ExprId,
        span: Span,
    ) -> TypeId {
        let Some(place) = self.resolve_place(target) else {
            self.error_at(span, "invalid assignment target");
            let _ = self.check_expr(value, None);
            return self.store.error;
        };
        if let Err(error) = self.place_writable(&place) {
            self.error_at(span, error);
        }
        let current = match self.place_type(&place) {
            Ok(ty) => self.store.resolve_var(ty),
            Err(error) => {
                self.error_at(span, error);
                let _ = self.check_expr(value, None);
                return self.store.error;
            }
        };
        if op != AssignOp::Assign {
            let current = self.ensure_numeric(current, span);
            let rhs = self.check_expr(value, Some(current));
            let rhs = self.ensure_numeric(rhs, span);
            if let Err(error) = self.store.unify(current, rhs) {
                self.error_at(span, error);
            }
            self.assign_place_type(&place, current);
            return self.store.unit;
        }
        let expected = match self.store.kind(current).clone() {
            TypeKind::Enum { def, args, .. } => self.enum_base_type(def, &args),
            _ => current,
        };
        let rhs = self.check_expr(value, Some(expected));
        let joined = if matches!(
            self.store.kind(self.store.resolve_var(rhs)),
            TypeKind::Error | TypeKind::Never
        ) {
            current
        } else {
            self.store.join(current, rhs).unwrap_or_else(|error| {
                self.error_at(span, error);
                self.store.error
            })
        };
        self.assign_place_type(&place, joined);
        self.store.unit
    }

    pub(crate) fn enum_base_type(&mut self, def: crate::program::DefId, args: &[TypeId]) -> TypeId {
        let tags = self.enum_variants(def).into_iter().collect();
        self.store.alloc(TypeKind::Enum {
            def,
            args: args.to_vec(),
            tags,
        })
    }

    pub(crate) fn field_type(&mut self, ty: TypeId, field: Symbol) -> Result<TypeId, String> {
        let mut ty = self.store.resolve_var(ty);
        while let TypeKind::Ref {
            kind: RefMode::Shared | RefMode::Mutable | RefMode::Own,
            inner,
        } = self.store.kind(ty).clone()
        {
            ty = self.store.resolve_var(inner);
        }
        match self.store.kind(ty).clone() {
            TypeKind::Error => Ok(self.store.error),
            TypeKind::Named { def, args } => {
                let info = self
                    .data_infos
                    .get(&def)
                    .cloned()
                    .ok_or_else(|| "unknown nominal data type".to_owned())?;
                match &info.kind {
                    DataKindInfo::Record(fields) => fields
                        .iter()
                        .find(|(name, _)| *name == field)
                        .map(|(_, field_ty)| self.substitute_for_data(&info, *field_ty, &args))
                        .ok_or_else(|| "unknown record field".to_owned()),
                    _ => Err("field access on non-record data type".to_owned()),
                }
            }
            TypeKind::Record(row) => {
                let row = self.store.normalize_row(&row)?;
                if let Some(&field_ty) = row.fields.get(&field) {
                    return Ok(field_ty);
                }
                match row.tail {
                    RowTail::Var(var) => {
                        let old_lacks = self.store.row_var(var).lacks.clone();
                        let mut lacks = old_lacks;
                        lacks.insert(field);
                        let tail = self.store.fresh_row_var(lacks);
                        let field_ty = self.store.fresh_type_var();
                        let mut fields = BTreeMap::new();
                        fields.insert(field, field_ty);
                        self.store.bind_row_var(
                            var,
                            Row {
                                fields,
                                tail: RowTail::Var(tail),
                            },
                        )?;
                        Ok(field_ty)
                    }
                    _ => Err("unknown record field".to_owned()),
                }
            }
            TypeKind::Var(index) => {
                let field_ty = self.store.fresh_type_var();
                let tail = self.store.fresh_row_var([field].into_iter().collect());
                let mut fields = BTreeMap::new();
                fields.insert(field, field_ty);
                let record = self.store.alloc(TypeKind::Record(Row {
                    fields,
                    tail: RowTail::Var(tail),
                }));
                self.store.bind_type_var(index, record)?;
                Ok(field_ty)
            }
            _ => Err(format!(
                "field access on non-record type {}",
                self.store.display(ty)
            )),
        }
    }

    pub(crate) fn index_type(&mut self, ty: TypeId) -> Result<TypeId, String> {
        let mut ty = self.store.resolve_var(ty);
        while let TypeKind::Ref {
            kind: RefMode::Shared | RefMode::Mutable | RefMode::Own,
            inner,
        } = self.store.kind(ty).clone()
        {
            ty = self.store.resolve_var(inner);
        }
        match self.store.kind(ty).clone() {
            TypeKind::Error => Ok(self.store.error),
            TypeKind::Array(elem) => Ok(elem),
            TypeKind::Var(index) => {
                let elem = self.store.fresh_type_var();
                let array = self.store.alloc(TypeKind::Array(elem));
                self.store.bind_type_var(index, array)?;
                Ok(elem)
            }
            _ => Err(format!(
                "indexing non-array type {}",
                self.store.display(ty)
            )),
        }
    }

    pub(crate) fn place_writable(&mut self, place: &Place) -> Result<(), String> {
        match place {
            Place::Local(id) => {
                if self.flow.local_types.contains_key(id) {
                    Ok(())
                } else {
                    Err("unknown local variable".to_owned())
                }
            }
            Place::Deref(inner) => {
                let raw = self.place_type(inner)?;
                let ty = self.store.resolve_var(raw);
                match self.store.kind(ty).clone() {
                    TypeKind::Ref {
                        kind: RefMode::Mutable | RefMode::Own | RefMode::Out,
                        ..
                    } => self.place_writable(inner),
                    TypeKind::Ref {
                        kind: RefMode::Shared,
                        ..
                    } => Err("cannot mutate through shared reference".to_owned()),
                    TypeKind::Error => Ok(()),
                    _ => Err("cannot mutate a non-reference dereference".to_owned()),
                }
            }
            Place::Field(inner, _) | Place::Index(inner) => {
                let raw = self.place_type(inner)?;
                let ty = self.store.resolve_var(raw);
                if matches!(
                    self.store.kind(ty),
                    TypeKind::Ref {
                        kind: RefMode::Shared,
                        ..
                    }
                ) {
                    return Err("cannot mutate through shared reference".to_owned());
                }
                self.place_writable(inner)
            }
        }
    }

    pub(crate) fn variant_value_type(
        &mut self,
        enum_def: crate::program::DefId,
        variant_index: usize,
        expected: Option<TypeId>,
        span: Span,
    ) -> TypeId {
        let DefDecl::Data(decl) = self.program.def(enum_def).decl.clone() else {
            self.error_at(span, "variant path does not refer to an enum");
            return self.store.error;
        };
        let vela_ast::DataKind::Variant(variants) = &decl.kind else {
            self.error_at(span, "variant path does not refer to an enum");
            return self.store.error;
        };
        let Some(variant) = variants.get(variant_index) else {
            return self.store.error;
        };
        if !variant.payload.is_empty() {
            self.error_at(span, "variant requires arguments");
            return self.store.error;
        }
        let args = self.variant_args(enum_def, &decl, expected, span);
        let mut tags = std::collections::BTreeSet::new();
        tags.insert(variant.name);
        self.store.alloc(TypeKind::Enum {
            def: enum_def,
            args,
            tags,
        })
    }

    pub(crate) fn variant_args(
        &mut self,
        enum_def: crate::program::DefId,
        decl: &vela_ast::DataDecl,
        expected: Option<TypeId>,
        span: Span,
    ) -> Vec<TypeId> {
        if let Some(expected) = expected {
            let expected = self.store.resolve_var(expected);
            if let TypeKind::Enum { def, args, .. } = self.store.kind(expected).clone()
                && def == enum_def
            {
                return args;
            }
            if matches!(self.store.kind(expected), TypeKind::Var(_)) {
                let fresh = (0..decl.type_params.len())
                    .map(|_| self.store.fresh_type_var())
                    .collect::<Vec<_>>();
                let base = self.enum_base_type(enum_def, &fresh);
                if self.store.unify(expected, base).is_err() {
                    self.error_at(span, "enum type mismatch");
                }
                return fresh;
            }
        }
        (0..decl.type_params.len())
            .map(|_| self.store.fresh_type_var())
            .collect()
    }
}
