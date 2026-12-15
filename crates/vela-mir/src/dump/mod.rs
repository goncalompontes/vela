//! MIR text, JSON, and DOT dumps.

mod common;
mod dot;
mod json;
mod text;

use serde_json::Value;

use crate::MirProgram;

pub fn text(program: &MirProgram) -> String {
    text::program(program)
}

pub fn json(program: &MirProgram) -> Value {
    json::program(program)
}

pub fn dot(program: &MirProgram) -> String {
    dot::program(program)
}
