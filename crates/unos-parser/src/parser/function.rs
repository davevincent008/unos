use super::identifier::validate_strict_binding;
use super::names::first_duplicate_identifier;
use super::type_parameters::TypeParameterOwner;
use super::{
  BodyKind, Context, Failed, NameRole, ParseError, ParseErrorKind, Parser, SourceType, TokenKind,
  is_name_token, validate_name,
};
use crate::ast::{FunctionFlags, NodeData, NodeId, NodeRange};
use crate::parser::identifier::Contextual;

/// 函数体之前、函数代码中的名称：函数名与参数列表（ES2026 §11.2 Function code 把函数声明与
/// 函数表达式的 BindingIdentifier 也算在内）。函数体以严格模式指令开头时，它们要按严格规则
/// 追溯校验，见 [`Parser::check_strict_function_head`]。
#[derive(Clone, Copy, Debug)]
pub(super) struct FunctionHead {
  /// 函数声明或函数表达式的名称；方法、箭头函数与匿名函数表达式没有。
  pub(super) name: Option<NodeId>,
  pub(super) parameters: NodeRange,
}

/// 方法的形式，决定参数个数的限制（见 [`Parser::method_function`]）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MethodShape {
  /// 普通方法，包括 async、generator 方法与 constructor。
  Method,
  /// getter：没有参数。
  Getter,
  /// setter：恰好一个非剩余参数（PropertySetParameterList）。
  Setter,
}

impl<const CHECK: bool, const TOKENS: bool> Parser<'_, '_, CHECK, TOKENS> {
  /// 方法、getter 或 setter 的 `( 参数 ) { 函数体 }`，当前 token 应为 `(`，TypeScript 中也可以是
  /// 类型参数的 `<`（ES2026 §15.4 MethodDefinition、§15.8 AsyncMethod）。返回没有名称的
  /// FunctionExpression，Span 从 `(` 或 `<` 开始。对象字面量与 class 共用。
  ///
  /// 方法的参数是 UniqueFormalParameters，不论严格性都不能重名。getter 没有参数，setter 恰好
  /// 一个非剩余参数（PropertySetParameterList）；tsc 由 grammarchecks.go 的 `checkGrammarAccessor`
  /// 报 TS1054、TS1049、TS1053。`declaration` 为真时（TypeScript class 的成员）可以没有方法体，见
  /// [`Self::parameters_and_body`]。`extra` 是方法内另外设置的位：派生类的 constructor 可以调用
  /// `super(…)`（[`Context::SUPER_CALL`]），TypeScript 的 class 声明中参数可以有装饰器
  /// （[`Context::PARAMETER_DECORATORS`]）。
  pub(super) fn method_function(
    &mut self,
    flags: FunctionFlags,
    shape: MethodShape,
    declaration: bool,
    extra: Context,
  ) -> Result<NodeId, Failed> {
    let token = self.state.current_token;
    let function_start = token.span.start;
    if token.kind != TokenKind::LParen && !(token.kind == TokenKind::Less && self.is_ts()) {
      return Err(self.unexpected_after_expression(TokenKind::LParen));
    }
    // 方法中可以使用 `super.x`；只有派生类的 constructor 可以调用 `super(…)`（ES2026 §15.7.1
    // HasDirectSuper、§13.2.5.1）。
    let inherited = Context::NEW_TARGET
      .with(Context::SUPER_PROPERTY)
      .with(extra);
    let (parameters, body, signature) = self.function_context(flags, inherited, |parser| {
      parser.parameters_and_body(None, declaration, true)
    })?;
    if self.state.await_type_name {
      self.check_type_parameter_names(parameters, signature)?;
    }
    if shape != MethodShape::Method {
      self.check_no_type_parameters(parameters, signature)?;
      if !self.accessor_parameters_are_valid(shape, parameters) {
        self.report(ParseError {
          offset: function_start,
          kind: ParseErrorKind::InvalidAccessorParameters,
        })?;
      }
      if shape == MethodShape::Setter {
        self.check_no_return_type(parameters, signature)?;
      }
    }
    let flags = flags.with(signature);
    Ok(self.finish(
      function_start,
      NodeData::FunctionExpression {
        name: None,
        parameters,
        body,
        flags,
      },
    ))
  }

  /// getter、setter 的参数个数与形式，见 [`Self::method_function`]。TypeScript 的规则在
  /// grammarchecks.go `checkGrammarAccessor` 与 `doesAccessorHaveCorrectParameterCount`：首个参数是
  /// `this` 时不计入个数；setter 的参数不能可选（TS1051）、不能有默认值（TS1052）。
  #[inline(always)]
  pub(super) fn accessor_parameters_are_valid(
    &self,
    shape: MethodShape,
    parameters: NodeRange,
  ) -> bool {
    let expected = usize::from(shape == MethodShape::Setter);
    let mut parameters = self.ast.children(parameters);
    if let [first, rest @ ..] = parameters
      && rest.len() == expected
      && matches!(
        self.ast.data(self.ast.unannotated(*first)),
        NodeData::ThisExpression
      )
    {
      parameters = rest;
    }
    if parameters.len() != expected {
      return false;
    }
    parameters
      .iter()
      .all(|&id| match self.ast.data(self.ast.unmodified(id)) {
        NodeData::RestElement { .. } => false,
        NodeData::AssignmentPattern { .. } => !self.is_ts(),
        NodeData::AnnotatedBinding { flags, .. } => !flags.is_optional(),
        _ => true,
      })
  }

  /// constructor 与访问器不能有类型参数（[`ParseErrorKind::TypeParametersNotAllowed`]）。
  pub(super) fn check_no_type_parameters(
    &self,
    parameters: NodeRange,
    flags: FunctionFlags,
  ) -> Result<(), Failed> {
    match self.ast.signature_before(parameters, flags).type_parameters {
      Some(list) => self.report_at(list, ParseErrorKind::TypeParametersNotAllowed),
      None => Ok(()),
    }
  }

  /// constructor 与 setter 不能有返回类型注解（[`ParseErrorKind::ReturnTypeNotAllowed`]）。
  pub(super) fn check_no_return_type(
    &self,
    parameters: NodeRange,
    flags: FunctionFlags,
  ) -> Result<(), Failed> {
    match self.ast.signature_before(parameters, flags).return_type {
      Some(ty) => self.report_at(ty, ParseErrorKind::ReturnTypeNotAllowed),
      None => Ok(()),
    }
  }

  /// ES2026 §15.2 FunctionDeclaration、§15.5 GeneratorDeclaration、§15.6
  /// AsyncGeneratorDeclaration 与 §15.8 AsyncFunctionDeclaration。当前 token 是 `function`，
  /// `start` 是声明的起点（`async` 或 `function`），`flags` 只含 `async`，`*` 在这里读取。
  ///
  /// 名称是 `BindingIdentifier[?Yield, ?Await]`，按外层上下文校验：Script 顶层的
  /// `async function await() {}`、`function* yield() {}` 合法；参数与函数体在函数内的上下文中
  /// 解析，async 时为 `[+Await]`，generator 时为 `[+Yield]`。
  ///
  /// 名称按 `body_kind`（声明所在的语句列表）记入声明名表：
  /// - Script 顶层、函数体与 `static {}` 块中是 var 名（ES2026 §16.1.1、§15.2.1、§15.7.1 的
  ///   TopLevelVarDeclaredNames 包含 HoistableDeclaration）。
  /// - Module 顶层是词法名（§16.2.1.1 的 LexicallyDeclaredNames 包含 HoistableDeclaration）。
  /// - 块与 `case` 子句中是词法名（§14.2.1、§14.12.1）。非严格代码中，名称只由普通函数声明
  ///   （不含 async 与 generator）绑定时可以重复（Annex B.3.2.4、B.3.2.5），见
  ///   [`Self::declare_block_function`]。
  ///
  /// `default_export` 为真时位于 `export default` 之后（ES2026 §16.2.3
  /// `HoistableDeclaration[+Default]`），名称可以省略：`function` 或 `*` 之后不是名称时没有名称，
  /// 也不声明任何名称。
  pub(super) fn function_declaration(
    &mut self,
    start: u32,
    flags: FunctionFlags,
    body_kind: BodyKind,
    default_export: bool,
  ) -> Result<NodeId, Failed> {
    self.expect(TokenKind::Function)?;
    // TypeScript 的 ambient 上下文：async 函数报 TS1040、generator 报 TS1221（grammarchecks.go
    // `checkGrammarModifiers`、`checkGrammarForGenerator`）；函数名不受 `eval`、`arguments` 的
    // 限制（binder.go `checkStrictModeFunctionName` 跳过 ambient 节点，见 `validate_name`）。
    if self.state.context.contains(Context::AMBIENT) {
      self.check_ambient_function(start, flags)?;
    }
    let flags = self.generator_star(flags)?;
    let name = if default_export && !is_name_token(self.state.current_token.kind) {
      None
    } else {
      // 函数名属于外层作用域，按外层的名称规则校验；参数和函数体在函数内的规则下解析。
      let name = self.identifier(NameRole::Binding)?;
      let lexical = match body_kind {
        BodyKind::Program => self.options.source_type == SourceType::Module,
        BodyKind::FunctionBody
        | BodyKind::NonSimpleFunctionBody
        | BodyKind::StaticBlock
        | BodyKind::ModuleBlock => false,
        BodyKind::Block | BodyKind::CaseClause => true,
      };
      self.state.facts.scope_rules |= lexical;
      let annex_b = matches!(body_kind, BodyKind::Block | BodyKind::CaseClause)
        && flags.is_plain()
        && !self.strict();
      self.declare_function(name, lexical, annex_b);
      Some(name)
    };
    let (parameters, body, signature) = self.in_function(flags, |parser| {
      parser.parameters_and_body(name, true, false)
    })?;
    if self.state.await_type_name {
      self.check_type_parameter_names(parameters, signature)?;
    }
    // 重载签名不能是 generator（grammarchecks.go `checkGrammarForGenerator`，TS1222）。ambient 上下文中的
    // 已由 `check_ambient_function` 报告。
    if signature.contains(FunctionFlags::NO_BODY)
      && flags.is_generator()
      && !self.state.context.contains(Context::AMBIENT)
    {
      self.report(ParseError {
        offset: start,
        kind: ParseErrorKind::GeneratorOverload,
      })?;
    }
    Ok(self.finish(
      start,
      NodeData::FunctionDeclaration {
        name,
        parameters,
        body,
        flags: flags.with(signature),
      },
    ))
  }

  /// ambient 上下文中函数声明的修饰符：`start` 是声明的起点，async 函数从 `async` 开始；当前
  /// token 是 `function` 之后的 token。
  #[cold]
  fn check_ambient_function(&self, start: u32, flags: FunctionFlags) -> Result<(), Failed> {
    // `declare async function` 已由 `Parser::declare_declaration` 在 `async` 处报告
    if flags.is_async() && !flags.contains(FunctionFlags::DECLARE) {
      return self.report(ParseError {
        offset: start,
        kind: ParseErrorKind::AsyncInAmbientContext,
      });
    }
    if self.state.current_token.kind == TokenKind::Star {
      return self.report_here(ParseErrorKind::GeneratorInAmbientContext);
    }
    Ok(())
  }

  /// ES2026 §15.2 FunctionExpression、§15.5 GeneratorExpression、§15.6
  /// AsyncGeneratorExpression 与 §15.8 AsyncFunctionExpression。当前 token 是 `function`，
  /// `start` 是表达式的起点（`async` 或 `function`），`flags` 只含 `async`，`*` 在这里读取。
  ///
  /// 名称只在函数自身的作用域中绑定，不声明到外层；它按函数内的上下文校验：普通函数表达式的
  /// 名称是 `BindingIdentifier[~Yield, ~Await]`，async 函数表达式的是 `[~Yield, +Await]`，
  /// generator 表达式的是 `[+Yield, ~Await]`，所以 `(function await() {})` 在 Script 中合法，
  /// `(async function await() {})`、`(function* yield() {})` 不合法。TypeScript 的 `await` 另见
  /// [`Self::ts_await_function_name`]。
  pub(super) fn function_expression(
    &mut self,
    start: u32,
    flags: FunctionFlags,
  ) -> Result<NodeId, Failed> {
    self.expect(TokenKind::Function)?;
    let flags = self.generator_star(flags)?;
    let token = self.state.current_token;
    if (token.kind == TokenKind::Await || token.contains_escape) && self.is_ts() {
      self.ts_await_function_name(flags.is_async())?;
    }
    let (name, parameters, body, signature) = self.in_function(flags, |parser| {
      let name = if is_name_token(parser.state.current_token.kind) {
        Some(parser.identifier(NameRole::Binding)?)
      } else {
        None
      };
      let (parameters, body, signature) = parser.parameters_and_body(name, false, false)?;
      Ok((name, parameters, body, signature))
    })?;
    if self.state.await_type_name {
      self.check_type_parameter_names(parameters, signature)?;
    }
    Ok(self.finish(
      start,
      NodeData::FunctionExpression {
        name,
        parameters,
        body,
        flags: flags.with(signature),
      },
    ))
  }

  /// `function` 之后可选的 `*`：有时消费它，并在 `flags` 中加上 generator。
  #[inline]
  fn generator_star(&mut self, flags: FunctionFlags) -> Result<FunctionFlags, Failed> {
    if self.state.current_token.kind != TokenKind::Star {
      return Ok(flags);
    }
    self.advance()?;
    Ok(flags.with(FunctionFlags::GENERATOR))
  }

  /// 在函数的名称规则下运行 `parse`，结束后恢复外层规则。`flags` 含 `async` 时函数体在
  /// `[Await]` 中（ES2026 §15.8 AsyncFunctionBody、§15.9 AsyncConciseBody），含 generator 时在
  /// `[Yield]` 中（§15.5 GeneratorBody、§15.6 AsyncGeneratorBody）。
  pub(super) fn in_function<T>(
    &mut self,
    flags: FunctionFlags,
    parse: impl FnOnce(&mut Self) -> Result<T, Failed>,
  ) -> Result<T, Failed> {
    self.function_context(flags, Context::NEW_TARGET, parse)
  }

  /// 箭头函数的 `{ … }` 体：与 [`Self::in_function`] 相同，但 `new.target` 能否出现、`arguments`
  /// 能否引用沿用外层（ES2026 §15.3：箭头函数没有自己的 `new.target` 与 `arguments`，Contains 与
  /// ContainsArguments 都会进入箭头函数），见 [`Context::ARROW_INHERITED`]。
  pub(super) fn in_arrow_function<T>(
    &mut self,
    flags: FunctionFlags,
    parse: impl FnOnce(&mut Self) -> Result<T, Failed>,
  ) -> Result<T, Failed> {
    let inherited = self.state.context.only(Context::ARROW_INHERITED);
    self.function_context(flags, inherited, parse)
  }

  /// [`Self::in_function`] 与 [`Self::in_arrow_function`] 的共同部分，`inherited` 是函数内另外
  /// 设置的位（[`Context::NEW_TARGET`] 等）。
  ///
  /// 每个函数边界计一层嵌套深度（[`Self::with_nesting_depth`]）：函数声明、函数表达式、方法、
  /// 访问器与箭头函数的 `{ … }` 体都经过这里，嵌套的函数声明因此不会耗尽线程栈。超限时诊断
  /// 指向进入边界时的 token（声明与方法的 `(`、函数表达式的名称或 `(`、箭头体的 `{`）。箭头
  /// 函数的表达式体不经过这里，由表达式自身计层。
  #[inline]
  fn function_context<T>(
    &mut self,
    flags: FunctionFlags,
    inherited: Context,
    parse: impl FnOnce(&mut Self) -> Result<T, Failed>,
  ) -> Result<T, Failed> {
    // 函数边界只保留严格模式、JavaScript Module 与 TypeScript 的 ambient 相关位，再设置 FUNCTION 与
    // RETURN：
    // - `break`、`continue` 不能跨越函数边界（ES2026 §14.8.1、§14.9.1 的
    //   ContainsUndefinedContinueTarget / ContainsUndefinedBreakTarget 不进入函数体）。
    // - 参数与函数体回到 `[+In]`；普通函数不在 `[Await]`、`[Yield]` 中，async 与 generator
    //   分别设置这两位。JavaScript Module 中
    //   `await` 仍是保留字（`Context::MODULE`），TypeScript 的函数内可以用作名称。
    // - 外层的标签不参与 §14.13.1 ContainsDuplicateLabels 的检查。
    let mut inner = self
      .state
      .context
      .only(
        Context::STRICT
          .with(Context::MODULE)
          .with(Context::AMBIENT)
          .with(Context::UNCHECKED_INITIALIZER),
      )
      .with(Context::FUNCTION.with(Context::RETURN))
      .with(inherited);
    if flags.is_async() {
      inner = inner.with(Context::AWAIT);
    }
    if flags.is_generator() {
      inner = inner.with(Context::YIELD);
    }
    let label_base = std::mem::replace(&mut self.state.label_base, self.scratch.labels.len());
    // Contains 不进入非箭头函数（ES2026 §8.5.1），函数内的 `await`、`yield` 与外层的参数无关；
    // 箭头函数体同样不是箭头参数的一部分。见 [`Parser::record_await`]。
    let marks = self.take_parameter_marks();
    let result = self.with_nesting_depth(|parser| parser.with_context(inner, parse));
    self.state.label_base = label_base;
    self.restore_parameter_marks(marks);
    result
  }

  /// 解析 `<类型参数>(参数) { 函数体 }`，返回参数列表、函数体语句列表，以及要并入函数节点 `flags`
  /// 的 TypeScript 签名位（见 `Ast::function_signature`）。类型参数只在 TypeScript 中出现（parser.go
  /// 的 `parseFunctionDeclaration`、`parseFunctionExpression`、`parseMethodDeclaration` 在参数之前
  /// 调用 `parseTypeParameters`）。
  ///
  /// `declaration` 为true时是函数声明：TypeScript 中没有函数体的重载签名只能是声明
  /// （parser.go 的 `parseFunctionBlockOrSemicolon`）；函数表达式必须有函数体。
  ///
  /// `unique` 为true时参数是 UniqueFormalParameters（方法），不论严格性都不能重名。`name` 是函数声明或函数表达式
  /// 的名称，函数体以严格模式指令开头时与参数一起追溯校验。
  ///
  /// 参数列表允许尾逗号，剩余参数之后除外（ES2026 §15.1 FormalParameters）。
  pub(super) fn parameters_and_body(
    &mut self,
    name: Option<NodeId>,
    declaration: bool,
    unique: bool,
  ) -> Result<(NodeRange, NodeRange, FunctionFlags), Failed> {
    let typescript = self.is_ts();
    let type_parameters = if typescript && self.state.current_token.kind == TokenKind::Less {
      // 类型参数不在函数自身的 await 上下文中，名称另由调用方在外层上下文中检查，见
      // `Self::check_type_parameter_names`。
      let context = self.state.context.without(Context::AWAIT);
      let marks = self.take_parameter_marks();
      let list = self.with_context(context, |parser| {
        parser.type_parameter_list(TypeParameterOwner::Function)
      })?;
      self.restore_parameter_marks(marks);
      Some(list)
    } else {
      None
    };
    self.expect(TokenKind::LParen)?;
    let top = self.scratch.list.len();
    while self.state.current_token.kind != TokenKind::RParen {
      let parameter = self.parameter()?;
      self.scratch.list.push(parameter);
      match self.state.current_token.kind {
        TokenKind::Comma => self.advance()?,
        _ => break,
      }
    }
    self.expect(TokenKind::RParen)?;
    // ES2026 §15.8.1、§15.4.1（AsyncMethod、GeneratorMethod、AsyncGeneratorMethod）、§15.5.1、
    // §15.6.1：async 函数的参数不能含 AwaitExpression，generator 的参数不能含 YieldExpression。
    // 参数在 `[+Await]`/`[+Yield]` 中解析，`await`/`yield` 不能作名称，记录只可能来自表达式；
    // 函数边界已清空记录。tsc 在 `checkGrammarAwaitOrAwaitUsing`、`checkGrammarYieldExpression`
    // 中报告（TS2524、TS2523）。
    let context = self.state.context;
    self.check_parameter_marks(
      context.contains(Context::AWAIT),
      context.contains(Context::YIELD),
    )?;
    // ES2026 §15.1.1：非简单参数列表（§15.1.3 IsSimpleParameterList）总是不能重名，严格模式
    // 与 UniqueFormalParameters 也不能。TypeScript 的重名是 binder 的 TS2300，不是语法诊断。
    if !typescript {
      let simple = self.scratch.list[top..]
        .iter()
        .all(|&id| matches!(self.ast.data(id), NodeData::Identifier { .. }));
      if !simple {
        self.check_duplicate_bound_names(top)?;
      } else if unique || self.strict() {
        self.check_duplicate_parameters(top)?;
      }
    }
    let (parameters, signature) = if typescript {
      self.check_optional_parameters(top)?;
      let return_type = self.return_type()?;
      let list = self.flush_parameters(top, type_parameters, return_type);
      if declaration
        && (self.state.current_token.kind != TokenKind::LBrace
          || self.state.context.checks_ambient_body())
        && let Some(body) = self.missing_function_body()?
      {
        return Ok((list.0, body, list.1.with(FunctionFlags::NO_BODY)));
      }
      if !declaration && self.state.context.checks_ambient_body() {
        self.report_ambient_body()?;
      }
      list
    } else {
      (self.flush_list(top), FunctionFlags::NONE)
    };
    self.expect(TokenKind::LBrace)?;
    let body = self.function_body(FunctionHead { name, parameters })?;
    Ok((parameters, body, signature))
  }

  /// 没有函数体的 TypeScript 签名：可选的类型参数、`( 参数 )` 与可选的返回类型（parser.go
  /// `parseSignatureMember`、`parsePropertyOrMethodSignature` 与 `parseAccessorDeclaration` 中的
  /// `parseTypeParameters`、`parseParameters`、`parseReturnType`）。返回参数列表与签名位，布局同
  /// [`Self::parameters_and_body`]。
  ///
  /// 调用方负责上下文：类型成员不在表达式上下文中，没有 `[Yield]` 与 `[Await]`。参数的重名是
  /// binder 的 TS2300，参数初始值是 checker.go `checkParameter` 的 TS2371，都不是语法诊断。
  ///
  /// `separator` 是返回类型之前的 token：签名成员是 `:`，可以没有返回类型；函数与构造类型是 `=>`，
  /// 必须有（parser.go `parseFunctionOrConstructorType`）。
  pub(super) fn signature(
    &mut self,
    separator: TokenKind,
  ) -> Result<(NodeRange, FunctionFlags), Failed> {
    let context = self.state.context.without(Context::PARAMETER_DECORATORS);
    self.with_context(context, |parser| parser.signature_rest(separator))
  }

  #[cfg_attr(not(debug_assertions), inline(always))]
  fn signature_rest(&mut self, separator: TokenKind) -> Result<(NodeRange, FunctionFlags), Failed> {
    let type_parameters = self.optional_type_parameters(TypeParameterOwner::Function)?;
    self.expect(TokenKind::LParen)?;
    let top = self.scratch.list.len();
    while self.state.current_token.kind != TokenKind::RParen {
      let parameter = self.parameter()?;
      self.scratch.list.push(parameter);
      match self.state.current_token.kind {
        TokenKind::Comma => self.advance()?,
        _ => break,
      }
    }
    self.expect(TokenKind::RParen)?;
    self.check_optional_parameters(top)?;
    let return_type = if separator == TokenKind::Arrow {
      self.expect(TokenKind::Arrow)?;
      // parser.go `parseReturnType` 清除 `NodeFlagsDisallowConditionalTypesContext`。
      let context = self.state.context.without(Context::NO_CONDITIONAL_TYPE);
      Some(self.with_context(context, Self::type_or_predicate)?)
    } else {
      self.return_type()?
    };
    Ok(self.flush_parameters(top, type_parameters, return_type))
  }

  /// ambient 上下文中的函数表达式、对象方法或箭头函数有函数体，当前 token 是 `{`（grammarchecks.go
  /// `checkGrammarStatementInAmbientContext`，TS1183）。
  #[cold]
  pub(super) fn report_ambient_body(&self) -> Result<(), Failed> {
    if self.state.current_token.kind != TokenKind::LBrace {
      return Ok(());
    }
    self.report_here(ParseErrorKind::ImplementationInAmbientContext)
  }

  /// TypeScript 函数声明的参数之后不是 `{`，或位于 ambient 上下文中：
  /// - ambient 上下文中的函数没有函数体，以分号结束（parser.go `parseFunctionBlockOrSemicolon`），
  ///   返回空的函数体；函数体由 grammarchecks.go `checkGrammarStatementInAmbientContext` 在 `{`
  ///   处报 TS1183。
  /// - 其他位置以分号结束的是重载签名，或 `abstract` 方法；分号也可以由换行、`}` 或源码末尾自动
  ///   插入。之后有没有实现由 checker 以普通诊断报告（TS2391），接受。
  /// - 其余情形返回 `None`，由调用方按缺少 `{` 报错；带恢复时，ambient 上下文中的函数体也由调用方
  ///   解析。
  #[cold]
  fn missing_function_body(&mut self) -> Result<Option<NodeRange>, Failed> {
    let token = self.state.current_token;
    if self.state.context.checks_ambient_body() {
      if token.kind == TokenKind::LBrace {
        self.report_here(ParseErrorKind::ImplementationInAmbientContext)?;
        return Ok(None);
      }
      self.statement_semicolon()?;
      return Ok(Some(self.ast.add_children(&[])));
    }
    if matches!(
      token.kind,
      TokenKind::Semi | TokenKind::RBrace | TokenKind::Eof
    ) || token.line_break_before
    {
      self.statement_semicolon()?;
      return Ok(Some(self.ast.add_children(&[])));
    }
    Ok(None)
  }

  /// 记录一处 AwaitExpression 或作名称的 `await`，只保留最早的一处。YieldExpression 另有记录
  /// （[`Self::record_yield`]），规则相同，只是 `yield` 名称不受限。
  ///
  /// 参数是否含 `await` 要等参数确定后才知道：箭头函数的参数先按表达式解析（cover grammar），
  /// 看到 `=>` 才改作参数。记录随解析推进，在以下位置查询：
  ///
  /// - async 函数与 async 方法的参数之后（ES2026 §15.8.1、§15.4.1：FormalParameters Contains
  ///   AwaitExpression）。函数边界清空记录，参数中的记录只能来自本函数的参数。
  /// - 箭头函数改写参数时：async 箭头头在 `[+Await]` 中重新解析（§15.9.1），任何 `await`
  ///   都是错误，包括嵌套箭头参数中的 `await` 名称（TypeScript 例外，见
  ///   [`Self::release_arrow_await_names`]）；`[+Await]` 中的普通箭头参数不能含
  ///   AwaitExpression（§15.3.1）。cover 括号进入时保存外层记录、结束时并回，见
  ///   [`Self::with_parameter_segment`]。
  ///
  /// Contains 不进入非箭头函数，箭头函数体也不是参数的一部分，这两处都在进入时清空、退出时恢复。
  #[inline]
  pub(super) fn record_await(&mut self, offset: u32) {
    self.state.await_offset = self.state.await_offset.min(offset);
  }

  /// 记录一处 YieldExpression，只保留最早的一处。在 generator 参数之后（§15.5.1、§15.6.1）与
  /// `[+Yield]` 中的箭头函数改写参数时（§15.3.1、§15.9.1）查询，其余同 [`Self::record_await`]。
  #[inline]
  pub(super) fn record_yield(&mut self, offset: u32) {
    self.state.yield_offset = self.state.yield_offset.min(offset);
  }

  /// 取出 `await` 与 `yield` 的记录，置为没有。
  #[inline]
  pub(super) fn take_parameter_marks(&mut self) -> (u32, u32) {
    (
      std::mem::replace(&mut self.state.await_offset, u32::MAX),
      std::mem::replace(&mut self.state.yield_offset, u32::MAX),
    )
  }

  /// 恢复 [`Self::take_parameter_marks`] 取出的记录，丢弃当前的记录。
  #[inline]
  pub(super) fn restore_parameter_marks(&mut self, (await_offset, yield_offset): (u32, u32)) {
    self.state.await_offset = await_offset;
    self.state.yield_offset = yield_offset;
  }

  /// 在独立的记录段中运行 `parse`：开始时清空 `await` 与 `yield` 的记录，结束后与外层记录合并
  /// （保留较早的一处）。`parse` 结束时的记录覆盖了这段源码中的全部 `await` 与 `yield`。
  #[inline]
  pub(super) fn with_parameter_segment<T>(
    &mut self,
    parse: impl FnOnce(&mut Self) -> Result<T, Failed>,
  ) -> Result<T, Failed> {
    let (await_offset, yield_offset) = self.take_parameter_marks();
    let result = parse(self);
    self.record_await(await_offset);
    self.record_yield(yield_offset);
    result
  }

  /// 当前记录中有适用的 `await`（`check_await`）或 `yield`（`check_yield`）时报告源码中较早的
  /// 一处。没有记录时只多两次比较。
  #[inline]
  pub(super) fn check_parameter_marks(
    &self,
    check_await: bool,
    check_yield: bool,
  ) -> Result<(), Failed> {
    let await_offset = if check_await {
      self.state.await_offset
    } else {
      u32::MAX
    };
    let yield_offset = if check_yield {
      self.state.yield_offset
    } else {
      u32::MAX
    };
    if await_offset == u32::MAX && yield_offset == u32::MAX {
      return Ok(());
    }
    self.tolerate(self.parameter_mark_error(await_offset, yield_offset))
  }

  /// 参数中的 `await` 或 `yield` 已确定是早期错误，位置是较早的一处。
  #[cold]
  fn parameter_mark_error(&self, await_offset: u32, yield_offset: u32) -> Failed {
    if await_offset < yield_offset {
      self.fail(ParseError {
        offset: await_offset,
        kind: ParseErrorKind::AwaitInParameters,
      })
    } else {
      self.fail(ParseError {
        offset: yield_offset,
        kind: ParseErrorKind::YieldInParameters,
      })
    }
  }

  /// `scratch.list[top..]` 中各参数的绑定名不能重名：先把名称收集到暂存栈末尾，查完截断。
  pub(super) fn check_duplicate_bound_names(&mut self, top: usize) -> Result<(), Failed> {
    let end = self.scratch.list.len();
    for i in top..end {
      let parameter = self.scratch.list[i];
      self.push_bound_names(parameter);
    }
    let result = self.check_duplicate_parameters(end);
    self.scratch.list.truncate(end);
    result
  }

  /// `{` 之后的函数体，直到并消费 `}`，返回语句列表。函数声明、函数表达式、方法和箭头函数的
  /// `{ … }` 体共用。
  ///
  /// 参数的绑定名按 var 名进入函数作用域：函数体的词法名不能与之同名（ES2026 §15.2.1、
  /// §15.3.1）。参数列表不是简单参数列表时，函数体的序言指令不能含 `"use strict"`，严格代码中
  /// 也要扫描序言（见 [`BodyKind::NonSimpleFunctionBody`]）。
  pub(super) fn function_body(&mut self, head: FunctionHead) -> Result<NodeRange, Failed> {
    let parameters = head.parameters;
    // 只在本函数的序言指令中读取。序言只含字符串字面量语句，到第一条可能含嵌套函数的语句
    // 就已结束，嵌套函数覆盖这里时不会再有读取。
    self.state.function_head = head;
    let scope = self.enter_scope();
    let mut simple = true;
    for i in 0..self.ast.children(parameters).len() {
      let parameter = self.ast.children(parameters)[i];
      if matches!(self.ast.data(parameter), NodeData::Identifier { .. }) {
        self.declare(parameter, false);
        continue;
      }
      // TypeScript 中简单与否只看默认值、绑定模式与剩余参数（grammarchecks.go
      // `checkGrammarForUseStrictSimpleParameterList`），类型注解与 `this` 参数不影响。
      simple &= matches!(
        self.ast.data(self.ast.unannotated(parameter)),
        NodeData::Identifier { .. } | NodeData::ThisExpression
      );
      if self.checks_redeclaration() {
        let names = self.scratch.list.len();
        self.push_bound_names(parameter);
        for j in names..self.scratch.list.len() {
          let name = self.scratch.list[j];
          self.declare(name, false);
        }
        self.scratch.list.truncate(names);
      }
    }
    let top = self.scratch.list.len();
    let body_kind = if simple {
      BodyKind::FunctionBody
    } else {
      BodyKind::NonSimpleFunctionBody
    };
    self.statement_list(body_kind)?;
    self.exit_function_scope(scope)?;
    self.close_brace()?;
    Ok(self.flush_list(top))
  }

  /// 函数体以严格模式指令开头时，按严格规则追溯校验已在非严格规则下解析的函数名与参数
  /// （ES2026 §11.2.2：函数代码包含函数名与参数，整体成为严格模式代码）：
  ///
  /// - 函数名与参数名不能是严格模式保留字（§13.1.1），不能是 `eval`、`arguments`
  ///   （§15.2.1、§15.1.1、§13.1.1）。
  /// - 参数不能重名：§15.2.1 对严格的 FormalParameters 应用 UniqueFormalParameters 的规则。
  ///
  /// 只在非严格的 JavaScript 中、参数为简单参数列表时调用（非简单参数列表遇到指令直接报错，
  /// TypeScript 与 Module 始终严格）。参数都是 Identifier；方法与箭头函数的参数已按
  /// UniqueFormalParameters 查过重，再查一次结果相同。
  #[cold]
  pub(super) fn check_strict_function_head(&mut self, head: FunctionHead) -> Result<(), Failed> {
    let ast = &self.ast;
    let check = |id: NodeId| match validate_strict_binding(ast.identifier_name(id)) {
      Ok(()) => Ok(()),
      Err(kind) => self.report_at(id, kind),
    };
    if let Some(name) = head.name {
      check(name)?;
    }
    let parameters = ast.children(head.parameters);
    for &parameter in parameters {
      check(parameter)?;
    }
    match first_duplicate_identifier(ast, parameters, &mut self.scratch.names) {
      Some(id) => self.report_duplicate_parameters(id, parameters),
      None => Ok(()),
    }
  }

  /// 严格模式代码中，参数列表 `scratch.list[top..]` 不能有重名（ES2026 §15.2.1 把
  /// UniqueFormalParameters 的早期错误应用到严格模式的 FormalParameters，见 §15.1.1）。
  ///
  /// 查重见 [`first_duplicate_identifier`]：短列表逐对比较，长列表按名称散列排序，`O(n log n)`。
  /// 有多组重名时报告源码中最早出现的第二个同名参数。Module 代码里每个函数都会调用它，不标 `#[cold]`。
  pub(super) fn check_duplicate_parameters(&mut self, top: usize) -> Result<(), Failed> {
    let ast = &self.ast;
    let names = &self.scratch.list[top..];
    match first_duplicate_identifier(ast, names, &mut self.scratch.names) {
      Some(id) => self.report_duplicate_parameters(id, names),
      None => Ok(()),
    }
  }

  /// `names`（Identifier 节点）中有重名的参数，`first` 是最早的重复项。
  #[cold]
  fn report_duplicate_parameters(&self, first: NodeId, names: &[NodeId]) -> Result<(), Failed> {
    self.report_duplicate_names(first, names, ParseErrorKind::DuplicateParameter, |id| {
      self.ast.identifier_name(id).as_bytes()
    })
  }

  /// 解析一个参数：BindingElement（标识符或绑定模式，可带默认值）或剩余参数
  /// （ES2026 §15.1 FormalParameter、FunctionRestParameter）。
  ///
  /// TypeScript 的参数还可以带 `?` 与类型注解，见 [`Self::typescript_parameter`]。
  // 有 `parameters_and_body` 与 `signature` 两个调用方后 LLVM 不再自动内联，`typescript_parameter`
  // 同理；两处都内联时 `functions-ts` 的指令数与只有一个调用方时相同。
  #[cfg_attr(not(debug_assertions), inline(always))]
  pub(super) fn parameter(&mut self) -> Result<NodeId, Failed> {
    match self.state.current_token.kind {
      TokenKind::DotDotDot => {
        let rest = self.rest_parameter()?;
        self.check_rest_is_last(rest)?;
        Ok(rest)
      }
      _ if self.is_ts() => self.typescript_parameter(),
      _ => self.binding_element(),
    }
  }

  /// 当前 token 是否为参数属性的修饰符，后面在同一行紧跟参数名或另一个修饰符。
  ///
  /// 构造函数之外的参数属性只有 checker.go 的 `checkParameter` 报告 TS2369，不是语法诊断。
  /// 后面的名称必须能作绑定名：`public {a}`、`readonly public a` 等由 grammarchecks.go 报告
  /// 语法诊断，仍按语法错误处理。含转义的名称不在这里解码，视为可以。
  pub(super) fn at_parameter_modifier(&self) -> bool {
    if !matches!(
      self.state.current_token.contextual,
      Contextual::Public
        | Contextual::Private
        | Contextual::Protected
        | Contextual::Readonly
        | Contextual::Override
    ) {
      return false;
    }
    self.peek_token().is_ok_and(|next| {
      let name = self.ast.source_text(next.span);
      !next.line_break_before
        && is_name_token(next.kind)
        && (next.contains_escape
          || validate_name(name, NameRole::Binding, self.state.context).is_ok())
    })
  }
}
