//! Expression nodes and statements.

use vela_base::{Span, Symbol};

use crate::ids::{PatId, TypeExprId};
use crate::ops::{AssignOp, BinOp, Literal, UnOp};
use crate::path::Path;
use crate::phase::Phase;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldInit<A> {
    pub name: Symbol,
    pub value: A,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchArm<A> {
    pub pat: PatId,
    pub body: A,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Param {
    pub name: Symbol,
    pub ty: Option<TypeExprId>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stmt<A> {
    Bind {
        pat: PatId,
        ty: Option<TypeExprId>,
        value: A,
        span: Span,
    },
    Expr {
        expr: A,
        span: Span,
    },
    Item {
        item: Box<crate::item::Item>,
        span: Span,
    },
}

/// One-layer expression node: metadata from the active phase plus the
/// recursive [`ExprKind`] shape.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExprF<P: Phase, A> {
    pub info: P::ExprInfo,
    pub kind: ExprKind<A>,
}

impl<P: Phase, A> ExprF<P, A> {
    pub fn new(kind: ExprKind<A>) -> Self {
        Self {
            info: P::ExprInfo::default(),
            kind,
        }
    }

    pub fn span(&self) -> Span {
        self.kind.span()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExprKind<A> {
    Error {
        span: Span,
    },
    Literal {
        value: Literal,
        span: Span,
    },
    Ident {
        name: Symbol,
        span: Span,
    },
    Path {
        path: Path,
        span: Span,
    },
    Call {
        callee: A,
        args: Vec<A>,
        span: Span,
    },
    Index {
        target: A,
        index: A,
        span: Span,
    },
    Field {
        target: A,
        field: Symbol,
        span: Span,
    },
    Unary {
        op: UnOp,
        operand: A,
        span: Span,
    },
    Binary {
        op: BinOp,
        lhs: A,
        rhs: A,
        span: Span,
    },
    Borrow {
        mutable: bool,
        operand: A,
        span: Span,
    },
    Cast {
        operand: A,
        ty: TypeExprId,
        span: Span,
    },
    Assign {
        target: A,
        op: AssignOp,
        value: A,
        span: Span,
    },
    Block {
        stmts: Vec<Stmt<A>>,
        tail: Option<A>,
        span: Span,
    },
    If {
        cond: A,
        then_branch: A,
        else_branch: Option<A>,
        span: Span,
    },
    Match {
        scrutinee: A,
        arms: Vec<MatchArm<A>>,
        span: Span,
    },
    Return {
        value: Option<A>,
        span: Span,
    },
    RecordLit {
        path: Option<Path>,
        fields: Vec<FieldInit<A>>,
        span: Span,
    },
    Tuple {
        elems: Vec<A>,
        span: Span,
    },
    Array {
        elems: Vec<A>,
        span: Span,
    },
    Unit {
        span: Span,
    },
    Lambda {
        params: Vec<Param>,
        ret: Option<TypeExprId>,
        body: A,
        span: Span,
    },
    While {
        cond: A,
        body: A,
        span: Span,
    },
    Loop {
        body: A,
        span: Span,
    },
    For {
        pat: PatId,
        iter: A,
        body: A,
        span: Span,
    },
    Break {
        value: Option<A>,
        span: Span,
    },
    Continue {
        span: Span,
    },
}

impl<A> ExprKind<A> {
    pub fn span(&self) -> Span {
        match self {
            Self::Error { span }
            | Self::Literal { span, .. }
            | Self::Ident { span, .. }
            | Self::Path { span, .. }
            | Self::Call { span, .. }
            | Self::Index { span, .. }
            | Self::Field { span, .. }
            | Self::Unary { span, .. }
            | Self::Binary { span, .. }
            | Self::Borrow { span, .. }
            | Self::Cast { span, .. }
            | Self::Assign { span, .. }
            | Self::Block { span, .. }
            | Self::If { span, .. }
            | Self::Match { span, .. }
            | Self::Return { span, .. }
            | Self::RecordLit { span, .. }
            | Self::Tuple { span, .. }
            | Self::Array { span, .. }
            | Self::Unit { span }
            | Self::Lambda { span, .. }
            | Self::While { span, .. }
            | Self::Loop { span, .. }
            | Self::For { span, .. }
            | Self::Continue { span }
            | Self::Break { span, .. } => *span,
        }
    }
}
