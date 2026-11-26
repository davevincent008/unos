use super::{
  Language, NameRole, ParseError, ParseErrorKind, Parser, TokenKind, UnsupportedSyntax,
  is_name_token,
};
use crate::ast::{NodeData, NodeId, Span, TextRef, VariableKind};

/// 语句列表所在的位置，决定它以哪个 token 结束、能包含哪些声明、有没有指令序言。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum StatementList {
  /// Script 或 Module 的顶层，以 `Eof` 结束，有指令序言。
  Program,
  /// 函数体，以 `}` 结束，有指令序言。
  FunctionBody,
  /// 块语句，以 `}` 结束，没有指令序言（ES2026 §11.2.1 只列出脚本、模块和函数体）。
  Block,
}

impl StatementList {
  fn end(self) -> TokenKind {
    match self {
      Self::Program => TokenKind::Eof,
      Self::FunctionBody | Self::Block => TokenKind::RBrace,
    }
  }
}

impl Parser<'_, '_> {
  /// 解析语句直到 `list` 的结束 token，逐条压入 `list_scratch`，不消费结束 token。
  ///
  /// 调用方记录 `top` 并负责 [`Self::flush_list`]。
  pub(super) fn statement_list(&mut self, list: StatementList) -> Result<(), ParseError> {
    let end = list.end();
    // 指令序言只影响非严格代码：TypeScript 和 Module 本来就是严格模式，`"use strict"` 在
    // 其中只是普通的表达式语句，不必逐条检查。
    let mut prologue = list != StatementList::Block && !self.name_context.strict;
    while self.current_token.kind != end {
      let statement = self.statement_list_item(list)?;
      if prologue {
        prologue = self.directive(statement)?;
      }
      self.list_scratch.push(statement);
    }
    Ok(())
  }

  /// `statement` 是否为指令序言中的指令：恰好由一个字符串字面量构成的表达式语句
  /// （ES2026 §11.2.1）。`("a");`、`"a" + b;` 不是指令，序言到此结束。
  ///
  /// `"use strict"` 指令须使所在代码成为严格模式代码；函数体还要按严格规则追溯校验函数名
  /// 和参数。这些尚未实现，因此报尚未支持。比较的是源码原文，含转义或续行的拼写不是
  /// Use Strict Directive。
  ///
  /// 非严格代码中每个函数体都会对首条语句调用一次，因此不标 `#[cold]`。
  fn directive(&self, statement: NodeId) -> Result<bool, ParseError> {
    let NodeData::ExpressionStatement { expression } = self.ast.data(statement) else {
      return Ok(false);
    };
    if !matches!(self.ast.data(expression), NodeData::StringLiteral { .. }) {
      return Ok(false);
    }
    let span = self.ast.span(expression);
    let raw = self.ast.source_text(span);
    if &raw[1..raw.len() - 1] == "use strict" {
      return Err(ParseError {
        offset: span.start as usize,
        kind: ParseErrorKind::Unsupported(UnsupportedSyntax::UseStrictDirective),
      });
    }
    Ok(true)
  }

  /// 解析一条语句或声明，顶层、函数体与块共用。
  fn statement_list_item(&mut self, list: StatementList) -> Result<NodeId, ParseError> {
    match self.current_token.kind {
      TokenKind::Var => self.variable_declaration(),
      TokenKind::Return if self.in_function => self.return_statement(),
      TokenKind::Return => Err(self.error(ParseErrorKind::ReturnOutsideFunction)),
      // 块内的函数声明是词法声明，涉及块级作用域的早期错误（ES2026 §14.2.1）和
      // Annex B.3.2 的语义，与嵌套函数一起待支持。
      TokenKind::Function if list == StatementList::Program => self.function_declaration(),
      TokenKind::Ident => self.identifier_statement(list),
      TokenKind::Semi => {
        let span = self.expect(TokenKind::Semi)?;
        Ok(self.ast.add_node(NodeData::EmptyStatement, span))
      }
      TokenKind::LBrace => self.block_statement(),
      TokenKind::Eof if list == StatementList::Block => {
        Err(self.error(ParseErrorKind::UnexpectedToken {
          expected: TokenKind::RBrace,
          found: TokenKind::Eof,
        }))
      }
      TokenKind::Eof => Err(self.error(ParseErrorKind::UnterminatedFunctionBody)),
      // `}` 不能开始任何语句，前面自动插入分号后仍是语法错误
      TokenKind::RBrace => Err(self.error(ParseErrorKind::UnexpectedToken {
        expected: TokenKind::Eof,
        found: TokenKind::RBrace,
      })),
      // 尚未支持的语句和声明关键字。必须先于表达式语句：表达式会把关键字当成保留字名称，
      // 报告确定的语法错误。JavaScript 中 `enum` 总是保留字，按表达式解析时报保留字错误。
      TokenKind::Break
      | TokenKind::Class
      | TokenKind::Const
      | TokenKind::Continue
      | TokenKind::Debugger
      | TokenKind::Do
      | TokenKind::Export
      | TokenKind::For
      | TokenKind::Function
      | TokenKind::If
      | TokenKind::Import
      | TokenKind::Switch
      | TokenKind::Throw
      | TokenKind::Try
      | TokenKind::While
      | TokenKind::With => Err(self.unsupported_statement()),
      TokenKind::Enum if self.options.language == Language::TypeScript => {
        Err(self.unsupported_statement())
      }
      _ => self.expression_statement(),
    }
  }

  /// 按所在位置报告尚未支持的语句。
  #[cold]
  fn unsupported_statement(&self) -> ParseError {
    self.unsupported(if self.in_function {
      UnsupportedSyntax::Statement
    } else {
      UnsupportedSyntax::TopLevelStatement
    })
  }

  /// 以标识符开头的语句：TypeScript 接口声明、`let` 声明，或表达式语句。
  fn identifier_statement(&mut self, list: StatementList) -> Result<NodeId, ParseError> {
    if self.at_interface_declaration()? {
      // 函数体和块内的接口声明待支持。
      return if list == StatementList::Program {
        self.interface_declaration()
      } else {
        Err(self.unsupported_statement())
      };
    }
    if self.at_let_declaration()? {
      return Err(self.unsupported(UnsupportedSyntax::LexicalDeclaration));
    }
    self.expression_statement()
  }

  /// 当前未转义的 `let` 是否开始 `let` 声明。
  ///
  /// ES2026 §14.3.1 LexicalDeclaration 与 §14.5 ExpressionStatement 的前瞻限制
  /// `[lookahead ∉ { let [ }]`：`let` 之后是 `[`、`{` 或名称时按声明解析，换行也不改变这一点
  /// （`let` 与绑定名之间没有 [no LineTerminator here]）。TypeScript main
  /// `tsc/internal/parser/parser.go` 的 `isLetDeclaration` 用同样的前瞻。
  ///
  /// 必须在表达式之前判断：严格模式下 `let` 是保留字，按表达式解析会误报语法错误。
  /// 只多一次源码比较，名称不是 `let` 时不预读。
  fn at_let_declaration(&self) -> Result<bool, ParseError> {
    if !self.at_contextual_keyword("let") {
      return Ok(false);
    }
    let next = self.peek_token()?.kind;
    Ok(matches!(next, TokenKind::LBracket | TokenKind::LBrace) || is_name_token(next))
  }

  /// ES2026 §14.5 ExpressionStatement：`Expression ;`。
  ///
  /// 前瞻限制由 [`Self::statement_list_item`] 的分派保证：`{` 开始块，`function`、`class` 开始
  /// 声明，`let [` 开始 `let` 声明；同一行的 `async function` 由表达式解析报尚未支持。
  /// TypeScript main `tsc/internal/parser/parser.go` 的 `parseExpressionOrLabeledStatement`。
  fn expression_statement(&mut self) -> Result<NodeId, ParseError> {
    let expression = self.expression()?;
    // `Identifier :` 是标签语句（ES2026 §14.13）。标签与 `:` 之间可以换行，因此必须在
    // 自动插入分号之前判断。
    if self.current_token.kind == TokenKind::Colon
      && matches!(self.ast.data(expression), NodeData::Identifier { .. })
    {
      return Err(self.unsupported(UnsupportedSyntax::LabelledStatement));
    }
    let end = match self.statement_semicolon() {
      Ok(end) => end,
      Err(error) => return Err(self.expression_statement_error(expression, error)),
    };
    let span = self.ast.span(expression);
    Ok(self.ast.add_node(
      NodeData::ExpressionStatement { expression },
      Span {
        start: span.start,
        end: end.unwrap_or(span.end),
      },
    ))
  }

  /// 表达式语句之后不能插入分号时的诊断。
  ///
  /// 单独一个未转义的上下文关键字，在同一行后接名称、`{` 或字符串时，在完整语法中开始一个
  /// 声明，报尚未支持而不是语法错误：
  /// - `using x`、`await using x`：显式资源管理的声明。
  /// - TypeScript 的 `type`、`declare`、`namespace`、`module`、`abstract`、`global`：对应
  ///   `tsc/internal/parser/parser.go` 的 `isStartOfDeclaration`，它们之后的 token 须与关键字
  ///   位于同一行（`nextTokenIsIdentifierOrKeywordOnSameLine` 等）。
  ///
  /// 只在出错时调用，不增加成功路径的开销。
  #[cold]
  fn expression_statement_error(&self, expression: NodeId, error: ParseError) -> ParseError {
    let token = self.current_token;
    if !error.kind.is_syntax_error()
      || token.line_break_before
      || !(is_name_token(token.kind) || matches!(token.kind, TokenKind::LBrace | TokenKind::String))
    {
      return error;
    }
    let NodeData::Identifier {
      text: text @ TextRef::Source(_),
    } = self.ast.data(expression)
    else {
      return error;
    };
    let word = self.ast.text(text);
    let declaration = matches!(word, "using" | "await")
      || (self.options.language == Language::TypeScript
        && matches!(
          word,
          "type" | "declare" | "namespace" | "module" | "abstract" | "global"
        ));
    if declaration {
      // 指向关键字本身，而不是它之后的 token。
      ParseError {
        offset: self.ast.span(expression).start as usize,
        ..self.unsupported_statement()
      }
    } else {
      error
    }
  }

  /// ES2026 §14.2 Block：`{ StatementList }`。与表达式共用嵌套深度计数，深层嵌套的块
  /// 不会耗尽线程栈。
  ///
  /// 块内还没有能产生词法声明的语法（`let`、`const`、`class` 和块级函数都报尚未支持），
  /// 所以 §14.2.1 的 LexicallyDeclaredNames 早期错误目前不会被触发。
  fn block_statement(&mut self) -> Result<NodeId, ParseError> {
    self.with_nesting_depth(|parser| {
      let start = parser.expect(TokenKind::LBrace)?.start;
      let top = parser.list_scratch.len();
      parser.statement_list(StatementList::Block)?;
      let end = parser.expect(TokenKind::RBrace)?.end;
      let body = parser.flush_list(top);
      Ok(
        parser
          .ast
          .add_node(NodeData::BlockStatement { body }, Span { start, end }),
      )
    })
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
