//! MIR function bodies, loans, origins, and program container.

use std::collections::BTreeMap;

use vela_ast::ExprId;
use vela_base::{Diag, Span, Symbol};
use vela_types::types::TypeId;
use vela_types::{CheckedProgram, DefId, ModuleId, ParamId, Row};

use crate::{BasicBlock, LoanId, LocalId, MonoId, OriginId, Place};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum CalleeRef {
    Function(DefId),
    Method {
        impl_index: usize,
        method_index: usize,
    },
    Lambda {
        unit: usize,
        module: ModuleId,
        expr: ExprId,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct MonoKey {
    pub callee: CalleeRef,
    pub types: Vec<(ParamId, TypeId)>,
    pub rows: Vec<(ParamId, Row)>,
}

impl MonoKey {
    pub fn root(callee: CalleeRef) -> Self {
        Self {
            callee,
            types: Vec::new(),
            rows: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct LocalDecl {
    pub ty: TypeId,
    pub name: Option<Symbol>,
    pub is_param: bool,
    pub mutable: bool,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoanKind {
    Shared,
    Exclusive,
}

#[derive(Debug, Clone)]
pub struct Loan {
    pub id: LoanId,
    pub place: Place,
    pub kind: LoanKind,
    pub origin: OriginId,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct Origin {
    pub id: OriginId,
    pub loans: Vec<LoanId>,
}

#[derive(Debug, Clone)]
pub struct SubsetConstraint {
    pub sub: OriginId,
    pub sup: OriginId,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct MirBody {
    pub id: MonoId,
    pub key: MonoKey,
    pub name: String,
    pub span: Span,
    pub locals: Vec<LocalDecl>,
    pub blocks: Vec<BasicBlock>,
    pub loans: Vec<Loan>,
    pub origins: Vec<Origin>,
    pub constraints: Vec<SubsetConstraint>,
}

impl MirBody {
    pub fn return_local(&self) -> LocalId {
        LocalId(0)
    }

    pub fn param_locals(&self) -> impl Iterator<Item = (LocalId, &LocalDecl)> {
        self.locals
            .iter()
            .enumerate()
            .filter(|(_, decl)| decl.is_param)
            .map(|(index, decl)| (LocalId(index as u32), decl))
    }
}

pub struct MirProgram {
    pub checked: CheckedProgram,
    pub bodies: Vec<MirBody>,
    pub roots: Vec<MonoId>,
    pub index: BTreeMap<MonoKey, MonoId>,
    pub diagnostics: Vec<Diag>,
}

impl MirProgram {
    pub fn body(&self, id: MonoId) -> &MirBody {
        &self.bodies[id.0 as usize]
    }

    pub fn types(&self) -> &vela_types::types::TypeStore {
        &self.checked.types
    }

    pub fn body_for(&self, key: &MonoKey) -> Option<&MirBody> {
        self.index.get(key).map(|&id| self.body(id))
    }
}
