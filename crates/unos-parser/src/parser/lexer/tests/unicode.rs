use super::super::{Lexer, TokenKind};
use crate::ast::Span;
use crate::parser::ParseErrorKind;

// ES2026 §12.7、§12.9.3：名称规则和数字后的词法边界。
// https://262.ecma-international.org/17.0/#sec-names-and-keywords

#[test]
fn unicode_names_and_token_boundaries() {
  for raw in [
    "变量",
    "𐐀",
    "a\u{0301}",
    "a\u{200C}",
    "a\u{200D}",
    "\u{309B}",
    "\u{309C}",
    "a\u{30FB}",
    "a\u{FF65}",
    "$_0",
    r"\u53D8\u91CF",
    r"\u{10400}",
    r"a\u0030",
    r"a\u200C",
    r"\u0024\u005F",
    r"\u{000000000061}",
    "if变量",
    "null𐐀",
  ] {
    let source = format!("{raw}+");
    let mut lexer = Lexer::new(&source);
    let token = lexer.next().unwrap();

    assert_eq!(token.kind, TokenKind::Ident, "{raw:?}");
    assert_eq!(token.span, Span::new(0, raw.len()));
    assert_eq!(token.contains_escape, raw.contains('\\'));
    assert_eq!(lexer.next().unwrap().kind, TokenKind::Plus);
  }

  for (raw, kind) in [
    ("if", TokenKind::If),
    ("await", TokenKind::Await),
    ("yield", TokenKind::Yield),
  ] {
    assert_eq!(Lexer::new(raw).next().unwrap().kind, kind);
  }

  for raw in [r"\u0069f", r"\u0076ar", "async", "let", "static"] {
    assert_eq!(Lexer::new(raw).next().unwrap().kind, TokenKind::Ident);
  }
}

#[test]
fn invalid_escapes_and_positions() {
  for (raw, offset, kind) in [
    (
      r"\u0030x",
      0,
      ParseErrorKind::InvalidIdentifierStart { character: '0' },
    ),
    (
      r"\u0301",
      0,
      ParseErrorKind::InvalidIdentifierStart {
        character: '\u{0301}',
      },
    ),
    (
      r"\u200C",
      0,
      ParseErrorKind::InvalidIdentifierStart {
        character: '\u{200C}',
      },
    ),
    (
      r"a\u0020",
      1,
      ParseErrorKind::InvalidIdentifierPart { character: ' ' },
    ),
    (
      r"变量\u002D",
      6,
      ParseErrorKind::InvalidIdentifierPart { character: '-' },
    ),
    (r"\u{}", 0, ParseErrorKind::InvalidBracedUnicodeEscape),
    (r"\u{61", 0, ParseErrorKind::InvalidBracedUnicodeEscape),
    (r"\u{G}", 0, ParseErrorKind::InvalidBracedUnicodeEscape),
    (
      r"\u{10FFFF}",
      0,
      ParseErrorKind::InvalidIdentifierStart {
        character: '\u{10FFFF}',
      },
    ),
    (r"\u{110000}", 0, ParseErrorKind::InvalidIdentifierCodePoint),
    (
      r"\u{FFFFFFFFFFFFFFFF}",
      0,
      ParseErrorKind::InvalidIdentifierCodePoint,
    ),
    (r"\uD800", 0, ParseErrorKind::InvalidIdentifierCodePoint),
    (r"\u{DFFF}", 0, ParseErrorKind::InvalidIdentifierCodePoint),
    (
      r"\uD801\uDC00",
      0,
      ParseErrorKind::InvalidIdentifierCodePoint,
    ),
    (r"\u00中", 2, ParseErrorKind::InvalidFourDigitUnicodeEscape),
  ] {
    let error = Lexer::new(raw).next().unwrap_err();
    assert_eq!((error.offset, error.kind), (offset, kind), "{raw:?}");
  }

  for ch in ['\u{0301}', '\u{200C}', '😀'] {
    let source = ch.to_string();

    assert_eq!(
      Lexer::new(&source).next().unwrap_err().kind,
      ParseErrorKind::InvalidCharacter { character: ch }
    );
  }
}

#[test]
fn numeric_suffix_checks_unicode_start() {
  for source in ["123变量", "123𐐀", r"123\u{61}"] {
    let error = Lexer::new(source).next().unwrap_err();

    assert_eq!(error.offset, 3);
    assert_eq!(
      error.kind,
      ParseErrorKind::IdentifierStartAfterNumericLiteral
    );
  }
}
