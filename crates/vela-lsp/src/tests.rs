use tower_lsp::lsp_types::{Position, SemanticToken, Url};
use vela_inspect::{Analysis, HighlightKind, SourceLayout};

use crate::analysis::{
    completion_items, definition, diagnostics, document_symbols, highlight_token_type, hover,
    semantic_tokens,
};
use crate::server::server_capabilities;
use crate::workspace;

fn decode_tokens(tokens: &[SemanticToken]) -> Vec<(u32, u32, u32, u32)> {
    let mut line = 0u32;
    let mut start = 0u32;
    let mut out = Vec::new();
    for tok in tokens {
        line += tok.delta_line;
        start = if tok.delta_line == 0 {
            start + tok.delta_start
        } else {
            tok.delta_start
        };
        out.push((line, start, tok.length, tok.token_type));
    }
    out
}

fn position_at(analysis: &Analysis, offset: u32) -> Position {
    let layout = SourceLayout::new(&analysis.source);
    let (line, character) = layout.line_utf16(offset);
    Position { line, character }
}

#[test]
fn advertises_inlay_hints_and_typed_hover() {
    let capabilities = server_capabilities();
    assert!(capabilities.inlay_hint_provider.is_some());
    assert!(capabilities.hover_provider.is_some());
    assert!(capabilities.signature_help_provider.is_some());
    assert!(capabilities.references_provider.is_some());
    assert!(capabilities.rename_provider.is_some());
    assert!(capabilities.document_formatting_provider.is_some());
    assert!(capabilities.code_action_provider.is_some());

    let src = "\
Point :: data { x: i32, y: i32 }
p := Point.{ x: 1, y: 2 }
";
    let analysis = Analysis::analyze(src);
    let position = position_at(&analysis, src.find("p := ").unwrap() as u32 + 1);
    let hover = hover(&analysis, position).expect("hover");
    let text = format!("{hover:?}");
    assert!(text.contains("**Type:**"), "{text}");
    assert!(text.contains("i32") || text.contains("Point"), "{text}");
}

#[test]
fn workspace_scans_only_declared_module_files() {
    let src = "math :: mod \"math.vl\"\nmain :: fn() => 1\n";
    assert_eq!(workspace::module_files(src), vec!["math.vl"]);
    assert!(workspace::module_files("x := \"mod \\\"fake.vl\\\"\"\n").is_empty());
}

#[test]
fn diagnostics_from_file_modules_do_not_leak_into_root_document() {
    let mut files = std::collections::HashMap::new();
    files.insert(
        "bad.vl".to_owned(),
        "bad :: fn() -> i32 => \"oops\"\n".to_owned(),
    );
    let root = "bad :: mod \"bad.vl\"\nmain :: fn() -> i32 => 1\n";
    let analysis = Analysis::analyze_with_files(root, &files);
    assert!(!analysis.diagnostics.is_empty());
    assert!(diagnostics(&analysis).is_empty());
}

#[test]
fn analyzes_valid_and_invalid_documents() {
    let valid = Analysis::analyze("Point :: data { x: f64 }\np := Point.{ x: 1.5 }\n");
    assert!(diagnostics(&valid).is_empty());
    assert!(!semantic_tokens(&valid).is_empty());

    let invalid = Analysis::analyze("x := (1 + 2\n");
    assert!(!diagnostics(&invalid).is_empty());
    assert!(!semantic_tokens(&invalid).is_empty());
}

#[test]
fn highlights_builtin_types_comments_and_operators() {
    let src = "// top comment\nx := 1 + 2\n/* nested\n   /* block */ comment */\nok := true\n";
    let analysis = Analysis::analyze(src);
    assert!(diagnostics(&analysis).is_empty());
    let decoded = decode_tokens(&semantic_tokens(&analysis));
    let types: Vec<u32> = decoded.iter().map(|&(_, _, _, ty)| ty).collect();
    let comment_type = highlight_token_type(HighlightKind::Comment);
    let operator_type = highlight_token_type(HighlightKind::Operator);
    let keyword_type = highlight_token_type(HighlightKind::Keyword);
    let number_type = highlight_token_type(HighlightKind::Number);
    assert!(types.contains(&comment_type));
    assert!(types.contains(&operator_type));
    assert!(types.contains(&keyword_type));
    assert!(types.contains(&number_type));
    let comment_count = types.iter().filter(|&&ty| ty == comment_type).count();
    assert!(
        comment_count >= 3,
        "expected line-split comments, got {decoded:?}"
    );
    let prim = Analysis::analyze("n := f64\n");
    let prim_types: Vec<u32> = semantic_tokens(&prim)
        .iter()
        .map(|t| t.token_type)
        .collect();
    assert!(prim_types.contains(&highlight_token_type(HighlightKind::Type)));
}

#[test]
fn uses_utf16_columns_for_semantic_tokens() {
    let src = "s := \"héllo\"\n// ok\n";
    let analysis = Analysis::analyze(src);
    let decoded = decode_tokens(&semantic_tokens(&analysis));
    let string_type = highlight_token_type(HighlightKind::String);
    let string_tok = decoded
        .iter()
        .find(|&&(_, _, _, ty)| ty == string_type)
        .expect("string token");
    assert_eq!((string_tok.1, string_tok.2), (5, 7));
}

#[test]
fn reports_ast_and_macro_expansion_diagnostics() {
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
    assert!(diagnostics(&analysis).is_empty());

    let malformed = Analysis::analyze("m :: macro ($x: brace) { $x }\nm 123\n");
    assert!(!diagnostics(&malformed).is_empty());
}

#[test]
fn hover_definition_symbols_and_completions_are_mapped() {
    let src = "\
Point :: data { x: i32, y: i32 }
add :: fn(a: i32, b: i32) -> i32 => a + b
p := Point.{ x: 1, y: 2 }
total := add(p.x, 2)
";
    let analysis = Analysis::analyze(src);
    let call = src.rfind("add(").unwrap() as u32;
    let position = position_at(&analysis, call);
    let hover = hover(&analysis, position).expect("hover");
    let text = format!("{hover:?}");
    assert!(text.contains("fn add(a: i32, b: i32) -> i32"));

    let uri = Url::parse("file:///tmp/test.vl").expect("url");
    let location = definition(&analysis, position, &uri).expect("definition");
    assert_eq!(location.uri, uri);
    assert_eq!(location.range.start.line, 1);
    assert_eq!(location.range.start.character, 0);

    let symbols = document_symbols(&analysis);
    let names: Vec<&str> = symbols.iter().map(|symbol| symbol.name.as_str()).collect();
    assert_eq!(names, vec!["Point", "add"]);
    assert_eq!(symbols[0].children.as_ref().map_or(0, Vec::len), 2);

    let prefix = src.find("add").unwrap() as u32 + 2;
    let items = completion_items(&analysis, position_at(&analysis, prefix));
    assert!(items.iter().any(|item| item.label == "add"));
    assert!(!items.iter().any(|item| item.label == "Point"));
}

#[test]
fn macro_semantic_tokens_stay_at_call_site_span() {
    let src = "\
unless :: macro ($cond: expr, $body: brace) {
    if !($cond) $body
}
unless true { }
";
    let analysis = Analysis::analyze(src);
    let layout = SourceLayout::new(src);
    let call = src.find("unless true").unwrap() as u32;
    let (line, character) = layout.line_utf16(call);
    let decoded = decode_tokens(&semantic_tokens(&analysis));
    let macro_type = highlight_token_type(HighlightKind::Macro);
    let token = decoded
        .iter()
        .find(|&&(token_line, token_start, _, ty)| {
            token_line == line && token_start == character && ty == macro_type
        })
        .expect("macro token");
    assert_eq!(token.2, "unless".len() as u32);
}
