mod annotations;
mod checkpoint;
mod class;
mod class_modifiers;
mod declarations;
mod error;
mod error_kind;
mod exports;
mod expression;
mod failure;
mod function;
mod identifier;
mod jsx;
mod jsx_entities;
mod lexer;
mod module_attributes;
pub(crate) mod names;
mod next_declaration;
mod numeric_literal;
mod pattern;
mod private_names;
mod recovery;
mod regexp;
pub(crate) mod scope;
mod script_await;
mod statement;
mod statement_modifiers;
mod string_literal;
mod token_kind;
mod type_members;
mod type_operators;
mod type_parameters;
mod types;
mod typescript;

use crate::DEFAULT_MAX_NESTING_DEPTH;
use crate::ast::{Ast, NodeData, NodeId, NodeRange, Span, TextRef};
use crate::comments;
use bumpalo::{Bump, collections::Vec as ArenaVec};
use checkpoint::Checkpoint;
pub use error::{ParseError, UnsupportedSyntax};
pub use error_kind::{ContextualKeyword, ParseErrorKind};
use failure::{Failed, FailureSlot};
use function::FunctionHead;
use identifier::{Contextual, NameRole, decode_identifier_into, is_name_token, validate_name};
use lexer::{CommentSink, Lexer, Rescan, Token};
use names::NameKey;
use pattern::CoverError;
use recovery::{Attempt, Recovery};
pub use regexp::RegExpError;
use scope::Declarations;
use script_await::{AwaitPass, AwaitReparse};
use statement::BodyKind;
use string_literal::{LoneSurrogate, Wtf8Sink, decode_string_into};
pub(crate) use string_literal::{TemplateProblem, string_has_lone_surrogate, template_problem};
pub use token_kind::TokenKind;

/// 源码语言，由 [`ParseOptions::language`] 选择；默认 TypeScript。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
  JavaScript,
  /// 带 JSX 的 JavaScript（`.jsx`；tsc 也这样解析 `.js` 文件）：在 [`Self::JavaScript`] 之上解析 JSX
  /// 元素与 Fragment（<https://facebook.github.io/jsx/>，tsc 的 `LanguageVariantJSX`）。表达式开头的 `<`
  /// 总是开始 JSX，也不识别 Annex B 的 HTML 风格注释。
  ///
  /// 排在 [`Self::JavaScript`] 之后，[`Self::is_typescript`] 只需一次比较。
  Jsx,
  #[default]
  TypeScript,
  /// TypeScript 声明文件（`.d.ts`、`.d.mts`、`.d.cts` 与 `.d.*.ts`）：整个文件是 ambient 上下文，顶层
  /// 只能有声明（tsc parser.go `parseSourceFileWorker` 按扩展名置 `NodeFlagsAmbient`）。解析器不看
  /// 文件名，由调用方选择。
  ///
  /// 文件是否为模块只看其中有没有 import、export 声明或 `import.meta`，不受 [`SourceType`] 影响：
  /// tsc 的 `moduleDetection: force` 与 `.d.mts` 扩展名都不使声明文件成为模块（ast/parseoptions.go
  /// `GetExternalModuleIndicatorOptions`）。
  TypeScriptDeclaration,
  /// 带 JSX 的 TypeScript（`.tsx`）：在 [`Self::TypeScript`] 之上解析 JSX。没有尖括号类型断言
  /// `<T>x`；`<T,>(x) => x`、`<T extends U>(x) => x` 等形式才是泛型箭头函数（tsc parser.go
  /// `isParenthesizedArrowFunctionExpressionWorker` 的 JSX 分支），其余表达式开头的 `<` 开始 JSX。
  Tsx,
}

impl Language {
  /// 是否为 TypeScript，包括声明文件与 TSX。
  #[inline]
  #[must_use]
  pub const fn is_typescript(self) -> bool {
    !matches!(self, Self::JavaScript | Self::Jsx)
  }

  /// 是否解析 JSX：[`Self::Jsx`] 与 [`Self::Tsx`]。
  #[inline]
  #[must_use]
  pub const fn is_jsx(self) -> bool {
    matches!(self, Self::Jsx | Self::Tsx)
  }
}

/// 整份源码要按普通脚本（Script）、ES 模块（Module）还是 CommonJS 模块来解析
///
/// 由 [`ParseOptions::source_type`] 指定；默认 Script。
///
/// 比如文件顶层声明了一个变量 var await = 1; Script模式下能通过，Module模式下报语法错误
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SourceType {
  /// Script（ES2026 §16.1）。JavaScript 模式下是非严格代码；TypeScript 模式始终严格。
  #[default]
  Script,
  /// Module（ES2026 §16.2）：始终是严格模式代码，`await` 不能用作名称（ES2026 §13.1.1）。
  ///
  /// TypeScript 模式对应 tsc 把文件当作 ES 模块的情况（例如 `moduleDetection: force` 或
  /// `.mts` 文件）。tsc 只在模块顶层保留 `await`，函数参数和函数体内仍可用作名称
  /// （`tsc/internal/binder/binder.go` 的 `checkContextualIdentifier`）。
  Module,
  /// CommonJS 模块。ECMA-262 没有定义它，以 Node.js 的模块包装函数为准
  /// （<https://nodejs.org/api/modules.html#the-module-wrapper>）：整份源码是一个普通函数的函数体，形参是
  /// `exports`、`require`、`module`、`__filename` 与 `__dirname`，默认是非严格代码。
  ///
  /// 所以与 [`Self::Script`] 相比，顶层可以有 `return`、`new.target` 与 `using` 声明，而 `let`、`const`、
  /// `class` 不能与这五个形参同名（ES2026 §15.2.1）。其余规则相同，`import`、`export` 声明仍是错误。
  ///
  /// 只对 JavaScript 起作用。TypeScript 模式与 [`Self::Script`] 相同：不论模块格式，tsc 都拒绝顶层的
  /// `return`（TS1108，`tsc/internal/checker/checker.go` 的 `checkReturnStatement`）。
  CommonJs,
}

/// ES2026 之后的语言提案，由 [`ParseOptions::proposals`] 选择；默认都不开启。
///
/// 开关只影响 JavaScript 模式：关闭时严格按 ES2026 判定，提案语法是语法错误；开启后按提案
/// 的文法接受。TypeScript 模式不看开关：tsc `main` 的 parser（`tsc/internal/parser/parser.go`）
/// 无条件解析这些语法，见各常量。
///
/// 名称与 Test262 `features.txt` 的 feature 一致。
///
/// ```
/// use unos_parser::{ParseOptions, Proposals};
///
/// let options = ParseOptions::default()
///   .with_proposals(Proposals::DECORATORS.union(Proposals::IMPORT_DEFER));
/// assert!(options.proposals.contains(Proposals::DECORATORS));
/// assert!(!options.proposals.contains(Proposals::EXPLICIT_RESOURCE_MANAGEMENT));
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Proposals(u8);

impl Proposals {
  /// 不开启任何提案：JavaScript 模式即 ES2026。
  pub const NONE: Self = Self(0);
  /// `using`、`await using` 声明（Test262 `explicit-resource-management`，
  /// <https://github.com/tc39/proposal-explicit-resource-management>）。tsc：`isUsingDeclaration`。
  pub const EXPLICIT_RESOURCE_MANAGEMENT: Self = Self(1);
  /// 装饰器 `@`（Test262 `decorators`，<https://github.com/tc39/proposal-decorators>）。tsc：
  /// `parseModifiersEx` 的 `allowDecorators`。
  pub const DECORATORS: Self = Self(1 << 1);
  /// `import source x from …` 与 `import.source(…)`（Test262 `source-phase-imports`，
  /// <https://github.com/tc39/proposal-source-phase-imports>）。tsc：
  /// `currentImportPhaseModifier`、`parseImportMetaPropertyName`。
  pub const SOURCE_PHASE_IMPORTS: Self = Self(1 << 2);
  /// `import defer * as ns from …` 与 `import.defer(…)`（Test262 `import-defer`，
  /// <https://github.com/tc39/proposal-defer-import-eval>）。tsc 同上。
  pub const IMPORT_DEFER: Self = Self(1 << 3);
  /// 以上全部。
  pub const ALL: Self = Self(0b1111);

  /// 两组提案的并集。
  #[must_use]
  pub const fn union(self, other: Self) -> Self {
    Self(self.0 | other.0)
  }

  /// 去掉 `other` 中的提案。
  #[must_use]
  pub const fn difference(self, other: Self) -> Self {
    Self(self.0 & !other.0)
  }

  /// 是否包含 `other` 中的全部提案。
  #[must_use]
  pub const fn contains(self, other: Self) -> bool {
    self.0 & other.0 == other.0
  }
}

/// 怎样处理注释，由 [`ParseOptions::comments`] 选择。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum CommentMode {
  /// 不收集。
  #[default]
  None,
  /// 收集到 [`Ast::comments`]。
  Collect,
  /// 同 [`Self::Collect`]，另外把每条注释附到一个节点上，由 [`Ast::comments_of`] 取得。
  ///
  /// 一条注释在某个节点之内、在它的两个相邻子节点之间时，按以下顺序选择，写入
  /// [`Comment::position`](crate::ast::Comment::position)：
  ///
  /// 1. 与后一个子节点在同一行，附在它之前；
  /// 2. 与前一个子节点在同一行，附在它之后；
  /// 3. 有后一个子节点，附在它之前；
  /// 4. 有前一个子节点，附在它之后；
  /// 5. 两边都没有，附在所在的节点之内。
  ///
  /// 括号限制了选择的范围，因为函数体与参数列表等没有单独的节点：
  ///
  /// - 花括号把两边隔开：`function f(a) { /* b */ }` 中的注释不附到 `a` 上，而是在函数之内；
  /// - `)` 之前有前一个子节点时，不附到 `)` 之后：`function f(a /* b */): T {}` 中的注释在 `a` 之后。
  ///
  /// 数组的空位、模板的文本与 JSX 文本不承载注释；`< /* a */ >…</>` 这样写在标签中的注释在 Fragment
  /// 之内。
  Attach,
}

/// 解析配置；[`Default`] 给出 [`parse`] 使用的默认值。
///
/// 以后会增加字段，crate 外从 [`Default`] 开始用 `with_*` 方法设置。
///
/// ```
/// use unos_parser::{Language, ParseOptions, SourceType};
///
/// let options = ParseOptions::default()
///   .with_language(Language::JavaScript)
///   .with_source_type(SourceType::Module);
/// assert_eq!(options.language, Language::JavaScript);
/// assert_eq!(options.source_type, SourceType::Module);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ParseOptions {
  /// 表达式和嵌套语句最多嵌套的层数，默认 [`DEFAULT_MAX_NESTING_DEPTH`]；绝大多数调用方无须设置。
  ///
  /// 上限只计嵌套层数（括号分组、前置运算的操作数、块语句、`if`、函数体等），与文件大小无关；
  /// 左结合运算链和成员、调用链不累计层数，完整计数规则见 README。超过上限返回
  /// [`ParseErrorKind::NestingTooDeep`]，不会耗尽调用栈。
  ///
  /// 默认值使 debug 构建在 2 MiB 线程栈上也有余量；调高时须由调用方保证线程栈
  /// 足够大，否则深层输入可能让进程因栈溢出而终止。
  pub max_nesting_depth: u32,

  /// 源码语言，默认 [`Language::TypeScript`]。用 [`Language::JavaScript`] 选择 JavaScript 模式。
  pub language: Language,

  /// 目标符号，默认 [`SourceType::Script`]。
  pub source_type: SourceType,

  /// JavaScript 模式开启的 ES2026 之后的提案，默认 [`Proposals::NONE`]。
  pub proposals: Proposals,

  /// 怎样处理注释，默认 [`CommentMode::None`]。
  pub comments: CommentMode,

  /// 是否保留全部 token，默认 `false`。保留时由 [`Ast::tokens`] 取得。
  pub tokens: bool,
}

impl ParseOptions {
  /// 顶层是否为 CommonJS 包装函数的函数体，见 [`SourceType::CommonJs`]。
  pub(crate) fn has_module_wrapper(self) -> bool {
    self.source_type == SourceType::CommonJs && !self.language.is_typescript()
  }
}

impl Default for ParseOptions {
  fn default() -> Self {
    Self {
      max_nesting_depth: DEFAULT_MAX_NESTING_DEPTH,
      language: Language::default(),
      source_type: SourceType::default(),
      proposals: Proposals::NONE,
      comments: CommentMode::None,
      tokens: false,
    }
  }
}

impl ParseOptions {
  /// 设置 [`Self::max_nesting_depth`]。
  #[must_use]
  pub const fn with_max_nesting_depth(mut self, max_nesting_depth: u32) -> Self {
    self.max_nesting_depth = max_nesting_depth;
    self
  }

  /// 设置 [`Self::language`]。
  #[must_use]
  pub const fn with_language(mut self, language: Language) -> Self {
    self.language = language;
    self
  }

  /// 设置 [`Self::source_type`]。
  #[must_use]
  pub const fn with_source_type(mut self, source_type: SourceType) -> Self {
    self.source_type = source_type;
    self
  }

  /// 设置 [`Self::proposals`]。
  #[must_use]
  pub const fn with_proposals(mut self, proposals: Proposals) -> Self {
    self.proposals = proposals;
    self
  }

  /// 设置 [`Self::comments`]。
  #[must_use]
  pub const fn with_comments(mut self, comments: CommentMode) -> Self {
    self.comments = comments;
    self
  }

  /// 设置 [`Self::tokens`]。
  #[must_use]
  pub const fn with_tokens(mut self, tokens: bool) -> Self {
    self.tokens = tokens;
    self
  }
}

/// 用 TypeScript 模式解析 `source`字符串，等价于向 [`parse_with_options`] 传入 [`ParseOptions::default()`]。
///
/// # Errors
///
/// 与 [`parse_with_options`] 相同。
pub fn parse<'src, 'arena>(
  source: &'src str,
  arena: &'arena Bump,
) -> Result<Ast<'src, 'arena>, ParseError> {
  parse_with_options(source, arena, ParseOptions::default())
}

/// 按 `options` 解析 `source`。
///
/// # Errors
///
/// 遇到第一个诊断就返回 [`ParseError`]，其中包含错误种类和字节偏移。
///
/// 源码超过`u32::MAX` 字节时返回 [`ParseErrorKind::SourceTooLarge`]
///
/// 表达式嵌套超过 [`ParseOptions::max_nesting_depth`] 时返回 [`ParseErrorKind::NestingTooDeep`]。
///
/// ```
/// use bumpalo::Bump;
/// use unos_parser::{parse_with_options, ParseErrorKind, ParseOptions};
///
/// let arena = Bump::new();
/// let options = ParseOptions::default().with_max_nesting_depth(2);
/// // 最外层表达式计一层，括号再加一层
/// assert!(parse_with_options("var x = (1);", &arena, options).is_ok());
/// let error = parse_with_options("var x = ((1));", &arena, options).unwrap_err();
/// assert_eq!(error.kind, ParseErrorKind::NestingTooDeep { limit: 2 });
/// ```
///
/// 用 [`ParseOptions::with_language`] 设为 [`Language::JavaScript`] 可选择 JavaScript 模式。
///
/// ```
/// use bumpalo::Bump;
/// use unos_parser::{parse_with_options, Language, ParseOptions};
///
/// let arena = Bump::new();
/// let options = ParseOptions::default().with_language(Language::JavaScript);
/// assert!(parse_with_options("interface Person { name: string }", &arena, options).is_err());
/// ```
pub fn parse_with_options<'src, 'arena>(
  source: &'src str,
  arena: &'arena Bump,
  options: ParseOptions,
) -> Result<Ast<'src, 'arena>, ParseError> {
  parse_source::<true>(source, arena, options).map(|(ast, ..)| ast)
}

/// 解析源码，返回语法树和 [`SemanticFacts`]。`CHECK` 为假时不做作用域查重，由 [`crate::semantic::check`] 在树上补做。
pub(crate) fn parse_source<'src, 'arena, const CHECK: bool>(
  source: &'src str,
  arena: &'arena Bump,
  options: ParseOptions,
) -> Result<(Ast<'src, 'arena>, SemanticFacts), ParseError> {
  if source.len() > u32::MAX as usize {
    return Err(ParseError {
      offset: 0,
      kind: ParseErrorKind::SourceTooLarge,
    });
  }
  if options.tokens {
    parse_source_as::<CHECK, true>(source, arena, options)
  } else {
    parse_source_as::<CHECK, false>(source, arena, options)
  }
}

/// [`parse_source`] 按 [`ParseOptions::tokens`] 分派之后的部分，`source` 的长度已检查。
fn parse_source_as<'src, 'arena, const CHECK: bool, const TOKENS: bool>(
  source: &'src str,
  arena: &'arena Bump,
  options: ParseOptions,
) -> Result<(Ast<'src, 'arena>, SemanticFacts), ParseError> {
  let mut parser = Parser::<CHECK, TOKENS>::new(source, arena, options);
  let start = parser.checkpoint();
  match parser.run(start) {
    Ok(()) => Ok(parser.into_output(arena)),
    Err(failed) => Err(parser.failure.take(failed)),
  }
}

/// 解析源码，总是返回语法树，并返回全部诊断，见 [`crate::syntax::parse_recovering`]。
pub(crate) fn parse_source_recovering<'src, 'arena>(
  source: &'src str,
  arena: &'arena Bump,
  options: ParseOptions,
) -> (Ast<'src, 'arena>, SemanticFacts, Vec<ParseError>) {
  if source.len() > u32::MAX as usize {
    // 位置放不进 `u32`，语法树建立在空的源码上
    let (ast, facts, mut diagnostics) = parse_source_recovering(&source[..0], arena, options);
    diagnostics.push(ParseError {
      offset: 0,
      kind: ParseErrorKind::SourceTooLarge,
    });
    return (ast, facts, diagnostics);
  }
  if options.tokens {
    parse_source_recovering_as::<true>(source, arena, options)
  } else {
    parse_source_recovering_as::<false>(source, arena, options)
  }
}

/// [`parse_source_recovering`] 按 [`ParseOptions::tokens`] 分派之后的部分：先照常解析，失败后才从头
/// 再走带恢复的一遍，合法的源码因此没有额外开销。
fn parse_source_recovering_as<'src, 'arena, const TOKENS: bool>(
  source: &'src str,
  arena: &'arena Bump,
  options: ParseOptions,
) -> (Ast<'src, 'arena>, SemanticFacts, Vec<ParseError>) {
  let mut parser = Parser::<true, TOKENS>::new(source, arena, options);
  let start = parser.checkpoint();
  let Err(failed) = parser.run(start) else {
    let (ast, facts) = parser.into_output(arena);
    return (ast, facts, Vec::new());
  };
  let first = parser.failure.take(failed);
  let mut parser = parser.into_recovering(start);
  let mut diagnostics = parser.run_recovering();
  debug_assert!(
    !diagnostics.is_empty(),
    "the recovering pass finds an error whenever the first pass does: {first:?}"
  );
  if diagnostics.is_empty() {
    diagnostics.push(first);
  }
  let (mut ast, facts) = parser.into_output(arena);
  if !options.tokens {
    ast.discard_tokens_from(0);
  }
  (ast, facts, diagnostics)
}

/// 解析之后从任意 token 边界起查找下一个 token：[`crate::estree`] 由此得到 AST 没有记录的位置。
pub(crate) struct TokenFinder<'src> {
  lexer: Lexer<'src, 'src>,
  source_len: usize,
}

impl<'src> TokenFinder<'src> {
  /// `source` 与 `options` 须与解析时相同。
  pub(crate) fn new(source: &'src str, options: ParseOptions) -> Self {
    Self {
      lexer: source_lexer(source, options, None),
      source_len: source.len(),
    }
  }

  /// `offset` 之后第一个 token 的范围，跳过空白与注释；没有时是源码末尾的空范围。
  pub(crate) fn next(&self, offset: u32) -> Span {
    match self.lexer.at_offset(offset as usize).next() {
      Ok(token) => token.span,
      Err(_) => Span::from_source_offsets(self.source_len, self.source_len),
    }
  }
}

/// `comments` 是收集注释的位置，不收集时为 `None`。
fn source_lexer<'src, 'arena>(
  source: &'src str,
  options: ParseOptions,
  comments: Option<&'arena CommentSink<'arena>>,
) -> Lexer<'src, 'arena> {
  Lexer::new(source)
    .with_comments(comments)
    .with_html_comments(
      options.language == Language::JavaScript && options.source_type != SourceType::Module,
    )
    .with_decorators(
      options.language.is_typescript() || options.proposals.contains(Proposals::DECORATORS),
    )
}

impl<'src, 'arena, const CHECK: bool, const TOKENS: bool> Parser<'src, 'arena, CHECK, TOKENS> {
  /// 位于源码开头、尚未读入首个 token 的解析器。调用方已检查源码长度不超过 `u32::MAX`。
  fn new(source: &'src str, arena: &'arena Bump, options: ParseOptions) -> Self {
    let comments = match options.comments {
      CommentMode::None => None,
      CommentMode::Collect | CommentMode::Attach => {
        Some(&*arena.alloc(CommentSink::new(ArenaVec::new_in(arena))))
      }
    };
    let mut ast = Ast::new(source, arena);
    if TOKENS {
      ast.reserve_tokens();
    }
    Self {
      lexer: source_lexer(source, options, comments),
      state: State::initial(options),
      ast,
      scratch: Scratch::default(),
      options,
      failure: FailureSlot::default(),
      reparse: AwaitReparse::default(),
      recovery: None,
      #[cfg(test)]
      hooks: checkpoint::Hooks::default(),
    }
  }

  /// 从源码开头 `start` 照常解析，遇到首个错误就停止。
  #[cfg_attr(not(debug_assertions), inline(always))]
  fn run(&mut self, start: Checkpoint) -> Result<(), Failed> {
    // 因为初始化的token是eof，所以这里先前进一步
    let result = self.advance().and_then(|()| self.program());
    if self.reparse.requested || (result.is_err() && self.options.language.is_typescript()) {
      return self.reparse_top_level_await(start, result);
    }
    result
  }

  /// 照常解析失败后，换成带恢复的解析器，回到源码开头 `start`。AST 与暂存栈的缓冲继续使用，不重复
  /// 占用 arena。
  #[cold]
  fn into_recovering(mut self, start: Checkpoint) -> Parser<'src, 'arena, true, true> {
    self.rewind(start);
    self.forget_failed_speculation();
    if !TOKENS {
      self.ast.reserve_tokens();
    }
    Parser {
      lexer: self.lexer,
      state: self.state,
      ast: self.ast,
      scratch: self.scratch,
      options: self.options,
      failure: self.failure,
      reparse: AwaitReparse::default(),
      recovery: Some(Box::default()),
      #[cfg(test)]
      hooks: self.hooks,
    }
  }

  /// 从源码开头解析整个文件，记下全部诊断，见 [`recovery`]。超出实现上限时语法树是空的 `Program`。
  #[cold]
  fn run_recovering(&mut self) -> Vec<ParseError> {
    let start = self.checkpoint();
    let mut result = self.first_token().and_then(|()| self.program());
    // 与 `Parser::reparse_top_level_await` 相同的各遍，诊断以最后一遍为准
    while result.is_ok() && self.reparse.requested {
      let pass = match self.reparse.pass {
        AwaitPass::Normal => AwaitPass::Detect,
        AwaitPass::Detect | AwaitPass::Reparse => AwaitPass::Reparse,
      };
      self.restart_recovery();
      result = self.await_pass(start, pass);
    }
    let mut diagnostics = self.take_diagnostics();
    if let Err(failed) = result {
      let limit = self.failure.take(failed);
      debug_assert!(
        !limit.kind.is_syntax_error(),
        "syntax errors are settled by the statement list: {limit:?}"
      );
      let index = diagnostics.partition_point(|error| error.offset <= limit.offset);
      diagnostics.insert(index, limit);
      self.rewind(start);
      self.skip_to_end();
      self.finish_program(self.scratch.list.len());
    }
    diagnostics
  }

  /// 解析成功后取出结果，附上注释与 token。
  #[cfg_attr(not(debug_assertions), inline(always))]
  fn into_output(mut self, arena: &'arena Bump) -> (Ast<'src, 'arena>, SemanticFacts) {
    if let Some(comments) = self.lexer.comments() {
      let mut comments = comments.replace(ArenaVec::new_in(arena));
      if self.options.comments == CommentMode::Attach {
        let attached = comments::attach(&self.ast, &mut comments, arena);
        self.ast.set_node_comments(attached);
      }
      self.ast.set_comments(comments);
    }
    if TOKENS {
      // `Eof` 不会被消费
      self.ast.push_token(self.state.current_token.into());
    }
    (self.ast, self.state.facts)
  }
}

/// 语句与表达式的上下文标志，打包在四个字节里。
///
/// 函数边界、循环体、`switch` 与 `for` 头部各自设置或清除其中几位，结束时整体恢复外层的值
/// （见 [`Parser::with_context`]），保存与恢复都只是一次 `u32` 的读写。名称规则（严格模式、
/// `await`、`yield` 能否作名称）也由这里的位决定，见 [`validate_name`]。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Context(u32);

impl Context {
  /// 位于函数的参数或函数体内。TypeScript 枚举的成员也置位：tsc 把枚举看作非顶层的容器，见
  /// [`Parser::script_await`]。
  const FUNCTION: Self = Self(1);
  /// 位于循环体内、且中间没有函数边界：不带标签的 `break`、`continue` 只在此时合法。
  const ITERATION: Self = Self(1 << 1);
  /// 位于 `switch` 的 CaseBlock 内、且中间没有函数边界：不带标签的 `break` 此时也合法。
  const SWITCH: Self = Self(1 << 2);
  /// `[~In]`（ES2026 §5.1.5 文法参数）：`for` 头部的初始化项不把 `in` 当作二元运算符，留给
  /// for-in。括号、实参、计算成员和条件表达式的 `?` 分支恢复为 `[+In]`，见
  /// [`Parser::with_in_allowed`]。
  const DISALLOW_IN: Self = Self(1 << 3);
  /// 严格模式代码：TypeScript 模式始终严格，JavaScript 的 Module 也是（ES2026 §11.2.2）。
  /// 跨越函数边界保留。
  const STRICT: Self = Self(1 << 4);
  /// JavaScript 的 Module：`await` 在全文都不能用作名称（ES2026 §13.1.1），跨越函数边界保留。
  /// TypeScript 不设这一位：tsc 只在模块顶层保留 `await`（binder.go 的
  /// `checkContextualIdentifier` 与 ast/utilities.go 的 `IsInTopLevelContext`）。
  const MODULE: Self = Self(1 << 5);
  /// `[Await]`（ES2026 §5.1.5 文法参数）：`await` 不能用作名称，可能开始 AwaitExpression。
  /// 在 Module 顶层、async 函数体和 async 箭头函数中设置；普通函数和普通箭头函数的体清除它。
  const AWAIT: Self = Self(1 << 6);
  /// `[Yield]`（ES2026 §5.1.5 文法参数）：`yield` 不能用作名称，开始 YieldExpression。在
  /// generator 的参数与函数体中设置；普通函数、箭头函数的体清除它。
  const YIELD: Self = Self(1 << 7);
  /// `new.target` 可以出现（ES2026 §16.1.1、§16.2.1 的早期错误不进入普通函数）：位于普通函数
  /// 或方法的参数与函数体内。箭头函数沿用外层的值（§15.3 箭头函数没有自己的 `new.target`）。
  const NEW_TARGET: Self = Self(1 << 8);
  /// 位于 class 字段的初始值中（ES2026 §15.7 FieldDefinition 的 Initializer），中间没有函数边界。
  /// 只有 TypeScript 读取它，用来选择 AwaitExpression 的诊断，见 `Parser::ts_await_expression`。
  /// 普通函数与箭头函数的边界都清除它。
  const CLASS_FIELD: Self = Self(1 << 9);
  /// JavaScript：`arguments` 不能作 IdentifierReference（ES2026 §15.7.1 的 ContainsArguments，由
  /// `validate_name` 的严格规则检查；class 代码总是严格）：
  /// 位于 class 字段初始值或 static 块中，中间没有普通函数边界。箭头函数沿用外层的值（ContainsArguments
  /// 进入箭头函数）。TypeScript 不设这一位：tsc 的 TS2815 来自 checker 的普通诊断。
  const NO_ARGUMENTS: Self = Self(1 << 10);
  /// JavaScript：`super.x`、`super[x]` 可以出现（ES2026 §13.3.7 SuperProperty）：位于对象或 class
  /// 的方法、class 字段初始值或 static 块中，中间没有普通函数边界（§15.2.1、§16.1.1 的 Contains
  /// SuperProperty 不进入方法）。箭头函数沿用外层的值。
  const SUPER_PROPERTY: Self = Self(1 << 11);
  /// JavaScript：`super(…)` 可以出现（ES2026 §15.7.1 HasDirectSuper）：位于派生类（有 `extends`）
  /// 的 constructor 中，中间没有普通函数边界。箭头函数沿用外层的值。
  const SUPER_CALL: Self = Self(1 << 12);
  /// 位于 class 的 static 块中，中间没有函数边界（含箭头函数）：块体在 `[+Await]` 中解析，
  /// `await` 不能作名称，但不能有 AwaitExpression 与 `for await`（ES2026 §15.7.1 ContainsAwait）。
  /// 嵌套 class 的字段初始值与方法清除它（Contains 不进入类体，计算属性名除外）。
  const STATIC_BLOCK: Self = Self(1 << 13);
  /// TypeScript 的 ambient 上下文（tsc 的 `NodeFlagsAmbient`）：`declare` 修饰的声明与 ambient
  /// 模块声明的体中，跨越函数边界保留。函数可以没有函数体、不能有函数体，初始值受限，严格模式的
  /// 保留词可以作名称（binder.go 的 `checkContextualIdentifier` 跳过 ambient 节点）。声明文件
  /// （[`Language::TypeScriptDeclaration`]）从顶层开始就置位。
  const AMBIENT: Self = Self(1 << 14);
  /// TypeScript：类型之后的 `extends` 不开始条件类型（tsc 的
  /// `NodeFlagsDisallowConditionalTypesContext`）：位于条件类型的 `extends` 类型或 `infer` 的约束中，
  /// 中间没有括号之类的分隔。
  const NO_CONDITIONAL_TYPE: Self = Self(1 << 15);
  /// TypeScript：位于某个条件类型的 `extends` 类型中，不论中间隔了什么类型；`infer` 只能出现在这里
  /// （checker.go `checkInferType`）。
  const CONDITIONAL_EXTENDS: Self = Self(1 << 16);
  /// TypeScript：参数可以有装饰器（utilities.go `NodeCanBeDecorated`）：位于 class 声明的
  /// constructor、方法或 setter 的参数中。函数边界与类型中的签名清除它。
  const PARAMETER_DECORATORS: Self = Self(1 << 17);
  /// TypeScript：位于命名空间或模块声明的体中，中间没有函数边界。tsc 的 `getThisContainer` 停在
  /// ModuleDeclaration，体中的 AwaitExpression、`for await` 与 `await using` 不在顶层；体也不在
  /// await 上下文中（只有 `reparseTopLevelAwait` 重新解析的顶层语句才是），见 [`Parser::script_await`]。
  /// 不能借用 [`Self::FUNCTION`]：体中的 `return` 仍是错误。
  const NAMESPACE: Self = Self(1 << 18);
  /// TypeScript：与 [`Self::NAMESPACE`] 同时置位，表示直接所在的模块声明是 ambient 模块（以字符串命名或
  /// `global`，ast/utilities.go `IsAmbientModule`）。grammarchecks.go `checkGrammarModifiers` 只在
  /// 这里允许带 `default` 修饰符的声明，其他命名空间的体中报 TS1319。每个模块体按自己的名称重新设置。
  const AMBIENT_MODULE: Self = Self(1 << 19);
  /// TypeScript：不在函数体中，但也不在模块顶层（`IsInTopLevelContext` 为假）的位置：类型成员、箭头
  /// 函数的参数与表达式体、class 的索引签名。这里作绑定名或类型名的 `await` 在模块中不一定是错误，见
  /// [`Parser::record_await_name`]。
  const INNER_CONTAINER: Self = Self(1 << 20);
  /// `[Return]`（ES2026 §5.1.5 文法参数）：可以有 `return` 语句。在函数体与 CommonJS 的顶层
  /// （[`SourceType::CommonJs`]）中设置。
  const RETURN: Self = Self(1 << 21);
  /// TypeScript：位于 ambient 函数声明、方法或签名的参数默认值中，跨越函数边界保留。没有函数体的函数，
  /// checker.go `checkParameter` 对默认值只报普通诊断 TS2371，不检查其中的表达式，所以其中的函数可以有函数体。
  const UNCHECKED_INITIALIZER: Self = Self(1 << 22);
  /// TypeScript：位于泛型箭头函数的参数中，中间没有函数或类型成员的边界。箭头函数总有函数体，它的参数默认值
  /// 照常检查，见 [`Self::UNCHECKED_INITIALIZER`]。
  const ARROW_PARAMETERS: Self = Self(1 << 23);
  /// 箭头函数从外层沿用的位：箭头函数没有自己的 `new.target`、`arguments` 与 `super`（ES2026
  /// §15.3；Contains 进入箭头函数查找 NewTarget、SuperProperty 与 SuperCall）。
  const ARROW_INHERITED: Self =
    Self(Self::NEW_TARGET.0 | Self::NO_ARGUMENTS.0 | Self::SUPER_PROPERTY.0 | Self::SUPER_CALL.0);

  /// 解析开始时顶层的上下文，由语言和目标符号决定。
  fn initial(options: ParseOptions) -> Self {
    if options.has_module_wrapper() {
      // 与 `Parser::function_context` 相同，但不设 `FUNCTION`：声明仍在顶层，见 `Gaps::DECLARATIONS`。
      return Self::RETURN.with(Self::NEW_TARGET);
    }
    let module = options.source_type == SourceType::Module;
    let mut context = Self::default();
    if options.language.is_typescript() || module {
      context = context.with(Self::STRICT);
    }
    if options.language == Language::TypeScriptDeclaration {
      // 声明文件的顶层不进入 `[Await]`：tsc 不对它执行 `reparseTopLevelAwait`，binder 也不检查
      // ambient 中的名称，`await` 总可以作名称。
      return context.with(Self::AMBIENT);
    }
    if module {
      context = context.with(Self::AWAIT);
      if !options.language.is_typescript() {
        context = context.with(Self::MODULE);
      }
    }
    context
  }

  /// `await` 是否不能用作名称：`[Await]` 上下文或 JavaScript 的 Module 中。
  #[inline]
  const fn await_reserved(self) -> bool {
    self.contains(Self::AWAIT.with(Self::MODULE))
  }

  /// `await` 是否不能用作类型引用的名称。parser.go 的 `parseType` 清除 `[Await]`
  /// （`NodeFlagsTypeExcludesFlags`），async 函数内的 `var v: await` 合法；binder.go 的
  /// `checkContextualIdentifier` 只在模块顶层（函数、箭头函数、类成员与 interface 成员之外）拒绝它。
  #[inline]
  const fn await_reserved_in_type(self) -> bool {
    self.contains(Self::AWAIT)
      && !self.contains(
        Self::FUNCTION
          .with(Self::CLASS_FIELD)
          .with(Self::STATIC_BLOCK)
          .with(Self::INNER_CONTAINER),
      )
  }

  /// TypeScript：函数体与 async 箭头函数在这里是否不合法：在 ambient 上下文中，又不在 tsc 不检查的参数默认值
  /// （[`Self::UNCHECKED_INITIALIZER`]）中。
  #[inline]
  fn checks_ambient_body(self) -> bool {
    self.only(Self::AMBIENT.with(Self::UNCHECKED_INITIALIZER)) == Self::AMBIENT
  }

  /// 是否含 `flag` 中的任意一位。
  #[inline]
  const fn contains(self, flag: Self) -> bool {
    self.0 & flag.0 != 0
  }

  #[inline]
  const fn with(self, flag: Self) -> Self {
    Self(self.0 | flag.0)
  }

  #[inline]
  const fn without(self, flag: Self) -> Self {
    Self(self.0 & !flag.0)
  }

  /// 只保留 `flag` 中的位。
  #[inline]
  const fn only(self, flag: Self) -> Self {
    Self(self.0 & flag.0)
  }
}

/// 解析时顺带记录、供语义阶段跳过不必要遍历的信息。随 [`State`] 保存与恢复，试探回退后不留痕迹。
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct SemanticFacts {
  /// 是否出现过可能产生声明冲突的语法：词法声明、带参数的 catch，或 Module 中的函数声明。
  /// 为假时所有声明名都是可以重复的 var 名，[`crate::semantic::check`] 无需遍历语法树。
  /// 不论 `CHECK` 与语言都记录，每处只是一次写入。新增词法声明类语法（class、import、
  /// `using`、块级函数等）时必须在此置位，debug 构建中由 `semantic` 的逐节点扫描核对。
  pub(crate) scope_rules: bool,
  /// TypeScript：接口的 `extends` 或 class 的 `implements` 中是否出现过类型引用之外的表达式。为假时
  /// [`crate::semantic::analyze`] 不访问这些子句：它们几乎总是只有类型引用，不含值引用，读取节点的
  /// 缓存缺失却占遍历的大头。debug 构建中同样由 `semantic` 核对。
  pub(crate) heritage_expressions: bool,
}

/// 解析位置上的全部标量状态，可以整体复制。
///
/// 与 [`Scratch`] 分开存放：以后的试探回溯只需复制这一份，再记下 lexer 游标与各数组的长度
/// （`Ast` 的节点数组、extras、字符串池与 [`Scratch`] 中的各栈），失败时整体写回并截断，
/// 不必逐字段维护回退逻辑。新增随解析位置变化的标量放这里；整次解析复用的缓冲放 [`Scratch`]。
#[derive(Debug, Clone, Copy)]
struct State {
  /// lexer提供的最新Token
  current_token: Token,
  /// 最后一个已消费 token 的结束位置，由 [`Parser::advance`] 维护。
  ///
  /// 节点在最后一个 token 被消费后才加入（见 [`Parser::finish`]），所以它就是节点的结尾：显式的
  /// `;`、`)`、`]`，或自动插入分号时语句最后一个 token。不必再回读子节点的 Span。
  prev_token_end: u32,
  /// 函数、循环、`switch`、严格模式与 `[In]`、`[Await]`、`[Yield]` 文法参数，见 [`Context`]。
  context: Context,
  /// 当前表达式与嵌套语句的层数，不超过 `options.max_nesting_depth`
  depth: u32,
  /// 当前函数的第一个标签在 [`Scratch::labels`] 中的下标：标签的查找不跨越函数边界。
  label_base: usize,
  /// TypeScript：条件表达式 `?` 分支中，可作箭头参数的 `( … )` 后紧跟的 `:` 的位置，只在没能确定
  /// 它是否开始返回类型时写入（类型或函数体超出实现上限）；没有时为 `u32::MAX`。
  /// 由条件表达式在解析完 `:` 分支后检查，见 `Parser::ambiguous_arrow`。
  ambiguous_return_colon: u32,
  /// 字面量中只在它没有成为解构模式时才成立的早期错误，见 [`pattern`] 模块。
  cover_error: CoverError,
  /// 最早一处可能成为参数内 `await` 的源码位置：AwaitExpression，或作名称的 `await`；没有时
  /// 为 `u32::MAX`。函数边界与箭头函数体内清空，cover 括号按段保存，见 [`Parser::record_await`]。
  await_offset: u32,
  /// 与 `await_offset` 相同，记录最早一处 YieldExpression；没有时为 `u32::MAX`。
  yield_offset: u32,
  /// TypeScript：最早一处 `[~Await]` 顶层（函数之外）的 AwaitExpression、`for await` 或
  /// `await using`，即文件不是模块时要报的诊断（TS1375、TS1431、TS2853），位置是 `await`。文件
  /// 是否为模块要看完整个文件才知道，由 [`Parser::program`] 在结尾判定，见
  /// [`Parser::check_script_top_level_await`]。
  top_level_await: Option<ParseError>,
  /// TypeScript：最早一处命名空间体中（函数之外）的 AwaitExpression、`for await` 或 `await using`，
  /// 诊断是 TS1308、TS1103、TS2852，与文件是否为模块无关；与 `top_level_await` 比较先后之后在结尾
  /// 报告，见 [`Parser::check_script_top_level_await`]。
  namespace_await: Option<ParseError>,
  /// TypeScript `[~Await]`：函数与命名空间之外、使 tsc 重新解析所在顶层语句的名称 `await` 的个数
  /// （`statementHasAwaitIdentifier`），见 [`Parser::record_await_name`]。
  await_names: u32,
  /// TypeScript `[~Await]`：最早一处文件是模块时必为保留字的 `await`（顶层的绑定名、类型名与
  /// `import x = …` 中的名称），没有时为 `u32::MAX`，见 [`Parser::record_await_name`]。
  module_await_name: u32,
  /// TypeScript：最近一处 `[~Await]` 顶层的 AwaitExpression 中 `await` 的位置；没有时为
  /// `u32::MAX`。cover 括号成为普通箭头的参数时，若它在括号之内，这处 `await` 就在箭头函数中，
  /// 见 [`Parser::check_script_await_in_arrow_parameters`]。
  last_script_await_expression: u32,
  /// TypeScript：最早一处位置不当的 `unique symbol` 类型的起点，没有时为 `u32::MAX`。允许它的声明
  /// 在类型解析完后清除，其余由 [`Parser::program`] 在结尾报告，见 `Parser::allow_unique_symbol`。
  unique_symbol_offset: u32,
  /// TypeScript：`infer X extends C` 之后是 `?`，`C` 其实是以 `infer X` 结尾的类型之后的条件类型的
  /// `extends` 类型。由 `Parser::infer_type` 写入，外层的 `Parser::ts_type` 随即取走。
  pending_extends: Option<NodeId>,
  /// 留给语义阶段的记录，见 [`SemanticFacts`]。
  facts: SemanticFacts,
  /// TypeScript：是否有只能作模块增强的 `module "m"`：带 import attributes 而名称不含 `*`，或名称含
  /// 多个 `*`。是否为模块增强取决于文件是否为模块，由 [`Parser::program`] 在结尾判定，见
  /// `Parser::check_module_names`。
  suspicious_module_name: bool,
  /// TypeScript：是否出现过名为 `await` 的类型名（含类型参数）。为假时签名不必检查类型参数的名称，见
  /// [`Parser::check_type_parameter_names`]。
  await_type_name: bool,
  /// 外层类体的层数（不含 `extends` 子句），为 0 时私有名称不可能有声明，见 [`private_names`]。
  class_depth: u32,
  /// 正在解析的函数体所属函数的名称与参数，供函数体中的严格模式指令追溯校验
  /// （见 `statement` 模块的 `directive`）。由 `function_body` 写入，只在函数体的序言指令中读取。
  function_head: FunctionHead,
  /// TypeScript：试探表达式中的类型实参时，类型中第一处可以推迟的错误，见
  /// `Parser::defer_type_error`。最外层的类型实参成立后才报告，不成立时随回退丢弃。
  deferred_type_error: Option<ParseError>,
  /// 是否正在试探。
  attempt: Attempt,
  /// TypeScript：已知 tsc 按表达式语句解析的语句开头，没有时为 `u32::MAX`，见
  /// `Parser::declare_ends_statement`。
  expression_statement: u32,
}

impl State {
  fn initial(options: ParseOptions) -> Self {
    Self {
      current_token: Token::EOF_AT_START,
      prev_token_end: 0,
      context: Context::initial(options),
      depth: 0,
      label_base: 0,
      ambiguous_return_colon: u32::MAX,
      cover_error: CoverError::NONE,
      await_offset: u32::MAX,
      yield_offset: u32::MAX,
      top_level_await: None,
      namespace_await: None,
      await_names: 0,
      module_await_name: u32::MAX,
      last_script_await_expression: u32::MAX,
      unique_symbol_offset: u32::MAX,
      pending_extends: None,
      facts: SemanticFacts::default(),
      suspicious_module_name: false,
      await_type_name: false,
      class_depth: 0,
      function_head: FunctionHead {
        name: None,
        parameters: NodeRange { start: 0, len: 0 },
      },
      deferred_type_error: None,
      attempt: Attempt::None,
      expression_statement: u32::MAX,
    }
  }
}

/// 整次解析复用的暂存缓冲：各自按栈使用，用完截断回进入时的长度，不随节点或 token 分配。
#[derive(Default)]
struct Scratch {
  /// 所有子节点列表共用的暂存栈。
  ///
  /// 收集列表前记下当前长度 `top`，子节点依次压栈，收齐后由 [`Parser::flush_list`]
  /// 把 `top` 之后的部分连续写入 extras 并截断回 `top`。递归下降保证内层列表先于
  /// 外层完成，所以各层只用自己 `top` 之上的部分，互不覆盖。
  ///
  /// 出错时不截断：照常解析遇到第一个错误就返回并丢弃 Parser；试探回溯由 [`Parser::rewind`]、丢弃
  /// 出错的列表项由 [`Parser::abandon`] 截断回快照时的长度。
  list: Vec<NodeId>,
  /// 长名称列表查重时的（散列、节点）暂存，见 [`names`]。
  names: Vec<NameKey>,
  /// JS 声明名表，见 [`scope`]。
  declarations: Declarations,
  /// 去掉数字分隔符后的十进制原文。
  numeric: String,
  /// 外层标签语句的标签，由外到内排列。见 [`statement::Label`]。
  labels: Vec<statement::Label>,
  /// 私有名称的声明与未解析的引用，见 [`private_names`]。
  private_names: private_names::PrivateNames,
  /// 表达式中试探类型实参时，类型里尚未闭合的类型实参列表的 `<` 位置，由外到内排列。
  ///
  /// 只在试探中记录；试探因缺少 token 失败时，这些列表就是出错位置所在的列表，见
  /// [`Parser::type_arguments_in_expression`]。
  open_type_arguments: Vec<u32>,
  /// 已知在表达式中试探类型实参必然失败的 `<` 位置，升序。不随试探回溯截断：它记录的是源码
  /// 位置上的事实，外层试探回退后据此不再重复内层的试探。
  failed_type_arguments: Vec<u32>,
  /// 已判定不开始箭头函数的位置，见 [`FailedArrows`]。不随试探回溯截断。
  failed_arrows: FailedArrows,
  /// 正则 pattern 校验的分组、字符类栈与名称表，见 [`regexp`]。
  regexp: regexp::RegExpScratch,
}

/// 试探后已判定不开始箭头函数的位置（`(`、`<` 或 `async`），升序，对应 parser.go 的
/// `notParenthesizedArrow`。外层试探失败、重新解析同一段源码时不再试探，所以每个位置至多失败一次。
///
/// 每项另记这个判定是否不确定：试探因实现上限而停下，见 `Parser::ambiguous_arrow`。
#[derive(Default)]
struct FailedArrows(Vec<(u32, bool)>);

impl FailedArrows {
  /// `start` 处的判定是否不确定；没有试探失败过时返回 `None`。
  fn get(&self, start: u32) -> Option<bool> {
    let index = self.0.binary_search_by_key(&start, |entry| entry.0).ok()?;
    Some(self.0[index].1)
  }

  /// 记下 `start` 处试探失败。内层先于外层失败，所以新位置不一定在末尾。
  fn insert(&mut self, start: u32, uncertain: bool) {
    if let Err(index) = self.0.binary_search_by_key(&start, |entry| entry.0) {
      self.0.insert(index, (start, uncertain));
    }
  }
}

/// `CHECK` 是否检查重复声明，见 [`scope`]；`TOKENS` 即 [`ParseOptions::tokens`]。两者都在编译期选定，
/// 关闭时不留下判断。出错后的恢复也只在 `TOKENS` 为真时存在，见 [`recovery`]。
struct Parser<'src, 'arena, const CHECK: bool, const TOKENS: bool> {
  lexer: Lexer<'src, 'arena>,
  /// 解析位置上的标量状态，见 [`State`]。
  state: State,
  ast: Ast<'src, 'arena>,
  /// 整次解析复用的暂存缓冲，见 [`Scratch`]。
  scratch: Scratch,
  options: ParseOptions,
  /// 失败时的诊断，见 [`failure`]。
  failure: FailureSlot,
  /// TypeScript 模块顶层 `await` 的重新解析，见 [`script_await`]。
  reparse: AwaitReparse,
  /// 带恢复的一遍所用的状态，照常解析时为 `None`，见 [`recovery`]。
  recovery: Option<Box<Recovery>>,
  /// 测试用的试探钩子与计数，见 [`checkpoint`] 的测试。
  #[cfg(test)]
  hooks: checkpoint::Hooks,
}

impl<'src, 'arena, const CHECK: bool, const TOKENS: bool> Parser<'src, 'arena, CHECK, TOKENS> {
  /// 消费当前 token，记下它的结尾；`TOKENS` 为真时另存入 [`Ast::tokens`]。调用方随后换入下一个。
  ///
  /// `>` 的合并、`<<` 的拆分、正则、模板与 JSX 名称都在消费之前改写当前 token，存入的就是最终的写法。
  /// 读第一个 token 之前的占位值是空的，不存入。
  #[inline]
  fn commit_token(&mut self) {
    let token = &self.state.current_token;
    self.state.prev_token_end = token.span.end;
    if TOKENS && token.kind != TokenKind::Eof {
      self.ast.push_token((*token).into());
    }
  }

  /// 前进到下一个词法token
  fn advance(&mut self) -> Result<(), Failed> {
    self.commit_token();
    self
      .lexer
      .next_into(&mut self.state.current_token)
      .map_err(|error| self.fail(error))
  }

  /// 按 `goal` 重新扫描当前 token（见 [`Lexer::rescan`]），结果写回当前 token。
  fn rescan_current(&mut self, goal: Rescan) -> Result<(), Failed> {
    self.state.current_token = self
      .lexer
      .rescan(self.state.current_token, goal)
      .map_err(|error| self.fail(error))?;
    Ok(())
  }

  /// 核对类型,返回当前Span,再向Lexer要下一枚Token
  fn expect(&mut self, kind: TokenKind) -> Result<Span, Failed> {
    if self.state.current_token.kind != kind {
      if TOKENS && self.closes_unclosed_list(kind) {
        return Ok(self.state.current_token.span);
      }
      return Err(self.error(ParseErrorKind::UnexpectedToken {
        expected: kind,
        found: self.state.current_token.kind,
      }));
    }
    let span = self.state.current_token.span;
    self.advance()?;
    Ok(span)
  }

  /// 当前位置是否为严格模式代码。
  #[inline]
  fn strict(&self) -> bool {
    self.state.context.contains(Context::STRICT)
  }

  /// 是否为 TypeScript 模式（含声明文件）。TS 专有分支先判断它，再做额外扫描或前瞻，不给 JavaScript 热路径加税。
  #[inline]
  fn is_ts(&self) -> bool {
    self.options.language.is_typescript()
  }

  /// 是否解析 JSX（[`Language::Jsx`]、[`Language::Tsx`]）。只在遇到 `<` 之后判断。
  #[inline]
  fn is_jsx(&self) -> bool {
    self.options.language.is_jsx()
  }

  /// 是否为 TypeScript 声明文件。
  #[inline]
  fn is_declaration_file(&self) -> bool {
    self.options.language == Language::TypeScriptDeclaration
  }

  /// 是否解析提案 `proposal` 的语法：TypeScript 总是解析，JavaScript 看 [`ParseOptions::proposals`]。
  /// 只在遇到提案语法的迹象之后调用，不在常规语法的必经路径上。
  fn allows(&self, proposal: Proposals) -> bool {
    self.is_ts() || self.options.proposals.contains(proposal)
  }

  /// 加入从 `start` 到最后一个已消费 token 结尾的节点。调用前须已消费节点的全部 token，
  /// 且尚未预读之后的 token。
  #[inline]
  fn finish(&mut self, start: u32, data: NodeData) -> NodeId {
    let span = Span {
      start,
      end: self.state.prev_token_end,
    };
    self.ast.add_node(data, span)
  }

  /// 预读下一个 token，不改变解析位置。Lexer 只有源码引用和游标，克隆没有堆分配。
  fn peek_token(&self) -> Result<Token, Failed> {
    self.lexer.clone().next().map_err(|error| self.fail(error))
  }

  /// 在上下文 `context` 中运行 `parse`，结束后（无论成败）恢复外层的 [`Context`]。
  #[inline]
  fn with_context<T>(
    &mut self,
    context: Context,
    parse: impl FnOnce(&mut Self) -> Result<T, Failed>,
  ) -> Result<T, Failed> {
    let outer = std::mem::replace(&mut self.state.context, context);
    let result = parse(self);
    self.state.context = outer;
    result
  }

  /// 当前 token 是否为未转义拼写的上下文关键字 `word`，例如 TypeScript 的 `interface`。
  ///
  /// 这类词在 lexer 中仍是 `Ident`，lexer 查保留字时顺带给出分类（[`Token::contextual`]），
  /// 由 parser 按位置判断。含转义的拼写（如 `interf\u0061ce`）不分类，因此不会被当成关键字。
  #[inline]
  fn at_contextual(&self, word: Contextual) -> bool {
    self.state.current_token.contextual == word
  }

  /// 把 `scratch.list[top..]` 连续写入 extras，截断回 `top`，返回这段列表的范围。
  fn flush_list(&mut self, top: usize) -> NodeRange {
    let range = self.ast.add_children(&self.scratch.list[top..]);
    self.scratch.list.truncate(top);
    range
  }

  /// 从当前 token 开始解析顶层声明，直到 EOF，成功后设置 AST 的 `Program` 根节点。
  ///
  /// 调用前须先用 `advance()` 读取首个 token；
  ///
  /// 根节点的范围覆盖整个源码。
  fn program(&mut self) -> Result<(), Failed> {
    // 顶层节点 ID 先压在 scratch.list 栈底，等函数参数和函数体的子列表写完后，
    // 再把顶层列表连续写入 AST。
    let top = self.scratch.list.len();
    let scope = self.enter_scope();
    if self.reparse.pass == AwaitPass::Normal {
      self.statement_list(BodyKind::Program)?;
    } else {
      self.await_statement_list()?;
    }
    self.exit_module_scope(scope, top)?;
    if self.is_declaration_file() {
      self.check_declaration_file(top)?;
    }
    if self.state.top_level_await.is_some()
      || self.state.namespace_await.is_some()
      || self.state.await_names != 0
      || self.state.module_await_name != u32::MAX
      || self.reparse.pass != AwaitPass::Normal
    {
      self.check_script_top_level_await(top)?;
    }
    if self.state.suspicious_module_name {
      self.check_module_names(top)?;
    }
    if self.state.unique_symbol_offset != u32::MAX {
      self.report(ParseError {
        offset: self.state.unique_symbol_offset,
        kind: ParseErrorKind::MisplacedUniqueSymbol,
      })?;
    }
    self.finish_program(top);
    Ok(())
  }

  /// 以顶层语句 `scratch.list[top..]` 加入 `Program` 节点。
  #[inline]
  fn finish_program(&mut self, top: usize) {
    let range = self.flush_list(top);
    let root = self.ast.add_node(
      NodeData::Program { statements: range },
      Span::from_source_offsets(0, self.ast.source().len()),
    );
    self.ast.set_root(root);
  }

  /// 识别标识符
  ///
  /// 热路径只看 lexer 给出的分类：不含转义、也不在 [`Contextual`] 词表中的 `Ident` 在任何上下文中
  /// 都是合法名称，其余交给 [`Self::unusual_name`]。严格代码因此不必为每个名称重新切出原文，再与
  /// 严格模式的保留词逐个比较。
  ///
  /// 先加节点再前进：lexer 不新增节点，结果与先前进相同，但 Span 不必跨过 lexer 的调用保存。前进失败
  /// 时整次解析中止，或由 `Checkpoint` 截断回试探的起点，多出的节点不会被使用。
  fn identifier(&mut self, role: NameRole) -> Result<NodeId, Failed> {
    let token = &self.state.current_token;
    if token.kind != TokenKind::Ident
      || token.contains_escape
      || token.contextual != Contextual::None
      || !self.ast.has_node_room(1)
    {
      return self.identifier_slow(role);
    }
    let span = token.span;
    let text = TextRef::Source(span);
    let id = self
      .ast
      .add_node_in_room(NodeData::Identifier { text }, span);
    self.advance()?;
    Ok(id)
  }

  /// [`Self::identifier`] 的一般情形：名称可能要校验或解码，节点数组可能要扩容。
  #[inline(never)]
  fn identifier_slow(&mut self, role: NameRole) -> Result<NodeId, Failed> {
    let token = self.state.current_token;
    let text = if token.kind == TokenKind::Ident
      && !token.contains_escape
      && token.contextual == Contextual::None
    {
      TextRef::Source(token.span)
    } else {
      self.unusual_name(role)?
    };
    self.advance()?;
    Ok(self.ast.add_node(NodeData::Identifier { text }, token.span))
  }

  /// `.` 之后的属性名。`token` 是当前 token，调用方已确认它是名称 token；任何 IdentifierName 都
  /// 合法，不需要校验，只有含转义的名称要走慢路径。
  #[cfg_attr(not(debug_assertions), inline(always))]
  fn property_name(&mut self, token: Token) -> Result<NodeId, Failed> {
    let text = if token.contains_escape {
      self.unusual_name(NameRole::IdentifierName)?
    } else {
      TextRef::Source(token.span)
    };
    self.advance()?;
    Ok(self.ast.add_node(NodeData::Identifier { text }, token.span))
  }

  /// 校验当前 token 能否作 `role` 的名称，返回名称的文本；不消费 token。
  ///
  /// 不含转义的名称直接引用源码；含转义的名称先解码进字符串池，再按解码值校验。含转义的名称与关键字
  /// 校验失败时不能继续，池里多出的文本不会被使用；其余的（如严格模式的 `let`）带恢复时只报告。
  #[inline(never)]
  fn unusual_name(&mut self, role: NameRole) -> Result<TextRef, Failed> {
    let token = self.state.current_token;
    if !is_name_token(token.kind) {
      return Err(self.error(ParseErrorKind::UnexpectedToken {
        expected: TokenKind::Ident,
        found: token.kind,
      }));
    }

    let text = if token.contains_escape {
      let raw = self.ast.source_text(token.span);
      self
        .ast
        .intern_with(|pool| decode_identifier_into(raw, pool))
    } else {
      TextRef::Source(token.span)
    };
    let name = self.ast.text(text);
    if let Err(kind) = validate_name(name, role, self.state.context) {
      // 关键字更可能开始了下一条语句（如 `var` 之后的 `if (a) {}`），不能当作名称。
      if token.contains_escape
        || !matches!(
          token.kind,
          TokenKind::Ident | TokenKind::Yield | TokenKind::Await
        )
      {
        return Err(self.error(kind));
      }
      self.report_here(kind)?;
      return Ok(text);
    }
    if name == "await" {
      self.record_await_role(role, token.span.start);
    }
    Ok(text)
  }
}
