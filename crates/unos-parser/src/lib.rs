//! A JavaScript and TypeScript parser with an arena-backed flat AST.
//!
//! [`parse`] uses TypeScript mode by default. To use JavaScript mode, pass
//! `ParseOptions::default().with_language(Language::JavaScript)` to [`parse_with_options`];
//! JSX, TSX, and declaration files have their own [`Language`] variants.
//! Use [`ParseOptions::with_source_type`] with [`SourceType::Module`] for Module code and
//! [`SourceType::CommonJs`] for CommonJS modules.
//! [`syntax::parse_checked`] runs the same one-pass check and returns [`syntax::Parsed`], which
//! [`semantic::analyze`] accepts. [`syntax::parse_recovering`] continues after errors and returns a
//! tree with every diagnostic.
//! [`traverse::traverse`] visits the nodes of an AST in source order, and
//! [`traverse::traverse_mut`] can edit them on the way.
//! [`ParseOptions::with_comments`] keeps the comments, and [`CommentMode::Attach`] gives each one to
//! a node. [`ParseOptions::with_tokens`] keeps the tokens.
//! Input whose validity the parser cannot decide reports [`ParseErrorKind::Unsupported`]; see
//! [`ParseErrorKind::is_syntax_error`].
//! The source and the arena must both outlive the AST.
//!
//! ```
//! use bumpalo::Bump;
//! use unos_parser::{ast::NodeData, parse};
//!
//! let arena = Bump::new();
//! let ast = parse("interface Person { name: string }", &arena)?;
//! assert!(matches!(ast.data(ast.root()), NodeData::Program { .. }));
//! assert_eq!(&ast.to_wire_bytes()?[..4], b"RYA1");
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

pub mod ast;
mod ast_children;
mod ast_edit;
mod ast_tree;
mod comments;
pub mod estree;
mod nodes;
mod parser;
pub mod position;
pub mod semantic;
pub mod syntax;
pub mod traverse;
mod wire;

pub use parser::{
  CommentMode, ContextualKeyword, Language, ParseError, ParseErrorKind, ParseOptions, Proposals,
  RegExpError, SourceType, TokenKind, UnsupportedSyntax, parse, parse_with_options,
};
pub use position::{LineIndex, Location};
pub use wire::WireError;

/// [`ParseOptions::max_nesting_depth`] 的默认值：表达式最多嵌套的层数。
///
/// 计数规则见 [`ParseOptions::max_nesting_depth`]，示例见 [`parse_with_options`]。每深入一层都会多占一段线程栈，
/// `256` 让 debug 构建在 2 MiB 的线程栈上也有余量。
pub const DEFAULT_MAX_NESTING_DEPTH: u32 = 256;

/// [`ast::NodeTree::max_depth`] 的默认值：调试视图最多展开的节点层数。
///
/// AST 深度不受 [`DEFAULT_MAX_NESTING_DEPTH`] 约束（左结合长链会形成同样深的左子树），
/// 所以调试打印另设上限。`js/read.mjs` 的 `--max-depth` 默认值与它一致。
pub const DEFAULT_TREE_DEPTH: u32 = 256;

#[cfg(test)]
mod tests;
