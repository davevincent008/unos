//! 构建 npm 包 `js/` 所需的两个二进制文件：原生插件 `native/unos.node` 与 `unos.wasm`。
//!
//! 用法：
//!   `cargo run --release --locked -p unos --example build_npm -- [--native] [--wasm]`
//!
//! 不带选项时两个都构建。原生插件只适用于当前平台。WebAssembly 需要先安装编译目标：
//!   `rustup target add wasm32-unknown-unknown`

use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const WASM_TARGET: &str = "wasm32-unknown-unknown";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Artifact {
  Native,
  Wasm,
}

impl Artifact {
  /// Cargo 的输出，相对于构建目录。
  fn built(self) -> PathBuf {
    match self {
      Self::Native => {
        let (prefix, suffix) = (env::consts::DLL_PREFIX, env::consts::DLL_SUFFIX);
        PathBuf::from(format!("release/{prefix}unos_js{suffix}"))
      }
      Self::Wasm => Path::new(WASM_TARGET).join("release/unos_js.wasm"),
    }
  }

  /// npm 包中的位置，相对于 `js/`。
  fn packaged(self) -> &'static str {
    match self {
      Self::Native => "native/unos.node",
      Self::Wasm => "unos.wasm",
    }
  }
}

fn parse_args(args: impl Iterator<Item = String>) -> Result<Vec<Artifact>, String> {
  let mut artifacts = Vec::new();
  for arg in args {
    artifacts.push(match arg.as_str() {
      "--native" => Artifact::Native,
      "--wasm" => Artifact::Wasm,
      other => return Err(format!("未知参数：{other}")),
    });
  }
  if artifacts.is_empty() {
    artifacts = vec![Artifact::Native, Artifact::Wasm];
  }
  Ok(artifacts)
}

fn build(artifact: Artifact, root: &Path, target_dir: &Path) -> Result<(), String> {
  let mut cargo = Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
  cargo
    .current_dir(root)
    .args(["rustc", "--release", "--locked", "-p", "unos-js", "--lib"])
    .arg("--target-dir")
    .arg(target_dir);
  if artifact == Artifact::Wasm {
    cargo.args(["--target", WASM_TARGET]);
  }
  // 只去掉最终文件的符号，依赖与其他 release 构建共用。
  cargo.args(["--", "-C", "strip=symbols"]);
  let status = cargo
    .status()
    .map_err(|error| format!("无法启动 cargo：{error}"))?;
  if !status.success() {
    let hint = match artifact {
      Artifact::Native => String::new(),
      Artifact::Wasm => format!("；缺少编译目标时先运行 rustup target add {WASM_TARGET}"),
    };
    return Err(format!("cargo 以 {status} 退出{hint}"));
  }

  let from = target_dir.join(artifact.built());
  let to = root.join("js").join(artifact.packaged());
  let copied = install(&from, &to);
  let size = copied.map_err(|error| format!("{} → {}：{error}", from.display(), to.display()))?;
  println!("js/{}：{} KiB", artifact.packaged(), size / 1024);
  Ok(())
}

/// 先删除旧文件再复制：就地改写会破坏正在使用它的 Node.js 进程。
fn install(from: &Path, to: &Path) -> std::io::Result<u64> {
  if let Some(parent) = to.parent() {
    fs::create_dir_all(parent)?;
  }
  if to.exists() {
    fs::remove_file(to)?;
  }
  fs::copy(from, to)
}

fn main() -> ExitCode {
  let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
  let target_dir = env::var_os("CARGO_TARGET_DIR").unwrap_or_else(|| OsString::from("target"));
  let target_dir = root.join(target_dir);
  let result = parse_args(env::args().skip(1)).and_then(|artifacts| {
    artifacts
      .into_iter()
      .try_for_each(|artifact| build(artifact, &root, &target_dir))
  });
  match result {
    Ok(()) => ExitCode::SUCCESS,
    Err(message) => {
      eprintln!("build_npm: {message}");
      ExitCode::FAILURE
    }
  }
}

#[cfg(test)]
mod tests {
  use super::{Artifact, parse_args};

  #[test]
  fn builds_both_unless_told_otherwise() {
    let parse = |args: &[&str]| parse_args(args.iter().map(|arg| (*arg).to_owned()));
    assert_eq!(parse(&[]), Ok(vec![Artifact::Native, Artifact::Wasm]));
    assert_eq!(parse(&["--wasm"]), Ok(vec![Artifact::Wasm]));
    assert!(parse(&["--wsam"]).is_err());
  }
}
