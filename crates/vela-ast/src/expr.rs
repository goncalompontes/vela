//! Expression nodes and their recursion-scheme mapping.

use vela_base::scheme::FunctorRef;
use vela_base::{Span, Symbol};

use crate::ids::{PatId, TypeExprId};
use crate::ops::{AssignOp, BinOp, Literal, UnOp};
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
        path: Option<Symbol>,
        fields: Vec<FieldInit<A>>,
        span: Span,
    },
    Tuple {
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
}

impl<A> ExprKind<A> {
    pub fn span(&self) -> Span {
        match self {
            Self::Error { span }
            | Self::Literal { span, .. }
            | Self::Ident { span, .. }
            | Self::Call { span, .. }
            | Self::Index { span, .. }
            | Self::Field { span, .. }
            | Self::Unary { span, .. }
            | Self::Binary { span, .. }
            | Self::Borrow { span, .. }
            | Self::Assign { span, .. }
            | Self::Block { span, .. }
            | Self::If { span, .. }
            | Self::Match { span, .. }
            | Self::Return { span, .. }
            | Self::RecordLit { span, .. }
            | Self::Tuple { span, .. }
            | Self::Unit { span }
            | Self::Lambda { span, .. } => *span,
        }
    }

    fn map_leaf<B>(&self) -> Option<ExprKind<B>> {
        match self {
            Self::Error { span } => Some(ExprKind::Error { span: *span }),
            Self::Literal { value, span } => Some(ExprKind::Literal {
                value: *value,
                span: *span,
            }),
            Self::Ident { name, span } => Some(ExprKind::Ident {
                name: *name,
                span: *span,
            }),
            Self::Unit { span } => Some(ExprKind::Unit { span: *span }),
            _ => None,
        }
    }

    fn map_operations<B>(&self, f: &mut impl FnMut(&A) -> B) -> Option<ExprKind<B>> {
        Some(match self {
            Self::Call { callee, args, span } => ExprKind::Call {
                callee: f(callee),
                args: args.iter().map(f).collect(),
                span: *span,
            },
            Self::Index {
                target,
                index,
                span,
            } => ExprKind::Index {
                target: f(target),
                index: f(index),
                span: *span,
            },
            Self::Field {
                target,
                field,
                span,
            } => ExprKind::Field {
                target: f(target),
                field: *field,
                span: *span,
            },
            Self::Unary { op, operand, span } => ExprKind::Unary {
                op: *op,
                operand: f(operand),
                span: *span,
            },
            Self::Binary { op, lhs, rhs, span } => ExprKind::Binary {
                op: *op,
                lhs: f(lhs),
                rhs: f(rhs),
                span: *span,
            },
            Self::Borrow {
                mutable,
                operand,
                span,
            } => ExprKind::Borrow {
                mutable: *mutable,
                operand: f(operand),
                span: *span,
            },
            Self::Assign {
                target,
                op,
                value,
                span,
            } => ExprKind::Assign {
                target: f(target),
                op: *op,
                value: f(value),
                span: *span,
            },
            _ => return None,
        })
    }

    fn map_control<B>(&self, f: &mut impl FnMut(&A) -> B) -> Option<ExprKind<B>> {
        Some(match self {
            Self::Block { stmts, tail, span } => ExprKind::Block {
                stmts: stmts.iter().map(|stmt| stmt.fmap_ref(f)).collect(),
                tail: tail.as_ref().map(f),
                span: *span,
            },
            Self::If {
                cond,
                then_branch,
                else_branch,
                span,
            } => ExprKind::If {
                cond: f(cond),
                then_branch: f(then_branch),
                else_branch: else_branch.as_ref().map(f),
                span: *span,
            },
            Self::Match {
                scrutinee,
                arms,
                span,
            } => ExprKind::Match {
                scrutinee: f(scrutinee),
                arms: arms
                    .iter()
                    .map(|arm| MatchArm {
                        pat: arm.pat,
                        body: f(&arm.body),
                        span: arm.span,
                    })
                    .collect(),
                span: *span,
            },
            Self::Return { value, span } => ExprKind::Return {
                value: value.as_ref().map(f),
                span: *span,
            },
            _ => return None,
        })
    }

    fn map_data<B>(&self, f: &mut impl FnMut(&A) -> B) -> Option<ExprKind<B>> {
        Some(match self {
            Self::RecordLit { path, fields, span } => ExprKind::RecordLit {
                path: *path,
                fields: fields
                    .iter()
                    .map(|field| FieldInit {
                        name: field.name,
                        value: f(&field.value),
                        span: field.span,
                    })
                    .collect(),
                span: *span,
            },
            Self::Tuple { elems, span } => ExprKind::Tuple {
                elems: elems.iter().map(f).collect(),
                span: *span,
            },
            Self::Lambda {
                params,
                ret,
                body,
                span,
            } => ExprKind::Lambda {
                params: params.clone(),
                ret: *ret,
                body: f(body),
                span: *span,
            },
            _ => return None,
        })
    }
}

impl<A> Stmt<A> {
    fn fmap_ref<B>(&self, f: &mut impl FnMut(&A) -> B) -> Stmt<B> {
        match self {
            Self::Bind {
                pat,
                ty,
                value,
                span,
            } => Stmt::Bind {
                pat: *pat,
                ty: *ty,
                value: f(value),
                span: *span,
            },
            Self::Expr { expr, span } => Stmt::Expr {
                expr: f(expr),
                span: *span,
            },
            Self::Item { item, span } => Stmt::Item {
                item: item.clone(),
                span: *span,
            },
        }
    }
}

impl<P: Phase, A> FunctorRef<A> for ExprF<P, A> {
    type Mapped<B> = ExprF<P, B>;

    fn fmap_ref<B>(&self, mut f: impl FnMut(&A) -> B) -> Self::Mapped<B> {
        let kind = self
            .kind
            .map_leaf()
            .or_else(|| self.kind.map_operations(&mut f))
            .or_else(|| self.kind.map_control(&mut f))
            .or_else(|| self.kind.map_data(&mut f))
            .unwrap_or(ExprKind::Error {
                span: self.kind.span(),
            });
        ExprF {
            info: self.info.clone(),
            kind,
        }
    }
}
