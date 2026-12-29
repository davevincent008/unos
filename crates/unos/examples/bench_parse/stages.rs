//! 对预先生成的树或从源码开始，执行同一项工作：语义阶段或遍历。返回值供基准消费。
use std::hint::black_box;
use unos_parser::{
  ast::{NodeData, NodeId},
  semantic::{self, AnalyzeOptions, SymbolIndex},
  syntax::Parsed,
  traverse::{Action, Context, Visitor, traverse},
};

#[derive(Clone, Copy, Debug)]
pub enum Pass {
  Check,
  Analyze,
  AnalyzeChecked,
  /// 建模后再建立反向索引。与 `Analyze` 的差值是索引的成本。
  AnalyzeIndexed,
  /// 进入与离开每个节点，只计数。
  Traverse,
}

/// 进入的标识符与离开的节点各计一个数，两个回调都不会被优化掉。
#[derive(Default)]
struct Count {
  identifiers: usize,
  exits: usize,
}

impl Visitor for Count {
  #[inline]
  fn enter(&mut self, _: NodeId, data: NodeData, _: &Context<'_, '_, '_>) -> Action {
    self.identifiers += usize::from(matches!(data, NodeData::Identifier { .. }));
    Action::Proceed
  }

  #[inline]
  fn exit(&mut self, _: NodeId, _: NodeData, _: &Context<'_, '_, '_>) {
    self.exits += 1;
  }
}

impl Pass {
  pub const ALL: [Self; 5] = [
    Self::Check,
    Self::Analyze,
    Self::AnalyzeChecked,
    Self::AnalyzeIndexed,
    Self::Traverse,
  ];

  pub fn name(self) -> &'static str {
    match self {
      Self::Check => "check",
      Self::Analyze => "analyze",
      Self::AnalyzeChecked => "analyze_checked",
      Self::AnalyzeIndexed => "analyze+index",
      Self::Traverse => "traverse",
    }
  }
  /// 结果为模型保留容量。仅检查与遍历的暂存内存在调用结束时释放。
  ///
  /// # Panics
  /// 固定 workload 产生作用域诊断时中止测量。
  pub fn run(self, tree: &Parsed<'_, '_>) -> usize {
    match self {
      Self::Check => {
        semantic::check(black_box(tree)).expect("benchmark passes scope checks");
        0
      }
      Self::Traverse => {
        let ast = black_box(tree).ast();
        let mut count = Count::default();
        traverse(ast, ast.root(), &mut count);
        black_box(&count);
        0
      }
      Self::Analyze | Self::AnalyzeChecked | Self::AnalyzeIndexed => {
        let model = semantic::analyze(
          black_box(tree),
          AnalyzeOptions::default().with_check(matches!(self, Self::AnalyzeChecked)),
        )
        .expect("benchmark builds model");
        if matches!(self, Self::AnalyzeIndexed) {
          black_box(&SymbolIndex::new(black_box(&model)));
        }
        black_box(&model).capacity_bytes()
      }
    }
  }
}
