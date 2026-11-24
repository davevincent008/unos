use super::{
  Language, NameContext, NameRole, ParseError, ParseErrorKind, Parser, SourceType, Token,
  TokenKind, UnsupportedSyntax, decode_string_into, is_name_token, validate_name,
};
use crate::ast::{BinaryOp, NodeData, NodeId, Span, TextRef, UnaryOp, UpdateOp};

const PREFIX_BINDING_POWER: u8 = 40;

impl Parser<'_, '_> {
  pub(super) fn expression(&mut self) -> Result<NodeId, ParseError> {
    self.expression_bp(0)
  }

  /// ES2026 §13.15 AssignmentExpression，用于 `Initializer : = AssignmentExpression`。
  /// 当前子集还没有逗号运算符，解析内容与 [`Self::expression`] 相同；单独入口保证
  /// 加入逗号运算符后，初始值不会吞掉下一个声明项。
  pub(super) fn assignment_expression(&mut self) -> Result<NodeId, ParseError> {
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

  /// 完整语法中能接在表达式之后延续它、当前子集尚未支持的 token：调用的 `(`、
  /// 逗号表达式和关系运算符。
  pub(super) fn continues_expression(kind: TokenKind) -> bool {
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
