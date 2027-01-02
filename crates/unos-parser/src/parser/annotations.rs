//! TypeScript 的类型注解：变量、参数、返回值、类字段与 catch 参数。
//!
//! 对应 TypeScript main `tsc/internal/parser/parser.go` 的 `parseVariableDeclarationWorker`、
//! `parseParameterEx`、`parseReturnType`、`parsePropertyDeclaration`，以及
//! `tsc/internal/checker/grammarchecks.go` 中对它们的检查。带注解或标记的绑定包成
//! [`NodeData::AnnotatedBinding`]，没有时原样返回；这里的函数只在 TypeScript 模式中调用。

use super::{Context, Failed, ParseError, ParseErrorKind, Parser, TokenKind};
use crate::ast::{
  BindingFlags, ClassElementFlags, FunctionFlags, FunctionSignature, NodeData, NodeId, NodeRange,
  VariableKind,
};

impl<const CHECK: bool, const TOKENS: bool> Parser<'_, '_, CHECK, TOKENS> {
  /// 可选的 `: T`（parser.go `parseTypeAnnotation`）。
  #[inline]
  pub(super) fn type_annotation(&mut self) -> Result<Option<NodeId>, Failed> {
    if self.state.current_token.kind != TokenKind::Colon {
      return Ok(None);
    }
    self.advance()?;
    self.ts_type().map(Some)
  }

  /// 把 `binding` 连同可选的类型注解包成 AnnotatedBinding；没有注解也没有标记时原样返回。
  fn annotated_binding(
    &mut self,
    start: u32,
    binding: NodeId,
    flags: BindingFlags,
  ) -> Result<NodeId, Failed> {
    let ty = self.type_annotation()?;
    if ty.is_none() && flags == BindingFlags::NONE {
      return Ok(binding);
    }
    Ok(self.finish(start, NodeData::AnnotatedBinding { binding, ty, flags }))
  }

  /// 当前 token 是确定赋值断言的 `!`：必须有类型注解，不能有初始值，`allowed` 为假的位置不能出现。
  /// 三种错误都在 `!` 处报告。
  fn definite_binding(
    &mut self,
    start: u32,
    binding: NodeId,
    allowed: bool,
  ) -> Result<NodeId, Failed> {
    let offset = self.state.current_token.span.start;
    self.advance()?;
    let annotated = self.annotated_binding(start, binding, BindingFlags::DEFINITE)?;
    let typed = matches!(
      self.ast.data(annotated),
      NodeData::AnnotatedBinding { ty: Some(_), .. }
    );
    if !allowed || !typed || self.state.current_token.kind == TokenKind::Equal {
      self.report(ParseError {
        offset,
        kind: ParseErrorKind::InvalidDefiniteAssignment,
      })?;
    }
    Ok(annotated)
  }

  /// 同一行的 `!`。
  fn at_definite_mark(&self) -> bool {
    let token = self.state.current_token;
    token.kind == TokenKind::Bang && !token.line_break_before
  }

  /// 声明符中绑定之后的 `!` 与类型注解。`plain` 表示 `for` 头部之外的标识符：可以有 `!`（其他位置的
  /// `!` 留给调用方报多余的 token），`const` 声明的类型还可以是 `unique symbol`（grammarchecks.go
  /// `checkGrammarTypeOperatorNode`）。
  #[inline]
  pub(super) fn annotated_variable(
    &mut self,
    start: u32,
    binding: NodeId,
    kind: VariableKind,
    plain: bool,
  ) -> Result<NodeId, Failed> {
    if self.state.current_token.kind == TokenKind::Colon {
      let annotated = self.annotated_binding(start, binding, BindingFlags::NONE)?;
      // 在初始值之前确认：初始值中可以有另一处位置不当的 `unique symbol`。
      if self.state.unique_symbol_offset != u32::MAX && plain && kind == VariableKind::Const {
        self.allow_unique_symbol_annotation(annotated);
      }
      return Ok(annotated);
    }
    if plain && self.at_definite_mark() {
      return self.definite_binding(start, binding, true);
    }
    Ok(binding)
  }

  /// 类字段名之后的 `?`、`!` 与类型注解。`start` 是字段名的起点，计算属性名从 `[` 算起。
  ///
  /// `!` 不能用于 static、`abstract`、`declare` 字段与 ambient class（grammarchecks.go
  /// `checkGrammarProperty` 的 TS1255）；`static readonly` 字段的类型可以是 `unique symbol`。
  ///
  /// `declare` 字段的类型在 ambient 上下文中（parser.go `parseClassElement`）。类型不沿用外层
  /// generator 的 `[Yield]`（`parseType` 清除 `NodeFlagsTypeExcludesFlags`）。
  #[inline]
  pub(super) fn annotated_field_name(
    &mut self,
    start: u32,
    key: NodeId,
    element: ClassElementFlags,
  ) -> Result<NodeId, Failed> {
    if !matches!(
      self.state.current_token.kind,
      TokenKind::Question | TokenKind::Bang | TokenKind::Colon
    ) {
      return Ok(key);
    }
    // 类成员中的类型不在模块顶层，见 `Context::await_reserved_in_type`。
    let mut context = self
      .state
      .context
      .without(Context::AWAIT.with(Context::YIELD))
      .with(Context::INNER_CONTAINER);
    if element.contains(ClassElementFlags::DECLARE) {
      context = context.with(Context::AMBIENT);
    }
    self.with_context(context, |parser| {
      if parser.at_definite_mark() {
        let allowed = !element.is_static()
          && !element.contains(ClassElementFlags::ABSTRACT)
          && !element.contains(ClassElementFlags::DECLARE)
          && !parser.state.context.contains(Context::AMBIENT);
        return parser.definite_binding(start, key, allowed);
      }
      let flags = parser.optional_mark()?;
      let annotated = parser.annotated_binding(start, key, flags)?;
      if parser.state.unique_symbol_offset != u32::MAX
        && element.contains(ClassElementFlags::STATIC.with(ClassElementFlags::READONLY))
      {
        parser.allow_unique_symbol_annotation(annotated);
      }
      Ok(annotated)
    })
  }

  /// 可选的 `?`，有时消费它。
  fn optional_mark(&mut self) -> Result<BindingFlags, Failed> {
    if self.state.current_token.kind != TokenKind::Question {
      return Ok(BindingFlags::NONE);
    }
    self.advance()?;
    Ok(BindingFlags::OPTIONAL)
  }

  /// catch 参数的类型注解。只拒绝从语法上就能确定不是 `any`、`unknown` 的类型，见
  /// [`ParseErrorKind::CatchTypeAnnotation`]。
  pub(super) fn annotated_catch_parameter(
    &mut self,
    start: u32,
    binding: NodeId,
  ) -> Result<NodeId, Failed> {
    use crate::ast::KeywordTypeKind::{Any, Unknown};
    let param = self.annotated_binding(start, binding, BindingFlags::NONE)?;
    if let NodeData::AnnotatedBinding { ty: Some(ty), .. } = self.ast.data(param) {
      let invalid = match self.ast.data(ty) {
        NodeData::KeywordType { kind } => !matches!(kind, Any | Unknown),
        NodeData::LiteralType { .. }
        | NodeData::ArrayType { .. }
        | NodeData::TupleType { .. }
        | NodeData::ThisType => true,
        _ => false,
      };
      if invalid {
        self.report_at(ty, ParseErrorKind::CatchTypeAnnotation)?;
      }
    }
    Ok(param)
  }

  /// 剩余参数 `...a`，TypeScript 中可以带类型注解。当前 token 是 `...`，两种语言都调用。
  ///
  /// 剩余参数不能可选（TS1047），也不能有默认值。
  pub(super) fn rest_parameter(&mut self) -> Result<NodeId, Failed> {
    let start = self.expect(TokenKind::DotDotDot)?.start;
    let argument_start = self.state.current_token.span.start;
    let mut argument = self.binding_target()?;
    if self.is_ts() {
      if self.state.current_token.kind == TokenKind::Question {
        self.report_here(ParseErrorKind::OptionalRestElement)?;
        self.advance()?;
      }
      argument = self.annotated_binding(argument_start, argument, BindingFlags::NONE)?;
    }
    if self.state.current_token.kind == TokenKind::Equal {
      self.report_here(ParseErrorKind::RestElementInitializer)?;
      argument = self.binding_initializer(argument_start, argument)?;
    }
    Ok(self.finish(start, NodeData::RestElement { argument }))
  }

  /// 剩余参数之外的一个 TypeScript 参数（parser.go `parseParameterEx`）。
  ///
  /// `this` 参数可以有类型注解，不能可选或带默认值；它是否是首个参数、能否用于 constructor 由
  /// checker.go `checkParameter` 以普通诊断报告，接受。
  #[cfg_attr(not(debug_assertions), inline(always))]
  pub(super) fn typescript_parameter(&mut self) -> Result<NodeId, Failed> {
    if self.at_modified_parameter() {
      return self.modified_parameter();
    }
    self.unmodified_parameter()
  }

  /// 装饰器与修饰符之后的 TypeScript 参数。
  #[cfg_attr(not(debug_assertions), inline(always))]
  pub(super) fn unmodified_parameter(&mut self) -> Result<NodeId, Failed> {
    let start = self.state.current_token.span.start;
    if self.state.current_token.kind == TokenKind::This {
      let span = self.expect(TokenKind::This)?;
      let this = self.ast.add_node(NodeData::ThisExpression, span);
      return self.annotated_binding(start, this, BindingFlags::NONE);
    }
    let binding = self.binding_target()?;
    self.annotated_parameter(start, binding)
  }

  /// 参数的绑定目标 `binding` 之后的 `?`、类型注解与默认值。
  #[cfg_attr(not(debug_assertions), inline(always))]
  pub(super) fn annotated_parameter(
    &mut self,
    start: u32,
    mut binding: NodeId,
  ) -> Result<NodeId, Failed> {
    if matches!(
      self.state.current_token.kind,
      TokenKind::Question | TokenKind::Colon
    ) {
      let flags = self.optional_mark()?;
      binding = self.annotated_binding(start, binding, flags)?;
      if flags.is_optional() && self.state.current_token.kind == TokenKind::Equal {
        self.report_at(binding, ParseErrorKind::OptionalParameterInitializer)?;
      }
    }
    if self.state.current_token.kind == TokenKind::Equal
      && self
        .state
        .context
        .only(Context::AMBIENT.with(Context::ARROW_PARAMETERS))
        == Context::AMBIENT
    {
      let context = self.state.context.with(Context::UNCHECKED_INITIALIZER);
      return self.with_context(context, |parser| parser.binding_initializer(start, binding));
    }
    self.binding_initializer(start, binding)
  }

  /// 箭头函数 cover 中的一项 `item` 已确定是参数：读取其后的类型注解与默认值，当前 token 是 `:`，或
  /// `flags` 含 `?` 时是 `?` 之后的 token。
  ///
  /// `item` 是标识符、`this` 或数组、对象字面量，字面量在这里改写为绑定模式。名称的上下文由
  /// `=>` 处的 [`Self::rewrite_arrow_parameter`] 重新校验。
  #[cold]
  pub(super) fn annotated_cover_parameter(
    &mut self,
    item: NodeId,
    flags: BindingFlags,
  ) -> Result<NodeId, Failed> {
    let start = self.ast.span(item).start;
    let this = matches!(self.ast.data(item), NodeData::ThisExpression);
    if !this {
      self.rewrite_binding_target(item, self.state.context)?;
      self.resolve_cover_errors(start);
    }
    let context = self.state.context.with(Context::INNER_CONTAINER);
    let binding = self.with_context(context, |parser| {
      parser.annotated_binding(start, item, flags)
    })?;
    if this {
      return Ok(binding);
    }
    if flags.is_optional() && self.state.current_token.kind == TokenKind::Equal {
      self.report_at(binding, ParseErrorKind::OptionalParameterInitializer)?;
    }
    // 之前各项留下的 cover 记录与默认值无关。
    let outer = self.take_cover_error();
    let parameter = self.binding_initializer(start, binding)?;
    self.merge_cover_error(outer);
    Ok(parameter)
  }

  /// 参数列表 `scratch.list[top..]` 中，可选参数之后不能有必选参数（grammarchecks.go
  /// `checkGrammarParameterList` 的 TS1016）。带默认值的参数与剩余参数不算必选。
  pub(super) fn check_optional_parameters(&self, top: usize) -> Result<(), Failed> {
    if self.scratch.list.len() < top + 2 {
      return Ok(());
    }
    let mut seen_optional = false;
    for &parameter in &self.scratch.list[top..] {
      match self.ast.data(self.ast.unmodified(parameter)) {
        NodeData::AnnotatedBinding { flags, .. } if flags.is_optional() => seen_optional = true,
        // 箭头函数 cover 中尚未改写的 `a = 1` 与 `...a` 同样不算必选
        NodeData::AssignmentPattern { .. }
        | NodeData::AssignmentExpression { .. }
        | NodeData::RestElement { .. }
        | NodeData::SpreadElement { .. } => {}
        _ if seen_optional => {
          self.report_at(parameter, ParseErrorKind::RequiredElementAfterOptional)?;
        }
        _ => {}
      }
    }
    Ok(())
  }

  /// 参数列表之后可选的返回类型 `: T`（parser.go `parseReturnType`）；`:` 之前可以换行。
  pub(super) fn return_type(&mut self) -> Result<Option<NodeId>, Failed> {
    if self.state.current_token.kind != TokenKind::Colon {
      return Ok(None);
    }
    self.advance()?;
    self.type_or_predicate().map(Some)
  }

  /// 把参数列表 `scratch.list[top..]` 连同类型参数与返回类型写入 extras，截断回 `top`。返回参数列表与
  /// 签名位，布局见 `Ast::function_signature`。两者都没有时与 `flush_list` 相同，强制内联这一分支。
  #[cfg_attr(not(debug_assertions), inline(always))]
  pub(super) fn flush_parameters(
    &mut self,
    top: usize,
    type_parameters: Option<NodeId>,
    return_type: Option<NodeId>,
  ) -> (NodeRange, FunctionFlags) {
    if type_parameters.is_none() && return_type.is_none() {
      return (self.flush_list(top), FunctionFlags::NONE);
    }
    self.flush_signed_parameters(
      top,
      FunctionSignature {
        type_parameters,
        return_type,
      },
    )
  }

  #[cold]
  fn flush_signed_parameters(
    &mut self,
    top: usize,
    signature: FunctionSignature,
  ) -> (NodeRange, FunctionFlags) {
    let list = self
      .ast
      .add_function_parameters(signature, &self.scratch.list[top..]);
    self.scratch.list.truncate(top);
    list
  }
}
