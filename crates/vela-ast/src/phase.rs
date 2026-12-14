//! Compilation phase markers (Trees That Grow).

/// Compilation phase marker. Each phase can attach its own metadata to
/// expression, pattern, and type-expression nodes without changing the
/// recursive node shapes.
pub trait Phase: std::fmt::Debug + Clone + Copy + PartialEq + Eq + 'static {
    type ExprInfo: std::fmt::Debug + Clone + PartialEq + Eq + Default;
    type PatInfo: std::fmt::Debug + Clone + PartialEq + Eq + Default;
    type TypeInfo: std::fmt::Debug + Clone + PartialEq + Eq + Default;
}

/// Enforested surface AST, before name/type resolution and staging.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Untyped;

impl Phase for Untyped {
    type ExprInfo = ();
    type PatInfo = ();
    type TypeInfo = ();
}
