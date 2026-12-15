//! Shared place paths and overlap rules.

use crate::{Place, ProjectionKey};

pub type PlacePath = (crate::LocalId, Vec<ProjectionKey>);

pub fn path(place: &Place) -> PlacePath {
    (place.local, place.projection_keys())
}

pub fn overlaps(left: &PlacePath, right: &PlacePath) -> bool {
    if left.0 != right.0 {
        return false;
    }
    let a = &left.1;
    let b = &right.1;
    let shared = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    if shared == a.len() || shared == b.len() {
        return true;
    }
    match (&a[shared], &b[shared]) {
        (ProjectionKey::Field(x), ProjectionKey::Field(y)) => x == y,
        (ProjectionKey::TupleField(x), ProjectionKey::TupleField(y))
        | (ProjectionKey::VariantField(x), ProjectionKey::VariantField(y))
        | (ProjectionKey::Downcast(x), ProjectionKey::Downcast(y)) => x == y,
        _ => true,
    }
}

pub fn prefix(prefix: &PlacePath, full: &PlacePath) -> bool {
    prefix.0 == full.0
        && prefix.1.len() <= full.1.len()
        && prefix.1.iter().zip(&full.1).all(|(a, b)| a == b)
}

pub fn is_deref_path(path: &PlacePath) -> bool {
    path.1
        .iter()
        .any(|projection| matches!(projection, ProjectionKey::Deref))
}
