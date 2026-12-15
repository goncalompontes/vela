//! Recursion-scheme mapping for expression/statement nodes.

use vela_base::scheme::FunctorRef;

use crate::expr::{ExprF, ExprKind, FieldInit, MatchArm, Stmt};
use crate::phase::Phase;

impl<A> ExprKind<A> {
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
            Self::Path { path, span } => Some(ExprKind::Path {
                path: path.clone(),
                span: *span,
            }),
            Self::Unit { span } => Some(ExprKind::Unit { span: *span }),
            Self::Continue { span } => Some(ExprKind::Continue { span: *span }),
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
            Self::Break { value, span } => ExprKind::Break {
                value: value.as_ref().map(f),
                span: *span,
            },
            Self::Cast { operand, ty, span } => ExprKind::Cast {
                operand: f(operand),
                ty: *ty,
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
            Self::While { cond, body, span } => ExprKind::While {
                cond: f(cond),
                body: f(body),
                span: *span,
            },
            Self::Loop { body, span } => ExprKind::Loop {
                body: f(body),
                span: *span,
            },
            Self::For {
                pat,
                iter,
                body,
                span,
            } => ExprKind::For {
                pat: *pat,
                iter: f(iter),
                body: f(body),
                span: *span,
            },
            _ => return None,
        })
    }

    fn map_data<B>(&self, f: &mut impl FnMut(&A) -> B) -> Option<ExprKind<B>> {
        Some(match self {
            Self::RecordLit { path, fields, span } => ExprKind::RecordLit {
                path: path.clone(),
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
                elems: elems.iter().map(&mut *f).collect(),
                span: *span,
            },
            Self::Array { elems, span } => ExprKind::Array {
                elems: elems.iter().map(&mut *f).collect(),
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
