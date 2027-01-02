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
//! `parseSimpleArrowFunctionExpression` 处理。这里用 cover grammar 一遍解析；带类型注解或 `?` 的项
//! 不可能是表达式，在 cover 中直接解析为参数。只有 `a ? (b): …` 与 `case (a): …` 中的 `:` 需要
//! 试探它是否开始返回类型，见 [`Parser::ambiguous_arrow`]。

use super::{ASSIGNMENT_BINDING_POWER, ExpressionFlags, SEQUENCE_ITEM_BINDING_POWER};
use crate::ast::{
  AssignmentOp, BindingFlags, FunctionFlags, FunctionSignature, NodeData, NodeId, NodeRange, Span,
  TextRef,
};
use crate::parser::function::FunctionHead;
use crate::parser::identifier::Contextual;
use crate::parser::script_await::AwaitPass;
use crate::parser::type_members::is_modifier_kind;
use crate::parser::type_parameters::TypeParameterOwner;
use crate::parser::{
  Context, Failed, NameRole, ParseError, ParseErrorKind, Parser, Token, TokenKind, is_name_token,
  validate_name,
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

/// `( … )` 或 `async ( … )` 中的项能排除什么。
#[derive(Clone, Copy, Default)]
struct Cover {
  /// 只能是箭头参数：`()`、尾逗号、剩余参数，或带类型注解、`?` 的参数。`async ( … )` 中前三种仍
  /// 可能是调用，只有后两种算。
  arrow_only: bool,
  /// parser.go 的 `nextIsParenthesizedArrowFunctionExpression` 只看开头就判为箭头函数：`()`、
  /// `(...`、`(a:`、`(a?:` 等。它的函数体因此不受 [`ExpressionFlags::ARROW_NEEDS_COLON`] 限制。
  definite: bool,
}

/// 箭头函数 `=>` 之前的部分，参数是 `scratch.list[top..]` 的各项。
#[derive(Clone, Copy)]
struct ArrowHead {
  start: u32,
  top: usize,
  return_type: Option<NodeId>,
  flags: FunctionFlags,
  /// 校验参数名的上下文。
  context: Context,
  /// 参数来自在独立参数记录段中解析的 cover 括号。
  cover: bool,
}

/// 泛型箭头函数 `=>` 之前的部分，参数是 `scratch.list[top..]` 的各项。
#[derive(Clone, Copy)]
struct GenericArrowHead {
  start: u32,
  top: usize,
  /// 没有时来自 [`Parser::arrow_in_await_context`]。
  type_parameters: Option<NodeId>,
  return_type: Option<NodeId>,
  function_flags: FunctionFlags,
  /// 参数所在的上下文。
  context: Context,
}

impl<const CHECK: bool, const TOKENS: bool> Parser<'_, '_, CHECK, TOKENS> {
  /// 赋值层的第一个操作数：`(` 与未转义的 `async` 可能开始箭头函数，其余返回
  /// [`Operand::NotCover`]，由调用方交给 [`Self::prefix`]。成功路径上只多一次 token 种类比较；
  /// `async` 先比较长度再比较原文。
  #[inline]
  pub(super) fn cover_operand(&mut self, flags: ExpressionFlags) -> Result<Operand, Failed> {
    match self.state.current_token.kind {
      TokenKind::LParen => self.parenthesized_or_arrow(flags),
      TokenKind::Ident if self.at_contextual(Contextual::Async) => self.async_operand(flags),
      TokenKind::Less if self.is_ts() => self.generic_arrow_operand(flags),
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
  ) -> Result<NodeId, Failed> {
    if min_bp == 0 && self.state.current_token.kind == TokenKind::Comma {
      return self.sequence(arrow, flags);
    }
    Ok(arrow)
  }

  /// 赋值层的 `( … )`：括号表达式，或箭头函数的参数列表。
  fn parenthesized_or_arrow(&mut self, flags: ExpressionFlags) -> Result<Operand, Failed> {
    if self.reparse.pass != AwaitPass::Normal
      && let Some(arrow) = self.arrow_in_await_context(flags)?
    {
      return Ok(Operand::Complete(arrow));
    }
    self.with_parameter_segment(|parser| parser.parenthesized_or_arrow_segment(flags))
  }

  /// [`Self::parenthesized_or_arrow`] 在独立的参数记录段中的部分。
  fn parenthesized_or_arrow_segment(&mut self, flags: ExpressionFlags) -> Result<Operand, Failed> {
    let start = self.state.current_token.span.start;
    let top = self.scratch.list.len();
    let cover = self.cover_items(true)?;
    let head = ArrowHead {
      start,
      top,
      return_type: None,
      flags: FunctionFlags::NONE,
      context: self.state.context,
      cover: true,
    };
    if let Some(arrow) = self.arrow_after_cover(cover, head, flags)? {
      return Ok(Operand::Complete(arrow));
    }
    self.check_cover_errors_from(start)?;
    let parenthesized = self.finish_parenthesized(start, top);
    Ok(Operand::Expression(self.postfix(parenthesized)?))
  }

  /// 运算符操作数位置的 `( … )`，只能是括号表达式：`-(a) => 1` 中的 `=>` 由二元运算链的
  /// 调用方报错，`-()`、`-(a,)` 在 `)` 处报缺少表达式。
  pub(super) fn parenthesized_expression(&mut self) -> Result<NodeId, Failed> {
    let start = self.state.current_token.span.start;
    let top = self.scratch.list.len();
    self.cover_items(false)?;
    self.check_cover_errors_from(start)?;
    Ok(self.finish_parenthesized(start, top))
  }

  /// 解析 `( … )`，各项压入 `scratch.list`，消费 `)`。括号内是 Expression[+In]。
  ///
  /// 返回值的 `arrow_only` 为真表示括号只能是箭头参数：`()`、带尾逗号的 `( Expression , )` 与带剩余参数的
  /// `( … , ...BindingIdentifier )`、`( …, ...BindingPattern )`（ES2026 §15.3
  /// CoverParenthesizedExpressionAndArrowParameterList）。`allow_arrow` 为假时这些写法是
  /// 语法错误。各项可能成为参数中的解构模式，按 [`Self::pattern_candidate`] 解析。
  ///
  /// TypeScript 中项之后紧跟 `:`、`?:`、`?,`、`?=`、`?)` 时是带标注的参数，在这里解析完整（见
  /// [`Self::annotated_cover_parameter`]）。`(` 或 `,` 之后带参数属性修饰符的项
  /// （见 [`Self::at_modifier_arrow_parameter`]）也直接解析为参数。
  fn cover_items(&mut self, allow_arrow: bool) -> Result<Cover, Failed> {
    const ARROW_ONLY: Cover = Cover {
      arrow_only: true,
      definite: false,
    };
    const DEFINITE: Cover = Cover {
      arrow_only: true,
      definite: true,
    };
    self.expect(TokenKind::LParen)?;
    let parameters = allow_arrow && self.is_ts();
    let mut cover = Cover::default();
    if self.state.current_token.kind == TokenKind::RParen {
      if !allow_arrow {
        return Err(self.error(ParseErrorKind::ExpectedExpression));
      }
      self.advance()?;
      return Ok(DEFINITE);
    }
    if parameters
      && self.at_modifier_arrow_parameter(true)
      && self.modified_cover_parameters(self.scratch.list.len(), &mut cover)?
    {
      return Ok(cover);
    }
    if self.state.current_token.kind == TokenKind::DotDotDot {
      cover.definite = true;
    }
    let top = self.scratch.list.len();
    self.with_in_allowed(|parser| {
      // 首项与之后各项的下限和 `binary_parent` 与逗号表达式一致，见 `SEQUENCE_ITEM_BINDING_POWER`。
      let mut item_bp = SEQUENCE_ITEM_BINDING_POWER;
      let parameter_flag = if parameters {
        ExpressionFlags::PARAMETER
      } else {
        ExpressionFlags::NONE
      };
      let mut item_flags = parameter_flag;
      loop {
        if parser.state.current_token.kind == TokenKind::DotDotDot {
          if !allow_arrow {
            return Err(parser.error(ParseErrorKind::ExpectedExpression));
          }
          let rest = parser.rest_parameter()?;
          parser.check_rest_is_last(rest)?;
          parser.scratch.list.push(rest);
          cover.arrow_only = true;
          // 只有 ambient 上下文中才会有尾逗号；带恢复时之后还可能有别的参数。
          if parser.state.current_token.kind == TokenKind::Comma {
            parser.advance()?;
            if TOKENS && parser.state.current_token.kind != TokenKind::RParen {
              continue;
            }
          }
          parser.expect(TokenKind::RParen)?;
          return Ok(cover);
        }
        let mut item = parser.pattern_candidate(item_bp, item_flags)?;
        // 多数项是不带标注的名称或表达式，不必进入 `cover_parameter`
        if parameters
          && (parser.state.current_token.kind == TokenKind::Colon
            || matches!(
              parser.ast.data(item),
              NodeData::AnnotatedBinding { .. } | NodeData::AssignmentPattern { .. }
            ))
        {
          item = parser.cover_parameter(item, top, &mut cover)?;
        }
        parser.scratch.list.push(item);
        if parser.state.current_token.kind != TokenKind::Comma {
          break;
        }
        parser.advance()?;
        if parameters
          && parser.at_modifier_arrow_parameter(false)
          && parser.modified_cover_parameters(top, &mut cover)?
        {
          return Ok(cover);
        }
        if parser.state.current_token.kind == TokenKind::RParen {
          if !allow_arrow {
            return Err(parser.error(ParseErrorKind::ExpectedExpression));
          }
          parser.advance()?;
          return Ok(Cover {
            definite: cover.definite,
            ..ARROW_ONLY
          });
        }
        item_bp = ASSIGNMENT_BINDING_POWER;
        item_flags = parameter_flag.with(ExpressionFlags::BINARY_PARENT);
      }
      parser.expect_after_expression(TokenKind::RParen)?;
      Ok(cover)
    })
  }

  /// TypeScript：cover 中带参数属性修饰符的一项，当前 token 满足
  /// [`Self::at_modifier_arrow_parameter`]。它只能是箭头参数；parser.go
  /// `nextIsParenthesizedArrowFunctionExpression` 只看首项就判为箭头函数。各项从 `scratch.list[top]` 开始。
  #[cold]
  #[inline(never)]
  fn modified_cover_parameter(&mut self, top: usize, cover: &mut Cover) -> Result<NodeId, Failed> {
    cover.arrow_only = true;
    cover.definite |= self.scratch.list.len() == top;
    // 之前各项留下的 cover 记录与这个参数的默认值无关。
    let outer = self.take_cover_error();
    let context = self.state.context.with(Context::INNER_CONTAINER);
    let parameter = self.with_context(context, Self::modified_parameter)?;
    self.merge_cover_error(outer);
    Ok(parameter)
  }

  /// [`Self::cover_items`] 中从当前 token 开始、连续带修饰符的各项，解析后压栈。返回真表示随后的
  /// `)` 已消费，括号结束；返回假时停在下一个不带修饰符的项上，由调用方继续。
  ///
  /// 与 `cover_items` 的循环分开，那里每一项都不多付指令。
  #[cold]
  #[inline(never)]
  fn modified_cover_parameters(&mut self, top: usize, cover: &mut Cover) -> Result<bool, Failed> {
    self.with_in_allowed(|parser| {
      while parser.at_modifier_arrow_parameter(parser.scratch.list.len() == top) {
        let parameter = parser.modified_cover_parameter(top, cover)?;
        parser.scratch.list.push(parameter);
        if parser.state.current_token.kind != TokenKind::Comma {
          parser.expect_after_expression(TokenKind::RParen)?;
          return Ok(true);
        }
        parser.advance()?;
      }
      if parser.state.current_token.kind == TokenKind::RParen {
        parser.advance()?;
        return Ok(true);
      }
      Ok(false)
    })
  }

  /// TypeScript：cover 中刚解析、尚未压栈的 `item`（cover 的各项从 `scratch.list[top]` 开始）。其后是类型注解时接上注解与
  /// 默认值；是带标注的参数时记入 `cover`。
  fn cover_parameter(
    &mut self,
    item: NodeId,
    top: usize,
    cover: &mut Cover,
  ) -> Result<NodeId, Failed> {
    let parameter = if self.state.current_token.kind == TokenKind::Colon
      && self.may_be_annotated_parameter(item)
    {
      self.annotated_cover_parameter(item, BindingFlags::NONE)?
    } else {
      item
    };
    let binding = match self.ast.data(parameter) {
      NodeData::AssignmentPattern { left, .. } => left,
      _ => parameter,
    };
    if let NodeData::AnnotatedBinding { binding, .. } = self.ast.data(binding) {
      cover.arrow_only = true;
      cover.definite |= self.scratch.list.len() == top
        && matches!(
          self.ast.data(binding),
          NodeData::Identifier { .. } | NodeData::ThisExpression
        );
    }
    Ok(parameter)
  }

  /// cover 括号之后：`=>`（TypeScript 中之前还可以有返回类型）表示它是箭头函数的参数，解析其余部分；
  /// 否则返回 `None`，由调用方建括号表达式或调用。
  ///
  /// 两个调用点，强制内联：独立调用时每个 cover 括号多约 37 条指令。
  #[cfg_attr(not(debug_assertions), inline(always))]
  fn arrow_after_cover(
    &mut self,
    cover: Cover,
    head: ArrowHead,
    flags: ExpressionFlags,
  ) -> Result<Option<NodeId>, Failed> {
    let kind = self.state.current_token.kind;
    if !cover.arrow_only && kind != TokenKind::Arrow && kind != TokenKind::Colon {
      return Ok(None);
    }
    // 可选参数总使括号只能是箭头参数，不必在 `arrow_parameters` 中逐项记录
    if cover.arrow_only && self.is_ts() {
      self.check_optional_parameters(head.top)?;
    }
    let flags = if cover.definite {
      flags.without(ExpressionFlags::ARROW_NEEDS_COLON)
    } else {
      flags
    };
    if kind == TokenKind::Colon && self.is_ts() {
      if !cover.arrow_only {
        if !self.may_be_parameters(head.top) {
          return Ok(None);
        }
        if flags.contains(ExpressionFlags::COLON_FOLLOWS) {
          return self.ambiguous_arrow(head, flags);
        }
      }
      let return_type = self.arrow_return_type()?;
      return self
        .arrow_function(
          ArrowHead {
            return_type,
            ..head
          },
          flags,
        )
        .map(Some);
    }
    if !cover.arrow_only && kind != TokenKind::Arrow {
      return Ok(None);
    }
    self.arrow_function(head, flags).map(Some)
  }

  /// 箭头函数的返回类型，其中的 `await` 不在模块顶层（`GetThisContainer` 停在箭头函数）。
  fn arrow_return_type(&mut self) -> Result<Option<NodeId>, Failed> {
    let context = self.state.context.with(Context::INNER_CONTAINER);
    self.with_context(context, Self::return_type)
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
  fn async_operand(&mut self, flags: ExpressionFlags) -> Result<Operand, Failed> {
    let mut lexer = self.lexer.clone();
    let next = lexer.next().map_err(|error| self.fail(error))?;
    if !next.line_break_before {
      if next.kind == TokenKind::LParen {
        return self.async_call_or_arrow(flags);
      }
      if next.kind == TokenKind::Less && self.is_ts() {
        let after = lexer.next().map_err(|error| self.fail(error))?;
        if self.may_start_generic_arrow(after)
          && (!self.is_jsx() || self.tsx_generic_arrow_ahead(lexer.clone(), after))
        {
          return Ok(match self.generic_arrow(FunctionFlags::ASYNC, flags)? {
            Some(arrow) => Operand::Complete(arrow),
            None => Operand::NotCover,
          });
        }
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

  /// TypeScript：赋值层的 `<`。之后是名称或 `const` 时可能是泛型箭头函数（parser.go
  /// `nextIsParenthesizedArrowFunctionExpression` 返回 Unknown），试探之；否则返回
  /// [`Operand::NotCover`]，由 [`Self::prefix`] 按尖括号类型断言解析。TSX 中只试探
  /// [`Self::tsx_generic_arrow_ahead`] 认定的形式，其余由 [`Self::prefix`] 按 JSX 解析。
  #[inline(never)]
  fn generic_arrow_operand(&mut self, flags: ExpressionFlags) -> Result<Operand, Failed> {
    let mut lexer = self.lexer.clone();
    let next = lexer.next().map_err(|error| self.fail(error))?;
    if !self.may_start_generic_arrow(next)
      || (self.is_jsx() && !self.tsx_generic_arrow_ahead(lexer, next))
    {
      return Ok(Operand::NotCover);
    }
    Ok(match self.generic_arrow(FunctionFlags::NONE, flags)? {
      Some(arrow) => Operand::Complete(arrow),
      None => Operand::NotCover,
    })
  }

  /// `<` 之后的 `token` 能否开始泛型箭头函数的类型参数：parser.go `isIdentifier`（`yield`、`await`
  /// 只在相应上下文之外算标识符）或 `const`。
  fn may_start_generic_arrow(&self, token: Token) -> bool {
    match token.kind {
      TokenKind::Ident | TokenKind::Const => true,
      TokenKind::Yield => !self.state.context.contains(Context::YIELD),
      TokenKind::Await => !self.state.context.contains(Context::AWAIT),
      _ => false,
    }
  }

  /// TypeScript：试探泛型箭头函数 `<T>(…) => …`、`async <T>(…) => …`。当前 token 是 `<` 或
  /// `async`（`flags` 为 [`FunctionFlags::ASYNC`]）。
  ///
  /// 同 parser.go `parseParenthesizedArrowFunctionExpression(allowAmbiguity=false)`：类型参数、完整的
  /// 参数列表、`)` 与可选的返回类型之后须是 `=>`，到此提交并解析函数体；之前任何一步失败都回到
  /// 检查点并返回 `None`，由调用方按类型断言（或以 `async` 为名称的表达式）解析。参数直接按函数参数
  /// 解析，不经 cover。
  ///
  /// 失败的位置记入 `Scratch::failed_arrows`（tsc 的 `notParenthesizedArrow`）：参数默认值或函数体中
  /// 嵌套的箭头函数试探失败后，外层回退重解析时不再试探，避免指数级回溯；嵌套 d 层时总量是 O(d²)，
  /// d 受深度上限约束。实现上限照常报告。
  ///
  /// 在 `?` 分支中（[`ExpressionFlags::ARROW_NEEDS_COLON`]）带返回类型时，函数体之后还须紧跟 `:`，
  /// 否则同样回退。TSX 中 `nextIsParenthesizedArrowFunctionExpression` 对能到这里的形式返回 True，
  /// 没有这个限制，函数体也不受限。
  #[cold]
  #[inline(never)]
  fn generic_arrow(
    &mut self,
    function_flags: FunctionFlags,
    flags: ExpressionFlags,
  ) -> Result<Option<NodeId>, Failed> {
    let start = self.state.current_token.span.start;
    if self.scratch.failed_arrows.get(start).is_some() {
      return Ok(None);
    }
    let flags = if self.is_jsx() {
      flags.without(ExpressionFlags::ARROW_NEEDS_COLON)
    } else {
      flags
    };
    let checkpoint = self.checkpoint();
    let arrow =
      self.with_parameter_segment(|parser| parser.generic_arrow_segment(function_flags, flags))?;
    if arrow.is_none() {
      self.rewind(checkpoint);
      self.scratch.failed_arrows.insert(start, false);
    }
    Ok(arrow)
  }

  /// [`Self::generic_arrow`] 在独立的参数记录段中的部分：试探失败时返回 `None`，由调用方回退。
  fn generic_arrow_segment(
    &mut self,
    function_flags: FunctionFlags,
    flags: ExpressionFlags,
  ) -> Result<Option<NodeId>, Failed> {
    let head = match self.speculate(|parser| parser.generic_arrow_head(function_flags)) {
      Ok(head) => head,
      Err(failed) if !self.failure.is_syntax_error(&failed) => return Err(failed),
      Err(_) => return Ok(None),
    };
    if flags.contains(ExpressionFlags::ARROW_NEEDS_COLON) && head.return_type.is_some() {
      return self.speculate(|parser| parser.generic_arrow_before_colon(head, flags));
    }
    self.check_generic_arrow_parameters(&head)?;
    self.generic_arrow_rest(head, flags).map(Some)
  }

  /// `?` 分支中带返回类型的泛型箭头函数：函数体之后不是 `:`，或函数体有语法错误时返回 `None`。
  ///
  /// 参数的检查结果在确定是箭头函数之后才报告：`a ? <T>(b = await c) : d => e` 中的括号是类型断言
  /// 的操作数，可以含 `await`。
  fn generic_arrow_before_colon(
    &mut self,
    head: GenericArrowHead,
    flags: ExpressionFlags,
  ) -> Result<Option<NodeId>, Failed> {
    let parameters = self
      .check_generic_arrow_parameters(&head)
      .map_err(|failed| self.failure.take(failed));
    let arrow = match self.generic_arrow_rest(head, flags) {
      Ok(arrow) => arrow,
      Err(failed) if !self.failure.is_syntax_error(&failed) => return Err(failed),
      Err(_) => return Ok(None),
    };
    if self.state.current_token.kind != TokenKind::Colon {
      return Ok(None);
    }
    parameters.map_err(|error| self.fail(error))?;
    Ok(Some(arrow))
  }

  /// [`Self::generic_arrow`] 的试探部分：到 `=>` 为止，参数留在 `scratch.list[top..]`。
  fn generic_arrow_head(
    &mut self,
    function_flags: FunctionFlags,
  ) -> Result<GenericArrowHead, Failed> {
    let start = self.state.current_token.span.start;
    if function_flags.is_async() {
      self.advance()?;
    }
    let type_parameters = if self.state.current_token.kind == TokenKind::LParen {
      None
    } else {
      Some(self.type_parameter_list(TypeParameterOwner::Function)?)
    };
    // ES2026 §15.9 AsyncArrowHead 与 tsc 的 `parseParametersWorker`：async 箭头的参数在 await
    // 上下文中解析。
    let context = if function_flags.is_async() {
      self.state.context.with(Context::AWAIT)
    } else if self.reparse.pass != AwaitPass::Normal {
      // parser.go `parseParametersWorker` 按箭头函数自身是否为 async 设置 await 上下文
      self.state.context.without(Context::AWAIT)
    } else {
      self.state.context
    };
    self.expect(TokenKind::LParen)?;
    let top = self.scratch.list.len();
    let inner = Context::INNER_CONTAINER.with(Context::ARROW_PARAMETERS);
    self.with_context(context.with(inner), |parser| {
      while parser.state.current_token.kind != TokenKind::RParen {
        let parameter = parser.parameter()?;
        parser.scratch.list.push(parameter);
        if parser.state.current_token.kind != TokenKind::Comma {
          break;
        }
        parser.advance()?;
      }
      Ok(())
    })?;
    self.expect(TokenKind::RParen)?;
    let return_type = self.arrow_return_type()?;
    let found = self.state.current_token.kind;
    if found != TokenKind::Arrow {
      return Err(self.error(ParseErrorKind::UnexpectedToken {
        expected: TokenKind::Arrow,
        found,
      }));
    }
    Ok(GenericArrowHead {
      start,
      top,
      type_parameters,
      return_type,
      function_flags,
      context,
    })
  }

  /// TypeScript 的 `[+Await]` 中不含类型参数的箭头函数 `( … ) => …`，只在重新解析时使用（见
  /// `script_await` 模块）。当前 token 是 `(`。
  ///
  /// parser.go `parseParametersWorker` 在 `[~Await]` 中解析非 async 箭头函数的参数，`(a, await) => 1`
  /// 因此合法，而 cover 在外层的上下文中解析各项。这里与 [`Self::generic_arrow`] 一样直接按参数试探。
  /// `(` 之后就是 `await`，或只隔一个修饰符（`(public await)`）时，
  /// `nextIsParenthesizedArrowFunctionExpression` 判定不是箭头函数。
  #[cold]
  #[inline(never)]
  fn arrow_in_await_context(&mut self, flags: ExpressionFlags) -> Result<Option<NodeId>, Failed> {
    if !self.state.context.contains(Context::AWAIT) {
      return Ok(None);
    }
    let mut lexer = self.lexer.clone();
    let mut next = || lexer.next().map_err(|error| self.fail(error));
    let mut first = next()?;
    if is_modifier_kind(first) {
      first = next()?;
    }
    if self.is_await_word(first) {
      return Ok(None);
    }
    let start = self.state.current_token.span.start;
    if self.scratch.failed_arrows.get(start).is_some() {
      return Ok(None);
    }
    let checkpoint = self.checkpoint();
    let arrow = self
      .with_parameter_segment(|parser| parser.generic_arrow_segment(FunctionFlags::NONE, flags))?;
    if arrow.is_none() {
      self.rewind(checkpoint);
      self.scratch.failed_arrows.insert(start, false);
    }
    Ok(arrow)
  }

  /// 泛型箭头函数参数的语法类检查：可选参数之后的必选参数，参数中的 `await`、`yield`。通过之后剩下的
  /// `await` 都是名称，见 [`Self::release_arrow_await_names`]。
  fn check_generic_arrow_parameters(&mut self, head: &GenericArrowHead) -> Result<(), Failed> {
    self.check_optional_parameters(head.top)?;
    self.check_parameter_marks(
      head.function_flags.is_async() || head.context.contains(Context::AWAIT),
      head.context.contains(Context::YIELD),
    )?;
    self.check_script_await_in_arrow_parameters(head.start)?;
    if self.state.await_offset != u32::MAX {
      self.release_arrow_await_names(None);
    }
    Ok(())
  }

  /// [`Self::generic_arrow_head`] 之后的 `=>` 与函数体。
  fn generic_arrow_rest(
    &mut self,
    head: GenericArrowHead,
    flags: ExpressionFlags,
  ) -> Result<NodeId, Failed> {
    let (parameters, signature) =
      self.flush_parameters(head.top, head.type_parameters, head.return_type);
    let body = self.arrow_body(head.start, head.function_flags, parameters, flags)?;
    Ok(self.finish(
      head.start,
      NodeData::ArrowFunctionExpression {
        parameters,
        body,
        flags: head.function_flags.with(signature),
      },
    ))
  }

  /// `async x => …`。当前 token 是 `async`，其后是同一行的名称和 `=>`。
  ///
  /// 参数名按 ES2026 §15.9 的 AsyncArrowBindingIdentifier（`[+Await]`）校验，`async await => 1`
  /// 是语法错误。TypeScript 例外：parser.go 的 `tryParseAsyncSimpleArrowFunctionExpression` 在
  /// 外层上下文中解析参数，binder 的 `checkContextualIdentifier` 只在节点带 AwaitContext 时报告
  /// `await`，所以按外层上下文校验。
  fn async_simple_arrow(&mut self, flags: ExpressionFlags) -> Result<NodeId, Failed> {
    let start = self.state.current_token.span.start;
    self.advance()?;
    let context = if self.is_ts() {
      self.state.context
    } else {
      self.state.context.with(Context::AWAIT)
    };
    let parameter = self.with_context(context.with(Context::INNER_CONTAINER), |parser| {
      parser.identifier(NameRole::Binding)
    })?;
    let top = self.scratch.list.len();
    self.scratch.list.push(parameter);
    let head = ArrowHead {
      start,
      top,
      return_type: None,
      flags: FunctionFlags::ASYNC,
      context,
      cover: false,
    };
    self.arrow_function(head, flags)
  }

  /// `async ( … )`：同一行的 `=>` 之前是 async 箭头头，否则是以 `async` 为被调用者的调用
  /// （ES2026 §15.9 CoverCallExpressionAndAsyncArrowHead）。当前 token 是 `async`，下一个是
  /// 同一行的 `(`。
  ///
  /// 实参收集在 `scratch.list` 中。是调用时，`async` 的标识符节点在实参之后才建立，箭头函数
  /// 因此不会留下没人引用的节点。TypeScript 中带标注的参数与 [`Self::cover_items`] 相同。
  fn async_call_or_arrow(&mut self, flags: ExpressionFlags) -> Result<Operand, Failed> {
    self.with_parameter_segment(|parser| parser.async_call_or_arrow_segment(flags))
  }

  /// [`Self::async_call_or_arrow`] 在独立的参数记录段中的部分。
  fn async_call_or_arrow_segment(&mut self, flags: ExpressionFlags) -> Result<Operand, Failed> {
    let callee_span = self.state.current_token.span;
    self.advance()?;
    self.expect(TokenKind::LParen)?;
    let top = self.scratch.list.len();
    let typescript = self.is_ts();
    let mut cover = Cover {
      arrow_only: false,
      definite: matches!(
        self.state.current_token.kind,
        TokenKind::RParen | TokenKind::DotDotDot
      ),
    };
    let parameter_flag = if typescript {
      ExpressionFlags::PARAMETER
    } else {
      ExpressionFlags::NONE
    };
    self.with_in_allowed(|parser| {
      while parser.state.current_token.kind != TokenKind::RParen {
        let argument =
          if typescript && parser.at_modifier_arrow_parameter(parser.scratch.list.len() == top) {
            parser.modified_cover_parameter(top, &mut cover)?
          } else if parser.state.current_token.kind == TokenKind::DotDotDot {
            let start = parser.state.current_token.span.start;
            parser.advance()?;
            let mut argument =
              parser.pattern_candidate(ASSIGNMENT_BINDING_POWER, ExpressionFlags::NONE)?;
            if typescript {
              argument = parser.cover_parameter(argument, top, &mut cover)?;
            }
            parser.finish(start, NodeData::SpreadElement { argument })
          } else {
            let argument = parser.pattern_candidate(ASSIGNMENT_BINDING_POWER, parameter_flag)?;
            if typescript {
              parser.cover_parameter(argument, top, &mut cover)?
            } else {
              argument
            }
          };
        parser.scratch.list.push(argument);
        if parser.state.current_token.kind != TokenKind::Comma {
          break;
        }
        parser.advance()?;
      }
      parser.expect_after_expression(TokenKind::RParen)?;
      Ok(())
    })?;
    let head = ArrowHead {
      start: callee_span.start,
      top,
      return_type: None,
      flags: FunctionFlags::ASYNC,
      // ES2026 §15.9 AsyncArrowHead : async ArrowFormalParameters[~Yield, +Await]；tsc 的
      // `parseParenthesizedArrowFunctionExpression` 同样在 await 上下文中解析参数。
      context: self.state.context.with(Context::AWAIT),
      cover: true,
    };
    if let Some(arrow) = self.arrow_after_cover(cover, head, flags)? {
      return Ok(Operand::Complete(arrow));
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

  /// TypeScript：cover 的各项 `scratch.list[top..]` 是否都能作参数。
  fn may_be_parameters(&self, top: usize) -> bool {
    self.scratch.list[top..]
      .iter()
      .all(|&id| match self.ast.data(id) {
        NodeData::AssignmentExpression {
          operator: AssignmentOp::Assign,
          left,
          ..
        } => self.may_be_annotated_parameter(left),
        NodeData::SpreadElement { .. } | NodeData::RestElement { .. } => true,
        _ => self.may_be_annotated_parameter(id),
      })
  }

  /// TypeScript：可作参数的 `( … )` 或 `async ( … )` 之后的 `:`（当前 token）可能开始返回类型，也可能
  /// 结束条件表达式的 `?` 分支或 `case` 的测试表达式。是前者时返回箭头函数，否则回到 `:` 处并返回
  /// `None`。
  ///
  /// 规则同 parser.go 的 `parseParenthesizedArrowFunctionExpression`：`:` 之后须是类型与 `=>`；在
  /// `?` 分支中（[`ExpressionFlags::ARROW_NEEDS_COLON`]），箭头函数之后还须紧跟 `:`。
  ///
  /// - 类型中只有计算属性名里的表达式需要试探，失败的位置同样会记下；读取类型后回退最多使它多扫描
  ///   一遍。
  /// - 函数体用 [`Self::try_parse`] 试探，其中可以再有这样的箭头函数。失败的位置记入
  ///   `Scratch::failed_arrows`，外层回退重解析时不再试探，避免指数级回溯。
  /// - 类型或函数体超出实现上限时不能确定，把 `:` 记入 `ambiguous_return_colon`，由
  ///   [`Self::check_uncertain_return_type`] 检查。
  #[cold]
  #[inline(never)]
  fn ambiguous_arrow(
    &mut self,
    head: ArrowHead,
    flags: ExpressionFlags,
  ) -> Result<Option<NodeId>, Failed> {
    let colon = self.state.current_token.span.start;
    if let Some(uncertain) = self.scratch.failed_arrows.get(head.start) {
      if uncertain {
        self.state.ambiguous_return_colon = colon;
      }
      return Ok(None);
    }
    let checkpoint = self.checkpoint();
    let uncertain = match self.speculate(Self::arrow_return_type) {
      Ok(return_type) if self.state.current_token.kind == TokenKind::Arrow => {
        let head = ArrowHead {
          return_type,
          ..head
        };
        if !flags.contains(ExpressionFlags::ARROW_NEEDS_COLON) {
          return self.arrow_function(head, flags).map(Some);
        }
        let mut uncertain = false;
        let parsed = self.try_parse(|parser| {
          let result = parser.arrow_before_colon(&head, flags);
          uncertain = result
            .as_ref()
            .is_err_and(|failed| !parser.failure.is_syntax_error(failed));
          result
        });
        if let Some((parameters, signature, body)) = parsed {
          self.arrow_parameters(&head)?;
          self.scratch.list.truncate(head.top);
          return Ok(Some(self.finish(
            head.start,
            NodeData::ArrowFunctionExpression {
              parameters,
              body,
              flags: head.flags.with(signature),
            },
          )));
        }
        uncertain
      }
      Ok(_) => false,
      Err(failed) => !self.failure.is_syntax_error(&failed),
    };
    self.rewind(checkpoint);
    self.scratch.failed_arrows.insert(head.start, uncertain);
    if uncertain {
      self.state.ambiguous_return_colon = colon;
    }
    Ok(None)
  }

  /// 试探 `=> 函数体`，其后须紧跟 `:`，返回参数列表、签名位与函数体。当前 token 是 `=>`。
  ///
  /// 参数节点在试探开始之前创建，改写它们就不能回退，所以只把它们写入参数列表，改写与校验
  /// （[`Self::arrow_parameters`]）由调用方在试探成功后进行；`scratch.list` 中的各项也保留到那时。
  /// TypeScript 的函数体只看参数是否为标识符，不受改写影响。
  fn arrow_before_colon(
    &mut self,
    head: &ArrowHead,
    flags: ExpressionFlags,
  ) -> Result<(NodeRange, FunctionFlags, NodeId), Failed> {
    let signature = FunctionSignature {
      type_parameters: None,
      return_type: head.return_type,
    };
    let (parameters, signature) = self
      .ast
      .add_function_parameters(signature, &self.scratch.list[head.top..]);
    self.resolve_cover_errors(head.start);
    let body = self.arrow_body(head.start, head.flags, parameters, flags)?;
    if self.state.current_token.kind != TokenKind::Colon {
      return Err(self.unexpected_after_expression(TokenKind::Colon));
    }
    Ok((parameters, signature, body))
  }

  /// `x => …`：`parameter` 是刚解析的标识符，当前 token 是 `=>`。
  pub(super) fn simple_arrow_function(
    &mut self,
    parameter: NodeId,
    flags: ExpressionFlags,
  ) -> Result<NodeId, Failed> {
    let start = self.ast.span(parameter).start;
    let top = self.scratch.list.len();
    self.scratch.list.push(parameter);
    let head = ArrowHead {
      start,
      top,
      return_type: None,
      flags: FunctionFlags::NONE,
      context: self.state.context,
      cover: false,
    };
    self.arrow_function(head, flags)
  }

  /// 把 `head` 的各项改作参数，解析 `=>` 和函数体，返回箭头函数节点。当前 token 应为 `=>`。
  fn arrow_function(&mut self, head: ArrowHead, flags: ExpressionFlags) -> Result<NodeId, Failed> {
    let found = self.state.current_token.kind;
    if found != TokenKind::Arrow {
      return Err(self.error(ParseErrorKind::UnexpectedToken {
        expected: TokenKind::Arrow,
        found,
      }));
    }
    if self.state.current_token.line_break_before {
      self.report_here(ParseErrorKind::LineTerminatorBeforeArrow)?;
    }
    self.arrow_parameters(&head)?;
    self.resolve_cover_errors(head.start);
    let (parameters, signature) = if head.return_type.is_some() {
      self.flush_parameters(head.top, None, head.return_type)
    } else {
      (self.flush_list(head.top), FunctionFlags::NONE)
    };
    let body = self.arrow_body(head.start, head.flags, parameters, flags)?;
    Ok(self.finish(
      head.start,
      NodeData::ArrowFunctionExpression {
        parameters,
        body,
        flags: head.flags.with(signature),
      },
    ))
  }

  /// 从 `start` 开始的箭头函数的 `=>` 与函数体。`=>` 之前不能换行（ES2026 §15.3、§15.9；tsc 的 TS1200）。
  ///
  /// `{` 开始 `{ FunctionBody }`，在函数边界内解析；否则是 ExpressionBody[?In]：保留外层的
  /// `[In]`，`[~Yield]`，async 时 `[+Await]`、否则 `[~Await]`（ES2026 §15.3 ConciseBody、
  /// §15.9 AsyncConciseBody）。表达式体位于表达式的右边缘，沿用调用方的相应标志。
  ///
  /// 与 [`Self::arrow_parameters`] 一样只有 [`Self::arrow_function`] 一个调用点，强制内联：拆成独立调用
  /// 后 arrows-ts 解析多约 3%。
  #[cfg_attr(not(debug_assertions), inline(always))]
  fn arrow_body(
    &mut self,
    start: u32,
    function_flags: FunctionFlags,
    parameters: NodeRange,
    flags: ExpressionFlags,
  ) -> Result<NodeId, Failed> {
    if self.state.current_token.line_break_before {
      self.report_here(ParseErrorKind::LineTerminatorBeforeArrow)?;
    }
    self.expect(TokenKind::Arrow)?;
    if self.state.current_token.kind == TokenKind::LBrace {
      if self.state.context.checks_ambient_body() {
        self.report_ambient_body()?;
      }
      return self.in_arrow_function(function_flags, |parser| {
        let start = parser.expect(TokenKind::LBrace)?.start;
        let body = parser.function_body(FunctionHead {
          name: None,
          parameters,
        })?;
        Ok(parser.finish(start, NodeData::BlockStatement { body }))
      });
    }
    // 表达式体同样是函数边界：class 字段初始值与 static 块的 `await` 限制不进入箭头函数（见
    // `Context::CLASS_FIELD`、`Context::STATIC_BLOCK`）。
    let mut context = self
      .state
      .context
      .without(
        Context::YIELD
          .with(Context::AWAIT)
          .with(Context::CLASS_FIELD)
          .with(Context::STATIC_BLOCK),
      )
      .with(Context::INNER_CONTAINER);
    if function_flags.is_async() {
      // grammarchecks.go `checkGrammarModifiers` 的 TS1040；有 `{ … }` 体时已报告函数体
      if context.checks_ambient_body() {
        self.report(ParseError {
          offset: start,
          kind: ParseErrorKind::AsyncInAmbientContext,
        })?;
      }
      context = context.with(Context::AWAIT);
    }
    // 箭头函数体不是参数的一部分（ES2026 §8.5.1 Contains 不进入 ConciseBody 查找
    // AwaitExpression 与 YieldExpression），体内的记录丢弃；`{ … }` 体由函数边界处理。
    let marks = self.take_parameter_marks();
    let body = self.with_context(context, |parser| {
      parser.expression_bp(ASSIGNMENT_BINDING_POWER, flags.right_edge())
    });
    self.restore_parameter_marks(marks);
    body
  }

  /// TypeScript：cover 中的 `item` 之后紧跟 `:` 时，它能否是带类型注解的参数：标识符、`this`，或可能
  /// 成为绑定模式的字面量（parser.go 的 `nextIsParenthesizedArrowFunctionExpression` 对 `(a:`、`(this:`
  /// 直接判为箭头函数，`({`、`([` 按参数列表试探）。
  pub(super) fn may_be_annotated_parameter(&self, item: NodeId) -> bool {
    matches!(
      self.ast.data(item),
      NodeData::Identifier { .. }
        | NodeData::ThisExpression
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
  /// 与函数声明一致，不检查；参数可以是 `this`，tsc 只报普通诊断 TS2730（checker.go `checkParameter`）。
  ///
  /// 参数中的 `await` 与 `yield` 在这里检查，见 `record_await`。只有 cover 括号（`( … )`、
  /// `async ( … )`）在独立的记录段中解析，`x =>` 与 `async x =>` 的参数名已在上面或解析名称时校验。
  ///
  /// - async 箭头（ES2026 §15.9.1）：实参已在外层上下文中解析，改按 `[+Await]` 重新解析时，
  ///   任何 AwaitExpression 或作名称的 `await` 都是错误，包括嵌套箭头参数中的 `await`。tsc
  ///   同样在 await 上下文中解析这些参数，但嵌套的非 async 箭头函数的参数除外，见
  ///   [`Self::release_arrow_await_names`]。
  /// - `[+Await]` 中的普通箭头（§15.3.1）：参数不能含 AwaitExpression；那里 `await` 不能作
  ///   名称，记录只可能来自 AwaitExpression。
  /// - `[+Yield]` 中的箭头（§15.3.1、§15.9.1）：参数不能含 YieldExpression。只有那里才有
  ///   YieldExpression，`yield` 名称不受限（ArrowParameters 沿用外层的 `[Yield]`）。
  #[cfg_attr(not(debug_assertions), inline(always))]
  fn arrow_parameters(&mut self, head: &ArrowHead) -> Result<(), Failed> {
    let ArrowHead { top, context, .. } = *head;
    let end = self.scratch.list.len();
    let mut simple = true;
    for i in top..end {
      let item = self.scratch.list[i];
      match self.ast.data(item) {
        NodeData::Identifier { text } => {
          if let Err(kind) = validate_name(self.ast.text(text), NameRole::Binding, context) {
            self.report_at(item, kind)?;
          }
        }
        NodeData::ThisExpression if self.is_ts() => {}
        _ => {
          simple = false;
          self.rewrite_arrow_parameter(item, context, i + 1 == end)?;
        }
      }
    }
    if !self.is_ts() {
      if simple {
        self.check_duplicate_parameters(top)?;
      } else {
        self.check_duplicate_bound_names(top)?;
      }
    }
    if head.cover {
      self.check_parameter_marks(
        head.flags.is_async() || context.contains(Context::AWAIT),
        context.contains(Context::YIELD),
      )?;
      self.check_script_await_in_arrow_parameters(head.start)?;
      if self.state.await_offset != u32::MAX {
        self.release_arrow_await_names(self.scratch.list.get(head.top).copied());
      }
      if self.state.await_names != 0 || self.state.module_await_name != u32::MAX {
        self.release_arrow_parameter_names(head.start, head.top);
      }
    }
    Ok(())
  }
}
