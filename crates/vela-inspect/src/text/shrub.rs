use std::fmt::Write;

use vela_base::Span;
use vela_shrubbery::{Delimiter, Group, ShrubF, ShrubId};

use crate::layout::SourceLayout;
use crate::pipeline::Analysis;
use crate::tokens::{token_kind_name, token_text};

pub fn shrub(analysis: &Analysis) -> String {
    let layout = SourceLayout::new(&analysis.source);
    let mut printer = ShrubPrinter {
        analysis,
        layout,
        out: String::new(),
    };
    let count = analysis.shrub.top_groups.len();
    writeln!(printer.out, "Shrubbery ({count} top-level groups)").expect("write to String");
    for (index, group) in analysis.shrub.top_groups.iter().enumerate() {
        printer.group(index, group, 1);
    }
    printer.out
}

struct ShrubPrinter<'a> {
    analysis: &'a Analysis,
    layout: SourceLayout<'a>,
    out: String,
}

impl ShrubPrinter<'_> {
    fn indent(&mut self, depth: usize) {
        for _ in 0..depth {
            self.out.push_str("  ");
        }
    }

    fn span(&self, span: Span) -> String {
        let (line, column) = self.layout.line_col(span.start);
        let (end_line, end_column) = self.layout.line_col(span.end);
        format!("{line}:{column}..{end_line}:{end_column}")
    }

    fn group(&mut self, index: usize, group: &Group<ShrubId>, depth: usize) {
        let span = self.span(group.span);
        self.indent(depth);
        writeln!(self.out, "group {index} [{span}]").expect("write to String");
        for &id in &group.items {
            self.node(id, depth + 1);
        }
    }

    fn node(&mut self, id: ShrubId, depth: usize) {
        let shrub = self.analysis.shrub.arena[id].clone();
        match shrub {
            ShrubF::Atom(token) => {
                let kind = token_kind_name(token.kind);
                let text = token_text(&token, &self.analysis.source);
                let span = self.span(token.span);
                self.indent(depth);
                writeln!(self.out, "atom {kind} {text:?} [{span}]").expect("write to String");
            }
            ShrubF::Error(span) => {
                let span = self.span(span);
                self.indent(depth);
                writeln!(self.out, "error [{span}]").expect("write to String");
            }
            ShrubF::Delimited {
                delim,
                groups,
                span,
            } => {
                let label = delimiter_name(delim);
                let span = self.span(span);
                self.indent(depth);
                writeln!(self.out, "delimited {label} [{span}]").expect("write to String");
                for (index, group) in groups.iter().enumerate() {
                    self.group(index, group, depth + 1);
                }
            }
        }
    }
}

fn delimiter_name(delim: Delimiter) -> &'static str {
    match delim {
        Delimiter::Paren => "Paren",
        Delimiter::Bracket => "Bracket",
        Delimiter::Brace => "Brace",
        Delimiter::RecordBrace => "RecordBrace",
    }
}
