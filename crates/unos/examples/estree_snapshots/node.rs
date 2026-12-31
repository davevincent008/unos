//! 在常驻的 Node 进程中调用 `js/estree.mjs`。

use super::process::{NodeProcess, with_thread_node};
use std::path::Path;
use unos_parser::{Language, ParseOptions, SourceType, syntax::Parsed};

/// 请求是是否 Module、语言在 `LANGUAGES` 中的序号，以及 wire 与源码；结果是 JSON 或错误信息。
///
/// JSON 表示不了的值按快照的写法写成带前缀的字符串。
const SERVER: &str = r#"
import { pathToFileURL } from "node:url";
const { toComments, toEstree } = await import(pathToFileURL(process.argv[1]));
const plain = (key, value) => {
  if (typeof value === "bigint") return `(BigInt) ${value}n`;
  if (value instanceof RegExp) return `(RegExp) ${value}`;
  if (value === Infinity) return "(Number) Infinity";
  return value;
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
