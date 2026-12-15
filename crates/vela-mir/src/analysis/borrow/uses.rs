//! Use collection, liveness, and subset-constraint closure.

use std::collections::BTreeMap;

use vela_types::CheckedProgram;

use super::flow::{operand_origins, place_origins, rvalue_origins, update_local_origins};
use super::{OriginMap, Origins, Uses, aggregate_operands, successors};
use crate::{
    MirBody, OriginId, Place, Rvalue, Statement, StatementKind, SubsetConstraint, Terminator,
};

pub(super) fn collect_uses(
    body: &MirBody,
    checked: &CheckedProgram,
    entries: &[Option<OriginMap>],
    call_origins: &BTreeMap<(usize, usize), OriginId>,
) -> Uses {
    let mut statements = vec![Vec::new(); body.blocks.len()];
    let mut defs = vec![Vec::new(); body.blocks.len()];
    let mut terminators = vec![Origins::new(); body.blocks.len()];
    let mut constraints = Vec::new();
    for index in 0..body.blocks.len() {
        let Some(mut map) = entries[index].clone() else {
            continue;
        };
        for (stmt_index, statement) in body.blocks[index].statements.iter().enumerate() {
            statements[index].push(statement_uses(body, checked, statement, &map));
            defs[index].push(statement_defs(
                statement,
                call_origins.get(&(index, stmt_index)),
            ));
            if let StatementKind::Assign {
                place,
                rvalue: Rvalue::Call { args, .. },
            } = &statement.kind
                && let Some(&result) = call_origins.get(&(index, stmt_index))
            {
                for arg in args {
                    for origin in operand_origins(body, checked, arg, &map) {
                        push_constraint(&mut constraints, origin, result);
                    }
                }
                let _ = place;
            }
            if let StatementKind::Assign { place, rvalue } = &statement.kind {
                let origins = rvalue_origins(
                    body,
                    checked,
                    rvalue,
                    &map,
                    call_origins.get(&(index, stmt_index)),
                );
                update_local_origins(body, checked, &mut map, place, origins);
            }
        }
        terminators[index] = terminator_uses(body, checked, &body.blocks[index].terminator, &map);
    }
    Uses {
        statements,
        defs,
        terminators,
        constraints,
    }
}

pub(super) fn statement_defs(statement: &Statement, call_origin: Option<&OriginId>) -> Origins {
    match &statement.kind {
        StatementKind::Assign {
            rvalue: Rvalue::Ref { origin, .. },
            ..
        } => Origins::from([*origin]),
        StatementKind::Assign {
            rvalue: Rvalue::Call { .. },
            ..
        } => call_origin.copied().into_iter().collect(),
        _ => Origins::new(),
    }
}

pub(super) fn push_constraint(
    constraints: &mut Vec<SubsetConstraint>,
    sub: OriginId,
    sup: OriginId,
) {
    if sub == sup
        || constraints
            .iter()
            .any(|constraint| constraint.sub == sub && constraint.sup == sup)
    {
        return;
    }
    constraints.push(SubsetConstraint {
        sub,
        sup,
        span: vela_base::Span::dummy(),
    });
}

pub(super) fn statement_uses(
    body: &MirBody,
    checked: &CheckedProgram,
    statement: &Statement,
    map: &OriginMap,
) -> Origins {
    let mut uses = Origins::new();
    match &statement.kind {
        StatementKind::Assign { place, rvalue } => {
            collect_rvalue_uses(body, checked, rvalue, map, &mut uses);
            if !place.projections.is_empty() {
                uses.extend(place_origins(body, checked, place, map));
            }
        }
        StatementKind::Drop(place) => uses.extend(place_origins(body, checked, place, map)),
        StatementKind::StorageLive(_) | StatementKind::StorageDead(_) | StatementKind::Nop => {}
    }
    uses
}

pub(super) fn collect_rvalue_uses(
    body: &MirBody,
    checked: &CheckedProgram,
    rvalue: &Rvalue,
    map: &OriginMap,
    uses: &mut Origins,
) {
    match rvalue {
        Rvalue::Ref { place, .. } | Rvalue::Len(place) | Rvalue::Discriminant(place) => {
            uses.extend(place_origins(body, checked, place, map));
        }
        Rvalue::Use(operand) | Rvalue::Unary { operand, .. } | Rvalue::Cast { operand } => {
            uses.extend(operand_origins(body, checked, operand, map));
        }
        Rvalue::Binary { lhs, rhs, .. } => {
            uses.extend(operand_origins(body, checked, lhs, map));
            uses.extend(operand_origins(body, checked, rhs, map));
        }
        Rvalue::Aggregate(aggregate) => {
            for operand in aggregate_operands(aggregate) {
                uses.extend(operand_origins(body, checked, operand, map));
            }
        }
        Rvalue::Call { callee, args } => {
            if let crate::Callee::Indirect(operand) = callee {
                uses.extend(operand_origins(body, checked, operand, map));
            }
            for arg in args {
                uses.extend(operand_origins(body, checked, arg, map));
            }
        }
    }
}

pub(super) fn terminator_uses(
    body: &MirBody,
    checked: &CheckedProgram,
    terminator: &Terminator,
    map: &OriginMap,
) -> Origins {
    let mut uses = Origins::new();
    match terminator {
        Terminator::Switch { cond, .. } => uses.extend(operand_origins(body, checked, cond, map)),
        Terminator::SwitchVariant { place, .. } => {
            uses.extend(place_origins(body, checked, place, map));
        }
        Terminator::Return => {
            let ret = Place::local(body.return_local());
            uses.extend(place_origins(body, checked, &ret, map));
        }
        Terminator::Goto(_) | Terminator::Unreachable => {}
    }
    uses
}

pub(super) fn liveness(body: &MirBody, uses: &Uses) -> Vec<Origins> {
    let mut live_in = vec![Origins::new(); body.blocks.len()];
    let mut changed = true;
    while changed {
        changed = false;
        for index in (0..body.blocks.len()).rev() {
            let mut live = block_live_out(body, index, &live_in);
            live.extend(uses.terminators[index].iter().copied());
            for stmt_index in (0..uses.statements[index].len()).rev() {
                for origin in &uses.defs[index][stmt_index] {
                    live.remove(origin);
                }
                live.extend(uses.statements[index][stmt_index].iter().copied());
            }
            if live != live_in[index] {
                live_in[index] = live;
                changed = true;
            }
        }
    }
    live_in
}

pub(super) fn block_live_out(body: &MirBody, index: usize, live_in: &[Origins]) -> Origins {
    let mut live = Origins::new();
    for successor in successors(&body.blocks[index].terminator) {
        live.extend(live_in[successor.0 as usize].iter().copied());
    }
    live
}

pub(super) fn close_live(
    body: &MirBody,
    live: &Origins,
    constraints: &[SubsetConstraint],
) -> Origins {
    let mut closed = live.clone();
    let _ = body;
    let mut changed = true;
    while changed {
        changed = false;
        for constraint in constraints {
            if closed.contains(&constraint.sup) && closed.insert(constraint.sub) {
                changed = true;
            }
        }
    }
    closed
}
