use super::numeric_literal::numeric_value;
use super::{
  Context, Language, NameContext, NameRole, ParseError, ParseErrorKind, Parser, SourceType, Token,
  TokenKind, UnsupportedSyntax, decode_string_into, is_name_token, validate_name,
};
use crate::ast::{AssignmentOp, BinaryOp, NodeData, NodeId, Span, TextRef, UnaryOp, UpdateOp};

/// 赋值表达式的下限，高于预留给逗号运算符的 1。
///
/// 下限不超过它时，二元运算链之后还可以接条件 `?:` 和赋值运算符；下限为 0 时还可以接逗号。
const ASSIGNMENT_BINDING_POWER: u8 = 2;
/// 由调用方自己接逗号链时，首项的下限：与 0 相同，只是不接逗号。
///
/// 首项之后若是逗号，它在 tsc 中仍是逗号 BinaryExpression 的操作数，`??` 混用检查按下限
/// 低于赋值层判断（[`Parser::nullish_parent_unchecked`]），所以不能直接用赋值层的下限。
const SEQUENCE_ITEM_BINDING_POWER: u8 = 1;
const PREFIX_BINDING_POWER: u8 = 40;

/// ES2026 §8.6.4 AssignmentTargetType 在当前子集中的取值。
enum AssignmentTargetType {
  Simple,
  /// 非严格代码中的调用（ES2026 §8.6.4 的 Normative Optional 规则，见 Annex B.3.9）：
  /// 更新表达式、`=` 和复合赋值接受，求值时抛 ReferenceError；逻辑赋值不接受。
  WebCompat,
  /// 严格代码中的 `eval`、`arguments`；字段是剥去括号后的标识符。
  RestrictedIdentifier(NodeId),
  Invalid,
}

impl Parser<'_, '_> {
  /// ES2026 §13.16 Expression，包括逗号表达式。
  pub(super) fn expression(&mut self) -> Result<NodeId, ParseError> {
    self.expression_bp(0, false)
  }

  /// ES2026 §13.15 AssignmentExpression，用于 `Initializer : = AssignmentExpression`、实参和
  /// 条件表达式的两个分支。
  ///
  /// 下限排除逗号运算符，初始值因此不会吞掉下一个声明项。
  pub(super) fn assignment_expression(&mut self) -> Result<NodeId, ParseError> {
    self.expression_bp(ASSIGNMENT_BINDING_POWER, false)
  }

  /// 静态函数，没有动态注册或堆分配
  ///
  /// 优先级见 ES2026 §13.6–§13.13 和 TypeScript main `tsc/internal/ast/precedence.go` 的
  /// `GetBinaryOperatorPrecedence`。1、2 留给逗号。
  ///
  /// `>=`、`>>`、`>>>` 只有在 [`Self::binary_expression`] 重新扫描 `>` 之后才会出现。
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
      // ES2026 §13.10 RelationalExpression 与 §13.9 ShiftExpression
      TokenKind::Less => (BinaryOp::LessThan, 15, 16),
      TokenKind::Greater => (BinaryOp::GreaterThan, 15, 16),
      TokenKind::LessEqual => (BinaryOp::LessThanEqual, 15, 16),
      TokenKind::GreaterEqual => (BinaryOp::GreaterThanEqual, 15, 16),
      TokenKind::LessLess => (BinaryOp::LeftShift, 17, 18),
      TokenKind::GreaterGreater => (BinaryOp::SignedRightShift, 17, 18),
      TokenKind::GreaterGreaterGreater => (BinaryOp::UnsignedRightShift, 17, 18),
      TokenKind::Plus => (BinaryOp::Add, 19, 20),
      TokenKind::Minus => (BinaryOp::Subtract, 19, 20),
      TokenKind::Star => (BinaryOp::Multiply, 21, 22),
      TokenKind::Slash => (BinaryOp::Divide, 21, 22),
      TokenKind::Percent => (BinaryOp::Remainder, 21, 22),
      TokenKind::StarStar => (BinaryOp::Exponentiate, 23, 23),
      _ => return None,
    })
  }

  /// 赋值运算符对应的 [`AssignmentOp`]（ES2026 §13.15 AssignmentOperator 与 `&&=`、`||=`、`??=`）。
  fn assignment_operator(kind: TokenKind) -> Option<AssignmentOp> {
    Some(match kind {
      TokenKind::Equal => AssignmentOp::Assign,
      TokenKind::PlusEqual => AssignmentOp::Add,
      TokenKind::MinusEqual => AssignmentOp::Subtract,
      TokenKind::StarEqual => AssignmentOp::Multiply,
      TokenKind::SlashEqual => AssignmentOp::Divide,
      TokenKind::PercentEqual => AssignmentOp::Remainder,
      TokenKind::StarStarEqual => AssignmentOp::Exponentiate,
      TokenKind::AmpersandEqual => AssignmentOp::BitwiseAnd,
      TokenKind::PipeEqual => AssignmentOp::BitwiseOr,
      TokenKind::CaretEqual => AssignmentOp::BitwiseXor,
      TokenKind::AmpersandAmpersandEqual => AssignmentOp::LogicalAnd,
      TokenKind::PipePipeEqual => AssignmentOp::LogicalOr,
      TokenKind::QuestionQuestionEqual => AssignmentOp::NullishCoalesce,
      TokenKind::LessLessEqual => AssignmentOp::LeftShift,
      TokenKind::GreaterGreaterEqual => AssignmentOp::SignedRightShift,
      TokenKind::GreaterGreaterGreaterEqual => AssignmentOp::UnsignedRightShift,
      _ => return None,
    })
  }

  /// `binary_parent`：本次调用的结果直接作 tsc 中 BinaryExpression 的操作数，即赋值的右侧
  /// 和逗号表达式第一项之后的各项。只由 [`Self::nullish_parent_unchecked`] 读取。
  fn expression_bp(&mut self, min_bp: u8, binary_parent: bool) -> Result<NodeId, ParseError> {
    self.with_nesting_depth(|parser| parser.binary_expression(min_bp, binary_parent))
  }

  /// 在多一层嵌套的深度下运行 `parse`。表达式和嵌套语句（块、`if`、循环）共用这一个计数器，
  /// 上限是 [`ParseOptions::max_nesting_depth`](crate::ParseOptions::max_nesting_depth)。
  pub(super) fn with_nesting_depth(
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

  /// 在 `[+In]` 上下文中运行 `parse`，结束后恢复外层的 [`Context::DISALLOW_IN`]。
  ///
  /// 只有 `for` 头部会设置这一位；其余位置原本就是 `[+In]`，这里只多一个字节的读写。
  #[inline]
  pub(super) fn with_in_allowed<T>(
    &mut self,
    parse: impl FnOnce(&mut Self) -> Result<T, ParseError>,
  ) -> Result<T, ParseError> {
    self.with_context(self.context.without(Context::DISALLOW_IN), parse)
  }

  fn binary_expression(&mut self, min_bp: u8, binary_parent: bool) -> Result<NodeId, ParseError> {
    let mut left = self.prefix()?;
    loop {
      // 运算符位置的 `>` 与紧随的 `>`、`=` 合并（tsc parser.go `parseBinaryExpressionRest` 先调用
      // `reScanGreaterThanToken`）。合并结果也可能是 `>>=`、`>>>=`，由下面的赋值分支处理。
      // 已合并的 token 不再是 `Greater`，所以同一个 token 不会重复扫描。
      if self.current_token.kind == TokenKind::Greater {
        self.current_token = self.lexer.rescan_greater_than(self.current_token);
      }
      let kind = self.current_token.kind;
      // `[~In]` 中 `in` 不是运算符，二元运算链在它之前结束（见 `Context::DISALLOW_IN`）。
      let operator = match Self::infix_binding_power(kind) {
        Some((BinaryOp::In, ..)) if self.context.contains(Context::DISALLOW_IN) => None,
        operator => operator,
      };
      let Some((operator, left_bp, right_bp)) = operator else {
        // 二元运算链到此结束。条件、赋值和逗号的优先级都低于全部二元运算符，
        // 只在这个分支里判断，不增加二元运算链的开销。
        if kind == TokenKind::Arrow {
          return Err(self.unsupported(UnsupportedSyntax::Operator(kind)));
        }
        if min_bp > ASSIGNMENT_BINDING_POWER {
          break;
        }
        return self.low_precedence_rest(left, min_bp);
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
      let right = self.expression_bp(right_bp, false)?;
      if matches!(operator, BinaryOp::NullishCoalesce | BinaryOp::LogicalOr) {
        self.check_nullish_mixing(operator, left, right, min_bp, binary_parent)?;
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

  /// 二元运算链 `left` 之后的条件、赋值（下限不超过赋值层时）和逗号（下限为 0 时）。
  ///
  /// 赋值和条件的右侧按 AssignmentExpression 解析，会吞掉其后的条件和赋值，因此两者至多
  /// 出现一个；之后只可能再接逗号。
  fn low_precedence_rest(&mut self, left: NodeId, min_bp: u8) -> Result<NodeId, ParseError> {
    let kind = self.current_token.kind;
    let mut expression = if let Some(operator) = Self::assignment_operator(kind) {
      self.assignment(operator, left)?
    } else if kind == TokenKind::Question {
      self.conditional(left)?
    } else {
      left
    };
    if min_bp == 0 && self.current_token.kind == TokenKind::Comma {
      expression = self.sequence(expression, false)?;
    }
    Ok(expression)
  }

  /// `left operator AssignmentExpression`（ES2026 §13.15），右结合。
  ///
  /// 当前 token 是赋值运算符。左侧须是 LeftHandSideExpression：`a + b = c`、`++a = 1`、
  /// `a++ = 1` 在两种模式下都是语法错误（tsc 的 `parseAssignmentExpressionOrHigher` 只在
  /// `isLeftHandSideExpression` 时接赋值，否则报 TS1005）。
  fn assignment(&mut self, operator: AssignmentOp, left: NodeId) -> Result<NodeId, ParseError> {
    self.validate_assignment_target(operator, left)?;
    self.advance()?;
    let right = self.expression_bp(ASSIGNMENT_BINDING_POWER, true)?;
    let span = Span {
      start: self.ast.span(left).start,
      end: self.ast.span(right).end,
    };
    Ok(self.ast.add_node(
      NodeData::AssignmentExpression {
        operator,
        left,
        right,
      },
      span,
    ))
  }

  /// `test ? AssignmentExpression : AssignmentExpression`（ES2026 §13.14）。当前 token 是 `?`。
  fn conditional(&mut self, test: NodeId) -> Result<NodeId, ParseError> {
    self.expect(TokenKind::Question)?;
    // TypeScript main `parser.go` 的 `isParenthesizedArrowFunctionExpressionWorker`：
    // `(a?:`、`(a?,`、`(a?=`、`(a?)` 一定是带可选参数的箭头函数。这里看不到 `(`，只要求
    // 条件是单个标识符；`a ? : b` 这类非法输入因此也报尚未支持。JavaScript 没有可选参数。
    if self.options.language == Language::TypeScript
      && matches!(
        self.current_token.kind,
        TokenKind::Colon | TokenKind::Comma | TokenKind::Equal | TokenKind::RParen
      )
      && matches!(self.ast.data(test), NodeData::Identifier { .. })
    {
      return Err(self.unsupported(UnsupportedSyntax::ArrowFunction));
    }
    // ConditionalExpression 的 `?` 分支是 AssignmentExpression[+In]，`:` 分支沿用外层参数。
    let consequent = self.with_in_allowed(Self::assignment_expression)?;
    self.expect_after_expression(TokenKind::Colon)?;
    let alternate = self.assignment_expression()?;
    let span = Span {
      start: self.ast.span(test).start,
      end: self.ast.span(alternate).end,
    };
    Ok(self.ast.add_node(
      NodeData::ConditionalExpression {
        test,
        consequent,
        alternate,
      },
      span,
    ))
  }

  /// `first , AssignmentExpression , …`（ES2026 §13.16）。当前 token 是 `,`。
  ///
  /// 各项收集到 `list_scratch`，在同一层循环里接上：长逗号链不累计嵌套层数，也不形成深树。
  ///
  /// `in_parentheses` 表示逗号链直接位于 `primary` 的 `(` 之内，可能是箭头函数的参数列表。
  /// TypeScript 中逗号后的 `public b`、`readonly b` 等只能是带修饰符的参数，见
  /// [`Self::at_modifier_arrow_parameter`]；其他位置的逗号链不做这项检查。
  fn sequence(&mut self, first: NodeId, in_parentheses: bool) -> Result<NodeId, ParseError> {
    let top = self.list_scratch.len();
    self.list_scratch.push(first);
    let mut last = first;
    while self.current_token.kind == TokenKind::Comma {
      self.advance()?;
      if in_parentheses
        && self.options.language == Language::TypeScript
        && self.at_modifier_arrow_parameter()
      {
        self.list_scratch.truncate(top);
        return Err(self.unsupported(UnsupportedSyntax::ArrowFunction));
      }
      // `(a, b,) => …`：ES2026 §15.3 CoverParenthesizedExpressionAndArrowParameterList 允许
      // `( Expression , )`，它只能是箭头函数的参数列表。当前子集中只有括号表达式会在逗号
      // 之后遇到 `)`（实参列表自己处理逗号）。
      if self.current_token.kind == TokenKind::RParen {
        self.list_scratch.truncate(top);
        return Err(self.unsupported(UnsupportedSyntax::ArrowFunction));
      }
      last = self.expression_bp(ASSIGNMENT_BINDING_POWER, true)?;
      self.list_scratch.push(last);
    }
    let span = Span {
      start: self.ast.span(first).start,
      end: self.ast.span(last).end,
    };
    let expressions = self.flush_list(top);
    Ok(
      self
        .ast
        .add_node(NodeData::SequenceExpression { expressions }, span),
    )
  }

  /// 拒绝未加括号的 `??` 与 `||`、`&&` 混用，只在解析完 `??` 或 `||` 的右操作数之后调用。
  ///
  /// ES2026 §13.13：CoalesceExpression 和 LogicalORExpression 不能互为未加括号的操作数，
  /// `??` 的操作数也不能是 `&&`。
  ///
  /// TypeScript main `tsc/internal/checker/checker.go` 的 `checkNullishCoalesceOperands`
  /// （TS5076，核对时 `main` 为 `e0fce98e`）比 ES2026 宽松：`??` 的父节点是二元表达式时，
  /// 只在父运算符为 `||` 时报错；左操作数是二元表达式时不检查右操作数。
  fn check_nullish_mixing(
    &self,
    operator: BinaryOp,
    left: NodeId,
    right: NodeId,
    min_bp: u8,
    binary_parent: bool,
  ) -> Result<(), ParseError> {
    use BinaryOp::{LogicalAnd, LogicalOr, NullishCoalesce};
    let binary = |id: NodeId| match self.ast.data(id) {
      NodeData::BinaryExpression { operator, .. } => Some(operator),
      _ => None,
    };
    let left_operator = binary(left);
    let conflict = if operator == LogicalOr {
      (left_operator == Some(NullishCoalesce)).then_some(left)
    } else if self.options.language == Language::TypeScript
      && self.nullish_parent_unchecked(min_bp, binary_parent)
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
  /// tsc 把赋值和逗号也表示为二元表达式：`x = a && b ?? c` 和 `a && b ?? c, d` 不报 TS5076，
  /// `var x = a && b ?? c` 和 `x = (a && b ?? c)` 报。`??` 的优先级低于其余二元运算符，只能
  /// 在下限不超过赋值层的调用里形成，成为该调用结果的根，或被其后的 `?`、`||`、`??`、`,`
  /// 包住：`?` 使父节点成为条件表达式，必须检查；其余情况由 `binary_parent` 和当前 token 判断。
  ///
  /// `as`、`satisfies` 和 `async` 之后的名称只因尚未支持而例外：实现后它们会先被解析进右操作数，
  /// 届时必须删除对应例外，否则会误接受 tsc 拒绝的输入。
  fn nullish_parent_unchecked(&self, min_bp: u8, binary_parent: bool) -> bool {
    let token = self.current_token;
    match token.kind {
      TokenKind::PipePipe | TokenKind::QuestionQuestion => true,
      TokenKind::Question => false,
      TokenKind::Comma => binary_parent || min_bp < ASSIGNMENT_BINDING_POWER,
      // `a && b ?? c = d` 的左侧不是 LeftHandSideExpression，随后会报语法错误。
      kind if Self::assignment_operator(kind).is_some() => true,
      // 同一行的 `as`、`satisfies`，以及 `async` 之后的 `function` 或参数名
      kind if is_name_token(kind) && !token.line_break_before => true,
      _ => binary_parent,
    }
  }

  fn prefix(&mut self) -> Result<NodeId, ParseError> {
    match self.current_token.kind {
      TokenKind::Plus => self.unary(UnaryOp::Plus),
      TokenKind::Minus => self.unary(UnaryOp::Minus),
      TokenKind::Bang => self.unary(UnaryOp::LogicalNot),
      TokenKind::Tilde => self.unary(UnaryOp::BitwiseNot),
      TokenKind::Typeof => self.unary(UnaryOp::Typeof),
      TokenKind::Void => self.unary(UnaryOp::Void),
      TokenKind::Delete => self.unary(UnaryOp::Delete),
      TokenKind::PlusPlus => self.prefix_update(UpdateOp::PrefixIncrement),
      TokenKind::MinusMinus => self.prefix_update(UpdateOp::PrefixDecrement),
      _ => {
        let argument = self.left_hand_side()?;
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
    let argument = self.expression_bp(PREFIX_BINDING_POWER, false)?;
    if operator == UnaryOp::Delete && self.name_context.strict {
      self.validate_delete_operand(argument)?;
    }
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

  /// 严格代码中 `delete` 的操作数不能是标识符引用，只在严格代码中调用。
  ///
  /// JavaScript：ES2026 §13.5.1.1 把括号内的标识符也算在内，`delete ((x))` 同样是早期错误。
  /// TypeScript main（核对时为 `e0fce98e`）`tsc/internal/binder/binder.go` 的
  /// `checkStrictModeDeleteExpression` 只检查 `expr.Expression.Kind == KindIdentifier`，不跳过
  /// 括号，且不论上下文都报 TS1102；因此 TS 模式拒绝 `delete x`、接受 `delete (x)`。
  fn validate_delete_operand(&self, argument: NodeId) -> Result<(), ParseError> {
    let mut operand = argument;
    if self.options.language == Language::JavaScript {
      while let NodeData::ParenthesizedExpression { expression } = self.ast.data(operand) {
        operand = expression;
      }
    }
    match self.ast.data(operand) {
      NodeData::Identifier { text } => Err(self.restricted_target(
        operand,
        ParseErrorKind::DeleteOfIdentifier {
          name: self.ast.text(text).to_owned(),
        },
      )),
      _ => Ok(()),
    }
  }

  fn prefix_update(&mut self, operator: UpdateOp) -> Result<NodeId, ParseError> {
    let operator_span = self.current_token.span;
    self.advance()?;
    let argument = match self.options.language {
      Language::JavaScript => self.expression_bp(PREFIX_BINDING_POWER, false)?,
      // TypeScript main `parser.go` 的 `parseUpdateExpression` 在这里只解析 LeftHandSideExpression。
      Language::TypeScript => self.with_nesting_depth(Self::left_hand_side)?,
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
    if self.options.language == Language::TypeScript {
      // binder.go 的 checkStrictModeEvalOrArguments 只检查直接作操作数的标识符；
      // 调用、字面量等操作数的 TS2357 由 checker 的类型检查报告，不是语法诊断。
      return match self.restricted_identifier(argument) {
        Some(name) => Err(self.restricted_target(
          argument,
          ParseErrorKind::RestrictedUpdateIdentifier { name },
        )),
        None => Ok(()),
      };
    }
    match self.assignment_target_type(argument) {
      // 更新表达式接受 web-compat，求值时抛 ReferenceError。
      // Test262 `2e58f87d` 的 test/language/expressions/assignmenttargettype/direct-callexpression-in-{prefix,postfix}-update.js
      // 带 onlyStrict；test/annexB/language/expressions/assignmenttargettype/callexpression-in-{prefix,postfix}-update.js
      // 要求非严格代码接受。
      AssignmentTargetType::Simple | AssignmentTargetType::WebCompat => Ok(()),
      AssignmentTargetType::RestrictedIdentifier(id) => {
        let name = self.restricted_identifier(id).unwrap_or_default();
        Err(self.restricted_target(id, ParseErrorKind::RestrictedUpdateIdentifier { name }))
      }
      AssignmentTargetType::Invalid => Err(ParseError {
        offset,
        kind: ParseErrorKind::InvalidUpdateTarget,
      }),
    }
  }

  /// 赋值运算符左侧的检查（ES2026 §13.15.1）。错误位置是左侧的起点。
  ///
  /// - 两种模式：左侧不是 LeftHandSideExpression 时报 InvalidAssignmentTarget。
  /// - JavaScript：AssignmentTargetType 须为 simple；`=` 和复合赋值另外接受 web-compat，
  ///   逻辑赋值不接受。Test262 `2e58f87d` 的
  ///   test/annexB/language/expressions/assignmenttargettype/callexpression{,-in-compound-assignment}.js
  ///   要求非严格代码接受 `f() = g()`、`f() += g()`；
  ///   test/language/expressions/assignmenttargettype/direct-callexpression{,-in-compound-assignment}.js
  ///   带 onlyStrict，direct-callexpression-in-logical-assignment.js 不限严格性，都要求拒绝。
  /// - TypeScript：binder.go 的 `checkStrictModeBinaryExpression` 只对直接作左侧的 `eval`、
  ///   `arguments` 报 TS1100；`1 = 2`、`f() = 1`、`(a + b) = 1` 的 TS2364 由 checker 的
  ///   `checkReferenceExpression` 报告，不是语法诊断。
  #[inline]
  pub(super) fn validate_assignment_target(
    &self,
    operator: AssignmentOp,
    left: NodeId,
  ) -> Result<(), ParseError> {
    let invalid = || ParseError {
      offset: self.ast.span(left).start as usize,
      kind: ParseErrorKind::InvalidAssignmentTarget,
    };
    if matches!(
      self.ast.data(left),
      NodeData::UnaryExpression { .. }
        | NodeData::UpdateExpression { .. }
        | NodeData::BinaryExpression { .. }
        | NodeData::AssignmentExpression { .. }
        | NodeData::ConditionalExpression { .. }
        | NodeData::SequenceExpression { .. }
    ) {
      return Err(invalid());
    }
    if self.options.language == Language::TypeScript {
      return match self.restricted_identifier(left) {
        Some(name) => Err(self.restricted_target(
          left,
          ParseErrorKind::RestrictedAssignmentIdentifier { name },
        )),
        None => Ok(()),
      };
    }
    match self.assignment_target_type(left) {
      AssignmentTargetType::Simple => Ok(()),
      AssignmentTargetType::WebCompat if !operator.is_logical() => Ok(()),
      AssignmentTargetType::RestrictedIdentifier(id) => {
        let name = self.restricted_identifier(id).unwrap_or_default();
        Err(self.restricted_target(id, ParseErrorKind::RestrictedAssignmentIdentifier { name }))
      }
      AssignmentTargetType::WebCompat | AssignmentTargetType::Invalid => Err(invalid()),
    }
  }

  /// ES2026 §8.6.4 AssignmentTargetType，只用于 JavaScript 模式。括号保留内部表达式的取值。
  fn assignment_target_type(&self, id: NodeId) -> AssignmentTargetType {
    let mut target_id = id;
    let mut target = self.ast.data(id);
    while let NodeData::ParenthesizedExpression { expression } = target {
      target_id = expression;
      target = self.ast.data(expression);
    }
    match target {
      // 严格模式代码中 `eval`、`arguments` 不是 simple。
      NodeData::Identifier { .. } => {
        if self.name_context.strict && self.restricted_identifier(target_id).is_some() {
          AssignmentTargetType::RestrictedIdentifier(target_id)
        } else {
          AssignmentTargetType::Simple
        }
      }
      NodeData::StaticMemberExpression { .. } | NodeData::ComputedMemberExpression { .. } => {
        AssignmentTargetType::Simple
      }
      // Normative Optional 规则（Annex B.3.9）：浏览器宿主中非严格代码的调用是 web-compat，
      // 严格代码中是 invalid。
      NodeData::CallExpression { .. } if !self.name_context.strict => {
        AssignmentTargetType::WebCompat
      }
      _ => AssignmentTargetType::Invalid,
    }
  }

  /// `id` 是名为 `eval` 或 `arguments` 的标识符时返回该名称；按解码后的值比较。
  fn restricted_identifier(&self, id: NodeId) -> Option<String> {
    match self.ast.data(id) {
      NodeData::Identifier { text } => {
        let name = self.ast.text(text);
        matches!(name, "eval" | "arguments").then(|| name.to_owned())
      }
      _ => None,
    }
  }

  #[cold]
  fn restricted_target(&self, id: NodeId, kind: ParseErrorKind) -> ParseError {
    ParseError {
      offset: self.ast.span(id).start as usize,
      kind,
    }
  }

  /// ES2026 §13.3 LeftHandSideExpression 中已支持的部分：基本表达式之后的 `.name`、`[expr]`
  /// 和 `(arguments)`，对应 TypeScript main `parser.go` 的 `parseMemberExpressionRest` 与
  /// `parseCallExpressionRest`。
  ///
  /// 后缀在同一层循环里逐个接上，长链不累计嵌套层数；索引表达式和实参各自加一层。
  /// 这三个 token 前的换行不插入分号（ES2026 §12.10.1 只在 offending token 前插入）。
  fn left_hand_side(&mut self) -> Result<NodeId, ParseError> {
    let mut expression = self.primary()?;
    loop {
      expression = match self.current_token.kind {
        TokenKind::Dot => self.static_member(expression)?,
        TokenKind::LBracket => self.computed_member(expression)?,
        TokenKind::LParen => self.call(expression)?,
        // 可选链（ES2026 §13.3 OptionalExpression）。必须在这里报告：操作数解析完之后才校验
        // 更新和赋值目标，否则 TS 的 `++eval?.x` 会先报 TS1100。
        TokenKind::QuestionDot => {
          return Err(self.unsupported(UnsupportedSyntax::Operator(TokenKind::QuestionDot)));
        }
        // TypeScript 的类型实参 `f<T>(x)`、`a<T>`：tsc 在这里试探 `tryParseTypeArgumentsInExpression`。
        // 先判断语言，JavaScript 的 `<` 不做额外工作。
        TokenKind::Less | TokenKind::LessLess
          if self.options.language == Language::TypeScript
            && self.may_start_type_arguments_in_expression() =>
        {
          return Err(self.unsupported(UnsupportedSyntax::TypeArguments));
        }
        // TypeScript 的非空断言 `a!`：parser.go 的 `parseMemberExpressionRest` 在没有 `?.` 且
        // `!` 之前没有换行时生成 NonNullExpression。JavaScript 中这里的 `!` 是语法错误。
        TokenKind::Bang
          if self.options.language == Language::TypeScript
            && !self.current_token.line_break_before =>
        {
          return Err(self.unsupported(UnsupportedSyntax::Operator(TokenKind::Bang)));
        }
        _ => return Ok(expression),
      };
    }
  }

  /// `object . IdentifierName`。属性名可以是保留字，按解码值比较的规则也不适用（ES2026 §13.3）。
  fn static_member(&mut self, object: NodeId) -> Result<NodeId, ParseError> {
    let dot = self.expect(TokenKind::Dot)?;
    let token = self.current_token;
    if !is_name_token(token.kind) {
      return Err(self.error(ParseErrorKind::ExpectedPropertyName));
    }
    // TypeScript main `parser.go` 的 `parseRightSideOfDot`：`.` 之后换行，名称与下一个名称
    // 位于同一行时（`a.\nb in c`、`a.\nb as T`），tsc 在 `.` 之后报 TS1003 Identifier expected。
    // ES2026 没有这条限制，JavaScript 模式不检查。
    if token.line_break_before
      && self.options.language == Language::TypeScript
      && self
        .peek_token()
        .is_ok_and(|next| is_name_token(next.kind) && !next.line_break_before)
    {
      return Err(ParseError {
        offset: dot.end as usize,
        kind: ParseErrorKind::ExpectedPropertyName,
      });
    }
    let property = self.identifier(NameRole::IdentifierName)?;
    let span = Span {
      start: self.ast.span(object).start,
      end: token.span.end,
    };
    Ok(
      self
        .ast
        .add_node(NodeData::StaticMemberExpression { object, property }, span),
    )
  }

  /// `object [ Expression ]`。空的 `a[]` 是语法错误，tsc 报 TS1011
  /// （`parseElementAccessExpressionRest`）。
  fn computed_member(&mut self, object: NodeId) -> Result<NodeId, ParseError> {
    self.expect(TokenKind::LBracket)?;
    let property = self.with_in_allowed(Self::expression)?;
    let end = self.expect_after_expression(TokenKind::RBracket)?.end;
    let span = Span {
      start: self.ast.span(object).start,
      end,
    };
    Ok(self.ast.add_node(
      NodeData::ComputedMemberExpression { object, property },
      span,
    ))
  }

  /// `callee Arguments`（ES2026 §13.3 Arguments）：逗号分隔的 AssignmentExpression，允许尾逗号。
  /// 省略的实参（`f(,)`、`f(a,,b)`）报缺少表达式，tsc 由 `checkGrammarForOmittedArgument` 报 TS1135。
  fn call(&mut self, callee: NodeId) -> Result<NodeId, ParseError> {
    self.expect(TokenKind::LParen)?;
    let top = self.list_scratch.len();
    let end = self
      .with_in_allowed(Self::call_arguments)
      .map_err(|error| self.async_arrow_head_error(callee, error))?;
    let arguments = self.flush_list(top);
    let span = Span {
      start: self.ast.span(callee).start,
      end,
    };
    Ok(
      self
        .ast
        .add_node(NodeData::CallExpression { callee, arguments }, span),
    )
  }

  /// 把实参压入 `list_scratch`，消费 `)` 并返回它的结束位置。
  fn call_arguments(&mut self) -> Result<u32, ParseError> {
    while self.current_token.kind != TokenKind::RParen {
      let argument = self.assignment_expression()?;
      self.list_scratch.push(argument);
      if self.current_token.kind != TokenKind::Comma {
        break;
      }
      self.advance()?;
    }
    Ok(self.expect_after_expression(TokenKind::RParen)?.end)
  }

  /// `async (…)` 在完整语法中可能是 async 箭头函数的参数列表（ES2026 §15.9
  /// CoverCallExpressionAndAsyncArrowHead）。TypeScript 的参数还可以带 `public` 等修饰符：
  /// 按实参解析时，`public`、`private`、`protected` 是严格模式保留字，`readonly`、`override`
  /// 之后缺少 `)`。这两种情况报尚未支持，不报语法错误。
  ///
  /// 只在出错时调用，不增加成功路径的开销。JavaScript 的箭头参数要么是合法实参，要么在
  /// 其他位置报尚未支持（默认值、解构、rest），不需要这条例外。
  #[cold]
  fn async_arrow_head_error(&self, callee: NodeId, error: ParseError) -> ParseError {
    let modifier_like = match &error.kind {
      ParseErrorKind::UnexpectedToken {
        expected: TokenKind::RParen,
        ..
      } => true,
      ParseErrorKind::ReservedWordAsIdentifier { name } => {
        matches!(name.as_str(), "public" | "private" | "protected")
      }
      _ => false,
    };
    if self.options.language == Language::TypeScript
      && modifier_like
      && self.is_async_identifier(callee)
    {
      return self.unsupported(UnsupportedSyntax::ArrowFunction);
    }
    error
  }

  /// `id` 是否为未转义拼写的标识符 `async`；含转义的拼写不是 `async`（ES2026 §5.1.5）。
  pub(super) fn is_async_identifier(&self, id: NodeId) -> bool {
    matches!(
      self.ast.data(id),
      NodeData::Identifier { text: text @ TextRef::Source(_) } if self.ast.text(text) == "async"
    )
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
        if self.options.language == Language::TypeScript && self.at_modifier_arrow_parameter() {
          return Err(self.unsupported(UnsupportedSyntax::ArrowFunction));
        }
        // 与 `self.expression()` 等价，只是逗号链由这里接上，以便检查后续参数。括号内是
        // Expression[+In]。
        let (expression, end) = self.with_in_allowed(|parser| {
          let first = parser.expression_bp(SEQUENCE_ITEM_BINDING_POWER, false)?;
          let expression = if parser.current_token.kind == TokenKind::Comma {
            parser.sequence(first, true)?
          } else {
            first
          };
          Ok((
            expression,
            parser.expect_after_expression(TokenKind::RParen)?.end,
          ))
        })?;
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
        let has_separator = self.current_token.contains_escape;
        let span = self.expect(TokenKind::Number)?;
        let value = numeric_value(
          self.ast.source_text(span),
          has_separator,
          &mut self.numeric_scratch,
        );

        Ok(self.ast.add_node(NodeData::NumberLiteral { value }, span))
      }
      // Module 顶层的 `await` 可能开始 top-level await 表达式（ES2026 §16.2.1 与 §15.8）。
      TokenKind::Await
        if self.options.source_type == SourceType::Module
          && !self.context.contains(Context::FUNCTION) =>
      {
        Err(self.unsupported(UnsupportedSyntax::ExpressionStart(TokenKind::Await)))
      }
      // 完整语法中可以开始表达式、但尚未支持的 token：`this`、`new`、函数和类表达式、`super`、
      // `import`、对象、数组和正则字面量。必须位于名称分支之前，否则未转义的关键字会被当成
      // 保留字名称，报告确定的语法错误。
      // 表达式开头按 InputElementRegExp 扫描，`/` 和 `/=` 都开始正则字面量（ES2026 §12、§12.9.5，
      // 如 `/=/`）；tsc 的 parsePrimaryExpression 对 SlashToken 和 SlashEqualsToken 都调用 reScanSlashToken。
      kind @ (TokenKind::This
      | TokenKind::New
      | TokenKind::Function
      | TokenKind::Class
      | TokenKind::Super
      | TokenKind::Import
      | TokenKind::LBrace
      | TokenKind::LBracket
      | TokenKind::Slash
      | TokenKind::SlashEqual) => Err(self.unsupported(UnsupportedSyntax::ExpressionStart(kind))),
      // TypeScript 的尖括号类型断言 `<T>x` 和泛型箭头函数 `<T>(x) => x`（parser.go 的
      // `parseSimpleUnaryExpression`、`isParenthesizedArrowFunctionExpressionWorker`）。JavaScript
      // 中 `<` 不能开始表达式；JSX 还没有语言选项。
      TokenKind::Less if self.options.language == Language::TypeScript => {
        Err(self.unsupported(UnsupportedSyntax::ExpressionStart(TokenKind::Less)))
      }
      // 这个分支必须位于 True、`False`、`Null` 字面量分支之后，否则普通字面量会被送进名称校验
      kind if is_name_token(kind) => self.identifier(NameRole::Reference),
      _ => Err(self.error(ParseErrorKind::ExpectedExpression)),
    }
  }

  /// `(` 或括号内的 `,` 之后是否为带参数属性修饰符的箭头函数参数，如 `(public a) => …`、
  /// `(a, readonly b) => …`。`(a,` 开头时 `isParenthesizedArrowFunctionExpressionWorker` 返回
  /// Unknown，`parsePossibleParenthesizedArrowFunctionExpression` 按参数列表试探解析，后续参数
  /// 同样接受修饰符。
  ///
  /// TypeScript main `parser.go` 的 `nextIsParenthesizedArrowFunctionExpression` 把 `(` 后的
  /// 修饰符加标识符判为箭头函数，修饰符后紧跟 `as` 时除外（microsoft/TypeScript#44466）。
  /// 构造函数之外的参数属性只由 checker.go 的 `checkParameter` 报 TS2369，不是语法诊断，
  /// 因此这是合法输入。修饰符的判定沿用 [`Self::at_parameter_modifier`]，只接受能产生
  /// 参数属性的修饰符；`static` 等其他修饰符由 grammarchecks.go 报语法诊断。
  ///
  /// 只在 TypeScript 模式下调用；当前 token 不是标识符时只多一次比较。
  fn at_modifier_arrow_parameter(&self) -> bool {
    self.current_token.kind == TokenKind::Ident
      && self.at_parameter_modifier()
      && self
        .peek_token()
        .is_ok_and(|next| self.ast.source_text(next.span) != "as")
  }

  /// 期望表达式之后紧跟 `kind`，返回它的 Span 并前进。
  pub(super) fn expect_after_expression(&mut self, kind: TokenKind) -> Result<Span, ParseError> {
    if self.current_token.kind != kind {
      return Err(self.unexpected_after_expression(kind));
    }
    let span = self.current_token.span;
    self.advance()?;
    Ok(span)
  }

  /// 表达式之后没有遇到 `expected`。
  ///
  /// 当前子集只认识一部分能接在表达式后面的 token。完整语法中可能延续表达式的 token
  /// 报尚未支持；其余 token 确实不能出现在这里，报 [`ParseErrorKind::UnexpectedToken`]。
  #[cold]
  pub(super) fn unexpected_after_expression(&self, expected: TokenKind) -> ParseError {
    let token = self.current_token;
    let typescript = self.options.language == Language::TypeScript;
    let syntax = if let Some(syntax) = self.async_expression() {
      // 必须先于 `as`、`satisfies`：`async as => as` 是箭头函数。
      Some(syntax)
    } else if typescript
      && !token.line_break_before
      && (self.at_contextual_keyword("as") || self.at_contextual_keyword("satisfies"))
    {
      Some(UnsupportedSyntax::TypeAssertion)
    } else if typescript && expected == TokenKind::RParen && token.kind == TokenKind::Colon {
      // `(a: T) => …`、`(a, b: T) => …` 的参数类型注解。
      Some(UnsupportedSyntax::ArrowFunction)
    } else if typescript && token.kind == TokenKind::Colon && self.after_arrow_parameters() {
      // `(a): T => …`、`(a, b = 1): T => …`、`async (a): T => …` 的返回类型注解。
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

  /// 刚解析完的表达式中最后一个 AssignmentExpression 位置上的子表达式；没有初始值的声明项
  /// 返回 `None`。
  ///
  /// 子节点先于父节点加入，因此最后一个节点是表达式的根；变量声明中是刚结束的声明项。
  /// 再沿右边缘进入赋值的右侧、条件的 `alternate` 和逗号表达式的最后一项：这些位置都能
  /// 放箭头函数，`x = async y => y`、`a, (b): T => b` 都合法。
  fn last_expression(&self) -> Option<NodeId> {
    let id = self.ast.last_node()?;
    debug_assert!(self.ast.span(id).end <= self.current_token.span.start);
    let mut id = match self.ast.data(id) {
      NodeData::VariableDeclarator { initializer, .. } => initializer?,
      _ => id,
    };
    loop {
      id = match self.ast.data(id) {
        NodeData::AssignmentExpression { right, .. } => right,
        NodeData::ConditionalExpression { alternate, .. } => alternate,
        NodeData::SequenceExpression { expressions } => *self.ast.children(expressions).last()?,
        _ => return Some(id),
      };
    }
  }

  /// 刚解析完的表达式是否可能是箭头函数的参数列表：括号内是一个参数或逗号分隔的多个参数，
  /// 或以未转义的 `async` 为被调用者的调用 `async(…)`（ES2026 §15.9
  /// CoverCallExpressionAndAsyncArrowHead）。参数是标识符，或带默认值的标识符 `a = 1`。
  ///
  /// 箭头函数不能作运算符的操作数，所以只看 [`Self::last_expression`]。对应 TypeScript main
  /// `tsc/internal/parser/parser.go` 的 `isParenthesizedArrowFunctionExpressionWorker`：`(a,`、
  /// `(a=`、`(a)` 开头时按箭头函数试探解析。
  #[cold]
  fn after_arrow_parameters(&self) -> bool {
    let Some(id) = self.last_expression() else {
      return false;
    };
    let parameter = |id: NodeId| match self.ast.data(id) {
      NodeData::Identifier { .. } => true,
      NodeData::AssignmentExpression {
        operator: AssignmentOp::Assign,
        left,
        ..
      } => matches!(self.ast.data(left), NodeData::Identifier { .. }),
      _ => false,
    };
    match self.ast.data(id) {
      NodeData::ParenthesizedExpression { expression } => match self.ast.data(expression) {
        NodeData::SequenceExpression { expressions } => self
          .ast
          .children(expressions)
          .iter()
          .all(|&id| parameter(id)),
        _ => parameter(expression),
      },
      NodeData::CallExpression { callee, .. } => self.is_async_identifier(callee),
      _ => false,
    }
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
