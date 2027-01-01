//! 字节偏移到行列号与 UTF-16 偏移的换算（`position` 模块）。行终止符依 ES2026 §12.3。

use crate::ast::Span;
use crate::parser::{Language, ParseOptions, parse_with_options};
use crate::position::{AscendingUtf16Offsets, LineIndex, Location, Utf16Offsets, locate};
use bumpalo::Bump;

const fn at(line: u32, column: u32, utf16_offset: u32) -> Location {
  Location {
    line,
    column,
    utf16_offset,
  }
}

/// 朴素实现：逐字符走到偏移处，遇到行终止符就换行。
fn naive(source: &str, offset: usize) -> Location {
  let (mut line, mut column, mut utf16) = (1, 0, 0);
  for (i, ch) in source[..offset].char_indices() {
    let units = u32::try_from(ch.len_utf16()).unwrap();
    utf16 += units;
    match ch {
      // CRLF 在 LF 处换行；CR 与 LF 之间的偏移属于 CR 所在的行
      '\r' if source[i + 1..].starts_with('\n') => column += units,
      '\n' | '\r' | '\u{2028}' | '\u{2029}' => {
        line += 1;
        column = 0;
      }
      _ => column += units,
    }
  }
  at(line, column, utf16)
}

const SOURCES: &[&str] = &[
  "",
  "a",
  "a\nb",
  "a\rb",
  "a\r\nb",
  "a\u{2028}b",
  "a\u{2029}b",
  "\n\n",
  "\r\n\r\n",
  "\r\r\n\n",
  "x\n",
  "é😀中\r\n😀x\u{2028}\u{2029}é",
  "let s = '😀';\r\nlet t = `\u{2028}`;\n",
  "\u{2027}\u{202A}\u{2028}",
];

#[test]
fn each_line_terminator_starts_a_new_line() {
  for newline in ["\n", "\r", "\r\n", "\u{2028}", "\u{2029}"] {
    let source = format!("ab{newline}cd");
    let index = LineIndex::new(&source);
    let c = u32::try_from(source.find('c').unwrap()).unwrap();
    let units = u32::try_from(newline.encode_utf16().count()).unwrap();
    assert_eq!(index.line_count(), 2, "{newline:?}");
    assert_eq!(index.location(c), at(2, 0, 2 + units), "{newline:?}");
    assert_eq!(index.location(c + 1), at(2, 1, 3 + units), "{newline:?}");
    assert_eq!(index.location(2), at(1, 2, 2), "{newline:?}");
  }
}

#[test]
fn crlf_is_one_line_break() {
  let source = "a\r\nb";
  let index = LineIndex::new(source);
  assert_eq!(index.line_count(), 2);
  // CR 与 LF 之间仍在第一行
  assert_eq!(index.location(2), at(1, 2, 2));
  assert_eq!(locate(source, 2), at(1, 2, 2));
  assert_eq!(index.location(3), at(2, 0, 3));
  // CR CR LF：第一个 CR 单独换行
  assert_eq!(LineIndex::new("\r\r\n").line_count(), 3);
}

#[test]
fn columns_count_utf16_code_units() {
  // é 2 字节、中 3 字节各 1 个码元，😀 4 字节 2 个码元
  let source = "é中😀x";
  let index = LineIndex::new(source);
  assert_eq!(index.location(2), at(1, 1, 1));
  assert_eq!(index.location(5), at(1, 2, 2));
  assert_eq!(index.location(9), at(1, 4, 4));
  assert_eq!(index.location(10), at(1, 5, 5));
}

#[test]
fn out_of_range_and_mid_character_offsets_are_clamped() {
  let source = "a😀\nb";
  let index = LineIndex::new(source);
  // 😀 占 1..5；中间的偏移退回到 1
  for offset in 2..5 {
    assert_eq!(index.location(offset), at(1, 1, 1), "{offset}");
    assert_eq!(locate(source, offset), at(1, 1, 1), "{offset}");
  }
  let end = at(2, 1, 5);
  for offset in [7, 8, u32::MAX] {
    assert_eq!(index.location(offset), end, "{offset}");
    assert_eq!(locate(source, offset), end, "{offset}");
  }
  let empty = LineIndex::new("");
  assert_eq!(empty.line_count(), 1);
  assert_eq!(empty.location(0), at(1, 0, 0));
  assert_eq!(empty.location(3), at(1, 0, 0));
}

#[test]
fn span_maps_both_ends() {
  let source = "a\n😀bc";
  let index = LineIndex::new(source);
  assert_eq!(index.span(Span::new(2, 7)), (at(2, 0, 2), at(2, 3, 5)));
  assert_eq!(index.source(), source);
}

#[test]
fn index_and_single_lookup_agree_with_a_naive_scan() {
  for source in SOURCES {
    let index = LineIndex::new(source);
    for offset in (0..=source.len()).filter(|&offset| source.is_char_boundary(offset)) {
      let expected = naive(source, offset);
      let offset32 = u32::try_from(offset).unwrap();
      assert_eq!(index.location(offset32), expected, "{source:?} @ {offset}");
      assert_eq!(locate(source, offset32), expected, "{source:?} @ {offset}");
      assert_eq!(
        expected.utf16_offset as usize,
        source[..offset].encode_utf16().count(),
        "{source:?} @ {offset}"
      );
    }
    let breaks = naive(source, source.len()).line as usize;
    assert_eq!(index.line_count(), breaks, "{source:?}");
  }
}

/// 依次换算与查表、朴素扫描的结果都相同。不必每个边界都换算，所以也试只换算其中一部分。
#[test]
fn ascending_offsets_agree_with_the_table() {
  let long = "a".repeat(200);
  let sources = [
    String::new(),
    long.clone(),
    // 2、3、4 字节的字符，各在开头、末尾与中间，单独或相邻
    "é".into(),
    "名".into(),
    "😀".into(),
    "éa名b😀".into(),
    "é名😀😀名éé".into(),
    format!("😀{long}é{long}"),
    format!("{long}名名{long}😀a😀"),
    // 与下一个非 ASCII 字符的间隔：就近查找每次 16 字节，更远的每次 64 字节，各种余数都要试到
    (0..40)
      .chain(60..70)
      .map(|len| "a".repeat(len) + "名")
      .collect::<String>(),
  ];
  for source in &sources {
    let table = Utf16Offsets::new(source);
    let boundaries: Vec<u32> = (0..=source.len())
      .filter(|&at| source.is_char_boundary(at))
      .map(|at| u32::try_from(at).unwrap())
      .collect();
    for step in [1, 2, 3, 7, 100] {
      let mut ascending = AscendingUtf16Offsets::new(source);
      for &offset in boundaries.iter().step_by(step) {
        let expected = naive(source, offset as usize).utf16_offset;
        assert_eq!(ascending.at(offset), expected, "{source:?} at {offset}");
        // 同一位置可以重复换算
        assert_eq!(ascending.at(offset), table.at(offset));
      }
    }
  }
}

#[test]
fn parse_error_location_points_at_the_diagnostic() {
  let arena = Bump::new();
  let source = "var a = '中';\r\nfunction f() {\n  return 😀;\n}";
  let options = ParseOptions::default().with_language(Language::JavaScript);
  let error = parse_with_options(source, &arena, options).unwrap_err();
  assert_eq!(error.offset as usize, source.find('😀').unwrap());
  assert_eq!(error.location(source), at(3, 9, 38));
}
