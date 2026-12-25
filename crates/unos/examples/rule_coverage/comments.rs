//! 读取测试代码中的注释；`rule_coverage` 与 `ts_rule_coverage` 共用。

use std::fs;
use std::path::Path;

/// 递归读取 `dir` 下的 `.rs` 文件（跳过 `target`），按路径排序：(以 `/` 分隔的路径, 内容)。
pub fn rust_files(dir: &Path) -> Vec<(String, String)> {
  let mut out = Vec::new();
  collect(dir, &mut out);
  out.sort();
  out
}

fn collect(dir: &Path, out: &mut Vec<(String, String)>) {
  let Ok(entries) = fs::read_dir(dir) else {
    return;
  };
  for path in entries.flatten().map(|e| e.path()) {
    if path.is_dir() {
      if path.file_name().is_some_and(|n| n != "target") {
        collect(&path, out);
      }
    } else if path.extension().is_some_and(|e| e == "rs")
      && let Ok(text) = fs::read_to_string(&path)
    {
      out.push((path.to_string_lossy().replace('\\', "/"), text));
    }
  }
}

/// 测试文件：路径中有 `tests` 目录，或文件名是 `tests.rs`。
pub fn is_test_path(rel: &str) -> bool {
  rel.split('/').any(|c| c == "tests" || c == "tests.rs")
}

/// 测试代码中的注释：(从 1 开始的行号, `//` 之后的文本)。非测试文件只取内联测试模块（紧跟 `mod` 的
/// `#[cfg(test)]`）之后的部分；函数体中用 `#[cfg(test)]` 标注的语句不算。
pub fn test_comments<'a>(rel: &str, text: &'a str) -> Vec<(usize, &'a str)> {
  let mut in_tests = is_test_path(rel);
  let mut out = Vec::new();
  let mut lines = text.lines().enumerate().peekable();
  while let Some((i, line)) = lines.next() {
    if in_tests {
      out.extend(comment_part(line).map(|comment| (i + 1, comment)));
    } else {
      in_tests = line.trim() == "#[cfg(test)]"
        && lines
          .peek()
          .is_some_and(|(_, next)| next.trim_start().starts_with("mod "));
    }
  }
  out
}

/// 取出一行中 `//` 开始的注释；`//` 前的双引号是奇数个时视为字符串内，继续向后找。
pub fn comment_part(line: &str) -> Option<&str> {
  let mut from = 0;
  while let Some(at) = line[from..].find("//") {
    let at = from + at;
    if line[..at].matches('"').count().is_multiple_of(2) {
      return Some(&line[at + 2..]);
    }
    from = at + 2;
  }
  None
}
