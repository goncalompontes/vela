//! Recursive loading of module files referenced by `mod "file.vl"`.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use vela_base::{FileId, Interner};
use vela_lexer::{Lexer, TokenKind};

pub fn module_files(source: &str) -> Vec<String> {
    let interner = Interner::new();
    let tokens = Lexer::new(FileId(0), source, &interner)
        .filter_map(Result::ok)
        .collect::<Vec<_>>();
    let mut files = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        let TokenKind::Ident(symbol) = token.kind else {
            continue;
        };
        if interner.resolve(symbol) != "mod" {
            continue;
        }
        let next = tokens[index + 1..]
            .iter()
            .find(|token| !matches!(token.kind, TokenKind::Newline));
        if let Some(TokenKind::String(name)) = next.map(|token| token.kind) {
            files.push(interner.resolve(name).to_owned());
        }
    }
    files
}

pub fn resolve_module_path(from: Option<&str>, target: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    if let Some(from) = from {
        let components: Vec<&str> = from.split('/').collect();
        for component in &components[..components.len().saturating_sub(1)] {
            push_component(&mut parts, component);
        }
    }
    for component in target.split('/') {
        push_component(&mut parts, component);
    }
    parts.join("/")
}

fn push_component<'a>(parts: &mut Vec<&'a str>, component: &'a str) {
    match component {
        "" | "." => {}
        ".." => {
            if parts.last().is_some_and(|part| *part != "..") {
                parts.pop();
            } else {
                parts.push("..");
            }
        }
        other => parts.push(other),
    }
}

pub fn load_module_files(
    root_source: &str,
    root_dir: &Path,
    overrides: &HashMap<String, String>,
) -> HashMap<String, String> {
    let mut files = HashMap::new();
    let mut seen = HashSet::new();
    let mut queue = vec![(None, root_source.to_owned())];
    while let Some((current, source)) = queue.pop() {
        for literal in module_files(&source) {
            let name = resolve_module_path(current.as_deref(), &literal);
            if !seen.insert(name.clone()) {
                continue;
            }
            let content = overrides
                .get(&name)
                .or_else(|| overrides.get(&literal))
                .cloned()
                .or_else(|| std::fs::read_to_string(root_dir.join(&name)).ok());
            if let Some(content) = content {
                queue.push((Some(name.clone()), content.clone()));
                files.insert(name, content);
            }
        }
    }
    files
}
