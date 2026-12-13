use crate::ast::{Ast, NodeData, Span, StringRef, StringValue};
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

  assert!(matches!(text, StringRef::Source(_)));
  assert_eq!(ast.string_value(text), "hello");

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

  assert!(matches!(text, StringRef::Pool { .. }));
  assert_eq!(ast.string_value(text), "hi\nthere");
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
  // ES2026 §12.9.4 StringLiteral 与 §12.9.4.2 SV。§12.9.4 DoubleStringCharacters 与
  // §12.9.4 SingleStringCharacters 由 §12.9.4 DoubleStringCharacter、§12.9.4 SingleStringCharacter
  // 组成：字符本身、§12.9.4 LineContinuation 或 `\` §12.9.4 EscapeSequence。转义逐类：
  // §12.9.4 CharacterEscapeSequence 是 §12.9.4 SingleEscapeCharacter 或 §12.9.4 NonEscapeCharacter
  // （不是 §12.9.4 EscapeCharacter 的字符），`\0`，HexEscapeSequence，§12.9.4 UnicodeEscapeSequence
  // （§12.9.4 Hex4Digits 或 `{ CodePoint }`）。Test262 对应目录：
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
      assert_eq!(
        ast.string_value(text),
        expected_value,
        "{language:?} {literal:?}"
      );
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
        (error.offset as usize, &error.kind),
        (RETURN_PREFIX.len() + relative_offset, &expected_kind),
        "{language:?} {tail:?}"
      );
    });
  }
}

#[test]
fn string_bodies_stop_only_on_their_own_delimiters() {
  // ES2026 §12.9.4 StringLiteral：DoubleStringCharacter、SingleStringCharacter 排除各自的引号、
  // `\`、LF、CR；另一种引号、LS、PS 与其他非 ASCII 字符都是字符串内容。lexer 用 `position`
  // 整段跳过主体，停止字节落在主体的不同位置时都要命中。
  let filler = |len: usize| "x".repeat(len);
  for len in [0, 1, 15, 16, 17, 31, 32, 33] {
    for quote in ['\'', '"'] {
      let other = if quote == '\'' { '"' } else { '\'' };
      let body = format!(
        "{}{other}\u{2014}\u{2028}\u{2029}中{}",
        filler(len),
        filler(len)
      );
      let literal = format!("{quote}{body}{quote}");
      let source = format!("{RETURN_PREFIX}{literal}; }}");
      parse_both(&source, |language, result| {
        let ast = result.unwrap_or_else(|error| panic!("{language:?} {literal:?}: {error}"));
        let text = returned_string(&ast);
        assert!(matches!(text, StringRef::Source(_)), "{literal:?}");
        assert_eq!(
          ast.string_value(text),
          body.as_str(),
          "{language:?} {literal:?}"
        );
      });

      // 转义前后都是长原文：转义之后继续整段跳过，解码时两侧原文整段拷贝。
      let literal = format!("{quote}{}\\n{}\\{quote}{quote}", filler(len), filler(len));
      let source = format!("{RETURN_PREFIX}{literal}; }}");
      let expected = format!("{}\n{}{quote}", filler(len), filler(len));
      parse_both(&source, |language, result| {
        let ast = result.unwrap_or_else(|error| panic!("{language:?} {literal:?}: {error}"));
        assert_eq!(
          ast.string_value(returned_string(&ast)),
          expected.as_str(),
          "{language:?} {literal:?}"
        );
      });

      // 错误位置逐字节核对：未闭合时指向源码末尾，换行指向 LF、CR 本身，转义指向反斜杠。
      let cases = [
        (
          format!("{quote}{}", filler(len)),
          1 + len,
          ParseErrorKind::UnterminatedString,
        ),
        (
          format!("{quote}{}\n{quote}; }}", filler(len)),
          1 + len,
          ParseErrorKind::NewlineInStringLiteral,
        ),
        (
          format!("{quote}{}\r{quote}; }}", filler(len)),
          1 + len,
          ParseErrorKind::NewlineInStringLiteral,
        ),
        (
          format!("{quote}{}\\x0G{quote}; }}", filler(len)),
          1 + len,
          ParseErrorKind::InvalidHexEscape,
        ),
      ];
      for (tail, relative_offset, expected_kind) in cases {
        let source = format!("{RETURN_PREFIX}{tail}");
        parse_both(&source, |language, result| {
          let Err(error) = result else {
            panic!("{language:?}: expected a parse error for {tail:?}");
          };
          assert_eq!(
            (error.offset as usize, &error.kind),
            (RETURN_PREFIX.len() + relative_offset, &expected_kind),
            "{language:?} {tail:?}"
          );
        });
      }
    }
  }
}

/// `return` 语句中的字符串字面量。
fn returned_string(ast: &Ast<'_, '_>) -> StringRef {
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    panic!("program expected");
  };
  let NodeData::FunctionDeclaration { body, .. } = ast.data(ast.children(statements)[0]) else {
    panic!("function expected");
  };
  let NodeData::ReturnStatement {
    argument: Some(argument),
  } = ast.data(ast.children(body)[0])
  else {
    panic!("return expected");
  };
  let NodeData::StringLiteral { text } = ast.data(argument) else {
    panic!("string literal expected");
  };
  text
}

#[test]
fn lone_surrogate_escapes_are_kept_as_wtf8() {
  // ES2026 §12.9.4.2 SV：字符串值是 UTF-16 码元序列，孤立代理项合法，存为 WTF-8（见
  // `StringRef`）。tsc `scanEscapeSequence` 同样接受。Test262：
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/built-ins/String/prototype/isWellFormed/returns-boolean.js
  for (literal, expected) in [
    (r"'\uD800'", &[0xD800][..]),
    (r"'\u{DC00}'", &[0xDC00]),
    // 反序的一对不能合成码点。
    (r"'\uDE00\uD83D'", &[0xDE00, 0xD83D]),
    (r"'a\uD83Dx'", &[0x61, 0xD83D, 0x78]),
    (r"'\uD83DA'", &[0xD83D, 0x41]),
    (r"'\uD83DA'", &[0xD83D, 0x41]),
    (r"'é\uD800中'", &[0xE9, 0xD800, 0x4E2D]),
    // 高代理项之后的一对照常合成。
    (r"'\uD83D😀'", &[0xD83D, 0xD83D, 0xDE00]),
    // 两个代理项之间隔着其他码元，不相邻。
    (r"'\uD83D\n\uDE00'", &[0xD83D, 0x0A, 0xDE00]),
  ] {
    let source = format!("{RETURN_PREFIX}{literal}; }}");
    parse_both(&source, |language, result| {
      let ast = result.unwrap_or_else(|error| panic!("{language:?} {literal:?}: {error}"));
      let text = returned_string(&ast);
      assert!(matches!(text, StringRef::Wtf8 { .. }), "{literal:?}");
      let value = ast.string_value(text);
      assert!(!value.is_well_formed(), "{literal:?}");
      assert_eq!(
        value.encode_utf16().collect::<Vec<_>>(),
        expected,
        "{literal:?}"
      );
    });
  }
}

#[test]
fn surrogates_split_by_a_line_continuation_still_pair() {
  // ES2026 §12.9.4.2：LineContinuation 的 SV 为空，两侧的高、低代理项在 SV 中相邻，组成合法的
  // 代理对，值是良构的 Unicode，与 `'😀'` 相同，存进 UTF-8 字符串池。
  for literal in ["'\\uD83D\\\n\\uDE00'", "'\\uD83D\\\r\n\\u{DE00}'"] {
    let source = format!("{RETURN_PREFIX}{literal}; }}");
    parse_both(&source, |language, result| {
      let ast = result.unwrap_or_else(|error| panic!("{language:?} {literal:?}: {error}"));
      let text = returned_string(&ast);
      assert!(matches!(text, StringRef::Pool { .. }), "{literal:?}");
      assert_eq!(ast.string_value(text), "😀", "{literal:?}");
    });
  }
}

#[test]
fn lone_surrogates_and_legacy_escapes_in_strict_code() {
  // ES2026 §12.9.4.1：孤立代理项不影响严格代码中遗留转义的早期错误，位置仍是该反斜杠。
  let source = format!("{RETURN_PREFIX}'\\uD800\\1'; }}");
  let arena = Bump::new();
  let options = ParseOptions {
    language: Language::TypeScript,
    ..ParseOptions::default()
  };
  let error = parse_with_options(&source, &arena, options).unwrap_err();
  assert_eq!(
    (error.offset as usize, error.kind),
    (
      RETURN_PREFIX.len() + 7,
      ParseErrorKind::LegacyEscapeInStrictMode { character: '1' }
    )
  );
}

#[test]
fn string_values_hold_lone_surrogates_side_by_side() {
  // 多个字符串交错进入两个池：UTF-8 池与 WTF-8 池各自连续，引用互不干扰。
  let arena = Bump::new();
  let source = r"var a = '\n', b = '\uD800', c = '\t', d = 'x\uDFFF';";
  let ast = parse(source, &arena).unwrap();
  let values: Vec<_> = ast
    .node_data()
    .iter()
    .filter_map(|data| match *data {
      NodeData::StringLiteral { text } => Some(ast.string_value(text)),
      _ => None,
    })
    .collect();
  assert_eq!(
    values,
    [
      StringValue::Utf8("\n"),
      StringValue::Wtf8(b"\xED\xA0\x80"),
      StringValue::Utf8("\t"),
      StringValue::Wtf8(b"x\xED\xBF\xBF"),
    ]
  );
  assert_eq!(format!("{:?}", values[3]), r#""x\u{dfff}""#);
}
