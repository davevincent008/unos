//! TypeScript 的非空断言 `expression!`。
//!
//! TypeScript main（核对时为 `37bcb0e907ba5311a7f012e9d105a3fbe6da7922`）：
//! - `tsc/internal/parser/parser.go` 的 `parseMemberExpressionRest`：没有 `?.` 且 `!` 之前没有
//!   换行时生成 NonNullExpression，之后继续接成员访问、调用与模板；`parseNewExpressionOrNewDotTarget`
//!   同样经过这里，`new a!()` 合法。`tryReparseOptionalChain`：可选链在 `!` 之后继续。
//! - JavaScript 文件中由 `checkJSSyntax` 报 TS8013，JavaScript 模式按 ES2026 拒绝（`!` 只是前缀运算符）。
//! - 赋值、更新、for-in/of 与解构目标：checker 的 `checkReferenceExpression` 用
//!   `skipOuterExpressions` 跳过断言，合法性属于普通诊断（TS2364），TypeScript 模式接受。binder 的
//!   `checkStrictModeBinaryExpression`、`checkStrictModeEvalOrArguments` 只检查直接的标识符，
//!   `eval! = 1` 不报 TS1100。
//! - `(a!) => 0`：`isParenthesizedArrowFunctionExpression` 在 `a` 之后见 `!` 判定不是箭头函数，
//!   随后的 `=>` 是语法错误。

use super::expressions::{assert_error_with_options, assert_shapes_with_options};
use crate::ast::{NodeData, Span};
use crate::{Language, ParseErrorKind, ParseOptions, parse_with_options};
use bumpalo::Bump;

fn options(language: Language) -> ParseOptions {
  ParseOptions {
    language,
    ..ParseOptions::default()
  }
}

fn assert_accepts_ts(source: &str) {
  let arena = Bump::new();
  if let Err(error) = parse_with_options(source, &arena, options(Language::TypeScript)) {
    panic!("{source:?}: {error}");
  }
}

#[test]
fn parses_non_null_assertions_in_member_chains() {
  assert_shapes_with_options(
    &[
      ("b!", "(b !)"),
      ("b!!", "((b !) !)"),
      ("(b)!", "((group b) !)"),
      ("b!.c", "(. (b !) c)"),
      ("b![0]", "([] (b !) 0)"),
      ("b.c!(d)", "(call ((. b c) !) d)"),
      ("f()!", "((call f) !)"),
      // 前缀与后缀运算符的操作数。
      ("!b!", "(! (b !))"),
      ("b!++", "((b !) ++)"),
      ("++b!", "(++ (b !))"),
      // 可选链在 `!` 之后继续（`tryReparseOptionalChain`）。
      ("a?.b!", "(chain ((?. a b) !))"),
      ("a?.b!.c", "(chain (. ((?. a b) !) c))"),
      ("a?.b!(c)", "(chain (call ((?. a b) !) c))"),
      ("a!?.b", "(chain (?. (a !) b))"),
    ],
    options(Language::TypeScript),
  );
}

#[test]
fn non_null_assertion_spans_end_at_the_bang() {
  let source = "new a.b!();";
  let arena = Bump::new();
  let ast = parse_with_options(source, &arena, options(Language::TypeScript)).unwrap();
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    panic!("expected Program");
  };
  let NodeData::ExpressionStatement { expression } = ast.data(ast.children(statements)[0]) else {
    panic!("expected an expression statement");
  };
  let NodeData::NewExpression { callee, .. } = ast.data(expression) else {
    panic!("expected NewExpression, got {:?}", ast.data(expression));
  };
  let NodeData::NonNullExpression { expression: member } = ast.data(callee) else {
    panic!("expected NonNullExpression, got {:?}", ast.data(callee));
  };
  assert_eq!(ast.span(callee), Span::new(4, 8));
  assert_eq!(ast.span(member), Span::new(4, 7));
}

#[test]
fn non_null_assertions_are_assignment_targets_in_typescript() {
  for source in [
    "b! = c;",
    "b! += c;",
    "b! ??= c;",
    "b!.c = d;",
    "(b!) = c;",
    "a?.b! = c;",
    "[b!] = c;",
    "({ x: b! } = c);",
    "({ ...b! } = c);",
    "for (b! of c);",
    "for (b! in c);",
    "eval! = 1;",
    "arguments!++;",
  ] {
    assert_accepts_ts(source);
  }
}

#[test]
fn a_bang_after_a_line_break_starts_a_new_statement() {
  let source = "a\n!b";
  let arena = Bump::new();
  let ast = parse_with_options(source, &arena, options(Language::TypeScript)).unwrap();
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    panic!("expected Program");
  };
  let &[first, second] = ast.children(statements) else {
    panic!("expected two statements");
  };
  let NodeData::ExpressionStatement { expression } = ast.data(first) else {
    panic!("expected an expression statement");
  };
  assert!(matches!(ast.data(expression), NodeData::Identifier { .. }));
  let NodeData::ExpressionStatement { expression } = ast.data(second) else {
    panic!("expected an expression statement");
  };
  assert!(matches!(
    ast.data(expression),
    NodeData::UnaryExpression { .. }
  ));
}

#[test]
fn rejects_non_null_assertions_outside_typescript_expressions() {
  // JavaScript：`!` 只是前缀运算符，`b!` 之后缺少操作数。
  let arena = Bump::new();
  let source = "var x = b!;";
  let error = parse_with_options(source, &arena, options(Language::JavaScript)).unwrap_err();
  assert!(error.kind.is_syntax_error(), "{error}");
  assert_eq!(error.offset as usize, source.find('!').unwrap());
  // 箭头函数的参数不能带非空断言。
  for (tail, offset) in [("(a!) => 0;", 1), ("async (a!) => 0;", 7)] {
    assert_error_with_options(
      options(Language::TypeScript),
      tail,
      offset,
      ParseErrorKind::InvalidArrowParameter,
    );
  }
}
