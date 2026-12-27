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
//!   parser.go 的 `reparseTopLevelAwait` 在 await 上下文中重新解析含作名称的 `await` 的顶层语句。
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

use super::identifier::{NameRole, decoded_name_is, is_name_token};
use super::{
  Context, Failed, ParseError, ParseErrorKind, Parser, SourceType, Token, TokenKind,
  UnsupportedSyntax,
};
use crate::ast::{Ast, FunctionFlags, NodeData, NodeId, NodeRange};

impl<const CHECK: bool> Parser<'_, '_, CHECK> {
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
      return Err(self.error(in_function));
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
    Err(self.fail(ParseError {
      offset,
      kind: ParseErrorKind::AwaitExpressionOutsideAsyncFunction,
    }))
  }

  /// 记录一处已通过校验、作 `role` 的 `await`（含转义写法）。
  pub(super) fn record_await_role(&mut self, role: NameRole, offset: u32) {
    // 若最终位于 async 箭头的参数中就是早期错误。
    if role != NameRole::TypeReference {
      self.record_await(offset);
    }
    self.state.await_type_name |= role == NameRole::TypeBinding;
    // ambient 上下文中的绑定名与类型引用不论文件是否为模块都合法，见 `validate_name`。
    let always_valid = self.state.context.contains(Context::AMBIENT)
      && matches!(role, NameRole::Binding | NameRole::TypeReference);
    if role != NameRole::IdentifierName && !always_valid {
      self.record_await_name(role, offset);
    }
  }

  /// 记录一处作 `role`（IdentifierName 除外）的 `await`，只记 TypeScript Script 的 `[~Await]` 中函数与
  /// 命名空间之外的，由 [`Self::check_script_top_level_await`] 在文件结束时判定：
  ///
  /// - 顶层的绑定名、类型名与类型引用在模块中总是错误：binder.go `checkContextualIdentifier` 报
  ///   TS1262，或者重新解析时 `parseIdentifier` 不接受。记入 `module_await_name`。
  /// - 引用（`await(x)` 重新解析后是 AwaitExpression）与 [`Context::INNER_CONTAINER`]、class 字段中的
  ///   名称不能确定，记入 `await_name_offset`。
  ///
  /// 命名空间声明不会重新解析（parser.go `parseModuleOrNamespaceDeclaration` 恢复
  /// `statementHasAwaitIdentifier`），体也不在顶层，其中的名称总是合法。ambient 上下文中的绑定名与
  /// 类型引用由调用方排除，整条不会重新解析的 `declare` 声明由 `Parser::declare_declaration` 在结束时
  /// 恢复。声明文件不重新解析（parser.go `parseSourceFileWorker`），不记。
  #[inline]
  pub(super) fn record_await_name(&mut self, role: NameRole, offset: u32) {
    let excluded = Context::AWAIT
      .with(Context::FUNCTION)
      .with(Context::NAMESPACE);
    if !self.is_ts()
      || self.is_declaration_file()
      || self.options.source_type == SourceType::Module
      || self.state.context.contains(excluded)
    {
      return;
    }
    let uncertain = Context::INNER_CONTAINER
      .with(Context::CLASS_FIELD)
      .with(Context::STATIC_BLOCK);
    let slot = if role == NameRole::Reference || self.state.context.contains(uncertain) {
      &mut self.state.await_name_offset
    } else {
      &mut self.state.module_await_name
    };
    *slot = offset.min(*slot);
  }

  /// 当前是否在 [`SourceType::Module`] 的模块顶层，即 `[+Await]` 来自模块而不是 async 函数、async
  /// 箭头或 static 块。
  fn at_module_top_level(&self) -> bool {
    let inner = Context::FUNCTION
      .with(Context::CLASS_FIELD)
      .with(Context::STATIC_BLOCK)
      .with(Context::INNER_CONTAINER);
    self.options.source_type == SourceType::Module
      && self.state.context.contains(Context::AWAIT)
      && !self.state.context.contains(inner)
  }

  /// 在 `[~Await]` 中解析名称 `await`，并恢复作名称的记录：tsc 不会因它重新解析所在的语句。
  fn restored_await_name(&mut self, role: NameRole) -> Result<NodeId, Failed> {
    let recorded = (self.state.await_name_offset, self.state.module_await_name);
    let context = self.state.context.without(Context::AWAIT);
    let name = self.with_context(context, |parser| parser.identifier(role))?;
    (self.state.await_name_offset, self.state.module_await_name) = recorded;
    Ok(name)
  }

  /// [`SourceType::Module`] 的 `[+Await]` 中一遍解析无从得知 tsc 是否重新解析这条语句（例如其中另有
  /// `await(1)`），当前 token `await` 能否作名称因此不能确定。
  fn unknown_await_reparse(&self) -> Failed {
    self.error(ParseErrorKind::Unsupported(
      UnsupportedSyntax::TopLevelAwaitReparse,
    ))
  }

  /// 枚举或命名空间的名称。parser.go `parseEnumDeclaration` 与 `parseModuleOrNamespaceDeclaration` 按
  /// `parseIdentifier` 解析它，结束时恢复 `statementHasAwaitIdentifier`；`GetThisContainer` 又停在
  /// 声明自身，所以模块顶层的 `enum await {}` 合法，await 上下文（async 函数、static 块）中的不合法。
  /// `nested` 表示声明不直接是顶层语句，同一条语句的其他部分可能触发重新解析。
  pub(super) fn container_name(&mut self, nested: bool) -> Result<NodeId, Failed> {
    if !self.is_await_word(self.state.current_token) {
      return self.identifier(NameRole::TypeBinding);
    }
    if self.state.context.contains(Context::AWAIT) {
      if !self.at_module_top_level() {
        return self.identifier(NameRole::TypeBinding);
      }
      if nested {
        return Err(self.unknown_await_reparse());
      }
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
    } else if self.at_module_top_level() && self.is_await_word(self.state.current_token) {
      return Err(self.unknown_await_reparse());
    }
    let recorded = (self.state.await_name_offset, self.state.module_await_name);
    self.with_context(context, |parser| parser.unusual_name(NameRole::Binding))?;
    (self.state.await_name_offset, self.state.module_await_name) = recorded;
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
        return Err(self.error_at(name, ParseErrorKind::ReservedWordAsIdentifier));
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
        return Err(self.error(ParseErrorKind::ReservedWordAsIdentifier));
      }
      let offset = &mut self.state.module_await_name;
      *offset = token.span.start.min(*offset);
    }
    self.restored_await_name(role)
  }

  /// `token` 是否为 `await`，含转义的写法也算。
  pub(super) fn is_await_word(&self, token: Token) -> bool {
    token.kind == TokenKind::Await
      || (token.contains_escape && decoded_name_is(self.ast.source_text(token.span), "await"))
  }

  /// 文件结束时判断 TypeScript 文件是否为模块：[`crate::SourceType::Module`]（声明文件除外），或
  /// 顶层语句（`scratch.list[top..]`）中有 [`top_level_module_indicator`]。
  pub(super) fn file_is_module(&self, top: usize) -> bool {
    (self.options.source_type == SourceType::Module && !self.is_declaration_file())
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
  ///   的一处。没有这些错误而有 `await_name_offset` 时，tsc 会在 await 上下文中重新解析那条语句
  ///   （`await (x)` 成为 AwaitExpression），一遍解析做不到，报
  ///   [`UnsupportedSyntax::TopLevelAwaitReparse`]。
  ///
  /// 模块的判定见 [`top_level_module_indicator`]，[`crate::SourceType::Module`]（`.mts`、
  /// `moduleDetection: force`）总是模块：那时顶层在 `[+Await]` 中，只有命名空间的体会到这里。只在出现过
  /// 上述写法时运行。
  #[cold]
  #[inline(never)]
  pub(super) fn check_script_top_level_await(&self, top: usize) -> Result<(), Failed> {
    let state = &self.state;
    if !self.file_is_module(top) {
      let earliest = match (state.top_level_await, state.namespace_await) {
        (Some(a), Some(b)) => Some(if a.offset <= b.offset { a } else { b }),
        (a, b) => a.or(b),
      };
      return match earliest {
        Some(error) => Err(self.fail(error)),
        None => Ok(()),
      };
    }
    let reserved = (state.module_await_name != u32::MAX).then_some(ParseError {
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
    if state.await_name_offset != u32::MAX {
      return Err(self.fail(ParseError {
        offset: state.await_name_offset,
        kind: ParseErrorKind::Unsupported(UnsupportedSyntax::TopLevelAwaitReparse),
      }));
    }
    Ok(())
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
