//! 正则字面量（ES2026 §12.9.5、§13.2.7）。
//!
//! 表达式开头的 `/`、`/=` 由 parser 重新扫描（ES2026 §12 InputElementRegExp），对应 TypeScript
//! main `tsc/internal/parser/parser.go` 的 `parsePrimaryExpression` 调用 `reScanSlashToken`。flags 的
//! 检查对应 `tsc/internal/scanner/scanner.go` 的 `ReScanSlashToken`（TS1499、TS1500、TS1502），两种
//! 模式接受与拒绝的输入相同。pattern 语法（§22.2.1）的用例见 `regexp_pattern.rs`。

use crate::ast::{Ast, NodeData, NodeId, RegExpFlags, Span};
use crate::{Language, ParseError, ParseErrorKind, ParseOptions, parse_with_options};
use bumpalo::Bump;

fn parse_both(source: &str, check: impl Fn(Result<Ast<'_, '_>, ParseError>)) {
  for language in [Language::JavaScript, Language::TypeScript] {
    let arena = Bump::new();
    let options = ParseOptions {
      language,
      ..ParseOptions::default()
    };
    check(parse_with_options(source, &arena, options));
  }
}

fn statements(ast: &Ast<'_, '_>) -> Vec<NodeId> {
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    panic!("program expected");
  };
  ast.children(statements).to_vec()
}

/// 唯一的 RegExpLiteral：pattern 文本、flags 与 span。
fn only_regexp(ast: &Ast<'_, '_>) -> (String, RegExpFlags, Span) {
  let mut found = regexps(ast);
  let regexp = found.next().expect("a regular expression literal");
  assert!(
    found.next().is_none(),
    "more than one regular expression literal"
  );
  regexp
}

/// 全部 RegExpLiteral，按节点顺序。
fn regexps<'a>(ast: &'a Ast<'_, '_>) -> impl Iterator<Item = (String, RegExpFlags, Span)> + 'a {
  ast
    .node_data()
    .iter()
    .zip(ast.node_spans())
    .filter_map(|(&data, &span)| match data {
      NodeData::RegExpLiteral { pattern, flags } => {
        Some((ast.text(pattern).to_owned(), flags, span))
      }
      _ => None,
    })
}

#[test]
fn regular_expression_literals() {
  use RegExpFlags as F;
  for (source, pattern, flags, start, end) in [
    ("var a = /ab+c/;", "ab+c", F::NONE, 8, 14),
    (
      "var a = /ab+c/gi;",
      "ab+c",
      F::GLOBAL.with(F::IGNORE_CASE),
      8,
      16,
    ),
    (
      "var a = /x/dgimsy;",
      "x",
      F::HAS_INDICES
        .with(F::GLOBAL)
        .with(F::IGNORE_CASE)
        .with(F::MULTILINE)
        .with(F::DOT_ALL)
        .with(F::STICKY),
      8,
      17,
    ),
    ("var a = /x/v;", "x", F::UNICODE_SETS, 8, 12),
    // ES2026 §12.9.5: RegularExpressionFirstChar may be `=`; `/` inside a class does not close.
    ("var a = /=/;", "=", F::NONE, 8, 11),
    ("var a = /[/]/u;", "[/]", F::UNICODE, 8, 14),
    (r"var a = /\//;", r"\/", F::NONE, 8, 12),
  ] {
    parse_both(source, |ast| {
      let ast = ast.unwrap();
      assert_eq!(
        only_regexp(&ast),
        (pattern.to_owned(), flags, Span::new(start, end)),
        "{source:?}"
      );
    });
  }
}

#[test]
fn slash_is_division_after_an_operand() {
  // ES2026 §12: InputElementDiv applies where a division may follow, InputElementRegExp where an
  // expression starts. The parser rescans only at expression starts.
  for source in [
    "var a = b / c / d;",
    "var a = b\n/c/g;",
    "var a = (b) / 2 / c;",
    "a /= 2;",
  ] {
    parse_both(source, |ast| {
      let ast = ast.unwrap();
      assert_eq!(regexps(&ast).count(), 0, "{source:?}");
    });
  }
  // After a binary `/` and at statement starts, `/` begins a regular expression.
  for (source, pattern) in [
    ("var a = b / /=/;", "="),
    ("if (x) /re/.test(y);", "re"),
    ("{}\n/re/g;", "re"),
    ("x = y => /re/;", "re"),
    ("function* g() { yield /re/; }", "re"),
  ] {
    parse_both(source, |ast| {
      let ast = ast.unwrap();
      assert_eq!(only_regexp(&ast).0, pattern, "{source:?}");
    });
  }
  parse_both("{}\n/re/g;", |ast| {
    let ast = ast.unwrap();
    assert_eq!(statements(&ast).len(), 2);
  });
}

#[test]
fn rejects_invalid_flags() {
  // ES2026 §13.2.7.1 EE#1 via IsValidRegularExpressionLiteral (§13.2.7.2): flags are
  // distinct members of `dgimsuvy`, and `u` and `v` exclude each other. The offset is the
  // offending flag, checked in the order of tsc's ReScanSlashToken.
  for (source, flag, kind) in [
    (
      "var a = /x/a;",
      "a",
      ParseErrorKind::InvalidRegExpFlag { flag: 'a' },
    ),
    (
      "var a = /x/G;",
      "G",
      ParseErrorKind::InvalidRegExpFlag { flag: 'G' },
    ),
    (
      "var a = /x/gé;",
      "é",
      ParseErrorKind::InvalidRegExpFlag { flag: 'é' },
    ),
    (
      "var a = /x/g1;",
      "1",
      ParseErrorKind::InvalidRegExpFlag { flag: '1' },
    ),
    (
      "var a = /x/gig;",
      "g;",
      ParseErrorKind::DuplicateRegExpFlag { flag: 'g' },
    ),
    (
      "var a = /x/uv;",
      "v",
      ParseErrorKind::ConflictingRegExpFlags,
    ),
    (
      "var a = /x/vgu;",
      "u",
      ParseErrorKind::ConflictingRegExpFlags,
    ),
  ] {
    let offset = source.rfind(flag).unwrap();
    parse_both(source, |ast| {
      let error = ast.unwrap_err();
      assert_eq!(
        (error.offset as usize, &error.kind),
        (offset, &kind),
        "{source:?}"
      );
      assert!(error.kind.is_syntax_error());
    });
  }
  // IdentifierPartChar has no escapes: `\u{67}` after the flags is a separate identifier token.
  parse_both(r"var a = /x/\u{67};", |ast| {
    let error = ast.unwrap_err();
    assert_eq!(error.offset as usize, 11);
  });
}

#[test]
fn rejects_unterminated_regular_expressions() {
  // ES2026 §12.9.5; tsc TS1161 Unterminated regular expression literal, at the opening `/`.
  for source in [
    "var a = /x",
    "var a = /x\n/;",
    "var a = /[/;",
    "var a = /x\\",
  ] {
    parse_both(source, |ast| {
      let error = ast.unwrap_err();
      assert_eq!(
        (error.offset as usize, error.kind),
        (8, ParseErrorKind::UnterminatedRegExp),
        "{source:?}"
      );
    });
  }
}

#[test]
fn lexical_goal_follows_the_syntactic_context() {
  // ES2026 §12：lexer 的目标符号由语法位置决定（parser 驱动重新扫描）。每行给出正则字面量的个数。
  for (source, regexps) in [
    // §12 InputElementHashbangOrRegExp：Script 或 Module 的开头可以是 hashbang 或正则。
    ("/a/.test(b);", 1),
    ("#!x\n/a/.test(b);", 1),
    // §12 InputElementDiv：表达式之后的 `/` 是除号。
    ("a / b / c;", 0),
    // §12 InputElementRegExpOrTemplateTail：替换的开头可以是正则，`}` 之后是模板续段。
    ("`${/a/}`;", 1),
    // §12 InputElementTemplateTail：替换中表达式之后的 `/` 是除号，`}` 之后是模板续段，其中的
    // `/c/` 是模板文本。
    ("`${a /b}/c/`;", 0),
  ] {
    for source_type in [crate::SourceType::Script, crate::SourceType::Module] {
      let options = ParseOptions {
        language: Language::JavaScript,
        source_type,
        ..ParseOptions::default()
      };
      let arena = Bump::new();
      let ast = parse_with_options(source, &arena, options)
        .unwrap_or_else(|error| panic!("{source:?}: {error}"));
      let count = ast
        .node_data()
        .iter()
        .filter(|data| matches!(data, NodeData::RegExpLiteral { .. }))
        .count();
      assert_eq!(count, regexps, "{source:?} {source_type:?}");
    }
  }
}
