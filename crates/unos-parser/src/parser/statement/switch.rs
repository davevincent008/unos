use super::BodyKind;
use crate::ast::{NodeData, NodeId, NodeRange};
use crate::parser::recovery::{ItemList, Settled};
use crate::parser::{Context, Failed, ParseError, ParseErrorKind, Parser, TokenKind};

impl<const CHECK: bool, const TOKENS: bool> Parser<'_, '_, CHECK, TOKENS> {
  /// ES2026 §14.12 SwitchStatement：`switch ( Expression ) CaseBlock`，CaseBlock 为
  /// `{ CaseClauses? DefaultClause? CaseClauses? }`。
  ///
  /// - 至多一个 `default`：JavaScript 由文法保证；tsc 照常解析多个 `default`，由 checker 的
  ///   `checkSwitchStatement` 用 `grammarErrorOnNode` 对第二个报 TS1113。两种模式都报
  ///   [`ParseErrorKind::DuplicateDefaultClause`]，位置是第二个 `default`。
  /// - 整个 CaseBlock 是一个词法作用域（§14.12.1）：各子句的词法声明互相查重，var 名继续
  ///   上传给外层，与块语句共用 `scope` 模块。
  /// - 不带标签的 `break` 在 CaseBlock 内合法，`continue` 仍需外层循环（§14.8.1、§14.9.1）。
  ///   判别式不在 CaseBlock 内。
  ///
  /// CaseBlock 中不以 `case`、`default` 开头的 token 报 `UnexpectedToken { expected: Case }`
  /// （tsc `parseList(PCSwitchClauses, …)` 的 TS1130）。TypeScript main
  /// `tsc/internal/parser/parser.go` 的 `parseSwitchStatement`、`parseCaseBlock`。
  pub(super) fn switch_statement(&mut self) -> Result<NodeId, Failed> {
    self.with_nesting_depth(|parser| {
      let start = parser.expect(TokenKind::Switch)?.start;
      let discriminant = parser.parenthesized_condition()?;
      parser.expect(TokenKind::LBrace)?;
      let cases =
        parser.with_context(parser.state.context.with(Context::SWITCH), Self::case_block)?;
      parser.close_brace()?;
      Ok(parser.finish(
        start,
        NodeData::SwitchStatement {
          discriminant,
          cases,
        },
      ))
    })
  }

  /// CaseBlock 中 `{` 与 `}` 之间的子句，不消费 `}`。带恢复时丢弃出错的子句，见 `recovery` 模块。
  fn case_block(&mut self) -> Result<NodeRange, Failed> {
    let top = self.scratch.list.len();
    let scope = self.enter_scope();
    let mut has_default = false;
    let recovering = self.recovering();
    while self.state.current_token.kind != TokenKind::RBrace {
      if recovering {
        self.begin_item();
      }
      let clause = self.switch_clause(&mut has_default);
      let clause = if recovering {
        match self.settle(clause, ItemList::Clauses)? {
          Settled::Item(clause) => clause,
          Settled::Dropped => continue,
          Settled::Unclosed => break,
        }
      } else {
        clause?
      };
      self.scratch.list.push(clause);
    }
    self.exit_block_scope(scope)?;
    Ok(self.flush_list(top))
  }

  /// 一个 `case` 或 `default` 子句。`has_default` 记下是否已有 `default`。
  fn switch_clause(&mut self, has_default: &mut bool) -> Result<NodeId, Failed> {
    let keyword = self.state.current_token;
    let test = match keyword.kind {
      TokenKind::Case => {
        self.advance()?;
        let test = self.expression_before_colon()?;
        self.expect_after_expression(TokenKind::Colon)?;
        Some(test)
      }
      TokenKind::Default => {
        if *has_default {
          self.duplicate_default_clause()?;
        }
        self.advance()?;
        self.expect(TokenKind::Colon)?;
        // 没有 `:` 的子句会被丢弃，不算
        *has_default = true;
        None
      }
      found => {
        return Err(self.error(ParseErrorKind::UnexpectedToken {
          expected: TokenKind::Case,
          found,
        }));
      }
    };
    // 子句结束于最后一条语句；空子句结束于 `:`。
    let statements = self.scratch.list.len();
    self.statement_list(BodyKind::CaseClause)?;
    let consequent = self.flush_list(statements);
    Ok(self.finish(
      keyword.span.start,
      NodeData::SwitchCase { test, consequent },
    ))
  }

  #[cold]
  fn duplicate_default_clause(&self) -> Result<(), Failed> {
    self.report(ParseError {
      offset: self.state.current_token.span.start,
      kind: ParseErrorKind::DuplicateDefaultClause,
    })
  }
}
