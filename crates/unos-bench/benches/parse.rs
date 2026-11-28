//! CodSpeed 基准：每个 workload 分别测纯解析与纯 wire 编码，口径与 `bench_parse` 的
//! Callgrind 门控函数一致。
//!
//! CI 中由 `.github/workflows/codspeed.yml` 以 simulation 模式（Valgrind 指令计数）运行；
//! 本地 `cargo bench -p unos-bench` 走 divan 的 wall-clock 模式，只作参考。

use bumpalo::Bump;
use divan::{Bencher, black_box};
use std::sync::OnceLock;
use unos_parser::parse_with_options;
use workloads::{Workload, build_workloads};

#[path = "../../unos/examples/bench_parse/workloads.rs"]
mod workloads;

fn main() {
  divan::main();
}

fn workloads() -> &'static [Workload] {
  static WORKLOADS: OnceLock<Vec<Workload>> = OnceLock::new();
  WORKLOADS.get_or_init(build_workloads)
}

fn names() -> impl Iterator<Item = &'static str> {
  workloads().iter().map(|workload| workload.name)
}

fn find(name: &str) -> &'static Workload {
  workloads()
    .iter()
    .find(|workload| workload.name == name)
    .expect("benchmark workload exists")
}

/// 每次迭代新建 `Bump`，计入 Arena 分配与解析。
#[divan::bench(args = names())]
fn parse(bencher: Bencher, name: &str) {
  let workload = find(name);
  bencher.bench(|| {
    let arena = Bump::new();
    let ast = parse_with_options(black_box(&workload.source), &arena, workload.options)
      .expect("benchmark input parses");
    black_box(ast.node_count())
  });
}

/// 解析一次后只测 wire 编码。
#[divan::bench(args = names())]
fn wire(bencher: Bencher, name: &str) {
  let workload = find(name);
  let arena = Bump::new();
  let ast =
    parse_with_options(&workload.source, &arena, workload.options).expect("benchmark input parses");
  bencher.bench_local(|| {
    black_box(&ast)
      .to_wire_bytes()
      .expect("benchmark AST encodes")
  });
}
