//! Shared semantic analysis for `vela-lsp` and the playground.

mod ast_walk;
mod comments;
mod decls;
mod format;
mod highlights;
mod members;
mod nav;
mod quickfix;
mod references;
mod signature;
mod symbols;
mod typed;

use vela_base::Span;

use crate::pipeline::Analysis;

pub use format::format_source;
pub use highlights::highlights;
pub use quickfix::{Replacement, non_exhaustive_match_fix};
pub use references::{
    DefinitionLocation, Reference, definition_location, prepare_rename, references,
};
pub use signature::{SignatureInfo, signature_at_offset};
pub use typed::{TypeHint, inlay_hints};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HighlightKind {
    Keyword,
    Type,
    Function,
    Macro,
    Variable,
    Property,
    EnumMember,
    Number,
    String,
    Operator,
    Comment,
}

impl HighlightKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Keyword => "keyword",
            Self::Type => "type",
            Self::Function => "function",
            Self::Macro => "macro",
            Self::Variable => "variable",
            Self::Property => "property",
            Self::EnumMember => "enum-member",
            Self::Number => "number",
            Self::String => "string",
            Self::Operator => "operator",
            Self::Comment => "comment",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Highlight {
    pub start: u32,
    pub end: u32,
    pub kind: HighlightKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SymbolCategory {
    Function,
    Data,
    Alias,
    Trait,
    Macro,
    Comptime,
    Field,
    Method,
    Variant,
}

impl SymbolCategory {
    pub fn name(self) -> &'static str {
        match self {
            Self::Function => "fn",
            Self::Data => "data",
            Self::Alias => "alias",
            Self::Trait => "trait",
            Self::Macro => "macro",
            Self::Comptime => "comptime",
            Self::Field => "field",
            Self::Method => "method",
            Self::Variant => "variant",
        }
    }
}

#[derive(Debug, Clone)]
pub struct HoverInfo {
    pub span: Span,
    pub markdown: String,
    pub definition: Option<Span>,
}

#[derive(Debug, Clone)]
pub struct SymbolInfo {
    pub name: String,
    pub detail: String,
    pub kind: SymbolCategory,
    pub span: Span,
    pub selection_span: Span,
    pub children: Vec<Self>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompletionKind {
    Keyword,
    Type,
    Function,
    Macro,
    Variable,
    Field,
    Method,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionCandidate {
    pub label: String,
    pub kind: CompletionKind,
    pub detail: Option<String>,
}

pub fn hover(analysis: &Analysis, offset: u32) -> Option<HoverInfo> {
    let mut info = nav::hover(analysis, offset)?;
    if let Some(ty) = typed::hover_type(analysis, offset) {
        info.markdown = format!("{}\n\n**Type:** `{ty}`", info.markdown);
    }
    Some(info)
}

pub fn definition(analysis: &Analysis, offset: u32) -> Option<Span> {
    nav::definition(analysis, offset)
}

pub fn completions(analysis: &Analysis, offset: u32) -> Vec<CompletionCandidate> {
    nav::completions(analysis, offset)
}

pub fn symbols(analysis: &Analysis) -> Vec<SymbolInfo> {
    symbols::document_symbols(analysis)
}
