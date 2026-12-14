//! `use` import resolution into per-module namespaces.

use vela_ast::{Item, UseDecl};
use vela_base::{DiagSink, Symbol};

use super::{DefId, ModuleId, Program};

pub(super) struct ImportItem {
    module: ModuleId,
    target: ModuleId,
    name: Symbol,
    alias: Symbol,
    span: vela_base::Span,
}

impl Program {
    pub(crate) fn resolve_all_imports(&mut self, diags: &mut DiagSink) {
        let count = self.modules.len();
        for index in 0..count {
            let module = ModuleId(index as u32);
            let uses: Vec<UseDecl> = self.modules[index]
                .items
                .iter()
                .filter_map(|item| match item {
                    Item::Use(decl) => Some(decl.clone()),
                    _ => None,
                })
                .collect();
            for decl in uses {
                self.apply_use(module, &decl, diags);
            }
        }
    }

    fn apply_use(&mut self, module: ModuleId, decl: &UseDecl, diags: &mut DiagSink) {
        let target = if decl.prefix.segments.is_empty() {
            module
        } else {
            match self.resolve_module_path(module, &decl.prefix) {
                Ok(target) => target,
                Err(error) => {
                    diags.error(decl.prefix.span, error);
                    return;
                }
            }
        };
        for item in &decl.items {
            let alias = item.alias.unwrap_or(item.name);
            self.import_one(
                ImportItem {
                    module,
                    target,
                    name: item.name,
                    alias,
                    span: item.span,
                },
                diags,
            );
        }
    }

    fn import_one(&mut self, item: ImportItem, diags: &mut DiagSink) {
        let ImportItem {
            module,
            target,
            name,
            alias,
            span,
        } = item;
        if let Some(&def) = self.scope(target).types.get(&name) {
            if !self.can_access_def(module, def) {
                diags.error(span, "cannot import private type");
                return;
            }
            self.insert_type_import(module, alias, def, span, diags);
            return;
        }
        if let Some(&def) = self.scope(target).values.get(&name) {
            if !self.can_access_def(module, def) {
                diags.error(span, "cannot import private value");
                return;
            }
            self.insert_value_import(module, alias, def, span, diags);
            return;
        }
        if let Some(child) = self.lookup_module_child(target, name) {
            if !self.can_access_module(module, child) {
                diags.error(span, "cannot import private module");
                return;
            }
            if let Some(existing) = self.scopes[module.0 as usize].modules.insert(alias, child)
                && existing != child
            {
                diags.error(span, "duplicate module import");
            }
            return;
        }
        diags.error(
            span,
            format!("cannot find `{}` to import", self.interner.resolve(name)),
        );
    }

    fn insert_type_import(
        &mut self,
        module: ModuleId,
        alias: Symbol,
        def: DefId,
        span: vela_base::Span,
        diags: &mut DiagSink,
    ) {
        if let Some(existing) = self.scopes[module.0 as usize].types.insert(alias, def)
            && existing != def
        {
            diags.error(span, "duplicate type import");
        }
    }

    fn insert_value_import(
        &mut self,
        module: ModuleId,
        alias: Symbol,
        def: DefId,
        span: vela_base::Span,
        diags: &mut DiagSink,
    ) {
        if let Some(existing) = self.scopes[module.0 as usize].values.insert(alias, def)
            && existing != def
        {
            diags.error(span, "duplicate value import");
        }
    }
}
