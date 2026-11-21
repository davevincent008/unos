use crate::parser::{
  Language, ParseErrorKind, ParseOptions, TokenKind, UnsupportedSyntax, parse, parse_with_options,
};
use bumpalo::Bump;

#[test]
fn rejects_missing_right_operand_before_semicolon_or_eof() {
  for left in ["1", "null", "true"] {
    for suffix in ["; }", ""] {
      let prefix = format!("function f() {{ return {left} +");
      let source = format!("{prefix}{suffix}");
      let arena = Bump::new();

      let Err(error) = parse(&source, &arena) else {
        panic!("expected a missing-operand error for {source:?}");
      };

      assert_eq!(error.offset, prefix.len(), "{source:?}");
      assert_eq!(error.kind, ParseErrorKind::ExpectedExpression, "{source:?}");
    }
  }
}

#[test]
fn reports_expected_and_found_tokens() {
  let cases = [
    ("function f ", "{}", TokenKind::LParen, TokenKind::LBrace),
    ("var x ", "== 1;", TokenKind::Semi, TokenKind::EqualEqual),
  ];

  for (prefix, suffix, expected, found) in cases {
    let source = format!("{prefix}{suffix}");
    let arena = Bump::new();

    let Err(error) = parse(&source, &arena) else {
      panic!("expected a token mismatch for {source:?}");
    };

    assert_eq!(error.offset, prefix.len(), "{source:?}");
    assert_eq!(
      error.kind,
      ParseErrorKind::UnexpectedToken { expected, found },
      "{source:?}"
    );
  }
}

#[test]
fn rejects_malformed_var_lists_at_the_offending_token() {
  // ES2026 §14.3.2. TypeScript main rejects an empty list and trailing comma
  // in parserVariableDeclaration8.ts and 10.ts (conformance parser fixtures).
  for language in [Language::JavaScript, Language::TypeScript] {
    let options = ParseOptions {
      language,
      ..ParseOptions::default()
    };
    for (prefix, suffix, kind) in [
      (
        "var ",
        ";",
        ParseErrorKind::UnexpectedToken {
          expected: TokenKind::Ident,
          found: TokenKind::Semi,
        },
      ),
      (
        "var 变量,",
        ";",
        ParseErrorKind::UnexpectedToken {
          expected: TokenKind::Ident,
          found: TokenKind::Semi,
        },
      ),
      (
        "var a,",
        ", b;",
        ParseErrorKind::UnexpectedToken {
          expected: TokenKind::Ident,
          found: TokenKind::Comma,
        },
      ),
      ("var a = ", ", b;", ParseErrorKind::ExpectedExpression),
      ("var a, b = ", ";", ParseErrorKind::ExpectedExpression),
      (
        "var a ",
        "b;",
        ParseErrorKind::UnexpectedToken {
          expected: TokenKind::Semi,
          found: TokenKind::Ident,
        },
      ),
    ] {
      let source = format!("{prefix}{suffix}");
      let arena = Bump::new();
      let error = parse_with_options(&source, &arena, options).unwrap_err();
      assert_eq!(
        (error.offset, error.kind),
        (prefix.len(), kind),
        "{source:?}"
      );
    }
  }
}

#[test]
fn rejects_reserved_keyword_expression_fragments() {
  // A keyword is not necessarily an identifier reference. These incomplete or
  // misplaced keyword forms are syntax errors; raw null/true/false are supported
  // literals. Keywords that start a valid expression in the full grammar (`this`,
  // `new`, `typeof`, ...) are tracked as unsupported in pending_support and
  // checked separately below.
  let expression_starts = [
    "class", "delete", "function", "import", "new", "super", "this", "typeof", "void",
  ];
  let prefix = "function f() { return ";
  for name in super::early_errors::UNCONDITIONAL_RESERVED_WORDS.split_whitespace() {
    if matches!(name, "null" | "true" | "false") || expression_starts.contains(&name) {
      continue;
    }
    let source = format!("{prefix}{name}; }}");
    let arena = Bump::new();
    let Err(error) = parse(&source, &arena) else {
      panic!("accepted {source}");
    };
    assert_eq!(error.offset, prefix.len(), "{source}");
    assert_eq!(
      error.kind,
      ParseErrorKind::ReservedWordAsIdentifier {
        name: name.to_owned()
      },
      "{source}"
    );
  }
  for name in expression_starts {
    let source = format!("{prefix}{name}; }}");
    let arena = Bump::new();
    let error = parse(&source, &arena).unwrap_err();
    assert_eq!(error.offset, prefix.len(), "{source}");
    assert!(
      matches!(
        error.kind,
        ParseErrorKind::Unsupported(UnsupportedSyntax::ExpressionStart(_))
      ),
      "{source}: {error}"
    );
  }
}

#[test]
fn escaped_spelling_cannot_be_a_keyword() {
  for source in [r"\u0076ar x = 1;", r"\u{76}ar x = 1;"] {
    let arena = Bump::new();
    let Err(error) = parse(source, &arena) else {
      panic!("accepted {source}");
    };
    assert_eq!(error.offset, 0);
    assert_eq!(
      error.kind,
      ParseErrorKind::Unsupported(UnsupportedSyntax::TopLevelStatement)
    );
  }
}
