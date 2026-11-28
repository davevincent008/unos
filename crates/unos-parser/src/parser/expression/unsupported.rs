//! 表达式解析失败后的冷路径诊断：沿刚建好的 AST 找回尚未支持的 async 函数、箭头函数和
//! TypeScript 类型断言，报 `Unsupported` 而不是语法错误。
//!
//! 这些都是临时脚手架：实现箭头函数与 async 的 cover grammar、TypeScript 的 `as`/`satisfies`
//! 之后，对应的分支应当删除，而不是继续在这里叠加例外。

use crate::ast::{AssignmentOp, NodeData, NodeId, TextRef, UpdateOp};
use crate::parser::{
  Context, NameRole, ParseError, ParseErrorKind, Parser, Token, TokenKind, UnsupportedSyntax,
  is_name_token, validate_name,
};

impl Parser<'_, '_> {
  /// `async (…)` 在完整语法中可能是 async 箭头函数的参数列表（ES2026 §15.9
  /// CoverCallExpressionAndAsyncArrowHead）。TypeScript 的参数还可以带 `public` 等修饰符：
  /// 按实参解析时，`public`、`private`、`protected` 是严格模式保留字，`readonly`、`override`
  /// 之后缺少 `)`。这两种情况报尚未支持，不报语法错误。
  ///
  /// 只在出错时调用，不增加成功路径的开销。JavaScript 的箭头参数要么是合法实参，要么在
  /// 其他位置报尚未支持（默认值、解构、rest），不需要这条例外。
  #[cold]
  pub(super) fn async_arrow_head_error(&self, callee: NodeId, error: ParseError) -> ParseError {
    let modifier_like = match &error.kind {
      ParseErrorKind::UnexpectedToken {
        expected: TokenKind::RParen,
        ..
      } => true,
      ParseErrorKind::ReservedWordAsIdentifier { name } => {
        matches!(name.as_str(), "public" | "private" | "protected")
      }
      _ => false,
    };
    if self.is_ts() && modifier_like && self.is_async_identifier(callee) {
      return self.unsupported(UnsupportedSyntax::ArrowFunction);
    }
    error
  }

  /// 表达式之后没有遇到 `expected`。
  ///
  /// 当前子集只认识一部分能接在表达式后面的 token。完整语法中可能延续表达式的 token
  /// 报尚未支持；其余 token 确实不能出现在这里，报 [`ParseErrorKind::UnexpectedToken`]。
  #[cold]
  pub(in crate::parser) fn unexpected_after_expression(&self, expected: TokenKind) -> ParseError {
    let token = self.current_token;
    let typescript = self.is_ts();
    let syntax = if let Some(syntax) = self.async_expression() {
      // 必须先于 `as`、`satisfies`：`async as => as` 是箭头函数。
      Some(syntax)
    } else if typescript
      && !token.line_break_before
      && (self.at_contextual_keyword("as") || self.at_contextual_keyword("satisfies"))
    {
      Some(UnsupportedSyntax::TypeAssertion)
    } else if typescript && expected == TokenKind::RParen && token.kind == TokenKind::Colon {
      // `(a: T) => …`、`(a, b: T) => …` 的参数类型注解。
      Some(UnsupportedSyntax::ArrowFunction)
    } else if typescript && token.kind == TokenKind::Colon && self.after_arrow_parameters() {
      // `(a): T => …`、`(a, b = 1): T => …`、`async (a): T => …` 的返回类型注解。
      Some(UnsupportedSyntax::ArrowFunction)
    } else {
      None
    };
    self.error(syntax.map_or(
      ParseErrorKind::UnexpectedToken {
        expected,
        found: token.kind,
      },
      ParseErrorKind::Unsupported,
    ))
  }

  /// 刚解析完的表达式中最后一个 AssignmentExpression 位置上的子表达式；没有初始值的声明项
  /// 返回 `None`。
  ///
  /// 子节点先于父节点加入，因此最后一个节点是表达式的根；变量声明中是刚结束的声明项。
  /// 再沿右边缘进入赋值的右侧、条件的 `alternate` 和逗号表达式的最后一项：这些位置都能
  /// 放箭头函数，`x = async y => y`、`a, (b): T => b` 都合法。
  fn last_expression(&self) -> Option<NodeId> {
    let id = self.ast.last_node()?;
    debug_assert!(self.ast.span(id).end <= self.current_token.span.start);
    let mut id = match self.ast.data(id) {
      NodeData::VariableDeclarator { initializer, .. } => initializer?,
      _ => id,
    };
    loop {
      id = match self.ast.data(id) {
        NodeData::AssignmentExpression { right, .. } => right,
        NodeData::ConditionalExpression { alternate, .. } => alternate,
        NodeData::SequenceExpression { expressions } => *self.ast.children(expressions).last()?,
        _ => return Some(id),
      };
    }
  }

  /// 刚解析完的表达式是否可能是箭头函数的参数列表：括号内是一个参数或逗号分隔的多个参数，
  /// 或以未转义的 `async` 为被调用者的调用 `async(…)`（ES2026 §15.9
  /// CoverCallExpressionAndAsyncArrowHead）。参数是标识符，或带默认值的标识符 `a = 1`。
  ///
  /// 箭头函数不能作运算符的操作数，所以只看 [`Self::last_expression`]。对应 TypeScript main
  /// `tsc/internal/parser/parser.go` 的 `isParenthesizedArrowFunctionExpressionWorker`：`(a,`、
  /// `(a=`、`(a)` 开头时按箭头函数试探解析。
  #[cold]
  fn after_arrow_parameters(&self) -> bool {
    let Some(id) = self.last_expression() else {
      return false;
    };
    let parameter = |id: NodeId| match self.ast.data(id) {
      NodeData::Identifier { .. } => true,
      NodeData::AssignmentExpression {
        operator: AssignmentOp::Assign,
        left,
        ..
      } => matches!(self.ast.data(left), NodeData::Identifier { .. }),
      _ => false,
    };
    match self.ast.data(id) {
      NodeData::ParenthesizedExpression { expression } => match self.ast.data(expression) {
        NodeData::SequenceExpression { expressions } => self
          .ast
          .children(expressions)
          .iter()
          .all(|&id| parameter(id)),
        _ => parameter(expression),
      },
      NodeData::CallExpression { callee, .. } => self.is_async_identifier(callee),
      _ => false,
    }
  }

  /// 刚解析完的表达式以未转义的 `async` 结尾、当前 token 使它成为尚未支持的 async 函数或
  /// async 箭头函数时，返回对应的语法。
  ///
  /// 为了性能：`async` 在成功路径上就是普通标识符，`primary` 不为每个名称多做一次比较。只有
  /// 表达式之后出现意外 token、解析必然中止时，才沿最后一个表达式的右边缘找回 `async`；循环
  /// 步数不超过表达式嵌套上限，至多预读一个 token，没有回溯。
  ///
  /// - `async function`（ES2026 §15.6、§15.8）是 PrimaryExpression，可以作运算符的操作数。
  /// - `async x =>`（ES2026 §15.9）是 AssignmentExpression，不能作运算符的操作数。
  ///
  /// TypeScript main `tsc/internal/parser/parser.go` 的 `nextTokenIsFunctionKeywordOnSameLine` 和
  /// `nextIsUnParenthesizedAsyncArrowFunction` 有同样的换行限制。
  #[cold]
  fn async_expression(&self) -> Option<UnsupportedSyntax> {
    let token = self.current_token;
    if token.line_break_before || !is_name_token(token.kind) {
      return None;
    }
    let mut id = self.last_expression()?;
    let mut operand = false;
    let text = loop {
      id = match self.ast.data(id) {
        NodeData::Identifier { text } => break text,
        NodeData::BinaryExpression { right, .. } => right,
        NodeData::UnaryExpression { argument, .. }
        | NodeData::UpdateExpression {
          operator: UpdateOp::PrefixIncrement | UpdateOp::PrefixDecrement,
          argument,
        } => argument,
        _ => return None,
      };
      operand = true;
    };
    // ES2026 §5.1.5：含转义的拼写不是 `async`，它的文本在字符串池中。
    if !matches!(text, TextRef::Source(_)) || self.ast.text(text) != "async" {
      return None;
    }
    if token.kind == TokenKind::Function {
      return Some(UnsupportedSyntax::AsyncFunction);
    }
    if operand || !self.can_bind_async_arrow_parameter(token) {
      return None;
    }
    let arrow = self.peek_token().ok()?;
    (arrow.kind == TokenKind::Arrow && !arrow.line_break_before)
      .then_some(UnsupportedSyntax::ArrowFunction)
  }

  /// `token` 能否作 `async x =>` 的参数名。含转义的名称不在这里解码，视为可以，
  /// 这样只会把个别非法输入报成尚未支持。
  fn can_bind_async_arrow_parameter(&self, token: Token) -> bool {
    // ES2026 §15.9：AsyncArrowBindingIdentifier 带 [+Await]。tsc 的
    // tryParseAsyncSimpleArrowFunctionExpression 不在 await 上下文中解析参数，不能断定非法。
    let context = if self.is_ts() {
      self.context.without(Context::AWAIT)
    } else {
      self.context.with(Context::AWAIT)
    };
    token.contains_escape
      || validate_name(self.ast.source_text(token.span), NameRole::Binding, context).is_ok()
  }
}
