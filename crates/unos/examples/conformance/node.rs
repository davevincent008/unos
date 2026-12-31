//! 常驻的 Node 进程：反复调用同一段脚本，免去每个文件启动一次 Node 的开销。

use std::cell::RefCell;
use std::io::{self, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

/// 各个脚本共用的开头，与 [`NodeProcess::request`] 的格式一致：
///
/// - `readRequest(words, parts)` 读一个请求，返回 `words` 个 u32 与 `parts` 段内容；输入结束时退出进程；
/// - `reply(ok, text)` 写回结果。
const PRELUDE: &str = r#"
import { readSync, writeSync } from "node:fs";
const read = (size) => {
  const bytes = new Uint8Array(size);
  for (let at = 0; at < size; ) {
    const count = readSync(0, bytes, at, size - at);
    if (count === 0) process.exit(0);
    at += count;
  }
  return bytes;
};
const write = (bytes) => {
  for (let at = 0; at < bytes.length; ) at += writeSync(1, bytes, at);
};
const readRequest = (words, parts) => {
  const header = [...new Uint32Array(read((words + parts) * 4).buffer)];
  return { words: header.slice(0, words), parts: header.slice(words).map(read) };
};
const reply = (ok, text) => {
  const body = new TextEncoder().encode(text);
  write(new Uint8Array(new Uint32Array([ok ? 1 : 0, body.length]).buffer));
  write(body);
};
const decode = (bytes) => new TextDecoder("utf-8", { ignoreBOM: true }).decode(bytes);
"#;

#[derive(Debug)]
pub struct NodeProcess {
  child: Child,
  stdin: ChildStdin,
  stdout: BufReader<ChildStdout>,
}

impl NodeProcess {
  /// 启动 Node 并运行 `script`，`path` 是它的 `process.argv[1]`。`script` 是 ES 模块，循环调用
  /// `readRequest` 与 `reply`。
  pub fn start(script: &str, path: &Path) -> Result<Self, String> {
    let mut child = Command::new("node")
      .args(["--input-type=module", "--eval"])
      .arg(format!("{PRELUDE}{script}"))
      .arg("--")
      .arg(path)
      .stdin(Stdio::piped())
      .stdout(Stdio::piped())
      .spawn()
      .map_err(|error| format!("无法启动 node：{error}"))?;
    let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
      return Err("node 没有标准输入输出".to_owned());
    };
    Ok(Self {
      child,
      stdin,
      stdout: BufReader::new(stdout),
    })
  }

  /// 发送一个请求，返回 `reply` 的两个参数。请求依次是 `words`、各段内容的字节数、各段内容。
  pub fn request(&mut self, words: &[u32], parts: &[&[u8]]) -> io::Result<(bool, String)> {
    for word in words {
      self.stdin.write_all(&word.to_ne_bytes())?;
    }
    for part in parts {
      let size = u32::try_from(part.len()).map_err(io::Error::other)?;
      self.stdin.write_all(&size.to_ne_bytes())?;
    }
    for part in parts {
      self.stdin.write_all(part)?;
    }
    self.stdin.flush()?;
    let mut word = [0; 4];
    self.stdout.read_exact(&mut word)?;
    let ok = u32::from_ne_bytes(word) == 1;
    self.stdout.read_exact(&mut word)?;
    let mut text = vec![0; u32::from_ne_bytes(word) as usize];
    self.stdout.read_exact(&mut text)?;
    let text = String::from_utf8(text).map_err(io::Error::other)?;
    Ok((ok, text))
  }
}

impl Drop for NodeProcess {
  fn drop(&mut self) {
    // 只结束自己启动的进程。
    let _ = self.child.kill();
    let _ = self.child.wait();
  }
}

/// 使用当前线程的 Node 进程，首次使用时以 `start` 启动；`run` 出错后丢弃，下次重新启动。
pub fn with_thread_node<T>(
  start: impl FnOnce() -> Result<NodeProcess, String>,
  run: impl FnOnce(&mut NodeProcess) -> io::Result<T>,
) -> Result<T, String> {
  thread_local! {
    static NODE: RefCell<Option<NodeProcess>> = const { RefCell::new(None) };
  }
  NODE.with_borrow_mut(|slot| {
    let mut node = match slot.take() {
      Some(node) => node,
      None => start()?,
    };
    let result = run(&mut node).map_err(|error| format!("与 node 通信失败：{error}"))?;
    *slot = Some(node);
    Ok(result)
  })
}
