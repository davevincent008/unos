use super::StatementList;
use crate::ast::{NodeData, NodeId, NodeRange, Span};
use crate::parser::{Context, ParseError, ParseErrorKind, Parser, TokenKind};

impl Parser<'_, '_> {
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
  pub(super) fn switch_statement(&mut self) -> Result<NodeId, ParseError> {
    self.with_nesting_depth(|parser| {
      let start = parser.expect(TokenKind::Switch)?.start;
      let (discriminant, _) = parser.parenthesized_condition()?;
      parser.expect(TokenKind::LBrace)?;
      let cases = parser.with_context(parser.context.with(Context::SWITCH), Self::case_block)?;
      let end = parser.expect(TokenKind::RBrace)?.end;
      Ok(parser.ast.add_node(
        NodeData::SwitchStatement {
          discriminant,
          cases,
        },
        Span { start, end },
      ))
    })
  }

  /// CaseBlock 中 `{` 与 `}` 之间的子句，不消费 `}`。
  fn case_block(&mut self) -> Result<NodeRange, ParseError> {
    let top = self.list_scratch.len();
    let scope = self.enter_scope();
    let mut has_default = false;
    loop {
      let keyword = self.current_token;
      let (test, colon_end) = match keyword.kind {
        TokenKind::Case => {
          self.advance()?;
          let test = self.expression()?;
          let colon = self.expect_after_expression(TokenKind::Colon)?;
          (Some(test), colon.end)
        }
        TokenKind::Default => {
          if has_default {
            return Err(self.duplicate_default_clause());
          }
          has_default = true;
          self.advance()?;
          (None, self.expect(TokenKind::Colon)?.end)
        }
        TokenKind::RBrace => break,
        found => {
          return Err(self.error(ParseErrorKind::UnexpectedToken {
            expected: TokenKind::Case,
            found,
          }));
        }
      };
      // 空子句结束于 `:`。
      let statements = self.list_scratch.len();
      self.statement_list(StatementList::CaseClause)?;
      let end = self.list_scratch[statements..]
        .last()
        .map_or(colon_end, |&last| self.ast.span(last).end);
      let consequent = self.flush_list(statements);
      let clause = self.ast.add_node(
        NodeData::SwitchCase { test, consequent },
        Span {
          start: keyword.span.start,
          end,
        },
      );
      self.list_scratch.push(clause);
    }
    self.exit_block_scope(scope)?;
    Ok(self.flush_list(top))
  }

  #[cold]
  fn duplicate_default_clause(&self) -> ParseError {
    self.error(ParseErrorKind::DuplicateDefaultClause)
  }
}
