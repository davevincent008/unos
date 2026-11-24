mod error;
mod identifier;
mod lexer;
mod string_literal;
mod token_kind;
mod typescript;

use crate::DEFAULT_MAX_NESTING_DEPTH;
use crate::ast::{
  Ast, BinaryOp, NodeData, NodeId, NodeRange, Span, TextRef, UnaryOp, UpdateOp, VariableKind,
};
use bumpalo::Bump;
pub use error::{ParseError, ParseErrorKind, UnsupportedSyntax};
use identifier::{NameContext, NameRole, decode_identifier_into, is_name_token, validate_name};
use lexer::{Lexer, Token};
use string_literal::decode_string_into;
pub use token_kind::TokenKind;

const PREFIX_BINDING_POWER: u8 = 40;
/// 检查参数重名时，不超过这个长度的参数列表逐对比较，更长的列表改用排序。
///
/// 常见函数只有几个参数，逐对比较省掉了排序的固定开销。release 构建下用 `bench_parse` 交替运行 9 轮：
/// `function f(a, b, c) { return a; }` × 20 000 按 Module 解析，从 7.138 ms 降到 6.848 ms；
/// 同一输入按 Script 解析（不检查重名）约 6.4–6.5 ms，查重开销从约 0.71 ms 降到约 0.35 ms。
/// 同时去掉了 `check_duplicate_parameters` 上的 `#[cold]`：Module 代码里每个函数都会调用它。
const SHORT_PARAMETER_LIST: usize = 8;

/// 源码语言，由 [`ParseOptions::language`] 选择；默认 TypeScript。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
  JavaScript,
  #[default]
  TypeScript,
}

/// ECMAScript 的目标符号，由 [`ParseOptions::source_type`] 选择；默认 Script。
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
}

/// 解析配置；[`Default`] 给出 [`parse`] 使用的默认值。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParseOptions {
  /// 表达式最多嵌套的层数，默认 [`DEFAULT_MAX_NESTING_DEPTH`]。
  ///
  /// 最外层算第一层，每个括号分组、前置运算的操作数或 `**` 的右操作数都再加一层；
  /// 后置更新和左结合运算链不累计层数。超过上限返回 [`ParseErrorKind::NestingTooDeep`]，
  /// 设为 0 时任何表达式都会被拒绝。
  ///
  /// 默认值使 debug 构建在 2 MiB 线程栈上也有余量；调高时须由调用方保证线程栈
  /// 足够大，否则深层输入可能让进程因栈溢出而终止。
  pub max_nesting_depth: u32,
  /// 源码语言，默认 [`Language::TypeScript`]。用 [`Language::JavaScript`] 选择 JavaScript 模式。
  pub language: Language,
  /// 目标符号，默认 [`SourceType::Script`]。
  pub source_type: SourceType,
}

impl Default for ParseOptions {
  fn default() -> Self {
    Self {
      max_nesting_depth: DEFAULT_MAX_NESTING_DEPTH,
      language: Language::default(),
      source_type: SourceType::default(),
    }
  }
}

/// 用 TypeScript 模式解析 `source`，等价于向 [`parse_with_options`] 传入 [`ParseOptions::default()`]。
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
/// 遇到第一个诊断就返回 [`ParseError`]，其中包含错误种类和字节偏移。源码超过
/// `u32::MAX` 字节时返回 [`ParseErrorKind::SourceTooLarge`]，表达式嵌套超过
/// [`ParseOptions::max_nesting_depth`] 时返回 [`ParseErrorKind::NestingTooDeep`]。
///
/// ```
/// use bumpalo::Bump;
/// use unos_parser::{parse_with_options, ParseErrorKind, ParseOptions};
///
/// let arena = Bump::new();
/// let options = ParseOptions {
///   max_nesting_depth: 2,
///   ..ParseOptions::default()
/// };
/// // 最外层表达式计一层，括号再加一层
/// assert!(parse_with_options("var x = (1);", &arena, options).is_ok());
/// let error = parse_with_options("var x = ((1));", &arena, options).unwrap_err();
/// assert_eq!(error.kind, ParseErrorKind::NestingTooDeep { limit: 2 });
/// ```
///
/// 将 [`ParseOptions::language`] 设为 [`Language::JavaScript`] 可选择 JavaScript 模式。
///
/// ```
/// use bumpalo::Bump;
/// use unos_parser::{parse_with_options, Language, ParseOptions};
///
/// let arena = Bump::new();
/// let options = ParseOptions {
///   language: Language::JavaScript,
///   ..ParseOptions::default()
/// };
/// assert!(parse_with_options("interface Person { name: string }", &arena, options).is_err());
/// ```
pub fn parse_with_options<'src, 'arena>(
  source: &'src str,
  arena: &'arena Bump,
  options: ParseOptions,
) -> Result<Ast<'src, 'arena>, ParseError> {
  if source.len() > u32::MAX as usize {
    return Err(ParseError {
      offset: 0,
      kind: ParseErrorKind::SourceTooLarge,
    });
  }
  let mut parser = Parser {
    lexer: Lexer::new(source),
    current_token: Token {
      kind: TokenKind::Eof,
      span: Span::from_source_offsets(0, 0),
      line_break_before: false,
      contains_escape: false,
    },
    ast: Ast::new(source, arena),
    list_scratch: Vec::new(),
    name_context: NameContext {
      strict: options.language == Language::TypeScript || options.source_type == SourceType::Module,
      await_reserved: options.source_type == SourceType::Module,
      yield_reserved: false,
    },
    in_function: false,
    options,
    depth: 0,
  };
  // 因为初始化的token是eof，所以这里先前进一步
  parser.advance()?;
  parser.program()?;
  Ok(parser.ast)
}

struct Parser<'src, 'arena> {
  lexer: Lexer<'src>,
  /// lexer提供的最新Token
  current_token: Token,
  ast: Ast<'src, 'arena>,
  /// 所有子节点列表共用的暂存栈，整次解析复用同一块内存。
  ///
  /// 收集列表前记下当前长度 `top`，子节点依次压栈，收齐后由 [`Self::flush_list`]
  /// 把 `top` 之后的部分连续写入 extras 并截断回 `top`。递归下降保证内层列表先于
  /// 外层完成，所以各层只用自己 `top` 之上的部分，互不覆盖。
  ///
  /// 出错时不截断：parser 遇到第一个错误就返回并丢弃 Parser。以后加入错误恢复或
  /// 试探回溯时，回退点必须把它截断回记录的长度。
  list_scratch: Vec<NodeId>,
  /// 当前位置的名称规则，由语言、目标符号和所在函数决定
  name_context: NameContext,
  /// 是否位于函数的参数或函数体内
  in_function: bool,
  options: ParseOptions,
  /// 当前表达式嵌套层数，不超过 `options.max_nesting_depth`
  depth: u32,
}

impl<'src, 'arena> Parser<'src, 'arena> {
  fn error(&self, kind: ParseErrorKind) -> ParseError {
    ParseError {
      kind,
      offset: self.current_token.span.start as usize,
    }
  }

  /// 前进到下一个词法token
  fn advance(&mut self) -> Result<(), ParseError> {
    self.current_token = self.lexer.next()?;
    Ok(())
  }

  /// 核对类型,返回当前Span,再向Lexer要下一枚Token
  fn expect(&mut self, kind: TokenKind) -> Result<Span, ParseError> {
    if self.current_token.kind != kind {
      return Err(self.error(ParseErrorKind::UnexpectedToken {
        expected: kind,
        found: self.current_token.kind,
      }));
    }
    let span = self.current_token.span;
    self.advance()?;
    Ok(span)
  }

  #[cold]
  fn unsupported(&self, syntax: UnsupportedSyntax) -> ParseError {
    self.error(ParseErrorKind::Unsupported(syntax))
  }

  /// 期望表达式之后紧跟 `kind`，返回它的 Span 并前进。
  fn expect_after_expression(&mut self, kind: TokenKind) -> Result<Span, ParseError> {
    if self.current_token.kind != kind {
      return Err(self.unexpected_after_expression(kind));
    }
    let span = self.current_token.span;
    self.advance()?;
    Ok(span)
  }

  /// 结束一条以分号结尾的语句。
  ///
  /// 遇到显式的 `;` 时消费它并返回它的结束位置。在 `}`、源码末尾或换行之前自动插入分号
  /// （ES2026 §12.10.1 规则 1、2），不消费 token，返回 `None`；插入的分号不占源码，
  /// 调用方以语句最后一个 token 的结束位置作为语句结尾。
  ///
  /// 当前子集能延续表达式的 token 已经被表达式解析消费。换行后的 token 若在完整语法中
  /// 仍能延续表达式（见 [`Self::continues_expression`]），它不是 offending token，不插入分号。
  fn statement_semicolon(&mut self) -> Result<Option<u32>, ParseError> {
    let token = self.current_token;
    if token.kind == TokenKind::Semi {
      self.advance()?;
      return Ok(Some(token.span.end));
    }
    if matches!(token.kind, TokenKind::RBrace | TokenKind::Eof)
      || (token.line_break_before && !Self::continues_expression(token.kind))
    {
      return Ok(None);
    }
    Err(self.unexpected_after_expression(TokenKind::Semi))
  }

  /// 完整语法中能接在表达式之后延续它、当前子集尚未支持的 token：调用的 `(`、
  /// 逗号表达式和关系运算符。
  fn continues_expression(kind: TokenKind) -> bool {
    matches!(
      kind,
      TokenKind::LParen | TokenKind::Comma | TokenKind::In | TokenKind::Instanceof
    )
  }

  /// 表达式之后没有遇到 `expected`。
  ///
  /// 当前子集只认识一部分能接在表达式后面的 token。完整语法中可能延续表达式的 token
  /// 报尚未支持；其余 token 确实不能出现在这里，报 [`ParseErrorKind::UnexpectedToken`]。
  #[cold]
  fn unexpected_after_expression(&self, expected: TokenKind) -> ParseError {
    let token = self.current_token;
    let typescript = self.options.language == Language::TypeScript;
    let syntax = if Self::continues_expression(token.kind) {
      Some(UnsupportedSyntax::ExpressionContinuation(token.kind))
    } else if let Some(syntax) = self.async_expression() {
      // 必须先于 `as`、`satisfies`：`async as => as` 是箭头函数。
      Some(syntax)
    } else if typescript
      && !token.line_break_before
      && (self.at_contextual_keyword("as") || self.at_contextual_keyword("satisfies"))
    {
      Some(UnsupportedSyntax::TypeAssertion)
    } else if typescript && expected == TokenKind::RParen && token.kind == TokenKind::Colon {
      // `(a: T) => …` 的参数类型注解。
      Some(UnsupportedSyntax::ArrowFunction)
    } else {
      None
    };
    self.error(syntax.map_or(
      ParseErrorKind::UnexpectedToken {
        expected,
        found: token.kind,
      },
      ParseErrorKind::Unsupported,
    ))
  }

  /// 刚解析完的表达式以未转义的 `async` 结尾、当前 token 使它成为尚未支持的 async 函数或
  /// async 箭头函数时，返回对应的语法。
  ///
  /// 为了性能：`async` 在成功路径上就是普通标识符，`primary` 不为每个名称多做一次比较。只有
  /// 表达式之后出现意外 token、解析必然中止时，才沿最后一个表达式的右边缘找回 `async`；循环
  /// 步数不超过表达式嵌套上限，至多预读一个 token，没有回溯。
  ///
  /// - `async function`（ES2026 §15.6、§15.8）是 PrimaryExpression，可以作运算符的操作数。
  /// - `async x =>`（ES2026 §15.9）是 AssignmentExpression，不能作运算符的操作数。
  ///
  /// TypeScript main `tsc/internal/parser/parser.go` 的 `nextTokenIsFunctionKeywordOnSameLine` 和
  /// `nextIsUnParenthesizedAsyncArrowFunction` 有同样的换行限制。
  #[cold]
  fn async_expression(&self) -> Option<UnsupportedSyntax> {
    let token = self.current_token;
    if token.line_break_before || !is_name_token(token.kind) {
      return None;
    }
    // 子节点先于父节点加入，因此最后一个节点是表达式的根；变量声明中是刚结束的声明项。
    let mut id = self.ast.last_node()?;
    debug_assert!(self.ast.span(id).end <= token.span.start);
    if let NodeData::VariableDeclarator { initializer, .. } = self.ast.data(id) {
      id = initializer?;
    }
    let mut operand = false;
    let text = loop {
      id = match self.ast.data(id) {
        NodeData::Identifier { text } => break text,
        NodeData::BinaryExpression { right, .. } => right,
        NodeData::UnaryExpression { argument, .. }
        | NodeData::UpdateExpression {
          operator: UpdateOp::PrefixIncrement | UpdateOp::PrefixDecrement,
          argument,
        } => argument,
        _ => return None,
      };
      operand = true;
    };
    // ES2026 §5.1.5：含转义的拼写不是 `async`，它的文本在字符串池中。
    if !matches!(text, TextRef::Source(_)) || self.ast.text(text) != "async" {
      return None;
    }
    if token.kind == TokenKind::Function {
      return Some(UnsupportedSyntax::AsyncFunction);
    }
    if operand || !self.can_bind_async_arrow_parameter(token) {
      return None;
    }
    let arrow = self.peek_token().ok()?;
    (arrow.kind == TokenKind::Arrow && !arrow.line_break_before)
      .then_some(UnsupportedSyntax::ArrowFunction)
  }

  /// `token` 能否作 `async x =>` 的参数名。含转义的名称不在这里解码，视为可以，
  /// 这样只会把个别非法输入报成尚未支持。
  fn can_bind_async_arrow_parameter(&self, token: Token) -> bool {
    let context = NameContext {
      // ES2026 §15.9：AsyncArrowBindingIdentifier 带 [+Await]。tsc 的
      // tryParseAsyncSimpleArrowFunctionExpression 不在 await 上下文中解析参数，不能断定非法。
      await_reserved: self.options.language == Language::JavaScript,
      ..self.name_context
    };
    token.contains_escape
      || validate_name(self.ast.source_text(token.span), NameRole::Binding, context).is_ok()
  }

  /// 预读下一个 token，不改变解析位置。Lexer 只有源码引用和游标，克隆没有堆分配。
  fn peek_token(&self) -> Result<Token, ParseError> {
    self.lexer.clone().next()
  }

  /// 当前 token 是否为未转义拼写的上下文关键字 `word`，例如 TypeScript 的 `interface`。
  ///
  /// 这类词在 lexer 中仍是 `Ident`，由 parser 按位置判断。比较的是源码原文，
  /// 含转义的拼写（如 `interf\u0061ce`）不相等，因此不会被当成关键字。
  fn at_contextual_keyword(&self, word: &str) -> bool {
    self.current_token.kind == TokenKind::Ident
      && self.ast.source_text(self.current_token.span) == word
  }

  /// 把 `list_scratch[top..]` 连续写入 extras，截断回 `top`，返回这段列表的范围。
  fn flush_list(&mut self, top: usize) -> NodeRange {
    let range = self.ast.add_children(&self.list_scratch[top..]);
    self.list_scratch.truncate(top);
    range
  }

  /// 从当前 token 开始解析顶层声明，直到 EOF，成功后设置 AST 的 `Program` 根节点。
  ///
  /// 调用前须先用 `advance()` 读取首个 token；
  ///
  /// 根节点的范围覆盖整个源码。
  fn program(&mut self) -> Result<(), ParseError> {
    // 顶层节点 ID 先压在 list_scratch 栈底，等函数参数和函数体的子列表写完后，
    // 再把顶层列表连续写入 AST。
    let top = self.list_scratch.len();

    self.statement_list(TokenKind::Eof)?;
    let range = self.flush_list(top);
    let root = self.ast.add_node(
      NodeData::Program { statements: range },
      Span::from_source_offsets(0, self.ast.source().len()),
    );
    self.ast.set_root(root);
    Ok(())
  }

  fn function_declaration(&mut self) -> Result<NodeId, ParseError> {
    let start = self.expect(TokenKind::Function)?.start;
    if self.current_token.kind == TokenKind::Star {
      return Err(self.unsupported(UnsupportedSyntax::GeneratorDeclaration));
    }
    // 函数名属于外层作用域，按外层的名称规则校验；参数和函数体在函数内的规则下解析。
    let name = self.identifier(NameRole::Binding)?;
    let (parameters, body, end) = self.in_function(Self::parameters_and_body)?;
    Ok(self.ast.add_node(
      NodeData::FunctionDeclaration {
        name,
        parameters,
        body,
      },
      Span { start, end },
    ))
  }

  /// 在函数的名称规则下运行 `parse`，结束后恢复外层规则。
  fn in_function<T>(
    &mut self,
    parse: impl FnOnce(&mut Self) -> Result<T, ParseError>,
  ) -> Result<T, ParseError> {
    let outer = (self.name_context, self.in_function);
    self.in_function = true;
    if self.options.language == Language::TypeScript {
      // TypeScript 只在模块顶层保留 `await`（binder.go 的 checkContextualIdentifier 与
      // ast/utilities.go 的 IsInTopLevelContext）；普通函数的参数和函数体不在 await 上下文中。
      // JavaScript 的 Module 中 `await` 处处保留（ES2026 §13.1.1），无需改动。
      self.name_context.await_reserved = false;
    }
    let result = parse(self);
    (self.name_context, self.in_function) = outer;
    result
  }

  /// 解析 `(参数) { 函数体 }`，返回参数列表、函数体语句列表和右花括号的结束位置。
  fn parameters_and_body(&mut self) -> Result<(NodeRange, NodeRange, u32), ParseError> {
    self.expect(TokenKind::LParen)?;
    let typescript = self.options.language == Language::TypeScript;
    let top = self.list_scratch.len();
    if self.current_token.kind != TokenKind::RParen {
      loop {
        let parameter = self.parameter()?;
        self.list_scratch.push(parameter);
        if self.current_token.kind != TokenKind::Comma {
          break;
        }
        self.advance()?;
      }
    }
    match self.current_token.kind {
      // 参数默认值
      TokenKind::Equal => {
        return Err(self.unsupported(UnsupportedSyntax::Parameter(TokenKind::Equal)));
      }
      TokenKind::Colon if typescript => {
        return Err(self.unsupported(UnsupportedSyntax::TypeAnnotation));
      }
      _ => {}
    }
    self.expect(TokenKind::RParen)?;
    if !typescript && self.name_context.strict {
      self.check_duplicate_parameters(top)?;
    }
    let parameters = self.flush_list(top);
    if typescript {
      let token = self.current_token;
      match token.kind {
        // 返回类型注解
        TokenKind::Colon => return Err(self.unsupported(UnsupportedSyntax::TypeAnnotation)),
        // 没有函数体的重载签名，分号也可以由换行或源码末尾自动插入
        TokenKind::Semi | TokenKind::Eof => {
          return Err(self.unsupported(UnsupportedSyntax::FunctionOverload));
        }
        kind if token.line_break_before && kind != TokenKind::LBrace => {
          return Err(self.unsupported(UnsupportedSyntax::FunctionOverload));
        }
        _ => {}
      }
    }
    self.expect(TokenKind::LBrace)?;
    // 参数列表已截断回 top，函数体从同一位置开始收集。
    self.statement_list(TokenKind::RBrace)?;
    let end = self.expect(TokenKind::RBrace)?.end;
    let body = self.flush_list(top);
    Ok((parameters, body, end))
  }

  /// 严格模式代码中，参数列表 `list_scratch[top..]` 不能有重名（ES2026 §15.2.1 把
  /// UniqueFormalParameters 的早期错误应用到严格模式的 FormalParameters，见 §15.1.1）。
  ///
  /// 不超过 [`SHORT_PARAMETER_LIST`] 个参数时逐对比较，更长的列表按名称排序后比较相邻项，
  /// 避免逐对比较的二次复杂度。排序在 `list_scratch` 末尾的一份副本上进行，检查完截断回原长度，
  /// 不另外分配内存。有多组重名时报告源码中最早出现的第二个同名参数。
  fn check_duplicate_parameters(&mut self, top: usize) -> Result<(), ParseError> {
    let ast = &self.ast;
    let name = |id: NodeId| match ast.data(id) {
      NodeData::Identifier { text } => ast.text(text),
      other => unreachable!("parameters are identifiers, got {other:?}"),
    };
    let params = &self.list_scratch[top..];
    let duplicate = if params.len() <= SHORT_PARAMETER_LIST {
      // 按源码顺序找第一个与前面某个参数同名的参数
      params.iter().enumerate().find_map(|(i, &id)| {
        params[..i]
          .iter()
          .any(|&p| name(p) == name(id))
          .then_some(id)
      })
    } else {
      let end = self.list_scratch.len();
      self.list_scratch.extend_from_within(top..end);
      let names = &mut self.list_scratch[end..];
      // 节点编号按源码顺序递增，同名参数因此按出现顺序排列
      names.sort_unstable_by(|&a, &b| name(a).cmp(name(b)).then(a.0.cmp(&b.0)));
      let duplicate = names
        .windows(2)
        .filter(|pair| name(pair[0]) == name(pair[1]))
        .map(|pair| pair[1])
        .min_by_key(|id| id.0);
      self.list_scratch.truncate(end);
      duplicate
    };
    match duplicate {
      Some(id) => Err(ParseError {
        offset: ast.span(id).start as usize,
        kind: ParseErrorKind::DuplicateParameter {
          name: name(id).to_owned(),
        },
      }),
      None => Ok(()),
    }
  }

  /// 解析一个参数。当前只支持标识符；完整语法中其他合法的参数开头报尚未支持。
  fn parameter(&mut self) -> Result<NodeId, ParseError> {
    match self.current_token.kind {
      TokenKind::LBrace => Err(self.unsupported(UnsupportedSyntax::BindingPattern)),
      // 只在逗号之后到达这里：尾逗号（ES2026 §15.1 FormalParameters）
      TokenKind::RParen => Err(self.unsupported(UnsupportedSyntax::Parameter(TokenKind::RParen))),
      // TypeScript 的 `this` 参数
      TokenKind::This if self.options.language == Language::TypeScript => {
        Err(self.unsupported(UnsupportedSyntax::Parameter(TokenKind::This)))
      }
      _ => self.identifier(NameRole::Binding),
    }
  }

  /// 解析语句直到 `end`，逐条压入 `list_scratch`，不消费 `end`。
  ///
  /// 顶层以 `Eof` 结束，函数体以 `}` 结束；调用方记录 `top` 并负责 [`Self::flush_list`]。
  fn statement_list(&mut self, end: TokenKind) -> Result<(), ParseError> {
    while self.current_token.kind != end {
      let statement = self.statement_list_item()?;
      self.list_scratch.push(statement);
    }
    Ok(())
  }

  /// 解析一条语句或声明，顶层与函数体共用。
  fn statement_list_item(&mut self) -> Result<NodeId, ParseError> {
    match self.current_token.kind {
      TokenKind::Var => self.variable_declaration(),
      TokenKind::Return if self.in_function => self.return_statement(),
      TokenKind::Return => Err(self.error(ParseErrorKind::ReturnOutsideFunction)),
      TokenKind::Function if !self.in_function => self.function_declaration(),
      TokenKind::Ident if !self.in_function && self.at_interface_declaration()? => {
        self.interface_declaration()
      }
      TokenKind::Eof => Err(self.error(ParseErrorKind::UnterminatedFunctionBody)),
      // `}` 不能开始任何语句，前面自动插入分号后仍是语法错误
      TokenKind::RBrace => Err(self.error(ParseErrorKind::UnexpectedToken {
        expected: TokenKind::Eof,
        found: TokenKind::RBrace,
      })),
      _ if self.in_function => Err(self.unsupported(UnsupportedSyntax::Statement)),
      _ => Err(self.unsupported(UnsupportedSyntax::TopLevelStatement)),
    }
  }

  fn return_statement(&mut self) -> Result<NodeId, ParseError> {
    let keyword = self.expect(TokenKind::Return)?;
    let token = self.current_token;
    // `return [no LineTerminator here] Expression` 是受限产生式：换行后不再解析返回值
    let argument = if token.line_break_before
      || matches!(
        token.kind,
        TokenKind::Semi | TokenKind::RBrace | TokenKind::Eof
      ) {
      None
    } else {
      Some(self.expression()?)
    };
    let end = match self.statement_semicolon()? {
      Some(end) => end,
      None => argument.map_or(keyword.end, |id| self.ast.span(id).end),
    };

    Ok(self.ast.add_node(
      NodeData::ReturnStatement { argument },
      Span {
        start: keyword.start,
        end,
      },
    ))
  }

  fn variable_declaration(&mut self) -> Result<NodeId, ParseError> {
    let start = self.expect(TokenKind::Var)?.start;
    // Future initializers, such as function bodies and object literals, will
    // append their own child lists. Collect the siblings here and append them
    // to extras together once the list is complete.
    let top = self.list_scratch.len();
    let last = loop {
      let declarator = self.variable_declarator()?;
      self.list_scratch.push(declarator);
      if self.current_token.kind != TokenKind::Comma {
        break declarator;
      }
      self.advance()?;
    };
    let declarations = self.flush_list(top);
    let end = match self.statement_semicolon()? {
      Some(end) => end,
      None => self.ast.span(last).end,
    };
    Ok(self.ast.add_node(
      NodeData::VariableDeclaration {
        kind: VariableKind::Var,
        declarations,
      },
      Span { start, end },
    ))
  }

  fn variable_declarator(&mut self) -> Result<NodeId, ParseError> {
    if self.current_token.kind == TokenKind::LBrace {
      return Err(self.unsupported(UnsupportedSyntax::BindingPattern));
    }
    let binding = self.identifier(NameRole::Binding)?;
    if self.options.language == Language::TypeScript && self.current_token.kind == TokenKind::Colon
    {
      return Err(self.unsupported(UnsupportedSyntax::TypeAnnotation));
    }
    let binding_span = self.ast.span(binding);
    let initializer = if self.current_token.kind == TokenKind::Equal {
      self.advance()?;
      Some(self.assignment_expression()?)
    } else {
      None
    };
    let end = initializer.map_or(binding_span.end, |id| self.ast.span(id).end);
    Ok(self.ast.add_node(
      NodeData::VariableDeclarator {
        binding,
        initializer,
      },
      Span {
        start: binding_span.start,
        end,
      },
    ))
  }

  fn expression(&mut self) -> Result<NodeId, ParseError> {
    self.expression_bp(0)
  }

  /// ES2026 §13.15 AssignmentExpression，用于 `Initializer : = AssignmentExpression`。
  /// 当前子集还没有逗号运算符，解析内容与 [`Self::expression`] 相同；单独入口保证
  /// 加入逗号运算符后，初始值不会吞掉下一个声明项。
  fn assignment_expression(&mut self) -> Result<NodeId, ParseError> {
    self.expression_bp(0)
  }

  /// 静态函数，没有动态注册或堆分配
  fn infix_binding_power(kind: TokenKind) -> Option<(BinaryOp, u8, u8)> {
    match kind {
      TokenKind::Plus => Some((BinaryOp::Add, 10, 11)),
      TokenKind::Star => Some((BinaryOp::Multiply, 20, 21)),
      TokenKind::Slash => Some((BinaryOp::Divide, 20, 21)),
      TokenKind::StarStar => Some((BinaryOp::Exponentiate, 30, 30)),
      _ => None,
    }
  }

  fn expression_bp(&mut self, min_bp: u8) -> Result<NodeId, ParseError> {
    self.with_expression_depth(|parser| parser.binary_expression(min_bp))
  }

  fn with_expression_depth(
    &mut self,
    parse: impl FnOnce(&mut Self) -> Result<NodeId, ParseError>,
  ) -> Result<NodeId, ParseError> {
    let limit = self.options.max_nesting_depth;
    if self.depth == limit {
      return Err(self.error(ParseErrorKind::NestingTooDeep { limit }));
    }
    self.depth += 1;
    let result = parse(self);
    self.depth -= 1;
    result
  }

  fn binary_expression(&mut self, min_bp: u8) -> Result<NodeId, ParseError> {
    let mut left = self.prefix()?;
    loop {
      let kind = self.current_token.kind;
      if matches!(
        kind,
        TokenKind::Minus
          | TokenKind::Equal
          | TokenKind::EqualEqual
          | TokenKind::EqualEqualEqual
          | TokenKind::Arrow
          | TokenKind::PlusEqual
          | TokenKind::MinusEqual
          | TokenKind::StarEqual
          | TokenKind::SlashEqual
          | TokenKind::StarStarEqual
      ) {
        return Err(self.unsupported(UnsupportedSyntax::Operator(kind)));
      }

      let Some((operator, left_bp, right_bp)) = Self::infix_binding_power(kind) else {
        break;
      };
      if left_bp < min_bp {
        break;
      }

      // 只检查直接左节点：括号包装的一元表达式是合法的。
      if operator == BinaryOp::Exponentiate
        && matches!(self.ast.data(left), NodeData::UnaryExpression { .. })
      {
        return Err(self.error(ParseErrorKind::UnaryBeforeExponentiation));
      }

      self.advance()?;
      let right = self.expression_bp(right_bp)?;
      let span = Span {
        start: self.ast.span(left).start,
        end: self.ast.span(right).end,
      };
      left = self.ast.add_node(
        NodeData::BinaryExpression {
          operator,
          left,
          right,
        },
        span,
      );
    }

    Ok(left)
  }

  fn prefix(&mut self) -> Result<NodeId, ParseError> {
    match self.current_token.kind {
      TokenKind::Plus => self.unary(UnaryOp::Plus),
      TokenKind::Minus => self.unary(UnaryOp::Minus),
      TokenKind::PlusPlus => self.prefix_update(UpdateOp::PrefixIncrement),
      TokenKind::MinusMinus => self.prefix_update(UpdateOp::PrefixDecrement),
      _ => {
        let argument = self.primary()?;
        let token = self.current_token;
        let operator = match token.kind {
          TokenKind::PlusPlus => UpdateOp::PostfixIncrement,
          TokenKind::MinusMinus => UpdateOp::PostfixDecrement,
          _ => return Ok(argument),
        };
        if token.line_break_before {
          return Ok(argument);
        }
        let update = self.update_expression(operator, token.span, argument)?;
        self.advance()?;
        Ok(update)
      }
    }
  }

  fn unary(&mut self, operator: UnaryOp) -> Result<NodeId, ParseError> {
    let start = self.current_token.span.start;
    self.advance()?;
    let argument = self.expression_bp(PREFIX_BINDING_POWER)?;
    let span = Span {
      start,
      end: self.ast.span(argument).end,
    };
    Ok(
      self
        .ast
        .add_node(NodeData::UnaryExpression { operator, argument }, span),
    )
  }

  fn prefix_update(&mut self, operator: UpdateOp) -> Result<NodeId, ParseError> {
    let operator_span = self.current_token.span;
    self.advance()?;
    let argument = match self.options.language {
      Language::JavaScript => self.expression_bp(PREFIX_BINDING_POWER)?,
      // TypeScript's parseUpdateExpression takes a LeftHandSideExpression here.
      // In the supported subset, primary() covers that grammar layer.
      Language::TypeScript => self.with_expression_depth(Self::primary)?,
    };
    self.update_expression(operator, operator_span, argument)
  }

  fn update_expression(
    &mut self,
    operator: UpdateOp,
    operator_span: Span,
    argument: NodeId,
  ) -> Result<NodeId, ParseError> {
    self.validate_update_target(argument, operator_span.start as usize)?;
    let argument_span = self.ast.span(argument);
    let span = match operator {
      UpdateOp::PrefixIncrement | UpdateOp::PrefixDecrement => Span {
        start: operator_span.start,
        end: argument_span.end,
      },
      UpdateOp::PostfixIncrement | UpdateOp::PostfixDecrement => Span {
        start: argument_span.start,
        end: operator_span.end,
      },
    };
    Ok(
      self
        .ast
        .add_node(NodeData::UpdateExpression { operator, argument }, span),
    )
  }

  fn validate_update_target(&self, argument: NodeId, offset: usize) -> Result<(), ParseError> {
    let mut target = self.ast.data(argument);
    if self.options.language == Language::TypeScript {
      // The TS binder's update checks examine direct identifiers. The
      // checker handles reference and operand type checks separately.
      if let NodeData::Identifier { text } = target {
        let name = self.ast.text(text);
        if matches!(name, "eval" | "arguments") {
          return Err(ParseError {
            offset: self.ast.span(argument).start as usize,
            kind: ParseErrorKind::RestrictedUpdateIdentifier {
              name: name.to_owned(),
            },
          });
        }
      }
      return Ok(());
    }

    // ES2026 §8.6.4: parentheses preserve the inner assignment target type.
    let mut target_id = argument;
    while let NodeData::ParenthesizedExpression { expression } = target {
      target_id = expression;
      target = self.ast.data(expression);
    }
    let NodeData::Identifier { text } = target else {
      return Err(ParseError {
        offset,
        kind: ParseErrorKind::InvalidUpdateTarget,
      });
    };
    // ES2026 §8.6.4: in strict mode code, `eval` and `arguments` are not simple targets.
    let name = self.ast.text(text);
    if self.name_context.strict && matches!(name, "eval" | "arguments") {
      return Err(ParseError {
        offset: self.ast.span(target_id).start as usize,
        kind: ParseErrorKind::RestrictedUpdateIdentifier {
          name: name.to_owned(),
        },
      });
    }
    Ok(())
  }

  /// 从 `current` 开始解析一个基本表达式，返回其 AST 节点编号。
  /// 解析成功后，`current` 保存紧随该表达式的 token。
  fn primary(&mut self) -> Result<NodeId, ParseError> {
    match self.current_token.kind {
      TokenKind::LParen => {
        let start = self.expect(TokenKind::LParen)?.start;
        if self.current_token.kind == TokenKind::RParen {
          // `() => …` 的空参数列表
          return Err(self.unsupported(UnsupportedSyntax::ArrowFunction));
        }
        let expression = self.expression()?;
        let end = self.expect_after_expression(TokenKind::RParen)?.end;
        Ok(self.ast.add_node(
          NodeData::ParenthesizedExpression { expression },
          Span { start, end },
        ))
      }

      TokenKind::True | TokenKind::False => {
        let kind = self.current_token.kind;
        let value = kind == TokenKind::True;
        let span = self.expect(kind)?;
        Ok(self.ast.add_node(NodeData::BooleanLiteral { value }, span))
      }

      TokenKind::Null => {
        let span = self.expect(TokenKind::Null)?;
        Ok(self.ast.add_node(NodeData::NullLiteral, span))
      }

      TokenKind::String => {
        let token = self.current_token;
        let content = Span {
          start: token.span.start + 1,
          end: token.span.end - 1,
        };

        let text = if token.contains_escape {
          let raw = self.ast.source_text(content);
          self.ast.intern_with(|pool| decode_string_into(raw, pool))
        } else {
          TextRef::Source(content)
        };

        self.advance()?;
        Ok(
          self
            .ast
            .add_node(NodeData::StringLiteral { text }, token.span),
        )
      }

      TokenKind::Number => {
        let span = self.expect(TokenKind::Number)?;
        let value = self
          .ast
          .source_text(span)
          .parse::<f64>()
          .expect("decimal integer tokens contain only ASCII digits");

        Ok(self.ast.add_node(NodeData::NumberLiteral { value }, span))
      }
      // Module 顶层的 `await` 可能开始 top-level await 表达式（ES2026 §16.2.1 与 §15.8）。
      TokenKind::Await if self.options.source_type == SourceType::Module && !self.in_function => {
        Err(self.unsupported(UnsupportedSyntax::ExpressionStart(TokenKind::Await)))
      }
      // 完整语法中可以开始表达式、但尚未支持的 token：`this`、`new`、关键字一元运算符、函数和类
      // 表达式、`super`、`import`、对象字面量和正则字面量。必须位于名称分支之前，否则未转义的
      // 关键字会被当成保留字名称，报告确定的语法错误。
      // 表达式开头按 InputElementRegExp 扫描，`/` 和 `/=` 都开始正则字面量（ES2026 §12、§12.9.5，
      // 如 `/=/`）；tsc 的 parsePrimaryExpression 对 SlashToken 和 SlashEqualsToken 都调用 reScanSlashToken。
      kind @ (TokenKind::This
      | TokenKind::New
      | TokenKind::Typeof
      | TokenKind::Void
      | TokenKind::Delete
      | TokenKind::Function
      | TokenKind::Class
      | TokenKind::Super
      | TokenKind::Import
      | TokenKind::LBrace
      | TokenKind::Slash
      | TokenKind::SlashEqual) => Err(self.unsupported(UnsupportedSyntax::ExpressionStart(kind))),
      // 这个分支必须位于 True、`False`、`Null` 字面量分支之后，否则普通字面量会被送进名称校验
      kind if is_name_token(kind) => self.identifier(NameRole::Reference),
      _ => Err(self.error(ParseErrorKind::ExpectedExpression)),
    }
  }

  /// 识别标识符
  fn identifier(&mut self, role: NameRole) -> Result<NodeId, ParseError> {
    let token = self.current_token;

    if !is_name_token(token.kind) {
      return Err(self.error(ParseErrorKind::UnexpectedToken {
        expected: TokenKind::Ident,
        found: token.kind,
      }));
    }

    // 不含转义的名称直接引用源码；含转义的名称先解码进字符串池，再按解码值校验。
    // 校验失败时整次解析中止，池里多出的文本不会被使用。
    let text = if token.contains_escape {
      let raw = self.ast.source_text(token.span);
      self
        .ast
        .intern_with(|pool| decode_identifier_into(raw, pool))
    } else {
      TextRef::Source(token.span)
    };

    validate_name(self.ast.text(text), role, self.name_context).map_err(|kind| ParseError {
      offset: token.span.start as usize,
      kind,
    })?;

    self.advance()?;

    Ok(self.ast.add_node(NodeData::Identifier { text }, token.span))
  }
}
