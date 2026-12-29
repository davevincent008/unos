//! 扫描测试注释中的规范引用。
//!
//! 引用格式沿用 `AGENTS.md`：`ES2026 §13.15.1`。同一行可以引用多节（`、`、`,`、`and` 分隔），
//! 续行可以只写 `§x`；没有版本前缀时按 ES2026 计。`§` 后紧跟一个空格和下列写法之一时是精确标签：
//! - `§14.2 Block`：该节定义的产生式；
//! - `§13.15.1 EE#2`：该早期错误条款的第 2 条（条款内从 1 连续编号）。
//!
//! 同一段注释中跟在“草案”之后的节号属于其他文档（如 JSX 草案），不计；再次写出 `ESyyyy` 后恢复。
//!
//! 节号后的其他单词只是说明文字。产生式名跟在定义文法的节后面时按产生式标签校验：该节没有定义
//! 这个产生式就报错；跟在早期错误、静态语义等节后面时只是说明文字。

use super::comments::test_comments;

/// 引用的精确标签。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tag {
  Production(String),
  EarlyError(usize),
}

/// 一处引用。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Citation {
  /// 相对仓库根目录的路径。
  pub file: String,
  /// 从 1 开始的行号。
  pub line: usize,
  /// 规范版本年份，例如 2026。
  pub edition: u16,
  pub section: String,
  pub tag: Option<Tag>,
}

/// 默认版本：没有 `ESyyyy` 前缀的引用按基准版本计。
pub const BASE_EDITION: u16 = 2026;

/// 扫描一个源文件的测试注释中的全部引用。
pub fn scan_file(rel: &str, text: &str) -> Vec<Citation> {
  let mut out = Vec::new();
  for (line, comment) in test_comments(rel, text) {
    for (edition, section, tag) in scan_comment(comment) {
      out.push(Citation {
        file: rel.to_owned(),
        line,
        edition,
        section,
        tag,
      });
    }
  }
  out
}

/// 扫描一段注释中的全部引用：(版本, 节号, 精确标签)。
pub fn scan_comment(comment: &str) -> Vec<(u16, String, Option<Tag>)> {
  let mut out = Vec::new();
  for (at, _) in comment.match_indices('§') {
    let after = comment[at + '§'.len_utf8()..].trim_start_matches(' ');
    let Some(section) = section_prefix(after) else {
      continue;
    };
    let Some(edition) = edition_before(&comment[..at]) else {
      continue;
    };
    let tag = after[section.len()..]
      .strip_prefix(' ')
      .and_then(tag_prefix);
    out.push((edition, section.to_owned(), tag));
  }
  out
}

/// `§` 前最近的 `ESyyyy`，没有时为基准版本；更近处写着“草案”时节号不属于 ECMA-262，返回 `None`。
fn edition_before(text: &str) -> Option<u16> {
  let edition = text.rmatch_indices("ES20").find_map(|(at, _)| {
    let digits = text.get(at + 2..at + 6)?;
    Some((at, digits.parse().ok()?))
  });
  match (edition, text.rfind("草案")) {
    (Some((at, _)), Some(draft)) if draft > at => None,
    (Some((_, edition)), _) => Some(edition),
    (None, Some(_)) => None,
    (None, None) => Some(BASE_EDITION),
  }
}

/// 节号：`13.15.1`，或附录 `B.3.2`。结尾的句点不算。
fn section_prefix(text: &str) -> Option<&str> {
  let bytes = text.as_bytes();
  let mut end = match bytes {
    [b'A'..=b'Z', b'.', b'0'..=b'9', ..] => 1,
    [b'0'..=b'9', ..] => bytes.iter().take_while(|b| b.is_ascii_digit()).count(),
    _ => return None,
  };
  while bytes.get(end) == Some(&b'.') && bytes.get(end + 1).is_some_and(u8::is_ascii_digit) {
    end += 1;
    end += bytes[end..]
      .iter()
      .take_while(|b| b.is_ascii_digit())
      .count();
  }
  Some(&text[..end])
}

fn tag_prefix(text: &str) -> Option<Tag> {
  let word_len = text
    .bytes()
    .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'#')
    .count();
  let word = &text[..word_len];
  if let Some(index) = word.strip_prefix("EE#") {
    return index.parse().ok().map(Tag::EarlyError);
  }
  let first = word.bytes().next()?;
  (first.is_ascii_uppercase() && !word.contains('#')).then(|| Tag::Production(word.to_owned()))
}
