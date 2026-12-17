//! Test262 一致性运行器：用 JavaScript 模式解析固定提交的 Test262 用例，按目录、feature 与
//! 失败原因统计通过率。
//!
//! 用法：
//!   `cargo run --release --locked -p unos --example test262 -- [选项]`
//!
//! 选项：
//! - `--dir <路径>`：Test262 检出目录，默认 `target/test262`；不存在时打印获取命令后退出。
//! - `--filter <前缀>`：只跑 `test/` 下以该前缀开头的用例，例如 `language/expressions/class`。
//! - `--depth <N>`：按目录汇总时取 `test/` 下的前 N 层，默认 2。
//! - `--list-failures`：逐个列出未通过的用例、模式与诊断。
//! - `--timeout <秒>`：单个用例的解析超时，默认 10；超时视为卡死，立即以失败退出。
//! - `--require-all`：门禁模式（CI 使用）。计入的用例未全部通过、检出不是基准提交、有文件
//!   无法读取或非 UTF-8、或没有计入任何用例时，打印原因与未通过用例，以非零状态退出。
//! - `--staged`：改用 `syntax::parse` 后接 `semantic::check`，代替一遍完成检查的
//!   `parse_with_options`。两种管线的接受与拒绝应逐项一致，只有首错可能不同；对比两次运行的
//!   `--list-failures` 输出可以验证这一点。
//! - `--proposals <列表>`：提案运行。开启 `ParseOptions::proposals` 中的提案（逗号分隔的
//!   Test262 feature 名，或 `all`，见 `test262/meta.rs`），只计用到所选提案、其余 feature 都在
//!   ES2026 中的用例，与 ES2026 运行分别统计，不计入 ES2026 通过率。
//!
//! 判定规则见 `AGENTS.md` 的“验收”一节：
//! - 只计 `test/language`、`test/built-ins` 与 `test/annexB`，跳过 ECMA-402（`intl402`）、
//!   `staging` 与 `_FIXTURE` 文件，以及 `features` 不全在 ES2026 中的用例（见 `test262/meta.rs`）。
//! - `negative.phase: parse` 必须拒绝，且 `ParseErrorKind::is_syntax_error()` 为 `true`；
//!   其余用例必须接受。`Unsupported(..)` 与实现上限（`SourceTooLarge`、`NestingTooDeep`）的
//!   拒绝，正例和反例都计为未通过。
//! - `flags` 决定模式：`module` 按 Module 解析；`raw`、`noStrict` 只按非严格 Script 解析；
//!   `onlyStrict` 只按严格 Script 解析（源码前加 `"use strict";`）；其余两种 Script 都要跑。
//!   一个用例的所有模式都通过才计为通过。
//!
//! 健壮性底线：任何输入都只能返回结构化 `ParseError`。解析 panic 或超时都会使进程以非零状态
//! 退出，便于接入 CI；通过率门槛由 `--require-all` 开启。

use bumpalo::Bump;
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};
use unos_parser::{Language, ParseOptions, Proposals, SourceType};

#[path = "conformance/mod.rs"]
mod conformance;

#[path = "test262/meta.rs"]
mod meta;

#[cfg(test)]
#[path = "test262/tests.rs"]
mod tests;

use conformance::{Outcome, Pipeline, Tally, checkout_commit, dir_key, run_all, sorted_desc};
use meta::{Features, Meta, Phase, Selection};

/// `AGENTS.md` 固定的 Test262 基准提交。
const TEST262_COMMIT: &str = "2e58f87d8350ad51224617a041c6e041d52f8444";
/// 计入统计的 `test/` 子目录。
const SUITES: &[&str] = &["language", "built-ins", "annexB"];

struct Args {
  dir: PathBuf,
  filter: String,
  depth: usize,
  list_failures: bool,
  require_all: bool,
  timeout: Duration,
  pipeline: Pipeline,
  /// 提案运行开启的提案；为空时是 ES2026 运行。
  proposals: Proposals,
}

/// 一次运行中每个用例共用的设置。
#[derive(Clone, Copy, Debug)]
struct Run {
  pipeline: Pipeline,
  proposals: Proposals,
}

impl Run {
  /// ES2026 运行。
  #[cfg(test)]
  const fn es2026(pipeline: Pipeline) -> Self {
    Self {
      pipeline,
      proposals: Proposals::NONE,
    }
  }
}

fn parse_args() -> Result<Args, String> {
  let mut args = Args {
    dir: PathBuf::from("target/test262"),
    filter: String::new(),
    depth: 2,
    list_failures: false,
    require_all: false,
    timeout: Duration::from_secs(10),
    pipeline: Pipeline::Full,
    proposals: Proposals::NONE,
  };
  let mut iter = env::args().skip(1);
  while let Some(arg) = iter.next() {
    let mut value = |name: &str| iter.next().ok_or(format!("{name} 缺少参数值"));
    match arg.as_str() {
      "--dir" => args.dir = PathBuf::from(value("--dir")?),
      "--filter" => args.filter = value("--filter")?.trim_matches('/').to_owned(),
      "--depth" => {
        args.depth = value("--depth")?
          .parse()
          .map_err(|_| "--depth 需要正整数".to_owned())?;
      }
      "--timeout" => {
        let secs: u64 = value("--timeout")?
          .parse()
          .map_err(|_| "--timeout 需要秒数".to_owned())?;
        args.timeout = Duration::from_secs(secs);
      }
      "--list-failures" => args.list_failures = true,
      "--require-all" => args.require_all = true,
      "--staged" => args.pipeline = Pipeline::Staged,
      "--proposals" => args.proposals = meta::parse_proposals(&value("--proposals")?)?,
      other => return Err(format!("未知参数 {other}")),
    }
  }
  Ok(args)
}

/// 一次解析所用的模式。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Mode {
  Sloppy,
  Strict,
  Module,
}

impl Mode {
  fn label(self) -> &'static str {
    match self {
      Self::Sloppy => "Script 非严格",
      Self::Strict => "Script 严格",
      Self::Module => "Module",
    }
  }

  /// 按 `flags` 选出要跑的模式（Test262 `INTERPRETING.md` 的 “Strict Mode” 一节）。
  fn for_meta(meta: &Meta) -> &'static [Self] {
    if meta.has_flag("module") {
      &[Self::Module]
    } else if meta.has_flag("raw") || meta.has_flag("noStrict") {
      &[Self::Sloppy]
    } else if meta.has_flag("onlyStrict") {
      &[Self::Strict]
    } else {
      &[Self::Sloppy, Self::Strict]
    }
  }
}

/// 一个用例文件的处理结果。
enum Record {
  Skipped(Skip),
  Ran {
    features: Vec<String>,
    negative: bool,
    modes: Vec<(Mode, Outcome)>,
  },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Skip {
  /// `features` 含 ES2026（提案运行中还有所选提案）之外的 feature。
  Feature,
  /// 提案运行中只用 ES2026 feature 的用例，由 ES2026 运行统计。
  Es2026Only,
  /// 没有 frontmatter（多为被其他用例导入的模块）。
  NoFrontmatter,
  /// 不是合法 UTF-8；Test262 源码都是 UTF-8，出现即说明检出有误。
  NotUtf8,
}

fn main() -> ExitCode {
  let args = match parse_args() {
    Ok(args) => args,
    Err(message) => {
      eprintln!("{message}");
      return ExitCode::from(2);
    }
  };
  let features_txt = args.dir.join("features.txt");
  let Ok(features_txt) = fs::read_to_string(&features_txt) else {
    eprintln!(
      "找不到 Test262：{}\n按固定提交获取（只拉一个提交，约 50 MB）：\n  git init {dir}\n  git -C {dir} fetch --depth 1 https://github.com/tc39/test262 {TEST262_COMMIT}\n  git -C {dir} checkout FETCH_HEAD",
      features_txt.display(),
      dir = args.dir.display(),
    );
    return ExitCode::from(2);
  };
  let features = Features::from_features_txt(&features_txt);
  let commit = checkout_commit(&args.dir);
  if commit.as_deref() != Some(TEST262_COMMIT) {
    eprintln!(
      "警告：{} 的提交是 {}，不是基准提交 {TEST262_COMMIT}",
      args.dir.display(),
      commit.as_deref().unwrap_or("未知")
    );
  }

  let test_root = args.dir.join("test");
  let mut cases = Vec::new();
  for suite in SUITES {
    collect(&test_root.join(suite), &mut cases);
  }
  let mut cases: Vec<String> = cases
    .iter()
    .filter_map(|p| p.strip_prefix(&test_root).ok())
    .map(|p| p.to_string_lossy().replace('\\', "/"))
    .filter(|rel| !rel.contains("_FIXTURE") && rel.starts_with(args.filter.as_str()))
    .collect();
  cases.sort();
  if cases.is_empty() {
    eprintln!("没有匹配的用例");
    return ExitCode::from(2);
  }

  let started = Instant::now();
  let run = Run {
    pipeline: args.pipeline,
    proposals: args.proposals,
  };
  let Some(records) = run_all(&cases, args.timeout, |rel, arena| {
    run_case(&test_root.join(rel), &features, run, arena)
  }) else {
    return ExitCode::FAILURE;
  };
  let report = Report::build(&cases, &records, args.depth);
  print!(
    "{}",
    report.render(commit.as_deref(), &args.filter, args.proposals)
  );
  let unmet = if args.require_all {
    gate(&report, commit.as_deref())
  } else {
    Vec::new()
  };
  if args.list_failures || !unmet.is_empty() {
    print!("{}", render_failures(&cases, &records));
  }
  eprintln!("用时 {:.1} 秒", started.elapsed().as_secs_f64());
  let mut failed = false;
  if report.panics > 0 {
    eprintln!("健壮性底线未达成：{} 个用例 panic", report.panics);
    failed = true;
  }
  for reason in &unmet {
    eprintln!("门禁未达成：{reason}");
    failed = true;
  }
  if failed {
    ExitCode::FAILURE
  } else {
    ExitCode::SUCCESS
  }
}

/// `--require-all` 的门槛：返回全部未达成的条件，空表示达标。
fn gate(report: &Report, commit: Option<&str>) -> Vec<String> {
  let mut unmet = Vec::new();
  if report.overall.total == 0 {
    unmet.push("没有计入任何用例".to_owned());
  } else if report.overall.passed < report.overall.total {
    unmet.push(format!(
      "通过 {}/{}，未达 100%",
      report.overall.passed, report.overall.total
    ));
  }
  if let Some(&count) = report.skipped.get(&Skip::NotUtf8) {
    unmet.push(format!("{count} 个文件无法读取或非 UTF-8，检出可能损坏"));
  }
  if commit != Some(TEST262_COMMIT) {
    unmet.push(format!(
      "检出提交是 {}，不是基准提交 {TEST262_COMMIT}",
      commit.unwrap_or("未知")
    ));
  }
  unmet
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
  let Ok(entries) = fs::read_dir(dir) else {
    return;
  };
  for entry in entries.flatten() {
    let path = entry.path();
    if path.is_dir() {
      collect(&path, out);
    } else if path.extension().is_some_and(|e| e == "js") {
      out.push(path);
    }
  }
}

fn run_case(path: &Path, features: &Features, run: Run, arena: &mut Bump) -> Record {
  let Ok(bytes) = fs::read(path) else {
    return Record::Skipped(Skip::NotUtf8);
  };
  let Ok(source) = String::from_utf8(bytes) else {
    return Record::Skipped(Skip::NotUtf8);
  };
  let Some(meta) = meta::parse_frontmatter(&source) else {
    return Record::Skipped(Skip::NoFrontmatter);
  };
  match features.select(&meta, run.proposals) {
    Selection::Counted => {}
    Selection::OutOfScope => return Record::Skipped(Skip::Feature),
    Selection::Es2026Only => return Record::Skipped(Skip::Es2026Only),
  }
  let negative = meta.negative == Some(Phase::Parse);
  let modes = Mode::for_meta(&meta)
    .iter()
    .map(|&mode| {
      arena.reset();
      (mode, run_mode(&source, mode, negative, run, arena))
    })
    .collect();
  Record::Ran {
    features: meta.features,
    negative,
    modes,
  }
}

fn run_mode(source: &str, mode: Mode, negative: bool, run: Run, arena: &Bump) -> Outcome {
  let strict_source;
  let (text, source_type) = match mode {
    Mode::Sloppy => (source, SourceType::Script),
    Mode::Strict => {
      strict_source = format!("\"use strict\";\n{source}");
      (strict_source.as_str(), SourceType::Script)
    }
    Mode::Module => (source, SourceType::Module),
  };
  let options = ParseOptions::default()
    .with_language(Language::JavaScript)
    .with_source_type(source_type)
    .with_proposals(run.proposals);
  run.pipeline.judge(text, negative, options, arena)
}

#[derive(Default)]
struct Report {
  overall: Tally,
  positive: Tally,
  negative: Tally,
  modes: BTreeMap<Mode, Tally>,
  skipped: BTreeMap<Skip, usize>,
  /// 按用例（取第一个未通过模式）统计的失败原因。
  reasons: BTreeMap<&'static str, usize>,
  /// 尚未支持的语法种类，按用例计数。
  unsupported: BTreeMap<String, usize>,
  dirs: BTreeMap<String, Tally>,
  features: BTreeMap<String, Tally>,
  panics: usize,
}

impl Report {
  fn build(cases: &[String], records: &[Record], depth: usize) -> Self {
    let mut report = Self::default();
    for (rel, record) in cases.iter().zip(records) {
      let (features, negative, modes) = match record {
        Record::Skipped(skip) => {
          *report.skipped.entry(*skip).or_default() += 1;
          continue;
        }
        Record::Ran {
          features,
          negative,
          modes,
        } => (features, *negative, modes),
      };
      let failure = modes.iter().map(|(_, o)| o).find(|o| **o != Outcome::Pass);
      let passed = failure.is_none();
      report.overall.add(passed);
      if negative {
        report.negative.add(passed);
      } else {
        report.positive.add(passed);
      }
      for (mode, outcome) in modes {
        report
          .modes
          .entry(*mode)
          .or_default()
          .add(*outcome == Outcome::Pass);
      }
      if let Some(failure) = failure {
        *report.reasons.entry(failure.reason()).or_default() += 1;
        if let Outcome::Unsupported(kind) = failure {
          *report.unsupported.entry(kind.clone()).or_default() += 1;
        }
      }
      if modes.iter().any(|(_, o)| matches!(o, Outcome::Panic(_))) {
        report.panics += 1;
      }
      report
        .dirs
        .entry(dir_key(rel, depth))
        .or_default()
        .add(passed);
      if features.is_empty() {
        report
          .features
          .entry("（未标注）".to_owned())
          .or_default()
          .add(passed);
      }
      for feature in features {
        report
          .features
          .entry(feature.clone())
          .or_default()
          .add(passed);
      }
    }
    report
  }

  fn render(&self, commit: Option<&str>, filter: &str, proposals: Proposals) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    let commit = commit.map_or("未知提交", |c| &c[..c.len().min(8)]);
    let scope = if filter.is_empty() { "全部" } else { filter };
    let target = if proposals == Proposals::NONE {
      "ES2026".to_owned()
    } else {
      format!("提案：{}", meta::proposal_names(proposals).join("、"))
    };
    let _ = writeln!(
      out,
      "# Test262 {commit}（JavaScript 模式，{target}，范围：{scope}）\n"
    );
    let _ = writeln!(out, "| 项目 | 通过 | 计入 | 通过率 |\n|---|---:|---:|---:|");
    let row = |out: &mut String, name: &str, t: Tally| t.write_row(out, name);
    row(&mut out, "**合计**", self.overall);
    row(&mut out, "正例（必须接受）", self.positive);
    row(&mut out, "反例（parse 阶段必须拒绝）", self.negative);
    for (mode, tally) in &self.modes {
      row(&mut out, &format!("模式：{}", mode.label()), *tally);
    }
    let skip_label = |s: &Skip| match s {
      Skip::Feature => "features 不在所选范围",
      Skip::Es2026Only => "只用 ES2026 feature（由 ES2026 运行统计）",
      Skip::NoFrontmatter => "无 frontmatter",
      Skip::NotUtf8 => "无法读取或非 UTF-8",
    };
    let skipped: Vec<String> = self
      .skipped
      .iter()
      .map(|(s, n)| format!("{} {n}", skip_label(s)))
      .collect();
    let _ = writeln!(
      out,
      "\n跳过：{}（另有 `intl402`、`staging` 与 `_FIXTURE` 文件不在范围内）",
      if skipped.is_empty() {
        "无".to_owned()
      } else {
        skipped.join("，")
      }
    );

    let _ = writeln!(out, "\n## 未通过原因（按用例的第一个未通过模式）\n");
    let _ = writeln!(out, "| 原因 | 用例数 |\n|---|---:|");
    for (reason, count) in sorted_desc(&self.reasons) {
      let _ = writeln!(out, "| {reason} | {count} |");
    }
    if !self.unsupported.is_empty() {
      let _ = writeln!(out, "\n## 尚未支持的语法（按用例数）\n");
      let _ = writeln!(out, "| UnsupportedSyntax | 用例数 |\n|---|---:|");
      for (kind, count) in sorted_desc(&self.unsupported) {
        let _ = writeln!(out, "| `{kind}` | {count} |");
      }
    }

    let _ = writeln!(out, "\n## 按目录\n");
    let _ = writeln!(out, "| 目录 | 通过 | 计入 | 通过率 |\n|---|---:|---:|---:|");
    for (dir, tally) in &self.dirs {
      row(&mut out, &format!("`{dir}`"), *tally);
    }
    let _ = writeln!(out, "\n## 按 feature（一个用例可计入多个 feature）\n");
    let _ = writeln!(
      out,
      "| feature | 通过 | 计入 | 通过率 |\n|---|---:|---:|---:|"
    );
    for (feature, tally) in &self.features {
      row(&mut out, &format!("`{feature}`"), *tally);
    }
    out
  }
}

fn render_failures(cases: &[String], records: &[Record]) -> String {
  use std::fmt::Write as _;
  let mut out = String::from("\n## 未通过用例\n\n");
  for (rel, record) in cases.iter().zip(records) {
    let Record::Ran { modes, .. } = record else {
      continue;
    };
    for (mode, outcome) in modes {
      if *outcome != Outcome::Pass {
        let _ = writeln!(
          out,
          "- `{rel}` [{}] {} {}",
          mode.label(),
          outcome.reason(),
          outcome.detail()
        );
      }
    }
  }
  out
}
