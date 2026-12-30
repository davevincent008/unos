//! 返回 [`Parsed`] 的解析入口，供 [`crate::semantic`] 的后续阶段使用。
//!
//! - [`parse`] 只构造语法树；需要作用域诊断时，将结果传给 [`crate::semantic::check`]。
//! - [`parse_checked`] 与 [`crate::parse_with_options`] 一样一遍完成全部检查，首错顺序相同。
//! - [`parse_recovering`] 出错后继续解析，总是返回语法树和全部诊断。

use crate::{
  ParseError, ParseOptions,
  ast::Ast,
  parser::{SemanticFacts, parse_source, parse_source_recovering},
};
use bumpalo::Bump;

/// 将语言和 Script/Module 上下文与解析结果绑定，供后续阶段使用。
#[derive(Debug)]
pub struct Parsed<'src, 'arena> {
  ast: Ast<'src, 'arena>,
  pub(crate) options: ParseOptions,
  /// 解析时留给语义阶段的记录。
  pub(crate) facts: SemanticFacts,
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
  let (ast, facts) = parse_source::<false>(source, arena, options)?;
  Ok(Parsed {
    ast,
    options,
    facts,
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
  let (ast, facts) = parse_source::<true>(source, arena, options)?;
  Ok(Parsed {
    ast,
    options,
    facts,
  })
}

/// [`parse_recovering`] 的结果。
#[derive(Debug)]
#[non_exhaustive]
pub struct Recovered<'src, 'arena> {
  /// 语法树。有错误时不含无法解析的语句与成员，其余部分可以照常遍历、编码、输出 ESTree 或建立模型，但
  /// 可能有合法源码中没有的组合，例如既没有 `catch` 也没有 `finally` 的 `try`。
  pub parsed: Parsed<'src, 'arena>,
  /// 全部诊断，按位置排序；为空就表示源码合法。同一位置只有最先发现的一条。
  pub diagnostics: Vec<ParseError>,
}

/// 与 [`parse_checked`] 做同样的检查，但出错后继续解析，总是返回语法树和全部诊断。源码合法时，
/// 语法树与 [`parse_checked`] 的相同，用时也相同；有错误时从头再解析一遍。
///
/// - 无法解析的一项整个不在树中，从下一项继续。一项指语句、`switch` 子句，或 class、接口、类型字面量与
///   枚举的成员。
/// - 到源码末尾仍缺少 `}` 时，块、函数体与成员列表就在末尾结束，只报告一次。class 声明缺少 `}`、后面紧跟
///   另一个 class 声明时，在它之前结束。
/// - 不影响语法结构的错误只记下诊断，语句留在树中，例如缺少分号、重复声明、函数外的 `return`、无效的
///   赋值目标。树中没有位置存放的部分（例如第二个 `extends` 子句）不在树中。
/// - 顶层 `await` 等要看完整个文件才能判定的错误，每种只报告最早的一处。
/// - 超出实现上限（[`ParseErrorKind::NestingTooDeep`](crate::ParseErrorKind::NestingTooDeep)、
///   [`ParseErrorKind::SourceTooLarge`](crate::ParseErrorKind::SourceTooLarge)）时不再继续，
///   语法树是空的 `Program`。
///
/// ```
/// use bumpalo::Bump;
/// use unos_parser::{Language, ParseOptions, ast::NodeData, syntax};
///
/// let arena = Bump::new();
/// let options = ParseOptions::default().with_language(Language::JavaScript);
/// let source = "let a = ;\nlet b = 1;\nlet b = 2;";
/// let recovered = syntax::parse_recovering(source, &arena, options);
///
/// let offsets: Vec<u32> = recovered.diagnostics.iter().map(|error| error.offset).collect();
/// assert_eq!(offsets, [8, 25]);
/// // 第一条语句无法解析，留下后两条
/// let ast = recovered.parsed.ast();
/// let NodeData::Program { statements } = ast.data(ast.root()) else {
///   unreachable!("the root is always a program");
/// };
/// assert_eq!(ast.children(statements).len(), 2);
/// ```
pub fn parse_recovering<'src, 'arena>(
  source: &'src str,
  arena: &'arena Bump,
  options: ParseOptions,
) -> Recovered<'src, 'arena> {
  let (ast, facts, diagnostics) = parse_source_recovering(source, arena, options);
  Recovered {
    parsed: Parsed {
      ast,
      options,
      facts,
    },
    diagnostics,
  }
}
