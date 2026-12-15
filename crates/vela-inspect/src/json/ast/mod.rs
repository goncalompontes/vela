use serde_json::Value;
use vela_ast::{
    AliasDecl, DataDecl, DataKind, ExprId, Item, Param, PatId, Stmt, TraitDecl, TypeExprId,
};

use super::node;
use crate::layout::SourceLayout;
use crate::pipeline::Analysis;
use crate::render;

mod expr;
mod expr_data;
mod expr_ops;

use expr::expr_node;

pub(super) const MAX_DEPTH: u32 = 128;

pub fn ast_tree(analysis: &Analysis, layout: &SourceLayout) -> Value {
    let children = analysis
        .enforest
        .unit
        .items
        .iter()
        .map(|item| item_node(analysis, layout, item, 0))
        .collect::<Vec<_>>();
    let label = format!("{} items", children.len());
    node("SourceUnit", label, None, children, layout)
}

fn item_node(analysis: &Analysis, layout: &SourceLayout, item: &Item, depth: u32) -> Value {
    match item {
        Item::Fn(decl) => fn_node(analysis, layout, decl, depth),
        Item::Data(decl) => data_node(analysis, layout, decl, depth),
        Item::Alias(decl) => alias_node(analysis, layout, decl, depth),
        Item::Trait(decl) => trait_node(analysis, layout, decl),
        Item::Impl(decl) => impl_node(analysis, layout, decl, depth),
        Item::Mod(decl) => mod_node(analysis, layout, decl, depth),
        Item::Use(decl) => use_node(analysis, layout, decl),
        Item::Macro(decl) => {
            let label = format!(
                "macro {} [{}] ({} params)",
                render::sym(analysis, decl.name),
                render::sym(analysis, decl.space),
                decl.param_count
            );
            node("MacroDecl", label, Some(decl.span), Vec::new(), layout)
        }
        Item::Comptime(decl) => {
            let children = decl.body.map_or_else(Vec::new, |body| {
                vec![slot(
                    "body",
                    expr_node(analysis, layout, body, depth + 1),
                    layout,
                )]
            });
            let label = format!("comptime {}", render::sym(analysis, decl.name));
            node("ComptimeDecl", label, Some(decl.span), children, layout)
        }
        Item::Stmt(stmt) => stmt_node(analysis, layout, stmt, depth),
        Item::Error { name, span } => {
            let label = name.map_or_else(
                || "error".to_owned(),
                |symbol| format!("error {}", render::sym(analysis, symbol)),
            );
            node("ItemError", label, Some(*span), Vec::new(), layout)
        }
    }
}

fn impl_node(
    analysis: &Analysis,
    layout: &SourceLayout,
    decl: &vela_ast::ImplDecl,
    depth: u32,
) -> Value {
    let trait_part = decl.trait_path.as_ref().map_or_else(String::new, |path| {
        format!("{} for ", render::path(analysis, path))
    });
    let self_ty = render::ty(analysis, decl.self_ty, 0);
    let mut children = vec![type_node(analysis, layout, decl.self_ty, depth + 1)];
    for member in &decl.members {
        children.push(fn_node(analysis, layout, member, depth + 1));
    }
    let label = format!("impl {trait_part}{self_ty}");
    node("ImplDecl", label, Some(decl.span), children, layout)
}

fn mod_node(
    analysis: &Analysis,
    layout: &SourceLayout,
    decl: &vela_ast::ModDecl,
    depth: u32,
) -> Value {
    let children = decl
        .items
        .iter()
        .map(|item| item_node(analysis, layout, item, depth + 1))
        .collect();
    let file = decl.file.map_or_else(String::new, |file| {
        format!(" ({})", render::sym(analysis, file))
    });
    let label = format!("mod {}{file}", render::sym(analysis, decl.name));
    node("ModDecl", label, Some(decl.span), children, layout)
}

fn use_node(analysis: &Analysis, layout: &SourceLayout, decl: &vela_ast::UseDecl) -> Value {
    let base = render::path(analysis, &decl.prefix);
    let items = decl
        .items
        .iter()
        .map(|item| render::sym(analysis, item.name))
        .collect::<Vec<_>>()
        .join(", ");
    let label = if base.is_empty() {
        items
    } else {
        format!("{base}.{{ {items} }}")
    };
    node("UseDecl", label, Some(decl.span), Vec::new(), layout)
}

fn fn_node(
    analysis: &Analysis,
    layout: &SourceLayout,
    decl: &vela_ast::FnDecl,
    depth: u32,
) -> Value {
    let mut children = Vec::new();
    if !decl.type_params.is_empty() {
        let types = decl
            .type_params
            .iter()
            .map(|&symbol| render::sym(analysis, symbol))
            .collect::<Vec<_>>()
            .join(", ");
        children.push(node(
            "TypeParams",
            format!("<{types}>"),
            None,
            Vec::new(),
            layout,
        ));
    }
    children.push(node(
        "Params",
        params_label(analysis, &decl.params),
        None,
        Vec::new(),
        layout,
    ));
    if let Some(ret) = decl.ret {
        children.push(type_node(analysis, layout, ret, depth + 1));
    }
    if let Some(body) = decl.body {
        children.push(slot(
            "body",
            expr_node(analysis, layout, body, depth + 1),
            layout,
        ));
    }
    let label = format!("fn {}", render::sym(analysis, decl.name));
    node("FnDecl", label, Some(decl.span), children, layout)
}

fn data_node(analysis: &Analysis, layout: &SourceLayout, decl: &DataDecl, depth: u32) -> Value {
    let children = match &decl.kind {
        DataKind::Record(fields) => fields
            .iter()
            .map(|field| {
                let ty = render::ty(analysis, field.ty, 0);
                let label = format!("{}: {ty}", render::sym(analysis, field.name));
                node("Field", label, Some(field.span), Vec::new(), layout)
            })
            .collect(),
        DataKind::Tuple(types) => types
            .iter()
            .enumerate()
            .map(|(index, &ty)| {
                let label = format!("{index}: {}", render::ty(analysis, ty, 0));
                node("Field", label, None, Vec::new(), layout)
            })
            .collect(),
        DataKind::Variant(variants) => variants
            .iter()
            .map(|variant| {
                let label = variant_label(analysis, variant, depth);
                node("Variant", label, Some(variant.span), Vec::new(), layout)
            })
            .collect(),
    };
    let label = format!("data {}", render::sym(analysis, decl.name));
    node("DataDecl", label, Some(decl.span), children, layout)
}

fn variant_label(
    analysis: &Analysis,
    variant: &vela_ast::VariantField<TypeExprId>,
    _depth: u32,
) -> String {
    let name = render::sym(analysis, variant.name);
    if variant.payload.is_empty() {
        return name.to_owned();
    }
    let payload = variant
        .payload
        .iter()
        .map(|&ty| render::ty(analysis, ty, 0))
        .collect::<Vec<_>>()
        .join(", ");
    format!("{name}({payload})")
}

fn alias_node(analysis: &Analysis, layout: &SourceLayout, decl: &AliasDecl, depth: u32) -> Value {
    let children = vec![type_node(analysis, layout, decl.ty, depth + 1)];
    let label = format!("alias {}", render::sym(analysis, decl.name));
    node("AliasDecl", label, Some(decl.span), children, layout)
}

fn trait_node(analysis: &Analysis, layout: &SourceLayout, decl: &TraitDecl) -> Value {
    let children = decl
        .members
        .iter()
        .map(|member| {
            let ty = render::ty(analysis, member.ty, 0);
            let label = format!("{}: {ty}", render::sym(analysis, member.name));
            node("Member", label, Some(member.span), Vec::new(), layout)
        })
        .collect();
    let label = format!("trait {}", render::sym(analysis, decl.name));
    node("TraitDecl", label, Some(decl.span), children, layout)
}

fn params_label(analysis: &Analysis, params: &[Param]) -> String {
    params
        .iter()
        .map(|param| {
            let name = render::sym(analysis, param.name);
            match param.ty {
                Some(ty) => format!("{name}: {}", render::ty(analysis, ty, 0)),
                None => name.to_owned(),
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn type_node(analysis: &Analysis, layout: &SourceLayout, id: TypeExprId, _depth: u32) -> Value {
    let span = analysis.enforest.unit.ty(id).span();
    let label = render::ty(analysis, id, 0);
    node("Type", label, Some(span), Vec::new(), layout)
}

fn pattern_node(analysis: &Analysis, layout: &SourceLayout, id: PatId, _depth: u32) -> Value {
    let span = analysis.enforest.unit.pat(id).span();
    let label = render::pat(analysis, id, 0);
    node("Pattern", label, Some(span), Vec::new(), layout)
}

fn stmt_node(analysis: &Analysis, layout: &SourceLayout, stmt: &Stmt<ExprId>, depth: u32) -> Value {
    match stmt {
        Stmt::Bind {
            pat,
            ty,
            value,
            span,
        } => {
            let mut children = vec![slot(
                "pattern",
                pattern_node(analysis, layout, *pat, depth + 1),
                layout,
            )];
            if let Some(ty) = ty {
                children.push(slot(
                    "type",
                    type_node(analysis, layout, *ty, depth + 1),
                    layout,
                ));
            }
            children.push(slot(
                "value",
                expr_node(analysis, layout, *value, depth + 1),
                layout,
            ));
            node("Bind", String::new(), Some(*span), children, layout)
        }
        Stmt::Expr { expr, span } => {
            let children = vec![slot(
                "expr",
                expr_node(analysis, layout, *expr, depth + 1),
                layout,
            )];
            node("ExprStmt", String::new(), Some(*span), children, layout)
        }
        Stmt::Item { item, span } => {
            let children = vec![slot(
                "item",
                item_node(analysis, layout, item, depth + 1),
                layout,
            )];
            node("ItemStmt", String::new(), Some(*span), children, layout)
        }
    }
}

fn slot(role: &str, child: Value, layout: &SourceLayout) -> Value {
    node("slot", role, None, vec![child], layout)
}
