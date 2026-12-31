//! [`SourceType::CommonJs`]：顶层是 CommonJS 包装函数的函数体。
//!
//! ECMA-262 没有定义 CommonJS，依据是 Node.js 的模块包装函数
//! （<https://nodejs.org/api/modules.html#the-module-wrapper>，实现是 `vm.compileFunction`）：普通函数的
//! FunctionBody，形参是 `exports, require, module, __filename, __dirname`。各用例的接受与拒绝都已用
//! Node.js 26.13.1 的 `vm.compileFunction(source, 形参)` 核对。
//!
//! 与 Yuku 有两处不同：Yuku 不检查与形参同名的词法声明；它的 `.commonjs` 不分语言，TypeScript 的顶层也
//! 可以有 `return`，这里以 tsc 为准。

use super::recovery::{assert_recovers, assert_statements};
use super::{Binding, assert_early_errors_with, binding};
use crate::ParseErrorKind::{
  self, BreakOutsideIteration, ExpectedExpression, ImportMetaOutsideModule,
  ModuleDeclarationOutsideModule, NewTargetOutsideFunction, Redeclaration, ReturnOutsideFunction,
  SuperCallNotAllowed, SuperPropertyNotAllowed, UsingAtScriptTopLevel, WithInStrictMode,
};
use crate::ast::NodeId;
use crate::semantic::{self, AnalyzeOptions, ScopeKind};
use crate::{
  Language, ParseError, ParseOptions, Proposals, SourceType, estree, parse_with_options, syntax,
};
use bumpalo::Bump;

fn commonjs(language: Language) -> ParseOptions {
  ParseOptions::default()
    .with_language(language)
    .with_source_type(SourceType::CommonJs)
}

fn error(source: &str, options: ParseOptions) -> Option<ParseError> {
  parse_with_options(source, &Bump::new(), options).err()
}

/// 位于 `needle` 最后一次出现处的诊断。
fn last(source: &str, needle: &str, kind: ParseErrorKind) -> ParseError {
  let offset = source.rfind(needle).unwrap().try_into().unwrap();
  ParseError { offset, kind }
}

/// `[+Return]`、`new.target`（ES2026 §15.2.1：FunctionBody 可以含 NewTarget）与顶层的 `using`，在 Script
/// 中都是错误。箭头函数沿用外层的 `new.target`。
#[test]
fn top_level_is_a_function_body() {
  let cases: &[(&str, &str, ParseErrorKind)] = &[
    ("return;", "return", ReturnOutsideFunction),
    ("return a + b", "return", ReturnOutsideFunction),
    ("a; { return 1 }", "return", ReturnOutsideFunction),
    ("if (a) return; else b;", "return", ReturnOutsideFunction),
    ("while (a) return", "return", ReturnOutsideFunction),
    ("for (;;) { return }", "return", ReturnOutsideFunction),
    ("try { return } finally {}", "return", ReturnOutsideFunction),
    (
      "switch (a) { case 1: return }",
      "return",
      ReturnOutsideFunction,
    ),
    ("a: return", "return", ReturnOutsideFunction),
    ("'use strict'; return", "return", ReturnOutsideFunction),
    (
      "#!/usr/bin/env node\nreturn",
      "return",
      ReturnOutsideFunction,
    ),
    ("new.target", "new", NewTargetOutsideFunction),
    ("() => new.target", "new", NewTargetOutsideFunction),
    ("() => { new.target }", "new", NewTargetOutsideFunction),
    (
      "class A { [new.target] = 1 }",
      "new",
      NewTargetOutsideFunction,
    ),
    ("using x = a;", "using", UsingAtScriptTopLevel),
  ];
  for language in [Language::JavaScript, Language::Jsx] {
    let options = commonjs(language).with_proposals(Proposals::ALL);
    let accepted: Vec<&str> = cases.iter().map(|case| case.0).collect();
    assert_early_errors_with(options.with_source_type(SourceType::Script), cases, &[]);
    assert_early_errors_with(options, &[], &accepted);
  }
}

/// 包装函数的函数体之外的规则与 Script 相同：诊断的种类与位置都不变。
#[test]
fn other_rules_match_script() {
  let cases: &[(&str, &str, ParseErrorKind)] = &[
    // static 块是 `[~Return]`（§15.7 ClassStaticBlockStatementList）
    (
      "class A { static { return } }",
      "return",
      ReturnOutsideFunction,
    ),
    (
      "import a from 'a'",
      "import",
      ModuleDeclarationOutsideModule,
    ),
    ("export {}", "export", ModuleDeclarationOutsideModule),
    ("import.meta", "import", ImportMetaOutsideModule),
    ("super.x", "super", SuperPropertyNotAllowed),
    ("super()", "super", SuperCallNotAllowed),
    ("break", "break", BreakOutsideIteration),
    ("'use strict'; with (a) {}", "with", WithInStrictMode),
    ("let x; var x", "x", Redeclaration),
  ];
  // 非严格代码，`await` 与 `yield` 可以作名称；`<!--` 与 `-->` 是注释（Annex B.1.1）
  let accepted = [
    "var await = 1, yield = 2",
    "for (await of []);",
    "with (a) {}",
    "<!-- a\nb\n--> c",
    "import('a')",
    "arguments",
    "function f() {} function f() {}",
  ];
  for source_type in [SourceType::Script, SourceType::CommonJs] {
    let options = commonjs(Language::JavaScript).with_source_type(source_type);
    for &(source, needle, kind) in cases {
      assert_eq!(error(source, options), Some(last(source, needle, kind)));
    }
    for source in accepted {
      assert_eq!(error(source, options), None, "{source_type:?} {source:?}");
    }
    assert!(error("await 1", options).is_some_and(|error| error.kind.is_syntax_error()));
  }
  // JSX 模式没有 HTML 风格的注释
  assert!(error("<!-- a", commonjs(Language::Jsx)).is_some());
}

/// §15.2.1：FunctionBody 的 LexicallyDeclaredNames 不能与形参同名。
#[test]
fn lexical_names_conflict_with_the_wrapper_parameters() {
  let cases: &[(&str, &str, ParseErrorKind)] = &[
    ("let exports", "exports", Redeclaration),
    ("const module = 1", "module", Redeclaration),
    ("class require {}", "require", Redeclaration),
    ("const { a: [__filename] } = b", "__filename", Redeclaration),
    ("a; let __dirname = 1", "__dirname", Redeclaration),
    (r"let mod\u0075le", r"mod\u0075le", Redeclaration),
    // 与普通的重名一起取源码中最早的一处
    ("let module; let x; var x", "module", Redeclaration),
    ("let x; var x; let module", "x", Redeclaration),
    ("var module; let module", "module", Redeclaration),
  ];
  let accepted = [
    "var exports, require, module, __filename, __dirname",
    "function exports() {}",
    "{ let exports; class module {} { function require() {} } }",
    "for (const module of a) {}",
    "function f() { let exports; const module = 1 }",
    "() => { let require }",
    "let arguments, Exports, global",
    "try {} catch (module) {}",
  ];
  for language in [Language::JavaScript, Language::Jsx] {
    let options = commonjs(language);
    for &(source, needle, kind) in cases {
      assert_eq!(error(source, options), Some(last(source, needle, kind)));
    }
    for source in accepted {
      assert_eq!(error(source, options), None, "{source:?}");
    }
    // 分两步检查的结果相同
    let sources = cases.iter().map(|case| case.0).chain(accepted);
    for source in sources {
      let arena = Bump::new();
      let parsed = syntax::parse(source, &arena, options).unwrap();
      assert_eq!(
        semantic::check(&parsed).err(),
        error(source, options),
        "{source:?}"
      );
    }
  }
  // Script 与 Module 没有包装函数
  for source_type in [SourceType::Script, SourceType::Module] {
    let options = commonjs(Language::JavaScript).with_source_type(source_type);
    assert_eq!(error("let exports; const module = 1", options), None);
  }
}

/// 恢复时报告每一处，声明都留在语法树中。
#[test]
fn recovery_reports_every_conflict() {
  let options = commonjs(Language::JavaScript);
  assert_recovers(
    "let ‸exports; return a; const ‸module = 1, b = 2; let ‸b;",
    options,
    &[Redeclaration; 3],
  );
  assert_statements(
    "var module; let ‸module; return; ‸import.meta;",
    options,
    &[Redeclaration, ImportMetaOutsideModule],
    &["var module;", "let module;", "return;", "import.meta;"],
  );
  assert_recovers("return; «‸);» new.target;", options, &[ExpectedExpression]);
}

/// TypeScript 与 Script 相同：tsc checker.go `checkReturnStatement` 对函数之外的 `return` 报 TS1108，不看
/// 模块格式；重复声明不是语法诊断，`new.target`（TS17013）与顶层的 `using` 本来就接受。
#[test]
fn typescript_matches_script() {
  for language in [
    Language::TypeScript,
    Language::Tsx,
    Language::TypeScriptDeclaration,
  ] {
    let options = commonjs(language);
    for source in [
      "return 1;",
      "let exports; const module = 1;",
      "new.target;",
      "using x = a;",
      "import a = require('a'); export = a;",
      "export {}; await 1;",
      "await 1;",
      "declare const a: number;",
    ] {
      assert_eq!(
        error(source, options),
        error(source, options.with_source_type(SourceType::Script)),
        "{language:?} {source:?}"
      );
    }
  }
  let options = commonjs(Language::TypeScript);
  assert_early_errors_with(
    options,
    &[("a; return 1;", "return", ReturnOutsideFunction)],
    &["let exports; const module = 1;"],
  );
  let model = |source| {
    let arena = Bump::new();
    let parsed = syntax::parse(source, &arena, options).unwrap();
    let model = semantic::analyze(&parsed, AnalyzeOptions::default()).unwrap();
    binding(&model, &model.names()[0])
  };
  assert_eq!(model("arguments;"), Binding::Unresolved);
}

/// 建立 CommonJS 的模型，返回名为 `name` 的各处名称的绑定，按源码顺序；节点以起点表示。
fn bindings(source: &str, name: &str) -> Vec<String> {
  let arena = Bump::new();
  let parsed = syntax::parse(source, &arena, commonjs(Language::JavaScript)).unwrap();
  let model = semantic::analyze(&parsed, AnalyzeOptions::default().with_check(true)).unwrap();
  let ast = parsed.ast();
  let start = |node: NodeId| ast.span(node).start;
  let mut names: Vec<_> = model
    .names()
    .iter()
    .filter(|found| ast.identifier_name(found.node) == name)
    .collect();
  names.sort_by_key(|found| start(found.node));
  names
    .into_iter()
    .map(|found| match binding(&model, found) {
      Binding::Declaration(node) => format!("declared {}", start(node)),
      Binding::HoistedFunction(node) => format!("hoisted {}", start(node)),
      Binding::ImplicitArguments(node) if node == ast.root() => "wrapper".to_owned(),
      Binding::ImplicitArguments(node) => format!("arguments {}", start(node)),
      Binding::Unresolved => "unresolved".to_owned(),
      Binding::DynamicWith => "with".to_owned(),
    })
    .collect()
}

/// 顶层有包装函数的 `arguments`（ES2026 §10.2.11 FunctionDeclarationInstantiation）。
#[test]
fn top_level_has_the_wrapper_arguments() {
  let cases: &[(&str, &[&str])] = &[
    ("arguments; () => arguments;", &["wrapper", "wrapper"]),
    (
      "arguments; function f() { arguments }",
      &["wrapper", "arguments 11"],
    ),
    // `var arguments` 就是隐式绑定，词法声明与函数声明则取代它
    ("var arguments; arguments;", &["wrapper", "wrapper"]),
    ("let arguments; arguments;", &["declared 4", "declared 4"]),
    (
      "function arguments() {} arguments;",
      &["declared 9", "declared 9"],
    ),
    ("{ let arguments; } arguments;", &["declared 6", "wrapper"]),
    // 步骤 29 的 parameterNames 含 `arguments`，块级函数不另建绑定
    (
      "{ function arguments() {} } arguments;",
      &["declared 11", "wrapper"],
    ),
  ];
  for &(source, expected) in cases {
    assert_eq!(bindings(source, "arguments"), expected, "{source:?}");
  }
}

/// 形参没有声明节点，对它们的引用不解析；§10.2.11 步骤 29 不为与形参同名的块级函数另建绑定。
#[test]
fn wrapper_parameters_are_unresolved() {
  let cases: &[(&str, &[&str])] = &[
    ("exports.a = 1;", &["unresolved"]),
    ("var exports; exports;", &["declared 4", "declared 4"]),
    (
      "{ function exports() {} } exports;",
      &["declared 11", "unresolved"],
    ),
    (
      "{ function exports() {} } var exports; exports;",
      &["declared 11", "declared 30", "declared 30"],
    ),
    // 内层函数的 var 作用域不受影响
    (
      "function f() { { function exports() {} } exports; }",
      &["declared 26", "hoisted 26"],
    ),
  ];
  for &(source, expected) in cases {
    assert_eq!(bindings(source, "exports"), expected, "{source:?}");
  }
  assert_eq!(
    bindings("{ function other() {} } other;", "other"),
    ["declared 11", "hoisted 11"]
  );
}

/// 顶层仍是一个 [`ScopeKind::Program`] 作用域；ESTree 的 `sourceType` 只有 `script` 与 `module`。
#[test]
fn program_shape_matches_script() {
  let source = "let a; return a;";
  let arena = Bump::new();
  let parsed = syntax::parse(source, &arena, commonjs(Language::JavaScript)).unwrap();
  let model = semantic::analyze(&parsed, AnalyzeOptions::default()).unwrap();
  let kinds: Vec<_> = model.scopes().iter().map(|scope| scope.kind).collect();
  assert_eq!(kinds, [ScopeKind::Program]);
  assert!(
    estree::to_json(&parsed)
      .unwrap()
      .starts_with(r#"{"type":"Program","start":0,"end":16,"sourceType":"script","#)
  );
}
