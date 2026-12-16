use super::{Lexer, TokenKind};
use crate::ast::Span;
use crate::parser::{ParseErrorKind, UnsupportedSyntax};

mod rescan;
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
      error.offset as usize,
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
fn lexes_other_numeric_literal_forms() {
  // ES2026 §12.9.3 NumericLiteral：DecimalLiteral 的小数与指数、NonDecimalIntegerLiteral、
  // NumericLiteralSeparator。`contains_escape` 对数字 token 表示含分隔符。
  for (source, has_separator) in [
    ("1.5", false),
    ("1.", false),
    (".5", false),
    ("0.5", false),
    ("0.", false),
    ("1.e3", false),
    ("1e5", false),
    ("1E5", false),
    ("1e+5", false),
    ("1e-5", false),
    ("0e0", false),
    (".5e-3", false),
    ("0x1F", false),
    ("0X1f", false),
    ("0xabcdef", false),
    ("0o17", false),
    ("0O17", false),
    ("0b10", false),
    ("0B10", false),
    ("1_000", true),
    ("1_0.0_1e1_0", true),
    (".5_5", true),
    ("0xF_F", true),
    ("0b1_0", true),
    ("0o1_7", true),
  ] {
    let mut lexer = Lexer::new(source);
    let token = lexer.next().unwrap();
    assert_eq!(
      (token.kind, token.span, token.contains_escape),
      (TokenKind::Number, Span::new(0, source.len()), has_separator),
      "{source:?}"
    );
    assert_eq!(lexer.next().unwrap().kind, TokenKind::Eof, "{source:?}");
  }
}

#[test]
fn rejects_misplaced_numeric_separators() {
  // ES2026 §12.9.3：NumericLiteralSeparator 只能夹在两位数字之间，`0` 之后也不能接分隔符
  // （DecimalIntegerLiteral :: `0`）。对应 tsc `scanner.go` `scanNumberFragment` 的 TS6188/TS6189。
  for (source, offset) in [
    ("1_", 1),
    ("123_", 3),
    ("1__0", 2),
    ("0_1", 1),
    ("0_", 1),
    ("1_.5", 1),
    ("1._5", 2),
    ("1.5_", 3),
    ("1_e1", 1),
    ("1e_1", 2),
    ("1e1_", 3),
    ("1e+_1", 3),
    (".5_", 2),
    ("0x_1", 2),
    ("0x1__F", 4),
    ("0b1_", 3),
    ("0o_7", 2),
  ] {
    let error = Lexer::new(source).next().unwrap_err();
    assert_eq!(
      (error.offset as usize, error.kind),
      (offset, ParseErrorKind::InvalidNumericSeparator),
      "{source:?}"
    );
  }
}

#[test]
fn rejects_missing_numeric_digits() {
  // ES2026 §12.9.3：进制前缀和 ExponentIndicator 后至少一位数字。对应 tsc `scanner.go` 的
  // TS1124（Digit expected）、TS1125、TS1177、TS1178。
  for (source, offset) in [
    ("0x", 2),
    ("0X", 2),
    ("0xG", 2),
    ("0o", 2),
    ("0o8", 2),
    ("0b", 2),
    ("0b2", 2),
    ("1e", 2),
    ("1E", 2),
    ("1e+", 3),
    ("1e-", 3),
    ("1ex", 2),
    ("1.e", 3),
    (".5e", 3),
  ] {
    let error = Lexer::new(source).next().unwrap_err();
    assert_eq!(
      (error.offset as usize, error.kind),
      (offset, ParseErrorKind::ExpectedDigit),
      "{source:?}"
    );
  }
}

#[test]
fn rejects_identifier_or_digit_after_other_numeric_forms() {
  // ES2026 §12.9.3：紧跟 NumericLiteral 的字符不能是 IdentifierStart 或 DecimalDigit。
  // BigInt 只能是整数形式，`1.5n`、`1e3n` 是语法错误。
  for (source, offset) in [
    ("1.5x", 3),
    ("1.n", 2),
    ("1.5n", 3),
    (".5n", 2),
    ("1e3n", 3),
    ("1e3x", 3),
    ("0x1G", 3),
    ("0x1g", 3),
    ("0b12", 3),
    ("0o78", 3),
    ("0o7x", 3),
    ("0b1_02", 5),
  ] {
    let error = Lexer::new(source).next().unwrap_err();
    assert_eq!(
      (error.offset as usize, error.kind),
      (offset, ParseErrorKind::IdentifierStartAfterNumericLiteral),
      "{source:?}"
    );
  }
}

#[test]
fn lexes_bigint_literals() {
  // ES2026 §12.9.3 BigIntLiteralSuffix：整数形式（十进制、`0x`/`0o`/`0b`，可含分隔符）后的 `n`。
  // `contains_escape` 表示原文含数字分隔符。`1n.x` 中的 `.` 是成员访问。
  for (source, end, separator) in [
    ("123n", 4, false),
    ("0n", 2, false),
    ("1_000n", 6, true),
    ("0x1Fn", 5, false),
    ("0XfFn", 5, false),
    ("0o17n", 5, false),
    ("0b1_0n", 6, true),
  ] {
    let token = Lexer::new(source).next().unwrap();
    assert_eq!(
      (token.kind, token.span, token.contains_escape),
      (TokenKind::BigInt, Span::new(0, end), separator),
      "{source:?}"
    );
  }

  let mut lexer = Lexer::new("1n.x");
  for (kind, start, end) in [
    (TokenKind::BigInt, 0, 2),
    (TokenKind::Dot, 2, 3),
    (TokenKind::Ident, 3, 4),
  ] {
    let token = lexer.next().unwrap();
    assert_eq!((token.kind, token.span), (kind, Span::new(start, end)));
  }
}

#[test]
fn rejects_invalid_bigint_literals() {
  // ES2026 §12.9.3：BigInt 后同样不能紧跟 IdentifierStart 或 DecimalDigit；遗留的前导零形式
  // （LegacyOctalIntegerLiteral、NonOctalDecimalIntegerLiteral）不能带 `n`，也不能含分隔符，
  // `01n`、`08n`、`00_0n` 在任何模式下都是语法错误。分隔符的位置限制不因 `n` 改变。
  for (source, offset, kind) in [
    ("1nx", 2, ParseErrorKind::IdentifierStartAfterNumericLiteral),
    ("1n1", 2, ParseErrorKind::IdentifierStartAfterNumericLiteral),
    ("1nn", 2, ParseErrorKind::IdentifierStartAfterNumericLiteral),
    ("01n", 2, ParseErrorKind::IdentifierStartAfterNumericLiteral),
    ("08n", 2, ParseErrorKind::IdentifierStartAfterNumericLiteral),
    (
      "0123n",
      4,
      ParseErrorKind::IdentifierStartAfterNumericLiteral,
    ),
    ("1_n", 1, ParseErrorKind::InvalidNumericSeparator),
    ("0x_1n", 2, ParseErrorKind::InvalidNumericSeparator),
    ("0_1n", 1, ParseErrorKind::InvalidNumericSeparator),
    ("00_0n", 2, ParseErrorKind::InvalidNumericSeparator),
    ("08_0n", 2, ParseErrorKind::InvalidNumericSeparator),
    ("07_1", 2, ParseErrorKind::InvalidNumericSeparator),
  ] {
    let error = Lexer::new(source).next().unwrap_err();
    assert_eq!(
      (error.offset as usize, error.kind),
      (offset, kind),
      "{source:?}"
    );
  }
}

#[test]
fn lexes_legacy_leading_zero_literals() {
  // ES2026 §12.9.3：LegacyOctalIntegerLiteral 到最后一位八进制数字为止，不接小数与指数；含 `8`、`9`
  // 的 NonOctalDecimalIntegerLiteral 属于 DecimalIntegerLiteral，可以接小数与指数（其中可以有分隔
  // 符，`contains_escape` 为真）。严格性由 parser 判定，lexer 一律切分（tsc `scanNumber` 相同）。
  for (source, end, separator) in [
    ("00", 2, false),
    ("0123", 4, false),
    (" 0123", 5, false),
    ("08", 2, false),
    ("0189", 4, false),
    ("08.5", 4, false),
    ("09e+1", 5, false),
    ("08.", 3, false),
    ("08.1_2", 6, true),
  ] {
    let mut lexer = Lexer::new(source);
    let token = lexer.next().unwrap();
    assert_eq!(
      (token.kind, token.span.end, token.contains_escape),
      (TokenKind::Number, end, separator),
      "{source:?}"
    );
    assert_eq!(lexer.next().unwrap().kind, TokenKind::Eof, "{source:?}");
  }

  for (source, tokens) in [
    (
      "07.5",
      &[(TokenKind::Number, 0, 2), (TokenKind::Number, 2, 4)][..],
    ),
    (
      "07.x",
      &[
        (TokenKind::Number, 0, 2),
        (TokenKind::Dot, 2, 3),
        (TokenKind::Ident, 3, 4),
      ][..],
    ),
  ] {
    let mut lexer = Lexer::new(source);
    for &(kind, start, end) in tokens {
      let token = lexer.next().unwrap();
      assert_eq!(
        (token.kind, token.span),
        (kind, Span::new(start, end)),
        "{source:?}"
      );
    }
  }

  // 八进制形式后的 `8`、`e` 不会让它变成十进制：`07e1` 的 `e` 紧跟数字字面量。
  for (source, offset) in [("07e1", 2), ("00b0", 2), ("08e", 3)] {
    let error = Lexer::new(source).next().unwrap_err();
    assert_eq!(error.offset as usize, offset, "{source:?}");
    assert!(error.kind.is_syntax_error(), "{source:?}");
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
fn lexes_dots() {
  // ES2026 §12.8 Punctuators: `...` is one token; `..` is two `.` tokens.
  use TokenKind::{Dot, DotDotDot, Eof, Ident};
  let mut lexer = Lexer::new("...a..b");
  for (kind, start, end) in [
    (DotDotDot, 0, 3),
    (Ident, 3, 4),
    (Dot, 4, 5),
    (Dot, 5, 6),
    (Ident, 6, 7),
    (Eof, 7, 7),
  ] {
    let token = lexer.next().unwrap();
    assert_eq!((token.kind, token.span), (kind, Span::new(start, end)));
  }
}

#[test]
fn at_sign_starts_a_token_only_with_decorators() {
  // `@` 不是 ES2026 §12.8 的 Punctuator；TypeScript 与开启装饰器提案时它开始装饰器，尚未支持。
  let error = Lexer::new("@").next().unwrap_err();
  assert_eq!(
    (error.offset as usize, error.kind),
    (0, ParseErrorKind::InvalidCharacter { character: '@' }),
  );
  let error = Lexer::new("@").with_decorators(true).next().unwrap_err();
  assert_eq!(
    (error.offset as usize, error.kind),
    (
      0,
      ParseErrorKind::Unsupported(UnsupportedSyntax::Character('@'))
    ),
  );
}

#[test]
fn scans_private_names() {
  // ES2026 §12.7 PrivateIdentifier :: # IdentifierName。名称部分可以是保留字或含转义，`#` 本身
  // 不能写成转义，`#` 与名称之间不能有空白。
  for (source, end, escaped) in [
    ("#x", 2, false),
    ("#if", 3, false),
    ("#$_1", 4, false),
    (r"#\u0061b", 8, true),
    (r"#\u{62}", 7, true),
    ("#é", 3, false),
  ] {
    let token = Lexer::new(source).next().unwrap();
    assert_eq!(
      (token.kind, token.span, token.contains_escape),
      (TokenKind::PrivateName, Span::new(0, end), escaped),
      "{source:?}"
    );
  }
  for (source, kind) in [
    ("# x", ParseErrorKind::InvalidCharacter { character: '#' }),
    ("#1", ParseErrorKind::InvalidCharacter { character: '#' }),
    (
      r"#\u0031",
      ParseErrorKind::InvalidIdentifierStart { character: '1' },
    ),
  ] {
    let error = Lexer::new(source).next().unwrap_err();
    assert_eq!(error.kind, kind, "{source:?}");
  }
  // 转义的 `#` 不开始私有名称：`\u0023` 不是 IdentifierStart。
  let error = Lexer::new(r"\u0023x").next().unwrap_err();
  assert_eq!(
    error.kind,
    ParseErrorKind::InvalidIdentifierStart { character: '#' }
  );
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
      (error.offset as usize, error.kind),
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

    assert_eq!(error.offset as usize, offset, "{source:?}");
    assert_eq!(error.kind, expected_kind, "{source:?}");
  }
}

#[test]
fn validates_string_escapes_before_returning_the_token() {
  use ParseErrorKind::{
    InvalidHexEscape, InvalidUnicodeEscape, ShortUnicodeEscape, UnicodeEscapeOutOfRange,
    UnterminatedEscape,
  };

  // Escape errors point at the backslash, except a backslash at EOF, which
  // reports the missing escape character after it.
  for (source, offset, kind) in [
    (r"'\u+041'", 1, InvalidUnicodeEscape),
    (r"'ab\u00G0'@", 3, InvalidUnicodeEscape),
    (r"'ab\u00中'", 3, InvalidUnicodeEscape),
    (r"'ab\u12'", 3, ShortUnicodeEscape),
    (r#""\u12""#, 1, ShortUnicodeEscape),
    (r"'\u12", 1, ShortUnicodeEscape),
    (r"'\u{}'", 1, InvalidUnicodeEscape),
    (r"'\u{4G}'", 1, InvalidUnicodeEscape),
    (r"'\u{41'", 1, ShortUnicodeEscape),
    (r"'\u{41", 1, ShortUnicodeEscape),
    (r"'\u{110000}'", 1, UnicodeEscapeOutOfRange),
    (r"'\u{FFFFFFFFFFFF}'", 1, UnicodeEscapeOutOfRange),
    (r"'\x'", 1, InvalidHexEscape),
    (r"'ab\x4'", 3, InvalidHexEscape),
    (r"'\xG0'", 1, InvalidHexEscape),
    (r"'\x", 1, InvalidHexEscape),
    // 高代理项后的 `\u` 自身格式错误时，诊断指向第二个反斜杠。
    (r"'\uD83D\u12'", 7, ShortUnicodeEscape),
    ("'abc\\", 5, UnterminatedEscape),
  ] {
    let error = Lexer::new(source).next().unwrap_err();
    assert_eq!(
      (error.offset as usize, error.kind),
      (offset, kind),
      "{source:?}"
    );
  }

  for (source, contains_escape) in [
    ("'plain'", false),
    ("'中文'", false),
    (r#""a\"b""#, true),
    (r"'\\'", true),
    (r"'\u0041'", true),
    // ES2026 §12.9.4：LS、PS 可以不转义直接出现在字符串中。
    ("'a\u{2028}b\u{2029}'", false),
    ("'a\\\r\nb'", true),
    (r"'\u{1F600}'", true),
    // ES2026 §12.9.4.2 SV：孤立代理项（含反序的一对）是合法的 SV，词法上接受。
    (r"'\uD800'", true),
    (r"'\uDC00\uD800'", true),
    // ES2026 §12.9.4 LegacyOctalEscapeSequence、NonOctalDecimalEscapeSequence 在词法上总是合法，
    // 严格代码中由 parser 拒绝（见 `tests/legacy_octal.rs`）。
    (r"'ab\7'", true),
    (r"'\08\8\9\377'", true),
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
  use TokenKind::{Bang, Eof, Ident, Less, LessLess, MinusMinus};

  // ES2026 Annex B.1.1 SingleLineHTMLOpenComment：Script 中任意位置的 `<!--`，不要求位于行首。
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/annexB/language/comments/single-line-html-open.js
  for (source, tokens) in [
    ("<!--", &[][..]),
    ("a <!-- b", &[(Ident, false)][..]),
    ("a\n<!--", &[(Ident, false)][..]),
    ("a <!-- b\nc", &[(Ident, false), (Ident, true)][..]),
  ] {
    let mut lexer = Lexer::new(source).with_html_comments(true);
    for &(kind, line_break_before) in tokens {
      let token = lexer.next().unwrap();
      assert_eq!(
        (token.kind, token.line_break_before),
        (kind, line_break_before),
        "{source:?}"
      );
    }
    assert_eq!(lexer.next().unwrap().kind, Eof, "{source:?}");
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
  // ES2026 §12.7.2 ReservedWord：每个保留字都有自己的 token，拼写必须完全一致。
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
  // ES2026 §12.8 OtherPunctuator、§12.8 DivPunctuator（`/`、`/=`）与 §12.8 RightBracePunctuator
  // （`}`）各自切成一个 token。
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
fn dots_after_decimal_digits_belong_to_the_literal() {
  // ES2026 §12.9.3 DecimalLiteral：`1.`、`1.5`、`1.e3` 和 `.5`。紧跟十进制整数的 `.` 属于字面量，
  // 所以 `1..x` 是 `1.` 后接 `.x`，而不是成员访问；`1 .x` 才是。
  use TokenKind::{Dot, Ident, Number};
  let cases: [LexerCase<'_>; 7] = [
    ("1.5", &[(Number, 0, 3)]),
    ("1.", &[(Number, 0, 2)]),
    ("1.e3", &[(Number, 0, 4)]),
    ("1..x", &[(Number, 0, 2), (Dot, 2, 3), (Ident, 3, 4)]),
    ("1.5.x", &[(Number, 0, 3), (Dot, 3, 4), (Ident, 4, 5)]),
    ("1 .x", &[(Number, 0, 1), (Dot, 2, 3), (Ident, 3, 4)]),
    ("a .5", &[(Ident, 0, 1), (Number, 2, 4)]),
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
    assert_eq!(lexer.next().unwrap().kind, TokenKind::Eof, "{source:?}");
  }

  // `0.x`：`0.` 之后紧跟 IdentifierStart
  let error = Lexer::new("0.x").next().unwrap_err();
  assert_eq!(
    (error.offset as usize, error.kind),
    (2, ParseErrorKind::IdentifierStartAfterNumericLiteral)
  );
}

#[test]
fn question_before_decimal_digit_is_not_optional_chaining() {
  // ES2026 §12.8：`?.` 之后是十进制数字时只切出 `?`，`.5` 属于后面的数字字面量。
  let mut lexer = Lexer::new("?.5");
  for (kind, start, end) in [(TokenKind::Question, 0, 1), (TokenKind::Number, 1, 3)] {
    let token = lexer.next().unwrap();
    assert_eq!((token.kind, token.span), (kind, Span::new(start, end)));
  }
  assert_eq!(lexer.next().unwrap().kind, TokenKind::Eof);
}

/// `next` 的 `ascii_id_start!()` 分支与 `is_identifier_start` 的 ASCII 部分是同一集合。
#[test]
fn ascii_id_start_matches_is_identifier_start() {
  for byte in 0..0x80u8 {
    assert_eq!(
      matches!(byte, ascii_id_start!()),
      crate::parser::identifier::is_identifier_start(char::from(byte)),
      "{:?}",
      char::from(byte)
    );
  }
}

/// lexer 依据 `MIN_KEYWORD_LEN` 跳过过短名称的查表，所以它必须是词表的真实最小长度。
#[test]
fn min_keyword_len_skips_only_non_keywords() {
  use crate::parser::identifier::{MIN_KEYWORD_LEN, keyword_kind};
  // ES2026 最短的保留字是 `do`、`if`、`in`
  assert_eq!(MIN_KEYWORD_LEN, 2);
  for source in ["a", "$", "_", "x1", "do", "if", "in"] {
    let mut lexer = Lexer::new(source);
    let token = lexer.next().unwrap();
    assert_eq!(
      token.kind,
      keyword_kind(source.as_bytes()).unwrap_or(TokenKind::Ident),
      "{source:?}"
    );
  }
}

/// 上下文关键字仍是 `Ident`，只有不含转义的原拼写才带分类；前后缀、大小写不同或含转义都不算。
#[test]
fn contextual_keywords_are_classified_only_when_unescaped() {
  use crate::parser::identifier::{CONTEXTUAL_WORDS, Contextual};
  for &(word, contextual) in CONTEXTUAL_WORDS {
    let word = std::str::from_utf8(word).unwrap();
    let token = Lexer::new(word).next().unwrap();
    assert_eq!(token.kind, TokenKind::Ident, "{word:?}");
    assert_eq!(token.contextual, contextual, "{word:?}");
    assert_ne!(contextual, Contextual::None, "{word:?}");
    // 含转义的拼写、前后缀与大小写变体都不分类
    let escaped = format!("\\u{:04x}{}", word.as_bytes()[0], &word[1..]);
    let upper = word.to_ascii_uppercase();
    for variant in [
      escaped.as_str(),
      &format!("{word}x"),
      &format!("_{word}"),
      &upper,
      &format!("{word}\u{e9}"),
    ] {
      let token = Lexer::new(variant).next().unwrap();
      assert_eq!(token.kind, TokenKind::Ident, "{variant:?}");
      assert_eq!(token.contextual, Contextual::None, "{variant:?}");
    }
  }
  // 保留字与其他 token 不带分类
  for source in ["if", "await", "a", "1", "'as'", "+"] {
    let token = Lexer::new(source).next().unwrap();
    assert_eq!(token.contextual, Contextual::None, "{source:?}");
  }
}

#[test]
fn common_tokens_and_source_characters() {
  // ES2026 §12.6 CommonToken：IdentifierName、PrivateIdentifier、Punctuator、NumericLiteral、
  // StringLiteral 与 Template 各一例。§11.1 SourceCharacter 是任意码点：注释、字符串与模板中
  // 的 U+0000、非字符 U+FFFE 与 U+10FFFF 原样接受。
  let source = "a #b += 1 'c\u{0}\u{10FFFF}' `d\u{FFFE}` /* \u{0}\u{10FFFF} */";
  let mut lexer = Lexer::new(source);
  let mut kinds = Vec::new();
  loop {
    let token = lexer.next().unwrap();
    if token.kind == TokenKind::Eof {
      break;
    }
    kinds.push(token.kind);
  }
  assert_eq!(
    kinds,
    [
      TokenKind::Ident,
      TokenKind::PrivateName,
      TokenKind::PlusEqual,
      TokenKind::Number,
      TokenKind::String,
      TokenKind::NoSubstitutionTemplate,
    ]
  );
}

// 换行之后按 16 字节块找 `*`：让 `*/`、单独的 `*` 与源码末尾落在块内的每个位置和块边界两侧。
#[test]
fn block_comments_end_at_every_offset_after_a_line_break() {
  for length in 0..=40 {
    let padding = "é".repeat(length / 2) + &"-".repeat(length % 2);
    for star in ["", "*", "* / **"] {
      let comment = format!("/*\n{padding}{star}{padding}*/");
      let source = format!("{comment}a");
      let token = Lexer::new(&source).next().unwrap();
      assert_eq!(token.kind, TokenKind::Ident, "{source:?}");
      assert_eq!(token.span.start as usize, comment.len(), "{source:?}");
      assert!(token.line_break_before, "{source:?}");

      let unterminated = &comment[..comment.len() - 1];
      let error = Lexer::new(unterminated).next().unwrap_err();
      assert_eq!(error.kind, ParseErrorKind::UnterminatedBlockComment);
      assert_eq!(error.offset, 0);
    }
  }
}

/// 缩进按 8 字节块跳过（`Lexer::skip_indentation`）：长度跨越块边界、空格与 tab 混用、换行形式
/// 不同、离源码末尾不足一块时，token 的位置都不变。
#[test]
fn indentation_is_skipped_at_every_length() {
  for newline in ["\n", "\r", "\r\n", "\n\n"] {
    for len in 0..=20 {
      let (spaces, tabs) = (" ".repeat(len), "\t".repeat(len));
      for indent in [
        spaces.clone(),
        tabs.clone(),
        format!("{spaces}\t"),
        format!("{tabs} "),
        format!("{spaces}\u{a0}"),
      ] {
        for tail in ["", " + abcdefgh"] {
          let source = format!("{newline}{indent}b{tail}");
          let start = newline.len() + indent.len();
          let token = Lexer::new(&source).next().unwrap();
          assert_eq!(
            (token.kind, token.span, token.line_break_before),
            (TokenKind::Ident, Span::new(start, start + 1), true),
            "{source:?}"
          );
        }
        let source = format!("{newline}{indent}");
        let token = Lexer::new(&source).next().unwrap();
        assert_eq!(
          (token.kind, token.span),
          (TokenKind::Eof, Span::new(source.len(), source.len())),
          "{source:?}"
        );
      }
    }
  }
}

/// 私有名称的 ASCII 快路径在非 ASCII 字符和转义处改走慢路径（ES2026 §12.7 PrivateIdentifier）。
#[test]
fn private_names_leave_the_ascii_path_at_unicode_and_escapes() {
  for (name, escaped) in [
    ("#a", false),
    ("#$_aZ09", false),
    ("#ab变量", false),
    ("#变量ab", false),
    ("#ab\\u0063d", true),
    ("#\\u0061bc", true),
  ] {
    for tail in ["", ".x", " in y", "\u{a0}"] {
      let source = format!("{name}{tail}");
      let token = Lexer::new(&source).next().unwrap();
      assert_eq!(
        (token.kind, token.span, token.contains_escape),
        (TokenKind::PrivateName, Span::new(0, name.len()), escaped),
        "{source:?}"
      );
    }
  }
}
