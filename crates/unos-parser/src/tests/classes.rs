//! class 声明与 class 表达式：ES2026 §15.7 Class Definitions 与 §15.7.1 早期错误。TypeScript main
//! （核对时为 `a2287367`）`tsc/internal/parser/parser.go` 的 `parseClassDeclarationOrExpression`、
//! `parseClassElement`、`tryParseConstructorDeclaration` 与 `parsePropertyOrMethodDeclaration`
//! 按同样的结构解析，共享语法两种模式共用同一组用例；只由 checker 普通诊断报告的规则在
//! TypeScript 模式下接受，各用例注明出处。

use super::assert_javascript_early_errors;
use super::expressions::{assert_shapes_with_options, shape};
use super::{Binding, binding};
use crate::ast::{ClassElementFlags, ClassFlags, MethodKind, NodeData, Span};
use crate::semantic::{self, AnalyzeOptions, ScopeKind};
use crate::{
  Language, ParseErrorKind, ParseOptions, SourceType, TokenKind, parse_with_options, syntax,
};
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

#[test]
fn class_declarations() {
  // ES2026 §15.7 ClassDeclaration：§15.7 ClassTail 由可省略的 §15.7 ClassHeritage 与
  // §15.7 ClassBody 组成。
  for language in BOTH {
    let source = "class A extends B.c { m() {} } class D {}";
    let arena = Bump::new();
    let ast = parse_with_options(source, &arena, script(language)).unwrap();
    let NodeData::Program { statements } = ast.data(ast.root()) else {
      unreachable!();
    };
    let [first, second] = ast.children(statements) else {
      panic!("expected two statements");
    };
    let NodeData::ClassDeclaration {
      name: Some(name),
      super_class: Some(super_class),
      body,
      decorators: None,
      flags: ClassFlags::NONE,
    } = ast.data(*first)
    else {
      panic!("expected a derived class declaration");
    };
    assert_eq!(ast.identifier_name(name), "A");
    assert_eq!(shape(&ast, super_class), "(. B c)");
    assert_eq!(ast.children(body).len(), 1);
    assert_eq!(
      ast.span(*first),
      Span::new(0, at(source, " class D")),
      "{language:?}"
    );
    let NodeData::ClassDeclaration {
      super_class: None,
      body,
      ..
    } = ast.data(*second)
    else {
      panic!("expected a base class declaration");
    };
    assert!(ast.children(body).is_empty());
    assert_eq!(
      ast.span(*second),
      Span::new(at(source, "class D"), source.len())
    );
  }
}

#[test]
fn class_expressions_and_elements() {
  // ES2026 §15.7 ClassExpression；§15.7 ClassElementList 中的 §15.7 ClassElement 是 MethodDefinition
  // （§15.4）、§15.7 FieldDefinition、static 形式或空的 `;`。§15.7 ClassElementName 可以是标识符、
  // 字符串、数字或计算属性名；setter 的参数是 §15.4 PropertySetParameterList。
  for language in BOTH {
    assert_shapes_with_options(
      &[
        ("class {}", "(class)"),
        ("class C {}", "(class C)"),
        ("class extends B {}", "(class (extends B))"),
        ("class C extends f() {}", "(class C (extends (call f)))"),
        ("class extends {} {}", "(class (extends {}))"),
        ("class { ;; }", "(class)"),
        (
          "class { constructor(a) {} }",
          "(class (constructor constructor (function (a) {0})))",
        ),
        (
          "class { m() {} 'n'() {} 1() {} [k]() {} }",
          "(class (method m (function () {0})) (method \"n\" (function () {0})) (method 1 (function () {0})) (method [k] (function () {0})))",
        ),
        (
          "class { get a() { return 1; } set a(v) {} }",
          "(class (get a (function () {1})) (set a (function (v) {0})))",
        ),
        (
          "class { *g() {} async a() {} async *b() {} }",
          "(class (method g (function* () {0})) (method a (async function () {0})) (method b (async function* () {0})))",
        ),
        (
          "class { static m() {} static get [a]() {} static *g() {} static async *h() {} }",
          "(class (static method m (function () {0})) (static get [a] (function () {0})) (static method g (function* () {0})) (static method h (async function* () {0})))",
        ),
        (
          "class { a; b = 1; 'c' = 2; [d] = 3; static e; static [f] = 4 }",
          "(class (field a) (field b 1) (field \"c\" 2) (field [d] 3) (static field e) (static field [f] 4))",
        ),
        // 键名可以是保留字与上下文关键字。
        (
          "class { if() {} static; get; set = 1; async; await = 2 }",
          "(class (method if (function () {0})) (field static) (field get) (field set 1) (field async) (field await 2))",
        ),
      ],
      script(language),
    );
  }
}

#[test]
fn class_element_spans() {
  let source = "(class { static x = 1; m() {} })";
  let arena = Bump::new();
  let ast = parse_with_options(source, &arena, script(Language::JavaScript)).unwrap();
  let elements: Vec<_> = ast
    .node_data()
    .iter()
    .enumerate()
    .filter(|(_, data)| {
      matches!(
        data,
        NodeData::PropertyDefinition { .. } | NodeData::MethodDefinition { .. }
      )
    })
    .map(|(id, data)| (id, *data))
    .collect();
  let [
    (field, NodeData::PropertyDefinition { flags, .. }),
    (method, method_data),
  ] = elements.as_slice()
  else {
    panic!("expected a field and a method");
  };
  assert_eq!(*flags, ClassElementFlags::STATIC);
  // 字段的范围包括结尾的 `;`；方法的值从 `(` 开始。
  let span = |id: usize| ast.node_spans()[id];
  assert_eq!(
    span(*field),
    Span::new(at(source, "static"), at(source, " m("))
  );
  let NodeData::MethodDefinition {
    value,
    kind: MethodKind::Method,
    ..
  } = *method_data
  else {
    panic!("expected a method");
  };
  assert_eq!(
    span(*method),
    Span::new(at(source, "m("), at(source, " })"))
  );
  assert_eq!(
    ast.span(value),
    Span::new(at(source, "() {}"), at(source, " })"))
  );
}

#[test]
fn modifiers_are_names_unless_a_name_follows() {
  // `static`、`get`、`set`、`async` 之后能开始成员名时才是修饰符（Test262 `2e58f87d` 的
  // test/language/statements/class/elements/*-rs-*-identifier.js 系列）。`async` 与成员名之间
  // 不能换行（ES2026 §15.8 AsyncMethod），`static`、`get`、`set` 没有这个限制。
  for language in BOTH {
    assert_shapes_with_options(
      &[
        (
          "class { static() {} }",
          "(class (method static (function () {0})))",
        ),
        (
          "class { static static() {} }",
          "(class (static method static (function () {0})))",
        ),
        ("class { static\n x }", "(class (static field x))"),
        (
          "class { get\n x() {} }",
          "(class (get x (function () {0})))",
        ),
        (
          "class { async\n x() {} }",
          "(class (field async) (method x (function () {0})))",
        ),
        (
          "class { get\n *x() {} }",
          "(class (field get) (method x (function* () {0})))",
        ),
        (
          "class { static async *[a]() {} }",
          "(class (static method [a] (async function* () {0})))",
        ),
        (
          "class { static get static() {} }",
          "(class (static get static (function () {0})))",
        ),
      ],
      script(language),
    );
  }
  // 含转义的拼写不是修饰符（ES2026 §5.1.5）：`st\u0061tic x` 是字段 `static` 后同一行紧跟 `x`。
  let source = r"class C { st\u0061tic x }";
  assert_rejects(
    source,
    "x }",
    ParseErrorKind::UnexpectedToken {
      expected: TokenKind::Semi,
      found: TokenKind::Ident,
    },
    script(Language::JavaScript),
  );
}

#[test]
fn fields_end_at_semicolons_braces_or_line_breaks() {
  // Test262 `2e58f87d` 的 test/language/statements/class/elements/fields-asi-{1,2,5}.js：
  // 初始值按 AssignmentExpression 延续到下一行。
  for language in BOTH {
    assert_shapes_with_options(
      &[
        (
          "class { x = obj\n ['lol'] = 42 }",
          "(class (field x (= ([] obj \"lol\") 42)))",
        ),
        (
          "class { x = 'lol'\n [1] }",
          "(class (field x ([] \"lol\" 1)))",
        ),
        (
          "class { a = x\n in\n z\n b }",
          "(class (field a (in x z)) (field b))",
        ),
        ("class { x\n y }", "(class (field x) (field y))"),
        (
          "class { x\n *g() {} }",
          "(class (field x) (method g (function* () {0})))",
        ),
      ],
      script(language),
    );
    // fields-asi-3.js、fields-asi-4.js、fields-asi-same-line-{1,2}.js 与
    // syntax/early-errors/grammar-fields-same-line-error.js。
    for (source, needle, found) in [
      (
        "class C { x = 'string'\n [0]() {} }",
        "{} }",
        TokenKind::LBrace,
      ),
      ("class C { x = 42\n *gen() {} }", "{} }", TokenKind::LBrace),
      (
        "class C { field /* */ method(){} }",
        "method",
        TokenKind::Ident,
      ),
      (
        "class C { field = 1 /* */ method(){} }",
        "method",
        TokenKind::Ident,
      ),
      ("class C { x y }", "y }", TokenKind::Ident),
    ] {
      assert_rejects(
        source,
        needle,
        ParseErrorKind::UnexpectedToken {
          expected: TokenKind::Semi,
          found,
        },
        script(language),
      );
    }
  }
}

/// `class` 之后同一行紧跟名称时不是成员（ES2026 §15.7 ClassElement：字段名之后只能是初始值、`;`、`}` 或
/// 换行），而是前一个 class 缺少 `}`。tsc 同样在 `class` 处报 TS1068（parser.go `scanClassMemberStart`、
/// `parsingContextErrors`，基线 `parserErrorRecovery_ClassElement1.errors.txt`）。
#[test]
fn a_class_declaration_is_not_a_member() {
  for language in BOTH {
    for (source, found) in [
      ("class C { class D { a; } }", "class D"),
      ("class C {\n  a;\nclass D extends C {}", "class D"),
      ("class C { a() {} class yield {} }", "class yield"),
    ] {
      assert_rejects(
        source,
        found,
        ParseErrorKind::UnexpectedToken {
          expected: TokenKind::RBrace,
          found: TokenKind::Class,
        },
        script(language),
      );
    }
    // 名为 `class` 的成员
    for source in [
      "class C { class }",
      "class C { class; class = 1; static class; 'class' }",
      "class C { class() {} get class() {} static class() {} *class() {} }",
      "class C { class\nD\nclass\n}",
    ] {
      assert_accepts(source, script(language));
    }
  }
  for source in [
    "class C { class: T; class?: T; class!: T }",
    "class C { class<T>() {} class?() {} }",
  ] {
    assert_accepts(source, script(Language::TypeScript));
  }
}

#[test]
fn class_code_is_strict() {
  // ES2026 §11.2.2：class 的所有部分都是严格模式代码，类名与 `extends` 子句也是。
  let sloppy = script(Language::JavaScript);
  for (source, needle, kind) in [
    ("class let {}", "let", reserved("let")),
    ("class yield {}", "yield", reserved("yield")),
    ("(class static {})", "static", reserved("static")),
    (
      "class eval {}",
      "eval",
      ParseErrorKind::RestrictedBindingIdentifier,
    ),
    (
      "class C extends (function () { with (a) {} }) {}",
      "with",
      ParseErrorKind::WithInStrictMode,
    ),
    (
      "class C { m() { with (a) {} } }",
      "with",
      ParseErrorKind::WithInStrictMode,
    ),
    (
      "class C { m(a, a) {} }",
      "a) {}",
      ParseErrorKind::DuplicateParameter,
    ),
    (
      "class C { x = implements }",
      "implements",
      reserved("implements"),
    ),
  ] {
    assert_rejects(source, needle, kind, sloppy);
  }
  // 严格性不泄漏到 class 之后。
  assert_accepts("class C {} with (a) {}", sloppy);
  // 类名按外层的 `[Await]`、`[Yield]` 校验：Script 中的 `await` 不是保留字。
  assert_accepts("class await {}", sloppy);
  assert_rejects(
    "async function f() { class await {} }",
    "await {}",
    reserved("await"),
    sloppy,
  );
  assert_rejects(
    "class await {}",
    "await",
    reserved("await"),
    module(Language::JavaScript),
  );
}

#[test]
fn class_statement_positions() {
  // ES2026 §14：class 声明是 Declaration，可以出现在任何语句列表中，不能作子句。
  for language in BOTH {
    for source in [
      "{ class C {} }",
      "function f() { class C {} }",
      "switch (a) { default: class C {} }",
      "if (a) { class C {} }",
      "var f = () => { class C {} };",
    ] {
      assert_accepts(source, script(language));
    }
    // ExpressionStatement 不能以 `class` 开头（§14.5），括号中的 class 表达式可以。
    assert_accepts("(class {});", script(language));
    assert_rejects(
      "class {}",
      "{}",
      ParseErrorKind::UnexpectedToken {
        expected: TokenKind::Ident,
        found: TokenKind::LBrace,
      },
      script(language),
    );
  }
}

#[test]
fn class_names_are_lexical_declarations() {
  // ES2026 §8.2.4 LexicallyScopedDeclarations 包含 ClassDeclaration；§16.1.1、§14.2.1 等查重。
  // tsc 的重复声明来自 binder 的 `declareSymbol`（TS2300、TS2451），不是语法诊断。
  let js = script(Language::JavaScript);
  for (source, needle) in [
    ("let C; class C {}", "C {}"),
    ("class C {} var C;", "C;"),
    ("class C {} class C {}", "C {}"),
    ("{ class C {} { var C; } }", "C; }"),
    ("function f(C) { class C {} }", "C {}"),
  ] {
    let arena = Bump::new();
    let error = parse_with_options(source, &arena, js).unwrap_err();
    assert_eq!(
      (error.offset as usize, error.kind),
      (source.rfind(needle).unwrap(), ParseErrorKind::Redeclaration),
      "{source:?}"
    );
    assert_accepts(source, script(Language::TypeScript));
  }
  // class 表达式的名称只在 class 内绑定。
  for source in [
    "var c = class C {}; let C;",
    "class C { m() { let C; } }",
    "{ class C {} } let C;",
  ] {
    assert_accepts(source, js);
  }
}

#[test]
fn class_scope_binds_names() {
  // ES2026 §15.7.14 ClassDefinitionEvaluation：类表达式的名称在 classScope 中绑定，类体中的
  // 引用解析到它；类声明的名称是外层的词法声明。
  let arena = Bump::new();
  let source = "class D extends B { m() { D; } } var e = class E { m() { E; } }; E;";
  let tree = syntax::parse(source, &arena, script(Language::JavaScript)).unwrap();
  let model = semantic::analyze(&tree, AnalyzeOptions { check: true }).unwrap();
  let names = |text: &str| -> Vec<_> {
    model
      .names()
      .iter()
      .filter(|name| tree.ast().identifier_name(name.node) == text)
      .copied()
      .collect()
  };
  let [d_declaration, d_reference] = names("D")[..] else {
    panic!("expected two D names");
  };
  assert_eq!(
    binding(&model, &d_reference),
    Binding::Declaration(d_declaration.node)
  );
  let [e_name, e_inner, e_outer] = names("E")[..] else {
    panic!("expected three E names");
  };
  assert_eq!(
    model.scope(e_name.scope).unwrap().kind,
    ScopeKind::Class,
    "the class expression name binds in the class scope"
  );
  assert_eq!(binding(&model, &e_inner), Binding::Declaration(e_name.node));
  assert_eq!(binding(&model, &e_outer), Binding::Unresolved);
  assert_eq!(binding(&model, &names("B")[0]), Binding::Unresolved);
}

#[test]
fn constructors() {
  // ES2026 §15.7.1：PrototypePropertyNameList 中至多一个 "constructor"；constructor 不能是
  // SpecialMethod。名称按 PropName（StringValue）判断，计算属性名与 static 方法不是 constructor。
  for language in BOTH {
    assert_shapes_with_options(
      &[
        (
          "class { 'constructor'() {} }",
          "(class (constructor \"constructor\" (function () {0})))",
        ),
        (
          r"class { constru\u0063tor() {} }",
          "(class (constructor constructor (function () {0})))",
        ),
        (
          "class { ['constructor']() {} ['constructor']() {} }",
          "(class (method [\"constructor\"] (function () {0})) (method [\"constructor\"] (function () {0})))",
        ),
      ],
      script(language),
    );
  }
  let js = script(Language::JavaScript);
  // static constructor 只是普通 static 方法（§15.7.1 只限制 static 方法名 `prototype`）。
  assert_shapes_with_options(
    &[(
      "class { constructor() {} static constructor() {} }",
      "(class (constructor constructor (function () {0})) (static method constructor (function () {0})))",
    )],
    js,
  );
  // Test262 `2e58f87d` 的 test/language/statements/class/elements/syntax/early-errors/
  // grammar-class-body-ctor-duplicate.js 与 grammar-special-meth-ctor-*.js。
  for (source, needle, kind) in [
    (
      "class C { constructor() {} 'constructor'() {} }",
      "'constructor'",
      ParseErrorKind::DuplicateConstructor,
    ),
    (
      "class C { get constructor() {} }",
      "constructor",
      ParseErrorKind::InvalidConstructor,
    ),
    (
      "class C { set constructor(v) {} }",
      "constructor",
      ParseErrorKind::InvalidConstructor,
    ),
    (
      "class C { *constructor() {} }",
      "constructor",
      ParseErrorKind::InvalidConstructor,
    ),
    (
      "class C { async constructor() {} }",
      "constructor",
      ParseErrorKind::InvalidConstructor,
    ),
    (
      "class C { async *constructor() {} }",
      "constructor",
      ParseErrorKind::InvalidConstructor,
    ),
  ] {
    assert_rejects(source, needle, kind, js);
  }
  // TypeScript：重复 constructor 的 TS2392，以及 getter、setter、generator 形式的 TS1341、TS1360
  // 都来自 checker.go 的普通诊断，接受。`async`、`static` 修饰符的 constructor 由
  // grammarchecks.go 的 `checkGrammarModifiers` 报 TS1089。
  let ts = script(Language::TypeScript);
  for source in [
    "class C { constructor() {} constructor() {} }",
    "class C { get constructor() { return 1; } }",
    "class C { set constructor(v) {} }",
    "class C { *constructor() {} }",
    "class C { async *constructor() {} }",
    "class C { static get constructor() { return 1; } }",
  ] {
    assert_accepts(source, ts);
  }
  for source in [
    "class C { async constructor() {} }",
    "class C { static constructor() {} }",
    "class C { static 'constructor'() {} }",
    "class C { static async constructor() {} }",
  ] {
    let needle = if source.contains("'constructor'") {
      "'constructor'"
    } else {
      "constructor"
    };
    assert_rejects(source, needle, ParseErrorKind::InvalidConstructor, ts);
  }
}

#[test]
fn reserved_member_names() {
  // ES2026 §15.7.1：字段不能叫 `constructor`，static 方法和 static 字段不能叫 `prototype`。
  // Test262 `2e58f87d` 的 test/language/statements/class/elements/fields-*-propname-*.js 与
  // syntax/early-errors/grammar-static-*-prototype.js。计算属性名不受限制。
  let js = script(Language::JavaScript);
  for (source, needle, kind) in [
    (
      "class C { constructor; }",
      "constructor",
      ParseErrorKind::ClassFieldNamedConstructor,
    ),
    (
      "class C { 'constructor' = 1 }",
      "'constructor'",
      ParseErrorKind::ClassFieldNamedConstructor,
    ),
    (
      "class C { static constructor }",
      "constructor",
      ParseErrorKind::ClassFieldNamedConstructor,
    ),
    (
      "class C { static prototype }",
      "prototype",
      ParseErrorKind::StaticPrototype,
    ),
    (
      "class C { static 'prototype' = 1 }",
      "'prototype'",
      ParseErrorKind::StaticPrototype,
    ),
    (
      "class C { static prototype() {} }",
      "prototype",
      ParseErrorKind::StaticPrototype,
    ),
    (
      "class C { static get prototype() {} }",
      "prototype",
      ParseErrorKind::StaticPrototype,
    ),
    (
      "class C { static async *prototype() {} }",
      "prototype",
      ParseErrorKind::StaticPrototype,
    ),
  ] {
    assert_rejects(source, needle, kind, js);
  }
  for source in [
    "class C { prototype; prototype() {} static ['prototype'] = 1; ['constructor'] = 2 }",
    "class C { static ['prototype']() {} }",
  ] {
    assert_accepts(source, js);
  }
  // TypeScript：字符串 `"constructor"` 字段由 grammarchecks.go 的 `checkGrammarProperty` 报
  // TS18006；标识符 `constructor` 总是开始 ConstructorDeclaration，缺少 `(` 是解析错误。static
  // `prototype` 成员的 TS2699 来自 checker，接受。
  let ts = script(Language::TypeScript);
  for (source, needle) in [
    ("class C { constructor; }", "constructor"),
    ("class C { 'constructor' = 1 }", "'constructor'"),
    ("class C { static constructor = 1 }", "constructor"),
  ] {
    assert_rejects(
      source,
      needle,
      ParseErrorKind::ClassFieldNamedConstructor,
      ts,
    );
  }
  for source in [
    "class C { static prototype }",
    "class C { static prototype() {} }",
  ] {
    assert_accepts(source, ts);
  }
}

#[test]
fn arguments_in_field_initializers() {
  // ES2026 §15.7.1：FieldDefinition 的 Initializer 中 ContainsArguments 为假。ContainsArguments
  // 进入箭头函数，不进入普通函数与方法。Test262 `2e58f87d` 的
  // test/language/statements/class/elements/*-init-err-contains-arguments.js。
  let js = script(Language::JavaScript);
  for source in [
    "class C { x = arguments }",
    "class C { static x = arguments }",
    "class C { [a] = arguments }",
    "class C { x = () => arguments }",
    "class C { x = () => () => typeof arguments }",
    "class C { x = { arguments } }",
    "class C { x = a ? arguments : b }",
    r"class C { x = \u0061rguments }",
  ] {
    let needle = if source.contains(r"\u0061") {
      r"\u0061"
    } else {
      "arguments"
    };
    assert_rejects(
      source,
      needle,
      ParseErrorKind::ArgumentsInClassInitializer,
      js,
    );
  }
  for source in [
    "class C { x = function () { arguments; } }",
    "class C { x = { m() { arguments; } } }",
    "class C { x = class { m() { arguments; } } }",
    "class C { x = a.arguments }",
    "class C { x = { arguments: 1 } }",
    "class C { x = () => { arguments: ; } }",
    "class C { x = () => { arguments: for (;;) { break arguments; } } }",
    "class C { m() { arguments; } }",
    "class C { [arguments] = 1 }",
  ] {
    assert_accepts(source, js);
  }
  // TypeScript：checker.go 的 TS2815 是普通诊断，接受。
  assert_accepts(
    "class C { x = arguments; y = () => arguments }",
    script(Language::TypeScript),
  );
}

#[test]
fn field_initializer_context() {
  // 初始值按方法求值（ES2026 §15.7.10），可以使用 `new.target`。
  for language in BOTH {
    assert_accepts(
      "class C { x = new.target; y = () => new.target }",
      script(language),
    );
  }
}

#[test]
fn javascript_field_initializers_are_not_in_await_or_yield() {
  // ES2026 §15.7 FieldDefinition 写作 `Initializer[+In, ?Yield, ?Await]`，但 §15.7.10 把初始值包成
  // 普通函数，其中的 await、yield 无法求值。这里按规范缺陷 https://github.com/tc39/ecma262/issues/2437
  // 与 https://github.com/tc39/ecma262/issues/3333（尚未修正）建议的 `[~Yield, ~Await]` 解析。
  // Test262 `2e58f87d` 没有相应用例。
  let js = script(Language::JavaScript);
  let mjs = module(Language::JavaScript);
  // Script 中 `await` 是名称，其后的操作数是多余的 token。
  for source in [
    "async function f() { class C { x = await 1 } }",
    "async function f() { class C { static x = await 1 } }",
    "class A { static { class B { x = await 1 } } }",
  ] {
    assert_rejects(
      source,
      "1",
      ParseErrorKind::UnexpectedToken {
        expected: TokenKind::Semi,
        found: TokenKind::Number,
      },
      js,
    );
  }
  // Module 中 `await` 总是保留字（§13.1.1），顶层与 async 函数内一样。
  for source in [
    "class C { x = await 1 }",
    "class C { static x = await 1 }",
    "async function f() { class C { x = await } }",
  ] {
    assert_rejects(
      source,
      "await",
      ParseErrorKind::ReservedWordAsIdentifier,
      mjs,
    );
  }
  // class 代码严格，`yield` 总是保留字（§13.1.1）。
  for source in [
    "function* g() { class C { x = yield } }",
    "function* g() { class C { x = yield 0 } }",
    "function* g() { class C { static x = yield* a; } }",
  ] {
    for options in [js, mjs] {
      assert_rejects(
        source,
        "yield",
        ParseErrorKind::ReservedWordAsIdentifier,
        options,
      );
    }
  }
  // Script 中作名称的 `await`，外层是 async 函数或 static 块时也一样。
  for source in [
    "async function f() { class C { x = await; y = await (1); z = await => 1 } }",
    "async function f() { class C { x = () => await } }",
    "class A { static { class B { x = await } } }",
  ] {
    assert_accepts(source, js);
  }
  // 初始值中的函数有自己的上下文，计算属性名与初始值之后的代码沿用外层上下文。
  for source in [
    "async function f() { class C { x = async () => await 1; [await a] = 1 } await 1; }",
    "function* g() { class C { x = function* () { yield; }; [yield] = 1 } yield 1; }",
  ] {
    assert_accepts(source, js);
    assert_accepts(source, mjs);
  }
}

#[test]
fn typescript_field_initializers_are_not_in_await_or_yield() {
  // tsc 的 `parsePropertyDeclaration` 在 `[~Yield, ~Await, +In]` 中解析初始值，与外层无关。
  let ts = script(Language::TypeScript);
  // AwaitExpression 由 `isAwaitExpression` 的前瞻识别，`checkGrammarAwaitOrAwaitUsing` 报 TS1308：
  // `getThisContainer` 停在字段声明，不是顶层，模块中也一样。
  for (source, options) in [
    ("async function f() { class C { x = await g() } }", ts),
    ("async function f() { class C { static x = await 1 } }", ts),
    ("class C { x = await 1 }", ts),
    ("class C { x = await 1 }", module(Language::TypeScript)),
    (
      "let c = class { x = await 1 }",
      module(Language::TypeScript),
    ),
  ] {
    assert_rejects(
      source,
      "await",
      ParseErrorKind::AwaitExpressionOutsideAsyncFunction,
      options,
    );
  }
  // 容器是外层 static 块时报 TS18037（`getContainingFunctionOrClassStaticBlock` 不停在 class）。
  assert_rejects(
    "class A { static { class B { x = await 1 } } }",
    "await 1",
    ParseErrorKind::AwaitInStaticBlock,
    ts,
  );
  // 不开始 AwaitExpression 的 `await` 是名称，不在 await 上下文中，binder 不报错。
  for source in [
    "async function f() { class C { x = await; y = await (1) } }",
    "class A { static { class B { x = await } } }",
  ] {
    assert_accepts(source, ts);
  }
  // `yield` 只能是名称（class 代码严格，TS1213），或由 `isYieldExpression` 的前瞻解析成
  // YieldExpression（`checkGrammarYieldExpression` 的 TS1163），都是语法错误。
  for source in [
    "function* g() { class C { x = yield } }",
    "function* g() { class C { x = yield 0 } }",
    "function* g() { class C { static x = yield; } }",
  ] {
    assert_rejects(
      source,
      "yield",
      ParseErrorKind::ReservedWordAsIdentifier,
      ts,
    );
  }
  // 函数边界照常：箭头函数与函数表达式有自己的上下文；计算属性名沿用外层的上下文。
  for source in [
    "async function f() { class C { x = async () => await 1 } }",
    "function* g() { class C { x = function* () { yield 1; } } }",
    "async function f() { class C { [await a]() {} } }",
    "function* g() { class C { [yield]() {} } }",
  ] {
    assert_accepts(source, ts);
  }
}

#[test]
fn typescript_modifier_words_as_names() {
  // TypeScript 的修饰符、类型参数与 `implements` 见 `class_members_ts` 模块。
  let ts = script(Language::TypeScript);
  // 修饰符之后换行时，它只是字段名（`nextTokenIsOnSameLineAndCanFollowModifier`）。
  assert_shapes_with_options(
    &[
      ("class { public\n x }", "(class (field public) (field x))"),
      ("class { readonly = 1 }", "(class (field readonly 1))"),
      ("class { [key] = 1 }", "(class (field [key] 1))"),
    ],
    ts,
  );
  // JavaScript 中这些词只是名称：`public x` 是同一行的两个字段名。
  assert_rejects(
    "class C { public x }",
    "x }",
    ParseErrorKind::UnexpectedToken {
      expected: TokenKind::Semi,
      found: TokenKind::Ident,
    },
    script(Language::JavaScript),
  );
}

#[test]
fn class_nesting_counts_one_level() {
  // 整个 class 计一层嵌套深度，深层嵌套的 class 不会耗尽调用栈。
  let depth = 300;
  let source = format!(
    "{}0{}",
    "(class extends ".repeat(depth),
    " {})".repeat(depth)
  );
  let arena = Bump::new();
  let error = parse_with_options(&source, &arena, script(Language::JavaScript)).unwrap_err();
  assert!(
    matches!(error.kind, ParseErrorKind::NestingTooDeep { .. }),
    "{error}"
  );
  let options = ParseOptions {
    max_nesting_depth: 3,
    ..script(Language::JavaScript)
  };
  // 语句列表里的 class 声明计一层，方法体的语句列表不计层，`return` 的表达式计一层。
  assert_accepts("class C { m() { return 1; } }", options);
  assert!(parse_with_options("class C { m() { return ((1)); } }", &arena, options).is_err());
}

#[test]
fn class_definition_early_errors() {
  // ES2026 §15.7.1：ClassTail、ClassBody、ClassElement、FieldDefinition、ClassElementName 与
  // ClassStaticBlockBody 的早期错误，逐条一例。EE#1 是“没有 ClassHeritage 时 constructor 不能
  // HasDirectSuper”，其算法的三步计为 §15.7.1 EE#2、§15.7.1 EE#3、§15.7.1 EE#4，由同一例覆盖。
  // EE#7、EE#8 是非 static 方法，EE#9、EE#10 是 static 方法，EE#11 是非 static 字段，EE#12 是
  // static 字段。对照：有 ClassHeritage 时可以 `super()`；getter 与 setter 可以共用私有名；
  // static 方法可以叫 `constructor`，非 static 字段可以叫 `prototype`；普通函数中的 `arguments`
  // 不属于字段初始值。
  use ParseErrorKind::{
    ArgumentsInClassInitializer, AwaitInStaticBlock, ClassFieldNamedConstructor,
    DuplicateConstructor, DuplicateLabel, DuplicatePrivateName, InvalidConstructor,
    PrivateConstructorName, Redeclaration, StaticPrototype, SuperCallNotAllowed,
    UndefinedBreakTarget, UndefinedContinueTarget,
  };
  let cases = [
    // §15.7.1 EE#1
    (
      "class C { constructor() { super(); } }",
      "super",
      SuperCallNotAllowed,
    ),
    // §15.7.1 EE#5
    (
      "class C { constructor() {} constructor() {} }",
      "constructor() {} }",
      DuplicateConstructor,
    ),
    // §15.7.1 EE#6
    ("class C { #a; #a; }", "#a; }", DuplicatePrivateName),
    // §15.7.1 EE#7
    (
      "class C extends B { m() { super(); } }",
      "super",
      SuperCallNotAllowed,
    ),
    // §15.7.1 EE#8
    (
      "class C { get constructor() {} }",
      "constructor",
      InvalidConstructor,
    ),
    // §15.7.1 EE#8
    (
      "class C { *constructor() {} }",
      "constructor",
      InvalidConstructor,
    ),
    // §15.7.1 EE#8
    (
      "class C { async constructor() {} }",
      "constructor",
      InvalidConstructor,
    ),
    // §15.7.1 EE#9
    (
      "class C extends B { static m() { super(); } }",
      "super",
      SuperCallNotAllowed,
    ),
    // §15.7.1 EE#10
    (
      "class C { static prototype() {} }",
      "prototype",
      StaticPrototype,
    ),
    // §15.7.1 EE#11
    (
      "class C { constructor; }",
      "constructor",
      ClassFieldNamedConstructor,
    ),
    // §15.7.1 EE#11
    (
      "class C { 'constructor' = 1; }",
      "'constructor'",
      ClassFieldNamedConstructor,
    ),
    // §15.7.1 EE#12
    (
      "class C { static prototype; }",
      "prototype",
      StaticPrototype,
    ),
    // §15.7.1 EE#12
    (
      "class C { static constructor = 1; }",
      "constructor",
      ClassFieldNamedConstructor,
    ),
    // §15.7.1 EE#13
    (
      "class C { x = arguments; }",
      "arguments",
      ArgumentsInClassInitializer,
    ),
    // §15.7.1 EE#14
    (
      "class C extends B { x = super(); }",
      "super",
      SuperCallNotAllowed,
    ),
    // §15.7.1 EE#15
    (
      "class C { #constructor; }",
      "#constructor",
      PrivateConstructorName,
    ),
    // §15.7.1 EE#16
    (
      "class C { static { let a; let a; } }",
      "a; } }",
      Redeclaration,
    ),
    // §15.7.1 EE#17
    (
      "class C { static { let a; var a; } }",
      "a; } }",
      Redeclaration,
    ),
    // §15.7.1 EE#18
    ("class C { static { a: a: ; } }", "a: ;", DuplicateLabel),
    // §15.7.1 EE#19
    (
      "a: { class C { static { break a; } } }",
      "break",
      UndefinedBreakTarget,
    ),
    // §15.7.1 EE#20
    (
      "x: while (y) { class C { static { continue x; } } }",
      "continue",
      UndefinedContinueTarget,
    ),
    // §15.7.1 EE#21
    (
      "class C { static { arguments; } }",
      "arguments",
      ArgumentsInClassInitializer,
    ),
    // §15.7.1 EE#22
    (
      "class C extends B { static { super(); } }",
      "super",
      SuperCallNotAllowed,
    ),
    // §15.7.1 EE#23
    ("class C { static { await; } }", "await", AwaitInStaticBlock),
  ];
  assert_javascript_early_errors(
    &cases,
    &[
      "class C extends B { constructor() { super(); } }",
      "class C { get #a() {} set #a(v) {} }",
      "class C { static constructor() {} prototype; }",
      "class C { x = function () { return arguments; }; }",
      "class C { static { function f() { arguments; } } }",
    ],
  );
}
