//! Module/item paths such as `math::geometry::Point` or `Enum::Variant`.

use vela_base::{Span, Symbol};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Path {
    pub segments: Vec<Symbol>,
    pub span: Span,
}

impl Path {
    pub fn new(segments: Vec<Symbol>, span: Span) -> Self {
        Self { segments, span }
    }

    pub fn single(name: Symbol, span: Span) -> Self {
        Self {
            segments: vec![name],
            span,
        }
    }

    pub fn last(&self) -> Option<Symbol> {
        self.segments.last().copied()
    }

    pub fn is_single(&self) -> bool {
        self.segments.len() == 1
    }
}
