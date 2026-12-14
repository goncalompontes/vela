//! Pattern nodes and their recursion-scheme mapping.

use vela_base::scheme::FunctorRef;
use vela_base::{Span, Symbol};

use crate::ops::Literal;
use crate::path::Path;
use crate::phase::Phase;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordPatField<A> {
    pub name: Symbol,
    pub pat: A,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatF<P: Phase, A> {
    pub info: P::PatInfo,
    pub kind: PatKind<A>,
}

impl<P: Phase, A> PatF<P, A> {
    pub fn new(kind: PatKind<A>) -> Self {
        Self {
            info: P::PatInfo::default(),
            kind,
        }
    }

    pub fn span(&self) -> Span {
        self.kind.span()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatKind<A> {
    Error {
        span: Span,
    },
    Wildcard {
        span: Span,
    },
    Binding {
        name: Symbol,
        mutable: bool,
        span: Span,
    },
    Literal {
        value: Literal,
        span: Span,
    },
    Tuple {
        elems: Vec<A>,
        span: Span,
    },
    Record {
        fields: Vec<RecordPatField<A>>,
        rest: Option<Symbol>,
        span: Span,
    },
    Variant {
        path: Path,
        payload: Vec<A>,
        span: Span,
    },
    Rest {
        name: Symbol,
        span: Span,
    },
}

impl<A> PatKind<A> {
    pub fn span(&self) -> Span {
        match self {
            Self::Error { span }
            | Self::Wildcard { span }
            | Self::Binding { span, .. }
            | Self::Literal { span, .. }
            | Self::Tuple { span, .. }
            | Self::Record { span, .. }
            | Self::Variant { span, .. }
            | Self::Rest { span, .. } => *span,
        }
    }
}

impl<P: Phase, A> FunctorRef<A> for PatF<P, A> {
    type Mapped<B> = PatF<P, B>;

    fn fmap_ref<B>(&self, mut f: impl FnMut(&A) -> B) -> Self::Mapped<B> {
        let kind = match &self.kind {
            PatKind::Error { span } => PatKind::Error { span: *span },
            PatKind::Wildcard { span } => PatKind::Wildcard { span: *span },
            PatKind::Binding {
                name,
                mutable,
                span,
            } => PatKind::Binding {
                name: *name,
                mutable: *mutable,
                span: *span,
            },
            PatKind::Literal { value, span } => PatKind::Literal {
                value: *value,
                span: *span,
            },
            PatKind::Tuple { elems, span } => PatKind::Tuple {
                elems: elems.iter().map(&mut f).collect(),
                span: *span,
            },
            PatKind::Record { fields, rest, span } => PatKind::Record {
                fields: fields
                    .iter()
                    .map(|field| RecordPatField {
                        name: field.name,
                        pat: f(&field.pat),
                        span: field.span,
                    })
                    .collect(),
                rest: *rest,
                span: *span,
            },
            PatKind::Variant {
                path,
                payload,
                span,
            } => PatKind::Variant {
                path: path.clone(),
                payload: payload.iter().map(&mut f).collect(),
                span: *span,
            },
            PatKind::Rest { name, span } => PatKind::Rest {
                name: *name,
                span: *span,
            },
        };
        PatF {
            info: self.info.clone(),
            kind,
        }
    }
}
