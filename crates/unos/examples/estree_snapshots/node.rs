//! 常驻的 Node 进程：反复调用 `js/estree.mjs`，免去每个文件启动一次 Node 的开销。

use std::io::{BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use unos_parser::{Language, ParseOptions, SourceType, syntax::Parsed};

/// 从标准输入读请求，向标准输出写结果，直到输入结束。
///
/// 请求是四个 u32（wire 与源码的字节数、是否 Module、语言在 `LANGUAGES` 中的序号）加两段内容；结果是是否成功（u32）、字节数与
/// JSON 或错误信息。JSON 表示不了的值按快照的写法写成带前缀的字符串。
const SERVER: &str = r#"
import { readSync, writeSync } from "node:fs";
import { pathToFileURL } from "node:url";
const { toComments, toEstree } = await import(pathToFileURL(process.argv[1]));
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
const plain = (key, value) => {
  if (typeof value === "bigint") return `(BigInt) ${value}n`;
  if (value instanceof RegExp) return `(RegExp) ${value}`;
  if (value === Infinity) return "(Number) Infinity";
  return value;
};
const LANGUAGES = ["js", "jsx", "ts", "tsx", "dts"];
for (;;) {
  const [wireSize, sourceSize, isModule, language] = new Uint32Array(read(16).buffer);
  const wire = read(wireSize);
  const source = new TextDecoder("utf-8", { ignoreBOM: true }).decode(read(sourceSize));
  let ok = 1;
  let text;
  try {
    const options = {
      language: LANGUAGES[language],
      sourceType: isModule ? "module" : "script",
    };
    const program = toEstree(wire, source, options);
    text = JSON.stringify({ program, comments: toComments(wire, source) }, plain);
  } catch (error) {
    ok = 0;
    text = String(error.stack);
  }
  const body = new TextEncoder().encode(text);
  write(new Uint8Array(new Uint32Array([ok, body.length]).buffer));
  write(body);
}
"#;

pub struct NodeProcess {
  child: Child,
  stdin: ChildStdin,
  stdout: BufReader<ChildStdout>,
}

impl NodeProcess {
  pub fn start() -> Result<Self, String> {
    let module = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../js/estree.mjs");
    let mut child = Command::new("node")
      .args(["--input-type=module", "--eval", SERVER, "--"])
      .arg(module)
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

  /// `toEstree` 与 `toComments` 的结果，写成 `{ program, comments }` 的 JSON。
  pub fn estree(
    &mut self,
    parsed: &Parsed<'_, '_>,
    source: &str,
    options: ParseOptions,
  ) -> Result<String, String> {
    let wire = parsed.ast().to_wire_bytes();
    let wire = wire.map_err(|error| error.to_string())?;
    let (ok, text) = self
      .request(&wire, source, options)
      .map_err(|error| format!("与 node 通信失败：{error}"))?;
    if ok { Ok(text) } else { Err(text) }
  }

  fn request(
    &mut self,
    wire: &[u8],
    source: &str,
    options: ParseOptions,
  ) -> std::io::Result<(bool, String)> {
    let size = |len: usize| u32::try_from(len).map_err(std::io::Error::other);
    self.stdin.write_all(&size(wire.len())?.to_ne_bytes())?;
    self.stdin.write_all(&size(source.len())?.to_ne_bytes())?;
    let is_module = u32::from(options.source_type == SourceType::Module);
    self.stdin.write_all(&is_module.to_ne_bytes())?;
    let language: u32 = match options.language {
      Language::JavaScript => 0,
      Language::Jsx => 1,
      Language::TypeScript => 2,
      Language::Tsx => 3,
      Language::TypeScriptDeclaration => 4,
    };
    self.stdin.write_all(&language.to_ne_bytes())?;
    self.stdin.write_all(wire)?;
    self.stdin.write_all(source.as_bytes())?;
    self.stdin.flush()?;
    let mut word = [0; 4];
    self.stdout.read_exact(&mut word)?;
    let ok = u32::from_ne_bytes(word) == 1;
    self.stdout.read_exact(&mut word)?;
    let mut text = vec![0; u32::from_ne_bytes(word) as usize];
    self.stdout.read_exact(&mut text)?;
    let text = String::from_utf8(text).map_err(std::io::Error::other)?;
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
