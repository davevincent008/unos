//! 字符串字面量的转义（ES2026 §12.9.4 StringLiteral、§12.9.4.2 SV）。
//!
//! TypeScript 对应 `tsc/internal/scanner/scanner.go` 的 `scanEscapeSequence`。遗留八进制与
//! `\8`、`\9` 转义在词法上总是接受，严格代码（含恒为严格的 TypeScript）中由 parser 拒绝。
//!
//! SV 是 UTF-16 码元序列，可以含孤立代理项（`'\uD800'`）。这样的值存不进 UTF-8 字符串池：
//! 解码先按 UTF-8 写入，遇到孤立代理项就中止（[`LoneSurrogate`]），由调用方改用冷路径
//! [`Wtf8Sink`] 重新解码，写入 AST 的 WTF-8 池。

use super::{ParseError, ParseErrorKind};
use crate::ast::source_offset;
use bumpalo::collections::{String as ArenaString, Vec as ArenaVec};

/// 一个转义的 SV。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Escape {
  /// 续行（LineContinuation），不贡献任何码元。
  Empty,
  Char(char),
  /// 没有与紧随的 `\u` 转义配对的代理码元（`0xD800..=0xDFFF`）。
  Surrogate(u16),
}

/// 解码遇到了 UTF-8 输出存不下的孤立代理项。
#[derive(Debug)]
pub(super) struct LoneSurrogate;

/// 解码的输出：UTF-8 字符串池，或冷路径上的 WTF-8 池。
pub(super) trait CodeUnitSink {
  fn push_str(&mut self, text: &str);
  fn push_char(&mut self, ch: char);
  /// 写入孤立代理项；输出不能表示它时返回 [`LoneSurrogate`]，解码就此中止。
  fn push_surrogate(&mut self, unit: u16) -> Result<(), LoneSurrogate>;
}

impl CodeUnitSink for ArenaString<'_> {
  #[inline]
  fn push_str(&mut self, text: &str) {
    ArenaString::push_str(self, text);
  }
  #[inline]
  fn push_char(&mut self, ch: char) {
    self.push(ch);
  }
  #[inline]
  fn push_surrogate(&mut self, _unit: u16) -> Result<(), LoneSurrogate> {
    Err(LoneSurrogate)
  }
}

/// 把一个值以 WTF-8 追加到 AST 的 WTF-8 池：代理码元写成三字节的 `ED A0..BF 80..BF`。
///
/// 高代理项与随后的低代理项之间若没有其他码元（例如只隔着续行：`'\uD83D\<LF>\uDCA9'`），
/// 它们在 SV 中相邻，合成一个码点写成四字节 UTF-8，与直接写成代理对的转义得到相同的字节。
pub(super) struct Wtf8Sink<'a, 'arena> {
  out: &'a mut ArenaVec<'arena, u8>,
  /// 本值在 `out` 中的起点，合并代理对时不越过它。
  start: usize,
  /// 尚未配对的代理项个数。
  lone: usize,
}

impl<'a, 'arena> Wtf8Sink<'a, 'arena> {
  pub(super) fn new(out: &'a mut ArenaVec<'arena, u8>) -> Self {
    let start = out.len();
    Self {
      out,
      start,
      lone: 0,
    }
  }

  /// 值中是否还有孤立代理项；没有时写入的字节是合法 UTF-8。
  pub(super) fn has_lone_surrogates(&self) -> bool {
    self.lone > 0
  }
}

impl CodeUnitSink for Wtf8Sink<'_, '_> {
  fn push_str(&mut self, text: &str) {
    self.out.extend_from_slice(text.as_bytes());
  }
  fn push_char(&mut self, ch: char) {
    self
      .out
      .extend_from_slice(ch.encode_utf8(&mut [0; 4]).as_bytes());
  }
  fn push_surrogate(&mut self, unit: u16) -> Result<(), LoneSurrogate> {
    let len = self.out.len();
    if (0xDC00..=0xDFFF).contains(&unit)
      && len >= self.start + 3
      && let [0xED, second @ 0xA0..=0xAF, third] = self.out[len - 3..]
    {
      let high = 0xD000 | (u32::from(second & 0x3F) << 6) | u32::from(third & 0x3F);
      let combined = 0x10000 + ((high - 0xD800) << 10) + (u32::from(unit) - 0xDC00);
      self.out.truncate(len - 3);
      self.lone -= 1;
      self.push_char(char::from_u32(combined).expect("valid surrogate pair"));
      return Ok(());
    }
    let unit = u32::from(unit);
    // 代理码元都在 0xD800..=0xDFFF，按三字节 UTF-8 的位型编码，截断都在 u8 范围内。
    let bytes = [
      0xE0 | (unit >> 12),
      0x80 | ((unit >> 6) & 0x3F),
      0x80 | (unit & 0x3F),
    ]
    .map(|byte| u8::try_from(byte).expect("three-byte sequence"));
    self.out.extend_from_slice(&bytes);
    self.lone += 1;
    Ok(())
  }
}

/// 读取一个字符串转义。cursor 指向反斜杠；成功后指向整个转义之后。
///
/// 错误位置指向反斜杠，只有源码末尾的反斜杠报告其后缺失的转义字符。
pub(super) fn read_string_escape(source: &str, cursor: &mut usize) -> Result<Escape, ParseError> {
  let start = *cursor;
  let bytes = source.as_bytes();
  debug_assert_eq!(bytes.get(start), Some(&b'\\'));

  let error = |kind| ParseError {
    offset: source_offset(start),
    kind,
  };
  let Some(&escape) = bytes.get(start + 1) else {
    return Err(ParseError {
      offset: source_offset(start + 1),
      kind: ParseErrorKind::UnterminatedEscape,
    });
  };

  // SingleEscapeCharacter 及其 SV 见 ES2026 Table 37。
  let (value, end) = match escape {
    b'n' => (Some('\n'), start + 2),
    b'r' => (Some('\r'), start + 2),
    b't' => (Some('\t'), start + 2),
    b'b' => (Some('\u{8}'), start + 2),
    b'f' => (Some('\u{c}'), start + 2),
    b'v' => (Some('\u{b}'), start + 2),
    b'\\' | b'"' | b'\'' => (Some(char::from(escape)), start + 2),
    // `\0 [lookahead ∉ DecimalDigit]`
    b'0' if !bytes.get(start + 2).is_some_and(u8::is_ascii_digit) => (Some('\0'), start + 2),
    // LegacyOctalEscapeSequence（ES2026 §12.9.4、§12.9.4.2 SV）：`[0-3]` 后最多再取两位八进制数字，
    // `[4-7]` 后最多一位；`\0` 后接 `8`、`9` 只取 `\0`（`0 [lookahead ∈ { 8, 9 }]`）。严格代码中的
    // 拒绝由 parser 判定（见 [`legacy_escape_digit`]），lexer 不区分严格性。
    b'0'..=b'7' => {
      let max_len = if escape <= b'3' { 3 } else { 2 };
      let mut value = u32::from(escape - b'0');
      let mut end = start + 2;
      while end - (start + 1) < max_len
        && let Some(&digit @ b'0'..=b'7') = bytes.get(end)
      {
        value = value * 8 + u32::from(digit - b'0');
        end += 1;
      }
      // 至多 0o377，总是合法标量值。
      (char::from_u32(value), end)
    }
    // NonOctalDecimalEscapeSequence：SV 是数字本身。
    b'8' | b'9' => (Some(char::from(escape)), start + 2),
    b'x' => {
      let value = read_hex_digits(bytes, start + 2, 2)
        .ok_or_else(|| error(ParseErrorKind::InvalidHexEscape))?;
      // 两位十六进制数字不超过 0xFF，总是合法标量值。
      (char::from_u32(value), start + 4)
    }
    b'u' => {
      let (value, end) = read_unicode_escape_sequence(bytes, start)?;
      *cursor = end;
      return Ok(value);
    }
    // LineContinuation：`\` 后接 LF、CR 或 CRLF，CRLF 整体算一个行终止符。
    b'\n' => (None, start + 2),
    b'\r' => {
      let end = if bytes.get(start + 2) == Some(&b'\n') {
        start + 3
      } else {
        start + 2
      };
      (None, end)
    }
    // NonEscapeCharacter 与 ASCII 外的 SourceCharacter，包括作为续行的 LS、PS。
    _ => {
      let ch = source[start + 1..]
        .chars()
        .next()
        .expect("byte index is inside the source");
      let value = (!matches!(ch, '\u{2028}' | '\u{2029}')).then_some(ch);
      (value, start + 1 + ch.len_utf8())
    }
  };

  *cursor = end;
  Ok(value.map_or(Escape::Empty, Escape::Char))
}

/// `at` 处反斜杠开始的转义若是 LegacyOctalEscapeSequence 或 NonOctalDecimalEscapeSequence
/// （ES2026 §12.9.4），返回反斜杠后的数字；`\0 [lookahead ∉ DecimalDigit]` 不算。
///
/// 严格代码（§12.9.4.1）与模板（§12.9.6 NotEscapeSequence）都拒绝这两种转义，诊断指向反斜杠。
#[inline]
pub(super) fn legacy_escape_digit(bytes: &[u8], at: usize) -> Option<u8> {
  debug_assert_eq!(bytes.get(at), Some(&b'\\'));
  match bytes.get(at + 1)? {
    b'0' if !bytes.get(at + 2).is_some_and(u8::is_ascii_digit) => None,
    &digit @ b'0'..=b'9' => Some(digit),
    _ => None,
  }
}

/// 字符串内容 `raw`（不含两侧引号，转义已由 lexer 验证）中首个遗留转义的反斜杠偏移与数字，
/// 见 [`legacy_escape_digit`]。只用于序言指令的追溯检查，不在热路径上。
pub(super) fn first_legacy_escape(raw: &str) -> Option<(usize, u8)> {
  let bytes = raw.as_bytes();
  let mut cursor = 0;
  while let Some(relative) = bytes[cursor..].iter().position(|&byte| byte == b'\\') {
    let backslash = cursor + relative;
    if let Some(digit) = legacy_escape_digit(bytes, backslash) {
      return Some((backslash, digit));
    }
    cursor = backslash;
    read_string_escape(raw, &mut cursor).expect("the lexer validated string escapes");
  }
  None
}

/// 读取从 `start` 处反斜杠开始的 `\u` 转义，返回 SV 和转义之后的位置。
///
/// 高代理项后紧跟低代理项转义时合成一个码点；其余代理码元是孤立代理项
/// （[`Escape::Surrogate`]）。高代理项后的 `\u` 转义格式错误时不在这里报告，留给读取它的下一次调用，
/// 诊断同样指向它的反斜杠。
fn read_unicode_escape_sequence(bytes: &[u8], start: usize) -> Result<(Escape, usize), ParseError> {
  let (code, end) = read_code_unit_escape(bytes, start).map_err(|kind| ParseError {
    offset: source_offset(start),
    kind,
  })?;
  let value = match code {
    0xD800..=0xDBFF => {
      if bytes.get(end..end + 2) == Some(b"\\u")
        && let Ok((low @ 0xDC00..=0xDFFF, low_end)) = read_code_unit_escape(bytes, end)
      {
        let combined = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
        let ch = char::from_u32(combined).expect("valid surrogate pair");
        return Ok((Escape::Char(ch), low_end));
      }
      Escape::Surrogate(u16::try_from(code).expect("surrogate code unit"))
    }
    0xDC00..=0xDFFF => Escape::Surrogate(u16::try_from(code).expect("surrogate code unit")),
    code => Escape::Char(char::from_u32(code).expect("non-surrogate code point")),
  };
  Ok((value, end))
}

/// 读取 `\uXXXX` 或 `\u{X...}` 的数值（可能是代理码元），返回数值和转义之后的位置。
fn read_code_unit_escape(bytes: &[u8], start: usize) -> Result<(u32, usize), ParseErrorKind> {
  debug_assert_eq!(bytes.get(start..start + 2), Some(&b"\\u"[..]));
  let digits_start = start + 2;

  if bytes.get(digits_start) != Some(&b'{') {
    return read_hex_digits(bytes, digits_start, 4)
      .map(|value| (value, digits_start + 4))
      .ok_or_else(|| short_or_invalid(bytes, digits_start, 4));
  }

  // `\u{ CodePoint }`：至少一位十六进制数字，值不超过 0x10FFFF；前导零不限。
  let mut value = 0_u32;
  let mut i = digits_start + 1;
  loop {
    match bytes.get(i).copied() {
      Some(b'}') if i > digits_start + 1 => return Ok((value, i + 1)),
      Some(byte) if byte.is_ascii_hexdigit() => {
        value = value * 16 + hex_value(byte);
        if value > 0x10FFFF {
          return Err(ParseErrorKind::UnicodeEscapeOutOfRange);
        }
        i += 1;
      }
      None | Some(b'\'' | b'"' | b'\n' | b'\r') => return Err(ParseErrorKind::ShortUnicodeEscape),
      Some(_) => return Err(ParseErrorKind::InvalidUnicodeEscape),
    }
  }
}

/// `\uXXXX` 读取失败时区分诊断：数字不足就遇到引号、换行或源码末尾算“过短”，否则算格式错误。
fn short_or_invalid(bytes: &[u8], start: usize, count: usize) -> ParseErrorKind {
  let first_bad = (start..start + count)
    .find(|&i| !bytes.get(i).is_some_and(u8::is_ascii_hexdigit))
    .expect("some digit was not hexadecimal");
  match bytes.get(first_bad) {
    None | Some(b'\'' | b'"' | b'\n' | b'\r') => ParseErrorKind::ShortUnicodeEscape,
    Some(_) => ParseErrorKind::InvalidUnicodeEscape,
  }
}

/// 恰好读取 `count` 个 ASCII 十六进制数字。不能用 `from_str_radix`，它会接受前导 `+`。
fn read_hex_digits(bytes: &[u8], start: usize, count: usize) -> Option<u32> {
  let digits = bytes.get(start..start + count)?;
  digits.iter().try_fold(0, |value, &byte| {
    byte
      .is_ascii_hexdigit()
      .then(|| value * 16 + hex_value(byte))
  })
}

#[inline]
fn hex_value(byte: u8) -> u32 {
  char::from(byte)
    .to_digit(16)
    .expect("caller checked the hex digit")
}

/// [`decode_template_into`] 中止的原因。
#[derive(Debug)]
pub(super) enum TemplateDecodeError {
  /// 转义不合法，见 [`decode_template_into`]。
  Invalid(ParseError),
  /// 输出不能表示孤立代理项。
  LoneSurrogate,
}

impl From<ParseError> for TemplateDecodeError {
  fn from(error: ParseError) -> Self {
    Self::Invalid(error)
  }
}

/// 把模板字符 `source[start..end]`（不含界定符）的 TV 追加到 `out`（ES2026 §12.9.6.1）。
///
/// 与字符串的差别：CR、CRLF 规范化为 LF；`\0` 后接十进制数字与 `\1`～`\9` 是 NotEscapeSequence，
/// 报 [`ParseErrorKind::DigitEscapeInTemplate`]。其余格式错误的转义沿用字符串的诊断，位置都是
/// 反斜杠；它们与前者都是语法错误，带标签的模板据此让 cooked 缺省。孤立代理项是合法的 TV，
/// `out` 不能表示时中止，见 [`CodeUnitSink::push_surrogate`]。转义之间的原文按整段拷贝。
pub(super) fn decode_template_into(
  source: &str,
  start: usize,
  end: usize,
  out: &mut impl CodeUnitSink,
) -> Result<(), TemplateDecodeError> {
  let bytes = source.as_bytes();
  let mut cursor = start;
  while let Some(relative) = bytes[cursor..end]
    .iter()
    .position(|&byte| matches!(byte, b'\\' | b'\r'))
  {
    let at = cursor + relative;
    out.push_str(&source[cursor..at]);
    if bytes[at] == b'\r' {
      out.push_char('\n');
      cursor = at + 1 + usize::from(bytes.get(at + 1) == Some(&b'\n'));
      continue;
    }
    if let Some(digit) = legacy_escape_digit(bytes, at) {
      return Err(TemplateDecodeError::Invalid(ParseError {
        offset: source_offset(at),
        kind: ParseErrorKind::DigitEscapeInTemplate {
          character: char::from(digit),
        },
      }));
    }
    cursor = at;
    match read_string_escape(source, &mut cursor)? {
      Escape::Empty => {}
      Escape::Char(ch) => out.push_char(ch),
      Escape::Surrogate(unit) => out
        .push_surrogate(unit)
        .map_err(|LoneSurrogate| TemplateDecodeError::LoneSurrogate)?,
    }
  }
  out.push_str(&source[cursor..end]);
  Ok(())
}

/// 把含 CR 的模板原文 `raw` 追加到 `out`，CR、CRLF 规范化为 LF（ES2026 §12.9.6.2 TRV）。
pub(super) fn normalize_line_endings_into(raw: &str, out: &mut ArenaString<'_>) {
  let mut rest = raw;
  while let Some(at) = rest.find('\r') {
    out.push_str(&rest[..at]);
    out.push('\n');
    let skip = if rest[at + 1..].starts_with('\n') {
      2
    } else {
      1
    };
    rest = &rest[at + skip..];
  }
  out.push_str(rest);
}

/// 不保留内容的输出，只数值中的孤立代理项。相邻的代理项同 [`Wtf8Sink`] 合并。
#[derive(Default)]
struct SurrogateCounter {
  lone: usize,
  /// 上一个码元是尚未配对的高代理项。
  after_high: bool,
}

impl CodeUnitSink for SurrogateCounter {
  fn push_str(&mut self, text: &str) {
    self.after_high &= text.is_empty();
  }
  fn push_char(&mut self, _ch: char) {
    self.after_high = false;
  }
  fn push_surrogate(&mut self, unit: u16) -> Result<(), LoneSurrogate> {
    let is_low = unit >= 0xDC00;
    if is_low && self.after_high {
      self.lone -= 1;
    } else {
      self.lone += 1;
    }
    self.after_high = !is_low;
    Ok(())
  }
}

/// 字符串内容 `raw`（不含两侧引号，转义已由 lexer 验证）的值中有没有孤立代理项。
pub(crate) fn string_has_lone_surrogate(raw: &str) -> bool {
  let mut counter = SurrogateCounter::default();
  decode_string_into(raw, &mut counter).is_ok() && counter.lone > 0
}

/// 模板的一段不能由原文直接得出普通字符串的原因。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TemplateProblem {
  /// 有格式错误的转义，cooked 缺省；只有带标签的模板允许。
  InvalidEscape,
  LoneSurrogate,
}

/// 检查模板字符 `source[start..end]`（不含界定符）的 TV。
pub(crate) fn template_problem(source: &str, start: usize, end: usize) -> Option<TemplateProblem> {
  let mut counter = SurrogateCounter::default();
  if decode_template_into(source, start, end, &mut counter).is_err() {
    return Some(TemplateProblem::InvalidEscape);
  }
  (counter.lone > 0).then_some(TemplateProblem::LoneSurrogate)
}

/// 把含转义的字符串内容（不含两侧引号）解码后追加到 `out`。
///
/// 只接收 lexer 已验证过的内容：转义在扫描 token 时已经校验，这里不会因转义失败；`out` 不能
/// 表示孤立代理项时返回 [`LoneSurrogate`]。两个转义之间的原文按整段拷贝。返回首个遗留转义
/// （[`legacy_escape_digit`]）在 `raw` 中的反斜杠偏移与数字，供 parser 在严格代码中报错；
/// 解码本来就要逐个经过转义，不另行扫描。
pub(super) fn decode_string_into(
  raw: &str,
  out: &mut impl CodeUnitSink,
) -> Result<Option<(usize, u8)>, LoneSurrogate> {
  let bytes = raw.as_bytes();
  let mut cursor = 0;
  let mut legacy = None;
  while let Some(relative) = bytes[cursor..].iter().position(|&byte| byte == b'\\') {
    let backslash = cursor + relative;
    out.push_str(&raw[cursor..backslash]);
    if legacy.is_none() {
      legacy = legacy_escape_digit(bytes, backslash).map(|digit| (backslash, digit));
    }
    cursor = backslash;
    match read_string_escape(raw, &mut cursor).expect("the lexer validated string escapes") {
      Escape::Empty => {}
      Escape::Char(ch) => out.push_char(ch),
      Escape::Surrogate(unit) => out.push_surrogate(unit)?,
    }
  }
  out.push_str(&raw[cursor..]);
  Ok(legacy)
}
