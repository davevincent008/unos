//! CodSpeed 基准：保留历史 parse（带作用域检查）与 wire 序列，分项测量纯语法、语义阶段、遍历与
//! 错误恢复。
//!
//! CI 中由 `.github/workflows/codspeed.yml` 以 simulation 模式（Valgrind 指令计数）运行；
//! 本地 `cargo bench -p unos-bench` 走 divan 的 wall-clock 模式，只作参考。

use bumpalo::Bump;
use divan::{Bencher, black_box};
use std::sync::OnceLock;
use unos_bench_workloads::{Workload, build_workloads, stages::Pass};
use unos_parser::ast::{NodeData, NodeId};
use unos_parser::syntax;
use unos_parser::traverse::{Action, ContextMut, VisitorMut};
use unos_parser::{CommentMode, parse_with_options};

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

/// 没有词法声明等语法、`semantic::check` 不遍历语法树就返回的 JavaScript 场景（判断见 `unos_parser`
/// 的 `needs_scope_check`）。只有几十条指令，二进制布局一变，模拟耗时就波动 10% 以上。
///
/// 逐个列出而不是解析后判断：CodSpeed 为每个场景单独启动进程，每次都会重新求 `args`。新增的场景默认
/// 参与测量；场景内容改变后须重新核对。
const WITHOUT_SCOPE_RULES: [&str; 24] = [
  "arithmetic-js",
  "arithmetic-mjs",
  "arrows-js",
  "asi-js",
  "asi-return-js",
  "assign-js",
  "blocks-js",
  "comments-js",
  "control-js",
  "escaped-js",
  "exprstmt-js",
  "functions-js",
  "labels-js",
  "long-literals-js",
  "members-js",
  "new-this-js",
  "numbers-js",
  "optional-chains-js",
  "regexp-js",
  "relational-js",
  "strings-js",
  "surrogates-js",
  "templates-js",
  "with-js",
];

/// 会遍历语法树的场景，用于单独测量作用域检查。TypeScript 的语法类诊断已由语法入口处理，也直接返回。
fn scope_check_names() -> impl Iterator<Item = &'static str> {
  workloads()
    .iter()
    .filter(|workload| {
      !workload.options.language.is_typescript() && !WITHOUT_SCOPE_RULES.contains(&workload.name)
    })
    .map(|workload| workload.name)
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

/// 注释密集的场景与真实代码，用于测量收集、附着注释与保留 token 的开销。
const OPTIONAL_OUTPUTS: [&str; 7] = [
  "comments-js",
  "three-webgl-renderer-mjs",
  "react-dom-development-js",
  "pdfjs-mjs",
  "typescript-checker-ts",
  "zod-schemas-ts",
  "excalidraw-app-tsx",
];

/// 同 [`parse`]，另外收集注释。
#[divan::bench(args = OPTIONAL_OUTPUTS)]
fn collect_comments(bencher: Bencher, name: &str) {
  with_comments(bencher, name, CommentMode::Collect);
}

/// 同 [`collect_comments`]，另外把注释附到节点上。
#[divan::bench(args = OPTIONAL_OUTPUTS)]
fn attach_comments(bencher: Bencher, name: &str) {
  with_comments(bencher, name, CommentMode::Attach);
}

/// 同 [`parse`]，另外保留全部 token。
#[divan::bench(args = OPTIONAL_OUTPUTS)]
fn keep_tokens(bencher: Bencher, name: &str) {
  let workload = find(name);
  let options = workload.options.with_tokens(true);
  bencher.bench(|| {
    let arena = Bump::new();
    let ast = parse_with_options(black_box(&workload.source), &arena, options)
      .expect("benchmark input parses");
    black_box(ast.tokens().len())
  });
}

fn with_comments(bencher: Bencher, name: &str, mode: CommentMode) {
  let workload = find(name);
  let options = workload.options.with_comments(mode);
  bencher.bench(|| {
    let arena = Bump::new();
    let ast = parse_with_options(black_box(&workload.source), &arena, options)
      .expect("benchmark input parses");
    black_box(ast.comments().len())
  });
}

/// 真实代码每隔 50 条语句多出一个 `)`，出错后继续解析：照常解析到首个错误，再带恢复地从头解析。
#[divan::bench(args = ["react-dom-development-js", "typescript-checker-ts"])]
fn recover(bencher: Bencher, name: &str) {
  let workload = find(name);
  let mut source = String::with_capacity(workload.source.len() * 2);
  let mut statements = 0;
  for line in workload.source.lines() {
    source.push_str(line);
    if line.ends_with(';') {
      statements += 1;
      if statements % 50 == 0 {
        source.push(')');
      }
    }
    source.push('\n');
  }
  bencher.bench(|| {
    let arena = Bump::new();
    let recovered = syntax::parse_recovering(black_box(&source), &arena, workload.options);
    black_box((
      recovered.diagnostics.len(),
      recovered.parsed.ast().node_count(),
    ))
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

/// 同 [`wire`]，另外编码保留的 token。
#[divan::bench(args = OPTIONAL_OUTPUTS)]
fn wire_tokens(bencher: Bencher, name: &str) {
  let workload = find(name);
  let options = workload.options.with_tokens(true);
  let arena = Bump::new();
  let ast = parse_with_options(&workload.source, &arena, options).expect("benchmark input parses");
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
fn stage(bencher: Bencher, name: &str, pass: Pass, from_source: bool) {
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
  ($(($single:ident($names:ident), $combined:ident, $pass:ident)),* $(,)?) => {$(
    #[divan::bench(args = $names())]
    fn $single(bencher: Bencher, name: &str) { stage(bencher,name,Pass::$pass,false); }

    #[divan::bench(args = names())]
    fn $combined(bencher: Bencher, name: &str) { stage(bencher,name,Pass::$pass,true); }
  )*};
}
stage_benches!(
  (scope_check(scope_check_names), syntax_check, Check),
  (analyze(names), syntax_analyze, Analyze),
  (
    analyze_checked(names),
    syntax_analyze_checked,
    AnalyzeChecked
  )
);

/// 在预建的语法树上进入与离开每个节点。
#[divan::bench(args = names())]
fn traverse(bencher: Bencher, name: &str) {
  stage(bencher, name, Pass::Traverse, false);
}

/// 同 [`traverse`]，但用可以修改语法树的遍历，不做修改。
#[divan::bench(args = names())]
fn traverse_mut(bencher: Bencher, name: &str) {
  /// 进入的标识符与离开的节点各计一个数。
  #[derive(Default)]
  struct Count {
    identifiers: usize,
    exits: usize,
  }
  impl VisitorMut for Count {
    #[inline]
    fn enter(&mut self, _: NodeId, data: NodeData, _: &mut ContextMut<'_, '_, '_>) -> Action {
      self.identifiers += usize::from(matches!(data, NodeData::Identifier { .. }));
      Action::Proceed
    }

    #[inline]
    fn exit(&mut self, _: NodeId, _: NodeData, _: &mut ContextMut<'_, '_, '_>) {
      self.exits += 1;
    }
  }

  let w = find(name);
  let arena = Bump::new();
  let mut ast = parse_with_options(&w.source, &arena, w.options).expect("benchmark input parses");
  let root = ast.root();
  bencher.bench_local(|| {
    let mut count = Count::default();
    unos_parser::traverse::traverse_mut(black_box(&mut ast), root, &mut count);
    black_box(count.identifiers + count.exits)
  });
}
