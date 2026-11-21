use super::{ParseError, ParseErrorKind, UnsupportedSyntax};
use bumpalo::collections::String as ArenaString;

/// cursor 指向反斜杠；成功后指向整个转义之后。错误位置指向反斜杠。
pub(super) fn read_string_escape(source: &str, cursor: &mut usize) -> Result<char, ParseError> {
  let start = *cursor;
  debug_assert_eq!(source.as_bytes().get(start), Some(&b'\\'));

  let error = |kind| ParseError {
    offset: start,
    kind,
  };
  let Some(escape) = source[start + 1..].chars().next() else {
    return Err(ParseError {
      offset: start + 1,
      kind: ParseErrorKind::UnterminatedEscape,
    });
  };

  let (value, len) = match escape {
    'n' => ('\n', 1),
    'r' => ('\r', 1),
    't' => ('\t', 1),
    '\\' | '"' | '\'' => (escape, 1),
    'u' => {
      let code = read_four_hex_digits(source.as_bytes(), start + 2).map_err(error)?;
      let scalar = char::from_u32(code).ok_or_else(|| {
        error(ParseErrorKind::Unsupported(
          UnsupportedSyntax::SurrogateEscape,
        ))
      })?;
      (scalar, 5)
    }
    '\n' | '\r' | '\u{2028}' | '\u{2029}' => {
      return Err(error(ParseErrorKind::Unsupported(
        UnsupportedSyntax::LineContinuation,
      )));
    }
    _ => {
      return Err(error(ParseErrorKind::Unsupported(
        UnsupportedSyntax::Escape(escape),
      )));
    }
  };

  *cursor = start + 1 + len;
  Ok(value)
}

/// 只接受恰好四个 ASCII 十六进制数字；不能用 `from_str_radix`，它会接受前导 `+`。
fn read_four_hex_digits(bytes: &[u8], start: usize) -> Result<u32, ParseErrorKind> {
  let mut value = 0;

  for offset in start..start + 4 {
    let digit = match bytes.get(offset).copied() {
      Some(byte) if byte.is_ascii_hexdigit() => char::from(byte).to_digit(16).unwrap(),
      Some(b'{') if offset == start => {
        return Err(ParseErrorKind::Unsupported(
          UnsupportedSyntax::BracedUnicodeEscape,
        ));
      }
      None | Some(b'\'' | b'"' | b'\n' | b'\r') => return Err(ParseErrorKind::ShortUnicodeEscape),
      Some(_) => return Err(ParseErrorKind::InvalidUnicodeEscape),
    };
    value = value * 16 + digit;
  }

  Ok(value)
}

/// 把含转义的字符串内容（不含两侧引号）解码后追加到 `out`。
///
/// 只接收 lexer 已验证过的内容：转义在扫描 token 时已经校验，这里不会再失败。
pub(super) fn decode_string_into(raw: &str, out: &mut ArenaString<'_>) {
  let mut cursor = 0;
  while let Some(ch) = raw[cursor..].chars().next() {
    if ch == '\\' {
      out.push(read_string_escape(raw, &mut cursor).expect("the lexer validated string escapes"));
    } else {
      out.push(ch);
      cursor += ch.len_utf8();
    }
  }
}
