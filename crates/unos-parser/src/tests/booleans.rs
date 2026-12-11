use crate::ast::{BinaryOp, NodeData, Span};
use crate::parser::parse;
use bumpalo::Bump;

#[test]
fn parses_boolean_initializer_and_operands() {
  // ES2026 §12.9.2 BooleanLiteral。
  let source = "function f() { var x = false; return true+false; }";
  let arena = Bump::new();
  let ast = parse(source, &arena).unwrap();

  let NodeData::Program { statements } = ast.data(ast.root()) else {
    panic!("expected program");
  };
  let [function] = ast.children(statements) else {
    panic!("expected one function");
  };
  let NodeData::FunctionDeclaration { body, .. } = ast.data(*function) else {
    panic!("expected function declaration");
  };
  let [declaration, return_statement] = ast.children(body) else {
    panic!("expected a declaration and a return statement");
  };
  let (_, Some(initializer)) = super::only_var_declarator(&ast, *declaration) else {
    panic!("expected variable initializer");
  };
  let NodeData::ReturnStatement {
    argument: Some(argument),
  } = ast.data(*return_statement)
  else {
    panic!("expected return statement");
  };
  let NodeData::BinaryExpression {
    operator: BinaryOp::Add,
    left,
    right,
  } = ast.data(argument)
  else {
    panic!("addition expression expected");
  };

  for (id, value, start, end) in [
    (initializer, false, 23, 28),
    (left, true, 37, 41),
    (right, false, 42, 47),
  ] {
    assert_eq!(ast.data(id), NodeData::BooleanLiteral { value });
    assert_eq!(ast.span(id), Span::new(start, end));
  }
}
