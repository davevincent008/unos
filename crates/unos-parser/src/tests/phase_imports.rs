//! phase import：`import source x from …`、`import defer * as ns from …` 与 `import.source(…)`、
//! `import.defer(…)`（提案 source-phase-imports、import-defer）。
//!
//! JavaScript 按 <https://github.com/tc39/ecma262/pull/3492>（`6c0c92d9c418de619ee31920cd619cc944dffbb5`，
//! 提案仓库的 spec.emu 已过时，缺少第二个实参与 WithClause）和
//! <https://github.com/tc39/proposal-defer-import-eval> 的 spec.emu（核对 2026-12-17 的内容）中
//! ImportDeclaration 与 ImportCall 的产生式。TypeScript 按 tsc main
//! （`b7dbe4cb744bcc727f304952257b598c750c3970`）的 `tsc/internal/parser/parser.go`
//! `parseImportDeclarationOrImportEqualsDeclaration`、`shouldParseImportPhaseModifier`、
//! `parseImportMetaPropertyName`，`tsc/internal/checker/grammarchecks.go` `checkGrammarImportClause`、
//! `checkGrammarMetaProperty`、`checkGrammarImportCallExpression`，以及 `tsc/testdata` 中的基线
//! `sourcePhaseImports`、`dynamicImportDefer*`、`importDefer*`。只在 `module` 选项早于 esnext 时报告的
//! 诊断（TS18060 等）按 tsc 7 的默认选项不报。

use super::module_declarations::statement_shapes;
use super::{Binding, binding};
use crate::ast::NodeData;
use crate::parser::ContextualKeyword;
use crate::semantic::{self, AnalyzeOptions};
use crate::{
  Language, ParseErrorKind, ParseOptions, Proposals, SourceType, TokenKind, parse_with_options,
  syntax,
};
use bumpalo::Bump;

const BOTH: [Language; 2] = [Language::JavaScript, Language::TypeScript];

/// JavaScript 只开启两个 phase import 提案；TypeScript 不看开关。
fn options(language: Language, source_type: SourceType) -> ParseOptions {
  let options = ParseOptions::default()
    .with_language(language)
    .with_source_type(source_type);
  match language {
    Language::JavaScript | Language::Jsx => {
      options.with_proposals(Proposals::SOURCE_PHASE_IMPORTS.union(Proposals::IMPORT_DEFER))
    }
    Language::TypeScript | Language::TypeScriptDeclaration | Language::Tsx => options,
  }
}

fn script(language: Language) -> ParseOptions {
  options(language, SourceType::Script)
}

fn module(language: Language) -> ParseOptions {
  options(language, SourceType::Module)
}

/// 两种语言的 Module 中都得到 `expected`。
#[track_caller]
fn assert_shapes(source: &str, expected: &[&str]) {
  for language in BOTH {
    assert_eq!(
      statement_shapes(source, module(language)),
      expected,
      "{language:?} {source:?}"
    );
  }
}

#[track_caller]
fn assert_error(source: &str, options: ParseOptions, offset: usize, kind: ParseErrorKind) {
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

fn unexpected(expected: TokenKind, found: TokenKind) -> ParseErrorKind {
  ParseErrorKind::UnexpectedToken { expected, found }
}

fn expected_from(found: TokenKind) -> ParseErrorKind {
  ParseErrorKind::ExpectedKeyword {
    keyword: ContextualKeyword::From,
    found,
  }
}

#[test]
fn phase_declarations() {
  assert_shapes(
    "import source x from 'm';",
    &["(import source [(default x)] \"m\")"],
  );
  assert_shapes(
    "import defer * as ns from 'm';",
    &["(import defer [(* ns)] \"m\")"],
  );
  assert_shapes(
    "import source x from 'm' with { type: 'webassembly' };",
    &["(import source [(default x)] \"m\" {type: \"webassembly\"})"],
  );
  assert_shapes(
    "import defer * as ns from 'm' with {};",
    &["(import defer [(* ns)] \"m\" {})"],
  );
  // 各 token 之间都可以换行，末尾适用 ASI。
  assert_shapes(
    "import\nsource\nx\nfrom\n'm'\nimport\ndefer\n*\nas\nns\nfrom\n'n'",
    &[
      "(import source [(default x)] \"m\")",
      "(import defer [(* ns)] \"n\")",
    ],
  );
}

#[test]
fn phase_words_as_binding_names() {
  // `source`、`defer` 后接 FromClause 或 `,` 时是默认导入名，否则是修饰符。
  assert_shapes(
    "import source from 'm';",
    &["(import [(default source)] \"m\")"],
  );
  assert_shapes(
    "import source, { a } from 'm';",
    &["(import [(default source) (a)] \"m\")"],
  );
  assert_shapes(
    "import defer, * as ns from 'm';",
    &["(import [(default defer) (* ns)] \"m\")"],
  );
  assert_shapes(
    "import source from from 'm';",
    &["(import source [(default from)] \"m\")"],
  );
  assert_shapes(
    "import source source from 'm';",
    &["(import source [(default source)] \"m\")"],
  );
  assert_shapes(
    "import source defer from 'm';",
    &["(import source [(default defer)] \"m\")"],
  );
  assert_shapes(
    "import source type from 'm';",
    &["(import source [(default type)] \"m\")"],
  );
  // 转义的拼写只能是绑定名（§5.1.5；tsc 的 `currentImportPhaseModifier` 比较源码拼写）。
  for language in BOTH {
    let arena = Bump::new();
    let source = "import s\\u006furce from 'm';";
    assert!(parse_with_options(source, &arena, module(language)).is_ok());
    assert_error(
      "import s\\u006furce x from 'm';",
      module(language),
      19,
      expected_from(TokenKind::Ident),
    );
    assert_error(
      "import d\\u0065fer * as ns from 'm';",
      module(language),
      18,
      expected_from(TokenKind::Star),
    );
  }
}

#[test]
fn phase_declaration_errors() {
  for language in BOTH {
    let module = module(language);
    // `source` 只接一个 ImportedBinding（tsc 的 TS18111、TS18112）。
    for (source, offset, kind) in [
      (
        "import source 'm';",
        14,
        unexpected(TokenKind::Ident, TokenKind::String),
      ),
      (
        "import source * as ns from 'm';",
        14,
        unexpected(TokenKind::Ident, TokenKind::Star),
      ),
      (
        "import source { a } from 'm';",
        14,
        unexpected(TokenKind::Ident, TokenKind::LBrace),
      ),
      (
        "import source x, { a } from 'm';",
        15,
        expected_from(TokenKind::Comma),
      ),
      // `defer` 只接 NameSpaceImport（tsc 的 TS18058、TS18059、TS18117）。
      (
        "import defer 'm';",
        13,
        unexpected(TokenKind::Star, TokenKind::String),
      ),
      (
        "import defer x from 'm';",
        13,
        unexpected(TokenKind::Star, TokenKind::Ident),
      ),
      (
        "import defer from from 'm';",
        13,
        unexpected(TokenKind::Star, TokenKind::Ident),
      ),
      (
        "import defer { a } from 'm';",
        13,
        unexpected(TokenKind::Star, TokenKind::LBrace),
      ),
      (
        "import defer x, * as ns from 'm';",
        13,
        unexpected(TokenKind::Star, TokenKind::Ident),
      ),
      // 修饰符只能紧跟 `import`。
      (
        "import x, defer * as ns from 'm';",
        10,
        unexpected(TokenKind::LBrace, TokenKind::Ident),
      ),
    ] {
      assert_error(source, module, offset, kind);
    }
    // ExportDeclaration 没有阶段修饰符。
    for source in [
      "export defer * as ns from 'm';",
      "export source x from 'm';",
      "import source x = a;",
    ] {
      let arena = Bump::new();
      let error = parse_with_options(source, &arena, module).unwrap_err();
      assert!(error.kind.is_syntax_error(), "{source:?}: {error:?}");
    }
    assert_error(
      "{ import source x from 'm'; }",
      module,
      2,
      ParseErrorKind::ModuleDeclarationNotAtTopLevel,
    );
  }
  // 声明只在 Module 中；TypeScript 把这样的文件当作模块。
  for source in ["import source x from 'm';", "import defer * as x from 'm';"] {
    assert_error(
      source,
      script(Language::JavaScript),
      0,
      ParseErrorKind::ModuleDeclarationOutsideModule,
    );
    assert_eq!(
      statement_shapes(source, script(Language::TypeScript)).len(),
      1
    );
  }
}

#[test]
fn phase_bindings_are_lexical_declarations() {
  // §16.2.2 BoundNames 取自 ImportedBinding 与 NameSpaceImport，与其他声明的重名照常报告。
  for source in [
    "import source x from 'm'; let x;",
    "import defer * as x from 'm'; let x;",
  ] {
    assert_error(
      source,
      module(Language::JavaScript),
      source.rfind('x').unwrap(),
      ParseErrorKind::Redeclaration,
    );
  }
  for (source, start) in [
    ("import source x from 'm'; x;", 14),
    ("import defer * as x from 'm'; x;", 18),
  ] {
    for language in BOTH {
      let arena = Bump::new();
      let tree = syntax::parse(source, &arena, module(language)).unwrap();
      let model = semantic::analyze(&tree, AnalyzeOptions { check: true }).unwrap();
      let ast = tree.ast();
      let find = |offset: usize| {
        let mut names = model.names().iter();
        names
          .find(|name| ast.span(name.node).start as usize == offset)
          .unwrap()
      };
      assert!(matches!(
        ast.data(find(start).node),
        NodeData::Identifier { .. }
      ));
      assert_eq!(
        binding(&model, find(source.rfind('x').unwrap())),
        Binding::Declaration(find(start).node),
        "{source:?}"
      );
    }
  }
}

#[test]
fn phase_calls() {
  for (phase, source_type) in [
    ("source", SourceType::Script),
    ("source", SourceType::Module),
    ("defer", SourceType::Script),
    ("defer", SourceType::Module),
  ] {
    for language in BOTH {
      for (arguments, expected) in [
        ("('m')", "(import.PHASE \"m\")"),
        ("('m',)", "(import.PHASE \"m\")"),
        ("('m', o)", "(import.PHASE \"m\" o)"),
        ("('m', o,)", "(import.PHASE \"m\" o)"),
        ("(a in b)", "(import.PHASE (in a b))"),
        ("(a).then(f)", "(call (. (import.PHASE a) then) f)"),
        ("(a)?.b", "(chain (?. (import.PHASE a) b))"),
      ] {
        // 语句开头的 `import.` 走表达式语句，不是声明。
        let source = format!("import.{phase}{arguments};");
        assert_eq!(
          statement_shapes(&source, options(language, source_type)),
          [expected.replace("PHASE", phase)],
          "{language:?} {source:?}"
        );
      }
    }
  }
  // `for` 头部的 `[~In]` 不影响实参；`import` 与 `.`、阶段名、`(` 之间可以换行。
  for language in BOTH {
    assert_eq!(
      statement_shapes("import\n.\nsource\n('m')", script(language)),
      ["(import.source \"m\")"]
    );
    let arena = Bump::new();
    let source = "for (import.defer(a in b);;) ;";
    assert!(parse_with_options(source, &arena, script(language)).is_ok());
  }
}

#[test]
fn phase_call_errors() {
  for language in BOTH {
    let module = module(language);
    for (source, offset, kind) in [
      ("import.defer();", 13, ParseErrorKind::ExpectedExpression),
      ("import.source();", 14, ParseErrorKind::ExpectedExpression),
      (
        "import.defer(...a);",
        13,
        ParseErrorKind::ExpectedExpression,
      ),
      (
        "import.source(a, b, c);",
        20,
        unexpected(TokenKind::RParen, TokenKind::Ident),
      ),
      // 基线 `dynamicImportDeferInvalidStandalone`：阶段名之后必须直接是 `(`。
      (
        "import.defer;",
        12,
        unexpected(TokenKind::LParen, TokenKind::Semi),
      ),
      (
        "(import.defer)('a');",
        13,
        unexpected(TokenKind::LParen, TokenKind::RParen),
      ),
      (
        "import.source.x;",
        13,
        unexpected(TokenKind::LParen, TokenKind::Dot),
      ),
      (
        "import.source`a`;",
        13,
        unexpected(TokenKind::LParen, TokenKind::NoSubstitutionTemplate),
      ),
      (
        "import.source?.('m');",
        13,
        unexpected(TokenKind::LParen, TokenKind::QuestionDot),
      ),
      // tsc 的 TS1326。
      (
        "import.defer<T>('m');",
        12,
        unexpected(TokenKind::LParen, TokenKind::Less),
      ),
      // tsc 的 TS1260（基线 `sourcePhaseImports`）。
      (
        "import.d\\u0065fer('m');",
        7,
        ParseErrorKind::InvalidImportMeta,
      ),
      (
        "import.s\\u006furce('m');",
        7,
        ParseErrorKind::InvalidImportMeta,
      ),
      (
        "import.evaluation('m');",
        7,
        ParseErrorKind::InvalidImportMeta,
      ),
    ] {
      assert_error(source, module, offset, kind);
    }
  }
  // ImportCall 不是 MemberExpression，不能作 `new` 的 callee；tsc 在 `import` 处报错。
  assert_error(
    "new import.source('m');",
    module(Language::JavaScript),
    11,
    ParseErrorKind::InvalidImportMeta,
  );
  assert_error(
    "new import.source('m');",
    module(Language::TypeScript),
    4,
    ParseErrorKind::ReservedWordAsIdentifier,
  );
  // AssignmentTargetType 是 invalid。
  assert_error(
    "import.defer('m') = 1;",
    module(Language::JavaScript),
    0,
    ParseErrorKind::InvalidAssignmentTarget,
  );
}

/// 提案文法没有可选的 ImportCall，JavaScript 拒绝。grammarchecks.go `checkGrammarImportCallExpression`
/// 只对 `import.source?.(…)` 报 TS18114，`checkGrammarMetaProperty` 只要求阶段名是调用的 callee，
/// TypeScript 因此接受 `import.defer?.(…)`。预期与 TypeScript 7.1.2 的 `tsc` 输出逐条核对。
#[test]
fn optional_defer_calls() {
  let ts = Language::TypeScript;
  for (source, expected) in [
    ("import.defer?.('m');", "(chain (import.defer?. \"m\"))"),
    (
      "import.defer?.('m', o,);",
      "(chain (import.defer?. \"m\" o))",
    ),
    (
      "import.defer?.('m').a;",
      "(chain (. (import.defer?. \"m\") a))",
    ),
    (
      "import.defer?.('m')?.a(1);",
      "(chain (call (?. (import.defer?. \"m\") a) 1))",
    ),
    (
      "(import.defer?.('m')).a;",
      "(. (group (chain (import.defer?. \"m\"))) a)",
    ),
    ("import.defer\n?.\n('m');", "(chain (import.defer?. \"m\"))"),
  ] {
    for options in [script(ts), module(ts)] {
      assert_eq!(statement_shapes(source, options), [expected], "{source:?}");
    }
    let arena = Bump::new();
    let error = parse_with_options(source, &arena, module(Language::JavaScript)).unwrap_err();
    assert_eq!(
      (error.offset as usize, error.kind),
      (
        source.find("?.").unwrap(),
        unexpected(TokenKind::LParen, TokenKind::QuestionDot)
      ),
      "{source:?}"
    );
  }
  for (source, offset, kind) in [
    // TS18114
    (
      "import.source?.('m');",
      13,
      unexpected(TokenKind::LParen, TokenKind::QuestionDot),
    ),
    // TS1326
    (
      "import.defer?.<T>('m');",
      12,
      unexpected(TokenKind::LParen, TokenKind::QuestionDot),
    ),
    // `checkGrammarMetaProperty` 的 TS1005
    (
      "import.defer?.a;",
      12,
      unexpected(TokenKind::LParen, TokenKind::QuestionDot),
    ),
    // TS1450、TS1325
    ("import.defer?.();", 15, ParseErrorKind::ExpectedExpression),
    (
      "import.defer?.(...a);",
      15,
      ParseErrorKind::ExpectedExpression,
    ),
    // TS1358
    (
      "import.defer?.('m')`x`;",
      19,
      ParseErrorKind::OptionalChainTemplate,
    ),
    (
      "new import.defer?.('m');",
      4,
      ParseErrorKind::ReservedWordAsIdentifier,
    ),
  ] {
    assert_error(source, module(ts), offset, kind);
  }
}
