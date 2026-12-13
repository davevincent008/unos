//! 数组与对象字面量：ES2026 §13.2.4 ArrayLiteral、§13.2.5 ObjectLiteral（含 §13.2.5.1 早期
//! 错误）、§15.4 MethodDefinition 与 §13.3 ArgumentList 中的展开。
//!
//! TypeScript 行为核对自 microsoft/TypeScript main（`6327ae16673fe527482c24c37814a5b55162395d`
//! 之后的 `main`，见提交说明）：`tsc/internal/parser/parser.go` 的 `parseArrayLiteralExpression`、
//! `parseObjectLiteralElement`，`tsc/internal/checker/grammarchecks.go` 的
//! `checkGrammarObjectLiteralExpression`、`checkGrammarAccessor`。

use super::expressions::shape;
use crate::ast::{Ast, NodeData, NodeId, Span};
use crate::{
  Language, ParseError, ParseErrorKind, ParseOptions, SourceType, TokenKind, UnsupportedSyntax,
  parse_with_options,
};
use bumpalo::Bump;

pub(super) const BOTH: [Language; 2] = [Language::JavaScript, Language::TypeScript];

pub(super) fn options(language: Language) -> ParseOptions {
  ParseOptions {
    language,
    ..ParseOptions::default()
  }
}

pub(super) fn module(language: Language) -> ParseOptions {
  ParseOptions {
    language,
    source_type: SourceType::Module,
    ..ParseOptions::default()
  }
}

/// 第一条语句是表达式语句时返回它的表达式。
pub(super) fn statement_expression(ast: &Ast<'_, '_>) -> NodeId {
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    panic!("program expected");
  };
  let NodeData::ExpressionStatement { expression } = ast.data(ast.children(statements)[0]) else {
    panic!("expression statement expected");
  };
  expression
}

/// `source` 的第一条表达式语句的形状。
pub(super) fn expression_shape(source: &str, options: ParseOptions) -> String {
  let arena = Bump::new();
  let ast = parse_with_options(source, &arena, options)
    .unwrap_or_else(|error| panic!("{source:?} with {options:?}: {error}"));
  shape(&ast, statement_expression(&ast))
}

pub(super) fn assert_parses(source: &str, options: ParseOptions) {
  let arena = Bump::new();
  if let Err(error) = parse_with_options(source, &arena, options) {
    panic!("{source:?} with {options:?}: {error}");
  }
}

pub(super) fn parse_error(source: &str, options: ParseOptions) -> ParseError {
  let arena = Bump::new();
  let Err(error) = parse_with_options(source, &arena, options) else {
    panic!("accepted {source:?} with {options:?}");
  };
  error
}

/// 确定的语法错误：种类与位置。
pub(super) fn assert_syntax_error(
  source: &str,
  offset: usize,
  kind: ParseErrorKind,
  options: ParseOptions,
) {
  let error = parse_error(source, options);
  assert_eq!(
    (error.offset as usize, error.kind),
    (offset, kind),
    "{source:?} with {options:?}"
  );
}

pub(super) fn at(source: &str, needle: &str) -> usize {
  source
    .find(needle)
    .unwrap_or_else(|| panic!("{needle:?} not in {source:?}"))
}

pub(super) fn last(source: &str, needle: &str) -> usize {
  source
    .rfind(needle)
    .unwrap_or_else(|| panic!("{needle:?} not in {source:?}"))
}

#[test]
fn array_literals() {
  // ES2026 §13.2.4 Elision 产生空位，尾逗号不产生；§13.2.4 ElementList 的元素可以是
  // §13.2.4 SpreadElement。
  for language in BOTH {
    for (source, expected) in [
      ("[];", "[]"),
      ("[a];", "[a]"),
      ("[a,];", "[a]"),
      ("[,];", "[<hole>]"),
      ("[,,];", "[<hole> <hole>]"),
      ("[a,,b];", "[a <hole> b]"),
      ("[a,,];", "[a <hole>]"),
      ("[, a];", "[<hole> a]"),
      ("[...a, b, ...c];", "[(... a) b (... c)]"),
      ("[...a,];", "[(... a)]"),
      ("[a = 1, [b]];", "[(= a 1) [b]]"),
      ("[[], [[]]];", "[[] [[]]]"),
      ("[a, b][0];", "([] [a b] 0)"),
      ("[a].b;", "(. [a] b)"),
    ] {
      assert_eq!(
        expression_shape(source, options(language)),
        expected,
        "{source:?}"
      );
    }
  }
}

#[test]
fn array_literal_spans_and_holes() {
  let arena = Bump::new();
  let source = "[a,,b];";
  let ast = parse_with_options(source, &arena, options(Language::JavaScript)).unwrap();
  let array = statement_expression(&ast);
  assert_eq!(ast.span(array), Span::new(0, 6));
  let NodeData::ArrayExpression { elements } = ast.data(array) else {
    panic!("array expected");
  };
  let hole = ast.children(elements)[1];
  // 空位的 Span 为空，位于结束它的逗号
  assert_eq!(ast.span(hole), Span::new(3, 3));
}

#[test]
fn array_literal_restores_in() {
  // ES2026 §13.2.4 的元素是 AssignmentExpression[+In]：for 头部 `[~In]` 中的 `in` 在括号内恢复。
  for language in BOTH {
    assert_parses("for ([a in b];;) {}", options(language));
    assert_parses("for ({ a: b in c };;) {}", options(language));
  }
}

#[test]
fn array_literal_errors() {
  for language in BOTH {
    let source = "x = [a b];";
    assert_syntax_error(
      source,
      at(source, "b"),
      ParseErrorKind::UnexpectedToken {
        expected: TokenKind::RBracket,
        found: TokenKind::Ident,
      },
      options(language),
    );
    let source = "x = [...];";
    assert_syntax_error(
      source,
      at(source, "]"),
      ParseErrorKind::ExpectedExpression,
      options(language),
    );
    let source = "x = [a";
    assert!(
      parse_error(source, options(language))
        .kind
        .is_syntax_error()
    );
  }
}

#[test]
fn object_literals() {
  // ES2026 §13.2.5 PropertyDefinitionList（含尾逗号）：`key: value`、简写、计算属性名、展开、方法
  // 与访问器。§13.2.5 PropertyName 是 §13.2.5 LiteralPropertyName（IdentifierName，可以是保留字；
  // 字符串或数字）或 §13.2.5 ComputedPropertyName。
  for language in BOTH {
    for (source, expected) in [
      ("x = {};", "(= x {})"),
      ("x = { a: 1 };", "(= x {(init a 1)})"),
      ("x = { a, b, };", "(= x {(shorthand a) (shorthand b)})"),
      (
        "x = { if: 1, 'b': 2, 3: c };",
        r#"(= x {(init if 1) (init "b" 2) (init 3 c)})"#,
      ),
      ("x = { [a + b]: c };", "(= x {(init [(+ a b)] c)})"),
      ("x = { ...a, ...b };", "(= x {(... a) (... b)})"),
      ("x = { a() {} };", "(= x {(method a (function () {0}))})"),
      (
        "x = { async a(b) { return b; } };",
        "(= x {(method a (async function (b) {1}))})",
      ),
      ("x = { get a() {} };", "(= x {(get a (function () {0}))})"),
      ("x = { set a(b) {} };", "(= x {(set a (function (b) {0}))})"),
      (
        "x = { get [a]() {} };",
        "(= x {(get [a] (function () {0}))})",
      ),
      (
        "x = { get: 1, set: 2, async: 3 };",
        "(= x {(init get 1) (init set 2) (init async 3)})",
      ),
      (
        "x = { get, set, async };",
        "(= x {(shorthand get) (shorthand set) (shorthand async)})",
      ),
      (
        "x = { get() {}, async() {} };",
        "(= x {(method get (function () {0})) (method async (function () {0}))})",
      ),
      ("x = { a: { b: [c] } };", "(= x {(init a {(init b [c])})})"),
      // 带名称的访问器与 `get`/`set` 作属性名
      (
        "x = { get 'a'() {}, set 1(v) {} };",
        r#"(= x {(get "a" (function () {0})) (set 1 (function (v) {0}))})"#,
      ),
    ] {
      assert_eq!(
        expression_shape(source, options(language)),
        expected,
        "{source:?}"
      );
    }
  }
}

#[test]
fn object_literal_spans() {
  let arena = Bump::new();
  let source = "x = { a, b: 1, c() {} };";
  let ast = parse_with_options(source, &arena, options(Language::JavaScript)).unwrap();
  let NodeData::AssignmentExpression { right, .. } = ast.data(statement_expression(&ast)) else {
    panic!("assignment expected");
  };
  assert_eq!(ast.span(right), Span::new(4, 23));
  let NodeData::ObjectExpression { properties } = ast.data(right) else {
    panic!("object expected");
  };
  let spans: Vec<_> = ast
    .children(properties)
    .iter()
    .map(|&id| ast.span(id))
    .collect();
  assert_eq!(
    spans,
    [Span::new(6, 7), Span::new(9, 13), Span::new(15, 21)]
  );
  // 简写属性的 key 与 value 是同一个 Identifier 节点；方法的值从 `(` 开始。
  let NodeData::Property { key, value, .. } = ast.data(ast.children(properties)[0]) else {
    panic!("property expected");
  };
  assert_eq!(key, value);
  let NodeData::Property { value, .. } = ast.data(ast.children(properties)[2]) else {
    panic!("property expected");
  };
  assert_eq!(ast.span(value), Span::new(16, 21));
}

#[test]
fn object_literal_at_statement_start_is_a_block() {
  // ES2026 §14.5 ExpressionStatement 的前瞻限制：语句开头的 `{` 是块。
  for language in BOTH {
    assert_eq!(
      expression_shape("({ a });", options(language)),
      "(group {(shorthand a)})"
    );
    assert!(
      parse_error("{ a: 1, b: 2 }", options(language))
        .kind
        .is_syntax_error()
    );
  }
}

#[test]
fn shorthand_properties_are_identifier_references() {
  // ES2026 §13.2.5 PropertyDefinition : IdentifierReference：保留字不能简写；严格模式与
  // `[Await]` 的名称规则同样适用。
  for language in BOTH {
    let source = "x = { if };";
    assert_syntax_error(
      source,
      at(source, "if"),
      ParseErrorKind::ReservedWordAsIdentifier,
      options(language),
    );
    let source = "x = { true };";
    assert!(
      parse_error(source, options(language))
        .kind
        .is_syntax_error()
    );
    let source = "var f = async () => ({ await });";
    assert_syntax_error(
      source,
      at(source, "await }"),
      ParseErrorKind::ReservedWordAsIdentifier,
      options(language),
    );
  }
  assert_parses("x = { yield, let, await };", options(Language::JavaScript));
  let source = "x = { let };";
  assert_syntax_error(
    source,
    at(source, "let"),
    ParseErrorKind::ReservedWordAsIdentifier,
    module(Language::JavaScript),
  );
}

#[test]
fn cover_initialized_name_outside_a_pattern() {
  // ES2026 §13.2.5.1 EE#3：§13.2.5 CoverInitializedName（IdentifierReference 加
  // §13.2.5 Initializer）只在字面量成为 ObjectAssignmentPattern 时合法；tsc
  // `checkGrammarObjectLiteralExpression` 报 TS1312。位置是 `=`。
  for language in BOTH {
    for source in [
      "x = { a = 1 };",
      "({ a = 1 });",
      "f({ a = 1 });",
      "x = [{ a = 1 }];",
      "({ a = 1 }).b = c;",
      "({ a = 1 }.b = c);",
      "[{ a = 1 }.b] = c;",
      "x = { a: { b = 1 } };",
      "[a = { b = 1 }] = c;",
      "x = { a = 1 } ? b : c;",
      "x = () => ({ a = 1 });",
      "({ a = 1 }) + 1;",
      "for ({ a = 1 }; ;) {}",
      "for ({ a = 1 }.b of c) {}",
      "x = async ({ a = 1 });",
    ] {
      assert_syntax_error(
        source,
        at(source, "= 1"),
        ParseErrorKind::CoverInitializedName,
        options(language),
      );
    }
    // 第一个记录之后的属性仍按表达式解析
    let source = "x = { a = 1, [b]: c, d: e + f };";
    assert_syntax_error(
      source,
      at(source, "= 1"),
      ParseErrorKind::CoverInitializedName,
      options(language),
    );
  }
}

#[test]
fn duplicate_proto() {
  // ES2026 §13.2.5.1 EE#4：两个 `__proto__: value` 形式的属性，按 StringValue 比较；简写、计算属性名
  // 和方法不计。字面量成为解构模式时不适用。位置是第二个属性名。
  let javascript = options(Language::JavaScript);
  for source in [
    "x = { __proto__: a, __proto__: b };",
    "x = { '__proto__': a, \"__proto__\": b };",
    "x = { __proto__: a, __pr\\u006fto__: b };",
  ] {
    assert_syntax_error(
      source,
      at(source, ", ") + 2,
      ParseErrorKind::DuplicateProto,
      javascript,
    );
  }
  for source in [
    "x = { __proto__: a, __proto__ };",
    "x = { __proto__: a, ['__proto__']: b };",
    "x = { __proto__: a, __proto__() {} };",
    "({ __proto__: a, __proto__: b } = c);",
    "[{ __proto__: a, __proto__: b }] = c;",
    "x = ({ __proto__: a, __proto__: b }) => 1;",
    "for ({ __proto__: a, __proto__: b } of c) {}",
  ] {
    assert_parses(source, javascript);
  }
}

#[test]
fn typescript_duplicate_property_names() {
  // tsc grammarchecks.go `checkGrammarObjectLiteralExpression`（inDestructuring 为假）：两个属性
  // 赋值 TS1117、两个方法 TS2300、两个 getter 或两个 setter TS1118、访问器与属性或方法 TS1119。
  // getter 与 setter 各一个可以共存。名称按 `GetPropertyNameForPropertyNameNode` 规范化：数字按
  // Number::toString，计算属性名中的字符串与数字字面量也算。JavaScript 允许这些重名。
  let typescript = options(Language::TypeScript);
  for (source, kind) in [
    (
      "x = { a: 1, a: 2 };",
      ParseErrorKind::DuplicateObjectProperty,
    ),
    ("x = { a, a: 2 };", ParseErrorKind::DuplicateObjectProperty),
    (
      "x = { 'a': 1, a: 2 };",
      ParseErrorKind::DuplicateObjectProperty,
    ),
    (
      "x = { 1: 1, '1': 2 };",
      ParseErrorKind::DuplicateObjectProperty,
    ),
    (
      "x = { 1.0: 1, 1: 2 };",
      ParseErrorKind::DuplicateObjectProperty,
    ),
    (
      "x = { 0x10: 1, 16: 2 };",
      ParseErrorKind::DuplicateObjectProperty,
    ),
    (
      "x = { 1e21: 1, '1e+21': 2 };",
      ParseErrorKind::DuplicateObjectProperty,
    ),
    (
      "x = { 0.0000001: 1, '1e-7': 2 };",
      ParseErrorKind::DuplicateObjectProperty,
    ),
    (
      "x = { [-1]: 1, '-1': 2 };",
      ParseErrorKind::DuplicateObjectProperty,
    ),
    (
      "x = { ['a']: 1, a: 2 };",
      ParseErrorKind::DuplicateObjectProperty,
    ),
    (
      "x = { a() {}, a() {} };",
      ParseErrorKind::DuplicateObjectMethod,
    ),
    (
      "x = { get a() {}, get a() {} };",
      ParseErrorKind::DuplicateObjectAccessor,
    ),
    (
      "x = { get a() {}, set a(v) {}, get a() {} };",
      ParseErrorKind::DuplicateObjectAccessor,
    ),
    (
      "x = { a: 1, get a() {} };",
      ParseErrorKind::ObjectPropertyAndAccessor,
    ),
    (
      "x = { a() {}, a: 1 };",
      ParseErrorKind::ObjectPropertyAndAccessor,
    ),
  ] {
    let error = parse_error(source, typescript);
    assert_eq!(error.kind, kind, "{source:?}");
    // 位置是后一项的属性名，在第一个逗号之后
    assert!(error.offset as usize > at(source, ","), "{source:?}");
    assert_parses(source, options(Language::JavaScript));
  }
  let source = "x = { b: 1, a: 1, c: 1, a: 2 };";
  assert_syntax_error(
    source,
    last(source, "a"),
    ParseErrorKind::DuplicateObjectProperty,
    typescript,
  );
  // 超过 `SHORT_NAME_LIST` 项时按名称散列排序后分组：规范化后同名的数字与字符串仍归为一组，
  // 有多组冲突时报告源码中最早的后项。
  let fill: Vec<String> = (0..20).map(|i| format!("p{i}: 1")).collect();
  let source = format!(
    "x = {{ {}, 16: 1, b() {{}}, '16': 2, 0x10: 3, b() {{}} }};",
    fill.join(", ")
  );
  assert_syntax_error(
    &source,
    at(&source, "'16'"),
    ParseErrorKind::DuplicateObjectProperty,
    typescript,
  );
  assert_parses(&source, options(Language::JavaScript));
  for source in [
    "x = { get a() {}, set a(v) {} };",
    "x = { a: 1, b: 1, '0': 1, 1: 1 };",
    "x = { 1: 1, '1.0': 2 };",
    "x = { [a]: 1, [a]: 2 };",
    "x = { ...a, ...a };",
    // 解构模式中不检查
    "({ a: b, a: c } = d);",
    "x = ({ a, a: b }) => 1;",
  ] {
    assert_parses(source, typescript);
  }
  // 长名表走排序路径
  let mut source = String::from("x = {");
  for i in 0..20 {
    source.push_str(&format!(" p{i}: 1,"));
  }
  let duplicate = source.len() + 1;
  source.push_str(" p7: 2 };");
  assert_syntax_error(
    &source,
    duplicate,
    ParseErrorKind::DuplicateObjectProperty,
    typescript,
  );
}

#[test]
fn methods_and_accessors() {
  // ES2026 §15.4：方法的参数是 UniqueFormalParameters，不论严格性都不能重名；getter 没有参数，
  // setter 恰好一个非剩余参数（tsc 的 TS1054、TS1049、TS1053）。位置是参数列表的 `(`。
  for language in BOTH {
    for source in [
      "x = { get a(b) {} };",
      "x = { set a() {} };",
      "x = { set a(b, c) {} };",
      "x = { set a(...b) {} };",
    ] {
      assert_syntax_error(
        source,
        at(source, "("),
        ParseErrorKind::InvalidAccessorParameters,
        options(language),
      );
    }
    assert_parses(
      "x = { set a([b, c]) {}, set d(e = 1) {} };",
      options(language),
    );
    // 方法体在函数边界内：`return` 合法，外层的标签不可见
    assert_parses("x = { a() { return 1; } };", options(language));
    assert!(
      parse_error("a: x = { b() { break a; } };", options(language))
        .kind
        .is_syntax_error()
    );
  }
  let source = "x = { a(b, b) {} };";
  assert_syntax_error(
    source,
    last(source, "b"),
    ParseErrorKind::DuplicateParameter,
    options(Language::JavaScript),
  );
  // `async` 与属性名之间不能换行（ES2026 §15.8 AsyncMethod）
  assert!(
    parse_error("x = { async\na() {} };", options(Language::JavaScript))
      .kind
      .is_syntax_error()
  );
  // async 方法体在 `[Await]` 中
  let source = "x = { async a() { var await; } };";
  assert_syntax_error(
    source,
    at(source, "await"),
    ParseErrorKind::ReservedWordAsIdentifier,
    options(Language::JavaScript),
  );
}

#[test]
fn object_literal_forms_waiting_for_other_features() {
  // TypeScript 方法的类型参数与返回类型。
  let typescript = options(Language::TypeScript);
  for (source, needle, syntax) in [
    ("x = { a<T>() {} };", "<", UnsupportedSyntax::TypeParameters),
    (
      "x = { a(): T {} };",
      ": T",
      UnsupportedSyntax::TypeAnnotation,
    ),
    (
      "x = { get a(): T {} };",
      ": T",
      UnsupportedSyntax::TypeAnnotation,
    ),
  ] {
    let error = parse_error(source, typescript);
    assert_eq!(
      (error.offset as usize, error.kind),
      (at(source, needle), ParseErrorKind::Unsupported(syntax)),
      "{source:?}"
    );
  }
}

#[test]
fn spread_arguments() {
  // ES2026 §13.3 ArgumentList : `...` AssignmentExpression
  for language in BOTH {
    for (source, expected) in [
      ("f(...a);", "(call f (... a))"),
      ("f(a, ...b, c,);", "(call f a (... b) c)"),
      ("async(...a);", "(call async (... a))"),
    ] {
      assert_eq!(
        expression_shape(source, options(language)),
        expected,
        "{source:?}"
      );
    }
  }
}

#[test]
fn literals_count_nesting_depth() {
  // 数组、对象字面量和模式各计一层嵌套深度，深层输入返回 NestingTooDeep 而不是耗尽栈。
  for language in BOTH {
    for (open, close) in [("[", "]"), ("{a:", "}")] {
      let source = format!("x = {}1{};", open.repeat(400), close.repeat(400));
      let error = parse_error(&source, options(language));
      assert!(
        matches!(error.kind, ParseErrorKind::NestingTooDeep { .. }),
        "{error:?}"
      );
    }
    let source = format!("var {}a{} = b;", "[".repeat(400), "]".repeat(400));
    assert!(matches!(
      parse_error(&source, options(language)).kind,
      ParseErrorKind::NestingTooDeep { .. }
    ));
  }
}

#[test]
fn private_method_names_in_object_literals() {
  // ES2026 §13.2.5.1 EE#2：PropertyDefinition : MethodDefinition 的 ClassElementName 可以是
  // PrivateIdentifier（§15.4），但对象字面量中 PrivateBoundIdentifiers 必须为空。实现在属性名处
  // 直接拒绝，与不属于任何产生式的 `#a: 1` 同一诊断。
  for language in BOTH {
    for (source, needle) in [
      ("x = { #m() {} };", "#m"),
      ("x = { get #a() {} };", "#a"),
      ("x = { set #a(v) {} };", "#a"),
      ("x = { async *#g() {} };", "#g"),
      ("x = { #a: 1 };", "#a"),
    ] {
      assert_syntax_error(
        source,
        at(source, needle),
        ParseErrorKind::ExpectedPropertyName,
        options(language),
      );
    }
  }
}
