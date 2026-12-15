//! Generic substitution, instantiation, and trait signature resolution.

use std::collections::{BTreeSet, HashMap};

use vela_ast::TypeExprId;
use vela_base::Span;

use super::resolve::ResolveCtx;
use super::{FnSig, MethodEntry, Subst, TraitInfo, TypeChecker};
use crate::program::{DefDecl, DefId};
use crate::types::{ParamId, Row, RowTail, RowVar, TypeId, TypeKind};

impl TypeChecker<'_> {
    pub(crate) fn substitute_type(
        &mut self,
        ty: TypeId,
        type_map: &HashMap<ParamId, TypeId>,
        row_map: &HashMap<ParamId, RowVar>,
    ) -> TypeId {
        let mut memo = HashMap::new();
        self.subst_rec(ty, type_map, row_map, &mut memo, 0)
    }

    fn subst_rec(
        &mut self,
        ty: TypeId,
        type_map: &HashMap<ParamId, TypeId>,
        row_map: &HashMap<ParamId, RowVar>,
        memo: &mut HashMap<TypeId, TypeId>,
        depth: usize,
    ) -> TypeId {
        if depth > 128 {
            return self.store.error;
        }
        if let Some(&mapped) = memo.get(&ty) {
            return mapped;
        }
        let kind = self.store.kind(self.store.resolve_var(ty)).clone();
        let result = match kind {
            TypeKind::Param(id) => type_map.get(&id).copied().unwrap_or(self.store.error),
            TypeKind::Fn { params, ret } => {
                let params = params
                    .into_iter()
                    .map(|param| self.subst_rec(param, type_map, row_map, memo, depth + 1))
                    .collect();
                let ret = self.subst_rec(ret, type_map, row_map, memo, depth + 1);
                self.store.alloc(TypeKind::Fn { params, ret })
            }
            TypeKind::Ref { kind, inner } => {
                let inner = self.subst_rec(inner, type_map, row_map, memo, depth + 1);
                self.store.alloc(TypeKind::Ref { kind, inner })
            }
            TypeKind::Tuple(elems) => {
                let elems = elems
                    .into_iter()
                    .map(|elem| self.subst_rec(elem, type_map, row_map, memo, depth + 1))
                    .collect();
                self.store.alloc(TypeKind::Tuple(elems))
            }
            TypeKind::Array(elem) => {
                let elem = self.subst_rec(elem, type_map, row_map, memo, depth + 1);
                self.store.alloc(TypeKind::Array(elem))
            }
            TypeKind::Record(row) => {
                let row = self.subst_row(row, type_map, row_map, memo, depth + 1);
                self.store.alloc(TypeKind::Record(row))
            }
            TypeKind::Variant(row) => {
                let row = self.subst_row(row, type_map, row_map, memo, depth + 1);
                self.store.alloc(TypeKind::Variant(row))
            }
            TypeKind::Named { def, args } => {
                let args = args
                    .into_iter()
                    .map(|arg| self.subst_rec(arg, type_map, row_map, memo, depth + 1))
                    .collect();
                self.store.alloc(TypeKind::Named { def, args })
            }
            TypeKind::Enum { def, args, tags } => {
                let args = args
                    .into_iter()
                    .map(|arg| self.subst_rec(arg, type_map, row_map, memo, depth + 1))
                    .collect();
                self.store.alloc(TypeKind::Enum { def, args, tags })
            }
            other => self.store.alloc(other),
        };
        memo.insert(ty, result);
        result
    }

    fn subst_row(
        &mut self,
        row: Row,
        type_map: &HashMap<ParamId, TypeId>,
        row_map: &HashMap<ParamId, RowVar>,
        memo: &mut HashMap<TypeId, TypeId>,
        depth: usize,
    ) -> Row {
        let Ok(row) = self.store.normalize_row(&row) else {
            return row;
        };
        let fields = row
            .fields
            .into_iter()
            .map(|(label, ty)| {
                (
                    label,
                    self.subst_rec(ty, type_map, row_map, memo, depth + 1),
                )
            })
            .collect();
        let tail = match row.tail {
            RowTail::Rigid(param) => match row_map.get(&param) {
                Some(&var) => RowTail::Var(var),
                None => RowTail::Rigid(param),
            },
            other => other,
        };
        Row { fields, tail }
    }

    pub(crate) fn instantiate_sig_full(&mut self, sig: &FnSig) -> (Subst, Vec<TypeId>, TypeId) {
        let mut subst = Subst::default();
        for param in &sig.generics {
            if param.used_type {
                subst.types.insert(param.id, self.store.fresh_type_var());
            }
            if param.used_row {
                subst
                    .rows
                    .insert(param.id, self.store.fresh_row_var(BTreeSet::new()));
            }
        }
        let params = sig
            .params
            .iter()
            .map(|&param| self.substitute_type(param, &subst.types, &subst.rows))
            .collect();
        let ret = self.substitute_type(sig.ret, &subst.types, &subst.rows);
        (subst, params, ret)
    }

    pub(crate) fn instantiate_method_full(
        &mut self,
        entry: &MethodEntry,
    ) -> (TypeId, Vec<TypeId>, TypeId, Subst) {
        let mut subst = Subst::default();
        for param in &entry.sig.generics {
            if param.used_type {
                subst.types.insert(param.id, self.store.fresh_type_var());
            }
            if param.used_row {
                subst
                    .rows
                    .insert(param.id, self.store.fresh_row_var(BTreeSet::new()));
            }
        }
        let self_ty = self.substitute_type(entry.self_ty, &subst.types, &subst.rows);
        let params = entry
            .sig
            .params
            .iter()
            .map(|&param| self.substitute_type(param, &subst.types, &subst.rows))
            .collect();
        let ret = self.substitute_type(entry.sig.ret, &subst.types, &subst.rows);
        (self_ty, params, ret, subst)
    }

    pub(crate) fn substitute_for_data(
        &mut self,
        info: &super::DataInfo,
        ty: TypeId,
        args: &[TypeId],
    ) -> TypeId {
        let mut type_map = HashMap::new();
        for (param, &arg) in info.generics.iter().zip(args.iter()) {
            if param.used_type {
                type_map.insert(param.id, arg);
            }
        }
        let row_map = HashMap::new();
        self.substitute_type(ty, &type_map, &row_map)
    }

    pub(crate) fn resolve_body_type(&mut self, id: TypeExprId) -> TypeId {
        let mut ctx = ResolveCtx::new(self.module, self.unit_index, self.self_ty);
        ctx.generics = self.current_generics.clone();
        self.resolve_type(id, &mut ctx)
    }

    pub(crate) fn build_trait_info(&mut self, def: DefId, span: Span) -> TraitInfo {
        if let Some(info) = self.trait_infos.get(&def) {
            return info.clone();
        }
        let decl = self.program.def(def).decl.clone();
        let DefDecl::Trait(decl) = decl else {
            return TraitInfo {
                members: Vec::new(),
                self_param: None,
            };
        };
        let module = self.program.def(def).module;
        let unit = self.program.module(module).unit;
        let self_id = self.next_param_id();
        let mut ctx = ResolveCtx::new(module, unit, Some(self_id_type(&mut self.store, self_id)));
        ctx.add_params(&decl.type_params, &mut self.next_param);
        let mut members = Vec::new();
        for member in &decl.members {
            let ty = self.resolve_type(member.ty, &mut ctx);
            members.push((member.name, ty));
        }
        let _ = (span, &ctx.generics);
        let info = TraitInfo {
            members,
            self_param: Some(self_id),
        };
        self.trait_infos.insert(def, info.clone());
        info
    }
}

fn self_id_type(store: &mut crate::types::TypeStore, id: ParamId) -> TypeId {
    store.alloc(TypeKind::Param(id))
}
