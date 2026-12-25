//! 私有成员与私有名称：ES2026 §12.7 PrivateIdentifier、§15.7 的私有字段、方法与访问器、§13.3
//! `object.#name`、§13.10 `#name in object`，以及 §15.7.1、§16.1.1 的 PrivateBoundIdentifiers 查重与
//! AllPrivateIdentifiersValid。TypeScript main（核对时为 `a2287367`）：重复与未声明的私有名由
//! binder、checker 报普通诊断，接受；类体之外的 `#x in o`（grammarchecks.go 的
//! `checkGrammarPrivateIdentifierExpression`）与 `#constructor`（binder 的 `checkPrivateIdentifier`）
//! 是语法类诊断，拒绝。

use super::expressions::assert_shapes_with_options;
use crate::semantic::{self, AnalyzeOptions};
use crate::{Language, ParseErrorKind, ParseOptions, parse_with_options, syntax};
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

fn undeclared(_: &str) -> ParseErrorKind {
  ParseErrorKind::UndeclaredPrivateName
}

fn duplicate(_: &str) -> ParseErrorKind {
  ParseErrorKind::DuplicatePrivateName
}

#[test]
fn private_members() {
  for language in BOTH {
    assert_shapes_with_options(
      &[
        (
          "class { #x = 1; static #s; #m() { return this.#x; } }",
          "(class (field #x 1) (static field #s) (method #m (function () {1})))",
        ),
        (
          "class { get #a() {} set #a(v) {} static async *#g() {} #if; }",
          "(class (get #a (function () {0})) (set #a (function (v) {0})) (static method #g (async function* () {0})) (field #if))",
        ),
        // `static`、`get`、`async` 之后的私有名称开始成员名。
        (
          "class { static #x; get #y() {} async #z() {} *#w() {} }",
          "(class (static field #x) (get #y (function () {0})) (method #z (async function () {0})) (method #w (function* () {0})))",
        ),
        (
          "class { #x; m(o) { return #x in o && o.#x.y; } }",
          "(class (field #x) (method m (function (o) {1})))",
        ),
      ],
      script(language),
    );
    for source in [
      // 引用可以出现在声明之前，也可以出现在嵌套函数、箭头函数与嵌套 class 中。
      "class C { m() { return this.#x; } #x; }",
      "class C { #x; m() { return () => function () { return o => o.#x; }; } }",
      "class C { #x; m() { return class { n(o) { return o.#x && #x in o; } }; } }",
      "class C { static #s() {} static m() { C.#s(); } }",
      // 名称部分可以含转义，按解码后的名称匹配。
      r"class C { #a; m() { this.#a; this.#\u{61}; } }",
      // `#x in o` 的各种合法位置（ES2026 §13.10、§13.11）。
      "class C { #x; m(o) { #x in o; a == #x in o; #x in o in p; (#x in o); for (;#x in o;) ; } }",
      // getter 与 setter 同为 static 或同为非 static 时可以同名（§15.7.1）。
      "class C { get #a() {} set #a(v) {} static get #b() {} static set #b(v) {} }",
      "class C { set #a(v) {} get #a() {} }",
      // 计算属性名中的引用属于本类（类体内）。
      "class C { #x; [this.#x]() {} }",
    ] {
      assert_accepts(source, script(language));
    }
  }
}

#[test]
fn private_names_only_follow_a_dot_or_precede_in() {
  // ES2026 §13.10 `[+In] PrivateIdentifier in ShiftExpression`：只能直接作 `in` 的左项，不能加
  // 括号，不能作其他运算的操作数，也不能出现在 `[~In]` 的 `for` 初始化中。
  for language in BOTH {
    for (source, needle) in [
      ("class C { #x; m() { #x; } }", "#x; }"),
      ("class C { #x; m(o) { (#x) in o; } }", "#x)"),
      ("class C { #x; m(o) { 1 + #x in o; } }", "#x in"),
      ("class C { #x; m(o) { !#x in o; } }", "#x in"),
      ("class C { #x; #y; m(o) { #x in #y in o; } }", "#y in"),
      ("class C { #x; m(o) { #x instanceof o; } }", "#x instanceof"),
      ("class C { #x; m(o) { for (#x in o;;) ; } }", "#x in"),
      ("class C { #x; m() { return #x; } }", "#x; }"),
    ] {
      assert_rejects(
        source,
        needle,
        ParseErrorKind::UnexpectedPrivateName,
        script(language),
      );
    }
    // 对象字面量的属性名不能是私有名称（tsc 的 grammarchecks.go 同样报语法类诊断）。
    for (source, needle) in [
      ("({ #x: 1 });", "#x"),
      ("({ get #x() {} });", "#x"),
      ("var { #x: a } = o;", "#x"),
    ] {
      assert_rejects(
        source,
        needle,
        ParseErrorKind::ExpectedPropertyName,
        script(language),
      );
    }
    // `#` 与名称之间不能有空白（Test262 `grammar-privatename-whitespace-error-*.js`）。
    assert_rejects(
      "class C { # x; }",
      "#",
      ParseErrorKind::InvalidCharacter { character: '#' },
      script(language),
    );
  }
}

#[test]
fn private_names_outside_class_bodies() {
  // ES2026 §16.1.1 AllPrivateIdentifiersValid：类体之外没有私有名称的声明。`extends` 子句在类体
  // 之外（Test262 `grammar-private-environment-on-class-heritage*.js`）。
  let js = script(Language::JavaScript);
  for (source, needle) in [
    ("var a = b.#c;", "#c"),
    ("function f(o) { return #x in o; }", "#x"),
    ("class C extends (o => o.#x) { #x; }", "#x)"),
    ("class C extends B { #x; m() { super.#x; } }", "#x; } }"),
  ] {
    let kind = if source.contains("super") {
      ParseErrorKind::ExpectedPropertyName
    } else {
      ParseErrorKind::PrivateNameOutsideClass
    };
    assert_rejects(source, needle, kind, js);
  }
  // TypeScript：`#x in o` 由 grammarchecks.go 的 `checkGrammarPrivateIdentifierExpression` 拒绝。
  // `o.#x` 在 checker.go 的 `checkPropertyAccessExpressionOrQualifiedName` 中只在 `o` 是 any 类型时报
  // 语法类诊断，其余是普通诊断，单文件无法判定，一律接受
  // （conformance/classes/members/privateNames/privateNameNotAccessibleOutsideDefiningClass.ts 等 9 个
  // 用例）；`super.#x` 是 checker 的普通诊断，接受。
  let ts = script(Language::TypeScript);
  assert_rejects(
    "function f(o) { return #x in o; }",
    "#x",
    ParseErrorKind::PrivateNameOutsideClass,
    ts,
  );
  for source in [
    "var a = b.#c;",
    "a.#b = 1; a.#b++; a.#b();",
    "class C extends (o => o.#x) { #x; }",
    "class A { #m() {} } new A().#m = 1;",
  ] {
    assert_accepts(source, ts);
  }
  assert_accepts("class C extends B { #x; m() { super.#x; } }", ts);
}

#[test]
fn undeclared_private_names() {
  // ES2026 §15.7.1 与 §16.1.1：每个引用都要有外层 class 的声明；未解析的引用交给外层 class，
  // 最外层仍未解析时报告源码中最早的一处。
  let js = script(Language::JavaScript);
  for (source, needle, name) in [
    ("class C { m() { this.#y; } }", "#y", "y"),
    ("class C { #x; m(o) { return #y in o; } }", "#y", "y"),
    ("class C { m() { class D { #y; } this.#y; } }", "#y;", "y"),
    ("class C { m() { this.#b; this.#a; } }", "#b", "b"),
    (
      "class C { m() { class D { n() { this.#z; } } } #x; }",
      "#z",
      "z",
    ),
    (
      "class C { #x; } class D { m() { this.#x; } }",
      "#x; } }",
      "x",
    ),
  ] {
    assert_rejects(source, needle, undeclared(name), js);
    // TypeScript：checker 的普通诊断（TS2339、TS18013 等），接受。
    assert_accepts(source, script(Language::TypeScript));
  }
  // 内层 class 可以引用外层 class 的私有名称，外层也能看到内层引用、在外层声明的名称。
  assert_accepts("class C { m() { class D { n() { this.#x; } } } #x; }", js);
}

#[test]
fn duplicate_private_names() {
  // ES2026 §15.7.1：PrivateBoundIdentifiers 不能重复，同为 static 或同为非 static 的一对 getter、
  // setter 除外。Test262 `2e58f87d` 的 grammar-privatemeth-duplicate-*.js 与
  // fields-duplicate-privatenames.js。
  let js = script(Language::JavaScript);
  for (source, needle) in [
    ("class C { #x; #x; }", "#x"),
    ("class C { #x; #x() {} }", "#x"),
    ("class C { #x() {} static #x; }", "#x"),
    ("class C { get #x() {} get #x() {} }", "#x"),
    ("class C { set #x(v) {} set #x(v) {} }", "#x"),
    ("class C { get #x() {} static set #x(v) {} }", "#x"),
    ("class C { get #x() {} set #x(v) {} #x; }", "#x"),
    ("class C { #x; get #x() {} }", "#x"),
  ] {
    assert_rejects(source, needle, duplicate("x"), js);
    assert_accepts(source, script(Language::TypeScript));
  }
  // 有多组冲突时报告最早的一处冲突项；不同 class 的同名声明互不影响。
  assert_rejects("class C { #b; #a; #a; #b; }", "#a", duplicate("a"), js);
  assert_accepts("class C { #x; m() { class D { #x; } } }", js);
  // 长列表走排序路径。
  let names: String = (0..20).map(|i| format!("#p{i}; ")).collect();
  assert_accepts(&format!("class C {{ {names} }}"), js);
  assert_rejects(
    &format!("class C {{ {names}#p7; }}"),
    "#p7",
    duplicate("p7"),
    js,
  );
}

#[test]
fn private_name_early_errors() {
  // `#constructor`（ES2026 §15.7.1；tsc 的 TS18012）在两种模式下都拒绝。
  for language in BOTH {
    for source in [
      "class C { #constructor; }",
      "class C { #constructor() {} }",
      "class C { static #constructor() {} }",
      r"class C { #constructor; }",
    ] {
      assert_rejects(
        source,
        "#",
        ParseErrorKind::PrivateConstructorName,
        script(language),
      );
    }
  }
  // 严格代码中 `delete` 的操作数不能是 `o.#x`（ES2026 §13.5.1.1，括号内亦然）；tsc 的 TS18011
  // 来自 checker，TypeScript 接受。
  for source in [
    "class C { #x; m() { delete this.#x; } }",
    "class C { #x; m() { delete ((this.#x)); } }",
  ] {
    assert_rejects(
      source,
      "this",
      ParseErrorKind::DeletePrivateName,
      script(Language::JavaScript),
    );
    assert_accepts(source, script(Language::TypeScript));
  }
  assert_accepts(
    "class C { #x; m() { delete this.#x.y; } }",
    script(Language::JavaScript),
  );
  // `.` 之后的 `#` 必须紧跟名称。
  assert_rejects(
    "class C { #x; m() { this.#x.#; } }",
    "#;",
    ParseErrorKind::InvalidCharacter { character: '#' },
    script(Language::JavaScript),
  );
}

#[test]
fn typescript_assignments_to_private_methods() {
  // checker.go `checkPropertyAccessExpressionOrQualifiedName`：赋值目标是 `object.#name`、按词法作用域
  // 找到的声明是方法时报 TS2803（`grammarErrorOnNode`），与 `object` 的类型无关；目标的判定见
  // ast/utilities.go `GetAssignmentTarget`。报错位置是引用处的 `#m`（下列源码中最后一个 `#m`）。
  let ts = script(Language::TypeScript);
  for source in [
    "class A { #m() {} f(a: A) { a.#m = () => {}; } }",
    "class A { static #m() {} f() { A.#m++; } }",
    "class A { static #m() {} f() { --A.#m; } }",
    "class A { #m() {} f() { this.#m += 1; } }",
    "class A { #m() {} f() { this.#m ??= 1; } }",
    "class A { #m() {} f() { (this.#m)! = 1; } }",
    "class A { #m() {} f() { ({ x: this.#m } = { x: 1 }); } }",
    "class A { #m() {} f() { [this.#m = 1] = []; } }",
    "class A { #m() {} f() { [...this.#m] = []; } }",
    "class A { #m() {} f() { ({ ...this.#m } = {}); } }",
    "class A { #m() {} f() { for (this.#m of []); } }",
    "class A { #m() {} f() { for (this.#m in {}); } }",
    "const C = class { #m() {} f() { this.#m = console.log; } };",
    // 内层 class 没有声明 `#m`，引用属于外层的方法。
    "class A { #m() {} f() { class B { g() { this.#m = 2; } } } }",
    // 第一个同名声明（`ValueDeclaration`）是方法。
    "class A { #m() {} #n = 1; f() { this.#m = 2; } }",
  ] {
    assert_rejects(source, "#m", ParseErrorKind::PrivateMethodAssignment, ts);
  }
  // 引用可以先于声明，类体结束时判定；同一类体中报最早的一处。
  assert_rejects(
    "class A { f() { this.#m = 1; this.#m = 2; } #m() {} }",
    "#m = 1",
    ParseErrorKind::PrivateMethodAssignment,
    ts,
  );
  // 读取与调用、字段与访问器、`as` 断言之内的目标、内层同名声明遮蔽外层的方法：都接受（访问器的
  // 只读性由 checker 报普通诊断）。
  for source in [
    "class A { #m() {} f() { let x = this.#m; this.#m(); } }",
    "class A { #x = 1; f() { this.#x = 2; this.#x++; } }",
    "class A { get #g() { return 1; } f() { this.#g = 1; } }",
    "class A { #m() {} f() { (this.#m as any) = 1; } }",
    "class A { #m() {} f() { class B { #m = 1; g() { this.#m = 2; } } } }",
  ] {
    assert_accepts(source, ts);
  }
  // JavaScript：运行时抛 TypeError，不是早期错误。
  assert_accepts(
    "class A { #m() {} f() { this.#m = 1; } }",
    script(Language::JavaScript),
  );
  let source = "class A { #method() {} f() { this.#method = 1; } }";
  let arena = Bump::new();
  let error = parse_with_options(source, &arena, ts).expect_err("TS2803");
  assert_eq!(error.name(source).as_deref(), Some("method"));
  assert!(error.display_with(source).to_string().contains("'#method'"));
}

#[test]
fn private_names_are_not_bindings() {
  // 私有名称不参加文件内的名称绑定（semantic 模型只记录标识符）。
  let arena = Bump::new();
  let source = "class C { #x; m() { return #x in this && this.#x; } }";
  let tree = syntax::parse(source, &arena, script(Language::JavaScript)).unwrap();
  let model = semantic::analyze(&tree, AnalyzeOptions { check: true }).unwrap();
  let names: Vec<_> = model
    .names()
    .iter()
    .map(|name| tree.ast().identifier_name(name.node))
    .collect();
  assert_eq!(names, ["C"]);
}
