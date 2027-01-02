//! `yuku_compare` 的 JS 部分：在 Node 中运行 `driver.mjs` 生成 ESTree 对象，由总 Ir 相减得到每次生成的 Ir。

use super::callgrind::{gated_callgrind, parse_callgrind_summary, parse_gated_ir, run_capture};
use super::report::{JsRow, JsSample, JsTime, Pair};
use super::{LANGUAGES, SOURCE_TYPES, alternate, encoded_path, name_of, parallel};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use unos_parser::ParseOptions;

const JS_DRIVER: &str = concat!(
  env!("CARGO_MANIFEST_DIR"),
  "/examples/yuku_compare/driver.mjs"
);
/// unos 生成 ESTree 的模块。
pub const JS_BUILDER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../js/estree.mjs");

/// 采集时的生成次数。0 次只含启动、加载模块与读文件；前两项之差是首次生成，后两项之差除以次数差是预热期的每次
/// 生成，其中含 JIT 编译。
pub const JS_ROUNDS: [u64; 4] = [0, 1, 10, 30];

/// 采集机器码时的生成次数。先预热，只采集之后的部分，再扣除 [`NOT_MACHINE_CODE`]。不能只把 [`JS_ROUNDS`] 换成
/// 更靠后的区间：小输入生成几百次后仍在编译。也不能在预热后关闭编译器：`build` 这类每次生成只调用一次的函数，
/// V8 可能只在循环中途换上优化后的代码，关闭后就不再进入它。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MachineRounds {
  pub warmups: u64,
  pub samples: u64,
}

impl MachineRounds {
  /// 大输入每次生成都要执行很多次同样的代码，预热得更快。
  pub const fn of(source_len: usize) -> Self {
    if source_len > 500_000 {
      Self {
        warmups: 12,
        samples: 2,
      }
    } else {
      Self {
        warmups: 30,
        samples: 3,
      }
    }
  }
}

/// 采集机器码时，`driver.mjs` 经由这个函数调用要测量的部分，预热在它之外。两次运行的预热过程不完全相同，不能
/// 用总数相减。
const MACHINE_GATE: &str = "node::contextify::ContextifyScript::RunInContext(*";
/// 机器码一项不计的部分：优化编译，以及 GC。两者何时发生取决于此前运行了多少次、分配了多少内存。
///
/// 编译只扣除执行阶段，约占 98%，依次是 TurboFan 与 Maglev。它可以在后台线程运行，不会触发 GC；整个编译
/// （`CompileOptimized`）的收尾要分配代码对象，可能触发 GC，那次 GC 就会扣除两遍。两者都是虚函数，不会因为内联而
/// 采集不到。
const NOT_MACHINE_CODE: [&str; 3] = [
  "v8::internal::compiler::PipelineCompilationJob::ExecuteJobImpl(",
  "v8::internal::maglev::MaglevCompilationJob::ExecuteJobImpl(",
  "v8::internal::Heap::PerformGarbageCollection(",
];

/// 采集机器码时的 V8 参数。
const MACHINE_FLAGS: [&str; 5] = [
  // 调用几千次才用 TurboFan 编译；降低次数，较少用到的函数也能在预热期间编译完。
  "--invocation-count-for-maglev=50",
  "--invocation-count-for-turbofan=200",
  // 新生代不随运行增长，也不在中途开始增量标记。
  "--no-incremental-marking",
  "--min-semi-space-size=64",
  "--max-semi-space-size=64",
];

/// 对比的一侧，参数格式见 `driver.mjs`。
pub struct JsSide<'a> {
  /// `driver.mjs` 中的名称，也是编码结果文件的扩展名。
  pub name: &'static str,
  pub module: &'a Path,
}

/// 一份输入。源码已写到 `path`，编码结果在它旁边，见 [`encoded_path`]。
pub struct Input {
  pub name: &'static str,
  pub path: PathBuf,
  pub options: ParseOptions,
  pub machine: MachineRounds,
}

/// 一侧生成的树，由 `driver.mjs` 的 `check` 输出。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tree {
  pub nodes: u64,
  /// 全部节点的全部字段的校验值。
  pub checksum: i64,
}

pub fn parse_tree(stdout: &str) -> Result<Tree, String> {
  let parsed = stdout
    .trim()
    .split_once('\t')
    .and_then(|(nodes, checksum)| {
      Some(Tree {
        nodes: nodes.parse().ok()?,
        checksum: checksum.parse().ok()?,
      })
    });
  parsed.ok_or_else(|| format!("无法识别 driver.mjs 的输出 {stdout:?}"))
}

impl JsSide<'_> {
  fn driver_args(&self, command: &mut Command, input: &Input, rounds: &str) -> Result<(), String> {
    command
      .args([JS_DRIVER, self.name])
      .arg(self.module)
      .arg(name_of(&LANGUAGES, &input.options.language)?)
      .arg(name_of(&SOURCE_TYPES, &input.options.source_type)?)
      .arg(encoded_path(&input.path, self.name))
      .arg(&input.path)
      .arg(rounds);
    Ok(())
  }

  fn tree(&self, input: &Input) -> Result<Tree, String> {
    let mut command = Command::new("node");
    self.driver_args(&mut command, input, "check")?;
    parse_tree(&run_capture(&mut command)?)
  }

  /// 在 Callgrind 下按 `run` 生成。从头生成时返回整个进程的 Ir，机器码返回全部样本的 Ir。
  fn callgrind(&self, input: &Input, run: Run, out: &Path) -> Result<u64, String> {
    let (mut command, flags) = match run {
      Run::Cold(_) => {
        let mut command = Command::new("valgrind");
        command
          .arg("--tool=callgrind")
          .arg(format!("--callgrind-out-file={}", out.display()));
        (command, [].as_slice())
      }
      Run::Machine => (gated_callgrind(MACHINE_GATE, out), MACHINE_FLAGS.as_slice()),
    };
    // JIT 会改写已执行过的代码，须让 Valgrind 检查。随机种子固定，编译与 GC 不放到别的线程，否则每次的
    // Ir 不同。
    command
      .arg("--smc-check=all-non-file")
      .args(["node", "--predictable", "--single-threaded"])
      .args(["--hash-seed=1", "--random-seed=1"])
      .args(flags);
    self.driver_args(&mut command, input, &run.rounds(input.machine))?;
    run_capture(&mut command)?;
    match run {
      Run::Cold(_) => parse_callgrind_summary(out),
      Run::Machine => {
        let total = parse_gated_ir(MACHINE_GATE, out)?;
        let content =
          fs::read_to_string(out).map_err(|err| format!("无法读取 {}：{err}", out.display()))?;
        let excluded = NOT_MACHINE_CODE.map(|callee| inclusive_ir(&content, callee));
        total
          .checked_sub(excluded.iter().sum())
          .filter(|&ir| ir > 0)
          .ok_or_else(|| format!("编译与 GC 的 Ir {excluded:?} 不小于总数 {total}"))
      }
    }
  }

  /// 按 Node 的默认设置运行，返回单次生成的耗时中位数。
  fn time(&self, input: &Input, rounds: u64) -> Result<u128, String> {
    let mut command = Command::new("node");
    self.driver_args(&mut command, input, &rounds.to_string())?;
    let stdout = run_capture(&mut command)?;
    stdout
      .parse()
      .map_err(|_| format!("无法识别 driver.mjs 的输出 {stdout:?}"))
  }
}

/// 各处调用 `callee` 的 Ir 之和，含它调用的函数。`callee` 是名称的开头，只能对应一个函数，它也不能调用自己。
pub fn inclusive_ir(callgrind: &str, callee: &str) -> u64 {
  // 名称只在第一次出现时写出，之后只有编号：`cfn=(12) name`、`cfn=(12)`。
  let mut id = None;
  let mut matches = false;
  let mut total = 0;
  for line in callgrind.lines() {
    if let Some(function) = line
      .strip_prefix("cfn=")
      .or_else(|| line.strip_prefix("fn="))
    {
      let (number, name) = function.split_once(' ').unwrap_or((function, ""));
      if name.starts_with(callee) {
        id = Some(number);
      }
      matches = line.starts_with("cfn=") && id == Some(number);
    } else if matches && !line.starts_with("calls=") {
      // `calls=` 的下一行是 `<位置> <Ir>`。
      let ir = line.rsplit(' ').next().and_then(|ir| ir.parse().ok());
      total += ir.unwrap_or(0);
      matches = false;
    }
  }
  total
}

/// 一次采集。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Run {
  /// 从头生成这么多次，含编译与 GC。
  Cold(u64),
  /// 预热之后生成，次数见 [`MachineRounds`]。
  Machine,
}

impl Run {
  /// 每份输入在每一侧要采集的全部项目，[`js_sample`] 按此次序接收结果。
  pub const ALL: [Self; 5] = [
    Self::Cold(JS_ROUNDS[0]),
    Self::Cold(JS_ROUNDS[1]),
    Self::Cold(JS_ROUNDS[2]),
    Self::Cold(JS_ROUNDS[3]),
    Self::Machine,
  ];

  /// `driver.mjs` 的次数参数。
  pub fn rounds(self, machine: MachineRounds) -> String {
    match self {
      Self::Cold(rounds) => rounds.to_string(),
      Self::Machine => format!("{}+{}", machine.warmups, machine.samples),
    }
  }
}

/// 由 [`Run::ALL`] 各项的 Ir 得到首次、预热期与机器码的每次生成；前两项由总数相减。
pub fn js_sample(irs: [u64; Run::ALL.len()], machine: MachineRounds) -> Result<JsSample, String> {
  let [idle, once, some, many, warm] = irs;
  let difference = |more: u64, less: u64| {
    more
      .checked_sub(less)
      .filter(|&ir| ir > 0)
      .ok_or_else(|| format!("生成次数增加后 Ir 没有增加：{irs:?}"))
  };
  Ok(JsSample {
    first: difference(once, idle)?,
    warming: difference(many, some)? / (JS_ROUNDS[3] - JS_ROUNDS[2]),
    machine: warm / machine.samples,
  })
}

/// 两边生成的树须相同，否则比较没有意义。返回节点数。
pub fn same_tree(name: &str, trees: Pair<Tree>) -> Result<u64, String> {
  if trees.unos == trees.yuku {
    Ok(trees.unos.nodes)
  } else {
    Err(format!("{name}：两边生成的 ESTree 不同：{trees:?}"))
  }
}

/// 核对产物后并行采集，结果按输入排列。编码结果须已由编码终点写好。
pub fn collect_js(
  sides: &Pair<JsSide<'_>>,
  inputs: &[Input],
  temp: &Path,
) -> Result<Vec<JsRow>, String> {
  const RUNS: usize = Run::ALL.len();
  let nodes = parallel(inputs.len(), |index| {
    let input = &inputs[index];
    let trees = Pair {
      unos: sides.unos.tree(input)?,
      yuku: sides.yuku.tree(input)?,
    };
    same_tree(input.name, trees)
  })?;
  let runs = parallel(inputs.len() * 2 * RUNS, |index| {
    let side = if (index / RUNS).is_multiple_of(2) {
      &sides.unos
    } else {
      &sides.yuku
    };
    let out = temp.join(format!("js-{index}.callgrind"));
    side.callgrind(&inputs[index / (2 * RUNS)], Run::ALL[index % RUNS], &out)
  })?;
  nodes
    .into_iter()
    .zip(runs.chunks(2 * RUNS))
    .zip(inputs)
    .map(|((nodes, runs), input)| {
      let sample =
        |offset: usize| js_sample(std::array::from_fn(|i| runs[offset + i]), input.machine);
      Ok(JsRow {
        nodes,
        irs: Pair {
          unos: sample(0)?,
          yuku: sample(RUNS)?,
        },
      })
    })
    .collect()
}

pub fn collect_js_times(sides: &Pair<JsSide<'_>>, inputs: &[Input]) -> Result<Vec<JsTime>, String> {
  let time = |input: &Input, rounds| {
    alternate(
      || sides.unos.time(input, rounds),
      || sides.yuku.time(input, rounds),
    )
  };
  inputs
    .iter()
    .map(|input| {
      Ok(JsTime {
        first: time(input, 1)?,
        warming: time(input, JS_ROUNDS[3])?,
      })
    })
    .collect()
}
