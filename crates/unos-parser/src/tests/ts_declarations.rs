//! TypeScript 的声明语句：类型别名、枚举、模块声明与 `declare`。规则依据 TypeScript main（核对时为
//! `b7dbe4cb744bcc727f304952257b598c750c3970`）的 `tsc/internal/parser/parser.go`
//! （`isStartOfDeclaration`、`parseDeclarationWorker`、`parseTypeAliasDeclaration`、
//! `parseEnumDeclaration`、`parseEnumMember`、`parseModuleDeclaration`），以及
//! `tsc/internal/checker` 中的语法检查（`checkGrammarModifiers`、
//! `checkGrammarModuleElementContext`、`checkGrammarStatementInAmbientContext`、
//! `checkAmbientInitializer`）。

use super::types::describe;
use crate::ast::{Ast, FunctionFlags, ModuleKeyword, NodeData, NodeId, NodeRange};
use crate::semantic::{self, AnalyzeOptions, NameSpace, ScopeKind};
use crate::{
  Language, ParseErrorKind, ParseOptions, SourceType, TokenKind, estree, parse_with_options, syntax,
};
use bumpalo::Bump;

fn options(language: Language) -> ParseOptions {
  ParseOptions::default().with_language(language)
}

/// 语句的紧凑写法：声明写成 `(种类 名称 …)`，类型用 [`describe`]，其余语句取源码原文。
fn outline(ast: &Ast<'_, '_>, id: NodeId) -> String {
  let list = |range: NodeRange| {
    ast
      .children(range)
      .iter()
      .map(|&id| format!(" {}", outline(ast, id)))
      .collect::<String>()
  };
  match ast.data(id) {
    NodeData::TypeAliasDeclaration {
      name,
      type_parameters,
      ty,
      declare,
    } => format!(
      "({}type {}{} {})",
      if declare { "declare " } else { "" },
      describe(ast, name),
      type_parameters.map_or(String::new(), |list| format!(" {}", describe(ast, list))),
      describe(ast, ty)
    ),
    NodeData::EnumDeclaration {
      name,
      members,
      is_const,
      declare,
    } => format!(
      "({}{}enum {}{})",
      if declare { "declare " } else { "" },
      if is_const { "const " } else { "" },
      describe(ast, name),
      list(members)
    ),
    NodeData::EnumMember {
      name,
      initializer,
      computed,
    } => {
      let name = ast.source_text(ast.span(name));
      let name = if computed {
        format!("[{name}]")
      } else {
        name.to_owned()
      };
      match initializer {
        Some(initializer) => format!("{name}={}", ast.source_text(ast.span(initializer))),
        None => name,
      }
    }
    NodeData::ExportNamedDeclaration {
      declaration: Some(declaration),
      ..
    } => format!("(export {})", outline(ast, declaration)),
    NodeData::ModuleDeclaration {
      name,
      attributes,
      body,
      keyword,
      declare,
    } => format!(
      "({}{} {}{}{})",
      if declare { "declare " } else { "" },
      keyword.symbol(),
      ast.source_text(ast.span(name)),
      attributes.map_or(String::new(), |ty| format!(
        " with {}",
        ast.source_text(ast.span(ty))
      )),
      body.map_or(String::new(), |body| format!(" {}", outline(ast, body)))
    ),
    NodeData::ModuleBlock { body } => format!("{{{} }}", list(body)),
    NodeData::VariableDeclaration {
      declare: true,
      kind,
      declarations,
    } => format!("(declare {}{})", kind.symbol(), list(declarations)),
    NodeData::InterfaceDeclaration {
      name,
      declare: true,
      ..
    } => format!("(declare interface {})", describe(ast, name)),
    NodeData::FunctionDeclaration { body, flags, .. } if flags.contains(FunctionFlags::NO_BODY) => {
      assert!(ast.children(body).is_empty());
      let declare = if flags.contains(FunctionFlags::DECLARE) {
        "declare "
      } else {
        ""
      };
      format!("({declare}function;)")
    }
    NodeData::FunctionDeclaration { body, .. } => format!("(function{})", list(body)),
    NodeData::BlockStatement { body } => format!("(block{})", list(body)),
    NodeData::SwitchCase { consequent, .. } => format!("(case{})", list(consequent)),
    NodeData::SwitchStatement { cases, .. } => format!("(switch{})", list(cases)),
    _ => ast.source_text(ast.span(id)).to_owned(),
  }
}

/// 顶层各语句的 [`outline`]，以空格分隔。
fn program(ast: &Ast<'_, '_>) -> String {
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    panic!("expected a program")
  };
  ast
    .children(statements)
    .iter()
    .map(|&id| outline(ast, id))
    .collect::<Vec<_>>()
    .join(" ")
}

/// TypeScript 解析得到 `expected`，独立的语法解析与语义建模也成功。
#[track_caller]
fn assert_ts(source: &str, expected: &str) {
  let arena = Bump::new();
  let ast = parse_with_options(source, &arena, options(Language::TypeScript))
    .unwrap_or_else(|e| panic!("{source:?}: {e}"));
  assert_eq!(program(&ast), expected, "{source:?}");
  let parsed = syntax::parse(source, &arena, options(Language::TypeScript)).unwrap();
  semantic::analyze(&parsed, AnalyzeOptions { check: true })
    .unwrap_or_else(|e| panic!("{source:?}: {e}"));
}

/// TypeScript 在 `needle` 首次出现的位置报 `kind`。
#[track_caller]
fn assert_ts_error(source: &str, needle: &str, kind: ParseErrorKind) {
  let arena = Bump::new();
  let error = parse_with_options(source, &arena, options(Language::TypeScript)).unwrap_err();
  let offset = source
    .find(needle)
    .unwrap_or_else(|| panic!("{needle:?} not in {source:?}"));
  assert_eq!(
    (error.offset as usize, error.kind),
    (offset, kind),
    "{source:?}"
  );
}

/// JavaScript 把 `source` 报成语法错误。
#[track_caller]
fn assert_js_rejects(source: &str) {
  let arena = Bump::new();
  let error = parse_with_options(source, &arena, options(Language::JavaScript)).unwrap_err();
  assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
}

#[test]
fn type_aliases() {
  // parser.go parseTypeAliasDeclaration: `type` Identifier `=` Type, then parseSemicolon.
  for (source, expected) in [
    ("type A = B;", "(type A (ref B))"),
    (
      "type A = string | B[]",
      "(type A (| string (array (ref B))))",
    ),
    (
      "type A = B\ntype C = D",
      "(type A (ref B)) (type C (ref D))",
    ),
    // `intrinsic` is a keyword type only when no `.` follows (parser.go nextIsNotDot).
    ("type A = intrinsic;", "(type A intrinsic)"),
    ("type A = intrinsic.B;", "(type A (ref intrinsic.B))"),
    ("type A = (intrinsic);", "(type A (paren (ref intrinsic)))"),
    // Contextual keywords and type names are ordinary names here; tsc reports
    // `type string = …` from the checker (checkTypeNameIsReserved, TS2457).
    ("type type = A;", "(type type (ref A))"),
    ("type string = A;", "(type string (ref A))"),
    ("export type A = B;", "(export (type A (ref B)))"),
    // Type aliases may appear in every statement list.
    (
      "function f() { type A = B; }",
      "(function (type A (ref B)))",
    ),
    ("{ type A = B; }", "(block (type A (ref B)))"),
    (
      "switch (a) { case 1: type A = B; }",
      "(switch (case (type A (ref B))))",
    ),
  ] {
    assert_ts(source, expected);
    assert_js_rejects(source);
  }
}

#[test]
fn type_alias_spans() {
  let arena = Bump::new();
  let source = "type A = B;\ntype C = D\nexport type E = F;";
  let ast = parse_with_options(source, &arena, options(Language::TypeScript)).unwrap();
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    panic!("expected a program")
  };
  let spans: Vec<&str> = ast
    .children(statements)
    .iter()
    .map(|&id| ast.source_text(ast.span(id)))
    .collect();
  assert_eq!(spans, ["type A = B;", "type C = D", "export type E = F;"]);
}

#[test]
fn type_as_an_identifier() {
  // parser.go scanStartOfDeclaration: `type` starts a declaration only when an identifier follows
  // on the same line (nextTokenIsIdentifierOnSameLine); otherwise it is an identifier.
  for (source, expected) in [
    ("type = 1;", "type = 1;"),
    ("type;", "type;"),
    ("type\nA = B;", "type A = B;"),
    ("type.A = 1;", "type.A = 1;"),
  ] {
    assert_ts(source, expected);
  }
}

#[test]
fn type_alias_errors() {
  use ParseErrorKind::{ExpectedType, ReservedWordAsIdentifier, UnexpectedToken};
  assert_ts_error(
    "type A;",
    ";",
    UnexpectedToken {
      expected: TokenKind::Equal,
      found: TokenKind::Semi,
    },
  );
  assert_ts_error("type A = ;", ";", ExpectedType);
  // binder.go checkContextualIdentifier (TS1212); TypeScript is always strict.
  assert_ts_error("type yield = A;", "yield", ReservedWordAsIdentifier);
  assert_ts_error(
    "type A = B C;",
    "C",
    ParseErrorKind::UnexpectedToken {
      expected: TokenKind::Semi,
      found: TokenKind::Ident,
    },
  );
  // `intrinsic` stands alone; parseSemicolon then rejects the `|`.
  assert_ts_error(
    "type A = intrinsic | B;",
    "|",
    UnexpectedToken {
      expected: TokenKind::Semi,
      found: TokenKind::Pipe,
    },
  );
}

/// 子句（`if` 与循环的体）中的声明：parser.go `parseStatement` 在任何语句位置都解析声明，checker 的
/// `checkEnumDeclaration` 没有按位置报告的语法诊断。
/// `tsc/testdata/tests/cases/compiler/constEnumInEmbeddedStatements.ts`、
/// `tsc/testdata/tests/cases/conformance/constEnums/constEnum4.ts`。
#[test]
fn declarations_in_clauses() {
  let clause = |source: &str| {
    let arena = Bump::new();
    let options = options(Language::TypeScript);
    let ast =
      parse_with_options(source, &arena, options).unwrap_or_else(|e| panic!("{source:?}: {e}"));
    let NodeData::Program { statements } = ast.data(ast.root()) else {
      unreachable!()
    };
    let outlines: Vec<_> = ast
      .children(statements)
      .iter()
      .map(|&statement| {
        let body = match ast.data(statement) {
          NodeData::IfStatement {
            consequent,
            alternate,
            ..
          } => alternate.unwrap_or(consequent),
          NodeData::WhileStatement { body, .. }
          | NodeData::DoWhileStatement { body, .. }
          | NodeData::ForStatement { body, .. }
          | NodeData::ForInStatement { body, .. }
          | NodeData::ForOfStatement { body, .. } => body,
          _ => statement,
        };
        outline(&ast, body)
      })
      .collect();
    let parsed = syntax::parse(source, &arena, options).unwrap();
    semantic::analyze(&parsed, AnalyzeOptions { check: true })
      .unwrap_or_else(|e| panic!("{source:?}: {e}"));
    outlines.join(" ")
  };
  for (declaration, expected) in [
    ("enum E {}", "(enum E)"),
    ("const enum E {}", "(const enum E)"),
  ] {
    for (head, tail) in [
      ("if (a) ", ""),
      ("if (a) ; else ", ""),
      ("while (a) ", ""),
      ("do ", " while (a)"),
      ("for (;;) ", ""),
      ("for (a in b) ", ""),
      ("for (a of b) ", ""),
    ] {
      let source = format!("{head}{declaration}{tail}");
      assert_eq!(clause(&source), expected, "{source:?}");
      let arena = Bump::new();
      let error = parse_with_options(&source, &arena, options(Language::JavaScript)).unwrap_err();
      assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
    }
  }
  // 声明之后的 `else` 仍与这个 `if` 配对；函数体中的子句相同。
  assert_eq!(clause("if (a) const enum A {} else enum E {}"), "(enum E)");
  clause("function f() { if (a) enum A {} while (a) const enum B {} }");
  // 关键字之后换行时不是声明（`nextTokenIsIdentifierOnSameLine`）：子句是表达式语句。
  assert_eq!(clause("if (a) type\nA = B"), "type A = B");
  assert_eq!(clause("if (a) declare\nenum E {}"), "declare (enum E)");
}

#[test]
fn rejected_declarations_in_clauses() {
  use ParseErrorKind::{
    DeclarationInStatementPosition, ModifierNotAllowedHere, NamespaceNotAtTopLevel,
  };
  for (declaration, kind) in [
    // checker.go `checkModuleDeclaration`（TS1234、TS1235）
    ("namespace N {}", NamespaceNotAtTopLevel),
    ("module M {}", NamespaceNotAtTopLevel),
    ("module 'm' {}", NamespaceNotAtTopLevel),
    ("global {}", NamespaceNotAtTopLevel),
    ("declare namespace N {}", NamespaceNotAtTopLevel),
    // grammarchecks.go `findFirstIllegalModifier`（TS1184）
    ("declare type A = B;", ModifierNotAllowedHere),
    ("declare interface I {}", ModifierNotAllowedHere),
    ("declare enum E {}", ModifierNotAllowedHere),
    ("declare function f();", ModifierNotAllowedHere),
    ("declare var x;", ModifierNotAllowedHere),
    ("declare class C {}", ModifierNotAllowedHere),
    // checker.go `checkTypeAliasDeclaration`、`checkInterfaceDeclaration`、`checkClassDeclaration`
    // （TS1156），`compiler/typeInterfaceDeclarationsInBlockStatements1.ts`、
    // `compiler/typeAliasDeclarationEmit3.ts`。
    ("type A = B;", DeclarationInStatementPosition),
    ("interface I {}", DeclarationInStatementPosition),
    ("abstract class C {}", DeclarationInStatementPosition),
  ] {
    for head in ["if (a) ", "if (a) ; else ", "while (a) ", "for (;;) "] {
      assert_ts_error(&format!("{head}{declaration}"), declaration, kind);
    }
  }
}

#[test]
fn type_alias_names_are_types() {
  let arena = Bump::new();
  let tree = syntax::parse("type T = number; T;", &arena, options(Language::TypeScript)).unwrap();
  let model = semantic::analyze(&tree, AnalyzeOptions { check: true }).unwrap();
  let declaration = model.names().iter().find(|n| n.is_declaration).unwrap();
  assert_eq!(declaration.space, NameSpace::Type);
  assert_eq!(model.names().len(), 2);
}

#[test]
fn interfaces_in_statement_lists() {
  // parser.go parseStatement: `interface` followed by an identifier on the same line starts a
  // declaration (isStartOfDeclaration → parseDeclaration) in every statement list, like a type
  // alias. Neither the binder nor grammarchecks.go reports its position; TypeScript main
  // `fa381208`: tsc/testdata/tests/cases/conformance/types/localTypes/localTypes1.ts (function
  // bodies) and tsc/testdata/tests/cases/compiler/divergentAccessors1.ts (blocks) have no
  // `.errors.txt` baseline.
  for (source, expected) in [
    (
      "function f() { interface I {} }",
      "(function interface I {})",
    ),
    (
      "{ interface I { a: string } }",
      "(block interface I { a: string })",
    ),
    (
      "switch (a) { case 1: interface I {} default: interface J {} }",
      "(switch (case interface I {}) (case interface J {}))",
    ),
    (
      "function f() { { interface I<T> extends A<T> { a?: T } } }",
      "(function (block interface I<T> extends A<T> { a?: T }))",
    ),
    (
      "const f = () => { interface I {} };",
      "const f = () => { interface I {} };",
    ),
    (
      "class C { static { interface I {} } m() { interface J { x: I } } }",
      "class C { static { interface I {} } m() { interface J { x: I } } }",
    ),
    (
      "namespace N { function f() { interface I {} } }",
      "(namespace N { (function interface I {}) })",
    ),
    // Interfaces merge, and their names are types, so a value with the same name is no conflict.
    (
      "function f() { interface I {} interface I { b: 1 } let I = 1; }",
      "(function interface I {} interface I { b: 1 } let I = 1;)",
    ),
  ] {
    assert_ts(source, expected);
    assert_js_rejects(source);
  }
}

#[test]
fn interface_names_in_statement_lists() {
  // binder.go checkContextualIdentifier (TS1212): `yield` in a generator and `await` in an async
  // function are reserved, as for interfaces at the top level.
  use ParseErrorKind::ReservedWordAsIdentifier;
  assert_ts_error(
    "function* g() { interface yield {} }",
    "yield",
    ReservedWordAsIdentifier,
  );
  assert_ts_error(
    "async function f() { interface await {} }",
    "await {",
    ReservedWordAsIdentifier,
  );
  // Without a name on the same line, `interface` is an identifier expression (TS1212).
  assert_ts_error(
    "function f() {\ninterface\nI {} }",
    "interface",
    ReservedWordAsIdentifier,
  );
}

#[test]
fn interfaces_in_blocks_are_block_scoped() {
  let source = "function f() { { interface I {} interface I {} } interface J {} }";
  let arena = Bump::new();
  let tree = syntax::parse(source, &arena, options(Language::TypeScript)).unwrap();
  let model = semantic::analyze(&tree, AnalyzeOptions { check: true }).unwrap();
  let scopes: Vec<(ScopeKind, NameSpace)> = model
    .names()
    .iter()
    .filter(|n| n.is_declaration && n.space == NameSpace::Type)
    .map(|n| (model.scopes()[n.scope.index()].kind, n.space))
    .collect();
  assert_eq!(
    scopes,
    [
      (ScopeKind::Block, NameSpace::Type),
      (ScopeKind::Block, NameSpace::Type),
      (ScopeKind::FunctionBody, NameSpace::Type),
    ]
  );
}

#[test]
fn enums() {
  // parser.go parseEnumDeclaration and parseEnumMember: a comma-separated list with an optional
  // trailing comma; names come from parsePropertyName.
  for (source, expected) in [
    ("enum E {}", "(enum E)"),
    ("enum E { A }", "(enum E A)"),
    ("enum E { A, B = 1, C, }", "(enum E A B=1 C)"),
    (
      "enum E { 'a' = A | 1, b = a in b }",
      "(enum E 'a'=A | 1 b=a in b)",
    ),
    ("enum E { A = B.A, B = (1, 2) }", "(enum E A=B.A B=(1, 2))"),
    // Reserved words are property names; numeric and computed names are reported by the checker
    // (computeEnumMemberValue: TS2452, TS1164), not as syntax errors.
    ("enum E { class, if = 1 }", "(enum E class if=1)"),
    (
      "enum E { 1, 2n, ['a'], [a] = 1 }",
      "(enum E 1 2n ['a'] [a]=1)",
    ),
    ("const enum E { A }", "(const enum E A)"),
    ("export enum E { A }", "(export (enum E A))"),
    ("export const enum E { A }", "(export (const enum E A))"),
    // An enum ends at `}`; no semicolon is parsed.
    ("enum E {} enum F {}", "(enum E) (enum F)"),
    ("enum E {};", "(enum E) ;"),
    ("function f() { enum E { A } }", "(function (enum E A))"),
    ("{ const enum E {} }", "(block (const enum E))"),
    (
      "switch (a) { default: enum E {} }",
      "(switch (case (enum E)))",
    ),
    // Names follow parseIdentifier; `eval` and `arguments` are not checked here.
    ("enum eval {}", "(enum eval)"),
    ("enum type {}", "(enum type)"),
  ] {
    assert_ts(source, expected);
    assert_js_rejects(source);
  }
}

#[test]
fn enum_member_contexts() {
  // parseEnumDeclaration clears [Yield] and [Await] for the members, so `await` and `yield` are
  // names there even inside async functions and generators, and the strict-mode check rejects
  // `yield`.
  assert_ts(
    "async function f() { enum E { A = await } }",
    "(function (enum E A=await))",
  );
  assert_ts_error(
    "function* g() { enum E { A = yield } }",
    "yield }",
    ParseErrorKind::ReservedWordAsIdentifier,
  );
  // `in` is allowed in an initializer even inside a `for` head initializer.
  assert_ts(
    "for (var a = () => { enum E { A = 'a' in b } }; ;) break;",
    "for (var a = () => { enum E { A = 'a' in b } }; ;) break;",
  );
}

#[test]
fn enum_errors() {
  use ParseErrorKind::{
    EnumMemberSeparator, ExpectedPropertyName, ReservedWordAsIdentifier, UnexpectedToken,
  };
  // parser.go parseDelimitedList reports TS1357 for PCEnumMembers.
  assert_ts_error("enum E { A B }", "B", EnumMemberSeparator);
  assert_ts_error("enum E { A; B }", ";", EnumMemberSeparator);
  assert_ts_error("enum E { A: 1 }", ":", EnumMemberSeparator);
  assert_ts_error("enum E { , }", ",", ExpectedPropertyName);
  assert_ts_error("enum E { A,, }", ", }", ExpectedPropertyName);
  assert_ts_error(
    "enum E;",
    ";",
    UnexpectedToken {
      expected: TokenKind::LBrace,
      found: TokenKind::Semi,
    },
  );
  assert_ts_error("enum class {}", "class", ReservedWordAsIdentifier);
  assert_ts_error("enum static {}", "static", ReservedWordAsIdentifier);
  assert_ts_error("enum E { A = }", "}", ParseErrorKind::ExpectedExpression);
}

/// conformance/classes/members/privateNames/privateNameEnum.ts：枚举成员可以按私有名称解析，checker.go
/// `checkEnumMember` 的 TS18024 是普通诊断。它不是类成员，类体内外、同名多次都接受。
#[test]
fn private_enum_member_names() {
  let source = "enum E { #a, #a = 1, b, #if = b }";
  let arena = Bump::new();
  let ast = parse_with_options(source, &arena, options(Language::TypeScript)).unwrap();
  let names: Vec<_> = ast
    .node_data()
    .iter()
    .filter_map(|data| match *data {
      NodeData::EnumMember { name, computed, .. } => {
        assert!(!computed);
        let private = matches!(ast.data(name), NodeData::PrivateIdentifier { .. });
        Some((ast.source_text(ast.span(name)), private))
      }
      _ => None,
    })
    .collect();
  assert_eq!(
    names,
    [("#a", true), ("#a", true), ("b", false), ("#if", true)]
  );
  // 类中的枚举不声明类的私有成员：给 `this.#m` 赋值仍按类中的方法判定（TS2803）。
  assert_ts_error(
    "class C { #m() {} f() { enum E { #m } this.#m = 1; } }",
    "#m = 1",
    ParseErrorKind::PrivateMethodAssignment,
  );
  // binder.go `checkPrivateIdentifier` 的 TS18012 不区分位置。
  assert_ts_error(
    "enum E { #constructor }",
    "#constructor",
    ParseErrorKind::PrivateConstructorName,
  );
  // 计算名称与初始值是表达式，单独的私有名称不能作表达式。
  assert_ts_error(
    "enum E { [#a] }",
    "#a",
    ParseErrorKind::UnexpectedPrivateName,
  );
}

#[test]
fn enum_names_are_values() {
  let arena = Bump::new();
  let tree = syntax::parse(
    "enum E { A = x, [y] = 1 } E;",
    &arena,
    options(Language::TypeScript),
  )
  .unwrap();
  let model = semantic::analyze(&tree, AnalyzeOptions { check: true }).unwrap();
  let names: Vec<(&str, NameSpace, bool)> = model
    .names()
    .iter()
    .map(|n| {
      (
        tree.ast().source_text(tree.ast().span(n.node)),
        n.space,
        n.is_declaration,
      )
    })
    .collect();
  let mut names = names;
  names.sort_unstable_by_key(|&(name, ..)| name);
  assert_eq!(
    names,
    [
      ("E", NameSpace::Value, true),
      ("E", NameSpace::Value, false),
      ("x", NameSpace::Value, false),
      ("y", NameSpace::Value, false),
    ]
  );
}

#[test]
fn namespaces() {
  for (source, expected) in [
    ("namespace N {}", "(namespace N { })"),
    ("module M { var a; }", "(module M { var a; })"),
    (
      "namespace A.B.C { function f() {} }",
      "(namespace A (namespace B (namespace C { (function) })))",
    ),
    // 点分名称之后的部分是 IdentifierName（`parseIdentifierName`）
    (
      "namespace A.class {}",
      "(namespace A (namespace class { }))",
    ),
    (
      "namespace N { namespace M { export const a = 1; } }",
      "(namespace N { (namespace M { (export const a = 1;) }) })",
    ),
    (
      "namespace N { type T = 1; enum E {} interface I {} }",
      "(namespace N { (type T (lit 1)) (enum E) interface I {} })",
    ),
    // 体中的 import、export 声明在 checker 中检查（TS1147、TS1194 等），解析器接受
    (
      "namespace N { import a from 'a'; export { a }; }",
      "(namespace N { import a from 'a'; export { a }; })",
    ),
    ("export namespace N {}", "(export (namespace N { }))"),
    ("export module M.N {}", "(export (module M (module N { })))"),
    // `global` 之外没有 `declare` 时的 TS2669、TS2670 是普通诊断
    ("global {}", "(global global { })"),
    // `namespace` 之后同一行不是名称时是标识符（`scanStartOfDeclaration`）
    ("namespace\nN\n{}", "namespace N (block)"),
    ("module;", "module;"),
    ("namespace = 1;", "namespace = 1;"),
    ("global;", "global;"),
  ] {
    assert_ts(source, expected);
  }
}

#[test]
fn namespace_spans() {
  let source = "namespace A.B {}";
  let arena = Bump::new();
  let ast = parse_with_options(source, &arena, options(Language::TypeScript)).unwrap();
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    unreachable!()
  };
  let outer = ast.children(statements)[0];
  let NodeData::ModuleDeclaration {
    body: Some(inner), ..
  } = ast.data(outer)
  else {
    panic!("expected a namespace")
  };
  assert_eq!(ast.source_text(ast.span(outer)), "namespace A.B {}");
  assert_eq!(ast.source_text(ast.span(inner)), "B {}");
}

#[test]
fn namespace_errors() {
  for (source, needle, kind) in [
    // checker.go `checkGrammarModuleElementContext`（TS1235、TS1234）
    (
      "function f() { namespace N {} }",
      "namespace",
      ParseErrorKind::NamespaceNotAtTopLevel,
    ),
    (
      "{ module M {} }",
      "module",
      ParseErrorKind::NamespaceNotAtTopLevel,
    ),
    (
      "{ declare module 'm' {} }",
      "declare",
      ParseErrorKind::NamespaceNotAtTopLevel,
    ),
    // `checkModuleDeclaration` 的 TS1035
    ("module 'm' {}", "'m'", ParseErrorKind::QuotedModuleName),
    (
      "namespace N { module 'm' {} }",
      "'m'",
      ParseErrorKind::QuotedModuleName,
    ),
    // `namespace` 之后的字符串按 `parseIdentifier` 报 TS1003
    (
      "namespace 'm' {}",
      "'m'",
      ParseErrorKind::UnexpectedToken {
        expected: TokenKind::Ident,
        found: TokenKind::String,
      },
    ),
    ("namespace A. {}", "{", ParseErrorKind::ExpectedPropertyName),
    (
      "namespace N { return; }",
      "return",
      ParseErrorKind::ReturnOutsideFunction,
    ),
    (
      "namespace N {",
      "{",
      ParseErrorKind::UnexpectedToken {
        expected: TokenKind::RBrace,
        found: TokenKind::Eof,
      },
    ),
  ] {
    let offset = source.rfind(needle).unwrap();
    let arena = Bump::new();
    let error = parse_with_options(source, &arena, options(Language::TypeScript)).unwrap_err();
    let offset = if needle == "{" && kind != ParseErrorKind::ExpectedPropertyName {
      source.len()
    } else {
      offset
    };
    assert_eq!(
      (error.offset as usize, error.kind),
      (offset, kind),
      "{source:?}"
    );
  }
  for source in ["namespace N {}", "declare module 'm';", "module M {}"] {
    assert_js_rejects(source);
  }
}

#[test]
fn export_default_in_module_bodies() {
  // parser.go `parseModuleBlock` 按 `parseStatement` 解析体，`export default` 与顶层相同。TypeScript
  // main `fa381208`：compiler/es5ExportDefaultClassDeclaration4.ts、
  // es5ExportDefaultFunctionDeclaration4.ts、exportDefaultVariable.ts、typeAliasExport.ts 与
  // moduleAugmentationOfAlias.ts 都没有 `.errors.txt` 基线。
  for (source, expected) in [
    (
      "declare module 'm' { export default io; }",
      "(declare module 'm' { export default io; })",
    ),
    (
      "declare module \"foo\" { export default class C { method(): C; } export var after: C; }",
      "(declare module \"foo\" { export default class C { method(): C; } (export var after: C;) })",
    ),
    (
      "declare module \"bar\" { export default function func(): typeof func; var b: 1; }",
      "(declare module \"bar\" { export default function func(): typeof func; var b: 1; })",
    ),
    (
      "declare module './a' { export default interface I { x: number; } }",
      "(declare module './a' { export default interface I { x: number; } })",
    ),
    (
      "declare module 'a' { export default undefined\n export var a; }",
      "(declare module 'a' { export default undefined (export var a;) })",
    ),
    (
      "declare module 'm' { export default a.b?.c; }",
      "(declare module 'm' { export default a.b?.c; })",
    ),
    (
      "declare global { export default interface I {} }",
      "(declare global global { export default interface I {} })",
    ),
    // checker.go `checkExportAssignment`：命名空间中的 `export default 表达式` 由 `isContainedByNamespace`
    // 之后的 `c.error` 报 TS1319（compiler/parserExportAssignment9.ts），不是语法诊断。
    (
      "namespace N { export default 1; }",
      "(namespace N { export default 1; })",
    ),
    (
      "declare namespace N { export default 1 + 1; }",
      "(declare namespace N { export default 1 + 1; })",
    ),
  ] {
    assert_ts(source, expected);
    assert_js_rejects(source);
  }
  // grammarchecks.go `checkGrammarModifiers`：容器是命名空间（不是以字符串命名的模块或 `global`）时，
  // 带 `default` 修饰符的声明在 `default` 处报 TS1319。compiler/exportDefaultFunctionInNamespace.ts、
  // exportDefaultClassInNamespace.ts。
  for (source, needle) in [
    ("namespace N { export default function () {} }", "default"),
    (
      "namespace N { export default async function () {} }",
      "default",
    ),
    ("namespace N { export default class {} }", "default"),
    (
      "namespace N { export default abstract class C {} }",
      "default",
    ),
    ("namespace N { export default interface I {} }", "default"),
    (
      "declare namespace N { export default function f(): void; }",
      "default",
    ),
    (
      "declare module 'm' { namespace N { export default class C {} } }",
      "default class",
    ),
  ] {
    assert_ts_error(source, needle, ParseErrorKind::DefaultExportInNamespace);
  }
  // checker.go `checkExportAssignment`：ambient 模块中 `export =` 与 `export default` 的表达式须是
  // EntityNameExpression，否则在表达式处用 `grammarErrorOnNode` 报 TS2714
  // （compiler/ambientExportDefaultErrors.ts）。
  for (source, needle) in [
    ("declare module 'm' { export default 1; }", "1"),
    ("declare module 'm' { export default 2 + 2; }", "2 + 2"),
    (
      "declare module 'm' { export default typeof Foo.default; }",
      "typeof",
    ),
    ("declare module 'm' { export default a[0]; }", "a[0]"),
    ("declare module 'm' { export = 2 + 2; }", "2 + 2"),
  ] {
    assert_ts_error(source, needle, ParseErrorKind::AmbientExportExpression);
  }
}

#[test]
fn namespace_scopes() {
  let source = "namespace N { var a; function f() {} } a; N;";
  let arena = Bump::new();
  let tree = syntax::parse(source, &arena, options(Language::TypeScript)).unwrap();
  let model = semantic::analyze(&tree, AnalyzeOptions { check: true }).unwrap();
  let kinds: Vec<ScopeKind> = model.scopes().iter().map(|scope| scope.kind).collect();
  assert_eq!(
    kinds,
    [
      ScopeKind::Program,
      ScopeKind::Namespace,
      ScopeKind::Function,
      ScopeKind::FunctionBody,
    ]
  );
  // `a`、`f` 都绑定在命名空间中，外面的 `a` 不引用它；`N` 是顶层的值。
  let namespace = model
    .names()
    .iter()
    .filter(|name| name.is_declaration && name.scope.index() == 1)
    .map(|name| tree.ast().source_text(tree.ast().span(name.node)))
    .collect::<Vec<_>>();
  assert_eq!(namespace, ["a", "f"]);
}

#[test]
fn declare_declarations() {
  for (source, expected) in [
    ("declare var a;", "(declare var a)"),
    ("declare let a: number, b;", "(declare let a: number b)"),
    // ambient 中的 `const` 与绑定模式不需要初始值（`checkGrammarVariableDeclaration`）
    ("declare const a, { b } : T;", "(declare const a { b } : T)"),
    (
      "declare function f(a: number): void;",
      "(declare function;)",
    ),
    (
      "declare function f()\ndeclare var a",
      "(declare function;) (declare var a)",
    ),
    ("declare enum E { A }", "(declare enum E A)"),
    ("declare const enum E { A }", "(declare const enum E A)"),
    ("declare type T = 1;", "(declare type T (lit 1))"),
    // `declare type` 不看换行（`scanStartOfDeclaration`），名称前的换行另报 TS1142
    ("declare interface I {}", "(declare interface I)"),
    (
      "declare namespace N { var a; }",
      "(declare namespace N { var a; })",
    ),
    (
      "declare namespace N { function f(); let x: T; }",
      "(declare namespace N { (function;) let x: T; })",
    ),
    ("declare module 'm' {}", "(declare module 'm' { })"),
    ("declare module 'm';", "(declare module 'm')"),
    (
      "declare module 'm' { export function f(); }",
      "(declare module 'm' { (export (function;)) })",
    ),
    (
      "declare global { var a; }",
      "(declare global global { var a; })",
    ),
    // `global` 之后同一行的标识符不必隔开（`parseAmbientExternalModuleDeclaration` 的分号可自动插入）
    ("declare global\nx", "(declare global global) x"),
    (
      "declare namespace A.B {}",
      "(declare namespace A (namespace B { }))",
    ),
    // ambient 中的 `module "m"`（嵌套的 ambient 模块）
    (
      "declare namespace N { module 'm' {} }",
      "(declare namespace N { (module 'm' { }) })",
    ),
    ("export declare var a;", "(export (declare var a))"),
    (
      "export declare function f();",
      "(export (declare function;))",
    ),
    (
      "namespace N { declare var a; }",
      "(namespace N { (declare var a) })",
    ),
    // 初始值（`checkAmbientInitializer`）
    (
      "declare const a = 1, b = 'b', c = -1, d = 1n, e = true, f = `x`, g = -1n;",
      "(declare const a = 1 b = 'b' c = -1 d = 1n e = true f = `x` g = -1n)",
    ),
    // ambient 中可以用严格模式的保留词作名称，函数名与参数也可以是 `eval`、`arguments`
    ("declare var package;", "(declare var package)"),
    ("declare function eval(arguments);", "(declare function;)"),
    // `declare` 之后换行，或不是声明时，`declare` 是标识符
    ("declare\nvar a;", "declare var a;"),
    ("declare;", "declare;"),
    ("declare = 1;", "declare = 1;"),
  ] {
    assert_ts(source, expected);
  }
}

#[test]
fn declare_errors() {
  use ParseErrorKind::*;
  for (source, needle, kind) in [
    // grammarchecks.go `findFirstIllegalModifier`（TS1184）
    (
      "function f() { declare var a; }",
      "declare",
      ModifierNotAllowedHere,
    ),
    (
      "{ declare function f(); }",
      "declare",
      ModifierNotAllowedHere,
    ),
    (
      "if (a) { declare type T = 1; }",
      "declare",
      ModifierNotAllowedHere,
    ),
    // `checkGrammarModifiers`（TS1038）
    (
      "declare namespace N { declare var a; }",
      "declare var",
      DeclareInAmbientContext,
    ),
    (
      "declare module 'm' { export declare var a; }",
      "declare var",
      DeclareInAmbientContext,
    ),
    // `checkGrammarStatementInAmbientContext`（TS1036、TS1183）
    (
      "declare namespace N { a; }",
      "a;",
      StatementInAmbientContext,
    ),
    ("declare namespace N { ; }", ";", StatementInAmbientContext),
    (
      "declare module 'm' { if (a) {} }",
      "if",
      StatementInAmbientContext,
    ),
    (
      "declare function f() {}",
      "{",
      ImplementationInAmbientContext,
    ),
    (
      "declare namespace N { function f() {} }",
      "{} }",
      ImplementationInAmbientContext,
    ),
    // TS1040、TS1221
    (
      "declare async function f();",
      "async",
      AsyncInAmbientContext,
    ),
    (
      "declare namespace N { async function f(); }",
      "async",
      AsyncInAmbientContext,
    ),
    ("declare function* f();", "*", GeneratorInAmbientContext),
    // `using`（TS1545）与 `await using`（TS1546）不能在 ambient 中
    ("declare using a;", "declare", UsingInAmbientContext),
    ("declare await using a;", "declare", UsingInAmbientContext),
    (
      "declare namespace N { using a = b; }",
      "using",
      UsingInAmbientContext,
    ),
    // `checkAmbientInitializer`（TS1039、TS1254）
    ("declare var a = 1;", "1", AmbientInitializer),
    ("declare let a = 1;", "1", AmbientInitializer),
    ("declare const a: number = 1;", "1", AmbientInitializer),
    ("declare const a = x;", "x", AmbientConstInitializer),
    ("declare const a = `${x}`;", "`", AmbientConstInitializer),
    ("declare const a = +1;", "+", AmbientConstInitializer),
    ("declare const a = !0;", "!", AmbientConstInitializer),
    // 不是枚举成员引用的形状，见 `ambient_enum_references`
    (
      "declare const a = f()['A'];",
      "f()",
      AmbientConstInitializer,
    ),
    ("declare const a = E[x];", "E[", AmbientConstInitializer),
    ("declare const a = (E.A);", "(", AmbientConstInitializer),
    ("declare const a = E.A();", "E.A", AmbientConstInitializer),
    // TS1255
    ("declare let a!: number;", "!", InvalidDefiniteAssignment),
    // 变量名仍不能是 `eval`、`arguments`（`bindVariableDeclarationOrBindingElement`）
    ("declare var eval;", "eval", RestrictedBindingIdentifier),
    // binder.go `bindModuleDeclaration`（TS2668）
    ("export global {}", "export", ExportOnAmbientModule),
    (
      "export declare module 'm' {}",
      "export",
      ExportOnAmbientModule,
    ),
    ("export declare global {}", "export", ExportOnAmbientModule),
    (
      "namespace N { export declare module 'm' {} }",
      "export",
      ExportOnAmbientModule,
    ),
    // `parseTypeAliasDeclaration`（TS1142）
    ("declare type\nT = 1;", "T", LineBreakNotPermitted),
  ] {
    assert_ts_error(source, needle, kind);
  }
  for source in ["declare var a;", "declare function f();"] {
    assert_js_rejects(source);
  }
}

/// grammarchecks.go `isInitializerSimpleLiteralEnumReference`：属性访问，或 EntityName 以字面量作下标，
/// 类型是枚举时合法，否则报 TS1254。类型无法由单文件判定，形状符合就接受；形状不符的见
/// `ambient_errors` 中的 TS1254。
#[test]
fn ambient_enum_references() {
  let arena = Bump::new();
  for source in [
    // compiler/ambientModuleWithTemplateLiterals.ts
    "declare const a = E.A;",
    "declare const a = E['A'];",
    "declare const a = E[`A`];",
    "declare const a = N.E[0];",
    "declare const a = N.E[-1];",
    "declare const a = E?.A;",
    "declare class C { static readonly a = E.A; }",
  ] {
    let result = parse_with_options(source, &arena, options(Language::TypeScript));
    assert!(result.is_ok(), "{source}: {result:?}");
  }
}

/// `declare` 字段的初始值也在 ambient 上下文中（parser.go `parseClassElement`），binder.go
/// `checkContextualIdentifier` 不检查其中的名称，所以可以引用名称是保留词的枚举。没有 `declare` 的字段照常
/// 检查（TS1212）。预期与 TypeScript 7.1.2 的 `tsc` 输出逐条核对。
#[test]
fn declare_field_initializers_are_ambient() {
  use ParseErrorKind::{
    AmbientConstInitializer, AmbientInitializer, ImplementationInAmbientContext,
    ReservedWordAsIdentifier,
  };
  let arena = Bump::new();
  let script = options(Language::TypeScript);
  let module = script.with_source_type(SourceType::Module);
  for source in [
    "class A { declare readonly b = let.c; }",
    "class A { declare static readonly b = let['c']; declare readonly d = static?.e; }",
    "class A { declare readonly b = public.E.c; }",
    "class A { declare readonly b = yield.c; }",
    "function* f() { class A { declare readonly b = yield.c; } }",
    "class A { declare readonly b = await.c; }",
    "async function f() { class A { declare readonly b = await.c; } }",
    "x = class { declare readonly b = interface.c; };",
    // 剩余参数之后的逗号同样只在 ambient 上下文之外检查（TS1013）
    "class A { declare readonly b = f((...a,) => let).c; }",
  ] {
    for (source, options) in [
      (source.to_owned(), script),
      (source.to_owned(), module),
      (format!("{source} export {{}};"), script),
    ] {
      let result = parse_with_options(&source, &arena, options);
      assert!(result.is_ok(), "{source}: {result:?}");
    }
    assert_js_rejects(source);
  }
  for (source, needle, kind) in [
    (
      "class A { readonly b = let.c; }",
      "let",
      ReservedWordAsIdentifier,
    ),
    // `declare` 只影响它修饰的字段
    (
      "class A { declare readonly a = B.c; readonly b = let.c; }",
      "let",
      ReservedWordAsIdentifier,
    ),
    // 初始值的形式照常检查（TS1254、TS1039）
    (
      "class A { declare readonly b = let; }",
      "let",
      AmbientConstInitializer,
    ),
    ("class A { declare b = let.c; }", "let", AmbientInitializer),
    // 其中的方法不能有方法体（TS1183）
    (
      "class A { declare readonly b = f(class { m() {} }).c; }",
      "{} })",
      ImplementationInAmbientContext,
    ),
  ] {
    assert_ts_error(source, needle, kind);
  }
}

/// ambient 上下文中剩余参数之后可以有尾逗号：grammarchecks.go `checkGrammarParameterList` 只在
/// `NodeFlagsAmbient` 没有置位时才检查它（TS1013）。JavaScript 总是不允许（ES2026 §15.1）。
#[test]
fn rest_parameter_trailing_comma_in_ambient_contexts() {
  use ParseErrorKind::{
    InvalidIndexSignatureParameter, RestElementNotLast, RestElementTrailingComma,
  };
  let arena = Bump::new();
  let typescript = options(Language::TypeScript);
  let declaration_file = options(Language::TypeScriptDeclaration);
  let tree = |source: &str, options: ParseOptions| {
    let parsed =
      syntax::parse_checked(source, &arena, options).unwrap_or_else(|e| panic!("{source:?}: {e}"));
    estree::to_json(&parsed).unwrap()
  };
  for (source, options) in [
    ("declare function f(...a: any[],): void;", typescript),
    (
      "declare function f(b, ...[a]: any[] /* , */ , /* ) */);",
      typescript,
    ),
    (
      "declare class A { constructor(...a: B[],); c(...d: B[],): E; }",
      typescript,
    ),
    (
      "declare namespace N { function f(...a: any[],): void }",
      typescript,
    ),
    (
      "declare module 'm' { function f(...a: any[],): void }",
      typescript,
    ),
    (
      "declare global { function f(...a: any[],): void }",
      typescript,
    ),
    ("export declare function f(...a: any[],): void;", typescript),
    // 类型中的参数列表
    ("declare let f: (...a: any[],) => void;", typescript),
    (
      "declare let f: abstract new (...a: any[],) => void;",
      typescript,
    ),
    (
      "declare let f: { (...a: any[],): void; new (...b: any[],): C; d(...e: any[],): void };",
      typescript,
    ),
    (
      "declare type A<B extends (...c: any[],) => void> = B;",
      typescript,
    ),
    // 箭头函数
    ("declare class A extends f((...a,) => 1) {}", typescript),
    ("declare class A extends f((b, ...a,) => 1) {}", typescript),
    (
      "declare class A extends f((...a: any[],): any => 1) {}",
      typescript,
    ),
    // parser.go `parseClassElement`：`declare` 字段也在 ambient 上下文中
    ("class A { declare b: (...c: any[],) => void; }", typescript),
    (
      "class A { static declare readonly b?: { c(...d: any[],): void }; }",
      typescript,
    ),
    // 声明文件整个是 ambient 上下文
    ("export function f(...a: any[],): void;", declaration_file),
    ("interface A { b(...c: any[],): void }", declaration_file),
  ] {
    // 逗号换成空格后，语法树与各节点的位置都不变
    let spaced = source.replace(",)", " )").replace(", /* )", "  /* )");
    assert_ne!(source, spaced);
    assert_eq!(tree(source, options), tree(&spaced, options), "{source:?}");
  }

  for (source, needle, kind) in [
    // ambient 上下文之外
    ("function f(...a,) {}", ",)", RestElementTrailingComma),
    (
      "type A = (...b: any[],) => void;",
      ",)",
      RestElementTrailingComma,
    ),
    (
      "interface A { b(...c: any[],): void }",
      ",)",
      RestElementTrailingComma,
    ),
    ("(...a,) => 1;", ",)", RestElementTrailingComma),
    (
      "class A { b: (...c: any[],) => void; }",
      ",)",
      RestElementTrailingComma,
    ),
    // `declare` 只影响它修饰的声明或字段
    (
      "declare function f(...a: B[]): void; function g(...a: C[],) {}",
      ",)",
      RestElementTrailingComma,
    ),
    (
      "class A { declare b: (...c: D[]) => void; e(...f: D[],) {} }",
      ",)",
      RestElementTrailingComma,
    ),
    // 绑定模式照常检查（grammarchecks.go `checkGrammarBindingElement`）
    (
      "declare function f([...a,]: any): void;",
      ",]",
      RestElementTrailingComma,
    ),
    (
      "declare function f({ ...a, }: any): void;",
      ", }",
      RestElementTrailingComma,
    ),
    // 只能有一个逗号，剩余参数仍须是最后一项（TS1014）
    (
      "declare function f(...a: B[],,): void;",
      "...a",
      RestElementNotLast,
    ),
    (
      "declare function f(...a: B[], b: C): void;",
      "...a",
      RestElementNotLast,
    ),
    // 索引签名的参数列表另有规则（TS1025）
    (
      "declare class A { [b: string,]: any }",
      ",]",
      InvalidIndexSignatureParameter,
    ),
  ] {
    assert_ts_error(source, needle, kind);
  }
  assert_js_rejects("function f(...a,) {}");
}

/// `declare` 字段的名称与类型在 ambient 上下文中（parser.go `parseClassElement`），binder.go
/// `checkContextualIdentifier` 不检查其中的名称；没有 `declare` 的字段照常检查（TS1212、TS1100）。
/// 类型也不沿用外层 generator 的 `[Yield]`（`parseType`），计算属性名沿用（`parseComputedPropertyName`）。
#[test]
fn reserved_names_in_declare_fields() {
  use ParseErrorKind::{ReservedWordAsIdentifier, RestrictedBindingIdentifier};
  let arena = Bump::new();
  for source in [
    "class A { declare b: (yield: string, let: any) => void; }",
    "class A { declare b: typeof yield; }",
    "class A { declare b: (arguments: any, eval: any) => void; }",
    "class A { declare [let]: any; declare static readonly [static.b]?: any; }",
    "class A { declare [yield]: any; declare [yield.b]: any; }",
    "function* f() { class A { declare b: yield; } }",
    "function* f() { class A { declare b: typeof yield; } }",
    "function* f() { class A { declare b: yield.c<yield>[]; } }",
    "function* f() { class A { declare b: { c: yield; [yield]: (yield: any) => yield }; } }",
    "function* f() { class A { declare [let]: yield; } }",
  ] {
    let result = parse_with_options(source, &arena, options(Language::TypeScript));
    assert!(result.is_ok(), "{source}: {result:?}");
    assert_js_rejects(source);
  }
  assert_ts_error(
    "class A { b: (yield: string) => void; }",
    "yield",
    ReservedWordAsIdentifier,
  );
  assert_ts_error(
    "class A { b: (eval: any) => void; }",
    "eval",
    RestrictedBindingIdentifier,
  );
  for (source, needle) in [
    ("class A { [let]: any; }", "let"),
    ("class A { declare a: any; [let]: any; }", "let"),
    ("function* f() { class A { b: yield; } }", "yield"),
    ("function* f() { class A { b: typeof yield; } }", "yield"),
    (
      "function* f() { class A { declare a: any; b: yield; } }",
      "yield",
    ),
  ] {
    assert_ts_error(source, needle, ReservedWordAsIdentifier);
  }
  // generator 中 `[yield]` 是 YieldExpression，不能作字段的计算属性名（TS1166）
  assert_ts_error(
    "function* f() { class A { declare [yield]: any; } }",
    "[yield]",
    ParseErrorKind::DynamicClassFieldName,
  );
}

/// ambient 上下文中计算属性名 `[await]` 在模块中也合法：binder 不检查它，parser.go `parsePropertyName`
/// 又恢复 `statementHasAwaitIdentifier`，不使 tsc 重新解析所在的语句。语句在 await 上下文中解析时，
/// `await` 之后缺少操作数（TS1109）。预期与 TypeScript 7.1.2 的 `tsc` 输出逐条核对。
#[test]
fn computed_await_names_in_ambient_contexts() {
  let arena = Bump::new();
  let script = options(Language::TypeScript);
  let module = script.with_source_type(SourceType::Module);
  let parse = |source: &str, options: ParseOptions| {
    parse_with_options(source, &arena, options)
      .map(|_| ())
      .map_err(|error| error.kind)
  };
  for source in [
    "class A { declare [await]: any; }",
    "class A { declare static readonly [await.b]?: any; }",
    "x = class { declare [await]: any; };",
    "{ class A { declare [await]: any; } }",
    "await(1); class A { declare [await]: any; }",
    "class A { b = class { declare [await]: any; }; }",
    "(a = class { declare [await]: any; }) => 1;",
    "namespace N { export class A { declare [await]: any; } }",
    "declare let { [await]: a }: any;",
    "declare function f({ [await]: a }: any): await;",
  ] {
    assert_eq!(parse(source, script), Ok(()), "{source}");
    assert_eq!(parse(source, module), Ok(()), "{source}");
    let detected = format!("{source} export {{}};");
    assert_eq!(parse(&detected, script), Ok(()), "{source}");
  }
  let exported = "export const a = class { declare [await]: any; };";
  assert_eq!(parse(exported, script), Ok(()));

  // 文件是模块时才是错误
  for source in [
    "class A { [await]: any; }",
    "class A { declare b: any; [await]: any; }",
    // 同一条语句的其他 `await` 使它重新解析，包括合法的类型名
    "class A { declare [await]: any; b = await(1); }",
    "class A { declare [await]: await; }",
    "class A { declare b: await; declare [await]: any; }",
    "class A extends f(function await() {}) { declare b: await; }",
    "declare let { [await]: a }: await;",
  ] {
    assert_eq!(parse(source, script), Ok(()), "{source}");
    for (source, options) in [
      (source.to_owned(), module),
      (format!("{source} export {{}};"), script),
    ] {
      let error = parse(&source, options).unwrap_err();
      assert!(error.is_syntax_error(), "{source}: {error:?}");
    }
  }
  // 总在 await 上下文中
  for source in [
    "async function f() { class A { declare [await]: any; } }",
    "class A { static { class B { declare [await]: any; } } }",
    "async () => class { declare [await]: any; };",
  ] {
    for options in [script, module] {
      let error = parse(source, options).unwrap_err();
      assert!(error.is_syntax_error(), "{source}: {error:?}");
    }
  }
}

/// `declare` 声明中作名称的 `await`。binder.go `checkContextualIdentifier` 跳过 ambient 上下文；parser.go
/// 的 `reparseTopLevelAwait` 只重新解析 `statementHasAwaitIdentifier` 仍为真的语句，绑定名、class、
/// 枚举与命名空间都会恢复它，所以在模块中也合法（TypeScript main
/// `89f33179f4362995cc4a9d523e49493f52127b31`；conformance/externalModules/topLevelAwait.2.ts 与
/// topLevelAwait.3.ts）。
#[test]
fn await_names_in_ambient_declarations() {
  let arena = Bump::new();
  let script = options(Language::TypeScript);
  let module = script.with_source_type(SourceType::Module);
  for source in [
    "declare const await: any;",
    "declare var a, await: any;",
    "declare let { await, a: [b] }: any;",
    "declare let [await]: any;",
    r"declare const aw\u0061it: any;",
    "declare function await(): void;",
    "declare function f(await: any, ...{ await: b }: any): void;",
    "declare enum await {}",
    "declare const enum await { await, a = await }",
    "declare namespace await {}",
    "declare namespace await.await {}",
    "declare class await {}",
    "declare class C<await> extends await {}",
    "declare abstract class C<T> extends await<T> implements await { [await]: await; await(await: await): await; }",
    "declare var a: await, b: await.c, c: typeof await;",
    "declare namespace N { const await: any; class C extends await {} interface await {} type T<await> = await; }",
    "declare module 'm' { function await(): await; import await = N.await; }",
    "declare global { enum await {} var a: await; }",
    "export declare const await: any;",
    "export declare class await<await> {}",
    "export declare namespace N { export class C extends await {} }",
  ] {
    for (source, options) in [
      (source.to_owned(), script),
      (source.to_owned(), module),
      (format!("{source} export {{}};"), script),
    ] {
      let result = parse_with_options(&source, &arena, options);
      assert!(result.is_ok(), "{source}: {result:?}");
    }
  }
}

/// 接口与类型别名的名称、类型参数按 `parseIdentifier` 解析：在模块中重新解析时 `await` 不是标识符。
/// `export declare class` 的 `extends` 与类体总在 await 上下文中（`parseClassDeclarationOrExpression`）。
#[test]
fn await_names_rejected_in_ambient_module_declarations() {
  let arena = Bump::new();
  let script = options(Language::TypeScript);
  let module = script.with_source_type(SourceType::Module);
  for source in [
    "declare interface await {}",
    "declare interface I<await> {}",
    "declare type await = any;",
    "declare type T<await> = any;",
    "declare function f<await>(): void;",
  ] {
    let offset = u32::try_from(source.find("await").unwrap()).unwrap();
    let error = parse_with_options(source, &arena, module).unwrap_err();
    assert_eq!(
      (error.offset, error.kind),
      (offset, ParseErrorKind::ReservedWordAsIdentifier),
      "{source}"
    );
    assert!(
      parse_with_options(source, &arena, script).is_ok(),
      "{source}"
    );
    let detected = format!("{source} export {{}};");
    let error = parse_with_options(&detected, &arena, script).unwrap_err();
    assert_eq!(
      (error.offset, error.kind),
      (offset, ParseErrorKind::ReservedWordAsIdentifier),
      "{source}"
    );
  }
  for source in [
    "export declare class C extends await {}",
    "export declare class C { [await]: any; }",
  ] {
    for options in [script, module] {
      let error = parse_with_options(source, &arena, options).unwrap_err();
      assert!(error.kind.is_syntax_error(), "{source}: {error:?}");
    }
  }
  // 其他语句照常重新解析，不影响 `declare` 声明
  let source = "await(a); declare class await {} export {};";
  assert!(parse_with_options(source, &arena, script).is_ok());
}

/// parser.go `parseAmbientExternalModuleDeclaration`：`module "m"` 之后可以有 `with` 与对象类型。
#[test]
fn module_attributes() {
  for (source, expected) in [
    // compiler/importAttributeType1.ts
    (
      "declare module '*.css' with { type: 'css' } { var a; }",
      "(declare module '*.css' with { type: 'css' } { var a; })",
    ),
    // 体可以省略，`with` 之前可以换行，键可以是字符串，分隔符同类型成员
    (
      "declare module '*.css' with { type: 'css' };",
      "(declare module '*.css' with { type: 'css' })",
    ),
    (
      "declare module '*.a'\nwith { 'x-y': 'z', if: \"w\"; b: 'c' }\nx",
      "(declare module '*.a' with { 'x-y': 'z', if: \"w\"; b: 'c' }) x",
    ),
    // 空列表
    (
      "declare module '*.a' with {} {}",
      "(declare module '*.a' with {} { })",
    ),
    // 含转义的名称按字符串值查找 `*`
    (
      r"declare module '\x2a.a' with {};",
      r"(declare module '\x2a.a' with {})",
    ),
  ] {
    assert_ts(source, expected);
    assert_js_rejects(source);
  }

  let source = "declare module '*.a' with { type: 'a' } {}";
  let arena = Bump::new();
  let ast = parse_with_options(source, &arena, options(Language::TypeScript)).unwrap();
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    unreachable!()
  };
  let declaration = ast.children(statements)[0];
  let NodeData::ModuleDeclaration {
    attributes: Some(attributes),
    ..
  } = ast.data(declaration)
  else {
    panic!("expected a module declaration with attributes")
  };
  assert_eq!(ast.source_text(ast.span(declaration)), source);
  assert_eq!(ast.source_text(ast.span(attributes)), "{ type: 'a' }");
  let NodeData::TypeLiteral { members } = ast.data(attributes) else {
    panic!("expected a type literal")
  };
  assert!(matches!(
    ast.data(ast.children(members)[0]),
    NodeData::PropertySignature { ty: Some(_), .. }
  ));
}

/// grammarchecks.go `checkGrammarImportAttributesType` 与成员自身的语法检查。
#[test]
fn module_attribute_errors() {
  use ParseErrorKind::*;
  for (attributes, needle, kind) in [
    // TS1552
    ("{ type(): 'a' }", "type", ModuleAttributesMember),
    ("{ get type(): 'a' }", "get", ModuleAttributesMember),
    ("{ (): 'a' }", "(", ModuleAttributesMember),
    ("{ new (): 'a' }", "new", ModuleAttributesMember),
    ("{ [k: string]: 'a' }", "[", ModuleAttributesMember),
    // TS1558，先于其余各条；compiler/importAttributeTypeReadonly.ts
    ("{ readonly type?: b }", "readonly", ReadonlyModuleAttribute),
    (
      "{ a: 'a', readonly type: 'b' }",
      "readonly",
      ReadonlyModuleAttribute,
    ),
    ("{ public type: 'b' }", "public", InvalidTypeMemberModifier),
    // TS1553 先于 TS1556
    ("{ type }", "type", MissingModuleAttributeType),
    ("{ type? }", "type", MissingModuleAttributeType),
    // TS1556
    ("{ type?: 'a' }", "type", OptionalModuleAttribute),
    // TS1554
    ("{ 1: 'a' }", "1", InvalidModuleAttributeName),
    ("{ ['type']: 'a' }", "['type']", InvalidModuleAttributeName),
    // TS1557；compiler/importAttributeTypeOnlyImports.ts
    (
      "{ type: 'a', 'resolution-mode': 'b' }",
      "'resolution-mode'",
      ResolutionModeModuleAttribute,
    ),
    (
      r"{ 'resolution\x2dmode': 'b' }",
      "'resolution",
      ResolutionModeModuleAttribute,
    ),
    // TS1555；compiler/importAttributeType1.ts、importAttributeTypeScope.ts
    ("{ type: number }", "number", ModuleAttributeTypeNotString),
    ("{ type: 1 }", "1", ModuleAttributeTypeNotString),
    ("{ type: 'a' | 'b' }", "'a'", ModuleAttributeTypeNotString),
    ("{ type: ('a') }", "('a')", ModuleAttributeTypeNotString),
    ("{ type: `a` }", "`a`", ModuleAttributeTypeNotString),
    ("{ type: { a: 'a' } }", "{ a:", ModuleAttributeTypeNotString),
    ("{ type: Value }", "Value", ModuleAttributeTypeNotString),
    // `parseTypeLiteral` 不解析映射类型；TS7061 的范围是整个首个成员，排在 TS1554 之后
    ("{ [K in T]: 'a' }", "[", InvalidModuleAttributeName),
    // `with` 之后必须是 `{`
    (
      "T",
      "T",
      UnexpectedToken {
        expected: TokenKind::LBrace,
        found: TokenKind::Ident,
      },
    ),
  ] {
    let prefix = "declare module '*' with ";
    let source = format!("{prefix}{attributes} {{}}");
    let arena = Bump::new();
    let error = parse_with_options(&source, &arena, options(Language::TypeScript)).unwrap_err();
    let offset = prefix.len() + attributes.find(needle).unwrap();
    assert_eq!(
      (error.offset as usize, error.kind),
      (offset, kind),
      "{source:?}"
    );
    assert!(error.kind.is_syntax_error(), "{source:?}");
  }
  // 标识符名称的模块不能带 attributes；`global` 之后是 `with` 时不开始声明（`scanStartOfDeclaration`）
  assert_ts_error(
    "declare module M with {} {}",
    "with",
    UnexpectedToken {
      expected: TokenKind::LBrace,
      found: TokenKind::With,
    },
  );
  let arena = Bump::new();
  parse_with_options(
    "declare global with {} {}",
    &arena,
    options(Language::TypeScript),
  )
  .unwrap_err();
  // 非 ambient 的先报 TS1035
  assert_ts_error("module '*' with {} {}", "'*'", QuotedModuleName);
}

/// 有多处错误时报 tsc 输出的第一个（ast/diagnostic.go `CompareDiagnostics`）：首个 attribute 错误与
/// 各成员的语法错误按位置、结尾、错误码排序，解析错误优先于两者（grammarchecks.go 的
/// `hasParseDiagnostics`）。
#[test]
fn module_attribute_error_order() {
  use ParseErrorKind::*;
  for (attributes, needle, kind) in [
    // 不同成员：先出现的在前
    (
      "{ readonly a: 'x'; public b: 'y' }",
      "readonly",
      ReadonlyModuleAttribute,
    ),
    (
      "{ public b: 'y'; readonly a: 'x' }",
      "public",
      InvalidTypeMemberModifier,
    ),
    ("{ a: b; c: 'd' = 1 }", "b", ModuleAttributeTypeNotString),
    (
      "{ a: b; m(c?: d = 1): e }",
      "b",
      ModuleAttributeTypeNotString,
    ),
    // 首个 attribute 错误之后的不再报告
    ("{ a: b; c?: 'd' }", "b", ModuleAttributeTypeNotString),
    // 同一成员的修饰符
    (
      "{ readonly public a: 'x' }",
      "readonly",
      ReadonlyModuleAttribute,
    ),
    (
      "{ readonly readonly a: 'x' }",
      "readonly",
      ReadonlyModuleAttribute,
    ),
    (
      "{ public readonly a: 'x' }",
      "public",
      InvalidTypeMemberModifier,
    ),
    ("{ public a?: b }", "public", InvalidTypeMemberModifier),
    (
      "{ public a: { public b: c } }",
      "public",
      InvalidTypeMemberModifier,
    ),
    // 方法签名上的 `readonly`（TS1024）范围比整个成员（TS1552）短
    (
      "{ readonly m(): { public a: b } }",
      "readonly",
      InvalidTypeMemberModifier,
    ),
    // 类型内部的错误在类型的起点之后
    (
      "{ a: { public b: c } }",
      "{ public",
      ModuleAttributeTypeNotString,
    ),
    ("{ a?: { public b: c } }", "a?", OptionalModuleAttribute),
    (
      "{ a: 'x' | { public b: c } }",
      "'x'",
      ModuleAttributeTypeNotString,
    ),
    (
      "{ 'resolution-mode': { public b: c } }",
      "'resolution-mode'",
      ResolutionModeModuleAttribute,
    ),
    // 初始值（TS1247）
    ("{ a: 'x' = 1 }", "1", PropertySignatureInitializer),
    ("{ a: b = 1 }", "b", ModuleAttributeTypeNotString),
    ("{ a = 1 }", "a", MissingModuleAttributeType),
    // 其他成员
    ("{ get a(b): 'x' }", "get", ModuleAttributesMember),
    ("{ (a?: b = 1): c }", "(", ModuleAttributesMember),
    ("{ new (a?: b = 1): c }", "new", ModuleAttributesMember),
    ("{ m(a?: b = 1): c }", "m", ModuleAttributesMember),
    ("{ [...a]: 'x' }", "[", ModuleAttributesMember),
    ("{ [a: T]: 'x' }", "[", ModuleAttributesMember),
    // 计算属性名：TS1170 与 TS1554 范围相同，错误码较小
    ("{ [a()]: 'x' }", "[", DynamicTypeMemberName),
    ("{ [a()]?: 'x' }", "[", DynamicTypeMemberName),
    (
      "{ readonly [a()]: 'x' }",
      "readonly",
      ReadonlyModuleAttribute,
    ),
    // TS7061 在首个成员处
    ("{ a: 'x'; [K in T]: 'y' }", "a", MappedTypeMember),
    ("{ a: b; [K in T]: 'y' }", "a", MappedTypeMember),
    ("{ a?: 'x'; [K in T]: 'y' }", "a", OptionalModuleAttribute),
    ("{ [K in T]?: 'y' }", "[", OptionalModuleAttribute),
    // 解析错误优先
    ("{ a: b c: 'd' }", "c", ExpectedMemberSeparator),
    ("{ readonly a: 'x'; b: }", "}", ExpectedType),
    // 成员的 `export` 修饰符由 checker 报告，attribute 错误优先
    ("{ a: b; export c: 'd' }", "b", ModuleAttributeTypeNotString),
  ] {
    let prefix = "declare module '*' with ";
    let source = format!("{prefix}{attributes} {{}}");
    let arena = Bump::new();
    let error = parse_with_options(&source, &arena, options(Language::TypeScript)).unwrap_err();
    let offset = prefix.len() + attributes.find(needle).unwrap();
    assert_eq!(
      (error.offset as usize, error.kind),
      (offset, kind),
      "{source:?}"
    );
  }
}

/// binder.go `bindModuleDeclaration` 的 TS1550：名称不含 `*` 时只有模块增强
/// （ast/utilities.go `IsModuleAugmentationExternal`）可以带 attributes。
#[test]
fn module_attributes_without_pattern() {
  let declaration_file = options(Language::TypeScriptDeclaration);
  let script = options(Language::TypeScript);
  let module = script.with_source_type(SourceType::Module);
  let error = Some(ParseErrorKind::ModuleAttributesWithoutPattern);
  for (source, options, expected) in [
    // compiler/importAttributePlainStringAmbientModule.ts
    ("declare module 'm' with {} {}", script, error),
    ("declare module 'm' with {} {}", declaration_file, error),
    ("declare module 'm' with {} {}", module, None),
    // 声明文件是否为模块只看语法，`SourceType` 不起作用
    (
      "declare module 'm' with {} {}",
      declaration_file.with_source_type(SourceType::Module),
      error,
    ),
    // compiler/importAttributeType1.ts 的 /augmentation.ts：TS1551 是普通诊断
    ("export {}; declare module 'm' with {} {}", script, None),
    // 之后才出现 import 或 export
    ("declare module 'm' with {}; export {};", script, None),
    (
      "declare module 'm' with {}; import 'a';",
      declaration_file,
      None,
    ),
    // 非模块文件中，顶层 ambient 模块的体里是模块增强
    ("declare module 'a' { module 'm' with {} {} }", script, None),
    ("declare global { module 'm' with {} {} }", script, None),
    (
      "declare module 'a' { module 'm' with {} {} }",
      module,
      error,
    ),
    // 命名空间中的与更深一层的都不是
    (
      "declare namespace N { module 'm' with {} {} }",
      script,
      error,
    ),
    (
      "export declare namespace A.B { module 'm' with {} {} }",
      script,
      error,
    ),
    (
      "declare module 'a' { module 'b' { module 'm' with {} {} } }",
      script,
      error,
    ),
  ] {
    let arena = Bump::new();
    let result = parse_with_options(source, &arena, options);
    match (result, expected) {
      (Ok(_), None) => {}
      (Err(error), Some(kind)) => assert_eq!(
        (error.offset as usize, error.kind),
        (source.find("'m'").unwrap(), kind),
        "{source:?}"
      ),
      (result, _) => panic!(
        "{source:?} ({options:?}): expected {expected:?}, got {:?}",
        result.map(|_| ())
      ),
    }
  }
  // 点分名称的层数不受嵌套上限约束，检查时不递归
  let source = format!(
    "declare module 'm' with {{}}; declare namespace A{} {{}}; export {{}};",
    ".B".repeat(50_000)
  );
  let arena = Bump::new();
  parse_with_options(&source, &arena, script).unwrap();
}

/// binder.go `bindModuleDeclaration` 的 TS5061：模块增强之外的名称最多有一个 `*`，与有没有 attributes
/// 无关；哪些声明是模块增强同上一个测试。
#[test]
fn module_names_with_multiple_wildcards() {
  let declaration_file = options(Language::TypeScriptDeclaration);
  let script = options(Language::TypeScript);
  let module = script.with_source_type(SourceType::Module);
  let error = Some(ParseErrorKind::MultipleModuleWildcards);
  for (source, options, expected) in [
    // conformance/ambient/ambientDeclarationsPatterns_tooManyAsterisks.ts
    ("declare module 'too*many*asterisks' { }", script, error),
    ("declare module '*.*' with {};", script, error),
    ("declare module '**';", declaration_file, error),
    (r"declare module '\x2a.*';", script, error),
    ("declare module 'a' { module '**' {} }", module, error),
    ("declare module '*';", script, None),
    ("declare module '**';", module, None),
    ("declare module '**' {} export {};", script, None),
    ("declare module 'a' { module '**' {} }", script, None),
  ] {
    let arena = Bump::new();
    let result = parse_with_options(source, &arena, options);
    let found = result
      .err()
      .map(|error| (error.offset as usize, error.kind));
    let expected = expected.map(|kind| (source.rfind(" '").unwrap() + 1, kind));
    assert_eq!(found, expected, "{source:?} ({options:?})");
  }
}

/// 模块增强的体中的 import 与 export 一律接受。checker.go `checkModuleAugmentationElement` 对它们报
/// TS2667、TS2666，这里有意不检查：`declare module "m"` 是否检查取决于 `m` 能否解析
/// （compiler/importDeclRefereingExternalModuleWithNoResolve.ts 只报 TS2664），`declare global`
/// （compiler/importAliasInModuleAugmentation.ts）与它一致，同 Yuku。
#[test]
fn module_augmentations_accept_imports_and_exports() {
  for element in [
    "import 'a';",
    "import { a } from 'a';",
    "import f = require('fs');",
    "import x = A.y;",
    "export {};",
    "export { a } from 'a';",
    "export * from 'a';",
    "export = a;",
    "export default a;",
    "export var a;",
  ] {
    for head in ["global", "module 'm'"] {
      let source = format!("export {{}}\ndeclare {head} {{ {element} }}");
      for language in [Language::TypeScript, Language::TypeScriptDeclaration] {
        let arena = Bump::new();
        if let Err(error) = parse_with_options(&source, &arena, options(language)) {
          panic!("{source:?} ({language:?}): {error}");
        }
      }
    }
  }
}

/// 语句开头的修饰符组合（parser.go `scanStartOfDeclaration`，grammarchecks.go `checkGrammarModifiers`）。
/// 用例出自 compiler/declareAbstractModifierOrder.ts、declareAlreadySeen.ts、declareModifierOnImport1.ts、
/// exportAssignmentWithDeclare*.ts、importDeclWithDeclareModifier*.ts 与
/// conformance/classes/classDeclarations/classAbstractKeyword/classAbstractWithInterface.ts。
#[test]
fn statement_modifier_combinations() {
  use ParseErrorKind::{
    AsyncInAmbientContext, DeclareInAmbientContext, ExportWithModifiers, InvalidModifier,
    ModifierNotAllowedHere,
  };
  for (source, needle, kind) in [
    // TS1029：`declare` 须在 `abstract` 之前，`export` 须在 `declare`、`abstract` 之前。
    ("abstract declare class B {}", "declare", InvalidModifier),
    (
      "export abstract declare class D {}",
      "declare",
      InvalidModifier,
    ),
    (
      "namespace x {} declare export import a = x.c;",
      "export import",
      InvalidModifier,
    ),
    ("declare export class C {}", "export", InvalidModifier),
    // TS1030：重复的修饰符。
    (
      "namespace M { declare declare var x; }",
      "declare var",
      InvalidModifier,
    ),
    (
      "namespace M { declare declare namespace N {} }",
      "declare namespace",
      InvalidModifier,
    ),
    (
      "declare abstract abstract class C {}",
      "abstract class",
      InvalidModifier,
    ),
    // TS1242：只有 class 可以是 abstract。
    ("abstract interface I {}", "abstract", InvalidModifier),
    ("declare abstract enum E {}", "abstract", InvalidModifier),
    ("abstract function f() {}", "abstract", InvalidModifier),
    // TS1079：import 声明不能带 `declare`。
    ("declare import a = b;", "declare", InvalidModifier),
    ("declare import x from 'm';", "declare", InvalidModifier),
    // TS1044、TS1024、TS1275：语句上的可访问性修饰符、`static`、`readonly` 与 `accessor`。
    ("declare public class C {}", "public", InvalidModifier),
    ("declare static class C {}", "static", InvalidModifier),
    ("declare readonly var x;", "readonly", InvalidModifier),
    ("declare accessor var x;", "accessor", InvalidModifier),
    // TS1040、TS1038。
    (
      "declare async function f();",
      "async",
      AsyncInAmbientContext,
    ),
    (
      "declare module 'm' { declare export import a = x.c; }",
      "declare export",
      DeclareInAmbientContext,
    ),
    // TS1120、TS1193：export 声明不能带修饰符。
    ("var x; declare export = x;", "declare", ExportWithModifiers),
    (
      "var x; export declare export = x;",
      "export declare",
      ExportWithModifiers,
    ),
    ("declare export default x;", "declare", ExportWithModifiers),
    ("declare export {};", "declare", ExportWithModifiers),
    ("declare export * from 'm';", "declare", ExportWithModifiers),
    // 模块与命名空间体之外，第一个修饰符不合法时报 TS1184（`findFirstIllegalModifier`）。
    (
      "function f() { declare declare var x; }",
      "declare",
      ModifierNotAllowedHere,
    ),
  ] {
    assert_ts_error(source, needle, kind);
  }
  // `export` 之后按表达式语句解析：`export` 不能开始表达式（TS1128）。
  assert_ts_error(
    "export abstract @dec class C {}",
    "abstract",
    ParseErrorKind::UnexpectedToken {
      expected: TokenKind::LBrace,
      found: TokenKind::Ident,
    },
  );
}

/// tsc 不按声明解析的 `module`、`namespace`、`type` 与 `declare`：表达式语句之后不能插入分号时，
/// parser.go `parseErrorForMissingSemicolonAfter` 报缺少名称，`declare` 例外，语句就此结束。用例出自
/// compiler/anonymousModules.ts、externModule.ts、innerModExport1.ts 与
/// conformance/types/typeAliases/reservedNamesInAliases.ts。
#[test]
fn words_that_do_not_start_declarations() {
  use ParseErrorKind::InvalidDeclarationName;
  for (source, needle) in [
    // TS1437
    ("module { export var foo = 1; }", "{"),
    ("namespace {}", "{"),
    ("namespace Outer { module { var a = 0; } }", "{ var"),
    ("declare module {\n  export class XDate {}\n}", "{"),
    // TS2819
    ("namespace if {}", "if"),
    // TS2457、TS1439
    ("interface I {} type void = I;", "void"),
    ("type {}", "{"),
  ] {
    assert_ts_error(source, needle, InvalidDeclarationName);
  }
  // `declare` 不开始声明时单独成为表达式语句。
  assert_ts("declare foo;", "declare foo;");
  assert_ts("declare declare foo;", "declare declare foo;");
  assert_ts("declare x = 1;", "declare x = 1;");
  // 每条语句都要判断是否开始声明，总耗时仍是线性的。
  let chain = "declare ".repeat(50_000);
  let source = format!("{chain}foo;");
  assert!(parse_with_options(&source, &Bump::new(), options(Language::TypeScript)).is_ok());
  // 之后的语句照常解析：`override x` 不能插入分号（tsc 的 TS1434）。
  assert_ts_error(
    "declare override x;",
    "x;",
    ParseErrorKind::UnexpectedToken {
      expected: TokenKind::Semi,
      found: TokenKind::Ident,
    },
  );
  // conformance/es6/templates/templateStringInModuleName.ts：`module` 之后的模板是带标签模板。
  assert_ts_error(
    "declare module `M1` {\n}",
    "{",
    ParseErrorKind::UnexpectedToken {
      expected: TokenKind::Semi,
      found: TokenKind::LBrace,
    },
  );
  // JavaScript 没有这一例外。
  assert_js_rejects("declare foo;");
}

/// 修饰符之后是 `using`、装饰器、`export type`、`defer`、`source` 或子句位置的声明。预期与 TypeScript
/// 7.1.2 的 `tsc` 输出逐条核对。
#[test]
fn unusual_statement_modifiers() {
  use ParseErrorKind::{
    DeclareInAmbientContext, ExportWithModifiers, InvalidModifier, ModifierNotAllowedHere,
    UsingInAmbientContext,
  };
  for (source, needle, kind) in [
    // TS1491、TS1495
    (
      "declare public using x = a;",
      "declare",
      UsingInAmbientContext,
    ),
    (
      "declare abstract await using x = a;",
      "declare",
      UsingInAmbientContext,
    ),
    ("export abstract using x = a;", "export", InvalidModifier),
    // TS1242
    ("abstract using x = a;", "abstract", InvalidModifier),
    // TS1184
    (
      "{ abstract using x = a; }",
      "abstract",
      ModifierNotAllowedHere,
    ),
    (
      "if (a) abstract using x = a;",
      "abstract",
      ModifierNotAllowedHere,
    ),
    // TS1029
    ("declare export @d class C {}", "export", InvalidModifier),
    ("abstract export @d class C {}", "export", InvalidModifier),
    // TS1193
    ("declare export type { a };", "declare", ExportWithModifiers),
    // TS1038
    (
      "declare namespace Q { declare export type { a }; }",
      "declare export",
      DeclareInAmbientContext,
    ),
    // TS1146
    ("declare defer x", "declare", InvalidModifier),
    ("if (a) declare source x", "declare", InvalidModifier),
  ] {
    assert_ts_error(source, needle, kind);
  }
  // `using`、`await` 之后没有绑定名时不开始声明，`declare` 单独成为表达式语句。
  assert_ts("declare using;", "declare using;");
  assert_ts("declare using\nx;", "declare using x;");
  let ts = ParseOptions::default().with_language(Language::TypeScript);
  let arena = Bump::new();
  assert!(parse_with_options("declare await x; export {};", &arena, ts).is_ok());
  // 其余情形在 tsc 中是 TS1128、TS1434 等缺少分号或声明的错误。
  for source in [
    "export type;",
    "export type\nT = 1",
    "abstract using",
    "abstract await x",
    "if (a) abstract global x",
    "while (a) abstract import 'a';",
    "l: declare export type { a };",
    "declare declare '\n",
  ] {
    let error = parse_with_options(source, &arena, ts).unwrap_err();
    assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
  }
}

/// parser.go `isStartOfStatement`：`readonly`、`accessor` 之后同一行是名称或关键字，又不开始声明时，
/// 不能开始语句列表中的语句，在该词处报 TS1128。后接二元运算符关键字的写法在 JavaScript 中合法。
#[test]
fn modifier_words_before_keyword_operators() {
  for word in ["readonly", "accessor"] {
    for rest in ["in class C {}", "instanceof x", "as any", "satisfies any"] {
      for (before, after) in [
        ("", ";"),
        ("a;\n", ""),
        ("{ ", " }"),
        ("function f() { ", " }"),
        ("namespace N { ", " }"),
        ("switch (a) { case 0: ", " }"),
      ] {
        let source = format!("{before}{word} {rest}{after}");
        assert_ts_error(&source, word, ParseErrorKind::InvalidModifier);
      }
    }
    // 换行之后，或者不在语句开头时是普通的标识符。子句与标签的体直接由 `parseStatement` 解析，
    // 不经过列表的检查。
    let arena = Bump::new();
    for source in [
      format!("{word}\nin x;"),
      format!("({word} in x);"),
      format!("a = {word} in x;"),
      format!("{word} + 1;"),
      format!("if (a) {word} in b;"),
      format!("l: {word} in b;"),
    ] {
      if let Err(error) = parse_with_options(&source, &arena, options(Language::TypeScript)) {
        panic!("{source:?}: {error}");
      }
    }
    let source = format!("{word} in x; {word} instanceof x;");
    assert!(parse_with_options(&source, &arena, options(Language::JavaScript)).is_ok());
  }
}

/// `word` 的两种转义写法：转义第 3 个字符，与用 `\u{…}` 转义首字符。
fn escaped_spellings(word: &str) -> [String; 2] {
  let code = |at: usize| u32::from(word.as_bytes()[at]);
  [
    format!("{}\\u{:04x}{}", &word[..2], code(2), &word[3..]),
    format!("\\u{{{:x}}}{}", code(0), &word[1..]),
  ]
}

fn assert_ts_accepts(source: &str) {
  let arena = Bump::new();
  if let Err(error) = parse_with_options(source, &arena, options(Language::TypeScript)) {
    panic!("{source:?}: {error}");
  }
}

/// scanner.go `GetIdentifierToken` 按解码后的拼写分类，语句开头转义的上下文关键字仍是关键字。
/// JavaScript 中它们只是标识符（ES2026 §12.7.2）。
#[test]
fn escaped_contextual_keywords_at_statement_start() {
  // parser.go `isStartOfStatement`：与未转义的写法一样报 TS1128，只限语句列表。
  for word in ["readonly", "accessor"] {
    for word in escaped_spellings(word) {
      for rest in ["in x", "instanceof x", "as any", "satisfies any"] {
        for (before, after) in [("", ";"), ("a;\n", ""), ("{ ", " }")] {
          let source = format!("{before}{word} {rest}{after}");
          assert_ts_error(&source, &word, ParseErrorKind::InvalidModifier);
        }
        assert_ts_accepts(&format!("if (a) {word} {rest};"));
        assert_ts_accepts(&format!("l: {word} {rest};"));
        assert_ts_accepts(&format!("({word} {rest});"));
      }
      assert_ts_accepts(&format!("{word}\nin x;"));
    }
  }
  // 开始声明的关键字由 parser.go `nextToken` 报 TS1260，基线 conformance/
  // scannerUnicodeEscapeInKeyword1、scannerUnicodeEscapeInKeyword2。
  for word in ["type", "namespace", "module", "using"] {
    for word in escaped_spellings(word) {
      for rest in ["as any", "satisfies any", "T = 1"] {
        for before in ["", "{ } ", "if (a) ", "l: "] {
          let source = format!("{before}{word} {rest};");
          assert_ts_error(&source, &word, ParseErrorKind::EscapedKeyword);
        }
      }
      for source in ["{}\nas", "{} in x", "{}.a as any", "({} as any)"] {
        assert_ts_accepts(&source.replacen("{}", &word, 1));
      }
      let arena = Bump::new();
      let source = format!("{word} in x; {word} instanceof x;");
      assert!(parse_with_options(&source, &arena, options(Language::JavaScript)).is_ok());
    }
  }
  for (source, needle) in [
    (r"ab\u0073tract class C {}", "ab"),
    (r"declare ab\u0073tract class C {}", "ab"),
    (r"declare ty\u0070e T = 1", "ty"),
    (r"de\u0063lare var x", "de"),
    (r"de\u0063lare global {}", "de"),
  ] {
    assert_ts_error(source, needle, ParseErrorKind::EscapedKeyword);
  }
  assert_ts_accepts(r"ab\u0073tract as any;");
  // `declare` 不开始声明时语句就此结束（parser.go `parseErrorForMissingSemicolonAfter`）。
  for word in escaped_spellings("declare") {
    for rest in ["{}", "foo", "1", "in x", "\nvar x"] {
      assert_ts_accepts(&format!("{word} {rest}"));
    }
  }
}

/// 源码中模块声明的个数。
#[track_caller]
fn module_declarations(source: &str) -> usize {
  let arena = Bump::new();
  let ast = parse_with_options(source, &arena, options(Language::TypeScript))
    .unwrap_or_else(|error| panic!("{source:?}: {error}"));
  let is_module = |node: &&NodeData| matches!(node, NodeData::ModuleDeclaration { .. });
  ast.node_data().iter().filter(is_module).count()
}

/// parser.go `scanStartOfDeclaration`：`global` 之后须是 `{`、`export` 或 `KindIdentifier` 才开始模块
/// 声明。scanner.go `textToKeyword` 中的上下文关键字不是 `KindIdentifier`，`global` 此时是标识符。
#[test]
fn global_before_contextual_keywords() {
  for word in ["global", r"gl\u006fbal"] {
    for rest in [
      " as any",
      " satisfies any",
      "\nas",
      "\ntype T = 1",
      "\nof",
      "\nundefined",
      "\n\\u0061s",
    ] {
      for (before, after) in [
        ("", ";"),
        ("{ ", " }"),
        ("function f() { ", " }"),
        ("if (a) ", ";"),
        ("l: ", ";"),
        ("declare ", ";"),
        ("{ declare ", " }"),
      ] {
        let source = format!("{before}{word}{rest}{after}");
        assert_eq!(module_declarations(&source), 0, "{source:?}");
      }
    }
    // 其他标识符仍开始声明，换行也是；`eval`、`arguments` 不是 tsc 的关键字。
    for rest in [" {}", "\n{}", "\nfoo", "\neval", "\narguments"] {
      for before in ["", "declare "] {
        let source = format!("{before}{word}{rest}");
        assert_eq!(module_declarations(&source), 1, "{source:?}");
      }
      let source = format!("{{ {word}{rest} }}");
      assert_ts_error(&source, word, ParseErrorKind::NamespaceNotAtTopLevel);
    }
  }
}

/// parser.go `parseAmbientExternalModuleDeclaration`：`global` 由 `parseIdentifier` 解析，可以含转义。
#[test]
fn escaped_global_declarations() {
  for word in escaped_spellings("global") {
    for rest in [" {}", "\n{}", " { var x: number }"] {
      for (before, after, declare) in [
        ("", "", false),
        ("declare ", "", true),
        ("namespace N { ", " }", false),
      ] {
        let arena = Bump::new();
        let source = format!("{before}{word}{rest}{after}");
        let ast = match parse_with_options(&source, &arena, options(Language::TypeScript)) {
          Ok(ast) => ast,
          Err(error) => panic!("{source:?}: {error}"),
        };
        let found = ast.node_data().iter().any(|node| {
          matches!(*node, NodeData::ModuleDeclaration {
            name, keyword: ModuleKeyword::Global, declare: d, ..
          } if d == declare && matches!(ast.data(name), NodeData::Identifier { text } if ast.text(text) == "global"))
        });
        assert!(found, "{source:?}");
      }
      // checker.go `checkModuleDeclaration`：TS1234。标签另由 TS1344 报告。
      for before in ["{ ", "if (a) "] {
        let source = format!(
          "{before}{word}{rest}{}",
          if before == "{ " { " }" } else { "" }
        );
        assert_ts_error(&source, &word, ParseErrorKind::NamespaceNotAtTopLevel);
      }
      let arena = Bump::new();
      let source = format!("l: {word}{rest}");
      assert!(parse_with_options(&source, &arena, options(Language::TypeScript)).is_err());
      let source = format!("export {word}{rest}");
      assert_ts_error(&source, "export", ParseErrorKind::ExportOnAmbientModule);
    }
    for rest in [" as any", " satisfies any", "\nas", " in x", ".a", ": ;"] {
      assert_ts_accepts(&format!("{word}{rest}"));
    }
    assert_ts_accepts(&format!("declare {word} as any"));
  }
}
