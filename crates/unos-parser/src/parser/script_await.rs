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
//! 报 TS1308、TS1103、TS2852，与文件是否为模块无关。只有一种例外：文件是模块而这条顶层语句含作名称的
//! `await` 时，tsc 在 await 上下文中重新解析整条语句，体中的写法随之合法，与顶层的一样报尚未支持。
//! 这些诊断也在文件结束时报告，见 [`Parser::check_script_top_level_await`]。

use super::identifier::{NameRole, decoded_name_is, is_name_token};
use super::{
  Context, Failed, ParseError, ParseErrorKind, Parser, SourceType, Token, TokenKind,
  UnsupportedSyntax,
};
use crate::ast::{Ast, NodeData, NodeId};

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

  /// 记录一处作名称（IdentifierName 除外）的 `await`。`await_name_offset` 只记 TypeScript
  /// `[~Await]` 中函数之外的：文件是模块时，tsc 在 await 上下文中重新解析它所在的顶层语句，结果可能
  /// 不同。[`crate::SourceType::Module`] 的顶层在 `[+Await]` 中，只有命名空间的体会记下；接口成员
  /// 之类也不在 `[Await]` 中，重新解析后结果不变，不记。命名空间中的另见
  /// `Parser::module_declaration`。ambient 上下文中的绑定名与类型引用由调用方排除，整条不会重新解析的
  /// `declare` 声明由 `Parser::declare_declaration` 在结束时恢复。声明文件不重新解析（parser.go
  /// `parseSourceFileWorker`），不记。
  #[inline]
  pub(super) fn record_await_name(&mut self, offset: u32) {
    let is_ts = self.is_ts();
    let declaration_file = self.is_declaration_file();
    let script = self.options.source_type == SourceType::Script;
    let state = &mut self.state;
    state.namespace_await_name = state.namespace_await_name.min(offset);
    if is_ts
      && !declaration_file
      && !state
        .context
        .contains(Context::AWAIT.with(Context::FUNCTION))
      && (script || state.context.contains(Context::NAMESPACE))
    {
      state.await_name_offset = state.await_name_offset.min(offset);
    }
  }

  /// `import x = …` 中的绑定名（`role` 为 [`NameRole::Binding`]），或 `=` 之后实体名的首个名称。
  ///
  /// parser.go `parseImportDeclarationOrImportEqualsDeclaration` 在 `[~Await]` 中解析它们，结束时恢复
  /// `statementHasAwaitIdentifier`，不会重新解析。所以 `await` 总能作名称，只由 binder.go
  /// `checkContextualIdentifier` 在模块顶层报 TS1262：命名空间的体与 ambient 上下文中合法，Script 要到
  /// 文件结束才知道是否为模块，记入 `import_alias_await`。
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
      let offset = &mut self.state.import_alias_await;
      *offset = token.span.start.min(*offset);
    }
    let recorded = (
      self.state.await_name_offset,
      self.state.namespace_await_name,
    );
    let name = self.with_context(context.without(Context::AWAIT), |parser| {
      parser.identifier(role)
    })?;
    (
      self.state.await_name_offset,
      self.state.namespace_await_name,
    ) = recorded;
    Ok(name)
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
  /// - 文件是模块：顶层的三种写法接受。作名称的 `await` 所在的语句 tsc 会在 await 上下文中重新解析
  ///   （`await (x)` 成为 AwaitExpression，`var await` 成为错误，命名空间体中的三种写法也随之合法），
  ///   一遍解析做不到，报 [`UnsupportedSyntax::TopLevelAwaitReparse`]；否则命名空间体中的照常报错。
  ///
  /// `import x = …` 中名为 `await` 的名称在模块中是保留字，见 [`Self::import_alias_name`]。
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
    if state.import_alias_await != u32::MAX {
      return Err(self.fail(ParseError {
        offset: state.import_alias_await,
        kind: ParseErrorKind::ReservedWordAsIdentifier,
      }));
    }
    if state.await_name_offset != u32::MAX {
      return Err(self.fail(ParseError {
        offset: state.await_name_offset,
        kind: ParseErrorKind::Unsupported(UnsupportedSyntax::TopLevelAwaitReparse),
      }));
    }
    match state.namespace_await {
      Some(error) => Err(self.fail(error)),
      None => Ok(()),
    }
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
