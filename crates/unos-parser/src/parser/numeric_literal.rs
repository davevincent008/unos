//! 数字字面量的取值（ES2026 §12.9.3.3 Static Semantics: MV）。
//!
//! Lexer 已经验证了语法，这里只把原文换算成 `f64`。BigInt 以文本保存（见 `Parser::bigint_literal`），不经过这里。

/// 换算 lexer 已验证的数字字面量原文。
///
/// `has_separator` 来自 token 的 `contains_escape`，表示原文含数字分隔符 `_`。
/// 十进制含分隔符时，去掉 `_` 后写入复用的 `scratch` 再解析，不产生按 token 的分配。
pub(super) fn numeric_value(text: &str, has_separator: bool, scratch: &mut String) -> f64 {
  let bytes = text.as_bytes();
  if let Some(value) = short_integer_value(bytes) {
    return value;
  }
  if let [b'0', prefix, digits @ ..] = bytes {
    let bits = match prefix {
      b'x' | b'X' => Some(4),
      b'o' | b'O' => Some(3),
      b'b' | b'B' => Some(1),
      _ => None,
    };
    if let Some(bits) = bits {
      return power_of_two_radix_value(digits, bits);
    }
    // LegacyOctalIntegerLiteral（ES2026 §12.9.3.3）：`0` 后全是八进制数字，按八进制取值。含 `8`、`9`
    // 的 NonOctalDecimalIntegerLiteral 按十进制取值，交给下面的 `f64::from_str`（接受前导零）。
    if prefix.is_ascii_digit() && bytes[1..].iter().all(|byte| matches!(byte, b'0'..=b'7')) {
      return power_of_two_radix_value(&bytes[1..], 3);
    }
  }

  // Rust 的 `f64::from_str` 接受 `1.`、`.5`、`1e3`、`1E+3`，并按 IEEE 754 正确舍入，
  // 与 ES2026 §12.9.3.3 要求的舍入到最近值一致；超出范围得到正无穷。
  let decimal = if has_separator {
    scratch.clear();
    for part in text.split('_') {
      scratch.push_str(part);
    }
    scratch.as_str()
  } else {
    text
  };
  decimal
    .parse::<f64>()
    .expect("the lexer validated the decimal literal")
}

/// 不超过 15 位、不以多余的 `0` 开头的十进制整数；其他形式返回 `None`。
///
/// 10^15 小于 2^53，`u64` 累加与转换都没有舍入。真实代码中九成以上的数字属于这一类，
/// 不必经过 `f64::from_str`。
#[inline]
fn short_integer_value(bytes: &[u8]) -> Option<f64> {
  if bytes.len() > 15 || (bytes[0] == b'0' && bytes.len() > 1) {
    return None;
  }
  let mut value: u64 = 0;
  for &byte in bytes {
    let digit = byte.wrapping_sub(b'0');
    if digit > 9 {
      return None;
    }
    value = value * 10 + u64::from(digit);
  }
  Some(value as f64)
}

/// 十六、八、二进制整数的值，`bits` 是每位数字的二进制位数；跳过分隔符。
///
/// 逐位乘 `f64` 会多次舍入，超过 53 位有效位时结果可能偏差。这里先在 `u64` 中累加：
/// 装满后只记录被丢弃的位数和其中是否有非零位（sticky），把 sticky 并入最低位后用一次
/// `u64` 到 `f64` 的转换（舍入到最近、平局取偶）完成舍入，再乘以 2 的幂。
fn power_of_two_radix_value(digits: &[u8], bits: u32) -> f64 {
  let mut mantissa: u64 = 0;
  let mut dropped_bits: u64 = 0;
  let mut sticky = false;

  for &byte in digits {
    if byte == b'_' {
      continue;
    }
    let digit = u64::from(hex_digit_value(byte));
    if dropped_bits == 0 && mantissa >> (64 - bits) == 0 {
      mantissa = (mantissa << bits) | digit;
    } else {
      // 装满时 mantissa 至少有 61 位有效位，最低位远低于 53 位舍入点，
      // 把 sticky 并入最低位不会改变平局判断以外的舍入结果。
      dropped_bits += u64::from(bits);
      sticky |= digit != 0;
    }
  }

  let value = (mantissa | u64::from(sticky)) as f64;
  if dropped_bits == 0 {
    return value;
  }
  // mantissa 至少是 2^60，再乘 2^1024 以上必然溢出。
  if dropped_bits > 1023 {
    return f64::INFINITY;
  }
  // 2 的幂按位构造，避免依赖 `powi` 的实现精度；乘以 2 的幂是精确运算，溢出得正无穷。
  value * f64::from_bits((dropped_bits + 1023) << 52)
}

#[inline]
fn hex_digit_value(byte: u8) -> u8 {
  match byte {
    b'0'..=b'9' => byte - b'0',
    b'a'..=b'f' => byte - b'a' + 10,
    b'A'..=b'F' => byte - b'A' + 10,
    _ => unreachable!("the lexer validated the digits"),
  }
}

#[cfg(test)]
mod tests {
  use super::numeric_value;

  fn value(text: &str) -> f64 {
    numeric_value(text, text.contains('_'), &mut String::new())
  }

  #[test]
  fn power_of_two_radix_rounds_once_to_nearest_even() {
    // ES2026 §12.9.3.3：MV 精确计算后一次舍入。
    let two_53 = 9_007_199_254_740_992.0;
    for (text, expected) in [
      ("0x1F", 31.0),
      ("0o17", 15.0),
      ("0b1010", 10.0),
      ("0xFFFFFFFFFFFFFFFF", 18_446_744_073_709_551_616.0),
      // 2^53 + 1 平局取偶到 2^53；2^53 + 3 平局取偶到 2^53 + 4。
      ("0x20000000000001", two_53),
      ("0x20000000000003", two_53 + 4.0),
      // (2^53 + 1) · 2^40 + 1：被丢弃的低位非零，不再是平局，向上舍入。
      (
        "0x200000000000010000000001",
        (two_53 + 2.0) * 1_099_511_627_776.0,
      ),
      ("0x200000000000010000000000", two_53 * 1_099_511_627_776.0),
      (
        "0o1_000_000_000_000_000_000_001",
        9_223_372_036_854_775_808.0,
      ),
    ] {
      assert_eq!(value(text).to_bits(), f64::to_bits(expected), "{text}");
    }
    let huge = format!("0x1{}", "0".repeat(256));
    assert_eq!(value(&huge), f64::INFINITY);
    // f64::MAX = 0xFFFFFFFFFFFFF8 · 2^968；再加半个 ulp 是平局，取偶后溢出为正无穷。
    let max = format!("0x{}8{}", "F".repeat(13), "0".repeat(242));
    assert_eq!(value(&max), f64::MAX);
    let below_tie = format!("0x{}BF{}", "F".repeat(13), "0".repeat(241));
    assert_eq!(value(&below_tie), f64::MAX);
    let tie = format!("0x{}C{}", "F".repeat(13), "0".repeat(242));
    assert_eq!(value(&tie), f64::INFINITY);
  }

  #[test]
  fn legacy_leading_zero_literals() {
    // ES2026 §12.9.3.3：LegacyOctalIntegerLiteral 按八进制取值，NonOctalDecimalIntegerLiteral 及其
    // 小数、指数形式按十进制取值。
    for (text, expected) in [
      ("00", 0.0),
      ("07", 7.0),
      ("0123", 83.0),
      ("0777", 511.0),
      ("08", 8.0),
      ("0129", 129.0),
      ("08.5", 8.5),
      ("09e1", 90.0),
      ("08.1_2", 8.12),
    ] {
      assert_eq!(value(text), expected, "{text}");
    }
  }

  #[test]
  fn decimal_integers_agree_with_from_str_around_the_short_path_limit() {
    // 15 位以内直接累加，更长的整数、小数与指数形式交给 `f64::from_str`，两边取值必须一致。
    for text in [
      "0",
      "7",
      "10",
      "4294967296",
      "999999999999999",
      "9007199254740993",
      "99999999999999999999",
      "1.",
      ".5",
      "1e3",
      "0.1",
    ] {
      let expected: f64 = text.parse().unwrap();
      assert_eq!(value(text).to_bits(), expected.to_bits(), "{text}");
    }
  }

  #[test]
  fn decimal_separators_are_removed_before_rounding() {
    let mut scratch = String::new();
    assert_eq!(
      numeric_value("1_000.000_5e1_0", true, &mut scratch),
      1_000.000_5e10
    );
    // scratch 在下一次调用前被清空。
    assert_eq!(numeric_value("2_5", true, &mut scratch), 25.0);
  }
}
