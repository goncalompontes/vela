//! MIR model types.

mod body;
mod place;

pub use body::{
    CalleeRef, Loan, LoanKind, LocalDecl, MirBody, MirProgram, MonoKey, Origin, SubsetConstraint,
};
pub use place::{
    Aggregate, BasicBlock, Callee, Constant, Operand, Place, Projection, ProjectionKey, Rvalue,
    Statement, StatementKind, Terminator,
};
