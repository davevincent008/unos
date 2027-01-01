//! 在常驻的 Node 进程中，用 npm 包解析并与 Rust 的结果比较。

use super::process::{NodeProcess, with_thread_node};
use super::{Failure, LANGUAGES, SOURCE_TYPES, Setup};
use std::path::Path;

/// 请求是语言与源类型的序号、开启的提案、是否核对结果、是否保留 token，以及源码、wire、`program`、`comments`、诊断与
/// token。
/// 不一致时，结果的第一行是种类，其余是细节。
///
/// 传给 `createParse` 的绑定同时调用两个绑定，所以选项的编码也在核对范围内。
const SERVER: &str = r#"
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { pathToFileURL } from "node:url";
const root = pathToFileURL(process.argv[1] + "/");
const { createParse } = await import(new URL("parse.mjs", root));
const { bindWasm } = await import(new URL("wasm.mjs", root));
const native = createRequire(root)("./native/unos.node").parse;
const wasm = bindWasm(new WebAssembly.Module(readFileSync(new URL("unos.wasm", root))));

class Mismatch extends Error {
  constructor(kind, detail) {
    super(`${kind}\n${detail}`);
  }
}
let expectedWire;
const parse = createParse((source, options) => {
  const wire = native(source, options);
  for (const [name, actual] of [["原生插件", wire], ["WebAssembly", wasm(source, options)]])
    if (Buffer.compare(actual, expectedWire) !== 0)
      throw new Mismatch(`${name}的字节`, `Rust ${expectedWire.length} 字节，实际 ${actual.length} 字节`);
  return wire;
});

// 首个不同之处及其前后的内容
const compareText = (name, expected, actual) => {
  if (expected === actual) return;
  let at = 0;
  while (expected[at] === actual[at]) at++;
  const near = (text) => JSON.stringify(text.slice(Math.max(0, at - 60), at + 60));
  throw new Mismatch(name, `Rust ${near(expected)}，实际 ${near(actual)}`);
};
// JSON 表示不了的值，写法同 estree::to_json；它以 1e400 表示 Infinity，JSON.parse 会还原
const plain = (key, value) => {
  if (typeof value === "bigint" || value instanceof RegExp) return null;
  return value === Infinity ? "(Number) Infinity" : value;
};
const sorted = (key, value) => {
  value = plain(key, value);
  if (value === null || typeof value !== "object" || Array.isArray(value)) return value;
  return Object.fromEntries(Object.entries(value).sort(([a], [b]) => (a < b ? -1 : 1)));
};
const compareJson = (name, expected, value) => {
  if (expected === JSON.stringify(value, plain)) return;
  // 文本不同时统一写法再比较：键的次序不算差异，数字的写法也不同，例如 1e21 与 1e+21
  const [left, right] = [JSON.parse(expected), value].map((json) => JSON.stringify(json, sorted));
  compareText(name, left, right);
};

const LANGUAGES = ["js", "jsx", "ts", "tsx", "dts"];
const SOURCE_TYPES = ["script", "module", "commonjs"];
const PROPOSALS = ["decorators", "explicit-resource-management", "import-defer", "source-phase-imports"];
for (;;) {
  const { words, parts } = readRequest(5, 6);
  const [language, sourceType, proposals, withResult, keepTokens] = words;
  const [source, wire, program, comments, diagnostics, tokens] = parts;
  expectedWire = wire;
  try {
    const file = parse(decode(source), {
      lang: LANGUAGES[language],
      sourceType: SOURCE_TYPES[sourceType],
      proposals: PROPOSALS.filter((_, index) => (proposals >> index) & 1),
      tokens: keepTokens === 1,
    });
    if (withResult) {
      compareJson("program", decode(program), file.program);
      compareJson("comments", decode(comments), file.comments);
      const lines = file.diagnostics.map(({ start, message }) => `${start} ${message}\n`);
      compareText("diagnostics", decode(diagnostics), lines.join(""));
      const list = file.tokens;
      const rows = Array.from({ length: list.length }, (_, i) =>
        `${list.start(i)} ${list.end(i)} ${+list.newlineBefore(i)} ${+list.escaped(i)} ${list.text(i)}\n`);
      compareText("tokens", decode(tokens), rows.join(""));
    }
    reply(true, "");
  } catch (error) {
    reply(false, error instanceof Mismatch ? error.message : `抛出异常\n${error.stack}`);
  }
}
"#;

/// Rust 的结果。
#[derive(Debug)]
pub struct Expected {
  pub program: String,
  pub comments: String,
  /// 见 [`super::describe_diagnostics`]。
  pub diagnostics: String,
  /// 见 [`super::describe_tokens`]。
  pub tokens: String,
}

/// 用 `package` 中的两个绑定解析 `source`，与 Rust 的字节 `wire` 比较；有 `result` 时也比较 `parse` 的结果。
pub fn compare(
  package: &Path,
  source: &str,
  setup: Setup,
  wire: &[u8],
  result: Option<&Expected>,
) -> Result<(), Failure> {
  let words = [
    index_in(&LANGUAGES, &setup.language),
    index_in(&SOURCE_TYPES, &setup.source_type),
    setup.proposals,
    u32::from(result.is_some()),
    u32::from(setup.tokens),
  ];
  let [program, comments, diagnostics, tokens] = result.map_or([""; 4], |result| {
    [
      &result.program,
      &result.comments,
      &result.diagnostics,
      &result.tokens,
    ]
    .map(String::as_str)
  });
  let parts = [
    source.as_bytes(),
    wire,
    program.as_bytes(),
    comments.as_bytes(),
    diagnostics.as_bytes(),
    tokens.as_bytes(),
  ];
  let start = || NodeProcess::start(SERVER, package);
  let (ok, text) =
    with_thread_node(start, |node| node.request(&words, &parts)).map_err(|detail| Failure {
      kind: "Node 进程".to_owned(),
      detail,
    })?;
  if ok {
    return Ok(());
  }
  let (kind, detail) = text.split_once('\n').unwrap_or((&text, ""));
  Err(Failure {
    kind: kind.to_owned(),
    detail: detail.to_owned(),
  })
}

/// `value` 在脚本中同名列表里的序号。
fn index_in<T: PartialEq>(all: &[T], value: &T) -> u32 {
  let index = all.iter().position(|item| item == value);
  index
    .and_then(|index| u32::try_from(index).ok())
    .expect("列表包含全部取值")
}
