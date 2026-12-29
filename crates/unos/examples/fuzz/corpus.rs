//! 语料：只收集路径，用到时才读文件，几百 MB 的检出不会同时留在内存里。

use super::case;
use super::mutate::{Rng, floor_boundary};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const EXTENSIONS: &[&str] = &["js", "mjs", "cjs", "jsx", "ts", "mts", "cts", "tsx"];

/// 单个文件取用的字节数上限。更长的文件随机取其中一段，留出重复所需的余量。
const MAX_SOURCE: usize = 32 * 1024;

/// 各个语料目录中的源文件。
#[derive(Debug)]
pub struct Corpus {
  /// 每个目录一组。先选目录再选文件，文件少的目录才不会被文件多的淹没。
  groups: Vec<Vec<PathBuf>>,
}

impl Corpus {
  /// 递归收集 `dirs` 中的源文件，跳过隐藏目录。
  ///
  /// # Errors
  ///
  /// 目录无法读取，或其中没有源文件。
  pub fn collect(dirs: &[PathBuf]) -> Result<Self, String> {
    let mut groups = Vec::new();
    for dir in dirs {
      let mut files = Vec::new();
      collect(dir, &mut files).map_err(|error| format!("无法读取 {}：{error}", dir.display()))?;
      if files.is_empty() {
        return Err(format!("{} 中没有源文件", dir.display()));
      }
      // 目录的读取顺序因文件系统而异，排序后同一个种子才总是选到同一个文件
      files.sort();
      groups.push(files);
    }
    Ok(Self { groups })
  }

  pub fn file_count(&self) -> usize {
    self.groups.iter().map(Vec::len).sum()
  }

  /// 随机选一个文件，返回其中的一段源码。TypeScript 用例按 `@filename` 拆开后取其中一个源文件。
  pub fn pick(&self, rng: &mut Rng) -> String {
    let group = rng.pick(&self.groups);
    let path = rng.pick(group);
    let text = case::decode(&fs::read(path).unwrap_or_default());
    let text = if text.to_ascii_lowercase().contains("@filename") {
      let mut units = case::split(&text, "").units;
      units.swap_remove(rng.below(units.len())).text
    } else {
      text
    };
    window(rng, text)
  }
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
  for entry in fs::read_dir(dir)? {
    let entry = entry?;
    let path = entry.path();
    if entry.file_type()?.is_dir() {
      if !entry.file_name().to_string_lossy().starts_with('.') {
        collect(&path, out)?;
      }
    } else if path
      .extension()
      .is_some_and(|found| EXTENSIONS.iter().any(|extension| found == *extension))
    {
      out.push(path);
    }
  }
  Ok(())
}

/// 一半的情况取其中连续几行，其余取整个文件，过长时取一段。
///
/// 源码越短，变异越容易落在关键的词上，单例也越快；整个文件则保留了上下文。
fn window(rng: &mut Rng, text: String) -> String {
  if rng.one_in(2) {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let start = rng.below(lines.len());
    let end = (start + 1 + rng.below(8)).min(lines.len());
    let excerpt = lines[start.min(end)..end].concat();
    if excerpt.len() <= MAX_SOURCE {
      return excerpt;
    }
  }
  if text.len() <= MAX_SOURCE {
    return text;
  }
  let start = floor_boundary(&text, rng.below(text.len() - MAX_SOURCE));
  let end = floor_boundary(&text, start + MAX_SOURCE);
  text[start..end].to_owned()
}
