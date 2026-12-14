//! Compiler inspection pipeline and renderers used by `velac` and the
//! interactive playground.

mod dot;
mod json;
mod layout;
mod pipeline;
mod render;
mod samples;
pub mod semantic;
mod text;
mod tokens;

#[cfg(test)]
mod tests;

pub use layout::SourceLayout;
pub use pipeline::Analysis;
pub use samples::{SAMPLES, Sample};
pub use semantic::{
    CompletionCandidate, CompletionKind, Highlight, HighlightKind, HoverInfo, SymbolCategory,
    SymbolInfo,
};
pub use tokens::{token_kind_name, token_text};
