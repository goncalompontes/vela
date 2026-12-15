//! JSON MIR dump.

use serde_json::{Value, json};

use crate::dump::common;
use crate::{LoanKind, MirProgram};

pub fn program(program: &MirProgram) -> Value {
    Value::Array(
        program
            .bodies
            .iter()
            .map(|body| body_json(program, body))
            .collect(),
    )
}

fn body_json(program: &MirProgram, body: &crate::MirBody) -> Value {
    let locals = body
        .locals
        .iter()
        .enumerate()
        .map(|(index, local)| {
            json!({
                "id": index,
                "name": local.name.map(|name| program.checked.program.interner.resolve(name)),
                "type": common::type_name(&program.checked, local.ty),
                "param": local.is_param,
                "mutable": local.mutable,
            })
        })
        .collect::<Vec<_>>();
    let blocks = body
        .blocks
        .iter()
        .enumerate()
        .map(|(index, block)| {
            json!({
                "id": index,
                "span": common::span(block.span),
                "statements": block.statements.iter().map(|statement| {
                    json!({
                        "text": common::statement(program, statement),
                        "span": common::span(statement.span),
                    })
                }).collect::<Vec<_>>(),
                "terminator": common::terminator(program, &block.terminator),
            })
        })
        .collect::<Vec<_>>();
    let loans = body
        .loans
        .iter()
        .map(|loan| {
            json!({
                "id": loan.id.0,
                "place": common::place(program, &loan.place),
                "kind": match loan.kind {
                    LoanKind::Shared => "shared",
                    LoanKind::Exclusive => "exclusive",
                },
                "origin": loan.origin.0,
                "span": common::span(loan.span),
            })
        })
        .collect::<Vec<_>>();
    let origins = body
        .origins
        .iter()
        .map(|origin| {
            json!({
                "id": origin.id.0,
                "loans": origin.loans.iter().map(|loan| loan.0).collect::<Vec<_>>(),
            })
        })
        .collect::<Vec<_>>();
    let constraints = body
        .constraints
        .iter()
        .map(|constraint| json!({"sub": constraint.sub.0, "sup": constraint.sup.0}))
        .collect::<Vec<_>>();
    json!({
        "id": body.id.0,
        "name": common::mono_key(program, &body.key),
        "span": common::span(body.span),
        "locals": locals,
        "blocks": blocks,
        "loans": loans,
        "origins": origins,
        "constraints": constraints,
    })
}
