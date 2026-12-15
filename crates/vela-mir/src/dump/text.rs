//! Human-readable MIR dump.

use std::fmt::Write;

use crate::dump::common;
use crate::{LoanKind, MirBody, MirProgram};

pub fn program(program: &MirProgram) -> String {
    let mut out = String::new();
    for body in &program.bodies {
        body_text(program, body, &mut out);
        out.push('\n');
    }
    out
}

fn body_text(program: &MirProgram, body: &MirBody, out: &mut String) {
    let _ = writeln!(
        out,
        "mir {} [{}] {}",
        common::mono_key(program, &body.key),
        body.id.0,
        common::span(body.span)
    );
    for (index, local) in body.locals.iter().enumerate() {
        let marker = if local.is_param { "param" } else { "local" };
        let _ = writeln!(
            out,
            "  {marker} {}: {}",
            common::local_label(program, body, crate::LocalId(index as u32)),
            common::type_name(&program.checked, local.ty)
        );
    }
    for (index, block) in body.blocks.iter().enumerate() {
        let _ = writeln!(out, "  bb{index}:");
        for statement in &block.statements {
            let _ = writeln!(
                out,
                "    {}  {}",
                common::statement(program, statement),
                common::span(statement.span)
            );
        }
        let _ = writeln!(
            out,
            "    {}",
            common::terminator(program, &block.terminator)
        );
    }
    for loan in &body.loans {
        let kind = match loan.kind {
            LoanKind::Shared => "shared",
            LoanKind::Exclusive => "exclusive",
        };
        let _ = writeln!(
            out,
            "  loan L{} = {kind} {}  {}",
            loan.id.0,
            common::place(program, &loan.place),
            common::span(loan.span)
        );
    }
    for origin in &body.origins {
        let loans = origin
            .loans
            .iter()
            .map(|loan| format!("L{}", loan.0))
            .collect::<Vec<_>>()
            .join(", ");
        let _ = writeln!(out, "  origin O{} = {{{loans}}}", origin.id.0);
    }
    for constraint in &body.constraints {
        let _ = writeln!(
            out,
            "  subset O{} <= O{}",
            constraint.sub.0, constraint.sup.0
        );
    }
}
