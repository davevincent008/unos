//! 把语法树输出为 [ESTree](https://github.com/estree/estree)。
//!
//! 目前支持 JavaScript 与 JSX，TypeScript 的节点尚未映射。
//!
//! ```
//! use bumpalo::Bump;
//! use unos_parser::{Language, ParseOptions, estree, syntax};
//!
//! let arena = Bump::new();
//! let options = ParseOptions::default().with_language(Language::JavaScript);
//! let parsed = syntax::parse("a;", &arena, options)?;
//! assert_eq!(
//!   estree::to_json(&parsed)?,
//!   concat!(
//!     r#"{"type":"Program","start":0,"end":2,"sourceType":"script","hashbang":null,"body":["#,
//!     r#"{"type":"ExpressionStatement","start":0,"end":2,"expression":"#,
//!     r#"{"type":"Identifier","start":0,"end":1,"name":"a"}}]}"#,
//!   )
//! );
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # 结构
//!
//! 形状只在 `table.rs` 写一份，由两端共用：
//!
//! - Rust 端由 `json.rs` 解释这张表，写出 JSON；
//! - JavaScript 端的 `js/estree.mjs` 由 `javascript.rs` 从这张表生成，直接创建对象。
//!
//! 两端都读 wire 数据而不读 [`NodeData`](crate::ast::NodeData)，所以核对其中一端也就核对了字段的
//! 位置。AST 没有记录的位置（函数体与 class 体的 `{` 等）在输出时从相邻节点的末尾起扫描，解析不为
//! 此付出开销；中间只有标点、关键字、空白与注释，总开销与源码长度成正比。
//!
//! # 约定
//!
//! - `start`、`end` 按 UTF-16 码元计，左闭右开；不输出 `loc` 与 `range`。
//! - 括号输出为 `ParenthesizedExpression`。
//! - 不含注释。
//! - JSON 表示不了的值：正则与 BigInt 的 `value` 是 `null`，内容见 `regex`、`bigint`；超出双精度范围的
//!   数写成 `1e400`；孤立代理项写成 `\ud800` 形式的转义。

mod json;
mod shape;
mod table;

#[cfg(test)]
pub(crate) mod javascript;

use crate::syntax::Parsed;
use crate::{Language, WireError};
use std::error::Error;
use std::fmt;

/// 语法树无法输出为 ESTree。
#[derive(Debug)]
#[non_exhaustive]
pub enum EstreeError {
  /// 尚不支持该语言。
  Language(Language),
  /// 该种节点尚未映射，参数是 [`NodeData`](crate::ast::NodeData) 中的名称。
  Node(&'static str),
  /// 无法编码为 wire 数据。
  Wire(WireError),
}

impl fmt::Display for EstreeError {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Self::Language(language) => write!(f, "ESTree output does not support {language:?} yet"),
      Self::Node(name) => write!(f, "ESTree output does not support {name} nodes yet"),
      Self::Wire(error) => error.fmt(f),
    }
  }
}

impl Error for EstreeError {
  fn source(&self) -> Option<&(dyn Error + 'static)> {
    match self {
      Self::Wire(error) => Some(error),
      Self::Language(_) | Self::Node(_) => None,
    }
  }
}

impl From<WireError> for EstreeError {
  fn from(error: WireError) -> Self {
    Self::Wire(error)
  }
}

/// 把整棵语法树写成 ESTree 的 JSON，根是 `Program`。
///
/// # Errors
///
/// 语言是 TypeScript（包括 TSX 与声明文件），或语法树超出 wire 格式的大小上限时返回 [`EstreeError`]。
pub fn to_json(parsed: &Parsed<'_, '_>) -> Result<String, EstreeError> {
  // TypeScript 的共用节点多出一些字段，不能按 JavaScript 的形状输出。
  let language = parsed.options.language;
  if language.is_typescript() {
    return Err(EstreeError::Language(language));
  }
  json::write(parsed)
}
