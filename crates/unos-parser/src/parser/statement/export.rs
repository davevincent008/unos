//! Module 的 export 声明（ES2026 §16.2.3）。
//!
//! 与 import 声明一样只在顶层的语句列表中解析（见 `statement_list_item` 的分派）。ExportedNames
//! 不重复与 ExportedBindings 都已声明两条早期错误（§16.2.1.1）依赖整个模块的声明，在退出顶层时由
//! [`Declarations::exit_module_scope`](crate::parser::scope::Declarations::exit_module_scope)
//! 检查；这里只做不依赖作用域的检查。TypeScript 按 tsc parser.go 的 `parseExportDeclaration`、
//! `parseExportAssignment` 与 `parseDeclarationWorker` 解析同样的形状，另有 `export type`、内联
//! `type` 修饰符、`export =` 与 `export import a = b`。

use super::BodyKind;
use crate::ast::source_offset;
use crate::ast::{FunctionFlags, ModuleKeyword, NodeData, NodeId, NodeRange, VariableKind};
use crate::parser::class::ClassForm;
use crate::parser::identifier::{Contextual, validate_name};
use crate::parser::{
  Context, ContextualKeyword, Failed, NameRole, ParseError, ParseErrorKind, Parser, SourceType,
  TokenKind,
};

/// TypeScript 中 `export` 之后开始 TS 专有声明的上下文关键字（parser.go 的
/// `parseDeclarationWorker`）：`export type`、`export declare`、`export namespace`、
/// `export module`、`export abstract class` 与 `export global`。
const TS_EXPORT_WORDS: [&str; 6] = [
  "type",
  "declare",
  "namespace",
  "module",
  "abstract",
  "global",
];

impl<const CHECK: bool, const TOKENS: bool> Parser<'_, '_, CHECK, TOKENS> {
  /// ES2026 §16.2.3 ExportDeclaration，当前 token 是 `export`：
  ///
  /// - `export * from …`、`export * as name from …`，后接可选的 WithClause；
  /// - `export { … } from …`（可带 WithClause）与 `export { … };`；
  /// - `export` 后接 VariableStatement 或 Declaration；
  /// - `export default` 后接函数声明、class 声明或 AssignmentExpression。
  ///
  /// `decorators` 是 `export` 之前的装饰器（提案 decorators），属于导出的 class 声明；导出声明从首个
  /// 装饰器开始。
  pub(super) fn export_declaration(
    &mut self,
    decorators: Option<NodeId>,
  ) -> Result<NodeId, Failed> {
    let start = match decorators {
      Some(decorators) => self.ast.span(decorators).start,
      None => self.state.current_token.span.start,
    };
    if !self.is_ts() && self.options.source_type == SourceType::Script {
      return Err(self.error(ParseErrorKind::ModuleDeclarationOutsideModule));
    }
    self.advance()?;
    self.state.facts.scope_rules = true;
    self.note_export();
    if let Some(decorators) = decorators {
      self.check_decorated_export(decorators)?;
    }
    // `export type { … }` 与 `export type * …` 与普通形式共用一处调用：`export_all`、`export_named`
    // 多一个调用方就不再内联。
    let type_only = self.state.current_token.kind == TokenKind::Ident
      && self.is_ts()
      && self.at_export_type_list()?;
    if type_only {
      self.advance()?;
    }
    match self.state.current_token.kind {
      TokenKind::Star => self.export_all(start, type_only),
      TokenKind::LBrace => self.export_named(start, type_only),
      TokenKind::Default => self.export_default(start, decorators),
      TokenKind::Equal if self.is_ts() => self.export_assignment(start),
      // parser.go `parseDeclarationWorker` 把 `export as` 交给 `parseNamespaceExportDeclaration`；
      // binder.go 的 `bindNamespaceExportDeclaration` 只允许它出现在作为模块的声明文件的顶层；是否为
      // 模块要到文件结束才知道，见 `Parser::check_declaration_file`。
      TokenKind::Ident if self.is_ts() && self.at_unescaped_word("as") => {
        if self.is_declaration_file() && !self.state.context.contains(Context::NAMESPACE) {
          return self.namespace_export(start);
        }
        Err(self.fail(ParseError {
          offset: start,
          kind: ParseErrorKind::GlobalModuleExportOutsideDeclarationFile,
        }))
      }
      _ => {
        let declaration = self.exported_declaration(decorators, start)?;
        if self.is_ts() {
          self.check_exported_ts_declaration(start, declaration)?;
        }
        let specifiers = self.flush_list(self.scratch.list.len());
        Ok(self.finish(
          start,
          NodeData::ExportNamedDeclaration {
            declaration: Some(declaration),
            specifiers,
            source: None,
            attributes: None,
            type_only: false,
          },
        ))
      }
    }
  }

  /// TypeScript：当前 token 是不是 `export type { … }` 或 `export type * …` 的 `type`（parser.go
  /// `nextTokenCanFollowExportModifier` 之后不是 `{`、`*` 时，`type` 开始类型别名）。
  fn at_export_type_list(&self) -> Result<bool, Failed> {
    Ok(
      self.at_unescaped_word("type")
        && matches!(self.peek_token()?.kind, TokenKind::LBrace | TokenKind::Star),
    )
  }

  /// TypeScript 的 `export = expression;`（parser.go `parseExportAssignment`），当前 token 是 `=`。
  /// 与 `export default` 的表达式形式相同，按 AssignmentExpression 解析。namespace 中的 TS1063 与
  /// 取决于 `module` 选项的 TS1203 都是普通诊断或取决于选项，接受。
  fn export_assignment(&mut self, start: u32) -> Result<NodeId, Failed> {
    self.advance()?;
    let expression = self.exported_expression()?;
    self.statement_semicolon()?;
    Ok(self.finish(start, NodeData::ExportAssignment { expression }))
  }

  /// `export default` 或 `export =` 的表达式。parser.go `parseExportAssignment` 总在 await 上下文中
  /// 解析它，声明文件、命名空间与由语法判定为模块的文件中也是，所以 `export default await;` 缺少
  /// 操作数。ECMAScript 中只能出现在 Module 顶层，本来就在 `[+Await]` 中（ES2026 §16.2.3）。
  fn exported_expression(&mut self) -> Result<NodeId, Failed> {
    let context = self.state.context.with(Context::AWAIT);
    self.with_context(context, Self::assignment_expression)
  }

  /// 声明文件顶层的 `export as namespace name;`（parser.go `parseNamespaceExportDeclaration`），当前
  /// token 是 `as`。
  #[cold]
  fn namespace_export(&mut self, start: u32) -> Result<NodeId, Failed> {
    self.advance()?;
    self.expect_keyword(ContextualKeyword::Namespace)?;
    let name = self.identifier(NameRole::Binding)?;
    self.statement_semicolon()?;
    Ok(self.finish(start, NodeData::NamespaceExportDeclaration { name }))
  }

  /// `export * from source` 与 `export * as name from source`，当前 token 是 `*`。`type_only` 表示
  /// TypeScript 的 `export type * …`。
  fn export_all(&mut self, start: u32, type_only: bool) -> Result<NodeId, Failed> {
    self.advance()?;
    let exported = if self.at_contextual(Contextual::As) {
      self.advance()?;
      Some(self.module_export_name()?)
    } else {
      None
    };
    self.expect_keyword(ContextualKeyword::From)?;
    let source = self.module_specifier()?;
    let attributes = self.with_clause(true, type_only)?;
    self.statement_semicolon()?;
    Ok(self.finish(
      start,
      NodeData::ExportAllDeclaration {
        exported,
        source,
        attributes,
        type_only,
      },
    ))
  }

  /// `export { ExportsList? ,? }`，后接可选的 `from source with …`，当前 token 是 `{`。`type_only`
  /// 表示 TypeScript 的 `export type { … }`，其中的说明符不能再带 `type`（TS2207）。
  fn export_named(&mut self, start: u32, type_only: bool) -> Result<NodeId, Failed> {
    self.advance()?;
    let top = self.scratch.list.len();
    while self.state.current_token.kind != TokenKind::RBrace {
      let specifier = self.export_specifier()?;
      self.scratch.list.push(specifier);
      if self.state.current_token.kind != TokenKind::Comma {
        break;
      }
      self.advance()?;
    }
    self.expect(TokenKind::RBrace)?;
    if type_only {
      self.check_type_only_list(top)?;
    }
    let specifiers = self.flush_list(top);
    let (source, attributes) = if self.at_unescaped_word(ContextualKeyword::From.as_str()) {
      self.advance()?;
      let source = self.module_specifier()?;
      (Some(source), self.with_clause(true, type_only)?)
    } else {
      self.check_local_exports(specifiers)?;
      (None, None)
    };
    self.statement_semicolon()?;
    Ok(self.finish(
      start,
      NodeData::ExportNamedDeclaration {
        declaration: None,
        specifiers,
        source,
        attributes,
        type_only,
      },
    ))
  }

  /// ExportSpecifier：`ModuleExportName` 或 `ModuleExportName as ModuleExportName`。两侧都按
  /// IdentifierName 解析；本地名是否合法要等看到有没有 `from` 才知道，见
  /// [`Self::check_local_exports`]。TypeScript 中可以带内联 `type` 修饰符（见
  /// [`Self::type_modifier`]）。
  fn export_specifier(&mut self) -> Result<NodeId, Failed> {
    let start = self.state.current_token.span.start;
    let type_only = self.at_type_word() && self.type_modifier()?;
    let local = self.module_export_name()?;
    let exported = if self.at_contextual(Contextual::As) {
      self.advance()?;
      self.module_export_name()?
    } else {
      local
    };
    Ok(self.finish(
      start,
      NodeData::ExportSpecifier {
        local,
        exported,
        type_only,
      },
    ))
  }

  /// 没有 `from` 的 `export { … }`：本地名是 ReferencedBindings，按 IdentifierReference 处理
  /// （ES2026 §16.2.3.1）。
  ///
  /// - 不能是 StringLiteral（两种模式；tsc 的 `checkModuleExportName` 报 TS1003）。
  /// - JavaScript：不能是 ReservedWord，也不能是严格模式保留的 `implements`、`interface`、`let`、
  ///   `package`、`private`、`protected`、`public`、`static`；Module 中 `await` 也是保留字。
  ///   tsc 只由 checker 报找不到名称的普通诊断，TypeScript 模式接受。
  fn check_local_exports(&self, specifiers: NodeRange) -> Result<(), Failed> {
    for &specifier in self.ast.children(specifiers) {
      let NodeData::ExportSpecifier { local, .. } = self.ast.data(specifier) else {
        unreachable!("export lists hold export specifiers")
      };
      let offset = self.ast.span(local).start as usize;
      let kind = match self.ast.data(local) {
        NodeData::StringLiteral { .. } => ParseErrorKind::StringLocalExport,
        NodeData::Identifier { text } if !self.is_ts() => {
          match validate_name(self.ast.text(text), NameRole::Reference, self.state.context) {
            Ok(()) => continue,
            Err(kind) => kind,
          }
        }
        _ => continue,
      };
      return Err(self.fail(ParseError {
        offset: source_offset(offset),
        kind,
      }));
    }
    Ok(())
  }

  /// `export default …`，当前 token 是 `default`。`function`、`async function`（同一行）与
  /// `class` 开始可以省略名称的声明，其余是以分号结束的 AssignmentExpression（ES2026 §16.2.3 的
  /// 前瞻限制）。命名空间中的限制见 [`Self::check_namespace_default_export`]。
  fn export_default(&mut self, start: u32, decorators: Option<NodeId>) -> Result<NodeId, Failed> {
    self.advance()?;
    let token = self.state.current_token;
    let declaration = match token.kind {
      TokenKind::Function => self.function_declaration(
        token.span.start,
        FunctionFlags::NONE,
        BodyKind::Program,
        true,
      )?,
      TokenKind::Class => self.default_export_class(decorators)?,
      TokenKind::At => {
        let decorators = self.decorators()?;
        if self.at_abstract_class()? {
          let start = self.ast.span(decorators).start;
          self.abstract_class_declaration(start, Some(decorators), ClassForm::DefaultExport)?
        } else if self.state.current_token.kind == TokenKind::Class {
          self.default_export_class(Some(decorators))?
        } else {
          return Err(self.decorator_not_allowed(decorators));
        }
      }
      TokenKind::Ident if self.at_async_function()? => {
        self.advance()?;
        self.function_declaration(
          token.span.start,
          FunctionFlags::ASYNC,
          BodyKind::Program,
          true,
        )?
      }
      _ => {
        // tsc 的 `parseExportAssignment` 之前由 `parseDeclarationWorker` 处理
        // `export default abstract class …` 与 `export default interface …`。
        if self.at_abstract_class()? {
          let class_start = decorators.map_or(token.span.start, |id| self.ast.span(id).start);
          let class =
            self.abstract_class_declaration(class_start, decorators, ClassForm::DefaultExport)?;
          return Ok(self.finish(
            start,
            NodeData::ExportDefaultDeclaration { declaration: class },
          ));
        }
        if self.is_ts() && self.at_contextual(Contextual::Interface) {
          return self.export_default_interface(start, decorators);
        }
        let expression = self.exported_expression()?;
        self.statement_semicolon()?;
        expression
      }
    };
    Ok(self.finish(start, NodeData::ExportDefaultDeclaration { declaration }))
  }

  /// `export default interface I {}`，当前 token 是 `interface`（parser.go `parseDeclarationWorker`）。
  /// `export default` 之后的 `interface` 总是开始声明，与名称之间可以换行
  /// （`nextTokenCanFollowDefaultKeyword`）；接口没有可省略名称的形式。装饰器不能修饰接口（grammarchecks.go `checkGrammarModifiers` 的
  /// TS1206）。单独成函数：并入 [`Self::export_default`] 会让内联后的 [`Self::export_declaration`]
  /// 在每条 export 声明上多出约 9 条指令。
  #[inline(never)]
  fn export_default_interface(
    &mut self,
    start: u32,
    decorators: Option<NodeId>,
  ) -> Result<NodeId, Failed> {
    if let Some(decorators) = decorators {
      return Err(self.decorator_not_allowed(decorators));
    }
    let declaration = self.interface_declaration(self.state.current_token.span.start, false)?;
    Ok(self.finish(start, NodeData::ExportDefaultDeclaration { declaration }))
  }

  /// 模块声明的体中的 `export default`，`statement` 是解析出的 export 声明，`default` 是 `default` 的
  /// 位置。带 `default` 修饰符的声明只能在以字符串命名的模块与 `global` 的体中，命名空间中由
  /// grammarchecks.go `checkGrammarModifiers` 在 `default` 处报 TS1319（容器是 ModuleDeclaration
  /// 而 `IsAmbientModule` 为假）。`export default 表达式` 在命名空间中的 TS1319 来自 checker.go
  /// `checkExportAssignment`（`isContainedByNamespace` 之后的 `c.error`），不是语法诊断，接受。
  ///
  /// 声明解析完再检查：声明中的解析错误因此先于 TS1319 报告，与 tsc 一致（checker 的语法诊断只在文件
  /// 没有解析错误时出现）。
  #[cold]
  pub(in crate::parser) fn check_namespace_default_export(
    &self,
    statement: NodeId,
    default: u32,
  ) -> Result<(), Failed> {
    if self.state.context.contains(Context::AMBIENT_MODULE) {
      return Ok(());
    }
    let NodeData::ExportDefaultDeclaration { declaration } = self.ast.data(statement) else {
      return Ok(());
    };
    if matches!(
      self.ast.data(declaration),
      NodeData::FunctionDeclaration { .. }
        | NodeData::ClassDeclaration { .. }
        | NodeData::InterfaceDeclaration { .. }
    ) {
      return Err(self.fail(ParseError {
        offset: default,
        kind: ParseErrorKind::DefaultExportInNamespace,
      }));
    }
    Ok(())
  }

  /// `export` 之后的 VariableStatement 或 Declaration（ES2026 §16.2.3），名称按 Module 顶层的
  /// 规则声明：`var` 是 var 名，其余是词法名。TypeScript 中还有接口声明。
  ///
  /// `start` 是 `export`（或其前的装饰器）的位置。
  fn exported_declaration(
    &mut self,
    decorators: Option<NodeId>,
    start: u32,
  ) -> Result<NodeId, Failed> {
    let token = self.state.current_token;
    match token.kind {
      TokenKind::Var => self.variable_declaration(VariableKind::Var),
      TokenKind::Const if self.is_ts() && self.peek_token()?.kind == TokenKind::Enum => {
        self.advance()?;
        self.enum_declaration(token.span.start, true, false, false)
      }
      TokenKind::Enum if self.is_ts() => {
        self.enum_declaration(token.span.start, false, false, false)
      }
      TokenKind::Const => self.variable_declaration(VariableKind::Const),
      TokenKind::Function => self.function_declaration(
        token.span.start,
        FunctionFlags::NONE,
        BodyKind::Program,
        false,
      ),
      TokenKind::Class => self.exported_class(decorators),
      TokenKind::At => {
        let decorators = self.decorators()?;
        self.exported_decorated_class(decorators)
      }
      TokenKind::Ident => {
        if let Some(decorators) = decorators {
          return self.exported_decorated_class(decorators);
        }
        if self.at_let_declaration()? {
          return self.variable_declaration(VariableKind::Let);
        }
        if self.at_async_function()? {
          self.advance()?;
          return self.function_declaration(
            token.span.start,
            FunctionFlags::ASYNC,
            BodyKind::Program,
            false,
          );
        }
        if self.at_interface_declaration()? {
          return self.interface_declaration(token.span.start, false);
        }
        if self.is_ts() && self.at_type_alias_declaration()? {
          return self.type_alias_declaration(token.span.start, false);
        }
        if self.is_ts()
          && let Some(declaration) = self.exported_ts_declaration(start)?
        {
          return Ok(declaration);
        }
        if self.is_ts()
          && TS_EXPORT_WORDS
            .iter()
            .any(|word| self.at_unescaped_word(word))
        {
          // tsc 按声明解析时报告修饰符的诊断；按表达式语句解析时 `export` 不能开始表达式（TS1128）。
          return Err(match self.unusual_modifiers(start, BodyKind::Program) {
            Some(failed) => failed,
            None => self.unexpected_after_export(),
          });
        }
        Err(self.unexpected_after_export())
      }
      // `export import a = …`；其余 import 声明由 [`Self::check_exported_ts_declaration`] 报错。
      TokenKind::Import if self.is_ts() => self.import_declaration(),
      _ => Err(self.unexpected_after_export()),
    }
  }

  /// 诊断都位于 `export`（`start`）：
  ///
  /// - `export` 不能修饰以字符串命名的模块与 `global`（tsc binder.go `bindModuleDeclaration`，
  ///   TS2668）；
  /// - `export` 只能修饰 `import x = …`，不能修饰 import 声明（tsc checker.go `checkImportDeclaration`，
  ///   TS1191）。
  fn check_exported_ts_declaration(&self, start: u32, declaration: NodeId) -> Result<(), Failed> {
    let kind = match self.ast.data(declaration) {
      NodeData::ModuleDeclaration { name, keyword, .. }
        if keyword == ModuleKeyword::Global
          || matches!(self.ast.data(name), NodeData::StringLiteral { .. }) =>
      {
        ParseErrorKind::ExportOnAmbientModule
      }
      NodeData::ImportDeclaration { .. } => ParseErrorKind::ImportDeclarationWithModifiers,
      _ => return Ok(()),
    };
    Err(self.fail(ParseError {
      offset: start,
      kind,
    }))
  }

  /// TypeScript 中 `export` 之后的 `namespace`、`module`、`global`、`abstract class` 与 `declare` 声明。
  #[inline(never)]
  fn exported_ts_declaration(&mut self, export_start: u32) -> Result<Option<NodeId>, Failed> {
    let start = self.state.current_token.span.start;
    if self.at_module_declaration()? {
      return self.ts_declaration(Some(BodyKind::Program));
    }
    if self.at_abstract_class()? {
      return self
        .abstract_class_declaration(start, None, ClassForm::Exported)
        .map(Some);
    }
    if self.at_unescaped_word("declare") {
      return self.declare_declaration(start, export_start, BodyKind::Program, None);
    }
    Ok(None)
  }

  /// `export` 之前或之后的装饰器 `decorators` 所修饰的声明，必须是 class，TypeScript 中可以带
  /// `abstract`、`declare`。
  fn exported_decorated_class(&mut self, decorators: NodeId) -> Result<NodeId, Failed> {
    if self.state.current_token.kind == TokenKind::Class {
      return self.exported_class(Some(decorators));
    }
    if self.at_abstract_class()? {
      let start = self.ast.span(decorators).start;
      return self.abstract_class_declaration(start, Some(decorators), ClassForm::Exported);
    }
    match self.decorated_modified_class(decorators, BodyKind::Program)? {
      Some(class) => Ok(class),
      None => Err(self.decorator_not_allowed(decorators)),
    }
  }

  /// 检查 `export` 之前的装饰器 `decorators`，当前 token 在 `export` 之后（提案 decorators 中
  /// ExportDeclaration 的早期错误）：导出的必须是 class 声明，而且 `export` 或 `export default`
  /// 之后不能再有装饰器。
  fn check_decorated_export(&mut self, decorators: NodeId) -> Result<(), Failed> {
    let mut token = self.state.current_token;
    if token.kind == TokenKind::Default {
      token = self.peek_token()?;
    }
    match token.kind {
      TokenKind::Class => Ok(()),
      TokenKind::At => Err(self.fail(ParseError {
        offset: token.span.start,
        kind: ParseErrorKind::DecoratorsAroundExport,
      })),
      // TypeScript 的 `abstract class`、`declare class`，其他声明由后面报错。
      TokenKind::Ident
        if self.is_ts() && matches!(self.ast.source_text(token.span), "abstract" | "declare") =>
      {
        Ok(())
      }
      _ => Err(self.decorator_not_allowed(decorators)),
    }
  }

  /// `export` 之后不能开始导出的 token。
  #[cold]
  fn unexpected_after_export(&self) -> Failed {
    self.error(ParseErrorKind::UnexpectedToken {
      expected: TokenKind::LBrace,
      found: self.state.current_token.kind,
    })
  }
}
