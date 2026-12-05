//! Module 的 import 声明：ES2026 §16.2.2 Imports 与 §16.2.2.1 早期错误，§16.2.1.1 中与之相关的
//! LexicallyDeclaredNames 规则。TypeScript main（核对时为 `7141cc0`）：parser.go 的
//! `parseImportDeclarationOrImportEqualsDeclaration`、`tryParseImportClause`、
//! `parseImportOrExportSpecifier`、`tryParseImportAttributes`，checker.go 的
//! `checkImportDeclaration`、`checkImportBinding`、`checkImportAttributes`，grammarchecks.go 的
//! `checkGrammarModuleElementContext`。import attributes 与字符串导入名在 tsc 中按 `module` 选项报
//! 语法类诊断，按 tsc 7 的默认选项接受（与 `import()` 的第二个实参相同）。

use super::expressions::shape;
use crate::ast::{Ast, NodeData, NodeId, NodeRange, Span};
use crate::semantic::{self, AnalyzeOptions, BindingResolution};
use crate::{
  ContextualKeyword, Language, ParseErrorKind, ParseOptions, SourceType, TokenKind,
  UnsupportedSyntax, parse_with_options, syntax,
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

/// 能写 import 声明的上下文：两种语言的 Module，以及 TypeScript 的 Script（tsc 的模块检测）。
fn module_contexts() -> [ParseOptions; 3] {
  [
    module(Language::JavaScript),
    module(Language::TypeScript),
    script(Language::TypeScript),
  ]
}

/// `source` 中第一次出现 `needle` 的字节偏移。
fn at(source: &str, needle: &str) -> usize {
  source
    .find(needle)
    .unwrap_or_else(|| panic!("{needle:?} not in {source:?}"))
}

fn list(ast: &Ast<'_, '_>, range: NodeRange) -> String {
  let items: Vec<String> = ast
    .children(range)
    .iter()
    .map(|&id| module_shape(ast, id))
    .collect();
  format!("[{}]", items.join(" "))
}

/// import 声明的紧凑形状。
///
/// `(import [说明符…] "source" {key: "value"…})`；说明符写作 `(default a)`、`(* ns)`、`(a)`
/// （省略 `as`，导入名与本地名是同一节点）或 `(a as b)`。
fn module_shape(ast: &Ast<'_, '_>, id: NodeId) -> String {
  match ast.data(id) {
    NodeData::ImportDeclaration {
      specifiers,
      source,
      attributes,
    } => {
      let attributes = attributes.map_or(String::new(), |clause| {
        format!(" {}", module_shape(ast, clause))
      });
      format!(
        "(import {} {}{attributes})",
        list(ast, specifiers),
        shape(ast, source)
      )
    }
    NodeData::ImportDefaultSpecifier { local } => format!("(default {})", shape(ast, local)),
    NodeData::ImportNamespaceSpecifier { local } => format!("(* {})", shape(ast, local)),
    NodeData::ImportSpecifier { imported, local } if imported == local => {
      format!("({})", shape(ast, local))
    }
    NodeData::ImportSpecifier { imported, local } => {
      format!("({} as {})", shape(ast, imported), shape(ast, local))
    }
    NodeData::WithClause { attributes } => {
      let items: Vec<String> = ast
        .children(attributes)
        .iter()
        .map(|&attribute| module_shape(ast, attribute))
        .collect();
      format!("{{{}}}", items.join(", "))
    }
    NodeData::ImportAttribute { key, value } => {
      format!("{}: {}", shape(ast, key), shape(ast, value))
    }
    _ => shape(ast, id),
  }
}

/// 解析 `source`，返回各条顶层语句的形状。
fn statement_shapes(source: &str, options: ParseOptions) -> Vec<String> {
  let arena = Bump::new();
  let ast = parse_with_options(source, &arena, options)
    .unwrap_or_else(|error| panic!("{source:?} ({options:?}): {error:?}"));
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    unreachable!()
  };
  ast
    .children(statements)
    .iter()
    .map(|&statement| module_shape(&ast, statement))
    .collect()
}

fn assert_shape(source: &str, expected: &str) {
  for options in module_contexts() {
    assert_eq!(statement_shapes(source, options), [expected], "{options:?}");
  }
}

fn assert_accepts(source: &str, options: ParseOptions) {
  let arena = Bump::new();
  if let Err(error) = parse_with_options(source, &arena, options) {
    panic!("{source:?} ({options:?}): {error:?}");
  }
}

fn assert_source_error(source: &str, options: ParseOptions, offset: usize, kind: ParseErrorKind) {
  let arena = Bump::new();
  let Err(error) = parse_with_options(source, &arena, options) else {
    panic!("accepted {source:?} ({options:?})");
  };
  assert_eq!(
    (error.offset, error.kind),
    (offset, kind),
    "{source:?} ({options:?})"
  );
}

fn assert_unsupported(source: &str, options: ParseOptions) {
  let arena = Bump::new();
  let error = parse_with_options(source, &arena, options).unwrap_err();
  assert_eq!(
    error.kind,
    ParseErrorKind::Unsupported(UnsupportedSyntax::TypeScriptModuleSyntax),
    "{source:?} ({options:?})"
  );
}

#[test]
fn import_clause_forms() {
  // ES2026 §16.2.2 ImportDeclaration 与 ImportClause 的全部产生式。
  assert_shape("import 'm';", "(import [] \"m\")");
  assert_shape("import {} from 'm';", "(import [] \"m\")");
  assert_shape("import a from 'm';", "(import [(default a)] \"m\")");
  assert_shape("import * as ns from 'm';", "(import [(* ns)] \"m\")");
  assert_shape(
    "import a, * as ns from 'm';",
    "(import [(default a) (* ns)] \"m\")",
  );
  assert_shape(
    "import a, { b } from 'm';",
    "(import [(default a) (b)] \"m\")",
  );
  assert_shape("import a, {} from 'm';", "(import [(default a)] \"m\")");
  // ImportsList 允许尾逗号；`as` 之前是 ModuleExportName：IdentifierName（可以是保留字）或
  // StringLiteral（ES2026 §16.2.3，ES2022 起）。
  assert_shape(
    "import { a, b as c, if as d, 'e f' as g, } from 'm';",
    "(import [(a) (b as c) (if as d) (\"e f\" as g)] \"m\")",
  );
}

#[test]
fn contextual_words_as_names() {
  // `from`、`as` 只是上下文关键字，可以作绑定名与导入名。
  assert_shape("import from from 'm';", "(import [(default from)] \"m\")");
  assert_shape("import { as } from 'm';", "(import [(as)] \"m\")");
  assert_shape(
    "import { as as as } from 'm';",
    "(import [(as as as)] \"m\")",
  );
  assert_shape("import * as as from 'm';", "(import [(* as)] \"m\")");
  assert_shape("import { from } from 'm';", "(import [(from)] \"m\")");
  // tsc 在 `type`、`defer`、`source` 之后做额外前瞻，这些写法仍是普通的默认导入或说明符。
  assert_shape("import type from 'm';", "(import [(default type)] \"m\")");
  assert_shape(
    "import type, { a } from 'm';",
    "(import [(default type) (a)] \"m\")",
  );
  assert_shape("import defer from 'm';", "(import [(default defer)] \"m\")");
  assert_shape(
    "import source from 'm';",
    "(import [(default source)] \"m\")",
  );
  assert_shape("import { type } from 'm';", "(import [(type)] \"m\")");
  assert_shape(
    "import { type as t } from 'm';",
    "(import [(type as t)] \"m\")",
  );
  assert_shape(
    "import { type as as } from 'm';",
    "(import [(type as as)] \"m\")",
  );
}

#[test]
fn import_attributes() {
  // ES2026 §16.2.2 WithClause：AttributeKey 是 IdentifierName 或 StringLiteral，值是 StringLiteral，
  // 允许尾逗号；`with {}` 也生成 WithClause。
  assert_shape(
    "import a from 'm' with { type: 'json' };",
    "(import [(default a)] \"m\" {type: \"json\"})",
  );
  assert_shape("import 'm' with {};", "(import [] \"m\" {})");
  assert_shape(
    "import 'm' with { 'x-y': 'z', if: 'w', };",
    "(import [] \"m\" {\"x-y\": \"z\", if: \"w\"})",
  );
  // import 声明的 `with` 之前可以换行（§16.2.2 没有 [no LineTerminator here]；tsc 的
  // `tryParseImportAttributes` 也不检查换行）。
  assert_shape(
    "import a from 'm'\nwith { type: 'json' }",
    "(import [(default a)] \"m\" {type: \"json\"})",
  );
}

#[test]
fn import_attribute_errors() {
  for options in module_contexts() {
    let source = "import a from 'm' with { type: json };";
    assert_source_error(
      source,
      options,
      at(source, "json"),
      ParseErrorKind::UnexpectedToken {
        expected: TokenKind::String,
        found: TokenKind::Ident,
      },
    );
    // `assert { … }` 不属于 ES2026；tsc 的 `tryParseImportAttributes` 报 TS2880。
    let source = "import a from 'm' assert { type: 'json' };";
    let arena = Bump::new();
    let error = parse_with_options(source, &arena, options).unwrap_err();
    assert!(error.kind.is_syntax_error(), "{error:?}");
    assert_eq!(error.offset, at(source, "assert"));
  }
  // ES2026 §16.2.2.1：WithClauseToAttributes 不能有相同的键，按 StringValue 比较。tsc 没有相应的
  // 语法诊断，TypeScript 接受。
  for source in [
    "import 'm' with { type: 'a', type: 'b' };",
    "import 'm' with { type: 'a', 'type': 'b' };",
    r"import 'm' with { type: 'a', 't\u0079pe': 'b' };",
  ] {
    // 后出现的键紧跟在 `, ` 之后。
    let second = source.rfind(", ").unwrap() + 2;
    assert_source_error(
      source,
      module(Language::JavaScript),
      second,
      ParseErrorKind::DuplicateImportAttribute {
        key: "type".to_owned(),
      },
    );
    assert_accepts(source, module(Language::TypeScript));
  }
  // 长名单走散列排序，报告源码中最早出现的重复。
  let keys: Vec<String> = (0..20).map(|i| format!("k{i}: 'v'")).collect();
  let source = format!(
    "import 'm' with {{ {}, k3: 'v', k1: 'v' }};",
    keys.join(", ")
  );
  assert_source_error(
    &source,
    module(Language::JavaScript),
    source.rfind("k3").unwrap(),
    ParseErrorKind::DuplicateImportAttribute {
      key: "k3".to_owned(),
    },
  );
}

#[test]
fn spans_and_asi() {
  let source = "import a, { b as c } from 'm' with { type: 'json' }\nimport 'n'";
  for options in module_contexts() {
    let arena = Bump::new();
    let ast = parse_with_options(source, &arena, options).unwrap();
    let NodeData::Program { statements } = ast.data(ast.root()) else {
      unreachable!()
    };
    let &[first, second] = ast.children(statements) else {
      panic!("expected two statements")
    };
    let first_end = at(source, "\n");
    assert_eq!(ast.span(first), Span::new(0, first_end));
    assert_eq!(ast.span(second), Span::new(first_end + 1, source.len()));
    let NodeData::ImportDeclaration {
      specifiers,
      attributes: Some(attributes),
      ..
    } = ast.data(first)
    else {
      panic!("expected attributes")
    };
    let spans: Vec<Span> = ast
      .children(specifiers)
      .iter()
      .map(|&id| ast.span(id))
      .collect();
    let named = at(source, "b as c");
    assert_eq!(
      spans,
      [Span::new(7, 8), Span::new(named, named + "b as c".len())]
    );
    let with = at(source, "with");
    assert_eq!(ast.span(attributes), Span::new(with, first_end));
  }
  // 同一行的下一条语句之前必须有分号。
  for options in module_contexts() {
    let source = "import a from 'm' a;";
    assert_source_error(
      source,
      options,
      at(source, " a;") + 1,
      ParseErrorKind::UnexpectedToken {
        expected: TokenKind::Semi,
        found: TokenKind::Ident,
      },
    );
  }
}

#[test]
fn import_clause_errors() {
  let expected_keyword = |keyword, found| ParseErrorKind::ExpectedKeyword { keyword, found };
  let unexpected = |expected, found| ParseErrorKind::UnexpectedToken { expected, found };
  for options in module_contexts() {
    let cases = [
      // ModuleSpecifier 只能是 StringLiteral。
      (
        "import a from m;",
        "m;",
        unexpected(TokenKind::String, TokenKind::Ident),
      ),
      (
        "import a 'm';",
        "'m'",
        expected_keyword(ContextualKeyword::From, TokenKind::String),
      ),
      (
        "import * from 'm';",
        "from",
        expected_keyword(ContextualKeyword::As, TokenKind::Ident),
      ),
      (
        "import a, b from 'm';",
        "b from",
        unexpected(TokenKind::LBrace, TokenKind::Ident),
      ),
      (
        "import { a b } from 'm';",
        "b }",
        unexpected(TokenKind::RBrace, TokenKind::Ident),
      ),
      // StringLiteral 导入名必须带 `as`。
      (
        "import { 'a' } from 'm';",
        "}",
        expected_keyword(ContextualKeyword::As, TokenKind::RBrace),
      ),
      // `from`、`as` 必须是未转义的拼写。
      (
        r"import a fr\u006fm 'm';",
        "fr",
        expected_keyword(ContextualKeyword::From, TokenKind::Ident),
      ),
      // 没有 ImportClause 时 `from` 是缺失的绑定名之后的词：`import from 'm'` 中 `from` 被当作
      // 默认导入，之后缺少 `from`。
      (
        "import from 'm';",
        "'m'",
        expected_keyword(ContextualKeyword::From, TokenKind::String),
      ),
    ];
    for (source, needle, kind) in cases {
      assert_source_error(source, options, at(source, needle), kind);
    }
    // ImportedBinding 是 `BindingIdentifier[~Yield, +Await]`（Module 总是严格）。TypeScript Script
    // 也在 await 上下文中解析（tsc 的 `reparseTopLevelAwait`）。
    for (source, name) in [
      ("import { if } from 'm';", "if"),
      ("import { a as if } from 'm';", "if"),
      ("import await from 'm';", "await"),
      ("import * as yield from 'm';", "yield"),
      ("import { let } from 'm';", "let"),
    ] {
      assert_source_error(
        source,
        options,
        source.rfind(name).unwrap(),
        ParseErrorKind::ReservedWordAsIdentifier {
          name: name.to_owned(),
        },
      );
    }
    for source in [
      "import eval from 'm';",
      "import { a as arguments } from 'm';",
    ] {
      let name = if source.contains("eval") {
        "eval"
      } else {
        "arguments"
      };
      assert_source_error(
        source,
        options,
        at(source, name),
        ParseErrorKind::RestrictedBindingIdentifier {
          name: name.to_owned(),
        },
      );
    }
  }
}

#[test]
fn import_bindings_are_lexical_declarations() {
  // ES2026 §16.2.1.1：导入的绑定属于 Module 的 LexicallyDeclaredNames，不能重复，也不能与 var 名
  // 相同；§16.2.2.1 另外要求一条声明的 BoundNames 不重复。tsc 由 binder 的 `declareSymbol` 报
  // TS2300 等，不是语法诊断，TypeScript 接受。
  for (source, name, needle) in [
    ("import a from 'm'; let a;", "a", "a;"),
    ("import a from 'm'; var a;", "a", "a;"),
    ("var a; import a from 'm';", "a", "a from"),
    ("import a from 'm'; function a() {}", "a", "a()"),
    ("import a from 'm'; class a {}", "a", "a {}"),
    ("import { a, a } from 'm';", "a", "a }"),
    ("import { a, b as a } from 'm';", "a", "a }"),
    ("import a, * as a from 'm';", "a", "a from"),
    ("import a from 'm'; import { a } from 'n';", "a", "a }"),
    ("import a from 'm'; { var a; }", "a", "a; }"),
  ] {
    let kind = ParseErrorKind::Redeclaration {
      name: name.to_owned(),
    };
    assert_source_error(
      source,
      module(Language::JavaScript),
      source.rfind(needle).unwrap(),
      kind,
    );
    assert_accepts(source, module(Language::TypeScript));
    // 分阶段检查与一遍检查报告同一个诊断。
    let arena = Bump::new();
    let tree = syntax::parse(source, &arena, module(Language::JavaScript)).unwrap();
    assert!(tree.scope_rules, "{source}");
    assert_eq!(
      semantic::check(&tree).err(),
      parse_with_options(source, &arena, module(Language::JavaScript)).err(),
      "{source}"
    );
  }
  // 块内的同名声明遮蔽导入的绑定。
  assert_accepts(
    "import a from 'm'; { let a; } function f(a) { var a; }",
    module(Language::JavaScript),
  );
}

#[test]
fn import_bindings_resolve_in_the_model() {
  let source = "import a, { b as c, 'd' as e } from 'm'; a; c; e; b;";
  for options in module_contexts() {
    let arena = Bump::new();
    let tree = syntax::parse(source, &arena, options).unwrap();
    let model = semantic::analyze(&tree, AnalyzeOptions { check: true }).unwrap();
    let ast = tree.ast();
    let declaration = |name: &str| {
      model
        .names()
        .iter()
        .find(|n| {
          ast.span(n.node).start as usize == at(source, name)
            && matches!(ast.data(n.node), NodeData::Identifier { .. })
        })
        .unwrap_or_else(|| panic!("no declaration {name:?}"))
        .node
    };
    let reference = |offset: usize| {
      model
        .names()
        .iter()
        .find(|n| ast.span(n.node).start as usize == offset)
        .unwrap()
        .resolution
    };
    let a = declaration("a,");
    let c = declaration("c,");
    let e = declaration("e }");
    assert_eq!(
      reference(source.rfind("a;").unwrap()),
      BindingResolution::Declaration(a)
    );
    assert_eq!(
      reference(source.rfind("c;").unwrap()),
      BindingResolution::Declaration(c)
    );
    assert_eq!(
      reference(source.rfind("e;").unwrap()),
      BindingResolution::Declaration(e)
    );
    // 导入名 `b` 不是绑定。
    assert_eq!(
      reference(source.rfind("b;").unwrap()),
      BindingResolution::Unresolved
    );
  }
}

#[test]
fn import_declarations_only_at_the_top_level_of_a_module() {
  // ES2026 §16.1：ScriptBody 是 StatementList，不含 ImportDeclaration。TypeScript 接受：tsc 的模块
  // 检测把含 import 声明的文件当作模块。
  for source in [
    "import a from 'm';",
    "import 'm';",
    "var x;\nimport { a } from 'm';",
  ] {
    assert_source_error(
      source,
      script(Language::JavaScript),
      at(source, "import"),
      ParseErrorKind::ModuleDeclarationOutsideModule,
    );
    assert_accepts(source, script(Language::TypeScript));
  }
  // ModuleItem 只在 ModuleItemList 中（ES2026 §16.2）；tsc grammarchecks.go
  // `checkGrammarModuleElementContext` 的 TS1232。
  for language in BOTH {
    for options in [script(language), module(language)] {
      for source in [
        "{ import a from 'm'; }",
        "function f() { import a from 'm'; }",
        "if (x) import a from 'm';",
        "while (x) import 'm';",
        "l: import a from 'm';",
        "switch (x) { case 1: import 'm'; }",
        "class C { static { import 'm'; } }",
        "var f = () => { import a from 'm'; };",
      ] {
        assert_source_error(
          source,
          options,
          at(source, "import"),
          ParseErrorKind::ModuleDeclarationNotAtTopLevel,
        );
      }
    }
  }
  // `import(…)`、`import.meta` 仍是表达式语句。
  for options in module_contexts() {
    assert_accepts(
      "{ import('m'); import.meta; } function f() { import('m'); }",
      options,
    );
  }
}

#[test]
fn typescript_only_import_forms_are_pending() {
  // TypeScript 专有的 import 形式（parser.go `parseImportDeclarationOrImportEqualsDeclaration`、
  // `parseImportOrExportSpecifier`）尚未支持；JavaScript 中都是语法错误。
  for source in [
    "import type T from 'm';",
    "import type { T } from 'm';",
    "import type * as ns from 'm';",
    "import type from from 'm';",
    "import { type T } from 'm';",
    "import { type 'a' as T } from 'm';",
    "import { a, type as } from 'm';",
    "import { type as as T } from 'm';",
    "import x = require('m');",
    "import type x = require('m');",
    "import defer * as ns from 'm';",
    "import source s from 'm';",
  ] {
    for options in [module(Language::TypeScript), script(Language::TypeScript)] {
      assert_unsupported(source, options);
    }
    let arena = Bump::new();
    let error = parse_with_options(source, &arena, module(Language::JavaScript)).unwrap_err();
    assert!(error.kind.is_syntax_error(), "{source:?}: {error:?}");
  }
}
