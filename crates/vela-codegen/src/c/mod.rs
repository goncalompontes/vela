//! C11 bootstrap backend.

mod drop;
mod emit;
mod expr;
mod runtime;
mod type_key;
mod types;

pub use emit::CBootstrapBackend;
