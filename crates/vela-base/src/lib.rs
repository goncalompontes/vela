//! Shared foundational types for the Vela compiler:
//! - Strongly-typed indices, `IndexVec`, and `Arena`
//! - String interning (`Symbol`, `Label`)
//! - Source `Span`, `FileId`, and `DiagSink`
//! - Arena-backed recursion schemes (`Functor`, `cata`, `ana`, `hylo`)

pub mod diag;
pub mod index;
pub mod intern;
pub mod scheme;
pub mod span;

pub use diag::{Diag, DiagSink, LabelSpan, Severity};
pub use index::{Arena, Idx, IndexVec};
pub use intern::{Interner, Label, Symbol};
pub use scheme::{Functor, ana, cata, hylo};
pub use span::{ExpansionId, FileId, Span};
