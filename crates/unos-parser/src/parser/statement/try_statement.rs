use super::StatementList;
use crate::ast::{NodeData, NodeId, VariableKind};
use crate::parser::names::{NameKey, SHORT_NAME_LIST, contains_name, sort_by_name};
use crate::parser::{ParseError, ParseErrorKind, Parser, TokenKind, UnsupportedSyntax};

impl<const CHECK: bool> Parser<'_, '_, CHECK> {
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
      let handler = if parser.state.current_token.kind == TokenKind::Catch {
        Some(parser.catch_clause()?)
      } else {
        None
      };
      let finalizer = if parser.state.current_token.kind == TokenKind::Finally {
        parser.advance()?;
        Some(parser.block_statement()?)
      } else if handler.is_none() {
        return Err(parser.missing_catch_or_finally());
      } else {
        None
      };
      Ok(parser.finish(
        start,
        NodeData::TryStatement {
          block,
          handler,
          finalizer,
        },
      ))
    })
  }

  #[cold]
  fn missing_catch_or_finally(&self) -> ParseError {
    self.error(ParseErrorKind::MissingCatchOrFinally)
  }

  /// ES2026 §14.15 Catch：`catch ( CatchParameter ) Block` 或省略绑定的 `catch Block`。
  ///
  /// CatchParameter 是 BindingIdentifier 或 BindingPattern；TypeScript 的类型注解报尚未支持。初始值 `catch (e = 1)` 两种模式都是语法错误（JS 文法；tsc 的 TS1197），
  /// 由 `expect(RParen)` 报告。
  ///
  /// 参数与 catch 块的早期错误（§14.15.1）：
  /// - 与块直接声明的 `let`、`const` 同名是语法错误。tsc `checkCatchClause` 用
  ///   `grammarErrorOnNode` 报 TS2492，只看块的 locals 中的块级变量，两种模式都报告。
  /// - 与块中（含内层块）的 `var` 同名：参数是 BindingIdentifier 时只在支持 Annex B.3.4 的宿主
  ///   合法，JavaScript 报尚未支持；参数是绑定模式时是语法错误。tsc 不报语法诊断。
  /// - 绑定模式中的名称不能重复（JavaScript；tsc 的 TS2300 来自 binder）。
  fn catch_clause(&mut self) -> Result<NodeId, ParseError> {
    let start = self.expect(TokenKind::Catch)?.start;
    let param = if self.state.current_token.kind == TokenKind::LParen {
      self.advance()?;
      let param = self.binding_target()?;
      if self.is_ts() && self.state.current_token.kind == TokenKind::Colon {
        return Err(self.unsupported(UnsupportedSyntax::TypeAnnotation));
      }
      self.expect(TokenKind::RParen)?;
      self.state.scope_rules = true;
      Some(param)
    } else {
      None
    };
    let body = self.catch_block(param)?;
    Ok(self.finish(start, NodeData::CatchClause { param, body }))
  }

  /// catch 的块：与 [`Self::block_statement`] 相同，结束时另外检查与参数 `param` 的冲突。
  ///
  /// 参数是绑定模式时，它的名称在块作用域开始时按词法名记入声明名表：与块中的词法名、var 名
  /// 或彼此同名都由 `scope` 模块按重复声明报告，与 §14.15.1 的三条规则一致。
  fn catch_block(&mut self, param: Option<NodeId>) -> Result<NodeId, ParseError> {
    let Some(param) = param else {
      return self.block_statement();
    };
    let identifier = matches!(self.ast.data(param), NodeData::Identifier { .. });
    self.with_nesting_depth(|parser| {
      let start = parser.expect(TokenKind::LBrace)?.start;
      let scope = parser.enter_scope();
      if !identifier && parser.checks_redeclaration() {
        let names = parser.scratch.list.len();
        parser.push_bound_names(param);
        for i in names..parser.scratch.list.len() {
          let name = parser.scratch.list[i];
          parser.declare(name, true);
        }
        parser.scratch.list.truncate(names);
      }
      let top = parser.scratch.list.len();
      parser.statement_list(StatementList::Block)?;
      if parser.is_ts() {
        parser.check_catch_parameter_lexical(param, top)?;
      }
      if identifier {
        parser.exit_catch_scope(scope, param)?;
      } else {
        parser.exit_block_scope(scope)?;
      }
      parser.expect(TokenKind::RBrace)?;
      let body = parser.flush_list(top);
      Ok(parser.finish(start, NodeData::BlockStatement { body }))
    })
  }

  /// TypeScript 模式不记录声明名表（见 `scope` 模块），TS2492 改为扫描 catch 块直接的
  /// `let`、`const` 声明（`scratch.list[top..]`）。tsc `checkCatchClause` 比较 catch 子句的
  /// 全部 locals，绑定模式中的每个名称都算。
  ///
  /// 参数名收集在暂存栈末尾；不超过 [`SHORT_NAME_LIST`] 个时逐个比较，更多时按名称散列排序后
  /// 二分查找（见 `names` 模块），`O(n log n)`。
  fn check_catch_parameter_lexical(&mut self, param: NodeId, top: usize) -> Result<(), ParseError> {
    let end = self.scratch.list.len();
    self.push_bound_names(param);
    let params_end = self.scratch.list.len();
    // 块直接声明的 `let`、`const` 名称，按源码顺序
    for i in top..end {
      let statement = self.scratch.list[i];
      let NodeData::VariableDeclaration { kind, declarations } = self.ast.data(statement) else {
        continue;
      };
      if kind == VariableKind::Var {
        continue;
      }
      for j in 0..declarations_len(declarations) {
        let declarator = self.ast.children(declarations)[j];
        let NodeData::VariableDeclarator { binding, .. } = self.ast.data(declarator) else {
          unreachable!("declarations are declarators");
        };
        self.push_bound_names(binding);
      }
    }
    let ast = &self.ast;
    let name = |id: NodeId| ast.identifier_name(id);
    let (names, declared) = self.scratch.list[end..].split_at(params_end - end);
    let conflict = if names.len() <= SHORT_NAME_LIST {
      declared.iter().copied().find(|&binding| {
        let wanted = name(binding);
        names.iter().any(|&param| name(param) == wanted)
      })
    } else {
      let keys = &mut self.scratch.names;
      let base = keys.len();
      keys.extend(names.iter().map(|&param| NameKey::identifier(ast, param)));
      sort_by_name(&mut keys[base..], |a, b| name(a).cmp(name(b)));
      let conflict = declared.iter().copied().find(|&binding| {
        contains_name(&keys[base..], NameKey::identifier(ast, binding), |a, b| {
          name(a).cmp(name(b))
        })
      });
      keys.truncate(base);
      conflict
    };
    self.scratch.list.truncate(end);
    match conflict {
      Some(binding) => Err(self.catch_parameter_redeclaration(binding)),
      None => Ok(()),
    }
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

fn declarations_len(range: crate::ast::NodeRange) -> usize {
  range.len as usize
}
