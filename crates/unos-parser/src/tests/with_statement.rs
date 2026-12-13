//! `with` 语句：ES2026 §14.11 WithStatement 与 §14.11.1 的早期错误。
//!
//! 只有非严格 JavaScript Script 能生成 WithStatement：严格模式代码中是语法错误。TypeScript main
//! （`6327ae16673fe527482c24c37814a5b55162395d`）`tsc/internal/parser/parser.go` 的
//! `parseWithStatement` 照常解析，`tsc/internal/binder/binder.go` 的
//! `checkStrictModeWithStatement` 不判断严格性，总是对 `with` 报 TS1101。checker 的 TS2410
//! 是类型诊断，不计入。
//! Test262 用例见
//! https://github.com/tc39/test262/tree/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/statements/with

use crate::ast::{Ast, NodeData, NodeId, Span};
use crate::{Language, ParseErrorKind, ParseOptions, SourceType, parse_with_options};
use bumpalo::Bump;

fn script() -> ParseOptions {
  ParseOptions {
    language: Language::JavaScript,
    ..ParseOptions::default()
  }
}

fn module() -> ParseOptions {
  ParseOptions {
    source_type: SourceType::Module,
    ..script()
  }
}

fn typescript() -> ParseOptions {
  ParseOptions {
    language: Language::TypeScript,
    ..ParseOptions::default()
  }
}

/// 语句树的紧凑写法：`with` 写成 `with(对象原文) 体`，其余语句写种类和原文。
fn outline(ast: &Ast<'_, '_>, id: NodeId) -> String {
  let list = |range| {
    ast
      .children(range)
      .iter()
      .map(|&child| outline(ast, child))
      .collect::<Vec<_>>()
      .join(" ")
  };
  let source = |id| ast.source_text(ast.span(id));
  let text = source(id);
  match ast.data(id) {
    NodeData::Program { statements } => list(statements),
    NodeData::FunctionDeclaration { body, .. } => format!("function{{ {} }}", list(body)),
    NodeData::WithStatement { object, body } => {
      format!("with({}) {}", source(object), outline(ast, body))
    }
    NodeData::BlockStatement { body } if body.len == 0 => "{}".to_owned(),
    NodeData::BlockStatement { body } => format!("{{ {} }}", list(body)),
    NodeData::LabeledStatement { body, .. } => format!("label {}", outline(ast, body)),
    NodeData::WhileStatement { body, .. } => format!("while {}", outline(ast, body)),
    NodeData::BreakStatement { .. } => format!("break[{text}]"),
    NodeData::ContinueStatement { .. } => format!("continue[{text}]"),
    NodeData::ReturnStatement { .. } => format!("return[{text}]"),
    NodeData::ExpressionStatement { .. } => format!("expr[{text}]"),
    NodeData::VariableDeclaration { .. } => format!("decl[{text}]"),
    NodeData::EmptyStatement => "empty".to_owned(),
    other => panic!("unexpected statement {other:?}"),
  }
}

fn assert_outline(source: &str, expected: &str) {
  let arena = Bump::new();
  let ast = parse_with_options(source, &arena, script())
    .unwrap_or_else(|error| panic!("{source:?}: {error}"));
  assert_eq!(outline(&ast, ast.root()), expected, "{source:?}");
}

fn assert_error(source: &str, options: ParseOptions, offset: usize, kind: ParseErrorKind) {
  let arena = Bump::new();
  let error = parse_with_options(source, &arena, options)
    .expect_err(&format!("{options:?} {source:?} should be rejected"));
  assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
  assert_eq!(
    (error.offset as usize, error.kind),
    (offset, kind),
    "{options:?} {source:?}"
  );
}

/// `source` 中第一次出现 `needle` 的字节偏移。
fn at(source: &str, needle: &str) -> usize {
  source
    .find(needle)
    .unwrap_or_else(|| panic!("{needle:?} not in {source:?}"))
}

#[test]
fn parses_with_statements_in_sloppy_scripts() {
  // ES2026 §14.11：`with ( Expression ) Statement`，Expression 可以是逗号表达式，Statement
  // 可以是任意语句，包括另一个 `with`。
  for (source, expected) in [
    ("with (o) x;", "with(o) expr[x;]"),
    ("with (a, b) {}", "with(a, b) {}"),
    (
      "with (o.p) { x = 1; var y; }",
      "with(o.p) { expr[x = 1;] decl[var y;] }",
    ),
    ("with (o) with (p) ;", "with(o) with(p) empty"),
    ("with (o)\nx\n", "with(o) expr[x]"),
    (
      "function f() { with (o) return x; }",
      "function{ with(o) return[return x;] }",
    ),
  ] {
    assert_outline(source, expected);
  }
}

#[test]
fn with_statement_span_covers_keyword_through_body() {
  let source = " with (o) { x; } ";
  let arena = Bump::new();
  let ast = parse_with_options(source, &arena, script()).unwrap();
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    panic!("expected a program");
  };
  let &[statement] = ast.children(statements) else {
    panic!("expected one statement");
  };
  let NodeData::WithStatement { object, body } = ast.data(statement) else {
    panic!("expected a with statement");
  };
  assert_eq!(ast.span(statement), Span { start: 1, end: 16 });
  assert_eq!(ast.span(object), Span { start: 7, end: 8 });
  assert_eq!(ast.span(body), Span { start: 10, end: 16 });
}

#[test]
fn with_keeps_enclosing_loop_switch_and_label_context() {
  // `with` 不是循环也不是 `switch`（§14.8.1、§14.9.1 只看外层的 IterationStatement 与
  // SwitchStatement），也不跨越函数边界，所以外层上下文原样保留。
  for (source, expected) in [
    (
      "while (a) with (o) continue;",
      "while with(o) continue[continue;]",
    ),
    ("while (a) with (o) break;", "while with(o) break[break;]"),
    ("l: with (o) break l;", "label with(o) break[break l;]"),
    (
      "l: while (a) with (o) continue l;",
      "label while with(o) continue[continue l;]",
    ),
  ] {
    assert_outline(source, expected);
  }

  for (source, needle, kind) in [
    (
      "with (o) break;",
      "break",
      ParseErrorKind::BreakOutsideIteration,
    ),
    (
      "with (o) continue;",
      "continue",
      ParseErrorKind::ContinueOutsideIteration,
    ),
    // 标签标记的是 `with`，不是循环（§14.8.1 ContainsUndefinedContinueTarget）。
    (
      "while (a) l: with (o) continue l;",
      "continue",
      ParseErrorKind::UndefinedContinueTarget,
    ),
  ] {
    assert_error(source, script(), at(source, needle), kind);
  }
}

#[test]
fn rejects_with_in_strict_code() {
  // ES2026 §14.11.1 EE#1：严格模式代码中的 WithStatement 是语法错误；Module 总是严格模式代码
  // （§11.2.2）。TypeScript 由 binder 的 `checkStrictModeWithStatement` 报 TS1101。
  for options in [module(), typescript()] {
    for source in [
      "with (o) {}",
      "function f() { with (o) x; }",
      "while (a) with (o) ;",
      "l: with (o) ;",
      // 体有错误时仍先报告 `with` 本身。
      "with (o) )",
    ] {
      assert_error(
        source,
        options,
        at(source, "with"),
        ParseErrorKind::WithInStrictMode,
      );
    }
  }
}

#[test]
fn rejects_declarations_as_with_body() {
  // ES2026 §14.11 的体是 Statement，不含声明；§14.11.1 EE#2：IsLabelledFunction(Statement)
  // 为真时也是语法错误，Annex B.3.1 只放宽语句列表中的带标签函数，B.3.3 只放宽 `if` 子句。
  for (source, needle) in [
    ("with (o) function f() {}", "function"),
    ("with (o) function* g() {}", "function"),
    ("with (o) l: function f() {}", "function"),
    ("with (o) a: b: function f() {}", "function"),
    ("with (o) class C {}", "class"),
    ("with (o) const x = 1;", "const"),
  ] {
    assert_error(
      source,
      script(),
      at(source, needle),
      ParseErrorKind::DeclarationInStatementPosition,
    );
  }
}

#[test]
fn nested_with_statements_count_toward_nesting_depth() {
  let limited = ParseOptions {
    max_nesting_depth: 3,
    ..script()
  };
  let arena = Bump::new();
  // 每个 `with` 占一层，对象表达式在其内再占一层，与 `while`、`if` 相同。
  parse_with_options("with (o) with (p) ;", &arena, limited).unwrap();
  let source = "with (o) with (p) with (q) ;";
  let error = parse_with_options(source, &arena, limited).unwrap_err();
  assert_eq!(
    (error.offset as usize, error.kind),
    (
      at(source, "q)"),
      ParseErrorKind::NestingTooDeep { limit: 3 }
    )
  );

  // 远超默认上限的嵌套报告实现上限，不耗尽线程栈。
  let source = "with (o) ".repeat(100_000);
  let error = parse_with_options(&source, &arena, script()).unwrap_err();
  assert!(
    matches!(error.kind, ParseErrorKind::NestingTooDeep { .. }),
    "{error}"
  );
}
