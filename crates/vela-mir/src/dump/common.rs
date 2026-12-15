//! Shared MIR text formatting.

use vela_base::Span;
use vela_types::CheckedProgram;

use crate::{
    Callee, Constant, LocalId, MirBody, MirProgram, MonoKey, Operand, Place, Rvalue, Statement,
    StatementKind, Terminator,
};

pub fn local_name(program: &MirProgram, local: LocalId) -> String {
    let _ = program;
    format!("_{}", local.0)
}

pub fn local_label(program: &MirProgram, body: &MirBody, local: LocalId) -> String {
    body.locals
        .get(local.0 as usize)
        .and_then(|decl| decl.name)
        .map_or_else(
            || format!("_{}", local.0),
            |name| {
                format!(
                    "_{} ({})",
                    local.0,
                    program.checked.program.interner.resolve(name)
                )
            },
        )
}

pub fn place(program: &MirProgram, place: &Place) -> String {
    let mut text = local_name(program, place.local);
    for projection in &place.projections {
        text.push_str(&match projection {
            crate::Projection::Deref { .. } => ".*".to_owned(),
            crate::Projection::Field { name, .. } => {
                format!(".{}", program.checked.program.interner.resolve(*name))
            }
            crate::Projection::TupleField { index, .. }
            | crate::Projection::VariantField { index, .. } => format!(".{index}"),
            crate::Projection::Index { index, .. } => format!("[_{}]", index.0),
            crate::Projection::Downcast { variant_index, .. } => format!("#{variant_index}"),
        });
    }
    text
}

pub fn constant(program: &MirProgram, constant: &Constant) -> String {
    match constant {
        Constant::Literal { value, ty } => {
            format!("{value:?}: {}", program.types().display(*ty))
        }
        Constant::Unit { ty } => format!("(): {}", program.types().display(*ty)),
        Constant::FnRef { key, ty } => {
            format!(
                "fn {}: {}",
                self::mono_key(program, key),
                program.types().display(*ty)
            )
        }
    }
}

pub fn operand(program: &MirProgram, operand: &Operand) -> String {
    match operand {
        Operand::Copy(place) => format!("copy {}", self::place(program, place)),
        Operand::Move(place) => format!("move {}", self::place(program, place)),
        Operand::Constant(constant) => self::constant(program, constant),
    }
}

pub fn rvalue(program: &MirProgram, rvalue: &Rvalue) -> String {
    match rvalue {
        Rvalue::Use(operand) => self::operand(program, operand),
        Rvalue::Ref { mutable, place, .. } => format!(
            "&{} {}",
            if *mutable { "mut" } else { "" },
            self::place(program, place)
        ),
        Rvalue::Binary { op, lhs, rhs } => format!(
            "{} {:?} {}",
            self::operand(program, lhs),
            op,
            self::operand(program, rhs)
        ),
        Rvalue::Unary { op, operand } => format!("{op:?} {}", self::operand(program, operand)),
        Rvalue::Cast { operand } => format!("cast {}", self::operand(program, operand)),
        Rvalue::Aggregate(aggregate) => self::aggregate(program, aggregate),
        Rvalue::Call { callee, args } => format!(
            "call {} ({})",
            self::callee(program, callee),
            args.iter()
                .map(|arg| operand(program, arg))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Rvalue::Len(place) => format!("len {}", self::place(program, place)),
        Rvalue::Discriminant(place) => format!("discriminant {}", self::place(program, place)),
    }
}

fn aggregate(program: &MirProgram, aggregate: &crate::Aggregate) -> String {
    match aggregate {
        crate::Aggregate::Tuple { elems } => format!("({})", operand_list(program, elems)),
        crate::Aggregate::Array { elems } => format!("[{}]", operand_list(program, elems)),
        crate::Aggregate::Record { fields } => {
            let fields = fields
                .iter()
                .map(|(name, operand)| {
                    format!(
                        "{}: {}",
                        program.checked.program.interner.resolve(*name),
                        self::operand(program, operand)
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            format!("record {{ {fields} }}")
        }
        crate::Aggregate::Nominal { def, fields, .. } => {
            let fields = fields
                .iter()
                .map(|(name, operand)| {
                    format!(
                        "{}: {}",
                        program.checked.program.interner.resolve(*name),
                        self::operand(program, operand)
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            format!("{} {{ {fields} }}", program.checked.program.def_name(*def))
        }
        crate::Aggregate::Variant {
            tag,
            variant_index,
            payload,
            ..
        } => format!(
            "variant {variant_index} {}<{}>",
            program.checked.program.interner.resolve(*tag),
            operand_list(program, payload)
        ),
    }
}

fn operand_list(program: &MirProgram, operands: &[Operand]) -> String {
    operands
        .iter()
        .map(|operand| self::operand(program, operand))
        .collect::<Vec<_>>()
        .join(", ")
}

fn callee(program: &MirProgram, callee: &Callee) -> String {
    match callee {
        Callee::Mono(key) => mono_key(program, key),
        Callee::Builtin(builtin) => format!("{builtin:?}"),
        Callee::Indirect(operand) => format!("*{}", self::operand(program, operand)),
    }
}

pub fn mono_key(program: &MirProgram, key: &MonoKey) -> String {
    let name = match key.callee {
        crate::CalleeRef::Function(def) => program.checked.program.def_name(def).to_owned(),
        crate::CalleeRef::Method {
            impl_index,
            method_index,
        } => format!("impl{impl_index}::method{method_index}"),
        crate::CalleeRef::Lambda { expr, .. } => format!("lambda_{}", expr.0),
    };
    if key.types.is_empty() {
        name
    } else {
        let args = key
            .types
            .iter()
            .map(|(_, ty)| program.types().display(*ty))
            .collect::<Vec<_>>()
            .join(", ");
        format!("{name}<{args}>")
    }
}

pub fn statement(program: &MirProgram, statement: &Statement) -> String {
    match &statement.kind {
        StatementKind::Assign { place, rvalue } => {
            format!(
                "{} = {}",
                self::place(program, place),
                self::rvalue(program, rvalue)
            )
        }
        StatementKind::Drop(place) => format!("drop {}", self::place(program, place)),
        StatementKind::StorageLive(local) => format!("storage_live _{}", local.0),
        StatementKind::StorageDead(local) => format!("storage_dead _{}", local.0),
        StatementKind::Nop => "nop".to_owned(),
    }
}

pub fn terminator(program: &MirProgram, terminator: &Terminator) -> String {
    match terminator {
        Terminator::Goto(block) => format!("goto bb{}", block.0),
        Terminator::Switch {
            cond,
            then_bb,
            else_bb,
        } => format!(
            "switch {} ? bb{} : bb{}",
            operand(program, cond),
            then_bb.0,
            else_bb.0
        ),
        Terminator::SwitchVariant {
            place,
            variant_index,
            tag,
            then_bb,
            else_bb,
        } => format!(
            "switch_variant {} == {variant_index} ({}) ? bb{} : bb{}",
            self::place(program, place),
            program.checked.program.interner.resolve(*tag),
            then_bb.0,
            else_bb.0
        ),
        Terminator::Return => "return".to_owned(),
        Terminator::Unreachable => "unreachable".to_owned(),
    }
}

pub fn span(span: Span) -> String {
    format!("@{}..{}", span.start, span.end)
}

pub fn type_name(checked: &CheckedProgram, ty: vela_types::types::TypeId) -> String {
    checked.types.display(ty)
}
