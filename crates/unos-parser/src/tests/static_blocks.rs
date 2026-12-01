//! class 的 static 初始化块：ES2026 §15.7 ClassStaticBlock 与 §15.7.1 ClassStaticBlockBody 的早期
//! 错误。TypeScript main（核对时为 `a2287367`）`tsc/internal/parser/parser.go` 的
//! `parseClassStaticBlockDeclaration` 在 `[~Yield, +Await]` 中解析块体；`await`、`return`、
//! `for await` 由 grammarchecks.go 与 checker.go 的语法类诊断拒绝（TS18037、TS18041、TS18038），
//! `arguments` 与 `super()` 由 checker 报普通诊断，TypeScript 模式接受。

use super::expressions::assert_shapes_with_options;
use crate::ast::{NodeData, Span};
use crate::semantic::{self, AnalyzeOptions, ScopeKind};
use crate::{Language, ParseErrorKind, ParseOptions, SourceType, parse_with_options, syntax};
use bumpalo::Bump;

const BOTH: [Language; 2] = [Language::JavaScript, Language::TypeScript];

fn script(language: Language) -> ParseOptions {
  ParseOptions {
    language,
    ..ParseOptions::default()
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
    (error.offset, error.kind),
    (at(source, needle), kind),
    "{source:?} with {options:?}"
  );
}

fn reserved(name: &str) -> ParseErrorKind {
  ParseErrorKind::ReservedWordAsIdentifier {
    name: name.to_owned(),
  }
}

#[test]
fn static_blocks() {
  for language in BOTH {
    assert_shapes_with_options(
      &[
        ("class { static {} }", "(class (static-block 0))"),
        (
          "class { static { a(); let b; } static\n{} static() {} }",
          "(class (static-block 2) (static-block 0) (method static (function () {0})))",
        ),
      ],
      script(language),
    );
    let source = "(class { static { this; } });";
    let arena = Bump::new();
    let ast = parse_with_options(source, &arena, script(language)).unwrap();
    let block = ast
      .node_data()
      .iter()
      .position(|data| matches!(data, NodeData::StaticBlock { .. }))
      .unwrap();
    assert_eq!(
      ast.node_spans()[block],
      Span::new(at(source, "static"), at(source, " });"))
    );
    // `this`、`new.target`、`super.x` 与箭头函数中的 `await` 名称（Test262 `2e58f87d` 的
    // test/language/statements/class/static-init-expr-*.js、static-init-super-property.js 与
    // static-init-await-binding-valid.js）。
    for source in [
      "class C { static { this.x = new.target; } }",
      "class C extends B { static { super.x(); } }",
      "class C { static { (() => { class await {} }); } }",
      "class C { static { var f = function await() {}; } }",
      "class C { static { async () => await 1; } }",
      "class C { static { x: while (a) { break x; } } }",
      "class C { static { var a; } static { var a; } }",
      "function f() { class C { static { var f; } } }",
    ] {
      assert_accepts(source, script(language));
    }
  }
}

#[test]
fn static_block_early_errors() {
  // ES2026 §15.7.1 ClassStaticBlockBody：块体有自己的作用域与标签、break、continue 边界，不能
  // Contains await，`[~Return]`，`await` 不能作名称。Test262 `2e58f87d` 的
  // test/language/statements/class/static-init-invalid-*.js 与 static-init-await-binding-invalid.js。
  for language in BOTH {
    let options = script(language);
    for (source, needle, kind) in [
      (
        "class C { static { return; } }",
        "return",
        ParseErrorKind::ReturnOutsideFunction,
      ),
      (
        "async function f() { class C { static { await 0; } } }",
        "await",
        ParseErrorKind::AwaitInStaticBlock,
      ),
      (
        "class C { static { for await (x of y) ; } }",
        "await",
        ParseErrorKind::AwaitInStaticBlock,
      ),
      // 嵌套 class 的计算属性名属于块体（ES2026 §15.7.2 ComputedPropertyContains）。
      (
        "class C { static { class D { [await x]() {} } } }",
        "await",
        ParseErrorKind::AwaitInStaticBlock,
      ),
      // 块体在 `[+Await]` 中，`await;` 是缺少操作数前就已出错的 AwaitExpression。
      (
        "class C { static { await; } }",
        "await",
        ParseErrorKind::AwaitInStaticBlock,
      ),
      (
        "class C { static { class await {} } }",
        "await {}",
        reserved("await"),
      ),
      (
        "class C { static { await: ; } }",
        "await",
        reserved("await"),
      ),
      ("class C { static { yield; } }", "yield", reserved("yield")),
      (
        "x: while (a) { class C { static { break x; } } }",
        "break",
        ParseErrorKind::UndefinedBreakTarget,
      ),
      (
        "while (a) { class C { static { continue; } } }",
        "continue",
        ParseErrorKind::ContinueOutsideIteration,
      ),
      (
        "class C { static { x: x: ; } }",
        "x: ;",
        ParseErrorKind::DuplicateLabel {
          name: "x".to_owned(),
        },
      ),
    ] {
      assert_rejects(source, needle, kind, options);
    }
  }
  // 词法名查重（§15.7.1），只在 JavaScript 模式下报告。
  let js = script(Language::JavaScript);
  for (source, needle) in [
    ("class C { static { let a; let a; } }", "a; }"),
    ("class C { static { let a; var a; } }", "a; }"),
  ] {
    let arena = Bump::new();
    let error = parse_with_options(source, &arena, js).unwrap_err();
    assert_eq!(
      (error.offset, error.kind),
      (
        source.rfind(needle).unwrap(),
        ParseErrorKind::Redeclaration {
          name: "a".to_owned()
        }
      ),
      "{source:?}"
    );
  }
  // ContainsArguments 与 Contains SuperCall：JavaScript 拒绝，tsc 由 checker 报普通诊断
  // （TS2815、TS2337），TypeScript 接受。Test262 static-init-invalid-arguments.js、
  // static-init-invalid-super-call.js 与 static-init-arguments-{functions,methods,label}.js。
  for (source, needle, kind) in [
    (
      "class C { static { arguments; } }",
      "arguments",
      ParseErrorKind::ArgumentsInClassInitializer,
    ),
    (
      "class C { static { () => arguments; } }",
      "arguments",
      ParseErrorKind::ArgumentsInClassInitializer,
    ),
    (
      "class C extends B { static { super(); } }",
      "super",
      ParseErrorKind::SuperCallNotAllowed,
    ),
  ] {
    assert_rejects(source, needle, kind, js);
    assert_accepts(source, script(Language::TypeScript));
  }
  for source in [
    "class C { static { (function () { arguments; }); ({ m() { arguments; } }); } }",
    "class C { static { arguments: for (;;) { break arguments; } } }",
  ] {
    assert_accepts(source, js);
  }
}

#[test]
fn static_blocks_have_their_own_scope() {
  // 块体是 var 作用域（ES2026 §15.7.11 ClassStaticBlockDefinitionEvaluation 按函数求值）：var 名
  // 不提升到外层，与外层的词法名不冲突。
  let js = script(Language::JavaScript);
  assert_accepts("let a; class C { static { var a; } }", js);
  let arena = Bump::new();
  let source = "class C { static { var a; a; } }";
  let tree = syntax::parse(source, &arena, js).unwrap();
  let model = semantic::analyze(&tree, AnalyzeOptions { check: true }).unwrap();
  let names: Vec<_> = model
    .names()
    .iter()
    .filter(|name| tree.ast().identifier_name(name.node) == "a")
    .collect();
  let [declaration, reference] = names[..] else {
    panic!("expected two names");
  };
  assert_eq!(
    model.scope(declaration.scope).unwrap().kind,
    ScopeKind::StaticBlock
  );
  assert_eq!(
    reference.resolution,
    semantic::BindingResolution::Declaration(declaration.node)
  );
  // Module 中同样如此；TypeScript 不记录声明名。
  let module = ParseOptions {
    source_type: SourceType::Module,
    ..js
  };
  assert_accepts("let a; class C { static { var a; } }", module);
}
