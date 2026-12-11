//! async 函数声明、AwaitExpression 与 `for await`：ES2026 §15.8 AsyncFunctionDeclaration 与
//! AwaitExpression、§14.7.5 `for await ( … of … )`、§16.2.1 Module 顶层的 await。
//!
//! 参数中的 `await`（§15.8.1、§15.4.1、§15.3.1、§15.9.1）由 `Parser::record_await` 的记录
//! 检查。TypeScript main（核对时为 `parser.go` 的 `parseFunctionDeclaration`、
//! `parseAwaitExpression`、`parseParenthesizedArrowFunctionExpression`）在 await 上下文中解析
//! async 函数与 async 箭头的参数，共享语法两种模式共用同一组用例。

use super::expressions::{assert_error_with_options, assert_shapes_with_options};
use crate::ast::{FunctionFlags, NodeData};
use crate::{Language, ParseErrorKind, ParseOptions, SourceType, TokenKind, parse_with_options};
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
    (error.offset, error.kind),
    (at(source, needle), kind),
    "{source:?} with {options:?}"
  );
}

#[test]
fn await_is_a_unary_expression_in_module_code() {
  // §15.8 AwaitExpression : `await UnaryExpression`；§13.5 把它列为 UnaryExpression。
  for language in BOTH {
    assert_shapes_with_options(
      &[
        ("await a", "(await a)"),
        ("await await a", "(await (await a))"),
        ("await a + b", "(+ (await a) b)"),
        ("-await a", "(- (await a))"),
        ("await -a", "(await (- a))"),
        ("await a.b(c)", "(await (call (. a b) c))"),
        ("await new A", "(await (new A))"),
        ("a ? await b : await c", "(? a (await b) (await c))"),
        ("async () => await a", "(async=> () (await a))"),
        ("async function () { await a; }", "(async function () {1})"),
      ],
      module(language),
    );
  }
}

#[test]
fn await_in_async_function_bodies() {
  // §15.8 AsyncFunctionBody、§15.9 AsyncConciseBody 与 §15.8 AsyncMethod 是 `[+Await]`。
  for language in BOTH {
    assert_shapes_with_options(
      &[
        ("async () => await a", "(async=> () (await a))"),
        ("async x => { await x; }", "(async=> (x) {1})"),
        (
          "async function (a) { await a; }",
          "(async function (a) {1})",
        ),
        (
          "{ async m() { await a; } }",
          "{(method m (async function () {1}))}",
        ),
      ],
      script(language),
    );
  }
  // 普通函数与普通箭头函数的体清除 `[Await]`：非严格 Script 中 `await` 又是标识符。
  assert_shapes_with_options(
    &[
      (
        "async function () { return function () { await; }; }",
        "(async function () {1})",
      ),
      ("async () => () => await", "(async=> () (=> () await))"),
    ],
    script(Language::JavaScript),
  );
}

#[test]
fn async_function_declarations() {
  for language in BOTH {
    for options in [script(language), module(language)] {
      let source = "async function f(a) { await a; }";
      let arena = Bump::new();
      let ast = parse_with_options(source, &arena, options).unwrap();
      let NodeData::Program { statements } = ast.data(ast.root()) else {
        unreachable!();
      };
      let declaration = ast.children(statements)[0];
      let NodeData::FunctionDeclaration {
        parameters,
        body,
        flags,
        ..
      } = ast.data(declaration)
      else {
        panic!("{source:?}: expected a function declaration");
      };
      assert_eq!(flags, FunctionFlags::ASYNC);
      assert_eq!((parameters.len, body.len), (1, 1));
      assert_eq!(ast.span(declaration).start, 0, "the span starts at `async`");
    }
  }
  // 名称是 `BindingIdentifier[?Yield, ?Await]`，按外层上下文校验：非严格 Script 中
  // `async function await() {}` 合法，JavaScript Module 中不合法。
  assert_accepts("async function await() {}", script(Language::JavaScript));
  assert_rejects(
    "async function await() {}",
    "await",
    ParseErrorKind::ReservedWordAsIdentifier {
      name: "await".to_owned(),
    },
    module(Language::JavaScript),
  );
  // 参数与函数体在 `[+Await]` 中：`await` 不能作参数名。
  for language in BOTH {
    assert_rejects(
      "async function f(await) {}",
      "await",
      ParseErrorKind::ReservedWordAsIdentifier {
        name: "await".to_owned(),
      },
      script(language),
    );
  }
  // `async` 与 `function` 之间换行时 `async` 是表达式语句（§15.8 `[no LineTerminator here]`）。
  assert_accepts("async\nfunction f() {}", script(Language::JavaScript));
}

#[test]
fn await_is_not_allowed_in_parameters() {
  use ParseErrorKind::AwaitInParameters;
  for language in BOTH {
    for source in [
      // §15.8.1 与 §15.4.1：async 函数与 async 方法的 FormalParameters Contains AwaitExpression。
      "async function f(a = await 1) {}",
      "async function f([a = await 1]) {}",
      "var f = async function (a = await 1) {};",
      "var o = { async m(a = await 1) {} };",
      // §15.3.1：`[+Await]` 中箭头函数的 ArrowParameters Contains AwaitExpression。
      "async function f() { (a = await 1) => a; }",
      "async function f() { ({ a = await 1 }) => a; }",
      // §15.9.1：async 箭头头里的 AwaitExpression。
      "async function f() { async (a = await 1) => a; }",
    ] {
      assert_rejects(source, "await 1", AwaitInParameters, script(language));
    }
  }
  // §15.9.1：async 箭头头按 `[+Await]` 重新解析，作名称的 `await`（含转义写法与嵌套箭头的参数）
  // 也是错误。Test262 `language/expressions/async-arrow-function/` 的
  // `early-errors-arrow-await-in-formals-default.js` 与 `await-as-param-*-nested-arrow-parameter-position.js`。
  for source in [
    "async(x = await) => {}",
    "async(a = await => {}) => {};",
    "async(a = (await) => {}) => {};",
    "async(a = (...await) => {}) => {};",
    "async(a = [await]) => {};",
    "async(a = aw\\u0061it) => {};",
  ] {
    let needle = if source.contains("aw\\u") {
      "aw\\u"
    } else {
      "await"
    };
    assert_rejects(
      source,
      needle,
      AwaitInParameters,
      script(Language::JavaScript),
    );
  }
  // 参数本身是 `await` 时先由名称校验报告。
  assert_rejects(
    "async (await) => 1",
    "await",
    ParseErrorKind::ReservedWordAsIdentifier {
      name: "await".to_owned(),
    },
    script(Language::JavaScript),
  );
}

#[test]
fn await_outside_parameters_is_unrestricted() {
  // Contains 不进入非箭头函数（§8.5.1），箭头函数体也不是参数的一部分。
  for source in [
    "async(a = function () { await; }) => {};",
    "async(a = function await() {}) => {};",
    "async(a = () => await) => {};",
    "async(a = () => { await; }) => {};",
    // 不是 async 箭头：`async(…)` 是调用，`await` 是普通标识符。
    "async(await);",
    "async(a = (await) => {});",
    // 箭头参数中的 `await` 名称只在 async 箭头中受限。
    "(a = await) => a;",
    "(await) => await;",
    // 先前出现过的 `await` 不影响之后的箭头函数。
    "await; async(a) => a;",
    "async(await, (a) => a);",
  ] {
    assert_accepts(source, script(Language::JavaScript));
  }
  // async 箭头体与 async 函数体中的 AwaitExpression 不在参数里。
  for language in BOTH {
    for source in [
      "async function f(a = async () => await 1) {}",
      "async function f(a = async function () { await 1; }) {}",
      "async function f() { (a = async () => await 1) => a; }",
      "async function f() { await ((a) => a); }",
    ] {
      assert_accepts(source, script(language));
    }
  }
}

#[test]
fn await_expression_errors() {
  for language in BOTH {
    // §13.6 ExponentiationExpression 的左侧是 UpdateExpression，不能是一元表达式。
    assert_error_with_options(
      module(language),
      "await a ** 2;",
      "await a ".len(),
      ParseErrorKind::UnaryBeforeExponentiation,
    );
    // `await` 之后必须有操作数。
    assert_error_with_options(
      module(language),
      "await;",
      "await".len(),
      ParseErrorKind::ExpectedExpression,
    );
  }
  assert_shapes_with_options(
    &[("(await a) ** 2", "(** (group (await a)) 2)")],
    module(Language::JavaScript),
  );
  // §13.15.1：AwaitExpression 的 AssignmentTargetType 是 invalid。TypeScript 的 TS2364 来自 checker。
  assert_error_with_options(
    module(Language::JavaScript),
    "await a = 1;",
    0,
    ParseErrorKind::InvalidAssignmentTarget,
  );
  // 非 async 函数中 `await` 是标识符：非严格 Script 中 `await a` 缺少分号。（语句开头的
  // `await` 另有 `await using` 前瞻，这里放在 `return` 之后。）
  assert_rejects(
    "function f() { return await a; }",
    "a;",
    ParseErrorKind::UnexpectedToken {
      expected: TokenKind::Semi,
      found: TokenKind::Ident,
    },
    script(Language::JavaScript),
  );
}

#[test]
fn for_await_of() {
  // §14.7.5：`for await` 只有 of 形式，只在 `[+Await]` 中。
  for language in BOTH {
    for options in [script(language), module(language)] {
      let source = "async function f(xs) { for await (const x of xs) ; for await (x of xs) ; }";
      assert_accepts(source, options);
    }
    assert_accepts("for await (let x of xs) ;", module(language));
    for (source, needle) in [
      ("for await (x in xs) ;", "in"),
      ("for await (var x in xs) ;", "in"),
      ("for await (;;) ;", ";"),
      ("for await (var x = 0;;) ;", ";"),
    ] {
      assert_rejects(
        source,
        needle,
        ParseErrorKind::ForAwaitWithoutOf,
        module(language),
      );
    }
  }
  // `for await` 的前瞻限制只有 `let`：`async of` 可以作左侧（与 `for (async of x)` 相反）。
  assert_accepts("for await (async of xs) ;", module(Language::JavaScript));
  assert_rejects(
    "for (async of xs) ;",
    "async",
    ParseErrorKind::ForOfLeftIsAsync,
    module(Language::JavaScript),
  );
  // `is_await` 区分两种 for-of。
  let arena = Bump::new();
  let ast = parse_with_options(
    "for await (x of xs) ; for (x of xs) ;",
    &arena,
    module(Language::JavaScript),
  )
  .unwrap();
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    unreachable!();
  };
  let flags: Vec<bool> = ast
    .children(statements)
    .iter()
    .map(|&id| match ast.data(id) {
      NodeData::ForOfStatement { is_await, .. } => is_await,
      other => panic!("expected for-of, got {other:?}"),
    })
    .collect();
  assert_eq!(flags, [true, false]);
  // 非 `[+Await]` 的 JavaScript 中 `await` 处缺少 `(`。
  assert_rejects(
    "function f(xs) { for await (x of xs) ; }",
    "await",
    ParseErrorKind::UnexpectedToken {
      expected: TokenKind::LParen,
      found: TokenKind::Await,
    },
    script(Language::JavaScript),
  );
}
