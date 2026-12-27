//! TypeScript 表达式开头的 `<`：尖括号类型断言 `<T>x` 与泛型箭头函数 `<T>(x) => x`。
//!
//! TypeScript main（核对时为 `fa381208`）`tsc/internal/parser/parser.go`：
//! - `parseSimpleUnaryExpression` 在 `<` 处调用 `parseTypeAssertion`：`<`、`parseType`、`>`，之后
//!   的操作数仍按 `parseSimpleUnaryExpression` 解析；`parseUnaryExpressionOrHigher` 在其后遇到 `**`
//!   时由 `reportInvalidExponentiationLeftOperand` 报 TS17007。`parsePrimaryExpression` 不接受 `<`，
//!   `++<T>x`、`new <T>x` 是语法错误。
//! - `parseAssignmentExpressionOrHigherWorker` 先调用 `tryParseParenthesizedArrowFunctionExpression`：
//!   `<`（或 `async <`）之后是标识符或 `const` 时 `nextIsParenthesizedArrowFunctionExpression` 返回
//!   Unknown，按 `parseParenthesizedArrowFunctionExpression(allowAmbiguity=false)` 试探：类型参数、
//!   参数列表与 `)` 之后可选的返回类型须接 `=>`（或 `{`），否则回退；失败的位置记入
//!   `notParenthesizedArrow`。
//! - `parseAssignmentExpressionOrHigher` 只在 `isLeftHandSideExpression` 时接赋值运算符，类型断言
//!   不是，加括号后由 checker 校验。
//! - JavaScript 文件中 `<` 不能开始表达式（ES2026 §13.2 PrimaryExpression）。

use super::expressions::{PREFIX, assert_error_with_options, assert_shapes_with_options};
use super::types::describe;
use crate::ast::{Ast, NodeData, NodeId};
use crate::{Language, ParseErrorKind, ParseOptions, parse_with_options, semantic, syntax};
use bumpalo::Bump;

fn ts() -> ParseOptions {
  ParseOptions::default().with_language(Language::TypeScript)
}

fn js() -> ParseOptions {
  ParseOptions::default().with_language(Language::JavaScript)
}

/// 全部类型参数列表，按节点编号，用 [`describe`] 写出。
fn type_parameter_lists(ast: &Ast<'_, '_>) -> String {
  ast
    .node_data()
    .iter()
    .enumerate()
    .filter(|(_, data)| matches!(data, NodeData::TypeParameterList { .. }))
    .map(|(index, _)| describe(ast, NodeId::new(u32::try_from(index).unwrap())))
    .collect::<Vec<_>>()
    .join(" ")
}

#[track_caller]
fn assert_ts_error(tail: &str, needle: &str, kind: ParseErrorKind) {
  assert_error_with_options(ts(), tail, tail.find(needle).unwrap(), kind);
}

#[test]
fn angle_bracket_assertions() {
  assert_shapes_with_options(
    &[
      ("<T>a", "(cast (ref T) a)"),
      ("<T>a.b(c)", "(cast (ref T) (call (. a b) c))"),
      ("<T>a + b", "(+ (cast (ref T) a) b)"),
      ("a + <T>b", "(+ a (cast (ref T) b))"),
      ("<T><U>a", "(cast (ref T) (cast (ref U) a))"),
      ("<T>-a", "(cast (ref T) (- a))"),
      ("-<T>a", "(- (cast (ref T) a))"),
      ("<T>a++", "(cast (ref T) (a ++))"),
      ("<T>typeof a", "(cast (ref T) (typeof a))"),
      ("<any>(a)", "(cast any (group a))"),
      ("<T>(a, b)", "(cast (ref T) (group (, a b)))"),
      ("<A<B>>a", "(cast (ref A (ref B)) a)"),
      ("<() => void>f", "(cast (fn (): void) f)"),
      ("<T>a as U", "(as (cast (ref T) a) (ref U))"),
      ("a ? <T>b : <U>c", "(? a (cast (ref T) b) (cast (ref U) c))"),
      ("x = <T>y", "(= x (cast (ref T) y))"),
      (
        "f(<T>a, ...<U>b)",
        "(call f (cast (ref T) a) (... (cast (ref U) b)))",
      ),
      // `<` 之后不是标识符或 `const`：不试探泛型箭头。
      ("<string[]>a", "(cast (array string) a)"),
      ("<{ a: T }>b", "(cast ({} (prop a: (ref T))) b)"),
      // 泛型箭头试探失败（`)` 之后没有 `=>`）后按类型断言解析。
      ("<T>(a) + 1", "(+ (cast (ref T) (group a)) 1)"),
    ],
    ts(),
  );
  // JavaScript 中 `<` 不能开始表达式。
  assert_error_with_options(js(), "<T>a;", 0, ParseErrorKind::ExpectedExpression);
}

#[test]
fn angle_bracket_assertion_errors() {
  // `reportInvalidExponentiationLeftOperand` 的 TS17007；加括号后合法。
  assert_ts_error(
    "<T>a ** 2;",
    "**",
    ParseErrorKind::UnaryBeforeExponentiation,
  );
  assert_shapes_with_options(&[("(<T>a) ** 2", "(** (group (cast (ref T) a)) 2)")], ts());
  // `parsePrimaryExpression` 不接受 `<`。
  assert_ts_error("++<T>a;", "<", ParseErrorKind::ExpectedExpression);
  assert_ts_error("new <T>a;", "<", ParseErrorKind::ExpectedExpression);
  // 类型断言不是 LeftHandSideExpression。
  assert_ts_error("<T>a = 1;", "<", ParseErrorKind::InvalidAssignmentTarget);
  assert_shapes_with_options(&[("(<T>a) = 1", "(= (group (cast (ref T) a)) 1)")], ts());
  // 类型之后缺少 `>`。
  let arena = Bump::new();
  let error = parse_with_options("x = <T a;", &arena, ts()).unwrap_err();
  assert!(error.kind.is_syntax_error(), "{error}");
}

#[test]
fn generic_arrow_functions() {
  for (tail, shape, lists) in [
    ("<T>(a) => a", "(=> (a) a)", "(<> (tp T))"),
    ("<T,>() => {}", "(=> () {0})", "(<> (tp T))"),
    ("<T, U>(a, b) => b", "(=> (a b) b)", "(<> (tp T) (tp U))"),
    (
      "<const T extends U>(a) => a",
      "(=> (a) a)",
      "(<> (tp const T extends (ref U)))",
    ),
    ("async <T>(a) => a", "(async=> (a) a)", "(<> (tp T))"),
    (
      "<T>(a) => <U>(b) => b",
      "(=> (a) (=> (b) b))",
      "(<> (tp T)) (<> (tp U))",
    ),
    (
      "<T>(a = <U>(b) => b) => a",
      "(=> ((default a (=> (b) b))) a)",
      "(<> (tp T)) (<> (tp U))",
    ),
    ("a ? <T>(b) => b : c", "(? a (=> (b) b) c)", "(<> (tp T))"),
  ] {
    let source = format!("{PREFIX}{tail};");
    let arena = Bump::new();
    let ast = parse_with_options(&source, &arena, ts()).unwrap_or_else(|e| panic!("{tail:?}: {e}"));
    assert_eq!(type_parameter_lists(&ast), lists, "{tail:?}");
    assert_shapes_with_options(&[(tail, shape)], ts());
  }
  // 带类型注解、可选参数、剩余参数与返回类型的形式。
  for tail in [
    "<T>(a: T, b?: T, ...c: T[]): T => a",
    "<T>({ a }: T, [b] = []): void => {}",
    "async <T>(a: T): Promise<T> => a",
    "<T>(this: T) => 1",
  ] {
    let source = format!("{PREFIX}{tail};");
    let arena = Bump::new();
    let ast = parse_with_options(&source, &arena, ts()).unwrap_or_else(|e| panic!("{tail:?}: {e}"));
    let arrow = ast
      .node_data()
      .iter()
      .position(|data| matches!(data, NodeData::ArrowFunctionExpression { .. }))
      .map(|index| NodeId::new(u32::try_from(index).unwrap()))
      .unwrap();
    let signature = ast.function_signature(arrow).unwrap();
    assert!(signature.type_parameters.is_some(), "{tail:?}");
  }
  // 一遍检查与独立的语义检查一致：类型参数不进入值作用域，参数在箭头函数作用域中。
  for source in [
    "var f = <T>(a: T) => a;",
    "var g = async <T>(a = <U>(b: U) => b) => { await a; };",
    "var h = <T>(<U>a).b;",
    "let x; (<T>x) = 1;",
  ] {
    let arena = Bump::new();
    let parsed = syntax::parse(source, &arena, ts()).unwrap_or_else(|e| panic!("{source:?}: {e}"));
    semantic::check(&parsed).unwrap_or_else(|e| panic!("{source:?}: {e}"));
  }
  // `async` 之后的 `<T>(x)` 不是箭头参数时，`async` 是带类型实参的被调用者。
  assert_shapes_with_options(&[("async<T>(x)", "(call (<> async (ref T)) x)")], ts());
}

#[test]
fn generic_arrow_errors() {
  // `=>` 之前不能换行（tsc 的 TS1200）。
  assert_ts_error(
    "<T>(a)\n=> a;",
    "=>",
    ParseErrorKind::LineTerminatorBeforeArrow,
  );
  // `checkGrammarParameterList` 的 TS1016。
  assert_ts_error(
    "<T>(a?, b) => a;",
    "b)",
    ParseErrorKind::RequiredElementAfterOptional,
  );
  // async 箭头的参数不能含 AwaitExpression（TS2524）。
  let source = "async function f() { <T>(a = await b) => a; }";
  let arena = Bump::new();
  let error = parse_with_options(source, &arena, ts()).unwrap_err();
  assert_eq!(
    (error.offset as usize, error.kind),
    (
      source.find("await b").unwrap(),
      ParseErrorKind::AwaitInParameters
    )
  );
  // 类型参数列表不能为空（TS1098），`<>` 不是泛型箭头的开头，按类型断言解析时缺少类型。
  let error = parse_with_options("x = <>(a) => a;", &arena, ts()).unwrap_err();
  assert_eq!(error.kind, ParseErrorKind::ExpectedType);
  let error = parse_with_options("x = <T>(a) => a;", &arena, js()).unwrap_err();
  assert_eq!(
    (error.offset, error.kind),
    (4, ParseErrorKind::ExpectedExpression)
  );
}

#[test]
fn generic_arrow_return_types_in_conditionals() {
  // parser.go `parseParenthesizedArrowFunctionExpression`：`?` 分支中（`allowReturnTypeInArrowFunction =
  // false`）带返回类型的箭头函数之后须紧跟 `:`，否则回退为类型断言，`:` 结束 `?` 分支。
  let shape = |source: &str, options| {
    let arena = Bump::new();
    let ast = parse_with_options(source, &arena, options)
      .unwrap_or_else(|error| panic!("{source:?}: {error}"));
    let NodeData::Program { statements } = ast.data(ast.root()) else {
      panic!("{source:?}");
    };
    let NodeData::ExpressionStatement { expression } = ast.data(ast.children(statements)[0]) else {
      panic!("{source:?}");
    };
    let NodeData::ConditionalExpression {
      consequent,
      alternate,
      ..
    } = ast.data(expression)
    else {
      panic!("{source:?}");
    };
    let text = |id| {
      let span = ast.span(id);
      let kind = match ast.data(id) {
        NodeData::ArrowFunctionExpression { .. } => "arrow",
        NodeData::TypeAssertion { .. } => "cast",
        NodeData::CallExpression { .. } => "call",
        _ => "other",
      };
      format!("{kind} {}", &source[span.start as usize..span.end as usize])
    };
    format!("{} | {}", text(consequent), text(alternate))
  };
  for (source, expected) in [
    ("a ? <T>(b): T => b : c;", "arrow <T>(b): T => b | other c"),
    (
      "a ? <T>(b): T => { return b; } : c;",
      "arrow <T>(b): T => { return b; } | other c",
    ),
    (
      "a ? async <T>(b): T => await b : c;",
      "arrow async <T>(b): T => await b | other c",
    ),
    ("a ? <T>(b) => b : c;", "arrow <T>(b) => b | other c"),
    // 之后没有第二个 `:`
    ("a ? <T>(b) : c => d;", "cast <T>(b) | arrow c => d"),
    (
      "a ? <T>(b) : c => { d; };",
      "cast <T>(b) | arrow c => { d; }",
    ),
    (
      "a ? async <T>(b) : c => d;",
      "call async <T>(b) | arrow c => d",
    ),
    // 与普通箭头函数互相嵌套
    (
      "a ? <T>(b): T => c ? (d): U => e : f : g;",
      "arrow <T>(b): T => c ? (d): U => e : f | other g",
    ),
    (
      "a ? (b): T => c ? <U>(d): U => e : f : g;",
      "arrow (b): T => c ? <U>(d): U => e : f | other g",
    ),
    (
      "a ? <T>(b) : T => c ? <U>(d): U => e : g;",
      "cast <T>(b) | arrow T => c ? <U>(d): U => e : g",
    ),
  ] {
    assert_eq!(shape(source, ts()), expected, "{source:?}");
  }
  // TSX 中 `nextIsParenthesizedArrowFunctionExpression` 返回 True，总是箭头函数，函数体也不受限制。
  let tsx = ParseOptions::default().with_language(Language::Tsx);
  assert_eq!(
    shape("a ? <T,>(b): T => b : c;", tsx),
    "arrow <T,>(b): T => b | other c"
  );
  assert_eq!(
    shape("a ? <T,>(b): T => (c): U => d : e;", tsx),
    "arrow <T,>(b): T => (c): U => d | other e"
  );
  let arena = Bump::new();
  let error = parse_with_options("a ? <T,>(b): T => b;", &arena, tsx).unwrap_err();
  assert_eq!(error.offset, 19);
  assert!(error.kind.is_syntax_error());
  // 箭头函数确定之后才检查参数：类型断言的操作数可以含 `await`。
  let source = "async function f() { a ? <T>(b = await c) : d => e; }";
  parse_with_options(source, &arena, ts()).unwrap();
  let source = "async function f() { a ? <T>(b = await c): d => e : g; }";
  let error = parse_with_options(source, &arena, ts()).unwrap_err();
  assert_eq!(
    (error.offset as usize, error.kind),
    (
      source.find("await").unwrap(),
      ParseErrorKind::AwaitInParameters
    )
  );
  assert_ts_error(
    "a ? <T>(b?, c): T => b : d;",
    "c)",
    ParseErrorKind::RequiredElementAfterOptional,
  );
  // 函数体超出深度上限时照常报告。
  let deep = format!("{}b{}", "[".repeat(300), "]".repeat(300));
  let error =
    parse_with_options(&format!("a ? <T>(b): T => {deep} : c;"), &arena, ts()).unwrap_err();
  assert!(
    matches!(error.kind, ParseErrorKind::NestingTooDeep { .. }),
    "{error}"
  );
}

#[test]
fn generic_arrow_speculation_stays_polynomial() {
  // 参数默认值中逐层嵌套、最终都不是箭头函数的 `<T>(a = …)`：每层试探失败后记下位置，外层回退
  // 重解析时不再试探内层，避免指数级回溯（tsc 的 `notParenthesizedArrow`）。
  let arena = Bump::new();
  for depth in [10, 40, 80] {
    let assertions = format!("x = {}b{};\n", "<T>(a = ".repeat(depth), ")".repeat(depth));
    parse_with_options(&assertions.repeat(20), &arena, ts()).unwrap();
    let arrows = format!(
      "x = {}b{};\n",
      "<T>(a = ".repeat(depth),
      ") => a".repeat(depth)
    );
    parse_with_options(&arrows.repeat(20), &arena, ts()).unwrap();
    // `?` 分支中函数体之后的 `:`：全部成立，或缺少 `:` 而全部回退为类型断言
    let conditional = format!(
      "x = {}b{};\n",
      "a ? <T>(b): T => ".repeat(depth),
      " : c".repeat(depth)
    );
    parse_with_options(&conditional.repeat(20), &arena, ts()).unwrap();
    let assertions = format!("x = {}b;\n", "a ? <T>(b) : c => ".repeat(depth));
    parse_with_options(&assertions.repeat(20), &arena, ts()).unwrap();
  }
}
