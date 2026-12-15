//! Trait conformance, coherence, and where-clause bound checking.

use vela_ast::{FnDecl, ImplDecl};
use vela_base::Span;

use vela_ast::ExprId;
use vela_base::Symbol;

use super::call::CallOutcome;
use super::{CallTarget, FnSig, MethodEntry, Subst, TypeChecker};
use crate::program::{DefId, ModuleId};
use crate::types::{ParamId, Row, TypeId, TypeKind};

impl TypeChecker<'_> {
    pub(crate) fn check_trait_members(
        &mut self,
        _module: ModuleId,
        trait_def: Option<DefId>,
        decl: &ImplDecl,
        self_ty: TypeId,
        methods: &[(FnDecl, FnSig)],
    ) {
        let Some(trait_def) = trait_def else {
            return;
        };
        let Some(info) = self.trait_infos.get(&trait_def).cloned() else {
            return;
        };
        let trait_name = self.program.def_name(trait_def).to_owned();
        for (member_name, member_ty) in &info.members {
            let member_ty = if let Some(self_param) = info.self_param {
                self.replace_param(*member_ty, self_param, self_ty, 0)
            } else {
                *member_ty
            };
            let Some(implemented) = methods.iter().find(|(decl, _)| decl.name == *member_name)
            else {
                let name = self.program.interner.resolve(*member_name).to_owned();
                self.error_at(
                    decl.span,
                    format!("impl for trait `{trait_name}` is missing member `{name}`"),
                );
                continue;
            };
            let member_ty = self.store.resolve_var(member_ty);
            if let TypeKind::Fn { params, ret } = self.store.kind(member_ty).clone() {
                let implemented_ty = &implemented.1;
                let signature_ok = params.len() == implemented_ty.params.len()
                    && params
                        .iter()
                        .zip(&implemented_ty.params)
                        .all(|(a, b)| self.store.display(*a) == self.store.display(*b))
                    && self.store.display(ret) == self.store.display(implemented_ty.ret);
                if !signature_ok {
                    let name = self.program.interner.resolve(*member_name).to_owned();
                    self.error_at(
                        implemented.0.span,
                        format!("trait method `{name}` has a mismatched signature"),
                    );
                }
            }
        }
        for (decl, _) in methods {
            if !info.members.iter().any(|(name, _)| *name == decl.name) {
                let name = self.program.interner.resolve(decl.name).to_owned();
                self.error_at(
                    decl.span,
                    format!("method `{name}` is not a member of trait `{trait_name}`"),
                );
            }
        }
    }

    pub(crate) fn check_fn_bounds(&mut self, sig: &FnSig, subst: &Subst, span: Span) {
        for &(param, trait_def) in &sig.bounds {
            let Some(&actual) = subst.types.get(&param) else {
                continue;
            };
            if self.contains_param(actual, 0) {
                continue;
            }
            if !self.satisfies_trait(actual, trait_def) {
                let trait_name = self.program.def_name(trait_def).to_owned();
                let ty_name = self.store.display(actual);
                self.error_at(
                    span,
                    format!("type `{ty_name}` does not implement trait `{trait_name}`"),
                );
            }
        }
    }

    fn satisfies_trait(&self, actual: TypeId, trait_def: DefId) -> bool {
        let Some(trait_info) = self.trait_infos.get(&trait_def) else {
            return false;
        };
        self.impl_infos.iter().any(|info| {
            info.trait_def == Some(trait_def)
                && trait_info
                    .members
                    .iter()
                    .all(|(name, _)| info.methods.iter().any(|(decl, _)| decl.name == *name))
                && self.pattern_matches(info.self_ty, actual, 0)
        })
    }

    fn pattern_matches(&self, pattern: TypeId, actual: TypeId, depth: usize) -> bool {
        if depth > 32 {
            return false;
        }
        let pattern = self.store.resolve_var(pattern);
        let actual = self.store.resolve_var(actual);
        if matches!(
            self.store.kind(pattern),
            TypeKind::Param(_) | TypeKind::Error
        ) || matches!(self.store.kind(actual), TypeKind::Error)
        {
            return true;
        }
        if pattern == actual {
            return true;
        }
        match (
            self.store.kind(pattern).clone(),
            self.store.kind(actual).clone(),
        ) {
            (TypeKind::Named { def: d1, args: a1 }, TypeKind::Named { def: d2, args: a2 })
            | (
                TypeKind::Enum {
                    def: d1, args: a1, ..
                },
                TypeKind::Enum {
                    def: d2, args: a2, ..
                },
            ) if d1 == d2 && a1.len() == a2.len() => a1
                .into_iter()
                .zip(a2)
                .all(|(x, y)| self.pattern_matches(x, y, depth + 1)),
            (TypeKind::Tuple(a), TypeKind::Tuple(b)) if a.len() == b.len() => a
                .into_iter()
                .zip(b)
                .all(|(x, y)| self.pattern_matches(x, y, depth + 1)),
            (TypeKind::Array(a), TypeKind::Array(b)) => self.pattern_matches(a, b, depth + 1),
            (
                TypeKind::Ref {
                    kind: k1,
                    inner: i1,
                },
                TypeKind::Ref {
                    kind: k2,
                    inner: i2,
                },
            ) if k1 == k2 => self.pattern_matches(i1, i2, depth + 1),
            _ => self.store.display(pattern) == self.store.display(actual),
        }
    }

    fn contains_param(&self, ty: TypeId, depth: usize) -> bool {
        if depth > 32 {
            return false;
        }
        let ty = self.store.resolve_var(ty);
        match self.store.kind(ty).clone() {
            TypeKind::Param(_) => true,
            TypeKind::Fn { params, ret } => {
                params
                    .iter()
                    .any(|&param| self.contains_param(param, depth + 1))
                    || self.contains_param(ret, depth + 1)
            }
            TypeKind::Ref { inner, .. } | TypeKind::Array(inner) => {
                self.contains_param(inner, depth + 1)
            }
            TypeKind::Tuple(elems) => elems
                .iter()
                .any(|&elem| self.contains_param(elem, depth + 1)),
            TypeKind::Named { args, .. } | TypeKind::Enum { args, .. } => {
                args.iter().any(|&arg| self.contains_param(arg, depth + 1))
            }
            TypeKind::Record(row) | TypeKind::Variant(row) => {
                self.store.normalize_row(&row).is_ok_and(|row| {
                    row.fields
                        .values()
                        .any(|&field| self.contains_param(field, depth + 1))
                })
            }
            _ => false,
        }
    }

    fn replace_param(
        &mut self,
        ty: TypeId,
        target: ParamId,
        replacement: TypeId,
        depth: usize,
    ) -> TypeId {
        if depth > 32 {
            return ty;
        }
        let ty = self.store.resolve_var(ty);
        match self.store.kind(ty).clone() {
            TypeKind::Param(param) if param == target => replacement,
            TypeKind::Fn { params, ret } => {
                let params = params
                    .into_iter()
                    .map(|param| self.replace_param(param, target, replacement, depth + 1))
                    .collect();
                let ret = self.replace_param(ret, target, replacement, depth + 1);
                self.store.alloc(TypeKind::Fn { params, ret })
            }
            TypeKind::Ref { kind, inner } => {
                let inner = self.replace_param(inner, target, replacement, depth + 1);
                self.store.alloc(TypeKind::Ref { kind, inner })
            }
            TypeKind::Tuple(elems) => {
                let elems = elems
                    .into_iter()
                    .map(|elem| self.replace_param(elem, target, replacement, depth + 1))
                    .collect();
                self.store.alloc(TypeKind::Tuple(elems))
            }
            TypeKind::Array(elem) => {
                let elem = self.replace_param(elem, target, replacement, depth + 1);
                self.store.alloc(TypeKind::Array(elem))
            }
            TypeKind::Named { def, args } => {
                let args = args
                    .into_iter()
                    .map(|arg| self.replace_param(arg, target, replacement, depth + 1))
                    .collect();
                self.store.alloc(TypeKind::Named { def, args })
            }
            TypeKind::Enum { def, args, tags } => {
                let args = args
                    .into_iter()
                    .map(|arg| self.replace_param(arg, target, replacement, depth + 1))
                    .collect();
                self.store.alloc(TypeKind::Enum { def, args, tags })
            }
            TypeKind::Record(row) => {
                let row = self.replace_row(row, target, replacement, depth + 1);
                self.store.alloc(TypeKind::Record(row))
            }
            TypeKind::Variant(row) => {
                let row = self.replace_row(row, target, replacement, depth + 1);
                self.store.alloc(TypeKind::Variant(row))
            }
            other => self.store.alloc(other),
        }
    }

    fn replace_row(&mut self, row: Row, target: ParamId, replacement: TypeId, depth: usize) -> Row {
        let Ok(row) = self.store.normalize_row(&row) else {
            return row;
        };
        let fields = row
            .fields
            .into_iter()
            .map(|(label, ty)| (label, self.replace_param(ty, target, replacement, depth)))
            .collect();
        Row {
            fields,
            tail: row.tail,
        }
    }

    pub(crate) fn trait_method_call(
        &mut self,
        param: ParamId,
        field: Symbol,
        target: ExprId,
        args: &[ExprId],
        span: Span,
    ) -> Option<CallOutcome> {
        let recv_base = self.store.alloc(TypeKind::Param(param));
        let trait_def = self
            .current_bounds
            .iter()
            .filter(|(bound_param, trait_def)| {
                *bound_param == param
                    && self
                        .trait_infos
                        .get(trait_def)
                        .is_some_and(|info| info.members.iter().any(|(name, _)| *name == field))
            })
            .map(|(_, trait_def)| *trait_def)
            .next()?;
        let info = self.trait_infos.get(&trait_def).cloned()?;
        let member_ty = info
            .members
            .iter()
            .find(|(name, _)| *name == field)
            .map(|(_, ty)| *ty)?;
        let member_ty = if let Some(self_param) = info.self_param {
            self.replace_param(member_ty, self_param, recv_base, 0)
        } else {
            member_ty
        };
        let member_ty = self.store.resolve_var(member_ty);
        let TypeKind::Fn { params, ret } = self.store.kind(member_ty).clone() else {
            self.error_at(span, "trait member is not a function");
            return Some(CallOutcome::plain(self.store.error));
        };
        if params.is_empty() {
            self.error_at(span, "trait method requires a receiver parameter");
            return Some(CallOutcome::plain(self.store.error));
        }
        let receiver_param = self.store.resolve_var(params[0]);
        if let TypeKind::Ref { kind, .. } = self.store.kind(receiver_param).clone()
            && matches!(
                kind,
                crate::types::RefMode::Mutable
                    | crate::types::RefMode::Own
                    | crate::types::RefMode::Out
            )
            && let Some(place) = self.resolve_place(target)
            && let Err(error) = self.place_writable(&place)
        {
            self.error_at(span, error);
        }
        self.check_arg_list(args, &params[1..], span);
        Some(CallOutcome::target(
            ret,
            CallTarget::TraitMethod {
                trait_def,
                method_name: field,
            },
            params,
        ))
    }

    pub(crate) fn check_method_bounds(&mut self, entry: &MethodEntry, subst: &Subst, span: Span) {
        self.check_fn_bounds(&entry.sig, subst, span);
    }
}
