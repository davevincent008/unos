//! 真实项目回归：解析固定提交的开源项目，指定目录中的源文件必须全部接受。
//!
//! 用法：
//!   `cargo run --release --locked -p unos --example real_projects -- [选项]`
//!
//! 选项：
//! - `--dir <路径>`：各项目检出所在的目录，默认 `target/projects`。
//! - `--fetch`：先用 git 获取缺少的或提交不符的检出，只取 `real_projects/projects.rs` 列出的路径。
//! - `--timeout <秒>`：单个文件的用时上限，默认 10；超时视为卡死，立即以失败退出。
//! - `--require-all`：门禁模式（CI 使用）。有文件未被接受、检出不是固定提交，或某个项目没有源文件时，
//!   打印原因并以非零状态退出。
//!
//! 这些项目都已由各自的 tsc、打包工具或 Node.js 处理过，所以预期总是接受。每个文件用两条管线各解析
//! 一次：`parse_with_options`，以及 `syntax::parse` 后接 `semantic::check`。`Unsupported(..)` 与实现上限的
//! 拒绝都算未通过。确有语法错误的文件（如测试 fixture）逐个列在 `projects.rs` 的 `REJECTED`。
//!
//! 解析 panic、超时或该名单过时使进程以非零状态退出；其余条件由 `--require-all` 开启。

use bumpalo::Bump;
use std::collections::BTreeMap;
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{Duration, Instant};
use unos_parser::{Language, ParseOptions, SourceType};

#[path = "ts_cases/case.rs"]
#[expect(dead_code, reason = "只用到解码、按扩展名分类与模块检测")]
mod case;
#[path = "conformance/mod.rs"]
#[expect(dead_code, reason = "按目录与按原因的汇总只用于官方用例")]
mod conformance;
#[path = "real_projects/projects.rs"]
mod projects;

#[cfg(test)]
#[path = "real_projects/tests.rs"]
mod tests;

use case::Line;
use conformance::{Outcome, Pipeline, Tally, checkout_commit, run_all};
use projects::{PROJECTS, Project, REJECTED};

#[derive(Debug)]
struct Args {
  dir: PathBuf,
  fetch: bool,
  timeout: Duration,
  require_all: bool,
}

fn parse_args(mut iter: impl Iterator<Item = String>) -> Result<Args, String> {
  let mut args = Args {
    dir: PathBuf::from("target/projects"),
    fetch: false,
    timeout: Duration::from_secs(10),
    require_all: false,
  };
  while let Some(arg) = iter.next() {
    let mut value = |name: &str| iter.next().ok_or(format!("{name} 缺少参数值"));
    match arg.as_str() {
      "--dir" => args.dir = PathBuf::from(value("--dir")?),
      "--fetch" => args.fetch = true,
      "--timeout" => {
        let secs = value("--timeout")?
          .parse()
          .map_err(|_| "--timeout 需要秒数".to_owned())?;
        args.timeout = Duration::from_secs(secs);
      }
      "--require-all" => args.require_all = true,
      other => return Err(format!("未知参数 {other}")),
    }
  }
  Ok(args)
}

/// 一个源文件的结果。
#[derive(Debug)]
struct Record {
  line: Line,
  /// 首个没有接受它的管线的结果；都接受时为 [`Outcome::Pass`]。
  outcome: Outcome,
}

fn main() -> ExitCode {
  let args = match parse_args(env::args().skip(1)) {
    Ok(args) => args,
    Err(message) => {
      eprintln!("{message}");
      return ExitCode::from(2);
    }
  };
  if args.fetch {
    for project in PROJECTS {
      if let Err(message) = fetch(project, &args.dir.join(project.name)) {
        eprintln!("无法获取 {}：{message}", project.name);
        return ExitCode::from(2);
      }
    }
  }
  let mut files = Vec::new();
  for project in PROJECTS {
    let root = args.dir.join(project.name);
    if let Err(error) = collect(&root, project.name, &mut files) {
      eprintln!(
        "无法读取 {}：{error}\n加上 --fetch 获取全部项目的检出（约 250 MB）",
        root.display()
      );
      return ExitCode::from(2);
    }
  }
  files.sort();

  let started = Instant::now();
  let run = |file: &str, arena: &mut Bump| check(&args.dir, file, arena);
  let Some(records) = run_all(&files, args.timeout, run) else {
    return ExitCode::FAILURE;
  };
  let commits: Vec<Option<String>> = PROJECTS
    .iter()
    .map(|project| checkout_commit(&args.dir.join(project.name)))
    .collect();
  let report = Report::build(&files, &records, REJECTED);
  print!("{}", report.render());
  eprintln!("用时 {:.1} 秒", started.elapsed().as_secs_f64());

  for entry in &report.stale {
    eprintln!("已不存在或已被接受，须从 projects.rs 的 REJECTED 中移除：{entry}");
  }
  for panic in &report.panics {
    eprintln!("健壮性底线未达成，解析器 panic：{panic}");
  }
  let unmet = if args.require_all {
    gate(&report, &commits)
  } else {
    Vec::new()
  };
  for reason in &unmet {
    eprintln!("门禁未达成：{reason}");
  }
  if report.stale.is_empty() && report.panics.is_empty() && unmet.is_empty() {
    ExitCode::SUCCESS
  } else {
    ExitCode::FAILURE
  }
}

/// 把 `dir` 更新为 `project` 的稀疏检出；已在固定提交上时只同步路径。
fn fetch(project: &Project, dir: &Path) -> Result<(), String> {
  fs::create_dir_all(dir).map_err(|error| error.to_string())?;
  let git = |args: &[&str]| {
    let status = Command::new("git").arg("-C").arg(dir).args(args).status();
    match status {
      Ok(status) if status.success() => Ok(()),
      Ok(status) => Err(format!("git {} 失败（{status}）", args.join(" "))),
      Err(error) => Err(format!("无法运行 git：{error}")),
    }
  };
  // 必须最先执行：目录中没有 `.git` 时，其余命令会作用于外层的本仓库
  git(&["init", "--quiet"])?;
  let url = format!("https://github.com/{}.git", project.repository);
  git(&["config", "remote.origin.url", &url])?;
  let mut sparse = vec!["sparse-checkout", "set", "--no-cone"];
  sparse.extend(project.paths);
  git(&sparse)?;
  if checkout_commit(dir).as_deref() == Some(project.commit) {
    return Ok(());
  }
  eprintln!("获取 {} {}", project.repository, project.commit);
  let filter = "--filter=blob:none";
  git(&[
    "fetch",
    "--quiet",
    "--depth=1",
    filter,
    "origin",
    project.commit,
  ])?;
  git(&["checkout", "--quiet", "--detach", project.commit])
}

/// 递归收集 `dir` 中的源文件，路径以 `prefix/` 开头；跳过隐藏目录，不跟随符号链接。
fn collect(dir: &Path, prefix: &str, out: &mut Vec<String>) -> io::Result<()> {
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

/// `file` 所属的项目；`file` 是 `项目名/路径`。
fn project_of(file: &str) -> &'static Project {
  let name = file.split('/').next().unwrap_or(file);
  PROJECTS
    .iter()
    .find(|project| project.name == name)
    .expect("路径由 collect 以项目名开头")
}

fn check(dir: &Path, file: &str, arena: &mut Bump) -> Record {
  let line = Line::of(file).expect("collect 只收集源文件");
  let text = match fs::read(dir.join(file)) {
    Ok(bytes) => case::decode(&bytes),
    Err(error) => panic!("无法读取 {file}：{error}"),
  };
  let options = options_for(project_of(file), line, file, &text);
  let mut outcome = Outcome::Pass;
  for pipeline in [Pipeline::Full, Pipeline::Staged] {
    arena.reset();
    outcome = pipeline.judge(&text, false, options, arena);
    if outcome != Outcome::Pass {
      break;
    }
  }
  Record { line, outcome }
}

fn options_for(project: &Project, line: Line, file: &str, text: &str) -> ParseOptions {
  let language = match line {
    Line::JavaScript => project.javascript.0,
    Line::Jsx if file.ends_with(".jsx") => Language::Jsx,
    Line::Jsx => Language::Tsx,
    Line::TypeScript => Language::TypeScript,
    Line::Declaration => Language::TypeScriptDeclaration,
  };
  let extension = file.rsplit('.').next().unwrap_or_default();
  let source_type = match extension {
    "mjs" | "mts" => SourceType::Module,
    "cjs" => SourceType::CommonJs,
    "js" | "jsx" => project.javascript.1,
    _ if case::looks_like_module(&case::mask(text)) => SourceType::Module,
    _ => SourceType::Script,
  };
  ParseOptions::default()
    .with_language(language)
    .with_source_type(source_type)
}

#[derive(Debug, Default)]
struct Report {
  projects: BTreeMap<&'static str, Tally>,
  lines: BTreeMap<Line, Tally>,
  /// 未被接受的文件与原因。
  failures: Vec<String>,
  panics: Vec<String>,
  /// 名单中不再被拒绝或已不存在的文件。
  stale: Vec<&'static str>,
  /// 名单免除的文件数。
  excused: usize,
}

impl Report {
  fn build(
    files: &[String],
    records: &[Record],
    rejected: &'static [(&'static str, &'static [&'static str])],
  ) -> Self {
    let listed = || rejected.iter().flat_map(|(_, files)| *files).copied();
    let mut report = Self::default();
    let mut used = Vec::new();
    for (file, record) in files.iter().zip(records) {
      if matches!(record.outcome, Outcome::WrongReject(_))
        && let Some(listed) = listed().find(|listed| listed == file)
      {
        used.push(listed);
        continue;
      }
      let passed = record.outcome == Outcome::Pass;
      let project = project_of(file).name;
      report.projects.entry(project).or_default().add(passed);
      report.lines.entry(record.line).or_default().add(passed);
      if !passed {
        let (reason, detail) = (record.outcome.reason(), record.outcome.detail());
        report.failures.push(format!("`{file}` {reason}：{detail}"));
      }
      if let Outcome::Panic(message) = &record.outcome {
        report.panics.push(format!("{file} {message}"));
      }
    }
    report.excused = used.len();
    report.stale = listed().filter(|listed| !used.contains(listed)).collect();
    report
  }

  fn render(&self) -> String {
    let mut out = String::from("# 真实项目（以源文件计数）\n\n");
    let _ = writeln!(out, "| 项目 | 接受 | 计入 | 接受率 |\n|---|---:|---:|---:|");
    for project in PROJECTS {
      let tally = self.projects.get(project.name).copied().unwrap_or_default();
      let name = format!("{} `{}`", project.repository, &project.commit[..8]);
      tally.write_row(&mut out, &name);
    }
    for (line, tally) in &self.lines {
      tally.write_row(&mut out, &format!("**{}**", line.label()));
    }
    if self.excused > 0 {
      let _ = writeln!(out, "\n确有语法错误、不计入的文件：{}。", self.excused);
    }
    if !self.failures.is_empty() {
      let _ = writeln!(out, "\n## 未被接受的文件\n");
      for failure in &self.failures {
        let _ = writeln!(out, "- {failure}");
      }
    }
    out
  }
}

/// `--require-all` 的门槛：返回全部未达成的条件，空表示达标。`commits` 与 [`PROJECTS`] 一一对应。
fn gate(report: &Report, commits: &[Option<String>]) -> Vec<String> {
  let mut unmet = Vec::new();
  for (project, commit) in PROJECTS.iter().zip(commits) {
    if commit.as_deref() != Some(project.commit) {
      unmet.push(format!(
        "{} 的检出提交是 {}，不是固定提交 {}",
        project.name,
        commit.as_deref().unwrap_or("未知"),
        project.commit
      ));
    }
    let tally = report
      .projects
      .get(project.name)
      .copied()
      .unwrap_or_default();
    if tally.total == 0 {
      unmet.push(format!("{} 没有计入任何源文件", project.name));
    } else if tally.passed < tally.total {
      unmet.push(format!(
        "{} 只接受了 {}/{}",
        project.name, tally.passed, tally.total
      ));
    }
  }
  unmet
}
