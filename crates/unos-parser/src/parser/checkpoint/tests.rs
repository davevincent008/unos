//! 试探回溯的测试。
//!
//! 钩子 [`Speculation`] 在每个语句列表项前试探一次：`Discard` 试探整条语句后人为失败并回退，
//! `Keep` 保留试探结果。两者都要与不试探的解析得到逐字节相同的 AST（节点、Span、extras、
//! 两个字符串池与根节点）、token、注释和首个错误；回退发生在每一层语句列表中，`Scratch` 各栈此时都
//! 处在非零的中间状态。

use super::super::{
  CommentMode, Language, ParseError, ParseErrorKind, ParseOptions, Parser, SourceType,
};
use super::Speculation;
use bumpalo::Bump;

fn script() -> ParseOptions {
  ParseOptions::default().with_language(Language::JavaScript)
}

fn module() -> ParseOptions {
  script().with_source_type(SourceType::Module)
}

fn typescript() -> ParseOptions {
  ParseOptions::default().with_language(Language::TypeScript)
}

/// 一次解析的结果：AST 的完整调试输出（含 token）与注释，或首个错误；arena 用量与试探计数。
#[derive(Debug, PartialEq, Eq)]
struct Run {
  result: Result<String, ParseError>,
  arena_bytes: usize,
  attempts: usize,
  refused: usize,
}

fn run<const CHECK: bool>(source: &str, options: ParseOptions, mode: Speculation) -> Run {
  let arena = Bump::new();
  let options = options.with_comments(CommentMode::Collect);
  let mut parser = Parser::<CHECK, true>::new(source, &arena, options);
  parser.hooks.speculation = mode;
  let result = parser
    .advance()
    .and_then(|()| parser.program())
    .map_err(|failed| parser.failure.take(failed))
    .map(|()| format!("{:?} {:?}", parser.ast, parser.lexer.comments()));
  let (attempts, refused) = (parser.hooks.attempts, parser.hooks.refused);
  drop(parser);
  Run {
    result,
    arena_bytes: arena.allocated_bytes(),
    attempts,
    refused,
  }
}

/// 一条语料：源码与解析选项。
type Case = (&'static str, fn() -> ParseOptions);

/// 覆盖各类会写入 `Scratch` 与字符串池的语法：作用域与声明名、标签、私有名称、导出、
/// cover grammar 改写、转义标识符与字符串（含孤立代理项）、模板、正则、序言指令。
const VALID: &[Case] = &[
  (
    "var a = 1; let b = [a, ...c]; const { d, e: [f = 2] } = g;",
    script,
  ),
  (
    "function f(a, b = 1, ...c) { var x; { let y; } return a + b; } function g(a) { 'use strict'; }",
    script,
  ),
  (
    "[a, { b, c: [d] }] = e; ({ a = 1, ...b } = c); for ([x, y] of z) ;",
    script,
  ),
  (
    "const f = async (a, [b], { c }) => { await a; }; g((x) => x * 2);",
    script,
  ),
  (
    "class C extends B { #x = 1; static #y; static { let z; } get #g() { return this.#x; } m() { return #x in this && this.#y; } }",
    script,
  ),
  (
    "a: b: for (;;) { c: while (x) { if (y) continue a; break c; } } d: { break d; }",
    script,
  ),
  (
    "switch (a) { case 1: let b; break; default: { var c; } } try { t(); } catch ({ e, f }) { let g; } finally { h(); }",
    script,
  ),
  (
    r"var ab\u{63} = 'x\ny\u{1F600}' + '\uD800' + `a${b}A${`c${d}`}` + /[a-z]+\//giu;",
    script,
  ),
  (
    r"function g() { 'a\x41'; 'use strict'; function h() { var int = 1; } }",
    script,
  ),
  (
    "import a, { b as c, 'd e' as f } from 'm' with { type: 'json' }; export { a, c as 'g h' }; export default class {} export * as ns from 'n'; export const [x, y] = z;",
    module,
  ),
  (
    "label: { function* gen() { yield* other(); } async function af() { for await (const x of y) ; } }",
    module,
  ),
  (
    "interface I { a: string; b: number } let x = a!.b; function f(a) {}",
    typescript,
  ),
  (
    "x = a ? (b, [c]): T => d ? (e = `f${g}`): U => { let h; } : i : j; y = a ? (b) : c => d ? <T>(e): U => f : g;",
    typescript,
  ),
  (
    "/* a */ { // b\n /* c */ d; /* e */ } <!-- f\n--> g\nfunction h() { /* i */ return /* j */ k; /* l */ } // m",
    script,
  ),
  ("", script),
];

/// 首个错误出现在较深的嵌套中：`Scratch` 各栈在出错时停在中间状态。
const INVALID: &[Case] = &[
  (
    "function f() { { let a; class C { #x; m() { l: while (1) { let z; let z; } } } } }",
    script,
  ),
  ("class C { m() { this.#y; } }", script),
  ("class C { #x; #x; }", script),
  ("var a; export { a, b };", module),
  ("a: { a: ; }", script),
  ("function f(a, a) { 'use strict'; }", script),
  ("let [a, { b: a }] = c;", script),
  ("for (let x of y) { var x; }", script),
  ("({ a: 1 } = b);", script),
  ("var a = `${", script),
];

#[test]
fn speculation_round_trips_to_the_same_ast() {
  for &(source, options) in VALID.iter().chain(INVALID) {
    let options = options();
    let off = run::<true>(source, options, Speculation::Off);
    assert_eq!(off.attempts, 0);
    for mode in [Speculation::Discard, Speculation::Keep] {
      let speculated = run::<true>(source, options, mode);
      assert_eq!(speculated.result, off.result, "{mode:?} {source:?}");
      assert!(speculated.attempts > 0 || source.is_empty(), "{source:?}");
      // 试探写入的节点被截断后由正常解析复用同一段容量，arena 用量不变
      assert_eq!(
        speculated.arena_bytes, off.arena_bytes,
        "{mode:?} {source:?}"
      );
    }
    // 不做作用域检查的管线同样适用
    let staged = run::<false>(source, options, Speculation::Off);
    assert_eq!(
      run::<false>(source, options, Speculation::Discard).result,
      staged.result,
      "{source:?}"
    );
  }
  // 语料本身：正例必须解析成功，反例必须是语法错误
  for &(source, options) in VALID {
    let result = run::<true>(source, options(), Speculation::Off).result;
    assert!(result.is_ok(), "{source:?}: {result:?}");
  }
  for &(source, options) in INVALID {
    let result = run::<true>(source, options(), Speculation::Off).result;
    assert!(
      result
        .as_ref()
        .is_err_and(|error| error.kind.is_syntax_error()),
      "{source:?}: {result:?}"
    );
  }
}

#[test]
fn failed_speculation_restores_every_length() {
  // 试探在深处出错：出错路径不截断各栈，由回退统一恢复
  for &(source, options) in INVALID {
    let arena = Bump::new();
    let mut parser = Parser::<true, true>::new(source, &arena, options());
    parser.advance().unwrap();
    let before = parser.checkpoint();
    let result = parser.try_parse(|parser| parser.program());
    assert!(result.is_none(), "{source:?}");
    let after = parser.checkpoint();
    assert_eq!(after.cursor, before.cursor, "{source:?}");
    assert_eq!(after.ast, before.ast, "{source:?}");
    assert_eq!(parser.ast.tokens(), [], "{source:?}");
    assert_eq!(
      (after.list, after.names, after.labels),
      (before.list, before.names, before.labels),
      "{source:?}"
    );
    assert_eq!(after.declarations, before.declarations, "{source:?}");
    assert_eq!(after.private_names, before.private_names, "{source:?}");
    assert_eq!(
      after.state.current_token.span, before.state.current_token.span,
      "{source:?}"
    );
    // 回退后从头正常解析，得到与全新解析相同的错误
    let failed = parser.program().unwrap_err();
    assert_eq!(
      Err(parser.failure.take(failed)),
      run::<true>(source, options(), Speculation::Off).result,
      "{source:?}"
    );
  }
}

#[test]
fn successful_speculation_keeps_the_result() {
  let source = "a = 1; b;";
  let arena = Bump::new();
  let mut parser = Parser::<true, false>::new(source, &arena, script());
  parser.advance().unwrap();
  let expression = parser.try_parse(|parser| parser.expression()).unwrap();
  assert_eq!(parser.ast.span(expression).end, 5);
  assert_eq!(parser.state.current_token.span.start, 5);
}

#[test]
fn nested_speculation_rewinds_to_its_own_checkpoint() {
  let arena = Bump::new();
  let mut parser = Parser::<true, false>::new("a; b; c;", &arena, script());
  parser.advance().unwrap();
  let before = parser.checkpoint();
  let outer: Option<()> = parser.try_parse(|parser| {
    parser.expression()?;
    parser.advance()?;
    let middle = parser.checkpoint();
    let inner: Option<()> = parser.try_parse(|parser| {
      parser.expression()?;
      Err(parser.error(ParseErrorKind::ExpectedExpression))
    });
    // 内层失败只回到内层的起点，外层已解析的部分保留
    assert!(inner.is_none());
    assert_eq!(parser.checkpoint().cursor, middle.cursor);
    assert_eq!(parser.checkpoint().ast, middle.ast);
    let kept = parser.try_parse(|parser| parser.expression()).unwrap();
    assert_eq!(parser.ast.span(kept).start, 3);
    Err(parser.error(ParseErrorKind::ExpectedExpression))
  });
  assert!(outer.is_none());
  assert_eq!(parser.checkpoint().cursor, before.cursor);
  assert_eq!(parser.checkpoint().ast, before.ast);
}

#[test]
fn deep_nesting_does_not_multiply_speculation() {
  // 每层语句列表都试探时，若钩子允许嵌套，第 k 层会在外面每一层的试探里重跑一遍，共 2^depth 次。
  // 钩子只试探一层，实际次数与嵌套层数成正比。
  // `if (a) {` 每层计两级嵌套，100 层仍在默认上限 256 之内
  let depth = 100;
  for (open, close) in [("{", "}"), ("if (a) {", "}"), ("function f() {", "}")] {
    let source = format!("{}{}", open.repeat(depth), close.repeat(depth));
    let off = run::<true>(&source, script(), Speculation::Off);
    assert!(off.result.is_ok(), "{open}");

    // 每层各试探一次（在正常解析经过该层时），其中更深的层全部被拒绝
    let discard = run::<true>(&source, script(), Speculation::Discard);
    assert_eq!(discard.result, off.result, "{open}");
    assert_eq!(discard.attempts, depth, "{open}");
    assert_eq!(discard.refused, depth * (depth - 1) / 2, "{open}");

    // 最外层的试探成功并保留结果，内层不再试探
    let keep = run::<true>(&source, script(), Speculation::Keep);
    assert_eq!(keep.result, off.result, "{open}");
    assert_eq!((keep.attempts, keep.refused), (1, depth - 1), "{open}");
  }
}

#[test]
fn rewind_discards_errors_without_allocating() {
  // 失败路径的诊断是 `Copy` 值；回退前后 arena 不因试探增长
  let source = "let a; let a;";
  let arena = Bump::new();
  let mut parser = Parser::<true, false>::new(source, &arena, script());
  parser.advance().unwrap();
  let warmed = {
    // 先正常解析到出错，让各数组达到所需容量
    let checkpoint = parser.checkpoint();
    let failed = parser.program().unwrap_err();
    let error = parser.failure.take(failed);
    assert_eq!(error.kind, ParseErrorKind::Redeclaration);
    parser.rewind(checkpoint);
    arena.allocated_bytes()
  };
  for _ in 0..100 {
    assert!(parser.try_parse(|parser| parser.program()).is_none());
  }
  assert_eq!(arena.allocated_bytes(), warmed);
}

/// 用本地 Test262 检出（`target/test262`，获取方法见 `test262` 示例）做大语料核对：每个
/// `test/language` 与 `test/annexB` 用例按 Script 与 Module 各解析一次，试探回退后的结果须与
/// 不试探时逐字节相同。耗时较长，默认忽略：
/// `cargo test --release -p unos-parser --lib -- --ignored speculation_over_test262`
#[test]
#[ignore = "需要本地 Test262 检出，耗时较长"]
fn speculation_over_test262() {
  let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test262/test");
  assert!(root.is_dir(), "missing {}", root.display());
  let mut files = Vec::new();
  for suite in ["language", "annexB"] {
    collect(&root.join(suite), &mut files);
  }
  assert!(!files.is_empty());
  let mut compared = 0;
  for path in &files {
    let Ok(source) = std::fs::read_to_string(path) else {
      continue;
    };
    for options in [script(), module()] {
      let off = run::<true>(&source, options, Speculation::Off);
      let discard = run::<true>(&source, options, Speculation::Discard);
      assert_eq!(discard.result, off.result, "{}", path.display());
      assert_eq!(discard.arena_bytes, off.arena_bytes, "{}", path.display());
      compared += 1;
    }
  }
  eprintln!("compared {compared} parses");
}

fn collect(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
  let Ok(entries) = std::fs::read_dir(dir) else {
    return;
  };
  for entry in entries.flatten() {
    let path = entry.path();
    if path.is_dir() {
      collect(&path, out);
    } else if path.extension().is_some_and(|e| e == "js") {
      out.push(path);
    }
  }
}
