//! TypeScript 接口与对象类型的成员，对应 TypeScript main `tsc/internal/parser/parser.go` 的
//! `parseObjectTypeMembers`、`parseTypeMember` 与它调用的各函数，以及 `tsc/internal/checker/
//! grammarchecks.go` 对成员的语法检查。
//!
//! 成员有五种：属性签名、方法签名（含访问器签名）、调用签名、构造签名与索引签名。成员之间以 `,`
//! 或 `;` 分隔，`}`、源码末尾与换行处可以省略（`parseTypeMemberSemicolon`）。

use super::function::MethodShape;
use super::identifier::{Contextual, NameRole, is_name_token};
use super::{Context, Failed, ParseError, ParseErrorKind, Parser, TokenKind, UnsupportedSyntax};
use crate::ast::{
  BinaryOp, BindingFlags, KeywordTypeKind, MethodKind, NodeData, NodeId, NodeRange,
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

/// 成员开头的修饰符（parser.go `parseModifiers`），只记下 grammarchecks.go `checkGrammarModifiers`
/// 报错要用的位置：它按顺序检查每个修饰符，在第一个不合法的修饰符处报错。
#[derive(Clone, Copy, Default)]
pub(super) struct Modifiers {
  /// 首个修饰符：方法签名不能有任何修饰符，`readonly` 是 TS1024，其余是 TS1070。
  pub(super) first: Option<u32>,
  /// 首个 `readonly` 以外的修饰符（TS1070、TS1071）或重复的 `readonly`（TS1030）。
  pub(super) invalid: Option<u32>,
  pub(super) readonly: bool,
}

/// 索引签名参数的类型能否用作键（grammarchecks.go `checkGrammarIndexSignatureParameters`）。
#[derive(Clone, Copy, PartialEq, Eq)]
enum KeyType {
  /// `string`、`number`、`symbol` 及其联合。
  Valid,
  /// 一定报 TS1337 或 TS1268。
  Invalid,
  /// 取决于类型信息，例如类型引用。
  Unknown,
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

impl<const CHECK: bool> Parser<'_, '_, CHECK> {
  /// `{ members }`（parser.go `parseObjectTypeMembers`），当前 token 是 `{`。
  ///
  /// 成员不在表达式上下文中（parser.go：“Method signatures don't exist in expression contexts”），
  /// 签名与类型在 `[~Yield, ~Await]` 中解析；binder.go 的 `checkContextualIdentifier` 也不把成员中的
  /// `await` 视为模块顶层（ast/utilities.go `GetThisContainer` 在各种签名处停止）。接口成员的计算
  /// 属性名仍在外层上下文中求值（`GetThisContainer` 越过 ComputedPropertyName 与成员）。
  pub(super) fn type_members(&mut self, owner: TypeMemberOwner) -> Result<NodeRange, Failed> {
    self.expect(TokenKind::LBrace)?;
    let outer = self.state.context;
    let context = outer.without(Context::AWAIT).without(Context::YIELD);
    let key_context = match owner {
      TypeMemberOwner::Interface => outer,
      TypeMemberOwner::TypeLiteral => context,
    };
    self.with_context(context, |parser| {
      let top = parser.scratch.list.len();
      let mut first = None;
      while !matches!(
        parser.state.current_token.kind,
        TokenKind::RBrace | TokenKind::Eof
      ) {
        let start = parser.state.current_token.span.start;
        let first = *first.get_or_insert(start);
        let member = parser.type_member(key_context, first)?;
        parser.scratch.list.push(member);
      }
      parser.expect(TokenKind::RBrace)?;
      Ok(parser.flush_list(top))
    })
  }

  /// 一个成员连同其后的分隔符（parser.go `parseTypeMember`）。`first` 是所在列表首个成员的位置。
  pub(super) fn type_member(&mut self, key_context: Context, first: u32) -> Result<NodeId, Failed> {
    let token = self.state.current_token;
    let start = token.span.start;
    match token.kind {
      TokenKind::LParen | TokenKind::Less => {
        let (parameters, flags) = self.signature(TokenKind::Colon)?;
        self.type_member_separator()?;
        return Ok(self.finish(start, NodeData::CallSignature { parameters, flags }));
      }
      TokenKind::New if matches!(self.peek_token()?.kind, TokenKind::LParen | TokenKind::Less) => {
        self.advance()?;
        let (parameters, flags) = self.signature(TokenKind::Colon)?;
        self.type_member_separator()?;
        return Ok(self.finish(start, NodeData::ConstructSignature { parameters, flags }));
      }
      // 快路径：不是上下文关键字的标识符只能开始属性或方法签名。
      TokenKind::Ident
        if token.contextual == Contextual::None && !self.at_member_only_modifier() =>
      {
        return self.property_or_method_signature(start, key_context, first, Modifiers::default());
      }
      _ => {}
    }
    let modifiers = self.type_member_modifiers()?;
    let token = self.state.current_token;
    if matches!(token.contextual, Contextual::Get | Contextual::Set)
      && self.at_accessor_keyword()?
    {
      if modifiers.first.is_some() {
        // 访问器签名上的修饰符由 `checkGrammarModifiers` 按访问器的规则检查，尚未核对。
        return Err(self.unsupported(UnsupportedSyntax::TypeMember(TokenKind::Ident)));
      }
      let shape = if token.contextual == Contextual::Get {
        MethodShape::Getter
      } else {
        MethodShape::Setter
      };
      self.advance()?;
      return self.accessor_signature(start, shape, key_context);
    }
    if token.kind == TokenKind::LBracket && self.at_index_signature()? {
      if let Some(offset) = modifiers.invalid {
        return Err(self.modifier_error(offset));
      }
      let mut flags = TypeMemberFlags::NONE;
      if modifiers.readonly {
        flags = flags.with(TypeMemberFlags::READONLY);
      }
      return self.index_signature(start, flags);
    }
    self.property_or_method_signature(start, key_context, first, modifiers)
  }

  /// 成员开头的修饰符（parser.go `parseModifiersEx` 与 `tryParseModifier`）：修饰符关键字之后
  /// 能开始成员名时（`nextTokenCanFollowModifier`）才是修饰符，否则是成员名。
  pub(super) fn type_member_modifiers(&mut self) -> Result<Modifiers, Failed> {
    let mut modifiers = Modifiers::default();
    let mut seen_static = false;
    loop {
      let token = self.state.current_token;
      let readonly = token.contextual == Contextual::Readonly;
      let follows = match token.kind {
        TokenKind::Const => self.peek_token()?.kind == TokenKind::Enum,
        // `export` 与 `default` 之后的规则另有前瞻，类型成员中几乎不会出现。
        TokenKind::Export | TokenKind::Default => {
          let next = self.peek_token()?;
          if can_follow_modifier(next) || next.kind == TokenKind::At {
            return Err(self.unsupported(UnsupportedSyntax::TypeMember(token.kind)));
          }
          false
        }
        TokenKind::In => self.next_on_same_line_can_follow_modifier()?,
        TokenKind::Ident => match token.contextual {
          Contextual::Static if !seen_static => {
            seen_static = true;
            can_follow_modifier(self.peek_token()?)
          }
          Contextual::Public
          | Contextual::Private
          | Contextual::Protected
          | Contextual::Readonly
          | Contextual::Override
          | Contextual::Abstract
          | Contextual::Async => self.next_on_same_line_can_follow_modifier()?,
          Contextual::None if self.at_member_only_modifier() => {
            self.next_on_same_line_can_follow_modifier()?
          }
          _ => false,
        },
        _ => false,
      };
      if !follows {
        return Ok(modifiers);
      }
      let offset = token.span.start;
      modifiers.first.get_or_insert(offset);
      if !readonly || modifiers.readonly {
        modifiers.invalid.get_or_insert(offset);
      }
      modifiers.readonly |= readonly;
      self.advance()?;
    }
  }

  /// 当前 token 是否为词表外的修饰符 `declare`、`accessor`、`out`。多数成员名不是上下文关键字，
  /// 先比较长度，避免逐个成员取源码比较。
  fn at_member_only_modifier(&self) -> bool {
    let token = self.state.current_token;
    matches!(token.span.end - token.span.start, 3 | 7 | 8)
      && !token.contains_escape
      && matches!(
        self.ast.source_text(token.span),
        "declare" | "accessor" | "out"
      )
  }

  /// parser.go `nextTokenIsOnSameLineAndCanFollowModifier`。
  fn next_on_same_line_can_follow_modifier(&self) -> Result<bool, Failed> {
    let next = self.peek_token()?;
    Ok(!next.line_break_before && can_follow_modifier(next))
  }

  /// 当前的 `get`、`set` 是否开始访问器签名：之后是 `[` 或字面量属性名，可以换行（parser.go
  /// `parseContextualModifier` 与 `canFollowGetOrSetKeyword`）。
  pub(super) fn at_accessor_keyword(&self) -> Result<bool, Failed> {
    let next = self.peek_token()?;
    Ok(next.kind == TokenKind::LBracket || is_literal_property_name(next.kind))
  }

  /// 修饰符 `offset` 不合法（[`ParseErrorKind::InvalidTypeMemberModifier`]）。
  #[cold]
  fn modifier_error(&self, offset: u32) -> Failed {
    self.fail(ParseError {
      offset,
      kind: ParseErrorKind::InvalidTypeMemberModifier,
    })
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
  /// grammarchecks.go `checkGrammarAccessor` 依次检查：接口与对象类型中的访问器不能有函数体
  /// （TS1183）、不能有类型参数（TS1094）、参数个数与形式（TS1054、TS1049、TS1051–TS1053）、setter
  /// 不能有返回类型（TS1095）。
  fn accessor_signature(
    &mut self,
    start: u32,
    shape: MethodShape,
    key_context: Context,
  ) -> Result<NodeId, Failed> {
    let (key, computed) = self.type_member_key(key_context)?;
    let signature_start = self.state.current_token.span.start;
    let (parameters, flags) = self.signature(TokenKind::Colon)?;
    if self.state.current_token.kind == TokenKind::LBrace {
      return Err(self.error(ParseErrorKind::ImplementationInAmbientContext));
    }
    self.check_no_type_parameters(parameters, flags)?;
    if !self.accessor_parameters_are_valid(shape, parameters) {
      return Err(self.fail(ParseError {
        offset: signature_start,
        kind: ParseErrorKind::InvalidAccessorParameters,
      }));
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
    let modifiers = if computed.is_some() {
      TypeMemberFlags::COMPUTED
    } else {
      TypeMemberFlags::NONE
    };
    Ok(self.finish(
      start,
      NodeData::MethodSignature {
        key,
        parameters,
        kind,
        modifiers,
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
      let (parameters, signature) = self.signature(TokenKind::Colon)?;
      if let Some(offset) = modifiers.first {
        return Err(self.modifier_error(offset));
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
    if modifiers.readonly {
      flags = flags.with(TypeMemberFlags::READONLY);
    }
    let ty = self.type_annotation()?;
    if self.state.unique_symbol_offset != u32::MAX && modifiers.readonly {
      self.allow_unique_symbol(ty);
    }
    if let Some(offset) = modifiers.invalid {
      return Err(self.modifier_error(offset));
    }
    if let Some(bracket) = computed {
      if matches!(
        self.ast.data(key),
        NodeData::BinaryExpression {
          operator: BinaryOp::In,
          ..
        }
      ) {
        return Err(self.fail(ParseError {
          offset: first,
          kind: ParseErrorKind::MappedTypeMember,
        }));
      }
      self.check_type_member_name(key, bracket)?;
    }
    if self.state.current_token.kind == TokenKind::Equal {
      self.advance()?;
      return Err(self.error(ParseErrorKind::PropertySignatureInitializer));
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
  fn check_type_member_name(&self, key: NodeId, bracket: u32) -> Result<(), Failed> {
    if self.is_static_field_name(key) {
      return Ok(());
    }
    Err(self.fail(ParseError {
      offset: bracket,
      kind: ParseErrorKind::DynamicTypeMemberName,
    }))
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
      return Err(self.invalid_index_parameter(comma));
    }
    let (binding, ty) = match self.ast.data(parameter) {
      NodeData::AnnotatedBinding { binding, ty, flags }
        if !modifier && !flags.contains(BindingFlags::OPTIONAL) =>
      {
        (binding, ty)
      }
      // 剩余参数、修饰符、`?`、初始值（AssignmentPattern）与缺少类型注解的参数。
      _ => return Err(self.invalid_index_parameter(offset)),
    };
    let Some(ty) = ty else {
      return Err(self.invalid_index_parameter(offset));
    };
    match self.key_type(ty) {
      KeyType::Valid => {}
      KeyType::Invalid => {
        return Err(self.fail(ParseError {
          offset: self.ast.span(binding).start,
          kind: ParseErrorKind::InvalidIndexSignatureParameterType,
        }));
      }
      KeyType::Unknown => {
        return Err(self.fail(ParseError {
          offset: self.ast.span(binding).start,
          kind: ParseErrorKind::Unsupported(UnsupportedSyntax::IndexSignatureParameterType),
        }));
      }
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
  /// 所以只在语法上能确定时判定为合法或不合法。
  fn key_type(&self, ty: NodeId) -> KeyType {
    use key_union::{NUMBER, NUMBER_LITERAL, STRING, STRING_LITERAL, UNKNOWN};
    let mut union = 0;
    if !self.collect_key_types(ty, &mut union) {
      return KeyType::Invalid;
    }
    let unabsorbed = |literal, primitive| union & (literal | primitive) == literal;
    let literal = unabsorbed(STRING_LITERAL, STRING) || unabsorbed(NUMBER_LITERAL, NUMBER);
    if union & UNKNOWN != 0 {
      KeyType::Unknown
    } else if literal {
      KeyType::Invalid
    } else {
      KeyType::Valid
    }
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
      TokenKind::Comma | TokenKind::Semi => self.advance(),
      TokenKind::RBrace | TokenKind::Eof => Ok(()),
      _ if token.line_break_before => Ok(()),
      _ => Err(self.error(ParseErrorKind::ExpectedMemberSeparator)),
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

/// parser.go `isLiteralPropertyName`：标识符或关键字、字符串、数字与 BigInt。私有名称不算。
fn is_literal_property_name(kind: TokenKind) -> bool {
  matches!(
    kind,
    TokenKind::String | TokenKind::Number | TokenKind::BigInt
  ) || is_name_token(kind)
}

/// parser.go `isIdentifier` 的近似：标识符与上下文关键字，以及 `yield`、`await`（是否能作名称由
/// 随后的名称校验决定）。
fn is_identifier(kind: TokenKind) -> bool {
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
