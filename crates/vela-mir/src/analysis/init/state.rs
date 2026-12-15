//! Initialization-state dataflow and lattice operations.

use std::collections::{BTreeMap, VecDeque};

use vela_types::CheckedProgram;
use vela_types::types::{RefMode, TypeId, TypeKind};

use super::super::place::{self, PlacePath};
use crate::{
    BlockId, LocalId, MirBody, Operand, Place, ProjectionKey, Rvalue, Statement, StatementKind,
    Terminator,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum InitState {
    Uninit,
    Init,
    Moved,
    MaybeMoved,
}

pub(super) type StateMap = BTreeMap<PlacePath, InitState>;

pub(super) fn dataflow(body: &MirBody, checked: &CheckedProgram) -> Vec<Option<StateMap>> {
    let mut entries: Vec<Option<StateMap>> = vec![None; body.blocks.len()];
    let mut exits = vec![StateMap::new(); body.blocks.len()];
    let mut queue = VecDeque::new();
    entries[0] = Some(initial_state(body, checked));
    queue.push_back(BlockId(0));
    while let Some(block) = queue.pop_front() {
        let index = block.0 as usize;
        let Some(entry) = entries[index].clone() else {
            continue;
        };
        let exit = simulate_block(body, block, entry);
        exits[index] = exit.clone();
        for successor in successors(&body.blocks[index].terminator) {
            let next = successor.0 as usize;
            let joined = join_state(entries[next].as_ref(), &exit);
            let changed = entries[next].as_ref() != Some(&joined);
            if changed {
                entries[next] = Some(joined);
                queue.push_back(successor);
            }
        }
    }
    entries
}

fn initial_state(body: &MirBody, checked: &CheckedProgram) -> StateMap {
    let mut state = StateMap::new();
    for (index, decl) in body.locals.iter().enumerate() {
        let local = LocalId(index as u32);
        let init = if decl.is_param {
            InitState::Init
        } else {
            InitState::Uninit
        };
        state.insert((local, Vec::new()), init);
        if matches!(
            checked.types.kind(checked.types.resolve_var(decl.ty)),
            TypeKind::Ref {
                kind: RefMode::Out,
                ..
            }
        ) {
            state.insert((local, vec![ProjectionKey::Deref]), InitState::Uninit);
        }
    }
    state
}

fn simulate_block(body: &MirBody, block: BlockId, mut state: StateMap) -> StateMap {
    let block = &body.blocks[block.0 as usize];
    for statement in &block.statements {
        simulate_statement(statement, &mut state);
    }
    state
}

fn simulate_statement(statement: &Statement, state: &mut StateMap) {
    match &statement.kind {
        StatementKind::Assign { place, rvalue } => {
            for operand in operands(rvalue) {
                if let Operand::Move(place) = operand {
                    mark_moved(state, place);
                }
            }
            mark_init(state, place);
        }
        StatementKind::Drop(place) => mark_moved(state, place),
        StatementKind::StorageLive(_) | StatementKind::StorageDead(_) | StatementKind::Nop => {}
    }
}

pub(super) fn mark_moved(state: &mut StateMap, place: &Place) {
    let path = place::path(place);
    if untracked_projection(&path) {
        return;
    }
    let keys = state.keys().cloned().collect::<Vec<_>>();
    for key in keys {
        if place::prefix(&path, &key) {
            state.insert(key, InitState::Moved);
        }
    }
    state.insert(path, InitState::Moved);
}

fn untracked_projection(path: &PlacePath) -> bool {
    path.1.iter().any(|key| {
        matches!(key, ProjectionKey::Index)
            || (matches!(key, ProjectionKey::Deref) && path.1.len() > 1)
    })
}

pub(super) fn mark_init(state: &mut StateMap, place: &Place) {
    let path = place::path(place);
    if untracked_projection(&path) {
        return;
    }
    let keys = state.keys().cloned().collect::<Vec<_>>();
    for key in keys {
        if place::prefix(&path, &key) {
            state.insert(key, InitState::Init);
        }
    }
    state.insert(path, InitState::Init);
}

fn join_state(previous: Option<&StateMap>, next: &StateMap) -> StateMap {
    let Some(previous) = previous else {
        return next.clone();
    };
    let keys = previous
        .keys()
        .chain(next.keys())
        .cloned()
        .collect::<Vec<_>>();
    keys.into_iter()
        .map(|key| {
            let left = previous.get(&key).copied().unwrap_or(InitState::Uninit);
            let right = next.get(&key).copied().unwrap_or(InitState::Uninit);
            let joined = match (left, right) {
                (InitState::Init, InitState::Init) => InitState::Init,
                (InitState::Moved, InitState::Moved) => InitState::Moved,
                (InitState::Uninit, InitState::Uninit) => InitState::Uninit,
                _ => InitState::MaybeMoved,
            };
            (key, joined)
        })
        .collect()
}

fn successors(terminator: &Terminator) -> Vec<BlockId> {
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

fn operands(rvalue: &Rvalue) -> Vec<&Operand> {
    match rvalue {
        Rvalue::Use(operand) | Rvalue::Unary { operand, .. } | Rvalue::Cast { operand } => {
            vec![operand]
        }
        Rvalue::Binary { lhs, rhs, .. } => vec![lhs, rhs],
        Rvalue::Aggregate(aggregate) => aggregate_operands(aggregate),
        Rvalue::Call { args, .. } => args.iter().collect(),
        Rvalue::Ref { .. } | Rvalue::Len(_) | Rvalue::Discriminant(_) => Vec::new(),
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

pub(super) fn place_type(body: &MirBody, place: &Place) -> TypeId {
    if let Some(ty) = place.projections.last().and_then(crate::Projection::ty) {
        return ty;
    }
    body.locals
        .get(place.local.0 as usize)
        .map_or(self::error_type(), |decl| decl.ty)
}

fn error_type() -> TypeId {
    TypeId(0)
}
