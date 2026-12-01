//! 序言指令中的严格模式指令（ES2026 §11.2.1 Use Strict Directive、§11.2.2 Strict Mode Code）。
//!
//! JavaScript Script 的顶层与非严格的函数体以严格模式指令开头时，所在代码成为严格模式代码。
//! 函数代码包含函数名与参数（ES2026 §11.2 Function code），它们在指令之前已按非严格规则解析，
//! 须按严格规则追溯校验。TypeScript 与 Module 始终严格，指令不改变什么，见 `statements.rs`
//! 的 `directive_prologues`。
//!
//! 用例意图取自 Test262 `2e58f87d` 的 test/language/directive-prologue/ 与
//! test/language/statements/function/13.1-*-s.js 等，按最小形式手写。

use crate::{Language, ParseErrorKind, ParseOptions, parse_with_options};
use bumpalo::Bump;

fn js() -> ParseOptions {
  ParseOptions {
    language: Language::JavaScript,
    ..ParseOptions::default()
  }
}

fn assert_parses(source: &str) {
  let arena = Bump::new();
  if let Err(error) = parse_with_options(source, &arena, js()) {
    panic!("{source:?} should parse, got {error:?}");
  }
}

/// `source` 报 `kind`，位置是 `needle` 在源码中最后一次出现的起点。
fn assert_error(source: &str, needle: &str, kind: ParseErrorKind) {
  let arena = Bump::new();
  let error = parse_with_options(source, &arena, js()).expect_err(source);
  let offset = source.rfind(needle).expect(needle);
  assert_eq!((error.offset, error.kind), (offset, kind), "{source:?}");
}

fn reserved(name: &str) -> ParseErrorKind {
  ParseErrorKind::ReservedWordAsIdentifier {
    name: name.to_owned(),
  }
}

fn restricted(name: &str) -> ParseErrorKind {
  ParseErrorKind::RestrictedBindingIdentifier {
    name: name.to_owned(),
  }
}

#[test]
fn script_directive_makes_the_rest_strict() {
  // 指令可以用单引号或双引号，前面可以有其他指令，分号可以由 ASI 插入。
  for source in [
    "'use strict'; var static;",
    "\"use strict\"; var static;",
    "'a'; \"b\"\n'use strict'\nvar static;",
    "'use strict'; 'use strict'; var static;",
  ] {
    assert_error(source, "static", reserved("static"));
  }
  assert_error(
    "'use strict'; with (a) {}",
    "with",
    ParseErrorKind::WithInStrictMode,
  );
  assert_error("'use strict'; var yield;", "yield", reserved("yield"));
  // 不是指令的语句不切换严格模式（更多形式见 `statements.rs` 的 `directive_prologues`）。
  for source in [
    "f(); 'use strict'; var static;",
    "('use strict'); var static;",
    "'use\\u0020strict'; var static;",
    "{ 'use strict'; } var static;",
  ] {
    assert_parses(source);
  }
}

#[test]
fn function_directive_is_scoped_to_the_function() {
  assert_error(
    "function f() { 'use strict'; var static; }",
    "static",
    reserved("static"),
  );
  // 函数结束后恢复外层的非严格规则。
  assert_parses("function f() { 'use strict'; } var static; with (a) {}");
  assert_parses("var f = function () { 'use strict'; }; var static;");
  // 嵌套函数与箭头函数继承严格模式。
  for source in [
    "function f() { 'use strict'; var g = function () { var static; }; }",
    "function f() { 'use strict'; var g = () => { var static; }; }",
    "'use strict'; var g = function () { var static; };",
  ] {
    assert_error(source, "static", reserved("static"));
  }
  // 箭头函数、方法和函数表达式的函数体同样有序言指令。
  for source in [
    "var f = () => { 'use strict'; var static; };",
    "var o = { m() { 'use strict'; var static; } };",
    "var f = function () { 'use strict'; var static; };",
    "var f = async function () { 'use strict'; var static; };",
  ] {
    assert_error(source, "static", reserved("static"));
  }
}

#[test]
fn function_directive_rechecks_name_and_parameters() {
  // ES2026 §15.2.1：严格的函数名不能是 `eval`、`arguments`；严格的 FormalParameters 按
  // UniqueFormalParameters 查重；§13.1.1 的严格模式保留字也适用于函数名与参数。
  assert_error(
    "function eval() { 'use strict'; }",
    "eval",
    restricted("eval"),
  );
  assert_error(
    "(function arguments() { 'use strict'; });",
    "arguments",
    restricted("arguments"),
  );
  assert_error(
    "function static() { 'use strict'; }",
    "static",
    reserved("static"),
  );
  assert_error(
    "(function yield() { 'use strict'; });",
    "yield",
    reserved("yield"),
  );
  assert_error(
    "function f(a, let) { 'use strict'; }",
    "let",
    reserved("let"),
  );
  assert_error(
    "function f(eval) { 'use strict'; }",
    "eval",
    restricted("eval"),
  );
  assert_error(
    "var f = (arguments) => { 'use strict'; };",
    "arguments",
    restricted("arguments"),
  );
  assert_error(
    "var f = arguments => { 'use strict'; };",
    "arguments",
    restricted("arguments"),
  );
  assert_error(
    "var o = { m(eval) { 'use strict'; } };",
    "eval",
    restricted("eval"),
  );
  // 转义拼写按解码值校验。
  assert_error(
    "function f(\\u0065val) { 'use strict'; }",
    "\\u0065val",
    restricted("eval"),
  );
  // 重名报第二个同名参数；在函数体其余部分之前报告。
  assert_error(
    "function f(a, b, a) { 'use strict'; var static; }",
    "a)",
    ParseErrorKind::DuplicateParameter {
      name: "a".to_owned(),
    },
  );
  // 函数名在参数之前检查。
  assert_error(
    "function eval(eval) { 'use strict'; }",
    "eval(",
    restricted("eval"),
  );
  // 没有指令时这些名称都合法；指令之后才出现的名称也照常校验。
  for source in [
    "function eval(static, a, a) {}",
    "function f(a, b) { 'use strict'; }",
    "(function f(implements) { 'not strict'; });",
  ] {
    assert_parses(source);
  }
}
