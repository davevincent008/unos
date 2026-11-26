use super::{Language, NameRole, ParseError, ParseErrorKind, Parser, TokenKind, UnsupportedSyntax};
use crate::ast::{NodeData, NodeId, Span, VariableKind};

impl Parser<'_, '_> {
  /// 解析语句直到 `end`，逐条压入 `list_scratch`，不消费 `end`。
  ///
  /// 顶层以 `Eof` 结束，函数体以 `}` 结束；调用方记录 `top` 并负责 [`Self::flush_list`]。
  pub(super) fn statement_list(&mut self, end: TokenKind) -> Result<(), ParseError> {
    while self.current_token.kind != end {
      let statement = self.statement_list_item()?;
      self.list_scratch.push(statement);
    }
    Ok(())
  }

  /// 解析一条语句或声明，顶层与函数体共用。
  fn statement_list_item(&mut self) -> Result<NodeId, ParseError> {
    match self.current_token.kind {
      TokenKind::Var => self.variable_declaration(),
      TokenKind::Return if self.in_function => self.return_statement(),
      TokenKind::Return => Err(self.error(ParseErrorKind::ReturnOutsideFunction)),
      TokenKind::Function if !self.in_function => self.function_declaration(),
      TokenKind::Ident if !self.in_function && self.at_interface_declaration()? => {
        self.interface_declaration()
      }
      TokenKind::Eof => Err(self.error(ParseErrorKind::UnterminatedFunctionBody)),
      // `}` 不能开始任何语句，前面自动插入分号后仍是语法错误
      TokenKind::RBrace => Err(self.error(ParseErrorKind::UnexpectedToken {
        expected: TokenKind::Eof,
        found: TokenKind::RBrace,
      })),
      _ if self.in_function => Err(self.unsupported(UnsupportedSyntax::Statement)),
      _ => Err(self.unsupported(UnsupportedSyntax::TopLevelStatement)),
    }
  }

  fn return_statement(&mut self) -> Result<NodeId, ParseError> {
    let keyword = self.expect(TokenKind::Return)?;
    let token = self.current_token;
    // `return [no LineTerminator here] Expression` 是受限产生式：换行后不再解析返回值
    let argument = if token.line_break_before
      || matches!(
        token.kind,
        TokenKind::Semi | TokenKind::RBrace | TokenKind::Eof
      ) {
      None
    } else {
      Some(self.expression()?)
    };
    let end = match self.statement_semicolon()? {
      Some(end) => end,
      None => argument.map_or(keyword.end, |id| self.ast.span(id).end),
    };

    Ok(self.ast.add_node(
      NodeData::ReturnStatement { argument },
      Span {
        start: keyword.start,
        end,
      },
    ))
  }

  fn variable_declaration(&mut self) -> Result<NodeId, ParseError> {
    let start = self.expect(TokenKind::Var)?.start;
    // Future initializers, such as function bodies and object literals, will
    // append their own child lists. Collect the siblings here and append them
    // to extras together once the list is complete.
    let top = self.list_scratch.len();
    let last = loop {
      let declarator = self.variable_declarator()?;
      self.list_scratch.push(declarator);
      if self.current_token.kind != TokenKind::Comma {
        break declarator;
      }
      self.advance()?;
    };
    let declarations = self.flush_list(top);
    let end = match self.statement_semicolon()? {
      Some(end) => end,
      None => self.ast.span(last).end,
    };
    Ok(self.ast.add_node(
      NodeData::VariableDeclaration {
        kind: VariableKind::Var,
        declarations,
      },
      Span { start, end },
    ))
  }

  fn variable_declarator(&mut self) -> Result<NodeId, ParseError> {
    if matches!(
      self.current_token.kind,
      TokenKind::LBrace | TokenKind::LBracket
    ) {
      return Err(self.unsupported(UnsupportedSyntax::BindingPattern));
    }
    let binding = self.identifier(NameRole::Binding)?;
    if self.options.language == Language::TypeScript && self.current_token.kind == TokenKind::Colon
    {
      return Err(self.unsupported(UnsupportedSyntax::TypeAnnotation));
    }
    let binding_span = self.ast.span(binding);
    let initializer = if self.current_token.kind == TokenKind::Equal {
      self.advance()?;
      Some(self.assignment_expression()?)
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

  /// 结束一条以分号结尾的语句。
  ///
  /// 遇到显式的 `;` 时消费它并返回它的结束位置。在 `}`、源码末尾或换行之前自动插入分号
  /// （ES2026 §12.10.1 规则 1、2），不消费 token，返回 `None`；插入的分号不占源码，
  /// 调用方以语句最后一个 token 的结束位置作为语句结尾。
  ///
  /// 当前子集能延续表达式的 token 已经被表达式解析消费。换行后的 token 若在完整语法中
  /// 仍能延续表达式（见 [`Self::continues_expression`]），它不是 offending token，不插入分号。
  fn statement_semicolon(&mut self) -> Result<Option<u32>, ParseError> {
    let token = self.current_token;
    if token.kind == TokenKind::Semi {
      self.advance()?;
      return Ok(Some(token.span.end));
    }
    if matches!(token.kind, TokenKind::RBrace | TokenKind::Eof)
      || (token.line_break_before && !Self::continues_expression(token.kind))
    {
      return Ok(None);
    }
    Err(self.unexpected_after_expression(TokenKind::Semi))
  }
}
