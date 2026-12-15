//! Workspace document/file loading for cross-file analysis.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tokio::sync::RwLock;
use tower_lsp::lsp_types::Url;
use vela_base::{FileId, Interner};
use vela_inspect::Analysis;
use vela_lexer::{Lexer, TokenKind};

pub(crate) async fn analyze_document(
    uri: &Url,
    docs: &Arc<RwLock<HashMap<Url, String>>>,
) -> Option<Analysis> {
    let (text, snapshot) = {
        let guard = docs.read().await;
        (guard.get(uri).cloned()?, guard.clone())
    };
    let files = collect_files(uri, &text, &snapshot);
    Some(Analysis::analyze_with_files(&text, &files))
}

fn collect_files(
    uri: &Url,
    root_text: &str,
    docs: &HashMap<Url, String>,
) -> HashMap<String, String> {
    let Ok(root) = uri.to_file_path() else {
        return HashMap::new();
    };
    let Some(dir) = root.parent() else {
        return HashMap::new();
    };
    let mut open = HashMap::new();
    for (doc_uri, text) in docs {
        if let Ok(path) = doc_uri.to_file_path()
            && let Ok(relative) = path.strip_prefix(dir)
        {
            open.insert(relative_key(relative), text.clone());
        }
    }
    let mut files = HashMap::new();
    let mut queue = vec![(None, root_text.to_owned())];
    let mut seen = HashSet::new();
    while let Some((current, source)) = queue.pop() {
        for literal in module_files(&source) {
            let name = vela_inspect::resolve_module_path(current.as_deref(), &literal);
            if !seen.insert(name.clone()) {
                continue;
            }
            let content = open.get(&name).cloned().or_else(|| {
                let path: PathBuf = dir.join(&name);
                std::fs::read_to_string(path).ok()
            });
            if let Some(content) = content {
                queue.push((Some(name.clone()), content.clone()));
                files.insert(name, content);
            }
        }
    }
    files
}

pub(crate) fn module_files(source: &str) -> Vec<String> {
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

fn relative_key(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}
