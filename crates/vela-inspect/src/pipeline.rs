//! Running the Vela front-end (lexer -> Shrubbery -> AST) and retaining all
//! intermediate results for inspection.

use std::collections::HashMap;

use serde_json::Value;
use vela_base::{Diag, DiagSink, FileId, Interner, Severity, Symbol};
use vela_lexer::{Lexer, Token};
use vela_macro::EnforestOutput;
use vela_shrubbery::{ShrubberyTree, parse};

use crate::layout::SourceLayout;
use crate::{dot, json, text};

pub struct Analysis {
    pub source: String,
    pub files: HashMap<String, String>,
    pub interner: Interner<Symbol>,
    pub tokens: Vec<Token>,
    pub shrub: ShrubberyTree,
    pub enforest: EnforestOutput,
    pub diagnostics: Vec<Diag>,
    pub unit_paths: Vec<Option<String>>,
    pub mir: Option<vela_mir::MirProgram>,
}

impl Analysis {
    /// Run the full front-end over `source`, preserving tokens, Shrubbery tree,
    /// enforested AST, MIR, and every diagnostic.
    pub fn analyze(source: &str) -> Self {
        Self::analyze_with_files(source, &HashMap::new())
    }

    pub fn analyze_with_files(source: &str, files: &HashMap<String, String>) -> Self {
        let interner = Interner::new();
        let mut diags = DiagSink::new();
        let lexed: Vec<_> = Lexer::new(FileId(0), source, &interner).collect();
        let tokens = lexed
            .iter()
            .filter_map(|item| item.as_ref().ok().copied())
            .collect();
        let tree = parse(lexed.into_iter(), &mut diags);
        let shrub = tree.clone();
        let enforest = vela_macro::enforest(tree, &interner, &mut diags);
        let parse_failed = diags.has_errors();
        let (typed, type_diags, unit_paths) = if parse_failed {
            (None, Vec::new(), vec![None])
        } else {
            vela_types::check_types_with_paths(source, files)
        };
        let type_failed = type_diags
            .iter()
            .any(|diag| diag.severity == Severity::Error);
        for diag in type_diags {
            diags.push(diag);
        }
        let mir = if type_failed {
            None
        } else {
            typed.map(|checked| {
                let mut mir_diags = DiagSink::new();
                let program = vela_mir::build(checked, &mut mir_diags);
                for diag in mir_diags.into_vec() {
                    diags.push(diag);
                }
                program
            })
        };
        Self {
            source: source.to_owned(),
            files: files.clone(),
            interner,
            tokens,
            shrub,
            enforest,
            diagnostics: diags.into_vec(),
            unit_paths,
            mir,
        }
    }

    pub fn has_errors(&self) -> bool {
        self.diagnostics
            .iter()
            .any(|diag| diag.severity == Severity::Error)
    }

    pub fn error_count(&self) -> usize {
        self.diagnostics
            .iter()
            .filter(|diag| diag.severity == Severity::Error)
            .count()
    }

    pub fn tokens_text(&self) -> String {
        text::tokens(self)
    }

    pub fn shrub_text(&self) -> String {
        text::shrub(self)
    }

    pub fn ast_text(&self) -> String {
        text::ast(self)
    }

    pub fn tokens_json(&self) -> Value {
        let layout = SourceLayout::new(&self.source);
        Value::Array(json::tokens(self, &layout))
    }

    pub fn shrub_json(&self) -> Value {
        let layout = SourceLayout::new(&self.source);
        json::shrub_tree(self, &layout)
    }

    pub fn ast_json(&self) -> Value {
        let layout = SourceLayout::new(&self.source);
        json::ast_tree(self, &layout)
    }

    pub fn shrub_dot(&self) -> String {
        dot::shrub(self)
    }

    pub fn ast_dot(&self) -> String {
        dot::ast(self)
    }

    pub fn mir_text(&self) -> String {
        self.mir.as_ref().map_or_else(
            || "MIR is unavailable (fix earlier errors first)\n".to_owned(),
            vela_mir::MirProgram::text,
        )
    }

    pub fn mir_json(&self) -> Value {
        self.mir
            .as_ref()
            .map_or(Value::Null, vela_mir::MirProgram::json)
    }

    pub fn mir_dot(&self) -> String {
        self.mir
            .as_ref()
            .map_or_else(|| "digraph mir {}\n".to_owned(), vela_mir::MirProgram::dot)
    }

    pub fn highlights(&self) -> Vec<crate::semantic::Highlight> {
        crate::semantic::highlights(self)
    }

    pub fn to_json(&self) -> Value {
        let layout = SourceLayout::new(&self.source);
        json::analysis(self, &layout)
    }
}
