use serde_json::Value;
use vela_ast::{ExprId, ExprKind};
use vela_base::Span;

use crate::layout::SourceLayout;
use crate::pipeline::Analysis;
use crate::render;

use super::{MAX_DEPTH, node, params_label, pattern_node, slot, stmt_node};

pub(super) fn expr_node(
    analysis: &Analysis,
    layout: &SourceLayout,
    id: ExprId,
    depth: u32,
) -> Value {
    let expr = analysis.enforest.unit.expr(id);
    let span = expr.kind.span();
    if depth >= MAX_DEPTH {
        return node("Expr", "…", Some(span), Vec::new(), layout);
    }
    match &expr.kind {
        ExprKind::Error { .. } => node("Error", "error expression", Some(span), Vec::new(), layout),
        ExprKind::Literal { value, .. } => {
            let label = render::literal(analysis, *value);
            node("Literal", label, Some(span), Vec::new(), layout)
        }
        ExprKind::Ident { name, .. } => ident_node(analysis, layout, id, *name, span),
        ExprKind::Unit { .. } => node("Unit", "()", Some(span), Vec::new(), layout),
        ExprKind::Call { .. } | ExprKind::Index { .. } | ExprKind::Field { .. } => {
            access_expr_node(analysis, layout, &expr.kind, span, depth)
        }
        ExprKind::Unary { .. }
        | ExprKind::Binary { .. }
        | ExprKind::Borrow { .. }
        | ExprKind::Assign { .. } => operator_expr_node(analysis, layout, &expr.kind, span, depth),
        ExprKind::Block { .. }
        | ExprKind::If { .. }
        | ExprKind::Match { .. }
        | ExprKind::Return { .. } => control_expr_node(analysis, layout, &expr.kind, span, depth),
        ExprKind::RecordLit { .. } | ExprKind::Tuple { .. } | ExprKind::Lambda { .. } => {
            data_expr_node(analysis, layout, &expr.kind, span, depth)
        }
    }
}

fn ident_node(
    analysis: &Analysis,
    layout: &SourceLayout,
    id: ExprId,
    name: vela_base::Symbol,
    span: Span,
) -> Value {
    let mut label = render::sym(analysis, name).to_owned();
    let resolved = analysis
        .enforest
        .resolutions
        .get(&id)
        .and_then(|entry| *entry);
    if let Some(binding) = resolved {
        label.push_str(&format!(" → #{}", binding.0));
    }
    node("Ident", label, Some(span), Vec::new(), layout)
}

fn access_expr_node(
    analysis: &Analysis,
    layout: &SourceLayout,
    kind: &ExprKind<ExprId>,
    span: Span,
    depth: u32,
) -> Value {
    match kind {
        ExprKind::Call { callee, args, .. } => {
            let mut children = vec![slot(
                "callee",
                expr_node(analysis, layout, *callee, depth + 1),
                layout,
            )];
            for (index, &arg) in args.iter().enumerate() {
                let role = format!("arg {index}");
                children.push(slot(
                    &role,
                    expr_node(analysis, layout, arg, depth + 1),
                    layout,
                ));
            }
            node(
                "Call",
                format!("{} args", args.len()),
                Some(span),
                children,
                layout,
            )
        }
        ExprKind::Index { target, index, .. } => {
            let children = vec![
                slot(
                    "target",
                    expr_node(analysis, layout, *target, depth + 1),
                    layout,
                ),
                slot(
                    "index",
                    expr_node(analysis, layout, *index, depth + 1),
                    layout,
                ),
            ];
            node("Index", String::new(), Some(span), children, layout)
        }
        ExprKind::Field { target, field, .. } => {
            let children = vec![slot(
                "target",
                expr_node(analysis, layout, *target, depth + 1),
                layout,
            )];
            let label = format!(".{}", render::sym(analysis, *field));
            node("Field", label, Some(span), children, layout)
        }
        _ => node("Expr", "…", Some(span), Vec::new(), layout),
    }
}

fn operator_expr_node(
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

fn control_expr_node(
    analysis: &Analysis,
    layout: &SourceLayout,
    kind: &ExprKind<ExprId>,
    span: Span,
    depth: u32,
) -> Value {
    match kind {
        ExprKind::Block { stmts, tail, .. } => {
            let mut children = stmts
                .iter()
                .enumerate()
                .map(|(index, stmt)| {
                    let role = format!("stmt {index}");
                    slot(&role, stmt_node(analysis, layout, stmt, depth + 1), layout)
                })
                .collect::<Vec<_>>();
            if let Some(tail) = tail {
                children.push(slot(
                    "tail",
                    expr_node(analysis, layout, *tail, depth + 1),
                    layout,
                ));
            }
            let label = format!("{} statements", stmts.len());
            node("Block", label, Some(span), children, layout)
        }
        ExprKind::If {
            cond,
            then_branch,
            else_branch,
            ..
        } => if_node(
            analysis,
            layout,
            IfBranches {
                cond: *cond,
                then_branch: *then_branch,
                else_branch: *else_branch,
            },
            span,
            depth,
        ),
        ExprKind::Match {
            scrutinee, arms, ..
        } => match_node(analysis, layout, *scrutinee, arms, span, depth),
        ExprKind::Return { value, .. } => {
            let children = value.map_or_else(Vec::new, |value| {
                vec![slot(
                    "value",
                    expr_node(analysis, layout, value, depth + 1),
                    layout,
                )]
            });
            node("Return", String::new(), Some(span), children, layout)
        }
        _ => node("Expr", "…", Some(span), Vec::new(), layout),
    }
}

struct IfBranches {
    cond: ExprId,
    then_branch: ExprId,
    else_branch: Option<ExprId>,
}

fn if_node(
    analysis: &Analysis,
    layout: &SourceLayout,
    branches: IfBranches,
    span: Span,
    depth: u32,
) -> Value {
    let mut children = vec![
        slot(
            "cond",
            expr_node(analysis, layout, branches.cond, depth + 1),
            layout,
        ),
        slot(
            "then",
            expr_node(analysis, layout, branches.then_branch, depth + 1),
            layout,
        ),
    ];
    if let Some(else_branch) = branches.else_branch {
        children.push(slot(
            "else",
            expr_node(analysis, layout, else_branch, depth + 1),
            layout,
        ));
    }
    node("If", String::new(), Some(span), children, layout)
}

fn match_node(
    analysis: &Analysis,
    layout: &SourceLayout,
    scrutinee: ExprId,
    arms: &[vela_ast::MatchArm<ExprId>],
    span: Span,
    depth: u32,
) -> Value {
    let mut children = vec![slot(
        "scrutinee",
        expr_node(analysis, layout, scrutinee, depth + 1),
        layout,
    )];
    for (index, arm) in arms.iter().enumerate() {
        let pat = slot(
            "pattern",
            pattern_node(analysis, layout, arm.pat, depth + 2),
            layout,
        );
        let body = slot(
            "body",
            expr_node(analysis, layout, arm.body, depth + 2),
            layout,
        );
        children.push(node(
            "Arm",
            format!("arm {index}"),
            Some(arm.span),
            vec![pat, body],
            layout,
        ));
    }
    let label = format!("{} arms", arms.len());
    node("Match", label, Some(span), children, layout)
}

fn data_expr_node(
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
            let label = path.map_or_else(
                || format!("{} fields", fields.len()),
                |path| format!("{} · {} fields", render::sym(analysis, path), fields.len()),
            );
            node("RecordLit", label, Some(span), children, layout)
        }
        ExprKind::Tuple { elems, .. } => {
            let children = elems
                .iter()
                .enumerate()
                .map(|(index, &elem)| {
                    let role = format!("elem {index}");
                    slot(&role, expr_node(analysis, layout, elem, depth + 1), layout)
                })
                .collect();
            node(
                "Tuple",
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
