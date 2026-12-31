//! 模糊测试：变异官方用例与真实语料，核对任何输入都不会让解析器 panic、耗尽线程栈或卡死，并且各个
//! 入口的结果互相一致。失败时缩减输入，写到 `target/fuzz/`。
//!
//! 用法：
//!   `cargo run --release --locked -p unos --example fuzz -- [选项]`
//!
//! 选项：
//! - `--corpus <目录>`：语料目录，可以重复；递归收集其中的 JavaScript 与 TypeScript 源文件。默认是
//!   `target/` 下 Test262、TypeScript 与 parser-test-suite 的检出，不存在时打印获取它们的命令。
//! - `--cases <N>`：用例数，默认 20000。
//! - `--seed <N>`：种子，默认 0。语料、种子与用例数相同时，输入也相同。
//! - `--timeout <秒>`：单个用例的用时上限，默认 20。
//! - `--replay <文件>`：只检查这一份源码，不变异，并照常打印 panic 与栈溢出的信息；用 `--module`、
//!   `--commonjs`、`--proposals` 指定当时的选项。失败时打印的命令已带上它们。
//!
//! 每个用例在全部 5 种语言模式下检查，Script/Module/CommonJS 与提案开关由种子决定：
//! - 任何入口都不 panic、不中止、不超时；
//! - `parse_with_options` 与 `syntax::parse` 加 `semantic::check` 同时接受或同时拒绝；
//! - 诊断位置与每个节点的 Span 都在源码的字符边界上；
//! - 接受的源码能建立语义模型，能输出 wire、ESTree 与调试树；
//! - 遍历语法树时，每个节点恰好访问一次，同级节点按源码顺序；
//! - 收集的注释不多也不少：换成等长的空白后语法树不变，剩下的 `//` 与 `/*` 只在字面量等文本中；
//! - 每条注释恰好附在一个节点上，位置与同行标志正确，不越过花括号；
//! - 保留的 token 与注释、空白恰好铺满源码，节点的起止都在 token 的边界上；
//! - 把每个节点换成副本、给每个列表增加又删除各项之后，语法树不变；
//! - 恢复解析没有诊断，当且仅当源码被接受，此时语法树相同；否则诊断有序、不重复，包含照常解析的首个
//!   错误，留下的语法树同样满足上面各条，只是可以有不属于任何 token 的内容。
//!
//! 有任何失败时以非零状态退出。两种构建各有用处：dev 构建的栈帧最大，并且执行 `debug_assert`；
//! `CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS=true` 的 release 构建也执行 `debug_assert`，同样的时间能跑
//! 更多用例。

use bumpalo::Bump;
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

#[path = "ts_cases/case.rs"]
#[expect(dead_code, reason = "只用到用例的解码与拆分")]
mod case;
#[path = "fuzz/check.rs"]
mod check;
#[path = "fuzz/corpus.rs"]
mod corpus;
#[path = "fuzz/minimize.rs"]
mod minimize;
#[path = "fuzz/mutate.rs"]
mod mutate;
#[path = "fuzz/worker.rs"]
mod worker;

#[cfg(test)]
#[path = "fuzz/tests.rs"]
mod tests;

use check::{Failure, Setup};
use corpus::Corpus;
use minimize::{Budget, minimize};
use mutate::{Rng, mutate};
use unos_parser::SourceType;
use worker::Checker;

/// 默认的语料目录，以及获取该检出的示例。
const DEFAULT_CORPORA: [(&str, &str); 3] = [
  ("target/test262/test", "test262"),
  ("target/typescript/tsc/testdata/tests/cases", "ts_cases"),
  ("target/parser-test-suite", "estree_snapshots"),
];
/// 失败的输入写到这里。
const OUTPUT_DIR: &str = "target/fuzz";
/// 缩减一个输入的上限。
const MINIMIZE_ATTEMPTS: usize = 5_000;
const MINIMIZE_TIME: Duration = Duration::from_mins(1);

#[derive(Debug)]
struct Args {
  corpora: Vec<PathBuf>,
  cases: u64,
  seed: u64,
  timeout: Duration,
  replay: Option<PathBuf>,
  setup: Setup,
  /// 作为子进程运行，见 `worker` 模块。
  worker: bool,
}

fn parse_args(mut iter: impl Iterator<Item = String>) -> Result<Args, String> {
  let mut args = Args {
    corpora: Vec::new(),
    cases: 20_000,
    seed: 0,
    timeout: Duration::from_secs(20),
    replay: None,
    setup: Setup::default(),
    worker: false,
  };
  while let Some(arg) = iter.next() {
    let mut value = |name: &str| iter.next().ok_or(format!("{name} 缺少参数值"));
    let number = |text: String| {
      text
        .parse()
        .map_err(|_| format!("{arg} 需要非负整数，得到 {text}"))
    };
    match arg.as_str() {
      "--corpus" => args.corpora.push(PathBuf::from(value("--corpus")?)),
      "--cases" => args.cases = number(value("--cases")?)?,
      "--seed" => args.seed = number(value("--seed")?)?,
      "--timeout" => args.timeout = Duration::from_secs(number(value("--timeout")?)?),
      "--replay" => args.replay = Some(PathBuf::from(value("--replay")?)),
      "--module" => args.setup.source_type = SourceType::Module,
      "--commonjs" => args.setup.source_type = SourceType::CommonJs,
      "--proposals" => args.setup.proposals = true,
      "--worker" => args.worker = true,
      other => return Err(format!("未知参数 {other}")),
    }
  }
  if args.corpora.is_empty() {
    args.corpora = DEFAULT_CORPORA
      .iter()
      .map(|(dir, _)| PathBuf::from(dir))
      .collect();
  }
  Ok(args)
}

fn main() -> ExitCode {
  let args = match parse_args(env::args().skip(1)) {
    Ok(args) => args,
    Err(message) => {
      eprintln!("{message}");
      return ExitCode::from(2);
    }
  };
  if args.worker {
    check::record_panics();
    return match worker::with_limited_stack(worker::serve) {
      Ok(()) => ExitCode::SUCCESS,
      Err(_) => ExitCode::FAILURE,
    };
  }
  if let Some(path) = &args.replay {
    return replay(path, args.setup);
  }
  let corpus = match Corpus::collect(&args.corpora) {
    Ok(corpus) => corpus,
    Err(message) => {
      eprintln!("{message}");
      for (dir, example) in DEFAULT_CORPORA {
        if !Path::new(dir).exists() {
          eprintln!("缺少 {dir}：运行 {example} 示例，按它打印的命令获取");
        }
      }
      return ExitCode::from(2);
    }
  };
  match run(&args, &corpus) {
    Ok(true) => ExitCode::SUCCESS,
    Ok(false) => ExitCode::FAILURE,
    Err(message) => {
      eprintln!("{message}");
      ExitCode::from(2)
    }
  }
}

/// 在当前进程检查一个文件。
fn replay(path: &Path, setup: Setup) -> ExitCode {
  let source = match fs::read_to_string(path) {
    Ok(source) => source,
    Err(error) => {
      eprintln!("无法读取 {}：{error}", path.display());
      return ExitCode::from(2);
    }
  };
  let result = worker::with_limited_stack(move || {
    check::check(&source, setup, &mut Bump::new(), |step| eprintln!("{step}"))
  });
  match result {
    Ok(accepted) => {
      println!("通过，{accepted} 种语言接受");
      ExitCode::SUCCESS
    }
    Err(failure) => {
      println!("{}\n{}", failure.kind, failure.detail);
      ExitCode::FAILURE
    }
  }
}

/// 同一种失败第一次出现时的用例，以及出现的次数。
struct Found {
  case: u64,
  count: usize,
}

/// 运行全部用例并打印结果，返回是否没有失败。
fn run(args: &Args, corpus: &Corpus) -> Result<bool, String> {
  let started = Instant::now();
  let executable = env::current_exe().map_err(|error| format!("找不到自身的路径：{error}"))?;
  let command = || {
    let mut command = Command::new(&executable);
    command.arg("--worker");
    command
  };
  let next = AtomicU64::new(0);
  let accepted = AtomicUsize::new(0);
  let found: Mutex<BTreeMap<String, Found>> = Mutex::default();
  let work = || -> Result<(), String> {
    let mut checker = Checker::new(command, args.timeout);
    let mut check = |source: &str, setup| {
      checker
        .check(source, setup)
        .map_err(|error| format!("子进程出错：{error}"))
    };
    loop {
      let case = next.fetch_add(1, Ordering::Relaxed);
      if case >= args.cases {
        return Ok(());
      }
      let mut rng = Rng::for_case(args.seed, case);
      let setup = Setup::from_bits(
        u8::try_from(rng.below(usize::from(Setup::COUNT))).expect("COUNT fits u8"),
      );
      let source = corpus.pick(&mut rng);
      let donor = corpus.pick(&mut rng);
      let source = mutate(&mut rng, &source, &donor);
      let failure = match check(&source, setup)? {
        Ok(languages) => {
          accepted.fetch_add(usize::from(languages > 0), Ordering::Relaxed);
          continue;
        }
        Err(failure) => failure,
      };
      let first = {
        let mut found = found
          .lock()
          .expect("no worker panics while holding the lock");
        let entry = found
          .entry(failure.kind.clone())
          .or_insert(Found { case, count: 0 });
        entry.count += 1;
        entry.count == 1
      };
      if first {
        let budget = Budget {
          attempts: MINIMIZE_ATTEMPTS,
          deadline: Instant::now() + MINIMIZE_TIME,
        };
        let source = minimize(
          &source,
          budget,
          |shorter| matches!(check(shorter, setup), Ok(Err(other)) if other.kind == failure.kind),
        );
        report(&failure, &source, setup, args.seed, case)?;
      }
    }
  };
  let threads = thread::available_parallelism().map_or(1, usize::from);
  thread::scope(|scope| {
    let handles: Vec<_> = (0..threads).map(|_| scope.spawn(work)).collect();
    handles
      .into_iter()
      .try_for_each(|handle| handle.join().expect("workers return their errors"))
  })?;

  let found = found.into_inner().expect("all workers have finished");
  println!(
    "## 模糊测试\n\n语料 {} 个文件，种子 {}，用例 {} 个，其中 {} 个至少有一种语言接受；失败 {} 种。\n",
    corpus.file_count(),
    args.seed,
    args.cases,
    accepted.into_inner(),
    found.len()
  );
  if !found.is_empty() {
    println!("| 失败种类 | 用例数 | 首个用例 |\n|---|---:|---:|");
    for (kind, Found { case, count }) in &found {
      println!("| {kind} | {count} | {case} |");
    }
  }
  eprintln!("用时 {:.1} 秒", started.elapsed().as_secs_f64());
  Ok(found.is_empty())
}

/// 把缩减后的输入写入文件，并打印重放命令。
fn report(
  failure: &Failure,
  source: &str,
  setup: Setup,
  seed: u64,
  case: u64,
) -> Result<(), String> {
  let path = Path::new(OUTPUT_DIR).join(format!("{seed}-{case}.txt"));
  fs::create_dir_all(OUTPUT_DIR)
    .and_then(|()| fs::write(&path, source))
    .map_err(|error| format!("无法写入 {}：{error}", path.display()))?;
  let start: String = source.chars().take(200).collect();
  eprintln!(
    "{}\n  {}\n  {} 字节：{start:?}\n  重放：--replay {}{}{}",
    failure.kind,
    failure.detail,
    source.len(),
    path.display(),
    match setup.source_type {
      SourceType::Script => "",
      SourceType::Module => " --module",
      SourceType::CommonJs => " --commonjs",
    },
    if setup.proposals { " --proposals" } else { "" },
  );
  Ok(())
}
