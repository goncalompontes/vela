mod ast;
mod shrub;

use serde_json::{Map, Value, json};
use vela_base::{Severity, Span};

use crate::layout::SourceLayout;
use crate::pipeline::Analysis;
use crate::tokens::{token_kind_name, token_text};

pub(crate) use ast::ast_tree;
pub(crate) use shrub::shrub_tree;

pub fn analysis(analysis: &Analysis, layout: &SourceLayout) -> Value {
    let unit = &analysis.enforest.unit;
    let stats = json!({
        "tokens": analysis.tokens.len(),
        "topGroups": analysis.shrub.top_groups.len(),
        "items": unit.items.len(),
        "exprs": unit.exprs.len(),
        "pats": unit.pats.len(),
        "types": unit.types.len(),
        "bindings": analysis.enforest.bindings.len(),
        "diagnostics": analysis.diagnostics.len(),
        "errors": analysis.error_count(),
    });
    let ast = ast_tree(analysis, layout);
    let shrub = shrub_tree(analysis, layout);
    let ast_dot = crate::dot::graph("vela_ast", &ast);
    let shrub_dot = crate::dot::graph("vela_shrubbery", &shrub);
    let mir = analysis.mir_json();
    json!({
        "source": analysis.source,
        "stats": stats,
        "diagnostics": diagnostics(analysis, layout),
        "tokens": tokens(analysis, layout),
        "highlights": highlight_values(analysis, layout),
        "shrub": shrub,
        "ast": ast,
        "bindings": bindings(analysis, layout),
        "astDot": ast_dot,
        "shrubDot": shrub_dot,
        "mir": mir,
    })
}

pub(crate) fn highlight_values(analysis: &Analysis, layout: &SourceLayout) -> Vec<Value> {
    crate::semantic::highlights(analysis)
        .into_iter()
        .map(|highlight| {
            let (line, column) = layout.line_col(highlight.start);
            json!({
                "kind": highlight.kind.name(),
                "start": highlight.start,
                "end": highlight.end,
                "startUtf16": layout.utf16_offset(highlight.start),
                "endUtf16": layout.utf16_offset(highlight.end),
                "line": line,
                "column": column,
            })
        })
        .collect()
}

pub(crate) fn diagnostics(analysis: &Analysis, layout: &SourceLayout) -> Vec<Value> {
    analysis
        .diagnostics
        .iter()
        .map(|diag| {
            let (line, column) = layout.line_col(diag.primary.start);
            let (end_line, end_column) = layout.line_col(diag.primary.end);
            json!({
                "severity": severity_name(diag.severity),
                "message": diag.message,
                "start": diag.primary.start,
                "end": diag.primary.end,
                "startUtf16": layout.utf16_offset(diag.primary.start),
                "endUtf16": layout.utf16_offset(diag.primary.end),
                "line": line,
                "column": column,
                "endLine": end_line,
                "endColumn": end_column,
                "lineText": layout.line_text(line),
            })
        })
        .collect()
}

fn severity_name(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Note => "note",
    }
}

pub(crate) fn tokens(analysis: &Analysis, layout: &SourceLayout) -> Vec<Value> {
    analysis
        .tokens
        .iter()
        .map(|token| {
            let (line, column) = layout.line_col(token.span.start);
            json!({
                "kind": token_kind_name(token.kind),
                "text": token_text(token, &analysis.source),
                "start": token.span.start,
                "end": token.span.end,
                "startUtf16": layout.utf16_offset(token.span.start),
                "endUtf16": layout.utf16_offset(token.span.end),
                "line": line,
                "column": column,
            })
        })
        .collect()
}

pub(crate) fn bindings(analysis: &Analysis, layout: &SourceLayout) -> Vec<Value> {
    analysis
        .enforest
        .bindings
        .iter()
        .map(|binding| {
            let (line, column) = layout.line_col(binding.span.start);
            let scopes = binding
                .scopes
                .iter()
                .map(|scope| scope.0)
                .collect::<Vec<_>>();
            json!({
                "id": binding.id.0,
                "name": analysis.interner.resolve(binding.name),
                "scopes": scopes,
                "start": binding.span.start,
                "end": binding.span.end,
                "startUtf16": layout.utf16_offset(binding.span.start),
                "endUtf16": layout.utf16_offset(binding.span.end),
                "line": line,
                "column": column,
            })
        })
        .collect()
}

/// Builds a generic tree node consumed by the playground UI and DOT exporter.
pub(crate) fn node(
    kind: &str,
    label: impl Into<String>,
    span: Option<Span>,
    children: Vec<Value>,
    layout: &SourceLayout,
) -> Value {
    let mut object = Map::new();
    object.insert("kind".to_owned(), Value::String(kind.to_owned()));
    object.insert("label".to_owned(), Value::String(label.into()));
    if let Some(span) = span {
        let (line, column) = layout.line_col(span.start);
        let (end_line, end_column) = layout.line_col(span.end);
        object.insert("start".to_owned(), json!(span.start));
        object.insert("end".to_owned(), json!(span.end));
        object.insert(
            "startUtf16".to_owned(),
            json!(layout.utf16_offset(span.start)),
        );
        object.insert("endUtf16".to_owned(), json!(layout.utf16_offset(span.end)));
        object.insert("line".to_owned(), json!(line));
        object.insert("column".to_owned(), json!(column));
        object.insert("endLine".to_owned(), json!(end_line));
        object.insert("endColumn".to_owned(), json!(end_column));
    }
    if !children.is_empty() {
        object.insert("children".to_owned(), Value::Array(children));
    }
    Value::Object(object)
}
