use crate::ast::{NodeData, NodeId, NodeRange, VariableKind};
use crate::parser::{NameRole, ParseError, ParseErrorKind, Parser, TokenKind, UnsupportedSyntax};

impl<const CHECK: bool> Parser<'_, '_, CHECK> {
  /// ES2026 §14.3.1 LexicalDeclaration 与 §14.3.2 VariableStatement：`var`、`let` 或 `const`
  /// 之后是逗号分隔的声明符，以分号结束。
  ///
  /// 调用方已确认当前 token 开始这种声明：`let` 是上下文关键字，由
  /// [`Self::at_let_declaration`] 判断，因此这里直接跳过关键字。TypeScript main
  /// `tsc/internal/parser/parser.go` 的 `parseVariableStatement`。
  pub(super) fn variable_declaration(&mut self, kind: VariableKind) -> Result<NodeId, ParseError> {
    let start = self.state.current_token.span.start;
    let declarations = self.declaration_list(kind, false)?;
    self.statement_semicolon()?;
    Ok(self.finish(start, NodeData::VariableDeclaration { kind, declarations }))
  }

  /// 跳过 `var`、`let` 或 `const`，解析逗号分隔的声明符，返回声明符列表。
  /// 不消费结尾的分号。
  ///
  /// `for_head` 为真时位于 `for` 头部：`const` 缺少初始化的检查留给调用方，因为 for-in/of 的
  /// 声明不能有初始化（见 [`Self::for_statement`]）。
  pub(super) fn declaration_list(
    &mut self,
    kind: VariableKind,
    for_head: bool,
  ) -> Result<NodeRange, ParseError> {
    self.state.scope_rules |= kind != VariableKind::Var;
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
  /// for-in/of 头部除外。
  ///
  /// `let`、`const` 的早期错误（ES2026 §14.3.1.1）：绑定名不能是 `let`（按解码后的值比较，
  /// `l\u0065t` 同样拒绝），`const` 必须有初始化。tsc 由 `tsc/internal/checker/grammarchecks.go`
  /// 的 `checkGrammarNameInLetOrConstDeclarations`（TS2480）和 `checkGrammarVariableDeclaration`
  /// （TS1155）报告；TypeScript 始终是严格模式，`let` 作名称先由名称校验报保留字。
  fn variable_declarator(
    &mut self,
    kind: VariableKind,
    for_head: bool,
  ) -> Result<NodeId, ParseError> {
    let start = self.state.current_token.span.start;
    let lexical = kind != VariableKind::Var;
    let pattern = matches!(
      self.state.current_token.kind,
      TokenKind::LBrace | TokenKind::LBracket
    );
    let binding = if pattern {
      self.declared_binding_pattern(lexical)?
    } else {
      let binding = self.identifier(NameRole::Binding)?;
      if lexical && self.binding_is_let(binding) {
        return Err(self.lexical_binding_error(binding, ParseErrorKind::LetInLexicalBinding));
      }
      self.declare(binding, lexical);
      binding
    };
    if self.is_ts() && self.state.current_token.kind == TokenKind::Colon {
      return Err(self.unsupported(UnsupportedSyntax::TypeAnnotation));
    }
    let initializer = if self.state.current_token.kind == TokenKind::Equal {
      self.advance()?;
      Some(self.assignment_expression()?)
    } else if for_head {
      // for-in/of 的声明不能有初始化，普通 `for` 的检查由调用方在看到 `;` 后进行。
      None
    } else if pattern {
      // ES2026 §14.3.1 LexicalBinding、§14.3.2 VariableDeclaration : BindingPattern Initializer；
      // tsc grammarchecks.go 的 `checkGrammarVariableDeclaration` 报 TS1182。
      return Err(
        self.lexical_binding_error(binding, ParseErrorKind::MissingDestructuringInitializer),
      );
    } else if kind == VariableKind::Const {
      return Err(self.lexical_binding_error(binding, ParseErrorKind::MissingConstInitializer));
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
  fn declared_binding_pattern(&mut self, lexical: bool) -> Result<NodeId, ParseError> {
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
  pub(super) fn lexical_binding_error(&self, binding: NodeId, kind: ParseErrorKind) -> ParseError {
    ParseError {
      offset: self.ast.span(binding).start as usize,
      kind,
    }
  }
}
