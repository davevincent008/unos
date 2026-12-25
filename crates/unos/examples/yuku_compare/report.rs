//! `yuku_compare` 的 Markdown 报告。

use super::{Endpoint, YUKU_COMMIT};
use std::fmt::Write as _;

/// 无法对齐的差异，随每份报告一起输出。
pub const CAVEATS: &str = "\
- TypeScript 中，Yuku 的检查还报重复声明；unos 按 tsc 的分类把它当作普通诊断，不报。所以 TypeScript \
场景中带“检查”的终点 Yuku 做得更多，“模型”最接近。
- JavaScript 的部分早期错误（如严格模式保留名）unos 在解析时报，Yuku 在检查时报；“语法树”与“模型”两个终点 \
unos 做得更多，带“检查”的终点最接近。
- 模型内容不同：Yuku 含每个绑定的声明与引用列表，unos 要另建 `SymbolIndex`，这里没有计入。
- 内存是两边保留的容量，含预留而未写入的部分。Yuku 按源码长度预留得更多，模型也放进这块余量，所以各终点\
的内存相同；这一比值主要反映预留策略，不是实际写入量。
- 编译器与 SIMD 用法不同，Ir 之比不等于耗时之比。
";

/// 两侧的同一种数据。
#[derive(Clone, Copy, Debug)]
pub struct Pair<T> {
  pub unos: T,
  pub yuku: T,
}

#[derive(Clone, Copy, Debug)]
pub struct Sample {
  pub ir: u64,
  /// 语法树与模型保留的字节数。
  pub bytes: u64,
}

pub type Row = Pair<Sample>;

pub struct Report {
  pub unos: String,
  pub rustc: String,
  pub zig: String,
  pub names: Vec<&'static str>,
  /// 按终点、场景的顺序排列。
  pub rows: Vec<Row>,
  /// 与 `rows` 一一对应的耗时（纳秒），只在 `--timing` 时存在。
  pub times: Option<Vec<Pair<u128>>>,
}

impl Endpoint {
  const fn title(self) -> &'static str {
    match self {
      Self::Ast => "语法树",
      Self::Check => "检查",
      Self::Model => "模型",
      Self::CheckModel => "检查 + 模型",
    }
  }
}

#[expect(clippy::cast_precision_loss, reason = "只用于显示两位小数的比值")]
fn ratio(pair: Pair<u128>) -> f64 {
  pair.unos as f64 / pair.yuku as f64
}

#[expect(clippy::cast_precision_loss, reason = "场景数很少")]
fn geomean(ratios: &[f64]) -> f64 {
  (ratios.iter().map(|r| r.ln()).sum::<f64>() / ratios.len() as f64).exp()
}

#[expect(clippy::cast_precision_loss, reason = "只用于显示")]
fn scaled(value: u128, unit: f64) -> f64 {
  value as f64 / unit
}

impl Report {
  pub fn render(&self) -> String {
    let mut out = String::new();
    let _ = writeln!(
      out,
      "## 与 Yuku 的原生对比\n\n\
       - unos `{}`，{}\n- Yuku `{}`，Zig {}\n\n\
       每个终点从源码开始累计。比值为 unos ÷ Yuku，小于 1 表示 unos 更少。",
      self.unos,
      self.rustc,
      &YUKU_COMMIT[..8],
      self.zig
    );
    for (index, endpoint) in Endpoint::ALL.into_iter().enumerate() {
      let range = index * self.names.len()..(index + 1) * self.names.len();
      let _ = write!(
        out,
        "\n### {}\n\n\
         | 场景 | unos Ir | Yuku Ir | 比值 | unos 内存（KiB） | Yuku 内存（KiB） | 比值 |\n\
         |---|---:|---:|---:|---:|---:|---:|\n",
        endpoint.title()
      );
      let (mut ir_ratios, mut byte_ratios) = (Vec::new(), Vec::new());
      for (name, row) in self.names.iter().zip(&self.rows[range]) {
        let ir = Pair {
          unos: u128::from(row.unos.ir),
          yuku: u128::from(row.yuku.ir),
        };
        let bytes = Pair {
          unos: u128::from(row.unos.bytes),
          yuku: u128::from(row.yuku.bytes),
        };
        ir_ratios.push(ratio(ir));
        byte_ratios.push(ratio(bytes));
        let _ = writeln!(
          out,
          "| `{name}` | {} | {} | {:.2} | {:.0} | {:.0} | {:.2} |",
          ir.unos,
          ir.yuku,
          ratio(ir),
          scaled(bytes.unos, 1024.0),
          scaled(bytes.yuku, 1024.0),
          ratio(bytes)
        );
      }
      let _ = writeln!(
        out,
        "| 几何平均 | | | {:.2} | | | {:.2} |",
        geomean(&ir_ratios),
        geomean(&byte_ratios)
      );
    }
    if let Some(times) = &self.times {
      self.render_times(&mut out, times);
    }
    let _ = write!(out, "\n### 无法对齐的差异\n\n{CAVEATS}");
    out
  }

  fn render_times(&self, out: &mut String, times: &[Pair<u128>]) {
    out.push_str(
      "\n### 耗时（本机交替采样的中位数，只作参考）\n\n\
       | 终点 | 场景 | unos（ms） | Yuku（ms） | 比值 |\n|---|---|---:|---:|---:|\n",
    );
    for (endpoint, group) in Endpoint::ALL
      .into_iter()
      .zip(times.chunks(self.names.len()))
    {
      for (name, &time) in self.names.iter().zip(group) {
        let _ = writeln!(
          out,
          "| {} | `{name}` | {:.3} | {:.3} | {:.2} |",
          endpoint.title(),
          scaled(time.unos, 1e6),
          scaled(time.yuku, 1e6),
          ratio(time)
        );
      }
      let ratios: Vec<f64> = group.iter().map(|&time| ratio(time)).collect();
      let _ = writeln!(
        out,
        "| {} | 几何平均 | | | {:.2} |",
        endpoint.title(),
        geomean(&ratios)
      );
    }
  }
}
