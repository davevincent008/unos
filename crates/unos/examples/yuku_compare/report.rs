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
- 编码与生成 ESTree 的分工不同：Yuku 编码时把位置换算成 UTF-16，unos 写 UTF-8 偏移，到生成对象时才换算；\
纯 ASCII 源码不需要换算。两项应看合计。
- 预热期的每次生成取自第 10～30 次，含 V8 的编译与摊到每次的 GC：两者都随取样区间变化，小输入主要是编译；\
重复采集也会相差，实测最多约一成。`typescript-checker-ts` 还取决于 V8 是否及时改为把节点直接分配到老生代：没有改的话，新生代要反复回收，\
同一份代码只换语句次序，也可能相差三成以上。
- 首次生成重复采集相差不到 0.04%。
- 机器码用来比较代码本身的快慢：预热之后生成几次，舍去发生 GC 的，其余扣除优化编译与延迟的内存清扫，取最少的\
一次。节点一律分配在新生代，不含 V8 改为分配到老生代后多执行的写屏障。预热次数加倍，结果变化不到 1%。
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
  /// 语法树与模型保留的字节数；编码终点是输出的字节数。
  pub bytes: u64,
}

pub type Row = Pair<Sample>;

/// 在 JavaScript 中生成 ESTree 对象的 Ir。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JsSample {
  /// 首次生成，含 JIT 预热。
  pub first: u64,
  /// 预热期的每次生成，含编译。
  pub warming: u64,
  /// 预热之后的每次生成，不含编译与 GC 的影响，见 `js::machine_ir`。
  pub machine: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct JsRow {
  /// ESTree 节点数，两边相同。
  pub nodes: u64,
  pub irs: Pair<JsSample>,
}

/// 生成 ESTree 对象的耗时（纳秒）。
#[derive(Clone, Copy, Debug)]
pub struct JsTime {
  pub first: Pair<u128>,
  pub warming: Pair<u128>,
}

pub struct Report {
  pub unos: String,
  pub rustc: String,
  pub zig: String,
  pub node: String,
  pub names: Vec<&'static str>,
  /// 按终点、场景的顺序排列。
  pub rows: Vec<Row>,
  /// 与 `rows` 一一对应的耗时（纳秒），只在 `--timing` 时存在。
  pub times: Option<Vec<Pair<u128>>>,
  /// 按场景排列。
  pub js: Vec<JsRow>,
  pub js_times: Option<Vec<JsTime>>,
}

impl Endpoint {
  const fn title(self) -> &'static str {
    match self {
      Self::Ast => "语法树",
      Self::Check => "检查",
      Self::Model => "模型",
      Self::CheckModel => "检查 + 模型",
      Self::Encode => "编码",
    }
  }

  /// 字节数一列的含义。
  const fn bytes_title(self) -> &'static str {
    match self {
      Self::Encode => "输出",
      _ => "内存",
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
      "## 与 Yuku 的对比\n\n\
       - unos `{}`，{}\n- Yuku `{}`，Zig {}\n- Node.js {}\n\n\
       比值为 unos ÷ Yuku，小于 1 表示 unos 更少。语法树、检查、模型从源码开始累计；编码与生成 \
       ESTree 只计自身。",
      self.unos,
      self.rustc,
      &YUKU_COMMIT[..8],
      self.zig,
      self.node
    );
    for (index, endpoint) in Endpoint::ALL.into_iter().enumerate() {
      let range = index * self.names.len()..(index + 1) * self.names.len();
      let _ = write!(
        out,
        "\n### {}\n\n\
         | 场景 | unos Ir | Yuku Ir | 比值 | unos {bytes}（KiB） | Yuku {bytes}（KiB） | 比值 |\n\
         |---|---:|---:|---:|---:|---:|---:|\n",
        endpoint.title(),
        bytes = endpoint.bytes_title()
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
    self.render_js(&mut out);
    if let Some(times) = &self.times {
      self.render_times(&mut out, times);
    }
    if let Some(times) = &self.js_times {
      self.render_js_times(&mut out, times);
    }
    let _ = write!(out, "\n### 无法对齐的差异\n\n{CAVEATS}");
    out
  }

  fn render_js(&self, out: &mut String) {
    let encode = Endpoint::ALL
      .iter()
      .position(|&endpoint| endpoint == Endpoint::Encode)
      .expect("编码是一个终点");
    let encoded = &self.rows[encode * self.names.len()..][..self.names.len()];
    let map = |get: fn(JsSample) -> u64| -> Vec<Pair<u128>> {
      let get = |sample| u128::from(get(sample));
      let rows = self.js.iter();
      rows
        .map(|row| Pair {
          unos: get(row.irs.unos),
          yuku: get(row.irs.yuku),
        })
        .collect()
    };
    let first = map(|sample| sample.first);
    let total: Vec<_> = first
      .iter()
      .zip(encoded)
      .map(|(first, encoded)| Pair {
        unos: first.unos + u128::from(encoded.unos.ir),
        yuku: first.yuku + u128::from(encoded.yuku.ir),
      })
      .collect();
    for (title, rows) in [
      ("生成 ESTree：首次（含 JIT 预热）", first),
      ("生成 ESTree：预热期每次", map(|sample| sample.warming)),
      ("生成 ESTree：机器码每次", map(|sample| sample.machine)),
      ("编码 + 首次生成 ESTree", total),
    ] {
      let _ = write!(
        out,
        "\n### {title}\n\n\
         | 场景 | 节点 | unos Ir | Yuku Ir | 比值 |\n\
         |---|---:|---:|---:|---:|\n",
      );
      for ((name, js), &ir) in self.names.iter().zip(&self.js).zip(&rows) {
        let _ = writeln!(
          out,
          "| `{name}` | {} | {} | {} | {:.2} |",
          js.nodes,
          ir.unos,
          ir.yuku,
          ratio(ir)
        );
      }
      let ratios: Vec<f64> = rows.iter().map(|&ir| ratio(ir)).collect();
      let _ = writeln!(out, "| 几何平均 | | | | {:.2} |", geomean(&ratios));
    }
  }

  fn render_js_times(&self, out: &mut String, times: &[JsTime]) {
    for (title, get) in [
      (
        "首次生成 ESTree",
        (|time| time.first) as fn(&JsTime) -> Pair<u128>,
      ),
      ("预热期每次生成 ESTree", |time| time.warming),
    ] {
      let times: Vec<_> = times.iter().map(get).collect();
      self.render_time_group(out, title, &times);
    }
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
      self.render_time_group(out, endpoint.title(), group);
    }
  }

  /// 耗时表中一个终点的全部行。
  fn render_time_group(&self, out: &mut String, title: &str, group: &[Pair<u128>]) {
    for (name, &time) in self.names.iter().zip(group) {
      let _ = writeln!(
        out,
        "| {title} | `{name}` | {:.3} | {:.3} | {:.2} |",
        scaled(time.unos, 1e6),
        scaled(time.yuku, 1e6),
        ratio(time)
      );
    }
    let ratios: Vec<f64> = group.iter().map(|&time| ratio(time)).collect();
    let _ = writeln!(out, "| {title} | 几何平均 | | | {:.2} |", geomean(&ratios));
  }
}
