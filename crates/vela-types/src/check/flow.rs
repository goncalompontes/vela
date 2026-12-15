//! Flow-sensitive checking state: locals, places, and branch joins.

use std::collections::{HashMap, HashSet};

use vela_base::Symbol;

use super::TypeChecker;
use crate::types::{IntTy, TypeId, TypeKind};

pub(crate) type LocalId = u32;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Place {
    Local(LocalId),
    Deref(Box<Self>),
    Field(Box<Self>, Symbol),
    Index(Box<Self>),
}

impl Place {
    pub fn root_local(&self) -> Option<LocalId> {
        match self {
            Self::Local(id) => Some(*id),
            Self::Deref(inner) | Self::Field(inner, _) | Self::Index(inner) => inner.root_local(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct FlowState {
    pub local_types: HashMap<LocalId, TypeId>,
    pub uninit: HashSet<LocalId>,
}

impl TypeChecker<'_> {
    pub(crate) fn push_scope(&mut self) {
        self.scopes.push(HashMap::new());
    }

    pub(crate) fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    pub(crate) fn declare_local(&mut self, name: Symbol, ty: TypeId, init: bool) -> LocalId {
        let id = self.next_local;
        self.next_local += 1;
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name, id);
        }
        self.flow.local_types.insert(id, ty);
        if !init {
            self.flow.uninit.insert(id);
        }
        id
    }

    pub(crate) fn lookup_local(&self, name: Symbol) -> Option<LocalId> {
        for scope in self.scopes.iter().rev() {
            if let Some(&id) = scope.get(&name) {
                return Some(id);
            }
        }
        None
    }

    pub(crate) fn local_type(&self, id: LocalId) -> Option<TypeId> {
        self.flow.local_types.get(&id).copied()
    }

    pub(crate) fn resolve_place(&mut self, id: vela_ast::ExprId) -> Option<Place> {
        use vela_ast::{ExprKind, UnOp};
        let kind = self.current_expr_kind(id);
        match kind {
            ExprKind::Ident { name, .. } => self.lookup_local(name).map(Place::Local),
            ExprKind::Unary {
                op: UnOp::Deref,
                operand,
                ..
            } => {
                let inner = self.resolve_place(operand)?;
                Some(Place::Deref(Box::new(inner)))
            }
            ExprKind::Field { target, field, .. } => {
                let inner = self.resolve_place(target)?;
                Some(Place::Field(Box::new(inner), field))
            }
            ExprKind::Index { target, index, .. } => {
                let inner = self.resolve_place(target)?;
                if !self.expr_types.contains_key(&(self.unit_index, index)) {
                    let _ = self.check_expr(index, Some(self.store.int_ty(IntTy::I32)));
                }
                Some(Place::Index(Box::new(inner)))
            }
            _ => None,
        }
    }

    pub(crate) fn place_type(&mut self, place: &Place) -> Result<TypeId, String> {
        match place {
            Place::Local(id) => self
                .local_type(*id)
                .ok_or_else(|| "unknown local variable".to_owned()),
            Place::Deref(inner) => {
                let ty = self.place_type(inner)?;
                let ty = self.store.resolve_var(ty);
                match self.store.kind(ty).clone() {
                    TypeKind::Ref { inner, .. } => Ok(inner),
                    TypeKind::Error => Ok(self.store.error),
                    _ => Err(format!("cannot dereference {}", self.store.display(ty))),
                }
            }
            Place::Field(inner, field) => {
                let ty = self.place_type(inner)?;
                self.field_type(ty, *field)
            }
            Place::Index(inner) => {
                let ty = self.place_type(inner)?;
                self.index_type(ty)
            }
        }
    }

    pub(crate) fn assign_place_type(&mut self, place: &Place, new_ty: TypeId) {
        match place {
            Place::Local(id) => {
                self.flow.local_types.insert(*id, new_ty);
                self.flow.uninit.remove(id);
            }
            Place::Deref(inner) => {
                let Ok(inner_ty) = self.place_type(inner) else {
                    return;
                };
                let inner_ty = self.store.resolve_var(inner_ty);
                if let TypeKind::Ref { kind, .. } = self.store.kind(inner_ty).clone() {
                    let new_ref = self.store.alloc(TypeKind::Ref {
                        kind,
                        inner: new_ty,
                    });
                    self.assign_place_type(inner, new_ref);
                }
            }
            Place::Field(inner, _) | Place::Index(inner) => {
                if let Some(root) = inner.root_local() {
                    self.flow.uninit.remove(&root);
                }
            }
        }
    }

    pub(crate) fn join_flows(&mut self, flows: &[FlowState]) -> FlowState {
        if flows.is_empty() {
            return self.flow.clone();
        }
        let mut result = flows[0].clone();
        for flow in &flows[1..] {
            let keys: Vec<LocalId> = result.local_types.keys().copied().collect();
            for key in keys {
                let Some(right) = flow.local_types.get(&key).copied() else {
                    continue;
                };
                let left = result.local_types[&key];
                let joined = self.store.join(left, right).unwrap_or(self.store.error);
                result.local_types.insert(key, joined);
            }
            for &id in &flow.uninit {
                result.uninit.insert(id);
            }
        }
        result
    }
}
