//! Arena-backed, phase-parameterized Vela AST.
//!
//! The surface syntax is first parsed into a [`vela_shrubbery`] group tree and
//! then enforested into this AST by `vela-macro`. The [`Phase`] parameter models
//! Trees That Grow: phase-specific metadata lives behind associated types while
//! the recursive shapes stay shared between untyped, expanded, and typed units.

pub mod expr;
mod expr_map;
pub mod ids;
pub mod item;
pub mod ops;
pub mod pat;
pub mod path;
pub mod phase;
pub mod ty;
pub mod unit;

pub use expr::{ExprF, ExprKind, FieldInit, MatchArm, Param, Stmt};
pub use ids::{ExprId, PatId, TypeExprId};
pub use item::{
    AliasDecl, Attribute, ComptimeDecl, DataDecl, DataKind, FnDecl, ImplDecl, Item, MacroDecl,
    ModDecl, RecordFieldDecl, TraitDecl, TraitMember, UseDecl, UseItem, WhereBound,
};
pub use ops::{AssignOp, BinOp, Literal, UnOp};
pub use pat::{PatF, PatKind, RecordPatField};
pub use path::Path;
pub use phase::{Phase, Untyped};
pub use ty::{RefKind, RowField, TypeExprF, TypeExprKind, VariantField};
pub use unit::{SourceUnit, UntypedUnit};
