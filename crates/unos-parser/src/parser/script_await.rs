//! TypeScript `[~Await]` 中的 `await`：tsc 的 parser 不看 `[Await]`，按前瞻解析 AwaitExpression、
//! `for await` 与 `await using`，再由 checker 报语法诊断；函数之外的这三种写法是否合法取决于文件
//! 是否为模块，要到文件结束才能判定。JavaScript 只按 ES2026，`[~Await]` 中的 `await` 是标识符。
//!
//! 出处是 TypeScript main（`fa381208a351c8293d38ea796aed80374e92b87a`）：
//!
//! - `tsc/internal/parser/parser.go`：`isAwaitExpression`（`[~Await]` 中下一个 token 是同一行的
//!   标识符、关键字、私有名称或数字、字符串字面量时开始 AwaitExpression）、
//!   `parseForOrForInOrForOfStatement`（任何上下文都接受 `for await`）与 `isAwaitUsingDeclaration`。
//! - `tsc/internal/checker/grammarchecks.go`：`checkGrammarAwaitOrAwaitUsing`（函数中 TS1308、TS2852，
//!   不是模块的文件顶层 TS1375、TS2853）与 `checkGrammarForInOrForOfStatement`（TS1103、TS1431），都只在
//!   文件没有解析诊断时报告；模块中的 TS1378、TS1432、TS2854 取决于 `module`、`target` 选项，接受。
//! - 是否为模块：`tsc/internal/ast/parseoptions.go` 的 `isFileProbablyExternalModule`。是模块时，
//!   parser.go 的 `reparseTopLevelAwait` 在 await 上下文中重新解析含作名称的 `await` 的顶层语句，见
//!   [`Parser::reparse_top_level_await`]。
//!
//! 顶层由 `ast.IsInTopLevelContext` 判定：`getThisContainer` 是源文件。枚举成员置
//! [`Context::FUNCTION`] 位，按非顶层处理（见 `Parser::enum_declaration`）。命名空间与模块声明的
//! 体也不是顶层，但其中可以有 `return` 之外的语句，置 [`Context::NAMESPACE`] 位：体中的这三种写法
//! 报 TS1308、TS1103、TS2852，与文件是否为模块无关。这些诊断也在文件结束时报告，见
//! [`Parser::check_script_top_level_await`]。
//!
//! 作名称的 `await` 有两种来源的错误（TypeScript main
//! `89f33179f4362995cc4a9d523e49493f52127b31`）：
//!
//! - `reparseTopLevelAwait` 只重新解析 `statementHasAwaitIdentifier` 仍为真的顶层语句。绑定名、枚举、
//!   命名空间、`declare class`、`export =` 与 `export default` 结束时都恢复这个标志，不会触发。
//! - binder.go `checkContextualIdentifier` 在模块的 `IsInTopLevelContext` 处报 TS1262，在 await
//!   上下文中报 TS1359。枚举名、命名空间名与函数表达式名的容器是声明自身，不在顶层。

use super::checkpoint::Checkpoint;
use super::identifier::{Contextual, NameRole, decoded_name_is, is_name_token};
use super::recovery::ItemList;
use super::{
  BodyKind, Context, Failed, FailedArrows, ParseError, ParseErrorKind, Parser, SourceType, Token,
  TokenKind,
};
use crate::ast::{Ast, FunctionFlags, NodeData, NodeId, NodeRange, Span};

/// 顶层语句之内、函数之外，但不是模块顶层（`IsInTopLevelContext` 为假）的上下文。
const INSIDE_TOP_LEVEL: Context = Context::INNER_CONTAINER
  .with(Context::CLASS_FIELD)
  .with(Context::STATIC_BLOCK);

/// 当前是第几遍解析，见 [`Parser::reparse_top_level_await`]。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum AwaitPass {
  /// 常规的一遍，绝大多数文件到此为止。Module 的顶层直接在 `[+Await]` 中。
  #[default]
  Normal,
  /// 顶层都在 `[~Await]` 中，找出 tsc 要重新解析的语句。
  Detect,
  /// 这些语句在 `[+Await]` 中，其余在 `[~Await]` 中。
  Reparse,
}

/// 模块顶层 `await` 的重新解析所用的状态，不随 [`Checkpoint`] 回退。
#[derive(Debug, Default)]
pub(super) struct AwaitReparse {
  pub(super) pass: AwaitPass,
  /// 这一遍的结果不能确定，须再解析。
  pub(super) requested: bool,
  /// 要重新解析的顶层语句，相邻的合为一段，按源码顺序。没有这样的语句时不分配。
  spans: Vec<Span>,
  /// 最近一处顶层的引用 `await`（不在箭头函数、class 字段等之内），见
  /// [`Parser::restore_computed_key_await`]。
  top_level_reference: Option<u32>,
  /// 只有在 `[+Await]` 中才合法的第一条语句的错误，文件不是模块时报告。
  script_error: Option<ParseError>,
}

impl<const CHECK: bool, const TOKENS: bool> Parser<'_, '_, CHECK, TOKENS> {
  /// 当前 token `await` 在 TypeScript 的 `[~Await]` 中是否开始 AwaitExpression（tsc
  /// `isAwaitExpression` 的 `nextTokenIsIdentifierOrKeywordOrLiteralOnSameLine`）。`await (x)`、
  /// `await [x]`、`` await `` ``、换行后的操作数都不算，`await` 仍是标识符。
  #[cold]
  pub(super) fn at_ts_await_expression(&self) -> Result<bool, Failed> {
    if !self.is_ts() {
      return Ok(false);
    }
    let next = self.peek_token()?;
    Ok(
      !next.line_break_before
        && (is_name_token(next.kind)
          || matches!(
            next.kind,
            TokenKind::PrivateName | TokenKind::Number | TokenKind::BigInt | TokenKind::String
          )),
    )
  }

  /// TypeScript `[~Await]` 中按 tsc 解析的 `await`，当前 token 是 `await`：函数（含普通箭头函数与
  /// 方法）中报 `in_function`；命名空间的体中记下 `in_function`，顶层记下 `at_top_level`，都由
  /// [`Self::check_script_top_level_await`] 在文件结束时判定，各保留最早的一处。class 的 static 块在
  /// `[+Await]` 中，不会到这里。
  #[cold]
  pub(super) fn script_await(
    &mut self,
    in_function: ParseErrorKind,
    at_top_level: ParseErrorKind,
  ) -> Result<(), Failed> {
    let context = self.state.context;
    if context.contains(Context::FUNCTION) {
      return self.report_here(in_function);
    }
    let (slot, kind) = if context.contains(Context::NAMESPACE) {
      (&mut self.state.namespace_await, in_function)
    } else {
      (&mut self.state.top_level_await, at_top_level)
    };
    if slot.is_none() {
      *slot = Some(ParseError {
        offset: self.state.current_token.span.start,
        kind,
      });
    }
    Ok(())
  }

  /// cover 括号（从 `start` 开始）成为普通箭头函数的参数时，其中按顶层记下的 AwaitExpression
  /// 实际在箭头函数中：tsc 的 `getThisContainer` 停在箭头函数，报 TS1308。报括号中最后一处；
  /// async 箭头与 `[+Await]` 中的箭头已由 `Parser::check_parameter_marks` 报告。
  #[inline]
  pub(super) fn check_script_await_in_arrow_parameters(&self, start: u32) -> Result<(), Failed> {
    let offset = self.state.last_script_await_expression;
    if offset == u32::MAX || offset < start {
      return Ok(());
    }
    self.report(ParseError {
      offset,
      kind: ParseErrorKind::AwaitExpressionOutsideAsyncFunction,
    })
  }

  /// 记录一处已通过校验、作 `role` 的 `await`（含转义写法）。
  pub(super) fn record_await_role(&mut self, role: NameRole, offset: u32) {
    // 属性名可以是任何 IdentifierName，不受 `[Await]` 影响。
    if role == NameRole::IdentifierName {
      return;
    }
    // 若最终位于 async 箭头的参数中就是早期错误。
    if role != NameRole::TypeReference {
      self.record_await(offset);
    }
    self.state.await_type_name |= role == NameRole::TypeBinding;
    // ambient 上下文中的绑定名与类型引用不论文件是否为模块都合法，见 `validate_name`。类型引用仍使 tsc
    // 重新解析所在的语句，同一条语句的 `[await]` 因此可能出错。
    match role {
      NameRole::Binding | NameRole::TypeReference
        if self.state.context.contains(Context::AMBIENT) =>
      {
        if role == NameRole::TypeReference && self.records_await_names() {
          self.state.await_names += 1;
        }
      }
      _ => self.record_await_name(role, offset),
    }
  }

  /// 记录一处作 `role`（IdentifierName 除外）的 `await`，只记 TypeScript `[~Await]` 中函数与命名空间
  /// 之外的，由 [`Self::check_script_top_level_await`] 在文件结束时判定：
  ///
  /// - 顶层的绑定名、类型名与类型引用在模块中总是错误：binder.go `checkContextualIdentifier` 报
  ///   TS1262，或者重新解析时 `parseIdentifier` 不接受。记入 `module_await_name`。
  /// - 引用（`await(x)` 重新解析后是 AwaitExpression）、类型引用与 [`Context::INNER_CONTAINER`]、class 字段中的
  ///   类型名使 tsc 重新解析所在的语句，计入 `await_names`。那里的绑定名合法，也不触发重新解析
  ///   （`parseBindingIdentifier` 恢复 `statementHasAwaitIdentifier`）。
  ///
  /// 命名空间声明不会重新解析（parser.go `parseModuleOrNamespaceDeclaration` 恢复
  /// `statementHasAwaitIdentifier`），体也不在顶层，其中的名称总是合法。ambient 上下文中的绑定名与
  /// 类型引用由调用方排除，整条不会重新解析的 `declare` 声明由 `Parser::declare_declaration` 在结束时
  /// 恢复。声明文件不重新解析（parser.go `parseSourceFileWorker`），不记。
  #[inline]
  pub(super) fn record_await_name(&mut self, role: NameRole, offset: u32) {
    if !self.records_await_names() {
      return;
    }
    if role == NameRole::TypeReference {
      // 箭头函数的参数也一样，它们撤销顶层名称的记录时保留这一处，见 `release_arrow_parameter_names`
      self.state.await_names += 1;
    }
    if role == NameRole::Reference {
      self.state.await_names += 1;
      if !self.state.context.contains(INSIDE_TOP_LEVEL) {
        self.reparse.top_level_reference = Some(offset);
      }
    } else if !self.state.context.contains(INSIDE_TOP_LEVEL) {
      self.state.module_await_name = offset.min(self.state.module_await_name);
    } else if role == NameRole::TypeBinding {
      self.state.await_names += 1;
    }
  }

  /// 当前位置作名称的 `await` 是否要记录，见 [`Self::record_await_name`]。
  #[inline]
  fn records_await_names(&self) -> bool {
    let excluded = Context::AWAIT
      .with(Context::FUNCTION)
      .with(Context::NAMESPACE);
    self.is_ts() && !self.is_declaration_file() && !self.state.context.contains(excluded)
  }

  /// 对象字面量的简写属性 `await`，它同时是引用。
  ///
  /// parser.go `parsePropertyName` 恢复 `statementHasAwaitIdentifier`，不重新解析，所以顶层的由 binder
  /// 报 TS1262。仍计入 `await_names`，使它与成为箭头函数参数时
  /// [`Self::release_arrow_parameter_names`] 减去的个数一致。
  #[cold]
  pub(super) fn record_shorthand_await(&mut self, offset: u32) {
    self.record_await(offset);
    let recorded = self.state.await_names;
    self.record_await_name(NameRole::Reference, offset);
    if self.state.await_names != recorded && !self.state.context.contains(INSIDE_TOP_LEVEL) {
      self.state.module_await_name = offset.min(self.state.module_await_name);
    }
  }

  /// 计算属性名 `key` 中有名称 `await`，解析它之前的个数是 `recorded`：parser.go `parsePropertyName`
  /// 恢复 `statementHasAwaitIdentifier`，顶层的由 binder 报 TS1262；`[f(() => await(1))]` 中的在箭头函数内，
  /// 合法。binder 不检查 ambient 上下文中的，它们总是合法。
  #[cold]
  #[inline(never)]
  pub(super) fn restore_computed_key_await(&mut self, recorded: u32, key: NodeId) {
    self.state.await_names = recorded;
    let excluded = INSIDE_TOP_LEVEL.with(Context::AMBIENT);
    let offset = self.ast.span(key).start;
    let top_level = self.reparse.top_level_reference;
    if !self.state.context.contains(excluded)
      && top_level.is_some_and(|reference| reference >= offset)
    {
      self.state.module_await_name = offset.min(self.state.module_await_name);
    }
  }

  /// TypeScript 的箭头函数参数已通过检查，其中还有 `await` 的记录：async 箭头函数与 `[+Await]` 中的都已
  /// 报错，AwaitExpression 也已报错，剩下的只是非 async 箭头函数参数中的名称。撤销记录，外层是 async
  /// 箭头函数的参数时因此仍然合法。
  ///
  /// parser.go `parseParametersWorker` 按箭头函数自身是否为 async 设置 await 上下文，不沿用外层的；
  /// ES2026 §15.3 的 ArrowParameters 沿用外层的 `[Await]`，JavaScript 不撤销。
  ///
  /// `first` 是 cover 括号中的第一项。`(` 之后就是 `await`，或只隔一个修饰符（`(public await)`）时，
  /// `nextIsParenthesizedArrowFunctionExpression` 在 await 上下文中判定不是箭头函数，仍是错误，保留记录；
  /// 泛型箭头函数没有这个限制。
  #[cold]
  #[inline(never)]
  pub(super) fn release_arrow_await_names(&mut self, first: Option<NodeId>) {
    let starts_with_await = first.is_some_and(|first| {
      let mut offset = self.ast.span(first).start;
      if let NodeData::ModifiedParameter {
        decorators: None, ..
      } = self.ast.data(first)
      {
        let mut lexer = self.lexer.at_offset(offset as usize);
        // 参数已解析过一次，不会出错
        if lexer.next().is_ok()
          && let Ok(name) = lexer.next()
        {
          offset = name.span.start;
        }
      }
      offset == self.state.await_offset
    });
    if self.is_ts() && !starts_with_await {
      self.state.await_offset = u32::MAX;
    }
  }

  /// 从 `start` 开始的 cover 括号成为箭头函数的参数 `scratch.list[top..]`：绑定名 `await` 不使 tsc 重新
  /// 解析，参数也不在顶层，撤销 cover 中按引用与顶层名称作的记录。默认值中的引用仍然有效。
  #[cold]
  #[inline(never)]
  pub(super) fn release_arrow_parameter_names(&mut self, start: u32, top: usize) {
    if self.state.module_await_name >= start {
      self.state.module_await_name = u32::MAX;
    }
    if self.reparse.top_level_reference >= Some(start) {
      self.reparse.top_level_reference = None;
    }
    let end = self.scratch.list.len();
    for index in top..end {
      let parameter = self.scratch.list[index];
      // 这两种参数直接按绑定名解析，没有计数
      if !matches!(
        self.ast.data(parameter),
        NodeData::RestElement { .. } | NodeData::ModifiedParameter { .. }
      ) {
        self.push_bound_names(parameter);
      }
    }
    let names = self.scratch.list[end..]
      .iter()
      .filter(|&&name| self.ast.identifier_name(name) == "await")
      .count();
    self.scratch.list.truncate(end);
    let names = u32::try_from(names).unwrap_or(u32::MAX);
    self.state.await_names = self.state.await_names.saturating_sub(names);
  }

  /// `context` 是否在 [`SourceType::Module`] 的模块顶层，即 `[+Await]` 来自模块而不是 async 函数、async
  /// 箭头或 static 块。
  fn is_module_top_level(&self, context: Context) -> bool {
    let inner = Context::FUNCTION.with(INSIDE_TOP_LEVEL);
    self.options.source_type == SourceType::Module
      && context.contains(Context::AWAIT)
      && !context.contains(inner)
  }

  /// 刚解析的计算属性名 `key`，在 [`SourceType::Module`] 的顶层含有 `await` 时要求重新解析：tsc 不因属性名
  /// 重新解析，`{ [await(1)]: 1 }` 中的仍是名称，由 binder 报 TS1262；同一条语句另有名称 `await`
  /// 时才是 AwaitExpression。这里只看源码中有没有 `await`，不必给每个 AwaitExpression 加记录。
  #[inline]
  pub(super) fn check_computed_key_await(&mut self, key: NodeId) -> Result<(), Failed> {
    if self.options.source_type == SourceType::Module
      && self.is_ts()
      && self.reparse.pass == AwaitPass::Normal
      && self.is_module_top_level(self.state.context)
      && self.ast.source_text(self.ast.span(key)).contains("await")
    {
      return Err(self.request_await_reparse());
    }
    Ok(())
  }

  /// 当前的 `[` 按前瞻开始索引签名，但参数名是 await 上下文 `context` 中的 `await`：parser.go `isIdentifier`
  /// 不接受它，`isIndexSignature` 因此不成立，按计算属性名解析（`[await: string]` 随后报 TS1109）。
  pub(super) fn at_await_expression_key(&mut self, context: Context) -> Result<bool, Failed> {
    if !context.contains(Context::AWAIT) || !self.is_await_word(self.peek_token()?) {
      return Ok(false);
    }
    if self.reparse.pass == AwaitPass::Normal && self.is_module_top_level(context) {
      return Err(self.request_await_reparse());
    }
    Ok(true)
  }

  /// 在 `[~Await]` 中解析名称 `await`，并恢复作名称的记录：tsc 不会因它重新解析所在的语句。
  fn restored_await_name(&mut self, role: NameRole) -> Result<NodeId, Failed> {
    let recorded = (self.state.await_names, self.state.module_await_name);
    let context = self.state.context.without(Context::AWAIT);
    let name = self.with_context(context, |parser| parser.identifier(role))?;
    (self.state.await_names, self.state.module_await_name) = recorded;
    Ok(name)
  }

  /// [`SourceType::Module`] 的顶层总按 `[+Await]` 解析一遍，当前 token `await` 能否作名称却取决于 tsc
  /// 是否重新解析这条语句（例如其中另有 `await(1)`）。要求从头按 tsc 的步骤解析，本次的结果作废。
  fn request_await_reparse(&mut self) -> Failed {
    self.reparse.requested = true;
    self.error(ParseErrorKind::ReservedWordAsIdentifier)
  }

  /// 枚举或命名空间的名称。parser.go `parseEnumDeclaration` 与 `parseModuleOrNamespaceDeclaration` 按
  /// `parseIdentifier` 解析它，结束时恢复 `statementHasAwaitIdentifier`；`GetThisContainer` 又停在
  /// 声明自身，所以模块顶层的 `enum await {}` 合法，await 上下文（async 函数、static 块）中的不合法。
  /// 重新解析可能包含这条声明，[`SourceType::Module`] 的第一遍因此不能判定。
  pub(super) fn container_name(&mut self) -> Result<NodeId, Failed> {
    if !self.is_await_word(self.state.current_token) {
      return self.identifier(NameRole::TypeBinding);
    }
    if self.state.context.contains(Context::AWAIT) {
      if self.reparse.pass != AwaitPass::Normal || !self.is_module_top_level(self.state.context) {
        return self.identifier(NameRole::TypeBinding);
      }
      return Err(self.request_await_reparse());
    }
    self.restored_await_name(NameRole::TypeBinding)
  }

  /// TypeScript：校验当前 token，即函数表达式的名称，拼写可能是 `await`；不消费。
  ///
  /// 与 ES2026 §15.2 FunctionExpression 的 `BindingIdentifier[~Yield, ~Await]` 不同，parser.go
  /// `parseFunctionExpression` 只为 async、generator 加上相应的上下文，不清除外层的，所以 async
  /// 函数与 static 块中的 `(function await() {})` 由 binder.go `checkContextualIdentifier` 报 TS1359。
  /// `parseBindingIdentifier` 恢复 `statementHasAwaitIdentifier`，`GetThisContainer` 停在函数表达式
  /// 自身，所以模块顶层的合法，除非语句因其他名称重新解析。
  ///
  /// 在外层上下文中校验，async 箭头函数的参数也据此判定（[`Self::record_await`]）。
  #[cold]
  #[inline(never)]
  pub(super) fn ts_await_function_name(&mut self, is_async: bool) -> Result<(), Failed> {
    let mut context = self.state.context;
    if is_async {
      context = context.with(Context::AWAIT);
    } else if self.reparse.pass == AwaitPass::Normal
      && self.is_module_top_level(self.state.context)
      && self.is_await_word(self.state.current_token)
    {
      return Err(self.request_await_reparse());
    }
    let recorded = (self.state.await_names, self.state.module_await_name);
    self.with_context(context, |parser| parser.unusual_name(NameRole::Binding))?;
    (self.state.await_names, self.state.module_await_name) = recorded;
    Ok(())
  }

  /// 函数、方法或接口成员签名的类型参数名 `await`，在签名之后、外层的上下文中调用。parser.go
  /// `parseFunctionDeclaration`、`parseMethodDeclaration`、`parseSignatureMember` 等在进入函数自身的
  /// await 上下文之前调用 `parseTypeParameters`，名称按 `parseIdentifier` 解析。约束与默认值按
  /// `parseType` 解析，不在 await 上下文中。只在 `State::await_type_name` 为真时需要调用：
  /// 逐个签名读取名称在 `type-members-ts` 中使解析 Ir 增加约 1%。
  #[cold]
  #[inline(never)]
  pub(super) fn check_type_parameter_names(
    &mut self,
    parameters: NodeRange,
    flags: FunctionFlags,
  ) -> Result<(), Failed> {
    let Some(list) = self.ast.signature_before(parameters, flags).type_parameters else {
      return Ok(());
    };
    let NodeData::TypeParameterList { parameters } = self.ast.data(list) else {
      return Ok(());
    };
    for index in 0..self.ast.children(parameters).len() {
      let parameter = self.ast.children(parameters)[index];
      let NodeData::TypeParameter { name, .. } = self.ast.data(parameter) else {
        continue;
      };
      if self.ast.identifier_name(name) != "await" {
        continue;
      }
      if self.state.context.contains(Context::AWAIT) {
        self.report_at(name, ParseErrorKind::ReservedWordAsIdentifier)?;
        continue;
      }
      let offset = self.ast.span(name).start;
      self.record_await(offset);
      self.record_await_name(NameRole::TypeBinding, offset);
    }
    Ok(())
  }

  /// `import x = …` 中的绑定名（`role` 为 [`NameRole::Binding`]），或 `=` 之后实体名的首个名称。
  ///
  /// parser.go `parseImportDeclarationOrImportEqualsDeclaration` 在 `[~Await]` 中解析它们，结束时恢复
  /// `statementHasAwaitIdentifier`，不会重新解析。所以 `await` 总能作名称，只由 binder.go
  /// `checkContextualIdentifier` 在模块顶层报 TS1262：命名空间的体与 ambient 上下文中合法，Script 要到
  /// 文件结束才知道是否为模块，记入 `module_await_name`。
  pub(super) fn import_alias_name(&mut self, role: NameRole) -> Result<NodeId, Failed> {
    let token = self.state.current_token;
    if !self.is_await_word(token) {
      return self.identifier(role);
    }
    let context = self.state.context;
    if !context.contains(Context::NAMESPACE.with(Context::AMBIENT)) {
      if self.options.source_type == SourceType::Module {
        self.report_here(ParseErrorKind::ReservedWordAsIdentifier)?;
      } else {
        let offset = &mut self.state.module_await_name;
        *offset = token.span.start.min(*offset);
      }
    }
    self.restored_await_name(role)
  }

  /// `token` 是否为 `await`，含转义的写法也算；后者是 [`TokenKind::Ident`]。字符串等其他 token 也可能
  /// 含转义，不能按标识符解码。
  pub(super) fn is_await_word(&self, token: Token) -> bool {
    token.kind == TokenKind::Await
      || (token.kind == TokenKind::Ident
        && token.contains_escape
        && decoded_name_is(self.ast.source_text(token.span), "await"))
  }

  /// 文件结束时判断 TypeScript 文件是否为模块：[`crate::SourceType::Module`]（声明文件除外），或
  /// 顶层语句（`scratch.list[top..]`）中有 [`top_level_module_indicator`]。
  ///
  /// 带恢复时，丢弃的 `import` 与 `export` 语句也算。
  pub(super) fn file_is_module(&self, top: usize) -> bool {
    (self.options.source_type == SourceType::Module && !self.is_declaration_file())
      || self.dropped_module_item()
      || top_level_module_indicator(&self.ast, &self.scratch.list[top..])
  }

  /// 文件结束时判定 TypeScript 函数之外的 `await`。`top` 是顶层语句在 `scratch.list` 中的起点。
  ///
  /// - 文件不是模块：顶层的 AwaitExpression、`for await` 与 `await using` 报
  ///   [`ParseErrorKind::AwaitExpressionAtScriptTopLevel`]（TS1375）、
  ///   [`ParseErrorKind::ForAwaitAtScriptTopLevel`]（TS1431）、
  ///   [`ParseErrorKind::AwaitUsingAtScriptTopLevel`]（TS2853），命名空间体中的报
  ///   [`ParseErrorKind::AwaitExpressionOutsideAsyncFunction`]（TS1308）、
  ///   [`ParseErrorKind::ForAwaitOutsideAsyncFunction`]（TS1103）、
  ///   [`ParseErrorKind::AwaitUsingOutsideAsyncFunction`]（TS2852），两者合起来取最早的一处，与 tsc
  ///   首个诊断一致；作名称的 `await` 合法。
  /// - 文件是模块：顶层的三种写法接受，命名空间体中的照常报错，`module_await_name` 是保留字，报最早
  ///   的一处。没有这些错误而有需要重新解析的语句时，要求按 [`Self::reparse_top_level_await`] 再解析。
  ///
  /// 模块的判定见 [`top_level_module_indicator`]，[`crate::SourceType::Module`]（`.mts`、
  /// `moduleDetection: force`）总是模块。只在出现过上述写法或重新解析时运行。
  #[cold]
  #[inline(never)]
  pub(super) fn check_script_top_level_await(&mut self, top: usize) -> Result<(), Failed> {
    if self.recovering() {
      self.report_script_top_level_await(top);
      return Ok(());
    }
    let state = &self.state;
    if !self.file_is_module(top) {
      let earliest = [
        state.top_level_await,
        state.namespace_await,
        self.reparse.script_error,
      ]
      .into_iter()
      .flatten()
      .min_by_key(|error| error.offset);
      return match earliest {
        Some(error) => Err(self.fail(error)),
        None => Ok(()),
      };
    }
    // 第一遍不区分保留字所在的语句是否要重新解析，留给 `AwaitPass::Detect`
    let undecided = self.reparse.pass == AwaitPass::Normal && state.await_names != 0;
    let reserved = (state.module_await_name != u32::MAX && !undecided).then_some(ParseError {
      offset: state.module_await_name,
      kind: ParseErrorKind::ReservedWordAsIdentifier,
    });
    let certain = [reserved, state.namespace_await]
      .into_iter()
      .flatten()
      .min_by_key(|error| error.offset);
    if let Some(error) = certain {
      return Err(self.fail(error));
    }
    self.reparse.requested = match self.reparse.pass {
      AwaitPass::Normal => undecided,
      AwaitPass::Detect => !self.reparse.spans.is_empty(),
      AwaitPass::Reparse => false,
    };
    Ok(())
  }

  /// 带恢复时的 [`Self::check_script_top_level_await`]：几种错误都报告，每种仍只有最早的一处。需要
  /// 重新解析时，这一遍的诊断会整个丢弃。
  fn report_script_top_level_await(&mut self, top: usize) {
    let state = &self.state;
    if !self.file_is_module(top) {
      [
        state.top_level_await,
        state.namespace_await,
        self.reparse.script_error,
      ]
      .into_iter()
      .flatten()
      .for_each(|error| self.record(error));
      return;
    }
    let undecided = self.reparse.pass == AwaitPass::Normal && state.await_names != 0;
    if state.module_await_name != u32::MAX && !undecided {
      self.record(ParseError {
        offset: state.module_await_name,
        kind: ParseErrorKind::ReservedWordAsIdentifier,
      });
    }
    if let Some(error) = state.namespace_await {
      self.record(error);
    }
    self.reparse.requested |= match self.reparse.pass {
      AwaitPass::Normal => undecided,
      AwaitPass::Detect => !self.reparse.spans.is_empty(),
      AwaitPass::Reparse => false,
    };
  }

  /// 第一遍解析的结果 `result` 不能确定时，从 `start`（源码开头）按 tsc 的步骤重新解析。只在
  /// TypeScript 中调用：要求了重新解析，或者第一遍失败。后者中源码没有 `await` 时原样返回。
  ///
  /// [`AwaitPass::Detect`] 与 [`AwaitPass::Reparse`] 各一遍，都从头解析整个文件，而不是替换单条语句：
  /// 声明名表、节点与 extras 都按源码顺序写入。总量仍是线性的。
  ///
  /// 第一遍的语法错误可能只因为缺少 await 上下文（`await /re/.test(x)` 中的 `/`），或者把非 async 箭头
  /// 函数的参数当作在 `[+Await]` 中。重新解析也失败时仍报第一遍的错误。
  #[cold]
  #[inline(never)]
  pub(super) fn reparse_top_level_await(
    &mut self,
    start: Checkpoint,
    result: Result<(), Failed>,
  ) -> Result<(), Failed> {
    let mut original = result.err().map(|failed| self.failure.take(failed));
    if self.reparse.requested {
      // 要求重新解析之后的错误不可信
      original = None;
    } else if let Some(error) = original {
      let source = self.ast.source();
      if !error.kind.is_syntax_error()
        || self.is_declaration_file()
        || !(source.contains("await") || source.contains('\\'))
      {
        return Err(self.fail(error));
      }
    }
    let mut result = self.await_pass(start, AwaitPass::Detect);
    if result.is_ok() && self.reparse.requested {
      result = self.await_pass(start, AwaitPass::Reparse);
    }
    result.map_err(|failed| match original {
      Some(error) => self.fail(error),
      None => failed,
    })
  }

  /// 回到 `start`，在 `[~Await]` 的顶层按 `pass` 解析整个文件。
  pub(super) fn await_pass(&mut self, start: Checkpoint, pass: AwaitPass) -> Result<(), Failed> {
    self.rewind(start);
    self.forget_failed_speculation();
    self.state.context = self.state.context.without(Context::AWAIT);
    self.reparse.pass = pass;
    self.reparse.requested = false;
    self.first_token()?;
    self.program()
  }

  /// 清除试探失败的记录：它们只在当时的 await 上下文中成立。
  pub(super) fn forget_failed_speculation(&mut self) {
    self.scratch.failed_arrows = FailedArrows::default();
    self.scratch.failed_type_arguments.clear();
  }

  /// [`AwaitPass::Detect`] 与 [`AwaitPass::Reparse`] 的顶层语句列表。TypeScript 总是严格模式，不检查
  /// 序言指令。
  #[cold]
  #[inline(never)]
  pub(super) fn await_statement_list(&mut self) -> Result<(), Failed> {
    if self.reparse.pass == AwaitPass::Detect {
      return self.detect_await_statements();
    }
    let await_context = self.state.context.with(Context::AWAIT);
    let mut next = 0;
    // 正在重新解析的一段的终点。
    let mut active: Option<u32> = None;
    let recovering = self.recovering();
    while self.state.current_token.kind != TokenKind::Eof {
      let start = self.state.current_token.span.start;
      if active.is_none()
        && let Some(span) = self.reparse.spans.get(next)
        && start >= span.start
      {
        active = Some(span.end);
      }
      if recovering {
        self.begin_item();
      }
      let statement = if active.is_some() {
        self.with_context(await_context, |parser| {
          parser.statement_list_item(BodyKind::Program)
        })
      } else {
        self.statement_list_item(BodyKind::Program)
      };
      let statement = if recovering {
        let settled = self.settle(statement, ItemList::Statements(BodyKind::Program))?;
        settled.item()
      } else {
        Some(statement?)
      };
      self.scratch.list.extend(statement);
      let end = self.state.prev_token_end;
      if let Some(span_end) = active
        && end >= span_end
      {
        next += 1;
        // 吞并了后面的语句（`await` 换行接 `x`）时，tsc 继续到下一段的终点，没有下一段就到文件末尾
        active = (end > span_end).then(|| {
          self
            .reparse
            .spans
            .get(next)
            .map_or(u32::MAX, |span| span.end)
        });
      }
    }
    Ok(())
  }

  /// 在 `[~Await]` 中解析各条顶层语句，把含名称 `await` 的记入 `AwaitReparse::spans`，相邻的合为一段
  /// （parser.go `parseToplevelStatement` 的 `possibleAwaitSpans`）。
  ///
  /// 这样的语句有语法错误时，在 `[+Await]` 中再试一次：文件是模块时 tsc 丢弃它在 `[~Await]` 中的诊断。
  ///
  /// 前两次都是试探。带恢复而两次都失败时，再在 `[~Await]` 中解析一次，记下其中的全部诊断。
  fn detect_await_statements(&mut self) -> Result<(), Failed> {
    self.reparse.spans.clear();
    let recovering = self.recovering();
    let mut previous_recorded = false;
    while self.state.current_token.kind != TokenKind::Eof {
      let start = self.state.current_token.span.start;
      let names = self.state.await_names;
      let module_name = self.state.module_await_name;
      let checkpoint = self.checkpoint();
      let mut recorded = false;
      let mut boundary = None;
      let attempt = self.speculate(|parser| parser.statement_list_item(BodyKind::Program));
      let statement = match attempt {
        Ok(statement) => Some(statement),
        Err(failed) if self.state.await_names != names && self.failure.is_syntax_error(&failed) => {
          let error = self.failure.take(failed);
          self.rewind(checkpoint);
          self.forget_failed_speculation();
          let context = self.state.context.with(Context::AWAIT);
          let retried = self.speculate(|parser| {
            parser.with_context(context, |parser| {
              parser.statement_list_item(BodyKind::Program)
            })
          });
          recorded = true;
          match retried {
            Ok(statement) => {
              boundary = self.split_statement_end(start, &error);
              self.reparse.script_error.get_or_insert(error);
              Some(statement)
            }
            Err(_) if recovering => {
              self.forget_failed_speculation();
              self.recover_statement(checkpoint)?
            }
            Err(_) => return Err(self.fail(error)),
          }
        }
        Err(_) if recovering => self.recover_statement(checkpoint)?,
        Err(failed) => return Err(failed),
      };
      self.scratch.list.extend(statement);
      recorded |= self.state.await_names != names;
      if recorded {
        // 重新解析时在 `[+Await]` 中校验，`{ [await(1)]: 1 }` 中的不再是名称
        self.state.module_await_name = module_name;
        let end = boundary.unwrap_or(self.state.prev_token_end);
        match self.reparse.spans.last_mut() {
          Some(span) if previous_recorded => span.end = end,
          _ => self.reparse.spans.push(Span { start, end }),
        }
      }
      previous_recorded = recorded && boundary.is_none();
    }
    Ok(())
  }

  /// 从 `start` 开始的语句在 `[~Await]` 中有错误 `error`、在 `[+Await]` 中合法，刚按后者解析完。tsc 的错误
  /// 恢复在语句中途结束它时，返回那一段的终点：`await { a: 1 };` 中 `await` 之后缺少分号，其余部分是
  /// 另外的语句。重新解析因此越过这一段，延伸到下一段的终点或文件末尾。
  ///
  /// 只识别缺少分号与缺少括号表达式、语句头部的 `)`。在 `{ … }`、`[ … ]` 与实参列表中出错时，
  /// `parseList`、`parseDelimitedList` 接着解析其余各项，整条语句仍是一条。
  #[cold]
  fn split_statement_end(&self, start: u32, error: &ParseError) -> Option<u32> {
    let ParseErrorKind::UnexpectedToken { expected, .. } = error.kind else {
      return None;
    };
    // 外层到内层尚未闭合的括号，`true` 表示其中只有一个表达式的圆括号
    let mut open = Vec::new();
    let mut lexer = self.lexer.at_offset(start as usize);
    let mut previous = None;
    let mut end = start;
    loop {
      let token = lexer.next().ok()?;
      if token.span.start >= error.offset {
        break;
      }
      match token.kind {
        TokenKind::LParen => open.push(!matches!(
          previous,
          Some(
            TokenKind::Ident
              | TokenKind::RParen
              | TokenKind::RBracket
              | TokenKind::Super
              | TokenKind::Import
              | TokenKind::QuestionDot
              | TokenKind::Greater
          )
        )),
        TokenKind::LBrace | TokenKind::LBracket => open.push(false),
        TokenKind::RParen | TokenKind::RBrace | TokenKind::RBracket => {
          open.pop()?;
        }
        // `await { … }` 也能开始下一个声明符，tsc 接着按 `var x = await, { … }` 解析
        TokenKind::Var | TokenKind::Const if open.is_empty() => return None,
        TokenKind::Ident
          if open.is_empty() && matches!(token.contextual, Contextual::Let | Contextual::Using) =>
        {
          return None;
        }
        // 正则表达式与模板须由 parser 重新扫描，这里不能判断
        TokenKind::Slash | TokenKind::SlashEqual | TokenKind::TemplateHead => return None,
        _ => {}
      }
      previous = Some(token.kind);
      end = token.span.end;
    }
    let split = match open.last() {
      None => expected == TokenKind::Semi,
      Some(single) => *single && expected == TokenKind::RParen,
    };
    // 其余部分自己含有 `await` 时 tsc 把它并入这一段。语句由换行结束时两者的终点相同，不会延伸
    let statement_end = self.state.prev_token_end;
    let rest = self.ast.source_text(Span {
      start: error.offset,
      end: statement_end,
    });
    (split && (rest.ends_with(';') || !rest.contains("await"))).then_some(end)
  }

  /// 试探失败的顶层语句，回到它开头的 `checkpoint` 带恢复地重新解析。
  fn recover_statement(&mut self, checkpoint: Checkpoint) -> Result<Option<NodeId>, Failed> {
    self.rewind(checkpoint);
    self.begin_item();
    let statement = self.statement_list_item(BodyKind::Program);
    let settled = self.settle(statement, ItemList::Statements(BodyKind::Program))?;
    Ok(settled.item())
  }
}

/// tsc `tsc/internal/ast/parseoptions.go` 的 `isFileProbablyExternalModule`：顶层语句 `statements` 中有
/// import 声明、`import x = require(…)`、export 声明（含带 `export` 修饰的声明与 `export import`）或
/// `export =`，或任意位置有 `import.meta`。
pub(super) fn top_level_module_indicator(ast: &Ast<'_, '_>, statements: &[NodeId]) -> bool {
  statements
    .iter()
    .any(|&statement| match ast.data(statement) {
      NodeData::ImportDeclaration { .. }
      | NodeData::ExportNamedDeclaration { .. }
      | NodeData::ExportDefaultDeclaration { .. }
      | NodeData::ExportAllDeclaration { .. }
      | NodeData::ExportAssignment { .. } => true,
      NodeData::ImportEqualsDeclaration { reference, .. } => {
        matches!(
          ast.data(reference),
          NodeData::ExternalModuleReference { .. }
        )
      }
      _ => false,
    })
    || ast
      .node_data()
      .iter()
      .any(|data| matches!(data, NodeData::ImportMeta))
}
