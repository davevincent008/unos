use crate::ast::{Ast, BinaryOp, NodeData, NodeId, NodeRange, Span};
use crate::parser::{ParseError, ParseErrorKind, parse};
use bumpalo::Bump;

const RETURN_PREFIX: &str = "function f() { return ";

fn function_body(ast: &Ast<'_, '_>) -> NodeRange {
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    panic!("program expected");
  };

  let functions = ast.children(statements);
  assert_eq!(functions.len(), 1);

  let NodeData::FunctionDeclaration { body, .. } = ast.data(functions[0]) else {
    panic!("function expected");
  };

  body
}

fn return_argument(ast: &Ast<'_, '_>) -> NodeId {
  let statements = ast.children(function_body(ast));
  assert_eq!(statements.len(), 1);

  let NodeData::ReturnStatement {
    argument: Some(argument),
  } = ast.data(statements[0])
  else {
    panic!("return statement expected");
  };

  argument
}

fn assert_number(ast: &Ast<'_, '_>, id: NodeId, expected: f64) {
  let NodeData::NumberLiteral { value } = ast.data(id) else {
    panic!("number literal expected");
  };

  assert_eq!(value.to_bits(), expected.to_bits());
}

#[test]
fn parses_decimal_integer_literals() {
  let cases: [(String, f64); 6] = [
    ("0".into(), 0.0),
    ("42".into(), 42.0),
    ("4294967297".into(), 4_294_967_297.0),
    ("9007199254740991".into(), 9_007_199_254_740_991.0),
    ("9007199254740993".into(), 9_007_199_254_740_992.0),
    ("9".repeat(400), f64::INFINITY),
  ];

  for (literal, expected) in cases {
    let source = format!("{RETURN_PREFIX}{literal}; }}");
    let arena = Bump::new();
    let ast = parse(&source, &arena).unwrap();
    let argument = return_argument(&ast);

    assert_number(&ast, argument, expected);

    let start = RETURN_PREFIX.len();
    let span = ast.span(argument);

    assert_eq!(span, Span::new(start, start + literal.len()), "{literal:?}");
    assert_eq!(ast.source_text(span), literal.as_str());
  }
}

#[test]
fn parses_variable_initializer_and_mixed_addition() {
  let source = "function f() { var n = 123; return n + 4; }";
  let arena = Bump::new();
  let ast = parse(source, &arena).unwrap();
  let statements = ast.children(function_body(&ast));

  assert_eq!(statements.len(), 2);

  let (name, Some(initializer)) = super::only_var_declarator(&ast, statements[0]) else {
    panic!("variable initializer expected");
  };

  let NodeData::Identifier { text } = ast.data(name) else {
    panic!("variable name expected");
  };
  assert_eq!(ast.text(text), "n");

  assert_number(&ast, initializer, 123.0);
  let start = source.find("123").unwrap();
  assert_eq!(ast.span(initializer), Span::new(start, start + 3));
  assert_eq!(ast.source_text(ast.span(initializer)), "123");

  let NodeData::ReturnStatement {
    argument: Some(argument),
  } = ast.data(statements[1])
  else {
    panic!("return statement expected");
  };

  let NodeData::BinaryExpression {
    operator: BinaryOp::Add,
    left,
    right,
  } = ast.data(argument)
  else {
    panic!("addition expression expected");
  };

  let NodeData::Identifier { text } = ast.data(left) else {
    panic!("identifier expected");
  };
  assert_eq!(ast.text(text), "n");

  assert_number(&ast, right, 4.0);
  assert_eq!(ast.source_text(ast.span(right)), "4");
  assert_eq!(ast.source_text(ast.span(argument)), "n + 4");
}

#[test]
fn addition_is_left_associative() {
  let source = "function f() { return 1 + 2 + 3; }";
  let arena = Bump::new();
  let ast = parse(source, &arena).unwrap();
  let argument = return_argument(&ast);

  let NodeData::BinaryExpression {
    operator: BinaryOp::Add,
    left,
    right,
  } = ast.data(argument)
  else {
    panic!("outer binary expression expected");
  };

  assert_number(&ast, right, 3.0);
  assert_eq!(ast.source_text(ast.span(left)), "1 + 2");

  let NodeData::BinaryExpression {
    operator: BinaryOp::Add,
    left: first,
    right: second,
  } = ast.data(left)
  else {
    panic!("left addition expression expected");
  };

  assert_number(&ast, first, 1.0);
  assert_number(&ast, second, 2.0);
  assert_eq!(ast.source_text(ast.span(argument)), "1 + 2 + 3");
}

#[test]
fn reports_numeric_errors_at_the_relevant_byte() {
  let cases = [
    (
      "123abc",
      3,
      ParseErrorKind::IdentifierStartAfterNumericLiteral,
    ),
    (
      "123Z",
      3,
      ParseErrorKind::IdentifierStartAfterNumericLiteral,
    ),
    ("1 +", 3, ParseErrorKind::ExpectedExpression),
  ];

  for (tail, relative_offset, expected_kind) in cases {
    let source = format!("{RETURN_PREFIX}{tail}; }}");
    let arena = Bump::new();

    let Err(error) = parse(&source, &arena) else {
      panic!("expected an error for {tail:?}");
    };

    assert_eq!(
      error.offset,
      RETURN_PREFIX.len() + relative_offset,
      "{tail:?}"
    );
    assert_eq!(error.kind, expected_kind, "{tail:?}");
  }
}

/// 在 JavaScript 和 TypeScript 两种模式下解析 `source`。
fn parse_both<'a>(source: &'a str, arena: &'a Bump) -> [Result<Ast<'a, 'a>, ParseError>; 2] {
  [super::parse_js(source, arena), parse(source, arena)]
}

#[test]
fn parses_other_numeric_literal_forms() {
  // ES2026 §12.9.3 NumericLiteral 与 §12.9.3.3 MV：两种模式一致（tsc `scanner.go` 的 `scanNumber`）。
  let cases: [(&str, f64); 22] = [
    ("1.5", 1.5),
    ("1.", 1.0),
    (".5", 0.5),
    ("0.5", 0.5),
    ("0.", 0.0),
    ("1.e3", 1000.0),
    ("1e3", 1000.0),
    ("1E+3", 1000.0),
    ("15e-1", 1.5),
    ("0e0", 0.0),
    (".5e1", 5.0),
    ("0.1", 0.1),
    ("1e400", f64::INFINITY),
    ("1e-400", 0.0),
    ("0x1F", 31.0),
    ("0XfF", 255.0),
    ("0o17", 15.0),
    ("0B101", 5.0),
    ("1_000", 1000.0),
    ("1_0.2_5e0_1", 102.5),
    ("0xF_F", 255.0),
    ("0b1_0", 2.0),
  ];

  for (literal, expected) in cases {
    let source = format!("{RETURN_PREFIX}{literal}; }}");
    let arena = Bump::new();
    for ast in parse_both(&source, &arena) {
      let ast = ast.unwrap_or_else(|error| panic!("{literal:?}: {error}"));
      let argument = return_argument(&ast);
      assert_number(&ast, argument, expected);
      let start = RETURN_PREFIX.len();
      assert_eq!(
        ast.span(argument),
        Span::new(start, start + literal.len()),
        "{literal:?}"
      );
    }
  }
}

#[test]
fn dot_after_decimal_literal_starts_member_access() {
  // ES2026 §12.9.3：`1..x` 是小数 `1.` 后接 `.x`。
  let source = "var a = 1..x;";
  let arena = Bump::new();
  for ast in parse_both(source, &arena) {
    let ast = ast.unwrap();
    let NodeData::Program { statements } = ast.data(ast.root()) else {
      panic!("program expected");
    };
    let (_, Some(init)) = super::only_var_declarator(&ast, ast.children(statements)[0]) else {
      panic!("initializer expected");
    };
    let NodeData::StaticMemberExpression { object, .. } = ast.data(init) else {
      panic!("member expression expected");
    };
    assert_number(&ast, object, 1.0);
    assert_eq!(ast.source_text(ast.span(object)), "1.");
  }
}

#[test]
fn question_before_decimal_digit_starts_conditional() {
  // ES2026 §12.8 OptionalChainingPunctuator :: `?.` [lookahead ∉ DecimalDigit]
  let source = "var b = a?.5:1;";
  let arena = Bump::new();
  for ast in parse_both(source, &arena) {
    let ast = ast.unwrap();
    let NodeData::Program { statements } = ast.data(ast.root()) else {
      panic!("program expected");
    };
    let (_, Some(init)) = super::only_var_declarator(&ast, ast.children(statements)[0]) else {
      panic!("initializer expected");
    };
    let NodeData::ConditionalExpression { consequent, .. } = ast.data(init) else {
      panic!("conditional expression expected");
    };
    assert_number(&ast, consequent, 0.5);
  }
}

#[test]
fn reports_other_numeric_literal_errors() {
  // ES2026 §12.9.3：分隔符位置、缺少数字、紧跟 IdentifierStart 或 DecimalDigit。
  // tsc 的 TS6188/TS6189、TS1124/TS1125/TS1177/TS1178、TS1351 同样拒绝。
  let cases = [
    ("1_", 1, ParseErrorKind::InvalidNumericSeparator),
    ("1__0", 2, ParseErrorKind::InvalidNumericSeparator),
    ("0_1", 1, ParseErrorKind::InvalidNumericSeparator),
    ("1._5", 2, ParseErrorKind::InvalidNumericSeparator),
    ("0x_1", 2, ParseErrorKind::InvalidNumericSeparator),
    ("0x", 2, ParseErrorKind::ExpectedDigit),
    ("0b2", 2, ParseErrorKind::ExpectedDigit),
    ("1e+", 3, ParseErrorKind::ExpectedDigit),
    (
      "1.5n",
      3,
      ParseErrorKind::IdentifierStartAfterNumericLiteral,
    ),
    (
      "1e3n",
      3,
      ParseErrorKind::IdentifierStartAfterNumericLiteral,
    ),
    (
      "0o78",
      3,
      ParseErrorKind::IdentifierStartAfterNumericLiteral,
    ),
    (
      "3in x",
      1,
      ParseErrorKind::IdentifierStartAfterNumericLiteral,
    ),
  ];

  for (tail, relative_offset, expected_kind) in cases {
    let source = format!("{RETURN_PREFIX}{tail}; }}");
    let arena = Bump::new();
    for result in parse_both(&source, &arena) {
      let Err(error) = result else {
        panic!("expected an error for {tail:?}");
      };
      assert!(error.kind.is_syntax_error(), "{tail:?}");
      assert_eq!(
        (error.offset, &error.kind),
        (RETURN_PREFIX.len() + relative_offset, &expected_kind),
        "{tail:?}"
      );
    }
  }
}
