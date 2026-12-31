//! 模块声明的 import attributes：`declare module "*.css" with { type: "css" }`。
//!
//! 规则依据 TypeScript main（核对时为 `b7dbe4cb`）：parser.go `parseAmbientExternalModuleDeclaration`
//! 把 `with` 之后按对象类型解析，checker.go `checkImportAttributesType` 先调用 grammarchecks.go
//! `checkGrammarImportAttributesType`，它只报首个 attribute 错误；再检查对象类型本身，各成员的语法
//! 错误另外报告。诊断按位置、结尾、错误码排序（ast/diagnostic.go `CompareDiagnostics`），文件有解析
//! 错误时这些检查都不报（`hasParseDiagnostics`）。这里报出的是排序后的第一个。

use super::identifier::Contextual;
use super::{Context, Failed, ParseError, ParseErrorKind, Parser, TokenKind};
use crate::ast::{ModuleKeyword, NodeData, NodeId, NodeRange, TypeMemberFlags};

impl<const CHECK: bool, const TOKENS: bool> Parser<'_, '_, CHECK, TOKENS> {
  /// `module "m"` 之后的 `with { … }`，当前 token 是 `with`，可以在换行之后，返回其中的 TypeLiteral。
  ///
  /// 名称是否符合要求见 [`Self::module_name_error`]；模块增强上的 attributes（TS1551）是普通诊断。
  #[cold]
  #[inline(never)]
  pub(super) fn module_attributes(&mut self) -> Result<NodeId, Failed> {
    self.advance()?;
    let start = self.state.current_token.span.start;
    let members = self.module_attribute_members()?;
    Ok(self.finish(start, NodeData::TypeLiteral { members }))
  }

  /// `{ members }`，成员同 [`Self::type_members`]。首个 attribute 错误先记下，解析完全部成员再报：
  /// 之后的解析错误优先于它，之后成员的语法错误则比较位置。
  fn module_attribute_members(&mut self) -> Result<NodeRange, Failed> {
    self.expect(TokenKind::LBrace)?;
    let context = self
      .state
      .context
      .without(Context::AWAIT)
      .without(Context::YIELD);
    self.with_context(context, |parser| {
      let top = parser.scratch.list.len();
      let first = parser.state.current_token.span.start;
      let mut attribute_error = None;
      while !matches!(
        parser.state.current_token.kind,
        TokenKind::RBrace | TokenKind::Eof
      ) {
        let checkpoint = parser.checkpoint();
        // 成员的错误要与 attribute 的错误比较先后，不能先报告
        match parser.speculate(|parser| parser.type_member(context, first)) {
          Ok(member) => {
            attribute_error = attribute_error.or_else(|| parser.module_attribute_error(member));
            parser.scratch.list.push(member);
          }
          Err(failed) => {
            let member_error = parser.failure.take(failed);
            if !is_checker_error(member_error.kind) {
              return Err(parser.fail(member_error));
            }
            if attribute_error.is_none() {
              parser.rewind(checkpoint);
              attribute_error =
                parser.speculate(|parser| parser.failed_module_attribute_error(context));
            }
            let error = match attribute_error {
              Some(error) if !precedes(member_error, error) => error,
              _ => member_error,
            };
            return Err(parser.fail(error));
          }
        }
      }
      parser.expect(TokenKind::RBrace)?;
      match attribute_error {
        // 成员在 ESTree 中写成 ImportAttribute，不合规则的没有对应的形状，所以不留下
        Some(error) => Err(parser.fail(error)),
        None => Ok(parser.flush_list(top)),
      }
    })
  }

  /// 已解析的成员 `member` 的 attribute 错误。
  fn module_attribute_error(&self, member: NodeId) -> Option<ParseError> {
    let start = self.ast.span(member).start;
    let NodeData::PropertySignature { key, ty, modifiers } = self.ast.data(member) else {
      return Some(ParseError {
        offset: start,
        kind: ParseErrorKind::ModuleAttributesMember,
      });
    };
    if let Some(error) = self.module_attribute_head_error(start, key, modifiers, ty.is_some()) {
      return Some(error);
    }
    let ty = ty?;
    let is_string = matches!(
      self.ast.data(ty),
      NodeData::LiteralType { literal }
        if matches!(self.ast.data(literal), NodeData::StringLiteral { .. })
    );
    (!is_string).then(|| ParseError {
      offset: self.ast.span(ty).start,
      kind: ParseErrorKind::ModuleAttributeTypeNotString,
    })
  }

  /// 属性签名在类型之前的 attribute 错误，按 `checkGrammarImportAttributesType` 的顺序。成员的
  /// 起点 `start` 就是 `readonly`，没有修饰符时则是名称（计算属性名的 `[`）。
  fn module_attribute_head_error(
    &self,
    start: u32,
    key: NodeId,
    modifiers: TypeMemberFlags,
    typed: bool,
  ) -> Option<ParseError> {
    let kind = if modifiers.contains(TypeMemberFlags::READONLY) {
      ParseErrorKind::ReadonlyModuleAttribute
    } else if !typed {
      ParseErrorKind::MissingModuleAttributeType
    } else if modifiers.contains(TypeMemberFlags::OPTIONAL) {
      ParseErrorKind::OptionalModuleAttribute
    } else if modifiers.contains(TypeMemberFlags::COMPUTED)
      || !matches!(
        self.ast.data(key),
        NodeData::Identifier { .. } | NodeData::StringLiteral { .. }
      )
    {
      ParseErrorKind::InvalidModuleAttributeName
    } else if self.ast.name_or_string_bytes(key) == b"resolution-mode" {
      ParseErrorKind::ResolutionModeModuleAttribute
    } else {
      return None;
    };
    Some(ParseError {
      offset: start,
      kind,
    })
  }

  /// 当前成员有语法错误、没能解析成节点时，它最早的 attribute 错误或修饰符错误。解析位置已退回
  /// 成员开头，这里只重读到能判定为止；判定不了时返回 `None`，由调用方报原来的错误。
  fn failed_module_attribute_error(&mut self, context: Context) -> Option<ParseError> {
    let start = self.state.current_token.span.start;
    let at_start = |kind| {
      Some(ParseError {
        offset: start,
        kind,
      })
    };
    let modifiers = self.type_member_modifiers().ok()?;
    let token = self.state.current_token;
    let other_member = match token.kind {
      TokenKind::LParen | TokenKind::Less => true,
      TokenKind::New => matches!(
        self.peek_token().ok()?.kind,
        TokenKind::LParen | TokenKind::Less
      ),
      TokenKind::LBracket => self.at_index_signature().ok()?,
      _ => {
        matches!(token.contextual, Contextual::Get | Contextual::Set)
          && self.at_accessor_keyword().ok()?
      }
    };
    if self.invalid_type_member_modifier(modifiers) == Some(start) {
      return at_start(ParseErrorKind::InvalidTypeMemberModifier);
    }
    if other_member {
      return at_start(ParseErrorKind::ModuleAttributesMember);
    }
    let (key, computed) = self.type_member_key(context).ok()?;
    let mut flags = TypeMemberFlags::NONE;
    if computed.is_some() {
      flags = flags.with(TypeMemberFlags::COMPUTED);
    }
    if modifiers.is_readonly() {
      flags = flags.with(TypeMemberFlags::READONLY);
    }
    if self.state.current_token.kind == TokenKind::Question {
      self.advance().ok()?;
      flags = flags.with(TypeMemberFlags::OPTIONAL);
    }
    let after_key = self.state.current_token.kind;
    if matches!(after_key, TokenKind::LParen | TokenKind::Less) {
      return at_start(if !modifiers.is_empty() {
        ParseErrorKind::InvalidTypeMemberModifier
      } else {
        ParseErrorKind::ModuleAttributesMember
      });
    }
    let typed = after_key == TokenKind::Colon;
    if let Some(error) = self.module_attribute_head_error(start, key, flags, typed) {
      return Some(error);
    }
    self.advance().ok()?;
    let ty = self.state.current_token;
    // 类型是字符串字面量而成员仍有错误，只能是带了初始值。
    if ty.kind == TokenKind::String && self.peek_token().ok()?.kind == TokenKind::Equal {
      return None;
    }
    Some(ParseError {
      offset: ty.span.start,
      kind: ParseErrorKind::ModuleAttributeTypeNotString,
    })
  }

  /// 字符串模块名 `name` 在模块增强之外的错误（binder.go `bindModuleDeclaration`，按
  /// `tsc/internal/core/pattern.go` `TryParsePattern` 解析名称）：多个 `*` 是 TS5061，带 import
  /// attributes 而没有 `*` 是 TS1550。
  pub(super) fn module_name_error(
    &self,
    name: NodeId,
    has_attributes: bool,
  ) -> Option<ParseErrorKind> {
    let name = self.ast.name_or_string_bytes(name);
    match name.iter().filter(|&&byte| byte == b'*').count() {
      0 if has_attributes => Some(ParseErrorKind::ModuleAttributesWithoutPattern),
      0 | 1 => None,
      _ => Some(ParseErrorKind::MultipleModuleWildcards),
    }
  }

  /// 文件结束时检查 [`Self::module_name_error`] 有错误的模块声明，不是模块增强时在名称处报告。`top`
  /// 是顶层语句在 `scratch.list` 中的起点。
  ///
  /// 模块增强（ast/utilities.go `IsModuleAugmentationExternal`）是模块文件顶层的声明，或非模块
  /// 文件中直接位于顶层 ambient 模块（以字符串命名或 `global`）体中的声明。
  #[cold]
  #[inline(never)]
  pub(super) fn check_module_names(&self, top: usize) -> Result<(), Failed> {
    let module = self.file_is_module(top);
    for &statement in &self.scratch.list[top..] {
      self.check_nested_module_names(statement, module, !module)?;
    }
    Ok(())
  }

  /// 按源码顺序检查 `statement` 与它体中的模块声明。`augmentation` 表示直接位于这里的声明是模块
  /// 增强，`nested` 表示它是 ambient 模块时，体中的声明是模块增强。递归只经过 ModuleBlock，受
  /// `max_nesting_depth` 限制；点分名称的各层不限层数，用循环走完。
  fn check_nested_module_names(
    &self,
    statement: NodeId,
    augmentation: bool,
    nested: bool,
  ) -> Result<(), Failed> {
    let mut declaration = match self.ast.data(statement) {
      NodeData::ExportNamedDeclaration {
        declaration: Some(declaration),
        ..
      } => declaration,
      _ => statement,
    };
    let mut ambient_module = false;
    while let NodeData::ModuleDeclaration {
      name,
      attributes,
      body,
      keyword,
      ..
    } = self.ast.data(declaration)
    {
      if !augmentation && let Some(kind) = self.module_name_error(name, attributes.is_some()) {
        self.report_at(name, kind)?;
      }
      ambient_module = keyword == ModuleKeyword::Global
        || matches!(self.ast.data(name), NodeData::StringLiteral { .. });
      let Some(body) = body else {
        return Ok(());
      };
      declaration = body;
    }
    if let NodeData::ModuleBlock { body } = self.ast.data(declaration) {
      for &statement in self.ast.children(body) {
        self.check_nested_module_names(statement, nested && ambient_module, false)?;
      }
    }
    Ok(())
  }
}

/// 成员的语法错误 `member` 是否排在 attribute 错误 `attribute` 之前（`CompareDiagnostics`）。
///
/// 起点相同时，成员错误的范围是修饰符或名称，不长于 attribute 错误的范围，范围也相同时（计算属性名的
/// TS1170 与 TS1554）错误码较小。例外是 TS7061：范围是整个首个成员，错误码也更大。
fn precedes(member: ParseError, attribute: ParseError) -> bool {
  member.offset < attribute.offset
    || (member.offset == attribute.offset && member.kind != ParseErrorKind::MappedTypeMember)
}

/// 成员中的错误 `kind` 是否由 tsc 的 checker 报告；其余按解析错误处理，优先于 attribute 错误。
/// `Unsupported` 不确定有没有错误，而 attribute 错误是确定的，因此也算在内。
fn is_checker_error(kind: ParseErrorKind) -> bool {
  use ParseErrorKind::{
    DuplicateParameter, DynamicTypeMemberName, EmptyTypeParameterList,
    ImplementationInAmbientContext, InferOutsideConditionalExtends, InvalidAccessorParameters,
    InvalidIndexSignatureParameter, InvalidIndexSignatureParameterType, InvalidReadonlyType,
    InvalidResolutionMode, InvalidTypeMemberModifier, InvalidTypeParameterModifier, JsDocType,
    MappedTypeMember, OptionalParameterInitializer, OptionalRestElement,
    PropertySignatureInitializer, RequiredElementAfterOptional, RestElementInitializer,
    ReturnTypeNotAllowed, TupleElementAfterRest, TypeParametersNotAllowed, UniqueWithoutSymbol,
    Unsupported,
  };
  matches!(
    kind,
    DuplicateParameter
      | DynamicTypeMemberName
      | EmptyTypeParameterList
      | ImplementationInAmbientContext
      | InferOutsideConditionalExtends
      | InvalidAccessorParameters
      | InvalidIndexSignatureParameter
      | InvalidIndexSignatureParameterType
      | InvalidReadonlyType
      | InvalidResolutionMode
      | InvalidTypeMemberModifier
      | InvalidTypeParameterModifier
      | JsDocType
      | MappedTypeMember
      | OptionalParameterInitializer
      | OptionalRestElement
      | PropertySignatureInitializer
      | RequiredElementAfterOptional
      | RestElementInitializer
      | ReturnTypeNotAllowed
      | TupleElementAfterRest
      | TypeParametersNotAllowed
      | UniqueWithoutSymbol
      | Unsupported(_)
  )
}
