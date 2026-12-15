//! Monomorphization and typed AST to MIR lowering.

mod body;
mod call;
mod call_trait;
mod control;
mod expr;
mod expr_data;
mod expr_ops;
mod loops;
mod pattern;
mod place;
mod subst;

use std::collections::{BTreeMap, VecDeque};

use vela_base::DiagSink;
use vela_types::{CheckedProgram, DefDecl, DefKind};

use crate::{CalleeRef, MirBody, MirProgram, MonoId, MonoKey};
use body::Lowerer;

pub fn build_mir(mut checked: CheckedProgram, diags: &mut DiagSink) -> MirProgram {
    let mut queue = VecDeque::new();
    let roots = root_functions(&checked);
    for &def in &roots {
        queue.push_back(MonoKey::root(CalleeRef::Function(def)));
    }
    let mut bodies = Vec::new();
    let mut index = BTreeMap::new();
    while let Some(key) = queue.pop_front() {
        if index.contains_key(&key) {
            continue;
        }
        let id = MonoId(bodies.len() as u32);
        index.insert(key.clone(), id);
        let mut lowered = Lowerer::new(&mut checked, key.clone(), diags).run();
        lowered.body.id = id;
        for discovered in lowered.discovered {
            queue.push_back(discovered);
        }
        bodies.push(lowered.body);
    }
    let roots = roots
        .into_iter()
        .filter_map(|def| index.get(&MonoKey::root(CalleeRef::Function(def))).copied())
        .collect();
    MirProgram {
        checked,
        bodies,
        roots,
        index,
        diagnostics: Vec::new(),
    }
}

fn root_functions(checked: &CheckedProgram) -> Vec<vela_types::DefId> {
    let mut mains = Vec::new();
    let mut plain = Vec::new();
    for def in &checked.program.defs {
        if def.kind != DefKind::Function || !matches!(def.decl, DefDecl::Fn(_)) {
            continue;
        }
        let Some(sig) = checked.fn_sigs.get(&def.id) else {
            continue;
        };
        if sig
            .generics
            .iter()
            .any(|param| param.used_type || param.used_row)
        {
            continue;
        }
        if checked.program.def_name(def.id) == "main" {
            mains.push(def.id);
        }
        plain.push(def.id);
    }
    if mains.is_empty() { plain } else { mains }
}

struct Lowered {
    body: MirBody,
    discovered: Vec<MonoKey>,
}
