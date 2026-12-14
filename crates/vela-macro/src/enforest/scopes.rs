//! Lexical scopes, static namespaces, and variable-binding resolution.

use vela_base::{Span, Symbol};

use super::Enforester;
use crate::scope::{BindingSpace, ScopeId, ScopeSet};
use crate::template::MacroId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BindingId(pub u32);

#[derive(Debug, Clone)]
pub struct BindingInfo {
    pub id: BindingId,
    pub name: Symbol,
    pub scopes: ScopeSet,
    pub span: Span,
}

#[derive(Debug, Clone, Default)]
pub(super) struct AtomScopes {
    pub base: ScopeSet,
    /// Ambient scope depth where a macro template introduced this atom.
    /// `None` marks source/call-site syntax, which sees the full ambient stack.
    pub introduced_at: Option<usize>,
}

#[derive(Debug, Clone)]
pub(super) struct VariableBinding {
    pub id: BindingId,
    pub name: Symbol,
    pub scopes: ScopeSet,
    pub span: Span,
}

impl VariableBinding {
    pub(super) fn info(&self) -> BindingInfo {
        BindingInfo {
            id: self.id,
            name: self.name,
            scopes: self.scopes.clone(),
            span: self.span,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum StaticKind {
    Macro(MacroId),
    Function,
    Type,
    Trait,
    Comptime,
}

#[derive(Debug, Clone)]
pub(super) struct StaticBinding {
    pub id: u32,
    pub name: Symbol,
    pub space: BindingSpace,
    pub scopes: ScopeSet,
    pub kind: StaticKind,
}

impl<'a> Enforester<'a> {
    pub(super) fn fresh_scope(&mut self) -> ScopeId {
        let id = ScopeId(self.next_scope);
        self.next_scope += 1;
        id
    }

    pub(super) fn effective_scopes(&self, shrub_id: vela_shrubbery::ShrubId) -> ScopeSet {
        let Some(meta) = self.atom_scopes.get(&shrub_id) else {
            return self.ambient_scopes(0);
        };
        let mut scopes = meta.base.clone();
        let start = meta.introduced_at.unwrap_or(0).min(self.ambient.len());
        for &scope in &self.ambient[start..] {
            scopes.insert(scope);
        }
        scopes
    }

    fn ambient_scopes(&self, start: usize) -> ScopeSet {
        self.ambient
            .iter()
            .skip(start)
            .fold(ScopeSet::new(), |mut acc, &scope| {
                acc.insert(scope);
                acc
            })
    }

    pub(super) fn resolve_var(&self, name: Symbol, scopes: &ScopeSet) -> Option<BindingId> {
        self.bindings
            .iter()
            .filter(|binding| binding.name == name && binding.scopes.is_subset_of(scopes))
            .max_by_key(|binding| (binding.scopes.len(), binding.id.0))
            .map(|binding| binding.id)
    }

    pub(super) fn resolve_static(
        &self,
        space: BindingSpace,
        name: Symbol,
        scopes: &ScopeSet,
    ) -> Option<StaticBinding> {
        self.statics
            .iter()
            .filter(|binding| self.static_matches(binding, space, name, scopes))
            .max_by_key(|binding| (binding.scopes.len(), binding.id))
            .cloned()
    }

    fn static_matches(
        &self,
        binding: &StaticBinding,
        space: BindingSpace,
        name: Symbol,
        scopes: &ScopeSet,
    ) -> bool {
        binding.space == space && binding.name == name && binding.scopes.is_subset_of(scopes)
    }

    pub(super) fn register_static(
        &mut self,
        name: Symbol,
        space: BindingSpace,
        scopes: ScopeSet,
        kind: StaticKind,
    ) {
        let id = self.statics.len() as u32;
        self.statics.push(StaticBinding {
            id,
            name,
            space,
            scopes,
            kind,
        });
    }

    pub(super) fn activate_pending(&mut self, binders: &[super::PendingBinding]) {
        for binder in binders {
            let id = BindingId(self.bindings.len() as u32);
            self.bindings.push(VariableBinding {
                id,
                name: binder.name,
                scopes: binder.scopes.clone(),
                span: binder.span,
            });
        }
    }
}
