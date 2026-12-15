//! 对预先生成的树或从源码开始，执行同一项语义工作。返回值供基准消费。
use std::hint::black_box;
use unos_parser::{
  semantic::{self, AnalyzeOptions, SymbolIndex},
  syntax::Parsed,
};

#[derive(Clone, Copy, Debug)]
pub enum Pass {
  Check,
  Analyze,
  AnalyzeChecked,
  /// 建模后再建立反向索引。与 `Analyze` 的差值是索引的成本。
  AnalyzeIndexed,
}

impl Pass {
  pub const ALL: [Self; 4] = [
    Self::Check,
    Self::Analyze,
    Self::AnalyzeChecked,
    Self::AnalyzeIndexed,
  ];

  pub fn name(self) -> &'static str {
    match self {
      Self::Check => "check",
      Self::Analyze => "analyze",
      Self::AnalyzeChecked => "analyze_checked",
      Self::AnalyzeIndexed => "analyze+index",
    }
  }
  /// 结果为模型保留容量。仅检查的暂存内存在调用结束时释放。
  ///
  /// # Panics
  /// 固定 workload 产生作用域诊断时中止测量。
  pub fn run(self, tree: &Parsed<'_, '_>) -> usize {
    match self {
      Self::Check => {
        semantic::check(black_box(tree)).expect("benchmark passes scope checks");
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
