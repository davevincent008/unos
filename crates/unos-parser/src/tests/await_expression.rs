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
    (error.offset as usize, error.kind),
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
    ParseErrorKind::ReservedWordAsIdentifier,
    module(Language::JavaScript),
  );
  // 参数与函数体在 `[+Await]` 中：`await` 不能作参数名。
  for language in BOTH {
    assert_rejects(
      "async function f(await) {}",
      "await",
      ParseErrorKind::ReservedWordAsIdentifier,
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
    "async(a = { await }) => {};",
    "async(a = ({ await }) => {}) => {};",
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
    ParseErrorKind::ReservedWordAsIdentifier,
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
    // §15.9.1 只限制作名称的 `await`；属性名是 IdentifierName（§13.2.5、§13.3），不是引用。
    "async (a = b.await) => {};",
    "async (a = b?.await) => {};",
    "async (a = b.\\u0061wait) => {};",
    "async (a = { await: 1 }) => {};",
    "async (a = { await() {} }) => {};",
    "async (a = class { await() {} }) => {};",
    "async ({ await: x }) => {};",
    "async (a = ({ await: x }) => {}) => {};",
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

/// 第一条语句是表达式语句时，其表达式的节点种类名（`AwaitExpression`、`CallExpression` 等）。
fn first_expression(source: &str, options: ParseOptions) -> String {
  let arena = Bump::new();
  let ast = parse_with_options(source, &arena, options)
    .unwrap_or_else(|error| panic!("{source:?} with {options:?}: {error}"));
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    unreachable!();
  };
  match ast.data(ast.children(statements)[0]) {
    NodeData::ExpressionStatement { expression } => {
      let debug = format!("{:?}", ast.data(expression));
      debug[..debug.find([' ', '{', '(']).unwrap_or(debug.len())].to_owned()
    }
    other => panic!("{source:?}: expected an expression statement, got {other:?}"),
  }
}

/// TypeScript 的 `[~Await]` 中，`await` 之后是同一行的标识符、关键字、私有名称或数字、字符串字面量时
/// 是 AwaitExpression：TypeScript main（`fa381208a351c8293d38ea796aed80374e92b87a`）
/// `tsc/internal/parser/parser.go` 的 `isAwaitExpression`；`parseForOrForInOrForOfStatement` 在任何
/// 上下文中接受 `for await`。函数（含普通箭头函数与方法）中由 `tsc/internal/checker/grammarchecks.go`
/// 的 `checkGrammarAwaitOrAwaitUsing` 报 TS1308、`checkGrammarForInOrForOfStatement` 报 TS1103，与文件
/// 是否为模块无关。JavaScript 中这些 `await` 是标识符或缺少 `(`，见 `await_expression_errors`、
/// `for_await_of`。
#[test]
fn typescript_await_outside_async_functions() {
  for (source, kind) in [
    (
      "function f() { await x; }",
      ParseErrorKind::AwaitExpressionOutsideAsyncFunction,
    ),
    (
      "function f() { return await 1; }",
      ParseErrorKind::AwaitExpressionOutsideAsyncFunction,
    ),
    (
      "function f() { g(await 'a'); }",
      ParseErrorKind::AwaitExpressionOutsideAsyncFunction,
    ),
    (
      "async function f() { () => await this; }",
      ParseErrorKind::AwaitExpressionOutsideAsyncFunction,
    ),
    (
      "class C { m() { await x; } }",
      ParseErrorKind::AwaitExpressionOutsideAsyncFunction,
    ),
    (
      "class C { static { () => { await x; }; } }",
      ParseErrorKind::AwaitExpressionOutsideAsyncFunction,
    ),
    // 枚举也是 `getThisContainer` 的容器（`parseEnumDeclaration` 清除 await 上下文）。
    (
      "enum E { A = await x }",
      ParseErrorKind::AwaitExpressionOutsideAsyncFunction,
    ),
    (
      "function f() { for await (x of xs) ; }",
      ParseErrorKind::ForAwaitOutsideAsyncFunction,
    ),
    (
      "async function f() { function g() { for await (const x of xs) ; } }",
      ParseErrorKind::ForAwaitOutsideAsyncFunction,
    ),
  ] {
    for options in [script(Language::TypeScript), module(Language::TypeScript)] {
      assert_rejects(source, "await", kind, options);
    }
    // 文件是模块时同样拒绝。
    let detected = format!("{source} export {{}};");
    assert_rejects(&detected, "await", kind, script(Language::TypeScript));
  }
  // 箭头函数的参数在 cover 括号中按顶层解析，成为普通箭头的参数时改报 TS1308（Module 中是
  // ES2026 §15.3.1 的 AwaitInParameters，见 `await_is_not_allowed_in_parameters`）。顶层更早的
  // AwaitExpression 不影响判定；括号中有多处时报最后一处。
  for source in [
    "(a = await x) => a;",
    "f((a, b = [await x]) => a);",
    "(a = await x) => a; export {};",
  ] {
    assert_rejects(
      source,
      "await",
      ParseErrorKind::AwaitExpressionOutsideAsyncFunction,
      script(Language::TypeScript),
    );
  }
  assert_rejects(
    "await y; (a = await x, b = await z) => 0; export {};",
    "await z",
    ParseErrorKind::AwaitExpressionOutsideAsyncFunction,
    script(Language::TypeScript),
  );
}

/// TypeScript Script 顶层（函数之外，含块、`for` 头部与 class 的计算属性名）的 AwaitExpression 与
/// `for await`：文件不是模块时 `checkGrammarAwaitOrAwaitUsing` 报 TS1375、`checkGrammarForInOrForOfStatement`
/// 报 TS1431，位置是 `await`。是否为模块要看完整个文件（`tsc/internal/ast/parseoptions.go` 的
/// `isFileProbablyExternalModule`），所以在文件结束时判定，报最早的一处；与 `await using` 的 TS2853
/// 一起比较（`tests/using_declarations.rs`）。
#[test]
fn typescript_await_at_script_top_level() {
  let script = script(Language::TypeScript);
  for (source, needle, kind) in [
    (
      "await x;",
      "await",
      ParseErrorKind::AwaitExpressionAtScriptTopLevel,
    ),
    (
      "var y = await 1n;",
      "await",
      ParseErrorKind::AwaitExpressionAtScriptTopLevel,
    ),
    (
      "if (a) { f(await null); }",
      "await",
      ParseErrorKind::AwaitExpressionAtScriptTopLevel,
    ),
    (
      "class C { [await x]() {} }",
      "await",
      ParseErrorKind::AwaitExpressionAtScriptTopLevel,
    ),
    (
      "for await (x of xs) ;",
      "await",
      ParseErrorKind::ForAwaitAtScriptTopLevel,
    ),
    (
      "{ for await (const x of xs) await x; }",
      "await",
      ParseErrorKind::ForAwaitAtScriptTopLevel,
    ),
    (
      "await x; for await (y of ys) ;",
      "await x",
      ParseErrorKind::AwaitExpressionAtScriptTopLevel,
    ),
    (
      "for (await using x of xs) ; await y;",
      "await using",
      ParseErrorKind::AwaitUsingAtScriptTopLevel,
    ),
    // `import a = N.b` 不引用外部模块，不使文件成为模块。
    (
      "import a = N.b; await x;",
      "await",
      ParseErrorKind::AwaitExpressionAtScriptTopLevel,
    ),
  ] {
    assert_rejects(source, needle, kind, script);
  }
  // 先报其他语法错误（tsc 只在没有解析诊断时报这些诊断）。
  assert_rejects(
    "await x; let let = 1;",
    "let =",
    ParseErrorKind::ReservedWordAsIdentifier,
    script,
  );
}

/// 文件是模块时接受顶层的 AwaitExpression 与 `for await`：tsc 再按 `module`、`target` 选项报
/// TS1378、TS1432，取决于选项。复现 `topLevelAwait.1.ts` 一类用法。
#[test]
fn typescript_await_in_detected_modules() {
  let script = script(Language::TypeScript);
  for source in [
    "export {}; await x;",
    "await x; export {};",
    "import 'm'; for await (const x of xs) await x;",
    "for await (x of xs) ; export default 1;",
    "await x; f(() => import.meta);",
    "export const y = await 1, z = await 'z';",
  ] {
    assert_accepts(source, script);
  }
  assert_eq!(
    first_expression("await x; export {};", script),
    "AwaitExpression"
  );
}

/// 命名空间与模块声明的体不是顶层：TypeScript main（`fa381208a351c8293d38ea796aed80374e92b87a`）
/// `tsc/internal/ast/utilities.go` 的 `GetThisContainer` 停在 ModuleDeclaration，`IsInTopLevelContext`
/// 为假；体也不在 await 上下文中（parser.go 只给 `reparseTopLevelAwait` 重新解析的顶层语句置
/// `NodeFlagsAwaitContext`，`.mts` 与 `moduleDetection: force` 的文件也是）。所以
/// `checkGrammarAwaitOrAwaitUsing` 报 TS1308、`checkGrammarForInOrForOfStatement` 报 TS1103，与文件
/// 是否为模块无关。体中的 `return` 仍是错误（TS1108）。
#[test]
fn typescript_await_in_namespace_bodies() {
  let ts = Language::TypeScript;
  for (source, kind) in [
    (
      "namespace N { await x; }",
      ParseErrorKind::AwaitExpressionOutsideAsyncFunction,
    ),
    (
      "namespace N { for await (x of xs) ; }",
      ParseErrorKind::ForAwaitOutsideAsyncFunction,
    ),
    (
      "module M { if (a) { f(await 1); } }",
      ParseErrorKind::AwaitExpressionOutsideAsyncFunction,
    ),
    (
      "namespace A.B { export const y = await x; }",
      ParseErrorKind::AwaitExpressionOutsideAsyncFunction,
    ),
    (
      "namespace A { namespace B { await x; } }",
      ParseErrorKind::AwaitExpressionOutsideAsyncFunction,
    ),
    (
      "namespace A { export namespace B { for await (const x of xs) ; } }",
      ParseErrorKind::ForAwaitOutsideAsyncFunction,
    ),
    // 类的计算属性名在外层的上下文中（`GetThisContainer` 越过 ComputedPropertyName 与类）。
    (
      "namespace N { class C { [await x]() {} } }",
      ParseErrorKind::AwaitExpressionOutsideAsyncFunction,
    ),
    (
      "namespace N { (a = await x) => a; }",
      ParseErrorKind::AwaitExpressionOutsideAsyncFunction,
    ),
  ] {
    for options in [script(ts), module(ts)] {
      assert_rejects(source, "await", kind, options);
    }
    for detected in [format!("export {{}}; {source}"), format!("export {source}")] {
      assert_rejects(&detected, "await", kind, script(ts));
    }
  }
  // 文件不是模块时与顶层的 TS1375 一起比较，报最早的一处；是模块时顶层的接受。
  assert_rejects(
    "await y; namespace N { await x; }",
    "await y",
    ParseErrorKind::AwaitExpressionAtScriptTopLevel,
    script(ts),
  );
  assert_rejects(
    "namespace N { await x; } await y;",
    "await x",
    ParseErrorKind::AwaitExpressionOutsideAsyncFunction,
    script(ts),
  );
  assert_rejects(
    "await y; namespace N { await x; } export {};",
    "await x",
    ParseErrorKind::AwaitExpressionOutsideAsyncFunction,
    script(ts),
  );
  // 后一条命名空间语句中的也报告。
  assert_rejects(
    "namespace A {} namespace B { await x; }",
    "await",
    ParseErrorKind::AwaitExpressionOutsideAsyncFunction,
    module(ts),
  );
  for options in [script(ts), module(ts)] {
    assert_rejects(
      "namespace N { return; }",
      "return",
      ParseErrorKind::ReturnOutsideFunction,
      options,
    );
  }
  // async 函数、async 箭头与 class 的 static 块有自己的 await 上下文。
  for source in [
    "namespace N { async function f() { await x; for await (y of ys) ; } }",
    "namespace N { export const f = async () => await x; }",
    "namespace N { class C { async m() { await x; } } }",
    "namespace N { await; f(await); }",
  ] {
    assert_accepts(source, script(ts));
  }
  for source in [
    "namespace N { async function f() { await x; for await (y of ys) ; } }",
    "namespace N { export const f = async () => await x; }",
    "await x; namespace N { async function f() { await y; } } export {};",
  ] {
    assert_accepts(source, script(ts));
    assert_accepts(source, module(ts));
  }
}

/// `source` 在 TypeScript 的 Module 与由 `export {}` 判定为模块的 Script 中都在 `needle` 处报 `kind`。
fn assert_rejects_in_modules(source: &str, needle: &str, kind: ParseErrorKind) {
  let ts = Language::TypeScript;
  assert_rejects(source, needle, kind, module(ts));
  let detected = format!("{source} export {{}};");
  assert_rejects(&detected, needle, kind, script(ts));
}

/// `source` 在 TypeScript 的 Module、由 `export {}` 判定为模块的 Script 与非模块 Script 中都接受。
fn assert_accepts_everywhere(source: &str) {
  let ts = Language::TypeScript;
  assert_accepts(source, script(ts));
  assert_accepts(source, module(ts));
  assert_accepts(&format!("{source} export {{}};"), script(ts));
}

/// 命名空间的体不在顶层，其中的 `await` 总可以作名称；parser.go `parseModuleOrNamespaceDeclaration`
/// 结束时恢复 `statementHasAwaitIdentifier`，`reparseTopLevelAwait` 不会重新解析这条语句，所以体中的
/// `await x` 总是 TS1308（TypeScript main `89f33179f4362995cc4a9d523e49493f52127b31`）。
#[test]
fn typescript_await_names_in_namespace_bodies() {
  for source in [
    "namespace N { var await; f(await); await(1); }",
    "namespace N { let y: await; class await<await> {} interface await {} }",
    "namespace N { function f<await>() { var await; } enum await {} }",
    "namespace A { namespace B { f(await); ({ await }); } }",
    "namespace A.B { export const { await } = x; }",
  ] {
    assert_accepts_everywhere(source);
  }
  let kind = ParseErrorKind::AwaitExpressionOutsideAsyncFunction;
  for source in [
    "namespace N { await x; function f() { await(1); } }",
    "namespace N { let y: await; await x; }",
    "function f() { await(1); } namespace N { await x; }",
    "namespace N { a.await; ({ await: 1 }); await x; }",
  ] {
    assert_rejects_in_modules(source, "await x", kind);
    assert_rejects(source, "await x", kind, script(Language::TypeScript));
  }
}

/// 名称的位置上是含转义的字符串或模板时照常报语法错误：判断它是不是转义的 `await` 之前先看 token 的
/// 种类，不能按标识符解码。
#[test]
fn escaped_strings_are_not_await_names() {
  for (source, needle) in [
    (r#"enum "\"" {}"#, r#""\"""#),
    (r"enum `\`` {}", r"`\``"),
    (r#"import x = A."\"";"#, r#""\"""#),
    (r#"x = function "\"" () {};"#, r#""\"""#),
  ] {
    for options in [script(Language::TypeScript), module(Language::TypeScript)] {
      let error = parse_with_options(source, &Bump::new(), options).unwrap_err();
      assert_eq!(error.offset as usize, at(source, needle), "{source}");
      assert!(error.kind.is_syntax_error(), "{source}: {error}");
    }
  }
}

/// 枚举与命名空间的名称：parser.go `parseEnumDeclaration`、`parseModuleOrNamespaceDeclaration` 恢复
/// `statementHasAwaitIdentifier`，utilities.go `GetThisContainer` 停在声明自身，binder 不报 TS1262。
/// await 上下文中的由 `parseIdentifier` 拒绝。
#[test]
fn typescript_containers_named_await() {
  let ts = Language::TypeScript;
  for source in [
    "enum await {}",
    "const enum await { a = 1 }",
    r"enum aw\u0061it {}",
    "namespace await {}",
    "namespace await.await {}",
    "module await {}",
    "export enum await {}",
    "export const enum await {}",
    "export namespace await {}",
    "function f() { enum await {} }",
  ] {
    assert_accepts_everywhere(source);
  }
  for source in [
    "async function f() { enum await {} }",
    "class C { static { enum await {} } }",
  ] {
    let kind = ParseErrorKind::ReservedWordAsIdentifier;
    assert_rejects(source, "await", kind, script(ts));
    assert_rejects_in_modules(source, "await", kind);
  }
  // 同一条语句中的其他名称触发重新解析，嵌套的枚举名才不合法
  for source in [
    "{ enum await {} }",
    "if (a) enum await {}",
    "await(1); { enum await {} }",
  ] {
    assert_accepts_everywhere(source);
  }
  assert_rejects_in_modules(
    "{ enum await {} await(1); }",
    "await",
    ParseErrorKind::ReservedWordAsIdentifier,
  );
}

/// 类型参数的名称在函数外层的 await 上下文中解析（parser.go `parseFunctionDeclaration`、
/// `parseFunctionExpression`、`parseMethodDeclaration` 与 `parseSignatureMember` 都先调用
/// `parseTypeParameters`），模块顶层的重新解析时不是标识符。约束由 `parseType` 清除 await 上下文。
#[test]
fn typescript_type_parameters_named_await() {
  let ts = Language::TypeScript;
  let kind = ParseErrorKind::ReservedWordAsIdentifier;
  for source in [
    "function f<await>() {}",
    "function f<T, await extends T>(): void;",
    "async function f<await>() {}",
    "(function <await>() {});",
    "class C { m<await>() {} }",
    "class C<await> {}",
    "({ m<await>() {} });",
    "interface I { m<await>(): void }",
    "interface I { <await>(): void }",
    "interface I { new <await>(): void }",
    "interface I<await> {}",
    "type T<await> = 1;",
  ] {
    assert_accepts(source, script(ts));
    assert_rejects_in_modules(source, "await", kind);
  }
  for source in [
    "async function f() { function g<await>() {} }",
    "async function f() { class C { m<await>() {} } }",
    "class C { static { (function <await>() {}); } }",
  ] {
    assert_rejects(source, "await", kind, script(ts));
    assert_rejects_in_modules(source, "await", kind);
  }
  for source in [
    "function f() { function g<await>() {} }",
    "function f<T extends await>() {}",
    "async function f<T extends await>() {}",
  ] {
    assert_accepts_everywhere(source);
  }
  // 对象类型的成员不在 await 上下文中（`parseType`）
  assert_accepts("var v: { m<await>(): void };", module(ts));
}

/// `export default` 与 `export =` 的表达式总在 await 上下文中（parser.go `parseExportAssignment`）。
#[test]
fn typescript_export_expressions_are_in_await_context() {
  let ts = Language::TypeScript;
  for source in [
    "export default await (x);",
    "export default await [x];",
    "export = await (x);",
  ] {
    assert_accepts(source, script(ts));
    assert_accepts(source, module(ts));
  }
  for source in [
    "export default await;",
    "export = await;",
    "declare module 'm' { export default await; }",
    "declare module 'm' { export = await; }",
  ] {
    for options in [script(ts), module(ts)] {
      let arena = Bump::new();
      let error = parse_with_options(source, &arena, options).unwrap_err();
      assert_eq!(error.offset as usize, at(source, "await") + 5, "{source}");
      assert!(error.kind.is_syntax_error(), "{source}: {error:?}");
    }
  }
}

/// 模块顶层的 `export class` 从 `extends` 起总在 await 上下文中，不论是否重新解析所在的语句（parser.go
/// `parseClassDeclarationOrExpression`）；命名空间中的不是。预期与 TypeScript 7.1.2 的 `tsc` 输出逐条
/// 核对。
#[test]
fn typescript_exported_classes_are_in_await_context() {
  let ts = Language::TypeScript;
  for prefix in [
    "export",
    "export default",
    "export abstract",
    "export default abstract",
    "@d export",
    "export @d",
    "export @d abstract",
  ] {
    // `await(1)` 是 AwaitExpression，不是对 `await` 的调用
    let source = format!("{prefix} class A {{ [await(1)]() {{}} }}");
    assert_accepts(&source, script(ts));
    assert_accepts(&source, module(ts));
    for tail in [
      "{ declare [await]: any }",
      "{ [await]() {} }",
      // `extends` 之后是 LeftHandSideExpression，不能是 AwaitExpression
      "extends await(B) {}",
      "{ [(function await() {}, 1)]() {} }",
      "extends f((await) => 1) {}",
      "extends f(class { declare [await]: any }) {}",
    ] {
      let source = format!("{prefix} class A {tail}");
      for options in [script(ts), module(ts)] {
        let arena = Bump::new();
        let error = parse_with_options(&source, &arena, options).unwrap_err();
        assert!(error.kind.is_syntax_error(), "{source}: {error:?}");
      }
    }
  }
  for source in [
    // 字段的类型与初始值、方法的参数与函数体不沿用
    "export class A { a: await; b(await: any): await { await; } }",
    "namespace N { export class A { [await]() {} } } export {};",
  ] {
    assert_accepts(source, script(ts));
    assert_accepts(source, module(ts));
  }
}

/// 后面不是同一行的标识符、关键字或字面量时，TypeScript `[~Await]` 中的 `await` 仍是标识符
/// （`isAwaitExpression`），不是模块的文件照常接受。
#[test]
fn typescript_await_names_in_scripts() {
  let script = script(Language::TypeScript);
  for source in [
    "await;",
    "await(x);",
    "await [x];",
    "await\nx;",
    "await ``;",
    "var await = 1; await += 2;",
    "f(await, await + 1);",
    "function f() { await(x); }",
  ] {
    assert_accepts(source, script);
  }
  assert_eq!(first_expression("await(x);", script), "CallExpression");
  assert_eq!(
    first_expression("await [x];", script),
    "ComputedMemberExpression"
  );
}

/// 文件由语法判定为模块时，顶层的绑定名与类型名 `await` 总是错误（binder.go
/// `checkContextualIdentifier` 的 TS1262；conformance/externalModules/topLevelAwaitErrors.2.ts 至
/// topLevelAwaitErrors.6.ts）。引用所在的语句由 parser.go `reparseTopLevelAwait` 在 await 上下文中
/// 重新解析，见 [`typescript_reparses_top_level_await`]。
#[test]
fn typescript_await_names_in_detected_modules() {
  let script = script(Language::TypeScript);
  let reserved = ParseErrorKind::ReservedWordAsIdentifier;
  for source in [
    "var await = 1;",
    "var { await } = { await: 1 };",
    "var { a: await } = b;",
    "var [await] = [1];",
    "for (const await of a) ;",
    "try {} catch (await) {}",
    "function await() {}",
    "class await {}",
    "(class await {});",
    "interface await {}",
    "type await = 1;",
    "let x: await;",
    r"var aw\u0061it;",
  ] {
    assert_accepts(source, script);
    let needle = if source.contains('\\') { "aw" } else { "await" };
    let needle = if source.starts_with("var { await }") {
      "await }"
    } else {
      needle
    };
    assert_rejects_in_modules(source, needle, reserved);
  }
  for source in ["export class await {}", "export function await() {}"] {
    assert_rejects(source, "await", reserved, script);
  }
  // 重新解析的语句之外仍有确定的错误
  assert_rejects(
    "export {}; await(x); var await;",
    "await;",
    reserved,
    script,
  );
  for source in [
    "export {}; function f() { var await; return await; }",
    "export {}; class C { await() {} }",
    "export {}; a.await; ({ await: 1 });",
  ] {
    assert_accepts(source, script);
  }
}

/// 由 `export {}` 判定为模块的 TypeScript Script 与 Module 中都接受 `source`。
fn assert_accepts_in_modules(source: &str) {
  let ts = Language::TypeScript;
  assert_accepts(source, module(ts));
  assert_accepts(&format!("{source}\nexport {{}};"), script(ts));
  assert_accepts(&format!("export {{}};\n{source}"), script(ts));
}

/// 模块中含名称 `await` 的顶层语句由 parser.go `reparseTopLevelAwait` 在 await 上下文中重新解析，
/// `await (x)` 成为 AwaitExpression。预期与 TypeScript 7.1.2 的 `tsc` 输出逐条核对。
#[test]
fn typescript_reparses_top_level_await() {
  let ts = Language::TypeScript;
  for (source, expected) in [
    ("await(x);", "AwaitExpression"),
    ("await [x];", "AwaitExpression"),
    ("await `a`;", "AwaitExpression"),
    ("await + 1;", "AwaitExpression"),
    ("await<T>(x);", "AwaitExpression"),
    // 在 `[~Await]` 中是语法错误，重新解析后合法
    ("await /re/.test(x);", "AwaitExpression"),
    ("await { a: 1 };", "AwaitExpression"),
  ] {
    assert_accepts_in_modules(source);
    let detected = format!("{source} export {{}};");
    assert_eq!(
      first_expression(&detected, script(ts)),
      expected,
      "{source}"
    );
  }
  for source in [
    "await x; await [y];",
    "f(await(1), await(2));",
    "export const z = await(1);",
    "class C { x = await; }",
    "(a) => await(1);",
  ] {
    assert_accepts_in_modules(source);
  }
  for source in [
    "await;",
    "f(await);",
    "await.x;",
    "await => 1;",
    "await = 1;",
    "new await(1);",
  ] {
    let arena = Bump::new();
    assert_accepts(source, script(ts));
    for (source, options) in [
      (source.to_owned(), module(ts)),
      (format!("{source} export {{}};"), script(ts)),
    ] {
      let error = parse_with_options(&source, &arena, options).unwrap_err();
      assert!(error.kind.is_syntax_error(), "{source}: {error:?}");
    }
  }
  // 文件不是模块时，只有 await 上下文中才合法的语句仍报原来的错误
  for source in ["await /re/.test(x);", "await { a: 1 };"] {
    let arena = Bump::new();
    let error = parse_with_options(source, &arena, script(ts)).unwrap_err();
    assert!(error.kind.is_syntax_error(), "{source}: {error:?}");
  }
}

/// 只重新解析含名称 `await` 的语句。重新解析的语句吞并了下一条时，tsc 继续到下一段的终点，没有下一段
/// 就到文件末尾（`reparseTopLevelAwait` 的内层循环），其间的函数表达式名与嵌套枚举名不能是 `await`。
#[test]
fn typescript_await_reparse_ranges() {
  let kind = ParseErrorKind::ReservedWordAsIdentifier;
  assert_accepts_in_modules("await(1); { enum await {} }");
  assert_accepts_in_modules("{ enum await {} } await\nx; y;");
  // 相邻的两条合为一段，终点对齐
  assert_accepts_in_modules("await\nawait(x); (function await() {});");
  for source in [
    "await\nx; (function await() {});",
    "await\nx; (function await() {}); await(1); (function await() {});",
    "await\nx; { enum await {} }",
  ] {
    for (source, options) in [
      (source.to_owned(), module(Language::TypeScript)),
      (
        format!("{source} export {{}};"),
        script(Language::TypeScript),
      ),
    ] {
      let arena = Bump::new();
      let error = parse_with_options(&source, &arena, options).unwrap_err();
      let offset = source.match_indices("await").nth(1).unwrap().0;
      assert_eq!(
        (error.offset as usize, error.kind),
        (offset, kind),
        "{source}"
      );
    }
  }
}

/// 箭头函数的参数名、简写属性与计算属性名中的 `await` 不使语句重新解析（parser.go
/// `parseBindingIdentifier`、`parsePropertyName` 恢复 `statementHasAwaitIdentifier`）；非 async 箭头函数
/// 的参数总在 `[~Await]` 中（`parseParametersWorker`）。
#[test]
fn typescript_await_names_that_do_not_reparse() {
  for source in [
    "(await) => 1;",
    "(await: any) => 1;",
    "(...await) => 1;",
    "({ await }) => 1;",
    "([await]) => 1;",
    "(a = await(1)) => 1;",
    "(<T>(await) => 1);",
    "f((await) => 1, function await() {});",
    "f(({ await }) => 1, function await() {});",
    "interface I { m(await: any): void }",
    "class C { [await: string]: any }",
    "class C { x: await; }",
    // 重新解析的语句中，箭头函数的参数仍在 `[~Await]` 中
    "f(await(1), (a, await) => 1);",
    "f(await(1), ({ await }) => 1);",
    "f(await(1), <T,>(await: T) => 1);",
    "f(await(1), { [await(1)]: 1 });",
  ] {
    assert_accepts_in_modules(source);
  }
  let ts = Language::TypeScript;
  let kind = ParseErrorKind::ReservedWordAsIdentifier;
  for source in ["({ await }); export {};", "({ [await]: 1 }); export {};"] {
    assert_rejects(source, "await", kind, script(ts));
  }
  // 默认值中的引用使整条语句重新解析
  let source = "f((a = await) => 1, function await() {}); export {};";
  assert_rejects(source, "await() {}", kind, script(ts));
}

/// 重新解析至多两遍，不留下前一遍的节点与声明；嵌套的括号每处至多失败一次。
#[test]
fn typescript_await_reparse_is_linear_and_clean() {
  let ts = script(Language::TypeScript);
  let arena = Bump::new();
  let reparsed = parse_with_options("let a = await(x); export { a };", &arena, ts).unwrap();
  let direct = parse_with_options(
    "let a = await(x); export { a };",
    &arena,
    module(Language::TypeScript),
  )
  .unwrap();
  assert_eq!(reparsed.node_data(), direct.node_data());

  let long = "await(x); await [z];\n";
  assert_accepts(&format!("{}export {{}};", long.repeat(20_000)), ts);
  let nested = format!("await{}x{}; export {{}};", "(".repeat(200), ")".repeat(200));
  assert_accepts(&nested, ts);
  let arrows = format!(
    "await({}await{}); export {{}};",
    "((a, await) => ".repeat(60),
    ")".repeat(60)
  );
  assert_accepts(&arrows, ts);
}

/// 函数表达式的名称 `await`。ES2026 §15.2 FunctionExpression 的名称是
/// `BindingIdentifier[~Yield, ~Await]`，JavaScript Script 中合法；tsc parser.go
/// `parseFunctionExpression` 沿用外层的 await 上下文，binder.go `checkContextualIdentifier` 报 TS1359
/// （parser.asyncGenerators.*.es2018.ts 的 nestedFunctionExpressionNamedAwaitIsError.ts、
/// classStaticBlock22.ts）。
#[test]
fn function_expressions_named_await() {
  use ParseErrorKind::{AwaitInParameters, ReservedWordAsIdentifier};
  let ts = script(Language::TypeScript);
  for (source, kind) in [
    (
      "async function f() { (function await() {}); }",
      ReservedWordAsIdentifier,
    ),
    (
      "async function* f() { (function await() {}); }",
      ReservedWordAsIdentifier,
    ),
    (
      "async function f() { (function* await() {}); }",
      ReservedWordAsIdentifier,
    ),
    ("async () => function await() {};", ReservedWordAsIdentifier),
    (
      "async function f(a = function await() {}) {}",
      ReservedWordAsIdentifier,
    ),
    (
      "class C { static { (function await() {}); } }",
      ReservedWordAsIdentifier,
    ),
    // async 箭头函数的参数先按 cover grammar 解析，看到 `=>` 才确定
    ("async(a = function await() {}) => {};", AwaitInParameters),
  ] {
    assert_rejects(source, "await", kind, ts);
    assert_rejects(source, "await", kind, script(Language::Tsx));
    assert_accepts(source, script(Language::JavaScript));
  }
  assert_rejects(
    "async function f() { (function aw\\u0061it() {}); }",
    "aw\\u",
    ReservedWordAsIdentifier,
    ts,
  );
  for source in [
    "(function await() {});",
    "async(a = function await() {});",
    "async function f() { function g() { (function await() {}); } }",
    "async function f() { () => function await() {}; }",
  ] {
    assert_accepts(source, ts);
  }
  // 模块顶层：`parseBindingIdentifier` 恢复 `statementHasAwaitIdentifier`，`GetThisContainer` 停在函数
  // 表达式自身，所以合法，除非语句因其他名称重新解析。
  for source in ["(function await() {});", "x = function* await() {};"] {
    assert_accepts_everywhere(source);
  }
  assert_rejects_in_modules(
    "(function await() {}, await(1));",
    "await",
    ReservedWordAsIdentifier,
  );
  assert_rejects_in_modules(
    "(async function await() {});",
    "await",
    ReservedWordAsIdentifier,
  );
  assert_accepts("function g() { (function await() {}); } export {};", ts);
}

/// 带注解的 async 箭头参数中的解构简写 `await`：parser.go `parseParametersWorker` 在 await 上下文中
/// 解析 async 函数的参数，binder.go `checkContextualIdentifier` 报 TS1359。
#[test]
fn async_arrow_shorthand_parameters_named_await() {
  let ts = script(Language::TypeScript);
  let arena = Bump::new();
  for source in [
    "async ({ await }: any) => 1;",
    "async <T>({ await }: any) => 1;",
    "async ({ await }) => 1;",
  ] {
    let error = parse_with_options(source, &arena, ts).unwrap_err();
    assert!(error.kind.is_syntax_error(), "{source}: {error:?}");
  }
  assert_accepts("({ await }: any) => 1;", ts);
}

/// 以 `await` 开头的操作数不能直接作 `**` 的左操作数，不论 `await` 是名称还是 AwaitExpression：parser.go
/// `isUpdateExpression` 对它总返回假，`reportInvalidExponentiationLeftOperand` 报 TS17006。JavaScript 的
/// `[~Await]` 中它是标识符，合法（ES2026 §13.6 ExponentiationExpression）。
#[test]
fn typescript_await_names_before_exponentiation() {
  let kind = ParseErrorKind::UnaryBeforeExponentiation;
  for source in [
    "await(1) ** 2;",
    "await ** 2;",
    "await[0] ** 2;",
    "await++ ** 2;",
    "2 ** await(1) ** 2;",
    "function f() { await(1) ** 2; }",
  ] {
    let offset = source.rfind("**").unwrap();
    let ts = script(Language::TypeScript);
    assert_error_with_options(ts, source, offset, kind);
    assert_accepts(source, script(Language::JavaScript));
  }
  for (source, options) in [
    (
      "namespace N { await(1) ** 2; }",
      script(Language::TypeScript),
    ),
    ("await(1) ** 2; export {};", script(Language::TypeScript)),
    ("await(1) ** 2;", module(Language::TypeScript)),
  ] {
    assert_rejects(source, "** 2", kind, options);
  }
  for source in [
    "2 ** await(1);",
    "(await(1)) ** 2;",
    // `as` 之后只看 AwaitExpression，这里的 `await` 是名称
    "await(1) as any ** 2;",
  ] {
    assert_accepts(source, script(Language::TypeScript));
  }
}

/// 模块中因重新解析的范围而不合法的 `await`，都要求名称就叫 `await`。预期与 TypeScript 7.1.2 的 `tsc`
/// 输出逐条核对。
#[test]
fn typescript_await_names_follow_reparsed_statements() {
  let reserved = ParseErrorKind::ReservedWordAsIdentifier;
  for (source, needle) in [
    // TS1262：parser.go `parsePropertyName` 恢复 `statementHasAwaitIdentifier`，不重新解析语句，其中的
    // `await` 仍是名称，由 binder 报告。ES2026 中它是 AwaitExpression，JavaScript 接受。
    ("({ [await(1)]: 1 });", "await"),
    ("({ [await(1)]: a } = b);", "await"),
    ("let { [await(1)]: a } = b;", "await"),
    ("class A { [await(1)]() {} }", "await"),
    // 类型字面量的计算属性名同样在模块顶层
    ("var v: { [await]: any };", "await"),
    ("type X = () => { [await]: any };", "await"),
  ] {
    assert_rejects_in_modules(source, needle, reserved);
  }
  // TS1109：在 await 上下文中 `isIndexSignature` 不接受 `await`，按计算属性名解析。
  for source in [
    "f(await(1), class { [await: string]: any });",
    "class A extends f(await(1)) { [await: string]: any }",
    "export class A { [await: string]: any }",
    "export declare class A { [await: string]: any }",
    "async function f() { class A { [await: string]: any } }",
    // 装饰器在 `export` 之后的 `declare class` 与 `export declare class` 相同
    "export @d declare class A { [await]: any }",
    "@d export declare class A { [await]: any }",
  ] {
    let needle = if source.contains("await:") {
      ": string"
    } else {
      "]: any"
    };
    assert_rejects_in_modules(source, needle, ParseErrorKind::ExpectedExpression);
  }
  // TS1359：箭头函数的类型注解中的 `await` 使整条语句重新解析，函数表达式名随之不合法。
  for source in [
    "f((a: await) => 1, function await() {});",
    "f((a?: await) => 1, function await() {});",
    "f((a): await => 1, function await() {});",
    "f((b, a: await) => 1, function await() {});",
    "f((a = 1 as await) => 1, function await() {});",
    "f(async (a: await) => 1, function await() {});",
    "let f = (a: await) => 1, g = function await() {};",
  ] {
    let arena = Bump::new();
    let detected = format!("{source} export {{}};");
    let error = parse_with_options(&detected, &arena, script(Language::TypeScript)).unwrap_err();
    let offset = source.find("function await").unwrap() + "function ".len();
    assert_eq!(
      (error.offset as usize, &error.kind),
      (offset, &reserved),
      "{source}"
    );
  }
  // TS1003、TS1359：第一条语句在 `[~Await]` 中缺少 `;` 或 `)`，tsc 的错误恢复在那里结束它，重新解析因此越过
  // 它，延伸到文件末尾。
  for source in [
    "await { a: 1 }; { enum await {} }",
    "await { a: 1 }; enum await {}",
    "await { a: await(1) }; enum await {}",
    "if (a) await { a: 1 }; enum await {}",
    "(await { a: 1 }); enum await {}",
    "for (const a of await { a: 1 }) {} enum await {}",
    "await !x; enum await {}",
    "await { a: 1 }; (function await() {});",
  ] {
    let arena = Bump::new();
    let result = parse_with_options(source, &arena, module(Language::TypeScript));
    let error = result.expect_err(source);
    assert!(error.kind.is_syntax_error(), "{source}: {error}");
    let detected = format!("{source} export {{}};");
    let result = parse_with_options(&detected, &arena, script(Language::TypeScript));
    assert!(result.is_err(), "{detected}");
  }
  for source in [
    "enum await {}",
    "namespace await {}",
    "f(await(1)); enum await {}",
    "f(await { a: 1 }); enum await {}",
    "[await { a: 1 }]; enum await {}",
    "{ await { a: 1 } } enum await {}",
    "var x = await { a: 1 }; enum await {}",
    "await /a/; enum await {}",
    "await { a: 1 }; { enum b {} }",
    "await { a: await(1) }\nenum await {}",
    "f((a: await) => 1);",
    "f(await(1), (a): await => 1);",
    "f(await(1), async (a: await) => 1);",
    "class A { [await: string]: any }",
    "namespace N { export class A { [await: string]: any } }",
    "declare class A { [await: string]: any }",
    "interface I { [await: string]: any }",
    "f({} as { [await: string]: any }, await(1));",
    // 属性名中函数与箭头函数里的 `await` 不在顶层
    "({ [f(() => await(1))]: 1 });",
    "({ [x => await(1)]: 1 });",
    "({ [(a, await) => await(1)]: 1 });",
  ] {
    let arena = Bump::new();
    let detected = format!("{source}\nexport {{}};");
    for (source, options) in [
      (source, module(Language::TypeScript)),
      (&detected, script(Language::TypeScript)),
    ] {
      let result = parse_with_options(source, &arena, options);
      assert!(result.is_ok(), "{source}: {:?}", result.err());
    }
  }
  // parser.go `parsePropertyName` 恢复标志，所以语法错误不会因重新解析而消失
  let source = "f({ [await /a/]: 1 });";
  assert_rejects_in_modules(source, "]: 1", ParseErrorKind::ExpectedExpression);
  assert_accepts(source, module(Language::JavaScript));
}

/// await 上下文中 `(public await` 不开始箭头函数：parser.go `nextIsParenthesizedArrowFunctionExpression` 在
/// 修饰符之后要求标识符（TS1005）。多个修饰符、后续参数与泛型箭头函数没有这个限制。
#[test]
fn typescript_modified_await_parameters() {
  for source in [
    "async (a = (public await) => 1) => 1;",
    "async (a = (private await, b) => 1) => 1;",
    "async (a = (public await = 1) => 1) => 1;",
    "async function f() { (public await) => 1; }",
  ] {
    for options in [script(Language::TypeScript), module(Language::TypeScript)] {
      let arena = Bump::new();
      let error = parse_with_options(source, &arena, options).expect_err(source);
      assert!(error.kind.is_syntax_error(), "{source}: {error}");
    }
  }
  for source in [
    "(public await) => 1;",
    "async (a = (public readonly await) => 1) => 1;",
    "async (a = (b, public await) => 1) => 1;",
    "async (a = <T>(public await) => 1) => 1;",
    "async (a = (public b, await) => 1) => 1;",
  ] {
    assert_accepts_everywhere(source);
  }
}

/// 模块中与 tsc 不一致的写法，固定现状；改正后把用例移到相应的测试。tsc 的结论与 TypeScript 7.1.2 的
/// 输出核对过，都要求名称就叫 `await`，在实际代码中几乎不会出现。
#[test]
fn typescript_known_await_differences() {
  // TS1003：错误恢复在模板与实参列表之后的括号中结束语句，这里没有识别，重新解析没有延伸到第二条。
  for source in [
    "`${await { a: 1 }}`; enum await {}",
    "f(await { a: 1 }), (await { b: 1 }); enum await {}",
  ] {
    assert_accepts(source, module(Language::TypeScript));
  }
}

/// async 函数与 async 箭头函数的参数中，嵌套的非 async 箭头函数可以用 `await` 作参数名：parser.go
/// `parseParametersWorker` 按箭头函数自身是否为 async 设置 await 上下文。ES2026 §15.3 的
/// ArrowParameters 沿用外层的 `[Await]`，JavaScript 中是错误。预期与 TypeScript 7.1.2 的 `tsc` 输出
/// 逐条核对。
#[test]
fn typescript_await_names_in_nested_arrow_parameters() {
  for source in [
    "async (a = (b, await) => 1) => 1;",
    "async (a = (...await) => 1) => 1;",
    "async (a = ({ await }) => 1) => 1;",
    "async (a = ([await]) => 1) => 1;",
    "async (a = (b, await = 1) => 1) => 1;",
    "async (a = (b, c = await) => 1) => 1;",
    "async (a = (b, c = await(1)) => 1) => 1;",
    "async (a = (b, c = (await) => 1) => 1) => 1;",
    "async (a = (b, await) => await) => 1;",
    "async (a = [(b, await) => 1]) => 1;",
    "async (a = (b, aw\\u0061it) => 1) => 1;",
    "f(await(1), async (a = (b, await) => 1) => 1);",
    "function g() { async (a = (b, await) => 1) => 1; }",
    "async function f(a = (b, await) => 1) {}",
    "async function f(a = (...await) => 1) {}",
    "async function f() { async (a = (b, await) => 1) => 1; }",
    "class C { async m(a = (b, await) => 1) {} }",
  ] {
    assert_accepts_everywhere(source);
    let arena = Bump::new();
    let error = parse_with_options(source, &arena, script(Language::JavaScript)).unwrap_err();
    assert!(error.kind.is_syntax_error(), "{source:?}: {error:?}");
  }
  for source in [
    "async (a = (b, await: any) => 1) => 1;",
    "async (a = (b, await): any => 1) => 1;",
    // 泛型箭头函数的 `(` 之后可以就是 `await`
    "async (a = <T>(await) => 1) => 1;",
    "f(await(1), async (a = <T>(await) => 1) => 1);",
    "async <T>(a = (b, await) => 1) => 1;",
    "async function f(a = <T>(await) => 1) {}",
  ] {
    assert_accepts_everywhere(source);
  }
  // `(` 之后就是 `await` 时，tsc 在 await 上下文中判定不是箭头函数；AwaitExpression、async 箭头函数与
  // 没有成为箭头函数的括号中的 `await` 仍是错误，已通过的嵌套箭头函数不影响其他位置。
  for source in [
    "async (a = (await) => 1) => 1;",
    "async (a = (await, b) => 1) => 1;",
    "async (a = (await = 1) => 1) => 1;",
    "async (a = await => 1) => 1;",
    "async (a = (b, c = await 1) => 1) => 1;",
    "async (a = (b, await) => await 1) => 1;",
    "async (a = <T>(b, c = await 1) => 1) => 1;",
    "async (a = async (b, await) => 1) => 1;",
    "async (a = (b, await)) => 1;",
    "async (a = (b, (await) => 1)) => 1;",
    "async (a = (b, await) => 1, await) => 1;",
    "async (a = (b, await) => 1, c = await) => 1;",
    "async (await, a = (b, await) => 1) => 1;",
    "async function f(a = (await) => 1) {}",
    "async function f(a = (b, c = await 1) => 1) {}",
  ] {
    for language in BOTH {
      let arena = Bump::new();
      if source.contains("<T>") && language == Language::JavaScript {
        continue;
      }
      let error = parse_with_options(source, &arena, script(language)).unwrap_err();
      assert!(error.kind.is_syntax_error(), "{source:?}: {error:?}");
    }
  }
}
