//! Test262 元数据：用例的 YAML frontmatter 与仓库根目录的 `features.txt`。
//!
//! 只解析运行器用到的字段（`flags`、`features`、`negative.phase`），格式约定见 Test262 的
//! [`INTERPRETING.md`](https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/INTERPRETING.md)
//! 与 [`CONTRIBUTING.md`](https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/CONTRIBUTING.md)。

use std::collections::BTreeSet;
use unos_parser::Proposals;

/// `negative.phase`：预期在哪个阶段失败。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
  /// 解析期（含早期错误），解析器必须拒绝。
  Parse,
  /// 模块解析期或运行期，源码本身合法，解析器必须接受。
  Later,
}

/// 一个用例的 frontmatter 中运行器关心的部分。
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Meta {
  pub flags: Vec<String>,
  pub features: Vec<String>,
  pub negative: Option<Phase>,
}

impl Meta {
  pub fn has_flag(&self, flag: &str) -> bool {
    self.flags.iter().any(|f| f == flag)
  }
}

/// 取出 `/*---` 与 `---*/` 之间的 frontmatter 并解析；没有 frontmatter 时返回 `None`。
pub fn parse_frontmatter(source: &str) -> Option<Meta> {
  let start = source.find("/*---")? + "/*---".len();
  let end = start + source[start..].find("---*/")?;
  let mut meta = Meta::default();
  // 当前所在的块：顶层键下的 `- item` 列表，或 `negative:` 下的缩进映射
  let mut block: Option<&str> = None;
  for line in source[start..end].lines() {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') {
      continue;
    }
    let indented = line.starts_with([' ', '\t']);
    if indented {
      match block {
        Some(key @ ("flags" | "features")) => {
          if let Some(item) = trimmed.strip_prefix('-') {
            list_mut(&mut meta, key).push(clean(item).to_owned());
          }
        }
        Some("negative") => {
          if let Some(phase) = trimmed.strip_prefix("phase:") {
            meta.negative = Some(if clean(phase) == "parse" {
              Phase::Parse
            } else {
              Phase::Later
            });
          }
        }
        _ => {}
      }
      continue;
    }
    let Some((key, value)) = trimmed.split_once(':') else {
      block = None;
      continue;
    };
    let value = value.trim();
    block = Some(key);
    if matches!(key, "flags" | "features")
      && let Some(inline) = value.strip_prefix('[').and_then(|v| v.strip_suffix(']'))
    {
      let list = list_mut(&mut meta, key);
      list.extend(
        inline
          .split(',')
          .map(clean)
          .filter(|s| !s.is_empty())
          .map(str::to_owned),
      );
      block = None;
    }
  }
  Some(meta)
}

fn list_mut<'m>(meta: &'m mut Meta, key: &str) -> &'m mut Vec<String> {
  if key == "flags" {
    &mut meta.flags
  } else {
    &mut meta.features
  }
}

/// 去掉 YAML 标量两侧的空白、引号和行尾注释。
fn clean(value: &str) -> &str {
  let value = value.split(" #").next().unwrap_or(value).trim();
  value.trim_matches(|c| c == '\'' || c == '"')
}

/// 已收录进 `features.txt` “Standard language features” 一节、却不在 ES2026 中的 feature。
///
/// 依据：[ecma262 `es2026` 标签](https://github.com/tc39/ecma262/tree/es2026) 的 `spec.html`
/// 中找不到对应的产生式或内置对象（`UsingDeclaration`、`Atomics.pause`、`Iterator.zip`、
/// `Iterator.prototype.chunks`、`Iterator.prototype.includes`、`Temporal`）。
/// 更换 Test262 基准提交时须重新核对。
const AFTER_ES2026: &[&str] = &[
  "Atomics.pause",
  "explicit-resource-management",
  "iterator-chunking",
  "iterator-includes",
  "joint-iteration",
  "Temporal",
  // ECMA-402 的时区规范化
  "canonical-tz",
];

/// 由 `features.txt` 得出的 ES2026 feature 集合。
pub struct Features {
  es2026: BTreeSet<String>,
}

impl Features {
  /// 解析 `features.txt`：“Standard language features” 与 “Test-Harness Features” 两节计入，
  /// 其前的 stage 3 提案不计入；再去掉 [`AFTER_ES2026`] 和 ECMA-402（`Intl` 开头）的 feature。
  pub fn from_features_txt(text: &str) -> Self {
    let mut es2026 = BTreeSet::new();
    let mut standard = false;
    for line in text.lines() {
      if line.starts_with("## ") {
        standard = line.contains("Standard language features") || line.contains("Test-Harness");
        continue;
      }
      let name = line.split('#').next().unwrap_or("").trim();
      if standard
        && !name.is_empty()
        && !AFTER_ES2026.contains(&name)
        && !name.to_ascii_lowercase().starts_with("intl")
      {
        es2026.insert(name.to_owned());
      }
    }
    Self { es2026 }
  }

  /// 用例在一次运行中是否计入。`proposals` 为空时是 ES2026 运行：`features` 须全在 ES2026 中。
  /// 否则是提案运行：`features` 须全在 ES2026 或所选提案中，且至少有一个属于所选提案，只用
  /// ES2026 feature 的用例留给 ES2026 运行，两者分别统计。
  pub fn select(&self, meta: &Meta, proposals: Proposals) -> Selection {
    if proposals == Proposals::NONE {
      return if self.first_excluded(meta).is_some() {
        Selection::OutOfScope
      } else {
        Selection::Counted
      };
    }
    let mut uses_proposal = false;
    for feature in &meta.features {
      match proposal_feature(feature) {
        Some(proposal) if proposals.contains(proposal) => uses_proposal = true,
        _ if self.es2026.contains(feature) => {}
        _ => return Selection::OutOfScope,
      }
    }
    if uses_proposal {
      Selection::Counted
    } else {
      Selection::Es2026Only
    }
  }

  /// 返回第一个不在 ES2026 中的 feature；全部在 ES2026 中时返回 `None`。
  pub fn first_excluded<'m>(&self, meta: &'m Meta) -> Option<&'m str> {
    meta
      .features
      .iter()
      .map(String::as_str)
      .find(|f| !self.es2026.contains(*f))
  }
}

/// [`Features::select`] 的结果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selection {
  Counted,
  /// `features` 含 ES2026 与所选提案之外的 feature。
  OutOfScope,
  /// 提案运行中只用 ES2026 feature 的用例。
  Es2026Only,
}

/// 提案开关对应的 Test262 feature（`features.txt` 的 “Proposed language features” 一节，以及
/// [`AFTER_ES2026`] 中的 `explicit-resource-management`）。`source-phase-imports-module-source`
/// 是同一提案的 harness feature：宿主须为特殊说明符 `<module source>` 提供模块源对象。
const PROPOSAL_FEATURES: &[(&str, Proposals)] = &[
  (
    "explicit-resource-management",
    Proposals::EXPLICIT_RESOURCE_MANAGEMENT,
  ),
  ("decorators", Proposals::DECORATORS),
  ("source-phase-imports", Proposals::SOURCE_PHASE_IMPORTS),
  (
    "source-phase-imports-module-source",
    Proposals::SOURCE_PHASE_IMPORTS,
  ),
  ("import-defer", Proposals::IMPORT_DEFER),
];

/// Test262 feature 对应的提案开关。
pub fn proposal_feature(feature: &str) -> Option<Proposals> {
  PROPOSAL_FEATURES
    .iter()
    .find(|(name, _)| *name == feature)
    .map(|&(_, proposal)| proposal)
}

/// 解析 `--proposals` 的参数：逗号分隔的 Test262 feature 名，或 `all`。
pub fn parse_proposals(list: &str) -> Result<Proposals, String> {
  let mut proposals = Proposals::NONE;
  for name in list.split(',').map(str::trim).filter(|s| !s.is_empty()) {
    proposals = proposals.union(if name == "all" {
      Proposals::ALL
    } else {
      proposal_feature(name).ok_or_else(|| {
        let names: Vec<&str> = PROPOSAL_FEATURES.iter().map(|(name, _)| *name).collect();
        format!("未知提案 {name}，可选：all、{}", names.join("、"))
      })?
    });
  }
  if proposals == Proposals::NONE {
    return Err("--proposals 至少要选一个提案".to_owned());
  }
  Ok(proposals)
}

/// `proposals` 中各提案的 Test262 feature 名，每个提案取第一个。
pub fn proposal_names(proposals: Proposals) -> Vec<&'static str> {
  let mut seen = Proposals::NONE;
  let mut names = Vec::new();
  for &(name, proposal) in PROPOSAL_FEATURES {
    if proposals.contains(proposal) && !seen.contains(proposal) {
      seen = seen.union(proposal);
      names.push(name);
    }
  }
  names
}
