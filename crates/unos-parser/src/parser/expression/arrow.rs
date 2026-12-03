//! 箭头函数与 async 箭头函数的 cover grammar（ES2026 §15.3
//! CoverParenthesizedExpressionAndArrowParameterList、§15.9 CoverCallExpressionAndAsyncArrowHead）。
//!
//! 箭头函数是 AssignmentExpression，不能作运算符的操作数，所以只在赋值层的第一个操作数处
//! 识别（[`Parser::cover_operand`]）。`( … )` 与 `async ( … )` 先按表达式解析各项，
//! 项收集在 `scratch.list` 中；看到 `)` 之后的 token 再决定建括号表达式、调用，还是把各项
//! 原样改作参数。改作参数时不会留下没人引用的括号或逗号表达式节点。
//!
//! 对应 TypeScript main `tsc/internal/parser/parser.go` 的 `parseAssignmentExpressionOrHigherWorker`：
//! tsc 先试探括号箭头和 `async x =>`，再解析二元表达式，单个标识符后遇到 `=>` 时按
//! `parseSimpleArrowFunctionExpression` 处理。这里用 cover grammar 一遍解析，不回溯。

use super::{ASSIGNMENT_BINDING_POWER, ExpressionFlags, SEQUENCE_ITEM_BINDING_POWER};
use crate::ast::{AssignmentOp, FunctionFlags, NodeData, NodeId, Span, TextRef};
use crate::parser::function::FunctionHead;
use crate::parser::identifier::Contextual;
use crate::parser::{
  Context, NameRole, ParseError, ParseErrorKind, Parser, TokenKind, UnsupportedSyntax,
  is_name_token, validate_name,
};

/// [`Parser::cover_operand`] 的结果。
pub(super) enum Operand {
  /// 完整的 AssignmentExpression：箭头函数或 YieldExpression，之后只能接逗号（见
  /// [`Parser::after_arrow`]）。
  Complete(NodeId),
  /// cover 没有成为箭头函数：括号表达式或 `async (…)` 调用，已接上成员、调用和后缀更新，
  /// 交给二元运算链继续。
  Expression(NodeId),
  /// 当前 token 不开始 cover，也没有消费任何 token，由调用方按普通操作数解析。
  NotCover,
}

impl<const CHECK: bool> Parser<'_, '_, CHECK> {
  /// 赋值层的第一个操作数：`(` 与未转义的 `async` 可能开始箭头函数，其余返回
  /// [`Operand::NotCover`]，由调用方交给 [`Self::prefix`]。成功路径上只多一次 token 种类比较；
  /// `async` 先比较长度再比较原文。
  #[inline]
  pub(super) fn cover_operand(&mut self, flags: ExpressionFlags) -> Result<Operand, ParseError> {
    match self.state.current_token.kind {
      TokenKind::LParen => self.parenthesized_or_arrow(flags),
      TokenKind::Ident if self.at_contextual(Contextual::Async) => self.async_operand(flags),
      // YieldExpression 也只在 AssignmentExpression 层（ES2026 §13.15），同样不能作运算符的
      // 操作数。不在赋值层时 `[+Yield]` 中的 `yield` 按名称校验报保留字。
      TokenKind::Yield if self.state.context.contains(Context::YIELD) => {
        self.yield_expression(flags).map(Operand::Complete)
      }
      _ => Ok(Operand::NotCover),
    }
  }

  /// 箭头函数或 YieldExpression 之后：它们不能作运算符、后缀、条件或赋值的操作数（ES2026
  /// §13.15），只有下限为 0 时还能接逗号。`x => {}(1)` 因此由调用方在 `(` 处报错；`(` 之前换行时
  /// 按 ASI 成为两条语句。
  pub(super) fn after_arrow(
    &mut self,
    arrow: NodeId,
    min_bp: u8,
    flags: ExpressionFlags,
  ) -> Result<NodeId, ParseError> {
    if min_bp == 0 && self.state.current_token.kind == TokenKind::Comma {
      return self.sequence(arrow, flags);
    }
    Ok(arrow)
  }

  /// 赋值层的 `( … )`：括号表达式，或箭头函数的参数列表。
  fn parenthesized_or_arrow(&mut self, flags: ExpressionFlags) -> Result<Operand, ParseError> {
    self.with_parameter_segment(|parser| parser.parenthesized_or_arrow_segment(flags))
  }

  /// [`Self::parenthesized_or_arrow`] 在独立的参数记录段中的部分。
  fn parenthesized_or_arrow_segment(
    &mut self,
    flags: ExpressionFlags,
  ) -> Result<Operand, ParseError> {
    let start = self.state.current_token.span.start;
    let top = self.scratch.list.len();
    let arrow_only = self.cover_items(true)?;
    if arrow_only || self.state.current_token.kind == TokenKind::Arrow {
      let context = self.state.context;
      let arrow = self.arrow_function(start, top, FunctionFlags::NONE, context, true, flags)?;
      return Ok(Operand::Complete(arrow));
    }
    if self.state.current_token.kind == TokenKind::Colon && self.is_ts() {
      self.return_type_colon(top, flags)?;
    }
    self.check_cover_errors_from(start)?;
    let parenthesized = self.finish_parenthesized(start, top);
    Ok(Operand::Expression(self.postfix(parenthesized)?))
  }

  /// 运算符操作数位置的 `( … )`，只能是括号表达式：`-(a) => 1` 中的 `=>` 由二元运算链的
  /// 调用方报错，`-()`、`-(a,)` 在 `)` 处报缺少表达式。
  pub(super) fn parenthesized_expression(&mut self) -> Result<NodeId, ParseError> {
    let start = self.state.current_token.span.start;
    let top = self.scratch.list.len();
    self.cover_items(false)?;
    self.check_cover_errors_from(start)?;
    Ok(self.finish_parenthesized(start, top))
  }

  /// 解析 `( … )`，各项压入 `scratch.list`，消费 `)`。括号内是 Expression[+In]。
  ///
  /// 返回 `true` 表示括号只能是箭头参数：`()`、带尾逗号的 `( Expression , )` 与带剩余参数的
  /// `( … , ...BindingIdentifier )`、`( …, ...BindingPattern )`（ES2026 §15.3
  /// CoverParenthesizedExpressionAndArrowParameterList）。`allow_arrow` 为假时这些写法是
  /// 语法错误。各项可能成为参数中的解构模式，按 [`Self::pattern_candidate`] 解析。
  ///
  /// TypeScript 中能直接判定为箭头参数的写法报尚未支持，对应 parser.go 的
  /// `isParenthesizedArrowFunctionExpressionWorker` 返回 True 的情形：项之后紧跟 `:` 的标识符
  /// （参数类型注解 `(a: T`），以及 `(` 或 `,` 之后的参数属性修饰符（见
  /// [`Self::at_modifier_arrow_parameter`]）。
  fn cover_items(&mut self, allow_arrow: bool) -> Result<bool, ParseError> {
    self.expect(TokenKind::LParen)?;
    if self.state.current_token.kind == TokenKind::RParen {
      if !allow_arrow {
        return Err(self.error(ParseErrorKind::ExpectedExpression));
      }
      self.advance()?;
      return Ok(true);
    }
    if self.is_ts() && self.at_modifier_arrow_parameter() {
      return Err(self.unsupported(UnsupportedSyntax::ArrowFunction));
    }
    self.with_in_allowed(|parser| {
      // 首项与之后各项的下限和 `binary_parent` 与逗号表达式一致，见 `SEQUENCE_ITEM_BINDING_POWER`。
      let mut item_bp = SEQUENCE_ITEM_BINDING_POWER;
      let mut item_flags = ExpressionFlags::NONE;
      loop {
        if parser.state.current_token.kind == TokenKind::DotDotDot {
          if !allow_arrow {
            return Err(parser.error(ParseErrorKind::ExpectedExpression));
          }
          let rest = parser.binding_rest_element(false)?;
          if parser.is_ts() && parser.state.current_token.kind == TokenKind::Colon {
            return Err(parser.unsupported(UnsupportedSyntax::TypeAnnotation));
          }
          parser.check_rest_is_last(rest)?;
          parser.scratch.list.push(rest);
          parser.expect(TokenKind::RParen)?;
          return Ok(true);
        }
        let item = parser.pattern_candidate(item_bp, item_flags)?;
        parser.scratch.list.push(item);
        if parser.state.current_token.kind == TokenKind::Colon
          && parser.is_ts()
          && parser.may_be_annotated_parameter(item)
        {
          return Err(parser.unsupported(UnsupportedSyntax::TypeAnnotation));
        }
        if parser.state.current_token.kind != TokenKind::Comma {
          break;
        }
        parser.advance()?;
        if parser.is_ts() && parser.at_modifier_arrow_parameter() {
          return Err(parser.unsupported(UnsupportedSyntax::ArrowFunction));
        }
        if parser.state.current_token.kind == TokenKind::RParen {
          if !allow_arrow {
            return Err(parser.error(ParseErrorKind::ExpectedExpression));
          }
          parser.advance()?;
          return Ok(true);
        }
        item_bp = ASSIGNMENT_BINDING_POWER;
        item_flags = ExpressionFlags::BINARY_PARENT;
      }
      parser.expect_after_expression(TokenKind::RParen)?;
      Ok(false)
    })
  }

  /// 用 `scratch.list[top..]` 的各项建括号表达式：一项时直接包住，多项时先建逗号表达式。
  fn finish_parenthesized(&mut self, start: u32, top: usize) -> NodeId {
    let expression = if self.scratch.list.len() - top == 1 {
      self
        .scratch
        .list
        .pop()
        .expect("a parenthesized expression has an item")
    } else {
      let first = self.scratch.list[top];
      let last = self.scratch.list[self.scratch.list.len() - 1];
      let span = Span {
        start: self.ast.span(first).start,
        end: self.ast.span(last).end,
      };
      let expressions = self.flush_list(top);
      self
        .ast
        .add_node(NodeData::SequenceExpression { expressions }, span)
    };
    self.finish(start, NodeData::ParenthesizedExpression { expression })
  }

  /// 赋值层以未转义的 `async` 开头：`async (…)`（调用或 async 箭头头）、`async x =>`，
  /// 其余（包括 `async function` 与作标识符的 `async`）返回 [`Operand::NotCover`]。
  ///
  /// ES2026 §15.9：`async` 与参数之间、参数与 `=>` 之间都不能换行。`async x` 之后不是同一行
  /// 的 `=>` 时，`async` 只是标识符，`for (async of x)` 因此仍由 for-of 的前瞻限制拒绝。
  /// 与 parser.go 的 `nextIsUnParenthesizedAsyncArrowFunction` 相同，至多预读两个 token。
  fn async_operand(&mut self, flags: ExpressionFlags) -> Result<Operand, ParseError> {
    let mut lexer = self.lexer.clone();
    let next = lexer.next()?;
    if !next.line_break_before {
      if next.kind == TokenKind::LParen {
        return self.async_call_or_arrow(flags);
      }
      if is_name_token(next.kind)
        && next.kind != TokenKind::Function
        && lexer
          .next()
          .is_ok_and(|arrow| arrow.kind == TokenKind::Arrow && !arrow.line_break_before)
      {
        return self.async_simple_arrow(flags).map(Operand::Complete);
      }
    }
    Ok(Operand::NotCover)
  }

  /// `async x => …`。当前 token 是 `async`，其后是同一行的名称和 `=>`。
  ///
  /// 参数名按 ES2026 §15.9 的 AsyncArrowBindingIdentifier（`[+Await]`）校验，`async await => 1`
  /// 是语法错误。TypeScript 例外：parser.go 的 `tryParseAsyncSimpleArrowFunctionExpression` 在
  /// 外层上下文中解析参数，binder 的 `checkContextualIdentifier` 只在节点带 AwaitContext 时报告
  /// `await`，所以按外层上下文校验。
  fn async_simple_arrow(&mut self, flags: ExpressionFlags) -> Result<NodeId, ParseError> {
    let start = self.state.current_token.span.start;
    self.advance()?;
    let context = if self.is_ts() {
      self.state.context
    } else {
      self.state.context.with(Context::AWAIT)
    };
    let parameter = self.with_context(context, |parser| parser.identifier(NameRole::Binding))?;
    let top = self.scratch.list.len();
    self.scratch.list.push(parameter);
    self.arrow_function(start, top, FunctionFlags::ASYNC, context, false, flags)
  }

  /// `async ( … )`：同一行的 `=>` 之前是 async 箭头头，否则是以 `async` 为被调用者的调用
  /// （ES2026 §15.9 CoverCallExpressionAndAsyncArrowHead）。当前 token 是 `async`，下一个是
  /// 同一行的 `(`。
  ///
  /// 实参收集在 `scratch.list` 中。是调用时，`async` 的标识符节点在实参之后才建立，箭头函数
  /// 因此不会留下没人引用的节点。TypeScript 中能直接判定为箭头参数的写法报尚未支持，规则与
  /// [`Self::cover_items`] 相同。
  fn async_call_or_arrow(&mut self, flags: ExpressionFlags) -> Result<Operand, ParseError> {
    self.with_parameter_segment(|parser| parser.async_call_or_arrow_segment(flags))
  }

  /// [`Self::async_call_or_arrow`] 在独立的参数记录段中的部分。
  fn async_call_or_arrow_segment(&mut self, flags: ExpressionFlags) -> Result<Operand, ParseError> {
    let callee_span = self.state.current_token.span;
    self.advance()?;
    self.expect(TokenKind::LParen)?;
    let top = self.scratch.list.len();
    if self.is_ts() && self.at_modifier_arrow_parameter() {
      return Err(self.unsupported(UnsupportedSyntax::ArrowFunction));
    }
    self.with_in_allowed(|parser| {
      while parser.state.current_token.kind != TokenKind::RParen {
        let argument = if parser.state.current_token.kind == TokenKind::DotDotDot {
          let start = parser.state.current_token.span.start;
          parser.advance()?;
          let argument =
            parser.pattern_candidate(ASSIGNMENT_BINDING_POWER, ExpressionFlags::NONE)?;
          parser.finish(start, NodeData::SpreadElement { argument })
        } else {
          parser.pattern_candidate(ASSIGNMENT_BINDING_POWER, ExpressionFlags::NONE)?
        };
        parser.scratch.list.push(argument);
        if parser.state.current_token.kind == TokenKind::Colon
          && parser.is_ts()
          && parser.may_be_annotated_parameter(argument)
        {
          return Err(parser.unsupported(UnsupportedSyntax::TypeAnnotation));
        }
        if parser.state.current_token.kind != TokenKind::Comma {
          break;
        }
        parser.advance()?;
        if parser.is_ts() && parser.at_modifier_arrow_parameter() {
          return Err(parser.unsupported(UnsupportedSyntax::ArrowFunction));
        }
      }
      parser.expect_after_expression(TokenKind::RParen)?;
      Ok(())
    })?;
    if self.state.current_token.kind == TokenKind::Arrow {
      // ES2026 §15.9 AsyncArrowHead : async ArrowFormalParameters[~Yield, +Await]；tsc 的
      // `parseParenthesizedArrowFunctionExpression` 同样在 await 上下文中解析参数。
      let context = self.state.context.with(Context::AWAIT);
      let arrow = self.arrow_function(
        callee_span.start,
        top,
        FunctionFlags::ASYNC,
        context,
        true,
        flags,
      )?;
      return Ok(Operand::Complete(arrow));
    }
    if self.state.current_token.kind == TokenKind::Colon && self.is_ts() {
      self.return_type_colon(top, flags)?;
    }
    self.check_cover_errors_from(callee_span.start)?;
    let callee = self.ast.add_node(
      NodeData::Identifier {
        text: TextRef::Source(callee_span),
      },
      callee_span,
    );
    let arguments = self.flush_list(top);
    let call = self.finish(
      callee_span.start,
      NodeData::CallExpression {
        callee,
        arguments,
        optional: false,
      },
    );
    Ok(Operand::Expression(self.postfix(call)?))
  }

  /// TypeScript：`( … )` 或 `async ( … )` 之后紧跟 `:`，当前 token 是这个 `:`。
  ///
  /// 各项都能作参数时，`:` 可能开始返回类型注解（`(a): T => a`）。类型解析和回溯检查点
  /// 尚未实现，报尚未支持；只有调用方声明 `:` 可以合法跟在表达式后面时（条件表达式的
  /// `?` 分支、`case` 的测试表达式），才按括号表达式继续，并记下这个 `:`，见
  /// [`Self::conditional`]。对应 parser.go `parseConditionalExpressionRest` 以
  /// `allowReturnTypeInArrowFunction = false` 解析 `?` 分支。
  #[cold]
  fn return_type_colon(&mut self, top: usize, flags: ExpressionFlags) -> Result<(), ParseError> {
    let parameters = &self.scratch.list[top..];
    let all_parameters = parameters.iter().all(|&id| match self.ast.data(id) {
      NodeData::AssignmentExpression {
        operator: AssignmentOp::Assign,
        left,
        ..
      } => self.may_be_annotated_parameter(left),
      NodeData::SpreadElement { .. } | NodeData::RestElement { .. } => true,
      _ => self.may_be_annotated_parameter(id),
    });
    if !all_parameters {
      return Ok(());
    }
    if flags.contains(ExpressionFlags::COLON_FOLLOWS) {
      self.state.ambiguous_return_colon = self.state.current_token.span.start;
      return Ok(());
    }
    Err(self.unsupported(UnsupportedSyntax::TypeAnnotation))
  }

  /// `x => …`：`parameter` 是刚解析的标识符，当前 token 是 `=>`。
  pub(super) fn simple_arrow_function(
    &mut self,
    parameter: NodeId,
    flags: ExpressionFlags,
  ) -> Result<NodeId, ParseError> {
    let start = self.ast.span(parameter).start;
    let top = self.scratch.list.len();
    self.scratch.list.push(parameter);
    let context = self.state.context;
    self.arrow_function(start, top, FunctionFlags::NONE, context, false, flags)
  }

  /// 把 `scratch.list[top..]` 改作参数，解析 `=>` 和函数体，返回箭头函数节点。当前 token
  /// 应为 `=>`；`parameter_context` 是校验参数名的上下文；`cover` 表示参数来自在独立参数
  /// 记录段中解析的 cover 括号。
  ///
  /// - `=>` 之前不能换行（ES2026 §15.3、§15.9；tsc 的 TS1200）。
  /// - `{` 开始 `{ FunctionBody }`，在函数边界内解析；否则是 ExpressionBody[?In]：保留外层的
  ///   `[In]`，`[~Yield]`，async 时 `[+Await]`、否则 `[~Await]`（ES2026 §15.3 ConciseBody、
  ///   §15.9 AsyncConciseBody）。表达式体沿用调用方的 `COLON_FOLLOWS`：它位于表达式的右边缘。
  fn arrow_function(
    &mut self,
    start: u32,
    top: usize,
    function_flags: FunctionFlags,
    parameter_context: Context,
    cover: bool,
    flags: ExpressionFlags,
  ) -> Result<NodeId, ParseError> {
    let arrow = self.state.current_token;
    if arrow.kind != TokenKind::Arrow {
      return Err(self.error(ParseErrorKind::UnexpectedToken {
        expected: TokenKind::Arrow,
        found: arrow.kind,
      }));
    }
    if arrow.line_break_before {
      return Err(self.error(ParseErrorKind::LineTerminatorBeforeArrow));
    }
    self.arrow_parameters(top, parameter_context)?;
    // 参数中的 `await` 与 `yield`，见 `record_await`。只有 cover 括号（`( … )`、`async ( … )`）
    // 在独立的记录段中解析，`x =>` 与 `async x =>` 的参数名已在 `arrow_parameters` 或解析名称时
    // 校验。
    // - async 箭头（ES2026 §15.9.1）：实参已在外层上下文中解析，改按 `[+Await]` 重新解析时，
    //   任何 AwaitExpression 或作名称的 `await` 都是错误，包括嵌套箭头参数中的 `await`。tsc
    //   同样在 await 上下文中解析这些参数（嵌套箭头沿用该上下文）。
    // - `[+Await]` 中的普通箭头（§15.3.1）：参数不能含 AwaitExpression；那里 `await` 不能作
    //   名称，记录只可能来自 AwaitExpression。
    // - `[+Yield]` 中的箭头（§15.3.1、§15.9.1）：参数不能含 YieldExpression。只有那里才有
    //   YieldExpression，`yield` 名称不受限（ArrowParameters 沿用外层的 `[Yield]`）。
    if cover {
      self.check_parameter_marks(
        function_flags.is_async() || parameter_context.contains(Context::AWAIT),
        parameter_context.contains(Context::YIELD),
      )?;
    }
    self.resolve_cover_errors(start);
    self.advance()?;
    let parameters = self.flush_list(top);
    let body = if self.state.current_token.kind == TokenKind::LBrace {
      self.in_arrow_function(function_flags, |parser| {
        let start = parser.expect(TokenKind::LBrace)?.start;
        let body = parser.function_body(FunctionHead {
          name: None,
          parameters,
        })?;
        Ok(parser.finish(start, NodeData::BlockStatement { body }))
      })?
    } else {
      // 表达式体同样是函数边界：class 字段初始值与 static 块的 `await` 限制不进入箭头函数（见
      // `Context::CLASS_FIELD`、`Context::STATIC_BLOCK`）。
      let mut context = self.state.context.without(
        Context::YIELD
          .with(Context::AWAIT)
          .with(Context::CLASS_FIELD)
          .with(Context::STATIC_BLOCK),
      );
      if function_flags.is_async() {
        context = context.with(Context::AWAIT);
      }
      // 箭头函数体不是参数的一部分（ES2026 §8.5.1 Contains 不进入 ConciseBody 查找
      // AwaitExpression 与 YieldExpression），体内的记录丢弃；`{ … }` 体由函数边界处理。
      let marks = self.take_parameter_marks();
      let body = self.with_context(context, |parser| {
        parser.expression_bp(ASSIGNMENT_BINDING_POWER, flags.right_edge())
      });
      self.restore_parameter_marks(marks);
      body?
    };
    Ok(self.finish(
      start,
      NodeData::ArrowFunctionExpression {
        parameters,
        body,
        flags: function_flags,
      },
    ))
  }

  /// TypeScript：cover 中的 `item` 之后紧跟 `:` 时，它能否是带类型注解的参数：标识符或可能
  /// 成为绑定模式的字面量（parser.go 的 `isParenthesizedArrowFunctionExpressionWorker` 对
  /// `(a:` 直接判为箭头函数，`({`、`([` 按参数列表试探）。
  fn may_be_annotated_parameter(&self, item: NodeId) -> bool {
    matches!(
      self.ast.data(item),
      NodeData::Identifier { .. }
        | NodeData::ArrayExpression { .. }
        | NodeData::ObjectExpression { .. }
        | NodeData::ArrayPattern { .. }
        | NodeData::ObjectPattern { .. }
    )
  }

  /// cover 中的各项须覆盖 ArrowFormalParameters（ES2026 §15.3.1、§15.9.1）：标识符、绑定模式、
  /// 带默认值的参数或最后的剩余参数（见 `pattern` 模块的 `rewrite_arrow_parameter`），名称按绑定名在
  /// `context` 中重新校验（严格模式的 `eval`、`arguments`，async 的 `await`）。其他表达式
  /// （`(a)`、`a.b`、`1`）报 [`ParseErrorKind::InvalidArrowParameter`]。
  ///
  /// JavaScript 中箭头函数的参数总是 UniqueFormalParameters，不论严格性都不能重名，解构模式中
  /// 的名称也算在内。TypeScript 的重名由 binder 的 `declareSymbol` 报 TS2300，不是语法诊断，
  /// 与函数声明一致，不检查。
  fn arrow_parameters(&mut self, top: usize, context: Context) -> Result<(), ParseError> {
    let end = self.scratch.list.len();
    let mut simple = true;
    for i in top..end {
      let item = self.scratch.list[i];
      if let NodeData::Identifier { text } = self.ast.data(item) {
        validate_name(self.ast.text(text), NameRole::Binding, context)
          .map_err(|kind| self.error_at(item, kind))?;
      } else {
        simple = false;
        self.rewrite_arrow_parameter(item, context, i + 1 == end)?;
      }
    }
    if !self.is_ts() {
      if simple {
        self.check_duplicate_parameters(top)?;
      } else {
        self.check_duplicate_bound_names(top)?;
      }
    }
    Ok(())
  }
}
