//! ES2026 之后的提案开关（`ParseOptions::proposals`）。
//!
//! JavaScript 关闭提案时严格按 ES2026 报语法错误；开启后接受，各提案的用例见
//! `using_declarations`、`decorators`、`phase_imports`。TypeScript 不看开关：tsc main（`5b5c3cf247c8da59b67ab5c97e5265fa2990fe45`）的
//! `tsc/internal/parser/parser.go` 无条件解析这些语法（`isUsingDeclaration`、
//! `parseModifiersEx` 的 `allowDecorators`、`currentImportPhaseModifier`、
//! `parseImportMetaPropertyName`）。

use crate::{Language, ParseOptions, Proposals, SourceType, parse_with_options};
use bumpalo::Bump;

/// 提案语法的用例：源码、所需的提案与目标符号。ES2026 的文法都不接受：§14.3.2 之外没有 `using`
/// 声明，没有 `@` 与 `accessor` 字段，§16.2.2 ImportClause 的默认导入之后只能是 `,` 或 FromClause，
/// §13.3.12 `import.` 之后只能是 `meta`。
const CASES: &[(&str, Proposals, SourceType)] = &[
  (
    "{ using x = a; }",
    Proposals::EXPLICIT_RESOURCE_MANAGEMENT,
    SourceType::Script,
  ),
  (
    "await using x = a;",
    Proposals::EXPLICIT_RESOURCE_MANAGEMENT,
    SourceType::Module,
  ),
  ("@a class A {}", Proposals::DECORATORS, SourceType::Script),
  (
    "class A { accessor x; }",
    Proposals::DECORATORS,
    SourceType::Script,
  ),
  (
    "import source s from 'm';",
    Proposals::SOURCE_PHASE_IMPORTS,
    SourceType::Module,
  ),
  (
    "import.source('m');",
    Proposals::SOURCE_PHASE_IMPORTS,
    SourceType::Script,
  ),
  (
    "import defer * as ns from 'm';",
    Proposals::IMPORT_DEFER,
    SourceType::Module,
  ),
  (
    "import.defer('m');",
    Proposals::IMPORT_DEFER,
    SourceType::Module,
  ),
];

fn options(language: Language, source_type: SourceType, proposals: Proposals) -> ParseOptions {
  ParseOptions::default()
    .with_language(language)
    .with_source_type(source_type)
    .with_proposals(proposals)
}

/// 开关默认关闭，并集与包含按位计算。
#[test]
fn proposals_default_to_none() {
  assert_eq!(ParseOptions::default().proposals, Proposals::NONE);
  let both = Proposals::DECORATORS.union(Proposals::IMPORT_DEFER);
  assert!(both.contains(Proposals::DECORATORS));
  assert!(both.contains(Proposals::NONE));
  assert!(!both.contains(Proposals::SOURCE_PHASE_IMPORTS));
  assert!(Proposals::ALL.contains(both));
  assert!(!both.contains(Proposals::ALL));
  assert_eq!(
    both.difference(Proposals::DECORATORS),
    Proposals::IMPORT_DEFER
  );
}

/// JavaScript 关闭提案时按 ES2026 报语法错误，其他提案开启也不影响。
#[test]
fn javascript_rejects_proposal_syntax_without_its_switch() {
  for &(source, proposal, source_type) in CASES {
    for proposals in [Proposals::NONE, Proposals::ALL.difference(proposal)] {
      let arena = Bump::new();
      let options = options(Language::JavaScript, source_type, proposals);
      let error = parse_with_options(source, &arena, options).unwrap_err();
      assert!(
        error.kind.is_syntax_error(),
        "{source:?} ({proposals:?}): {error:?}"
      );
    }
  }
}

/// 只开启对应提案的 JavaScript 与不看开关的 TypeScript 都接受。
#[test]
fn proposal_syntax_is_accepted_when_enabled() {
  for &(source, proposal, source_type) in CASES {
    for options in [
      options(Language::JavaScript, source_type, proposal),
      options(Language::TypeScript, source_type, Proposals::NONE),
    ] {
      let arena = Bump::new();
      if let Err(error) = parse_with_options(source, &arena, options) {
        panic!("{source:?} ({options:?}): {error:?}");
      }
    }
  }
}

/// 开关不改变 ES2026 中已有的含义：换行后的 `using` 是表达式语句（提案的
/// `using [no LineTerminator here] BindingList`），`from` 后接字符串时 `defer`、`source` 是默认
/// 导入名。
#[test]
fn enabled_proposals_keep_es2026_meanings() {
  for (source, source_type) in [
    ("using\nx = a;", SourceType::Script),
    ("var using; using\n[a] = b;", SourceType::Script),
    ("import defer from 'm';", SourceType::Module),
    ("import source from 'm';", SourceType::Module),
    ("import defer, { a } from 'm';", SourceType::Module),
  ] {
    let arena = Bump::new();
    let options = options(Language::JavaScript, source_type, Proposals::ALL);
    if let Err(error) = parse_with_options(source, &arena, options) {
      panic!("{source:?}: {error:?}");
    }
  }
}

/// `[Await]` 之外 `await` 是标识符：`await using x` 不是声明，开启提案也是语法错误。转义的
/// `import.defer` 不是 phase import（tsc：`Keywords_cannot_contain_escape_characters`）。
#[test]
fn proposal_lookalikes_stay_syntax_errors() {
  for (source, source_type) in [
    ("await using x = a;", SourceType::Script),
    ("await x;", SourceType::Script),
    ("import.d\\u0065fer('m');", SourceType::Module),
  ] {
    let arena = Bump::new();
    let options = options(Language::JavaScript, source_type, Proposals::ALL);
    let error = parse_with_options(source, &arena, options).unwrap_err();
    assert!(error.kind.is_syntax_error(), "{source:?}: {error:?}");
  }
}
