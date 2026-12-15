//! Parsing, module-tree construction, and declaration collection.

use std::collections::HashMap;

use vela_ast::{DataDecl, DataKind, ImplDecl, Item, SourceUnit, TypeExprId, Untyped, VariantField};
use vela_base::{DiagSink, FileId, Interner, Span, Symbol};
use vela_lexer::Lexer;

use super::{Def, DefDecl, DefId, DefKind, Module, ModuleId, ModuleScope, Unit};

pub(super) struct Builder<'d> {
    pub(super) interner: Interner<Symbol>,
    pub(super) modules: Vec<Module>,
    pub(super) scopes: Vec<ModuleScope>,
    pub(super) defs: Vec<Def>,
    pub(super) units: Vec<Unit>,
    pub(super) impls: Vec<(ModuleId, ImplDecl)>,
    pub(super) files: &'d HashMap<String, String>,
    pub(super) loading: Vec<String>,
}

impl Builder<'_> {
    pub(super) fn build_root(&mut self, source: &str, diags: &mut DiagSink) {
        let unit = parse_source(&self.interner, source, FileId(0), diags);
        let items = unit.items.clone();
        self.units.push(Unit {
            source: source.to_owned(),
            unit,
            path: None,
        });
        self.modules.push(Module {
            id: ModuleId(0),
            parent: None,
            name: None,
            is_pub: true,
            children: Vec::new(),
            items: items.clone(),
            unit: 0,
            span: Span::dummy(),
        });
        self.scopes.push(ModuleScope::default());
        self.build_children(ModuleId(0), &items, 0, diags);
    }

    fn build_children(
        &mut self,
        parent: ModuleId,
        items: &[Item],
        unit_index: usize,
        diags: &mut DiagSink,
    ) {
        for item in items {
            let Item::Mod(decl) = item else {
                continue;
            };
            let (child_items, child_unit) = if let Some(file_sym) = decl.file {
                let literal = self.interner.resolve(file_sym).to_owned();
                let base = self
                    .units
                    .get(unit_index)
                    .and_then(|unit| unit.path.as_deref());
                let filename = resolve_module_path(base, &literal);
                if self.loading.contains(&filename) {
                    diags.error(decl.span, format!("cyclic module include `{filename}`"));
                    continue;
                }
                let Some(source) = self.files.get(&filename) else {
                    diags.error(
                        decl.span,
                        format!("module file `{filename}` was not provided"),
                    );
                    continue;
                };
                self.loading.push(filename.clone());
                let file_id = FileId(self.units.len() as u32);
                let unit = parse_source(&self.interner, source, file_id, diags);
                let child_items = unit.items.clone();
                self.units.push(Unit {
                    source: source.clone(),
                    unit,
                    path: Some(filename.clone()),
                });
                self.loading.pop();
                (child_items, self.units.len() - 1)
            } else {
                (decl.items.clone(), unit_index)
            };
            let child_id = ModuleId(self.modules.len() as u32);
            self.modules.push(Module {
                id: child_id,
                parent: Some(parent),
                name: Some(decl.name),
                is_pub: decl.is_pub,
                children: Vec::new(),
                items: child_items.clone(),
                unit: child_unit,
                span: decl.span,
            });
            self.scopes.push(ModuleScope::default());
            self.modules[parent.0 as usize].children.push(child_id);
            if let Some(existing) = self.scopes[parent.0 as usize]
                .modules
                .insert(decl.name, child_id)
                && existing != child_id
            {
                diags.error(decl.span, "duplicate module name");
            }
            self.build_children(child_id, &child_items, child_unit, diags);
        }
    }

    pub(super) fn collect_all_defs(&mut self, diags: &mut DiagSink) {
        let module_count = self.modules.len();
        for index in 0..module_count {
            let module = ModuleId(index as u32);
            let items = self.modules[index].items.clone();
            for item in &items {
                self.register_item(module, item, diags);
            }
        }
    }

    fn register_item(&mut self, module: ModuleId, item: &Item, diags: &mut DiagSink) {
        match item {
            Item::Fn(decl) => {
                self.register_simple(
                    module,
                    decl.name,
                    DefKind::Function,
                    decl.is_pub,
                    decl.span,
                    DefDecl::Fn(decl.clone()),
                    Some("value"),
                    diags,
                );
            }
            Item::Data(decl) => {
                if let Some(def_id) = self.register_simple(
                    module,
                    decl.name,
                    DefKind::Data,
                    decl.is_pub,
                    decl.span,
                    DefDecl::Data(decl.clone()),
                    Some("type"),
                    diags,
                ) {
                    self.register_data_members(def_id, decl, diags);
                }
            }
            Item::Alias(decl) => {
                self.register_simple(
                    module,
                    decl.name,
                    DefKind::Alias,
                    decl.is_pub,
                    decl.span,
                    DefDecl::Alias(decl.clone()),
                    Some("type"),
                    diags,
                );
            }
            Item::Trait(decl) => self.register_trait(module, decl, diags),
            Item::Macro(decl) => {
                self.register_simple(
                    module,
                    decl.name,
                    DefKind::Macro,
                    decl.is_pub,
                    decl.span,
                    DefDecl::Macro(decl.clone()),
                    None,
                    diags,
                );
            }
            Item::Comptime(decl) => {
                self.register_simple(
                    module,
                    decl.name,
                    DefKind::Comptime,
                    decl.is_pub,
                    decl.span,
                    DefDecl::Comptime(decl.clone()),
                    Some("value"),
                    diags,
                );
            }
            Item::Impl(decl) => self.impls.push((module, decl.clone())),
            Item::Mod(_) | Item::Use(_) | Item::Stmt(_) | Item::Error { .. } => {}
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn register_simple(
        &mut self,
        module: ModuleId,
        name: Symbol,
        kind: DefKind,
        is_pub: bool,
        span: Span,
        decl: DefDecl,
        namespace: Option<&str>,
        diags: &mut DiagSink,
    ) -> Option<DefId> {
        self.add_def(
            module, None, name, kind, is_pub, span, decl, namespace, diags,
        )
    }

    fn register_trait(
        &mut self,
        module: ModuleId,
        decl: &vela_ast::TraitDecl,
        diags: &mut DiagSink,
    ) {
        let Some(def_id) = self.register_simple(
            module,
            decl.name,
            DefKind::Trait,
            decl.is_pub,
            decl.span,
            DefDecl::Trait(decl.clone()),
            Some("type"),
            diags,
        ) else {
            return;
        };
        for member in &decl.members {
            let child = self.add_def(
                module,
                Some(def_id),
                member.name,
                DefKind::TraitMethod,
                decl.is_pub,
                member.span,
                DefDecl::TraitMethod {
                    name: member.name,
                    ty: member.ty,
                    span: member.span,
                },
                None,
                diags,
            );
            if let Some(child) = child {
                self.defs[def_id.0 as usize].members.push(child);
            }
        }
    }

    fn register_data_members(&mut self, parent: DefId, decl: &DataDecl, diags: &mut DiagSink) {
        let module = self.defs[parent.0 as usize].module;
        match &decl.kind {
            DataKind::Record(fields) => {
                for field in fields {
                    let child = self.add_def(
                        module,
                        Some(parent),
                        field.name,
                        DefKind::Field,
                        decl.is_pub,
                        field.span,
                        DefDecl::Field {
                            name: field.name,
                            ty: field.ty,
                            span: field.span,
                        },
                        None,
                        diags,
                    );
                    if let Some(child) = child {
                        self.defs[parent.0 as usize].members.push(child);
                    }
                }
            }
            DataKind::Tuple(_) => {}
            DataKind::Variant(variants) => {
                for variant in variants {
                    self.register_variant(parent, module, decl.is_pub, variant, diags);
                }
            }
        }
    }

    fn register_variant(
        &mut self,
        parent: DefId,
        module: ModuleId,
        is_pub: bool,
        variant: &VariantField<TypeExprId>,
        diags: &mut DiagSink,
    ) {
        let child = self.add_def(
            module,
            Some(parent),
            variant.name,
            DefKind::Variant,
            is_pub,
            variant.span,
            DefDecl::Variant {
                name: variant.name,
                payload: variant.payload.clone(),
                span: variant.span,
            },
            None,
            diags,
        );
        if let Some(child) = child {
            self.defs[parent.0 as usize].members.push(child);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn add_def(
        &mut self,
        module: ModuleId,
        parent: Option<DefId>,
        name: Symbol,
        kind: DefKind,
        is_pub: bool,
        span: Span,
        decl: DefDecl,
        namespace: Option<&str>,
        diags: &mut DiagSink,
    ) -> Option<DefId> {
        if let Some(ns) = namespace {
            let existing = match ns {
                "type" => self.scopes[module.0 as usize].types.get(&name).copied(),
                _ => self.scopes[module.0 as usize].values.get(&name).copied(),
            };
            if existing.is_some() {
                diags.error(span, "duplicate declaration name");
                return None;
            }
        }
        let id = DefId(self.defs.len() as u32);
        self.defs.push(Def {
            id,
            module,
            parent,
            name,
            kind,
            is_pub,
            span,
            members: Vec::new(),
            decl,
        });
        if let Some(ns) = namespace {
            match ns {
                "type" => self.scopes[module.0 as usize].types.insert(name, id),
                _ => self.scopes[module.0 as usize].values.insert(name, id),
            };
        }
        Some(id)
    }
}

fn resolve_module_path(from: Option<&str>, target: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    if let Some(from) = from {
        let components: Vec<&str> = from.split('/').collect();
        for component in &components[..components.len().saturating_sub(1)] {
            push_component(&mut parts, component);
        }
    }
    for component in target.split('/') {
        push_component(&mut parts, component);
    }
    parts.join("/")
}

fn push_component<'a>(parts: &mut Vec<&'a str>, component: &'a str) {
    match component {
        "" | "." => {}
        ".." => {
            if parts.last().is_some_and(|part| *part != "..") {
                parts.pop();
            } else {
                parts.push("..");
            }
        }
        other => parts.push(other),
    }
}

fn parse_source(
    interner: &Interner<Symbol>,
    source: &str,
    file_id: FileId,
    diags: &mut DiagSink,
) -> SourceUnit<Untyped> {
    let lexer = Lexer::new(file_id, source, interner);
    let tree = vela_shrubbery::parse(lexer, diags);
    vela_macro::enforest(tree, interner, diags).unit
}
