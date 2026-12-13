//! 在固定输入（`bench_parse/workloads.rs`）上测量解析与 wire 编码耗时及 Arena 内存，用于本地调优，以及 `bench_ci` 的本地确定性对比。
//!
//! 默认人类可读模式：
//!   `cargo run --release --locked -p unos --example bench_parse`
//!
//! CI 机器采样与 Callgrind 门控模式：
//!   `cargo run --release --locked -p unos --example bench_parse -- --tsv [--warmups W] [--samples S]`
//!   `cargo run --release --locked -p unos --example bench_parse -- --once=parse`
//!   `cargo run --release --locked -p unos --example bench_parse -- --once=wire`
//!   `cargo run --release --locked -p unos --example bench_parse -- --once=noop`
//!
//! `--workload <名称>` 只运行指定场景（可重复），用于逐场景比较 Callgrind `Ir`。

use bumpalo::Bump;
use std::env;
use std::hint::black_box;
use std::process::ExitCode;
use std::time::{Duration, Instant};
use unos_bench_workloads::{Workload, build_workloads};
use unos_parser::parse_with_options;

const DEFAULT_WARMUPS: usize = 5;
const DEFAULT_SAMPLES: usize = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
  Human,
  Tsv,
  OnceParse,
  OnceWire,
  OnceNoop,
  Stages,
}

struct Config {
  mode: Mode,
  warmups: usize,
  samples: usize,
  /// 只运行这些场景；为空时运行全部。
  only: Vec<String>,
}

fn parse_usize_arg(flag: &str, raw: Option<String>) -> Result<usize, String> {
  let text = raw.ok_or_else(|| format!("missing value for {flag}"))?;
  text
    .parse::<usize>()
    .map_err(|_| format!("invalid integer for {flag}: {text:?}"))
}

fn parse_args() -> Result<Config, String> {
  let mut mode = Mode::Human;
  let mut warmups = DEFAULT_WARMUPS;
  let mut samples = DEFAULT_SAMPLES;
  let mut only = Vec::new();
  let mut args = env::args().skip(1);

  while let Some(arg) = args.next() {
    match arg.as_str() {
      "--stages" => mode = Mode::Stages,
      "--tsv" => mode = Mode::Tsv,
      "--once" | "--once=parse" => mode = Mode::OnceParse,
      "--once=wire" => mode = Mode::OnceWire,
      "--once=noop" => mode = Mode::OnceNoop,
      "--warmups" => warmups = parse_usize_arg("--warmups", args.next())?,
      "--samples" => {
        samples = parse_usize_arg("--samples", args.next())?;
        if samples == 0 {
          return Err("--samples must be at least 1".to_owned());
        }
      }
      "--workload" => only.push(args.next().ok_or("missing value for --workload")?),
      other => return Err(format!("unknown argument: {other}")),
    }
  }

  Ok(Config {
    mode,
    warmups,
    samples,
    only,
  })
}

fn measure(warmups: usize, sample_count: usize, mut run: impl FnMut()) -> Duration {
  for _ in 0..warmups {
    run();
  }
  let mut samples: Vec<Duration> = (0..sample_count)
    .map(|_| {
      let start = Instant::now();
      run();
      start.elapsed()
    })
    .collect();
  samples.sort_unstable();
  samples[sample_count / 2]
}

fn millis(duration: Duration) -> f64 {
  duration.as_secs_f64() * 1_000.0
}

/// 供 Valgrind Callgrind `--toggle-collect=*unos_ci_bench_gate_parse*` 单独采集纯解析指令数。
#[inline(never)]
fn unos_ci_bench_gate_parse(workloads: &[Workload]) -> usize {
  let mut total_nodes = 0;
  for workload in workloads {
    let arena = Bump::new();
    let ast = parse_with_options(black_box(&workload.source), &arena, workload.options)
      .expect("benchmark input parses");
    total_nodes += ast.node_count();
    black_box(&ast);
  }
  black_box(total_nodes)
}

/// 供 Valgrind Callgrind `--toggle-collect=*unos_ci_bench_gate_wire*` 单独采集纯 wire 编码指令数。
#[inline(never)]
fn unos_ci_bench_gate_wire(asts: &[unos_parser::ast::Ast<'_, '_>]) -> usize {
  let mut total_bytes = 0;
  for ast in asts {
    let bytes = black_box(ast)
      .to_wire_bytes()
      .expect("benchmark AST encodes");
    total_bytes += bytes.len();
    black_box(&bytes);
  }
  black_box(total_bytes)
}

#[inline(never)]
fn unos_ci_bench_gate_noop(workloads: &[Workload]) -> usize {
  black_box(workloads.len())
}

fn run_once_wire(workloads: &[Workload]) {
  let arenas: Vec<Bump> = (0..workloads.len()).map(|_| Bump::new()).collect();
  let asts: Vec<_> = workloads
    .iter()
    .zip(&arenas)
    .map(|(workload, arena)| {
      parse_with_options(&workload.source, arena, workload.options).expect("benchmark input parses")
    })
    .collect();
  unos_ci_bench_gate_wire(&asts);
}

fn run_sampled(workloads: &[Workload], config: &Config) {
  for workload in workloads {
    let parse = measure(config.warmups, config.samples, || {
      let arena = Bump::new();
      let ast = parse_with_options(black_box(&workload.source), &arena, workload.options)
        .expect("benchmark input parses");
      black_box(&ast);
    });
    let arena = Bump::new();
    let ast = parse_with_options(&workload.source, &arena, workload.options)
      .expect("benchmark input parses");
    let mut wire_len = 0;
    let wire = measure(config.warmups, config.samples, || {
      let encoded = ast.to_wire_bytes().expect("benchmark AST encodes");
      wire_len = encoded.len();
      black_box(encoded);
    });
    match config.mode {
      Mode::Human => {
        println!(
          "{:<14} parse {:>8.3} ms  wire {:>7.3} ms  arena {:>9} B",
          workload.name,
          millis(parse),
          millis(wire),
          arena.allocated_bytes()
        );
      }
      Mode::Tsv => {
        println!(
          "{}\t{}\t{}\t{}\t{}",
          workload.name,
          parse.as_nanos(),
          wire.as_nanos(),
          arena.allocated_bytes(),
          wire_len
        );
      }
      Mode::OnceParse | Mode::OnceWire | Mode::OnceNoop | Mode::Stages => unreachable!(),
    }
  }
}

fn run_stages(workloads: &[Workload], config: &Config) {
  use unos_bench_workloads::stages::Pass;
  use unos_parser::syntax;
  println!("workload\tstage\tmedian_ns\tast_arena_bytes\tretained_model_bytes");
  for w in workloads {
    let arena = Bump::new();
    let tree = syntax::parse(&w.source, &arena, w.options).expect("benchmark input parses");
    let bytes = arena.allocated_bytes();
    let time = measure(config.warmups, config.samples, || {
      let arena = Bump::new();
      let parsed = syntax::parse(black_box(&w.source), &arena, w.options).unwrap();
      black_box(&parsed);
    });
    println!("{}\tsyntax\t{}\t{}\t0", w.name, time.as_nanos(), bytes);
    // 一遍完成作用域检查的根入口，与下面的 syntax+check 直接对比。
    let full = measure(config.warmups, config.samples, || {
      let arena = Bump::new();
      let ast = parse_with_options(black_box(&w.source), &arena, w.options).unwrap();
      black_box(&ast);
    });
    println!("{}\tparse\t{}\t{}\t0", w.name, full.as_nanos(), bytes);
    for pass in Pass::ALL {
      let mut model_bytes = 0;
      let separate = measure(config.warmups, config.samples, || {
        model_bytes = pass.run(&tree);
      });
      let full = measure(config.warmups, config.samples, || {
        let arena = Bump::new();
        let parsed = syntax::parse(black_box(&w.source), &arena, w.options).unwrap();
        black_box(pass.run(&parsed));
      });
      println!(
        "{}\t{}\t{}\t{}\t{}",
        w.name,
        pass.name(),
        separate.as_nanos(),
        bytes,
        model_bytes
      );
      println!(
        "{}\tsyntax+{}\t{}\t{}\t{}",
        w.name,
        pass.name(),
        full.as_nanos(),
        bytes,
        model_bytes
      );
    }
  }
}

fn main() -> ExitCode {
  let config = match parse_args() {
    Ok(config) => config,
    Err(message) => {
      eprintln!("error: {message}");
      return ExitCode::FAILURE;
    }
  };
  if cfg!(debug_assertions) && config.mode == Mode::Human {
    eprintln!("warning: run this benchmark with --release");
  }

  let mut workloads = build_workloads();
  if !config.only.is_empty() {
    if let Some(unknown) = config
      .only
      .iter()
      .find(|name| !workloads.iter().any(|w| w.name == name.as_str()))
    {
      eprintln!("error: unknown workload: {unknown}");
      return ExitCode::FAILURE;
    }
    workloads.retain(|w| config.only.iter().any(|name| name == w.name));
  }
  match config.mode {
    Mode::OnceParse => {
      unos_ci_bench_gate_parse(&workloads);
    }
    Mode::OnceWire => {
      run_once_wire(&workloads);
    }
    Mode::OnceNoop => {
      unos_ci_bench_gate_noop(&workloads);
    }
    Mode::Stages => run_stages(&workloads, &config),
    Mode::Human | Mode::Tsv => run_sampled(&workloads, &config),
  }
  ExitCode::SUCCESS
}
