//! Workspace document/file loading for cross-file analysis.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tokio::sync::RwLock;
use tower_lsp::lsp_types::Url;
use vela_inspect::Analysis;

pub(crate) async fn analyze_document(
    uri: &Url,
    docs: &Arc<RwLock<HashMap<Url, String>>>,
) -> Option<Analysis> {
    let text = docs.read().await.get(uri).cloned()?;
    let snapshot = docs.read().await.clone();
    let files = collect_files(uri, &snapshot);
    Some(Analysis::analyze_with_files(&text, &files))
}

fn collect_files(uri: &Url, docs: &HashMap<Url, String>) -> HashMap<String, String> {
    let mut files = HashMap::new();
    let Ok(root) = uri.to_file_path() else {
        return files;
    };
    let Some(dir) = root.parent() else {
        return files;
    };
    collect_dir(dir, dir, &mut files, 0);
    for (doc_uri, text) in docs {
        let Ok(path) = doc_uri.to_file_path() else {
            continue;
        };
        if let Ok(relative) = path.strip_prefix(dir) {
            files.insert(relative_key(relative), text.clone());
        }
    }
    files
}

fn collect_dir(root: &Path, dir: &Path, files: &mut HashMap<String, String>, depth: usize) {
    if depth > 8 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path: PathBuf = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') || name == "target" || name == "node_modules" {
            continue;
        }
        if path.is_dir() {
            collect_dir(root, &path, files, depth + 1);
        } else if path.extension().is_some_and(|extension| extension == "vl")
            && let Ok(relative) = path.strip_prefix(root)
            && let Ok(source) = std::fs::read_to_string(&path)
        {
            files.entry(relative_key(relative)).or_insert(source);
        }
    }
}

fn relative_key(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}
