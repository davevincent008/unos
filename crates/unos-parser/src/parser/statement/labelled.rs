use super::{Label, StatementPosition};
use crate::ast::FunctionFlags;
use crate::ast::{NodeData, NodeId, Span};
use crate::parser::{Failed, ParseError, ParseErrorKind, Parser, TokenKind};

impl<const CHECK: bool, const TOKENS: bool> Parser<'_, '_, CHECK, TOKENS> {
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
  pub(super) fn labelled_statement(
    &mut self,
    first: NodeId,
    position: StatementPosition,
  ) -> Result<NodeId, Failed> {
    let chain = self.scratch.labels.len();
    let depth = self.state.depth;
    let result = self.labelled_chain(first, position, chain);
    self.scratch.labels.truncate(chain);
    self.state.depth = depth;
    result
  }

  /// [`Self::labelled_statement`] 的主体；调用方负责弹出标签、恢复深度。
  fn labelled_chain(
    &mut self,
    first: NodeId,
    position: StatementPosition,
    chain: usize,
  ) -> Result<NodeId, Failed> {
    let mut label = first;
    loop {
      self.push_label(label)?;
      self.expect(TokenKind::Colon)?;
      if !(matches!(
        self.state.current_token.kind,
        TokenKind::Ident | TokenKind::Yield | TokenKind::Await
      ) && self.peek_token()?.kind == TokenKind::Colon)
      {
        break;
      }
      // LabelIdentifier 的名称规则与 IdentifierReference 相同（ES2026 §13.1.1）。
      label = self.label_identifier()?;
    }
    if self.is_ts() && self.at_labelled_declaration()? {
      self.report_at(label, ParseErrorKind::LabelNotAllowedHere)?;
      let body = self.scoped_declaration(position)?;
      return Ok(self.finish_labels(body, chain));
    }
    let body = match self.state.current_token.kind {
      TokenKind::Function => self.labelled_function(position)?,
      kind => {
        // 循环的 label set 包含直接标记它的整串标签（§14.7.1.2 LoopEvaluation、§14.13.4
        // LabelledEvaluation）。
        if matches!(kind, TokenKind::While | TokenKind::Do | TokenKind::For) {
          for label in &mut self.scratch.labels[chain..] {
            label.iteration = true;
          }
        }
        self.statement(position)?
      }
    };
    Ok(self.finish_labels(body, chain))
  }

  /// 由内到外为 `scratch.labels[chain..]` 的各个标签生成 LabeledStatement，最内层的体是 `body`。
  #[inline]
  fn finish_labels(&mut self, mut body: NodeId, chain: usize) -> NodeId {
    let end = self.ast.span(body).end;
    for label in self.scratch.labels[chain..].iter().rev() {
      let start = self.ast.span(label.label).start;
      body = self.ast.add_node(
        NodeData::LabeledStatement {
          label: label.label,
          body,
        },
        Span { start, end },
      );
    }
    body
  }

  /// 检查 §14.13.1 ContainsDuplicateLabels 后压入一个标签，并加一层嵌套深度。
  fn push_label(&mut self, label: NodeId) -> Result<(), Failed> {
    let name = self.ast.identifier_name(label);
    if self.scratch.labels[self.state.label_base..]
      .iter()
      .any(|outer| self.ast.identifier_name(outer.label) == name)
    {
      self.report_at(label, ParseErrorKind::DuplicateLabel)?;
    }
    let limit = self.options.max_nesting_depth;
    if self.state.depth == limit {
      return Err(self.fail(ParseError {
        offset: self.ast.span(label).start,
        kind: ParseErrorKind::NestingTooDeep { limit },
      }));
    }
    self.state.depth += 1;
    self.scratch.labels.push(Label {
      label,
      iteration: false,
    });
    Ok(())
  }

  /// TypeScript 中标签之后是否是声明或 `var` 语句。
  ///
  /// TypeScript main `tsc/internal/binder/binder.go` 的 `checkStrictModeLabeledStatement` 对
  /// `ast.IsDeclarationStatement` 或 `ast.IsVariableStatement` 的体报 TS1344（TS 7 始终严格，
  /// 不再判断严格性），指向直接标记它的标签。JavaScript 接受 `a: var x;`（ES2026 §14.13 的
  /// LabelledItem 包含 VariableStatement）。`import`、`export` 不在这里判断，由
  /// [`Self::statement`] 按不在顶层的模块声明拒绝。
  fn at_labelled_declaration(&self) -> Result<bool, Failed> {
    Ok(match self.state.current_token.kind {
      TokenKind::Var
      | TokenKind::Const
      | TokenKind::Function
      | TokenKind::Class
      | TokenKind::At
      | TokenKind::Enum => true,
      TokenKind::Ident => {
        self.at_let_declaration()?
          || self.at_using_declaration(false)?
          || self.at_async_function()?
          || self.at_interface_declaration()?
          || self.at_ts_declaration()?
      }
      TokenKind::Await => self.at_await_using_declaration()?,
      _ => false,
    })
  }

  /// JavaScript 中标签之后的 `function`（TypeScript 已由 [`Self::at_labelled_declaration`]
  /// 报告）。
  ///
  /// LabelledItem 只含 FunctionDeclaration，不含 generator 与 async 函数（ES2026 §14.13）。
  /// 函数声明本身也是早期错误（§14.13.1），只有 Annex B.3.1 Labelled Function Declarations
  /// 在非严格代码中放宽；循环体和 `if` 子句中的带标签函数仍是语法错误（§14.7.1.1、§14.6.1 的
  /// IsLabelledFunction）。放宽后它按标签链所在的语句列表声明名称（§14.13 的
  /// LexicallyDeclaredNames、TopLevelVarDeclaredNames 都穿过标签取 LabelledItem），与列表中
  /// 直接出现的函数声明相同，块中适用 Annex B.3.2.4 的重名放宽。
  fn labelled_function(&mut self, position: StatementPosition) -> Result<NodeId, Failed> {
    if let StatementPosition::ListItem(body_kind) = position
      && !self.strict()
      && self.peek_token()?.kind != TokenKind::Star
    {
      let start = self.state.current_token.span.start;
      return self.function_declaration(start, FunctionFlags::NONE, body_kind, false);
    }
    self.misplaced_declaration(position)
  }
}
