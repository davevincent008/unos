//! 收集语料目录中的源文件。

use super::case::Line;
use std::fs;
use std::io;
use std::path::Path;

/// 递归收集 `dir` 中的源文件，路径以 `prefix/` 开头；跳过隐藏目录，不跟随符号链接。
pub fn collect(dir: &Path, prefix: &str, out: &mut Vec<String>) -> io::Result<()> {
  for entry in fs::read_dir(dir)? {
    let entry = entry?;
    let name = entry.file_name();
    let name = name.to_string_lossy();
    let path = format!("{prefix}/{name}");
    let kind = entry.file_type()?;
    if kind.is_dir() {
      if !name.starts_with('.') {
        collect(&entry.path(), &path, out)?;
      }
    } else if kind.is_file() && Line::of(&name).is_some() {
      out.push(path);
    }
  }
  Ok(())
}
