//! 在固定输入上测量解析与 wire 编码耗时，用于修改热路径前后的对比。
//!
//! 运行：`cargo run --release --locked -p unos --example bench_parse`
//!
//! 每个输入预热 5 次、采样 30 次，输出中位数；每次解析都使用新的 arena。
//! `arena` 列是解析一次之后 `Bump::allocated_bytes()` 的值。
//! 前后对比时用同一台机器交替运行两个版本，取多次运行中位数的中位数。

use bumpalo::Bump;
use std::hint::black_box;
use std::time::{Duration, Instant};
use unos_parser::{Language, ParseOptions, SourceType, parse_with_options};

const WARMUPS: usize = 5;
const SAMPLES: usize = 30;

struct Workload {
  name: &'static str,
  source: String,
  options: ParseOptions,
}

fn measure(mut run: impl FnMut()) -> Duration {
  for _ in 0..WARMUPS {
    run();
  }
  let mut samples: Vec<Duration> = (0..SAMPLES)
    .map(|_| {
      let start = Instant::now();
      run();
      start.elapsed()
    })
    .collect();
  samples.sort_unstable();
  samples[SAMPLES / 2]
}

fn millis(duration: Duration) -> f64 {
  duration.as_secs_f64() * 1_000.0
}

fn main() {
  if cfg!(debug_assertions) {
    eprintln!("warning: run this benchmark with --release");
  }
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
  // Module 是严格模式代码，会对每个函数检查参数重名；Script 不检查，用作对照。
  let functions = "function f(a, b, c) { return a; }\n".repeat(20_000);
  let parameters: Vec<String> = (0..20_000).map(|i| format!("p{i}")).collect();
  let many_parameters = format!("function f({}) {{ return p0; }}\n", parameters.join(", "));
  // TypeScript 中每个 `<`、`<<` 都要经类型实参前瞻；与同一输入的 JavaScript 对照。
  let relational = "a = i < n ? x << 2 : y >>> 1, b >= c;\n".repeat(20_000);
  let workloads = [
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
      name: "relational-js",
      source: relational.clone(),
      options: javascript,
    },
    Workload {
      name: "relational-ts",
      source: relational,
      options: typescript,
    },
  ];

  for workload in &workloads {
    let parse = measure(|| {
      let arena = Bump::new();
      let ast = parse_with_options(black_box(&workload.source), &arena, workload.options)
        .expect("benchmark input parses");
      black_box(&ast);
    });
    let arena = Bump::new();
    let ast = parse_with_options(&workload.source, &arena, workload.options)
      .expect("benchmark input parses");
    let wire = measure(|| {
      black_box(ast.to_wire_bytes().expect("benchmark AST encodes"));
    });
    println!(
      "{:<14} parse {:>8.3} ms  wire {:>7.3} ms  arena {:>9} B",
      workload.name,
      millis(parse),
      millis(wire),
      arena.allocated_bytes()
    );
  }
}
