//! 返回 [`Parsed`] 的解析入口，供 [`crate::semantic`] 的后续阶段使用。
//!
//! - [`parse`] 只构造语法树；需要作用域诊断时，将结果传给 [`crate::semantic::check`]。
//! - [`parse_checked`] 与 [`crate::parse_with_options`] 一样一遍完成全部检查，首错顺序相同。

use crate::{ParseError, ParseOptions, ast::Ast, parser::parse_source};
use bumpalo::Bump;

/// 将语言和 Script/Module 上下文与解析结果绑定，供后续阶段使用。
#[derive(Debug)]
pub struct Parsed<'src, 'arena> {
  ast: Ast<'src, 'arena>,
  pub(crate) options: ParseOptions,
  /// 解析时是否遇到可能产生声明冲突的语法，见 `Parser::scope_rules`。
  pub(crate) scope_rules: bool,
  /// heritage 子句中是否有类型引用之外的表达式，见 `State::heritage_expressions`。
  pub(crate) heritage_expressions: bool,
}

impl<'src, 'arena> Parsed<'src, 'arena> {
  /// 借用语法树，可用于遍历或 wire 编码。
  pub fn ast(&self) -> &Ast<'src, 'arena> {
    &self.ast
  }
  /// 消费结果并取出语法树。
  pub fn into_ast(self) -> Ast<'src, 'arena> {
    self.ast
  }
}

/// 返回语法树。JS 声明名的作用域冲突可在树上单独检查。
///
/// ```
/// use bumpalo::Bump;
/// use unos_parser::{Language, ParseOptions, ParseErrorKind, syntax, semantic};
///
/// let arena = Bump::new();
/// let options = ParseOptions::default().with_language(Language::JavaScript);
/// let parsed = syntax::parse("let x; let x;", &arena, options)?;
/// let error = semantic::check(&parsed).unwrap_err();
/// assert!(matches!(error.kind, ParseErrorKind::Redeclaration));
/// assert_eq!(error.offset, 11);
/// # Ok::<(), unos_parser::ParseError>(())
/// ```
///
/// # Errors
/// 返回词法、文法、依赖解析现场的早期错误，以及不支持的语法或实现上限。
pub fn parse<'src, 'arena>(
  source: &'src str,
  arena: &'arena Bump,
  options: ParseOptions,
) -> Result<Parsed<'src, 'arena>, ParseError> {
  let (ast, scope_rules, heritage_expressions) = parse_source::<false>(source, arena, options)?;
  Ok(Parsed {
    ast,
    options,
    scope_rules,
    heritage_expressions,
  })
}

/// 一遍完成解析与全部检查，诊断及其顺序与 [`crate::parse_with_options`] 相同，但返回 [`Parsed`]，
/// 可以继续建立模型。结果已含作用域诊断，再调用 [`crate::semantic::analyze`] 时用默认选项即可。
///
/// ```
/// use bumpalo::Bump;
/// use unos_parser::{Language, ParseOptions, ParseErrorKind, syntax, semantic};
///
/// let arena = Bump::new();
/// let options = ParseOptions::default().with_language(Language::JavaScript);
/// let error = syntax::parse_checked("let x; let x;", &arena, options).unwrap_err();
/// assert!(matches!(error.kind, ParseErrorKind::Redeclaration));
///
/// let parsed = syntax::parse_checked("let x; x;", &arena, options)?;
/// let model = semantic::analyze(&parsed, semantic::AnalyzeOptions::default())?;
/// assert!(!model.scopes().is_empty());
/// # Ok::<(), unos_parser::ParseError>(())
/// ```
///
/// # Errors
/// 与 [`crate::parse_with_options`] 相同。
pub fn parse_checked<'src, 'arena>(
  source: &'src str,
  arena: &'arena Bump,
  options: ParseOptions,
) -> Result<Parsed<'src, 'arena>, ParseError> {
  let (ast, scope_rules, heritage_expressions) = parse_source::<true>(source, arena, options)?;
  Ok(Parsed {
    ast,
    options,
    scope_rules,
    heritage_expressions,
  })
}
