//! Forward origin-flow dataflow.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use vela_types::CheckedProgram;

use super::{OriginMap, Origins, is_ref, successors};
use crate::{BlockId, MirBody, Operand, OriginId, Place, Rvalue, StatementKind};

pub(super) fn origin_dataflow(
    body: &MirBody,
    checked: &CheckedProgram,
    call_origins: &BTreeMap<(usize, usize), OriginId>,
) -> Vec<Option<OriginMap>> {
    let mut entries: Vec<Option<OriginMap>> = vec![None; body.blocks.len()];
    entries[0] = Some(OriginMap::new());
    let mut queue = VecDeque::from([BlockId(0)]);
    while let Some(block) = queue.pop_front() {
        let index = block.0 as usize;
        let Some(mut map) = entries[index].clone() else {
            continue;
        };
        transfer_statements(body, checked, call_origins, index, &mut map);
        for successor in successors(&body.blocks[index].terminator) {
            let next = successor.0 as usize;
            let joined = join_origins(entries[next].as_ref(), &map);
            if entries[next].as_ref() != Some(&joined) {
                entries[next] = Some(joined);
                queue.push_back(successor);
            }
        }
    }
    entries
}

fn transfer_statements(
    body: &MirBody,
    checked: &CheckedProgram,
    call_origins: &BTreeMap<(usize, usize), OriginId>,
    block: usize,
    map: &mut OriginMap,
) {
    for (index, statement) in body.blocks[block].statements.iter().enumerate() {
        if let StatementKind::Assign { place, rvalue } = &statement.kind {
            let origins = rvalue_origins(
                body,
                checked,
                rvalue,
                map,
                call_origins.get(&(block, index)),
            );
            update_local_origins(body, checked, map, place, origins);
        }
    }
}

pub(super) fn update_local_origins(
    body: &MirBody,
    checked: &CheckedProgram,
    map: &mut OriginMap,
    place: &Place,
    origins: Origins,
) {
    if !place.projections.is_empty() {
        return;
    }
    let Some(decl) = body.locals.get(place.local.0 as usize) else {
        return;
    };
    if is_ref(checked, decl.ty) {
        if origins.is_empty() {
            map.remove(&place.local);
        } else {
            map.insert(place.local, origins);
        }
    } else {
        map.remove(&place.local);
    }
}

pub(super) fn rvalue_origins(
    body: &MirBody,
    checked: &CheckedProgram,
    rvalue: &Rvalue,
    map: &OriginMap,
    call_origin: Option<&OriginId>,
) -> Origins {
    match rvalue {
        Rvalue::Ref { origin, .. } => BTreeSet::from([*origin]),
        Rvalue::Use(operand) | Rvalue::Unary { operand, .. } | Rvalue::Cast { operand } => {
            operand_origins(body, checked, operand, map)
        }
        Rvalue::Call { .. } => {
            let Some(&origin) = call_origin else {
                return Origins::new();
            };
            BTreeSet::from([origin])
        }
        Rvalue::Binary { lhs, rhs, .. } => {
            let mut result = operand_origins(body, checked, lhs, map);
            result.extend(operand_origins(body, checked, rhs, map));
            result
        }
        Rvalue::Aggregate(_) | Rvalue::Len(_) | Rvalue::Discriminant(_) => Origins::new(),
    }
}

pub(super) fn operand_origins(
    body: &MirBody,
    checked: &CheckedProgram,
    operand: &Operand,
    map: &OriginMap,
) -> Origins {
    match operand {
        Operand::Constant(_) => Origins::new(),
        Operand::Copy(place) | Operand::Move(place) => place_origins(body, checked, place, map),
    }
}

pub(super) fn place_origins(
    body: &MirBody,
    checked: &CheckedProgram,
    place: &Place,
    map: &OriginMap,
) -> Origins {
    let Some(decl) = body.locals.get(place.local.0 as usize) else {
        return Origins::new();
    };
    if !is_ref(checked, decl.ty) {
        return Origins::new();
    }
    if place.projections.is_empty()
        || matches!(
            place.projections.first(),
            Some(crate::Projection::Deref { .. })
        )
    {
        map.get(&place.local).cloned().unwrap_or_default()
    } else {
        Origins::new()
    }
}

fn join_origins(previous: Option<&OriginMap>, next: &OriginMap) -> OriginMap {
    let mut result = previous.cloned().unwrap_or_default();
    for (&local, origins) in next {
        result
            .entry(local)
            .or_default()
            .extend(origins.iter().copied());
    }
    result
}
