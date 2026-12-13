//! 解构：ES2026 §13.15.5 解构赋值（含 §13.15.5.1 早期错误）、§14.3.3 绑定模式，以及它们在
//! 声明（§14.3.1、§14.3.2）、for-in/of 头部（§14.7.5）、catch 参数（§14.15）、函数参数
//! （§15.1）与箭头参数（§15.3、§15.9 的 cover grammar）中的使用。
//!
//! TypeScript 行为核对自 microsoft/TypeScript main（见提交说明）：`tsc/internal/parser/parser.go`
//! 的 `parseArrayBindingPattern`、`parseObjectBindingElement`，`tsc/internal/checker/grammarchecks.go`
//! 的 `checkGrammarBindingElement`、`checkGrammarParameterList`、`checkGrammarVariableDeclaration`、
//! `checkGrammarForUseStrictSimpleParameterList`，以及 `tsc/internal/checker/checker.go` 中解构
//! 赋值的普通诊断（`checkArrayLiteralDestructuringElementAssignment`、`checkReferenceAssignment`）。

use super::literals::{
  BOTH, assert_parses, assert_syntax_error, at, expression_shape, last, module, options,
  parse_error,
};
use crate::ast::{NodeData, VariableKind};
use crate::{Language, ParseErrorKind, ParseOptions, SourceType, parse_with_options};
use bumpalo::Bump;

#[test]
fn array_and_object_assignment_patterns() {
  // ES2026 §13.15.5：`=` 左侧的字面量改写为 AssignmentPattern；元素可以是成员访问、嵌套模式、
  // 带默认值的目标和最后的剩余元素。逐个产生式：
  // §13.15.5 AssignmentPattern，§13.15.5 ArrayAssignmentPattern 与 §13.15.5 ObjectAssignmentPattern；
  // §13.15.5 AssignmentElementList，§13.15.5 AssignmentElisionElement（`[a, , b]`），
  // §13.15.5 AssignmentElement（`a = 1`），§13.15.5 AssignmentRestElement（`...c`）；
  // §13.15.5 AssignmentPropertyList，§13.15.5 AssignmentProperty（`a`、`b: c`），
  // §13.15.5 AssignmentRestProperty（`...f`）；§13.15.5 DestructuringAssignmentTarget（`a.b`、`c[0]`）。
  for language in BOTH {
    for (source, expected) in [
      ("[a, b] = c;", "(= (array-pattern a b) c)"),
      ("[a, , b] = c;", "(= (array-pattern a <hole> b) c)"),
      (
        "[a = 1, [b], ...c] = d;",
        "(= (array-pattern (default a 1) (array-pattern b) (rest c)) d)",
      ),
      (
        "[a.b, c[0], (d)] = e;",
        "(= (array-pattern (. a b) ([] c 0) (group d)) e)",
      ),
      (
        "[...[a, b]] = c;",
        "(= (array-pattern (rest (array-pattern a b))) c)",
      ),
      (
        "[{ a } = {}] = b;",
        "(= (array-pattern (default (object-pattern (shorthand a)) {})) b)",
      ),
      (
        "({ a, b: c } = d);",
        "(group (= (object-pattern (shorthand a) (init b c)) d))",
      ),
      (
        "({ a = 1, b: c = 2 } = d);",
        "(group (= (object-pattern (shorthand a (default a 1)) (init b (default c 2))) d))",
      ),
      (
        "({ a: { b }, [c]: d.e, ...f } = g);",
        "(group (= (object-pattern (init a (object-pattern (shorthand b))) (init [c] (. d e)) (rest f)) g))",
      ),
      (
        "({ ...a.b } = c);",
        "(group (= (object-pattern (rest (. a b))) c))",
      ),
      (
        "x = [a] = [b] = c;",
        "(= x (= (array-pattern a) (= (array-pattern b) c)))",
      ),
      ("[a] = [b];", "(= (array-pattern a) [b])"),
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
fn assignment_pattern_early_errors_in_javascript() {
  // ES2026 §13.15.5.1：不是字面量的目标的 AssignmentTargetType 必须是 simple（非严格代码中的调用
  // 也不行）；带括号的字面量不是模式；对象剩余元素不能是字面量；剩余元素必须最后且不带默认值。
  // 逐条：简写属性 §13.15.5.1 EE#1，对象剩余 §13.15.5.1 EE#2，嵌套字面量 §13.15.5.1 EE#3，
  // 其余目标 §13.15.5.1 EE#4；`=` 左侧字面量必须覆盖模式 §13.15.1 EE#1。
  let javascript = options(Language::JavaScript);
  for (source, needle, kind) in [
    (
      "[a + b] = c;",
      "a + b",
      ParseErrorKind::InvalidDestructuringTarget,
    ),
    ("[1] = c;", "1", ParseErrorKind::InvalidDestructuringTarget),
    (
      "[f()] = c;",
      "f()",
      ParseErrorKind::InvalidDestructuringTarget,
    ),
    (
      "[f() = 1] = c;",
      "f()",
      ParseErrorKind::InvalidDestructuringTarget,
    ),
    (
      "[([a])] = c;",
      "([a])",
      ParseErrorKind::InvalidDestructuringTarget,
    ),
    (
      "({ a: 1 } = b);",
      "1",
      ParseErrorKind::InvalidDestructuringTarget,
    ),
    (
      "({ a() {} } = b);",
      "a()",
      ParseErrorKind::InvalidDestructuringTarget,
    ),
    (
      "({ get a() {} } = b);",
      "get",
      ParseErrorKind::InvalidDestructuringTarget,
    ),
    ("[...a, b] = c;", "...a", ParseErrorKind::RestElementNotLast),
    (
      "({ ...a, b } = c);",
      "...a",
      ParseErrorKind::RestElementNotLast,
    ),
    (
      "[...a = 1] = c;",
      "= 1",
      ParseErrorKind::RestElementInitializer,
    ),
    (
      "({ ...{ a } } = b);",
      "{ a }",
      ParseErrorKind::ObjectRestPattern,
    ),
    (
      "({ ...[a] } = b);",
      "[a]",
      ParseErrorKind::ObjectRestPattern,
    ),
  ] {
    assert_syntax_error(source, at(source, needle), kind, javascript);
  }
  // `[(a) = 1]`、`({ a: (b) })` 中括号内的简单目标合法
  assert_parses("[(a) = 1, { b: (c) }] = d;", javascript);
  // 非严格代码中调用可以作普通赋值的左侧（web-compat），但不能作解构目标
  assert_parses("f() = 1;", javascript);
  // 带括号的字面量不能作赋值的左侧
  let source = "([a]) = 1;";
  assert_syntax_error(
    source,
    0,
    ParseErrorKind::InvalidAssignmentTarget,
    javascript,
  );
  // 复合赋值的左侧不能是字面量
  assert_syntax_error(
    "[a] += 1;",
    0,
    ParseErrorKind::InvalidAssignmentTarget,
    javascript,
  );
  // 严格代码中 `eval`、`arguments` 不是 simple
  for source in [
    "[eval] = a;",
    "({ arguments } = a);",
    "({ a: eval = 1 } = b);",
  ] {
    let error = parse_error(source, module(Language::JavaScript));
    assert!(
      matches!(error.kind, ParseErrorKind::RestrictedAssignmentIdentifier),
      "{source:?}: {error:?}"
    );
  }
  assert_parses("[eval, arguments] = a;", javascript);
}

#[test]
fn rest_trailing_comma_in_assignment_patterns() {
  // `[...a,]` 是合法的数组字面量，作模式时剩余元素之后不能有逗号（ES2026 §13.15.5；tsc
  // `checkGrammarForDisallowedTrailingComma` 的 TS1013 在两种模式下都是语法诊断）。位置是逗号。
  for language in BOTH {
    for source in [
      "[...a,] = b;",
      "({ ...a, } = b);",
      "[...a /* c */ ,] = b;",
      "for ([...a,] of b) {}",
    ] {
      assert_syntax_error(
        source,
        last(source, ","),
        ParseErrorKind::RestElementTrailingComma,
        options(language),
      );
    }
  }
}

#[test]
fn typescript_assignment_patterns_keep_checker_diagnostics() {
  // tsc 对解构赋值中的无效目标、不在最后或带默认值的剩余元素、对象模式中的方法只报 checker 的
  // 普通诊断（TS2364、TS2462、TS1186、TS1136），不是语法诊断，TypeScript 模式接受；对象剩余
  // 元素中的模式是 `checkGrammarObjectLiteralExpression` 的 TS2501，仍是语法错误。
  let typescript = options(Language::TypeScript);
  for source in [
    "[a + b] = c;",
    "[1] = c;",
    "[f()] = c;",
    "[...a, b] = c;",
    "[...a = 1] = c;",
    "({ ...a, b } = c);",
    "({ a() {} } = b);",
    "[([a])] = c;",
    "[eval] = c;",
  ] {
    assert_parses(source, typescript);
  }
  let source = "({ ...{ a } } = b);";
  assert_syntax_error(
    source,
    at(source, "{ a }"),
    ParseErrorKind::ObjectRestPattern,
    typescript,
  );
}

#[test]
fn for_in_of_assignment_patterns() {
  // ES2026 §14.7.5.1 EE#2：for-in/of 左侧的字面量必须覆盖 AssignmentPattern。
  for language in BOTH {
    for source in [
      "for ([a, b] of c) {}",
      "for ({ a, b: [c] } in d) {}",
      "for ([a = 1] of b) {}",
      "for ({ a = 1 } of b) {}",
    ] {
      assert_parses(source, options(language));
    }
  }
  let source = "for ([a + b] of c) {}";
  assert_syntax_error(
    source,
    at(source, "a + b"),
    ParseErrorKind::InvalidDestructuringTarget,
    options(Language::JavaScript),
  );
}

fn declarator_binding_shape(source: &str, options: ParseOptions) -> String {
  let arena = Bump::new();
  let ast = parse_with_options(source, &arena, options)
    .unwrap_or_else(|error| panic!("{source:?}: {error}"));
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    unreachable!()
  };
  let NodeData::VariableDeclaration { declarations, .. } = ast.data(ast.children(statements)[0])
  else {
    panic!("declaration expected in {source:?}");
  };
  let NodeData::VariableDeclarator { binding, .. } = ast.data(ast.children(declarations)[0]) else {
    unreachable!()
  };
  super::expressions::shape(&ast, binding)
}

#[test]
fn binding_patterns_in_declarations() {
  // ES2026 §14.3.3 BindingPattern 与 §14.3.1、§14.3.2 的 BindingPattern Initializer。逐个产生式：
  // §14.3.3 ArrayBindingPattern，§14.3.3 BindingElementList，§14.3.3 BindingElisionElement
  // （`[a, , b]`），§14.3.3 BindingRestElement（`...b`）；§14.3.3 ObjectBindingPattern，
  // §14.3.3 BindingPropertyList，§14.3.3 BindingProperty（`b: [c]`），§14.3.3 BindingRestProperty
  // （`...e`）；§14.3.3 BindingElement（`[c]`、`a = 1`），§14.3.3 SingleNameBinding（`d = 1`）。
  for language in BOTH {
    for (source, expected) in [
      ("var [a, , b] = c;", "(array-pattern a <hole> b)"),
      (
        "let [a = 1, ...b] = c;",
        "(array-pattern (default a 1) (rest b))",
      ),
      (
        "const { a, b: [c], d = 1, ...e } = f;",
        "(object-pattern (shorthand a) (init b (array-pattern c)) (shorthand a (default d 1)) (rest e))",
      ),
      (
        "var { 'a': b, 1: c, [d]: e } = f;",
        r#"(object-pattern (init "a" b) (init 1 c) (init [d] e))"#,
      ),
      (
        "let [...[a, b]] = c;",
        "(array-pattern (rest (array-pattern a b)))",
      ),
      ("var { if: a } = b;", "(object-pattern (init if a))"),
    ] {
      let shape = declarator_binding_shape(source, options(language));
      // 简写属性的 key 与 value 是同一节点：shape 只打印一次
      let expected = expected.replace("(shorthand a (default d 1))", "(shorthand d (default d 1))");
      assert_eq!(shape, expected, "{source:?}");
    }
  }
}

#[test]
fn binding_pattern_errors() {
  for language in BOTH {
    let options = options(language);
    for (source, needle, kind) in [
      // 解构声明必须有初始化（tsc 的 TS1182）
      (
        "var [a];",
        "[a]",
        ParseErrorKind::MissingDestructuringInitializer,
      ),
      (
        "let { a };",
        "{ a }",
        ParseErrorKind::MissingDestructuringInitializer,
      ),
      (
        "var a = 1, [b];",
        "[b]",
        ParseErrorKind::MissingDestructuringInitializer,
      ),
      (
        "for (var [a]; ;) {}",
        "[a]",
        ParseErrorKind::MissingDestructuringInitializer,
      ),
      (
        "for (const { a }; ;) {}",
        "{ a }",
        ParseErrorKind::MissingDestructuringInitializer,
      ),
      // 剩余元素必须最后、不带默认值、无尾逗号（tsc 的 TS2462、TS1186、TS1013）
      (
        "var [...a, b] = c;",
        "...a",
        ParseErrorKind::RestElementNotLast,
      ),
      (
        "var { ...a, b } = c;",
        "...a",
        ParseErrorKind::RestElementNotLast,
      ),
      (
        "var [...a = 1] = c;",
        "= 1",
        ParseErrorKind::RestElementInitializer,
      ),
      (
        "var [...a,] = c;",
        ",]",
        ParseErrorKind::RestElementTrailingComma,
      ),
      (
        "var { ...a, } = c;",
        ", }",
        ParseErrorKind::RestElementTrailingComma,
      ),
    ] {
      assert_syntax_error(source, at(source, needle), kind, options);
    }
    // 对象模式的剩余元素只能是 BindingIdentifier；成员访问与保留字都不是绑定名
    for source in [
      "var { ...{ a } } = b;",
      "var [a.b] = c;",
      "var { a: b.c } = d;",
      "var { if } = a;",
      "var [if] = a;",
      "var { a: 1 } = b;",
    ] {
      assert!(
        parse_error(source, options).kind.is_syntax_error(),
        "{source:?}"
      );
    }
  }
  // 严格代码中 `eval` 不能作绑定名
  let source = "var { eval } = a;";
  assert!(matches!(
    parse_error(source, module(Language::JavaScript)).kind,
    ParseErrorKind::RestrictedBindingIdentifier
  ));
}

#[test]
fn binding_pattern_names_are_declared() {
  // ES2026 §14.3.1.1、§14.2.1：模式中的每个名称都是 BoundNames，参与重复声明和 `let` 的检查；
  // for-in/of 的 ForDeclaration 见 §14.7.5.1 EE#6。
  let javascript = options(Language::JavaScript);
  for (source, needle, name) in [
    ("let [a, a] = b;", "a] =", "a"),
    ("let { a, b: { a } } = c;", "a } }", "a"),
    ("let a; var [a] = b;", "a] =", "a"),
    ("var { a } = b; let a;", "a;", "a"),
    ("for (let [a, a] of b) {}", "a] of", "a"),
  ] {
    assert_syntax_error(
      source,
      last(source, needle),
      ParseErrorKind::Redeclaration,
      javascript,
    );
    super::assert_error_name(source, javascript, name);
  }
  let source = "let [let] = a;";
  assert_syntax_error(
    source,
    at(source, "let]"),
    ParseErrorKind::LetInLexicalBinding,
    javascript,
  );
  assert_parses("var [a, a] = b; var { b: a } = c;", javascript);
  // TypeScript 的重复声明来自 binder，不是语法诊断
  assert_parses("let [a, a] = b;", options(Language::TypeScript));
}

#[test]
fn for_in_of_declarations_with_patterns() {
  for language in BOTH {
    for source in [
      "for (var [a, b] of c) {}",
      "for (let { a, b: [c] } in d) {}",
      "for (const [a = 1] of b) {}",
      "for (let [a] = b; ;) {}",
    ] {
      assert_parses(source, options(language));
    }
    let source = "for (let [a] = b of c) {}";
    assert_syntax_error(
      source,
      at(source, "[a]"),
      ParseErrorKind::ForInOfInitializer,
      options(language),
    );
  }
}

#[test]
fn catch_parameter_patterns() {
  // ES2026 §14.15.1 EE#1：CatchParameter 的 BoundNames 不能重复；§14.15.1 EE#2：不能与块的
  // LexicallyDeclaredNames 相交；§14.15.1 EE#3：参数是绑定模式时与 var 名同名也是语法错误
  // （Annex B.3.4 只放宽 BindingIdentifier）。
  let javascript = options(Language::JavaScript);
  for language in BOTH {
    for source in [
      "try {} catch ([a, b]) {}",
      "try {} catch ({ a, b: [c] }) { a; }",
      "try {} catch ({ a = 1 }) {}",
    ] {
      assert_parses(source, options(language));
    }
    // 两种模式都报：tsc `checkCatchClause` 的 TS2492
    let source = "try {} catch ([a]) { let a; }";
    assert_syntax_error(
      source,
      last(source, "a"),
      ParseErrorKind::Redeclaration,
      options(language),
    );
  }
  for (source, needle) in [
    ("try {} catch ([a, a]) {}", "a]"),
    ("try {} catch ({ a }) { var a; }", "a;"),
    ("try {} catch ([a]) { { var a; } }", "a;"),
  ] {
    assert_syntax_error(
      source,
      last(source, needle),
      ParseErrorKind::Redeclaration,
      javascript,
    );
  }
  // var 名照常上传：catch 之外与 `let` 冲突
  let source = "try {} catch ([a]) { var b; } let b;";
  assert!(parse_error(source, javascript).kind.is_syntax_error());
}

#[test]
fn function_parameter_patterns_defaults_and_rest() {
  // ES2026 §15.1 FormalParameters：BindingElement（模式、默认值）、FunctionRestParameter 与尾逗号。
  for language in BOTH {
    for source in [
      "function f([a, b], { c }) {}",
      "function f(a = 1, { b } = {}, [c] = []) {}",
      "function f(a, ...b) {}",
      "function f(...[a, b]) {}",
      "function f(a,) {}",
      "function f(a, b = a) { return b; }",
      "var f = function ({ a }) {};",
    ] {
      assert_parses(source, options(language));
    }
    for (source, needle, kind) in [
      (
        "function f(...a, b) {}",
        "...a",
        ParseErrorKind::RestElementNotLast,
      ),
      (
        "function f(...a,) {}",
        ",)",
        ParseErrorKind::RestElementTrailingComma,
      ),
      (
        "function f(...a = 1) {}",
        "= 1",
        ParseErrorKind::RestElementInitializer,
      ),
    ] {
      assert_syntax_error(source, at(source, needle), kind, options(language));
    }
    assert!(
      parse_error("function f(,) {}", options(language))
        .kind
        .is_syntax_error()
    );
    assert!(
      parse_error("function f(a,,) {}", options(language))
        .kind
        .is_syntax_error()
    );
  }
}

#[test]
fn non_simple_parameter_lists() {
  // ES2026 §15.1.1：非简单参数列表不论严格性都不能重名；§15.2.1 等：其函数体不能有
  // `"use strict"`（tsc `checkGrammarForUseStrictSimpleParameterList` 的 TS1347）。
  let javascript = options(Language::JavaScript);
  for source in [
    "function f(a, [a]) {}",
    "function f(a, a = 1) {}",
    "function f(a, ...a) {}",
    "function f({ a, b: a }) {}",
  ] {
    let error = parse_error(source, javascript);
    assert_eq!(error.kind, ParseErrorKind::DuplicateParameter, "{source:?}");
  }
  // 简单参数列表在非严格代码中可以重名
  assert_parses("function f(a, a) {}", javascript);
  // 参数名与函数体的词法名冲突
  let source = "function f([a]) { let a; }";
  assert_syntax_error(
    source,
    last(source, "a"),
    ParseErrorKind::Redeclaration,
    javascript,
  );
  for language in BOTH {
    for source in [
      "function f(a = 1) { 'use strict'; }",
      "function f([a]) { \"a\"; 'use strict'; }",
      "var f = ({ a }) => { 'use strict'; };",
      "var f = (...a) => { 'use strict'; };",
      "x = { a(b = 1) { 'use strict'; } };",
    ] {
      assert_syntax_error(
        source,
        at(source, "'use strict'"),
        ParseErrorKind::UseStrictWithNonSimpleParameters,
        options(language),
      );
    }
    // 严格代码中简单参数列表的 `"use strict"` 合法
    assert_parses("function f(a) { 'use strict'; }", module(language));
  }
}

#[test]
fn arrow_parameter_patterns() {
  // ES2026 §15.3、§15.9：cover 中的字面量、赋值与剩余参数改写为 ArrowFormalParameters。
  for language in BOTH {
    for (source, expected) in [
      ("x = ([a, b]) => a;", "(= x (=> ((array-pattern a b)) a))"),
      (
        "x = ({ a, b: c }) => a;",
        "(= x (=> ((object-pattern (shorthand a) (init b c))) a))",
      ),
      (
        "x = ({ a = 1 }) => a;",
        "(= x (=> ((object-pattern (shorthand a (default a 1)))) a))",
      ),
      (
        "x = (a = 1, [b] = []) => a;",
        "(= x (=> ((default a 1) (default (array-pattern b) [])) a))",
      ),
      ("x = (...a) => a;", "(= x (=> ((rest a)) a))"),
      (
        "x = (a, ...[b, c]) => a;",
        "(= x (=> (a (rest (array-pattern b c))) a))",
      ),
      (
        "x = async ([a], ...b) => a;",
        "(= x (async=> ((array-pattern a) (rest b)) a))",
      ),
      (
        "x = async ({ a = 1 }) => a;",
        "(= x (async=> ((object-pattern (shorthand a (default a 1)))) a))",
      ),
      (
        "x = ([a] = [1]) => a;",
        "(= x (=> ((default (array-pattern a) [1])) a))",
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
fn arrow_parameter_pattern_errors() {
  for language in BOTH {
    let options = options(language);
    for (source, needle) in [
      ("x = ([a.b]) => 1;", "a.b"),
      ("x = ({ a: 1 }) => 1;", "1"),
      ("x = ({ a() {} }) => 1;", "a()"),
      ("x = ([(a)]) => 1;", "(a)"),
      ("x = ({ ...a.b }) => 1;", "a.b"),
      ("x = ([a.b] = c) => 1;", "a.b"),
    ] {
      assert_syntax_error(
        source,
        at(source, needle),
        ParseErrorKind::InvalidArrowParameter,
        options,
      );
    }
    for (source, needle, kind) in [
      (
        "x = (...a, b) => 1;",
        "...a",
        ParseErrorKind::RestElementNotLast,
      ),
      (
        "x = (...a,) => 1;",
        ",)",
        ParseErrorKind::RestElementTrailingComma,
      ),
      (
        "x = ([...a, b]) => 1;",
        "...a",
        ParseErrorKind::RestElementNotLast,
      ),
      (
        "x = async (...a, b) => 1;",
        "...a",
        ParseErrorKind::RestElementNotLast,
      ),
      (
        "x = async (...a,) => 1;",
        ",)",
        ParseErrorKind::RestElementTrailingComma,
      ),
    ] {
      assert_syntax_error(source, at(source, needle), kind, options);
    }
    // `(...a)` 只能是箭头参数
    assert!(parse_error("x = (...a);", options).kind.is_syntax_error());
    assert!(
      parse_error("x = -(...a) => 1;", options)
        .kind
        .is_syntax_error()
    );
    // `async (...a)` 不接 `=>` 时是带展开实参的调用
    assert_parses("x = async (...a, b);", options);
  }
  // 箭头参数总是 UniqueFormalParameters：模式中的名称也算
  for source in [
    "x = ([a], a) => 1;",
    "x = ({ a, b: a }) => 1;",
    "x = (a, ...a) => 1;",
  ] {
    let error = parse_error(source, options(Language::JavaScript));
    assert_eq!(error.kind, ParseErrorKind::DuplicateParameter, "{source:?}");
  }
  // async 箭头的参数在 `[+Await]` 中
  let source = "x = async ({ await }) => 1;";
  assert!(
    parse_error(source, options(Language::JavaScript))
      .kind
      .is_syntax_error()
  );
}

#[test]
fn typescript_annotated_pattern_parameters_are_pending() {
  // 类型注解尚未支持：参数、剩余参数和箭头的返回类型。
  let typescript = options(Language::TypeScript);
  for (source, needle) in [
    ("function f({ a }: T) {}", ":"),
    ("function f(...a: T) {}", ":"),
    ("var f = ({ a }: T) => a;", ":"),
    ("var f = ([a]: T) => a;", ":"),
    ("var f = (...a: T) => a;", ":"),
    ("var f = ({ a }): T => a;", ":"),
    ("var { a }: T = b;", ":"),
  ] {
    let error = parse_error(source, typescript);
    assert_eq!(
      (error.offset as usize, error.kind),
      (
        at(source, needle),
        ParseErrorKind::Unsupported(crate::UnsupportedSyntax::TypeAnnotation)
      ),
      "{source:?}"
    );
  }
}

#[test]
fn pattern_declaration_kinds_survive() {
  let arena = Bump::new();
  let ast = parse_with_options(
    "const [a] = b;",
    &arena,
    ParseOptions {
      language: Language::JavaScript,
      source_type: SourceType::Script,
      ..ParseOptions::default()
    },
  )
  .unwrap();
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    unreachable!()
  };
  assert!(matches!(
    ast.data(ast.children(statements)[0]),
    NodeData::VariableDeclaration {
      kind: VariableKind::Const,
      ..
    }
  ));
}

#[test]
fn forms_that_were_pending_now_parse() {
  // Cases promoted from pending_support.rs once literals and patterns landed.
  for language in BOTH {
    for source in [
      "var a = {};",
      "var a = [1];",
      "var a = b + [c];",
      "var a = f(...b);",
      "var a = b\n[c];\n[d] = e;",
      "var x = a++\n[b];",
      "var {a} = b;",
      "var [a] = b;",
      "let [a] = b;",
      "let {a} = b;",
      "const [a] = b;",
      "function f(a,) {}",
      "function f(a = 1) {}",
      "function f({a}) {}",
      "function f([a]) {}",
      "var f = (a = 1) => a;",
      "try {} catch ({a}) {}",
      "try {} catch ([a]) {}",
      "for (var [a] of b) ;",
      "for (let {a} in b) ;",
      "for (const [a] = b;;) ;",
    ] {
      assert_parses(source, options(language));
    }
  }
}

#[test]
fn arrow_parameters_must_be_bindings() {
  // ES2026 §15.3.1：CoverParenthesizedExpressionAndArrowParameterList 必须覆盖 ArrowFormalParameters。
  for source in ["(a + b) => c;", "([a + b]) => c;", "({ a: b.c }) => d;"] {
    let error = parse_error(source, options(Language::JavaScript));
    assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
  }
  let error = parse_error("(a + b) => c;", options(Language::JavaScript));
  assert_eq!(error.kind, ParseErrorKind::InvalidArrowParameter);
}
