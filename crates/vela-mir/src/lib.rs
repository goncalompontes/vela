//! Vela monomorphization, MIR lowering, initialization/move analysis, and
//! Polonius-style borrow checking.

mod analysis;
mod dump;
pub mod facts;
mod ids;
mod lower;
mod model;

pub use facts::TypeFacts;
pub use ids::{BlockId, LoanId, LocalId, MonoId, OriginId};
pub use model::{
    Aggregate, BasicBlock, Callee, CalleeRef, Constant, Loan, LoanKind, LocalDecl, MirBody,
    MirProgram, MonoKey, Operand, Origin, Place, Projection, ProjectionKey, Rvalue, Statement,
    StatementKind, SubsetConstraint, Terminator,
};
pub use vela_types::types::{TypeId, TypeKind, TypeStore};

use vela_base::DiagSink;
use vela_types::CheckedProgram;

#[cfg(test)]
mod tests;

impl MirProgram {
    pub fn text(&self) -> String {
        dump::text(self)
    }

    pub fn json(&self) -> serde_json::Value {
        dump::json(self)
    }

    pub fn dot(&self) -> String {
        dump::dot(self)
    }
}

pub fn build(checked: CheckedProgram, diags: &mut DiagSink) -> MirProgram {
    let mut program = lower::build_mir(checked, diags);
    analysis::check(&mut program, diags);
    program
}
