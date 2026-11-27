//! GitHub CI 自包含性能对比器：在同一台机器上对比基线与当前版本的 `bench_parse`。
//!
//! 同时采集三类指标：
//! 1. 确定性内存：每个 workload 解析一次后的 `Bump::allocated_bytes()`；
//! 2. 确定性 CPU 指令数（Linux 安装了 `valgrind` 且两侧二进制均支持 `--once` 时）：
//!    通过 Callgrind 门控函数分别统计纯解析（`parse Ir`）与纯 wire 编码（`wire Ir`）退休指令数；
//! 3. 同机正反交替采样耗时（`A -> B` / `B -> A` 多轮中位数）：抵消虚拟机热漂移与瞬时抖动。
//!
//! 用法：
//!   `cargo run --release --locked -p unos --example bench_ci -- --baseline <bin_a> --candidate <bin_b> [--rounds N] [--base-label REV] [--head-label REV]`

use std::collections::BTreeMap;
use std::env;
use std::fmt::Write as _;
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

#[cfg(test)]
#[path = "bench_ci/tests.rs"]
mod tests;

const DEFAULT_TSV_ROUNDS: usize = 7;
const DEFAULT_LEGACY_ROUNDS: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BinaryProtocol {
  TsvAndOnce,
  LegacyHuman,
}

struct Args {
  baseline: PathBuf,
  candidate: PathBuf,
  rounds: Option<usize>,
  base_label: String,
  head_label: String,
}

#[derive(Clone, Debug)]
struct SampleRow {
  name: String,
  parse_ns: u128,
  wire_ns: u128,
  arena_bytes: usize,
}

#[derive(Clone, Copy, Debug)]
struct CallgrindTotals {
  parse_ir: u64,
  wire_ir: u64,
}

fn parse_args() -> Result<Args, String> {
  let mut baseline: Option<PathBuf> = None;
  let mut candidate: Option<PathBuf> = None;
  let mut rounds: Option<usize> = None;
  let mut base_label = "baseline".to_owned();
  let mut head_label = "candidate".to_owned();

  let mut iter = env::args().skip(1);
  while let Some(arg) = iter.next() {
    match arg.as_str() {
      "--baseline" => {
        let value = iter.next().ok_or("missing value for --baseline")?;
        baseline = Some(PathBuf::from(value));
      }
      "--candidate" => {
        let value = iter.next().ok_or("missing value for --candidate")?;
        candidate = Some(PathBuf::from(value));
      }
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
      "--base-label" => {
        base_label = iter.next().ok_or("missing value for --base-label")?;
      }
      "--head-label" => {
        head_label = iter.next().ok_or("missing value for --head-label")?;
      }
      other => return Err(format!("unknown argument: {other}")),
    }
  }

  Ok(Args {
    baseline: baseline.ok_or("missing required --baseline <path>")?,
    candidate: candidate.ok_or("missing required --candidate <path>")?,
    rounds,
    base_label,
    head_label,
  })
}

fn detect_protocol(bin: &Path) -> Result<BinaryProtocol, String> {
  // 新版 `--once=noop` 正常退出且不打印任何标准输出；旧版不解析参数，会直接输出完整人类可读表格。
  let output = Command::new(bin)
    .arg("--once=noop")
    .output()
    .map_err(|err| format!("failed to execute {}: {err}", bin.display()))?;
  if output.status.success() && output.stdout.is_empty() {
    Ok(BinaryProtocol::TsvAndOnce)
  } else {
    Ok(BinaryProtocol::LegacyHuman)
  }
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

#[expect(
  clippy::cast_possible_truncation,
  reason = "benchmark milliseconds in human output are positive and well within u128 nanoseconds"
)]
fn millis_str_to_ns(token: &str) -> Result<u128, String> {
  let ms = token
    .parse::<f64>()
    .map_err(|_| format!("invalid milliseconds token: {token:?}"))?;
  if !ms.is_finite() || ms < 0.0 {
    return Err(format!("non-finite milliseconds token: {token:?}"));
  }
  Ok((ms * 1_000_000.0).round() as u128)
}

fn parse_legacy_human_output(stdout: &str) -> Result<Vec<SampleRow>, String> {
  // 旧版格式：`arithmetic-js  parse    6.123 ms  wire   1.234 ms  arena  16000000 B`
  let mut rows = Vec::new();
  for line in stdout.lines() {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    if tokens.is_empty() {
      continue;
    }
    if tokens.len() == 10
      && tokens[1] == "parse"
      && tokens[3] == "ms"
      && tokens[4] == "wire"
      && tokens[6] == "ms"
      && tokens[7] == "arena"
      && tokens[9] == "B"
    {
      let arena_bytes = tokens[8]
        .parse::<usize>()
        .map_err(|_| format!("invalid arena bytes in line: {line:?}"))?;
      rows.push(SampleRow {
        name: tokens[0].to_owned(),
        parse_ns: millis_str_to_ns(tokens[2])?,
        wire_ns: millis_str_to_ns(tokens[5])?,
        arena_bytes,
      });
    } else {
      return Err(format!("unrecognized legacy benchmark line: {line:?}"));
    }
  }
  if rows.is_empty() {
    return Err("legacy benchmark produced no rows".to_owned());
  }
  Ok(rows)
}

fn run_one_round(
  bin: &Path,
  protocol: BinaryProtocol,
  legacy_cadence: bool,
) -> Result<Vec<SampleRow>, String> {
  let mut cmd = Command::new(bin);
  if protocol == BinaryProtocol::TsvAndOnce {
    if legacy_cadence {
      cmd.args(["--tsv", "--warmups", "5", "--samples", "30"]);
    } else {
      cmd.args(["--tsv", "--warmups", "2", "--samples", "9"]);
    }
  }
  let output = cmd
    .output()
    .map_err(|err| format!("failed to run {}: {err}", bin.display()))?;
  if !output.status.success() {
    let stderr = String::from_utf8_lossy(&output.stderr);
    return Err(format!(
      "{} exited with {}: {stderr}",
      bin.display(),
      output.status
    ));
  }
  let stdout = String::from_utf8(output.stdout)
    .map_err(|err| format!("non-UTF-8 stdout from {}: {err}", bin.display()))?;
  match protocol {
    BinaryProtocol::TsvAndOnce => parse_tsv_output(&stdout),
    BinaryProtocol::LegacyHuman => parse_legacy_human_output(&stdout),
  }
}

fn has_valgrind() -> bool {
  Command::new("valgrind")
    .arg("--version")
    .output()
    .is_ok_and(|out| out.status.success())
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
  let out_arg = format!("--callgrind-out-file={}", out_file.display());
  cmd.arg(out_arg);
  if let Some(pattern) = toggle_pattern {
    cmd.arg("--instr-atstart=no");
    cmd.arg(format!("--toggle-collect={pattern}"));
  }
  cmd.arg(bin).arg(once_arg);
  let output = cmd
    .output()
    .map_err(|err| format!("failed to invoke valgrind: {err}"))?;
  if !output.status.success() {
    let stderr = String::from_utf8_lossy(&output.stderr);
    return Err(format!(
      "valgrind failed on {} {once_arg}: {stderr}",
      bin.display()
    ));
  }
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

struct AggregatedWorkload {
  base_parse_ns: u128,
  head_parse_ns: u128,
  base_wire_ns: u128,
  head_wire_ns: u128,
  base_arena: usize,
  head_arena: usize,
}

fn run() -> Result<(), String> {
  let args = parse_args()?;
  let base_proto = detect_protocol(&args.baseline)?;
  let head_proto = detect_protocol(&args.candidate)?;

  let both_modern =
    base_proto == BinaryProtocol::TsvAndOnce && head_proto == BinaryProtocol::TsvAndOnce;
  let legacy_cadence = !both_modern;
  let rounds = args.rounds.unwrap_or(if both_modern {
    DEFAULT_TSV_ROUNDS
  } else {
    DEFAULT_LEGACY_ROUNDS
  });

  let callgrind = if base_proto == BinaryProtocol::LegacyHuman {
    Err("基线版本不支持分阶段采集（`--once`）")
  } else if head_proto == BinaryProtocol::LegacyHuman {
    Err("当前版本不支持分阶段采集（`--once`）")
  } else if has_valgrind() {
    let base_cg = collect_callgrind(&args.baseline, "base")?;
    let head_cg = collect_callgrind(&args.candidate, "head")?;
    Ok((base_cg, head_cg))
  } else {
    Err("本机无法运行 Valgrind")
  };

  let mut order: Vec<String> = Vec::new();
  let mut base_parse_samples: BTreeMap<String, Vec<u128>> = BTreeMap::new();
  let mut head_parse_samples: BTreeMap<String, Vec<u128>> = BTreeMap::new();
  let mut base_wire_samples: BTreeMap<String, Vec<u128>> = BTreeMap::new();
  let mut head_wire_samples: BTreeMap<String, Vec<u128>> = BTreeMap::new();
  let mut base_arenas: BTreeMap<String, usize> = BTreeMap::new();
  let mut head_arenas: BTreeMap<String, usize> = BTreeMap::new();

  for round in 0..rounds {
    let (base_rows, head_rows) = if round % 2 == 0 {
      let b = run_one_round(&args.baseline, base_proto, legacy_cadence)?;
      let h = run_one_round(&args.candidate, head_proto, legacy_cadence)?;
      (b, h)
    } else {
      let h = run_one_round(&args.candidate, head_proto, legacy_cadence)?;
      let b = run_one_round(&args.baseline, base_proto, legacy_cadence)?;
      (b, h)
    };

    if order.is_empty() {
      for row in &head_rows {
        order.push(row.name.clone());
      }
    }
    for row in base_rows {
      base_arenas.insert(row.name.clone(), row.arena_bytes);
      base_parse_samples
        .entry(row.name.clone())
        .or_default()
        .push(row.parse_ns);
      base_wire_samples
        .entry(row.name)
        .or_default()
        .push(row.wire_ns);
    }
    for row in head_rows {
      head_arenas.insert(row.name.clone(), row.arena_bytes);
      head_parse_samples
        .entry(row.name.clone())
        .or_default()
        .push(row.parse_ns);
      head_wire_samples
        .entry(row.name)
        .or_default()
        .push(row.wire_ns);
    }
  }

  let mut matched: Vec<(String, AggregatedWorkload)> = Vec::new();
  let mut head_only = Vec::new();

  for name in &order {
    let Some(hp_vec) = head_parse_samples.get_mut(name) else {
      continue;
    };
    let hw_vec = head_wire_samples.get_mut(name).expect("head wire sample");
    let head_parse_ns = median_u128(hp_vec);
    let head_wire_ns = median_u128(hw_vec);
    let head_arena = head_arenas[name];

    if let (Some(bp_vec), Some(bw_vec)) = (
      base_parse_samples.get_mut(name),
      base_wire_samples.get_mut(name),
    ) {
      matched.push((
        name.clone(),
        AggregatedWorkload {
          base_parse_ns: median_u128(bp_vec),
          head_parse_ns,
          base_wire_ns: median_u128(bw_vec),
          head_wire_ns,
          base_arena: base_arenas[name],
          head_arena,
        },
      ));
    } else {
      head_only.push(SampleRow {
        name: name.clone(),
        parse_ns: head_parse_ns,
        wire_ns: head_wire_ns,
        arena_bytes: head_arena,
      });
    }
  }

  let report = render_report(
    &args.base_label,
    &args.head_label,
    rounds,
    callgrind,
    &matched,
    &head_only,
  );
  print!("{report}");

  if let Ok(summary_path) = env::var("GITHUB_STEP_SUMMARY")
    && !summary_path.is_empty()
  {
    let mut file = OpenOptions::new()
      .create(true)
      .append(true)
      .open(&summary_path)
      .map_err(|err| format!("failed to open GITHUB_STEP_SUMMARY ({summary_path}): {err}"))?;
    file
      .write_all(report.as_bytes())
      .map_err(|err| format!("failed to write GITHUB_STEP_SUMMARY: {err}"))?;
  }

  Ok(())
}

fn render_report(
  base_label: &str,
  head_label: &str,
  rounds: usize,
  callgrind: Result<(CallgrindTotals, CallgrindTotals), &str>,
  matched: &[(String, AggregatedWorkload)],
  head_only: &[SampleRow],
) -> String {
  let mut report = String::new();
  let _ = writeln!(report, "## 性能基准对比\n");
  let _ = writeln!(
    report,
    "基线 `{base_label}` → 当前 `{head_label}`，在同一台机器上交替采样 {rounds} 轮。\n"
  );

  let count = matched.len();
  if count == 0 {
    report.push_str("**本次结论**　两个版本没有共有场景，无法汇总耗时和 Arena 分配量的变化。\n\n");
  } else {
    let parse = describe_geomean(
      matched
        .iter()
        .map(|(_, w)| (w.base_parse_ns, w.head_parse_ns)),
    );
    let wire = describe_geomean(
      matched
        .iter()
        .map(|(_, w)| (w.base_wire_ns, w.head_wire_ns)),
    );
    let _ = writeln!(
      report,
      "**本次结论**　{count} 个共有场景中，解析耗时整体{parse}，Wire 编码耗时整体{wire}。"
    );
    let increased = matched
      .iter()
      .filter(|(_, w)| w.head_arena > w.base_arena)
      .count();
    let decreased = matched
      .iter()
      .filter(|(_, w)| w.head_arena < w.base_arena)
      .count();
    if increased == 0 && decreased == 0 {
      let _ = writeln!(report, "全部 {count} 个场景的 Arena 分配量均与基线相同。\n");
    } else {
      let unchanged = count - increased - decreased;
      let _ = writeln!(
        report,
        "Arena 分配量增加 {increased} 个场景，减少 {decreased} 个，持平 {unchanged} 个。\n"
      );
    }
  }
  if let Err(reason) = callgrind {
    let _ = writeln!(report, "> 本次缺少可比较的 CPU 指令数。{reason}。\n");
  }

  report.push_str(
    "### 列说明\n\n\
     | 列名 | 数值含义 |\n\
     |---|---|\n\
     | 测试场景 | 每行是一组基准输入。例如 `arithmetic-mjs` 表示以 JavaScript 模块模式解析算术表达式。 |\n\
     | 基线 / 当前 | 同一指标在报告开头两个提交上的实测值。 |\n\
     | 解析耗时（Parse，ms） | 将源码解析为抽象语法树（AST）的耗时中位数，单位为毫秒。 |\n\
     | 编码耗时（Wire，ms） | 将已有 AST 编码为二进制的耗时中位数，只计编码阶段。 |\n\
     | Arena 分配量（B） | 解析该场景后，解析器的 Arena 分配器持有的字节数。 |\n\
     | 变化（Δ） | （当前值 − 基线值）÷ 基线值 × 100%。负值表示用时更短、分配更少或指令更少，正值表示增加。基线为零时显示「—」。 |\n",
  );
  if callgrind.is_ok() {
    report.push_str("| 指令数（Ir） | Callgrind 对每个版本的全部场景各运行一次，分别统计解析和编码阶段执行的 CPU 指令总数。 |\n");
  }
  report.push_str("\n整体耗时变化取各共有场景「当前耗时 ÷ 基线耗时」的等权几何平均值，减 1 后换算为百分比。仅计两侧耗时均为正的场景。表中 Δ 按采样精度计算，再四舍五入显示。\n");

  if let Ok((base, head)) = callgrind {
    report.push_str(
      "\n### CPU 指令数（Ir）\n\n| 阶段 | 基线 | 当前 | 变化 Δ |\n|---|---:|---:|---:|\n",
    );
    for (phase, b, h) in [
      ("解析", base.parse_ir, head.parse_ir),
      ("Wire 编码", base.wire_ir, head.wire_ir),
    ] {
      let _ = writeln!(
        report,
        "| {phase} | {b} | {h} | {} |",
        format_delta(b.into(), h.into())
      );
    }
  }

  if !matched.is_empty() {
    report.push_str(
      "\n### 各场景耗时与内存\n\n\
       | 测试场景 | 基线解析（ms） | 当前解析（ms） | 解析 Δ | 基线编码（ms） | 当前编码（ms） | 编码 Δ | 基线 Arena（B） | 当前 Arena（B） | Arena Δ |\n\
       |---|---:|---:|---:|---:|---:|---:|---:|---:|---:|\n",
    );
    for (name, w) in matched {
      let _ = writeln!(
        report,
        "| `{name}` | {:.3} | {:.3} | {} | {:.3} | {:.3} | {} | {} | {} | {} |",
        ns_to_ms(w.base_parse_ns),
        ns_to_ms(w.head_parse_ns),
        format_delta(w.base_parse_ns, w.head_parse_ns),
        ns_to_ms(w.base_wire_ns),
        ns_to_ms(w.head_wire_ns),
        format_delta(w.base_wire_ns, w.head_wire_ns),
        w.base_arena,
        w.head_arena,
        format_delta(w.base_arena as u128, w.head_arena as u128)
      );
    }
  }

  if !head_only.is_empty() {
    report.push_str(
      "\n### 当前版本新增的场景\n\n\
       | 测试场景 | 当前解析（ms） | 当前编码（ms） | 当前 Arena（B） |\n\
       |---|---:|---:|---:|\n",
    );
    for row in head_only {
      let _ = writeln!(
        report,
        "| `{}` | {:.3} | {:.3} | {} |",
        row.name,
        ns_to_ms(row.parse_ns),
        ns_to_ms(row.wire_ns),
        row.arena_bytes
      );
    }
  }
  report
}

fn main() -> ExitCode {
  if let Err(err) = run() {
    eprintln!("bench_ci error: {err}");
    return ExitCode::FAILURE;
  }
  ExitCode::SUCCESS
}
