//! `yuku_compare` 的 JS 部分：在 Node 中运行 `driver.mjs` 生成 ESTree 对象，由总 Ir 相减得到每次生成的 Ir。

use super::callgrind::{parse_callgrind_summary, run_capture};
use super::report::{JsRow, JsSample, JsTime, Pair};
use super::{LANGUAGES, SOURCE_TYPES, alternate, encoded_path, name_of, parallel};
use std::path::{Path, PathBuf};
use std::process::Command;
use unos_parser::ParseOptions;

const JS_DRIVER: &str = concat!(
  env!("CARGO_MANIFEST_DIR"),
  "/examples/yuku_compare/driver.mjs"
);
/// unos 生成 ESTree 的模块。
pub const JS_BUILDER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../js/estree.mjs");

/// 采集时的生成次数。0 次只含启动、加载模块与读文件；前两项之差是首次生成，后两项之差除以次数差是稳定后的每次
/// 生成。
pub const JS_ROUNDS: [u64; 4] = [0, 1, 10, 30];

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

  /// 在 Callgrind 下生成 `rounds` 次，返回整个进程的 Ir。
  fn callgrind(&self, input: &Input, rounds: u64, out: &Path) -> Result<u64, String> {
    let mut command = Command::new("valgrind");
    // JIT 会改写已执行过的代码，须让 Valgrind 检查。随机种子固定，编译与 GC 不放到别的线程，否则每次的
    // Ir 不同。
    command
      .args(["--tool=callgrind", "--smc-check=all-non-file"])
      .arg(format!("--callgrind-out-file={}", out.display()))
      .args(["node", "--predictable", "--single-threaded"])
      .args(["--hash-seed=1", "--random-seed=1"]);
    self.driver_args(&mut command, input, &rounds.to_string())?;
    run_capture(&mut command)?;
    parse_callgrind_summary(out)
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

/// 由 [`JS_ROUNDS`] 各次数的总 Ir 相减，得到首次与稳定后的每次生成。
pub fn js_sample(irs: [u64; 4]) -> Result<JsSample, String> {
  let [idle, once, some, many] = irs;
  let difference = |more: u64, less: u64| {
    more
      .checked_sub(less)
      .filter(|&ir| ir > 0)
      .ok_or_else(|| format!("生成次数增加后 Ir 没有增加：{irs:?}"))
  };
  Ok(JsSample {
    first: difference(once, idle)?,
    steady: difference(many, some)? / (JS_ROUNDS[3] - JS_ROUNDS[2]),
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
  const RUNS: usize = JS_ROUNDS.len();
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
    side.callgrind(&inputs[index / (2 * RUNS)], JS_ROUNDS[index % RUNS], &out)
  })?;
  nodes
    .into_iter()
    .zip(runs.chunks(2 * RUNS))
    .map(|(nodes, runs)| {
      let sample = |offset: usize| js_sample(std::array::from_fn(|i| runs[offset + i]));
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
        // 中位数落在稳定之后。
        steady: time(input, JS_ROUNDS[3])?,
      })
    })
    .collect()
}
