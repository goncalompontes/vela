//! Thread-safe string interners for identifiers (`Symbol`) and row labels (`Label`).

use std::marker::PhantomData;

use lasso::{Key, Spur, ThreadedRodeo};

use crate::index::Idx;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Symbol(pub Spur);

impl Idx for Symbol {
    fn from_usize(idx: usize) -> Self {
        Self(Spur::try_from_usize(idx).expect("symbol index overflow"))
    }
    fn index(self) -> usize {
        self.0.into_usize()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Label(pub Spur);

impl Idx for Label {
    fn from_usize(idx: usize) -> Self {
        Self(Spur::try_from_usize(idx).expect("label index overflow"))
    }
    fn index(self) -> usize {
        self.0.into_usize()
    }
}

/// Thread-safe concurrent interner backed by `lasso::ThreadedRodeo`.
#[derive(Debug)]
pub struct Interner<I: Idx> {
    rodeo: ThreadedRodeo,
    _marker: PhantomData<fn() -> I>,
}

impl<I: Idx> Default for Interner<I> {
    fn default() -> Self {
        Self::new()
    }
}

impl<I: Idx> Interner<I> {
    pub fn new() -> Self {
        Self {
            rodeo: ThreadedRodeo::new(),
            _marker: PhantomData,
        }
    }

    /// Interns `s` concurrently (`&self`, lock-free/sharded).
    pub fn intern(&self, s: &str) -> I {
        let spur = self.rodeo.get_or_intern(s);
        I::from_usize(spur.into_usize())
    }

    pub fn resolve(&self, id: I) -> &str {
        let spur = Spur::try_from_usize(id.index()).expect("invalid interner key");
        self.rodeo.resolve(&spur)
    }
}
