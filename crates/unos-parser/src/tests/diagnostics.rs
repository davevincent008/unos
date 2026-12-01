use crate::parser::{
  Language, ParseErrorKind, ParseOptions, SourceType, TokenKind, UnsupportedSyntax, parse,
  parse_with_options,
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
  // misplaced keyword forms are syntax errors; raw null/true/false and `this` are
  // supported primary expressions. Keywords that start a valid expression in the full
  // grammar (`import`, ...) are tracked as unsupported in pending_support and checked
  // separately below. The unary keywords (ES2026 §13.5) need an operand.
  // `function` starts a function expression; `return function;` fails at the missing `(`,
  // `return class;` at the missing class body, `return super;` at the missing member access
  // or arguments (ES2026 §13.3.7), and `return new;` at the missing callee.
  let expression_starts = ["class", "function", "import", "new", "super"];
  let unary_keywords = ["delete", "typeof", "void"];
  let prefix = "function f() { return ";
  for name in super::early_errors::UNCONDITIONAL_RESERVED_WORDS.split_whitespace() {
    if matches!(name, "null" | "true" | "false" | "this")
      || expression_starts.contains(&name)
      || unary_keywords.contains(&name)
    {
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
    if let Some(expected) = match name {
      "function" => Some(TokenKind::LParen),
      "class" => Some(TokenKind::LBrace),
      _ => None,
    } {
      assert_eq!(
        (error.offset, error.kind),
        (
          prefix.len() + name.len(),
          ParseErrorKind::UnexpectedToken {
            expected,
            found: TokenKind::Semi,
          }
        ),
        "{source}"
      );
      continue;
    }
    if name == "super" {
      assert_eq!(
        (error.offset, error.kind),
        (prefix.len() + name.len(), ParseErrorKind::UnexpectedSuper),
        "{source}"
      );
      continue;
    }
    if name == "new" {
      assert_eq!(
        (error.offset, error.kind),
        (
          prefix.len() + name.len(),
          ParseErrorKind::ExpectedExpression
        ),
        "{source}"
      );
      continue;
    }
    assert_eq!(error.offset, prefix.len(), "{source}");
    assert!(
      matches!(
        error.kind,
        ParseErrorKind::Unsupported(UnsupportedSyntax::ExpressionStart(_))
      ),
      "{source}: {error}"
    );
  }
  for name in unary_keywords {
    let source = format!("{prefix}{name}; }}");
    let arena = Bump::new();
    let error = parse(&source, &arena).unwrap_err();
    assert_eq!(
      (error.offset, error.kind),
      (
        prefix.len() + name.len(),
        ParseErrorKind::ExpectedExpression
      ),
      "{source}"
    );
  }
}

#[test]
fn async_names_that_start_no_async_function_are_syntax_errors() {
  // ES2026 §15.8 and §15.9: `async` must be an unescaped token (§5.1.5) in expression
  // position, on the same line as what follows; an async arrow function is an
  // AssignmentExpression, so it cannot be an operand. TypeScript main:
  // tsc/internal/parser/parser.go (nextTokenIsFunctionKeywordOnSameLine,
  // nextIsUnParenthesizedAsyncArrowFunction).
  use TokenKind::{Function, Ident, RParen, Semi};
  for language in [Language::JavaScript, Language::TypeScript] {
    let options = ParseOptions {
      language,
      ..ParseOptions::default()
    };
    for (prefix, suffix, expected, found) in [
      // 这里的 `async` 是绑定名
      ("var async ", "function () {}", Semi, Function),
      ("var async ", "x => x;", Semi, Ident),
      ("var a = (async) ", "function () {};", Semi, Function),
      ("var a = async++ ", "function () {};", Semi, Function),
      (r"var a = \u0061sync ", "function () {};", Semi, Function),
      (r"var a = \u0061sync ", "x => x;", Semi, Ident),
      ("var a = async + 1 ", "function () {};", Semi, Function),
      ("var a = b ", "function () {};", Semi, Function),
      ("var a = async ", "b;", Semi, Ident),
      ("var a = 1 + async ", "x => x;", Semi, Ident),
      ("var a = -async ", "x => x;", Semi, Ident),
      ("var a = async ", "x\n=> x;", Semi, Ident),
      ("var a = (async\n", "function () {});", RParen, Function),
      ("var a = (async\n", "x => x);", RParen, Ident),
    ] {
      assert_unexpected(prefix, suffix, options, expected, found);
    }
  }
  // ES2026 §13.1.1 and §15.9: names that cannot be the parameter in this context. `async`, a
  // name and `=>` on one line can only be an async arrow function, so the name is checked as an
  // AsyncArrowBindingIdentifier (`[+Await]`).
  let javascript = ParseOptions {
    language: Language::JavaScript,
    ..ParseOptions::default()
  };
  let module = ParseOptions {
    source_type: SourceType::Module,
    ..javascript
  };
  // TypeScript: binder.go (checkContextualIdentifier, checkStrictModeEvalOrArguments).
  // parser.go `nextIsUnParenthesizedAsyncArrowFunction` only takes an identifier, so `async if`
  // is not an arrow function there either; both modes reject the reserved word.
  let typescript = ParseOptions::default();
  let reserved = |name: &str| ParseErrorKind::ReservedWordAsIdentifier {
    name: name.to_owned(),
  };
  let restricted = |name: &str| ParseErrorKind::RestrictedBindingIdentifier {
    name: name.to_owned(),
  };
  for (options, name, kind) in [
    (javascript, "await", reserved("await")),
    (javascript, "if", reserved("if")),
    (typescript, "if", reserved("if")),
    (module, "await", reserved("await")),
    (module, "eval", restricted("eval")),
    (module, "yield", reserved("yield")),
    (typescript, "eval", restricted("eval")),
    (typescript, "yield", reserved("yield")),
  ] {
    let prefix = "var a = async ";
    let source = format!("{prefix}{name} => 1;");
    let arena = Bump::new();
    let error = parse_with_options(&source, &arena, options).unwrap_err();
    assert_eq!(
      (error.offset, error.kind),
      (prefix.len(), kind),
      "{source:?} {options:?}"
    );
  }
}

fn assert_unexpected(
  prefix: &str,
  suffix: &str,
  options: ParseOptions,
  expected: TokenKind,
  found: TokenKind,
) {
  let source = format!("{prefix}{suffix}");
  let arena = Bump::new();
  let error = parse_with_options(&source, &arena, options).unwrap_err();
  assert_eq!(
    (error.offset, error.kind),
    (
      prefix.len(),
      ParseErrorKind::UnexpectedToken { expected, found }
    ),
    "{source:?} {options:?}"
  );
}

#[test]
fn async_remains_an_identifier() {
  // ES2026 §12.7.2: `async` is not a ReservedWord. A line break after it ends the
  // declaration before `function` (§12.10.1).
  for language in [Language::JavaScript, Language::TypeScript] {
    let options = ParseOptions {
      language,
      ..ParseOptions::default()
    };
    for source in [
      "var async = 1;",
      "var a = async;",
      "var a = async + 1;",
      "var a = async\nfunction f() {}",
      "function async(async) { return async }",
    ] {
      let arena = Bump::new();
      let result = parse_with_options(source, &arena, options);
      assert!(result.is_ok(), "{source:?}: {result:?}");
    }
  }
}

#[test]
fn escaped_spelling_cannot_be_a_keyword() {
  for source in [r"\u0076ar x = 1;", r"\u{76}ar x = 1;"] {
    let arena = Bump::new();
    let Err(error) = parse(source, &arena) else {
      panic!("accepted {source}");
    };
    // ES2026 §12.7.2 and §13.1.1: an escaped keyword is not the keyword, and its decoded
    // value is a reserved word, so it cannot be an identifier either. tsc reports TS1260
    // (parser.go parseIdentifier) for the same input.
    assert_eq!(error.offset, 0);
    assert_eq!(
      error.kind,
      ParseErrorKind::ReservedWordAsIdentifier {
        name: "var".to_owned(),
      }
    );
  }
}
