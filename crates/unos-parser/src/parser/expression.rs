use super::{
  Language, NameContext, NameRole, ParseError, ParseErrorKind, Parser, SourceType, Token,
  TokenKind, UnsupportedSyntax, decode_string_into, is_name_token, validate_name,
};
use crate::ast::{BinaryOp, NodeData, NodeId, Span, TextRef, UnaryOp, UpdateOp};

/// 赋值表达式的下限，高于预留给逗号运算符的 1。
const ASSIGNMENT_BINDING_POWER: u8 = 2;
const PREFIX_BINDING_POWER: u8 = 40;

impl Parser<'_, '_> {
  pub(super) fn expression(&mut self) -> Result<NodeId, ParseError> {
    self.expression_bp(0)
  }

  /// ES2026 §13.15 AssignmentExpression，用于 `Initializer : = AssignmentExpression`。
  ///
  /// 下限排除逗号运算符，初始值因此不会吞掉下一个声明项。
  pub(super) fn assignment_expression(&mut self) -> Result<NodeId, ParseError> {
    self.expression_bp(ASSIGNMENT_BINDING_POWER)
  }

  /// 静态函数，没有动态注册或堆分配
  ///
  /// 优先级见 ES2026 §13.6–§13.13 和 TypeScript main `tsc/internal/ast/precedence.go` 的
  /// `GetBinaryOperatorPrecedence`。1、2 留给逗号，17、18 留给移位运算符。
  fn infix_binding_power(kind: TokenKind) -> Option<(BinaryOp, u8, u8)> {
    Some(match kind {
      // `??` 的右操作数按 tsc 解析到 `&&` 层，混用由 check_nullish_mixing 拒绝
      TokenKind::PipePipe => (BinaryOp::LogicalOr, 3, 4),
      TokenKind::QuestionQuestion => (BinaryOp::NullishCoalesce, 3, 4),
      TokenKind::AmpersandAmpersand => (BinaryOp::LogicalAnd, 5, 6),
      TokenKind::Pipe => (BinaryOp::BitwiseOr, 7, 8),
      TokenKind::Caret => (BinaryOp::BitwiseXor, 9, 10),
      TokenKind::Ampersand => (BinaryOp::BitwiseAnd, 11, 12),
      TokenKind::EqualEqual => (BinaryOp::Equal, 13, 14),
      TokenKind::BangEqual => (BinaryOp::NotEqual, 13, 14),
      TokenKind::EqualEqualEqual => (BinaryOp::StrictEqual, 13, 14),
      TokenKind::BangEqualEqual => (BinaryOp::StrictNotEqual, 13, 14),
      TokenKind::In => (BinaryOp::In, 15, 16),
      TokenKind::Instanceof => (BinaryOp::Instanceof, 15, 16),
      TokenKind::Plus => (BinaryOp::Add, 19, 20),
      TokenKind::Minus => (BinaryOp::Subtract, 19, 20),
      TokenKind::Star => (BinaryOp::Multiply, 21, 22),
      TokenKind::Slash => (BinaryOp::Divide, 21, 22),
      TokenKind::Percent => (BinaryOp::Remainder, 21, 22),
      TokenKind::StarStar => (BinaryOp::Exponentiate, 23, 23),
      _ => return None,
    })
  }

  /// 已切成 token、但尚未支持的赋值运算符和 `=>`。
  fn is_unsupported_operator(kind: TokenKind) -> bool {
    matches!(
      kind,
      TokenKind::Equal
        | TokenKind::Arrow
        | TokenKind::PlusEqual
        | TokenKind::MinusEqual
        | TokenKind::StarEqual
        | TokenKind::SlashEqual
        | TokenKind::PercentEqual
        | TokenKind::StarStarEqual
        | TokenKind::AmpersandEqual
        | TokenKind::PipeEqual
        | TokenKind::CaretEqual
        | TokenKind::AmpersandAmpersandEqual
        | TokenKind::PipePipeEqual
        | TokenKind::QuestionQuestionEqual
    )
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
      let Some((operator, left_bp, right_bp)) = Self::infix_binding_power(kind) else {
        if Self::is_unsupported_operator(kind) {
          return Err(self.unsupported(UnsupportedSyntax::Operator(kind)));
        }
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
      if matches!(operator, BinaryOp::NullishCoalesce | BinaryOp::LogicalOr) {
        self.check_nullish_mixing(operator, left, right, min_bp)?;
      }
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

  /// 拒绝未加括号的 `??` 与 `||`、`&&` 混用，只在解析完 `??` 或 `||` 的右操作数之后调用。
  ///
  /// ES2026 §13.13：CoalesceExpression 和 LogicalORExpression 不能互为未加括号的操作数，
  /// `??` 的操作数也不能是 `&&`。
  ///
  /// TypeScript main `tsc/internal/checker/checker.go` 的 `checkNullishCoalesceOperands`
  /// （TS5076）比 ES2026 宽松：`??` 的父节点是二元表达式时，只在父运算符为 `||` 时报错；
  /// 左操作数是二元表达式时不检查右操作数。父运算符就是当前 token。
  fn check_nullish_mixing(
    &self,
    operator: BinaryOp,
    left: NodeId,
    right: NodeId,
    min_bp: u8,
  ) -> Result<(), ParseError> {
    use BinaryOp::{LogicalAnd, LogicalOr, NullishCoalesce};
    let binary = |id: NodeId| match self.ast.data(id) {
      NodeData::BinaryExpression { operator, .. } => Some(operator),
      _ => None,
    };
    let left_operator = binary(left);
    let conflict = if operator == LogicalOr {
      (left_operator == Some(NullishCoalesce)).then_some(left)
    } else if self.options.language == Language::TypeScript && self.nullish_parent_unchecked(min_bp)
    {
      None
    } else if matches!(left_operator, Some(LogicalOr | LogicalAnd)) {
      Some(left)
    } else if binary(right) == Some(LogicalAnd)
      && (self.options.language == Language::JavaScript || left_operator.is_none())
    {
      Some(right)
    } else {
      None
    };
    match conflict {
      Some(id) => Err(ParseError {
        offset: self.ast.span(id).start as usize,
        kind: ParseErrorKind::MixedNullishCoalescing,
      }),
      None => Ok(()),
    }
  }

  /// 刚解析完的 `??` 在 tsc 中是否以其他二元表达式为父节点，或表达式还要由尚未支持的语法
  /// 延续、因而不能断定。父运算符为 `||` 时返回 `true`，由 `||` 自己检查左操作数。
  ///
  /// tsc 把赋值和逗号也表示为二元表达式，这两项例外须一直保留；`min_bp` 低于赋值层时逗号
  /// 才是运算符。`(`、`as`、`satisfies` 和 `async` 之后的名称只因尚未支持而例外：实现后它们会先被
  /// 解析进右操作数，届时必须删除对应例外，否则会误接受 tsc 拒绝的输入。
  fn nullish_parent_unchecked(&self, min_bp: u8) -> bool {
    let token = self.current_token;
    match token.kind {
      TokenKind::PipePipe | TokenKind::QuestionQuestion | TokenKind::LParen => true,
      TokenKind::Comma => min_bp < ASSIGNMENT_BINDING_POWER,
      // 同一行的 `as`、`satisfies`，以及 `async` 之后的 `function` 或参数名
      kind if is_name_token(kind) => !token.line_break_before,
      kind => Self::is_unsupported_operator(kind),
    }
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
          return Err(self.update_target_error(
            argument,
            self.ast.span(argument).start as usize,
            ParseErrorKind::RestrictedUpdateIdentifier {
              name: name.to_owned(),
            },
          ));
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
      return Err(self.update_target_error(argument, offset, ParseErrorKind::InvalidUpdateTarget));
    };
    // ES2026 §8.6.4: in strict mode code, `eval` and `arguments` are not simple targets.
    let name = self.ast.text(text);
    if self.name_context.strict && matches!(name, "eval" | "arguments") {
      return Err(self.update_target_error(
        argument,
        self.ast.span(target_id).start as usize,
        ParseErrorKind::RestrictedUpdateIdentifier {
          name: name.to_owned(),
        },
      ));
    }
    Ok(())
  }

  /// 更新目标校验失败时的诊断；操作数后面还有 `(` 时操作数尚未解析完，报尚未支持。
  ///
  /// `++eval(1).x` 的操作数是整个成员表达式（ES2026 §13.3、§13.4），不是 `eval`。
  /// 一元和更新表达式不能作被调用者，`++-1(0)` 中的 `(` 只延续内层的 `1`，仍是语法错误；
  /// 括号包装的 `++(-1)(0).x` 合法，所以检查去括号之前的 `argument`。
  ///
  /// `.`、`[`、`?.` 和模板目前由 lexer 先报尚未支持；加入这些 token 时须同步扩展这里。
  #[cold]
  fn update_target_error(
    &self,
    argument: NodeId,
    offset: usize,
    kind: ParseErrorKind,
  ) -> ParseError {
    let token = self.current_token.kind;
    if token == TokenKind::LParen
      && !matches!(
        self.ast.data(argument),
        NodeData::UnaryExpression { .. } | NodeData::UpdateExpression { .. }
      )
    {
      return self.unsupported(UnsupportedSyntax::ExpressionContinuation(token));
    }
    ParseError { kind, offset }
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

  /// 期望表达式之后紧跟 `kind`，返回它的 Span 并前进。
  fn expect_after_expression(&mut self, kind: TokenKind) -> Result<Span, ParseError> {
    if self.current_token.kind != kind {
      return Err(self.unexpected_after_expression(kind));
    }
    let span = self.current_token.span;
    self.advance()?;
    Ok(span)
  }

  /// 完整语法中能接在表达式之后延续它、当前子集尚未支持的 token：调用的 `(` 和
  /// 逗号表达式。
  pub(super) fn continues_expression(kind: TokenKind) -> bool {
    matches!(kind, TokenKind::LParen | TokenKind::Comma)
  }

  /// 表达式之后没有遇到 `expected`。
  ///
  /// 当前子集只认识一部分能接在表达式后面的 token。完整语法中可能延续表达式的 token
  /// 报尚未支持；其余 token 确实不能出现在这里，报 [`ParseErrorKind::UnexpectedToken`]。
  #[cold]
  pub(super) fn unexpected_after_expression(&self, expected: TokenKind) -> ParseError {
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
    } else if typescript && token.kind == TokenKind::Colon && self.after_parenthesized_identifier()
    {
      // `(a): T => …` 的返回类型注解。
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

  /// 刚解析完的表达式；没有初始值的声明项返回 `None`。
  fn last_expression(&self) -> Option<NodeId> {
    // 子节点先于父节点加入，因此最后一个节点是表达式的根；变量声明中是刚结束的声明项。
    let id = self.ast.last_node()?;
    debug_assert!(self.ast.span(id).end <= self.current_token.span.start);
    match self.ast.data(id) {
      NodeData::VariableDeclarator { initializer, .. } => initializer,
      _ => Some(id),
    }
  }

  /// 刚解析完的表达式是否恰好是 `(标识符)`，即可能是箭头函数的参数列表。
  ///
  /// 箭头函数不能作运算符的操作数，所以只看表达式的根。对应 TypeScript main
  /// `tsc/internal/parser/parser.go` 的 `nextIsParenthesizedArrowFunctionExpression`。
  #[cold]
  fn after_parenthesized_identifier(&self) -> bool {
    let Some(id) = self.last_expression() else {
      return false;
    };
    let NodeData::ParenthesizedExpression { expression } = self.ast.data(id) else {
      return false;
    };
    matches!(self.ast.data(expression), NodeData::Identifier { .. })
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
    let mut id = self.last_expression()?;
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
}
