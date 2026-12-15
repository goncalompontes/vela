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
        Command::Build { file, output } => run_build(file, output.as_deref()),
        Command::Run { file, args } => run_program(file, args),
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

fn run_build(file: &str, output: Option<&str>) -> i32 {
    let temp = temp_dir();
    if let Err(error) = fs::create_dir_all(&temp) {
        return fail(&format!("could not create temporary directory: {error}"));
    }
    let output = output.map_or_else(|| default_output(file), std::path::PathBuf::from);
    let status = compile(file, &output, &temp, true);
    let _ = fs::remove_dir_all(&temp);
    status
}

fn run_program(file: &str, args: &[String]) -> i32 {
    let temp = temp_dir();
    if let Err(error) = fs::create_dir_all(&temp) {
        return fail(&format!("could not create temporary directory: {error}"));
    }
    let binary = temp.join("program");
    let status = compile(file, &binary, &temp, false);
    if status != 0 {
        let _ = fs::remove_dir_all(&temp);
        return status;
    }
    let status = std::process::Command::new(&binary).args(args).status();
    let _ = fs::remove_dir_all(&temp);
    match status {
        Ok(status) => status.code().unwrap_or(2),
        Err(error) => fail(&format!("could not run generated program: {error}")),
    }
}

fn compile(file: &str, output: &std::path::Path, temp: &std::path::Path, announce: bool) -> i32 {
    let (analysis, label) = match load(file) {
        Ok(loaded) => loaded,
        Err(error) => return fail(&error),
    };
    print_diagnostics(&analysis, &label);
    if analysis.has_errors() {
        return 1;
    }
    let Some(mir) = analysis.mir.as_ref() else {
        return fail("MIR is unavailable");
    };
    if !mir.bodies.iter().any(|body| body.name == "main") {
        return fail("no `main` function to build");
    }
    let source = match vela_codegen::emit_c(mir) {
        Ok(source) => source,
        Err(error) => return fail(&format!("code generation failed: {error}")),
    };
    let source_path = temp.join("main.c");
    if let Err(error) = fs::write(&source_path, source) {
        return fail(&format!("could not write generated C: {error}"));
    }
    let compiled = std::process::Command::new("cc")
        .arg("-std=c11")
        .arg("-O2")
        .arg("-o")
        .arg(output)
        .arg(&source_path)
        .output();
    match compiled {
        Ok(compiled) if compiled.status.success() => {
            if announce {
                println!("{}", output.display());
            }
            0
        }
        Ok(compiled) => {
            eprintln!("velac: cc failed with status {}", compiled.status);
            let stderr = String::from_utf8_lossy(&compiled.stderr);
            if !stderr.is_empty() {
                eprintln!("{stderr}");
            }
            2
        }
        Err(error) => fail(&format!("could not invoke cc: {error}")),
    }
}

fn default_output(file: &str) -> std::path::PathBuf {
    if file == "-" {
        return std::path::PathBuf::from("a.out");
    }
    let path = std::path::Path::new(file);
    path.file_stem().map_or_else(
        || std::path::PathBuf::from("a.out"),
        std::path::PathBuf::from,
    )
}

fn temp_dir() -> std::path::PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    std::env::temp_dir().join(format!("velac-{}-{nanos}", std::process::id()))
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
    let files = if file == "-" {
        std::collections::HashMap::new()
    } else {
        let path = std::path::Path::new(file);
        let dir = path.parent().unwrap_or_else(|| std::path::Path::new("."));
        vela_inspect::load_module_files(&source, dir, &std::collections::HashMap::new())
    };
    Ok((Analysis::analyze_with_files(&source, &files), label))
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

fn print_diagnostics(analysis: &Analysis, root_label: &str) {
    for diagnostic in &analysis.diagnostics {
        let severity = match diagnostic.severity {
            vela_base::Severity::Error => "error",
            vela_base::Severity::Warning => "warning",
            vela_base::Severity::Note => "note",
        };
        let module = analysis
            .unit_paths
            .get(diagnostic.primary.file.0 as usize)
            .and_then(Option::as_deref);
        let label = module.unwrap_or(root_label);
        let source = module
            .and_then(|path| analysis.files.get(path))
            .map_or(analysis.source.as_str(), String::as_str);
        let layout = SourceLayout::new(source);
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
