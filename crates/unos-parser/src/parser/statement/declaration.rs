use crate::ast::{NodeData, NodeId, NodeRange, Span, VariableKind};
use crate::parser::{NameRole, ParseError, ParseErrorKind, Parser, TokenKind, UnsupportedSyntax};

impl Parser<'_, '_> {
  /// ES2026 §14.3.1 LexicalDeclaration 与 §14.3.2 VariableStatement：`var`、`let` 或 `const`
  /// 之后是逗号分隔的声明符，以分号结束。
  ///
  /// 调用方已确认当前 token 开始这种声明：`let` 是上下文关键字，由
  /// [`Self::at_let_declaration`] 判断，因此这里直接跳过关键字。TypeScript main
  /// `tsc/internal/parser/parser.go` 的 `parseVariableStatement`。
  pub(super) fn variable_declaration(&mut self, kind: VariableKind) -> Result<NodeId, ParseError> {
    let start = self.current_token.span.start;
    let (declarations, last) = self.declaration_list(kind, false)?;
    let end = match self.statement_semicolon()? {
      Some(end) => end,
      None => self.ast.span(last).end,
    };
    Ok(self.ast.add_node(
      NodeData::VariableDeclaration { kind, declarations },
      Span { start, end },
    ))
  }

  /// 跳过 `var`、`let` 或 `const`，解析逗号分隔的声明符，返回声明符列表和最后一个声明符。
  /// 不消费结尾的分号。
  ///
  /// `for_head` 为真时位于 `for` 头部：`const` 缺少初始化的检查留给调用方，因为 for-in/of 的
  /// 声明不能有初始化（见 [`Self::for_statement`]）。
  pub(super) fn declaration_list(
    &mut self,
    kind: VariableKind,
    for_head: bool,
  ) -> Result<(NodeRange, NodeId), ParseError> {
    self.advance()?;
    // Future initializers, such as function bodies and object literals, will
    // append their own child lists. Collect the siblings here and append them
    // to extras together once the list is complete.
    let top = self.list_scratch.len();
    let last = loop {
      let declarator = self.variable_declarator(kind, for_head)?;
      self.list_scratch.push(declarator);
      if self.current_token.kind != TokenKind::Comma {
        break declarator;
      }
      self.advance()?;
    };
    Ok((self.flush_list(top), last))
  }

  /// 一个声明符：绑定名和可选的初始化。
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
    if matches!(
      self.current_token.kind,
      TokenKind::LBrace | TokenKind::LBracket
    ) {
      return Err(self.unsupported(UnsupportedSyntax::BindingPattern));
    }
    let binding = self.identifier(NameRole::Binding)?;
    let lexical = kind != VariableKind::Var;
    if lexical && self.binding_is_let(binding) {
      return Err(self.lexical_binding_error(binding, ParseErrorKind::LetInLexicalBinding));
    }
    self.declare(binding, lexical);
    if self.is_ts() && self.current_token.kind == TokenKind::Colon {
      return Err(self.unsupported(UnsupportedSyntax::TypeAnnotation));
    }
    let binding_span = self.ast.span(binding);
    let initializer = if self.current_token.kind == TokenKind::Equal {
      self.advance()?;
      Some(self.assignment_expression()?)
    } else if kind == VariableKind::Const && !for_head {
      return Err(self.lexical_binding_error(binding, ParseErrorKind::MissingConstInitializer));
    } else {
      None
    };
    let end = initializer.map_or(binding_span.end, |id| self.ast.span(id).end);
    Ok(self.ast.add_node(
      NodeData::VariableDeclarator {
        binding,
        initializer,
      },
      Span {
        start: binding_span.start,
        end,
      },
    ))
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
