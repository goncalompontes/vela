//! Polonius-style loan/origin liveness and alias conflict checking.

mod conflicts;
mod flow;
mod uses;

use std::collections::{BTreeMap, BTreeSet};

use vela_base::DiagSink;
use vela_types::CheckedProgram;
use vela_types::types::{TypeId, TypeKind};

use super::place;
use crate::{
    BlockId, LoanId, LocalId, MirBody, Operand, OriginId, Place, Rvalue, StatementKind,
    SubsetConstraint, Terminator,
};
use flow::origin_dataflow;
use uses::{block_live_out, close_live, collect_uses, liveness};

pub(super) type OriginMap = BTreeMap<LocalId, BTreeSet<OriginId>>;
pub(super) type Origins = BTreeSet<OriginId>;

pub(super) struct Uses {
    pub statements: Vec<Vec<Origins>>,
    pub defs: Vec<Vec<Origins>>,
    pub terminators: Vec<Origins>,
    pub constraints: Vec<SubsetConstraint>,
}

pub fn check(body: &mut MirBody, checked: &CheckedProgram, diags: &mut DiagSink) {
    let call_origins = prepare_call_origins(body, checked);
    let loan_creations = collect_loan_creations(body);
    let reach = block_reachability(body);
    let entries = origin_dataflow(body, checked, &call_origins);
    let uses = collect_uses(body, checked, &entries, &call_origins);
    body.constraints = uses.constraints.clone();
    let live_in = liveness(body, &uses);
    for (index, entry) in entries.iter().enumerate() {
        if entry.is_none() {
            continue;
        }
        let block = &body.blocks[index];
        let mut live = block_live_out(body, index, &live_in);
        live.extend(uses.terminators[index].iter().copied());
        let mut before = vec![Origins::new(); block.statements.len()];
        for stmt_index in (0..block.statements.len()).rev() {
            for origin in &uses.defs[index][stmt_index] {
                live.remove(origin);
            }
            live.extend(uses.statements[index][stmt_index].iter().copied());
            before[stmt_index] = live.clone();
        }
        for (stmt_index, statement) in block.statements.iter().enumerate() {
            let closed = close_live(body, &before[stmt_index], &uses.constraints);
            let active = filter_created(body, &closed, &loan_creations, &reach, index, stmt_index);
            conflicts::check_statement(body, statement, &active, checked, diags);
        }
        let return_live = close_live(body, &uses.terminators[index], &uses.constraints);
        conflicts::check_return(body, &block.terminator, &return_live, checked, diags);
    }
}

pub(super) fn collect_loan_creations(body: &MirBody) -> BTreeMap<LoanId, (usize, usize)> {
    let mut map = BTreeMap::new();
    for (block_index, block) in body.blocks.iter().enumerate() {
        for (stmt_index, statement) in block.statements.iter().enumerate() {
            if let StatementKind::Assign {
                rvalue: Rvalue::Ref { loan, .. },
                ..
            } = &statement.kind
            {
                map.insert(*loan, (block_index, stmt_index));
            }
        }
    }
    map
}

fn block_reachability(body: &MirBody) -> Vec<BTreeSet<usize>> {
    let mut result = Vec::with_capacity(body.blocks.len());
    for block in 0..body.blocks.len() {
        let mut seen = BTreeSet::new();
        let mut queue = successors(&body.blocks[block].terminator);
        while let Some(next) = queue.pop() {
            let index = next.0 as usize;
            if seen.insert(index) {
                queue.extend(successors(&body.blocks[index].terminator));
            }
        }
        result.push(seen);
    }
    result
}

pub(super) fn filter_created(
    body: &MirBody,
    live: &Origins,
    creations: &BTreeMap<LoanId, (usize, usize)>,
    reach: &[BTreeSet<usize>],
    block: usize,
    stmt: usize,
) -> Origins {
    live.iter()
        .copied()
        .filter(|origin| {
            let Some(origin) = body.origins.get(origin.0 as usize) else {
                return false;
            };
            if origin.loans.is_empty() {
                return true;
            }
            origin.loans.iter().any(|loan| {
                let Some(&(created_block, created_stmt)) = creations.get(loan) else {
                    return true;
                };
                if created_block == block {
                    stmt > created_stmt
                } else {
                    reach[created_block].contains(&block)
                }
            })
        })
        .collect()
}

pub(super) fn prepare_call_origins(
    body: &mut MirBody,
    checked: &CheckedProgram,
) -> BTreeMap<(usize, usize), OriginId> {
    let mut map = BTreeMap::new();
    for block_index in 0..body.blocks.len() {
        for stmt_index in 0..body.blocks[block_index].statements.len() {
            let kind = &body.blocks[block_index].statements[stmt_index].kind;
            let StatementKind::Assign {
                place,
                rvalue: Rvalue::Call { .. },
            } = kind
            else {
                continue;
            };
            if place_type(body, place).is_some_and(|ty| is_ref(checked, ty)) {
                let id = OriginId(body.origins.len() as u32);
                body.origins.push(crate::Origin {
                    id,
                    loans: Vec::new(),
                });
                map.insert((block_index, stmt_index), id);
            }
        }
    }
    map
}

pub(super) fn successors(terminator: &Terminator) -> Vec<BlockId> {
    match terminator {
        Terminator::Goto(block) => vec![*block],
        Terminator::Switch {
            then_bb, else_bb, ..
        }
        | Terminator::SwitchVariant {
            then_bb, else_bb, ..
        } => vec![*then_bb, *else_bb],
        Terminator::Return | Terminator::Unreachable => Vec::new(),
    }
}

pub(super) fn aggregate_operands(aggregate: &crate::Aggregate) -> Vec<&Operand> {
    match aggregate {
        crate::Aggregate::Tuple { elems } | crate::Aggregate::Array { elems } => {
            elems.iter().collect()
        }
        crate::Aggregate::Record { fields } | crate::Aggregate::Nominal { fields, .. } => {
            fields.iter().map(|(_, operand)| operand).collect()
        }
        crate::Aggregate::Variant { payload, .. } => payload.iter().collect(),
    }
}

pub(super) fn place_type(body: &MirBody, place: &Place) -> Option<TypeId> {
    place
        .projections
        .last()
        .and_then(crate::Projection::ty)
        .or_else(|| body.locals.get(place.local.0 as usize).map(|decl| decl.ty))
}

pub(super) fn is_ref(checked: &CheckedProgram, ty: TypeId) -> bool {
    matches!(
        checked.types.kind(checked.types.resolve_var(ty)),
        TypeKind::Ref { .. }
    )
}
