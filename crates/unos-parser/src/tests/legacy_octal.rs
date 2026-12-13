//! 遗留八进制形式：ES2026 §12.9.3 LegacyOctalIntegerLiteral / NonOctalDecimalIntegerLiteral 与
//! §12.9.4 LegacyOctalEscapeSequence / NonOctalDecimalEscapeSequence。
//!
//! 非严格代码中合法（不属于 Annex B）；严格代码中按 §12.9.3.1、§12.9.4.1 是语法错误，序言中
//! 位于 `"use strict"` 之前的指令同样受约束（§11.2.2）。TypeScript 恒为严格，tsc
//! `tsc/internal/scanner/scanner.go` 的 `scanNumber` 报 TS1121、TS1489，`scanEscapeSequence` 报
//! TS1487、TS1488，位置分别是字面量起点与反斜杠（`-012` 时 tsc 把 `-` 计入诊断范围，这里仍指向
//! 数字本身）。用例意图取自 Test262 `2e58f87d` 的 test/language/literals/numeric/legacy-octal-*、
//! non-octal-decimal-integer*、test/language/literals/string/legacy-*，按最小形式手写。

use super::only_var_declarator;
use crate::ast::{Ast, NodeData, NodeId};
use crate::{Language, ParseErrorKind, ParseOptions, SourceType, parse_with_options};
use bumpalo::Bump;

fn options(language: Language, source_type: SourceType) -> ParseOptions {
  ParseOptions {
    language,
    source_type,
    ..ParseOptions::default()
  }
}

fn script() -> ParseOptions {
  options(Language::JavaScript, SourceType::Script)
}

/// `var a = <literal>;` 的初始值。
fn initializer(ast: &Ast<'_, '_>) -> NodeId {
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    panic!("program expected");
  };
  let (_, Some(initializer)) = only_var_declarator(ast, ast.children(statements)[0]) else {
    panic!("variable initializer expected");
  };
  initializer
}

fn assert_error(source: &str, options: ParseOptions, needle: &str, kind: ParseErrorKind) {
  let arena = Bump::new();
  let error = parse_with_options(source, &arena, options).expect_err(source);
  let offset = source.find(needle).expect(needle);
  assert_eq!(
    (error.offset as usize, error.kind),
    (offset, kind),
    "{source:?}"
  );
}

fn escape(character: char) -> ParseErrorKind {
  ParseErrorKind::LegacyEscapeInStrictMode { character }
}

#[test]
fn sloppy_numeric_literal_values() {
  // §12.9.3.3 MV：LegacyOctalIntegerLiteral 按八进制（§12.9.3 OctalDigit），
  // §12.9.3 NonOctalDecimalIntegerLiteral 按十进制，后者属于 DecimalIntegerLiteral，可以接小数与
  // 指数。`0128` 是 §12.9.3 LegacyOctalLikeDecimalIntegerLiteral `012` 加 §12.9.3 NonOctalDigit `8`。
  for (literal, expected) in [
    ("00", 0.0),
    ("07", 7.0),
    ("010", 8.0),
    ("0123", 83.0),
    ("08", 8.0),
    ("09", 9.0),
    ("0128", 128.0),
    ("08.5", 8.5),
    ("09e1", 90.0),
    ("08.", 8.0),
  ] {
    let source = format!("var a = {literal};");
    let arena = Bump::new();
    let ast = parse_with_options(&source, &arena, script()).unwrap();
    let NodeData::NumberLiteral { value } = ast.data(initializer(&ast)) else {
      panic!("number literal expected for {literal}");
    };
    assert_eq!(value, expected, "{literal}");
  }

  // LegacyOctalIntegerLiteral 不含小数部分：`07.x` 是成员访问，`07.5` 是两个相邻的数字。
  let arena = Bump::new();
  let ast = parse_with_options("var a = 07.toString;", &arena, script()).unwrap();
  assert!(matches!(
    ast.data(initializer(&ast)),
    NodeData::StaticMemberExpression { .. }
  ));
  let error = parse_with_options("var a = 07.5;", &arena, script()).unwrap_err();
  assert!(error.kind.is_syntax_error(), "{error}");
  assert_eq!(error.offset as usize, "var a = 07".len());
}

#[test]
fn sloppy_string_escape_values() {
  // §12.9.4.2 SV：LegacyOctalEscapeSequence 中，单独的 §12.9.4 NonZeroOctalDigit（`\1`、`\7a`），
  // §12.9.4 ZeroToThree 后最多再取两位八进制数字，§12.9.4 FourToSeven 后最多一位；`\0` 后接 `8`、
  // `9` 只取 `\0`；§12.9.4 NonOctalDecimalEscapeSequence `\8`、`\9` 的值是数字本身。
  for (literal, expected) in [
    (r"'\1'", "\u{1}"),
    (r"'\00'", "\0"),
    (r"'\08'", "\08"),
    (r"'\101'", "A"),
    (r"'\377'", "\u{FF}"),
    (r"'\400'", "\u{20}0"),
    (r"'\477'", "'7"),
    (r"'\7a'", "\u{7}a"),
    (r"'\8'", "8"),
    (r"'a\9b'", "a9b"),
  ] {
    let source = format!("var a = {literal};");
    let arena = Bump::new();
    let ast = parse_with_options(&source, &arena, script()).unwrap();
    let NodeData::StringLiteral { text } = ast.data(initializer(&ast)) else {
      panic!("string literal expected for {literal}");
    };
    assert_eq!(ast.string_value(text), expected, "{literal}");
  }
}

#[test]
fn strict_code_rejects_legacy_numeric_literals() {
  // ES2026 §12.9.3.1 EE#1：严格代码中的 LegacyOctalIntegerLiteral 与 NonOctalDecimalIntegerLiteral。
  let strict_sources = [
    "'use strict'; var a = 0123;",
    "'use strict'; var a = 08;",
    "'use strict'; var a = 09.5;",
    "'use strict'; var a = 00;",
    "function f() { 'use strict'; return 010; }",
    // class 的所有部分都是严格代码（§15.7.1），包括属性名。
    "class C { m() { return 07; } }",
    "class C { 07() {} }",
    "var o = class { [01]; };",
  ];
  for source in strict_sources {
    let literal = source
      .match_indices('0')
      .find(|&(at, _)| source.as_bytes()[at + 1].is_ascii_digit())
      .map(|(at, _)| &source[at..at + 2])
      .unwrap();
    assert_error(
      source,
      script(),
      literal,
      ParseErrorKind::LegacyNumericLiteral,
    );
  }
  // Module 与 TypeScript 恒为严格。
  for options in [
    options(Language::JavaScript, SourceType::Module),
    options(Language::TypeScript, SourceType::Script),
  ] {
    for (source, needle) in [("var a = 0123;", "0123"), ("var a = -08;", "08")] {
      assert_error(
        source,
        options,
        needle,
        ParseErrorKind::LegacyNumericLiteral,
      );
    }
  }
  // 非遗留形式在严格代码中照常合法。
  let arena = Bump::new();
  let source = "'use strict'; var a = 0, b = 0.5, c = 0e1, d = 0o12, e = 0n;";
  parse_with_options(source, &arena, script()).unwrap();
}

#[test]
fn strict_code_rejects_legacy_escapes() {
  // ES2026 §12.9.4.1 EE#1：严格代码中的 LegacyOctalEscapeSequence 与 NonOctalDecimalEscapeSequence。
  for (source, needle, digit) in [
    (r"'use strict'; var a = '\1';", r"\1", '1'),
    (r"'use strict'; var a = 'x\00';", r"\00", '0'),
    (r"'use strict'; var a = '\08';", r"\08", '0'),
    (r"'use strict'; var a = '\8';", r"\8", '8'),
    (r"'use strict'; var a = 'ok\0 \9';", r"\9", '9'),
    (r"function f() { 'use strict'; return '\7'; }", r"\7", '7'),
    (r"class C { '\1'() {} }", r"\1", '1'),
    (
      r"var o = { m() {}, x: class { m() { '\9'; } } };",
      r"\9",
      '9',
    ),
    // 严格模式指令之后的指令按严格规则解析。
    (r"'use strict'; '\01';", r"\01", '0'),
  ] {
    assert_error(source, script(), needle, escape(digit));
  }
  for options in [
    options(Language::JavaScript, SourceType::Module),
    options(Language::TypeScript, SourceType::Script),
  ] {
    assert_error(r"var a = '\12';", options, r"\12", escape('1'));
    assert_error(r"var a = '\9';", options, r"\9", escape('9'));
  }
  // `\0` 不后接数字时是 SingleEscapeCharacter 之外的合法 `\0` 转义。
  let arena = Bump::new();
  parse_with_options(r"'use strict'; var a = '\0', b = '\0a';", &arena, script()).unwrap();
}

#[test]
fn use_strict_directive_applies_to_preceding_directives() {
  // §11.2.2：含严格模式指令的序言整体是严格代码，先出现的指令中的遗留转义也是语法错误
  // （Test262 legacy-octal-escape-sequence-prologue-strict.js、
  // legacy-non-octal-escape-sequence-*-strict-explicit-pragma.js）。
  for (source, needle, digit) in [
    (r"'\052'; 'use strict';", r"\052", '0'),
    (r"function f() { '\8'; 'use strict'; }", r"\8", '8'),
    (
      r"(function () { 'a'; 'b\1\2'; 'use strict'; });",
      r"\1",
      '1',
    ),
    (r"var f = () => { '\9'; 'use strict'; };", r"\9", '9'),
    (r"var o = { m() { '\7'; 'use strict'; } };", r"\7", '7'),
  ] {
    assert_error(source, script(), needle, escape(digit));
  }

  // 序言结束后的 `'use strict'` 只是表达式语句；不含严格模式指令的序言不受影响。
  let arena = Bump::new();
  for source in [
    r"'\052'; f(); 'use strict';",
    r"function f() { '\8'; 'not strict'; }",
    r"function f() { '\1'; } 'use strict';",
    r"function f() { 'use strict'; } '\1';",
  ] {
    if let Err(error) = parse_with_options(source, &arena, script()) {
      panic!("{source:?} should parse, got {error:?}");
    }
  }
}
