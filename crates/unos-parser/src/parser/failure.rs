//! 语法函数的出错路径。
//!
//! rustc 只把不超过 8 字节的返回值放进寄存器，`Result<NodeId, ParseError>` 有 12 字节以上，每层
//! 语法函数都要经内存返回。因此诊断存进 [`Parser`] 的一个槽，`Err` 只带零大小的 [`Failed`]：
//! `Result<NodeId, Failed>` 与 `NodeId` 一样是 4 字节。诊断在入口处由 [`FailureSlot::take`] 取回。
//!
//! 出错后不能继续解析时用 [`Parser::fail`]；其后的语法仍能照常解析时用 [`Parser::report`]，带恢复时它
//! 只记下诊断，见 [`recovery`](super::recovery)。

use super::{ParseError, ParseErrorKind, Parser};
use crate::ast::NodeId;
use std::cell::Cell;

/// 解析已失败，诊断在 [`Parser`] 的 [`FailureSlot`] 中。
///
/// 字段私有，只能由 [`Parser::fail`] 构造，所以持有它就说明槽里有诊断。
#[derive(Debug)]
#[must_use]
pub(super) struct Failed(());

const _: () = assert!(size_of::<Result<NodeId, Failed>>() == size_of::<NodeId>());

/// 最近一次失败的诊断。
///
/// 丢弃一个 [`Failed`]（前瞻、试探）不必清空：之后真正的失败会覆盖它。构造后没有立即返回时，
/// 其间不能再有别的失败。用 `Cell`，只持有 `&Parser` 的检查函数也能报错。
#[derive(Default)]
pub(super) struct FailureSlot(Cell<Option<ParseError>>);

impl FailureSlot {
  /// `failed` 对应的诊断。
  #[cold]
  pub(super) fn take(&self, failed: Failed) -> ParseError {
    let Failed(()) = failed;
    self
      .0
      .take()
      .expect("a Failed is only built with its error")
  }

  /// `failed` 的诊断是否为语法错误，而不是尚未支持或超出实现上限；诊断留在槽中。
  #[cold]
  pub(super) fn is_syntax_error(&self, failed: &Failed) -> bool {
    let Failed(()) = failed;
    let error = self.0.take();
    let syntax_error = error
      .as_ref()
      .is_some_and(|error| error.kind.is_syntax_error());
    self.0.set(error);
    syntax_error
  }
}

impl FailureSlot {
  /// `failed` 的诊断种类；诊断留在槽中。
  #[cold]
  pub(super) fn kind(&self, failed: &Failed) -> ParseErrorKind {
    let Failed(()) = failed;
    let error = self
      .0
      .take()
      .expect("a Failed is only built with its error");
    let kind = error.kind;
    self.0.set(Some(error));
    kind
  }
}

impl<const CHECK: bool, const TOKENS: bool> Parser<'_, '_, CHECK, TOKENS> {
  /// 记下诊断 `error`，返回供 `Err` 携带的标记。
  #[cold]
  #[inline(never)]
  pub(super) fn fail(&self, error: impl Into<ParseError>) -> Failed {
    self.failure.0.set(Some(error.into()));
    Failed(())
  }

  /// 位于当前 token 起点的诊断。
  #[cold]
  pub(super) fn error(&self, kind: ParseErrorKind) -> Failed {
    self.fail(ParseError {
      kind,
      offset: self.state.current_token.span.start,
    })
  }

  /// 位于 `id` 起点的诊断。
  #[cold]
  pub(super) fn error_at(&self, id: NodeId, kind: ParseErrorKind) -> Failed {
    self.fail(ParseError {
      kind,
      offset: self.ast.span(id).start,
    })
  }
}

#[cfg(test)]
mod tests {
  use super::super::{ParseErrorKind, ParseOptions, Parser};
  use bumpalo::Bump;

  // 前瞻或试探丢弃的诊断留在槽里，不能被后面真正的失败误报。
  #[test]
  fn later_failure_replaces_a_discarded_one() {
    let arena = Bump::new();
    let mut parser = Parser::<true, false>::new("a \u{1} )", &arena, ParseOptions::default());
    parser.advance().unwrap();
    assert!(parser.peek_token().is_err());
    let failed = parser.error(ParseErrorKind::ExpectedExpression);
    let error = parser.failure.take(failed);
    assert_eq!(
      (error.offset, error.kind),
      (0, ParseErrorKind::ExpectedExpression)
    );
  }
}
