use std::fmt::Write;

use crate::layout::SourceLayout;
use crate::pipeline::Analysis;
use crate::tokens::{token_kind_name, token_text};

pub fn tokens(analysis: &Analysis) -> String {
    let layout = SourceLayout::new(&analysis.source);
    let mut out = String::new();
    writeln!(out, "{:<16} {:<24} {:<12} POS", "KIND", "TEXT", "SPAN").expect("write to String");
    for token in &analysis.tokens {
        let (line, column) = layout.line_col(token.span.start);
        let text = display_text(&token_text(token, &analysis.source));
        writeln!(
            out,
            "{:<16} {:<24} {:>5}..{:<5} {}:{}",
            token_kind_name(token.kind),
            text,
            token.span.start,
            token.span.end,
            line,
            column
        )
        .expect("write to String");
    }
    out
}

fn display_text(text: &str) -> String {
    let escaped = text.replace('\n', "\\n").replace('\t', "\\t");
    if escaped.chars().count() <= 24 {
        return escaped;
    }
    let truncated: String = escaped.chars().take(23).collect();
    format!("{truncated}…")
}
