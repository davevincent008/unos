//! 在固定输入上测量解析与 wire 编码耗时及 Arena 内存，用于本地调优与 GitHub CI 基准对比。
//!
//! 默认人类可读模式：
//!   `cargo run --release --locked -p unos --example bench_parse`
//!
//! CI 机器采样与 Callgrind 门控模式：
//!   `cargo run --release --locked -p unos --example bench_parse -- --tsv [--warmups W] [--samples S]`
//!   `cargo run --release --locked -p unos --example bench_parse -- --once=parse`
//!   `cargo run --release --locked -p unos --example bench_parse -- --once=wire`
//!   `cargo run --release --locked -p unos --example bench_parse -- --once=noop`

use bumpalo::Bump;
use std::env;
use std::hint::black_box;
use std::process::ExitCode;
use std::time::{Duration, Instant};
use unos_parser::{Language, ParseOptions, SourceType, parse_with_options};

const DEFAULT_WARMUPS: usize = 5;
const DEFAULT_SAMPLES: usize = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
  Human,
  Tsv,
  OnceParse,
  OnceWire,
  OnceNoop,
}

struct Config {
  mode: Mode,
  warmups: usize,
  samples: usize,
}

struct Workload {
  name: &'static str,
  source: String,
  options: ParseOptions,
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
  let mut args = env::args().skip(1);

  while let Some(arg) = args.next() {
    match arg.as_str() {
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
      other => return Err(format!("unknown argument: {other}")),
    }
  }

  Ok(Config {
    mode,
    warmups,
    samples,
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

fn build_workloads() -> Vec<Workload> {
  let javascript = ParseOptions {
    language: Language::JavaScript,
    ..ParseOptions::default()
  };
  let typescript = ParseOptions {
    language: Language::TypeScript,
    ..ParseOptions::default()
  };
  let module = ParseOptions {
    source_type: SourceType::Module,
    ..javascript
  };
  let arithmetic = "var a = b + c * d;\n".repeat(20_000);
  // 不写分号，每条语句靠换行或 `}` 前的自动分号插入结束；与对应的有分号输入对照。
  let arithmetic_asi = "var a = b + c * d\n".repeat(20_000);
  let functions_asi = "function f(a, b, c) { return a }\n".repeat(20_000);
  // Module 是严格模式代码，会对每个函数检查参数重名；Script 不检查，用作对照。函数名各不相同：
  // Module 顶层的函数声明是词法声明，同名会报 `Redeclaration`（ES2026 §16.2.1.1）。
  let functions: String = (0..20_000)
    .map(|i| format!("function f{i}(a, b, c) {{ return a; }}\n"))
    .collect();
  let parameters: Vec<String> = (0..20_000).map(|i| format!("p{i}")).collect();
  let many_parameters = format!("function f({}) {{ return p0; }}\n", parameters.join(", "));
  // TypeScript 中每个 `<`、`<<` 都要经类型实参前瞻；与同一输入的 JavaScript 对照。
  let relational = "a = i < n ? x << 2 : y >>> 1, b >= c;\n".repeat(20_000);
  let lexical =
    "function f(a) { let b = a, c; { const d = b; var e = d; } const g = e; }\n".repeat(10_000);
  // 每个标签都要在外层标签中查重，`break`、`continue` 的标签从内向外查找；`a: b: c:` 是一条
  // 标签链，`continue a` 经过整条链确认它标记循环。TypeScript 还要检查标签之后是否为声明
  // （TS1344），用同一输入对照。
  //
  // 引入时的 CI 基准（`1baf814` 对比 `9a01488`，run 46011162888）：labels-js 解析 12.81 ms、
  // labels-ts 12.80 ms，编码均 1.03–1.04 ms，Arena 均 28630912 B；TS 的声明检查在噪声内。
  // 基线不含这两个场景，总 Ir 解析 +22.65%、编码 +17.86% 全部来自新增输入；其余 22 个场景
  // 的耗时整体变化在 ±1% 内，Arena 不变。
  let labels = concat!(
    "outer: while (a) { inner: do { if (b) continue outer; if (c) break inner; d(); } while (e) }\n",
    "a: b: c: while (f) { block: { if (g) break block; continue a; } }\n",
  )
  .repeat(10_000);
  // 每个 `case` 测试表达式之后按 `:` 结束子句语句列表；CaseBlock 是一个词法作用域，JavaScript
  // 在 `}` 处查重（含跨子句的 `let`），`break` 同时检查循环与 `switch` 上下文。TypeScript
  // 不记录声明名，用同一输入对照。
  //
  // 引入时的 CI 基准（`185e6d0` 对比 `84824fb`，run 46097264325）：switch-js 解析 10.90 ms、
  // switch-ts 10.85 ms，编码均 0.95 ms，Arena 均 28090240 B；JS 的声明名查重在噪声内。
  // 基线不含这两个场景，总 Ir 解析 +16.92%、编码 +15.44% 全部来自新增输入；两个提交间解析器
  // 代码未变，其余 24 个场景解析 -1.95%、编码 +1.41%（几何平均）按采样噪声处理，Arena 不变。
  let switches = concat!(
    "switch (a) { case 1: case 2: f(); break; case b + c: let d = e; g(d); break; default: h(); }\n",
    "while (i) switch (j) { case k: continue; default: { break; } }\n",
  )
  .repeat(10_000);
  vec![
    Workload {
      name: "arithmetic-js",
      source: arithmetic.clone(),
      options: javascript,
    },
    Workload {
      name: "arithmetic-mjs",
      source: arithmetic.clone(),
      options: module,
    },
    Workload {
      name: "arithmetic-ts",
      source: arithmetic,
      options: typescript,
    },
    Workload {
      name: "asi-js",
      source: arithmetic_asi,
      options: javascript,
    },
    Workload {
      name: "escaped-js",
      source: concat!(r"var \u0061 = \u0062 + c;", "\n").repeat(20_000),
      options: javascript,
    },
    // 原文字符串走 `scan_string` 的字节循环并零拷贝借用源码；含转义的字符串还要校验
    // 转义并按区间解码进字符串池。
    //
    // 引入时的 CI 基准（`2bdc60c` 对比 `03f6926`，run 45977638148）：本场景解析 10.05 ms、
    // 编码 1.39 ms、Arena 28446592 B；19 个原有场景解析 −2.36%、编码 +0.36%，Arena 不变。
    // 总 Ir 约 +6.2%，基线不含本场景，上涨应主要来自新增场景，CI 未提供分场景 Ir 佐证。
    Workload {
      name: "strings-js",
      source: concat!(
        r"var a = 'plain ascii text', b = '中文字符串', c = 'x\ny\u{41}z\x42 tail';",
        "\n"
      )
      .repeat(20_000),
      options: javascript,
    },
    Workload {
      name: "interface-ts",
      source: "interface I { a: string; b: number; c: boolean }\n".repeat(10_000),
      options: typescript,
    },
    Workload {
      name: "functions-js",
      source: functions.clone(),
      options: javascript,
    },
    Workload {
      name: "asi-return-js",
      source: functions_asi,
      options: javascript,
    },
    Workload {
      name: "functions-mjs",
      source: functions.clone(),
      options: module,
    },
    Workload {
      name: "functions-ts",
      source: functions,
      options: typescript,
    },
    Workload {
      name: "members-js",
      source: "var a = b.c[d](e, f.g);\n".repeat(20_000),
      options: javascript,
    },
    Workload {
      name: "params-mjs",
      source: many_parameters,
      options: module,
    },
    Workload {
      name: "exprstmt-js",
      source: "a.b(c + d);\n".repeat(20_000),
      options: javascript,
    },
    Workload {
      name: "blocks-js",
      source: "{ f(a); { g(b) } ; }\n".repeat(20_000),
      options: javascript,
    },
    Workload {
      name: "control-js",
      source: "if (a) { while (b) { if (c) break; d(); } } else throw e;\ndo f(); while (g)\n"
        .repeat(10_000),
      options: javascript,
    },
    Workload {
      name: "assign-js",
      source: "a = b ? c : d, e.f += g;\n".repeat(20_000),
      options: javascript,
    },
    Workload {
      // 十进制整数、小数、指数、十六进制与数字分隔符；含分隔符时取值需先去掉 `_`。
      name: "numbers-js",
      source: "var a = 12345 + 3.14159 + 6.02e23 + 0xFF_FF + 1_000_000 + .5;\n".repeat(20_000),
      options: javascript,
    },
    // JavaScript 模式记录声明名，并在含词法声明的块和函数体结束时查重；块内的 var 名上传到
    // 函数体后再查一次。TypeScript 不记录，用同一输入对照。
    //
    // 引入时的 CI 基准（`399950a` 对比 `079780f`，run 45982253288 两次运行，Ir 一致、耗时
    // 相差 1–4 个百分点，下同取重跑）：lexical-js 解析 8.81 ms、lexical-ts 8.66 ms，编码均
    // 1.09 ms，Arena 30678848 B。总 Ir 解析 +16.90%、编码 +13.52%，基线不含这两个场景且
    // functions-* 输入已变，CI 未提供分场景 Ir 佐证。functions-* 改用不同函数名后源码变长，
    // Arena 按源码长度预留而 +13.04%；不记录声明名的 functions-ts 解析 +7.89%，可视为输入
    // 变化的份额，functions-js +17.55%、functions-mjs +26.64%（Module 顶层 2 万个词法名排序
    // 查重）。输入不变的 asi-return-js +10.61%，是 Script 中每个函数名和参数各记一项的开销。
    // 其余场景解析在 ±4% 内。待查：编码逻辑未变，members-js、relational-*、escaped-js 编码
    // 却两次都 +45%～+55%，exprstmt-js、blocks-js、assign-js 约 +21%～+27%，疑为代码布局变化。
    Workload {
      name: "lexical-js",
      source: lexical.clone(),
      options: javascript,
    },
    Workload {
      name: "lexical-ts",
      source: lexical,
      options: typescript,
    },
    Workload {
      name: "labels-js",
      source: labels.clone(),
      options: javascript,
    },
    Workload {
      name: "labels-ts",
      source: labels,
      options: typescript,
    },
    Workload {
      name: "switch-js",
      source: switches.clone(),
      options: javascript,
    },
    Workload {
      name: "switch-ts",
      source: switches,
      options: typescript,
    },
    Workload {
      name: "relational-js",
      source: relational.clone(),
      options: javascript,
    },
    Workload {
      name: "relational-ts",
      source: relational,
      options: typescript,
    },
  ]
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
      Mode::OnceParse | Mode::OnceWire | Mode::OnceNoop => unreachable!(),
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

  let workloads = build_workloads();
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
    Mode::Human | Mode::Tsv => run_sampled(&workloads, &config),
  }
  ExitCode::SUCCESS
}
