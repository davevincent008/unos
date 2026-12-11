//! 函数表达式与箭头函数：ES2026 §15.2 FunctionExpression、§15.3 ArrowFunction、§15.8
//! AsyncFunctionExpression 与 §15.9 AsyncArrowFunction，及其 cover grammar
//! （CoverParenthesizedExpressionAndArrowParameterList、CoverCallExpressionAndAsyncArrowHead）。
//!
//! TypeScript main（`6327ae16673fe527482c24c37814a5b55162395d`）`tsc/internal/parser/parser.go` 的
//! `parseAssignmentExpressionOrHigherWorker`、`parseParenthesizedArrowFunctionExpression`、
//! `tryParseAsyncSimpleArrowFunctionExpression` 与 `parseFunctionExpression` 对这些输入给出相同的
//! 语法结构，两种模式共用用例；TS 专有的注解与修饰符见 typescript.rs 与 assignments.rs。

use super::expressions::{PREFIX, assert_shapes_with_options};
use crate::ast::NodeData;
use crate::{
  Language, ParseError, ParseErrorKind, ParseOptions, SourceType, TokenKind, parse_with_options,
};
use bumpalo::Bump;

const BOTH: [Language; 2] = [Language::JavaScript, Language::TypeScript];

fn options(language: Language) -> ParseOptions {
  ParseOptions {
    language,
    ..ParseOptions::default()
  }
}

fn javascript_module() -> ParseOptions {
  ParseOptions {
    language: Language::JavaScript,
    source_type: SourceType::Module,
    ..ParseOptions::default()
  }
}

fn parse_error(source: &str, options: ParseOptions) -> ParseError {
  let arena = Bump::new();
  let Err(error) = parse_with_options(source, &arena, options) else {
    panic!("accepted {source:?} with {options:?}");
  };
  error
}

fn assert_parses(source: &str, options: ParseOptions) {
  let arena = Bump::new();
  if let Err(error) = parse_with_options(source, &arena, options) {
    panic!("{source:?} with {options:?}: {error}");
  }
}

fn assert_error(source: &str, needle: &str, kind: ParseErrorKind, options: ParseOptions) {
  let error = parse_error(source, options);
  assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
  assert_eq!(
    (error.offset as usize, error.kind),
    (at(source, needle), kind),
    "{source:?} with {options:?}"
  );
}

/// `source` 中最后一次出现 `needle` 的字节偏移。
fn at(source: &str, needle: &str) -> usize {
  source
    .rfind(needle)
    .unwrap_or_else(|| panic!("{needle:?} not found in {source:?}"))
}

fn unexpected(expected: TokenKind, found: TokenKind) -> ParseErrorKind {
  ParseErrorKind::UnexpectedToken { expected, found }
}

#[test]
fn arrow_functions() {
  // ES2026 §15.3：ArrowParameters 是单个 BindingIdentifier 或带括号的参数列表；ConciseBody 是
  // `{ FunctionBody }` 或 ExpressionBody（AssignmentExpression，会吞掉条件、赋值和其后的箭头）。
  for language in BOTH {
    assert_shapes_with_options(
      &[
        ("() => 1", "(=> () 1)"),
        ("a => a", "(=> (a) a)"),
        ("(a) => a", "(=> (a) a)"),
        ("(a, b) => a + b", "(=> (a b) (+ a b))"),
        ("(a, b,) => a", "(=> (a b) a)"),
        ("a => b => a", "(=> (a) (=> (b) a))"),
        ("a => {}", "(=> (a) {0})"),
        ("a => { return a; }", "(=> (a) {1})"),
        ("a => a ? b : c", "(=> (a) (? a b c))"),
        ("a => b = a", "(=> (a) (= b a))"),
        ("x ? a => a : b => b", "(? x (=> (a) a) (=> (b) b))"),
        ("x = a => a", "(= x (=> (a) a))"),
        ("(a => a)", "(group (=> (a) a))"),
        ("(a => a, b)", "(group (, (=> (a) a) b))"),
        ("f(a => a, () => {})", "(call f (=> (a) a) (=> () {0}))"),
        ("(a => {})(1)", "(call (group (=> (a) {0})) 1)"),
        // 名称里的转义按解码后的值作参数名（ES2026 §12.7.1）。
        (r"(a) => a", "(=> (a) a)"),
      ],
      options(language),
    );
  }
}

#[test]
fn async_arrow_functions() {
  // ES2026 §15.9：`async [no LineTerminator here] AsyncArrowBindingIdentifier` 与
  // CoverCallExpressionAndAsyncArrowHead。不是 `=>` 时 `async (…)` 仍是调用，`async` 仍是标识符。
  for language in BOTH {
    assert_shapes_with_options(
      &[
        ("async x => x", "(async=> (x) x)"),
        ("async/* 注释 */x/**/=> x", "(async=> (x) x)"),
        ("async () => 1", "(async=> () 1)"),
        ("async (x, y) => x", "(async=> (x y) x)"),
        ("async (x,) => x", "(async=> (x) x)"),
        ("async x => async y => y", "(async=> (x) (async=> (y) y))"),
        ("async async => async", "(async=> (async) async)"),
        ("async as => as", "(async=> (as) as)"),
        ("async => async", "(=> (async) async)"),
        ("(async) => 1", "(=> (async) 1)"),
        ("async (x)", "(call async x)"),
        ("async ()", "(call async)"),
        ("async (x)(y)", "(call (call async x) y)"),
        ("async (x).y", "(. (call async x) y)"),
        ("async", "async"),
        ("async + 1", "(+ async 1)"),
        ("a ? async x => x : b", "(? a (async=> (x) x) b)"),
      ],
      options(language),
    );
  }
  // `yield` 在非严格的非 generator 代码中可以作绑定名（ES2026 §13.1.1）；TS 始终严格。
  assert_shapes_with_options(
    &[("async yield => 1", "(async=> (yield) 1)")],
    options(Language::JavaScript),
  );
}

#[test]
fn function_expressions() {
  // ES2026 §15.2 FunctionExpression 与 §15.8 AsyncFunctionExpression 是 PrimaryExpression
  // （§13.2），可以作运算符和成员访问的操作数。
  for language in BOTH {
    assert_shapes_with_options(
      &[
        ("function () {}", "(function () {0})"),
        ("function f(a, b) { return a; }", "(function f (a b) {1})"),
        ("async function () {}", "(async function () {0})"),
        ("async function f(a) {}", "(async function f (a) {0})"),
        ("async/* 注释 */function () {}", "(async function () {0})"),
        ("(async function () {})", "(group (async function () {0}))"),
        ("1 + async function () {}", "(+ 1 (async function () {0}))"),
        ("-async function () {}", "(- (async function () {0}))"),
        (
          "++async function () {}.x",
          "(++ (. (async function () {0}) x))",
        ),
        ("function () {}()", "(call (function () {0}))"),
        ("a => function () {}", "(=> (a) (function () {0}))"),
      ],
      options(language),
    );
  }
}

#[test]
fn async_function_after_a_deep_right_spine() {
  for language in BOTH {
    let expression = format!("{}async function () {{}}", "1 ** ".repeat(200));
    let source = format!("{PREFIX}{expression};");
    assert_parses(&source, options(language));
  }
}

#[test]
fn arrow_functions_as_statements() {
  // ES2026 §14.5：ExpressionStatement 的前瞻限制不排除 `(`、`async x`、`async (`。
  for language in BOTH {
    for source in [
      "x => x;",
      "(a) => {};",
      "async x => x;",
      "async (x) => x;",
      "a, b => b;",
      "() => {}\n(1);",
      // `async` 与参数之间换行：`async` 是一条表达式语句，ASI 之后是普通箭头函数。
      "async\nx => x;",
      "function f() { return () => this_is_fine; }",
    ] {
      assert_parses(source, options(language));
    }
    // `{ … }` 体之后不能接 `(`、`+`：换行时按 ASI 结束箭头函数所在的语句（ES2026 §12.10.1）。
    let arena = Bump::new();
    let ast = parse_with_options("x => {}\n(1)\n+1", &arena, options(language)).unwrap();
    let NodeData::Program { statements } = ast.data(ast.root()) else {
      panic!("program expected");
    };
    assert_eq!(ast.children(statements).len(), 2);
  }
}

#[test]
fn arrow_functions_are_not_operands() {
  // ES2026 §13.15：ArrowFunction 是 AssignmentExpression，不能作一元、二元运算或后缀的操作数，
  // 之后也不能再接运算符、调用或成员访问。tsc 的 `parseBinaryExpressionRest` 在 `=>` 前结束。
  use TokenKind::{Arrow, Dot, LParen, Question, Semi};
  for language in BOTH {
    let options = options(language);
    for (source, needle, kind) in [
      ("var x = 1 + (a) => a;", "=>", unexpected(Semi, Arrow)),
      ("var x = 1 + a => a;", "=>", unexpected(Semi, Arrow)),
      ("var x = -x => x;", "=>", unexpected(Semi, Arrow)),
      ("var x = a ?? x => x;", "=>", unexpected(Semi, Arrow)),
      ("var x = (a).b => 1;", "=>", unexpected(Semi, Arrow)),
      ("var x = a++ => 1;", "=>", unexpected(Semi, Arrow)),
      ("var x = async\n(x) => x;", "=>", unexpected(Semi, Arrow)),
      ("x => {}(1);", "(1", unexpected(Semi, LParen)),
      ("x => {}.y;", ".", unexpected(Semi, Dot)),
      ("x => {} ? a : b;", "?", unexpected(Semi, Question)),
      ("var x = -();", ")", ParseErrorKind::ExpectedExpression),
      ("var x = -(a,);", ")", ParseErrorKind::ExpectedExpression),
      ("var x = ();", ";", unexpected(Arrow, Semi)),
      ("var x = (a,);", ";", unexpected(Arrow, Semi)),
    ] {
      assert_error(source, needle, kind, options);
    }
  }
}

#[test]
fn no_line_terminator_before_the_arrow() {
  // ES2026 §15.3、§15.9：`=>` 之前 `[no LineTerminator here]`。tsc checker
  // `checkGrammarArrowFunction` 报 TS1200 Line terminator not permitted before arrow。
  for language in BOTH {
    for source in [
      "var x = (a)\n=> 1;",
      "var x = a\n=> 1;",
      "var x = ()\n=> 1;",
      "var x = async (a)\n=> 1;",
    ] {
      assert_error(
        source,
        "=>",
        ParseErrorKind::LineTerminatorBeforeArrow,
        options(language),
      );
    }
    // `async x` 与 `=>` 之间换行时 `async x` 不是箭头头，`async` 之后缺少分号。
    assert_error(
      "var x = async x\n=> x;",
      "x\n",
      unexpected(TokenKind::Semi, TokenKind::Ident),
      options(language),
    );
  }
}

#[test]
fn cover_must_cover_arrow_parameters() {
  // ES2026 §15.3.1、§15.9.1：CoverParenthesizedExpressionAndArrowParameterList 必须覆盖
  // ArrowFormalParameters，CoverCallExpressionAndAsyncArrowHead 必须覆盖 AsyncArrowHead。
  for language in BOTH {
    for (source, needle) in [
      ("var x = ((a)) => 1;", "(a)"),
      ("var x = (a.b) => 1;", "a.b"),
      ("var x = (1) => 1;", "1)"),
      ("var x = (a, b + c) => 1;", "b + c"),
      ("var x = (a += 1) => 1;", "a += 1"),
      ("var x = async (a.b) => 1;", "a.b"),
      ("var x = async (a, f()) => 1;", "f()"),
    ] {
      assert_error(
        source,
        needle,
        ParseErrorKind::InvalidArrowParameter,
        options(language),
      );
    }
  }
}

#[test]
fn arrow_parameter_names() {
  let javascript = options(Language::JavaScript);
  let typescript = options(Language::TypeScript);
  let module = javascript_module();
  let restricted = |_: &str| ParseErrorKind::RestrictedBindingIdentifier;
  let reserved = |_: &str| ParseErrorKind::ReservedWordAsIdentifier;
  // ES2026 §13.1.1：严格模式代码中 `eval`、`arguments` 不能作绑定名。tsc binder 的
  // `checkStrictModeEvalOrArguments` 对参数报 TS1100。
  assert_parses("var x = (eval, arguments) => 1;", javascript);
  for options in [module, typescript] {
    assert_error("var x = (eval) => 1;", "eval", restricted("eval"), options);
    assert_error(
      "var x = arguments => 1;",
      "arguments",
      restricted("arguments"),
      options,
    );
  }
  // ES2026 §15.9.1：async 箭头的参数是 `[+Await]`。parser.go 的
  // `parseParenthesizedArrowFunctionExpression` 也在 await 上下文中解析带括号的参数。
  for options in [javascript, typescript] {
    assert_error(
      "var x = async (await) => 1;",
      "await",
      reserved("await"),
      options,
    );
    // 普通箭头的参数沿用外层的 `[Await]`：Script 中 `await` 是标识符。
    assert_parses("var x = (await) => 1; var y = await => 1;", options);
  }
}

#[test]
fn arrow_parameters_are_unique() {
  // ES2026 §15.3.1：ArrowFormalParameters 是 UniqueFormalParameters，非严格代码中也不能重名；
  // 普通函数只在严格模式代码中不能重名（§15.2.1）。
  let javascript = options(Language::JavaScript);
  let duplicate = || ParseErrorKind::DuplicateParameter;
  assert_error("var x = (a, b, a) => 1;", "a)", duplicate(), javascript);
  assert_error("var x = async (a, a) => 1;", "a)", duplicate(), javascript);
  assert_parses("var x = function (a, a) {};", javascript);
  assert_error(
    "var x = function (a, a) {};",
    "a)",
    duplicate(),
    javascript_module(),
  );
  // 长参数列表按名称散列排序后查重，不逐对比较（`SHORT_NAME_LIST`）。
  let names: Vec<String> = (0..10_000).map(|i| format!("a{i}")).collect();
  let source = format!("var x = ({}, a7) => 1;", names.join(", "));
  assert_eq!(
    parse_error(&source, javascript).kind,
    ParseErrorKind::DuplicateParameter
  );
  // 有多组重名时报告源码中最早出现的第二个同名参数，与排序后的组序无关。
  let source = format!("var x = ({}, z, a9, z, a3) => 1;", names.join(", "));
  let error = parse_error(&source, javascript);
  assert_eq!(error.kind, ParseErrorKind::DuplicateParameter);
  assert_eq!(Some(error.offset as usize), source.find("a9, z"));
  // TypeScript：重名由 binder 的 `declareSymbol` 报 TS2300，不是语法诊断。
  assert_parses("var x = (a, a) => 1;", options(Language::TypeScript));
}

#[test]
fn function_bodies_are_function_boundaries() {
  // ES2026 §14.8.1、§14.9.1：`break`、`continue` 不跨越函数边界；§14.13.1 外层标签不可见。
  // §15.3.1、§15.2.1：参数名与函数体的词法名冲突。
  use ParseErrorKind::{BreakOutsideIteration, ContinueOutsideIteration, UndefinedBreakTarget};
  for language in BOTH {
    let options = options(language);
    for (source, needle, kind) in [
      ("x => { break; };", "break", BreakOutsideIteration),
      ("while (a) x => { break; };", "break", BreakOutsideIteration),
      (
        "while (a) x => { continue; };",
        "continue",
        ContinueOutsideIteration,
      ),
      ("l: x => { break l; };", "break", UndefinedBreakTarget),
      (
        "while (a) (function () { break; });",
        "break",
        BreakOutsideIteration,
      ),
    ] {
      assert_error(source, needle, kind, options);
    }
    assert_parses("x => { return x; }; l: x => { l: ; };", options);
  }
  let javascript = options(Language::JavaScript);
  let redeclared = || ParseErrorKind::Redeclaration;
  assert_error("(a) => { let a; };", "a;", redeclared(), javascript);
  assert_error(
    "(function (a) { const a = 1; });",
    "a = 1",
    redeclared(),
    javascript,
  );
  assert_parses(
    "(a) => { var a; }; (function f() { let f; }); a => { let b; }; b => { let b2; };",
    javascript,
  );
}

#[test]
fn arrow_bodies_keep_the_in_parameter() {
  // ES2026 §15.3：ExpressionBody 是 `[?In]`，`for` 头部的 `[~In]` 延续到表达式体：
  // `x => x in y` 中的 `in` 留给 for-in，左侧的箭头函数不是赋值目标。`{ … }` 体回到 `[+In]`。
  for language in BOTH {
    let options = options(language);
    assert!(
      parse_error("for (x => x in y;;);", options)
        .kind
        .is_syntax_error()
    );
    assert_parses(
      "for (x => (x in y);;); for (x => { x in y; };;); for (async of => {};;);",
      options,
    );
    // ES2026 §14.7.5：`for (async of` 的前瞻限制只排除不带 `=>` 的写法。
    assert_error(
      "for (async of x);",
      "async",
      ParseErrorKind::ForOfLeftIsAsync,
      options,
    );
  }
}

#[test]
fn function_expression_names() {
  // ES2026 §15.2：FunctionExpression 的名称是 `BindingIdentifier[~Yield, ~Await]`；§15.8：
  // AsyncFunctionExpression 的是 `[~Yield, +Await]`。名称不声明到外层。
  let javascript = options(Language::JavaScript);
  assert_parses(
    "var x = function await() {}; var f = function f() {};",
    javascript,
  );
  assert_error(
    "var x = async function await() {};",
    "await",
    ParseErrorKind::ReservedWordAsIdentifier,
    javascript,
  );
  assert_error(
    "var x = function eval() {};",
    "eval",
    ParseErrorKind::RestrictedBindingIdentifier,
    javascript_module(),
  );
  // async 函数体是 `[+Await]`，普通函数体不是，即使位于 async 函数内（ES2026 §15.8）。
  assert_parses(
    "var x = async function () { var f = function () { var await; }; };",
    javascript,
  );
  assert_error(
    "var x = async () => { var await; };",
    "await",
    ParseErrorKind::ReservedWordAsIdentifier,
    javascript,
  );
}

#[test]
fn nested_arrows_count_nesting_depth() {
  // 每个箭头体都经过一层表达式递归，超过上限报 NestingTooDeep，不会耗尽调用栈。
  let limited = ParseOptions {
    max_nesting_depth: 64,
    ..options(Language::JavaScript)
  };
  for source in [
    format!("{}x;", "x => ".repeat(10_000)),
    format!("{}x;", "async x => ".repeat(10_000)),
    format!("{}x{};", "(".repeat(10_000), ")".repeat(10_000)),
    format!("{}{};", "() => {".repeat(10_000), "}".repeat(10_000)),
    format!(
      "{}{};",
      "(function () {".repeat(10_000),
      "})".repeat(10_000)
    ),
  ] {
    assert_eq!(
      parse_error(&source, limited).kind,
      ParseErrorKind::NestingTooDeep { limit: 64 },
      "{}",
      &source[..20]
    );
  }
  assert_parses(&format!("{}x;", "x => ".repeat(30)), limited);
}

#[test]
fn function_bodies_count_nesting_depth() {
  use crate::DEFAULT_MAX_NESTING_DEPTH;

  // 每个函数边界（声明、表达式、方法、访问器、箭头函数的 `{ … }` 体）计一层嵌套深度，诊断
  // 指向进入边界时的 token；函数体内的语句和表达式在这一层上继续累计。
  let limited = |limit| ParseOptions {
    max_nesting_depth: limit,
    ..options(Language::JavaScript)
  };
  let too_deep = |limit| ParseErrorKind::NestingTooDeep { limit };
  for (source, limit, needle) in [
    // 声明：每层函数一层
    ("function a() { function b() {} }", 2, None),
    ("function a() { function b() {} }", 1, Some("() {} }")),
    ("function a() { function b() { {} } }", 2, Some("{} } }")),
    (
      "async function a() { function* b() {} }",
      1,
      Some("() {} }"),
    ),
    // 方法：表达式、括号、对象字面量各一层，方法再加一层
    ("({ m() {} });", 4, None),
    ("({ m() {} });", 3, Some("() {}")),
    ("({ get m() {} });", 3, Some("() {}")),
    // class：class 体一层，方法再加一层
    ("class A { m() {} }", 2, None),
    ("class A { m() {} }", 1, Some("() {}")),
    // 函数表达式：边界在名称处
    ("(function f() {});", 3, None),
    ("(function f() {});", 2, Some("f() {}")),
    // 箭头函数的 `{ … }` 体
    ("() => {};", 2, None),
    ("() => {};", 1, Some("{};")),
  ] {
    let options = limited(limit);
    match needle {
      None => assert_parses(source, options),
      Some(needle) => {
        let error = parse_error(source, options);
        assert_eq!(
          (error.offset as usize, error.kind),
          (at(source, needle), too_deep(limit)),
          "{source:?} with limit {limit}"
        );
      }
    }
  }

  // 嵌套的函数声明原本不计层，足够深的输入会耗尽线程栈；现在在默认上限处报 NestingTooDeep。
  let depth = 10_000;
  for language in BOTH {
    for (open, close) in [
      ("function f() {", "}"),
      ("async function f() {", "}"),
      ("function* f() {", "}"),
    ] {
      let source = format!("{}{}", open.repeat(depth), close.repeat(depth));
      let error = parse_error(&source, options(language));
      assert_eq!(
        error.kind,
        too_deep(DEFAULT_MAX_NESTING_DEPTH),
        "{language:?} {open:?}"
      );
    }
  }
  // Annex B.3.1：非严格 JavaScript 中带标签的函数声明（TypeScript 报 LabelNotAllowedHere）
  let source = format!("{}{}", "a: function f() {".repeat(depth), "}".repeat(depth));
  assert_eq!(
    parse_error(&source, options(Language::JavaScript)).kind,
    too_deep(DEFAULT_MAX_NESTING_DEPTH)
  );
  let source = format!(
    "export default function () {{{}{}}}",
    "function f() {".repeat(depth),
    "}".repeat(depth)
  );
  assert_eq!(
    parse_error(&source, javascript_module()).kind,
    too_deep(DEFAULT_MAX_NESTING_DEPTH)
  );
}
