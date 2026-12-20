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
//! [`Context::FUNCTION`] 位，按非顶层处理（见 `Parser::enum_declaration`）。tsc 也把命名空间的体
//! 看作非顶层，但体沿用外层的 await 上下文：文件是模块时重新解析后接受，不是模块时报 TS1308、
//! TS1103、TS2852。`Context` 分不出命名空间的体，后一种情况报顶层的诊断，同样拒绝。

use super::identifier::is_name_token;
use super::{Context, Failed, ParseError, ParseErrorKind, Parser, TokenKind, UnsupportedSyntax};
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
  /// 方法）中报 `in_function`；函数之外记下 `at_top_level`，由 [`Self::check_script_top_level_await`]
  /// 在文件结束时判定，只保留最早的一处。class 的 static 块在 `[+Await]` 中，不会到这里。
  #[cold]
  pub(super) fn script_await(
    &mut self,
    in_function: ParseErrorKind,
    at_top_level: ParseErrorKind,
  ) -> Result<(), Failed> {
    if self.state.context.contains(Context::FUNCTION) {
      return Err(self.error(in_function));
    }
    if self.state.top_level_await.is_none() {
      self.state.top_level_await = Some(ParseError {
        offset: self.state.current_token.span.start,
        kind: at_top_level,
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

  /// 记录一处作名称（IdentifierName 除外）的 `await`。只记 TypeScript `[~Await]` 中函数之外的：
  /// 文件是模块时，tsc 在 await 上下文中重新解析它所在的顶层语句，结果可能不同。
  #[inline]
  pub(super) fn record_await_name(&mut self, offset: u32) {
    if self.is_ts()
      && !self
        .state
        .context
        .contains(Context::AWAIT.with(Context::FUNCTION))
    {
      self.state.await_name_offset = self.state.await_name_offset.min(offset);
    }
  }

  /// 文件结束时判定 TypeScript Script 顶层的 `await`。`top` 是顶层语句在 `scratch.list` 中的起点。
  ///
  /// - 文件不是模块：顶层的 AwaitExpression、`for await` 与 `await using` 报
  ///   [`ParseErrorKind::AwaitExpressionAtScriptTopLevel`]（TS1375）、
  ///   [`ParseErrorKind::ForAwaitAtScriptTopLevel`]（TS1431）、
  ///   [`ParseErrorKind::AwaitUsingAtScriptTopLevel`]（TS2853），取最早的一处，与 tsc 首个诊断一致；
  ///   作名称的 `await` 合法。
  /// - 文件是模块：这三种写法接受。作名称的 `await` 所在的语句 tsc 会在 await 上下文中重新解析
  ///   （`await (x)` 成为 AwaitExpression，`var await` 成为错误），一遍解析做不到，报
  ///   [`UnsupportedSyntax::TopLevelAwaitReparse`]；调用方可以改用 [`crate::SourceType::Module`]。
  ///
  /// 模块的判定见 [`top_level_module_indicator`]。`moduleDetection: force` 与 `.mts` 之类由调用方
  /// 给出 [`crate::SourceType::Module`]，那时顶层在 `[+Await]` 中，不会到这里。只在出现过上述写法时运行。
  #[cold]
  #[inline(never)]
  pub(super) fn check_script_top_level_await(&self, top: usize) -> Result<(), Failed> {
    if !top_level_module_indicator(&self.ast, &self.scratch.list[top..]) {
      return match self.state.top_level_await {
        Some(error) => Err(self.fail(error)),
        None => Ok(()),
      };
    }
    if self.state.await_name_offset != u32::MAX {
      return Err(self.fail(ParseError {
        offset: self.state.await_name_offset,
        kind: ParseErrorKind::Unsupported(UnsupportedSyntax::TopLevelAwaitReparse),
      }));
    }
    Ok(())
  }
}

/// tsc `tsc/internal/ast/parseoptions.go` 的 `isFileProbablyExternalModule`：顶层语句 `statements` 中有
/// import 声明、`import x = require(…)`、export 声明（含带 `export` 修饰的声明与 `export import`）或
/// `export =`，或任意位置有 `import.meta`。
fn top_level_module_indicator(ast: &Ast<'_, '_>, statements: &[NodeId]) -> bool {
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
