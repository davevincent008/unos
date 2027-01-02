//! 与 [Yuku](https://github.com/yuku-toolchain/yuku) 的等工作量对比：同一份输入，两边从源码跑到
//! 同一终点，比较 Callgrind 指令数（Ir）与保留的内存；另外分别比较 wire 编码与在 JavaScript 中生成 ESTree 对象。
//!
//! 用法：
//!   `cargo run --release --locked -p unos --example yuku_compare -- [选项]`
//!
//! 选项：
//! - `--dir <路径>`：固定提交的 Yuku 检出，默认 `target/yuku`；不存在时打印获取命令后退出。工具会
//!   改写其中的 `profile/native.zig`，不要指向有自己改动的检出。
//! - `--zig <路径>`：Zig 可执行文件，默认取 PATH 中的 `zig`。
//! - `--workload <名称>`：改测指定场景（可重复，名称同 `bench_parse`），默认是 [`REAL_WORKLOADS`]。
//! - `--timing`：另外交替运行两边，给出耗时中位数，只作参考。
//!
//! 原生终点从源码开始累计（见 [`Endpoint`]）：两边把早期错误放在不同阶段，unos 多在解析时报，Yuku 多在
//! checker 中报，只比单个阶段会失真。Yuku 一侧的入口是 `yuku_compare/driver.zig`，用 Yuku 自己的
//! `zig build profile` 配置构建；unos 一侧由本程序以 `--measure` 重新启动自己。两边都保留括号节点，
//! 不收集注释与 token，不计读文件与释放内存。任一侧报诊断或采集不到指令数时以非零状态退出。
//!
//! 编码只计编码本身，解析在采集范围外；结果写成文件，由 `yuku_compare/driver.mjs` 在 Node 中生成整棵 ESTree
//! 树：unos 用 `js/estree.mjs` 的 `toEstree`，Yuku 用它的 npm 包所用的 `decode`。JIT 生成的函数无法按名称采集，
//! 所以首次与预热期用不同次数的总指令数相减；这两项含 V8 的编译，另外单独测量已经编译好的机器码，见
//! [`js::MachineRounds`]。采集之前先核对两边的树，节点数或任一字段不同时以非零
//! 状态退出。

use bumpalo::Bump;
use std::env;
use std::fs;
use std::hint::black_box;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Instant;
use unos_bench_workloads::{Workload, build_workloads};
use unos_parser::ast::Ast;
use unos_parser::semantic::{self, AnalyzeOptions, Semantic};
use unos_parser::syntax::{self, Parsed};
use unos_parser::{Language, ParseError, ParseOptions, SourceType, WireError};

#[path = "callgrind/mod.rs"]
mod callgrind;

#[path = "yuku_compare/js.rs"]
mod js;

#[path = "yuku_compare/report.rs"]
mod report;

#[cfg(test)]
#[path = "yuku_compare/tests.rs"]
mod tests;

use callgrind::{gated_callgrind, parse_gated_ir, require_valgrind, run_capture};
use js::{Input, JS_BUILDER, JsSide, MachineRounds, collect_js, collect_js_times};
use report::{JsRow, JsTime, Pair, Report, Row, Sample};

/// 对比所用的 Yuku 提交。更换时重新核对 `driver.zig` 用到的 API 与 [`report::CAVEATS`]。
const YUKU_COMMIT: &str = "ab03ef2a51a428b7bda863b3fe8ddf39e0d8fcfb";
/// Yuku 要求的 Zig 版本。
const ZIG_VERSION: &str = "0.17.0";
const DRIVER: &str = include_str!("yuku_compare/driver.zig");
/// `driver.zig` 在 Yuku 检出中的位置，`zig build profile` 以它为入口。
const DRIVER_PATH: &str = "profile/native.zig";

/// Yuku 检出中生成 ESTree 的模块。
const YUKU_BUILDER: &str = "npm/yuku/core/decode.js";

/// 默认场景：`bench_parse` 中的全部真实代码。
const REAL_WORKLOADS: [&str; 7] = [
  "three-webgl-renderer-mjs",
  "react-dom-development-js",
  "pdfjs-mjs",
  "d3-min-js",
  "typescript-checker-ts",
  "zod-schemas-ts",
  "excalidraw-app-tsx",
];

const TIMING_ROUNDS: usize = 7;
const TIMING_WARMUPS: usize = 2;
const TIMING_SAMPLES: usize = 9;

/// 一项原生测量。除 [`Self::Encode`] 外，都是从源码开始、累计到此为止的工作。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Endpoint {
  /// `syntax::parse` 对 `parser.parse`。
  Ast,
  /// `syntax::parse_checked` 对 `parse` 加 `semantic.check`。
  Check,
  /// `syntax::parse` 加 `analyze`，对 `parse` 加不检查的 `analyze`。
  Model,
  /// `syntax::parse_checked` 加 `analyze`，对 `parse` 加带检查的 `analyze`。
  CheckModel,
  /// 只含编码：`Ast::to_wire_bytes` 对 `transfer.serializeInto`（含它所需的 UTF-16 换算表）。
  Encode,
}

impl Endpoint {
  const ALL: [Self; 5] = [
    Self::Ast,
    Self::Check,
    Self::Model,
    Self::CheckModel,
    Self::Encode,
  ];

  /// 命令行中的名称，与 `driver.zig` 的 `Endpoint` 一致。
  const fn name(self) -> &'static str {
    match self {
      Self::Ast => "ast",
      Self::Check => "check",
      Self::Model => "model",
      Self::CheckModel => "check-model",
      Self::Encode => "encode",
    }
  }

  /// `(unos, Yuku)` 供 Callgrind 采集的函数名。
  const fn gates(self) -> (&'static str, &'static str) {
    match self {
      Self::Ast => ("*yuku_compare*gate_ast*", "native.gateAst"),
      Self::Check => ("*yuku_compare*gate_check*", "native.gateCheck"),
      Self::Model => ("*yuku_compare*gate_model*", "native.gateModel"),
      Self::CheckModel => ("*yuku_compare*gate_check_model*", "native.gateCheckModel"),
      Self::Encode => ("*yuku_compare*gate_encode*", "native.gateEncode"),
    }
  }
}

/// 命令行中的语言名，与 Yuku 的 `ast.Lang` 一致。
const LANGUAGES: [(&str, Language); 5] = [
  ("js", Language::JavaScript),
  ("jsx", Language::Jsx),
  ("ts", Language::TypeScript),
  ("tsx", Language::Tsx),
  ("dts", Language::TypeScriptDeclaration),
];
/// 命令行中的 source type 名，与 Yuku 的 `ast.SourceType` 一致。
const SOURCE_TYPES: [(&str, SourceType); 2] = [
  ("script", SourceType::Script),
  ("module", SourceType::Module),
];

fn name_of<T: PartialEq>(names: &[(&'static str, T)], value: &T) -> Result<&'static str, String> {
  names
    .iter()
    .find(|(_, v)| v == value)
    .map(|&(name, _)| name)
    .ok_or_else(|| "Yuku 没有对应的语言或 source type".to_owned())
}

fn value_of<T: Copy>(names: &[(&str, T)], name: &str) -> Result<T, String> {
  names
    .iter()
    .find(|(n, _)| *n == name)
    .map(|&(_, value)| value)
    .ok_or_else(|| format!("无法识别 {name}"))
}

/// 两边共用的测量参数，格式见 `driver.zig`。
#[derive(Clone, Debug, PartialEq, Eq)]
struct Job {
  endpoint: Endpoint,
  options: ParseOptions,
  warmups: usize,
  samples: usize,
  path: PathBuf,
}

impl Job {
  fn to_args(&self) -> Result<Vec<String>, String> {
    let path = self.path.to_str().ok_or("输入路径不是 UTF-8")?;
    Ok(vec![
      self.endpoint.name().to_owned(),
      name_of(&LANGUAGES, &self.options.language)?.to_owned(),
      name_of(&SOURCE_TYPES, &self.options.source_type)?.to_owned(),
      self.warmups.to_string(),
      self.samples.to_string(),
      path.to_owned(),
    ])
  }

  fn from_args(args: &[String]) -> Result<Self, String> {
    let [endpoint, language, source_type, warmups, samples, path] = args else {
      return Err("--measure 需要 6 个参数".to_owned());
    };
    let count = |raw: &String| {
      raw
        .parse::<usize>()
        .map_err(|_| format!("无法识别次数 {raw}"))
    };
    let samples = count(samples)?;
    if samples == 0 {
      return Err("采样次数至少为 1".to_owned());
    }
    Ok(Self {
      endpoint: Endpoint::ALL
        .into_iter()
        .find(|e| e.name() == endpoint)
        .ok_or_else(|| format!("无法识别终点 {endpoint}"))?,
      options: ParseOptions::default()
        .with_language(value_of(&LANGUAGES, language)?)
        .with_source_type(value_of(&SOURCE_TYPES, source_type)?),
      warmups: count(warmups)?,
      samples,
      path: PathBuf::from(path),
    })
  }
}

// 每个终点一个不内联的函数，供 Callgrind 按函数名单独采集。函数内不写闭包：闭包的名称也匹配采集
// 模式，会把采集关掉。

type Tree<'s, 'a> = Result<Parsed<'s, 'a>, ParseError>;
type Modeled<'s, 'a> = Result<(Parsed<'s, 'a>, Semantic), ParseError>;

#[inline(never)]
fn gate_ast<'s, 'a>(source: &'s str, arena: &'a Bump, options: ParseOptions) -> Tree<'s, 'a> {
  syntax::parse(source, arena, options)
}

#[inline(never)]
fn gate_check<'s, 'a>(source: &'s str, arena: &'a Bump, options: ParseOptions) -> Tree<'s, 'a> {
  syntax::parse_checked(source, arena, options)
}

#[inline(never)]
fn gate_model<'s, 'a>(source: &'s str, arena: &'a Bump, options: ParseOptions) -> Modeled<'s, 'a> {
  let parsed = syntax::parse(source, arena, options)?;
  let model = semantic::analyze(&parsed, AnalyzeOptions::default())?;
  Ok((parsed, model))
}

#[inline(never)]
fn gate_check_model<'s, 'a>(
  source: &'s str,
  arena: &'a Bump,
  options: ParseOptions,
) -> Modeled<'s, 'a> {
  let parsed = syntax::parse_checked(source, arena, options)?;
  let model = semantic::analyze(&parsed, AnalyzeOptions::default())?;
  Ok((parsed, model))
}

#[inline(never)]
fn gate_encode(ast: &Ast<'_, '_>) -> Result<Vec<u8>, WireError> {
  ast.to_wire_bytes()
}

/// 在本进程中测量编码，返回编码结果与耗时中位数（纳秒）。
fn measure_encode(job: &Job, source: &str) -> Result<(Vec<u8>, u128), String> {
  let arena = Bump::new();
  let parsed = syntax::parse(source, &arena, job.options).map_err(|e| parse_failure(&e, source))?;
  let mut times = Vec::with_capacity(job.samples);
  let mut encoded = Vec::new();
  for i in 0..job.warmups + job.samples {
    let ast = black_box(parsed.ast());
    let start = Instant::now();
    encoded = gate_encode(ast).map_err(|e| format!("unos 编码失败：{e}"))?;
    let elapsed = start.elapsed();
    if i >= job.warmups {
      times.push(elapsed.as_nanos());
    }
    black_box(&encoded);
  }
  Ok((encoded, median(&mut times)))
}

fn parse_failure(error: &ParseError, source: &str) -> String {
  format!("unos 报错：{}", error.display_with(source))
}

/// 一侧的编码结果文件，与 `driver.zig` 一致。
fn encoded_path(source: &Path, extension: &str) -> PathBuf {
  let mut path = source.as_os_str().to_owned();
  path.push(".");
  path.push(extension);
  path.into()
}

/// 在本进程中跑一项从源码开始的测量，返回保留的字节数与耗时中位数（纳秒）。
fn measure(job: &Job, source: &str) -> Result<(u64, u128), ParseError> {
  let mut times = Vec::with_capacity(job.samples);
  let mut bytes = 0;
  for i in 0..job.warmups + job.samples {
    let arena = Bump::new();
    let source = black_box(source);
    let start = Instant::now();
    let (tree, model) = match job.endpoint {
      Endpoint::Ast => (gate_ast(source, &arena, job.options)?, None),
      Endpoint::Check => (gate_check(source, &arena, job.options)?, None),
      Endpoint::Model => {
        let (tree, model) = gate_model(source, &arena, job.options)?;
        (tree, Some(model))
      }
      Endpoint::CheckModel => {
        let (tree, model) = gate_check_model(source, &arena, job.options)?;
        (tree, Some(model))
      }
      Endpoint::Encode => unreachable!("由 measure_encode 测量"),
    };
    let elapsed = start.elapsed();
    if i >= job.warmups {
      times.push(elapsed.as_nanos());
    }
    black_box(&tree);
    bytes = arena.allocated_bytes() + model.as_ref().map_or(0, Semantic::capacity_bytes);
  }
  Ok((bytes as u64, median(&mut times)))
}

fn median(values: &mut [u128]) -> u128 {
  values.sort_unstable();
  values[values.len() / 2]
}

/// `--measure`：按 [`Job`] 的参数跑一次，输出格式同 `driver.zig`。
fn run_measure(args: &[String]) -> Result<(), String> {
  let job = Job::from_args(args)?;
  let source =
    fs::read_to_string(&job.path).map_err(|e| format!("无法读取 {}：{e}", job.path.display()))?;
  let (bytes, nanos) = if job.endpoint == Endpoint::Encode {
    let (encoded, nanos) = measure_encode(&job, &source)?;
    let path = encoded_path(&job.path, "unos");
    fs::write(&path, &encoded).map_err(|e| format!("无法写入 {}：{e}", path.display()))?;
    (encoded.len() as u64, nanos)
  } else {
    measure(&job, &source).map_err(|e| parse_failure(&e, &source))?
  };
  println!("{bytes}\t{nanos}");
  Ok(())
}

/// 解析一次测量的输出 `<字节数>\t<纳秒>`。
fn parse_measurement(stdout: &str) -> Result<(u64, u128), String> {
  let parsed = stdout.trim().split_once('\t').and_then(|(bytes, nanos)| {
    let nanos = nanos.parse().ok()?;
    Some((bytes.parse().ok()?, nanos))
  });
  parsed.ok_or_else(|| format!("无法识别测量输出 {stdout:?}"))
}

struct Args {
  dir: PathBuf,
  zig: PathBuf,
  workloads: Vec<String>,
  timing: bool,
}

fn parse_args(mut iter: impl Iterator<Item = String>) -> Result<Args, String> {
  let mut args = Args {
    dir: PathBuf::from("target/yuku"),
    zig: PathBuf::from("zig"),
    workloads: Vec::new(),
    timing: false,
  };
  while let Some(arg) = iter.next() {
    let mut value = || iter.next().ok_or(format!("{arg} 缺少参数值"));
    match arg.as_str() {
      "--dir" => args.dir = PathBuf::from(value()?),
      "--zig" => args.zig = PathBuf::from(value()?),
      "--workload" => args.workloads.push(value()?),
      "--timing" => args.timing = true,
      other => return Err(format!("未知参数 {other}")),
    }
  }
  Ok(args)
}

/// 按名称取场景，保持 `names` 的顺序。
fn select_workloads(names: &[&str]) -> Result<Vec<Workload>, String> {
  let mut all = build_workloads();
  names
    .iter()
    .map(|name| {
      let index = all
        .iter()
        .position(|w| w.name == *name)
        .ok_or_else(|| format!("没有场景 {name}，或重复指定"))?;
      Ok(all.swap_remove(index))
    })
    .collect()
}

/// 核对 Yuku 检出，写入 `driver.zig` 并构建，返回可执行文件路径。
fn build_yuku(dir: &Path, zig: &Path) -> Result<PathBuf, String> {
  let git = |args: &[&str]| run_capture(Command::new("git").arg("-C").arg(dir).args(args));
  // 没有自己的 `.git` 时，git 会向上找到 unos 仓库。
  if !dir.join(".git").exists() {
    return Err(format!(
      "找不到 Yuku 检出 {0}，先运行：\n  git init {0}\n  git -C {0} fetch --depth 1 \
       https://github.com/yuku-toolchain/yuku {YUKU_COMMIT}\n  git -C {0} checkout FETCH_HEAD",
      dir.display()
    ));
  }
  let head = git(&["rev-parse", "HEAD"])?;
  if head != YUKU_COMMIT {
    return Err(format!(
      "{} 的提交是 {head}，应为 {YUKU_COMMIT}",
      dir.display()
    ));
  }
  let exclude = format!(":!{DRIVER_PATH}");
  let changed = git(&["status", "--porcelain", "--", ".", &exclude])?;
  if !changed.is_empty() {
    return Err(format!(
      "{} 中有 {DRIVER_PATH} 之外的改动：\n{changed}",
      dir.display()
    ));
  }

  fs::write(dir.join(DRIVER_PATH), DRIVER).map_err(|e| format!("无法写入 {DRIVER_PATH}：{e}"))?;
  eprintln!("yuku_compare: 构建 Yuku（首次约需几分钟）");
  run_capture(
    Command::new(zig)
      .args(["build", "profile"])
      .current_dir(dir),
  )?;
  Ok(
    dir
      .join("zig-out/bin/profile")
      .with_extension(env::consts::EXE_EXTENSION),
  )
}

fn zig_version(zig: &Path) -> Result<String, String> {
  run_capture(Command::new(zig).arg("version")).map_err(|e| {
    format!(
      "无法运行 Zig（Yuku 需要 {ZIG_VERSION}）：{e}\n用 --zig 指定路径；PyPI 的 `ziglang` 包中有同版本的可执行文件"
    )
  })
}

/// 对比的一侧。
struct Side<'a> {
  name: &'static str,
  program: &'a Path,
  /// 放在 [`Job`] 参数之前。
  prefix: &'static [&'static str],
}

impl Side<'_> {
  /// 在 Callgrind 下跑一次，只采集 `gate`，返回 Ir 与保留的字节数。
  fn callgrind(&self, job: &Job, gate: &str, out: &Path) -> Result<Sample, String> {
    let stdout = run_capture(
      gated_callgrind(gate, out)
        .arg(self.program)
        .args(self.prefix)
        .args(job.to_args()?),
    )?;
    let (bytes, _) = parse_measurement(&stdout)?;
    let ir = parse_gated_ir(gate, out).map_err(|e| format!("{}：{e}", self.name))?;
    Ok(Sample { ir, bytes })
  }

  fn time(&self, job: &Job) -> Result<u128, String> {
    let stdout = run_capture(
      Command::new(self.program)
        .args(self.prefix)
        .args(job.to_args()?),
    )?;
    Ok(parse_measurement(&stdout)?.1)
  }
}

/// 并行求 `run(0)..run(count)`，结果按编号排列。各进程互不影响，Ir 与内存不受并行度影响。
fn parallel<T: Send>(
  count: usize,
  run: impl Fn(usize) -> Result<T, String> + Sync,
) -> Result<Vec<T>, String> {
  let next = AtomicUsize::new(0);
  let results: Vec<Mutex<Option<Result<T, String>>>> =
    (0..count).map(|_| Mutex::new(None)).collect();
  thread::scope(|scope| {
    for _ in 0..thread::available_parallelism().map_or(1, |n| n.get()) {
      scope.spawn(|| {
        while let Some(slot) = {
          let index = next.fetch_add(1, Ordering::Relaxed);
          results.get(index).map(|result| (index, result))
        } {
          let (index, result) = slot;
          *result.lock().unwrap() = Some(run(index));
        }
      });
    }
  });
  results
    .into_iter()
    .map(|result| result.into_inner().unwrap().expect("每项都已测量"))
    .collect()
}

fn collect_ir(sides: &Pair<Side<'_>>, jobs: &[Job], temp: &Path) -> Result<Vec<Row>, String> {
  parallel(jobs.len(), |index| {
    let job = &jobs[index];
    let (unos_gate, yuku_gate) = job.endpoint.gates();
    let out = temp.join(format!("{index}.callgrind"));
    Ok(Row {
      unos: sides.unos.callgrind(job, unos_gate, &out)?,
      yuku: sides.yuku.callgrind(job, yuku_gate, &out)?,
    })
  })
}

/// 两边正反交替运行，抵消热漂移与先后顺序带来的偏差，返回各自的中位数。
fn alternate(
  unos: impl Fn() -> Result<u128, String>,
  yuku: impl Fn() -> Result<u128, String>,
) -> Result<Pair<u128>, String> {
  let (mut unos_times, mut yuku_times) = (Vec::new(), Vec::new());
  for round in 0..TIMING_ROUNDS {
    if round % 2 == 0 {
      unos_times.push(unos()?);
      yuku_times.push(yuku()?);
    } else {
      yuku_times.push(yuku()?);
      unos_times.push(unos()?);
    }
  }
  Ok(Pair {
    unos: median(&mut unos_times),
    yuku: median(&mut yuku_times),
  })
}

fn collect_times(sides: &Pair<Side<'_>>, jobs: &[Job]) -> Result<Vec<Pair<u128>>, String> {
  jobs
    .iter()
    .map(|job| {
      let job = Job {
        warmups: TIMING_WARMUPS,
        samples: TIMING_SAMPLES,
        ..job.clone()
      };
      alternate(|| sides.unos.time(&job), || sides.yuku.time(&job))
    })
    .collect()
}

/// 全部测量结果。
struct Measured {
  rows: Vec<Row>,
  js: Vec<JsRow>,
  times: Option<Vec<Pair<u128>>>,
  js_times: Option<Vec<JsTime>>,
}

/// 把输入写进 `temp`，逐项测量。任务按终点、场景的顺序排列。
fn compare(
  sides: &Pair<Side<'_>>,
  js_sides: &Pair<JsSide<'_>>,
  workloads: &[Workload],
  timing: bool,
  temp: &Path,
) -> Result<Measured, String> {
  let inputs: Vec<Input> = workloads
    .iter()
    .map(|workload| Input {
      name: workload.name,
      path: temp.join(workload.name),
      options: workload.options,
      machine: MachineRounds::of(workload.source.len()),
    })
    .collect();
  let mut jobs = Vec::new();
  for endpoint in Endpoint::ALL {
    for input in &inputs {
      jobs.push(Job {
        endpoint,
        options: input.options,
        warmups: 0,
        samples: 1,
        path: input.path.clone(),
      });
    }
  }
  for (workload, input) in workloads.iter().zip(&inputs) {
    fs::write(&input.path, &workload.source).map_err(|e| format!("无法写入临时输入：{e}"))?;
  }
  eprintln!("yuku_compare: 采集原生部分的 Ir 与内存");
  let rows = collect_ir(sides, &jobs, temp)?;
  eprintln!("yuku_compare: 采集生成 ESTree 的 Ir（约需十几分钟）");
  let js = collect_js(js_sides, &inputs, temp)?;
  let (mut times, mut js_times) = (None, None);
  if timing {
    eprintln!("yuku_compare: 交替采样耗时");
    times = Some(collect_times(sides, &jobs)?);
    js_times = Some(collect_js_times(js_sides, &inputs)?);
  }
  Ok(Measured {
    rows,
    js,
    times,
    js_times,
  })
}

fn run(args: &Args) -> Result<(), String> {
  if cfg!(debug_assertions) {
    return Err("须用 --release 构建，debug 构建的结果没有意义".to_owned());
  }
  require_valgrind()?;
  let names: Vec<&str> = if args.workloads.is_empty() {
    REAL_WORKLOADS.to_vec()
  } else {
    args.workloads.iter().map(String::as_str).collect()
  };
  let workloads = select_workloads(&names)?;
  // 构建时会切换目录，相对路径先转成绝对路径；单独的命令名仍在 PATH 中查找。
  let zig = if args.zig.components().count() > 1 {
    std::path::absolute(&args.zig).map_err(|e| format!("无法识别 --zig 路径：{e}"))?
  } else {
    args.zig.clone()
  };
  let zig_version = zig_version(&zig)?;
  let node = run_capture(Command::new("node").arg("--version"))
    .map_err(|e| format!("生成 ESTree 需要 Node.js：{e}"))?;
  let yuku = build_yuku(&args.dir, &zig)?;
  let unos = env::current_exe().map_err(|e| format!("找不到自身路径：{e}"))?;
  let sides = Pair {
    unos: Side {
      name: "unos",
      program: &unos,
      prefix: &["--measure"],
    },
    yuku: Side {
      name: "Yuku",
      program: &yuku,
      prefix: &[],
    },
  };
  let yuku_builder = args.dir.join(YUKU_BUILDER);
  let js_sides = Pair {
    unos: JsSide {
      name: "unos",
      module: Path::new(JS_BUILDER),
    },
    yuku: JsSide {
      name: "yuku",
      module: &yuku_builder,
    },
  };

  // 路径固定：它会进入被测进程的参数，每次不同会使 Ir 差十几条。
  let temp = PathBuf::from("target/yuku_compare");
  fs::create_dir_all(&temp).map_err(|e| format!("无法创建临时目录：{e}"))?;
  let result = compare(&sides, &js_sides, &workloads, args.timing, &temp);
  let _ = fs::remove_dir_all(&temp);
  let measured = result?;

  let mut unos_label = run_capture(Command::new("git").args(["rev-parse", "--short", "HEAD"]))?;
  if !run_capture(Command::new("git").args(["status", "--porcelain", "--untracked-files=no"]))?
    .is_empty()
  {
    unos_label.push_str("+工作区");
  }
  let report = Report {
    unos: unos_label,
    rustc: run_capture(Command::new("rustc").arg("--version"))?,
    zig: zig_version,
    node,
    names: workloads.iter().map(|w| w.name).collect(),
    rows: measured.rows,
    js: measured.js,
    times: measured.times,
    js_times: measured.js_times,
  };
  print!("{}", report.render());
  Ok(())
}

fn main() -> ExitCode {
  let args: Vec<String> = env::args().skip(1).collect();
  let result = if args.first().is_some_and(|arg| arg == "--measure") {
    run_measure(&args[1..])
  } else {
    parse_args(args.into_iter()).and_then(|args| run(&args))
  };
  if let Err(message) = result {
    eprintln!("yuku_compare: {message}");
    return ExitCode::FAILURE;
  }
  ExitCode::SUCCESS
}
