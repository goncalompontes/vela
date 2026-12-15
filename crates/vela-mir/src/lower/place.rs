//! Place construction and projection typing for lowered expressions.

use vela_ast::{ExprId, ExprKind, UnOp};
use vela_types::DataKindInfo;
use vela_types::types::{RefMode, TypeId, TypeKind};

use super::body::Lowerer;
use super::subst::{ResolvedSubst, resolve_type};
use crate::{LocalId, Operand, Place, Projection};

pub type NamedFieldInfo = (
    vela_types::DefId,
    Vec<TypeId>,
    Vec<(vela_base::Symbol, TypeId)>,
);

impl Lowerer<'_> {
    pub fn place_from_expr(&mut self, id: ExprId) -> Option<Place> {
        let kind = self.checked.program.units[self.unit]
            .unit
            .expr(id)
            .kind
            .clone();
        match kind {
            ExprKind::Ident { name, .. } => self.lookup_local(name).map(Place::local),
            ExprKind::Unary {
                op: UnOp::Deref,
                operand,
                ..
            } => {
                let base = self.place_base(operand)?;
                let ty = self.expr_ty(id);
                Some(base.with_projection(Projection::Deref { ty }))
            }
            ExprKind::Field { target, field, .. } => {
                let base = self.place_base(target)?;
                let base = self.auto_deref_place(base);
                let ty = self.field_type(self.place_type(&base), field)?;
                Some(base.with_projection(Projection::Field { name: field, ty }))
            }
            ExprKind::Index { target, index, .. } => {
                let base = self.place_base(target)?;
                let base = self.auto_deref_place(base);
                let elem = self.index_type(self.place_type(&base))?;
                let index = self.lower_index_operand(index);
                Some(base.with_projection(Projection::Index { index, ty: elem }))
            }
            _ => None,
        }
    }

    fn place_base(&mut self, target: ExprId) -> Option<Place> {
        if let Some(place) = self.place_from_expr(target) {
            return Some(place);
        }
        let span = self.checked.program.units[self.unit]
            .unit
            .expr(target)
            .span();
        let ty = self.expr_ty(target);
        let value = self.lower_expr(target);
        let temp = self.new_temp(ty, span);
        self.emit_assign(Place::local(temp), crate::Rvalue::Use(value), span);
        Some(Place::local(temp))
    }

    pub fn auto_deref_place(&mut self, mut place: Place) -> Place {
        for _ in 0..32 {
            let ty = self.place_type(&place);
            let ty = self.checked.types.resolve_var(ty);
            match self.checked.types.kind(ty).clone() {
                TypeKind::Ref {
                    kind: RefMode::Shared | RefMode::Mutable | RefMode::Own,
                    inner,
                } => {
                    place = place.with_projection(Projection::Deref { ty: inner });
                }
                _ => break,
            }
        }
        place
    }

    fn lower_index_operand(&mut self, id: ExprId) -> LocalId {
        let ty = self.expr_ty(id);
        let span = self.checked.program.units[self.unit].unit.expr(id).span();
        let value = self.lower_expr(id);
        match value {
            Operand::Copy(place) | Operand::Move(place) => place.local,
            Operand::Constant(_) => {
                let temp = self.new_temp(ty, span);
                self.emit_assign(Place::local(temp), crate::Rvalue::Use(value), span);
                temp
            }
        }
    }

    pub fn field_type(&mut self, ty: TypeId, field: vela_base::Symbol) -> Option<TypeId> {
        let mut ty = self.checked.types.resolve_var(ty);
        for _ in 0..32 {
            match self.checked.types.kind(ty).clone() {
                TypeKind::Ref {
                    kind: RefMode::Shared | RefMode::Mutable | RefMode::Own,
                    inner,
                } => ty = self.checked.types.resolve_var(inner),
                _ => break,
            }
        }
        match self.checked.types.kind(ty).clone() {
            TypeKind::Named { def, args } => {
                let info = self.checked.data_infos.get(&def)?.clone();
                let DataKindInfo::Record(fields) = &info.kind else {
                    return None;
                };
                let field_ty = fields
                    .iter()
                    .find(|(name, _)| *name == field)
                    .map(|(_, ty)| *ty)?;
                Some(self.data_type(def, &args, field_ty))
            }
            TypeKind::Record(row) => {
                let row = self.checked.types.normalize_row(&row).ok()?;
                let field_ty = *row.fields.get(&field)?;
                Some(resolve_type(
                    &mut self.checked.types,
                    field_ty,
                    &self.subst,
                    0,
                ))
            }
            _ => None,
        }
    }

    pub fn index_type(&mut self, ty: TypeId) -> Option<TypeId> {
        let mut ty = self.checked.types.resolve_var(ty);
        for _ in 0..32 {
            match self.checked.types.kind(ty).clone() {
                TypeKind::Ref {
                    kind: RefMode::Shared | RefMode::Mutable | RefMode::Own,
                    inner,
                } => ty = self.checked.types.resolve_var(inner),
                _ => break,
            }
        }
        let TypeKind::Array(elem) = self.checked.types.kind(ty).clone() else {
            return None;
        };
        Some(resolve_type(&mut self.checked.types, elem, &self.subst, 0))
    }

    pub fn tuple_elem_type(&mut self, ty: TypeId, index: usize) -> Option<TypeId> {
        let ty = self.checked.types.resolve_var(ty);
        let TypeKind::Tuple(elems) = self.checked.types.kind(ty).clone() else {
            return None;
        };
        elems
            .get(index)
            .map(|&elem| resolve_type(&mut self.checked.types, elem, &self.subst, 0))
    }

    pub fn data_type(
        &mut self,
        def: vela_types::DefId,
        args: &[TypeId],
        field_ty: TypeId,
    ) -> TypeId {
        let Some(info) = self.checked.data_infos.get(&def).cloned() else {
            return field_ty;
        };
        let mut subst = ResolvedSubst::default();
        for (param, &arg) in info.generics.iter().zip(args.iter()) {
            if param.used_type {
                subst.types.insert(param.id, arg);
            }
        }
        resolve_type(&mut self.checked.types, field_ty, &subst, 0)
    }

    pub fn enum_payload_type(
        &mut self,
        enum_def: vela_types::DefId,
        args: &[TypeId],
        variant_index: usize,
        payload_index: usize,
    ) -> Option<TypeId> {
        let info = self.checked.data_infos.get(&enum_def)?.clone();
        let DataKindInfo::Variant(variants) = &info.kind else {
            return None;
        };
        let (_, payload) = variants.get(variant_index)?;
        let ty = *payload.get(payload_index)?;
        Some(self.data_type(enum_def, args, ty))
    }

    pub fn named_record_fields(&mut self, ty: TypeId) -> Option<NamedFieldInfo> {
        let ty = self.checked.types.resolve_var(ty);
        let TypeKind::Named { def, args } = self.checked.types.kind(ty).clone() else {
            return None;
        };
        let info = self.checked.data_infos.get(&def)?.clone();
        let DataKindInfo::Record(fields) = &info.kind else {
            return None;
        };
        let fields = fields
            .iter()
            .map(|(name, ty)| (*name, self.data_type(def, &args, *ty)))
            .collect();
        Some((def, args, fields))
    }

    pub fn structural_record_fields(
        &mut self,
        ty: TypeId,
    ) -> Option<Vec<(vela_base::Symbol, TypeId)>> {
        let ty = self.checked.types.resolve_var(ty);
        let TypeKind::Record(row) = self.checked.types.kind(ty).clone() else {
            return None;
        };
        let row = self.checked.types.normalize_row(&row).ok()?;
        let fields = row
            .fields
            .into_iter()
            .map(|(name, ty)| {
                (
                    name,
                    resolve_type(&mut self.checked.types, ty, &self.subst, 0),
                )
            })
            .collect();
        Some(fields)
    }
}
