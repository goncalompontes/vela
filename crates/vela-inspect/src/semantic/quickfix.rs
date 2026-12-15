//! Lightweight quick-fix edit helpers.

use vela_ast::ExprKind;
use vela_base::{FileId, Span};

use crate::pipeline::Analysis;

#[derive(Debug, Clone)]
pub struct Replacement {
    pub span: Span,
    pub text: String,
    pub title: String,
}

pub fn non_exhaustive_match_fix(analysis: &Analysis, diagnostic: Span) -> Option<Replacement> {
    let (id, expr) = analysis
        .enforest
        .unit
        .exprs
        .iter()
        .filter(|(_, expr)| {
            matches!(expr.kind, ExprKind::Match { .. })
                && expr.span().start <= diagnostic.start
                && diagnostic.end <= expr.span().end
        })
        .min_by_key(|(_, expr)| expr.span().end - expr.span().start)?;
    let span = expr.span();
    let source = &analysis.source;
    let close = span.end.checked_sub(1)? as usize;
    if source.as_bytes().get(close) != Some(&b'}') {
        return None;
    }
    let line_start = source[..close].rfind('\n').map_or(0, |index| index + 1);
    let indent = source[line_start..close].trim_end();
    let arm_indent = format!("{indent}    ");
    let text = format!("\n{arm_indent}_ => {{ panic(\"unreachable\") }}\n{indent}");
    let _ = id;
    Some(Replacement {
        span: Span::new(FileId(0), close as u32, close as u32),
        text,
        title: "Add wildcard match arm".to_owned(),
    })
}
