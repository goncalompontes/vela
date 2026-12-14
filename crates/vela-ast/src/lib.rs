//! Arena-backed, phase-parameterized Vela AST.
//!
//! The surface syntax is first parsed into a Shrubbery group tree and then
//! enforested into this AST by `vela-macro`. The [`Phase`] parameter models
//! Trees That Grow: phase-specific metadata lives behind associated types while
//! the recursive shapes stay shared between untyped, expanded, and typed units.

pub mod expr;
pub mod ids;
pub mod item;
pub mod ops;
pub mod pat;
pub mod phase;
pub mod ty;
pub mod unit;

pub use expr::{ExprF, ExprKind, FieldInit, MatchArm, Param, Stmt};
pub use ids::{ExprId, PatId, TypeExprId};
pub use item::{
    AliasDecl, ComptimeDecl, DataDecl, DataKind, FnDecl, Item, MacroDecl, RecordFieldDecl,
    TraitDecl, TraitMember,
};
pub use ops::{AssignOp, BinOp, Literal, UnOp};
pub use pat::{PatF, PatKind, RecordPatField};
pub use phase::{Phase, Untyped};
pub use ty::{RowField, TypeExprF, TypeExprKind, VariantField};
pub use unit::{SourceUnit, UntypedUnit};
