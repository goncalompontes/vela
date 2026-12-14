//! Top-level and nested declaration nodes.

use vela_base::{Span, Symbol};

use crate::expr::Stmt;
use crate::ids::{ExprId, TypeExprId};
use crate::ty::VariantField;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FnDecl {
    pub name: Symbol,
    pub type_params: Vec<Symbol>,
    pub params: Vec<crate::expr::Param>,
    pub ret: Option<TypeExprId>,
    pub body: Option<ExprId>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordFieldDecl {
    pub name: Symbol,
    pub ty: TypeExprId,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DataKind {
    Record(Vec<RecordFieldDecl>),
    Tuple(Vec<TypeExprId>),
    Variant(Vec<VariantField<TypeExprId>>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataDecl {
    pub name: Symbol,
    pub type_params: Vec<Symbol>,
    pub kind: DataKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AliasDecl {
    pub name: Symbol,
    pub type_params: Vec<Symbol>,
    pub ty: TypeExprId,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraitMember {
    pub name: Symbol,
    pub ty: TypeExprId,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraitDecl {
    pub name: Symbol,
    pub members: Vec<TraitMember>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacroDecl {
    pub name: Symbol,
    pub space: Symbol,
    pub param_count: usize,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComptimeDecl {
    pub name: Symbol,
    pub body: Option<ExprId>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    Fn(FnDecl),
    Data(DataDecl),
    Alias(AliasDecl),
    Trait(TraitDecl),
    Macro(MacroDecl),
    Comptime(ComptimeDecl),
    Stmt(Stmt<ExprId>),
    Error { name: Option<Symbol>, span: Span },
}

impl Item {
    pub fn span(&self) -> Span {
        match self {
            Self::Fn(d) => d.span,
            Self::Data(d) => d.span,
            Self::Alias(d) => d.span,
            Self::Trait(d) => d.span,
            Self::Macro(d) => d.span,
            Self::Comptime(d) => d.span,
            Self::Stmt(stmt) => stmt.span(),
            Self::Error { span, .. } => *span,
        }
    }
}

impl<A> Stmt<A> {
    pub fn span(&self) -> Span {
        match self {
            Self::Bind { span, .. } | Self::Expr { span, .. } | Self::Item { span, .. } => *span,
        }
    }
}
