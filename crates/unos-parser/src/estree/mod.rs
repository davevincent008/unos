//! 把语法树输出为 [ESTree](https://github.com/estree/estree)。
//!
//! JavaScript、JSX、TypeScript、TSX 与声明文件都支持。TypeScript 的共用节点比 JavaScript 多一些字段，
//! 例如 `Identifier` 的 `optional` 与 `typeAnnotation`；JavaScript 与 JSX 的输出没有这些字段。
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
//! 形状只在 `table.rs`（TypeScript 专有的在 `table/typescript.rs`）写一份，由两端共用：
//!
//! - Rust 端由 `json.rs` 解释这张表，写出 JSON；
//! - JavaScript 端的 `js/estree.mjs` 由 `javascript.rs` 从这张表生成，直接创建对象。npm 包的节点表与 TypeScript
//!   类型（`js/nodes.mjs`、`js/nodes.d.ts`）由 `node_types.rs` 从同一张表生成。
//!
//! 两端都读 wire 数据而不读 [`NodeData`](crate::ast::NodeData)，所以核对其中一端也就核对了字段的
//! 位置。AST 没有记录的位置（函数体与 class 体的 `{`、类型注解的 `:` 等）在输出时从相邻节点的末尾起扫描，解析不为
//! 此付出开销；中间只有标点、关键字、空白与注释，总开销与源码长度成正比。
//!
//! # 约定
//!
//! - `start`、`end` 按 UTF-16 码元计，左闭右开；不输出 `loc` 与 `range`。
//! - 括号输出为 `ParenthesizedExpression`，类型中的是 `TSParenthesizedType`；TypeScript-ESTree 不输出
//!   括号。
//! - TypeScript-ESTree 中为 `undefined` 的字段是 `null`：JSON 没有 `undefined`，Oxc 也是如此。例外是没有
//!   体的 `declare module "m";`，它没有 `body` 字段。
//! - 不输出 TypeScript-ESTree 已弃用的别名字段。
//! - `Program` 不含注释，它们由 [`comments_to_json`] 单独输出。
//! - JSON 表示不了的值：正则与 BigInt 的 `value` 是 `null`，内容见 `regex`、`bigint`；超出双精度范围的
//!   数写成 `1e400`；孤立代理项写成 `\ud800` 形式的转义。

mod json;
mod shape;
mod table;

#[cfg(test)]
pub(crate) mod javascript;
#[cfg(test)]
pub(crate) mod node_types;

use crate::WireError;
use crate::ast::Ast;
use crate::syntax::Parsed;
use std::error::Error;
use std::fmt;

/// 语法树无法输出为 ESTree。
#[derive(Debug)]
#[non_exhaustive]
pub enum EstreeError {
  /// 该种节点尚未映射，参数是 [`NodeData`](crate::ast::NodeData) 中的名称。
  Node(&'static str),
  /// 无法编码为 wire 数据。
  Wire(WireError),
}

impl fmt::Display for EstreeError {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Self::Node(name) => write!(f, "ESTree output does not support {name} nodes yet"),
      Self::Wire(error) => error.fmt(f),
    }
  }
}

impl Error for EstreeError {
  fn source(&self) -> Option<&(dyn Error + 'static)> {
    match self {
      Self::Wire(error) => Some(error),
      Self::Node(_) => None,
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
/// 语法树超出 wire 格式的大小上限时返回 [`EstreeError`]。
pub fn to_json(parsed: &Parsed<'_, '_>) -> Result<String, EstreeError> {
  json::write(parsed)
}

/// 把收集到的注释（[`Ast::comments`]）写成 JSON 数组，按源码顺序。
///
/// 每项是 `{ type, value, start, end }`：`type` 为 `"Line"` 或 `"Block"`，`value` 不含起始符与 `*/`，位置
/// 与 [`to_json`] 一样按 UTF-16 码元计。HTML 风格的注释（ES2026 §B.1.1）也是 `"Line"`。
///
/// ```
/// use bumpalo::Bump;
/// use unos_parser::{CommentMode, ParseOptions, estree, parse_with_options};
///
/// let arena = Bump::new();
/// let options = ParseOptions::default().with_comments(CommentMode::Collect);
/// let ast = parse_with_options("a; // b", &arena, options)?;
/// assert_eq!(
///   estree::comments_to_json(&ast),
///   r#"[{"type":"Line","value":" b","start":3,"end":7}]"#
/// );
/// # Ok::<(), unos_parser::ParseError>(())
/// ```
#[must_use]
pub fn comments_to_json(ast: &Ast<'_, '_>) -> String {
  json::write_comments(ast)
}
