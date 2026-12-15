//! DOT graph rendering for MIR control-flow graphs.

use std::fmt::Write;

use crate::dump::common;
use crate::{MirBody, MirProgram};

pub fn program(program: &MirProgram) -> String {
    let mut out = String::from("digraph mir {\n  rankdir=TB;\n");
    for (body_index, body) in program.bodies.iter().enumerate() {
        body_graph(program, body, body_index, &mut out);
    }
    out.push_str("}\n");
    out
}

fn body_graph(program: &MirProgram, body: &MirBody, body_index: usize, out: &mut String) {
    let _ = writeln!(
        out,
        "  subgraph cluster_{body_index} {{ label=\"{}\";",
        escape(&common::mono_key(program, &body.key))
    );
    for (index, block) in body.blocks.iter().enumerate() {
        let _ = writeln!(
            out,
            "    b{body_index}_{index} [shape=box, label=\"{}\"];",
            escape(&block_label(program, block))
        );
        for successor in successors(&block.terminator) {
            let _ = writeln!(
                out,
                "    b{body_index}_{index} -> b{body_index}_{};",
                successor.0
            );
        }
    }
    out.push_str("  }\n");
}

fn block_label(program: &MirProgram, block: &crate::BasicBlock) -> String {
    let mut label = String::new();
    for statement in &block.statements {
        label.push_str(&common::statement(program, statement));
        label.push('\n');
    }
    label.push_str(&common::terminator(program, &block.terminator));
    label
}

fn successors(terminator: &crate::Terminator) -> Vec<crate::BlockId> {
    match terminator {
        crate::Terminator::Goto(block) => vec![*block],
        crate::Terminator::Switch {
            then_bb, else_bb, ..
        }
        | crate::Terminator::SwitchVariant {
            then_bb, else_bb, ..
        } => vec![*then_bb, *else_bb],
        crate::Terminator::Return | crate::Terminator::Unreachable => Vec::new(),
    }
}

fn escape(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\l")
}
