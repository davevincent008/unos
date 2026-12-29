//! TypeScript、JSX/TSX、声明文件的规则覆盖统计：TS `main` 的每种语法节点和每条语法类诊断，有没有带
//! 出处的本地测试（`AGENTS.md` “验收”一节的第一项）。JavaScript 见 `rule_coverage`。
//!
//! 用法：
//!   `cargo run --release --locked -p unos --example ts_rule_coverage -- [选项]`
//!
//! 选项：
//! - `--dir <路径>`：TypeScript 检出目录，默认 `target/typescript`，获取命令见 `ts_cases`。
//! - `--filter <文本>`：只统计标签、文案名称或所在函数名包含该文本的单元，例如 `Jsx`。
//! - `--list-uncovered`：逐个列出没有规则级覆盖的单元。
//! - `--require-all`：门禁模式（CI 使用）。有单元没有规则级覆盖，或检出不是固定提交
//!   （`ts_cases/codes.rs` 的 `TYPESCRIPT_COMMIT`）时，列出原因与未覆盖的单元，以非零状态退出。
//!
//! 单元直接从检出中的 tsc 源码得出（见 `ts_rule_coverage/units.rs`），不维护规则清单：
//! - 诊断：有语法类产生位置的诊断码，分类与 `ts_cases` 相同。取决于编译选项、有意不检查和
//!   不适用的不计。
//! - 节点：`parser.go` 创建的节点种类。
//!
//! 每个单元只归一条线，三条线共用的语法不重复计数。统计分两层：
//! - 规则级：测试注释写了诊断码 `TS1005`，或节点种类 `KindEnumMember`；用例表中的也算（见
//!   `ts_rule_coverage/cite.rs`）。`parser.go` 中只创建一种节点的
//!   函数，引用函数名（`parseEnumMember`）等同于引用这种节点。
//! - 函数级：测试注释引用了报告该诊断或创建该节点的函数。会高估，只作补测试的线索。
//!
//! 统计只看注释有没有写出处，不检查断言的内容。引用了 `main` 上不存在的诊断码或节点种类时，打印
//! 位置并以非零状态退出。

use std::collections::BTreeSet;
use std::env;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[path = "ts_rule_coverage/cite.rs"]
mod cite;
#[path = "ts_cases/codes.rs"]
#[allow(dead_code, reason = "与 ts_cases 共用")]
mod codes;
#[path = "rule_coverage/comments.rs"]
mod comments;
#[path = "conformance/mod.rs"]
#[allow(dead_code, reason = "只用检出提交与计数")]
mod conformance;
#[path = "ts_rule_coverage/units.rs"]
mod units;

#[cfg(test)]
#[path = "ts_rule_coverage/tests.rs"]
mod tests;

use cite::Citations;
use codes::Codes;
use conformance::{Tally, checkout_commit};
use units::{Line, Rule, Unit, Units};

/// 扫描引用的目录。
const TESTS: &str = "crates/unos-parser";

struct Args {
  dir: PathBuf,
  filter: String,
  list_uncovered: bool,
  require_all: bool,
}

fn parse_args() -> Result<Args, String> {
  let mut args = Args {
    dir: PathBuf::from("target/typescript"),
    filter: String::new(),
    list_uncovered: false,
    require_all: false,
  };
  let mut iter = env::args().skip(1);
  while let Some(arg) = iter.next() {
    let mut value = |name: &str| iter.next().ok_or(format!("{name} 缺少参数值"));
    match arg.as_str() {
      "--dir" => args.dir = PathBuf::from(value("--dir")?),
      "--filter" => args.filter = value("--filter")?,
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
  let internal = args.dir.join("tsc/internal");
  let units = Codes::scan(&internal).and_then(|codes| Units::scan(&internal, codes));
  let units = match units {
    Ok(units) if !units.units.is_empty() => units,
    _ => {
      eprintln!(
        "找不到 {} 中的 tsc 源码；获取命令见 ts_cases 示例",
        internal.display()
      );
      return ExitCode::from(2);
    }
  };
  let files = comments::rust_files(Path::new(TESTS));
  let citations = Citations::scan(&files);
  if citations.is_empty() {
    eprintln!("没有找到任何引用；请在仓库根目录运行");
    return ExitCode::from(2);
  }
  let rows: Vec<Row<'_>> = units
    .units
    .iter()
    .filter(|unit| unit.matches(&args.filter))
    .map(|unit| Row::new(unit, &units, &citations))
    .collect();
  let commit = checkout_commit(&args.dir);
  print!(
    "{}",
    render_summary(&rows, commit.as_deref().unwrap_or("未知提交"), &args.filter)
  );
  let unmet = if args.require_all {
    gate(&rows, commit.as_deref())
  } else {
    Vec::new()
  };
  if args.list_uncovered || !unmet.is_empty() {
    print!("{}", render_uncovered(&rows));
  }
  let problems = problems(&units, &citations);
  if !problems.is_empty() {
    eprintln!("\n引用有误（{} 处）：", problems.len());
    for problem in &problems {
      eprintln!("  {problem}");
    }
  }
  for reason in &unmet {
    eprintln!("门禁未达成：{reason}");
  }
  if problems.is_empty() && unmet.is_empty() {
    ExitCode::SUCCESS
  } else {
    ExitCode::FAILURE
  }
}

/// `--require-all` 的门槛：返回全部未达成的条件，空表示达标。
fn gate(rows: &[Row<'_>], commit: Option<&str>) -> Vec<String> {
  let mut unmet = Vec::new();
  let covered = rows.iter().filter(|row| row.rule_level).count();
  if rows.is_empty() {
    unmet.push("没有匹配的单元".to_owned());
  } else if covered < rows.len() {
    unmet.push(format!("规则级覆盖 {covered}/{}，未达 100%", rows.len()));
  }
  unmet.extend(codes::wrong_commit(commit));
  unmet
}

/// 引用了 `main` 上不存在的诊断码或节点种类的位置。
fn problems(units: &Units, citations: &Citations) -> Vec<String> {
  let codes = citations
    .codes
    .iter()
    .filter(|(code, _)| units.codes.names(**code).is_empty())
    .map(|(code, at)| format!("{at}：没有诊断码 TS{code}"));
  let kinds = citations
    .kinds
    .iter()
    .filter(|(kind, _)| !units.kinds.contains(*kind))
    .map(|(kind, at)| format!("{at}：没有节点种类 {kind}"));
  codes.chain(kinds).collect()
}

/// 一个单元的覆盖情况。
struct Row<'a> {
  unit: &'a Unit,
  rule_level: bool,
  function_level: bool,
}

impl<'a> Row<'a> {
  fn new(unit: &'a Unit, units: &Units, citations: &Citations) -> Self {
    // 全小写的函数名（例如 regexp.go 的 `run`）与普通单词无法区分，不算引用
    let cited = |function: &String| {
      function.contains(|c: char| c.is_ascii_uppercase()) && citations.words.contains(function)
    };
    let rule_level = match &unit.rule {
      Rule::Diagnostic(code) => citations.codes.contains_key(code),
      Rule::Node(kinds) => {
        kinds.iter().any(|kind| citations.kinds.contains_key(kind))
          || unit
            .functions
            .iter()
            .any(|f| cited(f) && units.creates_one_node(f))
      }
    };
    Self {
      unit,
      rule_level,
      function_level: rule_level || unit.functions.iter().any(cited),
    }
  }
}

fn render_summary(rows: &[Row<'_>], commit: &str, filter: &str) -> String {
  let mut out = String::new();
  let commit = commit.get(..8).unwrap_or(commit);
  let scope = if filter.is_empty() { "全部" } else { filter };
  let _ = writeln!(
    out,
    "# TypeScript 规则覆盖（main {commit}，范围：{scope}）\n"
  );
  for (title, level) in [
    ("规则级：注释写明诊断码或节点", true),
    ("函数级：注释引用了所在的 tsc 函数（会高估）", false),
  ] {
    let _ = writeln!(out, "## {title}\n\n| 验收线 | 已覆盖 | 单元 | 比例 |");
    let _ = writeln!(out, "|---|---:|---:|---:|");
    for line in Line::ALL {
      let (mut diagnostics, mut nodes) = (Tally::default(), Tally::default());
      let mut all = Tally::default();
      for row in rows.iter().filter(|row| row.unit.line == line) {
        let covered = if level {
          row.rule_level
        } else {
          row.function_level
        };
        all.add(covered);
        match row.unit.rule {
          Rule::Diagnostic(_) => diagnostics.add(covered),
          Rule::Node(_) => nodes.add(covered),
        }
      }
      all.write_row(&mut out, &format!("**{}**", line.label()));
      diagnostics.write_row(&mut out, &format!("{}：诊断", line.label()));
      nodes.write_row(&mut out, &format!("{}：节点", line.label()));
    }
    out.push('\n');
  }
  out
}

fn render_uncovered(rows: &[Row<'_>]) -> String {
  let mut out = String::from("## 没有规则级覆盖的单元（✓：函数级已覆盖）\n\n");
  for row in rows.iter().filter(|row| !row.rule_level) {
    let functions: BTreeSet<&str> = row.unit.functions.iter().map(String::as_str).collect();
    let _ = writeln!(
      out,
      "- {} [{}] {} {}（{}）",
      if row.function_level { '✓' } else { '·' },
      row.unit.line.label(),
      row.unit.tag(),
      row.unit.summary,
      functions.into_iter().collect::<Vec<_>>().join("、"),
    );
  }
  out
}
