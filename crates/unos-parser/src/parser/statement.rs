use super::{
  Context, Language, NameRole, ParseError, ParseErrorKind, Parser, SourceType, TokenKind,
  UnsupportedSyntax, is_name_token,
};
use crate::ast::{AssignmentOp, NodeData, NodeId, NodeRange, Span, TextRef, VariableKind};

/// 语句列表所在的位置，决定它以哪个 token 结束、能包含哪些声明、有没有指令序言。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum StatementList {
  /// Script 或 Module 的顶层，以 `Eof` 结束，有指令序言。
  Program,
  /// 函数体，以 `}` 结束，有指令序言。
  FunctionBody,
  /// 块语句，以 `}` 结束，没有指令序言（ES2026 §11.2.1 只列出脚本、模块和函数体）。
  Block,
  /// `switch` 的 `case`/`default` 子句，在下一个 `case`、`default` 或 `}` 前结束，没有指令序言。
  CaseClause,
}

/// [`Parser::statement`] 所在的位置。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum StatementPosition {
  /// 语句列表中的一项。标签语句的体沿用标签语句所在的位置。
  ListItem,
  /// `if` 的子句：Annex B.3.3 在非严格代码中允许那里出现普通函数声明。
  IfClause,
  /// 循环体或 `with` 的体：与 `if` 子句不同，没有 Annex B 的函数声明放宽，带标签的函数
  /// 也是语法错误（ES2026 §14.7.1.1、§14.11.1 的 IsLabelledFunction）。
  Body,
}

/// 外层标签语句的一个标签（ES2026 §14.13）。
#[derive(Clone, Copy, Debug)]
pub(super) struct Label {
  /// 标签的 Identifier 节点。
  label: NodeId,
  /// 是否属于循环的 label set（ES2026 §14.7.1.2 LoopEvaluation 的 labelSet）：标签直接或经过
  /// 一串标签标记循环语句时，`continue label` 才合法。
  iteration: bool,
}

impl StatementList {
  /// `kind` 是否结束这个列表。除 `case` 子句外都只比较一种 token。
  #[inline]
  fn at_end(self, kind: TokenKind) -> bool {
    match self {
      Self::Program => kind == TokenKind::Eof,
      Self::FunctionBody | Self::Block => kind == TokenKind::RBrace,
      Self::CaseClause => matches!(
        kind,
        TokenKind::RBrace | TokenKind::Case | TokenKind::Default
      ),
    }
  }
}

impl Parser<'_, '_> {
  /// 解析语句直到 `list` 的结束 token，逐条压入 `list_scratch`，不消费结束 token。
  ///
  /// 调用方记录 `top` 并负责 [`Self::flush_list`]。
  pub(super) fn statement_list(&mut self, list: StatementList) -> Result<(), ParseError> {
    // 指令序言只影响非严格代码：TypeScript 和 Module 本来就是严格模式，`"use strict"` 在
    // 其中只是普通的表达式语句，不必逐条检查。
    let mut prologue = matches!(list, StatementList::Program | StatementList::FunctionBody)
      && !self.name_context.strict;
    while !list.at_end(self.current_token.kind) {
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

  /// ES2026 §14 StatementListItem：一条语句或声明，顶层、函数体与块共用。
  ///
  /// 先处理只能出现在这里的声明和列表的结束 token，其余交给 [`Self::statement`]。
  fn statement_list_item(&mut self, list: StatementList) -> Result<NodeId, ParseError> {
    match self.current_token.kind {
      // 块内的函数声明是词法声明，涉及块级作用域的早期错误（ES2026 §14.2.1）和
      // Annex B.3.2 的语义，与嵌套函数一起待支持。
      TokenKind::Function if list == StatementList::Program => self.function_declaration(),
      TokenKind::Ident => self.identifier_statement(Some(list), StatementPosition::ListItem),
      TokenKind::Eof if matches!(list, StatementList::Block | StatementList::CaseClause) => {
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
      // TypeScript 的 `const enum` 尚未支持。
      TokenKind::Const
        if self.options.language == Language::TypeScript
          && self.peek_token()?.kind == TokenKind::Enum =>
      {
        Err(self.unsupported_statement())
      }
      TokenKind::Const => self.variable_declaration(VariableKind::Const),
      // 尚未支持的声明。必须先于表达式语句：表达式会把关键字当成保留字名称，报告确定的语法错误。
      TokenKind::Class | TokenKind::Function => Err(self.unsupported_statement()),
      _ => self.statement(StatementPosition::ListItem),
    }
  }

  /// ES2026 §14 Statement：语句列表中的语句，以及 `if`、循环的子句。
  ///
  /// 子句不能是声明（[`ParseErrorKind::DeclarationInStatementPosition`]）。`position` 为
  /// [`StatementPosition::IfClause`] 时，Annex B.3.3 在非严格代码中允许那里出现函数声明。
  ///
  /// 嵌套的语句（块、`if`、循环）各加一层嵌套深度，深层嵌套不会耗尽线程栈。
  fn statement(&mut self, position: StatementPosition) -> Result<NodeId, ParseError> {
    match self.current_token.kind {
      TokenKind::Var => self.variable_declaration(VariableKind::Var),
      TokenKind::Return if self.context.contains(Context::FUNCTION) => self.return_statement(),
      TokenKind::Return => Err(self.error(ParseErrorKind::ReturnOutsideFunction)),
      TokenKind::Ident => self.identifier_statement(None, position),
      // `yield`、`await` 后紧跟 `:` 只能是标签：AwaitExpression 和 YieldExpression 的操作数不能以
      // `:` 开始。直接按 LabelIdentifier 校验名称，Module 中的 `await: ;` 因此报保留字，而不是
      // 由表达式解析报 top-level await 尚未支持。
      TokenKind::Yield | TokenKind::Await if self.peek_token()?.kind == TokenKind::Colon => {
        let label = self.identifier(NameRole::Reference)?;
        self.labelled_statement(label, position)
      }
      TokenKind::Semi => {
        let span = self.expect(TokenKind::Semi)?;
        Ok(self.ast.add_node(NodeData::EmptyStatement, span))
      }
      TokenKind::LBrace => self.block_statement(),
      TokenKind::If => self.if_statement(),
      TokenKind::While => self.while_statement(),
      TokenKind::Do => self.do_while_statement(),
      TokenKind::Throw => self.throw_statement(),
      TokenKind::Debugger => self.debugger_statement(),
      TokenKind::Break | TokenKind::Continue => self.break_or_continue_statement(),
      TokenKind::Switch => self.switch_statement(),
      TokenKind::Try => self.try_statement(),
      TokenKind::With => self.with_statement(),
      TokenKind::Function => {
        self.function_in_statement_position(position == StatementPosition::IfClause)
      }
      TokenKind::Class => Err(self.error(ParseErrorKind::DeclarationInStatementPosition)),
      TokenKind::Const => self.const_in_statement_position(),
      // 尚未支持的语句和声明关键字。必须先于表达式语句：表达式会把关键字当成保留字名称，
      // 报告确定的语法错误。JavaScript 中 `enum` 总是保留字，按表达式解析时报保留字错误。
      TokenKind::For => self.for_statement(),
      TokenKind::Export | TokenKind::Import => Err(self.unsupported_statement()),
      TokenKind::Enum if self.options.language == Language::TypeScript => {
        Err(self.unsupported_statement())
      }
      _ => self.expression_statement(position),
    }
  }

  /// 子句位置的 `function`，总是返回错误。
  ///
  /// - JavaScript：ES2026 §14 的 Statement 不含函数声明，ExpressionStatement 的前瞻限制也排除
  ///   `function`，所以是语法错误。例外是 Annex B.3.3：非严格代码中 `if` 的子句可以是普通函数
  ///   声明（不含 generator），它的语义尚未实现，报尚未支持。
  /// - TypeScript：`tsc/internal/parser/parser.go` 的 `parseStatement` 在任何语句位置都解析
  ///   函数声明，binder 中针对块内函数的 `getStrictModeBlockScopeFunctionDeclarationMessage`
  ///   没有调用方，没有语法诊断；嵌套函数尚未支持，报尚未支持。
  #[cold]
  fn function_in_statement_position(&self, if_clause: bool) -> Result<NodeId, ParseError> {
    // 合法但尚未支持：TypeScript 的任意子句，或 JavaScript 中 Annex B.3.3 放宽的 `if` 子句。
    let valid = self.options.language == Language::TypeScript
      || (if_clause && !self.name_context.strict && self.peek_token()?.kind != TokenKind::Star);
    Err(if valid {
      self.unsupported_statement()
    } else {
      self.error(ParseErrorKind::DeclarationInStatementPosition)
    })
  }

  /// 子句位置的 `const`，总是返回错误：JavaScript 中 `const` 是保留字，不能开始表达式语句；
  /// TypeScript 中 checker 的 `checkGrammarForDisallowedBlockScopedVariableStatement` 报 TS1156。
  /// TypeScript 的 `const enum` 不经过这条检查，按尚未支持处理。
  #[cold]
  fn const_in_statement_position(&self) -> Result<NodeId, ParseError> {
    if self.options.language == Language::TypeScript && self.peek_token()?.kind == TokenKind::Enum {
      return Err(self.unsupported_statement());
    }
    Err(self.error(ParseErrorKind::DeclarationInStatementPosition))
  }

  /// 按所在位置报告尚未支持的语句。
  #[cold]
  fn unsupported_statement(&self) -> ParseError {
    self.unsupported(if self.context.contains(Context::FUNCTION) {
      UnsupportedSyntax::Statement
    } else {
      UnsupportedSyntax::TopLevelStatement
    })
  }

  /// 以标识符开头的语句：TypeScript 接口声明、`let` 声明，或表达式语句。
  ///
  /// `list` 为 `None` 表示 Statement 位置（[`Self::statement`]：子句或标签语句的体），那里不能有声明。
  fn identifier_statement(
    &mut self,
    list: Option<StatementList>,
    position: StatementPosition,
  ) -> Result<NodeId, ParseError> {
    if self.at_interface_declaration()? {
      // 函数体、块和子句中的接口声明待支持。
      return if list == Some(StatementList::Program) {
        self.interface_declaration()
      } else {
        Err(self.unsupported_statement())
      };
    }
    if list.is_some() {
      if self.at_let_declaration()? {
        return self.variable_declaration(VariableKind::Let);
      }
    } else if self.at_let_in_statement_position()? {
      return Err(self.error(ParseErrorKind::DeclarationInStatementPosition));
    } else if self.at_async_function()? {
      return Err(self.async_function_in_statement_position());
    }
    self.expression_statement(position)
  }

  /// 当前未转义的 `async` 之后是否在同一行紧跟 `function`（ES2026 §15.8 的
  /// `async [no LineTerminator here] function`）。
  fn at_async_function(&self) -> Result<bool, ParseError> {
    if !self.at_contextual_keyword("async") {
      return Ok(false);
    }
    let next = self.peek_token()?;
    Ok(next.kind == TokenKind::Function && !next.line_break_before)
  }

  /// 子句位置的 `async function`。
  ///
  /// - JavaScript：ExpressionStatement 的前瞻限制排除 `async [no LineTerminator here] function`
  ///   （ES2026 §14.5），Statement 也不含 async 函数声明，是语法错误。
  /// - TypeScript：`parseStatement` 照常解析 async 函数声明，与 `function` 相同（见
  ///   [`Self::function_in_statement_position`]），嵌套函数尚未支持，报尚未支持。
  #[cold]
  fn async_function_in_statement_position(&self) -> ParseError {
    match self.options.language {
      Language::TypeScript => self.unsupported_statement(),
      Language::JavaScript => self.error(ParseErrorKind::DeclarationInStatementPosition),
    }
  }

  /// 子句位置的未转义 `let` 是否开始一个不允许的声明。
  ///
  /// - JavaScript：子句只能是 Statement，`let` 只能开始表达式语句。ExpressionStatement 的前瞻
  ///   限制 `[lookahead ∉ { let [ }]`（ES2026 §14.5）使 `let [` 成为确定的语法错误；其余形式
  ///   按表达式解析：非严格代码中 `if (a) let` 换行 `x` 是两条表达式语句，严格代码中由名称校验
  ///   报保留字。
  /// - TypeScript：`parseStatement` 按 `isLetDeclaration` 照常解析 `let` 声明，checker 的
  ///   `checkGrammarForDisallowedBlockScopedVariableStatement` 报 TS1156，前瞻与
  ///   [`Self::at_let_declaration`] 相同。
  fn at_let_in_statement_position(&self) -> Result<bool, ParseError> {
    if !self.at_contextual_keyword("let") {
      return Ok(false);
    }
    match self.options.language {
      Language::TypeScript => self.at_let_declaration(),
      Language::JavaScript => Ok(self.peek_token()?.kind == TokenKind::LBracket),
    }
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
  fn expression_statement(&mut self, position: StatementPosition) -> Result<NodeId, ParseError> {
    let expression = self.expression()?;
    // `Identifier :` 是标签语句（ES2026 §14.13）。标签与 `:` 之间可以换行，因此必须在
    // 自动插入分号之前判断。括号中的名称不是 LabelIdentifier：`(a): b` 是语法错误。
    if self.current_token.kind == TokenKind::Colon
      && matches!(self.ast.data(expression), NodeData::Identifier { .. })
    {
      return self.labelled_statement(expression, position);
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

  /// ES2026 §14.13 LabelledStatement：`LabelIdentifier : LabelledItem`。
  ///
  /// `first` 是已按表达式解析的第一个标签，当前 token 是它之后的 `:`。紧随其后的一串
  /// `b: c: …` 在这里用循环吸收，不经过表达式解析；只有标签语句才多一次预读，普通表达式
  /// 语句没有额外开销。每个标签计一层嵌套深度，标签链形成的 AST 深度因此同样受
  /// [`ParseOptions::max_nesting_depth`](crate::ParseOptions::max_nesting_depth) 约束。
  ///
  /// 早期错误：
  /// - §14.13.1 ContainsDuplicateLabels：外层（同一函数内）已有同名标签。按解码后的值比较。
  ///   每个标签线性扫描外层标签，外层标签数不超过嵌套深度上限。
  /// - LabelledItem 中的函数声明见 [`Self::labelled_function`]；其余声明由
  ///   [`Self::statement`] 按子句规则拒绝。TypeScript 另见 [`Self::at_labelled_declaration`]。
  ///
  /// TypeScript main `tsc/internal/parser/parser.go` 的 `parseExpressionOrLabeledStatement`，
  /// 重复标签由 checker 的 `checkLabeledStatement` 用 `grammarErrorOnNode` 报 TS1114。
  fn labelled_statement(
    &mut self,
    first: NodeId,
    position: StatementPosition,
  ) -> Result<NodeId, ParseError> {
    let chain = self.labels.len();
    let depth = self.depth;
    let result = self.labelled_chain(first, position, chain);
    self.labels.truncate(chain);
    self.depth = depth;
    result
  }

  /// [`Self::labelled_statement`] 的主体；调用方负责弹出标签、恢复深度。
  fn labelled_chain(
    &mut self,
    first: NodeId,
    position: StatementPosition,
    chain: usize,
  ) -> Result<NodeId, ParseError> {
    let mut label = first;
    loop {
      self.push_label(label)?;
      self.expect(TokenKind::Colon)?;
      if !(matches!(
        self.current_token.kind,
        TokenKind::Ident | TokenKind::Yield | TokenKind::Await
      ) && self.peek_token()?.kind == TokenKind::Colon)
      {
        break;
      }
      // LabelIdentifier 的名称规则与 IdentifierReference 相同（ES2026 §13.1.1）。
      label = self.identifier(NameRole::Reference)?;
    }
    if self.options.language == Language::TypeScript && self.at_labelled_declaration()? {
      return Err(ParseError {
        offset: self.ast.span(label).start as usize,
        kind: ParseErrorKind::LabelNotAllowedHere,
      });
    }
    match self.current_token.kind {
      TokenKind::Function => return Err(self.labelled_function(position)?),
      // 循环的 label set 包含直接标记它的整串标签（§14.7.1.2 LoopEvaluation、§14.13.4
      // LabelledEvaluation）。
      TokenKind::While | TokenKind::Do | TokenKind::For => {
        for label in &mut self.labels[chain..] {
          label.iteration = true;
        }
      }
      _ => {}
    }
    let mut body = self.statement(position)?;
    let end = self.ast.span(body).end;
    for label in self.labels[chain..].iter().rev() {
      let start = self.ast.span(label.label).start;
      body = self.ast.add_node(
        NodeData::LabeledStatement {
          label: label.label,
          body,
        },
        Span { start, end },
      );
    }
    Ok(body)
  }

  /// 检查 §14.13.1 ContainsDuplicateLabels 后压入一个标签，并加一层嵌套深度。
  fn push_label(&mut self, label: NodeId) -> Result<(), ParseError> {
    let name = self.identifier_text(label);
    if self.labels[self.label_base..]
      .iter()
      .any(|outer| self.identifier_text(outer.label) == name)
    {
      return Err(self.duplicate_label(label));
    }
    let limit = self.options.max_nesting_depth;
    if self.depth == limit {
      return Err(ParseError {
        offset: self.ast.span(label).start as usize,
        kind: ParseErrorKind::NestingTooDeep { limit },
      });
    }
    self.depth += 1;
    self.labels.push(Label {
      label,
      iteration: false,
    });
    Ok(())
  }

  /// 解码后的名称；`id` 必须是 Identifier 节点。
  fn identifier_text(&self, id: NodeId) -> &str {
    let NodeData::Identifier { text } = self.ast.data(id) else {
      unreachable!("labels are identifiers");
    };
    self.ast.text(text)
  }

  #[cold]
  fn duplicate_label(&self, label: NodeId) -> ParseError {
    ParseError {
      offset: self.ast.span(label).start as usize,
      kind: ParseErrorKind::DuplicateLabel {
        name: self.identifier_text(label).to_owned(),
      },
    }
  }

  /// TypeScript 中标签之后是否是声明或 `var` 语句。
  ///
  /// TypeScript main `tsc/internal/binder/binder.go` 的 `checkStrictModeLabeledStatement` 对
  /// `ast.IsDeclarationStatement` 或 `ast.IsVariableStatement` 的体报 TS1344（TS 7 始终严格，
  /// 不再判断严格性），指向直接标记它的标签。JavaScript 接受 `a: var x;`（ES2026 §14.13 的
  /// LabelledItem 包含 VariableStatement）。这里只覆盖已能识别的声明开头；`type`、`namespace`、
  /// `import` 等其余声明仍由 [`Self::statement`] 报尚未支持。
  fn at_labelled_declaration(&self) -> Result<bool, ParseError> {
    Ok(match self.current_token.kind {
      TokenKind::Var
      | TokenKind::Const
      | TokenKind::Function
      | TokenKind::Class
      | TokenKind::Enum => true,
      TokenKind::Ident => {
        self.at_let_declaration()?
          || self.at_async_function()?
          || self.at_interface_declaration()?
      }
      _ => false,
    })
  }

  /// JavaScript 中标签之后的 `function`，总是返回错误。
  ///
  /// LabelledItem 只含 FunctionDeclaration，不含 generator 与 async 函数（ES2026 §14.13）。
  /// 函数声明本身也是早期错误（§14.13.1），只有 Annex B.3.1 在非严格代码中放宽；循环体和 `if`
  /// 子句中的带标签函数仍是语法错误（§14.7.1.1、§14.6.1 的 IsLabelledFunction）。放宽后合法的
  /// 形式需要嵌套函数，尚未支持。
  #[cold]
  fn labelled_function(&self, position: StatementPosition) -> Result<ParseError, ParseError> {
    let valid = !self.name_context.strict
      && position == StatementPosition::ListItem
      && self.peek_token()?.kind != TokenKind::Star;
    Ok(if valid {
      self.unsupported_statement()
    } else {
      self.error(ParseErrorKind::DeclarationInStatementPosition)
    })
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

  /// ES2026 §14.2 Block：`{ StatementList }`。与表达式和其他嵌套语句共用嵌套深度计数，
  /// 深层嵌套的块不会耗尽线程栈。
  ///
  /// 块是词法作用域：§14.2.1 的 LexicallyDeclaredNames 早期错误在块结束时检查，块内的
  /// var 名继续参与外层的检查（见 `scope` 模块）。`class` 和块级函数尚未支持。
  fn block_statement(&mut self) -> Result<NodeId, ParseError> {
    self.with_nesting_depth(|parser| {
      let start = parser.expect(TokenKind::LBrace)?.start;
      let top = parser.list_scratch.len();
      let scope = parser.enter_scope();
      parser.statement_list(StatementList::Block)?;
      parser.exit_block_scope(scope)?;
      let end = parser.expect(TokenKind::RBrace)?.end;
      let body = parser.flush_list(top);
      Ok(
        parser
          .ast
          .add_node(NodeData::BlockStatement { body }, Span { start, end }),
      )
    })
  }

  /// ES2026 §14.6 IfStatement：`if ( Expression ) Statement [else Statement]`。
  ///
  /// `else` 与最近的 `if` 配对：解析 consequent 时，内层的 `if` 已经消费了它后面的 `else`。
  /// TypeScript main `tsc/internal/parser/parser.go` 的 `parseIfStatement`。
  fn if_statement(&mut self) -> Result<NodeId, ParseError> {
    self.with_nesting_depth(|parser| {
      let start = parser.expect(TokenKind::If)?.start;
      let (test, _) = parser.parenthesized_condition()?;
      let consequent = parser.statement(StatementPosition::IfClause)?;
      let alternate = if parser.current_token.kind == TokenKind::Else {
        parser.advance()?;
        Some(parser.statement(StatementPosition::IfClause)?)
      } else {
        None
      };
      let end = parser.ast.span(alternate.unwrap_or(consequent)).end;
      Ok(parser.ast.add_node(
        NodeData::IfStatement {
          test,
          consequent,
          alternate,
        },
        Span { start, end },
      ))
    })
  }

  /// ES2026 §14.7.3 WhileStatement：`while ( Expression ) Statement`。
  fn while_statement(&mut self) -> Result<NodeId, ParseError> {
    self.with_nesting_depth(|parser| {
      let start = parser.expect(TokenKind::While)?.start;
      let (test, _) = parser.parenthesized_condition()?;
      let body = parser.loop_body()?;
      let end = parser.ast.span(body).end;
      Ok(
        parser
          .ast
          .add_node(NodeData::WhileStatement { test, body }, Span { start, end }),
      )
    })
  }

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
  /// - `for await` 需要 await 上下文：JS Module 与 TS 顶层报尚未支持；其他位置不在 await 上下文
  ///   中，`await` 处报缺少 `(`（tsc checker `checkGrammarForInOrForOfStatement` 在函数内报
  ///   TS1103）。
  fn for_statement(&mut self) -> Result<NodeId, ParseError> {
    self.with_nesting_depth(|parser| {
      let start = parser.expect(TokenKind::For)?.start;
      if parser.current_token.kind == TokenKind::Await
        && !parser.context.contains(Context::FUNCTION)
        && (parser.options.language == Language::TypeScript
          || parser.options.source_type == SourceType::Module)
      {
        return Err(parser.unsupported(UnsupportedSyntax::ForAwait));
      }
      parser.expect(TokenKind::LParen)?;
      let scope = parser.enter_scope();
      let statement = parser.for_head_and_body(start)?;
      parser.exit_block_scope(scope)?;
      Ok(statement)
    })
  }

  /// [`Self::for_statement`] 中 `(` 之后的部分。
  fn for_head_and_body(&mut self, start: u32) -> Result<NodeId, ParseError> {
    let kind = match self.current_token.kind {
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
    if kind.is_none() && self.at_using_declaration()? {
      return Err(self.unsupported_statement());
    }
    let head_start = self.current_token.span.start;
    // ES2026 §14.7.5 for-of 的 `[lookahead ∉ { let, async of }]`：记下表达式是否以未转义的
    // `let` 开头；`async of` 在 `of` 处由 `check_for_of_left` 判断。
    let starts_with_let = kind.is_none() && self.at_contextual_keyword("let");
    let init = self.with_context(
      self.context.with(Context::DISALLOW_IN),
      |parser| match kind {
        Some(kind) => {
          let (declarations, last) = parser.declaration_list(kind, true)?;
          let span = Span {
            start: head_start,
            end: parser.ast.span(last).end,
          };
          let declaration = parser
            .ast
            .add_node(NodeData::VariableDeclaration { kind, declarations }, span);
          Ok(Some((declaration, Some(kind))))
        }
        None if parser.current_token.kind == TokenKind::Semi => Ok(None),
        None => Ok(Some((parser.expression()?, None))),
      },
    )?;

    let of = self.at_contextual_keyword("of");
    if let Some((left, kind)) = init
      && (of || self.current_token.kind == TokenKind::In)
    {
      match kind {
        Some(kind) => self.check_for_in_of_declaration(left, kind, of)?,
        None if of => self.check_for_of_left(left, starts_with_let)?,
        None => {}
      }
      if self.options.language == Language::JavaScript && kind.is_none() {
        self.validate_assignment_target(AssignmentOp::Assign, left)?;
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
      let span = Span {
        start,
        end: self.ast.span(body).end,
      };
      let data = if of {
        NodeData::ForOfStatement { left, right, body }
      } else {
        NodeData::ForInStatement { left, right, body }
      };
      return Ok(self.ast.add_node(data, span));
    }

    if let Some((declaration, Some(VariableKind::Const))) = init {
      self.check_const_initializers(declaration)?;
    }
    let init = init.map(|(init, _)| init);
    self.expect_after_expression(TokenKind::Semi)?;
    let test = if self.current_token.kind == TokenKind::Semi {
      None
    } else {
      Some(self.expression()?)
    };
    self.expect_after_expression(TokenKind::Semi)?;
    let update = if self.current_token.kind == TokenKind::RParen {
      None
    } else {
      Some(self.expression()?)
    };
    self.expect_after_expression(TokenKind::RParen)?;
    let body = self.loop_body()?;
    let span = Span {
      start,
      end: self.ast.span(body).end,
    };
    Ok(self.ast.add_node(
      NodeData::ForStatement {
        init,
        test,
        update,
        body,
      },
      span,
    ))
  }

  /// TypeScript 中 `for` 头部的 `using x`（显式资源管理，ES2026 未收录）。tsc 用
  /// `nextTokenIsBindingIdentifierOrStartOfDestructuringOnSameLineDisallowOf` 判断：`using`
  /// 之后同一行是名称（`of` 除外）、`{` 或 `[`。JavaScript 中 `using` 只是标识符。
  fn at_using_declaration(&self) -> Result<bool, ParseError> {
    if self.options.language != Language::TypeScript || !self.at_contextual_keyword("using") {
      return Ok(false);
    }
    let next = self.peek_token()?;
    if next.line_break_before {
      return Ok(false);
    }
    Ok(match next.kind {
      TokenKind::LBrace | TokenKind::LBracket => true,
      TokenKind::Ident => self.ast.source_text(next.span) != "of",
      kind => is_name_token(kind),
    })
  }

  /// for-in/of 头部的声明（§14.7.5 `var ForBinding` 与 ForDeclaration）：恰好一个声明符，且不带
  /// 初始化。tsc checker `checkGrammarForInOrForOfStatement` 报 TS1091/TS1188（多个声明符，位置
  /// 是第二个声明符）与 TS1189/TS1190（初始化，位置是绑定名）。
  ///
  /// 例外是 Annex B.3.5：非严格 JavaScript 中 `for (var x = a in b)` 合法，报尚未支持。
  fn check_for_in_of_declaration(
    &self,
    declaration: NodeId,
    kind: VariableKind,
    of: bool,
  ) -> Result<(), ParseError> {
    let NodeData::VariableDeclaration { declarations, .. } = self.ast.data(declaration) else {
      unreachable!("for heads with a keyword are declarations");
    };
    let declarators = self.ast.children(declarations);
    if let [_, second, ..] = declarators {
      return Err(ParseError {
        offset: self.ast.span(*second).start as usize,
        kind: ParseErrorKind::ForInOfMultipleDeclarations,
      });
    }
    let NodeData::VariableDeclarator {
      binding,
      initializer: Some(_),
    } = self.ast.data(declarators[0])
    else {
      return Ok(());
    };
    let annex_b = !of
      && kind == VariableKind::Var
      && self.options.language == Language::JavaScript
      && !self.name_context.strict;
    Err(if annex_b {
      ParseError {
        offset: self.ast.span(binding).start as usize,
        kind: ParseErrorKind::Unsupported(UnsupportedSyntax::ForInInitializer),
      }
    } else {
      self.lexical_binding_error(binding, ParseErrorKind::ForInOfInitializer)
    })
  }

  /// for-of 左侧表达式的 `[lookahead ∉ { let, async of }]`（§14.7.5）。tsc checker 的
  /// `checkGrammarForInOrForOfStatement` 对左侧为标识符 `async` 报 TS1106；TS 始终严格，`let`
  /// 已作为保留字被拒绝。括号中的 `(async)`、`(let)` 不受限制。
  ///
  /// 当前 token 是 `of`。`async of =>` 是 async 箭头函数（§15.9 要求 `async` 与参数之间不换行），
  /// 报尚未支持。
  fn check_for_of_left(&self, left: NodeId, starts_with_let: bool) -> Result<(), ParseError> {
    let offset = self.ast.span(left).start as usize;
    if starts_with_let {
      return Err(ParseError {
        offset,
        kind: ParseErrorKind::ForOfLeftStartsWithLet,
      });
    }
    if !self.is_async_identifier(left) {
      return Ok(());
    }
    let of = self.current_token;
    if !of.line_break_before && self.peek_token()?.kind == TokenKind::Arrow {
      return Err(self.unsupported(UnsupportedSyntax::ArrowFunction));
    }
    Err(ParseError {
      offset,
      kind: ParseErrorKind::ForOfLeftIsAsync,
    })
  }

  /// 普通 `for` 头部的 `const` 声明符都要有初始化（§14.3.1.1；tsc 的 TS1155）。
  fn check_const_initializers(&self, declaration: NodeId) -> Result<(), ParseError> {
    let NodeData::VariableDeclaration { declarations, .. } = self.ast.data(declaration) else {
      unreachable!("const for heads are declarations");
    };
    for &declarator in self.ast.children(declarations) {
      if let NodeData::VariableDeclarator {
        binding,
        initializer: None,
      } = self.ast.data(declarator)
      {
        return Err(self.lexical_binding_error(binding, ParseErrorKind::MissingConstInitializer));
      }
    }
    Ok(())
  }

  /// ES2026 §14.11 WithStatement：`with ( Expression ) Statement`。
  ///
  /// - §14.11.1：严格模式代码中是语法错误，在 `with` 处立即报告。TypeScript 的 binder
  ///   `checkStrictModeWithStatement` 不判断严格性，总是对首个 token 报 TS1101，与 TS 始终严格
  ///   一致；binder 诊断只在没有解析错误时出现，验收只要求拒绝，所以提前报告不改变结果。
  /// - §14.11.1：IsLabelledFunction(Statement) 为真是语法错误，体按 [`StatementPosition::Body`]
  ///   解析。
  /// - `with` 不建立词法作用域，也不改变循环、`switch` 与标签上下文。
  ///
  /// TypeScript main `tsc/internal/parser/parser.go` 的 `parseWithStatement`。
  fn with_statement(&mut self) -> Result<NodeId, ParseError> {
    if self.name_context.strict {
      return Err(self.with_in_strict_mode());
    }
    self.with_nesting_depth(|parser| {
      let start = parser.expect(TokenKind::With)?.start;
      let (object, _) = parser.parenthesized_condition()?;
      let body = parser.statement(StatementPosition::Body)?;
      let end = parser.ast.span(body).end;
      Ok(parser.ast.add_node(
        NodeData::WithStatement { object, body },
        Span { start, end },
      ))
    })
  }

  #[cold]
  fn with_in_strict_mode(&self) -> ParseError {
    self.error(ParseErrorKind::WithInStrictMode)
  }

  /// ES2026 §14.7.2 DoWhileStatement：`do Statement while ( Expression ) ;`。
  ///
  /// 结尾的分号总可以省略：§12.10.1 规则 1 的第三种情况在 `)` 之后为 do-while 插入分号，
  /// 不要求换行，所以 `do ; while (0) x` 合法。TypeScript main `parseDoStatement` 同样用
  /// `parseOptional(SemicolonToken)`。插入的分号不占源码，语句结束于 `)`。
  fn do_while_statement(&mut self) -> Result<NodeId, ParseError> {
    self.with_nesting_depth(|parser| {
      let start = parser.expect(TokenKind::Do)?.start;
      let body = parser.loop_body()?;
      parser.expect(TokenKind::While)?;
      let (test, mut end) = parser.parenthesized_condition()?;
      if parser.current_token.kind == TokenKind::Semi {
        end = parser.current_token.span.end;
        parser.advance()?;
      }
      Ok(parser.ast.add_node(
        NodeData::DoWhileStatement { body, test },
        Span { start, end },
      ))
    })
  }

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
  fn switch_statement(&mut self) -> Result<NodeId, ParseError> {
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

  /// ES2026 §14.15 TryStatement：`try Block Catch`、`try Block Finally` 或
  /// `try Block Catch Finally`。
  ///
  /// 两者都缺时报 [`ParseErrorKind::MissingCatchOrFinally`]（tsc `parseTryStatement` 的
  /// TS1472）。`try`、`finally` 的块与普通块语句相同，各计一层嵌套深度；整条语句再计一层。
  /// TypeScript main `tsc/internal/parser/parser.go` 的 `parseTryStatement`、`parseCatchClause`。
  fn try_statement(&mut self) -> Result<NodeId, ParseError> {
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
      if self.options.language == Language::TypeScript
        && self.current_token.kind == TokenKind::Colon
      {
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
      if parser.options.language == Language::TypeScript {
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
    let name = |id: NodeId| match self.ast.data(id) {
      NodeData::Identifier { text } => self.ast.text(text),
      other => unreachable!("binding names are identifiers, got {other:?}"),
    };
    let param_name = name(param);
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
        if name(binding) == param_name {
          return Err(self.catch_parameter_redeclaration(binding));
        }
      }
    }
    Ok(())
  }

  #[cold]
  fn catch_parameter_redeclaration(&self, binding: NodeId) -> ParseError {
    let NodeData::Identifier { text } = self.ast.data(binding) else {
      unreachable!("binding names are identifiers");
    };
    ParseError {
      offset: self.ast.span(binding).start as usize,
      kind: ParseErrorKind::Redeclaration {
        name: self.ast.text(text).to_owned(),
      },
    }
  }

  /// 解析 `( Expression )`，返回表达式和 `)` 的结束位置。
  ///
  /// 条件后的 `)` 与其他表达式后的 `)` 一样由 [`Self::expect_after_expression`] 判定：
  /// 能延续表达式但尚未实现的 token（如 `async x => x`、TS 的 `as`）报 `Unsupported`。
  fn parenthesized_condition(&mut self) -> Result<(NodeId, u32), ParseError> {
    self.expect(TokenKind::LParen)?;
    let test = self.expression()?;
    let end = self.expect_after_expression(TokenKind::RParen)?.end;
    Ok((test, end))
  }

  /// 在循环上下文中解析循环体，结束后恢复外层上下文。
  fn loop_body(&mut self) -> Result<NodeId, ParseError> {
    self.with_context(self.context.with(Context::ITERATION), |parser| {
      parser.statement(StatementPosition::Body)
    })
  }

  /// ES2026 §14.14 ThrowStatement：`throw [no LineTerminator here] Expression ;`。
  ///
  /// 换行之后不能插入分号结束 `throw`，因为表达式不可省略；tsc 在这里生成缺失的标识符，
  /// 由 checker 的 `checkThrowStatement` 在 `throw` 结束处报 TS1142（语法诊断）。
  fn throw_statement(&mut self) -> Result<NodeId, ParseError> {
    let keyword = self.expect(TokenKind::Throw)?;
    if self.current_token.line_break_before {
      return Err(ParseError {
        offset: keyword.end as usize,
        kind: ParseErrorKind::LineBreakAfterThrow,
      });
    }
    let argument = self.expression()?;
    let end = match self.statement_semicolon()? {
      Some(end) => end,
      None => self.ast.span(argument).end,
    };
    Ok(self.ast.add_node(
      NodeData::ThrowStatement { argument },
      Span {
        start: keyword.start,
        end,
      },
    ))
  }

  /// ES2026 §14.16 DebuggerStatement：`debugger ;`。
  fn debugger_statement(&mut self) -> Result<NodeId, ParseError> {
    let keyword = self.expect(TokenKind::Debugger)?;
    let end = self.statement_semicolon()?.unwrap_or(keyword.end);
    Ok(self.ast.add_node(
      NodeData::DebuggerStatement,
      Span {
        start: keyword.start,
        end,
      },
    ))
  }

  /// ES2026 §14.8 ContinueStatement 与 §14.9 BreakStatement。
  ///
  /// `break [no LineTerminator here] LabelIdentifier ;`：同一行的名称是标签；换行之后自动插入
  /// 分号，下一行是新语句。
  ///
  /// 早期错误（§14.8.1、§14.9.1）：
  /// - 不带标签的 `continue` 只能在循环内（[`Context::ITERATION`]），`break` 只能在循环或
  ///   `switch` 内（另看 [`Context::SWITCH`]）。
  /// - `break label` 的标签必须标记外层语句，`continue label` 的标签必须属于外层循环的 label set。
  ///   外层标签数不超过嵌套深度上限，线性查找。
  /// - 两者都不能跨越函数边界。
  ///
  /// TypeScript main `tsc/internal/checker/grammarchecks.go` 的
  /// `checkGrammarBreakOrContinueStatement` 报 TS1104、TS1105、TS1107、TS1115、TS1116，规则相同，
  /// 位置都是语句本身。
  fn break_or_continue_statement(&mut self) -> Result<NodeId, ParseError> {
    let keyword = self.current_token;
    let is_break = keyword.kind == TokenKind::Break;
    self.advance()?;
    let token = self.current_token;
    let label = if !token.line_break_before
      && matches!(
        token.kind,
        TokenKind::Ident | TokenKind::Yield | TokenKind::Await
      ) {
      Some(self.identifier(NameRole::Reference)?)
    } else {
      None
    };
    let valid = match label {
      Some(label) => {
        let name = self.identifier_text(label);
        self.labels[self.label_base..]
          .iter()
          .rev()
          .find(|outer| self.identifier_text(outer.label) == name)
          .is_some_and(|outer| is_break || outer.iteration)
      }
      None => {
        self.context.contains(Context::ITERATION)
          || (is_break && self.context.contains(Context::SWITCH))
      }
    };
    if !valid {
      return Err(ParseError {
        offset: keyword.span.start as usize,
        kind: match (is_break, label.is_some()) {
          (true, false) => ParseErrorKind::BreakOutsideIteration,
          (false, false) => ParseErrorKind::ContinueOutsideIteration,
          (true, true) => ParseErrorKind::UndefinedBreakTarget,
          (false, true) => ParseErrorKind::UndefinedContinueTarget,
        },
      });
    }
    let last = label.map_or(keyword.span.end, |label| self.ast.span(label).end);
    let end = self.statement_semicolon()?.unwrap_or(last);
    let data = if is_break {
      NodeData::BreakStatement { label }
    } else {
      NodeData::ContinueStatement { label }
    };
    Ok(self.ast.add_node(
      data,
      Span {
        start: keyword.span.start,
        end,
      },
    ))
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

  /// ES2026 §14.3.1 LexicalDeclaration 与 §14.3.2 VariableStatement：`var`、`let` 或 `const`
  /// 之后是逗号分隔的声明符，以分号结束。
  ///
  /// 调用方已确认当前 token 开始这种声明：`let` 是上下文关键字，由
  /// [`Self::at_let_declaration`] 判断，因此这里直接跳过关键字。TypeScript main
  /// `tsc/internal/parser/parser.go` 的 `parseVariableStatement`。
  fn variable_declaration(&mut self, kind: VariableKind) -> Result<NodeId, ParseError> {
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
  fn declaration_list(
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
    if self.options.language == Language::TypeScript && self.current_token.kind == TokenKind::Colon
    {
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
    let NodeData::Identifier { text } = self.ast.data(binding) else {
      unreachable!("binding names are identifiers");
    };
    self.ast.text(text) == "let"
  }

  /// 指向绑定名的 `let`/`const` 早期错误。
  #[cold]
  fn lexical_binding_error(&self, binding: NodeId, kind: ParseErrorKind) -> ParseError {
    ParseError {
      offset: self.ast.span(binding).start as usize,
      kind,
    }
  }

  /// 结束一条以分号结尾的语句。
  ///
  /// 遇到显式的 `;` 时消费它并返回它的结束位置。在 `}`、源码末尾或换行之前自动插入分号
  /// （ES2026 §12.10.1 规则 1、2），不消费 token，返回 `None`；插入的分号不占源码，
  /// 调用方以语句最后一个 token 的结束位置作为语句结尾。
  ///
  /// 能延续表达式的 token（运算符、`?`、`,`、赋值运算符等）已经被表达式解析消费；
  /// 尚未支持的延续由表达式解析或 lexer 报告，不会到达这里。
  fn statement_semicolon(&mut self) -> Result<Option<u32>, ParseError> {
    let token = self.current_token;
    if token.kind == TokenKind::Semi {
      self.advance()?;
      return Ok(Some(token.span.end));
    }
    if matches!(token.kind, TokenKind::RBrace | TokenKind::Eof) || token.line_break_before {
      return Ok(None);
    }
    Err(self.unexpected_after_expression(TokenKind::Semi))
  }
}
