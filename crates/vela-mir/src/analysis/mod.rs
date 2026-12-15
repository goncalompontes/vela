//! MIR ownership and borrow verification passes.

mod borrow;
mod init;
mod place;

use vela_base::DiagSink;

use crate::MirProgram;

pub fn check(program: &mut MirProgram, diags: &mut DiagSink) {
    for body in &mut program.bodies {
        init::check(body, &program.checked, diags);
        borrow::check(body, &program.checked, diags);
    }
}
