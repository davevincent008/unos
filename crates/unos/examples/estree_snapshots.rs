//! ESTree 快照对照：逐字段比较 `estree::to_json`、`estree::comments_to_json` 的输出与 parser-test-suite 中
//! 由 Oxc 生成的快照，含位置，按“节点类型.字段”汇总不一致之处。
//!
//! 用法：
//!   `cargo run --release --locked -p unos --example estree_snapshots -- [选项]`
//!
//! 选项：
//! - `--dir <路径>`：parser-test-suite 检出目录，默认 `target/parser-test-suite`；不存在时打印获取
//!   命令后退出。
//! - `--filter <前缀>`：只跑相对检出目录以该前缀开头的源文件，例如 `js/pass/4def`。
//! - `--js`：改为核对 `js/estree.mjs` 由 wire 数据生成的对象与注释，需要 Node.js。
//! - `--list-failures`：逐个列出未通过的文件与首个不一致之处。
//! - `--timeout <秒>`：单个文件的用时上限，默认 60；超时立即以失败退出。
//! - `--require-all`：门禁模式（CI 使用）。计入的文件未全部通过、检出不是基准提交，或某一行没有
//!   计入任何文件（使用 `--filter` 时是全部各行）时，以非零状态退出。
//!
//! 统计规则：
//! - 按目录与扩展名分行统计：`js/pass` 是 JavaScript，`jsx/pass` 是 JSX，`ts/pass` 含 TypeScript、TSX 与
//!   声明文件。
//! - 快照的位置不计源文件开头的 BOM，解析前先去掉；少数源文件是 UTF-16，先解码。
//! - 没有快照的源文件不计入。
//! - 含非法正则的文件不计入：Oxc 默认不检查正则的内容，ES2026 §13.2.7.1 要求拒绝。只有快照中也有
//!   `value` 为 `null` 的正则，即生成快照的 JavaScript 引擎同样不接受时，才归入此类。
//! - 快照不是规范。确认是 Oxc 的缺陷或接受范围不同的文件列入 `estree_snapshots/differences.rs` 并写明
//!   理由，不计入通过率；名单中的文件与快照一致时视为名单过时，以失败退出。Oxc 缺少的字段也列在那里，
//!   文件照常计入。

use bumpalo::Bump;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};
use unos_parser::{
  CommentMode, Language, ParseErrorKind, ParseOptions, Proposals, SourceType, estree, syntax,
};

#[path = "conformance/mod.rs"]
#[expect(dead_code, reason = "接受与拒绝的判定只用于 test262 与 ts_cases")]
mod conformance;

#[path = "estree_snapshots/compare.rs"]
mod compare;
#[path = "estree_snapshots/differences.rs"]
mod differences;
#[path = "estree_snapshots/json.rs"]
mod json;
#[path = "estree_snapshots/node.rs"]
mod node;

#[cfg(test)]
#[path = "estree_snapshots/tests.rs"]
mod tests;

use compare::{Comparison, Mismatch, compare};
use conformance::{Tally, catch_panic, checkout_commit, run_all, sorted_desc};
use json::Json;
use node::NodeProcess;

/// `AGENTS.md` 固定的 parser-test-suite 基准提交。
const SUITE_COMMIT: &str = "6be67a6d6ca54e98b7e97ce574713ea8f0b8816a";
/// 分行统计的目录、语言与名称。
const LINES: [(&str, Language, &str); 5] = [
  ("js/pass", Language::JavaScript, "JavaScript"),
  ("jsx/pass", Language::Jsx, "JSX"),
  ("ts/pass", Language::TypeScript, "TypeScript"),
  ("ts/pass", Language::Tsx, "TSX"),
  ("ts/pass", Language::TypeScriptDeclaration, "声明文件"),
];

/// [`LINES`] 中的各个目录。
fn directories() -> BTreeSet<&'static str> {
  LINES.iter().map(|&(dir, ..)| dir).collect()
}

struct Args {
  dir: PathBuf,
  filter: String,
  javascript: bool,
  list_failures: bool,
  require_all: bool,
  timeout: Duration,
}

fn parse_args() -> Result<Args, String> {
  let mut args = Args {
    dir: PathBuf::from("target/parser-test-suite"),
    filter: String::new(),
    javascript: false,
    list_failures: false,
    require_all: false,
    timeout: Duration::from_mins(1),
  };
  let mut iter = env::args().skip(1);
  while let Some(arg) = iter.next() {
    let mut value = |name: &str| iter.next().ok_or(format!("{name} 缺少参数值"));
    match arg.as_str() {
      "--dir" => args.dir = PathBuf::from(value("--dir")?),
      "--filter" => args.filter = value("--filter")?,
      "--js" => args.javascript = true,
      "--list-failures" => args.list_failures = true,
      "--require-all" => args.require_all = true,
      "--timeout" => {
        let secs = value("--timeout")?.parse();
        args.timeout = Duration::from_secs(secs.map_err(|_| "--timeout 需要秒数".to_owned())?);
      }
      other => return Err(format!("未知参数 {other}")),
    }
  }
  Ok(args)
}

/// 一个源文件的处理结果。
#[derive(Debug, PartialEq, Eq)]
enum Record {
  /// 一致。参数是用到的 [`differences::MISSING_FIELDS`] 各项的序号。
  Pass(BTreeSet<usize>),
  /// 没有快照，不计入。
  NoSnapshot,
  Mismatch(Mismatch),
  /// 解析器拒绝。
  Rejected(String),
  /// 解析器以非法正则拒绝，生成快照的引擎也不接受，不计入。
  InvalidRegExp,
  /// 无法输出或比较：文件无法读取、输出出错或 panic。
  Failed(String),
}

fn main() -> ExitCode {
  let args = match parse_args() {
    Ok(args) => args,
    Err(message) => {
      eprintln!("{message}");
      return ExitCode::from(2);
    }
  };
  let mut cases = Vec::new();
  for directory in directories() {
    let Ok(entries) = fs::read_dir(args.dir.join(directory)) else {
      eprintln!(
        "找不到 {}。获取命令：\n  \
         git init -q {dir} && git -C {dir} config core.autocrlf false\n  \
         git -C {dir} remote add origin https://github.com/yuku-toolchain/parser-test-suite\n  \
         git -C {dir} sparse-checkout set --no-cone {patterns}\n  \
         git -C {dir} fetch -q --depth 1 --filter=blob:none origin {SUITE_COMMIT}\n  \
         git -C {dir} checkout -q FETCH_HEAD",
        args.dir.join(directory).display(),
        dir = args.dir.display(),
        patterns = directories()
          .iter()
          .map(|directory| format!("/{directory}/"))
          .collect::<Vec<_>>()
          .join(" "),
      );
      return ExitCode::from(2);
    };
    let names = entries
      .flatten()
      .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
      .map(|entry| format!("{directory}/{}", entry.file_name().to_string_lossy()));
    cases.extend(names.filter(|case| case.starts_with(&args.filter)));
  }
  cases.sort();
  if cases.is_empty() {
    eprintln!("没有匹配的文件");
    return ExitCode::from(2);
  }

  let started = Instant::now();
  let Some(records) = run_all(&cases, args.timeout, |case, arena| {
    run_case(&args.dir, case, args.javascript, arena)
  }) else {
    return ExitCode::FAILURE;
  };
  let report = Report::build(&cases, &records);
  print!("{}", report.render(args.javascript));
  let commit = checkout_commit(&args.dir);
  let mut unmet = report.stale(&args.filter);
  if args.require_all {
    unmet.extend(report.gate(&args.filter));
    if commit.as_deref() != Some(SUITE_COMMIT) {
      unmet.push(format!(
        "检出提交是 {}，不是基准提交 {SUITE_COMMIT}",
        commit.as_deref().unwrap_or("未知")
      ));
    }
  }
  if args.list_failures || !unmet.is_empty() {
    for (case, record) in &report.failures {
      println!("{case}: {}", describe(record));
    }
  }
  eprintln!("用时 {:.1} 秒", started.elapsed().as_secs_f64());
  for reason in &unmet {
    eprintln!("门禁未达成：{reason}");
  }
  if unmet.is_empty() {
    ExitCode::SUCCESS
  } else {
    ExitCode::FAILURE
  }
}

fn describe(record: &Record) -> String {
  match record {
    Record::Pass(_) => "一致".to_owned(),
    Record::NoSnapshot => "没有快照".to_owned(),
    Record::Mismatch(found) => format!(
      "{} 快照 {}，实际 {}",
      found.path, found.expected, found.actual
    ),
    Record::Rejected(reason) => format!("拒绝：{reason}"),
    Record::InvalidRegExp => "非法正则".to_owned(),
    Record::Failed(reason) => format!("失败：{reason}"),
  }
}

/// 源文件对应的快照：`js/pass/snapshots/<哈希>.snapshot.json`。
fn snapshot_path(dir: &Path, case: &str) -> PathBuf {
  let (line, name) = case.rsplit_once('/').unwrap_or(("", case));
  let hash = name.split('.').next().unwrap_or(name);
  dir
    .join(line)
    .join("snapshots")
    .join(format!("{hash}.snapshot.json"))
}

/// 由扩展名决定。
fn language(case: &str) -> Language {
  if case.ends_with(".d.ts") {
    Language::TypeScriptDeclaration
  } else if case.ends_with(".tsx") {
    Language::Tsx
  } else if case.ends_with(".ts") {
    Language::TypeScript
  } else if case.ends_with(".jsx") {
    Language::Jsx
  } else {
    Language::JavaScript
  }
}

/// 文件名含 `.module.` 的按 Module 解析，其余按 Script。
fn options(case: &str) -> ParseOptions {
  let source_type = if case.contains(".module.") {
    SourceType::Module
  } else {
    SourceType::Script
  };
  ParseOptions::default()
    .with_language(language(case))
    .with_source_type(source_type)
    .with_proposals(Proposals::ALL)
    .with_comments(CommentMode::Collect)
}

/// 源文件的内容，不含 BOM。语料只有 UTF-8 与带 BOM 的 UTF-16LE。
fn decode(bytes: Vec<u8>) -> Result<String, String> {
  if let Some(units) = bytes.strip_prefix(b"\xFF\xFE") {
    let (units, rest) = units.as_chunks::<2>();
    if !rest.is_empty() {
      return Err("UTF-16 的字节数是奇数".to_owned());
    }
    let units: Vec<u16> = units.iter().copied().map(u16::from_le_bytes).collect();
    return String::from_utf16(&units).map_err(|error| error.to_string());
  }
  let source = String::from_utf8(bytes).map_err(|error| error.to_string())?;
  Ok(match source.strip_prefix('\u{FEFF}') {
    Some(rest) => rest.to_owned(),
    None => source,
  })
}

fn run_case(dir: &Path, case: &str, javascript: bool, arena: &mut Bump) -> Record {
  let Ok(snapshot) = fs::read_to_string(snapshot_path(dir, case)) else {
    return Record::NoSnapshot;
  };
  let bytes = fs::read(dir.join(case)).map_err(|error| error.to_string());
  let source = match bytes.and_then(decode) {
    Ok(source) => source,
    Err(error) => return Record::Failed(error),
  };
  arena.reset();
  catch_panic(|| check(&source, &snapshot, options(case), javascript, arena))
    .unwrap_or_else(|message| Record::Failed(format!("panic：{message}")))
}

/// 解析并输出 `source`，与快照中的 `program` 和 `comments` 比较。
fn check(
  source: &str,
  snapshot: &str,
  options: ParseOptions,
  javascript: bool,
  arena: &Bump,
) -> Record {
  let parsed = match syntax::parse_checked(source, arena, options) {
    Ok(parsed) => parsed,
    Err(error) => {
      if matches!(error.kind, ParseErrorKind::InvalidRegExp(_))
        && Json::parse(snapshot).is_ok_and(|snapshot| has_invalid_regexp(&snapshot))
      {
        return Record::InvalidRegExp;
      }
      return Record::Rejected(format!("{:?}: {}", error.kind, error.display_with(source)));
    }
  };
  let output = if javascript {
    thread_node(|node| node.estree(&parsed, source, options))
  } else {
    let comments = estree::comments_to_json(parsed.ast());
    estree::to_json(&parsed)
      .map(|program| format!(r#"{{"program":{program},"comments":{comments}}}"#))
      .map_err(|error| error.to_string())
  };
  let compared = output.and_then(|output| {
    let actual = Json::parse(&output).map_err(|error| format!("输出的 {error}"))?;
    let snapshot = Json::parse(snapshot).map_err(|error| format!("快照的 {error}"))?;
    let mut missing = BTreeSet::new();
    for field in ["program", "comments"] {
      let part =
        |of: &'static str, json| Json::get(json, field).ok_or_else(|| format!("{of}没有 {field}"));
      match compare(field, part("快照", &snapshot)?, part("输出", &actual)?) {
        Comparison::Same(listed) => missing.extend(listed),
        differs @ Comparison::Differs(_) => return Ok(differs),
      }
    }
    Ok(Comparison::Same(missing))
  });
  match compared {
    Ok(Comparison::Same(missing)) => Record::Pass(missing),
    Ok(Comparison::Differs(found)) => Record::Mismatch(found),
    Err(reason) => Record::Failed(reason),
  }
}

/// 快照中是否有引擎不接受的正则，即 `value` 为 `null` 的正则字面量。
fn has_invalid_regexp(value: &Json<'_>) -> bool {
  match value {
    Json::Array(items) => items.iter().any(has_invalid_regexp),
    Json::Object(fields) => {
      value.get("regex").is_some() && value.get("value") == Some(&Json::Null)
        || fields.iter().any(|(_, value)| has_invalid_regexp(value))
    }
    _ => false,
  }
}

/// 使用当前线程的 Node 进程，首次使用时启动；出错后丢弃，下次重新启动。
fn thread_node<T>(run: impl FnOnce(&mut NodeProcess) -> Result<T, String>) -> Result<T, String> {
  thread_local! {
    static NODE: RefCell<Option<NodeProcess>> = const { RefCell::new(None) };
  }
  NODE.with_borrow_mut(|slot| {
    let mut node = match slot.take() {
      Some(node) => node,
      None => NodeProcess::start()?,
    };
    let result = run(&mut node)?;
    *slot = Some(node);
    Ok(result)
  })
}

struct Report<'a> {
  /// 与 [`LINES`] 一一对应。
  tallies: [Tally; LINES.len()],
  no_snapshot: usize,
  invalid_regexp: usize,
  /// 名单中的文件数。
  listed: usize,
  /// 名单中已与快照一致的文件。
  outdated: Vec<&'a str>,
  /// 用到的 [`differences::MISSING_FIELDS`] 各项的序号。
  missing_fields: BTreeSet<usize>,
  /// 按“节点类型.字段”或失败种类计数。
  reasons: BTreeMap<String, usize>,
  failures: Vec<(&'a str, &'a Record)>,
}

impl<'a> Report<'a> {
  fn build(cases: &'a [String], records: &'a [Record]) -> Self {
    let mut report = Self {
      tallies: Default::default(),
      no_snapshot: 0,
      invalid_regexp: 0,
      listed: 0,
      outdated: Vec::new(),
      missing_fields: BTreeSet::new(),
      reasons: BTreeMap::new(),
      failures: Vec::new(),
    };
    for (case, record) in cases.iter().zip(records) {
      if differences::reason(case).is_some() {
        report.listed += 1;
        // 输出失败不是与快照的差异，名单不能掩盖它。
        match record {
          Record::Pass(_) | Record::NoSnapshot | Record::InvalidRegExp => {
            report.outdated.push(case);
          }
          Record::Mismatch(_) | Record::Rejected(_) => {}
          Record::Failed(_) => report.fail(case, record),
        }
        continue;
      }
      match record {
        Record::Pass(missing) => {
          report.missing_fields.extend(missing);
          report.count(case, true);
        }
        Record::NoSnapshot => report.no_snapshot += 1,
        Record::InvalidRegExp => report.invalid_regexp += 1,
        _ => report.fail(case, record),
      }
    }
    report
  }

  /// 计入 `case` 所属的一行。
  fn count(&mut self, case: &str, passed: bool) {
    let line = LINES
      .iter()
      .position(|&(dir, of, _)| {
        Path::new(case).parent() == Some(Path::new(dir)) && of == language(case)
      })
      .expect("cases are listed from LINES");
    self.tallies[line].add(passed);
  }

  fn fail(&mut self, case: &'a str, record: &'a Record) {
    self.count(case, false);
    self.failures.push((case, record));
    let reason = match record {
      Record::Mismatch(found) => found.field.clone(),
      Record::Rejected(_) => "解析器拒绝".to_owned(),
      _ => "无法输出或比较".to_owned(),
    };
    *self.reasons.entry(reason).or_default() += 1;
  }

  fn render(&self, javascript: bool) -> String {
    let mut out = String::from("| 输出 | 通过 | 计入 | 通过率 |\n|---|---:|---:|---:|\n");
    let output = if javascript {
      "js/estree.mjs"
    } else {
      "estree::to_json"
    };
    for ((_, _, name), tally) in LINES.iter().zip(self.tallies) {
      tally.write_row(&mut out, &format!("{name}（`{output}`）"));
    }
    out.push_str(&format!(
      "\n不计入：{} 个没有快照，{} 个含非法正则，{} 个列入差异名单\n",
      self.no_snapshot, self.invalid_regexp, self.listed
    ));
    if !self.reasons.is_empty() {
      out.push_str("\n| 首个不一致的字段 | 文件数 |\n|---|---:|\n");
      for (reason, count) in sorted_desc(&self.reasons) {
        out.push_str(&format!("| {reason} | {count} |\n"));
      }
    }
    out
  }

  /// 名单过时之处。缺少的字段只在运行全部文件，即 `filter` 为空时检查。
  fn stale(&self, filter: &str) -> Vec<String> {
    let files = self.outdated.iter().map(ToString::to_string);
    let fields = differences::MISSING_FIELDS.iter().enumerate();
    let fields = fields
      .filter(|(index, _)| filter.is_empty() && !self.missing_fields.contains(index))
      .map(|(_, (ty, field, _))| format!("{ty}.{field}"));
    files
      .chain(fields)
      .map(|name| format!("{name} 不再是差异，应从差异名单中删除"))
      .collect()
  }

  /// `--require-all` 的门槛：返回全部未达成的条件。`filter` 为空时每一行都要有计入的文件。
  fn gate(&self, filter: &str) -> Vec<String> {
    let mut unmet = Vec::new();
    if self.tallies.iter().all(|tally| tally.total == 0) {
      unmet.push("没有计入任何文件".to_owned());
      return unmet;
    }
    for ((_, _, name), tally) in LINES.iter().zip(self.tallies) {
      if tally.passed < tally.total {
        unmet.push(format!(
          "{name} 通过 {}/{}，未达 100%",
          tally.passed, tally.total
        ));
      } else if tally.total == 0 && filter.is_empty() {
        unmet.push(format!("{name} 没有计入任何文件"));
      }
    }
    unmet
  }
}
