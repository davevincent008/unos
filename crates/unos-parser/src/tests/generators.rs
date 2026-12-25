//! generator 与 YieldExpression：ES2026 §15.5 GeneratorDeclaration、GeneratorExpression、
//! GeneratorMethod 与 YieldExpression，§15.6 async generator。TypeScript main（核对时为
//! `a2287367`，`parser.go` 的 `parseFunctionDeclaration`、`parseFunctionExpression`、
//! `parseYieldExpression`，`grammarchecks.go` 的 `checkGrammarYieldExpression`）按同样的结构
//! 解析，共享语法两种模式共用同一组用例。

use super::assert_javascript_early_errors;
use super::expressions::{assert_shapes_with_options, shape};
use crate::ast::{FunctionFlags, NodeData, Span};
use crate::{Language, ParseErrorKind, ParseOptions, SourceType, parse_with_options};
use bumpalo::Bump;

const BOTH: [Language; 2] = [Language::JavaScript, Language::TypeScript];

fn script(language: Language) -> ParseOptions {
  ParseOptions {
    language,
    ..ParseOptions::default()
  }
}

fn module(language: Language) -> ParseOptions {
  ParseOptions {
    source_type: SourceType::Module,
    ..script(language)
  }
}

/// `source` 中第一次出现 `needle` 的字节偏移。
fn at(source: &str, needle: &str) -> usize {
  source
    .find(needle)
    .unwrap_or_else(|| panic!("{needle:?} not in {source:?}"))
}

fn assert_accepts(source: &str, options: ParseOptions) {
  let arena = Bump::new();
  if let Err(error) = parse_with_options(source, &arena, options) {
    panic!("{source:?} with {options:?}: {error}");
  }
}

/// `source` 在 `needle` 第一次出现处报 `kind`。
fn assert_rejects(source: &str, needle: &str, kind: ParseErrorKind, options: ParseOptions) {
  let arena = Bump::new();
  let Err(error) = parse_with_options(source, &arena, options) else {
    panic!("expected an error for {source:?} with {options:?}");
  };
  assert_eq!(
    (error.offset as usize, error.kind),
    (at(source, needle), kind),
    "{source:?} with {options:?}"
  );
}

fn reserved(_: &str) -> ParseErrorKind {
  ParseErrorKind::ReservedWordAsIdentifier
}

/// 在 `function* g() { return 表达式; }` 中解析各表达式，检查形状与 Span。
fn assert_yield_shapes(cases: &[(&str, &str)], options: ParseOptions) {
  const HEAD: &str = "function* g() { return ";
  for &(expression, expected) in cases {
    let source = format!("{HEAD}{expression}; }}");
    let arena = Bump::new();
    let ast = parse_with_options(&source, &arena, options)
      .unwrap_or_else(|error| panic!("{source:?}: {error}"));
    let NodeData::Program { statements } = ast.data(ast.root()) else {
      unreachable!();
    };
    let NodeData::FunctionDeclaration { body, .. } = ast.data(ast.children(statements)[0]) else {
      panic!("{source:?}: expected a function declaration");
    };
    let NodeData::ReturnStatement {
      argument: Some(argument),
    } = ast.data(ast.children(body)[0])
    else {
      panic!("{source:?}: expected `return` with an argument");
    };
    assert_eq!(shape(&ast, argument), expected, "{expression:?}");
    assert_eq!(
      ast.span(argument),
      Span::new(HEAD.len(), HEAD.len() + expression.len()),
      "{expression:?}"
    );
  }
}

#[test]
fn generator_functions() {
  // ES2026 §15.5 GeneratorDeclaration 与 §15.6 AsyncGeneratorDeclaration；§15.5 GeneratorExpression、
  // §15.6 AsyncGeneratorExpression、§15.5 GeneratorMethod 与 §15.6 AsyncGeneratorMethod。体
  // （§15.5 GeneratorBody、§15.6 AsyncGeneratorBody）按语句数显示。
  for language in BOTH {
    for options in [script(language), module(language)] {
      let source = "function* g(a) { yield a; } async function* h() { yield await a; }";
      let arena = Bump::new();
      let ast = parse_with_options(source, &arena, options).unwrap();
      let NodeData::Program { statements } = ast.data(ast.root()) else {
        unreachable!();
      };
      let flags: Vec<FunctionFlags> = ast
        .children(statements)
        .iter()
        .map(|&id| match ast.data(id) {
          NodeData::FunctionDeclaration { flags, .. } => flags,
          other => panic!("{source:?}: expected a function declaration, got {other:?}"),
        })
        .collect();
      assert_eq!(
        flags,
        [
          FunctionFlags::GENERATOR,
          FunctionFlags::ASYNC.with(FunctionFlags::GENERATOR)
        ]
      );
    }
    assert_shapes_with_options(
      &[
        ("function* () { yield; }", "(function* () {1})"),
        ("function* g() {}", "(function* g () {0})"),
        (
          "async function* () { yield await a; }",
          "(async function* () {1})",
        ),
        ("{ *m() { yield; } }", "{(method m (function* () {1}))}"),
        ("{ *[a]() {} }", "{(method [a] (function* () {0}))}"),
        ("{ async *m() {} }", "{(method m (async function* () {0}))}"),
        (
          "{ async* 'm'() {} }",
          "{(method \"m\" (async function* () {0}))}",
        ),
      ],
      script(language),
    );
  }
}

#[test]
fn yield_is_an_assignment_expression() {
  // ES2026 §15.5 YieldExpression 是 AssignmentExpression：`yield`、`yield x` 与 `yield* x`。
  for language in BOTH {
    assert_yield_shapes(
      &[
        ("yield", "(yield)"),
        ("yield a", "(yield a)"),
        ("yield* a", "(yield* a)"),
        ("yield a + b", "(yield (+ a b))"),
        ("yield yield a", "(yield (yield a))"),
        ("yield* yield", "(yield* (yield))"),
        ("yield -a", "(yield (- a))"),
        ("yield function* () {}", "(yield (function* () {0}))"),
        ("a = yield b", "(= a (yield b))"),
        ("a ? yield b : yield", "(? a (yield b) (yield))"),
        ("(yield)", "(group (yield))"),
        ("f(yield, yield a)", "(call f (yield) (yield a))"),
        ("[yield, ...yield a]", "[(yield) (... (yield a))]"),
        ("{ a: yield }", "{(init a (yield))}"),
        ("function* () { yield; }", "(function* () {1})"),
      ],
      script(language),
    );
  }
  // 逗号之前的 `yield` 没有操作数（ES2026 §15.5 `yield` 之后的 token 不能开始表达式）。
  assert_yield_shapes(
    &[("(yield, a)", "(group (, (yield) a))")],
    script(Language::JavaScript),
  );
}

#[test]
fn yield_operand_rules() {
  for language in BOTH {
    let options = script(language);
    // `yield` 与操作数之间不能换行（`[no LineTerminator here]`）：`yield` 之后自动插入分号。
    let source = "function* g() { yield\na; }";
    let arena = Bump::new();
    let ast = parse_with_options(source, &arena, options).unwrap();
    let NodeData::Program { statements } = ast.data(ast.root()) else {
      unreachable!();
    };
    let NodeData::FunctionDeclaration { body, .. } = ast.data(ast.children(statements)[0]) else {
      unreachable!();
    };
    assert_eq!(body.len, 2, "{source:?}");
    // `yield` 与 `*` 之间换行时 `*` 开始下一条语句，不能开始表达式。
    assert_rejects(
      "function* g() { yield\n* a; }",
      "* a",
      ParseErrorKind::ExpectedExpression,
      options,
    );
    // YieldExpression 不能作运算符的操作数，`[+Yield]` 中的 `yield` 也不能作名称。
    assert_rejects(
      "function* g() { a + yield; }",
      "yield",
      reserved("yield"),
      options,
    );
  }
  // YieldExpression 不是 ShortCircuitExpression，不能作条件表达式的测试。
  assert_rejects(
    "function* g() { yield ? a : b; }",
    "?",
    ParseErrorKind::UnexpectedToken {
      expected: crate::TokenKind::Semi,
      found: crate::TokenKind::Question,
    },
    script(Language::JavaScript),
  );
}

#[test]
fn yield_names() {
  // §13.1.1：`[+Yield]` 中 `yield` 不能作名称；严格代码中总是保留字。
  for language in BOTH {
    let options = script(language);
    for source in [
      "function* g(yield) {}",
      "function* g() { var yield; }",
      "function* g() { yield: 1; }",
      "var g = function* yield() {};",
      "var o = { *m(yield) {} };",
    ] {
      assert_rejects(source, "yield", reserved("yield"), options);
    }
  }
  // 声明的名称是 `BindingIdentifier[?Yield, ?Await]`：非严格 Script 中按外层上下文校验。
  let sloppy = script(Language::JavaScript);
  assert_accepts("function* yield() {}", sloppy);
  assert_rejects(
    "function* yield() {}",
    "yield",
    reserved("yield"),
    module(Language::JavaScript),
  );
  // 普通函数与箭头函数体清除 `[Yield]`（ConciseBody 与 FunctionBody 都是 `[~Yield]`）：非严格
  // 代码中 `yield` 又是标识符。
  for source in [
    "function* g() { var f = function () { var yield; }; }",
    "function* g() { () => yield; }",
    "function* g() { () => { yield; }; }",
    "var yield; function* g() {} yield = 1;",
  ] {
    assert_accepts(source, sloppy);
  }
}

#[test]
fn yield_is_not_allowed_in_parameters() {
  // tsc：grammarchecks.go `checkGrammarYieldExpression` 的 TS2523。
  use ParseErrorKind::{AwaitInParameters, YieldInParameters};
  for language in BOTH {
    let options = script(language);
    for source in [
      // §15.5.1、§15.6.1、§15.4.1：generator 的 FormalParameters Contains YieldExpression。
      "function* g(a = yield) {}",
      "function* g([a = yield]) {}",
      "var g = function* (a = yield 1) {};",
      "var o = { *m(a = yield) {} };",
      "async function* g(a = yield) {}",
      // §15.3.1、§15.9.1：`[+Yield]` 中箭头函数的参数。
      "function* g() { (a = yield) => a; }",
      "function* g() { ({ a = yield }) => a; }",
      "function* g() { async (a = yield) => a; }",
    ] {
      assert_rejects(source, "yield", YieldInParameters, options);
    }
    // async generator 的参数也不能含 AwaitExpression；报告较早的一处。
    assert_rejects(
      "async function* g(a = await 1, b = yield) {}",
      "await",
      AwaitInParameters,
      options,
    );
    assert_rejects(
      "async function* g(a = yield, b = await 1) {}",
      "yield",
      YieldInParameters,
      options,
    );
    // 函数体与嵌套函数中的 YieldExpression 不在参数里。
    for source in [
      "function* g(a = function* () { yield; }) {}",
      "function* g() { (a = function* () { yield; }) => a; }",
      "function* g() { yield ((a) => a); }",
      "function* g() { f(yield, (a) => a); }",
    ] {
      assert_accepts(source, options);
    }
  }
  // 非 generator 中 `yield` 是名称：箭头参数里的 `yield` 只在 `[+Yield]` 中受限。
  for source in [
    "(a = yield) => a;",
    "async (a = yield) => a;",
    "(yield) => yield;",
  ] {
    assert_accepts(source, script(Language::JavaScript));
  }
}

#[test]
fn generator_method_errors() {
  // getter、setter 不能是 generator：`get *a` 中的 `get` 是属性名，之后缺少 `:`。
  for language in BOTH {
    assert_rejects(
      "var o = { get *a() {} };",
      "*",
      ParseErrorKind::UnexpectedToken {
        expected: crate::TokenKind::Colon,
        found: crate::TokenKind::Star,
      },
      script(language),
    );
  }
}

#[test]
fn generator_early_errors() {
  // ES2026 §15.5.1：GeneratorMethod、GeneratorDeclaration 与 GeneratorExpression 的早期错误，逐条一例。
  // 对照：非严格代码中可以重名、可以叫 `eval`。
  use ParseErrorKind::{
    DuplicateParameter, Redeclaration, RestrictedBindingIdentifier, SuperCallNotAllowed,
    SuperPropertyNotAllowed, UseStrictWithNonSimpleParameters, YieldInParameters,
  };
  let cases = [
    // §15.5.1 EE#1
    ("x = { *g() { super(); } };", "super", SuperCallNotAllowed),
    // §15.5.1 EE#2
    ("x = { *g(a = yield) {} };", "yield", YieldInParameters),
    // §15.5.1 EE#3
    (
      r#"x = { *g(a = 1) { "use strict"; } };"#,
      r#""use strict""#,
      UseStrictWithNonSimpleParameters,
    ),
    // §15.5.1 EE#4
    ("x = { *g(a) { let a; } };", "a; }", Redeclaration),
    // §15.5.1 EE#5
    (
      r#"function* g(a, a) { "use strict"; }"#,
      "a) {",
      DuplicateParameter,
    ),
    // §15.5.1 EE#6
    (
      r#"function* eval() { "use strict"; }"#,
      "eval",
      RestrictedBindingIdentifier,
    ),
    // §15.5.1 EE#7
    (
      r#"function* g(a = 1) { "use strict"; }"#,
      r#""use strict""#,
      UseStrictWithNonSimpleParameters,
    ),
    // §15.5.1 EE#8
    ("function* g(a) { let a; }", "a; }", Redeclaration),
    // §15.5.1 EE#9
    ("function* g(a = yield) {}", "yield", YieldInParameters),
    // §15.5.1 EE#10
    (
      "function* g(a = super.x) {}",
      "super",
      SuperPropertyNotAllowed,
    ),
    // §15.5.1 EE#11
    (
      "function* g() { super.x; }",
      "super",
      SuperPropertyNotAllowed,
    ),
    // §15.5.1 EE#12
    ("function* g(a = super()) {}", "super", SuperCallNotAllowed),
    // §15.5.1 EE#13
    ("function* g() { super(); }", "super", SuperCallNotAllowed),
  ];
  assert_javascript_early_errors(
    &cases,
    &[
      "function* g(a, a) {}",
      "function* eval() {}",
      "function* g(a) { var a; }",
    ],
  );
}

#[test]
fn async_generator_early_errors() {
  // ES2026 §15.6.1：AsyncGeneratorMethod、AsyncGeneratorDeclaration 与 AsyncGeneratorExpression 的
  // 早期错误，逐条一例。对照：非严格代码中可以重名、可以叫 `eval`。
  use ParseErrorKind::{
    AwaitInParameters, DuplicateParameter, Redeclaration, RestrictedBindingIdentifier,
    SuperCallNotAllowed, SuperPropertyNotAllowed, UseStrictWithNonSimpleParameters,
    YieldInParameters,
  };
  let cases = [
    // §15.6.1 EE#1
    (
      "x = { async *g() { super(); } };",
      "super",
      SuperCallNotAllowed,
    ),
    // §15.6.1 EE#2
    (
      "x = { async *g(a = yield) {} };",
      "yield",
      YieldInParameters,
    ),
    // §15.6.1 EE#3
    (
      "x = { async *g(a = await 1) {} };",
      "await",
      AwaitInParameters,
    ),
    // §15.6.1 EE#4
    (
      r#"x = { async *g(a = 1) { "use strict"; } };"#,
      r#""use strict""#,
      UseStrictWithNonSimpleParameters,
    ),
    // §15.6.1 EE#5
    ("x = { async *g(a) { let a; } };", "a; }", Redeclaration),
    // §15.6.1 EE#6
    (
      r#"async function* g(a, a) { "use strict"; }"#,
      "a) {",
      DuplicateParameter,
    ),
    // §15.6.1 EE#7
    (
      r#"async function* eval() { "use strict"; }"#,
      "eval",
      RestrictedBindingIdentifier,
    ),
    // §15.6.1 EE#8
    (
      r#"async function* g(a = 1) { "use strict"; }"#,
      r#""use strict""#,
      UseStrictWithNonSimpleParameters,
    ),
    // §15.6.1 EE#9
    ("async function* g(a) { let a; }", "a; }", Redeclaration),
    // §15.6.1 EE#10
    (
      "async function* g(a = yield) {}",
      "yield",
      YieldInParameters,
    ),
    // §15.6.1 EE#11
    (
      "async function* g(a = await 1) {}",
      "await",
      AwaitInParameters,
    ),
    // §15.6.1 EE#12
    (
      "async function* g(a = super.x) {}",
      "super",
      SuperPropertyNotAllowed,
    ),
    // §15.6.1 EE#13
    (
      "async function* g() { super.x; }",
      "super",
      SuperPropertyNotAllowed,
    ),
    // §15.6.1 EE#14
    (
      "async function* g(a = super()) {}",
      "super",
      SuperCallNotAllowed,
    ),
    // §15.6.1 EE#15
    (
      "async function* g() { super(); }",
      "super",
      SuperCallNotAllowed,
    ),
  ];
  assert_javascript_early_errors(
    &cases,
    &[
      "async function* g(a, a) {}",
      "async function* eval() {}",
      "async function* g(a) { var a; }",
    ],
  );
}
