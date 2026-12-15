//! 嵌套与块级函数声明（ES2026 §15.2、§15.5、§15.6、§15.8），及其声明名的作用域规则。
//!
//! 函数声明可以出现在任何语句列表中，名称的种类取决于所在位置：
//! - Script 顶层、函数体与 `static {}` 块中是 var 名（§16.1.1、§15.2.1、§15.7.1 的
//!   TopLevelVarDeclaredNames），可以与 `var`、参数和其他函数声明同名。
//! - Module 顶层、块与 `case` 子句中是词法名（§16.2.1.1、§14.2.1、§14.12.1）。
//! - Annex B.3.2.4、B.3.2.5：非严格代码中，块或 `case` 块的 LexicallyDeclaredNames 中重复的
//!   名称只由普通函数声明（不含 async 与 generator）绑定时不是错误。
//!
//! Test262：`language/statements/function`、`language/block-scope/syntax`、
//! `annexB/language/function-code`。
//! <https://github.com/tc39/test262/tree/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/block-scope/syntax/redeclaration>

use crate::ast::{Ast, FunctionFlags, NodeData, NodeId};
use crate::{
  Language, ParseErrorKind, ParseOptions, SourceType, parse_with_options,
  semantic::{self, AnalyzeOptions, BindingResolution},
  syntax,
};
use bumpalo::Bump;

fn options(language: Language, source_type: SourceType) -> ParseOptions {
  ParseOptions {
    language,
    source_type,
    ..ParseOptions::default()
  }
}

/// JavaScript 非严格 Script。
fn script() -> ParseOptions {
  options(Language::JavaScript, SourceType::Script)
}

/// 一遍解析与分阶段解析（语法 + 独立检查、建模时检查）的结果一致，返回一遍解析的诊断。
fn first_error(source: &str, options: ParseOptions) -> Option<(usize, ParseErrorKind)> {
  let arena = Bump::new();
  let full = parse_with_options(source, &arena, options).err();
  let staged = syntax::parse(source, &arena, options).and_then(|tree| {
    semantic::check(&tree)?;
    semantic::analyze(&tree, AnalyzeOptions::default().with_check(true)).map(|_| ())
  });
  assert_eq!(staged.err(), full, "{options:?} {source:?}");
  full.map(|error| (error.offset as usize, error.kind))
}

fn redeclaration(offset: usize, _: &str) -> Option<(usize, ParseErrorKind)> {
  Some((offset, ParseErrorKind::Redeclaration))
}

/// `statement` 是函数声明，返回它的 flags。
fn function_flags(ast: &Ast<'_, '_>, statement: NodeId) -> FunctionFlags {
  let NodeData::FunctionDeclaration { flags, .. } = ast.data(statement) else {
    panic!(
      "expected a function declaration, found {:?}",
      ast.data(statement)
    );
  };
  flags
}

#[test]
fn function_declarations_in_every_statement_list() {
  // 函数体、块、`case` 子句、catch 块、箭头函数体与 `static {}` 块中的四种函数声明。
  for (source, flags) in [
    ("function f() { function g() {} }", FunctionFlags::NONE),
    (
      "function f() { async function g() {} }",
      FunctionFlags::ASYNC,
    ),
    (
      "function f() { function* g() {} }",
      FunctionFlags::GENERATOR,
    ),
    (
      "function f() { async function* g() {} }",
      FunctionFlags::ASYNC.with(FunctionFlags::GENERATOR),
    ),
  ] {
    for language in [Language::JavaScript, Language::TypeScript] {
      let arena = Bump::new();
      let ast = parse_with_options(source, &arena, options(language, SourceType::Script))
        .unwrap_or_else(|error| panic!("{source:?}: {error}"));
      let NodeData::Program { statements } = ast.data(ast.root()) else {
        unreachable!()
      };
      let [outer] = ast.children(statements) else {
        panic!("{source:?}")
      };
      let NodeData::FunctionDeclaration { body, .. } = ast.data(*outer) else {
        panic!("{source:?}")
      };
      let [inner] = ast.children(body) else {
        panic!("{source:?}")
      };
      assert_eq!(function_flags(&ast, *inner), flags, "{source:?}");
      let start = source.rfind(if flags.is_async() {
        "async"
      } else {
        "function"
      });
      assert_eq!(
        ast.span(*inner).start as usize,
        start.unwrap(),
        "{source:?}"
      );
    }
  }
  for source in [
    "{ function f() {} }",
    "{ async function f() {} }",
    "{ function* f() {} }",
    "switch (a) { case 1: function f() {} default: async function* g() {} }",
    "try {} catch (e) { function f() {} } finally { function g() {} }",
    "try {} catch { function f() {} }",
    "var a = () => { function f() {} };",
    "var a = async () => { async function f() { await 1; } };",
    "class C { static { function f() {} } m() { function g() {} } }",
    "if (a) { function f() {} } else { function g() {} }",
    "while (a) { function f() {} }",
    "label: { function f() {} }",
    "function f() { { { function g() {} } } }",
  ] {
    for source_type in [SourceType::Script, SourceType::Module] {
      for language in [Language::JavaScript, Language::TypeScript] {
        let options = options(language, source_type);
        assert_eq!(first_error(source, options), None, "{options:?} {source:?}");
      }
    }
  }
}

#[test]
fn nested_function_names_follow_the_outer_context() {
  // ES2026 §15.2 FunctionDeclaration 的 BindingIdentifier[?Yield, ?Await] 按外层上下文校验：
  // generator 体中的 `function yield() {}`、async 函数体中的 `function await() {}` 是错误
  // （§13.1.1）；外层不在 `[Yield]` 中时合法。参数与函数体按函数自身的上下文解析。
  for source in [
    "function f() { function yield() {} }",
    "function* f() { function* g() { yield; } }",
    "async function f() { function g() { var await; } }",
    "function* f() { function g() { var yield; } }",
  ] {
    assert_eq!(first_error(source, script()), None, "{source:?}");
  }
  for (source, needle) in [
    ("function* f() { function yield() {} }", "yield()"),
    ("async function f() { function await() {} }", "await()"),
    (
      "function f() { 'use strict'; function yield() {} }",
      "yield()",
    ),
  ] {
    let (offset, kind) = first_error(source, script()).unwrap_or_else(|| panic!("{source:?}"));
    assert_eq!(offset, source.find(needle).unwrap(), "{source:?}");
    assert!(kind.is_syntax_error(), "{source:?}: {kind:?}");
  }
}

#[test]
fn function_declarations_are_var_names_in_function_bodies() {
  // ES2026 §15.2.1：FunctionBody 的 LexicallyDeclaredNames 不含顶层函数声明
  // （TopLevelLexicallyDeclaredNames），它们是 VarDeclaredNames。`static {}` 块同样
  // （§15.7.1 ClassStaticBlockStatementList）。
  for source in [
    "function g() { var f; function f() {} }",
    "function g() { function f() {} function f() {} }",
    "function g() { 'use strict'; function f() {} function* f() {} }",
    "function g(f) { function f() {} }",
    "function g() { function f() {} { var f; } }",
    "var g = () => { function f() {} var f; };",
    "class C { static { function f() {} var f; } }",
  ] {
    for source_type in [SourceType::Script, SourceType::Module] {
      let options = options(Language::JavaScript, source_type);
      assert_eq!(
        first_error(source, options),
        None,
        "{source_type:?} {source:?}"
      );
    }
  }
  for (source, needle) in [
    ("function g() { let f; function f() {} }", "f() {}"),
    ("function g() { function f() {} const f = 1; }", "f = 1"),
    ("function g() { function f() {} class f {} }", "f {}"),
    ("class C { static { function f() {} let f; } }", "f; }"),
  ] {
    let expected = redeclaration(source.rfind(needle).unwrap(), "f");
    assert_eq!(first_error(source, script()), expected, "{source:?}");
  }
}

#[test]
fn block_function_declarations_are_lexical() {
  // ES2026 §14.2.1、§14.12.1：块与 `case` 块中的函数声明是词法名，不能与同一块的其他
  // 词法名（§14.2.1 EE#1）或 var 名（§14.2.1 EE#2，含内层块提升上来的 var 名）同名。
  // §14.15.1：也不能与 catch 参数同名。
  // Annex B.3.2.4 只放宽函数声明之间的重名，与 `let`、`var` 同名仍是错误。
  for (source, needle) in [
    ("{ function f() {} let f; }", "f; }"),
    ("{ let f; function f() {} }", "f() {}"),
    ("{ function f() {} var f; }", "f; }"),
    ("{ var f; function f() {} }", "f() {}"),
    ("{ function f() {} { var f; } }", "f; }"),
    ("{ function f() {} class f {} }", "f {}"),
    (
      "switch (a) { case 1: function f() {} default: let f; }",
      "f; }",
    ),
    (
      "switch (a) { case 1: var f; default: function f() {} }",
      "f() {}",
    ),
    ("try {} catch (f) { function f() {} }", "f() {}"),
  ] {
    for prefix in ["", "'use strict'; "] {
      let source = format!("{prefix}{source}");
      let expected = redeclaration(source.rfind(needle).unwrap(), "f");
      assert_eq!(first_error(&source, script()), expected, "{source:?}");
    }
  }
  // 不同作用域中的同名声明互不影响；块级函数不提升到外层的词法名检查中。
  for source in [
    "function f() {} { function f() {} }",
    "let f; { function f() {} }",
    "{ function f() {} } let f;",
    "{ function f() {} } { function f() {} }",
    "function g(f) { { function f() {} } }",
    "try {} catch (f) { { function f() {} } }",
  ] {
    assert_eq!(first_error(source, script()), None, "{source:?}");
  }
}

#[test]
fn annex_b_allows_duplicate_sloppy_block_functions() {
  // ES2026 Annex B.3.2.4、B.3.2.5：非严格代码中，块或 `case` 块里只由普通函数声明绑定的
  // 重名不是错误。async、generator 函数声明不在放宽之内；严格代码（含 Module 与 class 体）
  // 中仍是 §14.2.1 的早期错误。
  // https://github.com/tc39/test262/tree/2e58f87d8350ad51224617a041c6e041d52f8444/test/annexB/language/function-code
  let sloppy = [
    "{ function f() {} function f() {} }",
    "{ function f() {} function f() {} function f() {} }",
    "switch (a) { case 1: function f() {} default: function f() {} }",
    "function g() { { function f() {} function f() {} } }",
    "var g = () => { { function f() {} function f() {} } };",
  ];
  // 严格代码中报告第二个声明。
  let second = |source: &str| {
    let first = source.find("f() {}").unwrap() + 1;
    redeclaration(first + source[first..].find("f() {}").unwrap(), "f")
  };
  for source in sloppy {
    assert_eq!(first_error(source, script()), None, "{source:?}");
    let module = options(Language::JavaScript, SourceType::Module);
    assert_eq!(
      first_error(source, module),
      second(source),
      "module {source:?}"
    );
    let strict = format!("'use strict'; {source}");
    assert_eq!(
      first_error(&strict, script()),
      second(&strict),
      "{strict:?}"
    );
  }
  for (source, needle) in [
    // 严格模式指令只作用于所在函数；class 体总是严格代码。
    (
      "function g() { 'use strict'; { function f() {} function f() {} } }",
      "f() {} }",
    ),
    (
      "class C { m() { { function f() {} function f() {} } } }",
      "f() {} }",
    ),
    (
      "class C { static { { function f() {} function f() {} } } }",
      "f() {} }",
    ),
    (
      "var g = () => { 'use strict'; { function f() {} function f() {} } };",
      "f() {} }",
    ),
    // async 与 generator 不在 Annex B 放宽之内，不论先后。
    ("{ function f() {} async function f() {} }", "f() {} }"),
    ("{ async function f() {} function f() {} }", "f() {} }"),
    ("{ function* f() {} function f() {} }", "f() {} }"),
    ("{ function f() {} function* f() {} }", "f() {} }"),
    (
      "{ async function* f() {} async function* f() {} }",
      "f() {} }",
    ),
    (
      "switch (a) { case 1: function f() {} default: function* f() {} }",
      "f() {} }",
    ),
    // 放宽只针对函数声明之间：var 名仍与之冲突。
    ("{ function f() {} function f() {} var f; }", "f; }"),
  ] {
    let expected = redeclaration(source.rfind(needle).unwrap(), "f");
    assert_eq!(first_error(source, script()), expected, "{source:?}");
  }
  // 外层的严格性不影响内层非严格函数：只有指令所在的函数是严格代码。
  let source = "function g() { 'use strict'; } { function f() {} function f() {} }";
  assert_eq!(first_error(source, script()), None);
}

#[test]
fn typescript_does_not_check_redeclarations() {
  // tsc 的重复声明由 binder 的 `declareSymbol` 报告（TS2300、TS2393、TS2451），不是语法诊断，
  // 见 `parser/scope.rs` 模块说明。
  let options = options(Language::TypeScript, SourceType::Script);
  for source in [
    "{ function f() {} let f; }",
    "{ function f() {} function* f() {} }",
    "function g() { let f; function f() {} }",
  ] {
    assert_eq!(first_error(source, options), None, "{source:?}");
  }
}

#[test]
fn semantic_model_binds_block_functions_in_their_block() {
  // 块级函数绑定在块作用域，函数体内的函数声明绑定在函数的 var 作用域。非严格代码的
  // 块级函数另有 var 绑定（Annex B.3.2），块外的引用解析到它。
  let arena = Bump::new();
  let src = "function g() { f; h; { f; function f() {} } function h() {} }";
  let tree = syntax::parse(src, &arena, script()).unwrap();
  let model = semantic::analyze(&tree, AnalyzeOptions::default().with_check(true)).unwrap();
  let ast = tree.ast();
  let occurrences = |name: &str| {
    let mut found: Vec<_> = model
      .names()
      .iter()
      .filter(|n| ast.identifier_name(n.node) == name)
      .collect();
    found.sort_by_key(|n| ast.span(n.node).start);
    found
  };
  let [outer_f, inner_f, f] = occurrences("f")[..] else {
    panic!("expected three occurrences of f")
  };
  assert_eq!(
    outer_f.resolution,
    BindingResolution::HoistedFunction(f.node)
  );
  assert_eq!(inner_f.resolution, BindingResolution::Declaration(f.node));
  assert_eq!(inner_f.scope, f.scope);
  let [use_h, h] = occurrences("h")[..] else {
    panic!("expected two occurrences of h")
  };
  assert_eq!(use_h.resolution, BindingResolution::Declaration(h.node));
}
