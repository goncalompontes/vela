//! Pattern and type-expression highlighting overrides.

use vela_ast::{PatId, PatKind, TypeExprId, TypeExprKind};

use super::super::HighlightKind;
use super::Highlighter;

impl Highlighter<'_> {
    pub(super) fn walk_pat(&mut self, id: PatId, depth: u32) {
        if depth > 128 {
            return;
        }
        let kind = self.analysis.enforest.unit.pat(id).kind.clone();
        match &kind {
            PatKind::Binding { name, span, .. } | PatKind::Rest { name, span } => {
                self.mark_span(*span, *name, HighlightKind::Variable, false);
            }
            PatKind::Tuple { elems, .. } => {
                for &elem in elems {
                    self.walk_pat(elem, depth + 1);
                }
            }
            PatKind::Record {
                fields, rest, span, ..
            } => {
                for field in fields {
                    self.mark_span(field.span, field.name, HighlightKind::Property, false);
                    self.walk_pat(field.pat, depth + 1);
                }
                if let Some(rest) = rest {
                    self.mark_span(*span, *rest, HighlightKind::Variable, true);
                }
            }
            PatKind::Variant { path, payload, .. } => {
                self.mark_path(path, HighlightKind::EnumMember);
                for &elem in payload {
                    self.walk_pat(elem, depth + 1);
                }
            }
            PatKind::Error { .. } | PatKind::Wildcard { .. } | PatKind::Literal { .. } => {}
        }
    }

    pub(super) fn walk_ty(&mut self, id: TypeExprId, depth: u32) {
        if depth > 128 {
            return;
        }
        let kind = self.analysis.enforest.unit.ty(id).kind.clone();
        match &kind {
            TypeExprKind::Named { path, args, .. } => {
                self.mark_path(path, HighlightKind::Type);
                for &arg in args {
                    self.walk_ty(arg, depth + 1);
                }
            }
            TypeExprKind::Array { elem, .. } => self.walk_ty(*elem, depth + 1),
            TypeExprKind::Tuple { elems, .. } => {
                for &elem in elems {
                    self.walk_ty(elem, depth + 1);
                }
            }
            TypeExprKind::Fn { params, ret, .. } => {
                for &param in params {
                    self.walk_ty(param, depth + 1);
                }
                if let Some(ret) = ret {
                    self.walk_ty(*ret, depth + 1);
                }
            }
            TypeExprKind::Ref {
                origin,
                inner,
                span,
                ..
            } => {
                if let Some(origin) = origin {
                    self.mark_span(*span, *origin, HighlightKind::Variable, false);
                }
                self.walk_ty(*inner, depth + 1);
            }
            TypeExprKind::Record {
                fields, rest, span, ..
            } => {
                for field in fields {
                    self.mark_span(field.span, field.name, HighlightKind::Property, false);
                    self.walk_ty(field.ty, depth + 1);
                }
                if let Some(rest) = rest {
                    self.mark_span(*span, *rest, HighlightKind::Variable, true);
                }
            }
            TypeExprKind::Variant {
                variants,
                rest,
                span,
            } => {
                for variant in variants {
                    self.mark_span(variant.span, variant.name, HighlightKind::EnumMember, false);
                    for &ty in &variant.payload {
                        self.walk_ty(ty, depth + 1);
                    }
                }
                if let Some(rest) = rest {
                    self.mark_span(*span, *rest, HighlightKind::Variable, true);
                }
            }
            TypeExprKind::Error { .. } | TypeExprKind::Unit { .. } => {}
        }
    }
}
