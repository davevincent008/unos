use crate::ast::{NodeData, Span, TextRef};
use crate::parser::{ParseErrorKind, parse};
use bumpalo::Bump;

#[test]
fn source_refs_and_decoded_string_pool() {
  let arena = Bump::new();
  let ast = parse("function f() { var x = 'hello'; return x; }", &arena).unwrap();

  let NodeData::Program { statements } = ast.data(ast.root()) else {
    panic!("program expected");
  };
  let NodeData::FunctionDeclaration { body, .. } = ast.data(ast.children(statements)[0]) else {
    panic!("function expected");
  };
  let (_, Some(initializer)) = super::only_var_declarator(&ast, ast.children(body)[0]) else {
    panic!("variable initializer expected");
  };
  let NodeData::StringLiteral { text } = ast.data(initializer) else {
    panic!("string literal expected");
  };

  assert!(matches!(text, TextRef::Source(_)));
  assert_eq!(ast.text(text), "hello");

  let ast = parse("function f() { var x = 'hi\\nthere'; return x; }", &arena).unwrap();

  let NodeData::Program { statements } = ast.data(ast.root()) else {
    panic!("program expected");
  };
  let NodeData::FunctionDeclaration { body, .. } = ast.data(ast.children(statements)[0]) else {
    panic!("function expected");
  };
  let (_, Some(initializer)) = super::only_var_declarator(&ast, ast.children(body)[0]) else {
    panic!("variable initializer expected");
  };
  let NodeData::StringLiteral { text } = ast.data(initializer) else {
    panic!("string literal expected");
  };

  assert!(matches!(text, TextRef::Pool { .. }));
  assert_eq!(ast.text(text), "hi\nthere");
}

const RETURN_PREFIX: &str = "function f() { return ";

#[test]
fn parses_string_literals() {
  let cases = [
    ("''", ""),
    (r#""ok""#, "ok"),
    ("'你好'", "你好"),
    (r"'\u0041'", "A"),
    (r"'\u00e9\u4E2D'", "é中"),
    (r"'a\nb\rc\td'", "a\nb\rc\td"),
    (r"'\\'", "\\"),
    (r#""\"'""#, "\"'"),
    (r"'\''", "'"),
    (r"'中\u0041文'", "中A文"),
  ];

  for (literal, expected_value) in cases {
    let source = format!("{RETURN_PREFIX}{literal}; }}");
    let arena = Bump::new();
    let ast = parse(&source, &arena).unwrap();

    let NodeData::Program { statements } = ast.data(ast.root()) else {
      panic!("program expected for {literal:?}");
    };
    let NodeData::FunctionDeclaration { body, .. } = ast.data(ast.children(statements)[0]) else {
      panic!("function expected for {literal:?}");
    };
    let NodeData::ReturnStatement {
      argument: Some(argument),
    } = ast.data(ast.children(body)[0])
    else {
      panic!("return expected for {literal:?}");
    };
    let NodeData::StringLiteral { text } = ast.data(argument) else {
      panic!("string literal expected for {literal:?}");
    };

    let start = RETURN_PREFIX.len();
    let span = ast.span(argument);
    assert_eq!(span, Span::new(start, start + literal.len()), "{literal:?}");
    assert_eq!(ast.source_text(span), literal);
    assert_eq!(ast.text(text), expected_value, "{literal:?}");
  }
}

#[test]
fn rejects_malformed_string_literals() {
  // The closing-quote case is inspired by Test262 S7.8.4_A1.2_T1.js.
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/literals/string/S7.8.4_A1.2_T1.js
  // Escape diagnostics point at the backslash, and a malformed escape is
  // reported before any error in the following token.
  let cases = [
    ("'abc", 4, ParseErrorKind::UnterminatedString),
    ("'a\nb'; }", 2, ParseErrorKind::NewlineInStringLiteral),
    (r"'\u00G0'; }", 1, ParseErrorKind::InvalidUnicodeEscape),
    ("'abc\\", 5, ParseErrorKind::UnterminatedEscape),
    (r"'\u12'; }", 1, ParseErrorKind::ShortUnicodeEscape),
    (r"'\u+041'; }", 1, ParseErrorKind::InvalidUnicodeEscape),
    (r"'\u-041'; }", 1, ParseErrorKind::InvalidUnicodeEscape),
    (r"'ab\u00G0'; }", 3, ParseErrorKind::InvalidUnicodeEscape),
    (r"'ab\u12'; }", 3, ParseErrorKind::ShortUnicodeEscape),
    (r"'\u00G0'@; }", 1, ParseErrorKind::InvalidUnicodeEscape),
  ];

  for (tail, relative_offset, expected_kind) in cases {
    let source = format!("{RETURN_PREFIX}{tail}");
    let arena = Bump::new();

    let Err(error) = parse(&source, &arena) else {
      panic!("expected a parse error for {tail:?}");
    };

    assert_eq!(
      error.offset,
      RETURN_PREFIX.len() + relative_offset,
      "{tail:?}"
    );
    assert_eq!(error.kind, expected_kind, "{tail:?}");
  }
}
