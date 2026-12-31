use super::identifier::{decode_identifier_into, is_name_token};
use super::lexer::Lexer;
use super::string_literal::{CodeUnitSink, LoneSurrogate, decode_string_into};
use super::{ParseErrorKind, TokenKind};
use crate::ast::Span;
use crate::position::{self, Location};
use bumpalo::collections::String as ArenaString;
use std::borrow::Cow;
use std::fmt;

/// 解析器无法判断合法性的输入。
///
/// 目前没有这样的输入，枚举为空，保留给以后尚未实现的语法。支持对应语法后，相应变体会被移除：输入改为
/// 生成 AST，或报告确定的语法错误。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnsupportedSyntax {}

/// 解析诊断：种类加字节偏移。
///
/// 体积固定且是 `Copy`，构造时不做堆分配。涉及名称的诊断（[`ParseErrorKind::has_name`]）
/// 不保存名称，用 [`Self::name`] 或 [`Self::display_with`] 从源码中取回。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParseError {
  pub kind: ParseErrorKind,
  /// 诊断位置在原始源码中的 UTF-8 字节偏移量，从 0 开始。与 [`Span`](crate::ast::Span) 一样
  /// 是 `u32`：超过 `u32::MAX` 字节的源码在入口处报 [`ParseErrorKind::SourceTooLarge`]。
  pub offset: u32,
}

// 语法函数只返回零大小的标记，见 `parser::failure`；lexer 的子扫描函数、查重与正则校验仍按值返回它。
const _: () = assert!(size_of::<ParseError>() <= 16);

impl ParseError {
  /// 诊断涉及的名称，按 StringValue 解码（`\u0061` 取回 `a`；私有名称不含 `#`）。
  ///
  /// `source` 必须是产生该诊断的源码。只有 [`ParseErrorKind::has_name`] 的种类有名称，
  /// 其余返回 `None`。名称不含转义时借用源码，否则解码为新字符串；只在展示诊断时调用。
  ///
  /// ```
  /// use bumpalo::Bump;
  /// use unos_parser::{Language, ParseOptions, parse_with_options};
  ///
  /// let arena = Bump::new();
  /// let source = "let a; let \\u0061;";
  /// let options = ParseOptions::default().with_language(Language::JavaScript);
  /// let error = parse_with_options(source, &arena, options).unwrap_err();
  /// assert_eq!(error.name(source).as_deref(), Some("a"));
  /// assert_eq!(
  ///   error.display_with(source).to_string(),
  ///   "at byte 11: identifier 'a' has already been declared"
  /// );
  /// assert_eq!(error.to_string(), "at byte 11: identifier has already been declared");
  /// ```
  #[cold]
  #[must_use]
  pub fn name<'s>(&self, source: &'s str) -> Option<Cow<'s, str>> {
    let offset = self.offset as usize;
    if !self.kind.has_name() || !source.is_char_boundary(offset) {
      return None;
    }
    let token = Lexer::new(source)
      .with_decorators(true)
      .at_offset(offset)
      .next()
      .ok()?;
    let raw = source.get(token.span.start as usize..token.span.end as usize)?;
    let escaped = token.contains_escape;
    match token.kind {
      TokenKind::PrivateName => Some(decode_name(&raw[1..], escaped)),
      TokenKind::String => Some(decode_string(&raw[1..raw.len() - 1], escaped)),
      // 重复的 `export default` 位于 `export`，或它前面的装饰器
      TokenKind::Export | TokenKind::At if self.kind == ParseErrorKind::DuplicateExport => {
        Some(Cow::Borrowed("default"))
      }
      kind if is_name_token(kind) => Some(decode_name(raw, escaped)),
      _ => None,
    }
  }

  /// 诊断位置的行号、列号与 UTF-16 偏移，按需从 [`Self::offset`] 换算。
  ///
  /// `source` 必须是产生该诊断的源码。只扫描到偏移处为止，不建表；同一份源码要换算多个位置时
  /// 改用 [`LineIndex`](crate::position::LineIndex)。约定见 [`Location`]。
  ///
  /// ```
  /// use bumpalo::Bump;
  /// use unos_parser::{Language, Location, ParseOptions, parse_with_options};
  ///
  /// let arena = Bump::new();
  /// let source = "let s = '😀';\r\nlet s;";
  /// let options = ParseOptions::default().with_language(Language::JavaScript);
  /// let error = parse_with_options(source, &arena, options).unwrap_err();
  /// assert_eq!(error.offset, 21);
  /// assert_eq!(
  ///   error.location(source),
  ///   Location { line: 2, column: 4, utf16_offset: 19 }
  /// );
  /// ```
  #[cold]
  #[must_use]
  pub fn location(&self, source: &str) -> Location {
    position::locate(source, self.offset)
  }

  /// 带名称的完整文案，例如 `at byte 4: reserved word 'null' cannot be used as an identifier`。
  /// `source` 必须是产生该诊断的源码；[`Display`](fmt::Display) 本身不读源码，省略名称。
  /// 需要行列号时用 [`Self::location`]。
  #[must_use]
  pub fn display_with<'a>(&'a self, source: &'a str) -> impl fmt::Display + 'a {
    struct WithOffset<'a>(Message<'a>);
    impl fmt::Display for WithOffset<'_> {
      fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "at byte {}: {}", self.0.error.offset, self.0)
      }
    }
    WithOffset(self.message(source))
  }

  /// 同 [`Self::display_with`]，但不带位置。
  pub(crate) fn message<'a>(&'a self, source: &'a str) -> Message<'a> {
    Message {
      error: self,
      source,
    }
  }

  /// 诊断涉及的范围：从 [`Self::offset`] 开始的 token。那里不是 token 的起点（空白、注释、正则与模板的
  /// 内部等）或 token 有错时是一个字符，在源码末尾时是空范围。
  ///
  /// 诊断通常位于 parser 扫描过的 token，重扫与解析同阶。空白与注释不重扫：它们不是诊断涉及的内容，
  /// 却可能很长。
  #[cold]
  pub(crate) fn span(&self, source: &str) -> Span {
    let start = self.offset as usize;
    let rest = source.get(start..).unwrap_or_default();
    let is_comment = rest.starts_with("//") || rest.starts_with("/*");
    let Some(first) = rest.chars().next() else {
      return Span::from_source_offsets(start, start);
    };
    if !is_comment
      && !first.is_whitespace()
      && let Ok(token) = Lexer::new(source)
        .with_decorators(true)
        .at_offset(start)
        .next()
      && token.span.start == self.offset
    {
      return token.span;
    }
    Span::from_source_offsets(start, start + first.len_utf8())
  }
}

/// [`ParseError::message`] 的结果。
pub(crate) struct Message<'a> {
  error: &'a ParseError,
  source: &'a str,
}

impl fmt::Display for Message<'_> {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    let name = self.error.name(self.source);
    self.error.kind.fmt_name(f, name.as_deref())
  }
}

pub(super) fn decode_name(raw: &str, escaped: bool) -> Cow<'_, str> {
  if !escaped {
    return Cow::Borrowed(raw);
  }
  let arena = bumpalo::Bump::new();
  let mut out = ArenaString::new_in(&arena);
  decode_identifier_into(raw, &mut out);
  Cow::Owned(out.as_str().to_owned())
}

/// 字符串的 StringValue；孤立代理项显示为 U+FFFD。
fn decode_string(raw: &str, escaped: bool) -> Cow<'_, str> {
  struct Lossy(String);
  impl CodeUnitSink for Lossy {
    fn push_str(&mut self, text: &str) {
      self.0.push_str(text);
    }
    fn push_char(&mut self, ch: char) {
      self.0.push(ch);
    }
    fn push_surrogate(&mut self, _unit: u16) -> Result<(), LoneSurrogate> {
      self.0.push(char::REPLACEMENT_CHARACTER);
      Ok(())
    }
  }
  if !escaped {
    return Cow::Borrowed(raw);
  }
  let mut out = Lossy(String::new());
  // 转义已在扫描时校验；这里不会失败
  let _ = decode_string_into(raw, &mut out);
  Cow::Owned(out.0)
}

impl fmt::Display for UnsupportedSyntax {
  fn fmt(&self, _: &mut fmt::Formatter<'_>) -> fmt::Result {
    match *self {}
  }
}

impl fmt::Display for ParseError {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    write!(f, "at byte {}: {}", self.offset, self.kind)
  }
}

impl std::error::Error for ParseError {}

#[cfg(test)]
mod tests {
  use super::{ParseError, ParseErrorKind, TokenKind};
  use crate::{Language, ParseOptions, SourceType, parse_with_options};

  #[test]
  fn names_are_recovered_from_the_source() {
    // 每种带名称的诊断各一例；名称按解码后的值取回，私有名称不含 `#`，字符串取 StringValue。
    let script = ParseOptions::default();
    let module = script.with_source_type(SourceType::Module);
    let cases = [
      (
        r"var \u0069f;",
        script,
        ParseErrorKind::ReservedWordAsIdentifier,
        "if",
      ),
      (
        "function f(a, a) {}",
        module,
        ParseErrorKind::DuplicateParameter,
        "a",
      ),
      (
        "let eval;",
        module,
        ParseErrorKind::RestrictedBindingIdentifier,
        "eval",
      ),
      (
        "arguments++;",
        module,
        ParseErrorKind::RestrictedUpdateIdentifier,
        "arguments",
      ),
      (
        "(ev\\u0061l) = 1;",
        module,
        ParseErrorKind::RestrictedAssignmentIdentifier,
        "eval",
      ),
      ("delete x;", module, ParseErrorKind::DeleteOfIdentifier, "x"),
      ("a: { a: ; }", script, ParseErrorKind::DuplicateLabel, "a"),
      (
        r"let a; let \u0061;",
        script,
        ParseErrorKind::Redeclaration,
        "a",
      ),
      (
        r"import x from 'm' with { type: 'json', 'ty\u0070e': 'json' };",
        module,
        ParseErrorKind::DuplicateImportAttribute,
        "type",
      ),
      (
        "export default 1; export default 2;",
        module,
        ParseErrorKind::DuplicateExport,
        "default",
      ),
      (
        "var x; export { x as 'y z' }; export { x as 'y z' };",
        module,
        ParseErrorKind::DuplicateExport,
        "y z",
      ),
      (
        "export { a };",
        module,
        ParseErrorKind::UndeclaredExport,
        "a",
      ),
      (
        "class C { m() { this.#x; } }",
        script,
        ParseErrorKind::UndeclaredPrivateName,
        "x",
      ),
      (
        r"class C { #\u0078; #x; }",
        script,
        ParseErrorKind::DuplicatePrivateName,
        "x",
      ),
    ];
    for (source, options, kind, name) in cases {
      let arena = bumpalo::Bump::new();
      let Err(error) =
        parse_with_options(source, &arena, options.with_language(Language::JavaScript))
      else {
        panic!("expected an error for {source:?}");
      };
      assert_eq!(error.kind, kind, "{source:?}");
      assert!(kind.has_name(), "{kind:?}");
      assert_eq!(error.name(source).as_deref(), Some(name), "{source:?}");
      let full = error.display_with(source).to_string();
      assert!(
        full.contains(&format!("'{name}'")) || full.contains(&format!("'#{name}'")),
        "{full}"
      );
    }
    // 不带名称的种类、越界或不在字符边界的偏移都返回 `None`
    let error = ParseError {
      offset: 0,
      kind: ParseErrorKind::ExpectedExpression,
    };
    assert_eq!(error.name("x"), None);
    let error = ParseError {
      offset: 99,
      kind: ParseErrorKind::Redeclaration,
    };
    assert_eq!(error.name("x"), None);
    let error = ParseError {
      offset: 1,
      kind: ParseErrorKind::Redeclaration,
    };
    assert_eq!(error.name("α"), None);
  }

  #[test]
  fn display_omits_names_and_display_with_restores_them() {
    let source = "let a; let a;";
    let error = ParseError {
      offset: 11,
      kind: ParseErrorKind::Redeclaration,
    };
    assert_eq!(
      error.to_string(),
      "at byte 11: identifier has already been declared"
    );
    assert_eq!(
      error.display_with(source).to_string(),
      "at byte 11: identifier 'a' has already been declared"
    );
    // 不带名称的种类两者相同
    let error = ParseError {
      offset: 4,
      kind: ParseErrorKind::ExpectedExpression,
    };
    assert_eq!(
      error.display_with("var = 1;").to_string(),
      error.to_string()
    );
  }

  #[test]
  fn spans_cover_the_token_at_the_offset() {
    let cases = [
      // 整个 token，含转义、私有名称与没有内插的模板
      ("let foo;", 4, "foo"),
      (r"\u0061b + 1", 0, r"\u0061b"),
      ("this.#x;", 5, "#x"),
      ("a 'b c' d", 2, "'b c'"),
      ("`a b` c", 0, "`a b`"),
      ("a >>= b", 2, ">"),
      ("@a class B {}", 0, "@"),
      // 有错误的 token、空白与注释只取一个字符
      ("'汉字", 0, "'"),
      ("a\u{3000}b", 1, "\u{3000}"),
      ("a  b", 1, " "),
      ("/* a */ b", 0, "/"),
      ("// a", 0, "/"),
      // 源码末尾
      ("let a =", 7, ""),
      ("", 0, ""),
    ];
    for (source, offset, expected) in cases {
      let error = ParseError {
        offset,
        kind: ParseErrorKind::ExpectedExpression,
      };
      let span = error.span(source);
      assert_eq!(span.start, offset, "{source:?}");
      assert_eq!(
        &source[span.start as usize..span.end as usize],
        expected,
        "{source:?}"
      );
    }
  }

  #[test]
  fn formats_fixed_error_with_offset() {
    let error = ParseError {
      offset: 7,
      kind: ParseErrorKind::ExpectedExpression,
    };
    assert_eq!(error.to_string(), "at byte 7: expected expression");
  }

  #[test]
  fn formats_expected_and_found_tokens() {
    let error = ParseError {
      offset: 23,
      kind: ParseErrorKind::UnexpectedToken {
        expected: TokenKind::Semi,
        found: TokenKind::RBrace,
      },
    };

    assert_eq!(error.to_string(), "at byte 23: expected `;`, found `}`");
  }

  #[test]
  fn formats_dynamic_details() {
    let cases = [
      (
        ParseErrorKind::ReservedWordAsIdentifier,
        "at byte 7: reserved word cannot be used as an identifier",
      ),
      (
        ParseErrorKind::LegacyEscapeInStrictMode { character: '1' },
        r"at byte 7: legacy escape sequence `\1` is not allowed in strict mode code",
      ),
      (
        ParseErrorKind::InvalidCharacter { character: '\u{1}' },
        r"at byte 7: invalid character '\u{1}'",
      ),
      (
        ParseErrorKind::NestingTooDeep { limit: 3 },
        "at byte 7: nesting depth exceeds the parser limit of 3",
      ),
    ];

    for (kind, expected) in cases {
      let error = ParseError { offset: 7, kind };
      assert_eq!(error.to_string(), expected);
    }
  }

  #[test]
  fn only_definite_rule_violations_are_syntax_errors() {
    for kind in [
      ParseErrorKind::SourceTooLarge,
      ParseErrorKind::NestingTooDeep { limit: 1 },
    ] {
      assert!(!kind.is_syntax_error(), "{kind:?}");
    }
    for kind in [
      ParseErrorKind::ExpectedExpression,
      ParseErrorKind::InvalidCharacter { character: '\u{1}' },
      ParseErrorKind::IdentifierStartAfterNumericLiteral,
      ParseErrorKind::InvalidNumericSeparator,
      ParseErrorKind::ExpectedDigit,
      ParseErrorKind::UnexpectedToken {
        expected: TokenKind::Semi,
        found: TokenKind::Number,
      },
      ParseErrorKind::ReservedWordAsIdentifier,
      ParseErrorKind::MissingCatchOrFinally,
    ] {
      assert!(kind.is_syntax_error(), "{kind:?}");
    }
  }
}
