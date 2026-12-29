//! JavaScript 规则覆盖统计：ECMA-262 ES2026 的每个产生式和每条早期错误，有没有带出处的本地测试
//! （`AGENTS.md` “验收”一节的第一项）。
//!
//! 用法：
//!   `cargo run --release --locked -p unos --example rule_coverage -- [选项]`
//!
//! 选项：
//! - `--spec-dir <路径>`：规范页面缓存目录，默认 `target/ecma262-2026`；缺页时用 `curl` 从
//!   `https://tc39.es/ecma262/2026/multipage/` 下载。规范页面不提交到仓库。
//! - `--offline`：只读缓存，缺页即失败。
//! - `--test262 <路径>`：Test262 检出目录，默认 `target/test262`；不存在时不做交叉对照。
//! - `--filter <节号>`：只统计该节及其子节，例如 `13.15`。
//! - `--list-uncovered`：逐个列出没有精确标签覆盖的单元。
//! - `--require-all`：门禁模式（CI 使用）。有单元没有精确标签时逐个列出，以非零状态退出。
//!
//! 统计分两层：
//! - 节级：本地测试注释引用了某节，就记该节的全部单元已覆盖。立即可用，但会高估。
//! - 规则级：只认精确标签 `§14.2 Block`（该节定义的产生式）与 `§13.15.1 EE#2`（早期错误条款的
//!   第 2 条），格式见 `rule_coverage/cite.rs`。
//!
//! Test262 一列按用例 frontmatter 的 `esid` 判断：`sec-…` 命中单元所在条款，或 `prod-X` 命中
//! 产生式 X。它同样是条款级的近似；“本地与 Test262 都没有覆盖”的单元需要补本地用例。
//!
//! 引用了规范中不存在的 ES2026 节号、文法所在的节后面跟着别处定义的产生式名，或早期错误序号越界时，
//! 打印位置并以非零状态退出，避免标签悄悄失效。

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

#[path = "rule_coverage/cite.rs"]
mod cite;
#[path = "rule_coverage/comments.rs"]
mod comments;
#[path = "rule_coverage/spec.rs"]
mod spec;

#[cfg(test)]
#[path = "rule_coverage/tests.rs"]
mod tests;

use cite::{BASE_EDITION, Citation, Tag};
use spec::{GRAMMAR_PAGES, Grammar, Spec, Unit};

const SPEC_URL: &str = "https://tc39.es/ecma262/2026/multipage/";
/// 交叉对照的 Test262 目录：语法用例与正则表达式文法用例。
const TEST262_DIRS: &[&str] = &["language", "annexB", "built-ins/RegExp"];

struct Args {
  spec_dir: PathBuf,
  offline: bool,
  test262: PathBuf,
  filter: String,
  list_uncovered: bool,
  require_all: bool,
}

fn parse_args() -> Result<Args, String> {
  let mut args = Args {
    spec_dir: PathBuf::from("target/ecma262-2026"),
    offline: false,
    test262: PathBuf::from("target/test262"),
    filter: String::new(),
    list_uncovered: false,
    require_all: false,
  };
  let mut iter = env::args().skip(1);
  while let Some(arg) = iter.next() {
    let mut value = |name: &str| iter.next().ok_or(format!("{name} 缺少参数值"));
    match arg.as_str() {
      "--spec-dir" => args.spec_dir = PathBuf::from(value("--spec-dir")?),
      "--offline" => args.offline = true,
      "--test262" => args.test262 = PathBuf::from(value("--test262")?),
      "--filter" => args.filter = value("--filter")?.trim_start_matches('§').to_owned(),
      "--list-uncovered" => args.list_uncovered = true,
      "--require-all" => args.require_all = true,
      other => return Err(format!("未知参数 {other}")),
    }
  }
  Ok(args)
}

fn main() -> ExitCode {
  let args = match parse_args() {
    Ok(args) => args,
    Err(message) => {
      eprintln!("{message}");
      return ExitCode::from(2);
    }
  };
  let spec = match load_spec(&args.spec_dir, args.offline) {
    Ok(spec) => spec,
    Err(message) => {
      eprintln!("{message}");
      return ExitCode::from(2);
    }
  };
  let citations: Vec<Citation> = comments::rust_files(Path::new("crates"))
    .iter()
    .flat_map(|(rel, text)| cite::scan_file(rel, text))
    .collect();
  if citations.is_empty() {
    eprintln!("没有找到任何引用；请在仓库根目录运行");
    return ExitCode::from(2);
  }
  let checked = check_citations(&spec, &citations);
  let test262 = Test262Hits::load(&args.test262);
  let units: Vec<&Unit> = spec
    .units
    .iter()
    .filter(|u| in_filter(u.section(), &args.filter))
    .collect();
  let rows: Vec<Row<'_>> = units
    .iter()
    .map(|unit| Row::new(unit, &checked, test262.as_ref()))
    .collect();

  print!(
    "{}",
    render_summary(&rows, &args.filter, test262.is_some(), &checked)
  );
  let unmet = if args.require_all { gate(&rows) } else { None };
  if args.list_uncovered || unmet.is_some() {
    print!("{}", render_uncovered(&rows, test262.is_some()));
  }
  if !checked.problems.is_empty() {
    eprintln!("\n引用有误（{} 处）：", checked.problems.len());
    for problem in &checked.problems {
      eprintln!("  {problem}");
    }
  }
  if let Some(reason) = &unmet {
    eprintln!("门禁未达成：{reason}");
  }
  if checked.problems.is_empty() && unmet.is_none() {
    ExitCode::SUCCESS
  } else {
    ExitCode::FAILURE
  }
}

/// `--require-all` 的门槛：每个单元都有精确标签；未达成时返回原因。
fn gate(rows: &[Row<'_>]) -> Option<String> {
  let covered = rows.iter().filter(|row| row.rule_level).count();
  if rows.is_empty() {
    Some("没有匹配的单元".to_owned())
  } else if covered < rows.len() {
    Some(format!("规则级覆盖 {covered}/{}，未达 100%", rows.len()))
  } else {
    None
  }
}

/// 读取（必要时下载）目录页与各文法页并抽取单元。
fn load_spec(dir: &Path, offline: bool) -> Result<Spec, String> {
  let index = load_page(dir, "index", offline)?;
  let mut pages = Vec::new();
  for page in GRAMMAR_PAGES {
    pages.push((*page, load_page(dir, page, offline)?));
  }
  let spec = Spec::build(&index, &pages);
  if spec.units.is_empty() || spec.clauses.is_empty() {
    return Err(format!(
      "{} 中的规范页面无法解析；删除该目录后重试",
      dir.display()
    ));
  }
  Ok(spec)
}

fn load_page(dir: &Path, page: &str, offline: bool) -> Result<String, String> {
  let path = dir.join(format!("{page}.html"));
  if !path.exists() {
    if offline {
      return Err(format!("--offline：缺少 {}", path.display()));
    }
    fs::create_dir_all(dir).map_err(|e| format!("无法创建 {}：{e}", dir.display()))?;
    let url = if page == "index" {
      SPEC_URL.to_owned()
    } else {
      format!("{SPEC_URL}{page}.html")
    };
    eprintln!("下载 {url}");
    let partial = path.with_extension("html.part");
    let status = Command::new("curl")
      .args(["-sSfL", "--retry", "2", "-o"])
      .arg(&partial)
      .arg(&url)
      .status()
      .map_err(|e| format!("无法运行 curl：{e}"))?;
    if !status.success() {
      return Err(format!("下载 {url} 失败（{status}）"));
    }
    fs::rename(&partial, &path).map_err(|e| format!("无法写入 {}：{e}", path.display()))?;
  }
  fs::read_to_string(&path).map_err(|e| format!("无法读取 {}：{e}", path.display()))
}

/// 校验后的引用：节级与规则级的命中集合，以及问题清单。
#[derive(Debug, Default)]
struct Checked {
  sections: BTreeSet<String>,
  productions: BTreeSet<(String, String)>,
  early_errors: BTreeSet<(String, usize)>,
  /// 引用旧版本的位置，提示改为 ES2026。
  old_editions: Vec<String>,
  problems: Vec<String>,
}

fn check_citations(spec: &Spec, citations: &[Citation]) -> Checked {
  let mut checked = Checked::default();
  for c in citations {
    let at = format!("{}:{}", c.file, c.line);
    if c.edition != BASE_EDITION {
      checked
        .old_editions
        .push(format!("{at} ES{} §{}", c.edition, c.section));
      continue;
    }
    if !spec.sections.contains(&c.section) {
      checked
        .problems
        .push(format!("{at}：ES2026 没有 §{}", c.section));
      continue;
    }
    checked.sections.insert(c.section.clone());
    match &c.tag {
      Some(Tag::Production(name)) if spec.is_production_name(name) => {
        if spec.defines(&c.section, name) {
          checked
            .productions
            .insert((c.section.clone(), name.clone()));
        } else if spec.defines_any(&c.section) {
          // 节内有文法却没有这个产生式：多半是节号写错。其余节（早期错误、静态语义等）
          // 后面跟产生式名是说明文字，例如 `§15.7.1 ClassStaticBlockBody 的早期错误`。
          checked
            .problems
            .push(format!("{at}：§{} 没有定义产生式 {name}", c.section));
        }
      }
      Some(Tag::EarlyError(index)) => {
        let count = spec.early_error_count(&c.section);
        if (1..=count).contains(index) {
          checked.early_errors.insert((c.section.clone(), *index));
        } else if count == 0 {
          checked
            .problems
            .push(format!("{at}：§{} 不是早期错误条款", c.section));
        } else {
          checked.problems.push(format!(
            "{at}：§{} 只有 {count} 条早期错误，没有 EE#{index}",
            c.section
          ));
        }
      }
      _ => {}
    }
  }
  checked
}

/// Test262 用例 frontmatter 中出现过的 `esid`。
struct Test262Hits {
  clauses: BTreeSet<String>,
  productions: BTreeSet<String>,
}

impl Test262Hits {
  fn load(dir: &Path) -> Option<Self> {
    let root = dir.join("test");
    if !root.is_dir() {
      eprintln!("找不到 {}，跳过 Test262 交叉对照", root.display());
      return None;
    }
    let mut hits = Self {
      clauses: BTreeSet::new(),
      productions: BTreeSet::new(),
    };
    for sub in TEST262_DIRS {
      hits.collect(&root.join(sub));
    }
    Some(hits)
  }

  fn collect(&mut self, dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
      return;
    };
    for entry in entries.flatten() {
      let path = entry.path();
      if path.is_dir() {
        self.collect(&path);
      } else if path.extension().is_some_and(|e| e == "js")
        && let Ok(text) = fs::read_to_string(&path)
        && let Some(esid) = esid(&text)
      {
        self.add(esid);
      }
    }
  }

  fn add(&mut self, esid: &str) {
    if let Some(name) = esid.strip_prefix("prod-") {
      self.productions.insert(name.to_owned());
    } else {
      self.clauses.insert(esid.to_owned());
    }
  }

  fn covers(&self, unit: &Unit) -> bool {
    self.clauses.contains(unit.clause())
      || matches!(unit, Unit::Production { name, .. } if self.productions.contains(name))
  }
}

/// frontmatter 中的 `esid:` 值。
fn esid(source: &str) -> Option<&str> {
  let start = source.find("/*---")?;
  let end = start + source[start..].find("---*/")?;
  source[start..end].lines().find_map(|line| {
    let value = line.trim().strip_prefix("esid:")?.trim();
    (!value.is_empty()).then_some(value)
  })
}

/// `section` 是 `filter` 本身或其子节。
fn in_filter(section: &str, filter: &str) -> bool {
  filter.is_empty()
    || section == filter
    || section
      .strip_prefix(filter)
      .is_some_and(|rest| rest.starts_with('.'))
}

/// 一个单元的覆盖情况。
struct Row<'a> {
  unit: &'a Unit,
  section_level: bool,
  rule_level: bool,
  test262: bool,
}

impl<'a> Row<'a> {
  fn new(unit: &'a Unit, checked: &Checked, test262: Option<&Test262Hits>) -> Self {
    let section = unit.section().to_owned();
    let rule_level = match unit {
      Unit::Production { name, .. } => checked
        .productions
        .contains(&(section.clone(), name.clone())),
      Unit::EarlyError { index, .. } => checked.early_errors.contains(&(section.clone(), *index)),
    };
    Self {
      unit,
      section_level: rule_level || checked.sections.contains(&section),
      rule_level,
      test262: test262.is_some_and(|hits| hits.covers(unit)),
    }
  }

  fn category(&self) -> &'static str {
    match self.unit {
      Unit::Production { grammar, .. } => grammar.label(),
      Unit::EarlyError { .. } => "早期错误",
    }
  }

  /// 章：节号的第一段，附录为字母。
  fn chapter(&self) -> &str {
    let section = self.unit.section();
    section.split('.').next().unwrap_or(section)
  }
}

#[derive(Default)]
struct Tally {
  total: usize,
  section_level: usize,
  rule_level: usize,
  test262: usize,
  neither: usize,
}

impl Tally {
  fn add(&mut self, row: &Row<'_>) {
    self.total += 1;
    self.section_level += usize::from(row.section_level);
    self.rule_level += usize::from(row.rule_level);
    self.test262 += usize::from(row.test262);
    self.neither += usize::from(!row.section_level && !row.test262);
  }
}

fn percent(part: usize, total: usize) -> String {
  if total == 0 {
    return "-".to_owned();
  }
  #[allow(clippy::cast_precision_loss)]
  let ratio = part as f64 * 100.0 / total as f64;
  format!("{part} ({ratio:.1}%)")
}

fn render_summary(rows: &[Row<'_>], filter: &str, with_test262: bool, checked: &Checked) -> String {
  use std::fmt::Write as _;
  let mut out = String::new();
  let scope = if filter.is_empty() {
    String::new()
  } else {
    format!("，§{filter}")
  };
  let _ = writeln!(out, "ECMA-262 ES2026 规则覆盖{scope}");
  let _ = writeln!(
    out,
    "节级：本地测试引用了单元所在的节（会高估）；规则级：精确标签；Test262：esid 命中所在条款{}",
    if with_test262 {
      ""
    } else {
      "（未检出，本列为空）"
    }
  );
  let header = format!(
    "{:<26}{:>6}  {:>16}  {:>16}  {:>16}  {:>16}",
    "", "单元", "节级", "规则级", "Test262", "两者皆无"
  );
  let mut by_category: BTreeMap<&str, Tally> = BTreeMap::new();
  let mut by_chapter: BTreeMap<(usize, &str), Tally> = BTreeMap::new();
  let mut overall = Tally::default();
  for row in rows {
    by_category.entry(row.category()).or_default().add(row);
    let chapter = row.chapter();
    let order = chapter.parse::<usize>().unwrap_or(usize::MAX);
    by_chapter.entry((order, chapter)).or_default().add(row);
    overall.add(row);
  }
  let line = |out: &mut String, label: &str, t: &Tally| {
    let _ = writeln!(
      out,
      "{label:<26}{:>6}  {:>16}  {:>16}  {:>16}  {:>16}",
      t.total,
      percent(t.section_level, t.total),
      percent(t.rule_level, t.total),
      percent(t.test262, t.total),
      percent(t.neither, t.total),
    );
  };
  let _ = writeln!(out, "\n{header}");
  for (label, tally) in &by_category {
    line(&mut out, label, tally);
  }
  line(&mut out, "合计", &overall);
  let _ = writeln!(out, "\n按章：\n{header}");
  for ((_, chapter), tally) in &by_chapter {
    line(&mut out, &format!("§{chapter}"), tally);
  }
  let _ = writeln!(
    out,
    "\n已校验的引用：{} 节，产生式标签 {}，早期错误标签 {}",
    checked.sections.len(),
    checked.productions.len(),
    checked.early_errors.len()
  );
  if !checked.old_editions.is_empty() {
    let _ = writeln!(out, "引用旧版本的位置（不计入，建议改为 ES2026 节号）：");
    for at in &checked.old_editions {
      let _ = writeln!(out, "  {at}");
    }
  }
  out
}

fn render_uncovered(rows: &[Row<'_>], with_test262: bool) -> String {
  use std::fmt::Write as _;
  let mut out = String::from("\n没有精确标签的单元（节级 / Test262；两者皆无的标 !）：\n");
  for row in rows.iter().filter(|r| !r.rule_level) {
    let mark = |b: bool| if b { '✓' } else { '·' };
    let neither = if !row.section_level && !row.test262 {
      '!'
    } else {
      ' '
    };
    let t262 = if with_test262 { mark(row.test262) } else { '-' };
    let detail = match row.unit {
      Unit::Production { grammar, .. } => match grammar {
        Grammar::Syntactic => String::new(),
        Grammar::Lexical => "（词法）".to_owned(),
      },
      Unit::EarlyError {
        productions,
        summary,
        ..
      } => format!("[{}] {summary}", productions.join(", ")),
    };
    let _ = writeln!(
      out,
      "{neither} {} {t262}  {:<34}{detail}",
      mark(row.section_level),
      row.unit.tag()
    );
  }
  out
}
