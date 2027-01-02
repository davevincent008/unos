//! TypeScript 接口与对象类型的成员，对应 TypeScript main `tsc/internal/parser/parser.go` 的
//! `parseObjectTypeMembers`、`parseTypeMember` 与它调用的各函数，以及 `tsc/internal/checker/
//! grammarchecks.go` 对成员的语法检查。
//!
//! 成员有五种：属性签名、方法签名（含访问器签名）、调用签名、构造签名与索引签名。成员之间以 `,`
//! 或 `;` 分隔，`}`、源码末尾与换行处可以省略（`parseTypeMemberSemicolon`）。

use super::class_modifiers::Modifiers;
use super::function::MethodShape;
use super::identifier::{Contextual, NameRole, is_name_token};
use super::recovery::{ItemList, Settled};
use super::{Context, Failed, ParseError, ParseErrorKind, Parser, TokenKind};
use crate::ast::{
  BinaryOp, BindingFlags, FunctionFlags, KeywordTypeKind, MethodKind, NodeData, NodeId, NodeRange,
  TypeMemberFlags, UnaryOp,
};
use crate::parser::Token;

/// 成员所在的位置，决定计算属性名的上下文。两处的诊断只是文案不同（TS1169 与 TS1170、TS1246 与
/// TS1247），共用一种错误。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TypeMemberOwner {
  /// `interface I { … }`。
  Interface,
  /// 类型位置的 `{ … }`。
  TypeLiteral,
}

/// 索引签名键类型联合中出现过的项，按位记录。基本类型吸收同类字面量：checker 构造联合时
/// `"a" | string` 化简为 `string`。
mod key_union {
  pub(super) const STRING_LITERAL: u8 = 1;
  pub(super) const NUMBER_LITERAL: u8 = 2;
  pub(super) const STRING: u8 = 4;
  pub(super) const NUMBER: u8 = 8;
  /// 取决于类型信息的项。
  pub(super) const UNKNOWN: u8 = 16;
}

impl<const CHECK: bool, const TOKENS: bool> Parser<'_, '_, CHECK, TOKENS> {
  /// `{ members }`（parser.go `parseObjectTypeMembers`），当前 token 是 `{`。
  ///
  /// 成员不在表达式上下文中（parser.go：“Method signatures don't exist in expression contexts”），
  /// 签名与类型在 `[~Yield, ~Await]` 中解析；binder.go 的 `checkContextualIdentifier` 也不把成员中的
  /// `await` 视为模块顶层（ast/utilities.go `GetThisContainer` 在各种签名处停止）。成员的计算
  /// 属性名仍在外层上下文中求值（`GetThisContainer` 越过 ComputedPropertyName 与成员）。
  ///
  /// 强制内联，也不用 `with_context`：加上 [`Self::type_member_failed`] 之后它的闭包不再内联到两个调用方，
  /// `bench_parse` 的 interface-ts 的解析 Ir 多 1.07%。
  #[cfg_attr(not(debug_assertions), inline(always))]
  pub(super) fn type_members(&mut self, owner: TypeMemberOwner) -> Result<NodeRange, Failed> {
    self.expect(TokenKind::LBrace)?;
    let outer = self.state.context;
    let context = outer
      .without(
        Context::AWAIT
          .with(Context::YIELD)
          .with(Context::ARROW_PARAMETERS),
      )
      .with(Context::INNER_CONTAINER);
    let key_context = match owner {
      TypeMemberOwner::Interface => outer,
      // `parseType` 清除 await 与 yield 上下文，所在的位置仍可以是模块顶层
      TypeMemberOwner::TypeLiteral => outer.without(Context::AWAIT.with(Context::YIELD)),
    };
    self.state.context = context;
    let members = self.type_member_list(owner, key_context);
    self.state.context = outer;
    members
  }

  /// [`Self::type_members`] 中 `{` 之后的部分。
  #[cfg_attr(not(debug_assertions), inline(always))]
  fn type_member_list(
    &mut self,
    owner: TypeMemberOwner,
    key_context: Context,
  ) -> Result<NodeRange, Failed> {
    let top = self.scratch.list.len();
    let mut first = None;
    let recovering = self.recovering();
    while !matches!(
      self.state.current_token.kind,
      TokenKind::RBrace | TokenKind::Eof
    ) {
      let start = self.state.current_token.span.start;
      let first = *first.get_or_insert(start);
      if recovering {
        if owner == TypeMemberOwner::Interface && self.starts_next_declaration(start) {
          break;
        }
        self.begin_item();
      }
      let member = self.type_member(key_context, first);
      let member = if recovering {
        let Settled::Item(member) = self.settle(member, ItemList::TypeMembers)? else {
          continue;
        };
        member
      } else {
        member.map_err(|failed| self.type_member_failed(owner, start, failed))?
      };
      debug_assert!(recovering || !self.starts_next_declaration(start));
      self.scratch.list.push(member);
    }
    self.close_brace()?;
    Ok(self.flush_list(top))
  }

  /// 从 `start` 开始的成员解析失败，见 [`Self::member_failed`]。类型字面量不提前结束：外层的 `)`、`>` 之类
  /// 会随之缺少，带恢复时丢弃整条语句。
  #[cold]
  #[inline(never)]
  fn type_member_failed(&self, owner: TypeMemberOwner, start: u32, failed: Failed) -> Failed {
    match owner {
      TypeMemberOwner::Interface => self.member_failed(start, failed),
      TypeMemberOwner::TypeLiteral => failed,
    }
  }

  /// 一个成员连同其后的分隔符（parser.go `parseTypeMember`）。`first` 是所在列表首个成员的位置。
  pub(super) fn type_member(&mut self, key_context: Context, first: u32) -> Result<NodeId, Failed> {
    let token = self.state.current_token;
    let start = token.span.start;
    match token.kind {
      TokenKind::LParen | TokenKind::Less => {
        let (parameters, flags) = self.member_signature(key_context)?;
        self.type_member_separator()?;
        return Ok(self.finish(start, NodeData::CallSignature { parameters, flags }));
      }
      TokenKind::New if matches!(self.peek_token()?.kind, TokenKind::LParen | TokenKind::Less) => {
        self.advance()?;
        let (parameters, flags) = self.member_signature(key_context)?;
        self.type_member_separator()?;
        return Ok(self.finish(start, NodeData::ConstructSignature { parameters, flags }));
      }
      // 快路径：不是上下文关键字的标识符只能开始属性或方法签名。
      TokenKind::Ident
        if token.contextual == Contextual::None && !self.at_member_only_modifier() =>
      {
        return self.property_or_method_signature(start, key_context, first, Modifiers::EMPTY);
      }
      _ => {}
    }
    let modifiers = self.type_member_modifiers()?;
    let token = self.state.current_token;
    if matches!(token.contextual, Contextual::Get | Contextual::Set)
      && self.at_accessor_keyword()?
    {
      let shape = if token.contextual == Contextual::Get {
        MethodShape::Getter
      } else {
        MethodShape::Setter
      };
      self.advance()?;
      return self.accessor_signature(start, shape, key_context, modifiers);
    }
    if token.kind == TokenKind::LBracket
      && self.at_index_signature()?
      && !self.at_await_expression_key(key_context)?
    {
      if let Some(offset) = self.invalid_type_member_modifier(modifiers) {
        self.report_type_member_modifier(offset)?;
      }
      let mut flags = TypeMemberFlags::NONE;
      if modifiers.is_readonly() {
        flags = flags.with(TypeMemberFlags::READONLY);
      }
      return self.index_signature(start, flags);
    }
    self.property_or_method_signature(start, key_context, first, modifiers)
  }

  /// 成员的签名。类型参数的名称按 `key_context` 的 await 上下文检查：接口成员的在接口外层的 await
  /// 上下文中，见 [`Self::check_type_parameter_names`]；它们都不在模块顶层（`GetThisContainer` 停在签名）。
  #[inline]
  fn member_signature(
    &mut self,
    key_context: Context,
  ) -> Result<(NodeRange, FunctionFlags), Failed> {
    let (parameters, flags) = self.signature(TokenKind::Colon)?;
    if self.state.await_type_name {
      let context = key_context.with(Context::INNER_CONTAINER);
      self.with_context(context, |parser| {
        parser.check_type_parameter_names(parameters, flags)
      })?;
    }
    Ok((parameters, flags))
  }

  /// 当前 token 是否为词表外的修饰符 `declare`、`accessor`、`out`，或含转义、可能是修饰符。多数成员名不是
  /// 上下文关键字，先比较长度，避免逐个成员取源码比较。
  fn at_member_only_modifier(&self) -> bool {
    let token = self.state.current_token;
    token.contains_escape
      || matches!(token.span.end - token.span.start, 3 | 7 | 8)
        && matches!(
          self.ast.source_text(token.span),
          "declare" | "accessor" | "out"
        )
  }

  /// 当前的 `get`、`set` 是否开始访问器签名：之后是 `[` 或字面量属性名，可以换行（parser.go
  /// `parseContextualModifier` 与 `canFollowGetOrSetKeyword`）。
  pub(super) fn at_accessor_keyword(&self) -> Result<bool, Failed> {
    let next = self.peek_token()?;
    Ok(next.kind == TokenKind::LBracket || is_literal_property_name(next.kind))
  }

  /// 成员名（parser.go `parsePropertyName`）：IdentifierName、字符串、数字、BigInt、私有名称或
  /// 计算属性名。返回名称节点、`[` 的位置（计算属性名时）。
  pub(super) fn type_member_key(
    &mut self,
    key_context: Context,
  ) -> Result<(NodeId, Option<u32>), Failed> {
    let token = self.state.current_token;
    match token.kind {
      // 类体之外的私有名称由 checker.go 以普通诊断报告，不是语法错误。
      TokenKind::PrivateName => Ok((self.private_identifier()?, None)),
      TokenKind::LBracket => {
        let (key, _) = self.with_context(key_context, Self::property_key)?;
        Ok((key, Some(token.span.start)))
      }
      kind if is_name_token(kind) => Ok((self.identifier(NameRole::IdentifierName)?, None)),
      _ => Ok((self.property_key()?.0, None)),
    }
  }

  /// 访问器签名 `get key(): T`、`set key(value: T)`，`get`、`set` 已消费（parser.go
  /// `parseAccessorDeclaration` 的 `ParseFlagsType`）。
  ///
  /// grammarchecks.go 先检查修饰符（`checkGrammarModifiers`），再由 `checkGrammarAccessor` 依次检查：接口与对象类型中的访问器不能有函数体
  /// （TS1183）、不能有类型参数（TS1094）、参数个数与形式（TS1054、TS1049、TS1051–TS1053）、setter
  /// 不能有返回类型（TS1095）。
  fn accessor_signature(
    &mut self,
    start: u32,
    shape: MethodShape,
    key_context: Context,
    modifiers: Modifiers,
  ) -> Result<NodeId, Failed> {
    let (key, computed) = self.type_member_key(key_context)?;
    let signature_start = self.state.current_token.span.start;
    let (parameters, flags) = self.member_signature(key_context)?;
    let mut member_flags = TypeMemberFlags::NONE;
    if !modifiers.is_empty() {
      let private = matches!(self.ast.data(key), NodeData::PrivateIdentifier { .. });
      member_flags = self.accessor_signature_modifiers(start, modifiers, private)?;
    }
    if self.state.current_token.kind == TokenKind::LBrace {
      return Err(self.error(ParseErrorKind::ImplementationInAmbientContext));
    }
    self.check_no_type_parameters(parameters, flags)?;
    if !self.accessor_parameters_are_valid(shape, parameters) {
      self.report(ParseError {
        offset: signature_start,
        kind: ParseErrorKind::InvalidAccessorParameters,
      })?;
    }
    if shape == MethodShape::Setter {
      self.check_no_return_type(parameters, flags)?;
    }
    self.type_member_separator()?;
    let kind = if shape == MethodShape::Getter {
      MethodKind::Get
    } else {
      MethodKind::Set
    };
    if computed.is_some() {
      member_flags = member_flags.with(TypeMemberFlags::COMPUTED);
    }
    Ok(self.finish(
      start,
      NodeData::MethodSignature {
        key,
        parameters,
        kind,
        modifiers: member_flags,
        flags,
      },
    ))
  }

  /// 属性签名或方法签名（parser.go `parsePropertyOrMethodSignature`）。
  ///
  /// 语法检查按 grammarchecks.go 的顺序：`checkGrammarModifiers`；属性的 `checkGrammarProperty`
  /// （形如映射类型的 `[k in K]` TS7061、计算属性名 TS1169/TS1170、初始值 TS1246/TS1247）；方法的
  /// `checkGrammarMethod`（计算属性名）。
  fn property_or_method_signature(
    &mut self,
    start: u32,
    key_context: Context,
    first: u32,
    modifiers: Modifiers,
  ) -> Result<NodeId, Failed> {
    let (key, computed) = self.type_member_key(key_context)?;
    let mut flags = TypeMemberFlags::NONE;
    if computed.is_some() {
      flags = flags.with(TypeMemberFlags::COMPUTED);
    }
    if self.state.current_token.kind == TokenKind::Question {
      self.advance()?;
      flags = flags.with(TypeMemberFlags::OPTIONAL);
    }
    if matches!(
      self.state.current_token.kind,
      TokenKind::LParen | TokenKind::Less
    ) {
      let (parameters, signature) = self.member_signature(key_context)?;
      // 试探类型实参时，`{ async m() { … } }` 只能是对象字面量，由分隔符的检查报错并回退。
      if let Some(offset) = modifiers.first()
        && self.state.current_token.kind != TokenKind::LBrace
      {
        self.report_type_member_modifier(offset)?;
      }
      if let Some(bracket) = computed {
        self.check_type_member_name(key, bracket)?;
      }
      self.type_member_separator()?;
      return Ok(self.finish(
        start,
        NodeData::MethodSignature {
          key,
          parameters,
          kind: MethodKind::Method,
          modifiers: flags,
          flags: signature,
        },
      ));
    }
    if modifiers.is_readonly() {
      flags = flags.with(TypeMemberFlags::READONLY);
    }
    let ty = self.type_annotation()?;
    if self.state.unique_symbol_offset != u32::MAX && modifiers.is_readonly() {
      self.allow_unique_symbol(ty);
    }
    if let Some(offset) = self.invalid_type_member_modifier(modifiers) {
      self.report_type_member_modifier(offset)?;
    }
    if let Some(bracket) = computed {
      if matches!(
        self.ast.data(key),
        NodeData::BinaryExpression {
          operator: BinaryOp::In,
          ..
        }
      ) {
        self.report(ParseError {
          offset: first,
          kind: ParseErrorKind::MappedTypeMember,
        })?;
      } else {
        self.check_type_member_name(key, bracket)?;
      }
    }
    if self.state.current_token.kind == TokenKind::Equal {
      self.advance()?;
      self.report_here(ParseErrorKind::PropertySignatureInitializer)?;
      // AST 没有位置存放初始值
      self.discard(Self::assignment_expression)?;
    }
    self.type_member_separator()?;
    Ok(self.finish(
      start,
      NodeData::PropertySignature {
        key,
        ty,
        modifiers: flags,
      },
    ))
  }

  /// 计算属性名 `key` 必须是字面量或 `a.b` 形式的名称（grammarchecks.go
  /// `checkGrammarForInvalidDynamicName`，TS1169、TS1170），规则与 class 字段相同。
  fn check_type_member_name(&mut self, key: NodeId, bracket: u32) -> Result<(), Failed> {
    if self.is_static_field_name(key) {
      return Ok(());
    }
    self.report_type_error(bracket, ParseErrorKind::DynamicTypeMemberName)
  }

  /// 当前的 `[` 是否开始索引签名（parser.go `isIndexSignature` 与
  /// `nextIsUnambiguouslyIndexSignature`）：`[id:`，以及为错误恢复识别的 `[...`、`[]`、`[id,`、
  /// `[id?` 后接 `:`、`,`、`]`，`[修饰符 id`。
  pub(super) fn at_index_signature(&self) -> Result<bool, Failed> {
    let mut lexer = self.lexer.clone();
    let mut next = || lexer.next().map_err(|error| self.fail(error));
    let token = next()?;
    if matches!(token.kind, TokenKind::DotDotDot | TokenKind::RBracket) {
      return Ok(true);
    }
    if is_modifier_kind(token) {
      return Ok(is_identifier(next()?.kind));
    }
    if !is_identifier(token.kind) {
      return Ok(false);
    }
    Ok(match next()?.kind {
      TokenKind::Colon | TokenKind::Comma => true,
      TokenKind::Question => matches!(
        next()?.kind,
        TokenKind::Colon | TokenKind::Comma | TokenKind::RBracket
      ),
      _ => false,
    })
  }

  /// 索引签名 `[parameter]: T`（parser.go `parseIndexSignatureDeclaration`），当前 token 是 `[`。
  /// 括号中按参数列表解析，再由 grammarchecks.go `checkGrammarIndexSignatureParameters` 依次检查：
  /// 参数个数（TS1096）、尾逗号（TS1025）、剩余参数（TS1017）、修饰符（TS1018）、`?`（TS1019）、
  /// 初始值（TS1020）、类型注解（TS1022）与类型（TS1337、TS1268）。
  ///
  /// `modifiers` 是已检查的修饰符：`readonly`，class 中还有 `static`。
  pub(super) fn index_signature(
    &mut self,
    start: u32,
    modifiers: TypeMemberFlags,
  ) -> Result<NodeId, Failed> {
    self.expect(TokenKind::LBracket)?;
    let top = self.scratch.list.len();
    let mut trailing_comma = None;
    let mut modifier = false;
    while self.state.current_token.kind != TokenKind::RBracket {
      trailing_comma = None;
      // 参数属性的修饰符（`public`、`readonly` 等），只有首个参数的会被报告。
      while self.at_parameter_modifier() {
        modifier |= self.scratch.list.len() == top;
        self.advance()?;
      }
      let parameter = self.parameter()?;
      self.scratch.list.push(parameter);
      match self.state.current_token.kind {
        TokenKind::Comma => {
          trailing_comma = Some(self.state.current_token.span.start);
          self.advance()?;
        }
        _ => break,
      }
    }
    self.expect(TokenKind::RBracket)?;
    let parameters = &self.scratch.list[top..];
    let (parameter, offset) = match *parameters {
      [parameter] => (parameter, self.ast.span(parameter).start),
      // 没有参数时报在成员上，多于一个时报在首个参数上。
      [] => return Err(self.invalid_index_parameter(start)),
      [first, ..] => return Err(self.invalid_index_parameter(self.ast.span(first).start)),
    };
    self.scratch.list.truncate(top);
    if let Some(comma) = trailing_comma {
      self.tolerate(self.invalid_index_parameter(comma))?;
    }
    let (binding, ty) = match self.ast.data(parameter) {
      NodeData::AnnotatedBinding { binding, ty, flags } => {
        if modifier || flags.contains(BindingFlags::OPTIONAL) {
          self.tolerate(self.invalid_index_parameter(offset))?;
        }
        (binding, ty)
      }
      // 剩余参数、修饰符、`?`、初始值（AssignmentPattern）与缺少类型注解的参数。
      _ => return Err(self.invalid_index_parameter(offset)),
    };
    let Some(ty) = ty else {
      return Err(self.invalid_index_parameter(offset));
    };
    if !self.may_be_index_key(ty) {
      self.report_at(binding, ParseErrorKind::InvalidIndexSignatureParameterType)?;
    }
    let value = self.type_annotation()?;
    self.type_member_separator()?;
    Ok(self.finish(
      start,
      NodeData::IndexSignature {
        parameter,
        ty: value,
        modifiers,
      },
    ))
  }

  /// 索引签名的参数不合法（[`ParseErrorKind::InvalidIndexSignatureParameter`]）。
  #[cold]
  fn invalid_index_parameter(&self, offset: u32) -> Failed {
    self.fail(ParseError {
      offset,
      kind: ParseErrorKind::InvalidIndexSignatureParameter,
    })
  }

  /// 索引签名参数类型 `ty` 能否用作键。checker.go 的 `isValidIndexKeyType` 接受 `string`、`number`、
  /// `symbol`、模板字面量类型与它们的联合；字面量类型或泛型是 TS1337，其余是 TS1268。联合中的字面量
  /// 可能被同一联合中的 `string`、`number` 吸收（`"a" | string` 就是 `string`），类型引用可能是任何类型，
  /// 所以只在语法上能确定不合法时返回 `false`；取决于类型的（如 `[k: K]`）一律接受。
  fn may_be_index_key(&self, ty: NodeId) -> bool {
    use key_union::{NUMBER, NUMBER_LITERAL, STRING, STRING_LITERAL, UNKNOWN};
    let mut union = 0;
    if !self.collect_key_types(ty, &mut union) {
      return false;
    }
    let unabsorbed = |literal, primitive| union & (literal | primitive) == literal;
    let literal = unabsorbed(STRING_LITERAL, STRING) || unabsorbed(NUMBER_LITERAL, NUMBER);
    union & UNKNOWN != 0 || !literal
  }

  /// 把联合 `ty` 的各项记入 `union`；遇到一定不合法、也不会被吸收的项时返回 `false`。括号与联合
  /// 的嵌套已计入解析时的嵌套深度。
  fn collect_key_types(&self, ty: NodeId, union: &mut u8) -> bool {
    match self.ast.data(ty) {
      NodeData::KeywordType { kind } => match kind {
        KeywordTypeKind::String => *union |= key_union::STRING,
        KeywordTypeKind::Number => *union |= key_union::NUMBER,
        KeywordTypeKind::Symbol => {}
        _ => return false,
      },
      NodeData::LiteralType { literal } => match self.ast.data(literal) {
        NodeData::StringLiteral { .. } | NodeData::TemplateLiteral { .. } => {
          *union |= key_union::STRING_LITERAL;
        }
        NodeData::NumberLiteral { .. }
        | NodeData::UnaryExpression {
          operator: UnaryOp::Minus,
          ..
        } => *union |= key_union::NUMBER_LITERAL,
        // `true`、`null`、BigInt 字面量既不是字符串也不是数字。
        _ => return false,
      },
      NodeData::ParenthesizedType { ty } => return self.collect_key_types(ty, union),
      NodeData::UnionType { types } => {
        return self
          .ast
          .children(types)
          .iter()
          .all(|&member| self.collect_key_types(member, union));
      }
      // 模板字面量类型是合法的键（`isPatternLiteralType`），只要替换都是这几种关键字类型；其他替换
      // 可能使它成为字面量类型或泛型。
      NodeData::TemplateLiteralType { types, .. }
        if self.ast.children(types).iter().all(|&ty| {
          matches!(
            self.ast.data(ty),
            NodeData::KeywordType {
              kind: KeywordTypeKind::String | KeywordTypeKind::Number | KeywordTypeKind::BigInt
            }
          )
        }) => {}
      // `this` 是隐含的类型参数（泛型，TS1337）；数组、元组、对象、函数与构造类型不是合法的键。
      NodeData::ThisType
      | NodeData::FunctionType { .. }
      | NodeData::ConstructorType { .. }
      | NodeData::ArrayType { .. }
      | NodeData::TupleType { .. }
      | NodeData::TypeLiteral { .. } => return false,
      _ => *union |= key_union::UNKNOWN,
    }
    true
  }

  /// 成员之后的分隔符（parser.go `parseTypeMemberSemicolon`）：`,` 或 `;`，或在 `}`、源码末尾与
  /// 换行处省略。
  #[inline]
  fn type_member_separator(&mut self) -> Result<(), Failed> {
    let token = self.state.current_token;
    match token.kind {
      TokenKind::Comma | TokenKind::Semi => self.advance_past_separator(),
      TokenKind::RBrace | TokenKind::Eof => Ok(()),
      _ if token.line_break_before => Ok(()),
      _ => self.report_here(ParseErrorKind::ExpectedMemberSeparator),
    }
  }
}

/// parser.go `canFollowModifier`：`[`、`{`、`*`、`...` 或字面量属性名。
pub(super) fn can_follow_modifier(token: Token) -> bool {
  matches!(
    token.kind,
    TokenKind::LBracket | TokenKind::LBrace | TokenKind::Star | TokenKind::DotDotDot
  ) || is_literal_property_name(token.kind)
}

/// parser.go `isLiteralPropertyName`：标识符或关键字、字符串、数字与 BigInt。私有名称在 tsc 中同样算
/// 标识符（`tokenIsIdentifierOrKeyword`）。
pub(super) fn is_literal_property_name(kind: TokenKind) -> bool {
  matches!(
    kind,
    TokenKind::String | TokenKind::Number | TokenKind::BigInt | TokenKind::PrivateName
  ) || is_name_token(kind)
}

/// parser.go `isIdentifier` 的近似：标识符与上下文关键字，以及 `yield`、`await`（是否能作名称由
/// 随后的名称校验决定）。
pub(super) fn is_identifier(kind: TokenKind) -> bool {
  matches!(kind, TokenKind::Ident | TokenKind::Yield | TokenKind::Await)
}

/// ast.go `IsModifierKind`。
pub(super) fn is_modifier_kind(token: Token) -> bool {
  match token.kind {
    TokenKind::Const | TokenKind::Default | TokenKind::Export | TokenKind::In => true,
    TokenKind::Ident => matches!(
      token.contextual,
      Contextual::Abstract
        | Contextual::Async
        | Contextual::Override
        | Contextual::Private
        | Contextual::Protected
        | Contextual::Public
        | Contextual::Readonly
        | Contextual::Static
    ),
    _ => false,
  }
}
