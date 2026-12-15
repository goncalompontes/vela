//! Definite-initialization, destructive-move, drop, and linear checks.

mod state;

use vela_base::DiagSink;
use vela_types::CheckedProgram;
use vela_types::types::{RefMode, TypeKind};

use super::place;
use crate::facts::TypeFacts;
use crate::{LocalId, MirBody, Operand, Place, Rvalue, Statement, StatementKind, Terminator};

use state::{InitState, StateMap, aggregate_operands, dataflow, mark_init, mark_moved, place_type};

pub fn check(body: &MirBody, checked: &CheckedProgram, diags: &mut DiagSink) {
    let entries = dataflow(body, checked);
    for (index, block) in body.blocks.iter().enumerate() {
        let Some(entry) = entries[index].clone() else {
            continue;
        };
        let mut state = entry;
        for statement in &block.statements {
            transfer_statement(body, statement, &mut state, checked, diags);
        }
        transfer_terminator(body, &block.terminator, &mut state, checked, diags);
    }
}

fn transfer_statement(
    body: &MirBody,
    statement: &Statement,
    state: &mut StateMap,
    checked: &CheckedProgram,
    diags: &mut DiagSink,
) {
    match &statement.kind {
        StatementKind::Assign { place, rvalue } => {
            transfer_rvalue(body, rvalue, state, checked, diags, statement.span);
            let ty = place_type(body, place);
            if TypeFacts::of(checked, ty).linear
                && matches!(
                    state_of(state, place),
                    InitState::Init | InitState::MaybeMoved
                )
            {
                report(
                    body,
                    checked,
                    diags,
                    statement.span,
                    place,
                    "linear value overwritten without being consumed",
                );
            }
            mark_init(state, place);
        }
        StatementKind::Drop(place) => {
            let ty = place_type(body, place);
            if TypeFacts::of(checked, ty).linear && state_of(state, place) != InitState::Moved {
                report(
                    body,
                    checked,
                    diags,
                    statement.span,
                    place,
                    "linear value cannot be implicitly dropped",
                );
            }
            mark_moved(state, place);
        }
        StatementKind::StorageDead(_) | StatementKind::StorageLive(_) | StatementKind::Nop => {}
    }
}

fn transfer_rvalue(
    body: &MirBody,
    rvalue: &Rvalue,
    state: &mut StateMap,
    checked: &CheckedProgram,
    diags: &mut DiagSink,
    span: vela_base::Span,
) {
    match rvalue {
        Rvalue::Ref { place, .. } | Rvalue::Len(place) | Rvalue::Discriminant(place) => {
            require_init(body, place, state, checked, diags, span);
        }
        Rvalue::Use(operand) => transfer_operand(body, operand, state, checked, diags, span),
        Rvalue::Binary { lhs, rhs, .. } => {
            transfer_operand(body, lhs, state, checked, diags, span);
            transfer_operand(body, rhs, state, checked, diags, span);
        }
        Rvalue::Unary { operand, .. } | Rvalue::Cast { operand } => {
            transfer_operand(body, operand, state, checked, diags, span);
        }
        Rvalue::Aggregate(aggregate) => {
            for operand in aggregate_operands(aggregate) {
                transfer_operand(body, operand, state, checked, diags, span);
            }
        }
        Rvalue::Call { callee, args } => {
            if let crate::Callee::Indirect(operand) = callee {
                transfer_operand(body, operand, state, checked, diags, span);
            }
            for arg in args {
                transfer_operand(body, arg, state, checked, diags, span);
            }
        }
    }
}

fn transfer_operand(
    body: &MirBody,
    operand: &Operand,
    state: &mut StateMap,
    checked: &CheckedProgram,
    diags: &mut DiagSink,
    span: vela_base::Span,
) {
    match operand {
        Operand::Constant(_) => {}
        Operand::Copy(place) => require_init(body, place, state, checked, diags, span),
        Operand::Move(place) => {
            if place::is_deref_path(&place::path(place)) {
                report(
                    body,
                    checked,
                    diags,
                    span,
                    place,
                    "cannot move out of a borrowed place",
                );
            }
            require_init(body, place, state, checked, diags, span);
            mark_moved(state, place);
        }
    }
}

fn transfer_terminator(
    body: &MirBody,
    terminator: &Terminator,
    state: &mut StateMap,
    checked: &CheckedProgram,
    diags: &mut DiagSink,
) {
    match terminator {
        Terminator::Switch { cond, .. } => {
            transfer_operand(body, cond, state, checked, diags, body.span);
        }
        Terminator::SwitchVariant { place, .. } => {
            require_init(body, place, state, checked, diags, body.span);
        }
        Terminator::Return => {
            let ret = Place::local(body.return_local());
            require_init(body, &ret, state, checked, diags, body.span);
            check_out_params(body, state, checked, diags);
            check_linear_exits(body, state, checked, diags);
        }
        Terminator::Goto(_) | Terminator::Unreachable => {}
    }
}

fn check_out_params(
    body: &MirBody,
    state: &mut StateMap,
    checked: &CheckedProgram,
    diags: &mut DiagSink,
) {
    for (local, decl) in body.param_locals() {
        let TypeKind::Ref {
            kind: RefMode::Out, ..
        } = checked.types.kind(checked.types.resolve_var(decl.ty))
        else {
            continue;
        };
        let place = Place::local(local).with_projection(crate::Projection::Deref {
            ty: checked.types.error,
        });
        if state_of(state, &place) != InitState::Init {
            let name = decl.name.map_or_else(
                || "out parameter".to_owned(),
                |name| checked.program.interner.resolve(name).to_owned(),
            );
            diags.error(
                decl.span,
                format!("out parameter `{name}` must be initialized"),
            );
        }
    }
}

fn check_linear_exits(
    body: &MirBody,
    state: &mut StateMap,
    checked: &CheckedProgram,
    diags: &mut DiagSink,
) {
    for (index, decl) in body.locals.iter().enumerate() {
        if index == 0 {
            continue;
        }
        if !TypeFacts::of(checked, decl.ty).linear {
            continue;
        }
        let place = Place::local(LocalId(index as u32));
        if state_of(state, &place) != InitState::Moved {
            let name = decl.name.map_or_else(
                || "linear value".to_owned(),
                |name| checked.program.interner.resolve(name).to_owned(),
            );
            diags.error(decl.span, format!("linear value `{name}` must be consumed"));
        }
    }
}

fn require_init(
    body: &MirBody,
    place: &Place,
    state: &StateMap,
    checked: &CheckedProgram,
    diags: &mut DiagSink,
    span: vela_base::Span,
) {
    if state_of(state, place) != InitState::Init {
        report(
            body,
            checked,
            diags,
            span,
            place,
            "use of an uninitialized or moved value",
        );
    }
    let _ = checked;
}

fn report(
    body: &MirBody,
    checked: &CheckedProgram,
    diags: &mut DiagSink,
    span: vela_base::Span,
    place: &Place,
    message: &str,
) {
    let name = body
        .locals
        .get(place.local.0 as usize)
        .and_then(|decl| decl.name)
        .map_or_else(
            || format!("_{}", place.local.0),
            |name| checked.program.interner.resolve(name).to_owned(),
        );
    diags.error(span, format!("{message}: `{name}`"));
}

fn state_of(state: &StateMap, place: &Place) -> InitState {
    let path = place::path(place);
    for len in (0..=path.1.len()).rev() {
        let prefix = (path.0, path.1[..len].to_vec());
        if let Some(value) = state.get(&prefix) {
            return *value;
        }
    }
    InitState::Uninit
}
