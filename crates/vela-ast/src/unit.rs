//! Compilation unit container and phase aliases.

use std::marker::PhantomData;

use vela_base::Arena;

use crate::expr::ExprF;
use crate::ids::{ExprId, PatId, TypeExprId};
use crate::item::Item;
use crate::pat::PatF;
use crate::phase::{Phase, Untyped};
use crate::ty::TypeExprF;

/// A fully enforested compilation unit. The `P` parameter selects node
/// metadata: [`Untyped`] for enforested surface syntax, and later a typed
/// phase for resolved annotations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceUnit<P: Phase> {
    pub exprs: Arena<ExprId, ExprF<P, ExprId>>,
    pub pats: Arena<PatId, PatF<P, PatId>>,
    pub types: Arena<TypeExprId, TypeExprF<P, TypeExprId>>,
    pub items: Vec<Item>,
    pub _phase: PhantomData<fn() -> P>,
}

impl<P: Phase> Default for SourceUnit<P> {
    fn default() -> Self {
        Self::new()
    }
}

impl<P: Phase> SourceUnit<P> {
    pub fn new() -> Self {
        Self {
            exprs: Arena::new(),
            pats: Arena::new(),
            types: Arena::new(),
            items: Vec::new(),
            _phase: PhantomData,
        }
    }

    pub fn expr(&self, id: ExprId) -> &ExprF<P, ExprId> {
        &self.exprs[id]
    }

    pub fn pat(&self, id: PatId) -> &PatF<P, PatId> {
        &self.pats[id]
    }

    pub fn ty(&self, id: TypeExprId) -> &TypeExprF<P, TypeExprId> {
        &self.types[id]
    }
}

pub type UntypedUnit = SourceUnit<Untyped>;
