use crate::ast::{Ast, NodeData, Span, TextRef};
use crate::parser::{ParseErrorKind, parse};
use crate::{Language, ParseError, ParseOptions, parse_with_options};
use bumpalo::Bump;

#[test]
fn source_refs_and_decoded_string_pool() {
  let arena = Bump::new();
  let ast = parse("function f() { var x = 'hello'; return x; }", &arena).unwrap();

  let NodeData::Program { statements } = ast.data(ast.root()) else {
    panic!("program expected");
  };
  let NodeData::FunctionDeclaration { body, .. } = ast.data(ast.children(statements)[0]) else {
    panic!("function expected");
  };
  let (_, Some(initializer)) = super::only_var_declarator(&ast, ast.children(body)[0]) else {
    panic!("variable initializer expected");
  };
  let NodeData::StringLiteral { text } = ast.data(initializer) else {
    panic!("string literal expected");
  };

  assert!(matches!(text, TextRef::Source(_)));
  assert_eq!(ast.text(text), "hello");

  let ast = parse("function f() { var x = 'hi\\nthere'; return x; }", &arena).unwrap();

  let NodeData::Program { statements } = ast.data(ast.root()) else {
    panic!("program expected");
  };
  let NodeData::FunctionDeclaration { body, .. } = ast.data(ast.children(statements)[0]) else {
    panic!("function expected");
  };
  let (_, Some(initializer)) = super::only_var_declarator(&ast, ast.children(body)[0]) else {
    panic!("variable initializer expected");
  };
  let NodeData::StringLiteral { text } = ast.data(initializer) else {
    panic!("string literal expected");
  };

  assert!(matches!(text, TextRef::Pool { .. }));
  assert_eq!(ast.text(text), "hi\nthere");
}

const RETURN_PREFIX: &str = "function f() { return ";

/// 字符串转义在 JS 和 TS 中接受与拒绝相同（tsc `scanner.go` 的 `scanEscapeSequence`），
/// 每个用例在两种模式下各跑一次。
fn parse_both(source: &str, check: impl Fn(Language, Result<Ast<'_, '_>, ParseError>)) {
  for language in [Language::JavaScript, Language::TypeScript] {
    let arena = Bump::new();
    let options = ParseOptions {
      language,
      ..ParseOptions::default()
    };
    check(language, parse_with_options(source, &arena, options));
  }
}

#[test]
fn parses_string_literals() {
  // ES2026 §12.9.4 StringLiteral 与 §12.9.4.2 SV；Test262 对应目录：
  // https://github.com/tc39/test262/tree/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/literals/string
  let cases = [
    ("''", ""),
    (r#""ok""#, "ok"),
    ("'你好'", "你好"),
    (r"'A'", "A"),
    (r"'é中'", "é中"),
    (r"'a\nb\rc\td'", "a\nb\rc\td"),
    (r"'\\'", "\\"),
    (r#""\"'""#, "\"'"),
    (r"'\''", "'"),
    (r"'中A文'", "中A文"),
    // SingleEscapeCharacter（Table 37）
    (r"'\b\f\v'", "\u{8}\u{c}\u{b}"),
    // `\0 [lookahead ∉ DecimalDigit]`
    (r"'\0'", "\0"),
    (r"'\0a'", "\0a"),
    // HexEscapeSequence
    // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/literals/string/S7.8.4_A6.1_T3.js
    (r"'\x41\x7a\xFF'", "Az\u{FF}"),
    // `\u{ CodePoint }`：前导零不限，上限 0x10FFFF
    (r"'\u{41}\u{0000041}'", "AA"),
    (r"'\u{0}'", "\0"),
    (r"'\u{1F600}'", "😀"),
    (r"'\u{10FFFF}'", "\u{10FFFF}"),
    // 代理对合成一个码点；低半也可以写成 `\u{...}`
    (r"'\uD83D\uDE00'", "😀"),
    (r"'\uD83D\u{DE00}'", "😀"),
    (r"'\u{D83D}\uDE00'", "😀"),
    // NonEscapeCharacter 的 SV 是字符本身
    // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/literals/string/S7.8.4_A4.2_T1.js
    (r"'\q\中\$'", "q中$"),
    // LineContinuation 不贡献字符；CRLF 整体算一个行终止符
    // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/literals/string/line-continuation-single.js
    ("'a\\\nb'", "ab"),
    ("'a\\\rb'", "ab"),
    ("'a\\\r\nb'", "ab"),
    ("'a\\\u{2028}b\\\u{2029}c'", "abc"),
    // 未转义的 LS、PS 是字符串内容（ES2019 起）
    ("'a\u{2028}b'", "a\u{2028}b"),
    // 转义之间的原文整段拷贝
    (r"'ab\ncd\t中文\\'", "ab\ncd\t中文\\"),
  ];

  for (literal, expected_value) in cases {
    let source = format!("{RETURN_PREFIX}{literal}; }}");
    parse_both(&source, |language, result| {
      let ast = result.unwrap_or_else(|error| panic!("{language:?} {literal:?}: {error}"));
      let NodeData::Program { statements } = ast.data(ast.root()) else {
        panic!("program expected for {literal:?}");
      };
      let NodeData::FunctionDeclaration { body, .. } = ast.data(ast.children(statements)[0]) else {
        panic!("function expected for {literal:?}");
      };
      let NodeData::ReturnStatement {
        argument: Some(argument),
      } = ast.data(ast.children(body)[0])
      else {
        panic!("return expected for {literal:?}");
      };
      let NodeData::StringLiteral { text } = ast.data(argument) else {
        panic!("string literal expected for {literal:?}");
      };

      let start = RETURN_PREFIX.len();
      let span = ast.span(argument);
      assert_eq!(span, Span::new(start, start + literal.len()), "{literal:?}");
      assert_eq!(ast.source_text(span), literal);
      assert_eq!(ast.text(text), expected_value, "{language:?} {literal:?}");
    });
  }
}

#[test]
fn rejects_malformed_string_literals() {
  // The closing-quote case is inspired by Test262 S7.8.4_A1.2_T1.js.
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/literals/string/S7.8.4_A1.2_T1.js
  // Escape diagnostics point at the backslash, and a malformed escape is
  // reported before any error in the following token.
  let cases = [
    ("'abc", 4, ParseErrorKind::UnterminatedString),
    ("'a\nb'; }", 2, ParseErrorKind::NewlineInStringLiteral),
    ("'a\rb'; }", 2, ParseErrorKind::NewlineInStringLiteral),
    (r"'\u00G0'; }", 1, ParseErrorKind::InvalidUnicodeEscape),
    ("'abc\\", 5, ParseErrorKind::UnterminatedEscape),
    (r"'\u12'; }", 1, ParseErrorKind::ShortUnicodeEscape),
    (r"'\u+041'; }", 1, ParseErrorKind::InvalidUnicodeEscape),
    (r"'\u-041'; }", 1, ParseErrorKind::InvalidUnicodeEscape),
    (r"'ab\u00G0'; }", 3, ParseErrorKind::InvalidUnicodeEscape),
    (r"'ab\u12'; }", 3, ParseErrorKind::ShortUnicodeEscape),
    (r"'\u00G0'@; }", 1, ParseErrorKind::InvalidUnicodeEscape),
    // ES2026 §12.9.4 HexEscapeSequence 需要恰好两位；tsc 的 TS1125。
    (r"'\x0G'; }", 1, ParseErrorKind::InvalidHexEscape),
    (r"'a\x'; }", 2, ParseErrorKind::InvalidHexEscape),
    // `\u{}` 至少一位数字；未闭合是 tsc 的 TS1199。
    (r"'\u{}'; }", 1, ParseErrorKind::InvalidUnicodeEscape),
    // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/literals/string/unicode-escape-no-hex-err-single.js
    (r"'\u'; }", 1, ParseErrorKind::ShortUnicodeEscape),
    (r"'\u{41'; }", 1, ParseErrorKind::ShortUnicodeEscape),
    // ES2026 §12.9.4.1：MV 不得超过 0x10FFFF；tsc 的 TS1198。
    (
      r"'\u{110000}'; }",
      1,
      ParseErrorKind::UnicodeEscapeOutOfRange,
    ),
    (
      r"'\u{FFFFFFFFFFFFFFFF}'; }",
      1,
      ParseErrorKind::UnicodeEscapeOutOfRange,
    ),
  ];

  for (tail, relative_offset, expected_kind) in cases {
    let source = format!("{RETURN_PREFIX}{tail}");
    parse_both(&source, |language, result| {
      let Err(error) = result else {
        panic!("{language:?}: expected a parse error for {tail:?}");
      };
      assert!(error.kind.is_syntax_error(), "{tail:?}");
      assert_eq!(
        (error.offset, &error.kind),
        (RETURN_PREFIX.len() + relative_offset, &expected_kind),
        "{language:?} {tail:?}"
      );
    });
  }
}
