//! JSON nodes for data-shaped expressions (records, tuples, arrays, lambdas).

use serde_json::Value;
use vela_ast::{ExprId, ExprKind};
use vela_base::Span;

use crate::layout::SourceLayout;
use crate::pipeline::Analysis;
use crate::render;

use super::super::node;
use super::expr::expr_node;
use super::{params_label, slot};

pub(super) fn data_expr_node(
    analysis: &Analysis,
    layout: &SourceLayout,
    kind: &ExprKind<ExprId>,
    span: Span,
    depth: u32,
) -> Value {
    match kind {
        ExprKind::RecordLit { path, fields, .. } => {
            let children = fields
                .iter()
                .map(|field| {
                    let value = slot(
                        "value",
                        expr_node(analysis, layout, field.value, depth + 1),
                        layout,
                    );
                    node(
                        "Field",
                        render::sym(analysis, field.name),
                        Some(field.span),
                        vec![value],
                        layout,
                    )
                })
                .collect();
            let label = path.as_ref().map_or_else(
                || format!("{} fields", fields.len()),
                |path| format!("{} · {} fields", render::path(analysis, path), fields.len()),
            );
            node("RecordLit", label, Some(span), children, layout)
        }
        ExprKind::Tuple { elems, .. } | ExprKind::Array { elems, .. } => {
            let children = elems
                .iter()
                .enumerate()
                .map(|(index, &elem)| {
                    let role = format!("elem {index}");
                    slot(&role, expr_node(analysis, layout, elem, depth + 1), layout)
                })
                .collect();
            let kind = if matches!(kind, ExprKind::Array { .. }) {
                "Array"
            } else {
                "Tuple"
            };
            node(
                kind,
                format!("{} elems", elems.len()),
                Some(span),
                children,
                layout,
            )
        }
        ExprKind::Lambda {
            params, ret, body, ..
        } => {
            let params = params_label(analysis, params);
            let ret = ret.map_or_else(String::new, |ty| {
                format!(" -> {}", render::ty(analysis, ty, 0))
            });
            let children = vec![slot(
                "body",
                expr_node(analysis, layout, *body, depth + 1),
                layout,
            )];
            node(
                "Lambda",
                format!("({params}){ret}"),
                Some(span),
                children,
                layout,
            )
        }
        _ => node("Expr", "…", Some(span), Vec::new(), layout),
    }
}
