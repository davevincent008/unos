//! 一致性运行器（`test262`、`ts_cases` 示例）共用的部分：多线程执行、解析管线、结果种类与统计。

use bumpalo::Bump;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::panic::{self, AssertUnwindSafe};
use std::path::Path;
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};
use unos_parser::{ParseError, ParseErrorKind, ParseOptions, parse_with_options, semantic, syntax};

thread_local! {
  /// 当前线程是否正在 [`catch_panic`] 中。
  static JUDGING: Cell<bool> = const { Cell::new(false) };
}

/// 从源码到早期错误的解析管线。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pipeline {
  /// `parse_with_options`：解析时一并检查作用域。
  Full,
  /// `syntax::parse` 后接 `semantic::check`。
  Staged,
}

impl Pipeline {
  fn parse(self, text: &str, arena: &Bump, options: ParseOptions) -> Result<(), ParseError> {
    match self {
      Self::Full => parse_with_options(text, arena, options).map(|_| ()),
      Self::Staged => semantic::check(&syntax::parse(text, arena, options)?),
    }
  }

  /// 解析一次并与预期比较；`negative` 表示应当以语法错误拒绝。
  pub fn judge(self, text: &str, negative: bool, options: ParseOptions, arena: &Bump) -> Outcome {
    match catch_panic(|| self.parse(text, arena, options)) {
      Err(message) => Outcome::Panic(message),
      Ok(Ok(())) if negative => Outcome::WrongAccept,
      Ok(Ok(())) => Outcome::Pass,
      Ok(Err(error)) if error.kind.is_syntax_error() => {
        if negative {
          Outcome::Pass
        } else {
          Outcome::WrongReject(format!("{:?}: {}", error.kind, error.display_with(text)))
        }
      }
      Ok(Err(error)) => match error.kind {
        ParseErrorKind::Unsupported(kind) => Outcome::Unsupported(format!("{kind:?}")),
        kind => Outcome::Limit(format!("{kind:?}")),
      },
    }
  }
}

/// 运行 `run`，panic 时返回其信息，不打印。
pub fn catch_panic<T>(run: impl FnOnce() -> T) -> Result<T, String> {
  JUDGING.set(true);
  let result = panic::catch_unwind(AssertUnwindSafe(run));
  JUDGING.set(false);
  result.map_err(|payload| panic_message(payload.as_ref()))
}

fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
  payload
    .downcast_ref::<&str>()
    .map(|s| (*s).to_owned())
    .or_else(|| payload.downcast_ref::<String>().cloned())
    .unwrap_or_else(|| "<非字符串 panic>".to_owned())
}

/// 一次解析与预期比较的结果。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
  Pass,
  /// 合法源码被当作语法错误拒绝。
  WrongReject(String),
  /// 应拒绝的源码被接受。
  WrongAccept,
  /// `Unsupported(..)`，载荷是尚未支持的语法种类。
  Unsupported(String),
  /// 实现上限：`SourceTooLarge`、`NestingTooDeep`。
  Limit(String),
  /// 解析器 panic，违反健壮性底线。
  Panic(String),
}

impl Outcome {
  pub fn reason(&self) -> &'static str {
    match self {
      Self::Pass => "通过",
      Self::WrongReject(_) => "误拒（合法源码报语法错误）",
      Self::WrongAccept => "误收（应拒绝却接受）",
      Self::Unsupported(_) => "尚未支持（Unsupported）",
      Self::Limit(_) => "实现上限",
      Self::Panic(_) => "panic",
    }
  }

  pub fn detail(&self) -> &str {
    match self {
      Self::Pass | Self::WrongAccept => "",
      Self::WrongReject(d) | Self::Unsupported(d) | Self::Limit(d) | Self::Panic(d) => d,
    }
  }
}

/// 多线程跑全部用例；有用例超过 `timeout` 时打印路径并以失败退出进程。
///
/// 工作线程使用默认的 2 MiB 栈，与 `DEFAULT_MAX_NESTING_DEPTH` 的设计余量一致。`run` 负责在
/// 每次解析前 `reset` 传入的 arena。
pub fn run_all<T: Send>(
  cases: &[String],
  timeout: Duration,
  run: impl Fn(&str, &mut Bump) -> T + Sync,
) -> Option<Vec<T>> {
  // 解析 panic 由 catch_unwind 记入结果，不打印默认的 panic 信息；运行器自身的 panic 照常打印
  let default_hook = panic::take_hook();
  panic::set_hook(Box::new(move |info| {
    if !JUDGING.get() {
      default_hook(info);
    }
  }));
  let workers = thread::available_parallelism().map_or(4, |n| n.get());
  let next = AtomicUsize::new(0);
  let running: Vec<Mutex<Option<(usize, Instant)>>> =
    (0..workers).map(|_| Mutex::new(None)).collect();
  let mut records: Vec<Option<T>> = (0..cases.len()).map(|_| None).collect();
  let (sender, receiver) = mpsc::channel();
  thread::scope(|scope| {
    for slot in &running {
      let sender = sender.clone();
      let (next, run) = (&next, &run);
      scope.spawn(move || {
        let mut arena = Bump::new();
        loop {
          let index = next.fetch_add(1, Ordering::Relaxed);
          let Some(case) = cases.get(index) else { break };
          *slot.lock().unwrap() = Some((index, Instant::now()));
          let record = run(case, &mut arena);
          *slot.lock().unwrap() = None;
          if sender.send((index, record)).is_err() {
            break;
          }
        }
      });
    }
    drop(sender);
    let mut done = 0;
    while done < cases.len() {
      match receiver.recv_timeout(Duration::from_millis(200)) {
        Ok((index, record)) => {
          records[index] = Some(record);
          done += 1;
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => break,
        Err(mpsc::RecvTimeoutError::Timeout) => {}
      }
      for slot in &running {
        if let Some((index, since)) = *slot.lock().unwrap()
          && since.elapsed() > timeout
        {
          // 卡住的线程无法中止，scope 也会一直等它，只能直接退出进程
          eprintln!("健壮性底线未达成：{} 解析超过 {timeout:?}", cases[index]);
          std::process::exit(1);
        }
      }
    }
  });
  records.into_iter().collect()
}

/// 检出目录的 `HEAD` 提交。
pub fn checkout_commit(dir: &Path) -> Option<String> {
  let output = Command::new("git")
    .arg("-C")
    .arg(dir)
    .args(["rev-parse", "HEAD"])
    .output()
    .ok()?;
  output
    .status
    .success()
    .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// 通过数 / 计入数。
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Tally {
  pub passed: usize,
  pub total: usize,
}

impl Tally {
  pub fn add(&mut self, passed: bool) {
    self.total += 1;
    self.passed += usize::from(passed);
  }

  pub fn percent(self) -> f64 {
    if self.total == 0 {
      0.0
    } else {
      #[expect(clippy::cast_precision_loss, reason = "用例数远小于 2^52")]
      let ratio = self.passed as f64 / self.total as f64;
      ratio * 100.0
    }
  }

  /// 输出“名称、通过、计入、通过率”一行表格。
  pub fn write_row(self, out: &mut String, name: &str) {
    let _ = writeln!(
      out,
      "| {name} | {} | {} | {:.2}% |",
      self.passed,
      self.total,
      self.percent()
    );
  }
}

/// 按计数从大到小排列，计数相同时按键排列。
pub fn sorted_desc<K: Clone + Ord>(map: &BTreeMap<K, usize>) -> Vec<(K, usize)> {
  let mut entries: Vec<_> = map.iter().map(|(k, v)| (k.clone(), *v)).collect();
  entries.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
  entries
}

/// 相对路径的前 `depth` 层目录；文件直接位于更浅的目录时取其所在目录。
pub fn dir_key(rel: &str, depth: usize) -> String {
  let dirs: Vec<&str> = rel.split('/').collect();
  let dirs = &dirs[..dirs.len() - 1];
  dirs[..dirs.len().min(depth.max(1))].join("/")
}
