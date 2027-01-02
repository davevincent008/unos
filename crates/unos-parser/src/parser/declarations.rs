//! TypeScript 的声明语句：类型别名、枚举、模块声明（`namespace`、`module`、`global`）与
//! `declare` 修饰的 ambient 声明。
//!
//! 规则依据 TypeScript main（核对时为 `b7dbe4cb`）`tsc/internal/parser/parser.go` 的
//! `parseDeclarationWorker` 与它调用的各函数，以及 `tsc/internal/checker` 中对这些声明的语法检查
//! （`checkGrammarModifiers`、`checkGrammarModuleElementContext`、
//! `checkGrammarStatementInAmbientContext`、`checkAmbientInitializer`）。这些声明都以上下文关键字
//! 开始，只在 TypeScript 模式中由 [`Parser::ts_declaration`] 识别，JavaScript 的热路径不经过这里。

use super::class::{ClassForm, ClassModifiers};
use super::recovery::{ItemList, Settled};
use super::type_parameters::TypeParameterOwner;
use super::{
  Context, Failed, NameRole, ParseError, ParseErrorKind, Parser, Token, TokenKind, is_name_token,
};
use crate::ast::{
  ClassFlags, FunctionFlags, KeywordTypeKind, ModuleKeyword, NodeData, NodeId, VariableKind,
  source_offset,
};
use crate::parser::identifier::{Contextual, decoded_name_is};
use crate::parser::script_await::top_level_module_indicator;
use crate::parser::statement::declaration::starts_using_binding;
use crate::parser::statement::{BodyKind, StatementPosition};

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
  /// 与其他修饰符、import 或 export 组合，总是非法，由 [`Parser::unusual_modifiers`] 报错。
  Invalid,
}

impl DeclareTarget {
  /// tsc 是否在声明结束时恢复 `statementHasAwaitIdentifier`（parser.go
  /// `parseClassDeclarationOrExpression` 的 ambient 分支、`parseEnumDeclaration`、
  /// `parseModuleOrNamespaceDeclaration`、`parseAmbientExternalModuleDeclaration`）：其中作名称的
  /// `await` 不会使 `reparseTopLevelAwait` 重新解析这条语句。
  const fn restores_await_name(self) -> bool {
    matches!(self, Self::Enum { .. } | Self::Module | Self::Class { .. })
  }
}

/// `name` 是否为 tsc 的上下文关键字：scanner.go `textToKeyword` 中 lexer 仍产出 [`TokenKind::Ident`]
/// 的全部词。只用于 tsc 要求 `KindIdentifier` 的冷路径，因此不并入 lexer 的 `reserved_words!`。
fn is_tsc_contextual_keyword(name: &str) -> bool {
  matches!(
    name,
    "abstract"
      | "accessor"
      | "any"
      | "as"
      | "assert"
      | "asserts"
      | "async"
      | "bigint"
      | "boolean"
      | "constructor"
      | "declare"
      | "defer"
      | "from"
      | "get"
      | "global"
      | "implements"
      | "infer"
      | "interface"
      | "intrinsic"
      | "is"
      | "keyof"
      | "let"
      | "module"
      | "namespace"
      | "never"
      | "number"
      | "object"
      | "of"
      | "out"
      | "override"
      | "package"
      | "private"
      | "protected"
      | "public"
      | "readonly"
      | "require"
      | "satisfies"
      | "set"
      | "source"
      | "static"
      | "string"
      | "symbol"
      | "type"
      | "undefined"
      | "unique"
      | "unknown"
      | "using"
  )
}

impl<const CHECK: bool, const TOKENS: bool> Parser<'_, '_, CHECK, TOKENS> {
  /// `global` 之后的 `next` 是否使它开始模块声明（parser.go `scanStartOfDeclaration`）：`{`、
  /// `export` 或 `KindIdentifier`，不论是否换行。上下文关键字不是 `KindIdentifier`，所以
  /// `global as T` 是表达式，`global` 换行 `type T = 1` 是两条语句。
  pub(super) fn follows_global(&self, next: Token) -> bool {
    matches!(next.kind, TokenKind::LBrace | TokenKind::Export)
      || self
        .identifier_word(next)
        .is_some_and(|word| !is_tsc_contextual_keyword(&word))
  }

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
      return self.escaped_ts_declaration(clause, body_kind);
    }
    let start = token.span.start;
    match self.ast.source_text(token.span) {
      "type" if clause && self.identifier_follows_on_same_line()? => self
        .misplaced_declaration(StatementPosition::Body)
        .map(Some),
      "type" if self.identifier_follows_on_same_line()? => {
        self.type_alias_declaration(start, false).map(Some)
      }
      "namespace" | "module" | "global" if self.at_module_declaration()? => {
        self.module_declaration(start, false, body_kind).map(Some)
      }
      "declare" => self.declare_declaration(start, start, body_kind, None, false),
      "abstract" if clause && self.at_abstract_class()? => self
        .misplaced_declaration(StatementPosition::Body)
        .map(Some),
      "abstract" if self.at_abstract_class()? => self
        .abstract_class_declaration(start, None, ClassForm::Declaration)
        .map(Some),
      "readonly" | "accessor" if !clause => self.check_modifier_word_statement().map(|()| None),
      _ => Ok(None),
    }
  }

  /// 以含转义的标识符开始的语句，返回值同 [`Self::ts_declaration`]。
  ///
  /// scanner.go `GetIdentifierToken` 按解码后的拼写分类，转义的上下文关键字与未转义的一样参与
  /// `isStartOfStatement`、`isStartOfDeclaration`；按声明解析时 `nextToken` 越过它并报 TS1260。
  /// `global` 由 `parseIdentifier` 作为名称解析，不经过这项检查。其余的词（`abstract`、`declare` 等）
  /// 之后开始声明时，按表达式语句解析也会报错，见 `scan_declaration_start`。
  #[cold]
  fn escaped_ts_declaration(
    &mut self,
    clause: bool,
    body_kind: BodyKind,
  ) -> Result<Option<NodeId>, Failed> {
    let token = self.state.current_token;
    let raw = self.ast.source_text(token.span);
    let is = |word| decoded_name_is(raw, word);
    if is("global") {
      return if self.at_module_declaration()? {
        self
          .module_declaration(token.span.start, false, body_kind)
          .map(Some)
      } else {
        Ok(None)
      };
    }
    if is("readonly") || is("accessor") {
      if !clause {
        self.check_modifier_word_statement()?;
      }
      return Ok(None);
    }
    let declaration = if is("type") || is("namespace") || is("module") {
      self.identifier_follows_on_same_line()?
    } else if is("using") {
      let next = self.peek_token()?;
      starts_using_binding(next.kind) && !next.line_break_before
    } else {
      false
    };
    if declaration {
      return Err(self.error(ParseErrorKind::EscapedKeyword));
    }
    Ok(None)
  }

  /// 语句列表中以 `readonly`、`accessor` 开头的语句。之后同一行是名称或关键字，又不开始声明时，
  /// parser.go `isStartOfStatement` 认为它不能开始语句，报 TS1128。这里只需检查 `in`、`instanceof`、
  /// `as`、`satisfies`：它们能延续表达式，其余的名称与关键字按表达式语句解析时已经报错。子句与标签的
  /// 体由 `parseStatement` 直接解析，没有这项限制。
  #[cold]
  fn check_modifier_word_statement(&self) -> Result<(), Failed> {
    let next = self.peek_token()?;
    let operator = matches!(next.kind, TokenKind::In | TokenKind::Instanceof)
      || matches!(next.contextual, Contextual::As | Contextual::Satisfies);
    if operator && !next.line_break_before {
      return self.report_here(ParseErrorKind::InvalidModifier);
    }
    Ok(())
  }

  /// 当前 token 是否开始 [`Self::ts_declaration`] 处理的声明，只前瞻。`declare` 之后非法的组合
  /// 不算，仍由 [`Self::declare_declaration`] 报告。
  pub(super) fn at_ts_declaration(&self) -> Result<bool, Failed> {
    Ok(
      self.at_type_alias_declaration()?
        || self.at_module_declaration()?
        || self.at_abstract_class()?
        || (self.at_unescaped_word("declare")
          && !matches!(self.declare_target()?, None | Some(DeclareTarget::Invalid))),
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
    form: ClassForm,
  ) -> Result<NodeId, Failed> {
    self.advance()?;
    let modifiers = ClassModifiers {
      start,
      flags: ClassFlags::ABSTRACT,
    };
    self.modified_class(decorators, modifiers, form)
  }

  /// 装饰器 `decorators` 之后带修饰符的 class 声明：`abstract class`、`declare class` 与
  /// `declare abstract class`。不是时返回 `None`。
  pub(super) fn decorated_modified_class(
    &mut self,
    decorators: NodeId,
    body_kind: BodyKind,
    exported: bool,
  ) -> Result<Option<NodeId>, Failed> {
    let start = self.ast.span(decorators).start;
    if self.at_abstract_class()? {
      return self
        .abstract_class_declaration(start, Some(decorators), ClassForm::Declaration)
        .map(Some);
    }
    if self.is_ts()
      && self.at_unescaped_word("declare")
      && matches!(self.declare_target()?, Some(DeclareTarget::Class { .. }))
    {
      return self.declare_declaration(start, start, body_kind, Some(decorators), exported);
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
  /// - `intrinsic` 之后不是 `.` 时是关键字类型，否则按类型解析（`nextIsNotDot`）。含转义时仍是关键字，报
  ///   TS1260。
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
      self.report_here(ParseErrorKind::LineBreakNotPermitted)?;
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
      // 字符串等字面量也会带转义标记，它们不是标识符。
      if token.kind == TokenKind::Ident
        && token.contains_escape
        && decoded_name_is(self.ast.source_text(token.span), "intrinsic")
        && self.peek_token()?.kind != TokenKind::Dot
      {
        self.report_here(ParseErrorKind::EscapedKeyword)?;
      }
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
  /// - 名称按 `parseIdentifier` 解析（[`NameRole::TypeBinding`]：严格模式的保留词由 binder 的
  ///   `checkContextualIdentifier` 拒绝，`eval`、`arguments` 可以）。`await` 见
  ///   [`Self::container_name`]。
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
    let name = self.container_name()?;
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
      let recovering = parser.recovering();
      while parser.state.current_token.kind != TokenKind::RBrace {
        let start = parser.state.current_token.span.start;
        if recovering {
          if parser.starts_next_declaration(start) {
            break;
          }
          parser.begin_item();
        }
        let member = parser.enum_member();
        let member = if recovering {
          match parser.settle(member, ItemList::EnumMembers)? {
            Settled::Item(member) => member,
            Settled::Dropped => continue,
            Settled::Unclosed => break,
          }
        } else {
          member.map_err(|failed| parser.member_failed(start, failed))?
        };
        parser.scratch.list.push(member);
        match parser.state.current_token.kind {
          TokenKind::Comma => parser.advance_past_separator()?,
          TokenKind::RBrace => break,
          _ => parser
            .missing_enum_separator()
            .map_err(|failed| parser.member_failed(start, failed))?,
        }
        debug_assert!(recovering || !parser.starts_next_declaration(start));
      }
      parser.close_brace()?;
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

  /// 枚举成员之后没有 `,`。带恢复时报告后继续下一个成员，写成 `;` 的当作 `,`。
  #[cold]
  fn missing_enum_separator(&mut self) -> Result<(), Failed> {
    self.report_here(ParseErrorKind::EnumMemberSeparator)?;
    if self.state.current_token.kind == TokenKind::Semi {
      self.advance_past_separator()?;
    }
    Ok(())
  }

  /// 枚举成员（parser.go `parseEnumMember`）：`parsePropertyName` 与可选的初始值。私有名称由 checker.go
  /// `checkEnumMember` 报普通诊断 TS18024，这里接受；它不是类成员，不参与私有名称的解析。
  fn enum_member(&mut self) -> Result<NodeId, Failed> {
    let start = self.state.current_token.span.start;
    let (name, computed) = if self.state.current_token.kind == TokenKind::PrivateName {
      let name = self.private_identifier()?;
      self.check_private_constructor(name)?;
      (name, false)
    } else {
      self.property_key()?
    };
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

  /// 当前的 `namespace`、`module`（未转义）或 `global` 是否开始模块声明（parser.go
  /// `scanStartOfDeclaration`）：
  ///
  /// - `namespace`、`module` 之后同一行是标识符或字符串（`nextTokenIsIdentifierOrStringLiteralOnSameLine`）；
  /// - `global` 见 [`Self::follows_global`]；它可以含转义，见 [`Self::escaped_ts_declaration`]。
  pub(super) fn at_module_declaration(&self) -> Result<bool, Failed> {
    let token = self.state.current_token;
    if token.kind != TokenKind::Ident {
      return Ok(false);
    }
    if token.contains_escape {
      return self.at_escaped_global_declaration();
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
      "global" => Ok(self.follows_global(self.peek_token()?)),
      _ => Ok(false),
    }
  }

  /// 当前含转义的标识符是否为开始模块声明的 `global`。
  #[cold]
  fn at_escaped_global_declaration(&self) -> Result<bool, Failed> {
    if !decoded_name_is(
      self.ast.source_text(self.state.current_token.span),
      "global",
    ) {
      return Ok(false);
    }
    Ok(self.follows_global(self.peek_token()?))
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
  fn module_declaration(
    &mut self,
    start: u32,
    declare: bool,
    body_kind: BodyKind,
  ) -> Result<NodeId, Failed> {
    if !matches!(body_kind, BodyKind::Program | BodyKind::ModuleBlock) {
      self.report(ParseError {
        offset: start,
        kind: ParseErrorKind::NamespaceNotAtTopLevel,
      })?;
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
        self.report_at(name, ParseErrorKind::QuotedModuleName)?;
      }
      let attributes = if self.state.current_token.kind == TokenKind::With {
        Some(self.module_attributes()?)
      } else {
        None
      };
      // 只有模块增强不受限制，文件结束时才能判定
      let error = self.module_name_error(name, attributes.is_some());
      self.state.suspicious_module_name |= error.is_some();
      return self.ambient_module_rest(start, name, attributes, keyword, declare);
    }
    let top = self.scratch.list.len();
    let name = self.container_name()?;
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
      parser.close_brace()?;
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
      } => self.report_at(statement, ParseErrorKind::UsingInAmbientContext),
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
      _ => self.report_at(statement, ParseErrorKind::StatementInAmbientContext),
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
        self.report_at(statement, ParseErrorKind::MissingDeclareModifier)?;
      }
      self.check_ambient_statement(statement, true)?;
    }
    match namespace_export {
      Some(statement)
        if !top_level_module_indicator(&self.ast, statements) && !self.dropped_module_item() =>
      {
        self.report_at(
          statement,
          ParseErrorKind::GlobalModuleExportOutsideDeclarationFile,
        )
      }
      _ => Ok(()),
    }
  }

  /// `expression` 是否是 EntityNameExpression：标识符，或名称是标识符、对象也是 EntityNameExpression
  /// 的属性访问（ast/utilities.go `IsEntityNameExpression`）。tsc 的 `a?.b` 也是属性访问，这里的
  /// ChainExpression 因此透明。
  fn is_entity_name_expression(&self, expression: NodeId) -> bool {
    let mut node = expression;
    loop {
      match self.ast.data(node) {
        NodeData::Identifier { .. } => return true,
        NodeData::ChainExpression { expression } => node = expression,
        NodeData::StaticMemberExpression {
          object, property, ..
        } if matches!(self.ast.data(property), NodeData::Identifier { .. }) => node = object,
        _ => return false,
      }
    }
  }

  /// ambient 上下文中 `export =` 与 `export default` 的表达式只能是 EntityNameExpression，否则
  /// checker.go `checkExportAssignment` 用 `grammarErrorOnNode` 在表达式处报 TS2714。命名空间的体中
  /// `checkExportAssignment` 先以普通诊断返回（`isContainedByNamespace`），不检查这一条。
  /// `export default` 后接的函数、class 与接口声明不是表达式，不检查。
  fn check_ambient_export_expression(&self, expression: NodeId) -> Result<(), Failed> {
    let declaration = matches!(
      self.ast.data(expression),
      NodeData::FunctionDeclaration { .. }
        | NodeData::ClassDeclaration { .. }
        | NodeData::InterfaceDeclaration { .. }
    );
    if declaration || self.is_entity_name_expression(expression) {
      Ok(())
    } else {
      self.report_at(expression, ParseErrorKind::AmbientExportExpression)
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
  ///
  /// `statement_start` 是语句开头，`export declare …` 中是 `export`。其他修饰符、import 或 export 与
  /// `declare` 的组合交给 [`Self::unusual_modifiers`]：tsc 按表达式语句解析时返回 `None`。
  pub(super) fn declare_declaration(
    &mut self,
    start: u32,
    statement_start: u32,
    body_kind: BodyKind,
    decorators: Option<NodeId>,
    exported: bool,
  ) -> Result<Option<NodeId>, Failed> {
    let Some(target) = self.declare_target()? else {
      return Ok(None);
    };
    if target == DeclareTarget::Invalid {
      return match self.unusual_modifiers(statement_start, body_kind) {
        Some(failed) => Err(failed),
        None => Ok(None),
      };
    }
    let top_level = matches!(body_kind, BodyKind::Program | BodyKind::ModuleBlock);
    if !top_level && target != DeclareTarget::Module {
      self.report_here(ParseErrorKind::ModifierNotAllowedHere)?;
    }
    if top_level
      && self
        .state
        .context
        .only(Context::AMBIENT.with(Context::NAMESPACE))
        == Context::AMBIENT.with(Context::NAMESPACE)
    {
      self.report_here(ParseErrorKind::DeclareInAmbientContext)?;
    }
    if target == DeclareTarget::Using {
      return Err(self.error(ParseErrorKind::UsingInAmbientContext));
    }
    self.advance()?;
    if target == DeclareTarget::AsyncFunction {
      self.report_here(ParseErrorKind::AsyncInAmbientContext)?;
    }
    let await_names = (self.state.await_names, self.state.module_await_name);
    let context = self.declare_context(target, exported);
    let declaration = self.with_context(context, |parser| match target {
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
      DeclareTarget::Function | DeclareTarget::AsyncFunction => {
        let mut flags = FunctionFlags::DECLARE;
        if target == DeclareTarget::AsyncFunction {
          parser.advance()?;
          flags = flags.with(FunctionFlags::ASYNC);
        }
        parser.function_declaration(start, flags, body_kind, false)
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
        parser.modified_class(
          decorators,
          ClassModifiers { start, flags },
          ClassForm::Declaration,
        )
      }
      DeclareTarget::Using | DeclareTarget::Invalid => {
        unreachable!("handled before entering the ambient context")
      }
    })?;
    if target.restores_await_name() {
      (self.state.await_names, self.state.module_await_name) = await_names;
    }
    Ok(Some(declaration))
  }

  /// `declare` 之后的声明 `target` 的上下文，`exported` 表示带 `export` 修饰符。
  ///
  /// [`Context::AWAIT`] 按 tsc 最终采用的那次解析决定。模块顶层的语句先在 `[~Await]` 中解析，其中有
  /// 作名称的 `await` 时才在 await 上下文中重新解析；class、枚举与命名空间结束时恢复
  /// `statementHasAwaitIdentifier`，所以整条声明都在 `[~Await]` 中。例外是顶层的
  /// `export declare class`：`parseClassDeclarationOrExpression` 在类型参数之后总是进入 await 上下文。
  fn declare_context(&self, target: DeclareTarget, exported: bool) -> Context {
    let context = self.state.context.with(Context::AMBIENT);
    if !target.restores_await_name() {
      return context;
    }
    let is_class = matches!(target, DeclareTarget::Class { .. });
    if is_class && exported && !context.contains(Context::NAMESPACE) {
      context.with(Context::AWAIT)
    } else {
      context.without(Context::AWAIT)
    }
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
      TokenKind::Import | TokenKind::Export | TokenKind::Default => DeclareTarget::Invalid,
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
              "global" => self.follows_global(following),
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
              _ => DeclareTarget::Invalid,
            }
          }
          "accessor" | "declare" | "private" | "protected" | "public" | "readonly" | "static"
          | "override" => DeclareTarget::Invalid,
          _ => return Ok(None),
        }
      }
      // `global` 作为名称解析，可以含转义；其余转义的关键字由 `scan_declaration_start` 报错。
      TokenKind::Ident if decoded_name_is(self.ast.source_text(next.span), "global") => {
        if !self.follows_global(after()?) {
          return Ok(None);
        }
        DeclareTarget::Module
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
        self.report_at(name, ParseErrorKind::RestrictedBindingIdentifier)?;
      }
      if definite {
        // `!` 紧跟在名称之后，中间只可能有空白与注释。
        let end = self.ast.span(name).end;
        let bang = self.ast.source()[end as usize..]
          .find('!')
          .map_or(end, |offset| end + source_offset(offset));
        self.report(ParseError {
          offset: bang,
          kind: ParseErrorKind::InvalidDefiniteAssignment,
        })?;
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
  /// TS1254；带类型注解或 `var`、`let` 的初始值报 TS1039。
  ///
  /// `isInitializerSimpleLiteralEnumReference` 还允许字面量枚举成员的引用：属性访问，或 EntityName 以
  /// 字符串、数字字面量作下标。tsc 再看它的类型是不是枚举，单文件无法判定，形状符合就接受。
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
      return self.report_at(initializer, ParseErrorKind::AmbientInitializer);
    }
    // `isInitializerStringOrNumberLiteralExpression`
    let literal = |id| match self.ast.data(id) {
      NodeData::StringLiteral { .. } | NodeData::NumberLiteral { .. } => true,
      NodeData::TemplateLiteral { expressions, .. } => self.ast.children(expressions).is_empty(),
      NodeData::UnaryExpression {
        argument,
        operator: crate::ast::UnaryOp::Minus,
      } => matches!(self.ast.data(argument), NodeData::NumberLiteral { .. }),
      _ => false,
    };
    // tsc 的 `E?.A` 也是属性访问，ChainExpression 透明。
    let target = match self.ast.data(initializer) {
      NodeData::ChainExpression { expression } => expression,
      _ => initializer,
    };
    let valid = match self.ast.data(target) {
      NodeData::BooleanLiteral { .. }
      | NodeData::BigIntLiteral { .. }
      | NodeData::StaticMemberExpression { .. } => true,
      NodeData::UnaryExpression {
        argument,
        operator: crate::ast::UnaryOp::Minus,
      } if matches!(self.ast.data(argument), NodeData::BigIntLiteral { .. }) => true,
      NodeData::ComputedMemberExpression {
        object, property, ..
      } => literal(property) && self.is_entity_name_expression(object),
      _ => literal(initializer),
    };
    if valid {
      Ok(())
    } else {
      self.report_at(initializer, ParseErrorKind::AmbientConstInitializer)
    }
  }
}
