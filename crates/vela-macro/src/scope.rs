//! Binding spaces and Sets-of-Scopes hygiene primitives.

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ScopeId(pub u32);

/// A sorted set of scope identifiers attached to a syntax object or binding.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct ScopeSet {
    scopes: Vec<ScopeId>,
}

impl ScopeSet {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn singleton(scope: ScopeId) -> Self {
        Self {
            scopes: vec![scope],
        }
    }

    pub fn insert(&mut self, scope: ScopeId) {
        match self.scopes.binary_search(&scope) {
            Ok(_) => {}
            Err(pos) => self.scopes.insert(pos, scope),
        }
    }

    pub fn union(&self, other: &Self) -> Self {
        let mut out = self.clone();
        for &scope in &other.scopes {
            out.insert(scope);
        }
        out
    }

    /// Returns `true` when every scope in `self` is also in `other`.
    pub fn is_subset_of(&self, other: &Self) -> bool {
        self.scopes
            .iter()
            .all(|scope| other.scopes.binary_search(scope).is_ok())
    }

    pub fn len(&self) -> usize {
        self.scopes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.scopes.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = ScopeId> + '_ {
        self.scopes.iter().copied()
    }
}

/// Rhombus-style contexts in which names (and macros) are bound.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BindingSpace {
    Expr,
    Pat,
    Type,
    Item,
}

impl BindingSpace {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Expr => "expr",
            Self::Pat => "pat",
            Self::Type => "type",
            Self::Item => "item",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "expr" => Some(Self::Expr),
            "pat" => Some(Self::Pat),
            "type" => Some(Self::Type),
            "item" => Some(Self::Item),
            _ => None,
        }
    }
}
