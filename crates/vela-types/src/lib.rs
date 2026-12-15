//! Vela type checking, module/path resolution, and flow-sensitive refinement.

pub mod check;
pub mod program;
pub mod types;

use std::collections::HashMap;

use vela_base::{Diag, DiagSink};

pub use check::{
    BuiltinFn, CallInfo, CallTarget, CheckedProgram, DataInfo, DataKindInfo, FnSig, GenericParam,
    ImplInfo, MethodEntry, PatternInfo, PatternVariant, Subst, TypeChecker, ValueTarget,
    check_program,
};
pub use program::{DefDecl, DefId, DefKind, ModuleId, Program, TypePath, ValuePath};
pub use types::{
    FloatTy, IntTy, ParamId, RefMode, Row, RowTail, RowVar, TypeId, TypeKind, TypeStore,
};

/// Runs type checking after parsing, returning diagnostics and unit file paths.
pub fn check_types_with_paths(
    source: &str,
    files: &HashMap<String, String>,
) -> (Option<CheckedProgram>, Vec<Diag>, Vec<Option<String>>) {
    let mut parse_diags = DiagSink::new();
    let program = Program::build(source, files, &mut parse_diags);
    let paths = program.unit_paths();
    if parse_diags.has_errors() {
        return (None, parse_diags.into_vec(), paths);
    }
    let mut type_diags = DiagSink::new();
    let checked = TypeChecker::new(program, &mut type_diags).run();
    (Some(checked), type_diags.into_vec(), paths)
}

pub fn check_types(
    source: &str,
    files: &HashMap<String, String>,
) -> (Option<CheckedProgram>, Vec<Diag>) {
    let (checked, diags, _) = check_types_with_paths(source, files);
    (checked, diags)
}

#[cfg(test)]
mod tests;
