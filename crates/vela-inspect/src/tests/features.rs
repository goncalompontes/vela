use std::collections::HashMap;

use crate::{Analysis, semantic};

#[test]
fn typed_hover_and_inlay_hints_use_checked_facts() {
    let src = "\
Point :: data { x: i32, y: i32 }
add :: fn(a: i32, b: i32) -> i32 => a + b
p := Point.{ x: 1, y: 2 }
total := add(p.x, 2)
";
    let analysis = Analysis::analyze(src);
    assert!(!analysis.has_errors(), "diags: {:?}", analysis.diagnostics);
    let field = src.rfind("p.x").unwrap() as u32 + 2;
    let hover = semantic::hover(&analysis, field).expect("typed hover");
    assert!(hover.markdown.contains("**Type:**"), "{}", hover.markdown);
    assert!(hover.markdown.contains("i32"), "{}", hover.markdown);

    let hints = semantic::inlay_hints(&analysis);
    let labels = hints
        .iter()
        .map(|hint| hint.label.as_str())
        .collect::<Vec<_>>();
    assert!(
        labels.iter().any(|label| label.contains("Point")),
        "{labels:?}"
    );
    assert!(
        labels.iter().any(|label| label.contains("i32")),
        "{labels:?}"
    );
}

#[test]
fn signature_member_references_and_rename_work() {
    let src = "\
Point :: data { x: i32, y: i32 }
impl Point {
    sum :: fn(self: ref Self) -> i32 => self.x + self.y
}
add :: fn(a: i32, b: i32) -> i32 => a + b
p := Point.{ x: 1, y: 2 }
total := add(p.x, 2)
";
    let analysis = Analysis::analyze(src);
    assert!(!analysis.has_errors(), "diags: {:?}", analysis.diagnostics);

    let arg = src.find(", 2").unwrap() as u32 + 2;
    let signature = semantic::signature_at_offset(&analysis, arg).expect("signature");
    assert!(signature.label.contains("fn(i32, i32) -> i32"));
    assert_eq!(signature.active_parameter, 1);

    let member_offset = src.find("p.x").unwrap() as u32 + 2;
    let members = semantic::completions(&analysis, member_offset);
    let labels = members
        .iter()
        .map(|candidate| candidate.label.as_str())
        .collect::<Vec<_>>();
    assert!(labels.contains(&"x"), "{labels:?}");
    assert!(labels.contains(&"y"), "{labels:?}");
    assert!(labels.contains(&"sum"), "{labels:?}");

    let add_offset = src.find("add(p.x").unwrap() as u32 + 1;
    let refs = semantic::references(&analysis, add_offset);
    assert!(
        refs.iter()
            .any(|reference| reference.span.start <= src.find("add ::").unwrap() as u32),
        "{refs:?}"
    );
    let (rename_span, placeholder) =
        semantic::prepare_rename(&analysis, add_offset).expect("prepare rename");
    assert_eq!(placeholder, "add");
    assert_eq!(
        &src[rename_span.start as usize..rename_span.end as usize],
        "add"
    );
}

#[test]
fn supports_cross_file_definitions_and_formatting() {
    let mut files = HashMap::new();
    files.insert(
        "math.vl".to_owned(),
        "pub add :: fn(a: i32, b: i32) -> i32 => a + b\n".to_owned(),
    );
    let src = "\
math :: mod \"math.vl\"
use math::add
main :: fn() -> i32 => add(1, 2)
";
    let analysis = Analysis::analyze_with_files(src, &files);
    assert!(!analysis.has_errors(), "diags: {:?}", analysis.diagnostics);
    let offset = src.find("add(1").unwrap() as u32 + 1;
    let location = semantic::definition_location(&analysis, offset).expect("definition");
    assert_eq!(location.path.as_deref(), Some("math.vl"));
    let refs = semantic::references(&analysis, offset);
    assert!(
        refs.iter()
            .any(|reference| reference.path.as_deref() == Some("math.vl"))
    );

    let messy = "fn  :: fn() {\n\treturn  \n}\n\n\n";
    let formatted = semantic::format_source(messy).expect("changes");
    assert_eq!(formatted, "fn  :: fn() {\n    return\n}\n");
}

#[test]
fn non_exhaustive_match_quick_fix_inserts_arm() {
    let src = "\
Color :: data [ Red | Green ]
pick :: fn(c: Color) -> i32 {
    match c {
        Color::Red => return 1,
    }
}
";
    let analysis = Analysis::analyze(src);
    let diagnostic = analysis
        .diagnostics
        .iter()
        .find(|diag| diag.message.contains("non-exhaustive match"))
        .expect("non-exhaustive diagnostic");
    let fix = semantic::non_exhaustive_match_fix(&analysis, diagnostic.primary).expect("fix");
    assert!(fix.text.contains("_ =>"), "{}", fix.text);
}

#[test]
fn reports_nested_module_parse_errors_with_relative_paths() {
    let mut files = HashMap::new();
    files.insert(
        "pkg/outer.vl".to_owned(),
        "pub inner :: mod \"inner.vl\"\n".to_owned(),
    );
    files.insert("pkg/inner.vl".to_owned(), "bad :: fn( {\n".to_owned());
    let src = "pkg :: mod \"pkg/outer.vl\"\nmain :: fn() -> i32 => 0\n";
    let analysis = Analysis::analyze_with_files(src, &files);
    assert!(analysis.has_errors());
    assert!(
        analysis
            .unit_paths
            .iter()
            .flatten()
            .any(|path| path == "pkg/inner.vl")
    );
    assert!(!analysis.diagnostics.is_empty());
    assert_eq!(
        crate::resolve_module_path(Some("pkg/outer.vl"), "inner.vl"),
        "pkg/inner.vl"
    );
    assert_eq!(
        crate::resolve_module_path(Some("benchmarks/vela/x.vl"), "../../std/std.vl"),
        "std/std.vl"
    );
    assert_eq!(
        crate::resolve_module_path(Some("std/std.vl"), "math.vl"),
        "std/math.vl"
    );
}
