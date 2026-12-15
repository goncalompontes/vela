//! Execution of CLI commands.

use std::fs;
use std::io::{self, Read};

use vela_inspect::{Analysis, SAMPLES, SourceLayout};

use crate::cli::{Command, DumpKind, Format};

pub fn run(command: &Command) -> i32 {
    match command {
        Command::Help => {
            print!("{}", crate::cli::usage());
            0
        }
        Command::Check { file } => run_check(file),
        Command::Tokens { file, json } => run_dump(
            file,
            DumpKind::Tokens,
            if *json { Format::Json } else { Format::Text },
        ),
        Command::Shrub { file, format } => run_dump(file, DumpKind::Shrub, *format),
        Command::Ast { file, format } => run_dump(file, DumpKind::Ast, *format),
        Command::Mir { file, format } => run_dump(file, DumpKind::Mir, *format),
        Command::Playground { file, port } => run_playground(file.as_deref(), *port),
    }
}

fn run_check(file: &str) -> i32 {
    let (analysis, label) = match load(file) {
        Ok(loaded) => loaded,
        Err(error) => return fail(&error),
    };
    print_diagnostics(&analysis, &label);
    println!(
        "{label}: {} items, {} tokens, {} errors",
        analysis.enforest.unit.items.len(),
        analysis.tokens.len(),
        analysis.error_count()
    );
    i32::from(analysis.has_errors())
}

fn run_dump(file: &str, kind: DumpKind, format: Format) -> i32 {
    let (analysis, label) = match load(file) {
        Ok(loaded) => loaded,
        Err(error) => return fail(&error),
    };
    print_diagnostics(&analysis, &label);
    match format {
        Format::Text => {
            let text = match kind {
                DumpKind::Tokens => analysis.tokens_text(),
                DumpKind::Shrub => analysis.shrub_text(),
                DumpKind::Ast => analysis.ast_text(),
                DumpKind::Mir => analysis.mir_text(),
            };
            print!("{text}");
        }
        Format::Json => {
            let value = match kind {
                DumpKind::Tokens => analysis.tokens_json(),
                DumpKind::Shrub => analysis.shrub_json(),
                DumpKind::Ast => analysis.ast_json(),
                DumpKind::Mir => analysis.mir_json(),
            };
            match serde_json::to_string_pretty(&value) {
                Ok(text) => println!("{text}"),
                Err(error) => return fail(&format!("could not serialize JSON: {error}")),
            }
        }
        Format::Dot => {
            let dot = match kind {
                DumpKind::Shrub => analysis.shrub_dot(),
                DumpKind::Ast => analysis.ast_dot(),
                DumpKind::Mir => analysis.mir_dot(),
                DumpKind::Tokens => {
                    return fail("`tokens` does not support DOT output");
                }
            };
            print!("{dot}");
        }
    }
    0
}

fn run_playground(file: Option<&str>, port: u16) -> i32 {
    let source = match file {
        Some(path) => match read_source(path) {
            Ok(source) => source,
            Err(error) => return fail(&error),
        },
        None => SAMPLES
            .first()
            .map_or_else(String::new, |sample| sample.source.to_owned()),
    };
    match crate::playground::serve(port, source) {
        Ok(()) => 0,
        Err(error) => fail(&format!("could not start playground: {error}")),
    }
}

fn load(file: &str) -> Result<(Analysis, String), String> {
    let source = read_source(file)?;
    let label = if file == "-" {
        "<stdin>".to_owned()
    } else {
        file.to_owned()
    };
    Ok((Analysis::analyze(&source), label))
}

fn read_source(file: &str) -> Result<String, String> {
    if file == "-" {
        let mut source = String::new();
        io::stdin()
            .read_to_string(&mut source)
            .map_err(|error| format!("could not read stdin: {error}"))?;
        return Ok(source);
    }
    fs::read_to_string(file).map_err(|error| format!("could not read {file}: {error}"))
}

fn fail(message: &str) -> i32 {
    eprintln!("velac: {message}");
    2
}

fn print_diagnostics(analysis: &Analysis, label: &str) {
    let layout = SourceLayout::new(&analysis.source);
    for diagnostic in &analysis.diagnostics {
        let severity = match diagnostic.severity {
            vela_base::Severity::Error => "error",
            vela_base::Severity::Warning => "warning",
            vela_base::Severity::Note => "note",
        };
        let (line, column) = layout.line_col(diagnostic.primary.start);
        eprintln!("{severity}[{label}:{line}:{column}] {}", diagnostic.message);
        let source_line = layout.line_text(line);
        if source_line.is_empty() {
            continue;
        }
        let (end_line, end_column) = layout.line_col(diagnostic.primary.end);
        let width = if end_line == line {
            end_column.saturating_sub(column).max(1) as usize
        } else {
            1
        };
        let marker = format!(
            "{}{}",
            " ".repeat(column.saturating_sub(1) as usize),
            "^".repeat(width)
        );
        eprintln!("    |");
        eprintln!("{line:>4} | {source_line}");
        eprintln!("     | {marker}");
    }
}
