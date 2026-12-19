//! TypeScript 的类型文法，对应 TypeScript main `tsc/internal/parser/parser.go` 的 `parseType` 与
//! 它调用的各函数，以及 `tsc/internal/checker` 中对类型的语法检查。
//!
//! 已支持：关键字类型、`this`、字面量、带类型实参的类型引用与限定名、数组、元组、对象类型、联合、交叉和
//! 括号。其余类型在开头处报 [`UnsupportedSyntax::Type`] 或 [`UnsupportedSyntax::ConditionalType`]。
//!
//! 一遍解析，不回溯。`(` 是括号还是函数类型的参数，用克隆的 lexer 有界前瞻判断。lexer 总是把 `>`
//! 单独切出，嵌套类型实参末尾的 `>>` 不需要拆分。

use super::type_members::TypeMemberOwner;
use super::{
  Context, Failed, NameRole, ParseErrorKind, Parser, TokenKind, UnsupportedSyntax, is_name_token,
};
use crate::ast::{KeywordTypeKind, NodeData, NodeId, NodeRange, TextRef, UnaryOp};
use crate::parser::Token;
use crate::parser::identifier::Contextual;

/// 判断 `([` 开始括号中的元组还是函数类型的数组模式时，最多前瞻的 token 数。超过时按尚未支持
/// 处理，嵌套的 `([([…` 因此仍是线性的。
const PATTERN_LOOKAHEAD: usize = 32;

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

impl<const CHECK: bool> Parser<'_, '_, CHECK> {
  /// 解析一个类型（parser.go `parseType`）。每层计一层嵌套深度，数组后缀与联合的各项不另计。
  ///
  /// 多数类型只是一个关键字或名称：先解析开头的基本类型，后面没有 `[`、`&`、`|` 时直接返回，有则
  /// 交给 [`Self::union_type`] 接着解析，不经过联合、交叉与后缀各层。
  pub(super) fn ts_type(&mut self) -> Result<NodeId, Failed> {
    self.with_nesting_depth(|parser| {
      let token = parser.state.current_token;
      let first = match token.kind {
        TokenKind::Pipe | TokenKind::Ampersand => None,
        // 关键字类型最常见，在这里判断就不必进入 `primary_type` 的大栈帧。它们与 `named_type` 中的
        // 类型运算符没有重名，先后判断结果相同。
        TokenKind::Ident => match keyword_type(parser.ast.source_text(token.span)) {
          Some(kind) => Some(parser.keyword(token, kind)?),
          None => Some(parser.primary_type()?),
        },
        _ => Some(parser.primary_type()?),
      };
      let ty = match (first, parser.state.current_token.kind) {
        (Some(ty), kind)
          if !matches!(
            kind,
            TokenKind::LBracket | TokenKind::Ampersand | TokenKind::Pipe
          ) =>
        {
          ty
        }
        _ => parser.union_type(first)?,
      };
      let token = parser.state.current_token;
      if token.kind == TokenKind::Extends && !token.line_break_before {
        return Err(parser.unsupported(UnsupportedSyntax::ConditionalType));
      }
      Ok(ty)
    })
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
    let first = operand(self, first)?;
    if !leading && self.state.current_token.kind != operator {
      return Ok(first);
    }
    let top = self.scratch.list.len();
    self.scratch.list.push(first);
    while self.state.current_token.kind == operator {
      self.advance()?;
      let next = operand(self, None)?;
      self.scratch.list.push(next);
    }
    let types = self.flush_list(top);
    Ok(self.finish(start, node(types)))
  }

  /// 基本类型与同一行的 `[]` 后缀（parser.go `parsePostfixTypeOrHigher`）。
  ///
  /// JSDoc 后缀 `T?`、`T!` 在 `.ts` 中总是语法类错误（checker.go `checkJSDocTypeIsInJsFile`），这里
  /// 停在 `?`、`!`，由调用方报多余的 token；元组的可选元素 `T?` 由 [`Self::tuple_element`] 处理。
  fn postfix_type(&mut self, first: Option<NodeId>) -> Result<NodeId, Failed> {
    let start = self.type_start(first);
    let mut ty = match first {
      Some(first) => first,
      None => self.primary_type()?,
    };
    while self.state.current_token.kind == TokenKind::LBracket
      && !self.state.current_token.line_break_before
    {
      self.advance()?;
      if self.state.current_token.kind != TokenKind::RBracket && self.can_start_type()? {
        // 索引访问类型 `T[K]`
        return Err(self.unsupported(UnsupportedSyntax::Type));
      }
      self.expect(TokenKind::RBracket)?;
      ty = self.finish(start, NodeData::ArrayType { element: ty });
    }
    Ok(ty)
  }

  /// parser.go `parseNonArrayType`，以及 `parseTypeOperatorOrHigher`、
  /// `isStartOfFunctionTypeOrConstructorType` 中按开头 token 判断的部分。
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
        if self.at_type_predicate() {
          return Err(self.unsupported(UnsupportedSyntax::Type));
        }
        Ok(self.ast.add_node(NodeData::ThisType, token.span))
      }
      TokenKind::LBracket => self.tuple_type(),
      TokenKind::LParen if self.at_function_type_parameters() => {
        Err(self.unsupported(UnsupportedSyntax::Type))
      }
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
      // 映射类型、泛型函数类型、构造类型、`typeof`、`import()`、模板字面量类型；`*`、`?`、`!`
      // 开头的 JSDoc 类型在 `.ts` 中由 checker.go `checkJSDocTypeIsInJsFile` 拒绝。
      TokenKind::LBrace
      | TokenKind::Less
      | TokenKind::New
      | TokenKind::Typeof
      | TokenKind::Import
      | TokenKind::TemplateHead
      | TokenKind::Star
      | TokenKind::StarEqual
      | TokenKind::Question
      | TokenKind::QuestionQuestion
      | TokenKind::Bang => Err(self.unsupported(UnsupportedSyntax::Type)),
      kind if is_name_token(kind) => self.type_reference(),
      _ => Err(self.error(ParseErrorKind::ExpectedType)),
    }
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

  /// 以标识符开头的类型：类型运算符、关键字类型或类型引用。含转义的拼写一律按类型引用处理。
  fn named_type(&mut self, token: Token) -> Result<NodeId, Failed> {
    let unsupported = match token.contextual {
      // `.` 之前是限定名的开头（parser.go `parseTypeOperatorOrHigher`）。
      Contextual::Keyof | Contextual::Unique | Contextual::Readonly | Contextual::Infer => {
        self.peek_token()?.kind != TokenKind::Dot
      }
      // 断言谓词 `asserts x`，名称须在同一行。
      Contextual::Asserts => {
        let next = self.peek_token()?;
        is_name_token(next.kind) && !next.line_break_before
      }
      Contextual::Abstract => self.peek_token()?.kind == TokenKind::New,
      _ => false,
    };
    if unsupported {
      return Err(self.unsupported(UnsupportedSyntax::Type));
    }
    // 含转义的原文带有 `\`，不会与关键字相同。
    match keyword_type(self.ast.source_text(token.span)) {
      Some(kind) => self.keyword(token, kind),
      None => self.type_reference(),
    }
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
      self.entity_name_rest(name, true)?
    } else {
      name
    };
    let token = self.state.current_token;
    let type_arguments = match token.kind {
      TokenKind::Less if !token.line_break_before => self.type_arguments()?,
      // `reScanLessThanToken` 拆开 `<<`，第二个 `<` 开始泛型函数类型。
      TokenKind::LessLess if !token.line_break_before => {
        return Err(self.unsupported(UnsupportedSyntax::Type));
      }
      _ => self.ast.add_children(&[]),
    };
    Ok(self.finish(
      start,
      NodeData::TypeReference {
        name,
        type_arguments,
      },
    ))
  }

  /// 实体名中首个名称 `name` 之后的 `.` 链（parser.go `parseEntityName`），返回 Identifier 或
  /// QualifiedName。`identifier_names` 为真时 `.` 之后按 IdentifierName 解析，可以是保留字（类型引用）；
  /// 否则按 Identifier 解析（`import a = b.c` 的 module reference，`parseRightSideOfDot` 的
  /// `allowIdentifierNames` 为假）。
  pub(super) fn entity_name_rest(
    &mut self,
    mut name: NodeId,
    identifier_names: bool,
  ) -> Result<NodeId, Failed> {
    let start = self.ast.span(name).start;
    while self.state.current_token.kind == TokenKind::Dot {
      self.advance()?;
      let right = if identifier_names {
        let token = self.state.current_token;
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
  fn type_arguments(&mut self) -> Result<NodeRange, Failed> {
    self.expect(TokenKind::Less)?;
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
          return Err(self.error(ParseErrorKind::ExpectedType));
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
        return Err(self.fail(super::ParseError { offset, kind }));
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
          return Err(self.error(ParseErrorKind::OptionalRestElement));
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
        NodeData::UnionType { .. } | NodeData::IntersectionType { .. }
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

  /// 当前的 `(` 是否开始函数类型的参数列表（parser.go `nextIsUnambiguouslyStartOfFunctionType`）。
  ///
  /// 参数是数组模式时 tsc 试探解析它；这里最多扫描 [`PATTERN_LOOKAHEAD`] 个 token 找到配对的 `]`，
  /// 找不到时返回 `true`，由调用方报尚未支持。对象模式不区分：对象类型同样尚未支持。
  fn at_function_type_parameters(&self) -> bool {
    let mut lexer = self.lexer.clone();
    // 扫描出错时返回 `false`，由正常解析在同一位置报告。
    let mut next = || lexer.next().map_or(TokenKind::Eof, |token| token.kind);
    match next() {
      TokenKind::RParen | TokenKind::DotDotDot | TokenKind::LBrace => return true,
      TokenKind::LBracket => {
        let mut depth = 1;
        for _ in 0..PATTERN_LOOKAHEAD {
          match next() {
            TokenKind::LBracket | TokenKind::LBrace | TokenKind::LParen => depth += 1,
            TokenKind::RBracket | TokenKind::RBrace | TokenKind::RParen => depth -= 1,
            // 克隆的 lexer 不会重扫模板与正则
            TokenKind::TemplateHead | TokenKind::Slash | TokenKind::SlashEqual => return true,
            TokenKind::Eof => return false,
            _ => {}
          }
          if depth == 0 {
            break;
          }
        }
        if depth != 0 {
          return true;
        }
      }
      TokenKind::Ident | TokenKind::This | TokenKind::Await | TokenKind::Yield => {}
      _ => return false,
    }
    match next() {
      TokenKind::Colon | TokenKind::Comma | TokenKind::Question | TokenKind::Equal => true,
      TokenKind::RParen => next() == TokenKind::Arrow,
      // 参数属性的修饰符之后是参数名；`readonly T[]`、`keyof T` 等类型运算符同样尚未支持。
      kind => is_name_token(kind) && kind != TokenKind::Extends,
    }
  }

  /// 当前 token 能否开始一个合法类型，用于区分“尚未支持”和“缺少类型”。
  ///
  /// 对应 TypeScript main `tsc/internal/parser/parser.go` 的 `isStartOfType(inStartOfParameter = false)`
  /// 中 lexer 已能识别的部分：`*` 是 JSDoc 类型的开头，main 无条件接受；`await`、`yield` 按
  /// `isIdentifier` 处理，只在对应的保留上下文中不能开始类型。
  ///
  /// `??` 不在 `isStartOfType` 中，但 `parseNonArrayType` 把它重新扫描成 JSDoc 的前缀 `?`，
  /// 因此也按类型开头处理。
  ///
  /// 简化：`(` 不做括号类型或函数类型的前瞻，一律视为类型开头。这样只会把个别缺少类型的输入
  /// 报成“尚未支持”，不会把合法类型报成语法错误。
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
