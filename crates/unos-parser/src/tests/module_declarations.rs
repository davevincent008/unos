//! Module 的 import 与 export 声明：ES2026 §16.2.2 Imports、§16.2.3 Exports 及其早期错误，
//! §16.2.1.1 的 LexicallyDeclaredNames、ExportedNames 与 ExportedBindings 规则。TypeScript main
//! （核对时为 `7141cc0`）：parser.go 的 `parseImportDeclarationOrImportEqualsDeclaration`、
//! `tryParseImportClause`、`parseImportOrExportSpecifier`、`tryParseImportAttributes`、
//! `parseExportDeclaration`、`parseExportAssignment` 与 `parseDeclarationWorker`，checker.go 的
//! `checkImportDeclaration`、`checkImportBinding`、`checkImportAttributes`、`checkExportSpecifier`
//! 与 `checkModuleExportName`，grammarchecks.go 的 `checkGrammarModuleElementContext`。TS 专有的模块语法
//! （`import type`、内联 `type`、`import x = …`、`export type`、`export =`、`export as namespace`）
//! 按 `main` `fa381208` 核对：parser.go 的 `parseImportEqualsDeclaration`、`parseModuleReference`、
//! `parseNamespaceExportDeclaration`，grammarchecks.go 的 `checkGrammarImportClause`、
//! `checkGrammarTypeOnlyNamedImportsOrExports`，checker.go 的 `checkImportEqualsDeclaration`，binder.go 的
//! `bindNamespaceExportDeclaration`。
//! import attributes 与字符串导入名在 tsc 中按 `module` 选项报语法类诊断，按 tsc 7 的默认选项接受
//! （与 `import()` 的第二个实参相同）。

use super::expressions::shape;
use super::{Binding, binding};
use crate::ast::{Ast, ImportPhase, NodeData, NodeId, NodeRange, Span};
use crate::semantic::{self, AnalyzeOptions};
use crate::{
  ContextualKeyword, Language, ParseErrorKind, ParseOptions, SourceType, TokenKind,
  parse_with_options, syntax,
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
/// `(import [说明符…] "source" {key: "value"…})`，phase import 在 `import` 后写出阶段；说明符写作 `(default a)`、`(* ns)`、`(a)`
/// （省略 `as`，导入名与本地名是同一节点）或 `(a as b)`。
fn module_shape(ast: &Ast<'_, '_>, id: NodeId) -> String {
  match ast.data(id) {
    NodeData::ImportDeclaration {
      phase,
      specifiers,
      source,
      attributes,
    } => {
      let phase = match phase {
        ImportPhase::Evaluation => String::new(),
        phase => format!("{} ", phase.symbol()),
      };
      let attributes = attributes.map_or(String::new(), |clause| {
        format!(" {}", module_shape(ast, clause))
      });
      format!(
        "(import {phase}{} {}{attributes})",
        list(ast, specifiers),
        shape(ast, source)
      )
    }
    NodeData::ImportDefaultSpecifier { local } => format!("(default {})", shape(ast, local)),
    NodeData::ImportNamespaceSpecifier { local } => format!("(* {})", shape(ast, local)),
    NodeData::ImportSpecifier {
      imported,
      local,
      type_only,
    } => specifier_shape(ast, imported, local, type_only),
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
    NodeData::ExportNamedDeclaration {
      declaration: Some(declaration),
      ..
    } => format!("(export {})", module_shape(ast, declaration)),
    NodeData::ExportNamedDeclaration {
      specifiers,
      source,
      attributes,
      type_only,
      ..
    } => {
      let from = source.map_or(String::new(), |source| format!(" {}", shape(ast, source)));
      let attributes = attributes.map_or(String::new(), |clause| {
        format!(" {}", module_shape(ast, clause))
      });
      let type_only = if type_only { "type " } else { "" };
      format!(
        "(export {type_only}{}{from}{attributes})",
        list(ast, specifiers)
      )
    }
    NodeData::ExportSpecifier {
      local,
      exported,
      type_only,
    } => specifier_shape(ast, local, exported, type_only),
    NodeData::ExportAllDeclaration {
      exported,
      source,
      attributes,
      type_only,
    } => {
      let exported = exported.map_or(String::new(), |name| format!(" as {}", shape(ast, name)));
      let attributes = attributes.map_or(String::new(), |clause| {
        format!(" {}", module_shape(ast, clause))
      });
      let type_only = if type_only { "type " } else { "" };
      format!(
        "(export {type_only}*{exported} {}{attributes})",
        shape(ast, source)
      )
    }
    NodeData::ImportEqualsDeclaration {
      name,
      reference,
      type_only,
    } => {
      let type_only = if type_only { "type " } else { "" };
      format!(
        "(import {type_only}{} = {})",
        shape(ast, name),
        module_shape(ast, reference)
      )
    }
    NodeData::ExternalModuleReference { source } => format!("(require {})", shape(ast, source)),
    NodeData::QualifiedName { left, right } => {
      format!("{}.{}", module_shape(ast, left), shape(ast, right))
    }
    NodeData::ExportAssignment { expression } => format!("(export = {})", shape(ast, expression)),
    NodeData::ExportDefaultDeclaration { declaration } => {
      format!("(export default {})", module_shape(ast, declaration))
    }
    // 声明只写出种类与名称。
    NodeData::VariableDeclaration {
      kind,
      declarations,
      declare,
    } => {
      let bindings: Vec<String> = ast
        .children(declarations)
        .iter()
        .map(|&declarator| {
          let NodeData::VariableDeclarator { binding, .. } = ast.data(declarator) else {
            unreachable!()
          };
          shape(ast, binding)
        })
        .collect();
      let declare = if declare { "declare " } else { "" };
      format!("({declare}{} {})", kind.symbol(), bindings.join(" "))
    }
    NodeData::FunctionDeclaration { name, flags, .. } => {
      let keyword = match (flags.is_async(), flags.is_generator()) {
        (false, false) => "function",
        (false, true) => "function*",
        (true, false) => "async function",
        (true, true) => "async function*",
      };
      let name = name.map_or(String::new(), |name| format!(" {}", shape(ast, name)));
      format!("({keyword}{name})")
    }
    NodeData::ClassDeclaration { name, .. } => {
      let name = name.map_or(String::new(), |name| format!(" {}", shape(ast, name)));
      format!("(class{name})")
    }
    NodeData::InterfaceDeclaration { name, .. } => format!("(interface {})", shape(ast, name)),
    NodeData::TypeAliasDeclaration { name, .. } => format!("(type {})", shape(ast, name)),
    NodeData::EnumDeclaration { name, .. } => format!("(enum {})", shape(ast, name)),
    NodeData::ModuleDeclaration { name, keyword, .. } => {
      format!("({} {})", keyword.symbol(), shape(ast, name))
    }
    NodeData::ExpressionStatement { expression } => shape(ast, expression),
    _ => shape(ast, id),
  }
}

/// import 或 export 说明符：`(a)`（两个名称是同一节点）或 `(a as b)`，内联 `type` 修饰符写作
/// `(type a)`。
fn specifier_shape(ast: &Ast<'_, '_>, first: NodeId, second: NodeId, type_only: bool) -> String {
  let type_only = if type_only { "type " } else { "" };
  if first == second {
    format!("({type_only}{})", shape(ast, first))
  } else {
    format!(
      "({type_only}{} as {})",
      shape(ast, first),
      shape(ast, second)
    )
  }
}

/// 解析 `source`，返回各条顶层语句的形状。
pub(super) fn statement_shapes(source: &str, options: ParseOptions) -> Vec<String> {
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
    (error.offset as usize, error.kind),
    (offset, kind),
    "{source:?} ({options:?})"
  );
}

#[test]
fn import_clause_forms() {
  // ES2026 §16.2.2 ImportDeclaration 与 ImportClause 的全部产生式：§16.2.2 ImportClause 由
  // §16.2.2 ImportedDefaultBinding、§16.2.2 NameSpaceImport 与 §16.2.2 NamedImports 组合而成；
  // §16.2.2 NamedImports 的 §16.2.2 ImportsList 由 §16.2.2 ImportSpecifier 组成，本地名是
  // §16.2.2 ImportedBinding；§16.2.2 FromClause 之后是 §16.2.2 ModuleSpecifier。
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
  // ImportsList 允许尾逗号；`as` 之前是 §16.2 ModuleExportName：IdentifierName（可以是保留字）
  // 或 StringLiteral（ES2026 §16.2.3，ES2022 起）。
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

/// `resolution-mode` 属性（tsc main `89f33179`：checker.go `checkImportAttributes`、ast.go
/// `GetResolutionModeOverride`）。JavaScript 中它是普通的键。
#[test]
fn resolution_mode_attribute() {
  let typescript = module(Language::TypeScript);
  let error = |source: &str| {
    let arena = Bump::new();
    let error = parse_with_options(source, &arena, typescript)
      .err()
      .unwrap_or_else(|| panic!("expected an error for {source:?}"));
    (error.offset as usize, error.kind)
  };
  // 不是 type-only 的声明：`module` 选项只决定错误码是 TS1454、TS2823 还是 TS2856。说明符自己的 `type`
  // 不算，见 conformance/node/nodeModulesImportAttributesModeDeclarationEmit2.ts。
  for source in [
    "import 'm' with { 'resolution-mode': 'import' };",
    "import { a } from 'm' with { 'resolution-mode': 'require' };",
    "import { type a } from 'm' with { 'resolution-mode': 'require' };",
    "import defer * as a from 'm' with { type: 'b', \"resolution-mode\": 'import' };",
    "export { type a } from 'm' with { 'resolution-mode': 'import' };",
    "export * from 'm' with { 'resolution-mode': 'import' };",
    // 键与值之间没有空白的最短写法，以及含转义的键。
    "import 'm' with {'resolution-mode':'import'};",
    r"import 'm' with { 'resolution\x2dmode': 'import' };",
  ] {
    assert_eq!(
      error(source),
      (
        source.find("with").unwrap(),
        ParseErrorKind::ResolutionModeOnValueImport
      ),
      "{source:?}"
    );
    let arena = Bump::new();
    let options = module(Language::JavaScript);
    if !source.contains("type a") && !source.contains("defer") {
      parse_with_options(source, &arena, options).unwrap_or_else(|e| panic!("{source:?}: {e}"));
    }
  }
  // type-only 声明的值只能是 `"import"` 或 `"require"`（TS1453）。
  for source in [
    "import type { a } from 'm' with { 'resolution-mode': 'x' };",
    "export type { a } from 'm' with { 'resolution-mode': 'x' };",
    "export type * from 'm' with { 'resolution-mode': 'x' };",
  ] {
    assert_eq!(
      error(source),
      (
        source.find("'x'").unwrap(),
        ParseErrorKind::InvalidResolutionMode
      ),
      "{source:?}"
    );
  }
  // compiler/importAttributeTypeOnlyImports.ts；无效的值不影响其他声明，只看首个同名的键。
  for source in [
    "import type { a } from 'm' with { type: 'css', 'resolution-mode': 'require' };",
    "export type { a } from 'm' with { 'resolution-mode': 'import' };",
    "import { a } from 'm' with { 'resolution-mode': 'x' };",
    "import { a } from 'm' with { 'resolution-mode': 'x', 'resolution-mode': 'import' };",
    "import { a } from 'm' with { resolution: 'import' };",
  ] {
    let arena = Bump::new();
    parse_with_options(source, &arena, typescript).unwrap_or_else(|e| panic!("{source:?}: {e}"));
  }
}

#[test]
fn import_attributes() {
  // ES2026 §16.2.2 WithClause：§16.2.2 WithEntries 中的 §16.2.2 AttributeKey 是 IdentifierName 或
  // StringLiteral，值是 StringLiteral，允许尾逗号；`with {}` 也生成 WithClause。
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
    assert_eq!(error.offset as usize, at(source, "assert"));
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
      ParseErrorKind::DuplicateImportAttribute,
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
    ParseErrorKind::DuplicateImportAttribute,
  );
}

#[test]
fn ill_formed_string_module_export_names() {
  // ES2026 §16.2.1.1：ModuleExportName 是 StringLiteral 时，IsStringWellFormedUnicode(SV) 为假是
  // 语法错误，位置是该字符串。tsc 没有相应的诊断（checker.go `checkModuleExportName`），TypeScript
  // 接受。Test262：
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/module-code/early-export-ill-formed-string.js
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/module-code/export-expname-import-unpaired-surrogate.js
  for (source, name) in [
    (r"import { '\uD800' as a } from 'm';", r"'\uD800'"),
    (r"var a; export { a as '\uDC00' };", r"'\uDC00'"),
    (r"export { '\uD83D' } from 'm';", r"'\uD83D'"),
    (r"export { a as '\uD83D' } from 'm';", r"'\uD83D'"),
    (r"export { Moon as '\uD83C', } from 'm';", r"'\uD83C'"),
    (r"export * as 'a\uDE00\uD83D' from 'm';", r"'a\uDE00"),
  ] {
    assert_source_error(
      source,
      module(Language::JavaScript),
      at(source, name),
      ParseErrorKind::IllFormedModuleExportName,
    );
    assert_accepts(source, module(Language::TypeScript));
    assert_accepts(source, script(Language::TypeScript));
  }
  // 能配对的代理项（含被续行隔开的一对）是良构的；孤立代理项在其余字符串中合法。
  for source in [
    r"import { '😀' as a } from 'm';",
    r"export { a as '\uD83D\u{DE00}' } from 'm';",
    "export { a as '\\uD83D\\\n\\uDE00' } from 'm';",
    r"import a from '\uD800';",
    r"import 'm' with { type: '\uD800' };",
  ] {
    for options in module_contexts() {
      assert_accepts(source, options);
    }
  }
}

#[test]
fn import_attribute_keys_with_lone_surrogates() {
  // AttributeKey 没有良构要求；查重按 StringValue（码元序列）比较（ES2026 §16.2.2.1）。
  for options in module_contexts() {
    assert_accepts(
      r"import 'm' with { '\uD800': 'v', '\uDC00': 'w' };",
      options,
    );
  }
  let source = r"import 'm' with { '\uD800': 'v', 'a': 'w', '\u{D800}': 'x' };";
  assert_source_error(
    source,
    module(Language::JavaScript),
    at(source, r"'\u{D800}'"),
    ParseErrorKind::DuplicateImportAttribute,
  );
  assert_accepts(source, module(Language::TypeScript));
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
        ParseErrorKind::ReservedWordAsIdentifier,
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
        ParseErrorKind::RestrictedBindingIdentifier,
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
    let kind = ParseErrorKind::Redeclaration;
    assert_source_error(
      source,
      module(Language::JavaScript),
      source.rfind(needle).unwrap(),
      kind,
    );
    super::assert_error_name(source, module(Language::JavaScript), name);
    assert_accepts(source, module(Language::TypeScript));
    // 分阶段检查与一遍检查报告同一个诊断。
    let arena = Bump::new();
    let tree = syntax::parse(source, &arena, module(Language::JavaScript)).unwrap();
    assert!(tree.facts.scope_rules, "{source}");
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
      let mut names = model.names().iter();
      let name = names.find(|n| ast.span(n.node).start as usize == offset);
      binding(&model, name.unwrap())
    };
    let a = declaration("a,");
    let c = declaration("c,");
    let e = declaration("e }");
    assert_eq!(
      reference(source.rfind("a;").unwrap()),
      Binding::Declaration(a)
    );
    assert_eq!(
      reference(source.rfind("c;").unwrap()),
      Binding::Declaration(c)
    );
    assert_eq!(
      reference(source.rfind("e;").unwrap()),
      Binding::Declaration(e)
    );
    // 导入名 `b` 不是绑定。
    assert_eq!(reference(source.rfind("b;").unwrap()), Binding::Unresolved);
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

/// TypeScript 的两种上下文：Module 与 Script（tsc 按内容检测模块）。
fn ts_contexts() -> [ParseOptions; 2] {
  [module(Language::TypeScript), script(Language::TypeScript)]
}

fn assert_ts_shapes(source: &str, expected: &[&str]) {
  for options in ts_contexts() {
    assert_eq!(statement_shapes(source, options), expected, "{options:?}");
  }
}

/// TypeScript 中报 `kind`，位置是 `source` 中第一次出现的 `needle`；JavaScript Module 中也是语法错误。
fn assert_ts_error(source: &str, needle: &str, kind: ParseErrorKind) {
  for options in ts_contexts() {
    assert_source_error(source, options, at(source, needle), kind);
  }
  assert_js_syntax_error(source);
}

fn assert_js_syntax_error(source: &str) {
  let arena = Bump::new();
  let error = parse_with_options(source, &arena, module(Language::JavaScript)).unwrap_err();
  assert!(error.kind.is_syntax_error(), "{source:?}: {error:?}");
}

#[test]
fn typescript_type_only_imports() {
  // parser.go `parseImportDeclarationOrImportEqualsDeclaration`：`import` 之后的 `type` 在其后是
  // `{`、`*` 或名称时是修饰符，tsc 把它记作 ImportClause 的 phaseModifier，这里是 ImportPhase::Type。
  // `type` 之后是 `from` 时，只有再后一个 token 是 `from` 或 `=` 才是修饰符。JavaScript 中都是语法错误
  // （tsc 的 `getAdditionalJSSyntacticDiagnostics` 报 TS8006）。用例取自
  // conformance/externalModules/typeOnly/importClause_default.ts、importClause_namedImports.ts、
  // importClause_namespaceImport.ts 与 importDefaultNamedType.ts。
  for (source, expected) in [
    (
      "import type T from 'm';",
      "(import type [(default T)] \"m\")",
    ),
    ("import type { T } from 'm';", "(import type [(T)] \"m\")"),
    (
      "import type { T as U, 'a b' as V, } from 'm';",
      "(import type [(T as U) (\"a b\" as V)] \"m\")",
    ),
    ("import type {} from 'm';", "(import type [] \"m\")"),
    (
      "import type * as ns from 'm';",
      "(import type [(* ns)] \"m\")",
    ),
    (
      "import type from from 'm';",
      "(import type [(default from)] \"m\")",
    ),
    (
      "import type { T } from 'm' with { type: 'json' };",
      "(import type [(T)] \"m\" {type: \"json\"})",
    ),
  ] {
    assert_ts_shapes(source, &[expected]);
    assert_js_syntax_error(source);
  }
  // `type` 是默认导入名。JavaScript 中同样如此。
  for (source, expected) in [
    ("import type from 'm';", "(import [(default type)] \"m\")"),
    (
      "import type, { a } from 'm';",
      "(import [(default type) (a)] \"m\")",
    ),
    (
      "import type, * as ns from 'm';",
      "(import [(default type) (* ns)] \"m\")",
    ),
  ] {
    assert_shape(source, expected);
  }
}

/// `type` 可以含转义：parser.go 的 `parseImportDeclarationOrImportEqualsDeclaration` 与
/// `parseImportOrExportSpecifier` 先把它读作标识符，再比较解码后的 `Text()`。结论与 TypeScript 7.1.2
/// 的输出核对过。JavaScript 中它只是名称。
#[test]
fn typescript_escaped_type_modifiers() {
  for (source, expected) in [
    (
      r"import typ\u0065 T from 'm';",
      "(import type [(default T)] \"m\")",
    ),
    (
      r"import typ\u0065 { T } from 'm';",
      "(import type [(T)] \"m\")",
    ),
    (
      r"import typ\u0065 * as ns from 'm';",
      "(import type [(* ns)] \"m\")",
    ),
    (
      r"import typ\u0065 from from 'm';",
      "(import type [(default from)] \"m\")",
    ),
    (
      r"import typ\u0065 x = require('m');",
      "(import type x = (require \"m\"))",
    ),
    (
      r"import { \u0074ype T } from 'm';",
      "(import [(type T)] \"m\")",
    ),
    (
      r"import { typ\u{65} as as x } from 'm';",
      "(import [(type as as x)] \"m\")",
    ),
    (r"export { typ\u0065 T };", "(export [(type T)])"),
    (
      r"export { typ\u0065 T as U } from 'm';",
      "(export [(type T as U)] \"m\")",
    ),
  ] {
    assert_ts_shapes(source, &[expected]);
    assert_js_syntax_error(source);
  }
  // 之后不能接修饰的名称时仍是名称，两种语言相同。
  for (source, expected) in [
    (
      r"import typ\u0065 from 'm';",
      "(import [(default type)] \"m\")",
    ),
    (
      r"import typ\u0065, { a } from 'm';",
      "(import [(default type) (a)] \"m\")",
    ),
    (
      r"import { typ\u0065 as x } from 'm';",
      "(import [(type as x)] \"m\")",
    ),
  ] {
    assert_shape(source, expected);
  }
  // 与未转义时受同样的限制（TS1363、TS2206）；解码后不是 `type` 的不是修饰符。
  assert_ts_error(
    r"import typ\u0065 T, { a } from 'm';",
    "typ",
    ParseErrorKind::TypeOnlyImportWithDefaultAndNamed,
  );
  assert_ts_error(
    r"import type { typ\u0065 T } from 'm';",
    r"typ\u",
    ParseErrorKind::TypeModifierInTypeOnlyList,
  );
  let found = TokenKind::Ident;
  let expected = TokenKind::RBrace;
  assert_ts_error(
    r"import { typ\u0066 T } from 'm';",
    "T }",
    ParseErrorKind::UnexpectedToken { expected, found },
  );
  // `export type` 用 `parseOptional` 消费关键字，不能含转义（TS1260）。
  for source in [
    r"export typ\u0065 { T };",
    r"export typ\u0065 { T } from 'm';",
    r"export typ\u0065 * from 'm';",
  ] {
    for options in ts_contexts() {
      let arena = Bump::new();
      let error = parse_with_options(source, &arena, options).unwrap_err();
      assert!(error.kind.is_syntax_error(), "{source:?}: {error:?}");
    }
    assert_js_syntax_error(source);
  }
}

#[test]
fn typescript_type_only_import_errors() {
  use ParseErrorKind::{TypeModifierInTypeOnlyList, TypeOnlyImportWithDefaultAndNamed};
  // grammarchecks.go `checkGrammarImportClause`：type-only 导入不能同时有默认导入与具名绑定（TS1363，
  // 位置是 ImportClause 的开头 `type`，conformance/externalModules/typeOnly/grammarErrors.ts）；
  // `checkGrammarTypeOnlyNamedImportsOrExports`：其中的具名导入不能再带 `type`（TS2206，位置是该
  // 说明符的 `type`，importSpecifiers1.ts 的 /g.ts）。
  assert_ts_error(
    "import type A, { B, C } from './a';",
    "type",
    TypeOnlyImportWithDefaultAndNamed,
  );
  assert_ts_error(
    "import type A, * as ns from './a';",
    "type",
    TypeOnlyImportWithDefaultAndNamed,
  );
  assert_ts_error(
    "import type { a, type something } from 'm';",
    "type something",
    TypeModifierInTypeOnlyList,
  );
  // TS1363 先于 TS2206 检查。
  assert_ts_error(
    "import type A, { type B } from 'm';",
    "type",
    TypeOnlyImportWithDefaultAndNamed,
  );
  // 语法错误。
  for (source, needle) in [
    ("import type;", ";"),
    ("import type 'm';", "'m'"),
    ("import type T, from 'm';", "T"),
    ("import type { T } 'm';", "'m'"),
  ] {
    for options in ts_contexts() {
      let arena = Bump::new();
      let error = parse_with_options(source, &arena, options).unwrap_err();
      assert!(error.kind.is_syntax_error(), "{source:?}: {error:?}");
      if needle != "T" {
        assert_eq!(error.offset as usize, at(source, needle), "{source:?}");
      }
    }
  }
}

#[test]
fn typescript_inline_type_specifiers() {
  // parser.go `parseImportOrExportSpecifier` 对以 `type` 开头的说明符的前瞻，用例取自
  // conformance/externalModules/typeOnly/importSpecifiers1.ts 与 exportSpecifiers.ts：
  //
  // - `{ type }`、`{ type as x }`、`{ type as as }`：名为 `type`（或以 `type` 为导入名）的普通说明符；
  // - `{ type x }`、`{ type as }`、`{ type as as x }`、`{ type type as as }`：type-only 说明符。
  for (source, expected) in [
    ("import { type } from 'm';", "(import [(type)] \"m\")"),
    (
      "import { type as x } from 'm';",
      "(import [(type as x)] \"m\")",
    ),
    (
      "import { type as as } from 'm';",
      "(import [(type as as)] \"m\")",
    ),
    (
      "import { type as type } from 'm';",
      "(import [(type as type)] \"m\")",
    ),
  ] {
    assert_shape(source, expected);
  }
  for (source, expected) in [
    ("import { type T } from 'm';", "(import [(type T)] \"m\")"),
    ("import { type as } from 'm';", "(import [(type as)] \"m\")"),
    (
      "import { type as as as } from 'm';",
      "(import [(type as as as)] \"m\")",
    ),
    (
      "import { type type as as } from 'm';",
      "(import [(type type as as)] \"m\")",
    ),
    (
      "import { type 'a' as T, b } from 'm';",
      "(import [(type \"a\" as T) (b)] \"m\")",
    ),
    (
      "import a, { type T as U } from 'm';",
      "(import [(default a) (type T as U)] \"m\")",
    ),
    ("export { type T };", "(export [(type T)])"),
    (
      "export { type T as U } from 'm';",
      "(export [(type T as U)] \"m\")",
    ),
    ("export { type as };", "(export [(type as)])"),
    (
      "export { type 'a' } from 'm';",
      "(export [(type \"a\")] \"m\")",
    ),
    (
      "export { type type as foo };",
      "(export [(type type as foo)])",
    ),
  ] {
    assert_ts_shapes(source, &[expected]);
    assert_js_syntax_error(source);
  }
  // 说明符的 Span 从 `type` 开始。
  let source = "import { a, type T as U } from 'm';";
  for options in ts_contexts() {
    let arena = Bump::new();
    let ast = parse_with_options(source, &arena, options).unwrap();
    let NodeData::Program { statements } = ast.data(ast.root()) else {
      unreachable!()
    };
    let NodeData::ImportDeclaration { specifiers, .. } = ast.data(ast.children(statements)[0])
    else {
      panic!()
    };
    let start = at(source, "type");
    assert_eq!(
      ast.span(ast.children(specifiers)[1]),
      Span::new(start, start + "type T as U".len())
    );
  }
  // `type` 之后的名称仍按导入的绑定校验（importSpecifiers1.ts 的 /f.ts，TS1003）。
  for (source, needle) in [
    ("import { type import } from 'm';", "import }"),
    ("import { type as as export } from 'm';", "export"),
    ("import { type as as as as } from 'm';", "as }"),
  ] {
    for options in ts_contexts() {
      let arena = Bump::new();
      let error = parse_with_options(source, &arena, options).unwrap_err();
      assert!(error.kind.is_syntax_error(), "{source:?}: {error:?}");
      assert_eq!(
        error.offset as usize,
        source.rfind(needle).unwrap(),
        "{source:?}"
      );
    }
  }
}

#[test]
fn typescript_import_equals() {
  // parser.go `parseImportEqualsDeclaration` 与 `parseModuleReference`：`require` 后紧跟 `(` 时是
  // `parseExternalModuleReference`，否则是 `parseEntityName`（首个名称不能是保留字）。`export import`
  // 生成以它为声明的导出（conformance/internalModules/importDeclarations/exportImportAlias.ts）。
  // JavaScript 中都是语法错误（tsc 报 TS8002）。
  for (source, expected) in [
    ("import a = require('m');", "(import a = (require \"m\"))"),
    ("import a = N;", "(import a = N)"),
    ("import a = N.b.c;", "(import a = N.b.c)"),
    (
      "import type a = require('m');",
      "(import type a = (require \"m\"))",
    ),
    (
      "import type = require('m');",
      "(import type = (require \"m\"))",
    ),
    (
      "import type from = require('m');",
      "(import type from = (require \"m\"))",
    ),
    // `require` 之后不是 `(` 时是实体名。
    ("import a = require;", "(import a = require)"),
    ("import a = require.b;", "(import a = require.b)"),
    ("export import a = N.b;", "(export (import a = N.b))"),
  ] {
    assert_ts_shapes(source, &[expected]);
    assert_js_syntax_error(source);
  }
  // 模块声明的体中；ambient 模块中也是声明（grammarchecks.go `checkGrammarStatementInAmbientContext`
  // 的声明种类包括 ImportEqualsDeclaration 与 ExportAssignment，
  // compiler/importDeclWithExportModifierAndExportAssignmentInAmbientContext.ts）。
  assert_ts_shapes(
    "namespace C { export import a = A; import b = A.B; }",
    &["(namespace C)"],
  );
  assert_ts_shapes(
    "declare module 'm' { import a = require('n'); export import b = a.b; export = a; }",
    &["(module \"m\")"],
  );
  // 靠 ASI 结束。
  assert_ts_shapes(
    "import a = N\nimport b = require('m')\na",
    &["(import a = N)", "(import b = (require \"m\"))", "a"],
  );
  // Span 覆盖整条声明，`require(…)` 从 `require` 开始。
  let source = "import a = require('m');";
  for options in ts_contexts() {
    let arena = Bump::new();
    let ast = parse_with_options(source, &arena, options).unwrap();
    let NodeData::Program { statements } = ast.data(ast.root()) else {
      unreachable!()
    };
    let declaration = ast.children(statements)[0];
    assert_eq!(ast.span(declaration), Span::new(0, source.len()));
    let NodeData::ImportEqualsDeclaration { reference, .. } = ast.data(declaration) else {
      panic!()
    };
    assert_eq!(
      ast.span(reference),
      Span::new(at(source, "require"), source.len() - 1)
    );
  }
}

/// 模块说明符是任意表达式（main `89f33179` parser.go `parseModuleSpecifier`），checker.go
/// `checkExternalImportOrExportDeclaration` 的 TS1141 是普通诊断：
/// compiler/exportDeclarationInInternalModule.ts、conformance/externalModules/importNonStringLiteral.ts。
#[test]
fn typescript_module_specifier_expressions() {
  for (source, specifier) in [
    ("import a from b;", "b"),
    ("import type { a } from b.c;", "b.c"),
    ("import a from `m`;", "`m`"),
    ("export * from b;", "b"),
    ("export * as a from b();", "b()"),
    ("export type { a } from b, c;", "b, c"),
    ("export { a } from b with { type: 'c' };", "b"),
    ("namespace N { export * from b in c; }", "b in c"),
    ("import a = require(b + 'c');", "b + 'c'"),
    ("import a = require(b, 'c');", "b, 'c'"),
  ] {
    for options in ts_contexts() {
      let arena = Bump::new();
      let ast = parse_with_options(source, &arena, options)
        .unwrap_or_else(|error| panic!("{source:?}: {error}"));
      let found = ast.node_data().iter().find_map(|data| match *data {
        NodeData::ImportDeclaration { source, .. }
        | NodeData::ExportAllDeclaration { source, .. }
        | NodeData::ExternalModuleReference { source }
        | NodeData::ExportNamedDeclaration {
          source: Some(source),
          ..
        } => Some(ast.source_text(ast.span(source))),
        _ => None,
      });
      assert_eq!(found, Some(specifier), "{source:?}");
    }
  }
  // 以字符串开头时只读这一个 token。
  for options in ts_contexts() {
    let source = "import a from 'b' + c;";
    assert_source_error(
      source,
      options,
      at(source, "+"),
      ParseErrorKind::UnexpectedToken {
        expected: TokenKind::Semi,
        found: TokenKind::Plus,
      },
    );
  }
  // 说明符不能省略。
  for (source, needle) in [
    ("import a from ;", ";"),
    ("export * from ;", ";"),
    ("import a = require();", ")"),
  ] {
    for options in ts_contexts() {
      assert_source_error(
        source,
        options,
        at(source, needle),
        ParseErrorKind::ExpectedExpression,
      );
    }
  }
  // JavaScript 按 ES2026 §16.2.2 只接受 StringLiteral。
  for source in [
    "import a from b;",
    "export * from b;",
    "export { a } from b;",
  ] {
    assert_source_error(
      source,
      module(Language::JavaScript),
      at(source, "b;"),
      ParseErrorKind::UnexpectedToken {
        expected: TokenKind::String,
        found: TokenKind::Ident,
      },
    );
  }
}

/// 说明符表达式中的名称按读取访问，包括三种声明与 `require(…)`。
#[test]
fn module_specifier_names_in_the_model() {
  let source =
    "var x; import a from x; import b = require(x); export * from x; export { c } from x;";
  for options in ts_contexts() {
    let arena = Bump::new();
    let tree = syntax::parse(source, &arena, options).unwrap();
    let model = semantic::analyze(&tree, AnalyzeOptions { check: true }).unwrap();
    let ast = tree.ast();
    let mut reads: Vec<usize> = model
      .names()
      .iter()
      .filter(|n| !n.is_declaration && ast.source_text(ast.span(n.node)) == "x")
      .map(|n| {
        assert!(matches!(binding(&model, n), Binding::Declaration(id) if ast.span(id).start == 4));
        ast.span(n.node).start as usize
      })
      .collect();
    reads.sort_unstable();
    let expected: Vec<usize> = ["from x; import", "(x)", "from x; export", "from x;"]
      .iter()
      .map(|needle| {
        let found = if *needle == "from x;" {
          source.rfind(needle)
        } else {
          source.find(needle)
        };
        found.unwrap() + needle.find('x').unwrap()
      })
      .collect();
    assert_eq!(reads, expected);
  }
}

#[test]
fn typescript_import_equals_errors() {
  use ParseErrorKind::{ImportDeclarationWithModifiers, TypeOnlyImportAlias};
  // checker.go `checkImportEqualsDeclaration` 的 `grammarErrorOnNode`：实体名的别名不能是 type-only
  // （TS1392，位置是 `import`，conformance/externalModules/typeOnly/grammarErrors.ts 的 /c.ts）。
  assert_ts_error("import type Foo = ns.Foo;", "import", TypeOnlyImportAlias);
  assert_ts_error("import type Foo = ns;", "import", TypeOnlyImportAlias);
  // `checkImportDeclaration`：import 声明不能带 `export`（TS1191，位置是 `export`）。
  assert_ts_error(
    "export import a from 'm';",
    "export",
    ImportDeclarationWithModifiers,
  );
  assert_ts_error(
    "export import { a } from 'm';",
    "export",
    ImportDeclarationWithModifiers,
  );
  // 语法错误。
  for (source, needle) in [
    ("import a = ;", ";"),
    ("import a = 1;", "1"),
    ("import a = if.b;", "if"),
    ("import a = b.if;", "if"),
    ("import a = b.;", ";"),
    ("import a = require('m'", "require"),
    ("import a = require('m') b;", "b;"),
    ("import if = b;", "if"),
  ] {
    for options in ts_contexts() {
      let arena = Bump::new();
      let error = parse_with_options(source, &arena, options).unwrap_err();
      assert!(error.kind.is_syntax_error(), "{source:?}: {error:?}");
      if needle != "require" {
        assert_eq!(error.offset as usize, at(source, needle), "{source:?}");
      }
    }
  }
  // 与其他 import 声明一样，只在顶层与模块声明的体中（checker.go `checkImportEqualsDeclaration`，TS1473）。
  for options in ts_contexts() {
    for source in [
      "{ import a = b; }",
      "function f() { import a = require('m'); }",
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

#[test]
fn typescript_import_equals_in_the_model() {
  // 名称是导入的绑定；实体名的首个名称按读取访问，`.` 之后的名称与 `require('m')` 都不是引用。
  let source = "namespace N { export var b; } import a = N.b; import c = require('m'); a; c;";
  for options in ts_contexts() {
    let arena = Bump::new();
    let tree = syntax::parse(source, &arena, options).unwrap();
    let model = semantic::analyze(&tree, AnalyzeOptions { check: true }).unwrap();
    let ast = tree.ast();
    let resolution = |offset: usize| {
      model
        .names()
        .iter()
        .find(|n| ast.span(n.node).start as usize == offset)
        .map(|n| binding(&model, n))
    };
    let Some(Binding::Declaration(namespace)) = resolution(at(source, "N.b")) else {
      panic!("`N` in `N.b` resolves to the namespace");
    };
    assert_eq!(ast.span(namespace).start as usize, at(source, "N {"));
    assert_eq!(resolution(at(source, "N.b") + 2), None, "`b` after `.`");
    for (reference, declaration) in [("a;", "a ="), ("c;", "c =")] {
      let Some(Binding::Declaration(local)) = resolution(source.rfind(reference).unwrap()) else {
        panic!("{reference}");
      };
      assert_eq!(ast.span(local).start as usize, at(source, declaration));
    }
  }
}

/// JavaScript Module 中报 `kind`（位置是 `source` 中最后一次出现的 `needle`），TypeScript 接受；
/// 分阶段检查（`syntax::parse` + `semantic::check`）与一遍检查报告同一个诊断。
fn assert_js_module_error(source: &str, needle: &str, kind: ParseErrorKind) {
  assert_source_error(
    source,
    module(Language::JavaScript),
    source.rfind(needle).unwrap(),
    kind,
  );
  assert_accepts(source, module(Language::TypeScript));
  assert_both_paths_agree(source);
}

fn assert_both_paths_agree(source: &str) {
  let arena = Bump::new();
  let tree = syntax::parse(source, &arena, module(Language::JavaScript)).unwrap();
  assert!(tree.facts.scope_rules, "{source}");
  assert_eq!(
    semantic::check(&tree).err(),
    parse_with_options(source, &arena, module(Language::JavaScript)).err(),
    "{source}"
  );
}

#[test]
fn export_forms() {
  // ES2026 §16.2.3 ExportDeclaration 的全部产生式：§16.2.3 ExportFromClause（`*`、`* as`、
  // §16.2.3 NamedExports），§16.2.3 NamedExports 的 §16.2.3 ExportsList 由 §16.2.3 ExportSpecifier
  // 组成。
  assert_shape("export * from 'm';", "(export * \"m\")");
  assert_shape("export * as ns from 'm';", "(export * as ns \"m\")");
  assert_shape("export * as 'a b' from 'm';", "(export * as \"a b\" \"m\")");
  assert_shape("export * as if from 'm';", "(export * as if \"m\")");
  assert_shape("export {} from 'm';", "(export [] \"m\")");
  assert_shape(
    "export { a, b as c, if as d, 'e f' as g, h as 'i j', } from 'm';",
    "(export [(a) (b as c) (if as d) (\"e f\" as g) (h as \"i j\")] \"m\")",
  );
  assert_shape("export { default } from 'm';", "(export [(default)] \"m\")");
  assert_shape(
    "export * from 'm' with { type: 'json' };",
    "(export * \"m\" {type: \"json\"})",
  );
  assert_shape("export { a } from 'm' with {};", "(export [(a)] \"m\" {})");
  assert_shape("export {};", "(export [])");
  assert_eq!(
    statement_shapes(
      "var a, b; export { a, b as default, a as 'c d', };",
      module(Language::JavaScript)
    )[1],
    "(export [(a) (b as default) (a as \"c d\")])"
  );
  assert_shape("export var a, b = 1;", "(export (var a b))");
  assert_shape("export let a;", "(export (let a))");
  assert_shape("export const a = 1;", "(export (const a))");
  assert_shape(
    "export var { a, b: [c, ...d], e = 1, ...f } = g;",
    "(export (var (object-pattern (shorthand a) (init b (array-pattern c (rest d))) (shorthand e (default e 1)) (rest f))))",
  );
  assert_shape("export function f() {}", "(export (function f))");
  assert_shape("export function* f() {}", "(export (function* f))");
  assert_shape(
    "export async function f() {}",
    "(export (async function f))",
  );
  assert_shape(
    "export async function* f() {}",
    "(export (async function* f))",
  );
  assert_shape("export class C {}", "(export (class C))");
  assert_shape("export class C extends D {}", "(export (class C))");
}

#[test]
fn export_default_forms() {
  // `HoistableDeclaration[+Default]` 与 `ClassDeclaration[+Default]` 的名称可以省略。
  assert_shape(
    "export default function () {}",
    "(export default (function))",
  );
  assert_shape(
    "export default function f() {}",
    "(export default (function f))",
  );
  assert_shape(
    "export default function* () {}",
    "(export default (function*))",
  );
  assert_shape(
    "export default async function () {}",
    "(export default (async function))",
  );
  assert_shape(
    "export default async function* g() {}",
    "(export default (async function* g))",
  );
  assert_shape("export default class {}", "(export default (class))");
  assert_shape(
    "export default class extends B {}",
    "(export default (class))",
  );
  assert_shape("export default class C {}", "(export default (class C))");
  // 其余是以分号结束的 AssignmentExpression。
  assert_shape("export default 1;", "(export default 1)");
  assert_shape("export default a = b;", "(export default (= a b))");
  assert_shape(
    "export default (function () {});",
    "(export default (group (function () {0})))",
  );
  assert_shape("export default async;", "(export default async)");
  assert_shape(
    "export default async () => {};",
    "(export default (async=> () {0}))",
  );
  for options in module_contexts() {
    // 声明之后不需要分号，`(1)` 是下一条语句。
    assert_eq!(
      statement_shapes("export default function () {} (1)", options),
      ["(export default (function))", "(group 1)"]
    );
    assert_eq!(
      statement_shapes("export default class {} [1]", options),
      ["(export default (class))", "[1]"]
    );
    // `async` 与 `function` 之间换行时，`async` 是表达式，ASI 结束这条导出。
    assert_eq!(
      statement_shapes("export default async\nfunction f() {}", options),
      ["(export default async)", "(function f)"]
    );
    // 表达式形式靠 ASI 结束。
    assert_eq!(
      statement_shapes("export default 1\nexport var a", options),
      ["(export default 1)", "(export (var a))"]
    );
  }
  // 表达式形式要有分号或换行。
  for options in module_contexts() {
    let source = "export default 1 2";
    let arena = Bump::new();
    let error = parse_with_options(source, &arena, options).unwrap_err();
    assert_eq!(error.offset as usize, at(source, "2"), "{options:?}");
  }
}

#[test]
fn export_spans() {
  let source = "export { a as b } from 'm';\nexport default function () {}";
  for options in module_contexts() {
    let arena = Bump::new();
    let ast = parse_with_options(source, &arena, options).unwrap();
    let NodeData::Program { statements } = ast.data(ast.root()) else {
      unreachable!()
    };
    let [named, default] = ast.children(statements) else {
      panic!("two statements")
    };
    assert_eq!(ast.span(*named), Span::new(0, 27));
    let NodeData::ExportNamedDeclaration { specifiers, .. } = ast.data(*named) else {
      panic!()
    };
    assert_eq!(
      ast.span(ast.children(specifiers)[0]),
      Span::new(9, 15),
      "the specifier covers `a as b`"
    );
    let NodeData::ExportDefaultDeclaration { declaration } = ast.data(*default) else {
      panic!()
    };
    assert_eq!(ast.span(*default), Span::new(28, source.len()));
    assert_eq!(
      ast.span(declaration),
      Span::new(at(source, "function"), source.len())
    );
  }
}

#[test]
fn export_syntax_errors() {
  for options in module_contexts() {
    for (source, needle) in [
      ("export;", ";"),
      ("export a;", "a"),
      ("export * from;", ";"),
      ("export * as from 'm';", "'m'"),
      ("export * as ns;", ";"),
      ("export { a b };", "b"),
      ("export { a as };", "}"),
      ("export { , a };", ","),
      ("export { a } 'm';", "'m'"),
      ("export default;", ";"),
      ("export default a, b;", ","),
      ("export default var a;", "var"),
      ("export function () {}", "("),
      ("export class {}", "{"),
      ("export async () => {};", "async"),
      ("export * from 'm' with { type: 1 };", "1"),
    ] {
      let arena = Bump::new();
      let Err(error) = parse_with_options(source, &arena, options) else {
        panic!("accepted {source:?} ({options:?})");
      };
      assert_eq!(
        error.offset as usize,
        at(source, needle),
        "{source:?} ({options:?}): {error:?}"
      );
      assert!(error.kind.is_syntax_error(), "{source:?}: {error:?}");
    }
  }
}

#[test]
fn local_export_names() {
  // 没有 `from` 时本地名是 ReferencedBindings（ES2026 §16.2.3.1）：不能是 StringLiteral（tsc
  // `checkModuleExportName` 的 TS1003 也是语法诊断）。
  for options in module_contexts() {
    for source in ["export { 'a' };", "var a; export { 'a' as b };"] {
      assert_source_error(
        source,
        options,
        at(source, "'a'"),
        ParseErrorKind::StringLocalExport,
      );
    }
    assert_accepts("export { 'a' } from 'm';", options);
    assert_accepts("export { if, 'a' as b } from 'm';", options);
  }
  // JavaScript 中也不能是保留字（Module 是严格代码，`await` 也保留）；tsc 只报 checker 诊断。
  for (source, name) in [
    ("export { if };", "if"),
    ("export { default };", "default"),
    ("export { a, this as b };", "this"),
    ("export { static };", "static"),
    ("export { let };", "let"),
    ("export { implements as i };", "implements"),
    ("export { await };", "await"),
  ] {
    let arena = Bump::new();
    let error = parse_with_options(source, &arena, module(Language::JavaScript)).unwrap_err();
    assert_eq!(
      error.offset as usize,
      at(source, name),
      "{source:?}: {error:?}"
    );
    assert!(error.kind.is_syntax_error(), "{source:?}: {error:?}");
    for options in [module(Language::TypeScript), script(Language::TypeScript)] {
      assert_accepts(source, options);
    }
  }
}

#[test]
fn exported_names_are_unique() {
  // ES2026 §16.2.1.1：ExportedNames 不能重复，按 StringValue 比较；位置是后出现的导出名，
  // `export default` 的位置是 `export`。tsc 由 binder 报 TS2300、TS2528，TypeScript 接受。
  for (source, name, needle) in [
    ("var a; export { a, a };", "a", "a }"),
    ("var a, b; export { a, b as a };", "a", "a }"),
    ("var a; export { a }; export { a };", "a", "a }"),
    ("var a; export { a as 'a' };\nexport { a };", "a", "a }"),
    (
      "var a; export { a as '\\u0061' }; export { a };",
      "a",
      "a }",
    ),
    ("export var a; export { a };", "a", "a }"),
    (
      "var a; export { a }; export var b, { a: c, d: [a2, a] = [] } = {};",
      "a",
      "a] =",
    ),
    (
      "export function a() {} export { a as a } from 'm';",
      "a",
      "a }",
    ),
    (
      "export * as a from 'm'; export * as a from 'n';",
      "a",
      "a from 'n'",
    ),
    (
      "export default 1; export default 2;",
      "default",
      "export default 2",
    ),
    (
      "export default function () {}\nexport default class {}",
      "default",
      "export default class",
    ),
    (
      "var a; export default a; export { a as default };",
      "default",
      "default }",
    ),
    (
      "var a; export { a as default };\nexport default 1;",
      "default",
      "export default 1",
    ),
    ("export class C {} export { C } from 'm';", "C", "C }"),
    (
      "var x; export { x as 'y z' }; export { x as 'y z' };",
      "y z",
      "'y z' }",
    ),
  ] {
    assert_js_module_error(source, needle, ParseErrorKind::DuplicateExport);
    super::assert_error_name(source, module(Language::JavaScript), name);
  }
  // 不同名，或 `export *` 不导出名称。
  for source in [
    "var a; export { a, a as b, a as 'a ' };",
    "export * from 'm'; export * from 'm';",
    "export * from 'm'; export * as m from 'm'; var m; export { m as n };",
    "export default function f() {} export { f };",
    "export { default } from 'm'; export { a as b } from 'n';",
  ] {
    assert_accepts(source, module(Language::JavaScript));
    assert_both_paths_agree(source);
  }
}

#[test]
fn exported_bindings_are_declared() {
  // ES2026 §16.2.1.1：没有 `from` 的 `export { a }` 的本地名必须在模块顶层声明（var 名或词法名，
  // 包括块中提升上来的 var 名与导入的绑定）。tsc 由 checker 报 TS2304、TS2661，TypeScript 接受。
  for (source, name, needle) in [
    ("export { a };", "a", "a }"),
    ("export { a as b };", "a", "a as"),
    ("var b; export { b, a };", "a", "a }"),
    ("export { a, c }; var b;", "a", "a,"),
    ("{ let a; } export { a };", "a", "a }"),
    ("function f() { var a; } export { a };", "a", "a }"),
    ("export { a as b } from 'm'; export { a };", "a", "a }"),
    ("import { a as b } from 'm'; export { a };", "a", "a }"),
    ("export * as a from 'm'; export { a as c };", "a", "a as c"),
    ("export default function a() {} export { b };", "b", "b }"),
    (
      "export default class {} export { default };",
      "default",
      "default }",
    ),
  ] {
    let kind = if name == "default" {
      // `default` 是保留字，在查作用域之前就报错。
      let arena = Bump::new();
      let error = parse_with_options(source, &arena, module(Language::JavaScript)).unwrap_err();
      assert_eq!(
        error.offset as usize,
        source.rfind(needle).unwrap(),
        "{source}"
      );
      continue;
    } else {
      ParseErrorKind::UndeclaredExport
    };
    assert_js_module_error(source, needle, kind);
  }
  for source in [
    // 声明可以在导出之后。
    "export { a }; var a;",
    "export { a, b as c, d }; let a; function b() {} class d {}",
    "export { a }; { var a; }",
    "export { a }; if (x) { for (var [a] of y); }",
    "import a from 'm'; export { a };",
    "import * as a from 'm'; export { a as b };",
    "export { b as a }; export var b;",
    "export { f }; export default function f() {}",
    "export { C }; export default class C {}",
    "export { a as z }; export const { b: [, a] } = c;",
  ] {
    assert_accepts(source, module(Language::JavaScript));
    assert_both_paths_agree(source);
  }
  // 重复声明先于导出检查报告。
  assert_js_module_error(
    "export { b }; let a; let a;",
    "a;",
    ParseErrorKind::Redeclaration,
  );
}

#[test]
fn long_export_lists() {
  // 导出名与本地名都很多时走散列排序的长名单，结果与短名单一致。
  let count = 3000;
  let mut source = String::new();
  for i in 0..count {
    source.push_str(&format!("var v{i}; "));
  }
  source.push_str("export {");
  for i in 0..count {
    source.push_str(&format!(" v{i} as e{i},"));
  }
  source.push_str(" };");
  assert_accepts(&source, module(Language::JavaScript));
  assert_both_paths_agree(&source);

  let duplicate = format!("{source} export {{ v7 as e{} }};", count - 1);
  assert_js_module_error(
    &duplicate,
    &format!("e{} }}", count - 1),
    ParseErrorKind::DuplicateExport,
  );
  let undeclared = format!("{source} export {{ w }};");
  assert_js_module_error(&undeclared, "w }", ParseErrorKind::UndeclaredExport);
}

#[test]
fn export_references_resolve_in_the_model() {
  let source = "export { a, b as c, d as 'e' } from 'm'; export { a as f }; let a; d;";
  for options in module_contexts() {
    let arena = Bump::new();
    let tree = syntax::parse(source, &arena, options).unwrap();
    let model = semantic::analyze(&tree, AnalyzeOptions { check: true }).unwrap();
    let ast = tree.ast();
    let resolution = |offset: usize| {
      model
        .names()
        .iter()
        .find(|n| ast.span(n.node).start as usize == offset)
        .map(|n| binding(&model, n))
    };
    let declaration = at(source, "a;");
    let Binding::Declaration(local) = resolution(at(source, "a as f")).unwrap() else {
      panic!("`export {{ a as f }}` resolves to `let a`");
    };
    assert_eq!(ast.span(local).start as usize, declaration);
    // `from` 子句中的名称与导出名都不是引用。
    for needle in ["a, b", "b as", "c,", "f }"] {
      assert_eq!(resolution(at(source, needle)), None, "{needle}");
    }
    assert_eq!(
      resolution(source.rfind("d;").unwrap()),
      Some(Binding::Unresolved)
    );
  }
}

#[test]
fn export_declarations_only_at_the_top_level_of_a_module() {
  for source in ["export {};", "export var a;", "var x;\nexport default 1;"] {
    assert_source_error(
      source,
      script(Language::JavaScript),
      at(source, "export"),
      ParseErrorKind::ModuleDeclarationOutsideModule,
    );
    assert_accepts(source, script(Language::TypeScript));
  }
  // tsc：export 列表与 `export *` 是 TS1233 或 TS1474（checker.go `checkExportDeclaration`），
  // `export default` 是 TS1258（`checkExportAssignment`）。
  for language in BOTH {
    for options in [script(language), module(language)] {
      for source in [
        "{ export {}; }",
        "function f() { export var a; }",
        "if (x) export default 1;",
        "l: export * from 'm';",
        "class C { static { export {}; } }",
      ] {
        assert_source_error(
          source,
          options,
          at(source, "export"),
          ParseErrorKind::ModuleDeclarationNotAtTopLevel,
        );
      }
    }
  }
}

#[test]
fn typescript_export_forms() {
  // `export interface`、`export type`、`export enum`、`export declare` 与 `export namespace` 已经支持。
  for options in [module(Language::TypeScript), script(Language::TypeScript)] {
    assert_eq!(
      statement_shapes("export interface I { a: string }", options),
      ["(export (interface I))"]
    );
    assert_eq!(
      statement_shapes("export type T = 1;", options),
      ["(export (type T))"]
    );
    assert_eq!(
      statement_shapes("export enum E {} export const enum F {}", options),
      ["(export (enum E))", "(export (enum F))"]
    );
    assert_eq!(
      statement_shapes(
        "export declare var a; export namespace N {} export module M {}",
        options
      ),
      [
        "(export (declare var a))",
        "(export (namespace N))",
        "(export (module M))"
      ]
    );
  }
  // `export default interface`（parser.go `parseDeclarationWorker` 先于 `parseExportAssignment`
  // 处理），见 `typescript_export_default_interfaces`；JavaScript 中是语法错误。
  let source = "export default interface I {}";
  assert_ts_shapes(source, &["(export default (interface I))"]);
  assert_js_syntax_error(source);
  // 这些词在 JavaScript 中只是标识符时的写法。
  for source in ["var type; export { type };", "var as; export { as as as };"] {
    assert_accepts(source, module(Language::JavaScript));
  }
}

#[test]
fn typescript_export_default_interfaces() {
  // parser.go `parseDeclarationWorker`：`export default` 之后的 `interface` 与 `abstract class` 是声明，
  // 先于 `parseExportAssignment`。`export default` 之后的 `interface` 总是开始声明，不看下一个 token，
  // 可以换行（`nextTokenCanFollowDefaultKeyword`）；接口须有名称（`parseIdentifier` 报 TS1003）。
  // 默认导出的接口与同名或别的默认导出合并，重复与冲突由 checker 报告（TS2528 等），不是语法诊断。
  // TypeScript main `fa381208`：compiler/exportDefaultInterface.ts、
  // exportDefaultInterfaceAndFunctionOverloads.ts、exportDefaultInterfaceClassAndValue.ts 与
  // allowImportClausesToMergeWithTypes.ts 都没有 `.errors.txt` 基线。
  assert_ts_shapes(
    "export default interface A<T> extends B<T> { value: number; }",
    &["(export default (interface A))"],
  );
  assert_ts_shapes(
    "export default interface\nI {}",
    &["(export default (interface I))"],
  );
  assert_js_syntax_error("export default interface\nI {}");
  assert_ts_shapes(
    "export default function foo(value: number): number\nexport default function foo(value: string | number) { return 1 }\nexport default interface Foo {}",
    &[
      "(export default (function foo))",
      "(export default (function foo))",
      "(export default (interface Foo))",
    ],
  );
  assert_ts_shapes(
    "const foo = 1\nexport default foo\nexport default class Foo {}\nexport default interface Foo {}",
    &[
      "(const foo)",
      "(export default foo)",
      "(export default (class Foo))",
      "(export default (interface Foo))",
    ],
  );
  for options in ts_contexts() {
    for (source, offset, kind) in [
      // grammarchecks.go `checkGrammarModifiers`：装饰器不能修饰接口（TS1206）。
      (
        "@dec export default interface I {}",
        0,
        ParseErrorKind::DecoratorNotAllowed,
      ),
      (
        "@dec export default interface\nI {}",
        0,
        ParseErrorKind::DecoratorNotAllowed,
      ),
      (
        "export default interface {}",
        25,
        ParseErrorKind::UnexpectedToken {
          expected: TokenKind::Ident,
          found: TokenKind::LBrace,
        },
      ),
    ] {
      assert_source_error(source, options, offset, kind);
    }
    // 没有 `default` 时名称须在同一行（`scanStartOfDeclaration`）。
    let arena = Bump::new();
    let error = parse_with_options("export interface\nI {}", &arena, options).unwrap_err();
    assert!(error.kind.is_syntax_error(), "{error}");
  }
}

#[test]
fn typescript_type_only_exports() {
  // parser.go `parseExportDeclaration`：`export` 之后的 `type` 在其后是 `{` 或 `*` 时是修饰符
  // （`nextTokenCanFollowExportModifier`），否则开始类型别名。用例取自
  // conformance/externalModules/typeOnly/exportDeclaration.ts 与 exportNamespace1.ts。JavaScript 中
  // 都是语法错误（tsc 报 TS8006）。
  for (source, expected) in [
    (
      "var T; export type { T };",
      ["(var T)", "(export type [(T)])"],
    ),
    (
      "var T; export type { T as U, };",
      ["(var T)", "(export type [(T as U)])"],
    ),
    ("var T; export type {};", ["(var T)", "(export type [])"]),
  ] {
    assert_ts_shapes(source, &expected);
    assert_js_syntax_error(source);
  }
  for (source, expected) in [
    ("export type { T } from 'm';", "(export type [(T)] \"m\")"),
    (
      "export type { default as T, 'a' } from 'm' with {};",
      "(export type [(default as T) (\"a\")] \"m\" {})",
    ),
    ("export type * from 'm';", "(export type * \"m\")"),
    (
      "export type * as ns from 'm';",
      "(export type * as ns \"m\")",
    ),
    // 类型别名。
    ("export type T = 1;", "(export (type T))"),
    ("export type type = 1;", "(export (type type))"),
  ] {
    assert_ts_shapes(source, &[expected]);
    assert_js_syntax_error(source);
  }
  // grammarchecks.go `checkGrammarTypeOnlyNamedImportsOrExports`：其中的说明符不能再带 `type`
  // （TS2207，位置是该说明符的 `type`，exportSpecifiers.ts）。
  assert_ts_error(
    "export type { a, type b } from 'm';",
    "type b",
    ParseErrorKind::TypeModifierInTypeOnlyList,
  );
  // 语法错误。
  for (source, needle) in [
    ("export type { T } 'm';", "'m'"),
    ("export type * as from 'm';", "'m'"),
    ("export type *;", ";"),
  ] {
    for options in ts_contexts() {
      let arena = Bump::new();
      let error = parse_with_options(source, &arena, options).unwrap_err();
      assert!(error.kind.is_syntax_error(), "{source:?}: {error:?}");
      assert_eq!(error.offset as usize, at(source, needle), "{source:?}");
    }
  }
}

#[test]
fn typescript_export_assignment() {
  // parser.go `parseExportAssignment`：`export =` 之后是 AssignmentExpression。namespace 中的 TS1063
  // 由 checker 的普通诊断报告，取决于 `module` 选项的 TS1203 按 tsc 7 的默认选项接受
  // （conformance/externalModules/exportAssignDottedName.ts、exportAssignNonIdentifier.ts）。
  // JavaScript 中是语法错误。
  for (source, expected) in [
    ("export = a;", "(export = a)"),
    ("export = a.b;", "(export = (. a b))"),
    ("export = a = b;", "(export = (= a b))"),
    ("export = function () {};", "(export = (function () {0}))"),
    ("export = class {};", "(export = (class))"),
  ] {
    assert_ts_shapes(source, &[expected]);
    assert_js_syntax_error(source);
  }
  assert_ts_shapes(
    "export = a
b",
    &["(export = a)", "b"],
  );
  assert_ts_shapes("namespace N { export = a; }", &["(namespace N)"]);
  for (source, needle) in [
    ("export = ;", ";"),
    ("export = a, b;", ","),
    ("export = a b;", "b"),
  ] {
    for options in ts_contexts() {
      let arena = Bump::new();
      let error = parse_with_options(source, &arena, options).unwrap_err();
      assert!(error.kind.is_syntax_error(), "{source:?}: {error:?}");
      assert_eq!(error.offset as usize, at(source, needle), "{source:?}");
    }
  }
  for options in ts_contexts() {
    assert_source_error(
      "{ export = a; }",
      options,
      2,
      ParseErrorKind::ModuleDeclarationNotAtTopLevel,
    );
  }
}

#[test]
fn typescript_global_module_export() {
  // parser.go `parseNamespaceExportDeclaration` 解析 `export as namespace N;`，binder.go 的
  // `bindNamespaceExportDeclaration` 只允许它出现在作为模块的声明文件的顶层（TS1314、TS1315、TS1316），
  // `.ts` 中总有其一（compiler/exportAsNamespace_augment.ts 用声明文件）。位置是 `export`。
  for source in [
    "export as namespace N;",
    "export {}; export as namespace N;",
    "namespace M { export as namespace N; }",
  ] {
    assert_ts_error(
      source,
      "export as",
      ParseErrorKind::GlobalModuleExportOutsideDeclarationFile,
    );
  }
}

#[test]
fn module_early_errors() {
  // ES2026 §16.2.1.1（ModuleBody 与 ModuleExportName）、§16.2.2.1（ImportDeclaration 与 WithClause）
  // 与 §16.2.3.1（`export NamedExports ;`）的早期错误，逐条一例，按 JavaScript Module 解析。对照：
  // 同一绑定可以用不同名称导出；良构的字符串导出名；带 `from` 时本地名可以是字符串或保留字；
  // 导出名（`as` 之后）可以是保留字。
  use ParseErrorKind::{
    DuplicateExport, DuplicateImportAttribute, DuplicateLabel, IllFormedModuleExportName,
    NewTargetOutsideFunction, PrivateNameOutsideClass, Redeclaration, ReservedWordAsIdentifier,
    StringLocalExport, SuperPropertyNotAllowed, UndeclaredExport, UndefinedBreakTarget,
    UndefinedContinueTarget,
  };
  let cases = [
    // §16.2.1.1 EE#1
    ("let a; let a = 1;", "a = 1", Redeclaration),
    // §16.2.1.1 EE#1
    ("function a() {} let a;", "a;", Redeclaration),
    // §16.2.1.1 EE#2
    ("let a; var a = 1;", "a = 1", Redeclaration),
    // §16.2.1.1 EE#3
    (
      "export var a; export { b as a }; var b;",
      "a }",
      DuplicateExport,
    ),
    // §16.2.1.1 EE#3
    (
      "export default 1; export default 2;",
      "export default 2",
      DuplicateExport,
    ),
    // §16.2.1.1 EE#4
    ("export { a };", "a", UndeclaredExport),
    // §16.2.1.1 EE#5
    ("super.x;", "super", SuperPropertyNotAllowed),
    // §16.2.1.1 EE#6
    ("new.target;", "new", NewTargetOutsideFunction),
    // §16.2.1.1 EE#7
    ("a: a: ;", "a: ;", DuplicateLabel),
    // §16.2.1.1 EE#8
    ("break a;", "break", UndefinedBreakTarget),
    // §16.2.1.1 EE#9
    ("a: { continue a; }", "continue", UndefinedContinueTarget),
    // §16.2.1.1 EE#10
    ("this.#x;", "#x", PrivateNameOutsideClass),
    // §16.2.1.1 EE#11
    (
      r#"export { a as "\uD800" }; var a;"#,
      r#""\uD800""#,
      IllFormedModuleExportName,
    ),
    // §16.2.1.1 EE#11
    (
      r#"export * as "\uDC00" from "m";"#,
      r#""\uDC00""#,
      IllFormedModuleExportName,
    ),
    // §16.2.2.1 EE#1
    (r#"import { a, b as a } from "m";"#, "a }", Redeclaration),
    // §16.2.2.1 EE#1
    (r#"import a, * as a from "m";"#, "a from", Redeclaration),
    // §16.2.2.1 EE#2
    (
      r#"import a from "m" with { type: "json", type: "css" };"#,
      r#"type: "css""#,
      DuplicateImportAttribute,
    ),
    // §16.2.2.1 EE#2
    (
      r#"import a from "m" with { type: "json", "type": "css" };"#,
      r#""type": "css""#,
      DuplicateImportAttribute,
    ),
    // §16.2.3.1 EE#1
    (r#"export { "a" };"#, r#""a""#, StringLocalExport),
    // §16.2.3.1 EE#1
    (r#"export { "a" as b };"#, r#""a""#, StringLocalExport),
    // §16.2.3.1 EE#2
    ("export { if };", "if", ReservedWordAsIdentifier),
    // §16.2.3.1 EE#2
    (
      "export { implements as b };",
      "implements",
      ReservedWordAsIdentifier,
    ),
  ];
  super::assert_early_errors_with(
    module(Language::JavaScript),
    &cases,
    &[
      "export { a as b, a as c }; var a;",
      r#"export { a as "\uD83D\uDE00" }; var a;"#,
      r#"import a, { b } from "m";"#,
      r#"import a from "m" with { type: "json", other: "x" };"#,
      r#"export { "a" } from "m";"#,
      r#"export { if } from "m";"#,
      "export { a as if }; var a;",
    ],
  );
}

/// `import x = N.a` 中作名称的 `await`：parser.go `parseImportDeclarationOrImportEqualsDeclaration` 不重新
/// 解析这条声明，只由 binder.go `checkContextualIdentifier` 在模块顶层报 TS1262
/// （conformance/externalModules/topLevelAwait.2.ts、topLevelAwaitErrors.12.ts）。
#[test]
fn import_aliases_named_await() {
  let script = script(Language::TypeScript);
  let module = module(Language::TypeScript);
  let arena = Bump::new();
  for source in [
    "declare namespace foo { const await: any; }\nimport await = foo.await;",
    "import a = await.b;",
    r"import aw\u0061it = foo.b;",
  ] {
    let result = parse_with_options(source, &arena, script);
    assert!(result.is_ok(), "{source}: {result:?}");
  }
  for (source, needle) in [
    ("import await = foo.await;", "await"),
    ("import a = await.b;", "await"),
    (r"import aw\u0061it = foo.b;", "aw"),
    ("import await = await.b;", "await"),
    ("import await = require('m');", "await"),
  ] {
    let kind = ParseErrorKind::ReservedWordAsIdentifier;
    assert_source_error(source, module, at(source, needle), kind);
    let detected = format!("{source} export {{}};");
    assert_source_error(&detected, script, at(source, needle), kind);
  }
  // `.` 之后是 IdentifierName；命名空间的体不是模块顶层
  for source in [
    "import a = foo.await;",
    "namespace N { import await = M.a; import b = await.c; }",
  ] {
    for options in [script, module] {
      let detected = format!("{source} export {{}};");
      let result = parse_with_options(&detected, &arena, options);
      assert!(result.is_ok(), "{source}: {result:?}");
    }
  }
  // 普通导入的绑定总在模块中（topLevelAwaitErrors.7.ts 至 topLevelAwaitErrors.9.ts）
  for source in [
    "import * as await from './other';",
    "import await from './other';",
    "import { await } from './other';",
    "import await, { a } from './other';",
  ] {
    for options in [script, module] {
      let kind = ParseErrorKind::ReservedWordAsIdentifier;
      assert_source_error(source, options, at(source, "await"), kind);
    }
  }
}
