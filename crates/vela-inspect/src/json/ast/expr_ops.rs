//! JSON rendering for operator-like AST expressions.

use serde_json::Value;
use vela_ast::{ExprId, ExprKind};
use vela_base::Span;

use crate::layout::SourceLayout;
use crate::pipeline::Analysis;
use crate::render;

use super::expr::expr_node;
use super::{node, slot};

pub(super) fn operator_expr_node(
    analysis: &Analysis,
    layout: &SourceLayout,
    kind: &ExprKind<ExprId>,
    span: Span,
    depth: u32,
) -> Value {
    match kind {
        ExprKind::Unary { op, operand, .. } => {
            let children = vec![slot(
                "operand",
                expr_node(analysis, layout, *operand, depth + 1),
                layout,
            )];
            node("Unary", render::un_op(*op), Some(span), children, layout)
        }
        ExprKind::Binary { op, lhs, rhs, .. } => {
            let children = vec![
                slot("lhs", expr_node(analysis, layout, *lhs, depth + 1), layout),
                slot("rhs", expr_node(analysis, layout, *rhs, depth + 1), layout),
            ];
            node("Binary", render::bin_op(*op), Some(span), children, layout)
        }
        ExprKind::Borrow {
            mutable, operand, ..
        } => {
            let children = vec![slot(
                "operand",
                expr_node(analysis, layout, *operand, depth + 1),
                layout,
            )];
            let keyword = if *mutable { "&mut" } else { "&" };
            node("Borrow", keyword, Some(span), children, layout)
        }
        ExprKind::Cast { operand, ty, .. } => {
            let children = vec![slot(
                "operand",
                expr_node(analysis, layout, *operand, depth + 1),
                layout,
            )];
            let label = format!("as {}", render::ty(analysis, *ty, 0));
            node("Cast", label, Some(span), children, layout)
        }
        ExprKind::Assign {
            target, op, value, ..
        } => {
            let children = vec![
                slot(
                    "target",
                    expr_node(analysis, layout, *target, depth + 1),
                    layout,
                ),
                slot(
                    "value",
                    expr_node(analysis, layout, *value, depth + 1),
                    layout,
                ),
            ];
            node(
                "Assign",
                render::assign_op(*op),
                Some(span),
                children,
                layout,
            )
        }
        _ => node("Expr", "…", Some(span), Vec::new(), layout),
    }
}
