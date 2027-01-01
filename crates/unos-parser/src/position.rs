//! 把 UTF-8 字节偏移按需换算为行号、列号与 UTF-16 偏移。
//!
//! AST 的 [`Span`] 与 [`ParseError::offset`](crate::ParseError::offset) 只保存 UTF-8 字节偏移，
//! 解析时不统计行列。需要展示诊断或对接以 UTF-16 计位置的调用方（JS 字符串下标、ESTree `loc`、
//! LSP）时，再用本模块换算：
//!
//! - 只换算一个位置，例如展示一条诊断：[`ParseError::location`](crate::ParseError::location)，
//!   扫描到偏移处为止，不建表。
//! - 多次换算同一份源码：[`LineIndex::new`] 一遍扫描记下每行起点，之后每次查询二分查行，
//!   再数行内的 UTF-16 码元。
//!
//! 行终止符与 lexer 一致：LF、CR、CRLF（算一次换行）、LS（U+2028）、PS（U+2029），
//! 见 ES2026 §12.3。
//!
//! ```
//! use unos_parser::position::{LineIndex, Location};
//!
//! let source = "let a;\r\nlet 😀 = b;";
//! let index = LineIndex::new(source);
//! let offset = source.find('=').unwrap() as u32;
//! assert_eq!(
//!   index.location(offset),
//!   Location { line: 2, column: 7, utf16_offset: 15 }
//! );
//! ```

use crate::ast::Span;

/// 源码中的一个位置。
///
/// 与 ESTree 的 `loc` 相同：`line` 从 1 开始，`column` 从 0 开始，二者都按 UTF-16 码元计数，
/// 可以直接对应 JS 字符串的下标。超过 `u32::MAX` 的值截为 `u32::MAX`；解析器接受的源码不超过
/// `u32::MAX` 字节，不会出现这种情况。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Location {
  /// 行号，从 1 开始。
  pub line: u32,
  /// 行内的列号，从 0 开始，按 UTF-16 码元计数。
  pub column: u32,
  /// 从源码开头起的 UTF-16 码元偏移。
  pub utf16_offset: u32,
}

/// 一份源码的行起点表：一次构建，多次换算。
///
/// 构建时单遍扫描源码，每行记一个字节偏移与 UTF-16 偏移；查询时二分查行，再数行内的码元，
/// 行内是 ASCII 时直接取字节差。
#[derive(Clone, Debug)]
pub struct LineIndex<'s> {
  source: &'s str,
  lines: Vec<LineStart>,
}

#[derive(Clone, Copy, Debug)]
struct LineStart {
  byte: usize,
  utf16: usize,
}

impl<'s> LineIndex<'s> {
  /// 扫描 `source`，记下每行的起点。
  #[must_use]
  pub fn new(source: &'s str) -> Self {
    let bytes = source.as_bytes();
    let mut lines = vec![LineStart { byte: 0, utf16: 0 }];
    let mut previous = LineStart { byte: 0, utf16: 0 };
    let mut from = 0;
    while let Some(start) = next_line_start(bytes, from) {
      let line = LineStart {
        byte: start,
        utf16: previous.utf16 + utf16_len(&bytes[previous.byte..start]),
      };
      lines.push(line);
      previous = line;
      from = start;
    }
    Self { source, lines }
  }

  /// 构建时使用的源码。
  #[must_use]
  pub fn source(&self) -> &'s str {
    self.source
  }

  /// 行数：空源码与不以行终止符结尾的源码都至少有一行，结尾的行终止符之后另算一个空行。
  #[must_use]
  pub fn line_count(&self) -> usize {
    self.lines.len()
  }

  /// 字节偏移 `offset` 所在的位置。
  ///
  /// 超过源码长度的偏移按源码末尾计算；不在字符边界上的偏移退回到所在字符的开头；
  /// CRLF 中 CR 与 LF 之间的偏移属于 CR 所在的行。
  #[must_use]
  pub fn location(&self, offset: u32) -> Location {
    let offset = floor_char_boundary(self.source, offset);
    // 第一行起点是 0，`partition_point` 至少为 1
    let index = self.lines.partition_point(|line| line.byte <= offset) - 1;
    let line = self.lines[index];
    let column = utf16_len(&self.source.as_bytes()[line.byte..offset]);
    Location {
      line: saturate(index + 1),
      column: saturate(column),
      utf16_offset: saturate(line.utf16 + column),
    }
  }

  /// `span` 的开始与结束位置；结束位置不含在范围内，与 [`Span`] 相同。
  #[must_use]
  pub fn span(&self, span: Span) -> (Location, Location) {
    (self.location(span.start), self.location(span.end))
  }
}

/// 字节偏移到 UTF-16 偏移的换算表，不含行列。每块记下起点之前的码元数，查询只数一块之内的码元，
/// 与行的长度无关；纯 ASCII 源码两种偏移相同，不建表。
pub(crate) struct Utf16Offsets<'s> {
  bytes: &'s [u8],
  blocks: Vec<u32>,
}

impl<'s> Utf16Offsets<'s> {
  const BLOCK: usize = 64;

  pub(crate) fn new(source: &'s str) -> Self {
    let bytes = source.as_bytes();
    let mut blocks = Vec::new();
    if !source.is_ascii() {
      let mut units = 0;
      for block in bytes.chunks(Self::BLOCK) {
        blocks.push(saturate(units));
        units += utf16_len(block);
      }
      blocks.push(saturate(units));
    }
    Self { bytes, blocks }
  }

  /// `offset` 不超过源码长度，且在字符边界上。
  pub(crate) fn at(&self, offset: u32) -> u32 {
    let offset_in_bytes = offset as usize;
    let block = offset_in_bytes / Self::BLOCK;
    match self.blocks.get(block) {
      // 块的边界可以落在字符中间：码元只计在首字节上，两侧相加仍然正确。
      Some(units) => units + saturate(utf16_len(&self.bytes[block * Self::BLOCK..offset_in_bytes])),
      None => offset,
    }
  }
}

/// 依次换算递增的偏移，结果同 [`Utf16Offsets::at`]。不建表：总共只扫描一遍源码，两个非 ASCII 字符之间的偏移
/// 只做一次减法。
pub(crate) struct AscendingUtf16Offsets<'s> {
  bytes: &'s [u8],
  /// 下一个还没有计入 `surplus` 的非 ASCII 字符，没有时是源码长度。
  next: usize,
  /// `next` 之前的字节数比码元数多多少。
  surplus: u32,
}

impl<'s> AscendingUtf16Offsets<'s> {
  pub(crate) fn new(source: &'s str) -> Self {
    let bytes = source.as_bytes();
    Self {
      bytes,
      next: next_non_ascii(bytes, 0),
      surplus: 0,
    }
  }

  /// `offset` 不小于上一次的，不超过源码长度，且在字符边界上。
  #[inline]
  pub(crate) fn at(&mut self, offset: u32) -> u32 {
    if self.next < offset as usize {
      (self.next, self.surplus) = skip_chars(self.bytes, self.next, self.surplus, offset as usize);
    }
    offset - self.surplus
  }
}

/// 逐个计入 `next` 起、`offset` 之前的非 ASCII 字符，返回新的 `next` 与 `surplus`：4 字节的字符占两个码元，其余占
/// 一个。
///
/// 不内联，并按值传递：[`AscendingUtf16Offsets::at`] 的调用方是热循环，这样两个字段可以留在寄存器中。
#[inline(never)]
fn skip_chars(bytes: &[u8], mut next: usize, mut surplus: u32, offset: usize) -> (usize, u32) {
  while next < offset {
    let (len, extra) = match bytes[next] {
      0xF0.. => (4, 2),
      0xE0.. => (3, 2),
      _ => (2, 1),
    };
    next = next_non_ascii(bytes, next + len);
    surplus += extra;
  }
  (next, surplus)
}

/// `from` 或之后的第一个非 ASCII 字节，没有时是 `bytes` 的长度。
fn next_non_ascii(bytes: &[u8], from: usize) -> usize {
  const BLOCK: usize = 64;
  const STEP: usize = 16;
  const HIGH_BITS: u128 = u128::from_ne_bytes([0x80; STEP]);
  // 连续的非 ASCII 字符，例如中文。
  if bytes.get(from).is_some_and(|byte| !byte.is_ascii()) {
    return from;
  }
  // `at` 起 `STEP` 字节中的第一个非 ASCII 字节，不足 `STEP` 字节时逐个查找。
  let find = |at: usize| {
    let Some(step) = bytes[at..].first_chunk::<STEP>() else {
      let tail = &bytes[at..];
      return Some(at + tail.iter().take_while(|byte| byte.is_ascii()).count());
    };
    match u128::from_le_bytes(*step) & HIGH_BITS {
      0 => None,
      high => Some(at + high.trailing_zeros() as usize / 8),
    }
  };
  // 先看附近，没有再整块跳过。
  let mut at = from;
  for _ in 0..2 {
    if let Some(found) = find(at) {
      return found;
    }
    at += STEP;
  }
  while let Some(block) = bytes[at..].first_chunk::<BLOCK>()
    && block.is_ascii()
  {
    at += BLOCK;
  }
  loop {
    if let Some(found) = find(at) {
      return found;
    }
    at += STEP;
  }
}

/// 只换算一个位置：扫描到 `offset` 为止，不建表。规则与 [`LineIndex::location`] 相同。
#[cold]
pub(crate) fn locate(source: &str, offset: u32) -> Location {
  let offset = floor_char_boundary(source, offset);
  let bytes = source.as_bytes();
  let mut line = 1;
  let mut line_start = 0;
  let mut utf16 = 0;
  while let Some(start) = next_line_start(bytes, line_start) {
    if start > offset {
      break;
    }
    utf16 += utf16_len(&bytes[line_start..start]);
    line += 1;
    line_start = start;
  }
  let column = utf16_len(&bytes[line_start..offset]);
  Location {
    line: saturate(line),
    column: saturate(column),
    utf16_offset: saturate(utf16 + column),
  }
}

/// `from` 之后下一行的起点，即下一个行终止符之后的字节偏移；CRLF 作为一个行终止符。
fn next_line_start(bytes: &[u8], from: usize) -> Option<usize> {
  let mut i = from;
  while let Some(&byte) = bytes.get(i) {
    match byte {
      b'\n' => return Some(i + 1),
      b'\r' if bytes.get(i + 1) == Some(&b'\n') => return Some(i + 2),
      b'\r' => return Some(i + 1),
      // LS U+2028、PS U+2029 的 UTF-8 编码是 E2 80 A8、E2 80 A9
      0xE2 if bytes.get(i + 1) == Some(&0x80) && matches!(bytes.get(i + 2), Some(0xA8 | 0xA9)) => {
        return Some(i + 3);
      }
      _ => i += 1,
    }
  }
  None
}

/// UTF-8 字节串编码为 UTF-16 的码元数：每个字符记 1，4 字节字符（BMP 之外）记 2。
fn utf16_len(bytes: &[u8]) -> usize {
  if bytes.is_ascii() {
    return bytes.len();
  }
  bytes
    .iter()
    .map(|&byte| usize::from(byte & 0xC0 != 0x80) + usize::from(byte >= 0xF0))
    .sum()
}

/// 截到源码长度以内，再退回到字符边界。
fn floor_char_boundary(source: &str, offset: u32) -> usize {
  let mut offset = usize::try_from(offset).map_or(source.len(), |offset| offset.min(source.len()));
  while !source.is_char_boundary(offset) {
    offset -= 1;
  }
  offset
}

fn saturate(value: usize) -> u32 {
  u32::try_from(value).unwrap_or(u32::MAX)
}
