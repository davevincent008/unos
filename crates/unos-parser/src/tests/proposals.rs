//! ES2026 之后的提案开关（`ParseOptions::proposals`）。
//!
//! JavaScript 关闭提案时严格按 ES2026 报语法错误；开启后提案语法报 `Unsupported`，实现后迁为
//! 正例。TypeScript 不看开关：tsc main（`5b5c3cf247c8da59b67ab5c97e5265fa2990fe45`）的
//! `tsc/internal/parser/parser.go` 无条件解析这些语法（`isUsingDeclaration`、
//! `parseModifiersEx` 的 `allowDecorators`、`currentImportPhaseModifier`、
//! `parseImportMetaPropertyName`）。

use crate::{
  Language, ParseErrorKind, ParseOptions, Proposals, SourceType, TokenKind, UnsupportedSyntax,
  parse_with_options,
};
use bumpalo::Bump;

/// 提案语法的一个用例：所需的提案、目标符号，以及开启后报尚未支持的位置与种类。
struct Case {
  source: &'static str,
  proposal: Proposals,
  source_type: SourceType,
  offset: usize,
  pending: UnsupportedSyntax,
}

/// - explicit-resource-management：<https://github.com/tc39/proposal-explicit-resource-management>
///   （Test262 feature `explicit-resource-management`）。ES2026 中 `using` 只是标识符，
///   §14.5 ExpressionStatement 之后同一行不能再接名称（§12.10 ASI 不插入分号）。
/// - decorators：<https://github.com/tc39/proposal-decorators>。`@` 不是 ES2026 §12.8 的
///   Punctuator，不能开始任何 token；`accessor x` 在 §15.7 ClassElement 中是两个字段名之间缺少
///   `;`（§12.10 ASI 不插入分号）。
/// - source-phase-imports、import-defer：<https://github.com/tc39/proposal-source-phase-imports>、
///   <https://github.com/tc39/proposal-defer-import-eval>。ES2026 §16.2.2 ImportClause 的默认导入
///   之后只能是 `,` 或 FromClause；§13.3.12 `import.` 之后只能是 `meta`。
fn cases() -> Vec<Case> {
  use SourceType::{Module, Script};
  use UnsupportedSyntax::{Character, ClassMember, ImportPhase, Statement, TopLevelStatement};
  const ERM: Proposals = Proposals::EXPLICIT_RESOURCE_MANAGEMENT;
  const DECORATORS: Proposals = Proposals::DECORATORS;
  const SOURCE: Proposals = Proposals::SOURCE_PHASE_IMPORTS;
  const DEFER: Proposals = Proposals::IMPORT_DEFER;
  let accessor = ClassMember(TokenKind::Ident);
  [
    ("using x = a;", ERM, Script, 0, TopLevelStatement),
    ("{ using x = a; }", ERM, Script, 2, TopLevelStatement),
    ("using x = a;", ERM, Module, 0, TopLevelStatement),
    ("await using x = a;", ERM, Module, 0, TopLevelStatement),
    ("for (using x of a);", ERM, Script, 5, TopLevelStatement),
    (
      "for (await using of of a);",
      ERM,
      Module,
      5,
      TopLevelStatement,
    ),
    (
      "async function f() { for (await using x of a); }",
      ERM,
      Script,
      26,
      Statement,
    ),
    ("@d class C {}", DECORATORS, Script, 0, Character('@')),
    (
      "class C { @d m() {} }",
      DECORATORS,
      Script,
      10,
      Character('@'),
    ),
    ("class C { accessor x; }", DECORATORS, Script, 10, accessor),
    (
      "class C { static accessor x = 1; }",
      DECORATORS,
      Script,
      17,
      accessor,
    ),
    ("import source s from 'm';", SOURCE, Module, 7, ImportPhase),
    ("import.source('m');", SOURCE, Script, 7, ImportPhase),
    (
      "import defer * as ns from 'm';",
      DEFER,
      Module,
      7,
      ImportPhase,
    ),
    ("import.defer('m');", DEFER, Module, 7, ImportPhase),
  ]
  .into_iter()
  .map(|(source, proposal, source_type, offset, pending)| Case {
    source,
    proposal,
    source_type,
    offset,
    pending,
  })
  .collect()
}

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
  for case in cases() {
    let others = Proposals::ALL.difference(case.proposal);
    for proposals in [Proposals::NONE, others] {
      let arena = Bump::new();
      let options = options(Language::JavaScript, case.source_type, proposals);
      let error = parse_with_options(case.source, &arena, options).unwrap_err();
      assert!(
        error.kind.is_syntax_error(),
        "{:?} ({proposals:?}): {error:?}",
        case.source
      );
    }
  }
}

/// 开启提案的 JavaScript 与 TypeScript 都报尚未支持。
#[test]
fn proposal_syntax_is_pending_when_enabled() {
  for case in cases() {
    for options in [
      options(Language::JavaScript, case.source_type, case.proposal),
      options(Language::TypeScript, case.source_type, Proposals::NONE),
    ] {
      let arena = Bump::new();
      let error = parse_with_options(case.source, &arena, options).unwrap_err();
      assert_eq!(
        (error.offset as usize, error.kind),
        (case.offset, ParseErrorKind::Unsupported(case.pending)),
        "{:?} ({options:?})",
        case.source
      );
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
    (
      "class C { accessor\n x; accessor = 1; }",
      SourceType::Script,
    ),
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
