use crate::ast::NodeId;
use crate::{
  Language, ParseOptions, SourceType, parse_with_options,
  semantic::{self, AnalyzeOptions, BindingResolution, NameSpace},
  syntax,
};
use bumpalo::Bump;

fn js() -> ParseOptions {
  ParseOptions {
    language: Language::JavaScript,
    ..ParseOptions::default()
  }
}

#[test]
fn independent_checks_match_first_scope_error_and_offset() {
  // ES2026 §14.2.1、§14.12.1、§14.15.1、§15.2.1、§16.1.1、§16.2.1.1。
  let cases = [
    "let a; { var a; }",
    "{ var a; } let a;",
    r"let a; let \u0061;",
    "function f({x}, [y]) { let y; }",
    "const f = (x) => { let x; };",
    "try {} catch(x) { let x; }",
    "try {} catch(x) { var x; }",
    "try {} catch({x,y:x}) {}",
    "try {} catch({x}) { { var x; } }",
    "switch(a){case 1: let x; default: let x;}",
    "for(let x of xs) { var x; }",
    "var f = { m() { let x; let x; } };",
    "let x; let x; {let y; let y;}",
    "function f(){} function f(){}",
    "let x; {let x;}",
    "var a; var a;",
    "try {} catch(x) { {let x;} }",
    "function f(a) {var a;}",
    "let C; class C {}",
    "class C {} var C;",
    "var c = class C {}; let C;",
    "class C { m() { var C; let x; } }",
    "{ function f(){} function f(){} }",
    "'use strict'; { function f(){} function f(){} }",
    "function g() { 'use strict'; { function f(){} function f(){} } }",
    "{ function f(){} } let f;",
    "class C { static { function f(){} var f; { function g(){} function g(){} } } }",
    "let f; if (a) function f(){} else function f(){}",
    "if (a) function f(){ let x; var x; } var f;",
    "{ a: function f(){} let f; }",
    "let f; a: b: function f(){}",
    "{ a: function f(){} function f(){} }",
  ];
  for language in [Language::JavaScript, Language::TypeScript] {
    for source_type in [SourceType::Script, SourceType::Module] {
      let options = ParseOptions {
        language,
        source_type,
        ..js()
      };
      for src in cases {
        let arena = Bump::new();
        let full = parse_with_options(src, &arena, options);
        let checked_once = syntax::parse_checked(src, &arena, options);
        assert_eq!(
          checked_once.as_ref().err(),
          full.as_ref().err(),
          "{language:?} {source_type:?} {src}"
        );
        let phases = syntax::parse(src, &arena, options);
        match phases {
          Ok(tree) => {
            let checked = semantic::check(&tree);
            assert_eq!(
              checked.as_ref().err(),
              full.as_ref().err(),
              "{language:?} {source_type:?} {src}"
            );
            assert_eq!(
              semantic::analyze(&tree, AnalyzeOptions { check: true }).err(),
              checked.err(),
              "{src}"
            );
            assert!(semantic::analyze(&tree, AnalyzeOptions::default()).is_ok());
            if let Ok(ast) = full {
              assert_eq!(
                ast.to_wire_bytes().unwrap(),
                tree.ast().to_wire_bytes().unwrap()
              );
            }
          }
          Err(error) => assert_eq!(Some(error), full.err(), "{src}"),
        }
      }
    }
  }
  let arena = Bump::new();
  let src = "{let x; let x;} return;";
  assert!(matches!(
    parse_with_options(src, &arena, js()).unwrap_err().kind,
    crate::ParseErrorKind::Redeclaration
  ));
  assert_eq!(
    syntax::parse(src, &arena, js()).unwrap_err().kind,
    crate::ParseErrorKind::ReturnOutsideFunction
  );
}

#[test]
fn parse_checked_builds_the_same_model_as_separate_phases() {
  let cases = [
    "x; let x; { x; let x; obj.x; obj[x]; ({x}); } x;",
    "function f(a, {b}) { var c = a + b; return () => c; } f(1, {b: 2});",
    "try {} catch ({x}) { x; } class C { m() { C; } }",
    "import a from 'm'; export let b = a;",
  ];
  for language in [Language::JavaScript, Language::TypeScript] {
    for source_type in [SourceType::Script, SourceType::Module] {
      let options = ParseOptions::default()
        .with_language(language)
        .with_source_type(source_type);
      for src in cases {
        let arena = Bump::new();
        let full = parse_with_options(src, &arena, options);
        let once = syntax::parse_checked(src, &arena, options);
        assert_eq!(once.as_ref().err(), full.as_ref().err(), "{src}");
        let (Ok(once), Ok(full)) = (once, full) else {
          continue;
        };
        assert_eq!(
          once.ast().to_wire_bytes().unwrap(),
          full.to_wire_bytes().unwrap()
        );
        let phases = syntax::parse(src, &arena, options).unwrap();
        let model = semantic::analyze(&once, AnalyzeOptions::default()).unwrap();
        let expected = semantic::analyze(&phases, AnalyzeOptions { check: true }).unwrap();
        assert_eq!(
          format!("{model:?}"),
          format!("{expected:?}"),
          "{language:?} {source_type:?} {src}"
        );
      }
    }
  }
}

#[test]
fn parse_options_builders_set_each_field() {
  let options = ParseOptions::default()
    .with_max_nesting_depth(7)
    .with_language(Language::JavaScript)
    .with_source_type(SourceType::Module);
  let expected = ParseOptions {
    max_nesting_depth: 7,
    language: Language::JavaScript,
    source_type: SourceType::Module,
  };
  assert_eq!(options, expected);
}

#[test]
fn resolves_forward_references_shadowing_and_computed_keys() {
  let arena = Bump::new();
  let src = "x; let x; { x; let x; obj.x; obj[x]; ({x}); } x;";
  let tree = syntax::parse(src, &arena, js()).unwrap();
  let model = semantic::analyze(&tree, AnalyzeOptions { check: true }).unwrap();
  let mut names: Vec<_> = model
    .names()
    .iter()
    .filter(|n| tree.ast().identifier_name(n.node) == "x")
    .collect();
  names.sort_by_key(|n| tree.ast().span(n.node).start);
  assert_eq!(names.len(), 7);
  let expected = [1, 1, 3, 3, 3, 3, 1];
  for (n, j) in names.iter().zip(expected) {
    assert_eq!(
      model.name(n.node).unwrap().resolution,
      BindingResolution::Declaration(names[j].node)
    );
  }
  assert_ne!(names[1].scope, names[3].scope);
}

#[test]
fn separates_parameter_initializers_catch_names_and_dynamic_with() {
  let arena = Bump::new();
  let src = "let x; var f = function self(a = x) { var x; x; self; var g = () => arguments; }; try {} catch({a = x}) {let x; a;} with(obj){x; {let y; y;}}";
  let tree = syntax::parse(src, &arena, js()).unwrap();
  let model = semantic::analyze(&tree, AnalyzeOptions { check: true }).unwrap();
  let mut x: Vec<_> = model
    .names()
    .iter()
    .filter(|n| tree.ast().identifier_name(n.node) == "x")
    .collect();
  x.sort_by_key(|n| tree.ast().span(n.node).start);
  assert_eq!(x.len(), 7);
  for (i, j) in [(1, 0), (3, 2), (4, 0)] {
    assert_eq!(x[i].resolution, BindingResolution::Declaration(x[j].node));
  }
  assert_eq!(x[6].resolution, BindingResolution::DynamicWith);
  let target = |text: &str| -> Vec<(NodeId, BindingResolution)> {
    model
      .names()
      .iter()
      .filter(|n| tree.ast().identifier_name(n.node) == text)
      .map(|n| (n.node, n.resolution))
      .collect()
  };
  let named = target("self");
  assert_eq!(named[1].1, BindingResolution::Declaration(named[0].0));
  let y = target("y");
  assert_eq!(y[1].1, BindingResolution::Declaration(y[0].0));
  assert!(matches!(
    target("arguments")[0].1,
    BindingResolution::ImplicitArguments(_)
  ));
  assert_eq!(target("obj")[0].1, BindingResolution::Unresolved);
}

/// Annex B.3.2 的 var 绑定：§10.2.11（函数）与 §16.1.7（全局）的 web 兼容步骤。把块级函数声明换成
/// 同名的 var 语句不会产生早期错误、形参也不含这个名称时，函数或全局作用域另有一个 var 绑定。
/// B.3.3 的 `if` 子句如同独占一个块。
#[test]
fn annex_b_block_functions_have_a_var_binding() {
  #[derive(Clone, Copy, Debug)]
  enum Expected {
    /// 绑定到第 n 处 `f` 的声明。
    At(usize),
    /// 绑定到第 n 处 `f` 的块级函数所提升的 var。
    Hoisted(usize),
    Free,
    With,
  }
  use Expected::{At, Free, Hoisted, With};
  let cases: &[(&str, &[Expected])] = &[
    // 块外的引用（含声明之前）绑定到 var，块内的引用绑定到块作用域。
    (
      "f; { f; function f() { f; } f; } f;",
      &[Hoisted(2), At(2), At(2), At(2), At(2), Hoisted(2)],
    ),
    (
      "function g() { f; { function f() {} } () => f; } f;",
      &[Hoisted(1), At(1), Hoisted(1), Free],
    ),
    (
      "() => { { function f() {} } f; }; f;",
      &[At(0), Hoisted(0), Free],
    ),
    (
      "switch (a) { case 1: function f() {} default: f; } f;",
      &[At(0), At(0), Hoisted(0)],
    ),
    (
      "if (a) function f() {} else function f() {} f;",
      &[At(0), At(1), Hoisted(0)],
    ),
    ("{ a: function f() {} } f;", &[At(0), Hoisted(0)]),
    (
      "try { function f() {} } finally {} f;",
      &[At(0), Hoisted(0)],
    ),
    // 多个块共用一个 var 绑定，以最早的声明表示，与作用域编号的先后无关。
    (
      "{ function f() {} } { function f() {} } f;",
      &[At(0), At(1), Hoisted(0)],
    ),
    (
      "{ { function f() {} } } { function f() {} f; } f;",
      &[At(0), At(1), At(1), Hoisted(0)],
    ),
    // 已有 var 名或顶层函数时共用它的绑定。
    ("{ function f() {} } var f; f;", &[At(0), At(1), At(1)]),
    (
      "function f() {} { function f() {} } f;",
      &[At(0), At(1), At(0)],
    ),
    // 与外围的词法声明冲突时不提升，声明在后也一样。
    ("{ function f() {} } let f; f;", &[At(0), At(1), At(1)]),
    ("{ { function f() {} } let f; } f;", &[At(0), At(1), Free]),
    (
      "for (let f;;) { function f() {} } f;",
      &[At(0), At(1), Free],
    ),
    (
      "for (let f of x) { { function f() {} } } f;",
      &[At(0), At(1), Free],
    ),
    (
      "switch (a) { case 1: let f; { function f() {} } } f;",
      &[At(0), At(1), Free],
    ),
    (
      "function g() { let f; { function f() {} } } f;",
      &[At(0), At(1), Free],
    ),
    // Test262 annexB/language/function-code/block-decl-nested-blocks-with-fun-decl.js：
    // 内层与外层块中的同名函数冲突，只提升外层。
    (
      "{ { function f() {} } function f() {} } f;",
      &[At(0), At(1), Hoisted(1)],
    ),
    // 同一块中的重名函数（B.3.2 放宽 §14.2.1 EE#1）：换掉其中一个，仍与另一个冲突（§14.2.1 EE#2）。
    (
      "{ function f() {} function f() {} } f;",
      &[At(0), At(0), Free],
    ),
    // B.3.4：简单 catch 参数允许同名的 var，解构参数不允许；外层的冲突仍然有效。
    (
      "try {} catch (f) { { function f() {} } f; } f;",
      &[At(0), At(1), At(0), Hoisted(1)],
    ),
    (
      "try {} catch ({ f }) { { function f() {} } } f;",
      &[At(0), At(1), Free],
    ),
    (
      "{ let f; try {} catch (f) { { function f() {} } } } f;",
      &[At(0), At(1), At(2), Free],
    ),
    // 形参同名时不提升，形参中有表达式也一样。
    (
      "function g(f) { { function f() {} } f; }",
      &[At(0), At(1), At(0)],
    ),
    (
      "function g(f = 1) { { function f() {} } f; }",
      &[At(0), At(1), At(0)],
    ),
    // 有形参表达式时 var 在函数体的环境中，形参看不到它。
    (
      "function g(a = f) { { function f() {} } f; }",
      &[Free, At(1), Hoisted(1)],
    ),
    // 函数表达式的名称在外层，不冲突。
    (
      "(function f() { { function f() {} } f; });",
      &[At(0), At(1), Hoisted(1)],
    ),
    // 内层函数的提升不越过函数边界，外层绑定随后恢复。
    (
      "let f; function g() { { function f() {} } f; } f;",
      &[At(0), At(1), Hoisted(1), At(0)],
    ),
    // 只适用于非严格代码中的普通函数声明。
    ("'use strict'; { function f() {} } f;", &[At(0), Free]),
    (
      "function g() { 'use strict'; { function f() {} } f; }",
      &[At(0), Free],
    ),
    ("{ async function f() {} } f;", &[At(0), Free]),
    ("{ function* f() {} } f;", &[At(0), Free]),
    ("{ function f() {} } with (o) { f; }", &[At(0), With]),
  ];
  let check = |src: &str, options: ParseOptions, name: &str, expected: &[Expected]| {
    let arena = Bump::new();
    let tree = syntax::parse(src, &arena, options).unwrap();
    let model = semantic::analyze(&tree, AnalyzeOptions { check: true }).unwrap();
    let mut names: Vec<_> = model
      .names()
      .iter()
      .filter(|n| tree.ast().identifier_name(n.node) == name)
      .collect();
    names.sort_by_key(|n| tree.ast().span(n.node).start);
    assert_eq!(names.len(), expected.len(), "{src}");
    for (i, (found, &expected)) in names.iter().zip(expected).enumerate() {
      let resolution = match expected {
        At(n) => BindingResolution::Declaration(names[n].node),
        Hoisted(n) => BindingResolution::HoistedFunction(names[n].node),
        Free => BindingResolution::Unresolved,
        With => BindingResolution::DynamicWith,
      };
      assert_eq!(found.resolution, resolution, "{src}: 第 {i} 处");
    }
  };
  for (src, expected) in cases {
    check(src, js(), "f", expected);
  }
  // Module 与 TypeScript 始终严格。
  let src = "{ function f() {} } f;";
  check(
    src,
    js().with_source_type(SourceType::Module),
    "f",
    &[At(0), Free],
  );
  check(src, ParseOptions::default(), "f", &[At(0), Free]);
  // 函数代码不为 `arguments` 新建绑定（Test262 annexB/language/function-code/
  // block-decl-func-skip-arguments.js），§16.1.7 的全局代码没有这个例外。
  check(
    "{ function arguments() {} } arguments;",
    js(),
    "arguments",
    &[At(0), Hoisted(0)],
  );
  let arena = Bump::new();
  let src = "function g(a) { { function arguments() {} } arguments; }";
  let tree = syntax::parse(src, &arena, js()).unwrap();
  let model = semantic::analyze(&tree, AnalyzeOptions::default()).unwrap();
  let outer = model.names().iter().find(|n| !n.is_declaration).unwrap();
  assert!(matches!(
    outer.resolution,
    BindingResolution::ImplicitArguments(_)
  ));
}

#[test]
fn annex_b_if_clause_functions_bind_in_their_own_block() {
  // Annex B.3.3：`if` 子句中的函数声明如同独占一个块，名称绑定在这个块作用域中。外层的 `let f`
  // 与 B.3.2 的 var 绑定冲突，所以没有提升，`if` 之后的 `f` 解析到 `let f`。
  let arena = Bump::new();
  let src = "let f; if (a) function f() { f; } f;";
  let tree = syntax::parse(src, &arena, js()).unwrap();
  let model = semantic::analyze(&tree, AnalyzeOptions { check: true }).unwrap();
  let mut f: Vec<_> = model
    .names()
    .iter()
    .filter(|n| tree.ast().identifier_name(n.node) == "f")
    .collect();
  f.sort_by_key(|n| tree.ast().span(n.node).start);
  assert_eq!(f.len(), 4);
  let block = model.scope(f[1].scope).unwrap();
  assert_eq!(block.kind, semantic::ScopeKind::Block);
  assert_ne!(f[0].scope, f[1].scope);
  assert_eq!(f[2].resolution, BindingResolution::Declaration(f[1].node));
  assert_eq!(f[3].resolution, BindingResolution::Declaration(f[0].node));
}

/// ES2026 §10.2.11 FunctionDeclarationInstantiation：没有形参表达式时，`parameterBindings` 已含
/// 隐式的 `arguments`，同名的 var 不新建绑定；形参、函数声明或词法声明同名时不建 arguments 对象。
/// 有形参表达式时，函数体的 var 在单独的环境中另建绑定，只有初值取自 arguments 对象。
#[test]
fn var_arguments_shares_the_implicit_binding() {
  #[derive(Clone, Copy, Debug)]
  enum Expected {
    /// 绑定到第 n 处 `arguments` 的声明。
    At(usize),
    /// 绑定到从该字节偏移开始的函数的隐式 `arguments`。
    Implicit(usize),
    With,
  }
  use Expected::{At, Implicit, With};
  let cases: &[(&str, &[Expected])] = &[
    // 共用隐式绑定，声明自身也不例外。
    (
      "function f() { arguments; var arguments; arguments; }",
      &[Implicit(0); 3],
    ),
    (
      "function f(a) { var arguments = 1; var arguments; }",
      &[Implicit(0); 2],
    ),
    (
      "function f() { { var arguments; } () => arguments; }",
      &[Implicit(0); 2],
    ),
    (
      "function f() { for (var arguments of x) arguments; }",
      &[Implicit(0); 2],
    ),
    (
      "function f() { var { a: [arguments] } = x; arguments; }",
      &[Implicit(0); 2],
    ),
    (
      r"function f() { var argum\u0065nts; arguments; }",
      &[Implicit(0); 2],
    ),
    (
      "(function arguments() { var arguments; arguments; });",
      &[At(0), Implicit(1), Implicit(1)],
    ),
    (
      "({ m() { var arguments; arguments; } });",
      &[Implicit(4); 2],
    ),
    // 外层的同名声明被遮蔽，离开函数后恢复。
    (
      "var arguments; function f() { var arguments; arguments; } arguments;",
      &[At(0), Implicit(15), Implicit(15), At(0)],
    ),
    (
      "function f() { var arguments; function g() { var arguments; } arguments; }",
      &[Implicit(0), Implicit(30), Implicit(0)],
    ),
    // 不建 arguments 对象，或不是同一绑定。
    ("var arguments; arguments;", &[At(0); 2]),
    (
      "function f(arguments) { var arguments; arguments; }",
      &[At(0); 3],
    ),
    ("function f([arguments]) { var arguments; }", &[At(0); 2]),
    (
      "function f() { function arguments() {} var arguments; arguments; }",
      &[At(0); 3],
    ),
    (
      "function f() { var arguments; function arguments() {} arguments; }",
      &[At(0); 3],
    ),
    ("function f() { let arguments; arguments; }", &[At(0); 2]),
    (
      "function f() { arguments; () => { var arguments; arguments; }; }",
      &[Implicit(0), At(1), At(1)],
    ),
    (
      "function f() { var arguments; { let arguments; arguments; } arguments; }",
      &[Implicit(0), At(1), At(1), Implicit(0)],
    ),
    // 有形参表达式。
    (
      "function f(a = arguments) { var arguments; arguments; }",
      &[Implicit(0), At(1), At(1)],
    ),
    (
      "function f(a = arguments) { function arguments() {} arguments; }",
      &[Implicit(0), At(1), At(1)],
    ),
    // `with` 只影响引用。
    (
      "function f() { with (o) { var arguments; arguments; } arguments; }",
      &[Implicit(0), With, Implicit(0)],
    ),
  ];
  for (src, expected) in cases {
    let arena = Bump::new();
    let tree = syntax::parse(src, &arena, js()).unwrap();
    let model = semantic::analyze(&tree, AnalyzeOptions { check: true }).unwrap();
    let mut names: Vec<_> = model
      .names()
      .iter()
      .filter(|n| tree.ast().identifier_name(n.node) == "arguments")
      .collect();
    names.sort_by_key(|n| tree.ast().span(n.node).start);
    assert_eq!(names.len(), expected.len(), "{src}");
    for (i, (name, &expected)) in names.iter().zip(*expected).enumerate() {
      let matches = match (name.resolution, expected) {
        (BindingResolution::Declaration(node), At(n)) => node == names[n].node,
        (BindingResolution::ImplicitArguments(owner), Implicit(start)) => {
          tree.ast().span(owner).start as usize == start
        }
        (BindingResolution::DynamicWith, With) => true,
        _ => false,
      };
      assert!(
        matches,
        "{src}: 第 {i} 处应为 {expected:?}，实为 {:?}",
        name.resolution
      );
    }
  }
}

#[test]
fn value_and_type_names_are_distinct() {
  let arena = Bump::new();
  let tree = syntax::parse(
    "interface T { x: number } T; let T;",
    &arena,
    ParseOptions::default(),
  )
  .unwrap();
  let model = semantic::analyze(&tree, AnalyzeOptions { check: true }).unwrap();
  assert_eq!(model.names().len(), 3);
  let ty = model
    .names()
    .iter()
    .find(|n| n.space == NameSpace::Type)
    .unwrap();
  let value = model
    .names()
    .iter()
    .find(|n| n.space == NameSpace::Value && n.is_declaration)
    .unwrap();
  assert_ne!(ty.node, value.node);
  let reference = model.names().iter().find(|n| !n.is_declaration).unwrap();
  assert_eq!(
    reference.resolution,
    BindingResolution::Declaration(value.node)
  );
}

#[test]
fn walks_long_left_associative_chains_without_recursion() {
  let arena = Bump::new();
  let src = format!("let a; a{};", "+a".repeat(20_000));
  let tree = syntax::parse(&src, &arena, js()).unwrap();
  semantic::check(&tree).unwrap();
  let model = semantic::analyze(&tree, AnalyzeOptions { check: true }).unwrap();
  assert_eq!(model.names().len(), 20_002);
}

/// 一遍解析报出作用域诊断的输入，parser 必须记下 `scope_rules`，否则独立检查会跳过遍历而漏报。
#[test]
fn scope_rules_covers_every_scope_diagnostic() {
  let cases = [
    "let a; { var a; }",
    "{ var a; } let a;",
    "let a; let a;",
    "const a = 1; var a;",
    "let [a, a] = x;",
    "function f({x}, [y]) { let y; }",
    "const f = (x) => { let x; };",
    "(function (a) { let a; });",
    "try {} catch(x) { let x; }",
    "try {} catch(x) { var x; }",
    "try {} catch({x,y:x}) {}",
    "try {} catch([e]) { let e; }",
    "try {} catch({x}) { { var x; } }",
    "switch(a){case 1: let x; default: let x;}",
    "for (let x;;) { var x; }",
    "for (const x of xs) { var x; }",
    "for (let x in o) { var x; }",
    "{ let a; { var a; } }",
    "label: { let a; let a; }",
    "with (o) { let a; var a; }",
    "function f(){} function f(){}",
    "function f(){} var f;",
    "let C; class C {}",
    "class C {} var C;",
    "class C {} class C {}",
    "{ class C {} { var C; } }",
    "function f(C) { class C {} }",
    "class C { m() { let a; let a; } }",
    "{ function f(){} let f; }",
    "{ function f(){} var f; }",
    "{ function f(){} async function f(){} }",
    "switch (a) { case 1: function f(){} default: function* f(){} }",
    "try {} catch (f) { function f(){} }",
    "function g() { let f; function f(){} }",
    "() => { { function f(){} { var f; } } };",
    "import a from 'm'; let a;",
    "import { a, a } from 'm';",
    "import * as a from 'm'; { var a; }",
    "export var a; export { a };",
    "export default 1; export default class {}",
    "export { a };",
    "{ let a; } export { a as b };",
  ];
  let mut reported = 0;
  for source_type in [SourceType::Script, SourceType::Module] {
    let options = ParseOptions {
      source_type,
      ..js()
    };
    for src in cases {
      let arena = Bump::new();
      let Err(error) = parse_with_options(src, &arena, options) else {
        continue;
      };
      if !matches!(
        error.kind,
        crate::ParseErrorKind::Redeclaration
          | crate::ParseErrorKind::DuplicateExport
          | crate::ParseErrorKind::UndeclaredExport
      ) {
        continue;
      }
      reported += 1;
      let tree = syntax::parse(src, &arena, options).unwrap();
      assert!(tree.scope_rules, "{source_type:?} {src}");
      assert_eq!(
        semantic::check(&tree).err(),
        Some(error),
        "{source_type:?} {src}"
      );
    }
  }
  // 防止用例因别的错误全部被跳过。
  assert!(
    reported >= cases.len(),
    "only {reported} cases reported scope errors"
  );
}

/// 只有 var 名和 Script 函数声明时不需要作用域检查，独立检查不遍历语法树。
#[test]
fn scope_rules_stays_clear_without_lexical_names() {
  let cases = [
    "var a; var a;",
    "var [a, a] = x;",
    "function f(a) { var a; }",
    "function f(){} function f(){} var f;",
    "for (var x of xs) { var x; }",
    "try {} catch {} finally {}",
    "var g = (a) => { var a; };",
    "function g(f) { function f(){} var f; function h(){} }",
    "var g = () => { function f(){} var f; };",
  ];
  for src in cases {
    let arena = Bump::new();
    let tree = syntax::parse(src, &arena, js()).unwrap();
    assert!(!tree.scope_rules, "{src}");
    semantic::check(&tree).unwrap();
  }
  let arena = Bump::new();
  let module = ParseOptions {
    source_type: SourceType::Module,
    ..js()
  };
  let tree = syntax::parse("function f(){}", &arena, module).unwrap();
  assert!(tree.scope_rules);
}
