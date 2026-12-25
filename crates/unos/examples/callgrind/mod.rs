//! 性能对比工具（`bench_ci`、`yuku_compare` 示例）共用的部分：运行子进程与读取 Callgrind 结果。

use std::fs;
use std::path::Path;
use std::process::Command;

/// 运行命令并返回去掉首尾空白的标准输出；失败时附带标准错误。
pub fn run_capture(cmd: &mut Command) -> Result<String, String> {
  let output = cmd
    .output()
    .map_err(|err| format!("failed to run {cmd:?}: {err}"))?;
  if !output.status.success() {
    let stderr = String::from_utf8_lossy(&output.stderr);
    return Err(format!("{cmd:?} exited with {}: {stderr}", output.status));
  }
  String::from_utf8(output.stdout)
    .map(|text| text.trim().to_owned())
    .map_err(|err| format!("non-UTF-8 output from {cmd:?}: {err}"))
}

/// 找不到 Valgrind 时返回安装提示。
pub fn require_valgrind() -> Result<(), String> {
  let available = Command::new("valgrind")
    .arg("--version")
    .output()
    .is_ok_and(|out| out.status.success());
  if available {
    Ok(())
  } else {
    Err("valgrind not found; install it first (e.g. `sudo apt-get install -y valgrind`)".to_owned())
  }
}

/// 读取 Callgrind 输出文件中的总指令数。
pub fn parse_callgrind_summary(path: &Path) -> Result<u64, String> {
  let content = fs::read_to_string(path)
    .map_err(|err| format!("failed to read callgrind file {}: {err}", path.display()))?;
  for line in content.lines() {
    if let Some(rest) = line.strip_prefix("summary:") {
      let first = rest
        .split_whitespace()
        .next()
        .ok_or("empty callgrind summary line")?;
      return first
        .parse::<u64>()
        .map_err(|_| format!("invalid callgrind Ir count: {first:?}"));
    }
  }
  Err(format!("missing `summary:` line in {}", path.display()))
}
