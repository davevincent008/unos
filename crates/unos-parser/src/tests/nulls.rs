use crate::ast::{Ast, BinaryOp, NodeData, NodeId, NodeRange, Span};
use crate::parser::{ParseErrorKind, parse};
use bumpalo::Bump;

const RETURN_PREFIX: &str = "function f() { return  ";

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

fn assert_null(ast: &Ast<'_, '_>, id: NodeId, start: usize) {
  assert_eq!(ast.data(id), NodeData::NullLiteral);
  assert_eq!(ast.span(id), Span::new(start, start + 4));
  assert_eq!(ast.source_text(ast.span(id)), "null");
}

#[test]
fn parses_null_in_return() {
  // ES2026 §12.9.1 NullLiteral。
  let source = format!("{RETURN_PREFIX}null; }}");
  let arena = Bump::new();
  let ast = parse(&source, &arena).unwrap();

  assert_null(&ast, return_argument(&ast), RETURN_PREFIX.len());
}

#[test]
fn parses_null_variable_initializer() {
  let prefix = "function f() { var x = ";
  let source = format!("{prefix}null; }}");
  let arena = Bump::new();
  let ast = parse(&source, &arena).unwrap();
  let statements = ast.children(function_body(&ast));

  assert_eq!(statements.len(), 1);

  let (name, Some(initializer)) = super::only_var_declarator(&ast, statements[0]) else {
    panic!("variable initializer expected");
  };

  let NodeData::Identifier { text } = ast.data(name) else {
    panic!("variable name expected");
  };

  assert_eq!(ast.text(text), "x");
  assert_null(&ast, initializer, prefix.len());
}

#[test]
fn parses_null_on_both_sides_of_addition() {
  for expression in ["null + 1", "1 + null"] {
    let source = format!("{RETURN_PREFIX}{expression}; }}");
    let arena = Bump::new();
    let ast = parse(&source, &arena).unwrap();
    let argument = return_argument(&ast);

    let NodeData::BinaryExpression {
      operator: BinaryOp::Add,
      left,
      right,
    } = ast.data(argument)
    else {
      panic!("addition expression expected");
    };

    let (null_id, number_id) = if expression.starts_with("null") {
      (left, right)
    } else {
      (right, left)
    };

    let null_start = RETURN_PREFIX.len() + expression.find("null").unwrap();
    assert_null(&ast, null_id, null_start);

    assert_eq!(ast.data(number_id), NodeData::NumberLiteral { value: 1.0 });

    let number_start = RETURN_PREFIX.len() + expression.find('1').unwrap();
    assert_eq!(
      ast.span(number_id),
      Span::new(number_start, number_start + 1)
    );

    assert_eq!(
      ast.span(argument),
      Span::new(RETURN_PREFIX.len(), RETURN_PREFIX.len() + expression.len(),)
    );
    assert_eq!(ast.source_text(ast.span(argument)), expression);
  }
}

#[test]
fn keeps_null_strings_as_strings() {
  for literal in [r#""null""#, "'null'", r#""n\u0075ll""#] {
    let source = format!("{RETURN_PREFIX}{literal}; }}");
    let arena = Bump::new();
    let ast = parse(&source, &arena).unwrap();
    let argument = return_argument(&ast);

    let NodeData::StringLiteral { text } = ast.data(argument) else {
      panic!("string literal expected");
    };

    assert_eq!(ast.string_value(text), "null");
    assert_eq!(
      ast.span(argument),
      Span::new(RETURN_PREFIX.len(), RETURN_PREFIX.len() + literal.len(),)
    );
    assert_eq!(ast.source_text(ast.span(argument)), literal);
  }
}

#[test]
fn keeps_null_like_names_as_identifiers() {
  for (raw, expected) in [
    ("nullable", "nullable"),
    ("null0", "null0"),
    ("null_", "null_"),
    ("null$", "null$"),
    ("Null", "Null"),
    ("NULL", "NULL"),
    (r"n\u0075llable", "nullable"),
    (r"\u004eull", "Null"),
  ] {
    let source = format!("{RETURN_PREFIX}{raw}; }}");
    let arena = Bump::new();
    let ast = parse(&source, &arena).unwrap();
    let argument = return_argument(&ast);

    let NodeData::Identifier { text } = ast.data(argument) else {
      panic!("identifier expected");
    };

    assert_eq!(ast.text(text), expected);
    assert_eq!(
      ast.span(argument),
      Span::new(RETURN_PREFIX.len(), RETURN_PREFIX.len() + raw.len())
    );
    assert_eq!(ast.source_text(ast.span(argument)), raw);
  }
}

#[test]
fn rejects_missing_operand_after_null() {
  let prefix = "function f() { return null +";
  let source = format!("{prefix}; }}");
  let arena = Bump::new();

  let Err(error) = parse(&source, &arena) else {
    panic!("expected an error for a missing operand");
  };

  assert_eq!(error.offset as usize, prefix.len());
  assert_eq!(error.kind, ParseErrorKind::ExpectedExpression);
}
