//! TypeScript 的声明语句：类型别名、枚举、模块声明（`namespace`、`module`、`global`）与
//! `declare` 修饰的 ambient 声明。
//!
//! 规则依据 TypeScript main（核对时为 `b7dbe4cb`）`tsc/internal/parser/parser.go` 的
//! `parseDeclarationWorker` 与它调用的各函数，以及 `tsc/internal/checker` 中对这些声明的语法检查
//! （`checkGrammarModifiers`、`checkGrammarModuleElementContext`、
//! `checkGrammarStatementInAmbientContext`、`checkAmbientInitializer`）。这些声明都以上下文关键字
//! 开始，只在 TypeScript 模式中由 [`Parser::ts_declaration`] 识别，JavaScript 的热路径不经过这里。

use super::class::ClassModifiers;
use super::type_members::TypeMemberOwner;
use super::type_parameters::TypeParameterOwner;
use super::{
  Context, Failed, NameRole, ParseError, ParseErrorKind, Parser, TokenKind, UnsupportedSyntax,
  is_name_token,
};
use crate::ast::{
  ClassFlags, FunctionFlags, KeywordTypeKind, ModuleKeyword, NodeData, NodeId, TypeMemberFlags,
  VariableKind, source_offset,
};
use crate::parser::identifier::Contextual;
use crate::parser::script_await::top_level_module_indicator;
use crate::parser::statement::BodyKind;

/// `declare` 之后的声明，由 [`Parser::declare_target`] 按 parser.go `scanStartOfDeclaration`
/// 的前瞻判断。
#[derive(Clone, Copy, PartialEq, Eq)]
enum DeclareTarget {
  Variable(VariableKind),
  /// `using` 与 `await using`：tsc 的 `checkGrammarModifiers` 报 TS1491、TS1492 一类的诊断。
  Using,
  Function,
  /// `declare async function`：`async` 不能用在 ambient 上下文中（TS1040）。
  AsyncFunction,
  Enum {
    is_const: bool,
  },
  TypeAlias,
  Interface,
  Module,
  Class {
    is_abstract: bool,
  },
  /// 与其他修饰符、import 或 export 组合，尚未支持。
  Unsupported,
}

impl<const CHECK: bool> Parser<'_, '_, CHECK> {
  /// 以标识符开始的 TypeScript 声明（接口除外，见 `identifier_statement`）。不是
  /// 声明时返回 `None`，由调用方按表达式语句解析。
  ///
  /// 对应 parser.go `parseStatement` 中先由 `isStartOfDeclaration` 判断、再交给
  /// `parseDeclaration` 的分支。`body_kind` 为 `None` 表示子句位置：`declare` 与模块声明同块中
  /// 一样拒绝（TS1184、TS1234、TS1235），类型别名与 `abstract class` 由 checker.go
  /// `checkTypeAliasDeclaration`、`checkClassDeclaration` 报 TS1156。
  #[inline(never)]
  pub(super) fn ts_declaration(
    &mut self,
    body_kind: Option<BodyKind>,
  ) -> Result<Option<NodeId>, Failed> {
    let clause = body_kind.is_none();
    let body_kind = body_kind.unwrap_or(BodyKind::Block);
    let token = self.state.current_token;
    if token.contains_escape {
      return Ok(None);
    }
    let start = token.span.start;
    match self.ast.source_text(token.span) {
      "type" if clause && self.identifier_follows_on_same_line()? => {
        Err(self.error(ParseErrorKind::DeclarationInStatementPosition))
      }
      "type" if self.identifier_follows_on_same_line()? => {
        self.type_alias_declaration(start, false).map(Some)
      }
      "namespace" | "module" | "global" if self.at_module_declaration()? => {
        self.module_declaration(start, false, body_kind).map(Some)
      }
      "declare" => self.declare_declaration(start, body_kind, None),
      "abstract" if clause && self.at_abstract_class()? => {
        Err(self.error(ParseErrorKind::DeclarationInStatementPosition))
      }
      "abstract" if self.at_abstract_class()? => self
        .abstract_class_declaration(start, None, false)
        .map(Some),
      _ => Ok(None),
    }
  }

  /// 当前 token 是否开始 [`Self::ts_declaration`] 处理的声明，只前瞻。`declare` 之后尚未支持的组合
  /// 不算，仍由 [`Self::declare_declaration`] 报告。
  pub(super) fn at_ts_declaration(&self) -> Result<bool, Failed> {
    Ok(
      self.at_type_alias_declaration()?
        || self.at_module_declaration()?
        || self.at_abstract_class()?
        || (self.at_unescaped_word("declare")
          && !matches!(
            self.declare_target()?,
            None | Some(DeclareTarget::Unsupported)
          )),
    )
  }

  /// 当前 token 是否为 `abstract class` 的 `abstract`，两者须在同一行（parser.go
  /// `scanStartOfDeclaration`）。
  pub(super) fn at_abstract_class(&self) -> Result<bool, Failed> {
    if !self.is_ts() || !self.at_contextual(Contextual::Abstract) {
      return Ok(false);
    }
    let next = self.peek_token()?;
    Ok(next.kind == TokenKind::Class && !next.line_break_before)
  }

  /// `abstract class …`，当前 token 是 `abstract`。声明从 `start`（首个装饰器或修饰符）开始。
  pub(super) fn abstract_class_declaration(
    &mut self,
    start: u32,
    decorators: Option<NodeId>,
    default_export: bool,
  ) -> Result<NodeId, Failed> {
    self.advance()?;
    let modifiers = ClassModifiers {
      start,
      flags: ClassFlags::ABSTRACT,
    };
    self.modified_class(decorators, modifiers, default_export)
  }

  /// 装饰器 `decorators` 之后带修饰符的 class 声明：`abstract class`、`declare class` 与
  /// `declare abstract class`。不是时返回 `None`。
  pub(super) fn decorated_modified_class(
    &mut self,
    decorators: NodeId,
    body_kind: BodyKind,
  ) -> Result<Option<NodeId>, Failed> {
    let start = self.ast.span(decorators).start;
    if self.at_abstract_class()? {
      return self
        .abstract_class_declaration(start, Some(decorators), false)
        .map(Some);
    }
    if self.is_ts()
      && self.at_unescaped_word("declare")
      && matches!(self.declare_target()?, Some(DeclareTarget::Class { .. }))
    {
      return self.declare_declaration(start, body_kind, Some(decorators));
    }
    Ok(None)
  }

  /// 当前 token 之后是否在同一行紧跟标识符（parser.go `nextTokenIsIdentifierOnSameLine`）。
  ///
  /// `isIdentifier()` 只在 [Yield]/[Await] 上下文中排除 `yield`、`await`，这里把两者都放进来，
  /// 由声明名的名称校验按上下文拒绝，与 [`Self::at_interface_declaration`] 相同。
  fn identifier_follows_on_same_line(&self) -> Result<bool, Failed> {
    let next = self.peek_token()?;
    Ok(
      matches!(
        next.kind,
        TokenKind::Ident | TokenKind::Yield | TokenKind::Await
      ) && !next.line_break_before,
    )
  }

  /// 当前未转义的 `type` 是否开始类型别名（parser.go `scanStartOfDeclaration`）：同一行紧跟
  /// 标识符。`type = 1`、换行后的 `type` 与 `type\nA = B` 都是表达式语句。
  pub(super) fn at_type_alias_declaration(&self) -> Result<bool, Failed> {
    Ok(self.at_unescaped_word("type") && self.identifier_follows_on_same_line()?)
  }

  /// 类型别名 `type Name = Type;`，当前 token 是 `type`，声明从 `start` 开始（parser.go
  /// `parseTypeAliasDeclaration`）。
  ///
  /// - 名称按 `parseIdentifier` 解析，与接口名相同（[`NameRole::TypeBinding`]）。
  /// - `intrinsic` 之后不是 `.` 时是关键字类型，否则按类型解析（`nextIsNotDot`）。
  /// - 以分号结束，可以自动插入分号（`parseSemicolon`）。
  pub(super) fn type_alias_declaration(
    &mut self,
    start: u32,
    declare: bool,
  ) -> Result<NodeId, Failed> {
    self.advance()?;
    // `declare type` 不看 `type` 之后是否换行就按类型别名解析（`scanStartOfDeclaration`），名称之前
    // 的换行由 `parseTypeAliasDeclaration` 报 TS1142。
    if declare && self.state.current_token.line_break_before {
      return Err(self.error(ParseErrorKind::LineBreakNotPermitted));
    }
    let name = self.identifier(NameRole::TypeBinding)?;
    let type_parameters = self.optional_type_parameters(TypeParameterOwner::Declaration)?;
    self.expect(TokenKind::Equal)?;
    let token = self.state.current_token;
    let ty = if self.at_unescaped_word("intrinsic") && self.peek_token()?.kind != TokenKind::Dot {
      self.advance()?;
      self.ast.add_node(
        NodeData::KeywordType {
          kind: KeywordTypeKind::Intrinsic,
        },
        token.span,
      )
    } else {
      self.ts_type()?
    };
    self.statement_semicolon()?;
    Ok(self.finish(
      start,
      NodeData::TypeAliasDeclaration {
        name,
        type_parameters,
        ty,
        declare,
      },
    ))
  }

  /// 枚举 `const? enum Name { Member (= Initializer)?, … }`，当前 token 是 `enum`，声明从 `start`
  /// 开始（parser.go `parseEnumDeclaration`）。
  ///
  /// - 名称按 `parseIdentifier` 解析（[`NameRole::TypeBinding`]：严格模式的保留词与模块顶层的
  ///   `await` 由 binder 的 `checkContextualIdentifier` 拒绝，`eval`、`arguments` 可以）。
  /// - 成员是逗号分隔的列表，允许尾逗号（`parseDelimitedList(PCEnumMembers, …)`）；成员之后不是
  ///   `,` 或 `}` 时报 TS1357。
  /// - 成员在 `[~Yield, ~Await]` 中解析，初始值是 `[+In]` 的 AssignmentExpression（`parseEnumMember`
  ///   与 `parseInitializer`）。枚举是 `getThisContainer` 的容器，成员中的 AwaitExpression 不在
  ///   顶层，checker `checkGrammarAwaitOrAwaitUsing` 报 TS1308，与文件是否为模块无关；成员置
  ///   [`Context::FUNCTION`] 位，由 [`Self::script_await`] 当作函数中处理。
  pub(super) fn enum_declaration(
    &mut self,
    start: u32,
    is_const: bool,
    declare: bool,
  ) -> Result<NodeId, Failed> {
    self.advance()?;
    let name = self.identifier(NameRole::TypeBinding)?;
    self.expect(TokenKind::LBrace)?;
    let context = self
      .state
      .context
      .without(
        Context::AWAIT
          .with(Context::YIELD)
          .with(Context::DISALLOW_IN),
      )
      .with(Context::FUNCTION);
    let members = self.with_context(context, |parser| {
      let top = parser.scratch.list.len();
      while parser.state.current_token.kind != TokenKind::RBrace {
        let member = parser.enum_member()?;
        parser.scratch.list.push(member);
        match parser.state.current_token.kind {
          TokenKind::Comma => parser.advance()?,
          TokenKind::RBrace => break,
          _ => return Err(parser.error(ParseErrorKind::EnumMemberSeparator)),
        }
      }
      parser.expect(TokenKind::RBrace)?;
      Ok(parser.flush_list(top))
    })?;
    Ok(self.finish(
      start,
      NodeData::EnumDeclaration {
        name,
        members,
        is_const,
        declare,
      },
    ))
  }

  /// 枚举成员（parser.go `parseEnumMember`）：`parsePropertyName` 与可选的初始值。
  fn enum_member(&mut self) -> Result<NodeId, Failed> {
    let start = self.state.current_token.span.start;
    if self.state.current_token.kind == TokenKind::PrivateName {
      return Err(self.unsupported(UnsupportedSyntax::EnumMember(TokenKind::PrivateName)));
    }
    let (name, computed) = self.property_key()?;
    let initializer = if self.state.current_token.kind == TokenKind::Equal {
      self.advance()?;
      Some(self.assignment_expression()?)
    } else {
      None
    };
    Ok(self.finish(
      start,
      NodeData::EnumMember {
        name,
        initializer,
        computed,
      },
    ))
  }

  /// 当前未转义的 `namespace`、`module` 或 `global` 是否开始模块声明（parser.go
  /// `scanStartOfDeclaration`）：
  ///
  /// - `namespace`、`module` 之后同一行是标识符或字符串（`nextTokenIsIdentifierOrStringLiteralOnSameLine`）；
  /// - `global` 之后是 `{`、标识符或 `export`，不论是否换行。
  pub(super) fn at_module_declaration(&self) -> Result<bool, Failed> {
    let token = self.state.current_token;
    if token.kind != TokenKind::Ident || token.contains_escape {
      return Ok(false);
    }
    match self.ast.source_text(token.span) {
      "namespace" | "module" => {
        let next = self.peek_token()?;
        Ok(
          matches!(
            next.kind,
            TokenKind::Ident | TokenKind::Yield | TokenKind::Await | TokenKind::String
          ) && !next.line_break_before,
        )
      }
      "global" => Ok(matches!(
        self.peek_token()?.kind,
        TokenKind::LBrace | TokenKind::Ident | TokenKind::Export
      )),
      _ => Ok(false),
    }
  }

  /// 模块声明，当前 token 是 `namespace`、`module` 或 `global`，声明从 `start` 开始（parser.go
  /// `parseModuleDeclaration`、`parseModuleOrNamespaceDeclaration` 与
  /// `parseAmbientExternalModuleDeclaration`）。`declare` 表示带 `declare` 修饰符，调用方已进入
  /// ambient 上下文。
  ///
  /// - 只能位于顶层或模块声明的体中：checker.go `checkModuleDeclaration` 调用
  ///   `checkGrammarModuleElementContext`，在声明的首个 token 处报 TS1234 或 TS1235。
  /// - `namespace A.B.C {}`：首个名称按 `parseIdentifier`，其后的按 `parseIdentifierName` 解析，
  ///   内层声明嵌套在外层的 `body` 中。
  /// - `module "m"` 与 `global`：体可以省略，以分号结束。ambient 上下文之外的字符串名称由
  ///   `checkModuleDeclaration` 报 TS1035；`global` 不带 `declare` 时的 TS2669、TS2670 是普通诊断。
  /// - `module "m" with { … }`：见 [`Self::module_attributes`]。
  ///
  /// 最外层的命名空间声明是一条顶层语句。体中（函数之外）有 AwaitExpression、`for await` 或
  /// `await using` 时（见 [`Self::script_await`]），若这条语句中任意位置还有作名称的 `await`
  /// （parser.go `newIdentifier` 置 `statementHasAwaitIdentifier`，函数与类型中的也算），文件是模块时
  /// tsc 会在 await 上下文中重新解析整条语句，体中的写法随之合法：记入 `await_name_offset`，模块中
  /// 报尚未支持。
  fn module_declaration(
    &mut self,
    start: u32,
    declare: bool,
    body_kind: BodyKind,
  ) -> Result<NodeId, Failed> {
    if self.state.context.contains(Context::NAMESPACE) {
      return self.module_declaration_inner(start, declare, body_kind);
    }
    let outer = self.state.namespace_await.take();
    self.state.namespace_await_name = u32::MAX;
    let node = self.module_declaration_inner(start, declare, body_kind)?;
    let state = &mut self.state;
    if let Some(error) = std::mem::replace(&mut state.namespace_await, outer) {
      state.namespace_await.get_or_insert(error);
      state.await_name_offset = state.await_name_offset.min(state.namespace_await_name);
    }
    Ok(node)
  }

  fn module_declaration_inner(
    &mut self,
    start: u32,
    declare: bool,
    body_kind: BodyKind,
  ) -> Result<NodeId, Failed> {
    if !matches!(body_kind, BodyKind::Program | BodyKind::ModuleBlock) {
      return Err(self.fail(ParseError {
        offset: start,
        kind: ParseErrorKind::NamespaceNotAtTopLevel,
      }));
    }
    let token = self.state.current_token;
    let keyword = match self.ast.source_text(token.span) {
      "namespace" => ModuleKeyword::Namespace,
      "module" => ModuleKeyword::Module,
      _ => ModuleKeyword::Global,
    };
    if keyword == ModuleKeyword::Global {
      let name = self.identifier(NameRole::IdentifierName)?;
      return self.ambient_module_rest(start, name, None, keyword, declare);
    }
    self.advance()?;
    if self.state.current_token.kind == TokenKind::String {
      if keyword == ModuleKeyword::Namespace {
        // `namespace "m"`：parser.go 按 `parseIdentifier` 报 TS1003。
        return Err(self.error(ParseErrorKind::UnexpectedToken {
          expected: TokenKind::Ident,
          found: TokenKind::String,
        }));
      }
      let name = self.string_literal()?;
      if !self.state.context.contains(Context::AMBIENT) {
        return Err(self.error_at(name, ParseErrorKind::QuotedModuleName));
      }
      let attributes = if self.state.current_token.kind == TokenKind::With {
        Some(self.module_attributes(name)?)
      } else {
        None
      };
      return self.ambient_module_rest(start, name, attributes, keyword, declare);
    }
    let top = self.scratch.list.len();
    let name = self.identifier(NameRole::TypeBinding)?;
    self.scratch.list.push(name);
    while self.state.current_token.kind == TokenKind::Dot {
      self.advance()?;
      if !is_name_token(self.state.current_token.kind) {
        return Err(self.error(ParseErrorKind::ExpectedPropertyName));
      }
      let name = self.identifier(NameRole::IdentifierName)?;
      self.scratch.list.push(name);
    }
    let mut body = self.module_block(false)?;
    // 由内向外建立点分名称的各层，内层都从自己的名称开始、到体的 `}` 结束。
    for i in (top + 1..self.scratch.list.len()).rev() {
      let name = self.scratch.list[i];
      body = self.finish(
        self.ast.span(name).start,
        NodeData::ModuleDeclaration {
          name,
          attributes: None,
          body: Some(body),
          keyword,
          declare: false,
        },
      );
    }
    self.scratch.list.truncate(top);
    Ok(self.finish(
      start,
      NodeData::ModuleDeclaration {
        name,
        attributes: None,
        body: Some(body),
        keyword,
        declare,
      },
    ))
  }

  /// `module "m"` 之后的 import attributes `with { … }`，当前 token 是 `with`，可以在换行之后
  /// （parser.go `parseAmbientExternalModuleDeclaration`），返回其中的 TypeLiteral。
  ///
  /// 名称不含 `*` 时只有模块增强合法，留给 [`Self::check_module_attributes`] 判定。模块增强上的
  /// attributes（TS1551）与多个 `*`（TS5061）是普通诊断。
  #[cold]
  #[inline(never)]
  fn module_attributes(&mut self, name: NodeId) -> Result<NodeId, Failed> {
    self.advance()?;
    let start = self.state.current_token.span.start;
    let members = self.type_members(TypeMemberOwner::TypeLiteral)?;
    for &member in self.ast.children(members) {
      self.check_module_attribute(member)?;
    }
    if !self.is_pattern_name(name) {
      self.state.plain_module_attributes = true;
    }
    Ok(self.finish(start, NodeData::TypeLiteral { members }))
  }

  /// 模块声明的一条 import attribute，按 grammarchecks.go `checkGrammarImportAttributesType` 的顺序
  /// 检查。成员自身的语法（如 `public` 的 TS1070）已由 [`Self::type_members`] 检查，所以成员的
  /// 起点就是 `readonly`，没有修饰符时则是名称（计算属性名的 `[`）。
  fn check_module_attribute(&self, member: NodeId) -> Result<(), Failed> {
    let NodeData::PropertySignature { key, ty, modifiers } = self.ast.data(member) else {
      return Err(self.error_at(member, ParseErrorKind::ModuleAttributesMember));
    };
    if modifiers.contains(TypeMemberFlags::READONLY) {
      return Err(self.error_at(member, ParseErrorKind::ReadonlyModuleAttribute));
    }
    let Some(ty) = ty else {
      return Err(self.error_at(member, ParseErrorKind::MissingModuleAttributeType));
    };
    if modifiers.contains(TypeMemberFlags::OPTIONAL) {
      return Err(self.error_at(member, ParseErrorKind::OptionalModuleAttribute));
    }
    if modifiers.contains(TypeMemberFlags::COMPUTED)
      || !matches!(
        self.ast.data(key),
        NodeData::Identifier { .. } | NodeData::StringLiteral { .. }
      )
    {
      return Err(self.error_at(member, ParseErrorKind::InvalidModuleAttributeName));
    }
    if self.ast.name_or_string_bytes(key) == b"resolution-mode" {
      return Err(self.error_at(key, ParseErrorKind::ResolutionModeModuleAttribute));
    }
    match self.ast.data(ty) {
      NodeData::LiteralType { literal }
        if matches!(self.ast.data(literal), NodeData::StringLiteral { .. }) =>
      {
        Ok(())
      }
      _ => Err(self.error_at(ty, ParseErrorKind::ModuleAttributeTypeNotString)),
    }
  }

  /// 字符串模块名 `name` 是否含 `*`（tsc `tsc/internal/core/pattern.go` `TryParsePattern`）。
  fn is_pattern_name(&self, name: NodeId) -> bool {
    self.ast.name_or_string_bytes(name).contains(&b'*')
  }

  /// 文件结束时检查带 import attributes 而名称不含 `*` 的模块声明：不是模块增强时 binder.go
  /// `bindModuleDeclaration` 在名称处报 TS1550。`top` 是顶层语句在 `scratch.list` 中的起点。
  ///
  /// 模块增强（ast/utilities.go `IsModuleAugmentationExternal`）是模块文件顶层的声明，或非模块
  /// 文件中直接位于顶层 ambient 模块（以字符串命名或 `global`）体中的声明。
  #[cold]
  #[inline(never)]
  pub(super) fn check_module_attributes(&self, top: usize) -> Result<(), Failed> {
    let module = self.file_is_module(top);
    for &statement in &self.scratch.list[top..] {
      self.check_plain_module_attributes(statement, module, !module)?;
    }
    Ok(())
  }

  /// 按源码顺序检查 `statement` 与它体中的模块声明。`augmentation` 表示直接位于这里的声明是模块
  /// 增强，`nested` 表示它是 ambient 模块时，体中的声明是模块增强。递归只经过 ModuleBlock，受
  /// `max_nesting_depth` 限制；点分名称的各层不限层数，用循环走完。
  fn check_plain_module_attributes(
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
      if attributes.is_some() && !augmentation && !self.is_pattern_name(name) {
        return Err(self.error_at(name, ParseErrorKind::ModuleAttributesWithoutPattern));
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
        self.check_plain_module_attributes(statement, nested && ambient_module, false)?;
      }
    }
    Ok(())
  }

  /// `module "m"` 与 `global` 在名称与 import attributes 之后的部分：可以省略的体。
  fn ambient_module_rest(
    &mut self,
    start: u32,
    name: NodeId,
    attributes: Option<NodeId>,
    keyword: ModuleKeyword,
    declare: bool,
  ) -> Result<NodeId, Failed> {
    let body = if self.state.current_token.kind == TokenKind::LBrace {
      Some(self.module_block(true)?)
    } else {
      self.statement_semicolon()?;
      None
    };
    Ok(self.finish(
      start,
      NodeData::ModuleDeclaration {
        name,
        attributes,
        body,
        keyword,
        declare,
      },
    ))
  }

  /// 模块声明的体 `{ … }`（parser.go `parseModuleBlock`）。语句与块中的相同，另可有 import、
  /// export 声明；ambient 上下文中只能有声明，在体结束后由 [`Self::check_ambient_statement`]
  /// 逐条检查。每层计一层嵌套深度。
  ///
  /// 体在 [`Context::NAMESPACE`] 中解析，并清除 [`Context::AWAIT`]：tsc 只给 `reparseTopLevelAwait`
  /// 重新解析的顶层语句置 await 上下文，`.mts` 与 `moduleDetection: force` 的文件也是，所以体中的
  /// `await x` 是没有 await 上下文的 AwaitExpression，`getThisContainer` 又停在 ModuleDeclaration，
  /// checker 报 TS1308，见 [`Self::script_await`]。
  ///
  /// `ambient_module` 表示这是以字符串命名的模块或 `global` 的体，见 [`Context::AMBIENT_MODULE`]。
  fn module_block(&mut self, ambient_module: bool) -> Result<NodeId, Failed> {
    self.with_nesting_depth(|parser| {
      let start = parser.expect(TokenKind::LBrace)?.start;
      let top = parser.scratch.list.len();
      let context = parser
        .state
        .context
        .without(Context::AWAIT.with(Context::AMBIENT_MODULE))
        .with(Context::NAMESPACE);
      let context = if ambient_module {
        context.with(Context::AMBIENT_MODULE)
      } else {
        context
      };
      parser.with_context(context, |parser| {
        parser.statement_list(BodyKind::ModuleBlock)
      })?;
      if parser.state.context.contains(Context::AMBIENT) {
        for i in top..parser.scratch.list.len() {
          parser.check_ambient_statement(parser.scratch.list[i], ambient_module)?;
        }
      }
      parser.expect(TokenKind::RBrace)?;
      let body = parser.flush_list(top);
      Ok(parser.finish(start, NodeData::ModuleBlock { body }))
    })
  }

  /// ambient 模块声明的体中的一项只能是声明（含 `import a = …` 与 `export = a`）。其他语句由 checker.go
  /// `checkGrammarStatementInAmbientContext` 在首个 token 处报 TS1036，空语句 `;` 也是；`using`
  /// 与 `await using` 由 `checkGrammarVariableDeclarationList` 报 TS1545、TS1546。变量的初始值见 [`Self::check_ambient_declarations`]。
  ///
  /// `ambient_module` 表示体属于以字符串命名的模块或 `global`：其中 `export =` 与 `export default`
  /// 的表达式只能是标识符或限定名，见 [`Self::check_ambient_export_expression`]。
  fn check_ambient_statement(&self, statement: NodeId, ambient_module: bool) -> Result<(), Failed> {
    match self.ast.data(statement) {
      NodeData::VariableDeclaration {
        kind: VariableKind::Using | VariableKind::AwaitUsing,
        ..
      } => Err(self.error_at(statement, ParseErrorKind::UsingInAmbientContext)),
      NodeData::VariableDeclaration { .. } | NodeData::ExportNamedDeclaration { .. } => {
        self.check_ambient_declarations(statement)
      }
      NodeData::FunctionDeclaration { .. }
      | NodeData::ClassDeclaration { .. }
      | NodeData::InterfaceDeclaration { .. }
      | NodeData::TypeAliasDeclaration { .. }
      | NodeData::EnumDeclaration { .. }
      | NodeData::ModuleDeclaration { .. }
      | NodeData::ImportDeclaration { .. }
      | NodeData::ImportEqualsDeclaration { .. }
      | NodeData::ExportAllDeclaration { .. }
      | NodeData::NamespaceExportDeclaration { .. } => Ok(()),
      NodeData::ExportAssignment {
        expression: declaration,
      }
      | NodeData::ExportDefaultDeclaration { declaration } => {
        if ambient_module {
          self.check_ambient_export_expression(declaration)?;
        }
        Ok(())
      }
      _ => Err(self.error_at(statement, ParseErrorKind::StatementInAmbientContext)),
    }
  }

  /// 声明文件的顶层语句，从 `scratch.list[top]` 开始。整个文件是 ambient 上下文，每条语句按 ambient 模块的
  /// 体检查（[`Self::check_ambient_statement`]），另有：
  /// - 变量、函数、class、枚举与模块声明须有 `declare` 或 `export` 修饰符（grammarchecks.go
  ///   `checkGrammarTopLevelElementForRequiredDeclareModifier`，TS1046）；
  /// - `export as namespace N` 只能出现在模块中（binder.go `bindNamespaceExportDeclaration`，TS1314），
  ///   它自己不使文件成为模块。
  #[cold]
  #[inline(never)]
  pub(super) fn check_declaration_file(&self, top: usize) -> Result<(), Failed> {
    let statements = &self.scratch.list[top..];
    let mut namespace_export = None;
    for &statement in statements {
      let declared = match self.ast.data(statement) {
        NodeData::VariableDeclaration { kind, declare, .. } => {
          // `using` 由 `check_ambient_statement` 报告。
          declare || matches!(kind, VariableKind::Using | VariableKind::AwaitUsing)
        }
        NodeData::FunctionDeclaration { flags, .. } => flags.contains(FunctionFlags::DECLARE),
        NodeData::ClassDeclaration { flags, .. } => flags.contains(ClassFlags::DECLARE),
        NodeData::EnumDeclaration { declare, .. } | NodeData::ModuleDeclaration { declare, .. } => {
          declare
        }
        NodeData::NamespaceExportDeclaration { .. } => {
          namespace_export = namespace_export.or(Some(statement));
          true
        }
        _ => true,
      };
      if !declared {
        return Err(self.error_at(statement, ParseErrorKind::MissingDeclareModifier));
      }
      self.check_ambient_statement(statement, true)?;
    }
    match namespace_export {
      Some(statement) if !top_level_module_indicator(&self.ast, statements) => Err(self.error_at(
        statement,
        ParseErrorKind::GlobalModuleExportOutsideDeclarationFile,
      )),
      _ => Ok(()),
    }
  }

  /// ambient 上下文中 `export =` 与 `export default` 的表达式只能是 EntityNameExpression：标识符，或
  /// 名称是标识符、对象也是 EntityNameExpression 的属性访问（ast/utilities.go `IsEntityNameExpression`）。
  /// 否则 checker.go `checkExportAssignment` 用 `grammarErrorOnNode` 在表达式处报 TS2714。命名空间
  /// 的体中 `checkExportAssignment` 先以普通诊断返回（`isContainedByNamespace`），不检查这一条。
  /// `export default` 后接的函数、class 与接口声明不是表达式，不检查。tsc 的 `a?.b` 也是属性访问，
  /// 这里的 ChainExpression 因此透明。
  fn check_ambient_export_expression(&self, expression: NodeId) -> Result<(), Failed> {
    let mut node = expression;
    loop {
      match self.ast.data(node) {
        NodeData::Identifier { .. }
        | NodeData::FunctionDeclaration { .. }
        | NodeData::ClassDeclaration { .. }
        | NodeData::InterfaceDeclaration { .. } => return Ok(()),
        NodeData::ChainExpression { expression } => node = expression,
        NodeData::StaticMemberExpression {
          object, property, ..
        } if matches!(self.ast.data(property), NodeData::Identifier { .. }) => node = object,
        _ => {
          return Err(self.error_at(expression, ParseErrorKind::AmbientExportExpression));
        }
      }
    }
  }

  /// `declare` 之后的声明（parser.go `parseDeclaration` 中带 `declare` 修饰符、置上
  /// `NodeFlagsAmbient` 的分支），当前 token 是 `declare`，声明从 `start` 开始。不是声明时返回
  /// `None`，由调用方按表达式语句解析。
  ///
  /// 修饰符的位置（checker.go `checkGrammarModifiers` 与 `findFirstIllegalModifier`）：
  /// - 只能用于顶层与模块声明的体中的声明，其他语句列表中报 TS1184；模块声明报 TS1234、TS1235，
  ///   见 [`Self::module_declaration`]。
  /// - ambient 模块声明的体已经是 ambient 上下文，其中的 `declare` 报 TS1038。声明文件的
  ///   顶层也是 ambient 上下文，但 `declare` 合法。
  ///
  /// `decorators` 是 `declare` 之前的装饰器，只能用于 class。
  pub(super) fn declare_declaration(
    &mut self,
    start: u32,
    body_kind: BodyKind,
    decorators: Option<NodeId>,
  ) -> Result<Option<NodeId>, Failed> {
    let Some(target) = self.declare_target()? else {
      return Ok(None);
    };
    if target == DeclareTarget::Unsupported {
      return Err(self.unsupported_statement());
    }
    let top_level = matches!(body_kind, BodyKind::Program | BodyKind::ModuleBlock);
    if !top_level && target != DeclareTarget::Module {
      return Err(self.error(ParseErrorKind::ModifierNotAllowedHere));
    }
    if top_level
      && self
        .state
        .context
        .only(Context::AMBIENT.with(Context::NAMESPACE))
        == Context::AMBIENT.with(Context::NAMESPACE)
    {
      return Err(self.error(ParseErrorKind::DeclareInAmbientContext));
    }
    if target == DeclareTarget::Using {
      return Err(self.error(ParseErrorKind::UsingInAmbientContext));
    }
    self.advance()?;
    if target == DeclareTarget::AsyncFunction {
      return Err(self.error(ParseErrorKind::AsyncInAmbientContext));
    }
    let context = self.state.context.with(Context::AMBIENT);
    self
      .with_context(context, |parser| match target {
        DeclareTarget::Variable(kind) => {
          let declarations = parser.declaration_list(kind, false)?;
          parser.statement_semicolon()?;
          let declaration = parser.finish(
            start,
            NodeData::VariableDeclaration {
              kind,
              declarations,
              declare: true,
            },
          );
          parser.check_ambient_declarations(declaration)?;
          Ok(declaration)
        }
        DeclareTarget::Function => {
          parser.function_declaration(start, FunctionFlags::DECLARE, body_kind, false)
        }
        DeclareTarget::Enum { is_const } => {
          if is_const {
            parser.advance()?;
          }
          parser.enum_declaration(start, is_const, true)
        }
        DeclareTarget::TypeAlias => parser.type_alias_declaration(start, true),
        DeclareTarget::Interface => parser.interface_declaration(start, true),
        DeclareTarget::Module => parser.module_declaration(start, true, body_kind),
        DeclareTarget::Class { is_abstract } => {
          let mut flags = ClassFlags::DECLARE;
          if is_abstract {
            parser.advance()?;
            flags = flags.with(ClassFlags::ABSTRACT);
          }
          parser.modified_class(decorators, ClassModifiers { start, flags }, false)
        }
        DeclareTarget::Using | DeclareTarget::AsyncFunction | DeclareTarget::Unsupported => {
          unreachable!("handled before entering the ambient context")
        }
      })
      .map(Some)
  }

  /// 当前的 `declare` 之后是什么声明（parser.go `scanStartOfDeclaration` 对 `declare` 的分支）：
  /// 下一个 token 须在同一行，再按它判断；不开始声明时返回 `None`。
  fn declare_target(&self) -> Result<Option<DeclareTarget>, Failed> {
    let mut lexer = self.lexer.clone();
    let next = lexer.next().map_err(|error| self.fail(error))?;
    if next.line_break_before {
      return Ok(None);
    }
    let mut after = || lexer.next().map_err(|error| self.fail(error));
    let target = match next.kind {
      TokenKind::Var => DeclareTarget::Variable(VariableKind::Var),
      TokenKind::Const => {
        if after()?.kind == TokenKind::Enum {
          DeclareTarget::Enum { is_const: true }
        } else {
          DeclareTarget::Variable(VariableKind::Const)
        }
      }
      TokenKind::Function => DeclareTarget::Function,
      TokenKind::Enum => DeclareTarget::Enum { is_const: false },
      TokenKind::Class => DeclareTarget::Class { is_abstract: false },
      TokenKind::Import | TokenKind::Export | TokenKind::Default => DeclareTarget::Unsupported,
      TokenKind::Await => {
        let using = after()?;
        let binding = after()?;
        if using.contextual == Contextual::Using
          && !binding.line_break_before
          && matches!(binding.kind, TokenKind::Ident | TokenKind::LBrace)
        {
          DeclareTarget::Using
        } else {
          return Ok(None);
        }
      }
      TokenKind::Ident if !next.contains_escape => {
        let word = self.ast.source_text(next.span);
        match word {
          "let" => DeclareTarget::Variable(VariableKind::Let),
          "type" => DeclareTarget::TypeAlias,
          "using" | "interface" | "namespace" | "module" | "global" | "async" => {
            let following = after()?;
            let same_line = !following.line_break_before;
            let found = match word {
              "using" => {
                same_line && matches!(following.kind, TokenKind::Ident | TokenKind::LBrace)
              }
              "interface" => {
                same_line
                  && matches!(
                    following.kind,
                    TokenKind::Ident | TokenKind::Yield | TokenKind::Await
                  )
              }
              "namespace" | "module" => {
                same_line
                  && matches!(
                    following.kind,
                    TokenKind::Ident | TokenKind::Yield | TokenKind::Await | TokenKind::String
                  )
              }
              "global" => matches!(
                following.kind,
                TokenKind::LBrace | TokenKind::Ident | TokenKind::Export
              ),
              _ => same_line && following.kind == TokenKind::Function,
            };
            if !found {
              return Ok(None);
            }
            match word {
              "using" => DeclareTarget::Using,
              "interface" => DeclareTarget::Interface,
              "async" => DeclareTarget::AsyncFunction,
              _ => DeclareTarget::Module,
            }
          }
          "abstract" => {
            let following = after()?;
            if following.line_break_before {
              return Ok(None);
            }
            match following.kind {
              TokenKind::Class => DeclareTarget::Class { is_abstract: true },
              _ => DeclareTarget::Unsupported,
            }
          }
          // 其余修饰符总是不合法的组合，诊断尚未细分。
          "accessor" | "declare" | "private" | "protected" | "public" | "readonly" | "static"
          | "override" => DeclareTarget::Unsupported,
          _ => return Ok(None),
        }
      }
      _ => return Ok(None),
    };
    Ok(Some(target))
  }

  /// ambient 上下文中的变量声明（可以在 `export` 之后）的各个声明符。在声明结束后检查，不拖慢
  /// 一般声明符的解析：
  /// - 变量名不能是 `eval`、`arguments`：binder.go `bindVariableDeclarationOrBindingElement` 不论
  ///   是否 ambient 都调用 `checkStrictModeEvalOrArguments`（ambient 中名称校验跳过严格规则）；
  /// - `!` 由 grammarchecks.go `checkGrammarVariableDeclaration` 报 TS1255；
  /// - 初始值见 [`Self::check_ambient_initializer`]。
  fn check_ambient_declarations(&self, statement: NodeId) -> Result<(), Failed> {
    let declaration = match self.ast.data(statement) {
      NodeData::ExportNamedDeclaration {
        declaration: Some(declaration),
        ..
      } => declaration,
      _ => statement,
    };
    let NodeData::VariableDeclaration {
      kind, declarations, ..
    } = self.ast.data(declaration)
    else {
      return Ok(());
    };
    for &declarator in self.ast.children(declarations) {
      let NodeData::VariableDeclarator {
        binding,
        initializer,
      } = self.ast.data(declarator)
      else {
        continue;
      };
      let (name, definite) = match self.ast.data(binding) {
        NodeData::AnnotatedBinding { binding, flags, .. } => (binding, flags.is_definite()),
        _ => (binding, false),
      };
      if matches!(self.ast.data(name), NodeData::Identifier { .. })
        && matches!(self.ast.identifier_name(name), "eval" | "arguments")
      {
        return Err(self.error_at(name, ParseErrorKind::RestrictedBindingIdentifier));
      }
      if definite {
        // `!` 紧跟在名称之后，中间只可能有空白与注释。
        let end = self.ast.span(name).end;
        let bang = self.ast.source()[end as usize..]
          .find('!')
          .map_or(end, |offset| end + source_offset(offset));
        return Err(self.fail(ParseError {
          offset: bang,
          kind: ParseErrorKind::InvalidDefiniteAssignment,
        }));
      }
      if let Some(initializer) = initializer {
        // `using` 本身不能在 ambient 中，由 [`Self::check_ambient_statement`] 报告。
        if !matches!(kind, VariableKind::Using | VariableKind::AwaitUsing) {
          self.check_ambient_initializer(kind == VariableKind::Const, binding, initializer)?;
        }
      }
    }
    Ok(())
  }

  /// ambient 上下文中变量声明符或类字段的初始值（checker.go `checkAmbientInitializer`）。没有类型注解的
  /// `const` 与 `readonly` 字段（`constant`）可以用字符串、数字（含 `-1`）、BigInt、布尔与无替换的模板字面量初始化，其余报
  /// TS1254；带类型注解或 `var`、`let` 的初始值报 TS1039。`a.b`、`a['b']` 是否为字面量枚举成员的
  /// 引用取决于类型，报尚未支持。
  pub(super) fn check_ambient_initializer(
    &self,
    constant: bool,
    binding: NodeId,
    initializer: NodeId,
  ) -> Result<(), Failed> {
    let typed = matches!(
      self.ast.data(binding),
      NodeData::AnnotatedBinding { ty: Some(_), .. }
    );
    if !constant || typed {
      return Err(self.error_at(initializer, ParseErrorKind::AmbientInitializer));
    }
    let literal = |id| match self.ast.data(id) {
      NodeData::StringLiteral { .. } | NodeData::NumberLiteral { .. } => true,
      NodeData::TemplateLiteral { expressions, .. } => self.ast.children(expressions).is_empty(),
      _ => false,
    };
    let valid = match self.ast.data(initializer) {
      NodeData::BooleanLiteral { .. } | NodeData::BigIntLiteral { .. } => true,
      NodeData::UnaryExpression {
        argument,
        operator: crate::ast::UnaryOp::Minus,
      } => matches!(
        self.ast.data(argument),
        NodeData::NumberLiteral { .. } | NodeData::BigIntLiteral { .. }
      ),
      NodeData::StaticMemberExpression { .. } => {
        return Err(self.error_at(
          initializer,
          ParseErrorKind::Unsupported(UnsupportedSyntax::AmbientEnumReference),
        ));
      }
      NodeData::ComputedMemberExpression { property, .. } if literal(property) => {
        return Err(self.error_at(
          initializer,
          ParseErrorKind::Unsupported(UnsupportedSyntax::AmbientEnumReference),
        ));
      }
      _ => literal(initializer),
    };
    if valid {
      Ok(())
    } else {
      Err(self.error_at(initializer, ParseErrorKind::AmbientConstInitializer))
    }
  }
}
