//! 在常驻的 Node 进程中调用 `js/estree.mjs`，用 `js/walk.mjs` 遍历生成的树，并用 `js/build.mjs` 重建每个节点。

use super::process::{NodeProcess, with_thread_node};
use std::path::Path;
use unos_parser::{Language, ParseOptions, SourceType, syntax::Parsed};

/// 请求是是否 Module、语言在 `LANGUAGES` 中的序号，以及 wire 与源码；结果是 JSON 或错误信息。
///
/// JSON 表示不了的值按快照的写法写成带前缀的字符串。`walk` 有遗漏、重复或次序不对，或
/// `b` 重建的节点不同时，也返回错误信息。
const SERVER: &str = r#"
import { pathToFileURL } from "node:url";
const url = pathToFileURL(process.argv[1]);
const { toComments, toEstree } = await import(url);
const { walk } = await import(new URL("walk.mjs", url));
const { b } = await import(new URL("build.mjs", url));
const { CHILD_KEYS, OPTIONAL_KEYS } = await import(new URL("nodes.mjs", url));
const plain = (key, value) => {
  if (typeof value === "bigint") return `(BigInt) ${value}n`;
  if (value instanceof RegExp) return `(RegExp) ${value}`;
  if (value === Infinity) return "(Number) Infinity";
  return value;
};
// 去掉可以省略的字段后，`b` 补上的须与解析结果相同。空值都去掉，不看默认值是什么，才能发现写错的默认值。
const isEmptyList = (value) => Array.isArray(value) && value.length === 0;
const isEmpty = (value) => value === null || value === false || isEmptyList(value);
const isSame = (a, b) => a === b || (isEmptyList(a) && isEmptyList(b));
const REQUIRED = { __proto__: null, Literal: "value", MemberExpression: "computed" };
const DERIVED = { __proto__: null, ArrowFunctionExpression: "expression", TSModuleDeclaration: "global", UnaryExpression: "prefix" };
const checkBuild = (node) => {
  const { type, ...fields } = node;
  for (const key in fields)
    if ((isEmpty(fields[key]) && key !== REQUIRED[type]) || key === DERIVED[type]) delete fields[key];
  const built = b[type](fields);
  for (const key in built)
    if (!isSame(built[key], node[key])) throw new Error(`build: ${type}.${key} 与解析结果不同`);
  for (const key in node)
    if (!(key in built) && !isEmpty(node[key])) throw new Error(`build: ${type} 缺少 ${key}`);
};
// 每个节点恰好访问一次，兄弟节点按源码顺序。全部节点由各字段的值得出，不依赖 CHILD_KEYS。
const checkWalk = (program) => {
  const nodes = new Set();
  const stack = [program];
  while (stack.length > 0) {
    const value = stack.pop();
    if (value === null || typeof value !== "object" || value instanceof RegExp) continue;
    if (typeof value.type === "string") {
      if (nodes.has(value)) throw new Error(`walk: ${value.type} 是两个位置共用的对象`);
      nodes.add(value);
      checkBuild(value);
      for (const key of CHILD_KEYS[value.type] ?? [])
        if (value[key] === null && !OPTIONAL_KEYS[value.type]?.includes(key))
          throw new Error(`walk: ${value.type}.${key} 为 null，但没有列入 OPTIONAL_KEYS`);
    }
    for (const item of Object.values(value)) stack.push(item);
  }
  const starts = new Map();
  walk(program, {
    enter(node, { parent, key }) {
      if (!nodes.delete(node)) throw new Error(`walk: ${node.type} 被访问多次`);
      if (node.start < starts.get(parent)) throw new Error(`walk: ${parent.type}.${key} 的次序不对`);
      starts.set(parent, node.start);
    },
  });
  for (const node of nodes) throw new Error(`walk: 没有访问 ${node.type}`);
};
const LANGUAGES = ["js", "jsx", "ts", "tsx", "dts"];
for (;;) {
  const { words: [isModule, language], parts: [wire, bytes] } = readRequest(2, 2);
  const source = decode(bytes);
  try {
    const options = {
      language: LANGUAGES[language],
      sourceType: isModule ? "module" : "script",
    };
    const program = toEstree(wire, source, options);
    checkWalk(program);
    reply(true, JSON.stringify({ program, comments: toComments(wire, source) }, plain));
  } catch (error) {
    reply(false, String(error.stack));
  }
}
"#;

/// `toEstree` 与 `toComments` 的结果，写成 `{ program, comments }` 的 JSON。
pub fn estree(
  parsed: &Parsed<'_, '_>,
  source: &str,
  options: ParseOptions,
) -> Result<String, String> {
  let wire = parsed.ast().to_wire_bytes();
  let wire = wire.map_err(|error| error.to_string())?;
  let is_module = u32::from(options.source_type == SourceType::Module);
  let language: u32 = match options.language {
    Language::JavaScript => 0,
    Language::Jsx => 1,
    Language::TypeScript => 2,
    Language::Tsx => 3,
    Language::TypeScriptDeclaration => 4,
  };
  let start = || {
    let module = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../js/estree.mjs");
    NodeProcess::start(SERVER, &module)
  };
  let (ok, text) = with_thread_node(start, |node| {
    node.request(&[is_module, language], &[&wire, source.as_bytes()])
  })?;
  if ok { Ok(text) } else { Err(text) }
}
