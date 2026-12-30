//! parser 驱动的重新扫描：正则字面量（ES2026 §12.9.5）与模板（§12.9.6）。
//!
//! 对应 TypeScript main `tsc/internal/scanner/scanner.go` 的 `ReScanSlashToken`、
//! `ReScanTemplateToken` 与 `scanTemplateAndSetTokenValue`。

use super::super::{Lexer, Rescan, Token, TokenKind};
use crate::ast::Span;
use crate::parser::ParseErrorKind;

/// 扫描 `source` 的第一个 token，再按 `goal` 重新扫描它。
fn rescan_first(source: &str, goal: Rescan) -> (Lexer<'_, '_>, Result<Token, crate::ParseError>) {
  let mut lexer = Lexer::new(source);
  let token = lexer.next().unwrap();
  let result = lexer.rescan(token, goal);
  (lexer, result)
}

#[test]
fn rescans_slash_as_regular_expression() {
  // ES2026 §12.9.5 RegularExpressionBody = RegularExpressionFirstChar §12.9.5 RegularExpressionChars;
  // each §12.9.5 RegularExpressionChar is a §12.9.5 RegularExpressionNonTerminator, a
  // §12.9.5 RegularExpressionBackslashSequence or a §12.9.5 RegularExpressionClass whose
  // §12.9.5 RegularExpressionClassChars (§12.9.5 RegularExpressionClassChar) may contain `/`;
  // §12.9.5 RegularExpressionFlags follow. A backslash escapes any non-terminator, including
  // `/` and `[`. `/=/` begins with the `/=` punctuator but `=` is RegularExpressionFirstChar.
  for (source, end) in [
    ("/a/", 3),
    ("/=/", 3),
    ("/[/]/g", 6),
    (r"/\//", 4),
    (r"/\[/]", 4),
    ("/[]]/", 5),
    ("/a/gimsuy;", 9),
    // Flags are IdentifierPartChar, including non-ASCII ones; their values are a parser check.
    ("/a/gé x", 6),
    // A backslash ends the flags: an escaped `g` is not a flag (IdentifierPartChar has no escapes).
    ("/a/g\\u0067", 4),
  ] {
    let (mut lexer, token) = rescan_first(source, Rescan::RegExp);
    let token = token.unwrap();
    assert_eq!(
      (token.kind, token.span),
      (TokenKind::RegExp, Span::new(0, end)),
      "{source:?}"
    );
    // Scanning resumes after the literal.
    let next = lexer.next().unwrap();
    assert!(next.span.start as usize >= end, "{source:?}");
  }
}

#[test]
fn rescanned_tokens_keep_the_preceding_line_break() {
  let mut lexer = Lexer::new("a\n/b/");
  lexer.next().unwrap();
  let slash = lexer.next().unwrap();
  let token = lexer.rescan(slash, Rescan::RegExp).unwrap();
  assert_eq!(token.span, Span::new(2, 5));
  assert!(token.line_break_before);
}

#[test]
fn rejects_unterminated_regular_expressions() {
  // ES2026 §12.9.5: RegularExpressionNonTerminator excludes LF, CR, LS and PS, and an unclosed
  // class swallows the slash (tsc TS1161 Unterminated regular expression literal).
  for source in [
    "/a",
    "/a\n/",
    "/a\r/",
    "/a\u{2028}/",
    "/a\u{2029}/",
    "/[/",
    r"/a\",
    "/a\\\n/",
  ] {
    let (_, result) = rescan_first(source, Rescan::RegExp);
    let error = result.unwrap_err();
    assert_eq!(
      (error.offset, error.kind),
      (0, ParseErrorKind::UnterminatedRegExp),
      "{source:?}"
    );
  }
}

#[test]
fn splits_templates_at_substitutions() {
  use TokenKind::{
    Ident, NoSubstitutionTemplate, RBrace, TemplateHead, TemplateMiddle, TemplateTail,
  };
  // ES2026 §12.9.6: `${` opens a substitution, `$` alone and `{` alone are template characters, and
  // an escaped `` ` `` or `$` does not end the span. §12.9.6 Template is §12.9.6 NoSubstitutionTemplate
  // or §12.9.6 TemplateHead; the parser rescans `}` as a §12.9.6 TemplateSubstitutionTail, that is
  // §12.9.6 TemplateMiddle or §12.9.6 TemplateTail.
  for (source, kind, end) in [
    ("``", NoSubstitutionTemplate, 2),
    ("`a$b{c}`", NoSubstitutionTemplate, 8),
    (r"`\``", NoSubstitutionTemplate, 4),
    (r"`\${a}`", NoSubstitutionTemplate, 7),
    ("`$${", TemplateHead, 4),
    ("`${", TemplateHead, 3),
  ] {
    let token = Lexer::new(source).next().unwrap();
    assert_eq!(
      (token.kind, token.span),
      (kind, Span::new(0, end)),
      "{source:?}"
    );
  }

  // The lexer returns `}` after the substitution; the parser rescans it as the continuation.
  let source = "`a${b}c${d}e`";
  let mut lexer = Lexer::new(source);
  let head = lexer.next().unwrap();
  assert_eq!((head.kind, head.span), (TemplateHead, Span::new(0, 4)));
  assert_eq!(lexer.next().unwrap().kind, Ident);
  let brace = lexer.next().unwrap();
  assert_eq!(brace.kind, RBrace);
  let middle = lexer.rescan(brace, Rescan::TemplateContinuation).unwrap();
  assert_eq!(
    (middle.kind, middle.span),
    (TemplateMiddle, Span::new(5, 9))
  );
  assert_eq!(lexer.next().unwrap().kind, Ident);
  let brace = lexer.next().unwrap();
  let tail = lexer.rescan(brace, Rescan::TemplateContinuation).unwrap();
  assert_eq!((tail.kind, tail.span), (TemplateTail, Span::new(10, 13)));
  assert_eq!(lexer.next().unwrap().kind, TokenKind::Eof);
}

#[test]
fn template_tokens_flag_escapes_and_carriage_returns() {
  // `contains_escape` tells the parser that the cooked or raw value differs from the source text.
  for (source, flagged) in [
    ("`plain\n`", false),
    ("`a\\nb`", true),
    ("`a\rb`", true),
    // NotEscapeSequence is lexically valid; whether it is an error depends on the tag.
    ("`\\unicode`", true),
    ("`\\01`", true),
  ] {
    let token = Lexer::new(source).next().unwrap();
    assert_eq!(token.contains_escape, flagged, "{source:?}");
  }
}

#[test]
fn rejects_unterminated_templates() {
  // tsc TS1160 Unterminated template literal; the diagnostic points at the opening delimiter.
  for source in ["`", "`abc", "`a\\`", "`a\\", "`$"] {
    let error = Lexer::new(source).next().unwrap_err();
    assert_eq!(
      (error.offset, error.kind),
      (0, ParseErrorKind::UnterminatedTemplate),
      "{source:?}"
    );
  }
  let mut lexer = Lexer::new("`${a} b");
  lexer.next().unwrap();
  lexer.next().unwrap();
  let brace = lexer.next().unwrap();
  let error = lexer
    .rescan(brace, Rescan::TemplateContinuation)
    .unwrap_err();
  assert_eq!(
    (error.offset, error.kind),
    (4, ParseErrorKind::UnterminatedTemplate)
  );
}
