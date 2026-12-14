use std::fmt::Write;

use vela_base::{Span, Symbol};

use crate::layout::SourceLayout;
use crate::pipeline::Analysis;
use crate::render;

mod expr;
mod items;

pub fn ast(analysis: &Analysis) -> String {
    let layout = SourceLayout::new(&analysis.source);
    let mut printer = AstPrinter {
        analysis,
        layout,
        out: String::new(),
    };
    printer.unit();
    printer.out
}

struct AstPrinter<'a> {
    analysis: &'a Analysis,
    layout: SourceLayout<'a>,
    out: String,
}

impl<'a> AstPrinter<'a> {
    fn indent(&mut self, depth: usize) {
        for _ in 0..depth {
            self.out.push_str("  ");
        }
    }

    fn line(&mut self, depth: usize, text: &str) {
        self.indent(depth);
        self.out.push_str(text);
        self.out.push('\n');
    }

    fn line_fmt(&mut self, depth: usize, args: std::fmt::Arguments<'_>) {
        self.indent(depth);
        writeln!(self.out, "{args}").expect("write to String");
    }

    fn sym(&self, symbol: Symbol) -> &'a str {
        render::sym(self.analysis, symbol)
    }

    fn span_str(&self, span: Span) -> String {
        let (line, column) = self.layout.line_col(span.start);
        let (end_line, end_column) = self.layout.line_col(span.end);
        format!("@{line}:{column}..{end_line}:{end_column}")
    }

    fn unit(&mut self) {
        let unit = &self.analysis.enforest.unit;
        let header = format!(
            "SourceUnit ({} items, {} exprs, {} pats, {} types)",
            unit.items.len(),
            unit.exprs.len(),
            unit.pats.len(),
            unit.types.len()
        );
        let items = unit.items.clone();
        self.line(0, &header);
        for (index, item) in items.iter().enumerate() {
            self.item(Some(index), item, 1);
        }
    }
}
