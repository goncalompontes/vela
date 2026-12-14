//! Declaration summaries shared by hover, symbols, and highlighting.

use vela_ast::{DataKind, FnDecl, Item, Stmt, TypeExprId};
use vela_base::{Span, Symbol};
use vela_lexer::TokenKind;

use super::SymbolCategory;
use crate::pipeline::Analysis;
use crate::render;

pub(super) struct DeclMember {
    pub name: String,
    pub symbol: Symbol,
    pub detail: String,
    pub kind: SymbolCategory,
    pub span: Span,
    pub selection_span: Span,
}

pub(super) struct DeclEntry {
    pub name: String,
    pub symbol: Symbol,
    pub detail: String,
    pub kind: SymbolCategory,
    pub span: Span,
    pub selection_span: Span,
    pub members: Vec<DeclMember>,
}

pub(super) fn collect(analysis: &Analysis) -> Vec<DeclEntry> {
    let mut entries = Vec::new();
    for item in &analysis.enforest.unit.items {
        collect_item(analysis, item, &mut entries);
    }
    entries
}

fn collect_item(analysis: &Analysis, item: &Item, entries: &mut Vec<DeclEntry>) {
    match item {
        Item::Fn(decl) => entries.push(fn_entry(analysis, decl)),
        Item::Data(decl) => entries.push(data_entry(analysis, decl)),
        Item::Alias(decl) => entries.push(DeclEntry {
            name: render::sym(analysis, decl.name).to_owned(),
            symbol: decl.name,
            detail: format!(
                "alias {}{} = {}",
                render::sym(analysis, decl.name),
                type_params(analysis, &decl.type_params),
                render::ty(analysis, decl.ty, 0)
            ),
            kind: SymbolCategory::Alias,
            span: decl.span,
            selection_span: name_span(analysis, decl.span, decl.name),
            members: Vec::new(),
        }),
        Item::Trait(decl) => entries.push(trait_entry(analysis, decl)),
        Item::Macro(decl) => entries.push(DeclEntry {
            name: render::sym(analysis, decl.name).to_owned(),
            symbol: decl.name,
            detail: format!(
                "macro {} [{}] ({} params)",
                render::sym(analysis, decl.name),
                render::sym(analysis, decl.space),
                decl.param_count
            ),
            kind: SymbolCategory::Macro,
            span: decl.span,
            selection_span: name_span(analysis, decl.span, decl.name),
            members: Vec::new(),
        }),
        Item::Comptime(decl) => entries.push(DeclEntry {
            name: render::sym(analysis, decl.name).to_owned(),
            symbol: decl.name,
            detail: format!("comptime {}", render::sym(analysis, decl.name)),
            kind: SymbolCategory::Comptime,
            span: decl.span,
            selection_span: name_span(analysis, decl.span, decl.name),
            members: Vec::new(),
        }),
        Item::Stmt(Stmt::Item { item, .. }) => collect_item(analysis, item, entries),
        Item::Mod(decl) => {
            for nested in &decl.items {
                collect_item(analysis, nested, entries);
            }
        }
        Item::Impl(_) | Item::Use(_) | Item::Stmt(_) | Item::Error { .. } => {}
    }
}

fn fn_entry(analysis: &Analysis, decl: &FnDecl) -> DeclEntry {
    let name = render::sym(analysis, decl.name).to_owned();
    let params = decl
        .params
        .iter()
        .map(|param| {
            let param_name = render::sym(analysis, param.name);
            match param.ty {
                Some(ty) => format!("{param_name}: {}", render::ty(analysis, ty, 0)),
                None => param_name.to_owned(),
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    let ret = decl.ret.map_or_else(String::new, |ty| {
        format!(" -> {}", render::ty(analysis, ty, 0))
    });
    DeclEntry {
        detail: format!(
            "fn {name}{}({params}){ret}",
            type_params(analysis, &decl.type_params)
        ),
        name,
        symbol: decl.name,
        kind: SymbolCategory::Function,
        span: decl.span,
        selection_span: name_span(analysis, decl.span, decl.name),
        members: Vec::new(),
    }
}

fn data_entry(analysis: &Analysis, decl: &vela_ast::DataDecl) -> DeclEntry {
    let name = render::sym(analysis, decl.name).to_owned();
    let (suffix, members) = match &decl.kind {
        DataKind::Record(fields) => record_members(analysis, fields),
        DataKind::Tuple(types) => {
            let parts = types
                .iter()
                .map(|&ty| render::ty(analysis, ty, 0))
                .collect::<Vec<_>>()
                .join(", ");
            (format!("({parts})"), Vec::new())
        }
        DataKind::Variant(variants) => variant_members(analysis, variants),
    };
    DeclEntry {
        detail: format!(
            "data {name}{}{suffix}",
            type_params(analysis, &decl.type_params)
        ),
        name,
        symbol: decl.name,
        kind: SymbolCategory::Data,
        span: decl.span,
        selection_span: name_span(analysis, decl.span, decl.name),
        members,
    }
}

fn record_members(
    analysis: &Analysis,
    fields: &[vela_ast::RecordFieldDecl],
) -> (String, Vec<DeclMember>) {
    let mut parts = Vec::new();
    let mut members = Vec::new();
    for field in fields {
        let field_name = render::sym(analysis, field.name).to_owned();
        let ty = render::ty(analysis, field.ty, 0);
        parts.push(format!("{field_name}: {ty}"));
        members.push(DeclMember {
            detail: format!("{field_name}: {ty}"),
            selection_span: name_span(analysis, field.span, field.name),
            name: field_name,
            symbol: field.name,
            kind: SymbolCategory::Field,
            span: field.span,
        });
    }
    (format!(" {{ {} }}", parts.join(", ")), members)
}

fn variant_members(
    analysis: &Analysis,
    variants: &[vela_ast::VariantField<TypeExprId>],
) -> (String, Vec<DeclMember>) {
    let mut parts = Vec::new();
    let mut members = Vec::new();
    for variant in variants {
        let variant_name = render::sym(analysis, variant.name).to_owned();
        let payload = variant
            .payload
            .iter()
            .map(|&ty| render::ty(analysis, ty, 0))
            .collect::<Vec<_>>()
            .join(", ");
        let detail = if payload.is_empty() {
            variant_name.clone()
        } else {
            format!("{variant_name}({payload})")
        };
        parts.push(detail.clone());
        members.push(DeclMember {
            name: variant_name,
            symbol: variant.name,
            detail,
            kind: SymbolCategory::Variant,
            selection_span: name_span(analysis, variant.span, variant.name),
            span: variant.span,
        });
    }
    (format!(" [ {} ]", parts.join(" | ")), members)
}

fn trait_entry(analysis: &Analysis, decl: &vela_ast::TraitDecl) -> DeclEntry {
    let name = render::sym(analysis, decl.name).to_owned();
    let mut parts = Vec::new();
    let mut members = Vec::new();
    for member in &decl.members {
        let member_name = render::sym(analysis, member.name).to_owned();
        let ty = render::ty(analysis, member.ty, 0);
        parts.push(format!("{member_name}: {ty}"));
        members.push(DeclMember {
            name: member_name.clone(),
            symbol: member.name,
            detail: format!("{member_name}: {ty}"),
            kind: SymbolCategory::Method,
            span: member.span,
            selection_span: name_span(analysis, member.span, member.name),
        });
    }
    DeclEntry {
        detail: format!("trait {name} {{ {} }}", parts.join(", ")),
        name,
        symbol: decl.name,
        kind: SymbolCategory::Trait,
        span: decl.span,
        selection_span: name_span(analysis, decl.span, decl.name),
        members,
    }
}

fn type_params(analysis: &Analysis, params: &[Symbol]) -> String {
    if params.is_empty() {
        return String::new();
    }
    let names = params
        .iter()
        .map(|&symbol| render::sym(analysis, symbol))
        .collect::<Vec<_>>()
        .join(", ");
    format!("<{names}>")
}

pub(super) fn name_span(analysis: &Analysis, span: Span, symbol: Symbol) -> Span {
    analysis
        .tokens
        .iter()
        .find(|token| {
            token.span.start >= span.start
                && token.span.end <= span.end
                && matches!(token.kind, TokenKind::Ident(found) if found == symbol)
        })
        .map_or(span, |token| token.span)
}
