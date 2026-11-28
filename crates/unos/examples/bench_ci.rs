//! 本地确定性性能对比器：对比基线提交与当前工作区的 `bench_parse`。
//!
//! 默认只采集确定性指标，结果可以直接写进同一个提交的说明：
//! 1. CPU 指令数：通过 Valgrind Callgrind 门控函数分别统计纯解析（`parse Ir`）与纯 wire 编码
//!    （`wire Ir`）退休指令数；
//! 2. 内存：每个 workload 解析一次后的 `Bump::allocated_bytes()`。
//!
//! `--timing` 额外做同机正反交替采样（`A -> B` / `B -> A` 多轮中位数），本地耗时受调频与调度噪声
//! 影响，只作参考。CI 侧的长期记录由 CodSpeed（`.github/workflows/codspeed.yml`）负责。
//!
//! 用法：
//!   `cargo run --release --locked -p unos --example bench_ci -- [--base REV] [--format markdown|commit] [--timing [--rounds N]]`
//!   `cargo run --release --locked -p unos --example bench_ci -- --baseline <bin_a> --candidate <bin_b> [...]`
//!
//! `--base` 默认为 `HEAD`：在 `target/bench/` 下用 git worktree 构建基线，候选版本取当前工作区
//! （含未提交改动）。基线的构建目录长期保留，重复运行只做增量构建。

use std::collections::BTreeMap;
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

#[cfg(test)]
#[path = "bench_ci/tests.rs"]
mod tests;

const DEFAULT_ROUNDS: usize = 7;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
  Markdown,
  Commit,
}

enum Target {
  /// 从 git 修订构建基线，候选版本取当前工作区。
  Base(String),
  /// 直接对比两个现成的 `bench_parse` 二进制。
  Binaries {
    baseline: PathBuf,
    candidate: PathBuf,
  },
}

struct Args {
  target: Target,
  format: Format,
  timing: bool,
  rounds: usize,
  base_label: Option<String>,
  head_label: Option<String>,
}

#[derive(Clone, Debug)]
struct SampleRow {
  name: String,
  parse_ns: u128,
  wire_ns: u128,
  arena_bytes: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CallgrindTotals {
  parse_ir: u64,
  wire_ir: u64,
}

/// 一侧的耗时中位数（纳秒）。
#[derive(Clone, Copy, Debug)]
struct Timing {
  parse_ns: u128,
  wire_ns: u128,
}

/// 两侧共有的场景。
#[derive(Clone, Debug)]
struct Matched {
  name: String,
  base_arena: usize,
  head_arena: usize,
  /// `(基线, 当前)`，只在 `--timing` 时存在。
  timing: Option<(Timing, Timing)>,
}

/// 只在一侧存在的场景。
#[derive(Clone, Debug)]
struct Single {
  name: String,
  arena: usize,
  timing: Option<Timing>,
}

struct Comparison {
  base_label: String,
  head_label: String,
  /// 交替采样轮数，只在 `--timing` 时存在。
  rounds: Option<usize>,
  base_ir: CallgrindTotals,
  head_ir: CallgrindTotals,
  matched: Vec<Matched>,
  head_only: Vec<Single>,
  base_only: Vec<Single>,
}

fn parse_args() -> Result<Args, String> {
  let mut base: Option<String> = None;
  let mut baseline: Option<PathBuf> = None;
  let mut candidate: Option<PathBuf> = None;
  let mut format = Format::Markdown;
  let mut timing = false;
  let mut rounds: Option<usize> = None;
  let mut base_label = None;
  let mut head_label = None;

  let mut iter = env::args().skip(1);
  while let Some(arg) = iter.next() {
    match arg.as_str() {
      "--base" => base = Some(iter.next().ok_or("missing value for --base")?),
      "--baseline" => {
        baseline = Some(PathBuf::from(
          iter.next().ok_or("missing value for --baseline")?,
        ));
      }
      "--candidate" => {
        candidate = Some(PathBuf::from(
          iter.next().ok_or("missing value for --candidate")?,
        ));
      }
      "--format" => {
        format = match iter.next().as_deref() {
          Some("markdown") => Format::Markdown,
          Some("commit") => Format::Commit,
          other => {
            return Err(format!(
              "--format expects markdown or commit, got {other:?}"
            ));
          }
        };
      }
      "--timing" => timing = true,
      "--rounds" => {
        let raw = iter.next().ok_or("missing value for --rounds")?;
        let parsed = raw
          .parse::<usize>()
          .map_err(|_| format!("invalid --rounds value: {raw:?}"))?;
        if parsed == 0 {
          return Err("--rounds must be at least 1".to_owned());
        }
        rounds = Some(parsed);
      }
      "--base-label" => base_label = Some(iter.next().ok_or("missing value for --base-label")?),
      "--head-label" => head_label = Some(iter.next().ok_or("missing value for --head-label")?),
      other => return Err(format!("unknown argument: {other}")),
    }
  }

  if rounds.is_some() && !timing {
    return Err("--rounds only applies together with --timing".to_owned());
  }
  let target = match (base, baseline, candidate) {
    (Some(_), Some(_), _) | (Some(_), _, Some(_)) => {
      return Err("--base cannot be combined with --baseline/--candidate".to_owned());
    }
    (base, None, None) => Target::Base(base.unwrap_or_else(|| "HEAD".to_owned())),
    (None, Some(baseline), Some(candidate)) => Target::Binaries {
      baseline,
      candidate,
    },
    (None, _, _) => return Err("--baseline and --candidate must be given together".to_owned()),
  };

  Ok(Args {
    target,
    format,
    timing,
    rounds: rounds.unwrap_or(DEFAULT_ROUNDS),
    base_label,
    head_label,
  })
}

/// 运行命令并返回去掉首尾空白的标准输出；失败时附带标准错误。
fn run_capture(cmd: &mut Command) -> Result<String, String> {
  let output = cmd
    .output()
    .map_err(|err| format!("failed to run {cmd:?}: {err}"))?;
  if !output.status.success() {
    let stderr = String::from_utf8_lossy(&output.stderr);
    return Err(format!("{cmd:?} exited with {}: {stderr}", output.status));
  }
  String::from_utf8(output.stdout)
    .map(|text| text.trim().to_owned())
    .map_err(|err| format!("non-UTF-8 output from {cmd:?}: {err}"))
}

/// 运行命令，输出直接交给终端（用于 cargo 构建进度）。
fn run_inherit(cmd: &mut Command) -> Result<(), String> {
  let status = cmd
    .status()
    .map_err(|err| format!("failed to run {cmd:?}: {err}"))?;
  if status.success() {
    Ok(())
  } else {
    Err(format!("{cmd:?} exited with {status}"))
  }
}

fn git(root: &Path) -> Command {
  let mut cmd = Command::new("git");
  cmd.arg("-C").arg(root);
  cmd
}

/// 两侧都把源码根目录重映射为同一前缀：panic 位置等路径字符串会嵌入二进制，
/// 不重映射时 worktree 与工作区路径长度不同，相同代码也会差出几百条 Ir。
fn build_bench_parse(source_root: &Path, target_dir: &Path) -> Result<PathBuf, String> {
  let mut rustflags = env::var("RUSTFLAGS").unwrap_or_default();
  if !rustflags.is_empty() {
    rustflags.push(' ');
  }
  let _ = write!(
    rustflags,
    "--remap-path-prefix={}=/unos",
    source_root.display()
  );
  run_inherit(
    Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
      .args([
        "build",
        "--release",
        "--locked",
        "-p",
        "unos",
        "--example",
        "bench_parse",
      ])
      .arg("--manifest-path")
      .arg(source_root.join("Cargo.toml"))
      .env("CARGO_TARGET_DIR", target_dir)
      .env("RUSTFLAGS", rustflags),
  )?;
  let mut bin = target_dir.join("release/examples/bench_parse");
  bin.set_extension(env::consts::EXE_EXTENSION);
  Ok(bin)
}

/// 在 `target/bench/` 下构建基线与当前工作区的 `bench_parse`，返回 `(基线, 当前, 基线标签, 当前标签)`。
fn build_from_rev(rev: &str) -> Result<(PathBuf, PathBuf, String, String), String> {
  let root = PathBuf::from(run_capture(
    Command::new("git").args(["rev-parse", "--show-toplevel"]),
  )?);
  let sha = run_capture(git(&root).args(["rev-parse", "--verify", &format!("{rev}^{{commit}}")]))?;
  let short = run_capture(git(&root).args(["rev-parse", "--short", &sha]))?;
  let head_short = run_capture(git(&root).args(["rev-parse", "--short", "HEAD"]))?;
  let dirty =
    !run_capture(git(&root).args(["status", "--porcelain", "--untracked-files=no"]))?.is_empty();

  let bench_dir = root.join("target/bench");
  let worktree = bench_dir.join(format!("base-{short}"));
  if !worktree.join("Cargo.toml").is_file() {
    // 清理上次异常退出留下的登记，再重新检出。
    run_capture(git(&root).args(["worktree", "prune"]))?;
    run_capture(
      git(&root)
        .args(["worktree", "add", "--detach"])
        .arg(&worktree)
        .arg(&sha),
    )?;
  }
  eprintln!("bench_ci: building baseline {short}");
  let baseline = build_bench_parse(&worktree, &bench_dir.join("base-target"));
  // 构建目录长期保留，worktree 每次用完即删。
  let removed = run_capture(
    git(&root)
      .args(["worktree", "remove", "--force"])
      .arg(&worktree),
  );
  let baseline = baseline?;
  removed?;

  eprintln!("bench_ci: building candidate (working tree)");
  // RUSTFLAGS 不同，单独的构建目录避免和日常 release 构建互相使缓存失效。
  let candidate = build_bench_parse(&root, &bench_dir.join("head-target"))?;
  let head_label = if dirty {
    format!("{head_short}+工作区")
  } else {
    head_short
  };
  Ok((baseline, candidate, short, head_label))
}

fn parse_tsv_output(stdout: &str) -> Result<Vec<SampleRow>, String> {
  let mut rows = Vec::new();
  for (line_no, line) in stdout.lines().enumerate() {
    if line.trim().is_empty() {
      continue;
    }
    let fields: Vec<&str> = line.split('\t').collect();
    if fields.len() < 4 {
      return Err(format!(
        "unexpected TSV line {} ({} fields): {line:?}",
        line_no + 1,
        fields.len()
      ));
    }
    let parse_ns = fields[1]
      .parse::<u128>()
      .map_err(|_| format!("invalid parse_ns in TSV: {:?}", fields[1]))?;
    let wire_ns = fields[2]
      .parse::<u128>()
      .map_err(|_| format!("invalid wire_ns in TSV: {:?}", fields[2]))?;
    let arena_bytes = fields[3]
      .parse::<usize>()
      .map_err(|_| format!("invalid arena_bytes in TSV: {:?}", fields[3]))?;
    rows.push(SampleRow {
      name: fields[0].to_owned(),
      parse_ns,
      wire_ns,
      arena_bytes,
    });
  }
  if rows.is_empty() {
    return Err("benchmark produced no TSV rows".to_owned());
  }
  Ok(rows)
}

fn run_one_round(bin: &Path, warmups: &str, samples: &str) -> Result<Vec<SampleRow>, String> {
  let stdout =
    run_capture(Command::new(bin).args(["--tsv", "--warmups", warmups, "--samples", samples]))?;
  parse_tsv_output(&stdout)
}

fn require_valgrind() -> Result<(), String> {
  let available = Command::new("valgrind")
    .arg("--version")
    .output()
    .is_ok_and(|out| out.status.success());
  if available {
    Ok(())
  } else {
    Err("valgrind not found; install it first (e.g. `sudo apt-get install -y valgrind`)".to_owned())
  }
}

fn parse_callgrind_summary(path: &Path) -> Result<u64, String> {
  let content = fs::read_to_string(path)
    .map_err(|err| format!("failed to read callgrind file {}: {err}", path.display()))?;
  for line in content.lines() {
    if let Some(rest) = line.strip_prefix("summary:") {
      let first = rest
        .split_whitespace()
        .next()
        .ok_or("empty callgrind summary line")?;
      return first
        .parse::<u64>()
        .map_err(|_| format!("invalid callgrind Ir count: {first:?}"));
    }
  }
  Err(format!("missing `summary:` line in {}", path.display()))
}

fn run_callgrind_once(
  bin: &Path,
  once_arg: &str,
  toggle_pattern: Option<&str>,
  out_file: &Path,
) -> Result<u64, String> {
  let _ = fs::remove_file(out_file);
  let mut cmd = Command::new("valgrind");
  cmd.arg("--tool=callgrind");
  cmd.arg(format!("--callgrind-out-file={}", out_file.display()));
  if let Some(pattern) = toggle_pattern {
    cmd.arg("--instr-atstart=no");
    cmd.arg(format!("--toggle-collect={pattern}"));
  }
  cmd.arg(bin).arg(once_arg);
  run_capture(&mut cmd)?;
  let ir = parse_callgrind_summary(out_file)?;
  let _ = fs::remove_file(out_file);
  Ok(ir)
}

fn collect_callgrind(bin: &Path, tag: &str) -> Result<CallgrindTotals, String> {
  let mut out_file = env::temp_dir();
  out_file.push(format!("unos-callgrind-{tag}-{}.out", std::process::id()));

  let gated_parse = run_callgrind_once(
    bin,
    "--once=parse",
    Some("*unos_ci_bench_gate_parse*"),
    &out_file,
  )?;
  let gated_wire = run_callgrind_once(
    bin,
    "--once=wire",
    Some("*unos_ci_bench_gate_wire*"),
    &out_file,
  )?;

  if gated_parse > 0 && gated_wire > 0 {
    return Ok(CallgrindTotals {
      parse_ir: gated_parse,
      wire_ir: gated_wire,
    });
  }

  // 若符号被剥离导致 toggle-collect 为 0，则用全进程 Ir 减去空载校准值兜底。
  let noop_ir = run_callgrind_once(bin, "--once=noop", None, &out_file)?;
  let full_parse_ir = run_callgrind_once(bin, "--once=parse", None, &out_file)?;
  let full_wire_ir = run_callgrind_once(bin, "--once=wire", None, &out_file)?;
  let parse_ir = full_parse_ir.saturating_sub(noop_ir);
  let wire_ir = full_wire_ir.saturating_sub(full_parse_ir);
  Ok(CallgrindTotals { parse_ir, wire_ir })
}

fn median_u128(values: &mut [u128]) -> u128 {
  values.sort_unstable();
  values[values.len() / 2]
}

#[expect(
  clippy::cast_precision_loss,
  reason = "nanosecond, instruction, and byte counts are formatted as approximate percentages"
)]
fn format_delta(base: u128, head: u128) -> String {
  if base == 0 {
    return "—".to_owned();
  }
  if base == head {
    return "0.00%".to_owned();
  }
  let pct = ((head as f64 - base as f64) / base as f64) * 100.0;
  format!("{pct:+.2}%")
}

#[expect(
  clippy::cast_precision_loss,
  reason = "nanoseconds are converted to milliseconds for display only"
)]
fn ns_to_ms(ns: u128) -> f64 {
  ns as f64 / 1_000_000.0
}

#[expect(
  clippy::cast_precision_loss,
  reason = "geometric mean across benchmark ratios uses f64"
)]
fn describe_geomean(pairs: impl Iterator<Item = (u128, u128)>) -> String {
  let mut sum_ln = 0.0;
  let mut count = 0_usize;
  for (base, head) in pairs.filter(|&(b, h)| b > 0 && h > 0) {
    sum_ln += (head as f64 / base as f64).ln();
    count += 1;
  }
  if count == 0 {
    return "缺少可比较的正耗时数据".to_owned();
  }
  let pct = (sum_ln / count as f64).exp_m1() * 100.0;
  if pct == 0.0 {
    return "持平".to_owned();
  }
  if pct.abs() < 0.005 {
    return "变化小于 0.01%".to_owned();
  }
  let direction = if pct < 0.0 { "下降" } else { "上升" };
  format!("{direction} {:.2}%", pct.abs())
}

/// 一侧多轮采样的汇总：场景顺序、Arena 与耗时样本。
#[derive(Default)]
struct Samples {
  order: Vec<String>,
  arena: BTreeMap<String, usize>,
  parse_ns: BTreeMap<String, Vec<u128>>,
  wire_ns: BTreeMap<String, Vec<u128>>,
}

impl Samples {
  fn push(&mut self, rows: Vec<SampleRow>) {
    for row in rows {
      if !self.arena.contains_key(&row.name) {
        self.order.push(row.name.clone());
      }
      self.arena.insert(row.name.clone(), row.arena_bytes);
      self
        .parse_ns
        .entry(row.name.clone())
        .or_default()
        .push(row.parse_ns);
      self.wire_ns.entry(row.name).or_default().push(row.wire_ns);
    }
  }

  fn timing(&mut self, name: &str) -> Timing {
    Timing {
      parse_ns: median_u128(self.parse_ns.get_mut(name).expect("parse samples")),
      wire_ns: median_u128(self.wire_ns.get_mut(name).expect("wire samples")),
    }
  }
}

fn compare(
  base: &mut Samples,
  head: &mut Samples,
  timing: bool,
) -> (Vec<Matched>, Vec<Single>, Vec<Single>) {
  let mut matched = Vec::new();
  let mut head_only = Vec::new();
  for name in head.order.clone() {
    let head_arena = head.arena[&name];
    let head_timing = timing.then(|| head.timing(&name));
    if let Some(&base_arena) = base.arena.get(&name) {
      let base_timing = timing.then(|| base.timing(&name));
      matched.push(Matched {
        name,
        base_arena,
        head_arena,
        timing: base_timing.zip(head_timing),
      });
    } else {
      head_only.push(Single {
        name,
        arena: head_arena,
        timing: head_timing,
      });
    }
  }
  let mut base_only = Vec::new();
  for name in base.order.clone() {
    if !head.arena.contains_key(&name) {
      base_only.push(Single {
        timing: timing.then(|| base.timing(&name)),
        arena: base.arena[&name],
        name,
      });
    }
  }
  (matched, head_only, base_only)
}

fn run() -> Result<(), String> {
  let args = parse_args()?;
  require_valgrind()?;

  let (baseline, candidate, base_label, head_label) = match args.target {
    Target::Base(rev) => build_from_rev(&rev)?,
    Target::Binaries {
      baseline,
      candidate,
    } => (
      baseline,
      candidate,
      "baseline".to_owned(),
      "candidate".to_owned(),
    ),
  };
  let base_label = args.base_label.unwrap_or(base_label);
  let head_label = args.head_label.unwrap_or(head_label);

  eprintln!("bench_ci: collecting Callgrind instruction counts");
  let base_ir = collect_callgrind(&baseline, "base")?;
  let head_ir = collect_callgrind(&candidate, "head")?;

  let mut base = Samples::default();
  let mut head = Samples::default();
  if args.timing {
    eprintln!("bench_ci: sampling wall time for {} rounds", args.rounds);
    for round in 0..args.rounds {
      // 正反交替，抵消热漂移与先后顺序带来的偏差。
      if round % 2 == 0 {
        base.push(run_one_round(&baseline, "2", "9")?);
        head.push(run_one_round(&candidate, "2", "9")?);
      } else {
        head.push(run_one_round(&candidate, "2", "9")?);
        base.push(run_one_round(&baseline, "2", "9")?);
      }
    }
  } else {
    // Arena 是确定性的，各跑一次即可。
    base.push(run_one_round(&baseline, "0", "1")?);
    head.push(run_one_round(&candidate, "0", "1")?);
  }

  let (matched, head_only, base_only) = compare(&mut base, &mut head, args.timing);
  let comparison = Comparison {
    base_label,
    head_label,
    rounds: args.timing.then_some(args.rounds),
    base_ir,
    head_ir,
    matched,
    head_only,
    base_only,
  };
  let report = match args.format {
    Format::Markdown => render_markdown(&comparison),
    Format::Commit => render_commit(&comparison),
  };
  print!("{report}");
  Ok(())
}

fn ir_delta(base: u64, head: u64) -> String {
  format_delta(base.into(), head.into())
}

fn arena_delta(base: usize, head: usize) -> String {
  format_delta(base as u128, head as u128)
}

fn render_markdown(c: &Comparison) -> String {
  let mut report = String::new();
  let _ = writeln!(report, "## 性能基准对比\n");
  let _ = writeln!(
    report,
    "基线 `{}` → 当前 `{}`。指令数（Ir）来自 Callgrind，Arena 为解析后的 \
     `Bump::allocated_bytes()`，两者都是确定性指标。",
    c.base_label, c.head_label
  );
  if let Some(rounds) = c.rounds {
    let _ = writeln!(
      report,
      "耗时为同机正反交替采样 {rounds} 轮的中位数（ms），本地噪声较大，只作参考。"
    );
  }
  report.push_str("变化（Δ）=（当前 − 基线）÷ 基线，负值表示更少。\n");

  report
    .push_str("\n### CPU 指令数（Ir）\n\n| 阶段 | 基线 | 当前 | 变化 Δ |\n|---|---:|---:|---:|\n");
  for (phase, b, h) in [
    ("解析", c.base_ir.parse_ir, c.head_ir.parse_ir),
    ("Wire 编码", c.base_ir.wire_ir, c.head_ir.wire_ir),
  ] {
    let _ = writeln!(report, "| {phase} | {b} | {h} | {} |", ir_delta(b, h));
  }
  if !c.head_only.is_empty() || !c.base_only.is_empty() {
    report.push_str("\n> 两侧场景集合不同，总 Ir 的变化包含新增或移除的场景。\n");
  }

  if !c.matched.is_empty() {
    if c.rounds.is_some() {
      let parse = describe_geomean(
        c.matched
          .iter()
          .filter_map(|m| m.timing.map(|(b, h)| (b.parse_ns, h.parse_ns))),
      );
      let wire = describe_geomean(
        c.matched
          .iter()
          .filter_map(|m| m.timing.map(|(b, h)| (b.wire_ns, h.wire_ns))),
      );
      let _ = writeln!(report, "\n耗时几何平均：解析{parse}，Wire 编码{wire}。");
      report.push_str(
        "\n### 各场景\n\n\
         | 测试场景 | 基线 Arena（B） | 当前 Arena（B） | Arena Δ | 解析 Δ | 编码 Δ |\n\
         |---|---:|---:|---:|---:|---:|\n",
      );
    } else {
      report.push_str(
        "\n### 各场景 Arena\n\n\
         | 测试场景 | 基线（B） | 当前（B） | 变化 Δ |\n\
         |---|---:|---:|---:|\n",
      );
    }
    for m in &c.matched {
      let _ = write!(
        report,
        "| `{}` | {} | {} | {} |",
        m.name,
        m.base_arena,
        m.head_arena,
        arena_delta(m.base_arena, m.head_arena)
      );
      if let Some((b, h)) = m.timing {
        let _ = write!(
          report,
          " {} | {} |",
          format_delta(b.parse_ns, h.parse_ns),
          format_delta(b.wire_ns, h.wire_ns)
        );
      }
      report.push('\n');
    }
  }

  for (title, rows) in [
    ("当前版本新增的场景", &c.head_only),
    ("基线独有的场景", &c.base_only),
  ] {
    if rows.is_empty() {
      continue;
    }
    let _ = writeln!(report, "\n### {title}\n");
    if c.rounds.is_some() {
      report
        .push_str("| 测试场景 | Arena（B） | 解析（ms） | 编码（ms） |\n|---|---:|---:|---:|\n");
    } else {
      report.push_str("| 测试场景 | Arena（B） |\n|---|---:|\n");
    }
    for row in rows {
      let _ = write!(report, "| `{}` | {} |", row.name, row.arena);
      if let Some(t) = row.timing {
        let _ = write!(
          report,
          " {:.3} | {:.3} |",
          ns_to_ms(t.parse_ns),
          ns_to_ms(t.wire_ns)
        );
      }
      report.push('\n');
    }
  }
  report
}

/// 纯文本摘要，可直接粘进提交说明；只含确定性指标。
fn render_commit(c: &Comparison) -> String {
  let mut text = String::new();
  let _ = writeln!(
    text,
    "bench（本地 Callgrind，{} → {}）：",
    c.base_label, c.head_label
  );
  let _ = write!(
    text,
    "- Ir：解析 {} → {}（{}），编码 {} → {}（{}）",
    c.base_ir.parse_ir,
    c.head_ir.parse_ir,
    ir_delta(c.base_ir.parse_ir, c.head_ir.parse_ir),
    c.base_ir.wire_ir,
    c.head_ir.wire_ir,
    ir_delta(c.base_ir.wire_ir, c.head_ir.wire_ir),
  );
  if !c.head_only.is_empty() || !c.base_only.is_empty() {
    text.push_str("，含场景增减");
  }
  text.push('\n');

  let count = c.matched.len();
  let changed: Vec<&Matched> = c
    .matched
    .iter()
    .filter(|m| m.base_arena != m.head_arena)
    .collect();
  if count == 0 {
    text.push_str("- Arena：没有共有场景\n");
  } else if changed.is_empty() {
    let _ = writeln!(text, "- Arena：{count} 个共有场景全部与基线相同");
  } else {
    let details: Vec<String> = changed
      .iter()
      .map(|m| {
        format!(
          "{} {} → {}（{}）",
          m.name,
          m.base_arena,
          m.head_arena,
          arena_delta(m.base_arena, m.head_arena)
        )
      })
      .collect();
    let _ = writeln!(
      text,
      "- Arena：{count} 个共有场景中 {} 个变化：{}",
      changed.len(),
      details.join("；")
    );
  }

  for (label, rows) in [("新增场景", &c.head_only), ("移除场景", &c.base_only)] {
    if rows.is_empty() {
      continue;
    }
    let names: Vec<String> = rows
      .iter()
      .map(|row| format!("{}（Arena {} B）", row.name, row.arena))
      .collect();
    let _ = writeln!(text, "- {label}：{}", names.join("、"));
  }
  text
}

fn main() -> ExitCode {
  if let Err(err) = run() {
    eprintln!("bench_ci error: {err}");
    return ExitCode::FAILURE;
  }
  ExitCode::SUCCESS
}
