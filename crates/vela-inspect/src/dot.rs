//! Graphviz DOT export for the generic inspection trees.

use std::fmt::Write;

use serde_json::Value;

use crate::layout::SourceLayout;
use crate::pipeline::Analysis;

pub fn ast(analysis: &Analysis) -> String {
    let layout = SourceLayout::new(&analysis.source);
    graph("vela_ast", &crate::json::ast_tree(analysis, &layout))
}

pub fn shrub(analysis: &Analysis) -> String {
    let layout = SourceLayout::new(&analysis.source);
    graph(
        "vela_shrubbery",
        &crate::json::shrub_tree(analysis, &layout),
    )
}

pub fn graph(name: &str, root: &Value) -> String {
    let mut writer = DotWriter {
        out: String::new(),
        name,
        next: 0,
    };
    writer.header();
    let _root = writer.visit(root, 0);
    writer.footer();
    writer.out
}

struct DotWriter<'a> {
    out: String,
    name: &'a str,
    next: usize,
}

impl DotWriter<'_> {
    fn header(&mut self) {
        writeln!(self.out, "digraph {} {{", self.name).expect("write to String");
        writeln!(self.out, "  rankdir=TB;").expect("write to String");
        writeln!(
            self.out,
            "  node [shape=box, style=\"rounded,filled\", fillcolor=\"#1f2937\", fontcolor=\"#e5e7eb\", color=\"#4b5563\", fontname=\"monospace\", fontsize=10];"
        )
        .expect("write to String");
        writeln!(self.out, "  edge [color=\"#6b7280\"];").expect("write to String");
    }

    fn footer(&mut self) {
        self.out.push_str("}\n");
    }

    fn visit(&mut self, node: &Value, depth: usize) -> usize {
        let id = self.next;
        self.next += 1;
        let kind = node.get("kind").and_then(Value::as_str).unwrap_or("node");
        let label = node.get("label").and_then(Value::as_str).unwrap_or("");
        let text = if label.is_empty() {
            kind.to_owned()
        } else {
            format!("{kind}: {label}")
        };
        writeln!(self.out, "  n{id} [label=\"{}\"];", escape_dot(&text)).expect("write to String");
        if depth < 128
            && let Some(children) = node.get("children").and_then(Value::as_array)
        {
            for child in children {
                let child_id = self.visit(child, depth + 1);
                writeln!(self.out, "  n{id} -> n{child_id};").expect("write to String");
            }
        }
        id
    }
}

fn escape_dot(text: &str) -> String {
    let truncated: String = text.chars().take(120).collect();
    truncated
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "")
}
