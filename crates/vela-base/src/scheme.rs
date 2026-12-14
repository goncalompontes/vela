//! Arena-backed recursion schemes (`Functor`, `cata`, `ana`, `hylo`).

use crate::index::{Arena, Idx};

/// A one-layer functor whose recursive positions have type `A`.
pub trait Functor<A> {
    type Mapped<B>;

    fn fmap<B>(self, f: impl FnMut(A) -> B) -> Self::Mapped<B>;
}

/// Ref-borrowed variant for non-destructive bottom-up folds over an `Arena`.
pub trait FunctorRef<A> {
    type Mapped<B>;

    fn fmap_ref<B>(&self, f: impl FnMut(&A) -> B) -> Self::Mapped<B>;
}

/// Bottom-up catamorphism over an arena-backed tree.
pub fn cata<I, F, R>(arena: &Arena<I, F>, root: I, alg: &mut impl FnMut(F::Mapped<R>) -> R) -> R
where
    I: Idx,
    F: FunctorRef<I>,
{
    let mapped = arena[root].fmap_ref(|&child| cata(arena, child, alg));
    alg(mapped)
}

/// Top-down anamorphism into an arena-backed tree.
pub fn ana<I, F, S>(
    arena: &mut Arena<I, F>,
    seed: S,
    coalg: &mut impl FnMut(S) -> F::Mapped<S>,
) -> I
where
    I: Idx,
    F: Functor<I, Mapped<I> = F>,
    F::Mapped<S>: Functor<S, Mapped<I> = F>,
{
    let layer = coalg(seed);
    let node = layer.fmap(|child_seed| ana(arena, child_seed, coalg));
    arena.push(node)
}

/// Deforested hylomorphism: unfolds `seed` and folds directly without allocating an arena.
pub fn hylo<F, S, R>(
    seed: S,
    coalg: &mut impl FnMut(S) -> F,
    alg: &mut impl FnMut(F::Mapped<R>) -> R,
) -> R
where
    F: Functor<S>,
{
    let layer = coalg(seed);
    let mapped = layer.fmap(|child_seed| hylo(child_seed, coalg, alg));
    alg(mapped)
}
