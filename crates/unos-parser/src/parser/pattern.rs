//! 解构模式：直接解析的绑定模式，以及由数组、对象字面量改写来的赋值模式与箭头参数。
//!
//! - 绑定模式（ES2026 §14.3.3 BindingPattern）出现在声明、函数参数和 catch 参数中，这些位置
//!   一看到 `[` 或 `{` 就能确定是模式，直接解析（[`Parser::binding_target`]），对应 TypeScript
//!   main `tsc/internal/parser/parser.go` 的 `parseIdentifierOrPattern`。
//! - 赋值模式（§13.15.5 AssignmentPattern）与箭头参数中的模式先按数组、对象字面量解析，看到
//!   `=`、for-in/of 的 `in`/`of` 或 `=>` 之后再原地改写节点（[`Ast::set_data`](crate::ast::Ast)），
//!   不回退重扫。
//!
//! 字面量有些早期错误只在它没有成为模式时成立（§13.2.5.1）：CoverInitializedName `{ a = 1 }`、
//! 重复的 `__proto__`，以及 TypeScript 中同名属性的语法诊断（tsc 的
//! `checkGrammarObjectLiteralExpression` 在 `inDestructuring` 时跳过）。解析字面量时把其中最早的
//! 一个记在 [`Parser::cover_error`]，改写为模式时清除，表达式在不能成为模式的位置结束时报告，
//! 见 [`CoverError`]。

use super::{
  Context, Failed, NameRole, ParseError, ParseErrorKind, Parser, TokenKind, validate_name,
};
use crate::ast::{AssignmentOp, NodeData, NodeId, NodeRange, PropertyKind};

/// 只在字面量没有成为解构模式时才成立的早期错误，见模块文档。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CoverErrorKind {
  InitializedName,
  DuplicateProto,
  DuplicateProperty,
  DuplicateMethod,
  DuplicateAccessor,
  PropertyAndAccessor,
}

/// 尚未确定的 cover 早期错误中源码位置最早的一个；没有时 `offset` 为 `u32::MAX`。
///
/// 纯标量，保存与恢复只是一次复制。不变式：字面量的各项各自从“没有”开始解析（见
/// [`Parser::pattern_candidate`]），所以 `offset >= start` 的记录都来自 `start` 之后已解析的
/// 部分，改写从 `start` 开始的字面量时可以一并清除（[`Parser::resolve_cover_errors`]）。
#[derive(Clone, Copy, Debug)]
pub(super) struct CoverError {
  offset: u32,
  kind: CoverErrorKind,
}

impl CoverError {
  pub(super) const NONE: Self = Self {
    offset: u32::MAX,
    kind: CoverErrorKind::InitializedName,
  };

  #[inline]
  pub(super) const fn is_some(self) -> bool {
    self.offset != u32::MAX
  }

  #[inline]
  const fn earlier(self, other: Self) -> Self {
    if other.offset < self.offset {
      other
    } else {
      self
    }
  }
}

impl<const CHECK: bool, const TOKENS: bool> Parser<'_, '_, CHECK, TOKENS> {
  /// 记录一个 cover 早期错误，只保留最早的一个。
  pub(super) fn record_cover_error(&mut self, offset: u32, kind: CoverErrorKind) {
    self.state.cover_error = self.state.cover_error.earlier(CoverError { offset, kind });
  }

  /// 取出当前的记录，置为没有。解析可能成为模式的一项之前调用，之后用
  /// [`Self::merge_cover_error`] 并回外层的记录。
  #[inline]
  pub(super) fn take_cover_error(&mut self) -> CoverError {
    std::mem::replace(&mut self.state.cover_error, CoverError::NONE)
  }

  #[inline]
  pub(super) fn merge_cover_error(&mut self, outer: CoverError) {
    self.state.cover_error = self.state.cover_error.earlier(outer);
  }

  /// 从 `start` 开始的字面量已改写为模式：清除其中的记录。
  #[inline]
  pub(super) fn resolve_cover_errors(&mut self, start: u32) {
    if self.state.cover_error.offset >= start {
      self.state.cover_error = CoverError::NONE;
    }
  }

  /// 有从 `start` 开始的部分留下的记录时报告它：那部分已确定是表达式。
  #[inline]
  pub(super) fn check_cover_errors_from(&self, start: u32) -> Result<(), Failed> {
    if self.state.cover_error.is_some() && self.state.cover_error.offset >= start {
      return Err(self.cover_error_unresolved());
    }
    Ok(())
  }

  /// 表达式在不能成为模式的位置结束时还有 cover 早期错误的记录：解析成功则该错误成立。
  #[cold]
  #[inline(never)]
  pub(super) fn cover_error_at_exit(
    &self,
    result: Result<NodeId, Failed>,
  ) -> Result<NodeId, Failed> {
    result?;
    Err(self.cover_error_unresolved())
  }

  /// 记录的 cover 早期错误已确定成立。
  #[cold]
  pub(super) fn cover_error_unresolved(&self) -> Failed {
    let kind = match self.state.cover_error.kind {
      CoverErrorKind::InitializedName => ParseErrorKind::CoverInitializedName,
      CoverErrorKind::DuplicateProto => ParseErrorKind::DuplicateProto,
      CoverErrorKind::DuplicateProperty => ParseErrorKind::DuplicateObjectProperty,
      CoverErrorKind::DuplicateMethod => ParseErrorKind::DuplicateObjectMethod,
      CoverErrorKind::DuplicateAccessor => ParseErrorKind::DuplicateObjectAccessor,
      CoverErrorKind::PropertyAndAccessor => ParseErrorKind::ObjectPropertyAndAccessor,
    };
    self.fail(ParseError {
      offset: self.state.cover_error.offset,
      kind,
    })
  }

  /// BindingIdentifier 或 BindingPattern（ES2026 §14.3.3；parser.go 的 `parseIdentifierOrPattern`）。
  #[cfg_attr(not(debug_assertions), inline(always))]
  pub(super) fn binding_target(&mut self) -> Result<NodeId, Failed> {
    match self.state.current_token.kind {
      TokenKind::LBracket => self.array_binding_pattern(),
      TokenKind::LBrace => self.object_binding_pattern(),
      _ => self.identifier(NameRole::Binding),
    }
  }

  /// BindingElement：绑定目标和可选的默认值 `= AssignmentExpression[+In]`（ES2026 §14.3.3
  /// SingleNameBinding、BindingElement；§15.1 FormalParameter）。带默认值时是 AssignmentPattern。
  #[cfg_attr(not(debug_assertions), inline(always))]
  pub(super) fn binding_element(&mut self) -> Result<NodeId, Failed> {
    let start = self.state.current_token.span.start;
    let target = self.binding_target()?;
    self.binding_initializer(start, target)
  }

  /// `target` 之后可选的 `= AssignmentExpression[+In]`。
  #[cfg_attr(not(debug_assertions), inline(always))]
  pub(super) fn binding_initializer(
    &mut self,
    start: u32,
    target: NodeId,
  ) -> Result<NodeId, Failed> {
    if self.state.current_token.kind != TokenKind::Equal {
      return Ok(target);
    }
    self.advance()?;
    let right = self.with_in_allowed(Self::assignment_expression)?;
    Ok(self.finish(
      start,
      NodeData::AssignmentPattern {
        left: target,
        right,
      },
    ))
  }

  /// `...` 之后的剩余元素已解析为 `rest`：它必须是列表的最后一项，且没有尾逗号（ES2026
  /// §14.3.3 BindingRestElement、BindingRestProperty，§15.1 FunctionRestParameter；tsc
  /// grammarchecks.go 的 `checkGrammarBindingElement`、`checkGrammarParameterList` 报 TS2462、
  /// TS1014、TS1013）。当前 token 是剩余元素之后的 token。
  ///
  /// 例外是 ambient 上下文中的参数列表：`checkGrammarParameterList` 在那里不检查尾逗号。这时返回后当前
  /// token 是 `,`，由调用方消费。
  pub(super) fn check_rest_is_last(&self, rest: NodeId) -> Result<(), Failed> {
    if self.state.current_token.kind != TokenKind::Comma {
      return Ok(());
    }
    let next = self.peek_token()?.kind;
    if matches!(
      next,
      TokenKind::RBracket | TokenKind::RBrace | TokenKind::RParen
    ) {
      // `)` 结束参数列表；`]` 与 `}` 结束绑定模式，在 ambient 上下文中同样检查。
      if next == TokenKind::RParen && self.state.context.contains(Context::AMBIENT) {
        return Ok(());
      }
      return Err(self.error(ParseErrorKind::RestElementTrailingComma));
    }
    Err(self.rest_not_last(rest))
  }

  #[cold]
  fn rest_not_last(&self, rest: NodeId) -> Failed {
    self.fail(ParseError {
      offset: self.ast.span(rest).start,
      kind: ParseErrorKind::RestElementNotLast,
    })
  }

  /// `...` BindingIdentifier 或 BindingPattern：当前 token 是 `...`。剩余元素不能带默认值。
  /// `object` 为真时位于对象模式中，只能是 BindingIdentifier（§14.3.3 BindingRestProperty）。
  pub(super) fn binding_rest_element(&mut self, object: bool) -> Result<NodeId, Failed> {
    let start = self.expect(TokenKind::DotDotDot)?.start;
    let argument = if object {
      self.identifier(NameRole::Binding)?
    } else {
      self.binding_target()?
    };
    if self.state.current_token.kind == TokenKind::Equal {
      return Err(self.error(ParseErrorKind::RestElementInitializer));
    }
    Ok(self.finish(start, NodeData::RestElement { argument }))
  }

  /// ES2026 §14.3.3 ArrayBindingPattern；parser.go 的 `parseArrayBindingPattern`。
  fn array_binding_pattern(&mut self) -> Result<NodeId, Failed> {
    self.with_nesting_depth(|parser| {
      let start = parser.expect(TokenKind::LBracket)?.start;
      let top = parser.scratch.list.len();
      while parser.state.current_token.kind != TokenKind::RBracket {
        let element = match parser.state.current_token.kind {
          TokenKind::Comma => {
            let hole = parser.elision();
            parser.scratch.list.push(hole);
            parser.advance()?;
            continue;
          }
          TokenKind::DotDotDot => {
            let rest = parser.binding_rest_element(false)?;
            parser.check_rest_is_last(rest)?;
            rest
          }
          _ => parser.binding_element()?,
        };
        parser.scratch.list.push(element);
        if parser.state.current_token.kind != TokenKind::Comma {
          break;
        }
        parser.advance()?;
      }
      parser.expect_after_expression(TokenKind::RBracket)?;
      let elements = parser.flush_list(top);
      Ok(parser.finish(start, NodeData::ArrayPattern { elements }))
    })
  }

  /// ES2026 §14.3.3 ObjectBindingPattern；parser.go 的 `parseObjectBindingPattern` 与
  /// `parseObjectBindingElement`。
  ///
  /// 属性名之后没有 `:` 时是 SingleNameBinding：属性名必须是 BindingIdentifier，按绑定名校验
  /// （`{ if }`、严格模式的 `{ eval }` 是语法错误）。
  fn object_binding_pattern(&mut self) -> Result<NodeId, Failed> {
    self.with_nesting_depth(|parser| {
      let start = parser.expect(TokenKind::LBrace)?.start;
      let top = parser.scratch.list.len();
      while parser.state.current_token.kind != TokenKind::RBrace {
        let property = if parser.state.current_token.kind == TokenKind::DotDotDot {
          let rest = parser.binding_rest_element(true)?;
          parser.check_rest_is_last(rest)?;
          rest
        } else {
          parser.binding_property()?
        };
        parser.scratch.list.push(property);
        if parser.state.current_token.kind != TokenKind::Comma {
          break;
        }
        parser.advance()?;
      }
      parser.expect_after_expression(TokenKind::RBrace)?;
      let properties = parser.flush_list(top);
      Ok(parser.finish(start, NodeData::ObjectPattern { properties }))
    })
  }

  /// 对象绑定模式中的一项 BindingProperty。
  fn binding_property(&mut self) -> Result<NodeId, Failed> {
    let start = self.state.current_token.span.start;
    let (key, computed) = self.property_key()?;
    if !computed
      && self.state.current_token.kind != TokenKind::Colon
      && let NodeData::Identifier { text } = self.ast.data(key)
    {
      let name = self.ast.text(text);
      let is_await = name == "await";
      validate_name(name, NameRole::Binding, self.state.context)
        .map_err(|kind| self.error_at(key, kind))?;
      if is_await {
        self.record_await_role(NameRole::Binding, start);
      }
      let value = self.binding_initializer(start, key)?;
      return Ok(self.finish(
        start,
        NodeData::Property {
          key,
          value,
          kind: PropertyKind::Shorthand,
          computed,
        },
      ));
    }
    self.expect(TokenKind::Colon)?;
    let value = self.binding_element()?;
    Ok(self.finish(
      start,
      NodeData::Property {
        key,
        value,
        kind: PropertyKind::Init,
        computed,
      },
    ))
  }

  /// 节点 `id` 之后的第一个 token 是否为 `,`。只在把展开改写为剩余元素时调用：字面量中
  /// `[...a,]` 合法，模式中 `[...a,] = b` 不合法，这个逗号不留在 AST 里，需要回看源码。
  fn comma_follows(&self, id: NodeId) -> Result<Option<u32>, Failed> {
    let end = self.ast.span(id).end as usize;
    let token = self
      .lexer
      .at_offset(end)
      .next()
      .map_err(|error| self.fail(error))?;
    Ok((token.kind == TokenKind::Comma).then_some(token.span.start))
  }

  /// 把数组或对象字面量 `id` 原地改写为赋值模式（ES2026 §13.15.5.1：LeftHandSideExpression
  /// 是 ObjectLiteral 或 ArrayLiteral 时必须覆盖 AssignmentPattern）。调用方已确认 `id` 是
  /// ArrayExpression 或 ObjectExpression。
  ///
  /// JavaScript 按 §13.15.5.1 检查每个目标：不是字面量时 AssignmentTargetType 必须是 simple
  /// （所以非严格代码中的调用也不行），剩余元素必须是最后一项、不能带默认值，对象的剩余元素
  /// 不能是字面量。
  ///
  /// TypeScript 只保留 tsc 的语法诊断：剩余元素后的尾逗号（`checkGrammarForDisallowedTrailingComma`
  /// 的 TS1013）与对象剩余元素中的模式（`checkGrammarObjectLiteralExpression` 的 TS2501）。
  /// 其余由 checker.go 的 `checkArrayLiteralDestructuringElementAssignment`、
  /// `checkObjectLiteralDestructuringPropertyAssignment` 与 `checkReferenceAssignment` 用普通
  /// 诊断报告（TS2462、TS1186、TS2364、TS1136 等），不属于语法诊断，这些目标保持表达式节点。
  pub(super) fn rewrite_assignment_pattern(&mut self, id: NodeId) -> Result<(), Failed> {
    match self.ast.data(id) {
      NodeData::ArrayExpression { elements } => {
        self.ast.set_data(id, NodeData::ArrayPattern { elements });
        let len = elements.len as usize;
        for i in 0..len {
          let element = self.child(elements, i);
          match self.ast.data(element) {
            NodeData::Elision => {}
            NodeData::SpreadElement { argument } => {
              self.check_spread_as_rest(element, i + 1 == len)?;
              if !self.is_ts()
                && let NodeData::AssignmentExpression { left, .. } = self.ast.data(argument)
              {
                return Err(self.rest_initializer(left));
              }
              self.rewrite_assignment_element(argument)?;
              self
                .ast
                .set_data(element, NodeData::RestElement { argument });
            }
            _ => self.rewrite_assignment_element(element)?,
          }
        }
      }
      NodeData::ObjectExpression { properties } => {
        self
          .ast
          .set_data(id, NodeData::ObjectPattern { properties });
        let len = properties.len as usize;
        for i in 0..len {
          let property = self.child(properties, i);
          match self.ast.data(property) {
            NodeData::SpreadElement { argument } => {
              self.check_spread_as_rest(property, i + 1 == len)?;
              let mut target = argument;
              while let NodeData::ParenthesizedExpression { expression } = self.ast.data(target) {
                target = expression;
              }
              if matches!(
                self.ast.data(target),
                NodeData::ArrayExpression { .. } | NodeData::ObjectExpression { .. }
              ) {
                return Err(self.error_at(argument, ParseErrorKind::ObjectRestPattern));
              }
              self.rewrite_simple_assignment_target(argument)?;
              self
                .ast
                .set_data(property, NodeData::RestElement { argument });
            }
            NodeData::Property {
              key, value, kind, ..
            } => match kind {
              PropertyKind::Init => self.rewrite_assignment_element(value)?,
              // ES2026 §13.15.5.1 AssignmentProperty : IdentifierReference Initializer?
              PropertyKind::Shorthand => {
                self.rewrite_simple_assignment_target(key)?;
                if let NodeData::AssignmentExpression { left, right, .. } = self.ast.data(value) {
                  self
                    .ast
                    .set_data(value, NodeData::AssignmentPattern { left, right });
                }
              }
              PropertyKind::Method | PropertyKind::Get | PropertyKind::Set => {
                if !self.is_ts() {
                  return Err(self.error_at(property, ParseErrorKind::InvalidDestructuringTarget));
                }
              }
            },
            other => unreachable!("object literal member {other:?}"),
          }
        }
      }
      other => unreachable!("expected an array or object literal, got {other:?}"),
    }
    Ok(())
  }

  /// 展开 `spread` 改写为剩余元素前的检查：JavaScript 中必须是最后一项（TypeScript 的 TS2462
  /// 是 checker 的普通诊断）；两种模式都不能有尾逗号。
  fn check_spread_as_rest(&self, spread: NodeId, last: bool) -> Result<(), Failed> {
    if !last {
      return if self.is_ts() {
        Ok(())
      } else {
        Err(self.rest_not_last(spread))
      };
    }
    match self.comma_follows(spread)? {
      Some(offset) => Err(self.fail(ParseError {
        offset,
        kind: ParseErrorKind::RestElementTrailingComma,
      })),
      None => Ok(()),
    }
  }

  /// 剩余元素带默认值：位置是 `=`，即 `left` 之后的 token。
  #[cold]
  fn rest_initializer(&self, left: NodeId) -> Failed {
    let offset = self
      .lexer
      .at_offset(self.ast.span(left).end as usize)
      .next()
      .map_or(self.ast.span(left).end, |token| token.span.start);
    self.fail(ParseError {
      offset,
      kind: ParseErrorKind::RestElementInitializer,
    })
  }

  /// `range` 的第 `i` 个子节点。
  #[inline]
  fn child(&self, range: NodeRange, i: usize) -> NodeId {
    self.ast.children(range)[i]
  }

  /// AssignmentElement：DestructuringAssignmentTarget 和可选的默认值。带默认值的项在解析时是
  /// `=` 赋值表达式，它的左侧已在 [`Self::assignment`] 中校验或改写，这里改作 AssignmentPattern，
  /// 并补上解构目标比普通赋值更严的要求（不接受 web-compat 的调用）。
  fn rewrite_assignment_element(&mut self, element: NodeId) -> Result<(), Failed> {
    match self.ast.data(element) {
      NodeData::AssignmentExpression {
        operator: AssignmentOp::Assign,
        left,
        right,
      } => {
        if !matches!(
          self.ast.data(left),
          NodeData::ArrayPattern { .. } | NodeData::ObjectPattern { .. }
        ) {
          self.rewrite_simple_assignment_target(left)?;
        }
        self
          .ast
          .set_data(element, NodeData::AssignmentPattern { left, right });
        Ok(())
      }
      NodeData::ArrayExpression { .. } | NodeData::ObjectExpression { .. } => {
        self.rewrite_assignment_pattern(element)
      }
      _ => self.rewrite_simple_assignment_target(element),
    }
  }

  /// 不是字面量的 DestructuringAssignmentTarget：JavaScript 中 AssignmentTargetType 必须是
  /// simple（ES2026 §13.15.5.1）。TypeScript 不检查，见 [`Self::rewrite_assignment_pattern`]，只记下
  /// 作目标的 `object.#name`（见 `Parser::record_private_write`）。
  fn rewrite_simple_assignment_target(&mut self, target: NodeId) -> Result<(), Failed> {
    if self.is_ts() {
      self.record_private_write(target);
      return Ok(());
    }
    match self.assignment_target_type(target) {
      super::expression::AssignmentTargetType::Simple => Ok(()),
      super::expression::AssignmentTargetType::RestrictedIdentifier(id) => {
        Err(self.error_at(id, ParseErrorKind::RestrictedAssignmentIdentifier))
      }
      _ => Err(self.error_at(target, ParseErrorKind::InvalidDestructuringTarget)),
    }
  }

  /// 把箭头函数 cover 中的一项改写为参数（ES2026 §15.3.1、§15.9.1：cover 必须覆盖
  /// ArrowFormalParameters）：标识符、绑定模式、带默认值的参数，或最后的剩余参数。名称按
  /// `context`（箭头参数的上下文）重新校验。`last` 表示这是最后一项。
  pub(super) fn rewrite_arrow_parameter(
    &mut self,
    item: NodeId,
    context: Context,
    last: bool,
  ) -> Result<(), Failed> {
    match self.ast.data(item) {
      // `async (…)` 的实参中的展开
      NodeData::SpreadElement { argument } => {
        if !last {
          return Err(self.rest_not_last(item));
        }
        if let Some(offset) = self.comma_follows(item)? {
          return Err(self.fail(ParseError {
            offset,
            kind: ParseErrorKind::RestElementTrailingComma,
          }));
        }
        self.rewrite_binding_rest(item, argument, context)
      }
      // `( … , ...rest )`：cover 中已按绑定模式解析
      NodeData::RestElement { argument } => self.rewrite_binding_target(argument, context),
      // TypeScript 中带修饰符的参数：cover 中已按参数解析，不会是剩余参数
      NodeData::ModifiedParameter { parameter, .. } => {
        self.rewrite_binding_element(parameter, context)
      }
      _ => self.rewrite_binding_element(item, context),
    }
  }

  /// 剩余元素 `rest`（展开或已改写的剩余元素）的参数 `argument` 改写为绑定目标。
  fn rewrite_binding_rest(
    &mut self,
    rest: NodeId,
    argument: NodeId,
    context: Context,
  ) -> Result<(), Failed> {
    if let NodeData::AssignmentExpression { left, .. } | NodeData::AssignmentPattern { left, .. } =
      self.ast.data(argument)
    {
      return Err(self.rest_initializer(left));
    }
    self.rewrite_binding_target(argument, context)?;
    self.ast.set_data(rest, NodeData::RestElement { argument });
    Ok(())
  }

  /// BindingElement：绑定目标和可选的默认值。
  fn rewrite_binding_element(&mut self, element: NodeId, context: Context) -> Result<(), Failed> {
    match self.ast.data(element) {
      NodeData::AssignmentExpression {
        operator: AssignmentOp::Assign,
        left,
        right,
      } => {
        self.rewrite_binding_target(left, context)?;
        self
          .ast
          .set_data(element, NodeData::AssignmentPattern { left, right });
        Ok(())
      }
      NodeData::AssignmentPattern { left, .. } => self.rewrite_binding_target(left, context),
      _ => self.rewrite_binding_target(element, context),
    }
  }

  /// BindingIdentifier 或 BindingPattern。字面量与已改写的赋值模式（`([a] = b) => 1` 的左侧）
  /// 都按绑定模式重新检查：其中只能是名称、嵌套模式和默认值。
  ///
  /// 箭头函数 cover 中带类型注解的参数已由 `annotated_cover_parameter` 包成 AnnotatedBinding，
  /// 只出现在参数的最外层。
  pub(super) fn rewrite_binding_target(
    &mut self,
    target: NodeId,
    context: Context,
  ) -> Result<(), Failed> {
    match self.ast.data(target) {
      NodeData::AnnotatedBinding { binding, .. } => match self.ast.data(binding) {
        NodeData::ThisExpression => Ok(()),
        _ => self.rewrite_binding_target(binding, context),
      },
      NodeData::Identifier { text } => {
        validate_name(self.ast.text(text), NameRole::Binding, context)
          .map_err(|kind| self.error_at(target, kind))
      }
      NodeData::ArrayExpression { elements } | NodeData::ArrayPattern { elements } => {
        self
          .ast
          .set_data(target, NodeData::ArrayPattern { elements });
        let len = elements.len as usize;
        for i in 0..len {
          let element = self.child(elements, i);
          match self.ast.data(element) {
            NodeData::Elision => {}
            NodeData::SpreadElement { argument } | NodeData::RestElement { argument } => {
              if i + 1 != len {
                return Err(self.rest_not_last(element));
              }
              if matches!(self.ast.data(element), NodeData::SpreadElement { .. })
                && let Some(offset) = self.comma_follows(element)?
              {
                return Err(self.fail(ParseError {
                  offset,
                  kind: ParseErrorKind::RestElementTrailingComma,
                }));
              }
              self.rewrite_binding_rest(element, argument, context)?;
            }
            _ => self.rewrite_binding_element(element, context)?,
          }
        }
        Ok(())
      }
      NodeData::ObjectExpression { properties } | NodeData::ObjectPattern { properties } => {
        self
          .ast
          .set_data(target, NodeData::ObjectPattern { properties });
        let len = properties.len as usize;
        for i in 0..len {
          let property = self.child(properties, i);
          match self.ast.data(property) {
            NodeData::SpreadElement { argument } | NodeData::RestElement { argument } => {
              if i + 1 != len {
                return Err(self.rest_not_last(property));
              }
              if matches!(self.ast.data(property), NodeData::SpreadElement { .. })
                && let Some(offset) = self.comma_follows(property)?
              {
                return Err(self.fail(ParseError {
                  offset,
                  kind: ParseErrorKind::RestElementTrailingComma,
                }));
              }
              // BindingRestProperty : `...` BindingIdentifier
              if !matches!(self.ast.data(argument), NodeData::Identifier { .. }) {
                return Err(self.error_at(argument, ParseErrorKind::InvalidArrowParameter));
              }
              self.rewrite_binding_rest(property, argument, context)?;
            }
            NodeData::Property {
              key, value, kind, ..
            } => match kind {
              PropertyKind::Init => self.rewrite_binding_element(value, context)?,
              PropertyKind::Shorthand => {
                self.rewrite_binding_target(key, context)?;
                if let NodeData::AssignmentExpression { left, right, .. } = self.ast.data(value) {
                  self
                    .ast
                    .set_data(value, NodeData::AssignmentPattern { left, right });
                }
              }
              PropertyKind::Method | PropertyKind::Get | PropertyKind::Set => {
                return Err(self.error_at(property, ParseErrorKind::InvalidArrowParameter));
              }
            },
            other => unreachable!("object member {other:?}"),
          }
        }
        Ok(())
      }
      _ => Err(self.error_at(target, ParseErrorKind::InvalidArrowParameter)),
    }
  }

  /// 把绑定目标 `target`（标识符、绑定模式、AssignmentPattern 或 RestElement）绑定的各个
  /// Identifier 按源码顺序压入 `scratch.list`（ES2026 §8.2.1 BoundNames）。
  ///
  /// 递归深度不超过模式的嵌套层数，而模式的每一层都计入了
  /// [`ParseOptions::max_nesting_depth`](crate::ParseOptions::max_nesting_depth)。
  pub(super) fn push_bound_names(&mut self, target: NodeId) {
    match self.ast.data(target) {
      NodeData::Identifier { .. } => self.scratch.list.push(target),
      NodeData::ArrayPattern { elements: items }
      | NodeData::ObjectPattern { properties: items } => {
        for i in 0..items.len as usize {
          let item = self.child(items, i);
          self.push_bound_names(item);
        }
      }
      NodeData::Property { value, .. } => self.push_bound_names(value),
      NodeData::AssignmentPattern { left, .. } => self.push_bound_names(left),
      NodeData::RestElement { argument } => self.push_bound_names(argument),
      NodeData::AnnotatedBinding { binding, .. } => self.push_bound_names(binding),
      _ => {}
    }
  }
}
