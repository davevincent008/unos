use super::{Lexer, TokenKind};
use crate::ast::Span;
use crate::parser::{ParseErrorKind, UnsupportedSyntax};

mod pending_support;
mod trivia;
mod unicode;

type TokenExpectation = (TokenKind, usize, usize);
type LexerCase<'a> = (&'a str, &'a [TokenExpectation]);

#[test]
fn lexes_colon_and_keeps_typescript_words_contextual() {
  let mut lexer = Lexer::new("interface: string number boolean");
  for (kind, start, end) in [
    (TokenKind::Ident, 0, 9),
    (TokenKind::Colon, 9, 10),
    (TokenKind::Ident, 11, 17),
    (TokenKind::Ident, 18, 24),
    (TokenKind::Ident, 25, 32),
  ] {
    let token = lexer.next().unwrap();
    assert_eq!((token.kind, token.span), (kind, Span::new(start, end)));
  }
}

#[test]
fn lexes_decimal_integer_tokens() {
  use TokenKind::{Number, Plus};

  let cases: [LexerCase<'_>; 3] = [
    ("0", &[(Number, 0, 1)]),
    ("42", &[(Number, 0, 2)]),
    ("123+4", &[(Number, 0, 3), (Plus, 3, 4), (Number, 4, 5)]),
  ];

  for (source, expected) in cases {
    let mut lexer = Lexer::new(source);
    for &(kind, start, end) in expected {
      let token = lexer.next().unwrap();
      assert_eq!(
        (token.kind, token.span),
        (kind, Span::new(start, end)),
        "{source:?}"
      );
    }

    let eof = lexer.next().unwrap();
    assert_eq!(eof.kind, TokenKind::Eof, "{source:?}");
    assert_eq!(
      eof.span,
      Span::new(source.len(), source.len()),
      "{source:?}"
    );
  }
}

#[test]
fn rejects_identifier_after_decimal_integer() {
  // ES2026 §12.9.3: the SourceCharacter immediately following a NumericLiteral must not be
  // an IdentifierStart. None of these suffixes can continue a numeric literal.
  for source in [
    "123abc",
    "123A",
    "123Z",
    "123z",
    "123$",
    "123x",
    "10b",
    r"123\u0061",
  ] {
    let error = Lexer::new(source).next().unwrap_err();
    assert_eq!(
      error.offset,
      source.len() - source.trim_start_matches(char::is_numeric).len(),
      "{source:?}"
    );
    assert_eq!(
      error.kind,
      ParseErrorKind::IdentifierStartAfterNumericLiteral,
      "{source:?}"
    );
  }
}

#[test]
fn reports_other_numeric_literal_forms_as_unsupported() {
  // ES2026 §12.9.3: BigInt suffixes, exponents, numeric separators and radix prefixes after a
  // lone `0` may form valid literals. `123_` is invalid, but `_` may start a separator.
  for (source, offset) in [
    ("123n", 3),
    ("0n", 1),
    ("1e5", 1),
    ("1E5", 1),
    ("1_000", 1),
    ("123_", 3),
    ("0x1F", 1),
    ("0X1F", 1),
    ("0o17", 1),
    ("0O17", 1),
    ("0b10", 1),
    ("0B10", 1),
  ] {
    let error = Lexer::new(source).next().unwrap_err();
    assert_eq!(
      (error.offset, error.kind),
      (
        offset,
        ParseErrorKind::Unsupported(UnsupportedSyntax::NumericLiteral)
      ),
      "{source:?}"
    );
  }
}

#[test]
fn lexes_null_tokens() {
  use TokenKind::{Null, Number, Plus};

  let cases: [LexerCase<'_>; 3] = [
    ("null", &[(Null, 0, 4)]),
    ("  null \n", &[(Null, 2, 6)]),
    ("null+1", &[(Null, 0, 4), (Plus, 4, 5), (Number, 5, 6)]),
  ];

  for (source, expected) in cases {
    let mut lexer = Lexer::new(source);

    for &(kind, start, end) in expected {
      let token = lexer.next().unwrap();
      assert_eq!(
        (token.kind, token.span),
        (kind, Span::new(start, end)),
        "{source:?}"
      );
    }
    let eof = lexer.next().unwrap();
    assert_eq!(eof.kind, TokenKind::Eof, "{source:?}");
    assert_eq!(
      eof.span,
      Span::new(source.len(), source.len()),
      "{source:?}"
    );
  }
}

#[test]
fn keeps_null_like_names_as_identifier_tokens() {
  for source in [
    "nullable",
    "null0",
    "null_",
    "null$",
    "Null",
    "NULL",
    r"n\u0075ll",
    r"\u006eull",
    r"n\u0075llable",
  ] {
    let mut lexer = Lexer::new(source);
    let token = lexer.next().unwrap();

    assert_eq!(token.kind, TokenKind::Ident, "{source:?}");
    assert_eq!(token.span, Span::new(0, source.len()), "{source:?}");

    let eof = lexer.next().unwrap();
    assert_eq!(eof.kind, TokenKind::Eof, "{source:?}");
    assert_eq!(
      eof.span,
      Span::new(source.len(), source.len()),
      "{source:?}"
    );
  }
}

#[test]
fn lexes_boolean_tokens() {
  use TokenKind::{Eof, False, Ident, Plus, String, True};

  let mut lexer = Lexer::new("true+false trueValue false0 \"false\"");

  for (kind, start, end) in [
    (True, 0, 4),
    (Plus, 4, 5),
    (False, 5, 10),
    (Ident, 11, 20),
    (Ident, 21, 27),
    (String, 28, 35),
    (Eof, 35, 35),
  ] {
    let token = lexer.next().unwrap();
    assert_eq!((token.kind, token.span), (kind, Span::new(start, end)));
  }
}

#[test]
fn reports_unsupported_token_starts() {
  // These characters start valid tokens in the full grammar: punctuators, template and private
  // names (ES2026 §12.7, §12.8), plus TypeScript decorators for `@`.
  for source in ["...", "@", "`", "#x", r"#\u0061"] {
    let error = Lexer::new(source).next().unwrap_err();
    let character = source.chars().next().unwrap();
    assert_eq!(
      (error.offset, error.kind),
      (
        0,
        ParseErrorKind::Unsupported(UnsupportedSyntax::Character(character))
      ),
      "{source:?}"
    );
  }
}

#[test]
fn reports_characters_that_cannot_start_a_token() {
  // ES2026 §12: no input element starts with these characters.
  for (source, offset, character) in [
    ("  #", 2, '#'),
    ("a #!", 2, '#'),
    ("\u{0}", 0, '\u{0}'),
    ("\u{1F}", 0, '\u{1F}'),
    ("\u{7F}", 0, '\u{7F}'),
    ("€", 0, '€'),
  ] {
    let mut lexer = Lexer::new(source);
    let error = loop {
      match lexer.next() {
        Ok(_) => {}
        Err(error) => break error,
      }
    };
    assert_eq!(
      (error.offset, error.kind),
      (offset, ParseErrorKind::InvalidCharacter { character }),
      "{source:?}"
    );
  }
}

#[test]
fn reports_identifier_escape_errors() {
  let cases = [
    (r"\x", 1, ParseErrorKind::ExpectedUnicodeEscape),
    (r"\u00G0", 2, ParseErrorKind::InvalidFourDigitUnicodeEscape),
    (r"\u12", 2, ParseErrorKind::InvalidFourDigitUnicodeEscape),
  ];

  for (source, offset, expected_kind) in cases {
    let error = Lexer::new(source).next().unwrap_err();

    assert_eq!(error.offset, offset, "{source:?}");
    assert_eq!(error.kind, expected_kind, "{source:?}");
  }
}

#[test]
fn validates_string_escapes_before_returning_the_token() {
  use ParseErrorKind::{InvalidUnicodeEscape, ShortUnicodeEscape, Unsupported, UnterminatedEscape};
  use UnsupportedSyntax::{BracedUnicodeEscape, Escape, LineContinuation, SurrogateEscape};

  // Escape errors point at the backslash, except a backslash at EOF, which
  // reports the missing escape character after it.
  for (source, offset, kind) in [
    (r"'\u+041'", 1, InvalidUnicodeEscape),
    (r"'ab\u00G0'@", 3, InvalidUnicodeEscape),
    (r"'ab\u00中'", 3, InvalidUnicodeEscape),
    (r"'ab\u12'", 3, ShortUnicodeEscape),
    (r#""\u12""#, 1, ShortUnicodeEscape),
    (r"'\u12", 1, ShortUnicodeEscape),
    (r"'\u{41}'", 1, Unsupported(BracedUnicodeEscape)),
    (r"'\uD800'", 1, Unsupported(SurrogateEscape)),
    (r"'ab\q'", 3, Unsupported(Escape('q'))),
    ("'a\\\nb'", 2, Unsupported(LineContinuation)),
    ("'a\\\r\nb'", 2, Unsupported(LineContinuation)),
    ("'a\\\u{2028}b'", 2, Unsupported(LineContinuation)),
    ("'abc\\", 5, UnterminatedEscape),
  ] {
    let error = Lexer::new(source).next().unwrap_err();
    assert_eq!((error.offset, error.kind), (offset, kind), "{source:?}");
  }

  for (source, contains_escape) in [
    ("'plain'", false),
    ("'中文'", false),
    (r#""a\"b""#, true),
    (r"'\\'", true),
    (r"'\u0041'", true),
  ] {
    let mut lexer = Lexer::new(source);
    let token = lexer.next().unwrap();
    assert_eq!(
      (token.kind, token.span, token.contains_escape),
      (
        TokenKind::String,
        Span::new(0, source.len()),
        contains_escape
      ),
      "{source:?}"
    );
    assert_eq!(lexer.next().unwrap().kind, TokenKind::Eof, "{source:?}");
  }
}

#[test]
fn lexes_arithmetic_operators_with_spans() {
  use TokenKind::{Number, Plus, Slash, Star, StarStar};

  let source = "1+2*3/4**5";
  let mut lexer = Lexer::new(source);

  for (kind, start, end) in [
    (Number, 0, 1),
    (Plus, 1, 2),
    (Number, 2, 3),
    (Star, 3, 4),
    (Number, 4, 5),
    (Slash, 5, 6),
    (Number, 6, 7),
    (StarStar, 7, 9),
    (Number, 9, 10),
  ] {
    let token = lexer.next().unwrap();
    assert_eq!((token.kind, token.span), (kind, Span::new(start, end)));
  }

  let eof = lexer.next().unwrap();
  assert_eq!((eof.kind, eof.span), (TokenKind::Eof, Span::new(10, 10)));
}

#[test]
fn operator_tokens_use_longest_match_without_crossing_spaces() {
  use TokenKind::{
    Ampersand, AmpersandAmpersand, AmpersandAmpersandEqual, AmpersandEqual, Arrow, Bang, BangEqual,
    BangEqualEqual, Caret, CaretEqual, Equal, EqualEqual, EqualEqualEqual, Minus, MinusEqual,
    MinusMinus, Percent, PercentEqual, Pipe, PipeEqual, PipePipe, PipePipeEqual, Plus, PlusEqual,
    PlusPlus, Question, QuestionDot, QuestionQuestion, QuestionQuestionEqual, Slash, SlashEqual,
    Star, StarEqual, StarStar, StarStarEqual, Tilde,
  };
  use TokenKind::{Dot, Ident};

  // `/=` 是 DivPunctuator（ES2026 §12.8）。lexer 默认按 InputElementDiv 切分，`/=/` 也先得到 `/=`，
  // 表达式开头是否改按正则字面量扫描由 parser 决定。
  let cases: &[LexerCase<'_>] = &[
    ("++", &[(PlusPlus, 0, 2)]),
    ("+ +", &[(Plus, 0, 1), (Plus, 2, 3)]),
    ("--", &[(MinusMinus, 0, 2)]),
    ("- -", &[(Minus, 0, 1), (Minus, 2, 3)]),
    ("***", &[(StarStar, 0, 2), (Star, 2, 3)]),
    ("* *", &[(Star, 0, 1), (Star, 2, 3)]),
    ("==", &[(EqualEqual, 0, 2)]),
    ("===", &[(EqualEqualEqual, 0, 3)]),
    ("====", &[(EqualEqualEqual, 0, 3), (Equal, 3, 4)]),
    ("= =", &[(Equal, 0, 1), (Equal, 2, 3)]),
    ("=>", &[(Arrow, 0, 2)]),
    ("=+", &[(Equal, 0, 1), (Plus, 1, 2)]),
    ("+=", &[(PlusEqual, 0, 2)]),
    ("++=", &[(PlusPlus, 0, 2), (Equal, 2, 3)]),
    ("-=", &[(MinusEqual, 0, 2)]),
    ("*=", &[(StarEqual, 0, 2)]),
    ("**=", &[(StarStarEqual, 0, 3)]),
    ("** =", &[(StarStar, 0, 2), (Equal, 3, 4)]),
    ("/=", &[(SlashEqual, 0, 2)]),
    ("/ =", &[(Slash, 0, 1), (Equal, 2, 3)]),
    ("/==", &[(SlashEqual, 0, 2), (Equal, 2, 3)]),
    ("/=/", &[(SlashEqual, 0, 2), (Slash, 2, 3)]),
    ("%", &[(Percent, 0, 1)]),
    ("%=", &[(PercentEqual, 0, 2)]),
    ("&&&", &[(AmpersandAmpersand, 0, 2), (Ampersand, 2, 3)]),
    ("&=", &[(AmpersandEqual, 0, 2)]),
    ("&&=", &[(AmpersandAmpersandEqual, 0, 3)]),
    ("& &=", &[(Ampersand, 0, 1), (AmpersandEqual, 2, 4)]),
    ("|||", &[(PipePipe, 0, 2), (Pipe, 2, 3)]),
    ("|=", &[(PipeEqual, 0, 2)]),
    ("||=", &[(PipePipeEqual, 0, 3)]),
    ("^^=", &[(Caret, 0, 1), (CaretEqual, 1, 3)]),
    (
      "????=",
      &[(QuestionQuestion, 0, 2), (QuestionQuestionEqual, 2, 5)],
    ),
    // ES2026 §12.8 OptionalChainingPunctuator :: `?.` [lookahead ∉ DecimalDigit]
    ("?", &[(Question, 0, 1)]),
    ("?.", &[(QuestionDot, 0, 2)]),
    ("? .", &[(Question, 0, 1), (Dot, 2, 3)]),
    ("?.a", &[(QuestionDot, 0, 2), (Ident, 2, 3)]),
    ("???", &[(QuestionQuestion, 0, 2), (Question, 2, 3)]),
    ("??.", &[(QuestionQuestion, 0, 2), (Dot, 2, 3)]),
    ("!=", &[(BangEqual, 0, 2)]),
    ("!==", &[(BangEqualEqual, 0, 3)]),
    ("!===", &[(BangEqualEqual, 0, 3), (Equal, 3, 4)]),
    // ES2026 §12.8 Punctuator：`!` 和 `~` 各自是单字符 token。
    ("!", &[(Bang, 0, 1)]),
    ("!!", &[(Bang, 0, 1), (Bang, 1, 2)]),
    ("! =", &[(Bang, 0, 1), (Equal, 2, 3)]),
    ("!a", &[(Bang, 0, 1), (Ident, 1, 2)]),
    ("~", &[(Tilde, 0, 1)]),
    ("~~=", &[(Tilde, 0, 1), (Tilde, 1, 2), (Equal, 2, 3)]),
    ("~!", &[(Tilde, 0, 1), (Bang, 1, 2)]),
  ];

  for &(source, expected) in cases {
    let mut lexer = Lexer::new(source);
    for &(kind, start, end) in expected {
      let token = lexer.next().unwrap();
      assert_eq!(
        (token.kind, token.span),
        (kind, Span::new(start, end)),
        "{source:?}"
      );
    }
    let eof = lexer.next().unwrap();
    assert_eq!(
      (eof.kind, eof.span),
      (TokenKind::Eof, Span::new(source.len(), source.len()))
    );
  }
}

#[test]
fn lexes_angle_brackets_and_leaves_greater_than_for_rescanning() {
  use TokenKind::{Equal, Greater, Less, LessEqual, LessLess, LessLessEqual};

  // ES2026 §12.8 Punctuator：`<` 按最长匹配切分。`>` 一族只扫描成单个 `>`，复合运算符由 parser
  // 在运算符位置重新扫描（TypeScript main tsc/internal/scanner/scanner.go 的 Scan 与
  // ReScanGreaterThanToken），这样类型实参的 `a<b<c>>` 不会被切成 `>>`。
  let cases: &[LexerCase<'_>] = &[
    ("<", &[(Less, 0, 1)]),
    ("<=", &[(LessEqual, 0, 2)]),
    ("<<", &[(LessLess, 0, 2)]),
    ("<<=", &[(LessLessEqual, 0, 3)]),
    ("<<<", &[(LessLess, 0, 2), (Less, 2, 3)]),
    ("< <", &[(Less, 0, 1), (Less, 2, 3)]),
    ("<==", &[(LessEqual, 0, 2), (Equal, 2, 3)]),
    (">", &[(Greater, 0, 1)]),
    (">=", &[(Greater, 0, 1), (Equal, 1, 2)]),
    (
      ">>>=",
      &[
        (Greater, 0, 1),
        (Greater, 1, 2),
        (Greater, 2, 3),
        (Equal, 3, 4),
      ],
    ),
  ];
  for &(source, expected) in cases {
    let mut lexer = Lexer::new(source);
    for &(kind, start, end) in expected {
      let token = lexer.next().unwrap();
      assert_eq!(
        (token.kind, token.span),
        (kind, Span::new(start, end)),
        "{source:?}"
      );
    }
    assert_eq!(lexer.next().unwrap().kind, TokenKind::Eof, "{source:?}");
  }
}

#[test]
fn rescans_greater_than_only_across_adjacent_characters() {
  use TokenKind::{
    Equal, Greater, GreaterEqual, GreaterGreater, GreaterGreaterEqual, GreaterGreaterGreater,
    GreaterGreaterGreaterEqual, Ident,
  };

  // ES2026 §12.8：`>=`、`>>`、`>>=`、`>>>`、`>>>=` 是单个 Punctuator，中间不能有空白或注释。
  let cases: &[(&str, TokenKind, usize, TokenKind)] = &[
    (">a", Greater, 1, Ident),
    (">=a", GreaterEqual, 2, Ident),
    (">>a", GreaterGreater, 2, Ident),
    (">>=a", GreaterGreaterEqual, 3, Ident),
    (">>>a", GreaterGreaterGreater, 3, Ident),
    (">>>=a", GreaterGreaterGreaterEqual, 4, Ident),
    (">>>>", GreaterGreaterGreater, 3, Greater),
    (">>>==", GreaterGreaterGreaterEqual, 4, Equal),
    ("> =", Greater, 1, Equal),
    ("> >", Greater, 1, Greater),
    (">/**/=", Greater, 1, Equal),
  ];
  for &(source, kind, end, next) in cases {
    let mut lexer = Lexer::new(source);
    let greater = lexer.next().unwrap();
    let token = lexer.rescan_greater_than(greater);
    assert_eq!(
      (token.kind, token.span),
      (kind, Span::new(0, end)),
      "{source:?}"
    );
    assert_eq!(lexer.next().unwrap().kind, next, "{source:?}");
  }
}

#[test]
fn html_open_comment_is_only_recognized_in_scripts() {
  use TokenKind::{Bang, Eof, Less, LessLess, MinusMinus};

  // ES2026 Annex B.1.1 SingleLineHTMLOpenComment：Script 中任意位置的 `<!--`，不要求位于行首。
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/annexB/language/comments/single-line-html-open.js
  for (source, offset) in [("<!--", 0), ("a <!-- b", 2), ("a\n<!--", 2)] {
    let mut lexer = Lexer::new(source).with_html_comments(true);
    let error = loop {
      match lexer.next() {
        Ok(_) => {}
        Err(error) => break error,
      }
    };
    assert_eq!(
      (error.offset, error.kind),
      (
        offset,
        ParseErrorKind::Unsupported(UnsupportedSyntax::HtmlLikeComment)
      ),
      "{source:?}"
    );
  }
  // 最长匹配先取 `<<`：`<<!--` 不含注释。Module 和 TypeScript 中 `<!--` 是 `<`、`!`、`--`。
  let mut lexer = Lexer::new("<<!--").with_html_comments(true);
  assert_eq!(lexer.next().unwrap().kind, LessLess);
  assert_eq!(lexer.next().unwrap().kind, Bang);
  let mut lexer = Lexer::new("<!--");
  for kind in [Less, Bang, MinusMinus, Eof] {
    assert_eq!(lexer.next().unwrap().kind, kind);
  }
}

#[test]
fn slash_is_division_unless_it_starts_a_line_comment() {
  use TokenKind::{Number, Slash, Star};

  let source = "8/2 // comment\n*3";
  let star = source.find('*').unwrap();
  let mut lexer = Lexer::new(source);

  for (kind, start, end) in [
    (Number, 0, 1),
    (Slash, 1, 2),
    (Number, 2, 3),
    (Star, star, star + 1),
    (Number, star + 1, star + 2),
  ] {
    let token = lexer.next().unwrap();
    assert_eq!((token.kind, token.span), (kind, Span::new(start, end)));
  }

  let eof = lexer.next().unwrap();
  assert_eq!(
    (eof.kind, eof.span),
    (TokenKind::Eof, Span::new(source.len(), source.len()))
  );
}

#[test]
fn reserved_word_tokens_match_exact_spellings() {
  // An independent ES2026 ReservedWord oracle, including contextual await/yield.
  // Rejecting a binding alone would not catch a keyword mapped to the wrong token.
  use TokenKind::*;
  let cases = [
    ("await", Await),
    ("break", Break),
    ("case", Case),
    ("catch", Catch),
    ("class", Class),
    ("const", Const),
    ("continue", Continue),
    ("debugger", Debugger),
    ("default", Default),
    ("delete", Delete),
    ("do", Do),
    ("else", Else),
    ("enum", Enum),
    ("export", Export),
    ("extends", Extends),
    ("false", False),
    ("finally", Finally),
    ("for", For),
    ("function", Function),
    ("if", If),
    ("import", Import),
    ("in", In),
    ("instanceof", Instanceof),
    ("new", New),
    ("null", Null),
    ("return", Return),
    ("super", Super),
    ("switch", Switch),
    ("this", This),
    ("throw", Throw),
    ("true", True),
    ("try", Try),
    ("typeof", Typeof),
    ("var", Var),
    ("void", Void),
    ("while", While),
    ("with", With),
    ("yield", Yield),
  ];
  for (source, expected) in cases {
    let mut lexer = Lexer::new(source);
    let token = lexer.next().unwrap();
    assert_eq!(token.kind, expected, "{source}");
    assert_eq!(expected.to_string(), format!("`{source}`"), "{source}");
    assert_eq!(token.span, Span::new(0, source.len()), "{source}");
    assert!(!token.contains_escape, "{source}");
    assert_eq!(lexer.next().unwrap().kind, Eof, "{source}");
  }
}

#[test]
fn punctuator_display_matches_source_spelling() {
  let source = "( ) { } [ ] . , ; : = == === => + += - -= * *= / /= ** **= ++ --";
  let mut lexer = Lexer::new(source);
  loop {
    let token = lexer.next().unwrap();
    if token.kind == TokenKind::Eof {
      break;
    }
    let spelling = &source[token.span.start as usize..token.span.end as usize];
    assert_eq!(token.kind.to_string(), format!("`{spelling}`"));
  }
  for (kind, text) in [
    (TokenKind::Ident, "identifier"),
    (TokenKind::String, "string literal"),
    (TokenKind::Number, "numeric literal"),
    (TokenKind::Eof, "end of input"),
  ] {
    assert_eq!(kind.to_string(), text);
  }
}

#[test]
fn lexes_member_access_punctuators() {
  // ES2026 §12.8 Punctuator: `.`, `[` and `]`. `...` stays unsupported as a whole token.
  use TokenKind::{Dot, Ident, LBracket, Number, RBracket};
  let source = "a.b[0] 1 .x";
  let mut lexer = Lexer::new(source);
  for (kind, start, end) in [
    (Ident, 0, 1),
    (Dot, 1, 2),
    (Ident, 2, 3),
    (LBracket, 3, 4),
    (Number, 4, 5),
    (RBracket, 5, 6),
    (Number, 7, 8),
    (Dot, 9, 10),
    (Ident, 10, 11),
  ] {
    let token = lexer.next().unwrap();
    assert_eq!((token.kind, token.span), (kind, Span::new(start, end)));
  }
  assert_eq!(lexer.next().unwrap().kind, TokenKind::Eof);
}

#[test]
fn dots_that_belong_to_decimal_literals_are_unsupported() {
  // ES2026 §12.9.3 DecimalLiteral: `1.`, `1.5`, `1.e3` and `.5`. A `.` directly after a
  // decimal integer belongs to the literal, so `1..x` is `1.` followed by `.x`, not a
  // member access; `1 .x` is.
  for (source, offset) in [
    ("1.5", 1),
    ("1.", 1),
    ("1.e3", 1),
    ("1..x", 1),
    ("0.x", 1),
    (".5", 0),
    ("a .5", 2),
  ] {
    let mut lexer = Lexer::new(source);
    let error = loop {
      match lexer.next() {
        Ok(token) => assert_ne!(token.kind, TokenKind::Eof, "{source:?}"),
        Err(error) => break error,
      }
    };
    assert_eq!(
      (error.offset, error.kind),
      (
        offset,
        ParseErrorKind::Unsupported(UnsupportedSyntax::NumericLiteral)
      ),
      "{source:?}"
    );
  }
}

#[test]
fn question_before_decimal_digit_is_not_optional_chaining() {
  // ES2026 §12.8：`?.` 之后是十进制数字时只切出 `?`，`.5` 属于后面的数字字面量。
  // 小数尚未支持，因此在 `.` 处报 NumericLiteral，而不是切出 `?.`。
  let mut lexer = Lexer::new("?.5");
  let question = lexer.next().unwrap();
  assert_eq!(
    (question.kind, question.span),
    (TokenKind::Question, Span::new(0, 1))
  );
  let error = lexer.next().unwrap_err();
  assert_eq!(error.offset, 1);
  assert_eq!(
    error.kind,
    ParseErrorKind::Unsupported(UnsupportedSyntax::NumericLiteral)
  );
}
