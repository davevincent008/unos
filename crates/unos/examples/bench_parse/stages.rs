//! 对预先生成的树或从源码开始，执行同一项语义工作。返回值供基准消费。
use std::hint::black_box;
use unos_parser::{
  semantic::{self, AnalyzeOptions},
  syntax::Parsed,
};

#[derive(Clone, Copy, Debug)]
pub enum Pass {
  Check,
  Analyze,
  AnalyzeChecked,
}

impl Pass {
  pub const ALL: [Self; 3] = [Self::Check, Self::Analyze, Self::AnalyzeChecked];

  pub fn name(self) -> &'static str {
    match self {
      Self::Check => "check",
      Self::Analyze => "analyze",
      Self::AnalyzeChecked => "analyze_checked",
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
      Self::Analyze | Self::AnalyzeChecked => {
        let model = semantic::analyze(
          black_box(tree),
          AnalyzeOptions {
            check: matches!(self, Self::AnalyzeChecked),
          },
        )
        .expect("benchmark builds model");
        black_box(&model).capacity_bytes()
      }
    }
  }
}
