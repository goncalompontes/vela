//! Signature collection, data/trait/impl registration, and item checks.

use std::collections::HashMap;

use vela_ast::{DataKind, ExprId, FnDecl, ImplDecl, Item};
use vela_base::Span;

use super::flow::FlowState;
use super::resolve::ResolveCtx;
use super::{
    CallInfo, DataInfo, DataKindInfo, FnSig, GenericParam, ImplInfo, MethodEntry, PatternInfo,
    TypeChecker, ValueTarget,
};
use crate::program::{DefDecl, DefId, DefKind, ModuleId, Program, TypePath};
use crate::types::{RefMode, TypeId, TypeKind, TypeStore};

pub struct CheckedProgram {
    pub program: Program,
    pub types: TypeStore,
    pub def_types: HashMap<DefId, TypeId>,
    pub expr_types: HashMap<(usize, ExprId), TypeId>,
    pub fn_sigs: HashMap<DefId, FnSig>,
    pub data_infos: HashMap<DefId, DataInfo>,
    pub impls: Vec<ImplInfo>,
    pub calls: HashMap<(usize, ExprId), CallInfo>,
    pub values: HashMap<(usize, ExprId), ValueTarget>,
    pub patterns: HashMap<(usize, vela_ast::PatId), PatternInfo>,
    pub module_globals: HashMap<ModuleId, HashMap<vela_base::Symbol, TypeId>>,
}

impl TypeChecker<'_> {
    pub(crate) fn collect_signatures(&mut self) {
        let defs = self
            .program
            .defs
            .iter()
            .map(|def| def.id)
            .collect::<Vec<_>>();
        for def in defs {
            let info = self.program.def(def).clone();
            let DefDecl::Fn(decl) = info.decl else {
                continue;
            };
            let module = info.module;
            let unit = self.program.module(module).unit;
            let mut ctx = ResolveCtx::new(module, unit, None);
            ctx.add_params(&decl.type_params, &mut self.next_param);
            let sig = self.resolve_fn_sig(&decl, &mut ctx);
            let fn_ty = self.store.alloc(TypeKind::Fn {
                params: sig.params.clone(),
                ret: sig.ret,
            });
            self.def_types.insert(def, fn_ty);
            self.fn_sigs.insert(def, sig);
        }
    }

    pub(crate) fn collect_data_infos(&mut self) {
        let defs = self
            .program
            .defs
            .iter()
            .map(|def| def.id)
            .collect::<Vec<_>>();
        for def in defs {
            if self.program.def(def).kind != DefKind::Data {
                continue;
            }
            let decl = self.program.def(def).decl.clone();
            let DefDecl::Data(decl) = decl else {
                continue;
            };
            let module = self.program.def(def).module;
            let unit = self.program.module(module).unit;
            let mut ctx = ResolveCtx::new(module, unit, None);
            ctx.add_params(&decl.type_params, &mut self.next_param);
            let kind = match &decl.kind {
                DataKind::Record(fields) => DataKindInfo::Record(
                    fields
                        .iter()
                        .map(|field| (field.name, self.resolve_type(field.ty, &mut ctx)))
                        .collect(),
                ),
                DataKind::Tuple(types) => DataKindInfo::Tuple(
                    types
                        .iter()
                        .map(|&ty| self.resolve_type(ty, &mut ctx))
                        .collect(),
                ),
                DataKind::Variant(variants) => DataKindInfo::Variant(
                    variants
                        .iter()
                        .map(|variant| {
                            let payload = variant
                                .payload
                                .iter()
                                .map(|&ty| self.resolve_type(ty, &mut ctx))
                                .collect();
                            (variant.name, payload)
                        })
                        .collect(),
                ),
            };
            self.check_generic_usage(&ctx.generics, decl.span);
            self.data_infos.insert(
                def,
                DataInfo {
                    generics: ctx.generics,
                    kind,
                },
            );
        }
    }

    pub(crate) fn collect_trait_infos(&mut self) {
        let defs = self
            .program
            .defs
            .iter()
            .filter(|def| def.kind == DefKind::Trait)
            .map(|def| (def.id, def.span))
            .collect::<Vec<_>>();
        for (def, span) in defs {
            let _ = self.build_trait_info(def, span);
        }
    }

    pub(crate) fn collect_impls(&mut self) {
        let impls = self.program.impls.clone();
        for (impl_index, (module, decl)) in impls.into_iter().enumerate() {
            let unit = self.program.module(module).unit;
            let mut impl_ctx = ResolveCtx::new(module, unit, None);
            impl_ctx.add_params(&decl.type_params, &mut self.next_param);
            let self_ty = self.resolve_type(decl.self_ty, &mut impl_ctx);
            self.check_generic_usage(&impl_ctx.generics, decl.span);
            let trait_def = match &decl.trait_path {
                Some(path) => match self.program.resolve_type_path(module, path) {
                    Ok(TypePath::Def(def)) if self.program.def(def).kind == DefKind::Trait => {
                        Some(def)
                    }
                    Ok(_) => {
                        self.error_at(path.span, "`impl for` path is not a trait");
                        None
                    }
                    Err(error) => {
                        self.error_at(path.span, error);
                        None
                    }
                },
                None => None,
            };
            let mut methods = Vec::new();
            for (method_index, member) in decl.members.iter().enumerate() {
                let mut method_ctx = ResolveCtx::new(module, unit, Some(self_ty));
                method_ctx.generics = impl_ctx.generics.clone();
                method_ctx.add_params(&member.type_params, &mut self.next_param);
                let sig = self.resolve_fn_sig(member, &mut method_ctx);
                self.check_generic_usage(&method_ctx.generics, member.span);
                self.methods.push(MethodEntry {
                    self_ty,
                    sig: sig.clone(),
                    name: member.name,
                    impl_index,
                    method_index,
                });
                methods.push((member.clone(), sig));
            }
            self.check_trait_members(module, trait_def, &decl, self_ty, &methods);
            self.impl_infos.push(ImplInfo {
                module,
                self_ty,
                methods,
            });
        }
    }

    fn check_trait_members(
        &mut self,
        _module: ModuleId,
        trait_def: Option<DefId>,
        decl: &ImplDecl,
        _self_ty: TypeId,
        methods: &[(FnDecl, FnSig)],
    ) {
        let Some(trait_def) = trait_def else {
            return;
        };
        let Some(info) = self.trait_infos.get(&trait_def).cloned() else {
            return;
        };
        for (member_name, member_ty) in &info.members {
            let Some(implemented) = methods.iter().find(|(decl, _)| decl.name == *member_name)
            else {
                self.error_at(
                    decl.span,
                    format!(
                        "impl is missing trait member `{}`",
                        self.program.interner.resolve(*member_name)
                    ),
                );
                continue;
            };
            let member_ty = self.store.resolve_var(*member_ty);
            if let TypeKind::Fn { params, .. } = self.store.kind(member_ty).clone()
                && params.len() != implemented.1.params.len()
            {
                self.error_at(
                    implemented.0.span,
                    "trait method signature has the wrong arity",
                );
            }
        }
    }

    pub(crate) fn resolve_fn_sig(&mut self, decl: &FnDecl, ctx: &mut ResolveCtx) -> FnSig {
        let mut params = Vec::new();
        for param in &decl.params {
            let ty = if let Some(ty) = param.ty {
                self.resolve_type(ty, ctx)
            } else {
                self.error_at(param.span, "parameter requires a type annotation");
                self.store.error
            };
            params.push(ty);
        }
        let ret = decl
            .ret
            .map_or(self.store.unit, |ret| self.resolve_type(ret, ctx));
        for bound in &decl.where_bounds {
            for &ty in &bound.bounds {
                let _ = self.resolve_type(ty, ctx);
            }
        }
        FnSig {
            generics: ctx.generics.clone(),
            params,
            ret,
        }
    }

    pub(crate) fn check_generic_usage(&mut self, generics: &[GenericParam], span: Span) {
        for param in generics {
            if param.used_type && param.used_row {
                self.error_at(
                    span,
                    format!(
                        "type parameter `{}` used as both a type and a row",
                        self.program.interner.resolve(param.symbol)
                    ),
                );
            }
        }
    }

    pub(crate) fn check_module_statements(&mut self) {
        let module_count = self.program.modules.len();
        for index in 0..module_count {
            let module = ModuleId(index as u32);
            let unit_index = self.program.module(module).unit;
            let items = self.program.modules[index].items.clone();
            self.module = module;
            self.unit_index = unit_index;
            self.scopes.clear();
            self.flow = FlowState::default();
            self.return_ty = self.store.unit;
            self.loop_depth = 0;
            self.self_ty = None;
            self.current_generics.clear();
            self.push_scope();
            for item in &items {
                let Item::Stmt(stmt) = item else {
                    continue;
                };
                let binds = self.check_stmt(stmt);
                for (name, local) in binds {
                    if let Some(ty) = self.local_type(local) {
                        self.module_globals
                            .entry(module)
                            .or_default()
                            .insert(name, ty);
                    }
                }
            }
            self.pop_scope();
        }
    }

    pub(crate) fn check_function_bodies(&mut self) {
        let defs = self
            .program
            .defs
            .iter()
            .map(|def| def.id)
            .collect::<Vec<_>>();
        for def in defs {
            let info = self.program.def(def).clone();
            match info.decl {
                DefDecl::Fn(decl) => {
                    let Some(sig) = self.fn_sigs.get(&def).cloned() else {
                        continue;
                    };
                    self.check_fn_body(&decl, &sig, info.module, None);
                }
                DefDecl::Comptime(decl) => {
                    if let Some(body) = decl.body {
                        let unit_index = self.program.module(info.module).unit;
                        self.module = info.module;
                        self.unit_index = unit_index;
                        self.scopes.clear();
                        self.flow = FlowState::default();
                        self.return_ty = self.store.unit;
                        self.self_ty = None;
                        self.current_generics.clear();
                        self.push_scope();
                        let _ = self.check_expr(body, None);
                        self.pop_scope();
                    }
                }
                _ => {}
            }
        }
    }

    pub(crate) fn check_impl_bodies(&mut self) {
        let checks = self.impl_infos.clone();
        for check in checks {
            for (decl, sig) in &check.methods {
                self.check_fn_body(decl, sig, check.module, Some(check.self_ty));
            }
        }
    }

    pub(crate) fn check_fn_body(
        &mut self,
        decl: &FnDecl,
        sig: &FnSig,
        module: ModuleId,
        self_ty: Option<TypeId>,
    ) {
        self.reset_function_state(module, sig.ret, self_ty);
        self.current_generics = sig.generics.clone();
        self.push_scope();
        let mut param_locals = Vec::new();
        for (index, param) in decl.params.iter().enumerate() {
            let ty = sig.params.get(index).copied().unwrap_or(self.store.error);
            let init = !matches!(
                self.store.kind(self.store.resolve_var(ty)),
                TypeKind::Ref {
                    kind: RefMode::Out,
                    ..
                }
            );
            let local = self.declare_local(param.name, ty, init);
            param_locals.push((local, ty, param.span, param.name));
        }
        if let Some(body) = decl.body {
            let _ = self.check_expr(body, Some(sig.ret));
        }
        for (local, declared, span, name) in param_locals {
            let final_ty = self.local_type(local).unwrap_or(declared);
            let resolved = self.store.resolve_var(declared);
            if matches!(
                self.store.kind(resolved),
                TypeKind::Ref {
                    kind: RefMode::Mutable | RefMode::Out,
                    ..
                }
            ) && self.store.coerce(final_ty, declared).is_err()
            {
                let display = self.program.interner.resolve(name).to_owned();
                self.error_at(
                    span,
                    format!(
                        "parameter `{display}` refinement was widened beyond its declared type"
                    ),
                );
            }
            if self.flow.uninit.contains(&local) {
                let display = self.program.interner.resolve(name).to_owned();
                self.error_at(
                    span,
                    format!("out parameter `{display}` must be initialized"),
                );
            }
        }
        self.pop_scope();
    }
}
