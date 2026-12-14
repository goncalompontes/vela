//! Type-expression nodes and their recursion-scheme mapping.

use vela_base::scheme::FunctorRef;
use vela_base::{Span, Symbol};

use crate::path::Path;
use crate::phase::Phase;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RefKind {
    Shared,
    Mutable,
    Own,
    Out,
}

impl RefKind {
    pub fn keyword(self) -> &'static str {
        match self {
            Self::Shared => "ref",
            Self::Mutable => "mut",
            Self::Own => "own",
            Self::Out => "out",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowField<A> {
    pub name: Symbol,
    pub ty: A,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariantField<A> {
    pub name: Symbol,
    pub payload: Vec<A>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeExprF<P: Phase, A> {
    pub info: P::TypeInfo,
    pub kind: TypeExprKind<A>,
}

impl<P: Phase, A> TypeExprF<P, A> {
    pub fn new(kind: TypeExprKind<A>) -> Self {
        Self {
            info: P::TypeInfo::default(),
            kind,
        }
    }

    pub fn span(&self) -> Span {
        self.kind.span()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypeExprKind<A> {
    Error {
        span: Span,
    },
    Unit {
        span: Span,
    },
    Named {
        path: Path,
        args: Vec<A>,
        span: Span,
    },
    Tuple {
        elems: Vec<A>,
        span: Span,
    },
    Array {
        elem: A,
        span: Span,
    },
    Fn {
        params: Vec<A>,
        ret: Option<A>,
        span: Span,
    },
    Ref {
        kind: RefKind,
        origin: Option<Symbol>,
        inner: A,
        span: Span,
    },
    Record {
        fields: Vec<RowField<A>>,
        rest: Option<Symbol>,
        span: Span,
    },
    Variant {
        variants: Vec<VariantField<A>>,
        rest: Option<Symbol>,
        span: Span,
    },
}

impl<A> TypeExprKind<A> {
    pub fn span(&self) -> Span {
        match self {
            Self::Error { span }
            | Self::Unit { span }
            | Self::Named { span, .. }
            | Self::Tuple { span, .. }
            | Self::Array { span, .. }
            | Self::Fn { span, .. }
            | Self::Ref { span, .. }
            | Self::Record { span, .. }
            | Self::Variant { span, .. } => *span,
        }
    }
}

impl<P: Phase, A> FunctorRef<A> for TypeExprF<P, A> {
    type Mapped<B> = TypeExprF<P, B>;

    fn fmap_ref<B>(&self, mut f: impl FnMut(&A) -> B) -> Self::Mapped<B> {
        let kind = match &self.kind {
            TypeExprKind::Error { span } => TypeExprKind::Error { span: *span },
            TypeExprKind::Unit { span } => TypeExprKind::Unit { span: *span },
            TypeExprKind::Named { path, args, span } => TypeExprKind::Named {
                path: path.clone(),
                args: args.iter().map(&mut f).collect(),
                span: *span,
            },
            TypeExprKind::Tuple { elems, span } => TypeExprKind::Tuple {
                elems: elems.iter().map(&mut f).collect(),
                span: *span,
            },
            TypeExprKind::Array { elem, span } => TypeExprKind::Array {
                elem: f(elem),
                span: *span,
            },
            TypeExprKind::Fn { params, ret, span } => TypeExprKind::Fn {
                params: params.iter().map(&mut f).collect(),
                ret: ret.as_ref().map(&mut f),
                span: *span,
            },
            TypeExprKind::Ref {
                kind,
                origin,
                inner,
                span,
            } => TypeExprKind::Ref {
                kind: *kind,
                origin: *origin,
                inner: f(inner),
                span: *span,
            },
            TypeExprKind::Record { fields, rest, span } => TypeExprKind::Record {
                fields: fields
                    .iter()
                    .map(|field| RowField {
                        name: field.name,
                        ty: f(&field.ty),
                        span: field.span,
                    })
                    .collect(),
                rest: *rest,
                span: *span,
            },
            TypeExprKind::Variant {
                variants,
                rest,
                span,
            } => TypeExprKind::Variant {
                variants: variants
                    .iter()
                    .map(|variant| VariantField {
                        name: variant.name,
                        payload: variant.payload.iter().map(&mut f).collect(),
                        span: variant.span,
                    })
                    .collect(),
                rest: *rest,
                span: *span,
            },
        };
        TypeExprF {
            info: self.info.clone(),
            kind,
        }
    }
}
