//! Module 的 export 声明（ES2026 §16.2.3）。
//!
//! 与 import 声明一样只在顶层的语句列表中解析（见 `statement_list_item` 的分派）。ExportedNames
//! 不重复与 ExportedBindings 都已声明两条早期错误（§16.2.1.1）依赖整个模块的声明，在退出顶层时由
//! [`Declarations::exit_module_scope`](crate::parser::scope::Declarations::exit_module_scope)
//! 检查；这里只做不依赖作用域的检查。TypeScript 按 tsc parser.go 的 `parseExportDeclaration`、
//! `parseExportAssignment` 与 `parseDeclarationWorker` 解析同样的形状，TS 专有的形式报尚未支持。

use super::BodyKind;
use crate::ast::source_offset;
use crate::ast::{FunctionFlags, ModuleKeyword, NodeData, NodeId, NodeRange, VariableKind};
use crate::parser::identifier::{Contextual, validate_name};
use crate::parser::{
  ContextualKeyword, Failed, Language, NameRole, ParseError, ParseErrorKind, Parser, SourceType,
  TokenKind, UnsupportedSyntax,
};

/// TypeScript 中 `export` 之后开始 TS 专有声明的上下文关键字（parser.go 的
/// `parseDeclarationWorker`）：`export type`、`export declare`、`export namespace`、
/// `export module`、`export abstract class`、`export global`，以及 `export as namespace`。
const TS_EXPORT_WORDS: [&str; 7] = [
  "type",
  "declare",
  "namespace",
  "module",
  "abstract",
  "global",
  "as",
];

impl<const CHECK: bool> Parser<'_, '_, CHECK> {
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
    if self.options.language == Language::JavaScript
      && self.options.source_type == SourceType::Script
    {
      return Err(self.error(ParseErrorKind::ModuleDeclarationOutsideModule));
    }
    self.advance()?;
    self.state.scope_rules = true;
    self.note_export();
    if let Some(decorators) = decorators {
      self.check_decorated_export(decorators)?;
    }
    match self.state.current_token.kind {
      TokenKind::Star => self.export_all(start),
      TokenKind::LBrace => self.export_named(start),
      TokenKind::Default => self.export_default(start, decorators),
      _ => {
        let declaration = self.exported_declaration(decorators)?;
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
          },
        ))
      }
    }
  }

  /// `export * from source` 与 `export * as name from source`，当前 token 是 `*`。
  fn export_all(&mut self, start: u32) -> Result<NodeId, Failed> {
    self.advance()?;
    let exported = if self.at_contextual(Contextual::As) {
      self.advance()?;
      Some(self.module_export_name()?)
    } else {
      None
    };
    self.expect_keyword(ContextualKeyword::From)?;
    // TypeScript 的 parser.go `parseModuleSpecifier` 接受任意表达式，非字符串由 checker 报错
    // （compiler/exportDeclarationInInternalModule.ts 中的 `export * from Aaa;`），尚未支持。
    if self.is_ts() && self.state.current_token.kind == TokenKind::Ident {
      return Err(self.unsupported(UnsupportedSyntax::TypeScriptModuleSyntax));
    }
    let source = self.module_specifier()?;
    let attributes = self.with_clause(true)?;
    self.statement_semicolon()?;
    Ok(self.finish(
      start,
      NodeData::ExportAllDeclaration {
        exported,
        source,
        attributes,
      },
    ))
  }

  /// `export { ExportsList? ,? }`，后接可选的 `from source with …`，当前 token 是 `{`。
  fn export_named(&mut self, start: u32) -> Result<NodeId, Failed> {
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
    let specifiers = self.flush_list(top);
    let (source, attributes) = if self.at_unescaped_word(ContextualKeyword::From.as_str()) {
      self.advance()?;
      let source = self.module_specifier()?;
      (Some(source), self.with_clause(true)?)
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
      },
    ))
  }

  /// ExportSpecifier：`ModuleExportName` 或 `ModuleExportName as ModuleExportName`。两侧都按
  /// IdentifierName 解析；本地名是否合法要等看到有没有 `from` 才知道，见
  /// [`Self::check_local_exports`]。
  fn export_specifier(&mut self) -> Result<NodeId, Failed> {
    let start = self.state.current_token.span.start;
    if self.is_ts() && self.at_unescaped_word("type") {
      self.reject_ts_type_specifier()?;
    }
    let local = self.module_export_name()?;
    let exported = if self.at_contextual(Contextual::As) {
      self.advance()?;
      self.module_export_name()?
    } else {
      local
    };
    Ok(self.finish(start, NodeData::ExportSpecifier { local, exported }))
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
  /// 前瞻限制）。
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
        let decorators = self.decorators_before_class()?;
        self.default_export_class(Some(decorators))?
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
        // `export default interface …` 与 `export default abstract class …`。
        if self.is_ts() && self.at_ts_default_declaration()? {
          return Err(self.unsupported(UnsupportedSyntax::TypeScriptModuleSyntax));
        }
        let expression = self.assignment_expression()?;
        self.statement_semicolon()?;
        expression
      }
    };
    Ok(self.finish(start, NodeData::ExportDefaultDeclaration { declaration }))
  }

  /// TypeScript：`export default` 之后是 `interface Name` 或 `abstract class`（同一行）。
  fn at_ts_default_declaration(&self) -> Result<bool, Failed> {
    if self.at_interface_declaration()? {
      return Ok(true);
    }
    if !self.at_unescaped_word("abstract") {
      return Ok(false);
    }
    let next = self.peek_token()?;
    Ok(next.kind == TokenKind::Class && !next.line_break_before)
  }

  /// `export` 之后的 VariableStatement 或 Declaration（ES2026 §16.2.3），名称按 Module 顶层的
  /// 规则声明：`var` 是 var 名，其余是词法名。TypeScript 中还有接口声明。
  fn exported_declaration(&mut self, decorators: Option<NodeId>) -> Result<NodeId, Failed> {
    let token = self.state.current_token;
    match token.kind {
      TokenKind::Var => self.variable_declaration(VariableKind::Var),
      TokenKind::Const if self.is_ts() && self.peek_token()?.kind == TokenKind::Enum => {
        self.advance()?;
        self.enum_declaration(token.span.start, true, false)
      }
      TokenKind::Enum if self.is_ts() => self.enum_declaration(token.span.start, false, false),
      TokenKind::Const => self.variable_declaration(VariableKind::Const),
      TokenKind::Function => self.function_declaration(
        token.span.start,
        FunctionFlags::NONE,
        BodyKind::Program,
        false,
      ),
      TokenKind::Class => self.class_declaration(decorators),
      TokenKind::At => {
        let decorators = self.decorators_before_class()?;
        self.class_declaration(Some(decorators))
      }
      TokenKind::Ident => {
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
          && let Some(declaration) = self.exported_ts_declaration()?
        {
          return Ok(declaration);
        }
        if self.is_ts()
          && TS_EXPORT_WORDS
            .iter()
            .any(|word| self.at_unescaped_word(word))
        {
          return Err(self.unsupported(UnsupportedSyntax::TypeScriptModuleSyntax));
        }
        Err(self.unexpected_after_export())
      }
      // `export = …`、`export import a = …`。
      TokenKind::Equal | TokenKind::Import if self.is_ts() => {
        Err(self.unsupported(UnsupportedSyntax::TypeScriptModuleSyntax))
      }
      _ => Err(self.unexpected_after_export()),
    }
  }

  /// `export` 不能修饰以字符串命名的模块与 `global`（tsc grammarchecks.go `checkGrammarModifiers`，
  /// TS2668），诊断位于 `export`（`start`）。
  fn check_exported_ts_declaration(&self, start: u32, declaration: NodeId) -> Result<(), Failed> {
    if let NodeData::ModuleDeclaration { name, keyword, .. } = self.ast.data(declaration)
      && (keyword == ModuleKeyword::Global
        || matches!(self.ast.data(name), NodeData::StringLiteral { .. }))
    {
      return Err(self.fail(ParseError {
        offset: start,
        kind: ParseErrorKind::ExportOnAmbientModule,
      }));
    }
    Ok(())
  }

  /// TypeScript 中 `export` 之后的 `namespace`、`module`、`global` 与 `declare` 声明。
  #[inline(never)]
  fn exported_ts_declaration(&mut self) -> Result<Option<NodeId>, Failed> {
    let start = self.state.current_token.span.start;
    if self.at_module_declaration()? {
      return self.ts_declaration(BodyKind::Program);
    }
    if self.at_unescaped_word("declare") {
      return self.declare_declaration(start, BodyKind::Program);
    }
    Ok(None)
  }

  /// `export` 或 `export default` 之后的装饰器，其后必须是 class 声明。TypeScript 的
  /// `abstract class`、`declare class` 尚未支持。
  fn decorators_before_class(&mut self) -> Result<NodeId, Failed> {
    let decorators = self.decorators()?;
    if self.state.current_token.kind == TokenKind::Class {
      return Ok(decorators);
    }
    Err(if self.at_ts_class_modifier() {
      self.unsupported(UnsupportedSyntax::TypeScriptModuleSyntax)
    } else {
      self.decorator_not_allowed(decorators)
    })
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
      // TypeScript 的 `abstract class`、`declare class` 由后面报尚未支持。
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
