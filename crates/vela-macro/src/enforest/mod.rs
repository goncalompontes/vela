//! Pratt-style enforestation from the Shrubbery tree to the AST, with
//! interleaved Tier 1 hygienic macro expansion.
//!
//! Macros are declared as `name :: macro [expr|pat|type] (params) { template }`
//! and live in the same per-binding-space lexical namespace as functions,
//! types, and traits. Resolution uses ordinary name/space/scope-set lookup.

mod decl;
mod expr;
mod expr_control;
mod expr_postfix;
mod functions;
mod groups;
mod impls;
mod macro_args;
mod macros;
mod modules;
mod ops;
mod pat;
mod predeclare;
mod scan;
mod scopes;
mod syntax;
mod ty;

use std::collections::HashMap;

use vela_ast::{
    ExprF, ExprId, ExprKind, PatF, PatId, PatKind, SourceUnit, TypeExprF, TypeExprId, TypeExprKind,
    Untyped,
};
use vela_base::{DiagSink, ExpansionId, Interner, Span, Symbol};
use vela_shrubbery::{Group, ShrubF, ShrubId, ShrubberyTree};

use crate::scope::{ScopeId, ScopeSet};
use crate::template::MacroDef;

use self::scopes::{AtomScopes, StaticBinding, VariableBinding};

pub use self::scopes::{BindingId, BindingInfo};

#[derive(Debug, Clone)]
pub(super) struct PendingBinding {
    pub name: Symbol,
    pub scopes: ScopeSet,
    pub span: Span,
}

/// Result of enforesting one compilation unit.
pub struct EnforestOutput {
    pub unit: SourceUnit<Untyped>,
    /// Runtime variable bindings introduced during enforestation.
    pub bindings: Vec<BindingInfo>,
    /// Resolution of every identifier expression (by `ExprId`), if bound.
    pub resolutions: HashMap<ExprId, Option<BindingId>>,
}

/// Enforest a Shrubbery tree into an untyped AST, expanding Tier 1 macros.
pub fn enforest(
    tree: ShrubberyTree,
    interner: &Interner<Symbol>,
    diags: &mut DiagSink,
) -> EnforestOutput {
    Enforester::new(tree, interner, diags).run()
}

struct Enforester<'a> {
    tree: ShrubberyTree,
    interner: &'a Interner<Symbol>,
    diags: &'a mut DiagSink,
    unit: SourceUnit<Untyped>,
    atom_scopes: HashMap<ShrubId, AtomScopes>,
    ambient: Vec<ScopeId>,
    next_scope: u32,
    next_expansion: u32,
    macros: Vec<MacroDef>,
    statics: Vec<StaticBinding>,
    bindings: Vec<VariableBinding>,
    resolutions: HashMap<ExprId, Option<BindingId>>,
}

impl<'a> Enforester<'a> {
    fn new(tree: ShrubberyTree, interner: &'a Interner<Symbol>, diags: &'a mut DiagSink) -> Self {
        Self {
            tree,
            interner,
            diags,
            unit: SourceUnit::new(),
            atom_scopes: HashMap::new(),
            ambient: Vec::new(),
            next_scope: 0,
            next_expansion: 0,
            macros: Vec::new(),
            statics: Vec::new(),
            bindings: Vec::new(),
            resolutions: HashMap::new(),
        }
    }

    fn run(mut self) -> EnforestOutput {
        let root = self.fresh_scope();
        self.ambient.push(root);
        let top_groups = self.tree.top_groups.clone();
        let predecl = self.predeclare_groups(&top_groups);
        for (idx, group) in top_groups.iter().enumerate() {
            let items = self.lower_top_groups(idx, group, &predecl);
            self.unit.items.extend(items);
        }
        self.ambient.pop();
        let bindings = self.bindings.iter().map(VariableBinding::info).collect();
        EnforestOutput {
            unit: self.unit,
            bindings,
            resolutions: self.resolutions,
        }
    }

    pub(super) fn lower_top_groups(
        &mut self,
        idx: usize,
        group: &Group<ShrubId>,
        predecl: &HashMap<usize, vela_ast::Item>,
    ) -> Vec<vela_ast::Item> {
        if let Some(item) = predecl.get(&idx) {
            return vec![item.clone()];
        }
        if let Some(groups) = self.try_expand_item_macro_groups(&group.items) {
            return groups
                .into_iter()
                .map(|items| {
                    let span = self.span_of_items(&items, group.span);
                    self.lower_group_body(&Group { items, span })
                })
                .collect();
        }
        vec![self.lower_top_group(idx, group, predecl)]
    }

    pub(super) fn lower_top_group(
        &mut self,
        idx: usize,
        group: &Group<ShrubId>,
        predecl: &HashMap<usize, vela_ast::Item>,
    ) -> vela_ast::Item {
        if let Some(item) = predecl.get(&idx) {
            return item.clone();
        }
        self.lower_group_body(group)
    }

    fn lower_group_body(&mut self, group: &Group<ShrubId>) -> vela_ast::Item {
        if self.is_use_group(&group.items) {
            return self.parse_use_decl(&group.items, group.span);
        }
        if self.is_impl_group(&group.items) {
            return self.parse_impl_decl(&group.items, group.span);
        }
        if self.decl_head(&group.items).is_some() {
            self.parse_static_decl(&group.items, group.span)
        } else {
            vela_ast::Item::Stmt(self.parse_stmt_group(&group.items, group.span))
        }
    }

    pub(super) fn fresh_expansion(&mut self) -> ExpansionId {
        let id = ExpansionId(self.next_expansion);
        self.next_expansion += 1;
        id
    }

    pub(super) fn expr(&mut self, kind: ExprKind<ExprId>) -> ExprId {
        self.unit.exprs.push(ExprF::<Untyped, ExprId>::new(kind))
    }

    pub(super) fn pat(&mut self, kind: PatKind<PatId>) -> PatId {
        self.unit.pats.push(PatF::<Untyped, PatId>::new(kind))
    }

    pub(super) fn ty(&mut self, kind: TypeExprKind<TypeExprId>) -> TypeExprId {
        self.unit
            .types
            .push(TypeExprF::<Untyped, TypeExprId>::new(kind))
    }

    pub(super) fn shrub(&self, id: ShrubId) -> ShrubF<ShrubId> {
        self.tree.arena[id].clone()
    }
}
