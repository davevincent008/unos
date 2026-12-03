//! 字符串字面量的转义（ES2026 §12.9.4 StringLiteral、§12.9.4.2 SV）。
//!
//! TypeScript 对应 `tsc/internal/scanner/scanner.go` 的 `scanEscapeSequence`。遗留八进制与
//! `\8`、`\9` 转义在词法上总是接受，严格代码（含恒为严格的 TypeScript）中由 parser 拒绝。

use super::{ParseError, ParseErrorKind, UnsupportedSyntax};
use bumpalo::collections::String as ArenaString;

/// 读取一个字符串转义。cursor 指向反斜杠；成功后指向整个转义之后。
///
/// 返回 `None` 表示续行（LineContinuation），它不贡献任何字符。错误位置指向反斜杠，
/// 只有源码末尾的反斜杠报告其后缺失的转义字符。
pub(super) fn read_string_escape(
  source: &str,
  cursor: &mut usize,
) -> Result<Option<char>, ParseError> {
  let start = *cursor;
  let bytes = source.as_bytes();
  debug_assert_eq!(bytes.get(start), Some(&b'\\'));

  let error = |kind| ParseError {
    offset: start,
    kind,
  };
  let Some(&escape) = bytes.get(start + 1) else {
    return Err(ParseError {
      offset: start + 1,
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
      let (scalar, end) = read_unicode_escape_sequence(bytes, start)?;
      (Some(scalar), end)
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
  Ok(value)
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

/// 读取从 `start` 处反斜杠开始的 `\u` 转义，返回标量值和转义之后的位置。
///
/// 高代理项后紧跟低代理项转义时合成一个码点；孤立代理项仍报 `Unsupported`，
/// 因为 UTF-8 字符串池还不能表示它。
fn read_unicode_escape_sequence(bytes: &[u8], start: usize) -> Result<(char, usize), ParseError> {
  let at = |offset| move |kind| ParseError { offset, kind };
  let (code, end) = read_code_unit_escape(bytes, start).map_err(at(start))?;
  let surrogate = || ParseError {
    offset: start,
    kind: ParseErrorKind::Unsupported(UnsupportedSyntax::SurrogateEscape),
  };

  let code = match code {
    0xD800..=0xDBFF if bytes.get(end..end + 2) == Some(b"\\u") => {
      // 第二个转义自身格式错误时，诊断指向它的反斜杠。
      let (low, low_end) = read_code_unit_escape(bytes, end).map_err(at(end))?;
      if !(0xDC00..=0xDFFF).contains(&low) {
        return Err(surrogate());
      }
      let combined = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
      return Ok((
        char::from_u32(combined).expect("valid surrogate pair"),
        low_end,
      ));
    }
    0xD800..=0xDFFF => return Err(surrogate()),
    code => code,
  };
  Ok((char::from_u32(code).expect("non-surrogate code point"), end))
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

/// 把模板字符 `source[start..end]`（不含界定符）的 TV 追加到 `out`（ES2026 §12.9.6.1）。
///
/// 与字符串的差别：CR、CRLF 规范化为 LF；`\0` 后接十进制数字与 `\1`～`\9` 是 NotEscapeSequence，
/// 报 [`ParseErrorKind::DigitEscapeInTemplate`]。其余格式错误的转义沿用字符串的诊断，位置都是
/// 反斜杠；它们与前者都是语法错误，带标签的模板据此让 cooked 缺省。孤立代理项仍报 `Unsupported`。
/// 转义之间的原文按整段拷贝。
pub(super) fn decode_template_into(
  source: &str,
  start: usize,
  end: usize,
  out: &mut ArenaString<'_>,
) -> Result<(), ParseError> {
  let bytes = source.as_bytes();
  let mut cursor = start;
  while let Some(relative) = bytes[cursor..end]
    .iter()
    .position(|&byte| matches!(byte, b'\\' | b'\r'))
  {
    let at = cursor + relative;
    out.push_str(&source[cursor..at]);
    if bytes[at] == b'\r' {
      out.push('\n');
      cursor = at + 1 + usize::from(bytes.get(at + 1) == Some(&b'\n'));
      continue;
    }
    if let Some(digit) = legacy_escape_digit(bytes, at) {
      return Err(ParseError {
        offset: at,
        kind: ParseErrorKind::DigitEscapeInTemplate {
          character: char::from(digit),
        },
      });
    }
    cursor = at;
    if let Some(ch) = read_string_escape(source, &mut cursor)? {
      out.push(ch);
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

/// 把含转义的字符串内容（不含两侧引号）解码后追加到 `out`。
///
/// 只接收 lexer 已验证过的内容：转义在扫描 token 时已经校验，这里不会再失败。
/// 两个转义之间的原文按整段拷贝。返回首个遗留转义（[`legacy_escape_digit`]）在 `raw` 中的
/// 反斜杠偏移与数字，供 parser 在严格代码中报错；解码本来就要逐个经过转义，不另行扫描。
pub(super) fn decode_string_into(raw: &str, out: &mut ArenaString<'_>) -> Option<(usize, u8)> {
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
    if let Some(ch) =
      read_string_escape(raw, &mut cursor).expect("the lexer validated string escapes")
    {
      out.push(ch);
    }
  }
  out.push_str(&raw[cursor..]);
  legacy
}
