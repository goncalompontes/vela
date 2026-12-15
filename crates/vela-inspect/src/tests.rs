use serde_json::Value;

use super::{Analysis, HighlightKind, SAMPLES, semantic};

const BASICS: &str = "\
Point :: data { x: f64, y: f64 }
add :: fn(a: i32, b: i32) -> i32 {
    return a + b
}
p := Point.{ x: 1.0, y: 2.0 }
";

#[test]
fn analysis_exposes_every_frontend_stage() {
    let analysis = Analysis::analyze(BASICS);
    assert!(!analysis.has_errors(), "diags: {:?}", analysis.diagnostics);
    assert!(!analysis.tokens.is_empty());
    assert_eq!(analysis.shrub.top_groups.len(), 3);
    assert_eq!(analysis.enforest.unit.items.len(), 3);
    assert!(analysis.tokens_text().contains("Ident"));
    assert!(analysis.shrub_text().contains("delimited Brace"));
    assert!(analysis.ast_text().contains("Fn add"));
}

#[test]
fn json_output_contains_tokens_shrub_ast_and_dot() {
    let analysis = Analysis::analyze(BASICS);
    let json = analysis.to_json();
    assert_eq!(json["stats"]["items"], 3);
    assert_eq!(json["ast"]["kind"], "SourceUnit");
    assert_eq!(json["shrub"]["kind"], "Shrubbery");
    assert!(
        json["tokens"]
            .as_array()
            .is_some_and(|tokens| !tokens.is_empty())
    );
    assert!(json["diagnostics"].as_array().is_some_and(Vec::is_empty));
    assert!(
        json["astDot"]
            .as_str()
            .is_some_and(|dot| dot.starts_with("digraph"))
    );
    assert!(
        json["shrubDot"]
            .as_str()
            .is_some_and(|dot| dot.starts_with("digraph"))
    );
}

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
fn mir_is_exposed_in_text_json_and_dot() {
    let analysis = Analysis::analyze(BASICS);
    assert!(!analysis.has_errors(), "diags: {:?}", analysis.diagnostics);
    assert!(analysis.mir_text().contains("mir add"));
    let json = analysis.to_json();
    assert!(
        json["mir"]
            .as_array()
            .is_some_and(|bodies| !bodies.is_empty())
    );
    assert!(analysis.mir_dot().contains("digraph mir"));
}

#[test]
fn errors_are_reported_with_positions() {
    let analysis = Analysis::analyze("broken :: fn(a: i32) -> i32 {\n    return a + (1 *\n}\n");
    assert!(analysis.has_errors());
    let json = analysis.to_json();
    let diagnostics = json["diagnostics"].as_array().expect("diagnostics array");
    assert!(!diagnostics.is_empty());
    assert_eq!(diagnostics[0]["severity"], "error");
    assert!(diagnostics[0]["line"].as_u64().is_some());
    assert!(diagnostics[0]["startUtf16"].as_u64().is_some());
}

#[test]
fn utf16_offsets_account_for_multibyte_source() {
    let analysis = Analysis::analyze("s := \"héllo\"\n");
    let json = analysis.to_json();
    let tokens = json["tokens"].as_array().expect("tokens");
    let string_token = tokens
        .iter()
        .find(|token| token["kind"] == "String")
        .expect("string token");
    let start = string_token["start"].as_u64().expect("start");
    let start_utf16 = string_token["startUtf16"].as_u64().expect("startUtf16");
    assert!(start > 0);
    assert_eq!(start_utf16 as usize, 5);
}

#[test]
fn leaf_pattern_nodes_are_rendered_inline() {
    let analysis =
        Analysis::analyze("f :: fn(x: Option<i32>) -> i32 {\n    Some(v) := x\n    return v\n}\n");
    let ast = analysis.ast_text();
    assert!(ast.contains("Pattern Some(v)") || ast.contains("Some(v)"));
    let json: Value = analysis.to_json();
    let text = serde_json::to_string(&json).expect("serialize");
    assert!(text.contains("Option<i32>"));
}

#[test]
fn samples_match_their_expected_diagnostic_state() {
    for sample in SAMPLES {
        let analysis = Analysis::analyze(sample.source);
        assert_eq!(
            analysis.has_errors(),
            sample.expects_errors,
            "sample {:?} diagnostics: {:?}",
            sample.name,
            analysis.diagnostics
        );
    }
}

#[test]
fn layout_reports_lines_columns_and_text() {
    let layout = super::SourceLayout::new("abc\ndef\n");
    assert_eq!(layout.line_col(0), (1, 1));
    assert_eq!(layout.line_col(4), (2, 1));
    assert_eq!(layout.line_col(6), (2, 3));
    assert_eq!(layout.line_text(1), "abc");
    assert_eq!(layout.line_text(2), "def");
}

#[test]
fn highlights_cover_keywords_types_functions_properties_and_comments() {
    let src = "\
// top comment
Point :: data { x: f64, y: f64 }
add :: fn(a: f64, b: f64) -> f64 => a + b
p := Point.{ x: 1.0, y: 2.0 }
msg := \"hi\"
total := add(p.x, 2.0)
";
    let analysis = Analysis::analyze(src);
    assert!(!analysis.has_errors(), "diags: {:?}", analysis.diagnostics);
    let highlights = analysis.highlights();
    let at = |offset: usize| {
        highlights
            .iter()
            .find(|highlight| highlight.start == offset as u32)
            .map(|highlight| highlight.kind)
    };
    assert_eq!(
        at(src.find("// top").unwrap()),
        Some(HighlightKind::Comment)
    );
    assert_eq!(at(src.find("Point").unwrap()), Some(HighlightKind::Type));
    assert_eq!(at(src.find("data").unwrap()), Some(HighlightKind::Keyword));
    assert_eq!(
        at(src.find("x: f64").unwrap()),
        Some(HighlightKind::Property)
    );
    assert_eq!(at(src.find("f64").unwrap()), Some(HighlightKind::Type));
    assert_eq!(at(src.find("add").unwrap()), Some(HighlightKind::Function));
    assert_eq!(
        at(src.find("a: f64").unwrap()),
        Some(HighlightKind::Variable)
    );
    assert_eq!(
        at(src.find("-> f64").unwrap() + 3),
        Some(HighlightKind::Type)
    );
    assert_eq!(at(src.find("1.0").unwrap()), Some(HighlightKind::Number));
    assert_eq!(at(src.find("\"hi\"").unwrap()), Some(HighlightKind::String));
    assert_eq!(at(src.find(":=").unwrap()), Some(HighlightKind::Operator));
    assert_eq!(
        at(src.find("p.x").unwrap() + 2),
        Some(HighlightKind::Property)
    );
    assert_eq!(
        at(src.find("add(p.x").unwrap()),
        Some(HighlightKind::Function)
    );
}

#[test]
fn highlights_keep_macro_expansion_spans_at_the_call_site() {
    let src = "\
unless :: macro ($cond: expr, $body: brace) {
    if !($cond) $body
}
x := 0
unless x == 0 {
    println(\"non-zero\")
}
";
    let analysis = Analysis::analyze(src);
    assert!(!analysis.has_errors(), "diags: {:?}", analysis.diagnostics);
    let highlights = analysis.highlights();
    let call_start = src.find("unless x").unwrap() as u32;
    let decl_start = src.find("unless").unwrap() as u32;
    let call_highlight = highlights
        .iter()
        .find(|highlight| highlight.start == call_start)
        .expect("call highlight");
    assert_eq!(call_highlight.kind, HighlightKind::Macro);
    assert_eq!(call_highlight.end, call_start + "unless".len() as u32);
    let decl_highlight = highlights
        .iter()
        .find(|highlight| highlight.start == decl_start)
        .expect("decl highlight");
    assert_eq!(decl_highlight.kind, HighlightKind::Macro);
    let if_offset = src.find("    if ").unwrap() + 4;
    assert_eq!(
        highlights
            .iter()
            .find(|highlight| highlight.start == if_offset as u32)
            .map(|highlight| highlight.kind),
        Some(HighlightKind::Keyword)
    );
    assert!(
        !highlights
            .iter()
            .any(|highlight| highlight.start == call_start && highlight.end > call_start + 6)
    );
}

#[test]
fn hover_and_definition_resolve_variables_functions_fields_and_macros() {
    let src = "\
Point :: data { x: f64, y: f64 }
add :: fn(a: f64, b: f64) -> f64 => a + b
p := Point.{ x: 1.0, y: 2.0 }
total := add(p.x, 2.0)
";
    let analysis = Analysis::analyze(src);
    let p_ref = src.rfind("p.x").unwrap() as u32;
    let hover = semantic::hover(&analysis, p_ref).expect("p hover");
    assert!(hover.markdown.contains("variable binding"));
    let def = semantic::definition(&analysis, p_ref).expect("p def");
    assert_eq!(&src[def.start as usize..def.end as usize], "p");

    let field_ref = p_ref + 2;
    let field_hover = semantic::hover(&analysis, field_ref).expect("field hover");
    assert!(field_hover.markdown.contains("x: f64"));
    let field_def = semantic::definition(&analysis, field_ref).expect("field def");
    assert_eq!(&src[field_def.start as usize..field_def.end as usize], "x");

    let call = src.rfind("add(").unwrap() as u32;
    let fn_hover = semantic::hover(&analysis, call).expect("fn hover");
    assert!(fn_hover.markdown.contains("fn add(a: f64, b: f64) -> f64"));
    let fn_def = semantic::definition(&analysis, call).expect("fn def");
    assert_eq!(&src[fn_def.start as usize..fn_def.end as usize], "add");

    let macro_src = "\
unless :: macro ($cond: expr, $body: brace) {
    if !($cond) $body
}
unless true { }
";
    let macro_analysis = Analysis::analyze(macro_src);
    let macro_call = macro_src.find("unless true").unwrap() as u32;
    let macro_hover = semantic::hover(&macro_analysis, macro_call).expect("macro hover");
    assert!(macro_hover.markdown.contains("macro unless"));
    let macro_def = semantic::definition(&macro_analysis, macro_call).expect("macro def");
    assert_eq!(
        &macro_src[macro_def.start as usize..macro_def.end as usize],
        "unless"
    );
}

#[test]
fn document_symbols_and_completions_describe_declarations() {
    let src = "\
Point :: data { x: f64, y: f64 }
add :: fn(a: i32, b: i32) -> i32 => a + b
Clone :: trait { clone: fn(ref Self) -> Self }
";
    let analysis = Analysis::analyze(src);
    let symbols = semantic::symbols(&analysis);
    let names: Vec<&str> = symbols.iter().map(|symbol| symbol.name.as_str()).collect();
    assert_eq!(names, vec!["Point", "add", "Clone"]);
    let point = symbols
        .iter()
        .find(|symbol| symbol.name == "Point")
        .unwrap();
    assert_eq!(point.children.len(), 2);
    assert_eq!(point.children[0].name, "x");

    let all = semantic::completions(&analysis, src.len() as u32);
    assert!(all.iter().any(|item| item.label == "add"));
    assert!(all.iter().any(|item| item.label == "fn"));
    let prefix_offset = src.find("add").unwrap() as u32 + 2;
    let filtered = semantic::completions(&analysis, prefix_offset);
    assert!(filtered.iter().any(|item| item.label == "add"));
    assert!(!filtered.iter().any(|item| item.label == "Point"));
}

#[test]
fn layout_converts_utf16_positions_both_ways() {
    let src = "a\n\"héllo\"\n";
    let layout = super::SourceLayout::new(src);
    let offset = src.find("héllo").unwrap() as u32;
    let (line, column) = layout.line_utf16(offset);
    assert_eq!(line, 1);
    assert_eq!(column, 1);
    let back = layout.offset_utf16(line, column);
    assert_eq!(back, offset);
    let end = layout.offset_utf16(1, 1 + "héllo".encode_utf16().count() as u32);
    assert_eq!(
        end,
        src.find("héllo").unwrap() as u32 + "héllo".len() as u32
    );
}
