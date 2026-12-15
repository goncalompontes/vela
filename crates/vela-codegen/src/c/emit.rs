//! C emitter: function bodies, control flow, and module assembly.

use std::collections::BTreeMap;
use std::fmt::Write;

use vela_base::Symbol;
use vela_mir::{
    BasicBlock, Callee, LocalId, MirBody, MirProgram, StatementKind, Terminator, TypeKind,
};

use super::runtime::PRELUDE;
use super::types::CTypeCtx;
use crate::{Backend, CodegenError};

#[derive(Default)]
pub struct CBootstrapBackend;

impl Backend for CBootstrapBackend {
    fn emit(&mut self, program: &MirProgram) -> Result<String, CodegenError> {
        emit_program(program)
    }
}

pub(super) struct CEmitter<'a> {
    pub program: &'a MirProgram,
    pub types: CTypeCtx<'a>,
    pub strings: BTreeMap<Symbol, usize>,
    pub string_defs: Vec<String>,
    pub prototypes: Vec<String>,
    pub functions: Vec<String>,
}

pub(super) fn emit_program(program: &MirProgram) -> Result<String, CodegenError> {
    let mut emitter = CEmitter {
        program,
        types: CTypeCtx::new(program),
        strings: BTreeMap::new(),
        string_defs: Vec::new(),
        prototypes: Vec::new(),
        functions: Vec::new(),
    };
    let mut main = None;
    for body in &program.bodies {
        let text = emitter.emit_body(body)?;
        if body.name == "main" {
            main = Some(body.id);
        }
        emitter.functions.push(text);
    }
    let main_text = match main {
        Some(id) => emitter.emit_main_wrapper(id)?,
        None => String::new(),
    };
    let mut out = String::from(PRELUDE);
    out.push('\n');
    for definition in emitter.types.definitions() {
        out.push_str(definition);
        out.push_str("\n\n");
    }
    for helper in emitter.types.helper_definitions() {
        out.push_str(helper);
        out.push_str("\n\n");
    }
    for definition in &emitter.string_defs {
        out.push_str(definition);
        out.push('\n');
    }
    out.push('\n');
    for prototype in &emitter.prototypes {
        out.push_str(prototype);
        out.push('\n');
    }
    out.push('\n');
    for function in &emitter.functions {
        out.push_str(function);
        out.push_str("\n\n");
    }
    out.push_str(&main_text);
    Ok(out)
}

impl CEmitter<'_> {
    fn emit_body(&mut self, body: &MirBody) -> Result<String, CodegenError> {
        let ret_ty = body.locals[0].ty;
        let ret_c = self.types.ctype(ret_ty)?;
        let ret = if is_unit(self.program, ret_ty) {
            "void".to_owned()
        } else {
            ret_c
        };
        let params = body
            .locals
            .iter()
            .enumerate()
            .filter(|(_, local)| local.is_param)
            .map(|(index, local)| Ok(format!("{} _{}", self.types.ctype(local.ty)?, index)))
            .collect::<Result<Vec<_>, CodegenError>>()?
            .join(", ");
        let params = if params.is_empty() {
            "void".to_owned()
        } else {
            params
        };
        self.prototypes
            .push(format!("static {ret} vela_fn_{}({params});", body.id.0));
        let mut out = String::new();
        let _ = writeln!(out, "static {ret} vela_fn_{}({params}) {{", body.id.0);
        for (index, local) in body.locals.iter().enumerate() {
            if local.is_param {
                continue;
            }
            let _ = writeln!(
                out,
                "    {} _{} = {{0}};",
                self.types.ctype(local.ty)?,
                index
            );
        }
        let _ = writeln!(out, "    goto bb0;");
        for (index, block) in body.blocks.iter().enumerate() {
            self.emit_block(body, block, index, &mut out)?;
        }
        out.push_str("}\n");
        Ok(out)
    }

    fn emit_block(
        &mut self,
        body: &MirBody,
        block: &BasicBlock,
        index: usize,
        out: &mut String,
    ) -> Result<(), CodegenError> {
        let _ = writeln!(out, "bb{index}:;");
        for statement in &block.statements {
            match &statement.kind {
                StatementKind::Assign { place, rvalue } => {
                    let place_text = self.c_place(body, place)?;
                    let ty = place_type(self.program, body, place);
                    if let vela_mir::Rvalue::Use(
                        vela_mir::Operand::Copy(source) | vela_mir::Operand::Move(source),
                    ) = rvalue
                    {
                        let source_ty = place_type(self.program, body, source);
                        let source_kind = self
                            .program
                            .types()
                            .kind(self.program.types().resolve_var(source_ty))
                            .clone();
                        let target_kind = self
                            .program
                            .types()
                            .kind(self.program.types().resolve_var(ty))
                            .clone();
                        if matches!(source_kind, TypeKind::Variant(_))
                            && matches!(target_kind, TypeKind::Variant(_))
                            && self.types.ctype(source_ty)? != self.types.ctype(ty)?
                        {
                            return Err(CodegenError::new(
                                "structural variant coercion is not supported by the C backend yet",
                            ));
                        }
                    }
                    if !same_place_assignment(place, rvalue)
                        && let Some(helper) = self.types.drop_helper(ty)?
                    {
                        let _ = writeln!(out, "    {helper}(&({place_text}));");
                    }
                    let value = self.c_rvalue(body, rvalue, ty)?;
                    if is_unit(self.program, ty) && matches!(rvalue, vela_mir::Rvalue::Call { .. })
                    {
                        let _ = writeln!(out, "    {value};");
                    } else {
                        let _ = writeln!(out, "    {place_text} = {value};");
                    }
                }
                StatementKind::Drop(place) => {
                    let place_text = self.c_place(body, place)?;
                    let ty = place_type(self.program, body, place);
                    if let Some(helper) = self.types.drop_helper(ty)? {
                        let _ = writeln!(out, "    {helper}(&({place_text}));");
                    } else {
                        let _ = writeln!(out, "    /* drop {place_text} */;");
                    }
                }
                StatementKind::StorageLive(_)
                | StatementKind::StorageDead(_)
                | StatementKind::Nop => {}
            }
        }
        self.emit_terminator(body, &block.terminator, out)
    }

    fn emit_terminator(
        &mut self,
        body: &MirBody,
        terminator: &Terminator,
        out: &mut String,
    ) -> Result<(), CodegenError> {
        match terminator {
            Terminator::Goto(block) => {
                let _ = writeln!(out, "    goto bb{};", block.0);
            }
            Terminator::Switch {
                cond,
                then_bb,
                else_bb,
            } => {
                let cond = self.c_operand(body, cond)?;
                let _ = writeln!(
                    out,
                    "    if ({cond}) goto bb{}; else goto bb{};",
                    then_bb.0, else_bb.0
                );
            }
            Terminator::SwitchVariant {
                place,
                variant_index,
                then_bb,
                else_bb,
                ..
            } => {
                let place = self.c_place(body, place)?;
                let _ = writeln!(
                    out,
                    "    if ({place}.tag == {variant_index}) goto bb{}; else goto bb{};",
                    then_bb.0, else_bb.0
                );
            }
            Terminator::Return => {
                let ret_ty = body.locals[0].ty;
                if is_unit(self.program, ret_ty) {
                    out.push_str("    return;\n");
                } else {
                    let ret = self.c_place(body, &vela_mir::Place::local(LocalId(0)))?;
                    let _ = writeln!(out, "    return {ret};");
                }
            }
            Terminator::Unreachable => out.push_str("    abort();\n"),
        }
        Ok(())
    }

    fn emit_main_wrapper(&mut self, id: vela_mir::MonoId) -> Result<String, CodegenError> {
        let body = self.program.body(id);
        if body.locals.iter().any(|local| local.is_param) {
            return Err(CodegenError::new(
                "`main` must not take parameters for a native executable",
            ));
        }
        let ret_ty = body.locals[0].ty;
        let call = format!("vela_fn_{}()", body.id.0);
        if is_unit(self.program, ret_ty) {
            Ok(format!(
                "int main(void) {{\n    {call};\n    return 0;\n}}\n"
            ))
        } else {
            Ok(format!(
                "int main(void) {{\n    return (int)({call});\n}}\n"
            ))
        }
    }

    pub fn string_literal(&mut self, symbol: Symbol) -> usize {
        if let Some(&index) = self.strings.get(&symbol) {
            return index;
        }
        let index = self.strings.len();
        let text = self.program.checked.program.interner.resolve(symbol);
        self.strings.insert(symbol, index);
        self.string_defs.push(format!(
            "static const char vela_str_{index}[] = \"{}\";",
            c_escape(text)
        ));
        index
    }
}

pub(super) fn place_type(
    _program: &MirProgram,
    body: &MirBody,
    place: &vela_mir::Place,
) -> vela_mir::TypeId {
    place
        .projections
        .last()
        .and_then(vela_mir::Projection::ty)
        .unwrap_or_else(|| body.locals[place.local.0 as usize].ty)
}

fn same_place_assignment(place: &vela_mir::Place, rvalue: &vela_mir::Rvalue) -> bool {
    matches!(
        rvalue,
        vela_mir::Rvalue::Use(vela_mir::Operand::Copy(source) | vela_mir::Operand::Move(source))
            if source == place
    )
}

pub(super) fn is_unit(program: &MirProgram, ty: vela_mir::TypeId) -> bool {
    matches!(
        program.types().kind(program.types().resolve_var(ty)),
        TypeKind::Unit
    )
}

pub(super) fn callee_name(program: &MirProgram, callee: &Callee) -> Result<String, CodegenError> {
    match callee {
        Callee::Mono(key) => program
            .index
            .get(key)
            .map(|id| format!("vela_fn_{}", id.0))
            .ok_or_else(|| CodegenError::new("call target was not monomorphized")),
        Callee::Builtin(builtin) => Ok(match builtin {
            vela_types::BuiltinFn::Println => "vela_println".to_owned(),
            vela_types::BuiltinFn::Panic => "vela_panic".to_owned(),
        }),
        Callee::Indirect(_) => Err(CodegenError::new(
            "indirect calls are not supported by the C backend yet",
        )),
    }
}

fn c_escape(text: &str) -> String {
    let mut out = String::new();
    for byte in text.as_bytes() {
        match byte {
            b'"' => out.push_str("\\\""),
            b'\\' => out.push_str("\\\\"),
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            b'\t' => out.push_str("\\t"),
            0x20..=0x7e => out.push(*byte as char),
            other => {
                let _ = write!(out, "\\{other:03o}");
            }
        }
    }
    out
}
