use crate::Proposals;
use crate::ast::source_offset;
use crate::ast::{AssignmentOp, NodeData, NodeId, VariableKind};
use crate::parser::identifier::Contextual;
use crate::parser::{
  Context, Failed, ParseError, ParseErrorKind, Parser, TokenKind, UnsupportedSyntax, is_name_token,
};

impl<const CHECK: bool> Parser<'_, '_, CHECK> {
  /// ES2026 §14.7.4 ForStatement 与 §14.7.5 ForInOfStatement。
  ///
  /// 头部第一项是 `var`/`let`/`const` 声明或 `[~In]` 表达式，之后的 `in`、`of` 或 `;` 决定
  /// 语句的形式，与 TypeScript main `tsc/internal/parser/parser.go` 的
  /// `parseForOrForInOrForOfStatement` 相同，一遍解析，没有回溯。
  ///
  /// - 头部的 `;` 不做自动插入（§12.10.1 规则之外的限制）。
  /// - 整条语句是一个词法作用域：§14.7.4.1、§14.7.5.1 要求 `let`/`const` 的绑定名不重复、不与
  ///   体的 VarDeclaredNames 相交，由 `scope` 模块在体结束时检查；`var` 名照常上传到外层。
  /// - 体按 [`StatementPosition::Body`] 解析，IsLabelledFunction 与声明都被拒绝。
  /// - `for await ( … of … )` 只在 `[+Await]` 中（ES2026 §14.7.5：async 函数体与 Module 顶层），
  ///   只有 of 形式。TypeScript 非 await 上下文的顶层报尚未支持（tsc 是否接受取决于文件是否为
  ///   模块）；其他位置的 `await` 处报缺少 `(`（tsc checker `checkGrammarForInOrForOfStatement`
  ///   在函数内报 TS1103）。
  pub(super) fn for_statement(&mut self) -> Result<NodeId, Failed> {
    self.with_nesting_depth(|parser| {
      let start = parser.expect(TokenKind::For)?.start;
      let mut is_await = false;
      if parser.state.current_token.kind == TokenKind::Await {
        if parser.state.context.contains(Context::STATIC_BLOCK) {
          return Err(parser.error(ParseErrorKind::AwaitInStaticBlock));
        } else if parser.state.context.contains(Context::AWAIT) {
          is_await = true;
          parser.advance()?;
        } else if parser.is_ts() && !parser.state.context.contains(Context::FUNCTION) {
          return Err(parser.unsupported(UnsupportedSyntax::ForAwait));
        }
      }
      parser.expect(TokenKind::LParen)?;
      let scope = parser.enter_scope();
      let statement = parser.for_head_and_body(start, is_await)?;
      parser.exit_block_scope(scope)?;
      Ok(statement)
    })
  }

  /// [`Self::for_statement`] 中 `(` 之后的部分。
  fn for_head_and_body(&mut self, start: u32, is_await: bool) -> Result<NodeId, Failed> {
    let kind = match self.state.current_token.kind {
      TokenKind::Var => Some(VariableKind::Var),
      TokenKind::Const => Some(VariableKind::Const),
      // `let in` 不开始声明：`in` 是保留字，不能作绑定名，非严格代码中 `let` 是 for-in 的左侧。
      TokenKind::Ident
        if self.at_let_declaration()? && self.peek_token()?.kind != TokenKind::In =>
      {
        Some(VariableKind::Let)
      }
      _ => None,
    };
    if kind.is_none() && (self.at_using_declaration()? || self.at_await_using_declaration()?) {
      return Err(self.unsupported_statement());
    }
    let head_start = self.state.current_token.span.start;
    // ES2026 §14.7.5 for-of 的 `[lookahead ∉ { let, async of }]`：记下表达式是否以未转义的
    // `let` 开头；`async of` 在 `of` 处由 `check_for_of_left` 判断。
    let starts_with_let = kind.is_none() && self.at_contextual(Contextual::Let);
    let init = self.with_context(
      self.state.context.with(Context::DISALLOW_IN),
      |parser| match kind {
        Some(kind) => {
          let declarations = parser.declaration_list(kind, true)?;
          let declaration = parser.finish(
            head_start,
            NodeData::VariableDeclaration { kind, declarations },
          );
          Ok(Some((declaration, Some(kind))))
        }
        None if parser.state.current_token.kind == TokenKind::Semi => Ok(None),
        None => Ok(Some((parser.expression_or_pattern()?, None))),
      },
    )?;

    let of = self.at_contextual(Contextual::Of);
    if is_await && !(of && init.is_some()) {
      return Err(self.error(ParseErrorKind::ForAwaitWithoutOf));
    }
    if let Some((left, kind)) = init
      && (of || self.state.current_token.kind == TokenKind::In)
    {
      match kind {
        Some(kind) => self.check_for_in_of_declaration(left, kind, of)?,
        None if of => self.check_for_of_left(left, starts_with_let, is_await)?,
        None => {}
      }
      if kind.is_none() {
        // §14.7.5.1：左侧的数组、对象字面量必须覆盖 AssignmentPattern。
        if matches!(
          self.ast.data(left),
          NodeData::ArrayExpression { .. } | NodeData::ObjectExpression { .. }
        ) {
          self.rewrite_assignment_pattern(left)?;
          self.resolve_cover_errors(self.ast.span(left).start);
        } else if !self.is_ts() {
          self.validate_assignment_target(AssignmentOp::Assign, left)?;
        }
      }
      if self.state.cover_error.is_some() {
        return Err(self.cover_error_unresolved());
      }
      self.advance()?;
      // for-in 的右侧是 Expression，for-of 是 AssignmentExpression，都是 `[+In]`。
      let right = if of {
        self.assignment_expression()?
      } else {
        self.expression()?
      };
      self.expect_after_expression(TokenKind::RParen)?;
      let body = self.loop_body()?;
      let data = if of {
        NodeData::ForOfStatement {
          left,
          right,
          body,
          is_await,
        }
      } else {
        NodeData::ForInStatement { left, right, body }
      };
      return Ok(self.finish(start, data));
    }

    if self.state.cover_error.is_some() {
      return Err(self.cover_error_unresolved());
    }
    if let Some((declaration, Some(kind))) = init {
      self.check_declaration_initializers(declaration, kind)?;
    }
    let init = init.map(|(init, _)| init);
    self.expect_after_expression(TokenKind::Semi)?;
    let test = if self.state.current_token.kind == TokenKind::Semi {
      None
    } else {
      Some(self.expression()?)
    };
    self.expect_after_expression(TokenKind::Semi)?;
    let update = if self.state.current_token.kind == TokenKind::RParen {
      None
    } else {
      Some(self.expression()?)
    };
    self.expect_after_expression(TokenKind::RParen)?;
    let body = self.loop_body()?;
    Ok(self.finish(
      start,
      NodeData::ForStatement {
        init,
        test,
        update,
        body,
      },
    ))
  }

  /// `for` 头部的 `using x`（显式资源管理，ES2026 未收录，见
  /// [`Proposals::EXPLICIT_RESOURCE_MANAGEMENT`]）。tsc 用
  /// `nextTokenIsBindingIdentifierOrStartOfDestructuringOnSameLineDisallowOf` 判断：`using`
  /// 之后同一行是名称（`of` 除外）、`{` 或 `[`。JavaScript 关闭该提案时 `using` 只是标识符。
  fn at_using_declaration(&self) -> Result<bool, Failed> {
    if !self.at_contextual(Contextual::Using)
      || !self.allows(Proposals::EXPLICIT_RESOURCE_MANAGEMENT)
    {
      return Ok(false);
    }
    let next = self.peek_token()?;
    if next.line_break_before {
      return Ok(false);
    }
    Ok(match next.kind {
      TokenKind::LBrace | TokenKind::LBracket => true,
      TokenKind::Ident => next.contextual != Contextual::Of,
      kind => is_name_token(kind),
    })
  }

  /// `[+Await]` 中 `for` 头部的 `await using x`（[`Proposals::EXPLICIT_RESOURCE_MANAGEMENT`]）：
  /// 提案的 `await [no LineTerminator here] using [no LineTerminator here] ForBinding`，
  /// `for (await using of of xs)` 的绑定名也可以是 `of`。tsc：`isAwaitUsingDeclaration`。
  /// `[~Await]` 中 `await` 是标识符，`for (await using x of xs)` 是语法错误。
  fn at_await_using_declaration(&self) -> Result<bool, Failed> {
    if self.state.current_token.kind != TokenKind::Await
      || !self.state.context.contains(Context::AWAIT)
      || !self.allows(Proposals::EXPLICIT_RESOURCE_MANAGEMENT)
    {
      return Ok(false);
    }
    let mut lexer = self.lexer.clone();
    let using = lexer.next().map_err(|error| self.fail(error))?;
    if using.line_break_before || using.contextual != Contextual::Using {
      return Ok(false);
    }
    let binding = lexer.next().map_err(|error| self.fail(error))?;
    Ok(!binding.line_break_before && is_name_token(binding.kind))
  }

  /// for-in/of 头部的声明（§14.7.5 `var ForBinding` 与 ForDeclaration）：恰好一个声明符，且不带
  /// 初始化。tsc checker `checkGrammarForInOrForOfStatement` 报 TS1091/TS1188（多个声明符，位置
  /// 是第二个声明符）与 TS1189/TS1190（初始化，位置是绑定名）。
  ///
  /// 例外是 Annex B.3.5 Initializers in ForIn Statement Heads：非严格 JavaScript 中
  /// `for (var BindingIdentifier Initializer in Expression)` 合法，初始值已按 `[~In]` 解析；
  /// 绑定模式、严格代码与 TypeScript 仍报错（tsc 的 TS1189）。
  fn check_for_in_of_declaration(
    &self,
    declaration: NodeId,
    kind: VariableKind,
    of: bool,
  ) -> Result<(), Failed> {
    let NodeData::VariableDeclaration { declarations, .. } = self.ast.data(declaration) else {
      unreachable!("for heads with a keyword are declarations");
    };
    let declarators = self.ast.children(declarations);
    if let [_, second, ..] = declarators {
      return Err(self.fail(ParseError {
        offset: self.ast.span(*second).start,
        kind: ParseErrorKind::ForInOfMultipleDeclarations,
      }));
    }
    let NodeData::VariableDeclarator {
      binding,
      initializer: Some(_),
    } = self.ast.data(declarators[0])
    else {
      return Ok(());
    };
    if !of
      && kind == VariableKind::Var
      && !self.is_ts()
      && !self.strict()
      && matches!(self.ast.data(binding), NodeData::Identifier { .. })
    {
      return Ok(());
    }
    Err(self.lexical_binding_error(binding, ParseErrorKind::ForInOfInitializer))
  }

  /// for-of 左侧表达式的 `[lookahead ∉ { let, async of }]`（§14.7.5）。tsc checker 的
  /// `checkGrammarForInOrForOfStatement` 对左侧为标识符 `async` 报 TS1106；TS 始终严格，`let`
  /// 已作为保留字被拒绝。括号中的 `(async)`、`(let)` 不受限制。
  ///
  /// 当前 token 是 `of`。`async of => …` 已在表达式解析中成为 async 箭头函数，不会到达这里。
  fn check_for_of_left(
    &self,
    left: NodeId,
    starts_with_let: bool,
    is_await: bool,
  ) -> Result<(), Failed> {
    let offset = self.ast.span(left).start as usize;
    if starts_with_let {
      return Err(self.fail(ParseError {
        offset: source_offset(offset),
        kind: ParseErrorKind::ForOfLeftStartsWithLet,
      }));
    }
    // `for await` 的前瞻限制只有 `let`（ES2026 §14.7.5 `for await ( [lookahead ≠ let]
    // LeftHandSideExpression of …`），`for await (async of x)` 合法。
    if is_await || !self.is_async_identifier(left) {
      return Ok(());
    }
    Err(self.fail(ParseError {
      offset: source_offset(offset),
      kind: ParseErrorKind::ForOfLeftIsAsync,
    }))
  }

  /// 普通 `for` 头部的绑定模式与 `const` 声明符都要有初始化（§14.3.1、§14.3.2 的文法与
  /// §14.3.1.1；tsc 的 TS1182、TS1155）。
  fn check_declaration_initializers(
    &self,
    declaration: NodeId,
    kind: VariableKind,
  ) -> Result<(), Failed> {
    let NodeData::VariableDeclaration { declarations, .. } = self.ast.data(declaration) else {
      unreachable!("for heads with a keyword are declarations");
    };
    for &declarator in self.ast.children(declarations) {
      if let NodeData::VariableDeclarator {
        binding,
        initializer: None,
      } = self.ast.data(declarator)
      {
        if !matches!(self.ast.data(binding), NodeData::Identifier { .. }) {
          return Err(
            self.lexical_binding_error(binding, ParseErrorKind::MissingDestructuringInitializer),
          );
        }
        if kind == VariableKind::Const {
          return Err(self.lexical_binding_error(binding, ParseErrorKind::MissingConstInitializer));
        }
      }
    }
    Ok(())
  }
}
