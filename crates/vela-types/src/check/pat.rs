//! Pattern checking, variant resolution, and match arm outcomes.

use std::collections::HashMap;

use vela_ast::{PatId, PatKind};
use vela_base::Span;

use super::flow::LocalId;
use super::{DataKindInfo, PatternInfo, PatternVariant, TypeChecker};
use crate::program::DefId;
use crate::types::{RefMode, Row, TypeId, TypeKind};

struct NamedRecordCtx<'a> {
    fields: &'a [vela_ast::RecordPatField<PatId>],
    rest: Option<vela_base::Symbol>,
    span: Span,
    view: Option<RefMode>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct PatternResult {
    pub binds: Vec<(vela_base::Symbol, LocalId)>,
    pub matched_variant: Option<(DefId, vela_base::Symbol)>,
    pub matched_label: Option<vela_base::Symbol>,
    pub catch_all: bool,
}

impl TypeChecker<'_> {
    pub(crate) fn check_pattern(
        &mut self,
        id: PatId,
        expected: TypeId,
        view: Option<RefMode>,
        span: Span,
    ) -> PatternResult {
        let kind = self.current_unit().unit.pat(id).kind.clone();
        let expected = self.store.resolve_var(expected);
        let result = match kind {
            PatKind::Error { .. } => PatternResult::default(),
            PatKind::Wildcard { .. } => PatternResult {
                catch_all: true,
                ..PatternResult::default()
            },
            PatKind::Binding {
                name, span: bspan, ..
            } => {
                let ty = view.map_or(expected, |mode| {
                    self.store.alloc(TypeKind::Ref {
                        kind: mode,
                        inner: expected,
                    })
                });
                let local = self.declare_local(name, ty, true);
                let _ = bspan;
                PatternResult {
                    binds: vec![(name, local)],
                    catch_all: true,
                    ..PatternResult::default()
                }
            }
            PatKind::Literal { value, span: lspan } => {
                let lit = self.literal_type(value);
                if self.store.coerce(lit, expected).is_err() {
                    self.error_at(lspan, "pattern literal type mismatch");
                }
                PatternResult::default()
            }
            PatKind::Tuple { elems, span: tspan } => {
                let elem_types = self.tuple_pattern_types(expected, elems.len(), tspan);
                let mut result = PatternResult::default();
                for (elem, ty) in elems.iter().zip(elem_types) {
                    let sub = self.check_pattern(*elem, ty, view, tspan);
                    result.binds.extend(sub.binds);
                }
                result
            }
            PatKind::Record {
                fields,
                rest,
                span: rspan,
            } => self.check_record_pattern(&fields, rest, rspan, expected, view),
            PatKind::Variant {
                path,
                payload,
                span: vspan,
            } => self.check_variant_pattern(&path, &payload, vspan, expected, view),
            PatKind::Rest { name, span: rspan } => {
                let local = self.declare_local(name, expected, true);
                let _ = (rspan, span);
                PatternResult {
                    binds: vec![(name, local)],
                    catch_all: true,
                    ..PatternResult::default()
                }
            }
        };
        self.record_pattern(id, &result);
        result
    }

    fn record_pattern(&mut self, id: PatId, result: &PatternResult) {
        let bindings = result
            .binds
            .iter()
            .filter_map(|(name, local)| self.local_type(*local).map(|ty| (*name, ty)))
            .collect();
        let variant = result
            .matched_variant
            .and_then(|(def, name)| self.variant_index_of(def, name))
            .map(|index| {
                let (def, _) = result.matched_variant.expect("matched variant");
                PatternVariant::Nominal { def, index }
            })
            .or_else(|| {
                result
                    .matched_label
                    .map(|label| PatternVariant::Structural { label })
            });
        self.patterns
            .insert((self.unit_index, id), PatternInfo { bindings, variant });
    }

    fn tuple_pattern_types(&mut self, expected: TypeId, len: usize, span: Span) -> Vec<TypeId> {
        let expected = self.store.resolve_var(expected);
        match self.store.kind(expected).clone() {
            TypeKind::Error => vec![self.store.error; len],
            TypeKind::Tuple(elems) if elems.len() == len => elems,
            TypeKind::Var(_) => {
                let elems: Vec<TypeId> = (0..len).map(|_| self.store.fresh_type_var()).collect();
                let tuple = self.store.alloc(TypeKind::Tuple(elems.clone()));
                if self.store.unify(expected, tuple).is_err() {
                    self.error_at(span, "tuple pattern type mismatch");
                    vec![self.store.error; len]
                } else {
                    elems
                }
            }
            TypeKind::Tuple(elems) => {
                self.error_at(span, "tuple pattern arity mismatch");
                let mut out = elems;
                out.resize(len, self.store.error);
                out
            }
            _ => {
                self.error_at(span, "tuple pattern requires a tuple type");
                vec![self.store.error; len]
            }
        }
    }

    fn check_record_pattern(
        &mut self,
        fields: &[vela_ast::RecordPatField<PatId>],
        rest: Option<vela_base::Symbol>,
        span: Span,
        expected: TypeId,
        view: Option<RefMode>,
    ) -> PatternResult {
        let mut result = PatternResult::default();
        let expected = self.store.resolve_var(expected);
        match self.store.kind(expected).clone() {
            TypeKind::Error => {
                for field in fields {
                    let sub = self.check_pattern(field.pat, self.store.error, view, field.span);
                    result.binds.extend(sub.binds);
                }
            }
            TypeKind::Record(row) => {
                let Ok(row) = self.store.normalize_row(&row) else {
                    self.error_at(span, "invalid record row in pattern");
                    return result;
                };
                let mut remaining = row.fields.clone();
                for field in fields {
                    let ty = remaining
                        .remove(&field.name)
                        .or_else(|| row.fields.get(&field.name).copied())
                        .unwrap_or_else(|| {
                            self.error_at(field.span, "unknown record field in pattern");
                            self.store.error
                        });
                    let sub = self.check_pattern(field.pat, ty, view, field.span);
                    result.binds.extend(sub.binds);
                }
                if let Some(rest) = rest {
                    let rest_ty = self.store.alloc(TypeKind::Record(Row {
                        fields: remaining,
                        tail: row.tail,
                    }));
                    let local = self.declare_local(rest, rest_ty, true);
                    result.binds.push((rest, local));
                }
            }
            TypeKind::Named { def, args } => {
                self.check_named_record_pattern(
                    def,
                    &args,
                    NamedRecordCtx {
                        fields,
                        rest,
                        span,
                        view,
                    },
                    &mut result,
                );
            }
            _ => {
                self.error_at(span, "record pattern requires a record type");
                for field in fields {
                    let sub = self.check_pattern(field.pat, self.store.error, view, field.span);
                    result.binds.extend(sub.binds);
                }
            }
        }
        result
    }

    fn check_named_record_pattern(
        &mut self,
        def: DefId,
        args: &[TypeId],
        ctx: NamedRecordCtx<'_>,
        result: &mut PatternResult,
    ) {
        let Some(info) = self.data_infos.get(&def).cloned() else {
            self.error_at(ctx.span, "unknown data type in pattern");
            return;
        };
        let DataKindInfo::Record(decl_fields) = &info.kind else {
            self.error_at(ctx.span, "record pattern requires a record type");
            return;
        };
        let mut remaining: HashMap<_, _> = decl_fields
            .iter()
            .map(|(name, ty)| (*name, self.substitute_for_data(&info, *ty, args)))
            .collect();
        for field in ctx.fields {
            let ty = remaining.remove(&field.name).unwrap_or_else(|| {
                self.error_at(field.span, "unknown field in record pattern");
                self.store.error
            });
            let sub = self.check_pattern(field.pat, ty, ctx.view, field.span);
            result.binds.extend(sub.binds);
        }
        if let Some(rest_name) = ctx.rest {
            let fields = remaining.into_iter().collect();
            let rest_ty = self.store.alloc(TypeKind::Record(Row::closed(fields)));
            let local = self.declare_local(rest_name, rest_ty, true);
            result.binds.push((rest_name, local));
        }
    }
}
