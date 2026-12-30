//! 装饰器（提案 decorators，<https://github.com/tc39/ecma262/pull/2417>）。
//!
//! 对应 TypeScript main（核对时为 `b7dbe4cb`）`tsc/internal/parser/parser.go` 的 `parseDecorator`、
//! `parseDecoratedExpression` 与 `parseModifiersEx`，以及 grammarchecks.go 的
//! `checkGrammarDecorator`。tsc 先按 LeftHandSideExpression 解析再检查形状，这里直接按产生式解析，
//! 接受的写法相同。
//!
//! 只有 lexer 认识 `@` 时（TypeScript，或开启 [`Proposals::DECORATORS`](crate::Proposals) 的
//! JavaScript）才会到达这里。装饰器列表先于被装饰的 class 或成员解析：class 的装饰器在外层的
//! 上下文中，不受 class 的严格模式影响（Test262 的 `class-valid-*` 在非严格代码中使用
//! `@yield`、`@await`）；成员的装饰器在类体中，可以引用类体声明的私有名称。

use crate::ast::{NodeData, NodeId};
use crate::parser::{
  Failed, NameRole, ParseError, ParseErrorKind, Parser, TokenKind, is_name_token,
};

impl<const CHECK: bool, const TOKENS: bool> Parser<'_, '_, CHECK, TOKENS> {
  /// DecoratorList，当前 token 是 `@`。返回 DecoratorList 节点。
  #[inline(never)]
  pub(in crate::parser) fn decorators(&mut self) -> Result<NodeId, Failed> {
    let start = self.state.current_token.span.start;
    let top = self.scratch.list.len();
    while self.state.current_token.kind == TokenKind::At {
      let decorator = self.decorator()?;
      self.scratch.list.push(decorator);
    }
    let decorators = self.flush_list(top);
    Ok(self.finish(start, NodeData::DecoratorList { decorators }))
  }

  /// `@ DecoratorMemberExpression`、`@ DecoratorCallExpression` 或
  /// `@ DecoratorParenthesizedExpression`，表达式加一层嵌套深度。
  fn decorator(&mut self) -> Result<NodeId, Failed> {
    let start = self.expect(TokenKind::At)?.start;
    let expression = self.with_nesting_depth(Self::decorator_expression)?;
    Ok(self.finish(start, NodeData::Decorator { expression }))
  }

  /// 装饰器的表达式。`[` 不属于装饰器：`@d [x]() {}` 装饰计算属性名的方法。
  ///
  /// 不能继续装饰器的 `.`、`(`、`?.` 与模板也不能开始被装饰的 class 或成员，因此直接报错。
  fn decorator_expression(&mut self) -> Result<NodeId, Failed> {
    let mut called = false;
    let mut expression = match self.state.current_token.kind {
      TokenKind::LParen => {
        let expression = self.parenthesized_expression()?;
        return match self.state.current_token.kind {
          TokenKind::Dot
          | TokenKind::LParen
          | TokenKind::QuestionDot
          | TokenKind::NoSubstitutionTemplate
          | TokenKind::TemplateHead => Err(self.error(ParseErrorKind::InvalidDecoratorExpression)),
          _ => Ok(expression),
        };
      }
      kind if is_name_token(kind) => self.identifier(NameRole::Reference)?,
      _ => return Err(self.error(ParseErrorKind::InvalidDecoratorExpression)),
    };
    loop {
      expression = match self.state.current_token.kind {
        TokenKind::Dot if !called => self.static_member(expression)?,
        TokenKind::LParen if !called => {
          called = true;
          self.call(expression, false)?
        }
        // TypeScript：`checkGrammarDecorator` 允许非空断言与类型实参。
        TokenKind::Bang if self.is_ts() && !self.state.current_token.line_break_before => {
          self.non_null(expression)?
        }
        // 实例化表达式 `@d<T>`、`@d<T>()`（`checkGrammarDecorator` 跳过 ExpressionWithTypeArguments）。
        TokenKind::Less | TokenKind::LessLess if self.is_ts() => {
          match self.instantiation(expression)? {
            Some(instantiation) => instantiation,
            None => return Ok(expression),
          }
        }
        TokenKind::Dot
        | TokenKind::LParen
        | TokenKind::QuestionDot
        | TokenKind::NoSubstitutionTemplate
        | TokenKind::TemplateHead => {
          return Err(self.error(ParseErrorKind::InvalidDecoratorExpression));
        }
        _ => return Ok(expression),
      };
    }
  }

  /// 带装饰器的 ClassExpression，当前 token 是 `@`。
  pub(super) fn decorated_class_expression(&mut self) -> Result<NodeId, Failed> {
    let decorators = self.decorators()?;
    if self.state.current_token.kind != TokenKind::Class {
      return Err(self.decorator_not_allowed(decorators));
    }
    self.class_expression(Some(decorators))
  }

  /// `decorators` 所在的位置不能有装饰器，错误位于首个装饰器。
  #[cold]
  pub(in crate::parser) fn decorator_not_allowed(&self, decorators: NodeId) -> Failed {
    self.fail(ParseError {
      offset: self.ast.span(decorators).start,
      kind: ParseErrorKind::DecoratorNotAllowed,
    })
  }
}
