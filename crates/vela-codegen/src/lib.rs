//! Vela code generation.
//!
//! The first backend is a C11 bootstrap backend. It keeps the pipeline
//! end-to-end testable while the QBE backend is added behind the same
//! [`Backend`] boundary.

mod c;

pub use c::CBootstrapBackend;

use vela_mir::MirProgram;

#[derive(Debug, Clone)]
pub struct CodegenError {
    pub message: String,
}

impl CodegenError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl std::fmt::Display for CodegenError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for CodegenError {}

/// A backend turns monomorphized MIR into a source artifact that can be
/// handed to a system toolchain.
pub trait Backend {
    fn emit(&mut self, program: &MirProgram) -> Result<String, CodegenError>;
}

pub fn emit_c(program: &MirProgram) -> Result<String, CodegenError> {
    CBootstrapBackend.emit(program)
}

#[cfg(test)]
mod tests;
