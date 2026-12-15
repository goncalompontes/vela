//! Borrow conflicts and return-liveness checks.

use vela_base::{DiagSink, Span};
use vela_types::CheckedProgram;

use super::place::{self, PlacePath};
use super::{Origins, aggregate_operands};
use crate::{
    LoanKind, MirBody, Operand, OriginId, Place, Rvalue, Statement, StatementKind, Terminator,
};

#[derive(Debug, Clone, Copy)]
enum Access {
    Read,
    Write,
    Move,
    BorrowShared,
    BorrowMut,
}

struct Ctx<'a> {
    body: &'a MirBody,
    live: &'a Origins,
    checked: &'a CheckedProgram,
    diags: &'a mut DiagSink,
    span: Span,
}

pub(super) fn check_statement(
    body: &MirBody,
    statement: &Statement,
    live: &Origins,
    checked: &CheckedProgram,
    diags: &mut DiagSink,
) {
    let mut ctx = Ctx {
        body,
        live,
        checked,
        diags,
        span: statement.span,
    };
    match &statement.kind {
        StatementKind::Assign { place, rvalue } => {
            check_rvalue(&mut ctx, rvalue);
            if !place::is_deref_path(&place::path(place)) {
                check_access(&mut ctx, place, Access::Write);
            }
        }
        StatementKind::Drop(place) => {
            check_access(&mut ctx, place, Access::Move);
        }
        StatementKind::StorageLive(_) | StatementKind::StorageDead(_) | StatementKind::Nop => {}
    }
}

fn check_rvalue(ctx: &mut Ctx<'_>, rvalue: &Rvalue) {
    match rvalue {
        Rvalue::Ref { mutable, place, .. } => {
            let access = if *mutable {
                Access::BorrowMut
            } else {
                Access::BorrowShared
            };
            check_access(ctx, place, access);
        }
        Rvalue::Use(operand) | Rvalue::Unary { operand, .. } | Rvalue::Cast { operand } => {
            check_operand(ctx, operand);
        }
        Rvalue::Binary { lhs, rhs, .. } => {
            check_operand(ctx, lhs);
            check_operand(ctx, rhs);
        }
        Rvalue::Aggregate(aggregate) => {
            for operand in aggregate_operands(aggregate) {
                check_operand(ctx, operand);
            }
        }
        Rvalue::Call { callee, args } => {
            if let crate::Callee::Indirect(operand) = callee {
                check_operand(ctx, operand);
            }
            for arg in args {
                check_operand(ctx, arg);
            }
        }
        Rvalue::Len(place) | Rvalue::Discriminant(place) => {
            check_access(ctx, place, Access::Read);
        }
    }
}

fn check_operand(ctx: &mut Ctx<'_>, operand: &Operand) {
    match operand {
        Operand::Constant(_) => {}
        Operand::Copy(place) => check_access(ctx, place, Access::Read),
        Operand::Move(place) => check_access(ctx, place, Access::Move),
    }
}

fn check_access(ctx: &mut Ctx<'_>, place: &Place, access: Access) {
    let path = place::path(place);
    let Some((kind, loan_path)) = find_conflict(ctx, &path, access) else {
        return;
    };
    let name = describe_place(ctx.body, ctx.checked, &path);
    let loan_name = describe_place(ctx.body, ctx.checked, &loan_path);
    let message = match (access, kind) {
        (Access::BorrowShared, LoanKind::Exclusive) | (Access::Read, LoanKind::Exclusive) => {
            format!("cannot read `{name}` because it is mutably borrowed by `{loan_name}`")
        }
        (Access::BorrowMut, _) | (Access::BorrowShared, LoanKind::Shared) => {
            format!("cannot borrow `{name}` because it is already borrowed by `{loan_name}`")
        }
        (Access::Move, _) if loan_path.1.len() > path.1.len() => {
            format!("cannot move `{name}` because it is immovable while `{loan_name}` is borrowed")
        }
        (Access::Move, _) => {
            format!("cannot move `{name}` because it is borrowed by `{loan_name}`")
        }
        (Access::Write, _) | (Access::Read, LoanKind::Shared) => {
            format!("cannot modify `{name}` because it is borrowed by `{loan_name}`")
        }
    };
    ctx.diags.error(ctx.span, message);
}

fn find_conflict(ctx: &Ctx<'_>, path: &PlacePath, access: Access) -> Option<(LoanKind, PlacePath)> {
    for (origin_index, origin) in ctx.body.origins.iter().enumerate() {
        if !ctx.live.contains(&OriginId(origin_index as u32)) {
            continue;
        }
        for &loan_id in &origin.loans {
            let loan = &ctx.body.loans[loan_id.0 as usize];
            let loan_path = place::path(&loan.place);
            if place::overlaps(path, &loan_path) && access_conflicts(loan.kind, access) {
                return Some((loan.kind, loan_path));
            }
        }
    }
    None
}

fn access_conflicts(kind: LoanKind, access: Access) -> bool {
    !matches!(
        (kind, access),
        (LoanKind::Shared, Access::Read | Access::BorrowShared)
    )
}

pub(super) fn check_return(
    body: &MirBody,
    terminator: &Terminator,
    live: &Origins,
    checked: &CheckedProgram,
    diags: &mut DiagSink,
) {
    if !matches!(terminator, Terminator::Return) {
        return;
    }
    for (index, origin) in body.origins.iter().enumerate() {
        if !live.contains(&OriginId(index as u32)) {
            continue;
        }
        for &loan_id in &origin.loans {
            let loan = &body.loans[loan_id.0 as usize];
            let Some(decl) = body.locals.get(loan.place.local.0 as usize) else {
                continue;
            };
            if !decl.is_param && loan.place.projections.is_empty() {
                let name = decl.name.map_or_else(
                    || "local".to_owned(),
                    |name| checked.program.interner.resolve(name).to_owned(),
                );
                diags.error(
                    loan.span,
                    format!("borrow of `{name}` does not live long enough to be returned"),
                );
            }
        }
    }
}

fn describe_place(body: &MirBody, checked: &CheckedProgram, path: &PlacePath) -> String {
    let root = body
        .locals
        .get(path.0.0 as usize)
        .and_then(|decl| decl.name)
        .map_or_else(
            || format!("_{}", path.0.0),
            |name| checked.program.interner.resolve(name).to_owned(),
        );
    let suffix =
        path.1
            .iter()
            .map(|projection| match projection {
                crate::ProjectionKey::Field(name) => {
                    format!(".{}", checked.program.interner.resolve(*name))
                }
                crate::ProjectionKey::TupleField(index)
                | crate::ProjectionKey::VariantField(index) => format!(".{index}"),
                crate::ProjectionKey::Index => "[..]".to_owned(),
                crate::ProjectionKey::Deref => ".*".to_owned(),
                crate::ProjectionKey::Downcast(index) => format!("#{index}"),
            })
            .collect::<String>();
    root + &suffix
}
