use super::StatementList;
use crate::ast::{NodeData, NodeId, Span, VariableKind};
use crate::parser::{NameRole, ParseError, ParseErrorKind, Parser, TokenKind, UnsupportedSyntax};

impl Parser<'_, '_> {
  /// ES2026 §14.15 TryStatement：`try Block Catch`、`try Block Finally` 或
  /// `try Block Catch Finally`。
  ///
  /// 两者都缺时报 [`ParseErrorKind::MissingCatchOrFinally`]（tsc `parseTryStatement` 的
  /// TS1472）。`try`、`finally` 的块与普通块语句相同，各计一层嵌套深度；整条语句再计一层。
  /// TypeScript main `tsc/internal/parser/parser.go` 的 `parseTryStatement`、`parseCatchClause`。
  pub(super) fn try_statement(&mut self) -> Result<NodeId, ParseError> {
    self.with_nesting_depth(|parser| {
      let start = parser.expect(TokenKind::Try)?.start;
      let block = parser.block_statement()?;
      let handler = if parser.current_token.kind == TokenKind::Catch {
        Some(parser.catch_clause()?)
      } else {
        None
      };
      let finalizer = if parser.current_token.kind == TokenKind::Finally {
        parser.advance()?;
        Some(parser.block_statement()?)
      } else if handler.is_none() {
        return Err(parser.missing_catch_or_finally());
      } else {
        None
      };
      let last = finalizer.or(handler).unwrap_or(block);
      let end = parser.ast.span(last).end;
      Ok(parser.ast.add_node(
        NodeData::TryStatement {
          block,
          handler,
          finalizer,
        },
        Span { start, end },
      ))
    })
  }

  #[cold]
  fn missing_catch_or_finally(&self) -> ParseError {
    self.error(ParseErrorKind::MissingCatchOrFinally)
  }

  /// ES2026 §14.15 Catch：`catch ( CatchParameter ) Block` 或省略绑定的 `catch Block`。
  ///
  /// CatchParameter 目前只支持 BindingIdentifier，解构模式报尚未支持；TypeScript 的类型注解
  /// 报尚未支持。初始值 `catch (e = 1)` 两种模式都是语法错误（JS 文法；tsc 的 TS1197），
  /// 由 `expect(RParen)` 报告。
  ///
  /// 参数与 catch 块的早期错误（§14.15.1）：
  /// - 与块直接声明的 `let`、`const` 同名是语法错误。tsc `checkCatchClause` 用
  ///   `grammarErrorOnNode` 报 TS2492，只看块的 locals 中的块级变量，两种模式都报告。
  /// - 与块中（含内层块）的 `var` 同名：只在支持 Annex B.3.4 的宿主合法，JavaScript 报尚未
  ///   支持；tsc 不报语法诊断。
  fn catch_clause(&mut self) -> Result<NodeId, ParseError> {
    let start = self.expect(TokenKind::Catch)?.start;
    let param = if self.current_token.kind == TokenKind::LParen {
      self.advance()?;
      if matches!(
        self.current_token.kind,
        TokenKind::LBrace | TokenKind::LBracket
      ) {
        return Err(self.unsupported(UnsupportedSyntax::BindingPattern));
      }
      let param = self.identifier(NameRole::Binding)?;
      if self.is_ts() && self.current_token.kind == TokenKind::Colon {
        return Err(self.unsupported(UnsupportedSyntax::TypeAnnotation));
      }
      self.expect(TokenKind::RParen)?;
      Some(param)
    } else {
      None
    };
    let body = self.catch_block(param)?;
    let end = self.ast.span(body).end;
    Ok(
      self
        .ast
        .add_node(NodeData::CatchClause { param, body }, Span { start, end }),
    )
  }

  /// catch 的块：与 [`Self::block_statement`] 相同，结束时另外检查与参数 `param` 的冲突。
  fn catch_block(&mut self, param: Option<NodeId>) -> Result<NodeId, ParseError> {
    let Some(param) = param else {
      return self.block_statement();
    };
    self.with_nesting_depth(|parser| {
      let start = parser.expect(TokenKind::LBrace)?.start;
      let top = parser.list_scratch.len();
      let scope = parser.enter_scope();
      parser.statement_list(StatementList::Block)?;
      if parser.is_ts() {
        parser.check_catch_parameter_lexical(param, top)?;
      }
      parser.exit_catch_scope(scope, param)?;
      let end = parser.expect(TokenKind::RBrace)?.end;
      let body = parser.flush_list(top);
      Ok(
        parser
          .ast
          .add_node(NodeData::BlockStatement { body }, Span { start, end }),
      )
    })
  }

  /// TypeScript 模式不记录声明名表（见 `scope` 模块），TS2492 改为扫描 catch 块直接的
  /// `let`、`const` 声明（`list_scratch[top..]`）。每个声明名只比较一次，`O(n)`。
  fn check_catch_parameter_lexical(&self, param: NodeId, top: usize) -> Result<(), ParseError> {
    let param_name = self.ast.identifier_name(param);
    for &statement in &self.list_scratch[top..] {
      let NodeData::VariableDeclaration { kind, declarations } = self.ast.data(statement) else {
        continue;
      };
      if kind == VariableKind::Var {
        continue;
      }
      for &declarator in self.ast.children(declarations) {
        let NodeData::VariableDeclarator { binding, .. } = self.ast.data(declarator) else {
          unreachable!("declarations are declarators");
        };
        if self.ast.identifier_name(binding) == param_name {
          return Err(self.catch_parameter_redeclaration(binding));
        }
      }
    }
    Ok(())
  }

  #[cold]
  fn catch_parameter_redeclaration(&self, binding: NodeId) -> ParseError {
    ParseError {
      offset: self.ast.span(binding).start as usize,
      kind: ParseErrorKind::Redeclaration {
        name: self.ast.identifier_name(binding).to_owned(),
      },
    }
  }
}
