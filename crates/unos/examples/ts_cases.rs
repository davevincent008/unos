//! TypeScript 官方用例运行器：解析 microsoft/TypeScript `main` 的编译器用例，与
//! `.errors.txt` 基线中的语法类诊断比较，统计通过率。
//!
//! 用法：
//!   `cargo run --release --locked -p unos --example ts_cases -- [选项]`
//!
//! 选项：
//! - `--dir <路径>`：TypeScript 检出目录，默认 `target/typescript`；不存在时打印获取命令后退出。
//! - `--filter <前缀>`：只跑 `tsc/testdata/tests/cases/` 下以该前缀开头的用例，例如
//!   `conformance/types`。
//! - `--depth <N>`：按目录汇总时取 `cases/` 下的前 N 层，默认 2。
//! - `--list-failures`：逐个列出未通过的源文件、诊断码与原因。
//! - `--timeout <秒>`：单个用例的超时，默认 10；超时视为卡死，立即以失败退出。
//! - `--require-all`：门禁模式（CI 使用）。任一条线未全部通过或没有计入用例、有产生位置不明的诊断
//!   尚未判定、检出不是固定提交（`ts_cases/codes.rs` 的 `TYPESCRIPT_COMMIT`）时，打印原因与相应的
//!   源文件，以非零状态退出。
//!   带 `--filter` 时允许某条线没有用例。
//! - `--staged`：改用 `syntax::parse` 后接 `semantic::check`，同 `test262` 示例。
//!
//! 判定规则见 `AGENTS.md` 的“验收”与“怎样算语法错误”：
//! - 以源文件为单位计数：一个用例可以用 `@filename` 拆成多个源文件。按扩展名分成 TypeScript、
//!   JSX/TSX、声明文件与 JavaScript 四条线，分别统计，不合并。
//! - 基线中该文件有语法类诊断时必须以语法错误拒绝，否则必须接受。诊断码的分类由检出中的 tsc
//!   源码得出（见 `ts_cases/codes.rs`）。
//! - `Unsupported(..)` 与实现上限的拒绝都计为未通过。
//! - 注释里的诊断（JSDoc 类型、三斜线指令）不计。
//! - 没有基线（上游跳过）、没有参与编译、诊断可能被 `@ts-ignore` 等抑制、只有取决于编译选项的诊断、
//!   只有解析器有意不检查的诊断（见 `ts_cases/codes.rs` 的 `UNCHECKED`），以及各选项组合结论不同的
//!   文件不计入，单独列出数量。
//! - 诊断码既有语法类又有普通产生位置时，按诊断位置的源码判定，见 `ts_cases/verdicts.rs`；没有判定的
//!   文件不计入，`--require-all` 时失败。
//! - 结论取决于类型信息或编译选项，以及 JavaScript 模式以 ECMA-262 为准而与 tsc 不同、已逐个核实的
//!   文件，列在 `ts_cases/differences.rs`，同样不计入。
//!
//! 解析 panic、超时或任一名单过时使进程以非零状态退出；通过率门槛由 `--require-all` 开启。

use bumpalo::Bump;
use std::collections::BTreeMap;
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};
use unos_parser::{Language, ParseOptions, Proposals, SourceType};

#[path = "ts_cases/case.rs"]
mod case;
#[path = "ts_cases/codes.rs"]
#[allow(dead_code, reason = "与 ts_rule_coverage 共用")]
mod codes;
#[path = "conformance/mod.rs"]
mod conformance;
#[path = "ts_cases/differences.rs"]
mod differences;
#[path = "ts_cases/verdicts.rs"]
mod verdicts;

#[cfg(test)]
#[path = "ts_cases/tests.rs"]
mod tests;

use case::{Case, Diagnostic, Unit};
use codes::{Class, Codes, TYPESCRIPT_COMMIT};
use conformance::{Outcome, Pipeline, Tally, checkout_commit, dir_key, run_all, sorted_desc};
use verdicts::Verdict;

/// 上游在期望 tsc 不去解析的文件中写的占位内容（例如 compiler/duplicatePackage.ts 中按包去重的
/// `node_modules` 副本）；`.types` 基线仍列出它，须另行识别。
const UNPARSED_CONTENT: &str = "content not parsed";

/// 计入统计的 `tests/cases/` 子目录，与 `baselines/reference/` 下的目录同名。
const SUITES: &[&str] = &["compiler", "conformance"];

struct Args {
  dir: PathBuf,
  filter: String,
  depth: usize,
  list_failures: bool,
  require_all: bool,
  timeout: Duration,
  pipeline: Pipeline,
}

fn parse_args() -> Result<Args, String> {
  let mut args = Args {
    dir: PathBuf::from("target/typescript"),
    filter: String::new(),
    depth: 2,
    list_failures: false,
    require_all: false,
    timeout: Duration::from_secs(10),
    pipeline: Pipeline::Full,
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
      other => return Err(format!("未知参数 {other}")),
    }
  }
  Ok(args)
}

/// 验收线，由源文件的扩展名决定。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Line {
  TypeScript,
  Jsx,
  Declaration,
  JavaScript,
}

impl Line {
  const ALL: [Self; 4] = [
    Self::TypeScript,
    Self::Jsx,
    Self::Declaration,
    Self::JavaScript,
  ];

  fn of(name: &str) -> Option<Self> {
    let name = name.to_ascii_lowercase();
    let ends = |suffixes: &[&str]| suffixes.iter().any(|s| name.ends_with(s));
    // `a.d.css.ts` 也是声明文件（tspath/extension.go `getDeclarationFileExtensionFromNormalized`）。
    let base = name.rsplit('/').next().unwrap_or(&name);
    if ends(&[".d.ts", ".d.mts", ".d.cts"]) || (base.ends_with(".ts") && base.contains(".d.")) {
      Some(Self::Declaration)
    } else if ends(&[".ts", ".mts", ".cts"]) {
      Some(Self::TypeScript)
    } else if ends(&[".tsx", ".jsx"]) {
      Some(Self::Jsx)
    } else if ends(&[".js", ".mjs", ".cjs"]) {
      Some(Self::JavaScript)
    } else {
      None
    }
  }

  fn label(self) -> &'static str {
    match self {
      Self::TypeScript => "TypeScript",
      Self::Jsx => "JSX/TSX",
      Self::Declaration => "声明文件",
      Self::JavaScript => "JavaScript",
    }
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Skip {
  /// 没有任何基线：上游跳过的用例。
  NoBaseline,
  /// 没有参与编译，基线没有它的诊断。
  NotCompiled,
  /// 有产生位置不明的诊断，尚未判定（见 [`verdicts`]）。
  Ambiguous,
  /// 基线没有语法类诊断，但源文件或选项抑制了诊断。
  Suppressed,
  /// 只有取决于编译选项的语法类诊断，或各选项组合的结论不同。
  Options,
  /// 语法类诊断都是解析器有意不检查的。
  Unchecked,
  /// 与 tsc 的结论不同，已逐个核实并列入名单（见 [`differences`]）；载荷是原因。
  Difference(&'static str),
}

impl Skip {
  fn label(self) -> &'static str {
    match self {
      Self::NoBaseline => "上游没有基线",
      Self::NotCompiled => "没有参与编译",
      Self::Ambiguous => "诊断的产生位置不明",
      Self::Suppressed => "诊断可能被抑制（@ts-ignore 等）",
      Self::Options => "结论取决于编译选项",
      Self::Unchecked => "有意不检查的诊断",
      Self::Difference(reason) => reason,
    }
  }
}

/// 基线对一个源文件的预期。
#[derive(Clone, Debug, PartialEq, Eq)]
enum Expected {
  Accept,
  /// 必须拒绝，载荷是语法类诊断码（去重、升序）。
  Reject(Vec<u32>),
  /// 不计入；载荷是使它无法判定的诊断码。
  Skip(Skip, Vec<u32>),
}

/// 源文件，以及判定预期和模式时重复用到的信息。
struct Source<'a> {
  unit: &'a Unit,
  masked: Vec<u8>,
  suppressed: bool,
}

impl<'a> Source<'a> {
  fn new(unit: &'a Unit, case: &Case) -> Self {
    Self {
      unit,
      masked: case::mask(&unit.text),
      suppressed: case.has_option("nocheck", "true") || case::suppresses_diagnostics(&unit.text),
    }
  }
}

/// 一种选项组合的基线。
struct Baseline {
  errors: Vec<Diagnostic>,
  /// 参与编译的文件；没有 `.types` 基线时为 `None`。
  compiled: Option<Vec<String>>,
}

impl Baseline {
  fn read(dir: &Path, name: &str) -> Self {
    let read = |suffix: &str| fs::read(dir.join(format!("{name}{suffix}"))).ok();
    Self {
      errors: read(".errors.txt")
        .map(|bytes| case::parse_errors(&case::decode(&bytes)))
        .unwrap_or_default(),
      compiled: read(".types").map(|bytes| {
        let text = case::decode(&bytes);
        case::parse_types(&text)
          .into_iter()
          .map(str::to_owned)
          .collect()
      }),
    }
  }

  /// `verdict` 是对产生位置不明的诊断的判定。
  fn expect(&self, source: &Source, verdict: Option<Verdict>, codes: &Codes) -> Expected {
    let unit = &source.unit.name;
    if source.unit.text.trim() == UNPARSED_CONTENT {
      return Expected::Skip(Skip::NotCompiled, Vec::new());
    }
    let mut reported = false;
    let mut found = Vec::new();
    for diagnostic in &self.errors {
      if case::same_file(&diagnostic.file, unit) {
        reported = true;
        // 注释里的诊断（JSDoc、三斜线指令）不属于语法
        if !case::in_comment(&source.unit.text, &source.masked, diagnostic) {
          found.push(diagnostic.code);
        }
      }
    }
    found.sort_unstable();
    found.dedup();
    if !reported
      && let Some(compiled) = &self.compiled
      && !compiled.iter().any(|name| case::same_file(name, unit))
    {
      return Expected::Skip(Skip::NotCompiled, Vec::new());
    }
    let of = |class| -> Vec<u32> {
      let matches = |code: &u32| codes.class(*code) == Some(class);
      found.iter().copied().filter(matches).collect()
    };
    let syntax = of(Class::Syntax);
    if !syntax.is_empty() {
      return Expected::Reject(syntax);
    }
    let mixed = of(Class::Mixed);
    if !mixed.is_empty() {
      let ordinary = || mixed.iter().all(|code| verdicts::ORDINARY.contains(code));
      match verdict {
        Some(Verdict::Reject) => return Expected::Reject(mixed),
        None if !ordinary() => return Expected::Skip(Skip::Ambiguous, mixed),
        // 都是普通诊断，由其余的诊断码决定
        Some(Verdict::Accept) | None => {}
      }
    }
    let options = of(Class::Options);
    if !options.is_empty() {
      return Expected::Skip(Skip::Options, options);
    }
    let unchecked = of(Class::Unchecked);
    if !unchecked.is_empty() {
      return Expected::Skip(Skip::Unchecked, unchecked);
    }
    if source.suppressed {
      return Expected::Skip(Skip::Suppressed, Vec::new());
    }
    Expected::Accept
  }
}

/// 合并各选项组合的预期：没有参与编译的组合不算，其余结论不同时不计入。
fn combine(expected: impl IntoIterator<Item = Expected>) -> Expected {
  let mut merged: Option<Expected> = None;
  for next in expected {
    merged = Some(match (merged, next) {
      (None | Some(Expected::Skip(Skip::NotCompiled, _)), next) => next,
      (Some(merged), Expected::Skip(Skip::NotCompiled, _)) => merged,
      (Some(Expected::Accept), Expected::Accept) => Expected::Accept,
      (Some(Expected::Reject(mut a)), Expected::Reject(b)) => {
        a.extend(b);
        a.sort_unstable();
        a.dedup();
        Expected::Reject(a)
      }
      (Some(Expected::Skip(a, codes)), Expected::Skip(b, _)) if a == b => Expected::Skip(a, codes),
      _ => Expected::Skip(Skip::Options, Vec::new()),
    });
  }
  merged.unwrap_or(Expected::Skip(Skip::NoBaseline, Vec::new()))
}

/// 一个源文件的结果。
struct Record {
  name: String,
  line: Line,
  expected: Expected,
  /// 不计入的文件仍会解析，用来发现 panic。
  outcome: Outcome,
  /// [`verdicts`] 的名单中有它，而且改变了预期。
  judged: bool,
}

/// 一次运行中每个用例共用的输入。
struct Run {
  root: PathBuf,
  codes: Codes,
  /// `SUITES` 各目录下按字典序排列的基线文件名。
  baselines: BTreeMap<&'static str, Vec<String>>,
  pipeline: Pipeline,
}

impl Run {
  fn run_case(&self, rel: &str, arena: &mut Bump) -> Vec<Record> {
    let base_name = rel.rsplit('/').next().unwrap_or(rel);
    let stem = base_name.rsplit_once('.').map_or(base_name, |(s, _)| s);
    let suite = rel.split('/').next().unwrap_or_default();
    let dir = self.root.join("baselines/reference").join(suite);
    let baselines: Vec<Baseline> = self
      .baselines
      .get(suite)
      .map(|sorted| case::baseline_names(sorted, stem))
      .unwrap_or_default()
      .into_iter()
      .map(|name| Baseline::read(&dir, name))
      .collect();
    let bytes = fs::read(self.root.join("tests/cases").join(rel)).unwrap_or_default();
    let case = case::split(&case::decode(&bytes), base_name);
    let records = case.units.iter().filter_map(|unit| {
      let line = Line::of(&unit.name)?;
      let source = Source::new(unit, &case);
      let expect = |verdict| {
        let expected = baselines.iter();
        combine(expected.map(|baseline| baseline.expect(&source, verdict, &self.codes)))
      };
      let verdict = verdicts::verdict(rel, &unit.name);
      let expected = expect(verdict);
      let judged = verdict.is_some() && expected != expect(None);
      arena.reset();
      let negative = matches!(expected, Expected::Reject(_));
      let options = options_for(line, &source, &case);
      let outcome = self.pipeline.judge(&unit.text, negative, options, arena);
      Some(Record {
        name: unit.name.clone(),
        line,
        expected: excuse(rel, &unit.name, expected, &outcome),
        outcome,
        judged,
      })
    });
    records.collect()
  }
}

/// 结论与 tsc 不同的源文件在名单中时，改为不计入。`Unsupported`、实现上限与 panic 不能靠名单免除。
fn excuse(case: &str, unit: &str, expected: Expected, outcome: &Outcome) -> Expected {
  if !matches!(outcome, Outcome::WrongAccept | Outcome::WrongReject(_)) {
    return expected;
  }
  let codes = match &expected {
    Expected::Accept => Vec::new(),
    Expected::Reject(codes) => codes.clone(),
    Expected::Skip(..) => return expected,
  };
  match differences::reason(case, unit) {
    Some(reason) => Expected::Skip(Skip::Difference(reason), codes),
    None => expected,
  }
}

/// 过时的差异名单项：范围 `filter` 之内，源文件不存在，或结论已与 tsc 一致。
fn stale_differences(cases: &[String], records: &[Vec<Record>], filter: &str) -> Vec<String> {
  let listed = differences::all().map(|(_, case, unit)| (case, unit));
  stale(listed, cases, records, filter, |record| {
    matches!(record.expected, Expected::Skip(Skip::Difference(_), _))
  })
}

/// 过时的判定：范围 `filter` 之内，源文件不存在，或判定没有改变预期（例如不再有产生位置不明的诊断）。
fn stale_verdicts(cases: &[String], records: &[Vec<Record>], filter: &str) -> Vec<String> {
  let listed = verdicts::all().map(|(_, case, unit)| (case, unit));
  stale(listed, cases, records, filter, |record| record.judged)
}

/// `listed` 中位于范围 `filter` 之内、却没有对应的源文件满足 `used` 的名单项。
fn stale(
  listed: impl Iterator<Item = (&'static str, &'static str)>,
  cases: &[String],
  records: &[Vec<Record>],
  filter: &str,
  used: impl Fn(&Record) -> bool,
) -> Vec<String> {
  let in_use = |case: &str, unit: &str| {
    cases.iter().zip(records).any(|(rel, records)| {
      rel == case
        && records
          .iter()
          .any(|record| record.name == unit && used(record))
    })
  };
  listed
    .filter(|(case, unit)| case.starts_with(filter) && !in_use(case, unit))
    .map(|(case, unit)| format!("{case} [{unit}]"))
    .collect()
}

fn options_for(line: Line, source: &Source, case: &Case) -> ParseOptions {
  let name = &source.unit.name;
  let module = case.has_option("moduledetection", "force")
    || name.ends_with(".mts")
    || name.ends_with(".mjs")
    || case::looks_like_module(&source.masked);
  ParseOptions::default()
    .with_language(match line {
      // tsc 按 JSX 变体解析 `.js` 文件（parser/utilities.go `getLanguageVariant`）。
      Line::JavaScript => Language::Jsx,
      Line::Declaration => Language::TypeScriptDeclaration,
      Line::TypeScript => Language::TypeScript,
      Line::Jsx if name.to_ascii_lowercase().ends_with(".jsx") => Language::Jsx,
      Line::Jsx => Language::Tsx,
    })
    .with_source_type(if module {
      SourceType::Module
    } else {
      SourceType::Script
    })
    // tsc 对 JavaScript 文件同样无条件解析这些提案
    .with_proposals(Proposals::ALL)
}

fn main() -> ExitCode {
  let args = match parse_args() {
    Ok(args) => args,
    Err(message) => {
      eprintln!("{message}");
      return ExitCode::from(2);
    }
  };
  let root = args.dir.join("tsc/testdata");
  let codes = match Codes::scan(&args.dir.join("tsc/internal")) {
    Ok(codes) if root.join("tests/cases").is_dir() => codes,
    _ => {
      eprintln!("{}", fetch_help(&args.dir));
      return ExitCode::from(2);
    }
  };
  let mut cases = Vec::new();
  let mut baselines = BTreeMap::new();
  for suite in SUITES {
    let cases_root = root.join("tests/cases");
    collect(&cases_root, &cases_root.join(suite), &mut cases);
    baselines.insert(
      *suite,
      file_names(&root.join("baselines/reference").join(suite)),
    );
  }
  cases.retain(|rel| rel.starts_with(args.filter.as_str()));
  cases.sort();
  if cases.is_empty() {
    eprintln!("没有匹配的用例");
    return ExitCode::from(2);
  }

  let started = Instant::now();
  let run = Run {
    root,
    codes,
    baselines,
    pipeline: args.pipeline,
  };
  let Some(records) = run_all(&cases, args.timeout, |rel, arena| run.run_case(rel, arena)) else {
    return ExitCode::FAILURE;
  };
  let report = Report::build(&cases, &records, args.depth);
  let commit = checkout_commit(&args.dir);
  print!(
    "{}",
    report.render(commit.as_deref(), &args.filter, &run.codes)
  );
  let unmet = if args.require_all {
    gate(&report, commit.as_deref(), &args.filter)
  } else {
    Vec::new()
  };
  if args.list_failures || !unmet.is_empty() {
    print!("{}", render_failures(&cases, &records));
  }
  eprintln!("用时 {:.1} 秒", started.elapsed().as_secs_f64());
  let differences = stale_differences(&cases, &records, &args.filter);
  if !differences.is_empty() {
    eprintln!("以下源文件已不存在或结论已与 tsc 一致，须从 ts_cases/differences.rs 的名单中移除：");
    for entry in &differences {
      eprintln!("- {entry}");
    }
  }
  let verdicts = stale_verdicts(&cases, &records, &args.filter);
  if !verdicts.is_empty() {
    eprintln!("以下源文件已不存在或不再需要判定，须从 ts_cases/verdicts.rs 的名单中移除：");
    for entry in &verdicts {
      eprintln!("- {entry}");
    }
  }
  if !report.panics.is_empty() {
    eprintln!("健壮性底线未达成，以下源文件使解析器 panic：");
    for panic in &report.panics {
      eprintln!("- {panic}");
    }
  }
  for reason in &unmet {
    eprintln!("门禁未达成：{reason}");
  }
  let problems = [&differences, &verdicts, &report.panics, &unmet];
  if problems.iter().all(|list| list.is_empty()) {
    ExitCode::SUCCESS
  } else {
    ExitCode::FAILURE
  }
}

/// `--require-all` 的门槛：返回全部未达成的条件，空表示达标。
fn gate(report: &Report, commit: Option<&str>, filter: &str) -> Vec<String> {
  let mut unmet = Vec::new();
  if report.lines.is_empty() {
    unmet.push("没有计入任何用例".to_owned());
  }
  for line in Line::ALL {
    let label = line.label();
    match report.lines.get(&line).map(|line| line.overall) {
      Some(overall) if overall.passed < overall.total => unmet.push(format!(
        "{label} 通过 {}/{}，未达 100%",
        overall.passed, overall.total
      )),
      None if filter.is_empty() && !report.lines.is_empty() => {
        unmet.push(format!("{label} 没有计入任何用例"));
      }
      _ => {}
    }
  }
  if let Some(lines) = report.skipped.get(&Skip::Ambiguous) {
    unmet.push(format!(
      "{} 个源文件的诊断产生位置不明，须判定后列入 ts_cases/verdicts.rs",
      lines.values().sum::<usize>()
    ));
  }
  unmet.extend(codes::wrong_commit(commit));
  unmet
}

fn fetch_help(dir: &Path) -> String {
  let dir = dir.display();
  format!(
    "找不到 TypeScript 用例：{dir}\n获取固定提交（只取用例、基线与 Go 源码，约 430 MB）：\n  git init {dir}\n  git -C {dir} remote add origin https://github.com/microsoft/TypeScript.git\n  git -C {dir} sparse-checkout set --no-cone /tsc/internal/ /tsc/testdata/tests/cases/compiler/ /tsc/testdata/tests/cases/conformance/ /tsc/testdata/baselines/reference/compiler/ /tsc/testdata/baselines/reference/conformance/\n  git -C {dir} fetch --depth 1 --filter=blob:none origin {TYPESCRIPT_COMMIT}\n  git -C {dir} checkout FETCH_HEAD"
  )
}

fn file_names(dir: &Path) -> Vec<String> {
  let Ok(entries) = fs::read_dir(dir) else {
    return Vec::new();
  };
  let mut names: Vec<String> = entries
    .flatten()
    .map(|entry| entry.file_name().to_string_lossy().into_owned())
    .collect();
  names.sort_unstable();
  names
}

/// 上游只把 `.ts`、`.tsx` 文件当作用例（`compiler_runner.go` 的 `compilerBaselineRegex`）。
fn collect(root: &Path, dir: &Path, out: &mut Vec<String>) {
  let Ok(entries) = fs::read_dir(dir) else {
    return;
  };
  for entry in entries.flatten() {
    let path = entry.path();
    if path.is_dir() {
      collect(root, &path, out);
    } else if path.extension().is_some_and(|e| e == "ts" || e == "tsx")
      && let Ok(rel) = path.strip_prefix(root)
    {
      out.push(rel.to_string_lossy().replace('\\', "/"));
    }
  }
}

/// 一条验收线的统计。
#[derive(Default)]
struct LineReport {
  overall: Tally,
  positive: Tally,
  negative: Tally,
  reasons: BTreeMap<&'static str, usize>,
  unsupported: BTreeMap<String, usize>,
  /// 误收文件的语法类诊断码；一个文件可计入多个诊断码。
  missed: BTreeMap<u32, usize>,
  dirs: BTreeMap<String, Tally>,
}

#[derive(Default)]
struct Report {
  lines: BTreeMap<Line, LineReport>,
  skipped: BTreeMap<Skip, BTreeMap<Line, usize>>,
  /// 使文件不计入的诊断码。
  undecided: BTreeMap<u32, usize>,
  panics: Vec<String>,
}

impl Report {
  fn build(cases: &[String], records: &[Vec<Record>], depth: usize) -> Self {
    let mut report = Self::default();
    for (rel, records) in cases.iter().zip(records) {
      for record in records {
        report.add(rel, record, depth);
      }
    }
    report
  }

  fn add(&mut self, rel: &str, record: &Record, depth: usize) {
    if let Outcome::Panic(message) = &record.outcome {
      self
        .panics
        .push(format!("{rel} [{}] {message}", record.name));
    }
    let codes = match &record.expected {
      Expected::Skip(skip, codes) => {
        let lines = self.skipped.entry(*skip).or_default();
        *lines.entry(record.line).or_default() += 1;
        for code in codes {
          *self.undecided.entry(*code).or_default() += 1;
        }
        return;
      }
      Expected::Accept => None,
      Expected::Reject(codes) => Some(codes),
    };
    let passed = record.outcome == Outcome::Pass;
    let line = self.lines.entry(record.line).or_default();
    line.overall.add(passed);
    if codes.is_some() {
      line.negative.add(passed);
    } else {
      line.positive.add(passed);
    }
    line
      .dirs
      .entry(dir_key(rel, depth))
      .or_default()
      .add(passed);
    if passed {
      return;
    }
    *line.reasons.entry(record.outcome.reason()).or_default() += 1;
    if let Outcome::Unsupported(kind) = &record.outcome {
      *line.unsupported.entry(kind.clone()).or_default() += 1;
    }
    if record.outcome == Outcome::WrongAccept {
      for code in codes.into_iter().flatten() {
        *line.missed.entry(*code).or_default() += 1;
      }
    }
  }

  fn render(&self, commit: Option<&str>, filter: &str, codes: &Codes) -> String {
    let mut out = String::new();
    let commit = commit.map_or("未知提交", |c| &c[..c.len().min(8)]);
    let scope = if filter.is_empty() { "全部" } else { filter };
    let _ = writeln!(
      out,
      "# TypeScript 官方用例（main {commit}，范围：{scope}）\n\n以源文件计数。诊断码分类：语法类 {}，产生位置不明 {}，取决于编译选项 {}，有意不检查 {}。\n",
      codes.count(Class::Syntax),
      codes.count(Class::Mixed),
      codes.count(Class::Options),
      codes.count(Class::Unchecked),
    );
    let _ = writeln!(
      out,
      "| 验收线 | 通过 | 计入 | 通过率 |\n|---|---:|---:|---:|"
    );
    for (line, report) in &self.lines {
      let name = line.label();
      report.overall.write_row(&mut out, &format!("**{name}**"));
      report
        .positive
        .write_row(&mut out, &format!("{name}：正例（必须接受）"));
      report
        .negative
        .write_row(&mut out, &format!("{name}：反例（必须拒绝）"));
    }
    if !self.skipped.is_empty() {
      let _ = writeln!(out, "\n## 不计入的源文件\n");
      let header: Vec<&str> = Line::ALL.iter().map(|line| line.label()).collect();
      let _ = writeln!(
        out,
        "| 原因 | {} |\n|---|---:|---:|---:|---:|",
        header.join(" | ")
      );
      for (skip, lines) in &self.skipped {
        let counts: Vec<String> = Line::ALL
          .iter()
          .map(|line| lines.get(line).copied().unwrap_or(0).to_string())
          .collect();
        let _ = writeln!(out, "| {} | {} |", skip.label(), counts.join(" | "));
      }
      write_codes(
        &mut out,
        "使文件不计入的诊断码（最多 20 个）",
        &self.undecided,
      );
    }
    for (line, report) in &self.lines {
      report.render(&mut out, line.label());
    }
    out
  }
}

impl LineReport {
  fn render(&self, out: &mut String, name: &str) {
    let _ = writeln!(out, "\n## {name}：未通过原因\n");
    let _ = writeln!(out, "| 原因 | 文件数 |\n|---|---:|");
    for (reason, count) in sorted_desc(&self.reasons) {
      let _ = writeln!(out, "| {reason} | {count} |");
    }
    if !self.unsupported.is_empty() {
      let _ = writeln!(
        out,
        "\n### 尚未支持的语法（按首个诊断）\n\n| UnsupportedSyntax | 文件数 |\n|---|---:|"
      );
      for (kind, count) in sorted_desc(&self.unsupported) {
        let _ = writeln!(out, "| `{kind}` | {count} |");
      }
    }
    write_codes(out, "误收的诊断码（最多 20 个）", &self.missed);
    let _ = writeln!(
      out,
      "\n### 按目录\n\n| 目录 | 通过 | 计入 | 通过率 |\n|---|---:|---:|---:|"
    );
    for (dir, tally) in &self.dirs {
      tally.write_row(out, &format!("`{dir}`"));
    }
  }
}

fn write_codes(out: &mut String, title: &str, codes: &BTreeMap<u32, usize>) {
  if codes.is_empty() {
    return;
  }
  let _ = writeln!(out, "\n### {title}\n\n| 诊断码 | 文件数 |\n|---|---:|");
  for (code, count) in sorted_desc(codes).into_iter().take(20) {
    let _ = writeln!(out, "| TS{code} | {count} |");
  }
}

/// 未通过的源文件，以及产生位置不明、尚未判定的源文件。
fn render_failures(cases: &[String], records: &[Vec<Record>]) -> String {
  let mut out = String::from("\n## 未通过或尚未判定的源文件\n\n");
  for (rel, records) in cases.iter().zip(records) {
    for record in records {
      let join = |codes: &[u32]| {
        let codes: Vec<String> = codes.iter().map(|code| format!("TS{code}")).collect();
        codes.join(" ")
      };
      let expected = match &record.expected {
        Expected::Skip(Skip::Ambiguous, codes) => {
          let _ = writeln!(out, "- `{rel}` [{}] 待判定 {}", record.name, join(codes));
          continue;
        }
        Expected::Skip(..) => continue,
        Expected::Accept => "应接受".to_owned(),
        Expected::Reject(codes) => format!("应拒绝 {}", join(codes)),
      };
      if record.outcome != Outcome::Pass {
        let _ = writeln!(
          out,
          "- `{rel}` [{}] {expected}：{} {}",
          record.name,
          record.outcome.reason(),
          record.outcome.detail()
        );
      }
    }
  }
  out
}
