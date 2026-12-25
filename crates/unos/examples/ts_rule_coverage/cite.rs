//! 扫描测试中的 TS 出处：诊断码 `TS1005`、节点种类 `KindEnumMember` 与 tsc 的函数名。

use super::comments::test_comments;
use std::collections::{BTreeMap, BTreeSet};

/// 以诊断码为首项的用例表所在的文件；表中的 `(1005, "源码", …)` 与注释中的 `TS1005` 等价。
const CODE_TABLES: &[&str] = &["ts_diagnostics.rs", "mode_isolation.rs"];

/// 节点用例表所在的文件；表中的字符串 `"KindEnumMember"` 与注释中的等价。
const KIND_TABLE: &str = "ts_nodes.rs";

/// 测试中的全部出处；诊断码与节点种类带首次出现的位置 `文件:行`。
#[derive(Debug, Default)]
pub struct Citations {
  pub codes: BTreeMap<u32, String>,
  pub kinds: BTreeMap<String, String>,
  /// 注释中的全部单词，用来查找函数名。
  pub words: BTreeSet<String>,
}

impl Citations {
  /// `files` 是 (路径, 内容)。
  pub fn scan(files: &[(String, String)]) -> Self {
    let mut found = Self::default();
    for (rel, text) in files {
      for (line, comment) in test_comments(rel, text) {
        found.scan_comment(comment, &format!("{rel}:{line}"));
      }
      let name = rel.rsplit('/').next().unwrap_or(rel);
      if CODE_TABLES.contains(&name) {
        for (line, code) in table_codes(text) {
          let at = || format!("{rel}:{line}");
          found.codes.entry(code).or_insert_with(at);
        }
      }
      if name == KIND_TABLE {
        for (line, kind) in table_kinds(text) {
          let at = || format!("{rel}:{line}");
          found.kinds.entry(kind.to_owned()).or_insert_with(at);
        }
      }
    }
    found
  }

  pub fn is_empty(&self) -> bool {
    self.codes.is_empty() && self.kinds.is_empty()
  }

  fn scan_comment(&mut self, comment: &str, at: &str) {
    for word in comment.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
      if let Some(code) = word.strip_prefix("TS").and_then(diagnostic_code) {
        self.codes.entry(code).or_insert_with(|| at.to_owned());
      } else if is_kind(word) {
        self
          .kinds
          .entry(word.to_owned())
          .or_insert_with(|| at.to_owned());
      }
      if !word.is_empty() && !self.words.contains(word) {
        self.words.insert(word.to_owned());
      }
    }
  }
}

/// 诊断码是 4 位或 5 位数字。
fn diagnostic_code(digits: &str) -> Option<u32> {
  let valid = matches!(digits.len(), 4 | 5) && digits.bytes().all(|b| b.is_ascii_digit());
  valid.then(|| digits.parse().ok()).flatten()
}

/// `Kind` 后接大写字母。
fn is_kind(word: &str) -> bool {
  let rest = word.strip_prefix("Kind");
  rest.is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_uppercase()))
}

/// 内容恰为一个节点种类的字符串字面量。
fn table_kinds(text: &str) -> impl Iterator<Item = (usize, &str)> {
  text.lines().enumerate().flat_map(|(i, line)| {
    let strings = line.split('"').skip(1).step_by(2);
    strings.filter(|s| is_kind(s)).map(move |s| (i + 1, s))
  })
}

/// 用例表中元组的首项。rustfmt 把元组写成一行 `(1005, …)`，或在 `(` 之后换行。
fn table_codes(text: &str) -> Vec<(usize, u32)> {
  let mut out = Vec::new();
  let mut opened = false;
  for (i, line) in text.lines().enumerate() {
    let line = line.trim();
    let item = if opened {
      Some(line)
    } else {
      line.strip_prefix('(')
    };
    let code = item
      .and_then(|item| item.split_once(','))
      .and_then(|(first, _)| diagnostic_code(first));
    out.extend(code.map(|code| (i + 1, code)));
    opened = line == "(";
  }
  out
}
