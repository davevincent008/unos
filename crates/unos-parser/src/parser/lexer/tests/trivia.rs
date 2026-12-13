use super::super::{Lexer, TokenKind};
use crate::ast::Span;
use crate::parser::ParseErrorKind;

// ES2026 §12.2、§12.3、§12.4、§12.5：空白、行终止符、注释和 hashbang。
// https://262.ecma-international.org/17.0/#sec-ecmascript-language-lexical-grammar

#[test]
fn exact_whitespace_set() {
  // ES2026 §12.2 WhiteSpace：恰好是这些码点，U+0085、U+180E、U+200B 不在其中。
  let chars = [
    '\t', '\u{000B}', '\u{000C}', ' ', '\u{00A0}', '\u{1680}', '\u{202F}', '\u{205F}', '\u{3000}',
    '\u{FEFF}',
  ];

  for ch in chars.into_iter().chain('\u{2000}'..='\u{200A}') {
    let source = format!("{ch}x");
    let token = Lexer::new(&source).next().unwrap();

    assert_eq!(token.span, Span::new(ch.len_utf8(), source.len()));
    assert!(!token.line_break_before);
  }

  for ch in ['\u{0085}', '\u{180E}', '\u{200B}'] {
    let source = format!("{ch}x");
    let error = Lexer::new(&source).next().unwrap_err();

    assert_eq!(error.offset as usize, 0);
    assert_eq!(
      error.kind,
      ParseErrorKind::InvalidCharacter { character: ch }
    );
  }
}

#[test]
fn line_sequences_and_trivia_flags() {
  // ES2026 §12.3 LineTerminator（LF、CR、LS、PS）与 §12.3 LineTerminatorSequence（CRLF 是一个）。
  for newline in ["\n", "\r", "\r\n", "\u{2028}", "\u{2029}"] {
    let mut lexer = Lexer::new(newline);

    let eof = lexer.next().unwrap();
    assert_eq!(eof.kind, TokenKind::Eof);
    assert!(eof.line_break_before);
    assert_eq!(eof.span, Span::new(newline.len(), newline.len()));
    assert!(!lexer.next().unwrap().line_break_before);

    for gap in [
      newline.to_owned(),
      format!("//注释{newline}"),
      format!("/*前{newline}后*/"),
    ] {
      let source = format!("a{gap}b c");
      let mut lexer = Lexer::new(&source);

      assert!(!lexer.next().unwrap().line_break_before);

      let b = lexer.next().unwrap();
      assert!(b.line_break_before);
      assert_eq!(b.span, Span::new(1 + gap.len(), 2 + gap.len()));

      assert!(!lexer.next().unwrap().line_break_before);
      assert!(!lexer.next().unwrap().line_break_before);
    }
  }

  let mut lexer = Lexer::new("\r\nx");
  assert!(lexer.next().unwrap().line_break_before);

  let mut lexer = Lexer::new("a\r\n/*plain*/ //tail\u{2028} b");
  lexer.next().unwrap();
  assert!(lexer.next().unwrap().line_break_before);
}

#[test]
fn eof_keeps_trailing_line_break() {
  for (source, expected) in [
    ("a//尾注释", false),
    ("a//尾注释\n", true),
    ("a/*\u{2028}*/", true),
    (r"a/*\u2028*/", false),
    ("a/**/", false),
  ] {
    let mut lexer = Lexer::new(source);
    lexer.next().unwrap();

    let token = lexer.next().unwrap();
    assert_eq!(token.kind, TokenKind::Eof);
    assert_eq!(token.span, Span::new(source.len(), source.len()));
    assert_eq!(token.line_break_before, expected, "{source:?}");
  }
}

#[test]
fn comments_are_not_nested_and_do_not_consume_division() {
  let mut lexer = Lexer::new("/*a/*b*/c/2");

  for kind in [
    TokenKind::Ident,
    TokenKind::Slash,
    TokenKind::Number,
    TokenKind::Eof,
  ] {
    assert_eq!(lexer.next().unwrap().kind, kind);
  }

  // `//=` 和 `/*=*/` 是注释（ES2026 §12.4），不会被切成 `/=`。
  let mut lexer = Lexer::new("//=\n/=/*=*/b");
  for kind in [TokenKind::SlashEqual, TokenKind::Ident, TokenKind::Eof] {
    assert_eq!(lexer.next().unwrap().kind, kind);
  }

  for (source, offset) in [("/*", 0), ("/*未闭合", 0), ("/**", 0), ("\u{FEFF}/*", 3)] {
    let error = Lexer::new(source).next().unwrap_err();

    assert_eq!(error.offset as usize, offset);
    assert_eq!(error.kind, ParseErrorKind::UnterminatedBlockComment);
  }
}

#[test]
fn hashbang_requires_byte_zero() {
  // ES2026 §12.5 HashbangComment：只能出现在源码的第 0 个字节。
  for newline in ["\n", "\r", "\r\n", "\u{2028}", "\u{2029}"] {
    let source = format!("#!/usr/bin/env node{newline}变量");
    let token = Lexer::new(&source).next().unwrap();

    assert_eq!(token.kind, TokenKind::Ident);
    assert!(token.line_break_before);
    assert_eq!(token.span.end as usize, source.len());
  }

  for source in ["#!", "#!ignored"] {
    let token = Lexer::new(source).next().unwrap();
    assert_eq!(token.kind, TokenKind::Eof);
    assert!(!token.line_break_before);
  }

  for source in [" #!", "\u{FEFF}#!", "\n#!", "/**/#!", "#!first\n#!second"] {
    let error = Lexer::new(source).next().unwrap_err();

    assert_eq!(
      error.kind,
      ParseErrorKind::InvalidCharacter { character: '#' }
    );
    assert_eq!(error.offset as usize, source.rfind('#').unwrap());
  }
}

#[test]
fn string_contents_do_not_set_trivia_flags() {
  for source in ["'a\u{2028}b' x", "'a\u{2029}b' x", r"'a\nb' x"] {
    let mut lexer = Lexer::new(source);

    assert_eq!(lexer.next().unwrap().kind, TokenKind::String);
    assert!(!lexer.next().unwrap().line_break_before);
  }
}

// 字节级注释扫描只在 `E2` 字节上细看是否为 LS、PS：同样以 `E2` 开头的其他字符（如 U+2014 `—`、
// U+2027）不是行终止符（ES2026 §12.3）。
#[test]
fn comments_skip_e2_prefixed_non_terminators() {
  for gap in [
    "//—‧ x\n",
    "/*—‧*/",
    "/*—\u{2028}*/",
    "/*\u{2028}—*x**/",
    "//—\u{2029}",
    "/** a * b **/",
  ] {
    let source = format!("a{gap}b");
    let mut lexer = Lexer::new(&source);
    lexer.next().unwrap();
    let b = lexer.next().unwrap();
    assert_eq!(b.span, Span::new(1 + gap.len(), 2 + gap.len()), "{gap:?}");
    let expected = gap.contains(['\n', '\u{2028}', '\u{2029}']);
    assert_eq!(b.line_break_before, expected, "{gap:?}");
  }

  // 单行注释在 LS 处结束，`x` 在下一行
  let mut lexer = Lexer::new("//—\u{2028}x");
  let x = lexer.next().unwrap();
  assert_eq!(x.span, Span::new(8, 9));
  assert!(x.line_break_before);

  let error = Lexer::new("/*—*").next().unwrap_err();
  assert_eq!(
    (error.offset as usize, error.kind),
    (0, ParseErrorKind::UnterminatedBlockComment)
  );
}

#[test]
fn comment_grammar() {
  // ES2026 §12.4 Comment 的各产生式逐个一例：注释之后的 `b` 位置正确，说明注释恰好在 `*/` 或
  // 行终止符处结束。
  for comment in [
    // §12.4 MultiLineComment，MultiLineCommentChars 省略
    "/**/",
    // §12.4 MultiLineCommentChars 以 §12.4 MultiLineNotAsteriskChar 开头（含 `/`）
    "/* a / b */",
    // `*` 之后是 §12.4 PostAsteriskCommentChars，其中 §12.4 MultiLineNotForwardSlashOrAsteriskChar
    "/* a * b */",
    // PostAsteriskCommentChars : `*` PostAsteriskCommentChars（连续的 `*`）
    "/*** a ***/",
    // §12.4 SingleLineComment 的 §12.4 SingleLineCommentChars 由 §12.4 SingleLineCommentChar 组成
    "// a */ b\n",
    "//\n",
  ] {
    let source = format!("a{comment}b");
    let mut lexer = Lexer::new(&source);
    assert_eq!(lexer.next().unwrap().span, Span::new(0, 1), "{comment:?}");
    let b = lexer.next().unwrap();
    assert_eq!(
      (b.kind, b.span),
      (
        TokenKind::Ident,
        Span::new(1 + comment.len(), 2 + comment.len())
      ),
      "{comment:?}"
    );
    assert_eq!(
      b.line_break_before,
      comment.starts_with("//"),
      "{comment:?}"
    );
  }
}
