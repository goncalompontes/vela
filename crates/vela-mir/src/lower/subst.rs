//! Concrete generic substitution for monomorphized MIR.

use std::collections::{BTreeMap, HashMap};

use vela_types::types::{ParamId, Row, RowTail, TypeId, TypeKind, TypeStore};
use vela_types::{CheckedProgram, Subst};

use crate::MonoKey;

#[derive(Debug, Clone, Default)]
pub struct ResolvedSubst {
    pub types: HashMap<ParamId, TypeId>,
    pub rows: HashMap<ParamId, Row>,
}

impl ResolvedSubst {
    pub fn from_key(key: &MonoKey) -> Self {
        Self {
            types: key.types.iter().copied().collect(),
            rows: key.rows.iter().cloned().collect(),
        }
    }

    pub fn compose(checked: &mut CheckedProgram, subst: &Subst, outer: &Self) -> Self {
        let types = subst
            .types
            .iter()
            .map(|(&param, &ty)| (param, resolve_type(&mut checked.types, ty, outer, 0)))
            .collect();
        let rows = subst
            .rows
            .iter()
            .map(|(&param, &var)| {
                let row = checked
                    .types
                    .normalize_row(&Row {
                        fields: BTreeMap::new(),
                        tail: RowTail::Var(var),
                    })
                    .map_or_else(
                        |_| Row {
                            fields: BTreeMap::new(),
                            tail: RowTail::Closed,
                        },
                        |row| resolve_row(&mut checked.types, &row, outer),
                    );
                (param, row)
            })
            .collect();
        Self { types, rows }
    }
}

pub fn resolve_type(
    store: &mut TypeStore,
    ty: TypeId,
    subst: &ResolvedSubst,
    depth: usize,
) -> TypeId {
    if depth > 64 {
        return store.error;
    }
    let ty = store.resolve_var(ty);
    match store.kind(ty).clone() {
        TypeKind::Param(param) => subst.types.get(&param).copied().unwrap_or(store.error),
        TypeKind::Fn { params, ret } => {
            let params = params
                .into_iter()
                .map(|param| resolve_type(store, param, subst, depth + 1))
                .collect();
            let ret = resolve_type(store, ret, subst, depth + 1);
            store.alloc(TypeKind::Fn { params, ret })
        }
        TypeKind::Ref { kind, inner } => {
            let inner = resolve_type(store, inner, subst, depth + 1);
            store.alloc(TypeKind::Ref { kind, inner })
        }
        TypeKind::Tuple(elems) => {
            let elems = elems
                .into_iter()
                .map(|elem| resolve_type(store, elem, subst, depth + 1))
                .collect();
            store.alloc(TypeKind::Tuple(elems))
        }
        TypeKind::Array(elem) => {
            let elem = resolve_type(store, elem, subst, depth + 1);
            store.alloc(TypeKind::Array(elem))
        }
        TypeKind::Record(row) => {
            let row = resolve_row(store, &row, subst);
            store.alloc(TypeKind::Record(row))
        }
        TypeKind::Variant(row) => {
            let row = resolve_row(store, &row, subst);
            store.alloc(TypeKind::Variant(row))
        }
        TypeKind::Named { def, args } => {
            let args = args
                .into_iter()
                .map(|arg| resolve_type(store, arg, subst, depth + 1))
                .collect();
            store.alloc(TypeKind::Named { def, args })
        }
        TypeKind::Enum { def, args, tags } => {
            let args = args
                .into_iter()
                .map(|arg| resolve_type(store, arg, subst, depth + 1))
                .collect();
            store.alloc(TypeKind::Enum { def, args, tags })
        }
        other => store.alloc(other),
    }
}

pub fn resolve_row(store: &mut TypeStore, row: &Row, subst: &ResolvedSubst) -> Row {
    let Ok(row) = store.normalize_row(row) else {
        return Row {
            fields: BTreeMap::new(),
            tail: RowTail::Closed,
        };
    };
    let mut fields = row
        .fields
        .into_iter()
        .map(|(label, ty)| (label, resolve_type(store, ty, subst, 0)))
        .collect::<BTreeMap<_, _>>();
    match row.tail {
        RowTail::Closed => Row {
            fields,
            tail: RowTail::Closed,
        },
        RowTail::Var(var) => Row {
            fields,
            tail: RowTail::Var(var),
        },
        RowTail::Rigid(param) => match subst.rows.get(&param) {
            Some(extra) => {
                for (label, ty) in &extra.fields {
                    fields.entry(*label).or_insert(*ty);
                }
                Row {
                    fields,
                    tail: extra.tail,
                }
            }
            None => Row {
                fields,
                tail: RowTail::Rigid(param),
            },
        },
    }
}
