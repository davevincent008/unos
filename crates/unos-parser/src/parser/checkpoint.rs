//! 试探回溯：O(1) 的标量水位线快照（`AGENTS.md`“Cover Grammar 优先与零成本回溯”）。
//!
//! 能用 cover grammar 一遍解析的歧义不走这里。TS/TSX 中确需试探的歧义（泛型箭头、泛型调用、
//! 类型断言与 JSX）用 [`Parser::try_parse`]：先记下 [`Checkpoint`]，试探失败就整体写回并截断。
//!
//! 快照只有标量：lexer 游标、[`State`] 的整份复制，以及 `Ast` 各数组与 `Scratch` 各栈的长度。
//! 截断能还原全部状态，依赖下面的不变量：
//! - `Ast` 的节点、extras 与两个字符串池只在末尾增长。cover grammar 用 `Ast::set_data` 原地
//!   改写的只是字面量自己的节点，它们都在字面量开始之后创建；试探若从字面量内部开始，就不能
//!   在其中改写试探开始之前的节点。
//! - `Scratch` 的各栈按递归下降使用：试探中进入的作用域、类体、标签链与子节点列表，其起点都
//!   不低于快照时的长度；作用域退出时的原地压缩（声明名表、私有名称引用）只作用于起点之上。
//!   散落在栈外的标量（声明名表的词法计数与 `exports`）随快照一起保存。
//! - 正则校验与数字解码的缓冲每次使用前清空，不需要保存。
//!
//! 失败路径不做堆分配：[`Failed`] 是 16 字节的 `Copy` 值，丢弃它没有开销。
//!
//! 目前的调用方是 TypeScript 中 `a ? (b): T => c : d` 的返回类型，见 `Parser::ambiguous_arrow`。

use super::private_names::PrivateScope;
use super::scope::DeclarationsMark;
use super::{Failed, Parser, State};
use crate::ast::AstMark;

/// 嵌套试探的层数上限。达到上限后 [`Parser::try_parse`] 不再试探、直接返回 `None`，由调用方
/// 走不试探的分支，从结构上排除嵌套试探带来的指数级回溯。以后 TypeScript 确需更深的嵌套时，
/// 再对照 tsc 的做法评估是否放宽，并补相应的反退化测试。
const MAX_SPECULATION_DEPTH: u8 = 1;

/// 解析位置的完整快照，全部是标量，大小固定，取得与写回都是 O(1)。
#[derive(Clone, Copy, Debug)]
pub(super) struct Checkpoint {
  cursor: usize,
  state: State,
  ast: AstMark,
  list: usize,
  names: usize,
  labels: usize,
  open_type_arguments: usize,
  declarations: DeclarationsMark,
  private_names: PrivateScope,
}

impl Checkpoint {
  /// 快照时 `Scratch::open_type_arguments` 的长度。
  pub(super) fn open_type_arguments(&self) -> usize {
    self.open_type_arguments
  }
}

impl<const CHECK: bool> Parser<'_, '_, CHECK> {
  /// 记下当前解析位置，见模块文档。
  pub(super) fn checkpoint(&self) -> Checkpoint {
    Checkpoint {
      cursor: self.lexer.cursor(),
      state: self.state,
      ast: self.ast.mark(),
      list: self.scratch.list.len(),
      names: self.scratch.names.len(),
      labels: self.scratch.labels.len(),
      open_type_arguments: self.scratch.open_type_arguments.len(),
      declarations: self.scratch.declarations.mark(),
      private_names: self.scratch.private_names.mark(),
    }
  }

  /// 回到 `checkpoint` 记下的位置：其后加入的节点、文本与暂存项全部丢弃。
  pub(super) fn rewind(&mut self, checkpoint: Checkpoint) {
    debug_assert!(
      self.scratch.list.len() >= checkpoint.list
        && self.scratch.names.len() >= checkpoint.names
        && self.scratch.labels.len() >= checkpoint.labels
        && self.scratch.open_type_arguments.len() >= checkpoint.open_type_arguments,
      "scratch stacks only grow between a checkpoint and its rewind"
    );
    self.lexer.reset_to(checkpoint.cursor);
    self.state = checkpoint.state;
    self.ast.truncate(checkpoint.ast);
    self.scratch.list.truncate(checkpoint.list);
    self.scratch.names.truncate(checkpoint.names);
    self.scratch.labels.truncate(checkpoint.labels);
    self
      .scratch
      .open_type_arguments
      .truncate(checkpoint.open_type_arguments);
    self.scratch.declarations.rewind(checkpoint.declarations);
    self.scratch.private_names.rewind(checkpoint.private_names);
  }

  /// 试探解析：`parse` 成功时保留结果与其后的解析位置；失败时丢弃错误、回到试探前的位置并返回
  /// `None`。已处于 [`MAX_SPECULATION_DEPTH`] 层试探中时不再试探，直接返回 `None`。
  ///
  /// 试探范围由调用方限定，越短越好（例如只到泛型箭头的 `=>`）。唯一包住函数体的是
  /// `Parser::ambiguous_arrow`：tsc 的规则要看函数体之后的 token，没有更短的判据。
  pub(super) fn try_parse<T>(
    &mut self,
    parse: impl FnOnce(&mut Self) -> Result<T, Failed>,
  ) -> Option<T> {
    if self.state.speculation_depth >= MAX_SPECULATION_DEPTH {
      #[cfg(test)]
      {
        self.hooks.refused += 1;
      }
      return None;
    }
    #[cfg(test)]
    {
      self.hooks.attempts += 1;
    }
    let checkpoint = self.checkpoint();
    self.state.speculation_depth += 1;
    match parse(self) {
      Ok(value) => {
        self.state.speculation_depth -= 1;
        Some(value)
      }
      Err(_) => {
        self.rewind(checkpoint);
        None
      }
    }
  }
}

/// 测试用的试探钩子：在每个语句列表项前试探一次，见 `tests.rs`。
#[cfg(test)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Speculation {
  /// 不试探，与正常解析相同。
  #[default]
  Off,
  /// 试探解析整条语句后人为失败并回退，再正常解析。
  Discard,
  /// 试探解析整条语句并保留结果；试探失败（或被层数上限拒绝）时再正常解析。
  Keep,
}

/// 测试钩子的设置与计数，不随快照回退。
#[cfg(test)]
#[derive(Debug, Default)]
pub(super) struct Hooks {
  pub(super) speculation: Speculation,
  /// 实际执行的试探次数。
  pub(super) attempts: usize,
  /// 因层数上限被拒绝的试探次数。
  pub(super) refused: usize,
}

#[cfg(test)]
impl<const CHECK: bool> Parser<'_, '_, CHECK> {
  /// 按 [`Hooks::speculation`] 包装一次 `statement_list_item`。
  pub(super) fn speculative_statement_list_item(
    &mut self,
    body_kind: super::statement::BodyKind,
  ) -> Result<crate::ast::NodeId, Failed> {
    match self.hooks.speculation {
      Speculation::Off => {}
      Speculation::Discard => {
        let discarded: Option<()> = self.try_parse(|parser| {
          parser.statement_list_item(body_kind)?;
          Err(parser.error(super::ParseErrorKind::ExpectedExpression))
        });
        debug_assert!(discarded.is_none());
      }
      Speculation::Keep => {
        if let Some(statement) = self.try_parse(|parser| parser.statement_list_item(body_kind)) {
          return Ok(statement);
        }
      }
    }
    self.statement_list_item(body_kind)
  }
}

#[cfg(test)]
mod tests;
