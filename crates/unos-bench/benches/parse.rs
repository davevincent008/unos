//! CodSpeed 基准：保留历史 parse（带作用域检查）与 wire 序列，分项测量纯语法及语义阶段。
//!
//! CI 中由 `.github/workflows/codspeed.yml` 以 simulation 模式（Valgrind 指令计数）运行；
//! 本地 `cargo bench -p unos-bench` 走 divan 的 wall-clock 模式，只作参考。

use bumpalo::Bump;
use divan::{Bencher, black_box};
use std::sync::OnceLock;
use unos_bench_workloads::{Workload, build_workloads, stages::Pass};
use unos_parser::parse_with_options;
use unos_parser::syntax;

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

#[divan::bench(args = names())]
fn syntax_only(bencher: Bencher, name: &str) {
  let w = find(name);
  bencher.bench(|| {
    let arena = Bump::new();
    let tree = syntax::parse(black_box(&w.source), &arena, w.options).unwrap();
    black_box(tree.ast().node_count())
  });
}

// 预建 AST 的单阶段与从源码开始的端到端测量共享业务入口。
fn semantic_stage(bencher: Bencher, name: &str, pass: Pass, from_source: bool) {
  let w = find(name);
  if from_source {
    bencher.bench(|| {
      let arena = Bump::new();
      let tree = syntax::parse(black_box(&w.source), &arena, w.options).unwrap();
      pass.run(&tree)
    });
  } else {
    let arena = Bump::new();
    let tree = syntax::parse(&w.source, &arena, w.options).unwrap();
    bencher.bench_local(|| pass.run(&tree));
  }
}

macro_rules! stage_benches {
  ($(($single:ident, $combined:ident, $pass:ident)),* $(,)?) => {$(
    #[divan::bench(args = names())]
    fn $single(bencher: Bencher, name: &str) { semantic_stage(bencher,name,Pass::$pass,false); }

    #[divan::bench(args = names())]
    fn $combined(bencher: Bencher, name: &str) { semantic_stage(bencher,name,Pass::$pass,true); }
  )*};
}
stage_benches!(
  (scope_check, syntax_check, Check),
  (analyze, syntax_analyze, Analyze),
  (analyze_checked, syntax_analyze_checked, AnalyzeChecked)
);
