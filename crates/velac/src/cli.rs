//! Command-line parsing for the Vela compiler driver.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Text,
    Json,
    Dot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DumpKind {
    Tokens,
    Shrub,
    Ast,
    Mir,
}

#[derive(Debug)]
pub enum Command {
    Check {
        file: String,
    },
    Tokens {
        file: String,
        json: bool,
    },
    Shrub {
        file: String,
        format: Format,
    },
    Ast {
        file: String,
        format: Format,
    },
    Mir {
        file: String,
        format: Format,
    },
    Build {
        file: String,
        output: Option<String>,
    },
    Run {
        file: String,
        args: Vec<String>,
    },
    Playground {
        file: Option<String>,
        port: u16,
    },
    Help,
}

pub fn parse_args<I>(args: I) -> Result<Command, String>
where
    I: IntoIterator<Item = String>,
{
    let mut args: Vec<String> = args.into_iter().collect();
    if args.is_empty() {
        return Ok(Command::Help);
    }
    let command = args.remove(0);
    match command.as_str() {
        "help" | "--help" | "-h" => Ok(Command::Help),
        "check" => parse_check(args),
        "tokens" => parse_tokens(args),
        "shrub" => parse_dump(args, DumpKind::Shrub),
        "ast" => parse_dump(args, DumpKind::Ast),
        "mir" => parse_dump(args, DumpKind::Mir),
        "build" => parse_build(args),
        "run" => parse_run(args),
        "playground" => parse_playground(args),
        path => Ok(Command::Check {
            file: path.to_owned(),
        }),
    }
}

fn parse_check(args: Vec<String>) -> Result<Command, String> {
    let file = single_file(args)?;
    Ok(Command::Check { file })
}

fn parse_tokens(args: Vec<String>) -> Result<Command, String> {
    let (file, flags) = split_file_and_flags(args)?;
    if flags.iter().any(|flag| flag == "--dot") {
        return Err("`tokens` does not support --dot".to_owned());
    }
    let json = flags.iter().any(|flag| flag == "--json");
    Ok(Command::Tokens { file, json })
}

fn parse_dump(args: Vec<String>, kind: DumpKind) -> Result<Command, String> {
    let (file, flags) = split_file_and_flags(args)?;
    let json = flags.iter().any(|flag| flag == "--json");
    let dot = flags.iter().any(|flag| flag == "--dot");
    if json && dot {
        return Err("pick either --json or --dot, not both".to_owned());
    }
    let format = if dot {
        Format::Dot
    } else if json {
        Format::Json
    } else {
        Format::Text
    };
    let command = match kind {
        DumpKind::Shrub => Command::Shrub { file, format },
        DumpKind::Ast => Command::Ast { file, format },
        DumpKind::Mir => Command::Mir { file, format },
        DumpKind::Tokens => Command::Tokens { file, json },
    };
    Ok(command)
}

fn parse_build(args: Vec<String>) -> Result<Command, String> {
    let mut file = None;
    let mut output = None;
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        if arg == "-o" || arg == "--output" {
            let value = iter
                .next()
                .ok_or_else(|| format!("{arg} requires a path"))?;
            output = Some(value);
        } else if let Some(value) = arg.strip_prefix("--output=") {
            output = Some(value.to_owned());
        } else if arg.starts_with('-') && arg != "-" {
            return Err(format!("unknown flag `{arg}`"));
        } else if file.replace(arg).is_some() {
            return Err("build accepts exactly one input file".to_owned());
        }
    }
    let file = file.ok_or_else(|| "build requires an input file".to_owned())?;
    Ok(Command::Build { file, output })
}

fn parse_run(args: Vec<String>) -> Result<Command, String> {
    let mut iter = args.into_iter();
    let file = iter
        .next()
        .ok_or_else(|| "run requires an input file".to_owned())?;
    let mut rest = iter.collect::<Vec<_>>();
    if rest.first().is_some_and(|arg| arg == "--") {
        rest.remove(0);
    }
    Ok(Command::Run { file, args: rest })
}

fn parse_playground(args: Vec<String>) -> Result<Command, String> {
    let mut file = None;
    let mut port = 7878u16;
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        if arg == "--port" {
            let value = iter
                .next()
                .ok_or_else(|| "--port requires a value".to_owned())?;
            port = value
                .parse()
                .map_err(|_| format!("invalid port `{value}`"))?;
        } else if let Some(value) = arg.strip_prefix("--port=") {
            port = value
                .parse()
                .map_err(|_| format!("invalid port `{value}`"))?;
        } else if let Some(path) = arg.strip_prefix('-').filter(|flag| !flag.is_empty()) {
            return Err(format!("unknown flag `-{path}`"));
        } else if file.replace(arg).is_some() {
            return Err("playground accepts at most one file".to_owned());
        }
    }
    Ok(Command::Playground { file, port })
}

fn single_file(args: Vec<String>) -> Result<String, String> {
    let (file, flags) = split_file_and_flags(args)?;
    if let Some(flag) = flags.first() {
        return Err(format!("unknown flag `{flag}`"));
    }
    Ok(file)
}

fn split_file_and_flags(args: Vec<String>) -> Result<(String, Vec<String>), String> {
    let mut positional = Vec::new();
    let mut flags = Vec::new();
    for arg in args {
        if arg.starts_with('-') && arg != "-" {
            flags.push(arg);
        } else {
            positional.push(arg);
        }
    }
    if positional.len() != 1 {
        return Err("expected exactly one input file (use `-` for stdin)".to_owned());
    }
    Ok((positional.remove(0), flags))
}

pub fn usage() -> &'static str {
    "\
Vela compiler driver

Usage:
  velac check <file>              Run the front-end and print diagnostics
  velac tokens <file> [--json]    Dump lexer tokens
  velac shrub <file> [--json|--dot]  Dump the Shrubbery group tree
  velac ast <file> [--json|--dot]    Dump the enforested AST
  velac mir <file> [--json|--dot]    Dump monomorphized MIR, loans, and origins
  velac build <file> [-o output]     Compile to a native executable
  velac run <file> [-- args...]      Compile and run a native executable
  velac playground [file] [--port PORT]  Open the interactive AST playground
  velac <file>                    Shorthand for `velac check <file>`

Use `-` as the file to read from stdin. Diagnostics always go to stderr, so
JSON and DOT output stay clean on stdout.
"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Command, String> {
        parse_args(args.iter().map(|arg| (*arg).to_owned()))
    }

    #[test]
    fn parses_dump_commands_and_formats() {
        assert!(matches!(
            parse(&["check", "a.vl"]),
            Ok(Command::Check { .. })
        ));
        assert!(matches!(parse(&["a.vl"]), Ok(Command::Check { .. })));
        assert!(matches!(
            parse(&["tokens", "--json", "a.vl"]),
            Ok(Command::Tokens { json: true, .. })
        ));
        assert!(matches!(
            parse(&["ast", "--dot", "a.vl"]),
            Ok(Command::Ast {
                format: Format::Dot,
                ..
            })
        ));
        assert!(matches!(
            parse(&["mir", "--json", "a.vl"]),
            Ok(Command::Mir {
                format: Format::Json,
                ..
            })
        ));
        assert!(matches!(
            parse(&["build", "a.vl", "-o", "out"]),
            Ok(Command::Build {
                output: Some(ref output),
                ..
            }) if output == "out"
        ));
        assert!(matches!(
            parse(&["run", "a.vl", "--", "one", "two"]),
            Ok(Command::Run { args, .. }) if args == ["one", "two"]
        ));
        assert!(matches!(
            parse(&["shrub", "-"]),
            Ok(Command::Shrub {
                format: Format::Text,
                ..
            })
        ));
    }

    #[test]
    fn rejects_conflicting_or_missing_arguments() {
        assert!(parse(&["ast", "--json", "--dot", "a.vl"]).is_err());
        assert!(parse(&["check"]).is_err());
        assert!(parse(&["check", "a.vl", "b.vl"]).is_err());
        assert!(parse(&["tokens", "--dot", "a.vl"]).is_err());
    }

    #[test]
    fn parses_playground_options() {
        assert!(matches!(
            parse(&["playground", "--port", "9000", "a.vl"]),
            Ok(Command::Playground {
                port: 9000,
                file: Some(_),
            })
        ));
        assert!(matches!(
            parse(&["playground", "--port=0"]),
            Ok(Command::Playground {
                port: 0,
                file: None
            })
        ));
        assert!(parse(&["playground", "--port", "nope"]).is_err());
    }
}
