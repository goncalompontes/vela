//! Hover, go-to-definition, and completion helpers.

use vela_ast::{ExprId, ExprKind};
use vela_base::{Span, Symbol};
use vela_lexer::{Token, TokenKind};

use super::decls::{self, DeclEntry, DeclMember};
use super::highlights::{is_builtin_type, is_keyword};
use super::{CompletionCandidate, CompletionKind, HoverInfo};
use crate::layout::SourceLayout;
use crate::pipeline::Analysis;

pub(super) fn hover(analysis: &Analysis, offset: u32) -> Option<HoverInfo> {
    let token = token_at(analysis, offset)?;
    let TokenKind::Ident(symbol) = token.kind else {
        return None;
    };
    let layout = SourceLayout::new(&analysis.source);
    let entries = decls::collect(analysis);
    if let Some(info) = binding_hover(analysis, token.span, &layout) {
        return Some(info);
    }
    if let Some(entry) = entries
        .iter()
        .find(|entry| same_span(entry.selection_span, token.span))
    {
        return Some(decl_hover(entry, token.span, &layout));
    }
    if let Some(member) = find_member(&entries, token.span, symbol) {
        return Some(member_hover(member, token.span, &layout));
    }
    if let Some(entry) = entries.iter().find(|entry| entry.symbol == symbol) {
        return Some(decl_hover(entry, token.span, &layout));
    }
    if let Some(entry) = entries
        .iter()
        .find(|entry| entry.members.iter().any(|member| member.symbol == symbol))
    {
        let member = entry
            .members
            .iter()
            .find(|member| member.symbol == symbol)
            .expect("member exists");
        return Some(member_hover(member, token.span, &layout));
    }
    let text = analysis.interner.resolve(symbol);
    if is_builtin_type(text) {
        return Some(HoverInfo {
            span: token.span,
            markdown: format!("```vela\n{text}\n```\nbuiltin type"),
            definition: None,
        });
    }
    if is_keyword(text) {
        return Some(HoverInfo {
            span: token.span,
            markdown: format!("```vela\n{text}\n```\nkeyword"),
            definition: None,
        });
    }
    None
}

pub(super) fn definition(analysis: &Analysis, offset: u32) -> Option<Span> {
    let token = token_at(analysis, offset)?;
    let TokenKind::Ident(symbol) = token.kind else {
        return None;
    };
    if let Some(binding) = binder_at(analysis, token.span) {
        return Some(binding.span);
    }
    if let Some(binding) = resolved_binding(analysis, token.span) {
        return Some(binding.span);
    }
    let entries = decls::collect(analysis);
    if let Some(entry) = entries
        .iter()
        .find(|entry| same_span(entry.selection_span, token.span))
    {
        return Some(entry.selection_span);
    }
    if let Some(member) = find_member(&entries, token.span, symbol) {
        return Some(member.selection_span);
    }
    if let Some(entry) = entries.iter().find(|entry| entry.symbol == symbol) {
        return Some(entry.selection_span);
    }
    entries
        .iter()
        .flat_map(|entry| &entry.members)
        .find(|member| member.symbol == symbol)
        .map(|member| member.selection_span)
}

pub(super) fn completions(analysis: &Analysis, offset: u32) -> Vec<CompletionCandidate> {
    if let Some(members) = super::members::member_completions(analysis, offset) {
        return members;
    }
    let prefix = identifier_prefix(analysis, offset);
    let mut candidates = Vec::new();
    add_keywords(&mut candidates);
    add_builtin_types(&mut candidates);
    add_declarations(analysis, &mut candidates);
    add_bindings(analysis, &mut candidates);
    let mut seen = std::collections::HashSet::new();
    let mut filtered: Vec<CompletionCandidate> = candidates
        .into_iter()
        .filter(|candidate| candidate.label.starts_with(&prefix))
        .filter(|candidate| seen.insert(candidate.label.clone()))
        .collect();
    filtered.sort_by(|left, right| left.label.cmp(&right.label));
    filtered
}

fn add_keywords(candidates: &mut Vec<CompletionCandidate>) {
    for keyword in [
        "fn", "data", "alias", "trait", "macro", "comptime", "if", "else", "match", "return",
        "true", "false",
    ] {
        candidates.push(CompletionCandidate {
            label: keyword.to_owned(),
            kind: CompletionKind::Keyword,
            detail: Some("keyword".to_owned()),
        });
    }
}

fn add_builtin_types(candidates: &mut Vec<CompletionCandidate>) {
    for ty in [
        "i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "f32", "f64", "bool", "char", "str",
        "String",
    ] {
        candidates.push(CompletionCandidate {
            label: ty.to_owned(),
            kind: CompletionKind::Type,
            detail: Some("builtin type".to_owned()),
        });
    }
}

fn add_declarations(analysis: &Analysis, candidates: &mut Vec<CompletionCandidate>) {
    for entry in decls::collect(analysis) {
        let kind = match entry.kind {
            super::SymbolCategory::Function | super::SymbolCategory::Comptime => {
                CompletionKind::Function
            }
            super::SymbolCategory::Macro => CompletionKind::Macro,
            _ => CompletionKind::Type,
        };
        candidates.push(CompletionCandidate {
            label: entry.name,
            kind,
            detail: Some(entry.detail),
        });
    }
}

fn add_bindings(analysis: &Analysis, candidates: &mut Vec<CompletionCandidate>) {
    for binding in &analysis.enforest.bindings {
        candidates.push(CompletionCandidate {
            label: analysis.interner.resolve(binding.name).to_owned(),
            kind: CompletionKind::Variable,
            detail: Some("variable".to_owned()),
        });
    }
}

pub(super) fn identifier_prefix(analysis: &Analysis, offset: u32) -> String {
    let source = &analysis.source;
    let mut end = (offset as usize).min(source.len());
    while end > 0 && !source.is_char_boundary(end) {
        end -= 1;
    }
    let mut start = end;
    while start > 0 {
        let Some(ch) = source[..start].chars().next_back() else {
            break;
        };
        if ch.is_alphanumeric() || ch == '_' {
            start -= ch.len_utf8();
        } else {
            break;
        }
    }
    source[start..end].to_owned()
}

pub(super) fn token_at(analysis: &Analysis, offset: u32) -> Option<Token> {
    let skip = |token: &Token| {
        matches!(
            token.kind,
            TokenKind::Eof | TokenKind::Newline | TokenKind::Error
        )
    };
    analysis
        .tokens
        .iter()
        .find(|token| !skip(token) && token.span.start <= offset && offset < token.span.end)
        .or_else(|| {
            analysis
                .tokens
                .iter()
                .find(|token| !skip(token) && token.span.end == offset)
        })
        .copied()
}

pub(super) fn same_span(left: Span, right: Span) -> bool {
    left.start == right.start && left.end == right.end
}

pub(super) fn binder_at(analysis: &Analysis, span: Span) -> Option<&vela_macro::BindingInfo> {
    analysis
        .enforest
        .bindings
        .iter()
        .find(|binding| same_span(binding.span, span))
}

pub(super) fn resolved_binding(
    analysis: &Analysis,
    span: Span,
) -> Option<&vela_macro::BindingInfo> {
    let (id, _) = ident_expr_at(analysis, span)?;
    let binding_id = analysis.enforest.resolutions.get(&id).copied().flatten()?;
    analysis
        .enforest
        .bindings
        .iter()
        .find(|binding| binding.id == binding_id)
}

pub(super) fn ident_expr_at(analysis: &Analysis, span: Span) -> Option<(ExprId, Symbol)> {
    analysis.enforest.unit.exprs.iter().find_map(|(id, expr)| {
        let ExprKind::Ident {
            name,
            span: expr_span,
        } = &expr.kind
        else {
            return None;
        };
        same_span(*expr_span, span).then_some((id, *name))
    })
}

fn binding_hover(analysis: &Analysis, span: Span, layout: &SourceLayout) -> Option<HoverInfo> {
    let binding = binder_at(analysis, span).or_else(|| resolved_binding(analysis, span))?;
    let name = analysis.interner.resolve(binding.name);
    let scopes = binding
        .scopes
        .iter()
        .map(|scope| format!("#{}", scope.0))
        .collect::<Vec<_>>()
        .join(", ");
    let (line, column) = layout.line_col(binding.span.start);
    Some(HoverInfo {
        span,
        markdown: format!(
            "```vela\n{name}\n```\nvariable binding · scopes: {scopes} · defined at {line}:{column}"
        ),
        definition: Some(binding.span),
    })
}

fn decl_hover(entry: &DeclEntry, span: Span, layout: &SourceLayout) -> HoverInfo {
    let (line, column) = layout.line_col(entry.selection_span.start);
    HoverInfo {
        span,
        markdown: format!(
            "```vela\n{}\n```\n{} · declared at line {line}:{column}",
            entry.detail,
            entry.kind.name()
        ),
        definition: Some(entry.selection_span),
    }
}

fn member_hover(member: &DeclMember, span: Span, layout: &SourceLayout) -> HoverInfo {
    let (line, column) = layout.line_col(member.selection_span.start);
    HoverInfo {
        span,
        markdown: format!(
            "```vela\n{}\n```\n{} · declared at line {line}:{column}",
            member.detail,
            member.kind.name()
        ),
        definition: Some(member.selection_span),
    }
}

fn find_member(entries: &[DeclEntry], span: Span, symbol: Symbol) -> Option<&DeclMember> {
    entries
        .iter()
        .flat_map(|entry| &entry.members)
        .find(|member| same_span(member.selection_span, span) || member.symbol == symbol)
}
