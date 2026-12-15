//! Variant pattern resolution, payload checks, and refinement validation.

use std::collections::BTreeSet;

use vela_ast::PatId;
use vela_base::Span;

use super::pat::PatternResult;
use super::{DataKindInfo, TypeChecker};
use crate::program::{DefDecl, DefId, TypePath};
use crate::types::{RefMode, Row, TypeId, TypeKind};

impl TypeChecker<'_> {
    pub(crate) fn check_variant_pattern(
        &mut self,
        path: &vela_ast::Path,
        payload: &[PatId],
        span: Span,
        expected: TypeId,
        view: Option<RefMode>,
    ) -> PatternResult {
        let mut result = PatternResult::default();
        let expected_resolved = self.store.resolve_var(expected);
        if matches!(self.store.kind(expected_resolved), TypeKind::Error) {
            self.check_payload_with_error(payload, view, span, &mut result);
            return result;
        }
        if let TypeKind::Variant(row) = self.store.kind(expected_resolved).clone() {
            return self.check_structural_variant_pattern(path, payload, span, row, view);
        }
        let Some((enum_def, args, expected_tags)) = self.resolve_pattern_enum(path, span, expected)
        else {
            self.check_payload_with_error(payload, view, span, &mut result);
            return result;
        };
        let DefDecl::Data(decl) = self.program.def(enum_def).decl.clone() else {
            return result;
        };
        let vela_ast::DataKind::Variant(variants) = &decl.kind else {
            return result;
        };
        let Some(wanted) = path.last() else {
            return result;
        };
        let Some(variant_index) = variants.iter().position(|variant| variant.name == wanted) else {
            let text = self.program.interner.resolve(wanted).to_owned();
            self.error_at(span, format!("unknown variant `{text}`"));
            return result;
        };
        let variant_name = variants[variant_index].name;
        let base = self.enum_base_type(enum_def, &args);
        self.validate_variant_expected(variant_name, base, expected, expected_tags.as_ref(), span);
        let payload_types = self.variant_payload_types(enum_def, variant_name, &args);
        if payload.len() != payload_types.len() {
            self.error_at(span, "variant pattern payload arity mismatch");
        }
        for (index, &pat) in payload.iter().enumerate() {
            let ty = payload_types
                .get(index)
                .copied()
                .unwrap_or(self.store.error);
            let sub = self.check_pattern(pat, ty, view, span);
            result.binds.extend(sub.binds);
        }
        result.matched_variant = Some((enum_def, variant_name));
        result
    }

    fn check_structural_variant_pattern(
        &mut self,
        path: &vela_ast::Path,
        payload: &[PatId],
        span: Span,
        row: Row,
        view: Option<RefMode>,
    ) -> PatternResult {
        let mut result = PatternResult::default();
        let Ok(row) = self.store.normalize_row(&row) else {
            self.error_at(span, "invalid structural variant row in pattern");
            return result;
        };
        let Some(wanted) = path.last() else {
            return result;
        };
        let Some((_, &payload_ty)) = row.fields.iter().find(|(label, _)| **label == wanted) else {
            let text = self.program.interner.resolve(wanted).to_owned();
            self.error_at(span, format!("unknown structural variant `{text}`"));
            return result;
        };
        let payload_types = self.structural_payload_types(payload_ty);
        if payload.len() != payload_types.len() {
            self.error_at(span, "variant pattern payload arity mismatch");
        }
        for (index, &pat) in payload.iter().enumerate() {
            let ty = payload_types
                .get(index)
                .copied()
                .unwrap_or(self.store.error);
            let sub = self.check_pattern(pat, ty, view, span);
            result.binds.extend(sub.binds);
        }
        result.matched_label = Some(wanted);
        result
    }

    fn check_payload_with_error(
        &mut self,
        payload: &[PatId],
        view: Option<RefMode>,
        span: Span,
        result: &mut PatternResult,
    ) {
        for &pat in payload {
            let sub = self.check_pattern(pat, self.store.error, view, span);
            result.binds.extend(sub.binds);
        }
    }

    fn validate_variant_expected(
        &mut self,
        variant_name: vela_base::Symbol,
        base: TypeId,
        expected: TypeId,
        expected_tags: Option<&BTreeSet<vela_base::Symbol>>,
        span: Span,
    ) {
        if let Some(tags) = expected_tags {
            if !tags.contains(&variant_name) {
                self.error_at(span, "variant is impossible for refined enum type");
            }
            return;
        }
        let expected = self.store.resolve_var(expected);
        if matches!(self.store.kind(expected), TypeKind::Var(_)) {
            if self.store.unify(expected, base).is_err() {
                self.error_at(span, "variant pattern does not match scrutinee enum");
            }
        } else {
            let enum_def = match self.store.kind(self.store.resolve_var(base)) {
                TypeKind::Enum { def, .. } => *def,
                _ => return,
            };
            if !matches!(
                self.store.kind(expected),
                TypeKind::Enum { def, .. } if *def == enum_def
            ) {
                self.error_at(span, "variant pattern does not match scrutinee enum");
            }
        }
    }

    fn variant_payload_types(
        &mut self,
        enum_def: DefId,
        variant_name: vela_base::Symbol,
        args: &[TypeId],
    ) -> Vec<TypeId> {
        let Some(info) = self.data_infos.get(&enum_def).cloned() else {
            return Vec::new();
        };
        let DataKindInfo::Variant(variants) = &info.kind else {
            return Vec::new();
        };
        if let Some((_, payload)) = variants.iter().find(|(name, _)| *name == variant_name) {
            payload
                .iter()
                .map(|&ty| self.substitute_for_data(&info, ty, args))
                .collect()
        } else {
            Vec::new()
        }
    }

    fn resolve_pattern_enum(
        &mut self,
        path: &vela_ast::Path,
        span: Span,
        expected: TypeId,
    ) -> Option<(DefId, Vec<TypeId>, Option<BTreeSet<vela_base::Symbol>>)> {
        let expected = self.store.resolve_var(expected);
        if path.segments.len() > 1 {
            match self.program.resolve_type_path(self.module, path) {
                Ok(TypePath::Variant {
                    enum_def,
                    variant_index: _,
                }) => {
                    let DefDecl::Data(decl) = self.program.def(enum_def).decl.clone() else {
                        self.error_at(span, "variant pattern path is not an enum");
                        return None;
                    };
                    let all_tags: BTreeSet<_> = match &decl.kind {
                        vela_ast::DataKind::Variant(variants) => {
                            variants.iter().map(|v| v.name).collect()
                        }
                        _ => BTreeSet::new(),
                    };
                    let (args, tags) = match self.store.kind(expected).clone() {
                        TypeKind::Enum { def, args, tags } if def == enum_def => (args, Some(tags)),
                        TypeKind::Var(_) => {
                            let fresh = (0..decl.type_params.len())
                                .map(|_| self.store.fresh_type_var())
                                .collect::<Vec<_>>();
                            let base = self.store.alloc(TypeKind::Enum {
                                def: enum_def,
                                args: fresh.clone(),
                                tags: all_tags.clone(),
                            });
                            if self.store.unify(expected, base).is_err() {
                                self.error_at(span, "variant pattern type mismatch");
                            }
                            (fresh, Some(all_tags))
                        }
                        TypeKind::Error => (Vec::new(), None),
                        _ => {
                            self.error_at(span, "variant pattern does not match scrutinee");
                            (Vec::new(), None)
                        }
                    };
                    return Some((enum_def, args, tags));
                }
                Ok(_) => {
                    self.error_at(span, "pattern path is not a variant");
                    return None;
                }
                Err(error) => {
                    self.error_at(span, error);
                    return None;
                }
            }
        }
        let symbol = path.last()?;
        match self.store.kind(expected).clone() {
            TypeKind::Error => Some((DefId(0), Vec::new(), None)),
            TypeKind::Enum { def, args, tags } => Some((def, args, Some(tags))),
            _ => {
                let name = self.program.interner.resolve(symbol).to_owned();
                self.error_at(
                    span,
                    format!("cannot resolve variant `{name}` without an expected enum type"),
                );
                None
            }
        }
    }
}
