//! `yuku_compare` 的 JS 读取部分：在 Node 中运行 `driver.mjs`，由总 Ir 相减得到每次读取的 Ir。

use super::callgrind::{parse_callgrind_summary, run_capture};
use super::report::{JsRow, JsSample, JsTime, Pair};
use super::{alternate, encoded_path, parallel};
use std::path::{Path, PathBuf};
use std::process::Command;

const JS_DRIVER: &str = concat!(
  env!("CARGO_MANIFEST_DIR"),
  "/examples/yuku_compare/driver.mjs"
);
/// unos 的 JS 读取模块。
pub const JS_READER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../js/wire.mjs");

/// 采集 JS 读取时的读取次数。0 次只含启动、加载模块与读文件；前两项之差是首次读取，后两项之差除以次数差
/// 是稳定后的每次读取。
pub const JS_ROUNDS: [u64; 4] = [0, 1, 10, 30];

/// JS 读取的一侧，参数格式见 `driver.mjs`。
pub struct JsSide<'a> {
  /// `driver.mjs` 中的名称，也是编码结果文件的扩展名。
  pub name: &'static str,
  pub module: &'a Path,
}

/// `driver.mjs` 的一次输出。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JsOutput {
  pub nodes: u64,
  /// 全部标识符的起点与名称的校验值。
  pub checksum: i64,
  pub nanos: u128,
}

pub fn parse_js_output(stdout: &str) -> Result<JsOutput, String> {
  let mut fields = stdout.trim().split('\t');
  let mut next = || fields.next();
  let parsed = (|| {
    Some(JsOutput {
      nodes: next()?.parse().ok()?,
      checksum: next()?.parse().ok()?,
      nanos: next()?.parse().ok()?,
    })
  })();
  parsed
    .filter(|_| fields.next().is_none())
    .ok_or_else(|| format!("无法识别 driver.mjs 的输出 {stdout:?}"))
}

impl JsSide<'_> {
  fn driver_args(&self, command: &mut Command, source: &Path, rounds: u64) {
    command
      .args(["--no-warnings", JS_DRIVER, self.name])
      .arg(self.module)
      .arg(encoded_path(source, self.name))
      .arg(source)
      .arg(rounds.to_string());
  }

  /// 在 Callgrind 下读取 `rounds` 次，返回整个进程的 Ir。
  fn callgrind(&self, source: &Path, rounds: u64, out: &Path) -> Result<(u64, JsOutput), String> {
    let mut command = Command::new("valgrind");
    // JIT 会改写已执行过的代码，须让 Valgrind 检查。随机种子固定，编译与 GC 不放到别的线程，否则每次的
    // Ir 不同。
    command
      .args(["--tool=callgrind", "--smc-check=all-non-file"])
      .arg(format!("--callgrind-out-file={}", out.display()))
      .args(["node", "--predictable", "--single-threaded"])
      .args(["--hash-seed=1", "--random-seed=1"]);
    self.driver_args(&mut command, source, rounds);
    let output = parse_js_output(&run_capture(&mut command)?)?;
    Ok((parse_callgrind_summary(out)?, output))
  }

  /// 按 Node 的默认设置运行，返回单次读取的耗时中位数。
  fn time(&self, source: &Path, rounds: u64) -> Result<u128, String> {
    let mut command = Command::new("node");
    self.driver_args(&mut command, source, rounds);
    Ok(parse_js_output(&run_capture(&mut command)?)?.nanos)
  }
}

/// 由 [`JS_ROUNDS`] 各次数的总 Ir 相减，得到首次与稳定后的每次读取。
pub fn js_sample(irs: [u64; 4], nodes: u64) -> Result<JsSample, String> {
  let [idle, once, some, many] = irs;
  let difference = |more: u64, less: u64| {
    more
      .checked_sub(less)
      .filter(|&ir| ir > 0)
      .ok_or_else(|| format!("JS 读取次数增加后 Ir 没有增加：{irs:?}"))
  };
  Ok(JsSample {
    nodes,
    first: difference(once, idle)?,
    steady: difference(many, some)? / (JS_ROUNDS[3] - JS_ROUNDS[2]),
  })
}

/// 两边读出的标识符须一致，否则比较没有意义。
pub fn check_identifiers(name: &str, outputs: Pair<JsOutput>) -> Result<(), String> {
  if outputs.unos.checksum == outputs.yuku.checksum {
    Ok(())
  } else {
    Err(format!("{name}：两边从 JS 读出的标识符不一致：{outputs:?}"))
  }
}

/// 并行采集 JS 读取，结果按场景排列。编码结果须已由编码终点写好。
pub fn collect_js(
  sides: &Pair<JsSide<'_>>,
  sources: &[(&str, PathBuf)],
  temp: &Path,
) -> Result<Vec<JsRow>, String> {
  const RUNS: usize = JS_ROUNDS.len();
  let runs = parallel(sources.len() * 2 * RUNS, |index| {
    let side = if (index / RUNS).is_multiple_of(2) {
      &sides.unos
    } else {
      &sides.yuku
    };
    let (_, source) = &sources[index / (2 * RUNS)];
    let out = temp.join(format!("js-{index}.callgrind"));
    side.callgrind(source, JS_ROUNDS[index % RUNS], &out)
  })?;
  sources
    .iter()
    .zip(runs.chunks(2 * RUNS))
    .map(|((name, _), runs)| {
      let (unos, yuku) = runs.split_at(RUNS);
      for round in 1..RUNS {
        check_identifiers(
          name,
          Pair {
            unos: unos[round].1,
            yuku: yuku[round].1,
          },
        )?;
      }
      let sample =
        |runs: &[(u64, JsOutput)]| js_sample(std::array::from_fn(|i| runs[i].0), runs[1].1.nodes);
      Ok(Pair {
        unos: sample(unos)?,
        yuku: sample(yuku)?,
      })
    })
    .collect()
}

pub fn collect_js_times(
  sides: &Pair<JsSide<'_>>,
  sources: &[(&str, PathBuf)],
) -> Result<Vec<JsTime>, String> {
  let time = |source: &Path, rounds| {
    alternate(
      || sides.unos.time(source, rounds),
      || sides.yuku.time(source, rounds),
    )
  };
  sources
    .iter()
    .map(|(_, source)| {
      Ok(JsTime {
        first: time(source, 1)?,
        // 中位数落在稳定之后。
        steady: time(source, JS_ROUNDS[3])?,
      })
    })
    .collect()
}
