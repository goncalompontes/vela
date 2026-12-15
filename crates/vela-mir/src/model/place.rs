//! MIR places, projections, operands, and rvalues.

use vela_ast::{BinOp, Literal, UnOp};
use vela_base::{Span, Symbol};
use vela_types::types::TypeId;
use vela_types::{BuiltinFn, DefId};

use crate::{BlockId, LoanId, LocalId, MonoKey, OriginId};

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Place {
    pub local: LocalId,
    pub projections: Vec<Projection>,
}

impl Place {
    pub fn local(local: LocalId) -> Self {
        Self {
            local,
            projections: Vec::new(),
        }
    }

    pub fn with_projection(&self, projection: Projection) -> Self {
        let mut projections = self.projections.clone();
        projections.push(projection);
        Self {
            local: self.local,
            projections,
        }
    }

    pub fn projection_keys(&self) -> Vec<ProjectionKey> {
        self.projections.iter().map(ProjectionKey::from).collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Projection {
    Deref { ty: TypeId },
    Field { name: Symbol, ty: TypeId },
    TupleField { index: usize, ty: TypeId },
    Index { index: LocalId, ty: TypeId },
    Downcast { variant_index: usize, tag: Symbol },
    VariantField { index: usize, ty: TypeId },
}

impl Projection {
    pub fn ty(&self) -> Option<TypeId> {
        match self {
            Self::Deref { ty }
            | Self::Field { ty, .. }
            | Self::TupleField { ty, .. }
            | Self::Index { ty, .. }
            | Self::VariantField { ty, .. } => Some(*ty),
            Self::Downcast { .. } => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ProjectionKey {
    Deref,
    Field(Symbol),
    TupleField(usize),
    Index,
    Downcast(usize),
    VariantField(usize),
}

impl From<&Projection> for ProjectionKey {
    fn from(projection: &Projection) -> Self {
        match projection {
            Projection::Deref { .. } => Self::Deref,
            Projection::Field { name, .. } => Self::Field(*name),
            Projection::TupleField { index, .. } => Self::TupleField(*index),
            Projection::Index { .. } => Self::Index,
            Projection::Downcast { variant_index, .. } => Self::Downcast(*variant_index),
            Projection::VariantField { index, .. } => Self::VariantField(*index),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Constant {
    Literal { value: Literal, ty: TypeId },
    Unit { ty: TypeId },
    FnRef { key: MonoKey, ty: TypeId },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Operand {
    Copy(Place),
    Move(Place),
    Constant(Constant),
}

impl Constant {
    pub fn ty(&self) -> TypeId {
        match self {
            Self::Literal { ty, .. } | Self::Unit { ty } | Self::FnRef { ty, .. } => *ty,
        }
    }
}

impl Operand {
    pub fn place(&self) -> Option<&Place> {
        match self {
            Self::Copy(place) | Self::Move(place) => Some(place),
            Self::Constant(_) => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Aggregate {
    Tuple {
        elems: Vec<Operand>,
    },
    Array {
        elems: Vec<Operand>,
    },
    Record {
        fields: Vec<(Symbol, Operand)>,
    },
    Nominal {
        def: DefId,
        args: Vec<TypeId>,
        fields: Vec<(Symbol, Operand)>,
    },
    Variant {
        enum_def: DefId,
        variant_index: usize,
        tag: Symbol,
        enum_args: Vec<TypeId>,
        payload: Vec<Operand>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Callee {
    Mono(MonoKey),
    Builtin(BuiltinFn),
    Indirect(Operand),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rvalue {
    Use(Operand),
    Ref {
        mutable: bool,
        place: Place,
        loan: LoanId,
        origin: OriginId,
    },
    Binary {
        op: BinOp,
        lhs: Operand,
        rhs: Operand,
    },
    Unary {
        op: UnOp,
        operand: Operand,
    },
    Cast {
        operand: Operand,
    },
    Aggregate(Aggregate),
    Call {
        callee: Callee,
        args: Vec<Operand>,
    },
    Len(Place),
    Discriminant(Place),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Statement {
    pub kind: StatementKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StatementKind {
    Assign { place: Place, rvalue: Rvalue },
    Drop(Place),
    StorageLive(LocalId),
    StorageDead(LocalId),
    Nop,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Terminator {
    Goto(BlockId),
    Switch {
        cond: Operand,
        then_bb: BlockId,
        else_bb: BlockId,
    },
    SwitchVariant {
        place: Place,
        variant_index: usize,
        tag: Symbol,
        then_bb: BlockId,
        else_bb: BlockId,
    },
    Return,
    Unreachable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BasicBlock {
    pub statements: Vec<Statement>,
    pub terminator: Terminator,
    pub span: Span,
}
