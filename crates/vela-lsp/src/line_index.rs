//! Byte-offset to LSP line/UTF-16 column mapping.

use tower_lsp::lsp_types::{Position, Range};
use vela_base::Span;

pub(crate) struct LineIndex {
    line_starts: Vec<u32>,
}

impl LineIndex {
    pub(crate) fn new(src: &str) -> Self {
        let line_starts = std::iter::once(0)
            .chain(
                src.bytes()
                    .enumerate()
                    .filter(|(_, byte)| *byte == b'\n')
                    .map(|(i, _)| (i + 1) as u32),
            )
            .collect();
        Self { line_starts }
    }

    pub(crate) fn position(&self, src: &str, offset: u32) -> Position {
        let offset = (offset as usize).min(src.len());
        let line = self
            .line_starts
            .partition_point(|&start| (start as usize) <= offset)
            .saturating_sub(1);
        let line_start = self.line_starts[line] as usize;
        let col = src
            .get(line_start..offset)
            .map_or(0, |text| text.encode_utf16().count());
        Position::new(line as u32, col as u32)
    }

    pub(crate) fn range(&self, src: &str, span: Span) -> Range {
        Range::new(self.position(src, span.start), self.position(src, span.end))
    }
}
