//! 可选链：ES2026 §13.3 OptionalExpression、OptionalChain，§13.3.1.1 的早期错误（带标签模板），
//! §8.6.4 AssignmentTargetType（OptionalExpression 为 invalid），§13.5.1.1（严格代码中
//! `delete a?.#x`）。整条链由 ChainExpression 包住，其中以 `?.` 开头的一环 `optional` 为真。
//!
//! TypeScript main（核对时为 `872ef782e0cc633089c1b13c3aee0e574ee82b59`）：
//! - `tsc/internal/parser/parser.go` 的 `parseMemberExpressionRest`、`parseCallExpressionRest` 与
//!   `parsePropertyAccessExpressionRest`：可选链中的私有名称报 TS18030，`?.` 之后不是名称、`[`、
//!   `(`、模板或类型实参时报 TS1003（`?.#x` 也走这里）。
//! - `tsc/internal/checker/grammarchecks.go` 的 `checkGrammarTaggedTemplateChain`：TS1358。
//! - 赋值、更新、for-in/of 与解构目标是可选链时，checker 的 `checkReferenceExpression` 用 `c.error`
//!   报普通诊断（TS2779 等），TypeScript 模式接受。

use super::expressions::{assert_error_with_options, assert_shapes_with_options};
use crate::{Language, ParseErrorKind, ParseOptions, SourceType, TokenKind, parse_with_options};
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

/// `source` 在 `needle` 最后一次出现处报 `kind`。
fn assert_rejects(source: &str, needle: &str, kind: ParseErrorKind, options: ParseOptions) {
  let arena = Bump::new();
  let Err(error) = parse_with_options(source, &arena, options) else {
    panic!("expected an error for {source:?} with {options:?}");
  };
  assert_eq!(
    (error.offset as usize, error.kind),
    (at_last(source, needle), kind),
    "{source:?} with {options:?}"
  );
}

#[test]
fn parses_optional_chains() {
  // ES2026 §13.3 OptionalChain。
  for language in BOTH {
    assert_shapes_with_options(
      &[
        // OptionalChain 的三种开头：`?. IdentifierName`、`?. [ Expression ]`、`?. Arguments`。
        ("a?.b", "(chain (?. a b))"),
        ("a?.[b]", "(chain (?[] a b))"),
        ("a?.(b, c)", "(chain (?call a b c))"),
        ("a?.()", "(chain (?call a))"),
        // IdentifierName 可以是保留字。
        ("a?.if", "(chain (?. a if))"),
        // `OptionalChain . IdentifierName`、`OptionalChain [ … ]`、`OptionalChain Arguments`：
        // 之后的普通后缀仍属于同一条链。
        ("a?.b.c", "(chain (. (?. a b) c))"),
        ("a?.b[c](d)", "(chain (call ([] (?. a b) c) d))"),
        ("a?.b?.[c]?.(d)", "(chain (?call (?[] (?. a b) c) d))"),
        // OptionalExpression 的左侧可以是 MemberExpression 或 CallExpression。
        ("a.b?.()", "(chain (?call (. a b)))"),
        ("f()?.x", "(chain (?. (call f) x))"),
        ("new a()?.b", "(chain (?. (new a) b))"),
        ("this?.x", "(chain (?. this x))"),
        // `async` 之后是 `?.` 时不是 async 箭头函数的开头。
        ("async?.(x)", "(chain (?call async x))"),
        // 链在括号与运算符处结束。
        ("(a?.b).c", "(. (group (chain (?. a b))) c)"),
        ("(a?.b)()", "(call (group (chain (?. a b))))"),
        ("a?.b + c?.d", "(+ (chain (?. a b)) (chain (?. c d)))"),
        ("!a?.b", "(! (chain (?. a b)))"),
        // `?.` 之后紧跟数字时不是 `?.`（§12.8 `[lookahead ∉ DecimalDigit]`），是条件运算。
        ("a?.5:1", "(? a 0.5 1)"),
        // 实参与计算成员在 `[+In]` 中解析。
        ("a?.[b in c]", "(chain (?[] a (in b c)))"),
      ],
      script(language),
    );
    for source in [
      // `.` 前换行不插入分号；`++` 前换行则插入。
      "a?.b\n.c;",
      "a?.b\n++c;",
      "function f() { return new.target?.x; }",
      // ClassHeritage 是 LeftHandSideExpression，含 OptionalExpression。
      "class A extends a?.b {}",
      "(a?.b)`x`;",
      // 严格代码中 `delete` 一般的可选链合法。
      "'use strict'; delete a?.b; delete a?.[0];",
    ] {
      assert_accepts(source, script(language));
    }
  }
}

#[test]
fn optional_chains_cannot_be_tagged() {
  // ES2026 §13.3.1.1 EE#1：`?. TemplateLiteral` 与 `OptionalChain TemplateLiteral` 是早期错误，
  // 模板前有换行也一样（不按 ASI 拆成两条语句）。tsc 的 TS1358（`checkGrammarTaggedTemplateChain`）。
  for language in BOTH {
    for (source, needle) in [
      ("a?.`x`;", "`x"),
      ("a?.b`x`;", "`x"),
      ("a?.b`x${c}y`;", "`x"),
      ("a?.b\n`x`;", "`x"),
      ("a?.()`x`;", "`x"),
      ("a?.[0].b`x`;", "`x"),
    ] {
      assert_rejects(
        source,
        needle,
        ParseErrorKind::OptionalChainTemplate,
        script(language),
      );
    }
  }
}

#[test]
fn question_dot_needs_a_chain_element() {
  for language in BOTH {
    for source in ["a?.;", "a?.)"] {
      assert_rejects(
        source,
        &source[3..],
        ParseErrorKind::ExpectedPropertyName,
        script(language),
      );
    }
    // `super` 之后只能是实参、`.` 或 `[`（ES2026 §13.3.7；tsc 的 TS17011）。
    assert_rejects(
      "class A extends B { m() { super?.x; } }",
      "?.",
      ParseErrorKind::UnexpectedSuper,
      script(language),
    );
    // `new a?.b()`：见 `new_and_this`。
  }
  // JavaScript 中 `?.` 之后的 `<` 不开始类型实参。
  assert_rejects(
    "a?.<T>();",
    "<",
    ParseErrorKind::ExpectedPropertyName,
    script(Language::JavaScript),
  );
  // TypeScript：parser.go `parseCallExpressionRest` 在 `?.` 之后试探类型实参，得到时之后必须是实参
  // 列表；`?.` 之后的模板是 TS1358。
  let ts = script(Language::TypeScript);
  for (source, needle, kind) in [
    (
      "a?.<T>;",
      ";",
      ParseErrorKind::UnexpectedToken {
        expected: TokenKind::LParen,
        found: TokenKind::Semi,
      },
    ),
    ("a?.<T>`x`;", "`x`", ParseErrorKind::OptionalChainTemplate),
    (
      "a?.<T>.b;",
      ".b",
      ParseErrorKind::UnexpectedToken {
        expected: TokenKind::LParen,
        found: TokenKind::Dot,
      },
    ),
    ("a?.< b;", "<", ParseErrorKind::ExpectedPropertyName),
  ] {
    assert_rejects(source, needle, kind, ts);
  }
}

#[test]
fn typescript_type_arguments_in_optional_chains() {
  assert_shapes_with_options(
    &[
      ("a?.<T>()", "(chain (?call (<> a (ref T))))"),
      ("a?.<T>(b).c", "(chain (. (?call (<> a (ref T)) b) c))"),
      ("a?.b<T>()", "(chain (call (<> (?. a b) (ref T))))"),
      ("a?.b<T>", "(chain (<> (?. a b) (ref T)))"),
      ("a?.b<T>?.(c)", "(chain (?call (<> (?. a b) (ref T)) c))"),
    ],
    script(Language::TypeScript),
  );
  // 实例化表达式之后的属性访问（TS1477），位置是 `<`。
  for source in ["a?.b<T>.c;", "a?.b<T>?.c;"] {
    let kind = ParseErrorKind::InstantiationExpressionPropertyAccess;
    assert_rejects(source, "<", kind, script(Language::TypeScript));
  }
}

#[test]
fn optional_chains_are_not_assignment_targets() {
  // ES2026 §8.6.4：OptionalExpression 的 AssignmentTargetType 是 invalid；§13.15.1、§13.4.1、
  // §14.7.5.1 与 §13.15.5.1 据此拒绝赋值、更新、for-in/of 与解构目标。括号不改变取值。
  let js = script(Language::JavaScript);
  for (source, offset, kind) in [
    ("a?.b = 1", 0, ParseErrorKind::InvalidAssignmentTarget),
    ("a?.b += 1", 0, ParseErrorKind::InvalidAssignmentTarget),
    ("a?.b &&= 1", 0, ParseErrorKind::InvalidAssignmentTarget),
    ("(a?.b) = 1", 0, ParseErrorKind::InvalidAssignmentTarget),
    ("a?.b++", 4, ParseErrorKind::InvalidUpdateTarget),
    ("++a?.b", 0, ParseErrorKind::InvalidUpdateTarget),
    ("--a?.[0]", 0, ParseErrorKind::InvalidUpdateTarget),
    ("[a?.b] = c", 1, ParseErrorKind::InvalidDestructuringTarget),
    (
      "({ x: a?.b } = c)",
      6,
      ParseErrorKind::InvalidDestructuringTarget,
    ),
    (
      "({ ...a?.b } = c)",
      6,
      ParseErrorKind::InvalidDestructuringTarget,
    ),
  ] {
    assert_error_with_options(js, &format!("{source};"), offset, kind);
  }
  for source in ["for (a?.b in c);", "for (a?.b of c);"] {
    assert_rejects(source, "a?.b", ParseErrorKind::InvalidAssignmentTarget, js);
  }
  // TypeScript：checker 的 `checkReferenceExpression` 报普通诊断，接受。
  for source in [
    "a?.b = 1;",
    "a?.b++;",
    "++a?.b;",
    // `++eval?.x` 的操作数是可选链而不是 `eval`，不报 TS1100。
    "++eval?.x;",
    "(a?.b) = 1;",
    "for (a?.b in c);",
    "for (a?.b of c);",
    "[a?.b] = c;",
    "({ x: a?.b } = c);",
  ] {
    assert_accepts(source, script(Language::TypeScript));
  }
  // 箭头函数的参数不能是可选链（两种模式）。
  for language in BOTH {
    for source in ["(a?.b) => 1;", "async (a?.b) => 1;"] {
      assert_rejects(
        source,
        "a?.b",
        ParseErrorKind::InvalidArrowParameter,
        script(language),
      );
    }
  }
}

#[test]
fn optional_chains_with_private_names() {
  // JavaScript：ES2026 §13.3 的 `?. PrivateIdentifier` 与 `OptionalChain . PrivateIdentifier`。
  let js = script(Language::JavaScript);
  assert_accepts(
    "class C { #x; m(o) { o?.#x; o?.b.#x; o?.#x.y; o?.[0].#x; o?.#x(); } }",
    js,
  );
  // 私有名称同样要由外层 class 声明（§15.7.1 AllPrivateIdentifiersValid）。
  assert_rejects("a?.#x;", "#x", ParseErrorKind::PrivateNameOutsideClass, js);
  // §13.5.1.1 EE#1：严格代码中 `delete` 的操作数不能以私有名称结尾；class 体是严格代码。
  for source in [
    "class C { #x; m(o) { delete o?.#x; } }",
    "class C { #x; m(o) { delete o?.b.#x; } }",
    "class C { #x; m(o) { delete (o?.#x); } }",
  ] {
    assert_rejects(source, "o?.", ParseErrorKind::DeletePrivateName, js);
  }
  assert_accepts("class C { #x; m(o) { delete o?.#x.y; } }", js);

  // TypeScript：`?.#x` 报 TS1003，链中其余位置的私有名称报 TS18030。
  let ts = script(Language::TypeScript);
  for (source, kind) in [
    (
      "class C { #x; m(o) { o?.#x; } }",
      ParseErrorKind::ExpectedPropertyName,
    ),
    (
      "class C { #x; m(o) { o?.b.#x; } }",
      ParseErrorKind::PrivateNameInOptionalChain,
    ),
    (
      "class C { #x; m(o) { o?.[0].#x; } }",
      ParseErrorKind::PrivateNameInOptionalChain,
    ),
  ] {
    assert_rejects(source, "#x", kind, ts);
  }
  // 链之外的私有名称不受影响。
  assert_accepts("class C { #x; m(o) { (o?.b).#x; } }", ts);
}

#[test]
fn optional_chains_in_modules() {
  // Module 代码同样支持（严格代码）。
  for language in BOTH {
    assert_accepts(
      "a?.b?.[c]?.(d);",
      ParseOptions {
        language,
        source_type: SourceType::Module,
        ..ParseOptions::default()
      },
    );
  }
}
