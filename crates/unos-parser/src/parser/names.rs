//! 名称查重的共用原语：参数重名、声明冲突与对象字面量的同名属性都按同一套方法查找。
//!
//! 短列表（不超过 [`SHORT_NAME_LIST`] 项）逐对比较，省掉排序的固定开销。长列表先为每项算一次
//! 名称散列，存为 [`NameKey`]，再按（散列、名称、源码顺序）排序：比较几乎只看散列，散列相同才
//! 取回名称比较原文，同名项因此相邻且按出现顺序排列，整体 `O(n log n)`。排序在调用方传入的
//! 暂存栈上进行，查完截断，不另外分配。
//!
//! 改用散列排序之前，长参数列表按名称字符串排序，每次比较都要经节点表取回两个名称再比较原文：
//! `function f(p0, …, p19999) {}` 按 Module 解析时，查重占解析 Ir 的约 81%。

use std::cmp::Ordering;

use crate::ast::{Ast, NodeId};

/// 不超过这个长度的名称列表逐对比较，更长的列表改用散列排序。
///
/// 常见函数只有几个参数，逐对比较省掉了排序的固定开销。release 构建下用 `bench_parse` 交替运行 9 轮：
/// `function f(a, b, c) { return a; }` × 20 000 按 Module 解析，从 7.138 ms 降到 6.848 ms；
/// 同一输入按 Script 解析（不检查重名）约 6.4–6.5 ms，查重开销从约 0.71 ms 降到约 0.35 ms。
pub(crate) const SHORT_NAME_LIST: usize = 8;

/// 名称的 64 位散列。只用于把同名项排到一起和快速排除不同名，冲突由原文比较确认，散列碰撞不
/// 影响结果。
#[inline]
pub(crate) fn name_hash(name: &str) -> u64 {
  name_hash_bytes(name.as_bytes())
}

/// 同 [`name_hash`]，名称以字节给出：含孤立代理项的字符串值（WTF-8）也用它。
///
/// 每次混合 8 字节，而不是逐字节。最后不足 8 字节的部分与前面的字节重叠着再读一次（不足 8 字节的
/// 名称则是首尾各 4 字节），没有按字节的循环；长度参与初值，重叠不会使不同长度的名称混淆。
#[inline]
pub(crate) fn name_hash_bytes(name: &[u8]) -> u64 {
  let length = name.len() as u64;
  // 短名称最常见，先判断。
  let word = match *name {
    [] => 0,
    [a] => u64::from(a),
    [a, b] => u64::from(u16::from_le_bytes([a, b])),
    [a, b, c] => u64::from(u32::from_le_bytes([a, b, c, 0])),
    [a, b, c, d, ..] => {
      let first = u64::from(u32::from_le_bytes([a, b, c, d]));
      if name.len() >= 8 {
        return hash_long_name(name);
      }
      let last = name
        .last_chunk::<4>()
        .map_or(0, |&last| u32::from_le_bytes(last));
      first | u64::from(last) << 32
    }
  };
  mix(length, word)
}

/// [`name_hash_bytes`] 中不短于 8 字节的名称。单独成函数，使调用方仍能内联短名称的部分。
#[inline(never)]
fn hash_long_name(name: &[u8]) -> u64 {
  let (chunks, rest) = name.as_chunks::<8>();
  let hash = chunks.iter().fold(name.len() as u64, |hash, &chunk| {
    mix(hash, u64::from_le_bytes(chunk))
  });
  match name.last_chunk::<8>() {
    Some(&last) if !rest.is_empty() => mix(hash, u64::from_le_bytes(last)),
    _ => hash,
  }
}

/// 把 `word` 混入 `hash`：128 位乘积的高低两半异或。只取低 64 位时，一块中靠后的字节只影响结果的
/// 最高几位，末字节不同的名称（`item_10`、`item_11`）在散列表中会挤进同一个桶。
#[inline]
#[expect(clippy::cast_possible_truncation, reason = "取乘积的低 64 位")]
const fn mix(hash: u64, word: u64) -> u64 {
  // 取值约等于 2^64 / pi。
  const SEED: u64 = 0x51_7c_c1_b7_27_22_0a_95;
  let product = (hash.rotate_left(5) ^ word) as u128 * SEED as u128;
  product as u64 ^ (product >> 64) as u64
}

/// 待查重的一项：名称的散列，以及携带名称的节点（节点编号按源码顺序递增）。
#[derive(Clone, Copy, Debug)]
pub(crate) struct NameKey {
  pub(crate) hash: u64,
  pub(crate) id: NodeId,
}

impl NameKey {
  /// Identifier 节点的查重键。
  #[inline]
  pub(crate) fn identifier(ast: &Ast<'_, '_>, id: NodeId) -> Self {
    Self {
      hash: name_hash(ast.identifier_name(id)),
      id,
    }
  }
}

/// 可以按名称查重的项。
pub(crate) trait Named: Copy {
  fn key(&self) -> NameKey;
}

impl Named for NameKey {
  #[inline]
  fn key(&self) -> NameKey {
    *self
  }
}

/// 按（散列、名称、源码顺序）排序：同名项相邻，组内按出现顺序排列。`cmp` 比较两个节点的
/// 名称，只在散列相同时调用。
pub(crate) fn sort_by_name<T: Named>(items: &mut [T], cmp: impl Fn(NodeId, NodeId) -> Ordering) {
  items.sort_unstable_by(|a, b| {
    let (a, b) = (a.key(), b.key());
    a.hash
      .cmp(&b.hash)
      .then_with(|| cmp(a.id, b.id))
      .then(a.id.index().cmp(&b.id.index()))
  });
}

/// 已由 [`sort_by_name`] 排好序的 `items` 中的各组同名项。`same` 判断两个节点的名称是否相同，
/// 只在散列相同时调用。
pub(crate) fn name_groups<T: Named>(
  items: &[T],
  same: impl Fn(NodeId, NodeId) -> bool,
) -> impl Iterator<Item = &[T]> {
  items.chunk_by(move |a, b| {
    let (a, b) = (a.key(), b.key());
    a.hash == b.hash && same(a.id, b.id)
  })
}

/// 已由 [`sort_by_name`] 排好序的 `items` 中是否有与 `key` 同名的项。`cmp` 的含义同
/// [`sort_by_name`]。
pub(crate) fn contains_name<T: Named>(
  items: &[T],
  key: NameKey,
  cmp: impl Fn(NodeId, NodeId) -> Ordering,
) -> bool {
  items
    .binary_search_by(|item| {
      let item = item.key();
      item.hash.cmp(&key.hash).then_with(|| cmp(item.id, key.id))
    })
    .is_ok()
}

/// `ids`（Identifier 节点，按源码顺序）中源码最早出现的第二个同名项。
///
/// 长列表把查重键压在 `scratch` 末尾，查完截断回原长度。
#[inline]
pub(crate) fn first_duplicate_identifier(
  ast: &Ast<'_, '_>,
  ids: &[NodeId],
  scratch: &mut Vec<NameKey>,
) -> Option<NodeId> {
  first_duplicate_name(ids, scratch, |id| ast.identifier_name(id).as_bytes())
}

/// `ids`（按源码顺序）中源码最早出现的第二个同名项，名称的字节由 `name` 取得，例如 Identifier、
/// ModuleExportName 或 AttributeKey 的 WTF-8 字节（字符串值可能含孤立代理项）。
///
/// 短列表逐对比较；长列表把查重键压在 `scratch` 末尾，按散列排序后逐组检查，查完截断回原长度。
pub(crate) fn first_duplicate_name<'a>(
  ids: &[NodeId],
  scratch: &mut Vec<NameKey>,
  name: impl Fn(NodeId) -> &'a [u8],
) -> Option<NodeId> {
  if ids.len() <= SHORT_NAME_LIST {
    // 按源码顺序找第一个与前面某项同名的名称
    return ids.iter().enumerate().find_map(|(i, &id)| {
      ids[..i]
        .iter()
        .any(|&earlier| name(earlier) == name(id))
        .then_some(id)
    });
  }
  let top = scratch.len();
  scratch.extend(ids.iter().map(|&id| NameKey {
    hash: name_hash_bytes(name(id)),
    id,
  }));
  let keys = &mut scratch[top..];
  sort_by_name(keys, |a, b| name(a).cmp(name(b)));
  let duplicate = name_groups(keys, |a, b| name(a) == name(b))
    .filter_map(|group| group.get(1))
    .map(|key| key.id)
    .min_by_key(|id| id.index());
  scratch.truncate(top);
  duplicate
}

/// `ids`（按源码顺序）中除各组首项之外的全部同名项，顺序不定，`name` 同 [`first_duplicate_name`]。
/// 只在带恢复的解析已找到重复项之后调用。
#[cold]
pub(crate) fn duplicate_names<'a>(
  ids: &[NodeId],
  name: impl Fn(NodeId) -> &'a [u8],
) -> Vec<NodeId> {
  let mut keys: Vec<NameKey> = ids
    .iter()
    .map(|&id| NameKey {
      hash: name_hash_bytes(name(id)),
      id,
    })
    .collect();
  sort_by_name(&mut keys, |a, b| name(a).cmp(name(b)));
  name_groups(&keys, |a, b| name(a) == name(b))
    .flat_map(|group| &group[1..])
    .map(|key| key.id)
    .collect()
}

#[cfg(test)]
mod tests {
  use super::{name_hash, name_hash_bytes};
  use std::collections::HashSet;

  // 覆盖各长度分支与 8 字节块的边界：内容相同则散列相同；改动任一字节或长度，散列随之改变。
  #[test]
  fn every_byte_and_the_length_affect_the_hash() {
    for len in 0..=40 {
      let name = vec![b'a'; len];
      let hash = name_hash_bytes(&name);
      assert_eq!(hash, name_hash_bytes(&name.clone()));
      assert_ne!(hash, name_hash_bytes(&vec![b'a'; len + 1]), "{len}");
      for at in 0..len {
        let mut changed = name.clone();
        changed[at] = b'b';
        assert_ne!(hash, name_hash_bytes(&changed), "{len} {at}");
      }
    }
  }

  // 名称表先把散列循环左移 26 位，再用低位选桶。编号后缀的名称不能挤进少数几个桶。
  #[test]
  fn numbered_names_spread_over_buckets() {
    for prefix in [
      "v",
      "item",
      "value_",
      "variable_",
      "名称",
      "a_rather_long_prefix_",
    ] {
      let buckets: HashSet<u64> = (0..1024)
        .map(|i| name_hash(&format!("{prefix}{i}")).rotate_left(26) % 2048)
        .collect();
      // 随机散列的期望约为 805 个。
      assert!(buckets.len() > 700, "{prefix}: {}", buckets.len());
    }
  }
}
