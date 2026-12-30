//! 出错后继续解析，见 [`crate::syntax::parse_recovering`]。
//!
//! 只有带恢复的一遍（[`Parser::recovering`]）用到这里。照常解析失败后才从头再走这一遍，它总是
//! `Parser<true, true>`：[`Parser::recovering`] 先判断 `TOKENS`，`Parser<_, false>` 中没有恢复的代码，
//! 不保留 token 的解析不为它付出指令。
//!
//! 诊断分两种：
//!
//! - 不用猜测就能继续，例如语法完整、只违反早期错误：[`Parser::report`] 记下诊断，解析照常继续。留下
//!   的节点因此可以是合法源码中没有的组合。节点中没有位置存放的部分照常解析后丢弃
//!   （[`Parser::discard`]）。
//! - 无法继续：仍返回 [`Failed`]，由最近的列表接住（[`Parser::settle`]）。出错的那一项整个丢弃，再
//!   跳到能继续的位置（[`Parser::skip_to_next_item`]）。
//!
//! 试探按有没有错误选择读法，所以试探中（[`Attempt`]）不记录也不恢复，行为与照常解析相同；诊断因此
//! 不随 [`Checkpoint`] 回退。
//!
//! 每一项至多失败一次，跳过只向前进。计算未闭合的括号要重读这一项的 token，总量不超过源码长度乘以
//! 嵌套层数。没有结束的正则另有次数限制，见 [`FailedRegexps`]。

use super::checkpoint::Checkpoint;
use super::lexer::Rescan;
use super::names::duplicate_names;
use super::statement::BodyKind;
use super::{AwaitPass, Context, Failed, ParseError, ParseErrorKind, Parser, TokenKind};
use crate::ast::{NodeId, source_offset};
use std::cell::Cell;
use std::ops::Range;

/// 正在进行的试探。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Attempt {
  /// 不在试探中。
  None,
  /// 试探一种读法，见 [`Parser::speculate`]。只在 `TOKENS` 为真时记下，否则与 `None` 不分。
  Reading,
  /// TypeScript：试探表达式中的类型实参，可以嵌套，见 `Parser::type_arguments_in_expression`。
  TypeArguments,
}

impl Attempt {
  /// 是否在表达式中的类型实参之内。
  #[inline]
  pub(super) fn is_type_arguments(self) -> bool {
    self == Self::TypeArguments
  }
}

/// 带恢复的一遍所用的状态，不随 [`Checkpoint`] 回退。
#[derive(Default)]
pub(super) struct Recovery {
  diagnostics: Diagnostics,
  /// 正在解析的各层列表项开始时的位置，由外到内。放在堆上，不占用递归路径的栈帧。
  items: Vec<Checkpoint>,
  /// 出错的列表项中尚未闭合的括号，每次使用前清空。
  brackets: Brackets,
  failed_regexps: FailedRegexps,
  /// 丢弃过函数之外的语句，顶层的声明因此可能不全。
  dropped: bool,
  /// 丢弃过以 `import` 或 `export` 开头的顶层语句。
  dropped_module_item: bool,
}

impl Recovery {
  /// 记下一条诊断。
  #[cold]
  #[inline(never)]
  pub(super) fn record(&self, error: ParseError) {
    debug_assert!(error.kind.is_syntax_error(), "limits end the parse");
    self.diagnostics.push(error);
  }

  /// 是否丢弃过函数之外的语句。此时找不到顶层的声明不一定是错误。
  pub(super) fn dropped(&self) -> bool {
    self.dropped
  }
}

/// 按报告顺序收集的诊断。用 `Cell`，只持有 `&Parser` 的检查函数也能报告。
#[derive(Default)]
struct Diagnostics {
  list: Cell<Vec<ParseError>>,
  /// 报告过的次数，含后来合并掉的。
  reported: Cell<usize>,
  /// 上次合并后的个数。
  compacted: Cell<usize>,
}

impl Diagnostics {
  /// 少于这个数目时不合并。
  const COMPACT_MIN: usize = 1024;

  fn push(&self, error: ParseError) {
    let mut list = self.list.take();
    list.push(error);
    // 同一处冲突可能在每层作用域各报告一次（见 `scope` 模块），个数翻倍时合并一次，占用的内存
    // 因此与不同位置的个数成正比。
    if list.len() >= Self::COMPACT_MIN.max(2 * self.compacted.get()) {
      sort_and_deduplicate(&mut list);
      self.compacted.set(list.len());
    }
    self.list.set(list);
    self.reported.set(self.reported.get() + 1);
  }
}

/// 按位置排序，同一位置只留最先报告的一条：一处错误常在同一个 token 上连带出别的错误（parser.go
/// `parseErrorAtRange` 同样不在上一条诊断的起点再报告）。
fn sort_and_deduplicate(list: &mut Vec<ParseError>) {
  list.sort_by_key(|error| error.offset);
  list.dedup_by_key(|error| error.offset);
}

/// 同一行中没有结束的正则。
///
/// 正则没有结束时要扫到行末才知道，逐个扫描的用时与行长的平方成正比。同一行失败 [`Self::LIMIT`] 次之后，
/// 这一行余下的 `/` 都当作没有结束的正则，不再扫描；其中合法的正则也会被报告。
#[derive(Default)]
struct FailedRegexps {
  /// 从第一个没有结束的正则到这一行的末尾。
  line: Range<u32>,
  count: u8,
}

impl FailedRegexps {
  const LIMIT: u8 = 8;

  /// 是否不再扫描 `start` 处的正则。
  fn exhausted(&self, start: u32) -> bool {
    self.count >= Self::LIMIT && self.line.contains(&start)
  }

  /// 记下 `source` 中 `start` 处的正则没有结束。
  fn add(&mut self, source: &str, start: u32) {
    if self.line.contains(&start) {
      self.count += 1;
      return;
    }
    let rest = &source[start as usize..];
    let length = rest.find(LINE_TERMINATORS).unwrap_or(rest.len());
    self.line = start..start + source_offset(length);
    self.count = 1;
  }
}

/// 可以逐项恢复的列表，决定跳到哪里继续。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ItemList {
  /// 语句列表。
  Statements(BodyKind),
  /// `switch` 的 `case` 与 `default` 子句。
  Clauses,
}

impl ItemList {
  /// `kind` 是否结束这个列表。
  fn at_end(self, kind: TokenKind) -> bool {
    match self {
      Self::Statements(body_kind) => body_kind.at_end(kind),
      Self::Clauses => kind == TokenKind::RBrace,
    }
  }
}

/// 未闭合的括号，由外到内。
#[derive(Default)]
struct Brackets {
  stack: Vec<TokenKind>,
  /// `stack` 中 `{` 与 `${` 的个数。
  braces: usize,
}

impl Brackets {
  fn clear(&mut self) {
    self.stack.clear();
    self.braces = 0;
  }

  /// 读过一个 token。闭括号只弹出与它配对的一层；`}` 与模板的后续各段另外弹出其中没有闭合的 `(` 与
  /// `[`。没有配对的闭括号不改变状态。
  fn read(&mut self, kind: TokenKind) {
    match kind {
      TokenKind::LParen | TokenKind::LBracket => self.stack.push(kind),
      TokenKind::LBrace | TokenKind::TemplateHead => {
        self.stack.push(kind);
        self.braces += 1;
      }
      TokenKind::RParen => {
        self.stack.pop_if(|open| *open == TokenKind::LParen);
      }
      TokenKind::RBracket => {
        self.stack.pop_if(|open| *open == TokenKind::LBracket);
      }
      TokenKind::RBrace | TokenKind::TemplateMiddle | TokenKind::TemplateTail
        if self.braces != 0 =>
      {
        while let Some(open) = self.stack.pop() {
          if matches!(open, TokenKind::LBrace | TokenKind::TemplateHead) {
            break;
          }
        }
        self.braces -= 1;
        if kind == TokenKind::TemplateMiddle {
          self.read(TokenKind::TemplateHead);
        }
      }
      _ => {}
    }
  }

  /// 最内层的 `{` 是否为模板的 `${`，即下一个 `}` 继续这个模板。
  fn in_template(&self) -> bool {
    let brace = |open: &&TokenKind| matches!(open, TokenKind::LBrace | TokenKind::TemplateHead);
    self.braces != 0 && self.stack.iter().rev().find(brace) == Some(&TokenKind::TemplateHead)
  }
}

impl<const CHECK: bool, const TOKENS: bool> Parser<'_, '_, CHECK, TOKENS> {
  /// 是否记下诊断并继续解析。试探中总是否。
  #[inline]
  pub(super) fn recovering(&self) -> bool {
    TOKENS && self.recovery.is_some() && self.state.attempt == Attempt::None
  }

  /// 在试探中运行 `parse`：其中的错误只表示这种读法不成立。
  #[cfg_attr(not(debug_assertions), inline(always))]
  pub(super) fn speculate<T>(&mut self, parse: impl FnOnce(&mut Self) -> T) -> T {
    if !TOKENS {
      return parse(self);
    }
    let outer = self.state.attempt;
    if outer == Attempt::None {
      self.state.attempt = Attempt::Reading;
    }
    let result = parse(self);
    self.state.attempt = outer;
    result
  }

  /// 报告一处不妨碍继续解析的错误：带恢复时记下并返回 `Ok`，否则与 [`Self::fail`] 相同。
  ///
  /// 返回 `Ok` 之后解析照常继续，所以调用处之后的状态与语法树必须仍然完整。
  #[inline]
  pub(super) fn report(&self, error: impl Into<ParseError>) -> Result<(), Failed> {
    if self.recovering() {
      self.record(error.into());
      return Ok(());
    }
    Err(self.fail(error))
  }

  /// [`Self::report`]，位置是 `id` 的起点。
  #[inline]
  pub(super) fn report_at(&self, id: NodeId, kind: ParseErrorKind) -> Result<(), Failed> {
    if self.recovering() {
      let offset = self.ast.span(id).start;
      self.record(ParseError { kind, offset });
      return Ok(());
    }
    Err(self.error_at(id, kind))
  }

  /// [`Self::report`]，位置是当前 token 的起点。
  #[inline]
  pub(super) fn report_here(&self, kind: ParseErrorKind) -> Result<(), Failed> {
    if self.recovering() {
      let offset = self.state.current_token.span.start;
      self.record(ParseError { kind, offset });
      return Ok(());
    }
    Err(self.error(kind))
  }

  /// 报告 `ids`（按源码顺序）中的重复名称，`first` 是其中最早的一个。带恢复时报告全部重复项，名称的
  /// 字节由 `name` 取得。
  #[cold]
  pub(super) fn report_duplicate_names<'n>(
    &self,
    first: NodeId,
    ids: &[NodeId],
    kind: ParseErrorKind,
    name: impl Fn(NodeId) -> &'n [u8],
  ) -> Result<(), Failed> {
    self.report_at(first, kind)?;
    for id in duplicate_names(ids, name) {
      self.report_at(id, kind)?;
    }
    Ok(())
  }

  /// 解析一段已报告过、语法树中没有位置存放的代码，丢弃其中的节点。token 与注释仍然保留。
  #[cold]
  pub(super) fn discard<T>(
    &mut self,
    parse: impl FnOnce(&mut Self) -> Result<T, Failed>,
  ) -> Result<(), Failed> {
    let checkpoint = self.checkpoint();
    parse(self)?;
    self.abandon(&checkpoint);
    Ok(())
  }

  /// 失败之后其实可以继续：带恢复时记下 `failed` 的诊断并返回 `Ok`，否则原样返回。
  #[inline]
  pub(super) fn tolerate(&self, failed: Failed) -> Result<(), Failed> {
    if self.recovering() && self.failure.is_syntax_error(&failed) {
      self.record(self.failure.take(failed));
      return Ok(());
    }
    Err(failed)
  }

  /// 正在恢复时的 [`Recovery`]，见 [`Self::recovering`]。检查函数已可变借用 `Parser` 的其他字段时，
  /// 先取出它再报告。
  #[inline]
  pub(super) fn active_recovery(&self) -> Option<&Recovery> {
    if self.recovering() {
      self.recovery.as_deref()
    } else {
      None
    }
  }

  /// 记下一条诊断。
  #[cold]
  pub(super) fn record(&self, error: ParseError) {
    if let Some(recovery) = &self.recovery {
      recovery.record(error);
    }
  }

  /// 是否丢弃过以 `import` 或 `export` 开头的顶层语句：没有这处错误时文件本是模块。
  pub(super) fn dropped_module_item(&self) -> bool {
    TOKENS
      && self
        .recovery
        .as_ref()
        .is_some_and(|recovery| recovery.dropped_module_item)
  }

  /// 至今报告过的诊断数。
  pub(super) fn reported(&self) -> usize {
    match &self.recovery {
      Some(recovery) if TOKENS => recovery.diagnostics.reported.get(),
      _ => 0,
    }
  }

  /// 丢弃全部诊断与记录，准备重新解析。
  pub(super) fn restart_recovery(&mut self) {
    if let Some(recovery) = &mut self.recovery {
      **recovery = Recovery::default();
    }
  }

  /// 取出全部诊断，按位置排序。
  pub(super) fn take_diagnostics(&mut self) -> Vec<ParseError> {
    let Some(recovery) = &mut self.recovery else {
      return Vec::new();
    };
    let mut list = recovery.diagnostics.list.take();
    sort_and_deduplicate(&mut list);
    list
  }

  /// 读入源码的第一个 token。它的词法错误带恢复时记下并越过。
  pub(super) fn first_token(&mut self) -> Result<(), Failed> {
    let start = self.lexer.cursor();
    match self.advance() {
      Ok(()) => Ok(()),
      Err(failed) => self.skip_lexical_error(failed, start),
    }
  }

  /// 消费语句末尾的 `;`。下一个 token 的词法错误不属于这条语句，带恢复时记下并越过。
  #[inline]
  pub(super) fn advance_past_semicolon(&mut self) -> Result<(), Failed> {
    if !TOKENS {
      return self.advance();
    }
    match self.advance() {
      Ok(()) => Ok(()),
      Err(failed) => self.skip_lexical_error(failed, self.state.prev_token_end as usize),
    }
  }

  /// 从 `start` 读入下一个 token 时有词法错误 `failed`：带恢复时记下它，读入其后的 token。
  #[cold]
  fn skip_lexical_error(&mut self, failed: Failed, start: usize) -> Result<(), Failed> {
    self.tolerate(failed)?;
    self.lexer.reset_to(start);
    self.next_valid_token();
    Ok(())
  }

  /// 记下列表项开始的位置，供 [`Self::settle`] 使用；两者成对调用。
  #[cold]
  #[inline(never)]
  pub(super) fn begin_item(&mut self) {
    let checkpoint = self.checkpoint();
    if let Some(recovery) = &mut self.recovery {
      recovery.items.push(checkpoint);
    }
  }

  /// `list` 中的一项解析完毕：成功时返回它；失败时记下诊断、丢弃这一项并跳到能继续的位置，返回
  /// `None`。
  ///
  /// 超出实现上限时不恢复。这一项从源码末尾开始，即列表缺少结束的 `}` 时，外层同样不完整，继续向外
  /// 返回。
  #[cold]
  #[inline(never)]
  pub(super) fn settle(
    &mut self,
    item: Result<NodeId, Failed>,
    list: ItemList,
  ) -> Result<Option<NodeId>, Failed> {
    let start = self
      .recovery
      .as_mut()
      .and_then(|recovery| recovery.items.pop());
    let failed = match item {
      Ok(item) => return Ok(Some(item)),
      Err(failed) => failed,
    };
    let error = self.failure.take(failed);
    let Some(start) = start.filter(|_| error.kind.is_syntax_error()) else {
      return Err(self.fail(error));
    };
    self.record(error);
    if start.state().current_token.kind == TokenKind::Eof {
      return Err(self.fail(error));
    }
    // 出错的语句含名称 `await` 时，错误可能只因为它在 `[~Await]` 中，见 `script_await` 模块。
    if self.reparse.pass == AwaitPass::Normal && self.state.await_names != start.state().await_names
    {
      self.reparse.requested = true;
    }
    self.abandon(&start);
    let first = start.state().current_token;
    if let Some(recovery) = &mut self.recovery {
      recovery.dropped |= !self.state.context.contains(Context::FUNCTION);
      recovery.dropped_module_item |= list == ItemList::Statements(BodyKind::Program)
        && matches!(first.kind, TokenKind::Import | TokenKind::Export);
    }
    self.skip_to_next_item(first.span.start, list);
    Ok(None)
  }

  /// 丢弃从 `start` 开始的一项之后，跳到 `list` 能继续解析的位置：
  ///
  /// - 列表的结束 token，或这一项末尾的 `;` 之后；
  /// - 括号都已闭合时，行首能开始新的一项的 token；
  /// - `(` 或 `[` 没有闭合时，`;` 或 `}` 之后的行首，以及行首只能开始语句的关键字：`foo(` 没有写完时
  ///   不再向后找 `)`。
  ///
  /// `{` 没有闭合时不停下。出错的 token 还没有消费，它自己就可能是继续的位置；没有消费过任何 token
  /// 时至少跳过一个，保证向前进。
  fn skip_to_next_item(&mut self, start: u32, list: ItemList) {
    let mut brackets = self.take_brackets(start);
    let last = self.ast.tokens().last().copied();
    let mut advanced = last.is_some_and(|last| last.span.start >= start);
    // 前进时遇到词法错误：当前 token 已经消费，下一个还没有读到。
    let consumed = last.is_some_and(|last| last.span.start == self.state.current_token.span.start);
    let cursor = match last {
      Some(last) if consumed => last.span.end,
      _ => self.state.current_token.span.end,
    };
    // 重新扫描正则与模板失败时，游标停在当前 token 之内。
    self.lexer.reset_to(cursor as usize);
    if consumed {
      self.next_valid_token();
    }
    // 上一个 token 是 `;` 或 `}`。
    let mut boundary = false;
    loop {
      let token = self.state.current_token;
      if token.kind == TokenKind::Eof {
        break;
      }
      if brackets.braces == 0 {
        let balanced = brackets.stack.is_empty();
        let at_line_start = token.line_break_before;
        if list.at_end(token.kind) && (token.kind == TokenKind::RBrace || balanced || at_line_start)
        {
          break;
        }
        let resumes = match list {
          ItemList::Statements(_) if balanced || boundary => {
            at_line_start && starts_statement(token.kind)
          }
          ItemList::Statements(_) => at_line_start && is_statement_keyword(token.kind),
          ItemList::Clauses => {
            matches!(token.kind, TokenKind::Case | TokenKind::Default)
              && (balanced || at_line_start)
          }
        };
        if advanced && resumes {
          break;
        }
        if token.kind == TokenKind::Semi && balanced && matches!(list, ItemList::Statements(_)) {
          self.skip_token();
          break;
        }
      }
      if token.kind == TokenKind::RBrace && brackets.in_template() {
        // 模板没有结束：余下的源码都是它的文本。
        if self.rescan_current(Rescan::TemplateContinuation).is_err() {
          self.skip_to_end();
          break;
        }
      } else if matches!(token.kind, TokenKind::Slash | TokenKind::SlashEqual)
        && self
          .ast
          .tokens()
          .last()
          .is_none_or(|last| precedes_regexp(last.kind))
        && self.rescan_regexp().is_err()
      {
        self.lexer.reset_to(token.span.end as usize);
      }
      let kind = self.state.current_token.kind;
      brackets.read(kind);
      boundary = matches!(kind, TokenKind::Semi | TokenKind::RBrace);
      self.skip_token();
      advanced = true;
    }
    if let Some(recovery) = &mut self.recovery {
      recovery.brackets = brackets;
    }
  }

  /// 把当前的 `/` 或 `/=` 重新扫描为正则。带恢复时限制失败的次数，见 [`FailedRegexps`]。
  pub(super) fn rescan_regexp(&mut self) -> Result<(), Failed> {
    if !TOKENS || self.recovery.is_none() {
      return self.rescan_current(Rescan::RegExp);
    }
    let start = self.state.current_token.span.start;
    let exhausted = |recovery: &Recovery| recovery.failed_regexps.exhausted(start);
    if self.recovery.as_deref().is_some_and(exhausted) {
      return Err(self.fail(ParseError {
        offset: start,
        kind: ParseErrorKind::UnterminatedRegExp,
      }));
    }
    let result = self.rescan_current(Rescan::RegExp);
    if result.is_err()
      && let Some(recovery) = &mut self.recovery
    {
      recovery.failed_regexps.add(self.ast.source(), start);
    }
    result
  }

  /// 从 `start` 起已消费的 token 中尚未闭合的括号。
  fn take_brackets(&mut self, start: u32) -> Brackets {
    let mut brackets = match &mut self.recovery {
      Some(recovery) => std::mem::take(&mut recovery.brackets),
      None => Brackets::default(),
    };
    brackets.clear();
    let tokens = self.ast.tokens();
    let first = tokens.partition_point(|token| token.span.start < start);
    for token in &tokens[first..] {
      brackets.read(token.kind);
    }
    brackets
  }

  /// 消费当前 token 并读入下一个，不报告其间的词法错误。
  fn skip_token(&mut self) {
    self.commit_token();
    self.next_valid_token();
  }

  /// 从游标起读入下一个 token，跳过不能构成 token 的字符，不报告词法错误。
  fn next_valid_token(&mut self) {
    let start = self.lexer.cursor();
    let mut from = start;
    let mut token = self.state.current_token;
    while let Err(error) = self.lexer.next_into(&mut token) {
      from = resume_offset(self.ast.source(), from, error.into());
      self.lexer.reset_to(from);
    }
    if from != start {
      let skipped = &self.ast.source()[start..token.span.start as usize];
      token.line_break_before |= skipped.contains(LINE_TERMINATORS);
    }
    self.state.current_token = token;
  }

  /// 余下的源码都不再解析，当前 token 换成源码末尾的 `Eof`。
  pub(super) fn skip_to_end(&mut self) {
    let skipped = &self.ast.source()[self.state.prev_token_end as usize..];
    let line_break = skipped.contains(LINE_TERMINATORS);
    self.lexer.reset_to(self.ast.source().len());
    self.next_valid_token();
    self.state.current_token.line_break_before |= line_break;
  }
}

/// 行终止符（ES2026 §12.3）。
const LINE_TERMINATORS: [char; 4] = ['\n', '\r', '\u{2028}', '\u{2029}'];

/// 从 `from` 起扫描 token 时遇到词法错误 `error`，返回继续扫描的位置，总在 `from` 之后。
///
/// 多数错误从出错的字符之后继续。未结束的注释与模板一直延伸到源码末尾；字符串中的错误转义越过整个
/// 字符串，其余内容不会被当作代码。
fn resume_offset(source: &str, from: usize, error: ParseError) -> usize {
  let at = from.max(error.offset as usize);
  match error.kind {
    ParseErrorKind::UnterminatedBlockComment | ParseErrorKind::UnterminatedTemplate => source.len(),
    // 换行本身不是错误，留下它才知道下一个 token 在行首。
    ParseErrorKind::NewlineInStringLiteral => at,
    _ => {
      let rest = &source[at..];
      string_end(&source[from..], at - from)
        .map_or_else(
          || at + rest.chars().next().map_or(0, char::len_utf8),
          |end| from + end,
        )
        .min(source.len())
    }
  }
}

/// `source` 去掉开头的空白与注释后是字符串字面量，且 `error` 在其中时，返回它结束的位置：引号之后，
/// 或没有引号时的行终止符处。
fn string_end(source: &str, error: usize) -> Option<usize> {
  let mut at = 0;
  let quote = loop {
    let rest = &source[at..];
    let ch = rest.chars().next()?;
    match ch {
      '"' | '\'' => break ch,
      '/' if rest.starts_with("//") => at += rest.find(LINE_TERMINATORS)?,
      '/' if rest.starts_with("/*") => at += rest.find("*/")? + 2,
      '\u{FEFF}' => at += ch.len_utf8(),
      _ if ch.is_whitespace() => at += ch.len_utf8(),
      _ => return None,
    }
  };
  if at >= error {
    return None;
  }
  let content = at + 1;
  let mut chars = source[content..].char_indices();
  while let Some((offset, ch)) = chars.next() {
    match ch {
      '\\' => {
        chars.next();
      }
      '\n' | '\r' => return Some(content + offset),
      _ if ch == quote => return Some(content + offset + 1),
      _ => {}
    }
  }
  Some(source.len())
}

/// 行首的 `kind` 能否开始一条新的语句。能延续上一行表达式的 token（`(`、`[`、模板与运算符）不算，
/// `else`、`catch`、`case` 等只能接在别的语法之后的也不算。
fn starts_statement(kind: TokenKind) -> bool {
  is_statement_keyword(kind)
    || matches!(
      kind,
      TokenKind::Await
        | TokenKind::Class
        | TokenKind::Delete
        | TokenKind::False
        | TokenKind::Function
        | TokenKind::Import
        | TokenKind::New
        | TokenKind::Null
        | TokenKind::Super
        | TokenKind::This
        | TokenKind::True
        | TokenKind::Typeof
        | TokenKind::Void
        | TokenKind::Yield
        | TokenKind::Ident
        | TokenKind::PrivateName
        | TokenKind::At
        | TokenKind::String
        | TokenKind::Number
        | TokenKind::BigInt
        | TokenKind::LBrace
        | TokenKind::Bang
        | TokenKind::Tilde
        | TokenKind::PlusPlus
        | TokenKind::MinusMinus
    )
}

/// `kind` 是否为只能开始语句、不会出现在表达式中的关键字。`function`、`class` 与 `import` 都可以开始
/// 表达式。
fn is_statement_keyword(kind: TokenKind) -> bool {
  matches!(
    kind,
    TokenKind::Break
      | TokenKind::Const
      | TokenKind::Continue
      | TokenKind::Debugger
      | TokenKind::Do
      | TokenKind::Enum
      | TokenKind::Export
      | TokenKind::For
      | TokenKind::If
      | TokenKind::Return
      | TokenKind::Switch
      | TokenKind::Throw
      | TokenKind::Try
      | TokenKind::Var
      | TokenKind::While
      | TokenKind::With
  )
}

/// 跳过源码时，`kind` 之后的 `/` 是否开始正则字面量，而不是除号。`)` 与 `}` 之后两者都可能，按除号
/// 处理；`<` 之后是 JSX 的结束标签。
fn precedes_regexp(kind: TokenKind) -> bool {
  !matches!(
    kind,
    TokenKind::Ident
      | TokenKind::PrivateName
      | TokenKind::String
      | TokenKind::Number
      | TokenKind::BigInt
      | TokenKind::RegExp
      | TokenKind::NoSubstitutionTemplate
      | TokenKind::TemplateTail
      | TokenKind::This
      | TokenKind::Super
      | TokenKind::Null
      | TokenKind::True
      | TokenKind::False
      | TokenKind::RParen
      | TokenKind::RBracket
      | TokenKind::RBrace
      | TokenKind::PlusPlus
      | TokenKind::MinusMinus
      | TokenKind::Less
      | TokenKind::JsxText
  )
}
