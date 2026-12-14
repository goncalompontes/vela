//! Vela Tier 1 syntax: Pratt-style enforestation, binding spaces, hygienic
//! macro expansion, and lowering from the Shrubbery tree to the AST.
//!
//! Macros are ordinary static declarations in a lexical binding-space namespace:
//! `name :: macro [expr|pat|type] (params) { template }`. They share the
//! namespace mechanism with functions, types, and traits and are looked up by
//! name/space/scope-set, not substituted as text.

pub mod enforest;
pub mod scope;
pub mod template;

pub use enforest::{BindingId, BindingInfo, EnforestOutput, enforest};
pub use scope::{BindingSpace, ScopeId, ScopeSet};
pub use template::{MacroId, MacroParam, ParamKind};

#[cfg(test)]
mod tests;
