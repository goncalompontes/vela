//! Type representation, unification, and row constraints.

mod display;
mod join;
mod occurs;
mod rows;
mod unify;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use vela_base::{Idx, Symbol};

use crate::program::DefId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TypeId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ParamId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RowVar(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IntTy {
    I8,
    I16,
    I32,
    I64,
    Isize,
    U8,
    U16,
    U32,
    U64,
    Usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FloatTy {
    F32,
    F64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RefMode {
    Shared,
    Mutable,
    Own,
    Out,
}

impl RefMode {
    pub fn keyword(self) -> &'static str {
        match self {
            Self::Shared => "ref",
            Self::Mutable => "mut",
            Self::Own => "own",
            Self::Out => "out",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RowTail {
    Closed,
    Var(RowVar),
    Rigid(ParamId),
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Row {
    pub fields: BTreeMap<Symbol, TypeId>,
    pub tail: RowTail,
}

impl Row {
    pub fn closed(fields: BTreeMap<Symbol, TypeId>) -> Self {
        Self {
            fields,
            tail: RowTail::Closed,
        }
    }

    pub fn open(fields: BTreeMap<Symbol, TypeId>, var: RowVar) -> Self {
        Self {
            fields,
            tail: RowTail::Var(var),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypeKind {
    Error,
    Never,
    Unit,
    Bool,
    Char,
    Int(IntTy),
    Float(FloatTy),
    String,
    Str,
    Param(ParamId),
    Var(u32),
    Fn {
        params: Vec<TypeId>,
        ret: TypeId,
    },
    Ref {
        kind: RefMode,
        inner: TypeId,
    },
    Tuple(Vec<TypeId>),
    Array(TypeId),
    Record(Row),
    Variant(Row),
    Named {
        def: DefId,
        args: Vec<TypeId>,
    },
    Enum {
        def: DefId,
        args: Vec<TypeId>,
        tags: BTreeSet<Symbol>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VarKind {
    Any,
    Int,
    Float,
}

#[derive(Debug, Clone)]
pub struct TypeVarState {
    pub bound: Option<TypeId>,
    pub kind: VarKind,
}

#[derive(Debug, Clone)]
pub struct RowVarState {
    pub bound: Option<Row>,
    pub lacks: BTreeSet<Symbol>,
}

pub struct TypeStore {
    types: Vec<TypeKind>,
    type_vars: Vec<TypeVarState>,
    row_vars: Vec<RowVarState>,
    ints: HashMap<IntTy, TypeId>,
    floats: HashMap<FloatTy, TypeId>,
    pub error: TypeId,
    pub never: TypeId,
    pub unit: TypeId,
    pub bool_ty: TypeId,
    pub char_ty: TypeId,
    pub string_ty: TypeId,
    pub str_ty: TypeId,
}

impl TypeStore {
    pub fn new() -> Self {
        let mut store = Self {
            types: Vec::new(),
            type_vars: Vec::new(),
            row_vars: Vec::new(),
            ints: HashMap::new(),
            floats: HashMap::new(),
            error: TypeId(0),
            never: TypeId(0),
            unit: TypeId(0),
            bool_ty: TypeId(0),
            char_ty: TypeId(0),
            string_ty: TypeId(0),
            str_ty: TypeId(0),
        };
        store.error = store.alloc(TypeKind::Error);
        store.never = store.alloc(TypeKind::Never);
        store.unit = store.alloc(TypeKind::Unit);
        store.bool_ty = store.alloc(TypeKind::Bool);
        store.char_ty = store.alloc(TypeKind::Char);
        store.string_ty = store.alloc(TypeKind::String);
        store.str_ty = store.alloc(TypeKind::Str);
        for ty in [
            IntTy::I8,
            IntTy::I16,
            IntTy::I32,
            IntTy::I64,
            IntTy::Isize,
            IntTy::U8,
            IntTy::U16,
            IntTy::U32,
            IntTy::U64,
            IntTy::Usize,
        ] {
            let id = store.alloc(TypeKind::Int(ty));
            store.ints.insert(ty, id);
        }
        for ty in [FloatTy::F32, FloatTy::F64] {
            let id = store.alloc(TypeKind::Float(ty));
            store.floats.insert(ty, id);
        }
        store
    }

    pub fn alloc(&mut self, kind: TypeKind) -> TypeId {
        let id = TypeId(self.types.len() as u32);
        self.types.push(kind);
        id
    }

    pub fn kind(&self, id: TypeId) -> &TypeKind {
        &self.types[id.0 as usize]
    }

    pub fn int_ty(&self, ty: IntTy) -> TypeId {
        self.ints[&ty]
    }

    pub fn float_ty(&self, ty: FloatTy) -> TypeId {
        self.floats[&ty]
    }

    pub fn fresh_var(&mut self, kind: VarKind) -> TypeId {
        let index = self.type_vars.len() as u32;
        self.type_vars.push(TypeVarState { bound: None, kind });
        self.alloc(TypeKind::Var(index))
    }

    pub fn fresh_type_var(&mut self) -> TypeId {
        self.fresh_var(VarKind::Any)
    }

    pub fn fresh_int_var(&mut self) -> TypeId {
        self.fresh_var(VarKind::Int)
    }

    pub fn fresh_float_var(&mut self) -> TypeId {
        self.fresh_var(VarKind::Float)
    }

    pub fn fresh_row_var(&mut self, lacks: BTreeSet<Symbol>) -> RowVar {
        let index = self.row_vars.len() as u32;
        self.row_vars.push(RowVarState { bound: None, lacks });
        RowVar(index)
    }

    pub fn type_var_kind(&self, index: u32) -> VarKind {
        self.type_vars[index as usize].kind
    }

    pub fn row_var(&self, var: RowVar) -> &RowVarState {
        &self.row_vars[var.0 as usize]
    }

    pub fn resolve_var(&self, mut id: TypeId) -> TypeId {
        for _ in 0..256 {
            match self.kind(id) {
                TypeKind::Var(index) => match self.type_vars[*index as usize].bound {
                    Some(next) => id = next,
                    None => return id,
                },
                _ => return id,
            }
        }
        id
    }

    pub fn normalize_row(&self, row: &Row) -> Result<Row, String> {
        let mut fields = BTreeMap::new();
        let mut current = row.clone();
        for _ in 0..256 {
            for (&label, &ty) in &current.fields {
                if fields.insert(label, ty).is_some() {
                    return Err("duplicate row label".to_owned());
                }
            }
            match current.tail {
                RowTail::Closed | RowTail::Rigid(_) => {
                    return Ok(Row {
                        fields,
                        tail: current.tail,
                    });
                }
                RowTail::Var(var) => match &self.row_vars[var.0 as usize].bound {
                    Some(next) => current = next.clone(),
                    None => {
                        return Ok(Row {
                            fields,
                            tail: RowTail::Var(var),
                        });
                    }
                },
            }
        }
        Err("row expansion limit exceeded".to_owned())
    }

    pub fn default_literals(&mut self) {
        let i32_ty = self.int_ty(IntTy::I32);
        let f64_ty = self.float_ty(FloatTy::F64);
        for index in 0..self.type_vars.len() {
            if self.type_vars[index].bound.is_some() {
                continue;
            }
            let target = match self.type_vars[index].kind {
                VarKind::Int => Some(i32_ty),
                VarKind::Float => Some(f64_ty),
                VarKind::Any => None,
            };
            if let Some(target) = target {
                self.type_vars[index].bound = Some(target);
            }
        }
    }
}
