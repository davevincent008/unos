//! 缩减：反复删去一段，只要失败种类不变就保留删减后的结果。

use super::mutate::tokenize;
use std::time::Instant;

/// 缩减的上限，先到者为准。
#[derive(Clone, Copy, Debug)]
pub struct Budget {
  pub attempts: usize,
  pub deadline: Instant,
}

impl Budget {
  fn spend(&mut self) -> bool {
    let left = self.attempts > 0 && Instant::now() < self.deadline;
    self.attempts = self.attempts.saturating_sub(1);
    left
  }
}

/// 缩减 `source`。`fails` 判断一份源码是否仍以同样的方式失败；用完 `budget` 时返回当时的结果。
pub fn minimize(source: &str, mut budget: Budget, mut fails: impl FnMut(&str) -> bool) -> String {
  let tokens = remove_chunks(tokenize(source), &mut budget, &mut fails);
  let source = tokens.concat();
  let chars = source.split_inclusive(|_: char| true).collect();
  remove_chunks(chars, &mut budget, &mut fails).concat()
}

/// 从一半开始，每轮把删去的段长减半；段长为 1 时重复到不能再删。
fn remove_chunks<'a>(
  mut parts: Vec<&'a str>,
  budget: &mut Budget,
  fails: &mut impl FnMut(&str) -> bool,
) -> Vec<&'a str> {
  let mut size = parts.len().div_ceil(2);
  while size > 0 {
    let before = parts.len();
    let mut at = 0;
    while at < parts.len() {
      if !budget.spend() {
        return parts;
      }
      let end = (at + size).min(parts.len());
      let shorter = [&parts[..at], &parts[end..]].concat();
      if fails(&shorter.concat()) {
        parts = shorter;
      } else {
        at = end;
      }
    }
    if size > 1 {
      size = size.div_ceil(2);
    } else if parts.len() == before {
      break;
    }
  }
  parts
}
