use tower_lsp::lsp_types::SemanticToken;

use crate::analysis::{
    TOKEN_COMMENT, TOKEN_KEYWORD, TOKEN_NUMBER, TOKEN_OPERATOR, TOKEN_STRING, TOKEN_TYPE,
    analyze_document,
};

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

#[test]
fn analyzes_valid_and_invalid_documents() {
    let valid = "Point :: data { x: f64 }\np := Point.{ x: 1.5 }\n";
    let (diags, tokens) = analyze_document(valid);
    assert!(diags.is_empty());
    assert!(!tokens.is_empty());

    let invalid = "x := (1 + 2\n";
    let (diags, _) = analyze_document(invalid);
    assert!(!diags.is_empty());
}

#[test]
fn highlights_builtin_types_comments_and_operators() {
    let src = "// top comment\nx := 1 + 2.5\n/* nested\n   /* block */ comment */\nok := true\n";
    let (diags, tokens) = analyze_document(src);
    assert!(diags.is_empty(), "unexpected diags: {diags:?}");
    let decoded = decode_tokens(&tokens);
    let types: Vec<u32> = decoded.iter().map(|&(_, _, _, ty)| ty).collect();
    assert!(types.contains(&TOKEN_COMMENT));
    assert!(types.contains(&TOKEN_OPERATOR));
    assert!(types.contains(&TOKEN_KEYWORD));
    assert!(types.contains(&TOKEN_NUMBER));
    let comment_count = types.iter().filter(|&&ty| ty == TOKEN_COMMENT).count();
    assert!(
        comment_count >= 3,
        "expected line-split comments, got {decoded:?}"
    );
    let prim = analyze_document("n := f64\n");
    let prim_types: Vec<u32> = prim.1.iter().map(|t| t.token_type).collect();
    assert!(prim_types.contains(&TOKEN_TYPE));
}

#[test]
fn uses_utf16_columns_for_semantic_tokens() {
    let src = "s := \"héllo\"\n// ok\n";
    let (_, tokens) = analyze_document(src);
    let decoded = decode_tokens(&tokens);
    let string_tok = decoded
        .iter()
        .find(|&&(_, _, _, ty)| ty == TOKEN_STRING)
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
    let (diags, _) = analyze_document(src);
    assert!(diags.is_empty(), "unexpected diags: {diags:?}");

    let malformed = "m :: macro ($x: brace) { $x }\nm 123\n";
    let (diags, _) = analyze_document(malformed);
    assert!(!diags.is_empty());
}
