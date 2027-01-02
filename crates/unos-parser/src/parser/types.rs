//! TypeScript 的类型文法，对应 TypeScript main `tsc/internal/parser/parser.go` 的 `parseType` 与
//! 它调用的各函数，以及 `tsc/internal/checker` 中对类型的语法检查。
//!
//! 这里是类型的骨架与基本类型；类型运算符、条件、函数、映射、`typeof` 与 `import()` 类型在
//! [`type_operators`](super::type_operators)，对象类型的成员在 [`type_members`](super::type_members)。
//!
//! 一遍解析，不回溯。`(` 是括号还是函数类型的参数，用克隆的 lexer 前瞻判断。lexer 总是把 `>`
//! 单独切出，嵌套类型实参末尾的 `>>` 不需要拆分；类型实参开头的 `<<` 由 [`Rescan::LessThan`] 拆开。

use super::error::decode_name;
use super::type_members::TypeMemberOwner;
use super::{Context, Failed, NameRole, ParseErrorKind, Parser, TokenKind, is_name_token};
use crate::ast::{
  KeywordTypeKind, NodeData, NodeId, NodeRange, TextRef, TypeOperatorKind, UnaryOp,
};
use crate::parser::Token;
use crate::parser::identifier::Contextual;
use crate::parser::lexer::Rescan;
use crate::parser::private_names::PrivateUse;

/// 元组元素的种类，对应 checker.go 的 `getTupleElementFlags`。
#[derive(Clone, Copy, PartialEq, Eq)]
enum TupleElement {
  Required,
  Optional,
  /// `...T[]`。
  Rest,
  /// `...T`，`T` 不是数组类型：是否为剩余元素取决于类型信息。
  Variadic,
}

/// 实体名的用途，决定 `.` 之后能是什么（parser.go `parseEntityName` 的两个参数）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EntityName {
  /// 类型引用：任意 IdentifierName，可以是保留字。
  Type,
  /// `typeof` 的操作数：同 [`Self::Type`]，还可以是私有名称。
  Query,
  /// `import a = b.c` 的 module reference：Identifier，不能是保留字。
  Module,
}

/// 类型名称 `name` 对应的关键字类型。这些词不在 lexer 的上下文关键字表中：
/// `undefined`、`object` 等在表达式里很常见，加进去会让它们走名称校验的慢路径。
fn keyword_type(name: &str) -> Option<KeywordTypeKind> {
  Some(match name {
    "any" => KeywordTypeKind::Any,
    "bigint" => KeywordTypeKind::BigInt,
    "boolean" => KeywordTypeKind::Boolean,
    "never" => KeywordTypeKind::Never,
    "number" => KeywordTypeKind::Number,
    "object" => KeywordTypeKind::Object,
    "string" => KeywordTypeKind::String,
    "symbol" => KeywordTypeKind::Symbol,
    "undefined" => KeywordTypeKind::Undefined,
    "unknown" => KeywordTypeKind::Unknown,
    _ => return None,
  })
}

impl<const CHECK: bool, const TOKENS: bool> Parser<'_, '_, CHECK, TOKENS> {
  /// 解析一个类型（parser.go `parseType`）。每层计一层嵌套深度，数组后缀、联合的各项与条件类型
  /// `:` 分支的长链不另计。
  pub(super) fn ts_type(&mut self) -> Result<NodeId, Failed> {
    self.with_nesting_depth(|parser| {
      let ty = parser.non_conditional_type()?;
      if matches!(
        parser.state.current_token.kind,
        TokenKind::Extends | TokenKind::Question
      ) && parser.at_conditional_type()
      {
        return parser.conditional_type(ty);
      }
      Ok(ty)
    })
  }

  /// 条件类型之外的类型，或条件类型中 `extends` 之前的部分。
  ///
  /// 多数类型只是一个关键字或名称：先解析开头的基本类型，后面没有 `[`、`!`、`&`、`|` 时直接返回，
  /// 有则交给 [`Self::union_type`] 接着解析，不经过联合、交叉与后缀各层。
  #[cfg_attr(not(debug_assertions), inline(always))]
  pub(super) fn non_conditional_type(&mut self) -> Result<NodeId, Failed> {
    let token = self.state.current_token;
    let first = match token.kind {
      TokenKind::Pipe | TokenKind::Ampersand => None,
      // 关键字类型最常见，在这里判断就不必进入 `primary_type` 的大栈帧。它们与 `named_type` 中的
      // 类型运算符没有重名，先后判断结果相同。
      TokenKind::Ident => match keyword_type(self.ast.source_text(token.span)) {
        Some(kind) => Some(self.keyword(token, kind)?),
        None if token.contextual == Contextual::Abstract && self.at_function_type()? => {
          return self.function_type();
        }
        None => Some(self.operand_type()?),
      },
      TokenKind::LParen | TokenKind::Less | TokenKind::New if self.at_function_type()? => {
        return self.function_type();
      }
      _ => Some(self.operand_type()?),
    };
    match (first, self.state.current_token.kind) {
      (Some(ty), kind)
        if !matches!(
          kind,
          TokenKind::LBracket | TokenKind::Bang | TokenKind::Ampersand | TokenKind::Pipe
        ) =>
      {
        Ok(ty)
      }
      _ => self.union_type(first),
    }
  }

  /// `first` 是已经解析的开头的基本类型，下同。
  fn union_type(&mut self, first: Option<NodeId>) -> Result<NodeId, Failed> {
    self.type_operands(TokenKind::Pipe, first, Self::intersection_type, |types| {
      NodeData::UnionType { types }
    })
  }

  fn intersection_type(&mut self, first: Option<NodeId>) -> Result<NodeId, Failed> {
    self.type_operands(TokenKind::Ampersand, first, Self::postfix_type, |types| {
      NodeData::IntersectionType { types }
    })
  }

  /// 类型的起点：已解析的 `first` 的起点，否则是当前 token。
  fn type_start(&self, first: Option<NodeId>) -> u32 {
    first.map_or(self.state.current_token.span.start, |first| {
      self.ast.span(first).start
    })
  }

  /// 由 `operator` 分隔的一组类型，允许一个前导 `operator`；运算符前后都可以换行（parser.go
  /// `parseUnionOrIntersectionType`）。只有一项且没有前导运算符时直接返回这一项。
  ///
  /// 运算符之后不能直接是函数类型或构造类型，必须加括号（`parseFunctionOrConstructorTypeToError`）。
  #[inline]
  fn type_operands(
    &mut self,
    operator: TokenKind,
    first: Option<NodeId>,
    operand: impl Fn(&mut Self, Option<NodeId>) -> Result<NodeId, Failed>,
    node: impl FnOnce(NodeRange) -> NodeData,
  ) -> Result<NodeId, Failed> {
    let start = self.type_start(first);
    let leading = first.is_none() && self.state.current_token.kind == operator;
    if leading {
      self.advance()?;
    }
    let first = if leading {
      self.operand_or_function_type(&operand)?
    } else {
      operand(self, first)?
    };
    if !leading && self.state.current_token.kind != operator {
      return Ok(first);
    }
    let top = self.scratch.list.len();
    self.scratch.list.push(first);
    while self.state.current_token.kind == operator {
      self.advance()?;
      let next = self.operand_or_function_type(&operand)?;
      self.scratch.list.push(next);
    }
    let types = self.flush_list(top);
    Ok(self.finish(start, node(types)))
  }

  /// 联合或交叉中运算符之后的一项。它不能以函数类型或构造类型开头，带恢复时报告后按这种类型解析。
  #[inline]
  fn operand_or_function_type(
    &mut self,
    operand: &impl Fn(&mut Self, Option<NodeId>) -> Result<NodeId, Failed>,
  ) -> Result<NodeId, Failed> {
    let token = self.state.current_token;
    if (matches!(
      token.kind,
      TokenKind::LParen | TokenKind::Less | TokenKind::New
    ) || token.contextual == Contextual::Abstract)
      && self.at_function_type()?
    {
      self.report_here(ParseErrorKind::UnparenthesizedFunctionType)?;
      return self.function_type();
    }
    operand(self, None)
  }

  /// 类型运算符或基本类型（parser.go `parseTypeOperatorOrHigher`），不含后缀。
  #[inline]
  fn operand_type(&mut self) -> Result<NodeId, Failed> {
    if !self.state.context.contains(Context::NO_CONDITIONAL_TYPE) {
      return self.primary_type();
    }
    self.operand_in_extends()
  }

  /// [`Context::NO_CONDITIONAL_TYPE`] 中的 [`Self::operand_type`]：类型运算符沿用它，基本类型的内部
  /// （括号、类型实参、成员等）清除它。
  #[cold]
  #[inline(never)]
  fn operand_in_extends(&mut self) -> Result<NodeId, Failed> {
    let operator = matches!(
      self.state.current_token.contextual,
      Contextual::Keyof | Contextual::Unique | Contextual::Readonly | Contextual::Infer
    );
    if operator && self.peek_token()?.kind != TokenKind::Dot {
      return self.primary_type();
    }
    let context = self.state.context.without(Context::NO_CONDITIONAL_TYPE);
    self.with_context(context, Self::primary_type)
  }

  /// 基本类型与同一行的 `[]`、`[K]` 后缀（parser.go `parsePostfixTypeOrHigher`）。
  ///
  /// JSDoc 后缀 `T?`、`T!` 在 `.ts` 中总是语法类错误（checker.go `checkJSDocTypeIsInJsFile`），这里
  /// 停在 `?`、`!`，由调用方报多余的 token；元组的可选元素 `T?` 由 [`Self::tuple_element`] 处理。
  /// 试探表达式中的类型实参时读完 `T!` 再报：回退后 `f<T!>(x)` 会成为合法的比较，tsc 则报 TS17019。
  pub(super) fn postfix_type(&mut self, first: Option<NodeId>) -> Result<NodeId, Failed> {
    let start = self.type_start(first);
    let mut ty = match first {
      Some(first) => first,
      None => self.operand_type()?,
    };
    // 后缀属于运算符的操作数，`infer X` 则不能有后缀。
    if matches!(
      self.state.current_token.kind,
      TokenKind::LBracket | TokenKind::Bang
    ) && matches!(
      self.ast.data(ty),
      NodeData::TypeOperator { .. } | NodeData::InferType { .. }
    ) {
      return Ok(ty);
    }
    while matches!(
      self.state.current_token.kind,
      TokenKind::LBracket | TokenKind::Bang
    ) && !self.state.current_token.line_break_before
    {
      if self.state.current_token.kind == TokenKind::Bang {
        if !self.state.attempt.is_type_arguments() {
          break;
        }
        self.advance()?;
        self.defer_type_error(start, ParseErrorKind::JsDocType)?;
        continue;
      }
      self.advance()?;
      if self.state.current_token.kind != TokenKind::RBracket && self.can_start_type()? {
        let context = self.state.context.without(Context::NO_CONDITIONAL_TYPE);
        let index = self.with_context(context, Self::ts_type)?;
        self.expect(TokenKind::RBracket)?;
        ty = self.finish(start, NodeData::IndexedAccessType { object: ty, index });
        continue;
      }
      self.expect(TokenKind::RBracket)?;
      ty = self.finish(start, NodeData::ArrayType { element: ty });
    }
    Ok(ty)
  }

  /// parser.go `parseNonArrayType`，以及 `parseTypeOperatorOrHigher` 中的类型运算符。函数类型与构造
  /// 类型不会到这里，`(` 总是括号类型。
  fn primary_type(&mut self) -> Result<NodeId, Failed> {
    let token = self.state.current_token;
    match token.kind {
      TokenKind::Ident => self.named_type(token),
      TokenKind::String
      | TokenKind::Number
      | TokenKind::BigInt
      | TokenKind::NoSubstitutionTemplate
      | TokenKind::True
      | TokenKind::False
      | TokenKind::Null
      | TokenKind::Minus => self.literal_type(),
      TokenKind::Void => {
        self.advance()?;
        Ok(self.ast.add_node(
          NodeData::KeywordType {
            kind: KeywordTypeKind::Void,
          },
          token.span,
        ))
      }
      TokenKind::This => {
        self.advance()?;
        let this = self.ast.add_node(NodeData::ThisType, token.span);
        if self.at_type_predicate() {
          return self.type_predicate_rest(this);
        }
        Ok(this)
      }
      TokenKind::LBracket => self.tuple_type(),
      TokenKind::LParen => {
        self.advance()?;
        let ty = self.ts_type()?;
        self.expect(TokenKind::RParen)?;
        Ok(self.finish(token.span.start, NodeData::ParenthesizedType { ty }))
      }
      TokenKind::LBrace if !self.at_mapped_type()? => {
        let members = self.type_members(TypeMemberOwner::TypeLiteral)?;
        Ok(self.finish(token.span.start, NodeData::TypeLiteral { members }))
      }
      TokenKind::LBrace => self.mapped_type(),
      TokenKind::Typeof => self.type_query(),
      TokenKind::Import => self.import_type(token.span.start, false),
      TokenKind::TemplateHead => self.template_literal_type(),
      // JSDoc 类型在 `.ts` 中由 checker.go `checkJSDocTypeIsInJsFile` 拒绝。
      TokenKind::Star
      | TokenKind::StarEqual
      | TokenKind::Question
      | TokenKind::QuestionQuestion
      | TokenKind::Bang => self.jsdoc_type(token),
      // 需要加括号的位置上的构造类型，如 `keyof new () => A`。
      TokenKind::New => Err(self.error(ParseErrorKind::ExpectedType)),
      kind if is_name_token(kind) => self.type_reference(),
      _ => self.missing_type(),
    }
  }

  /// JSDoc 类型 `*`、`?T`、`!T`（parser.go `parseJSDocAllType`、`parseJSDocNullableType`、
  /// `parseJSDocNonNullableType`），当前 token `token` 是它的开头。只在试探表达式中的类型实参时
  /// 读完它，见 [`Self::defer_type_error`]。
  #[cold]
  #[inline(never)]
  fn jsdoc_type(&mut self, token: Token) -> Result<NodeId, Failed> {
    if self.state.attempt.is_type_arguments() {
      match token.kind {
        // `*=` 拆成 `*` 与 `=`，后者不能延续类型：不消费它，列表在此结束。
        TokenKind::StarEqual => {}
        TokenKind::Star => self.advance()?,
        // `??` 是两个 `?` 前缀。
        _ => {
          self.advance()?;
          self.with_nesting_depth(|parser| parser.postfix_type(None))?;
        }
      }
    }
    self.defer_type_error(token.span.start, ParseErrorKind::JsDocType)?;
    Ok(self.placeholder_type())
  }

  /// 当前 token 不能开始类型。tsc 的 `parseTypeReference` 此时报 TS1110，得到缺失的名称而不消费
  /// token。
  #[cold]
  fn missing_type(&mut self) -> Result<NodeId, Failed> {
    self.defer_type_error(
      self.state.current_token.span.start,
      ParseErrorKind::ExpectedType,
    )?;
    Ok(self.placeholder_type())
  }

  /// 推迟的错误所在的类型，不会留在 AST 中，见 [`Self::defer_type_error`]。
  #[cold]
  pub(super) fn placeholder_type(&mut self) -> NodeId {
    let end = self.state.prev_token_end;
    self.finish(
      end,
      NodeData::KeywordType {
        kind: KeywordTypeKind::Any,
      },
    )
  }

  /// 当前的 `{` 是否开始映射类型（parser.go `isStartOfMappedType`）：`{` 之后是 `+`/`-` 加
  /// `readonly`，或可选的 `readonly` 之后是 `[名称 in`。否则是对象类型。
  fn at_mapped_type(&self) -> Result<bool, Failed> {
    let mut lexer = self.lexer.clone();
    let mut next = || lexer.next().map_err(|error| self.fail(error));
    let mut token = next()?;
    if matches!(token.kind, TokenKind::Plus | TokenKind::Minus) {
      return Ok(next()?.contextual == Contextual::Readonly);
    }
    if token.contextual == Contextual::Readonly {
      token = next()?;
    }
    Ok(
      token.kind == TokenKind::LBracket
        && matches!(
          next()?.kind,
          TokenKind::Ident | TokenKind::Yield | TokenKind::Await
        )
        && next()?.kind == TokenKind::In,
    )
  }

  /// 以标识符开头的类型：类型运算符、关键字类型或类型引用。含转义的关键字见
  /// [`Self::escaped_type_keyword`]。
  fn named_type(&mut self, token: Token) -> Result<NodeId, Failed> {
    match token.contextual {
      // `.` 之前是限定名的开头（parser.go `parseTypeOperatorOrHigher`）。
      Contextual::Keyof | Contextual::Unique | Contextual::Readonly | Contextual::Infer
        if self.peek_token()?.kind != TokenKind::Dot =>
      {
        return match token.contextual {
          Contextual::Keyof => self.type_operator(TypeOperatorKind::Keyof),
          Contextual::Unique => self.type_operator(TypeOperatorKind::Unique),
          Contextual::Readonly => self.type_operator(TypeOperatorKind::Readonly),
          _ => self.infer_type(),
        };
      }
      // 断言谓词 `asserts x`，名称须在同一行。
      Contextual::Asserts => {
        let next = self.peek_token()?;
        if is_name_token(next.kind) && !next.line_break_before {
          return self.asserts_predicate();
        }
      }
      _ => {}
    }
    // 含转义的原文带有 `\`，不会与关键字相同。
    match keyword_type(self.ast.source_text(token.span)) {
      Some(kind) => self.keyword(token, kind),
      None => {
        if token.contains_escape {
          self.escaped_type_keyword(token)?;
        }
        self.type_reference()
      }
    }
  }

  /// 类型开头含转义的标识符 `token`。scanner.go `GetIdentifierToken` 按解码后的拼写分类，所以 tsc 仍按关键字
  /// 解析，由 parser.go `nextToken` 报 TS1260。之后是 `.` 时是限定名的开头，合法；`abstract` 只有后接 `new` 时
  /// 才是关键字（`isStartOfFunctionTypeOrConstructorType`）。其余的词作类型名称解析。
  #[cold]
  fn escaped_type_keyword(&self, token: Token) -> Result<(), Failed> {
    let name = decode_name(self.ast.source_text(token.span), true);
    let next = self.peek_token()?.kind;
    let keyword = match &*name {
      "abstract" => next == TokenKind::New,
      "keyof" | "unique" | "readonly" | "infer" => next != TokenKind::Dot,
      name => keyword_type(name).is_some() && next != TokenKind::Dot,
    };
    if keyword {
      self.report_here(ParseErrorKind::EscapedKeyword)?;
    }
    Ok(())
  }

  /// 以关键字类型的拼写 `token` 开头的类型。
  #[inline]
  fn keyword(&mut self, token: Token, kind: KeywordTypeKind) -> Result<NodeId, Failed> {
    self.advance()?;
    if self.state.current_token.kind != TokenKind::Dot {
      return Ok(
        self
          .ast
          .add_node(NodeData::KeywordType { kind }, token.span),
      );
    }
    // 关键字后紧跟 `.` 时（不论换行）是限定名，如 `string.x`。
    let text = TextRef::Source(token.span);
    let name = self.ast.add_node(NodeData::Identifier { text }, token.span);
    self.type_reference_rest(name)
  }

  /// parser.go `parseTypeReference`：名称、限定名与同一行的类型实参。
  fn type_reference(&mut self) -> Result<NodeId, Failed> {
    let name = self.identifier(NameRole::TypeReference)?;
    self.type_reference_rest(name)
  }

  /// 类型引用中首个名称 `name` 之后的部分。
  pub(super) fn type_reference_rest(&mut self, name: NodeId) -> Result<NodeId, Failed> {
    let start = self.ast.span(name).start;
    // 多数类型引用没有 `.`，不进入限定名的循环（单独成函数后不内联）。
    let name = if self.state.current_token.kind == TokenKind::Dot {
      self.entity_name_rest(name, EntityName::Type)?
    } else {
      name
    };
    let type_arguments = self.optional_type_arguments()?;
    Ok(self.finish(
      start,
      NodeData::TypeReference {
        name,
        type_arguments,
      },
    ))
  }

  /// 类型引用与 import 类型之后同一行的类型实参（parser.go `parseTypeArgumentsOfTypeReference`），没有
  /// 时为空列表。`reScanLessThanToken` 拆开 `<<`，第二个 `<` 开始泛型函数类型。
  #[inline]
  pub(super) fn optional_type_arguments(&mut self) -> Result<NodeRange, Failed> {
    let token = self.state.current_token;
    match token.kind {
      TokenKind::Less if !token.line_break_before => self.type_arguments(),
      TokenKind::LessLess if !token.line_break_before => {
        self.rescan_current(Rescan::LessThan)?;
        self.type_arguments()
      }
      _ => Ok(self.ast.add_children(&[])),
    }
  }

  /// 实体名中首个名称 `name` 之后的 `.` 链（parser.go `parseEntityName`），返回 Identifier 或
  /// QualifiedName。`.` 之后能是什么由 `kind` 决定（`parseRightSideOfDot`）。
  pub(super) fn entity_name_rest(
    &mut self,
    mut name: NodeId,
    kind: EntityName,
  ) -> Result<NodeId, Failed> {
    let start = self.ast.span(name).start;
    while self.state.current_token.kind == TokenKind::Dot {
      self.advance()?;
      let token = self.state.current_token;
      let right = if kind == EntityName::Query && token.kind == TokenKind::PrivateName {
        let name = self.private_identifier()?;
        self.reference_private(name, PrivateUse::Member)?;
        name
      } else if kind != EntityName::Module || self.is_await_word(token) {
        // `import a = N.await`：`.` 之后的名称是 IdentifierName（`IsIdentifierName`），binder 不检查
        // `await`，`parseRightSideOfDot` 也恢复 `statementHasAwaitIdentifier`。
        if !is_name_token(token.kind) {
          return Err(self.error(ParseErrorKind::ExpectedPropertyName));
        }
        self.property_name(token)?
      } else {
        self.identifier(NameRole::Reference)?
      };
      name = self.finish(start, NodeData::QualifiedName { left: name, right });
    }
    Ok(name)
  }

  /// 类型位置的类型实参 `<A, B>`，当前 token 是 `<`。空列表与尾逗号是语法类错误（grammarchecks.go
  /// `checkGrammarTypeArguments` 的 TS1099、TS1009），在 `>` 处报缺少类型。
  pub(super) fn type_arguments(&mut self) -> Result<NodeRange, Failed> {
    let less = self.state.current_token.span.start;
    self.expect(TokenKind::Less)?;
    // 表达式中的类型实参试探：记下未闭合的列表，出错时留在栈上（见 `type_arguments_in_expression`）。
    let speculating = self.state.attempt.is_type_arguments();
    if speculating {
      self.scratch.open_type_arguments.push(less);
    }
    let top = self.scratch.list.len();
    loop {
      let ty = self.ts_type()?;
      self.scratch.list.push(ty);
      if self.state.current_token.kind != TokenKind::Comma {
        break;
      }
      self.advance()?;
    }
    self.expect(TokenKind::Greater)?;
    if speculating {
      self.scratch.open_type_arguments.pop();
    }
    Ok(self.flush_list(top))
  }

  /// parser.go `parseLiteralTypeNode`。`-` 之后必须是数字或 BigInt。
  fn literal_type(&mut self) -> Result<NodeId, Failed> {
    let token = self.state.current_token;
    let start = token.span.start;
    let literal = match token.kind {
      TokenKind::String => self.string_literal()?,
      TokenKind::NoSubstitutionTemplate => self.template_literal(false)?,
      TokenKind::True | TokenKind::False => {
        self.advance()?;
        let value = token.kind == TokenKind::True;
        self
          .ast
          .add_node(NodeData::BooleanLiteral { value }, token.span)
      }
      TokenKind::Null => {
        self.advance()?;
        self.ast.add_node(NodeData::NullLiteral, token.span)
      }
      TokenKind::Minus => {
        if !matches!(
          self.peek_token()?.kind,
          TokenKind::Number | TokenKind::BigInt
        ) {
          return self.missing_type();
        }
        self.advance()?;
        let argument = self.numeric_literal_type()?;
        self.finish(
          start,
          NodeData::UnaryExpression {
            argument,
            operator: UnaryOp::Minus,
          },
        )
      }
      _ => self.numeric_literal_type()?,
    };
    Ok(self.finish(start, NodeData::LiteralType { literal }))
  }

  fn numeric_literal_type(&mut self) -> Result<NodeId, Failed> {
    if self.state.current_token.kind == TokenKind::BigInt {
      self.bigint_literal()
    } else {
      self.number_literal()
    }
  }

  /// parser.go `parseTupleType`。元素顺序的检查在 checker.go `checkTupleType` 中，用
  /// `grammarErrorOnNode` 报告。
  fn tuple_type(&mut self) -> Result<NodeId, Failed> {
    let start = self.state.current_token.span.start;
    self.advance()?;
    let top = self.scratch.list.len();
    let (mut seen_optional, mut seen_rest) = (false, false);
    while self.state.current_token.kind != TokenKind::RBracket {
      let offset = self.state.current_token.span.start;
      let (element, kind) = self.tuple_element()?;
      self.scratch.list.push(element);
      let misplaced = match kind {
        TupleElement::Rest | TupleElement::Optional if seen_rest => {
          Some(ParseErrorKind::TupleElementAfterRest)
        }
        TupleElement::Required if seen_optional => {
          Some(ParseErrorKind::RequiredElementAfterOptional)
        }
        _ => None,
      };
      if let Some(kind) = misplaced {
        self.report(super::ParseError { offset, kind })?;
      }
      seen_optional |= kind == TupleElement::Optional;
      seen_rest |= kind == TupleElement::Rest;
      if self.state.current_token.kind != TokenKind::Comma {
        break;
      }
      self.advance()?;
    }
    self.expect(TokenKind::RBracket)?;
    let elements = self.flush_list(top);
    Ok(self.finish(start, NodeData::TupleType { elements }))
  }

  /// parser.go `parseTupleElementNameOrTupleElementType`。
  fn tuple_element(&mut self) -> Result<(NodeId, TupleElement), Failed> {
    let start = self.state.current_token.span.start;
    let rest = self.state.current_token.kind == TokenKind::DotDotDot;
    if rest {
      self.advance()?;
    }
    if self.at_tuple_element_name()? {
      let name = self.identifier(NameRole::IdentifierName)?;
      let optional = self.state.current_token.kind == TokenKind::Question;
      if optional {
        if rest {
          self.report_here(ParseErrorKind::OptionalRestElement)?;
        }
        self.advance()?;
      }
      self.expect(TokenKind::Colon)?;
      let ty = self.ts_type()?;
      let kind = if optional {
        TupleElement::Optional
      } else {
        self.tuple_element_kind(rest, ty)
      };
      let node = NodeData::NamedTupleMember {
        name,
        ty,
        optional,
        rest,
      };
      return Ok((self.finish(start, node), kind));
    }
    let ty = self.ts_type()?;
    let kind = self.tuple_element_kind(rest, ty);
    if rest {
      return Ok((self.finish(start, NodeData::RestType { ty }), kind));
    }
    let token = self.state.current_token;
    // 只有整个类型以 `?` 结尾才是可选元素；`[A | B?]` 中的 `B?` 是 JSDoc 类型，由 `]` 的检查拒绝。
    if token.kind == TokenKind::Question
      && !token.line_break_before
      && !matches!(
        self.ast.data(ty),
        NodeData::UnionType { .. }
          | NodeData::IntersectionType { .. }
          | NodeData::TypeOperator { .. }
          | NodeData::InferType { .. }
          | NodeData::FunctionType { .. }
          | NodeData::ConstructorType { .. }
          | NodeData::ConditionalType { .. }
          | NodeData::TypePredicate { .. }
      )
    {
      self.advance()?;
      return Ok((
        self.finish(start, NodeData::OptionalType { ty }),
        TupleElement::Optional,
      ));
    }
    Ok((ty, kind))
  }

  /// 当前 token 是否为命名元素的名称：名称后是 `:` 或 `?:`（parser.go
  /// `scanStartOfNamedTupleElement`）。
  fn at_tuple_element_name(&self) -> Result<bool, Failed> {
    if !is_name_token(self.state.current_token.kind) {
      return Ok(false);
    }
    let mut lexer = self.lexer.clone();
    let mut next = || lexer.next().map_err(|error| self.fail(error));
    Ok(match next()?.kind {
      TokenKind::Colon => true,
      TokenKind::Question => next()?.kind == TokenKind::Colon,
      _ => false,
    })
  }

  /// 必选元素或剩余元素的种类；剩余元素的类型是否为数组按 checker.go `getArrayElementTypeNode`
  /// 从语法上判断。
  fn tuple_element_kind(&self, rest: bool, mut ty: NodeId) -> TupleElement {
    if !rest {
      return TupleElement::Required;
    }
    loop {
      ty = match self.ast.data(ty) {
        NodeData::ArrayType { .. } => return TupleElement::Rest,
        NodeData::ParenthesizedType { ty } => ty,
        NodeData::TupleType { elements } => match self.ast.children(elements) {
          &[element] => match self.ast.data(element) {
            NodeData::RestType { ty } | NodeData::NamedTupleMember { ty, rest: true, .. } => ty,
            _ => return TupleElement::Variadic,
          },
          _ => return TupleElement::Variadic,
        },
        _ => return TupleElement::Variadic,
      };
    }
  }

  /// 当前 token 是否为同一行的 `is`，即类型谓词 `x is T` 的中间。
  pub(super) fn at_type_predicate(&self) -> bool {
    let token = self.state.current_token;
    token.kind == TokenKind::Ident
      && !token.line_break_before
      && self.ast.source_text(token.span) == "is"
  }

  /// 当前 token 能否开始一个类型，用于区分索引访问 `T[K]` 与数组 `T[]`。
  ///
  /// 对应 TypeScript main `tsc/internal/parser/parser.go` 的 `isStartOfType(inStartOfParameter = false)`
  /// 中 lexer 已能识别的部分：`*` 是 JSDoc 类型的开头，main 无条件接受；`await`、`yield` 按
  /// `isIdentifier` 处理，只在对应的保留上下文中不能开始类型。
  ///
  /// `??` 不在 `isStartOfType` 中，但 `parseNonArrayType` 把它重新扫描成 JSDoc 的前缀 `?`，
  /// 因此也按类型开头处理。
  ///
  /// 简化：`(` 不做括号类型或函数类型的前瞻，一律视为类型开头，只影响非法输入的诊断。
  fn can_start_type(&self) -> Result<bool, Failed> {
    Ok(match self.state.current_token.kind {
      TokenKind::Ident
      | TokenKind::String
      | TokenKind::Number
      | TokenKind::BigInt
      // 模板字面量类型
      | TokenKind::NoSubstitutionTemplate
      | TokenKind::TemplateHead
      | TokenKind::LBrace
      | TokenKind::LParen
      | TokenKind::LBracket
      // 泛型函数类型 `<T>() => T`
      | TokenKind::Less
      | TokenKind::Void
      | TokenKind::Null
      | TokenKind::This
      | TokenKind::Typeof
      | TokenKind::New
      | TokenKind::True
      | TokenKind::False
      | TokenKind::Function
      | TokenKind::Import
      | TokenKind::Star
      | TokenKind::Pipe
      | TokenKind::Ampersand
      | TokenKind::Question
      // JSDoc 的 `!T`
      | TokenKind::Bang
      | TokenKind::QuestionQuestion
      // 保留与否由名称校验判断
      | TokenKind::Await => true,
      TokenKind::Yield => !self.state.context.contains(Context::YIELD),
      // 负数字面量类型，如 `-1`、`-1n`（parser.go `nextTokenIsNumericOrBigIntLiteral`）
      TokenKind::Minus => matches!(
        self.peek_token()?.kind,
        TokenKind::Number | TokenKind::BigInt
      ),
      _ => false,
    })
  }
}
