use crate::ast::{Ast, BinaryOp, NodeData, NodeId, NodeRange, Span};
use crate::parser::{ParseErrorKind, parse};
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
