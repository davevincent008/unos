//! npm 包 `unos` 的绑定：Node.js 原生插件（`node.rs`）与 WebAssembly（`wasm.rs`）。
//!
//! 两者提供同一个操作：解析一份源码，返回含语法树、注释、诊断与 token（按需）的 wire 数据，由 `js/estree.mjs` 与
//! `js/tokens.mjs` 读取。这里只有绑定，没有解析逻辑。

// 公开这个模块：napi 的宏在测试构建中不注册导出函数，否则它们会被报告为从未使用。
#[cfg(not(target_family = "wasm"))]
pub mod node;
#[cfg(target_family = "wasm")]
mod wasm;

use bumpalo::Bump;
use unos_parser::{CommentMode, Language, ParseOptions, Proposals, SourceType, syntax};

/// 解析 `source`，返回 [`syntax::Recovered::to_wire_bytes`] 的输出。`options` 见 [`decode_options`]。
fn parse(source: &str, options: u32) -> Result<Vec<u8>, String> {
  let options = decode_options(options).ok_or("invalid options")?;
  let arena = Bump::new();
  syntax::parse_recovering(source, &arena, options)
    .to_wire_bytes()
    .map_err(|error| error.to_string())
}

/// 由 `js/parse.mjs` 的 `encodeOptions` 编码：第 0–2 位是语言，第 3–4 位是源类型，第 5–8 位是提案，
/// 第 9 位表示保留 token。
///
/// `max_nesting_depth` 固定用默认值，不向 JavaScript 公开。
fn decode_options(bits: u32) -> Option<ParseOptions> {
  let language = match bits & 0b111 {
    0 => Language::JavaScript,
    1 => Language::Jsx,
    2 => Language::TypeScript,
    3 => Language::Tsx,
    4 => Language::TypeScriptDeclaration,
    _ => return None,
  };
  let source_type = match bits >> 3 & 0b11 {
    0 => SourceType::Script,
    1 => SourceType::Module,
    2 => SourceType::CommonJs,
    _ => return None,
  };
  let mut proposals = Proposals::NONE;
  for (index, proposal) in [
    Proposals::EXPLICIT_RESOURCE_MANAGEMENT,
    Proposals::DECORATORS,
    Proposals::SOURCE_PHASE_IMPORTS,
    Proposals::IMPORT_DEFER,
  ]
  .into_iter()
  .enumerate()
  {
    if bits >> (5 + index) & 1 == 1 {
      proposals = proposals.union(proposal);
    }
  }
  if bits >> 10 != 0 {
    return None;
  }
  Some(
    ParseOptions::default()
      .with_language(language)
      .with_source_type(source_type)
      .with_proposals(proposals)
      .with_comments(CommentMode::Collect)
      .with_tokens(bits >> 9 & 1 == 1),
  )
}
