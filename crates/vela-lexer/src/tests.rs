use super::*;

#[test]
fn lex_unified_binding_and_record() {
    let src = "Point :: data { x: f64 }\np := Point.{ x: 1.5 }";
    let interner = Interner::new();
    let tokens: Vec<_> = Lexer::new(FileId(0), src, &interner)
        .collect::<Result<Vec<_>, _>>()
        .unwrap();

    assert_eq!(tokens[1].kind, TokenKind::ColonColon);
    assert!(tokens.iter().any(|t| t.kind == TokenKind::DotLBrace));
    assert!(tokens.iter().any(|t| t.kind == TokenKind::ColonEq));
    let expected_float = interner.intern("1.5");
    assert!(
        tokens
            .iter()
            .any(|t| t.kind == TokenKind::Float(expected_float))
    );
    assert_eq!(tokens.last().unwrap().kind, TokenKind::Eof);
}

#[test]
fn lex_recovers_from_invalid_token() {
    let src = "\"oops";
    let interner = Interner::new();
    let items: Vec<_> = Lexer::new(FileId(0), src, &interner).collect();

    assert!(items[0].is_err());
    assert_eq!(items.last().unwrap().as_ref().unwrap().kind, TokenKind::Eof);
}
