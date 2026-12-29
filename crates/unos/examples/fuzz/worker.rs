//! 在子进程中运行检查。
//!
//! 栈溢出会中止整个进程，`catch_unwind` 拦不住；死循环的线程也无法终止。所以检查放在子进程里，父进程
//! 看到它中止或超时后重启一个。
//!
//! 请求：选项 1 字节、源码长度 4 字节（小端）、源码。回应：每进入一步写一行 `at <步骤>`，最后一行是
//! `ok <接受的语言数>` 或 `fail <种类>\t<细节>`。

use super::check::{Failure, Setup, check};
use bumpalo::Bump;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

/// 运行检查的线程的栈大小。
///
/// 默认嵌套上限按 2 MiB 线程栈设计。这里取 1.75 MiB，与 `unos-parser` 的
/// `every_nesting_form_fits_the_debug_stack_budget` 测试相同：Windows 的 debug 栈帧比 Linux 约大 8%。
const STACK_SIZE: usize = 7 * 256 * 1024;

/// 在栈大小为 [`STACK_SIZE`] 的线程上运行 `run`。
pub fn with_limited_stack<T: Send + 'static>(run: impl FnOnce() -> T + Send + 'static) -> T {
  thread::Builder::new()
    .name("check".to_owned())
    .stack_size(STACK_SIZE)
    .spawn(run)
    .expect("the check thread starts")
    .join()
    .expect("checks catch their own panics")
}

/// 子进程的主循环：读一个请求，写一个回应，直到标准输入关闭。
///
/// # Errors
///
/// 父进程关闭了管道，或请求不完整。
pub fn serve() -> io::Result<()> {
  let mut input = io::stdin().lock();
  let mut output = io::stdout().lock();
  let mut arena = Bump::new();
  let mut source = Vec::new();
  loop {
    let mut header = [0; 5];
    match input.read_exact(&mut header) {
      Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
      result => result?,
    }
    let [setup, length @ ..] = header;
    source.resize(u32::from_le_bytes(length) as usize, 0);
    input.read_exact(&mut source)?;
    let text = str::from_utf8(&source).map_err(io::Error::other)?;
    // 标准输出按行刷新，中止之前写的行父进程都能读到
    let result = check(text, Setup::from_bits(setup), &mut arena, |step| {
      let _ = writeln!(output, "at {step}");
    });
    match result {
      Ok(accepted) => writeln!(output, "ok {accepted}")?,
      Err(Failure { kind, detail }) => {
        writeln!(
          output,
          "fail {}\t{}",
          kind.escape_debug(),
          detail.escape_debug()
        )?;
      }
    }
  }
}

/// 一个运行中的子进程。
struct Process {
  child: Child,
  input: ChildStdin,
  lines: Receiver<String>,
}

impl Process {
  fn start(command: &mut Command) -> io::Result<Self> {
    let mut child = command
      .stdin(Stdio::piped())
      .stdout(Stdio::piped())
      // 只有栈溢出时运行时打印的信息，缩减时会重复很多次；重放时能看到
      .stderr(Stdio::null())
      .spawn()?;
    let input = child.stdin.take().expect("stdin is piped");
    let output = child.stdout.take().expect("stdout is piped");
    // 管道的读取不能限时，由单独的线程读取后转发；子进程结束时线程随之结束
    let (sender, lines) = mpsc::channel();
    thread::spawn(move || {
      for line in BufReader::new(output).lines().map_while(Result::ok) {
        if sender.send(line).is_err() {
          break;
        }
      }
    });
    Ok(Self {
      child,
      input,
      lines,
    })
  }
}

impl Drop for Process {
  fn drop(&mut self) {
    // 已经结束的进程不需要终止，此时的错误可以忽略
    let _ = self.child.kill();
    let _ = self.child.wait();
  }
}

/// 把源码交给子进程检查；子进程中止或超时后，下一次检查会重新启动它。
pub struct Checker<F> {
  command: F,
  timeout: Duration,
  process: Option<Process>,
}

impl<F: Fn() -> Command> Checker<F> {
  /// `command` 给出启动子进程的命令；一次检查超过 `timeout` 视为卡死。
  pub fn new(command: F, timeout: Duration) -> Self {
    Self {
      command,
      timeout,
      process: None,
    }
  }

  /// 检查 `source`，返回接受它的语言数或失败。
  ///
  /// # Errors
  ///
  /// 子进程无法启动，或回应不符合协议。
  pub fn check(&mut self, source: &str, setup: Setup) -> io::Result<Result<usize, Failure>> {
    let mut process = match self.process.take() {
      Some(process) => process,
      None => Process::start(&mut (self.command)())?,
    };
    let length = u32::try_from(source.len()).map_err(io::Error::other)?;
    let mut request = vec![setup.bits()];
    request.extend_from_slice(&length.to_le_bytes());
    request.extend_from_slice(source.as_bytes());
    // 子进程中止时写入也会失败；原因由下面读取回应时得出
    let _ = process.input.write_all(&request);

    let deadline = Instant::now() + self.timeout;
    let mut step = "启动".to_owned();
    loop {
      let left = deadline.saturating_duration_since(Instant::now());
      let line = match process.lines.recv_timeout(left) {
        Ok(line) => line,
        Err(RecvTimeoutError::Timeout) => {
          return Ok(Err(Failure {
            kind: format!("超时：{step}"),
            detail: format!("超过 {:?}", self.timeout),
          }));
        }
        Err(RecvTimeoutError::Disconnected) => {
          let status = process.child.wait()?;
          return Ok(Err(Failure {
            kind: format!("进程中止：{step}"),
            detail: format!("{status}，多为耗尽线程栈"),
          }));
        }
      };
      let (word, rest) = line.split_once(' ').unwrap_or((&line, ""));
      let result = match word {
        "at" => {
          rest.clone_into(&mut step);
          continue;
        }
        "ok" => Ok(rest.parse().map_err(io::Error::other)?),
        "fail" => {
          let (kind, detail) = rest.split_once('\t').unwrap_or((rest, ""));
          Err(Failure {
            kind: kind.to_owned(),
            detail: detail.to_owned(),
          })
        }
        _ => return Err(io::Error::other(format!("无法识别的回应：{line}"))),
      };
      self.process = Some(process);
      return Ok(result);
    }
  }
}
