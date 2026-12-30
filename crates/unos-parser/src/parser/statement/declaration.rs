use super::BodyKind;
use crate::ast::{NodeData, NodeId, NodeRange, VariableKind};
use crate::parser::identifier::Contextual;
use crate::parser::{
  Context, Failed, Lexer, NameRole, ParseError, ParseErrorKind, Parser, Token, TokenKind,
};
use crate::{Proposals, SourceType};

impl<const CHECK: bool, const TOKENS: bool> Parser<'_, '_, CHECK, TOKENS> {
  /// ES2026 §14.3.1 LexicalDeclaration 与 §14.3.2 VariableStatement：`var`、`let` 或 `const`
  /// 之后是逗号分隔的声明符，以分号结束。
  ///
  /// 调用方已确认当前 token 开始这种声明：`let` 是上下文关键字，由
  /// [`Self::at_let_declaration`] 判断，因此这里直接跳过关键字。TypeScript main
  /// `tsc/internal/parser/parser.go` 的 `parseVariableStatement`。
  ///
  /// TypeScript 的 `declare var …` 另见 `Parser::declare_declaration`。
  pub(super) fn variable_declaration(&mut self, kind: VariableKind) -> Result<NodeId, Failed> {
    let start = self.state.current_token.span.start;
    let declarations = self.declaration_list(kind, false)?;
    self.statement_semicolon()?;
    Ok(self.finish(
      start,
      NodeData::VariableDeclaration {
        kind,
        declarations,
        declare: false,
      },
    ))
  }

  /// 语句列表中的 `using`、`await using` 声明（提案 explicit-resource-management），调用方已用
  /// [`Self::at_using_declaration`] 或 [`Self::at_await_using_declaration`] 确认。
  ///
  /// - `case`、`default` 子句中不能直接出现：提案仓库的 spec.emu 没有这一条，Test262
  ///   `using-invalid-switchstatement-caseclause.js` 与 tsc `checkGrammarVariableDeclarationList`
  ///   都拒绝。
  /// - JavaScript Script 的顶层不能出现（提案 §14.3.1.1）；tsc 没有相应的诊断。
  pub(super) fn using_declaration(
    &mut self,
    kind: VariableKind,
    body_kind: BodyKind,
  ) -> Result<NodeId, Failed> {
    match body_kind {
      BodyKind::CaseClause => Err(self.error(ParseErrorKind::UsingInCaseClause)),
      BodyKind::Program if !self.is_ts() && self.options.source_type == SourceType::Script => {
        Err(self.error(ParseErrorKind::UsingAtScriptTopLevel))
      }
      _ => self.variable_declaration(kind),
    }
  }

  /// 当前未转义的 `using` 是否开始声明（[`Proposals::EXPLICIT_RESOURCE_MANAGEMENT`]）。
  ///
  /// 之后同一行须是绑定名或 `{`。`using[x]` 是成员访问，`using in x`、`using instanceof x` 是
  /// 表达式。`{` 不合法，按声明解析是为了报 [`ParseErrorKind::UsingBindingPattern`]。`yield`、
  /// `await` 能否作名称由名称校验判断。tsc `tsc/internal/parser/parser.go` 的
  /// `nextTokenIsBindingIdentifierOrStartOfDestructuringOnSameLine` 用同样的前瞻。
  ///
  /// `for_head` 为真时位于 `for` 头部，对应 tsc 的 `disallowOf`：`for (using of xs)` 的左侧是
  /// 标识符 `using`（提案的 `[lookahead ≠ using of]`），`of` 之后是 `=`、`;` 或 `:` 时才是绑定名。
  /// 提案要求 `using` 与绑定名同行；tsc 的 `disallowOf` 分支先于换行检查返回，TypeScript 因此接受
  /// `of` 之前换行，也按解码后的拼写识别含转义的 `of`（scanner.go `GetIdentifierToken`）。
  pub(super) fn at_using_declaration(&self, for_head: bool) -> Result<bool, Failed> {
    if !self.at_contextual(Contextual::Using)
      || !self.allows(Proposals::EXPLICIT_RESOURCE_MANAGEMENT)
    {
      return Ok(false);
    }
    self.using_binding_follows(self.lexer.clone(), for_head)
  }

  /// `using` 之后是否是同一行的绑定，`lexer` 在 `using` 之后；`for_head` 见
  /// [`Self::at_using_declaration`]。
  fn using_binding_follows(
    &self,
    mut lexer: Lexer<'_, '_>,
    for_head: bool,
  ) -> Result<bool, Failed> {
    let next = lexer.next().map_err(|error| self.fail(error))?;
    let of = for_head
      && if next.contains_escape {
        self.is_ts() && self.identifier_word(next).as_deref() == Some("of")
      } else {
        next.contextual == Contextual::Of && (!next.line_break_before || self.is_ts())
      };
    if of {
      let after = lexer.next().map_err(|error| self.fail(error))?;
      return Ok(matches!(
        after.kind,
        TokenKind::Equal | TokenKind::Semi | TokenKind::Colon
      ));
    }
    Ok(!next.line_break_before && starts_using_binding(next.kind))
  }

  /// 当前的 `await` 是否开始 `await using` 声明。class 的 static 块中不开始声明，由
  /// AwaitExpression 报 [`ParseErrorKind::AwaitInStaticBlock`]（§15.7.1；tsc 的 TS18054）。
  ///
  /// JavaScript 只在 `[+Await]` 中开始声明，`[~Await]` 中 `await` 是标识符。TypeScript 不看
  /// `[Await]`：tsc `tsc/internal/parser/parser.go` 的 `isAwaitUsingDeclaration` 只做前瞻，
  /// `[~Await]` 中的声明由 checker 的 `checkGrammarAwaitOrAwaitUsing` 报语法诊断，见
  /// [`Self::script_await`]。
  #[inline]
  pub(super) fn at_await_using_declaration(&self) -> Result<bool, Failed> {
    if self.state.current_token.kind != TokenKind::Await
      || !(self.state.context.contains(Context::AWAIT) || self.is_ts())
      || self.state.context.contains(Context::STATIC_BLOCK)
      || !self.allows(Proposals::EXPLICIT_RESOURCE_MANAGEMENT)
    {
      return Ok(false);
    }
    self.await_using_follows()
  }

  /// 当前 `await` 之后是否是 `using` 与同一行的绑定，不看上下文。绑定名可以是 `of`：
  /// `for (await using of of xs)`。
  ///
  /// 提案的 AwaitUsingDeclarationHead 是 `await [no LineTerminator here] using`；tsc 的
  /// `nextIsUsingKeywordThenBindingIdentifierOrStartOfObjectDestructuringOnSameLine` 只要求绑定与
  /// `using` 同行，TypeScript 因此接受两者之间换行。
  ///
  /// TypeScript 中含转义的 `using` 仍是关键字（scanner.go `GetIdentifierToken` 按解码后的拼写
  /// 分类），开始声明时由 `nextToken` 报 TS1260；JavaScript 中它只是标识符。
  pub(super) fn await_using_follows(&self) -> Result<bool, Failed> {
    let mut lexer = self.lexer.clone();
    let using = lexer.next().map_err(|error| self.fail(error))?;
    if using.contextual != Contextual::Using {
      if using.contains_escape && self.is_ts() {
        self.check_escaped_using(using, lexer, false)?;
      }
      return Ok(false);
    }
    if using.line_break_before && !self.is_ts() {
      return Ok(false);
    }
    let binding = lexer.next().map_err(|error| self.fail(error))?;
    Ok(!binding.line_break_before && starts_using_binding(binding.kind))
  }

  /// TypeScript 中遇到含转义的 `token` 时调用，`lexer` 在它之后：解码后是 `using` 且开始声明时报
  /// [`ParseErrorKind::EscapedKeyword`]。用于 `await` 之后和 `for` 头部；语句开头的由
  /// [`Self::ts_declaration`] 判断。`for_head` 见 [`Self::at_using_declaration`]。
  #[cold]
  pub(super) fn check_escaped_using(
    &self,
    token: Token,
    lexer: Lexer<'_, '_>,
    for_head: bool,
  ) -> Result<(), Failed> {
    if self.identifier_word(token).as_deref() != Some("using")
      || !self.using_binding_follows(lexer, for_head)?
    {
      return Ok(());
    }
    Err(self.fail(ParseError {
      offset: token.span.start,
      kind: ParseErrorKind::EscapedKeyword,
    }))
  }

  /// 跳过 `var`、`let`、`const`、`using` 或 `await using`，解析逗号分隔的声明符，返回声明符列表。
  /// 不消费结尾的分号。
  ///
  /// `for_head` 为真时位于 `for` 头部：`const` 缺少初始化的检查留给调用方，因为 for-in/of 的
  /// 声明不能有初始化（见 [`Self::for_statement`]）。
  pub(in crate::parser) fn declaration_list(
    &mut self,
    kind: VariableKind,
    for_head: bool,
  ) -> Result<NodeRange, Failed> {
    self.state.facts.scope_rules |= kind != VariableKind::Var;
    if kind == VariableKind::AwaitUsing {
      if !self.state.context.contains(Context::AWAIT) {
        self.script_await(
          ParseErrorKind::AwaitUsingOutsideAsyncFunction,
          ParseErrorKind::AwaitUsingAtScriptTopLevel,
        )?;
      }
      self.advance()?;
    }
    self.advance()?;
    // Future initializers, such as function bodies and object literals, will
    // append their own child lists. Collect the siblings here and append them
    // to extras together once the list is complete.
    let top = self.scratch.list.len();
    loop {
      let declarator = self.variable_declarator(kind, for_head)?;
      self.scratch.list.push(declarator);
      if self.state.current_token.kind != TokenKind::Comma {
        break;
      }
      self.advance()?;
    }
    Ok(self.flush_list(top))
  }

  /// 一个声明符：绑定名或绑定模式（ES2026 §14.3.3），和可选的初始化。绑定模式必须有初始化，
  /// for-in/of 头部除外。`using`、`await using` 只能绑定标识符，也必须有初始化（tsc
  /// `checkGrammarVariableDeclaration`）。
  ///
  /// `let`、`const` 的早期错误（ES2026 §14.3.1.1）：绑定名不能是 `let`（按解码后的值比较，
  /// `l\u0065t` 同样拒绝），`const` 必须有初始化。tsc 由 `tsc/internal/checker/grammarchecks.go`
  /// 的 `checkGrammarNameInLetOrConstDeclarations`（TS2480）和 `checkGrammarVariableDeclaration`
  /// （TS1155）报告；TypeScript 始终是严格模式，`let` 作名称先由名称校验报保留字。
  fn variable_declarator(&mut self, kind: VariableKind, for_head: bool) -> Result<NodeId, Failed> {
    let start = self.state.current_token.span.start;
    let lexical = kind != VariableKind::Var;
    let pattern = matches!(
      self.state.current_token.kind,
      TokenKind::LBrace | TokenKind::LBracket
    );
    let binding = if pattern {
      if matches!(kind, VariableKind::Using | VariableKind::AwaitUsing) {
        return Err(self.error(ParseErrorKind::UsingBindingPattern));
      }
      self.declared_binding_pattern(lexical)?
    } else {
      let binding = self.identifier(NameRole::Binding)?;
      if lexical && self.binding_is_let(binding) {
        return Err(self.lexical_binding_error(binding, ParseErrorKind::LetInLexicalBinding));
      }
      self.declare(binding, lexical);
      binding
    };
    // ambient 上下文中的名称、`!` 与初始值由 `Parser::check_ambient_declarations` 在声明结束后
    // 检查。
    let binding = if self.is_ts() {
      self.annotated_variable(start, binding, kind, !pattern && !for_head)?
    } else {
      binding
    };
    let initializer = if self.state.current_token.kind == TokenKind::Equal {
      self.advance()?;
      Some(self.assignment_expression()?)
    } else if for_head {
      // for-in/of 的声明不能有初始化，普通 `for` 的检查由调用方在看到 `;` 后进行。
      None
    } else if pattern {
      // ES2026 §14.3.1 LexicalBinding、§14.3.2 VariableDeclaration : BindingPattern Initializer；
      // tsc grammarchecks.go 的 `checkGrammarVariableDeclaration` 报 TS1182。ambient 上下文中的
      // 声明不需要初始值，绑定模式与 `const` 也一样（tsc 只在非 ambient 时报 TS1182、TS1155）。
      if !self.state.context.contains(Context::AMBIENT) {
        return Err(
          self.lexical_binding_error(binding, ParseErrorKind::MissingDestructuringInitializer),
        );
      }
      None
    } else if let Some(missing) = missing_initializer(kind) {
      if !self.state.context.contains(Context::AMBIENT) {
        return Err(self.lexical_binding_error(binding, missing));
      }
      None
    } else {
      None
    };
    Ok(self.finish(
      start,
      NodeData::VariableDeclarator {
        binding,
        initializer,
      },
    ))
  }

  /// 解析绑定模式并声明其中的每个名称；词法声明的名称不能是 `let`（ES2026 §14.3.1.1、
  /// §14.7.5.1 的 BoundNames 含 `"let"`）。与标识符绑定分开，不拖慢常见的标识符声明。
  #[inline(never)]
  fn declared_binding_pattern(&mut self, lexical: bool) -> Result<NodeId, Failed> {
    let pattern = self.binding_target()?;
    if !CHECK && !lexical {
      return Ok(pattern);
    }
    let top = self.scratch.list.len();
    self.push_bound_names(pattern);
    for i in top..self.scratch.list.len() {
      let name = self.scratch.list[i];
      if lexical && self.binding_is_let(name) {
        return Err(self.lexical_binding_error(name, ParseErrorKind::LetInLexicalBinding));
      }
      self.declare(name, lexical);
    }
    self.scratch.list.truncate(top);
    Ok(pattern)
  }

  fn binding_is_let(&self, binding: NodeId) -> bool {
    self.ast.identifier_name(binding) == "let"
  }

  /// 指向绑定名的 `let`/`const` 早期错误。
  #[cold]
  pub(super) fn lexical_binding_error(&self, binding: NodeId, kind: ParseErrorKind) -> Failed {
    self.fail(ParseError {
      offset: self.ast.span(binding).start,
      kind,
    })
  }
}

/// 能跟在 `using` 之后开始声明的 token，见 [`Parser::at_using_declaration`]。
pub(in crate::parser) fn starts_using_binding(kind: TokenKind) -> bool {
  matches!(
    kind,
    TokenKind::Ident | TokenKind::Yield | TokenKind::Await | TokenKind::LBrace
  )
}

/// 标识符绑定缺少初始化时的诊断；`var`、`let` 可以省略，返回 `None`。
#[inline]
pub(super) fn missing_initializer(kind: VariableKind) -> Option<ParseErrorKind> {
  match kind {
    VariableKind::Var | VariableKind::Let => None,
    VariableKind::Const => Some(ParseErrorKind::MissingConstInitializer),
    VariableKind::Using | VariableKind::AwaitUsing => Some(ParseErrorKind::MissingUsingInitializer),
  }
}
