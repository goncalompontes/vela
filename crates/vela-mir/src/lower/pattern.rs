//! Pattern binding and destructuring in MIR.

use std::collections::BTreeSet;

use vela_ast::{PatId, PatKind};
use vela_base::Symbol;
use vela_types::types::{RefMode, TypeId, TypeKind};

use super::body::Lowerer;
use crate::{Aggregate, Place, Projection, Rvalue, StatementKind};

impl Lowerer<'_> {
    pub fn bind_pattern(&mut self, pat: PatId, source: Place, view: Option<RefMode>) {
        let kind = self.checked.program.units[self.unit]
            .unit
            .pat(pat)
            .kind
            .clone();
        match kind {
            PatKind::Error { .. } | PatKind::Wildcard { .. } | PatKind::Literal { .. } => {}
            PatKind::Binding { name, mutable, .. } => {
                self.bind_name(pat, name, mutable, source, view);
            }
            PatKind::Rest { name, .. } => {
                self.bind_name(pat, name, false, source, view);
            }
            PatKind::Tuple { elems, .. } => {
                let ty = self.place_type(&source);
                for (index, &elem) in elems.iter().enumerate() {
                    let Some(elem_ty) = self.tuple_elem_type(ty, index) else {
                        continue;
                    };
                    let place = source
                        .clone()
                        .with_projection(Projection::TupleField { index, ty: elem_ty });
                    self.bind_pattern(elem, place, view);
                }
            }
            PatKind::Record { fields, rest, .. } => {
                self.bind_record_pattern(pat, &fields, rest, source, view);
            }
            PatKind::Variant { payload, .. } => {
                self.bind_variant_pattern(pat, &payload, source, view);
            }
        }
    }

    fn bind_variant_pattern(
        &mut self,
        pat: PatId,
        payload: &[PatId],
        source: Place,
        view: Option<RefMode>,
    ) {
        let variant = self
            .checked
            .patterns
            .get(&(self.unit, pat))
            .and_then(|info| info.variant);
        let ty = self.place_type(&source);
        match variant {
            Some(vela_types::PatternVariant::Nominal { def, index }) => {
                let (_, args) = self.enum_type_args(ty);
                let base = source.clone().with_projection(Projection::Downcast {
                    variant_index: index,
                    tag: self.variant_tag(def, index),
                });
                for (payload_index, &sub) in payload.iter().enumerate() {
                    let Some(payload_ty) = self.enum_payload_type(def, &args, index, payload_index)
                    else {
                        continue;
                    };
                    let place = base.clone().with_projection(Projection::VariantField {
                        index: payload_index,
                        ty: payload_ty,
                    });
                    self.bind_pattern(sub, place, view);
                }
            }
            Some(vela_types::PatternVariant::Structural { label }) => {
                let (index, base) = self.structural_downcast(&source, ty, label);
                let (raw_ty, payload_types) = self.structural_payload_info(ty, index);
                let raw_ty = self.resolve_ty(raw_ty);
                let is_tuple = matches!(
                    self.checked
                        .types
                        .kind(self.checked.types.resolve_var(raw_ty)),
                    TypeKind::Tuple(_)
                );
                for (payload_index, &sub) in payload.iter().enumerate() {
                    let Some(payload_ty) = payload_types.get(payload_index).copied() else {
                        continue;
                    };
                    let mut place = base.clone();
                    if is_tuple {
                        place = place.with_projection(Projection::VariantField {
                            index: 0,
                            ty: raw_ty,
                        });
                        place = place.with_projection(Projection::TupleField {
                            index: payload_index,
                            ty: payload_ty,
                        });
                    } else {
                        place = place.with_projection(Projection::VariantField {
                            index: payload_index,
                            ty: payload_ty,
                        });
                    }
                    self.bind_pattern(sub, place, view);
                }
            }
            None => {}
        }
    }

    fn bind_record_pattern(
        &mut self,
        pat: PatId,
        fields: &[vela_ast::RecordPatField<PatId>],
        rest: Option<Symbol>,
        source: Place,
        view: Option<RefMode>,
    ) {
        let ty = self.place_type(&source);
        let all_fields = self.record_field_names(ty);
        let pattern_names = fields
            .iter()
            .map(|field| field.name)
            .collect::<BTreeSet<_>>();
        for field in fields {
            let Some(field_ty) = self.field_type(ty, field.name) else {
                continue;
            };
            let place = source.clone().with_projection(Projection::Field {
                name: field.name,
                ty: field_ty,
            });
            self.bind_pattern(field.pat, place, view);
        }
        if let Some(rest) = rest {
            let remaining = all_fields
                .iter()
                .filter(|name| !pattern_names.contains(name))
                .copied()
                .collect::<Vec<_>>();
            self.bind_record_rest(pat, rest, source, &remaining, view);
        }
    }

    fn bind_record_rest(
        &mut self,
        pat: PatId,
        rest: Symbol,
        source: Place,
        remaining: &[Symbol],
        view: Option<RefMode>,
    ) {
        let ty = self.place_type(&source);
        let rest_ty = self.pattern_binding_ty(pat, rest);
        let mut parts = Vec::new();
        for &name in remaining {
            let Some(field_ty) = self.field_type(ty, name) else {
                continue;
            };
            let place = source
                .clone()
                .with_projection(Projection::Field { name, ty: field_ty });
            parts.push((name, self.operand_for_place(place, field_ty)));
        }
        let span = self.pat_span(pat);
        let temp = self.new_temp(rest_ty, span);
        let aggregate = Aggregate::Record { fields: parts };
        self.emit_assign(Place::local(temp), Rvalue::Aggregate(aggregate), span);
        self.bind_name(pat, rest, false, Place::local(temp), view);
    }

    fn bind_name(
        &mut self,
        pat: PatId,
        name: Symbol,
        mutable: bool,
        source: Place,
        view: Option<RefMode>,
    ) {
        let span = self.pat_span(pat);
        let ty = self.pattern_binding_ty(pat, name);
        let local = self.declare_local(Some(name), ty, span, mutable, false);
        self.emit(StatementKind::StorageLive(local), span);
        let value = match view {
            Some(mode) => {
                let mutable = !matches!(mode, RefMode::Shared);
                let (loan, origin) = self.new_loan(mutable, source.clone(), span);
                let ref_ty = ty;
                let temp = self.new_temp(ref_ty, span);
                self.emit_assign(
                    Place::local(temp),
                    Rvalue::Ref {
                        mutable,
                        place: source,
                        loan,
                        origin,
                    },
                    span,
                );
                self.operand_for_local(temp, ref_ty)
            }
            None => self.operand_for_place(source.clone(), self.place_type(&source)),
        };
        self.emit_assign(Place::local(local), Rvalue::Use(value), span);
    }

    fn pat_span(&self, pat: PatId) -> vela_base::Span {
        self.checked.program.units[self.unit].unit.pat(pat).span()
    }

    fn record_field_names(&mut self, ty: TypeId) -> Vec<Symbol> {
        let ty = self.checked.types.resolve_var(ty);
        match self.checked.types.kind(ty).clone() {
            TypeKind::Named { .. } => self
                .named_record_fields(ty)
                .map_or_else(Vec::new, |(_, _, fields)| {
                    fields.into_iter().map(|(name, _)| name).collect()
                }),
            TypeKind::Record(_) => self
                .structural_record_fields(ty)
                .map_or_else(Vec::new, |fields| {
                    fields.into_iter().map(|(name, _)| name).collect()
                }),
            _ => Vec::new(),
        }
    }

    fn structural_row(&mut self, ty: TypeId) -> Option<vela_types::types::Row> {
        let ty = self.checked.types.resolve_var(ty);
        let TypeKind::Variant(row) = self.checked.types.kind(ty).clone() else {
            return None;
        };
        self.checked.types.normalize_row(&row).ok()
    }

    fn structural_downcast(&mut self, source: &Place, ty: TypeId, label: Symbol) -> (usize, Place) {
        let index = self
            .structural_row(ty)
            .and_then(|row| row.fields.keys().position(|candidate| *candidate == label));
        let index = index.unwrap_or(0);
        let base = source.clone().with_projection(Projection::Downcast {
            variant_index: index,
            tag: label,
        });
        (index, base)
    }

    fn structural_payload_info(&mut self, ty: TypeId, index: usize) -> (TypeId, Vec<TypeId>) {
        let Some(row) = self.structural_row(ty) else {
            return (self.checked.types.error, Vec::new());
        };
        let Some(&payload) = row.fields.values().nth(index) else {
            return (self.checked.types.error, Vec::new());
        };
        let payload = self.checked.types.resolve_var(payload);
        match self.checked.types.kind(payload).clone() {
            TypeKind::Unit => (payload, Vec::new()),
            TypeKind::Tuple(elems) => {
                let types = elems
                    .into_iter()
                    .map(|elem| self.resolve_ty(elem))
                    .collect();
                (payload, types)
            }
            _ => (payload, vec![self.resolve_ty(payload)]),
        }
    }

    fn enum_type_args(&mut self, ty: TypeId) -> (vela_types::DefId, Vec<TypeId>) {
        let ty = self.checked.types.resolve_var(ty);
        match self.checked.types.kind(ty).clone() {
            TypeKind::Enum { def, args, .. } => (def, args),
            _ => (vela_types::DefId(0), Vec::new()),
        }
    }
}
