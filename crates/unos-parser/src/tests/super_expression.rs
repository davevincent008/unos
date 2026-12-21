//! `super`：ES2026 §13.3.7 SuperProperty 与 SuperCall，及其出现位置的早期错误（§15.2.1、
//! §15.7.1、§13.2.5.1 的 HasDirectSuper，§16.1.1、§16.2.1 的 Contains super）。TypeScript main
//! （核对时为 `a2287367`）`tsc/internal/parser/parser.go` 的 `parseSuperExpression` 只要求 `super`
//! 之后是 `(`、`.` 或 `[`（TS17011）；出现位置由 checker 的 `checkSuperExpression` 报普通诊断
//! （TS2335、TS2337、TS2660），TypeScript 模式接受。

use super::expressions::assert_shapes_with_options;
use crate::{Language, ParseErrorKind, ParseOptions, SourceType, parse_with_options};
use bumpalo::Bump;

const BOTH: [Language; 2] = [Language::JavaScript, Language::TypeScript];

fn script(language: Language) -> ParseOptions {
  ParseOptions {
    language,
    ..ParseOptions::default()
  }
}

/// `source` 中最后一次出现 `needle` 的字节偏移。
fn at_last(source: &str, needle: &str) -> usize {
  source
    .rfind(needle)
    .unwrap_or_else(|| panic!("{needle:?} not in {source:?}"))
}

fn assert_accepts(source: &str, options: ParseOptions) {
  let arena = Bump::new();
  if let Err(error) = parse_with_options(source, &arena, options) {
    panic!("{source:?} with {options:?}: {error}");
  }
}

/// `source` 在最后一个 `super` 处报 `kind`。
fn assert_rejects_super(source: &str, kind: ParseErrorKind, options: ParseOptions) {
  let arena = Bump::new();
  let Err(error) = parse_with_options(source, &arena, options) else {
    panic!("expected an error for {source:?} with {options:?}");
  };
  assert_eq!(
    (error.offset as usize, error.kind),
    (at_last(source, "super"), kind),
    "{source:?} with {options:?}"
  );
}

#[test]
fn super_properties_and_calls() {
  // ES2026 §13.3 SuperCall（`super(a, ...b)`）与 §13.3 SuperProperty（`super.x`、`super[y]`）。
  for language in BOTH {
    assert_shapes_with_options(
      &[
        (
          "class extends B { constructor() { super(a, ...b); } }",
          "(class (extends B) (constructor constructor (function () {1})))",
        ),
        (
          "{ m() { return super.x + super[y](); } }",
          "{(method m (function () {1}))}",
        ),
      ],
      script(language),
    );
  }
  for language in BOTH {
    for source in [
      // SuperProperty：对象与 class 的方法、访问器、static 方法，以及方法中的箭头函数。
      "({ m() { super.x; }, get a() { return super['a']; }, set a(v) { super.a = v; } });",
      "({ async *m() { yield super.x; }, n: function () {}, o() { return () => super.p; } });",
      "class C { m() { super.x(); } static n() { return super.n; } get [a]() { return delete super.a; } }",
      // 字段初始值按方法求值，可以使用 SuperProperty（§15.7.1 只限制 SuperCall）。
      "class C { x = super.x; static y = () => super.y; }",
      // SuperCall：派生类的 constructor，含其中的箭头函数与参数默认值。
      "class C extends B { constructor(a = super()) { (() => super())(); } }",
      "(class extends null { constructor() { super(); } });",
      // `new super.x()`：MemberExpression 可以是 SuperProperty。
      "class C { m() { return new super.x(); } }",
      // 嵌套 class 的 `extends` 子句与计算属性名属于外层方法（§15.7.2 ComputedPropertyContains）。
      "class C extends B { m() { return class extends super.m {}; } }",
      "class C extends B { constructor() { super(); class D { [super.x]() {} } } }",
    ] {
      assert_accepts(source, script(language));
    }
  }
}

#[test]
fn super_must_be_followed_by_arguments_or_a_member_access() {
  // ES2026 §13.3.7；tsc parser.go 的 `parseSuperExpression` 报 TS17011。`super?.x` 不是
  // OptionalExpression 的合法开头。
  for language in BOTH {
    for (source, needle) in [
      ("class C { m() { super; } }", ";"),
      ("class C { m() { return super?.x; } }", "?."),
      ("class C extends B { constructor() { super\n; } }", ";"),
    ] {
      let arena = Bump::new();
      let error = parse_with_options(source, &arena, script(language)).unwrap_err();
      assert_eq!(
        (error.offset as usize, error.kind),
        (at_last(source, needle), ParseErrorKind::UnexpectedSuper),
        "{language:?} {source:?}"
      );
    }
  }
  // JavaScript：`new MemberExpression Arguments` 的 MemberExpression 不能是单独的 `super`。
  // tsc 的 `parseNewExpressionOrNewDotTarget` 经 `parsePrimaryExpression` 把它读作关键字表达式，
  // 接受。
  for source in [
    "class C extends B { constructor() { new super(); } }",
    "class C extends B { constructor() { new super; } }",
  ] {
    assert_rejects_super(
      source,
      ParseErrorKind::UnexpectedSuper,
      script(Language::JavaScript),
    );
    assert_accepts(source, script(Language::TypeScript));
  }
  // TypeScript：parser.go `parseSuperExpression` 试探类型实参，得到时报 TS2754（位置是 `<`）；
  // 之后是模板时只报 TS17011（位置是模板）；不是类型实参时 `super` 之后是 `<`，报 TS17011。
  for (body, needle, kind) in [
    ("super<T>();", "<", ParseErrorKind::SuperTypeArguments),
    ("super<T>.x;", "<", ParseErrorKind::SuperTypeArguments),
    ("super<T>`x`;", "`x`", ParseErrorKind::UnexpectedSuper),
    ("super < x;", "<", ParseErrorKind::UnexpectedSuper),
  ] {
    let source = format!("class C extends B {{ constructor() {{ {body} }} }}");
    let arena = Bump::new();
    let error = parse_with_options(&source, &arena, script(Language::TypeScript)).unwrap_err();
    assert_eq!(
      (error.offset as usize, error.kind),
      (at_last(&source, needle), kind),
      "{source:?}"
    );
  }
}

#[test]
fn super_property_outside_methods() {
  // ES2026 §15.2.1（普通函数）、§16.1.1、§16.2.1（Script、Module 顶层）：Contains SuperProperty
  // 不进入方法，但进入箭头函数。Test262 `2e58f87d` 的 test/language/expressions/super/
  // 与 test/language/statements/class/syntax/early-errors/。
  for source_type in [SourceType::Script, SourceType::Module] {
    let js = ParseOptions {
      source_type,
      ..script(Language::JavaScript)
    };
    for source in [
      "super.x;",
      "var f = () => super[x];",
      "function f() { super.x; }",
      "function f(a = super.x) {}",
      "class C { m() { (function () { super.x; }); } }",
      "({ m: function () { super.x; } });",
      "class C extends super.x {}",
      "({ [super.x]: 1 });",
      "class C { [super.x]() {} }",
    ] {
      assert_rejects_super(source, ParseErrorKind::SuperPropertyNotAllowed, js);
      assert_accepts(
        source,
        ParseOptions {
          source_type,
          ..script(Language::TypeScript)
        },
      );
    }
  }
}

#[test]
fn super_call_outside_derived_constructors() {
  // ES2026 §15.7.1：没有 ClassHeritage 的 constructor、其他方法与 static 方法不能 HasDirectSuper；
  // §13.2.5.1 EE#1：对象字面量的方法同样不能；§15.7.1：字段初始值不能 Contains SuperCall。Test262
  // `2e58f87d` 的 test/language/statements/class/elements/syntax/early-errors/
  // grammar-ctor-super-no-heritage.js、grammar-special-meth-contains-super-*.js、
  // grammar-static-*-super.js 与 *-init-err-contains-super.js。
  let js = script(Language::JavaScript);
  for source in [
    "super();",
    "class C { constructor() { super(); } }",
    "class C extends B { m() { super(); } }",
    "class C extends B { static m() { super(); } }",
    "class C extends B { get a() { super(); } }",
    "class C extends B { *g() { super(); } }",
    "class C extends B { x = super(); }",
    "class C extends B { x = () => super(); }",
    "class C extends B { constructor() { (function () { super(); }); } }",
    "class C extends B { constructor() { class D { constructor() { super(); } } } }",
    "class C extends B { constructor() { ({ m() { super(); } }); } }",
    "({ m() { super(); } });",
    "var f = () => super();",
  ] {
    assert_rejects_super(source, ParseErrorKind::SuperCallNotAllowed, js);
    assert_accepts(source, script(Language::TypeScript));
  }
}
