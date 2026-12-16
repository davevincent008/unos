//! Module 的 import 声明（ES2026 §16.2.2）。
//!
//! 只在顶层的语句列表中解析，见 `statement_list_item` 的分派；其他位置的 `import` 声明由
//! [`Parser::module_declaration_not_at_top_level`] 报错。TypeScript 按 tsc parser.go 的
//! `parseImportDeclarationOrImportEqualsDeclaration` 解析同样的形状，TS 专有的 `import type`、
//! `import x = …` 与 phase import 报尚未支持。

use crate::ast::{NodeData, NodeId, StringRef};
use crate::parser::identifier::Contextual;
use crate::parser::names::first_duplicate_name;
use crate::parser::{
  Context, ContextualKeyword, Failed, Language, NameRole, ParseError, ParseErrorKind, Parser,
  Proposals, SourceType, TokenKind, UnsupportedSyntax, is_name_token,
};

impl<const CHECK: bool> Parser<'_, '_, CHECK> {
  /// ES2026 §16.2.2 ImportDeclaration，当前 token 是 `import`，之后不是 `(` 或 `.`。
  ///
  /// - `import ModuleSpecifier WithClause? ;`
  /// - `import ImportClause FromClause WithClause? ;`，ImportClause 是默认导入、`* as ns`、
  ///   `{ … }`，或默认导入后接 `,` 与后两者之一。
  ///
  /// 导入的绑定是 Module 顶层的词法名（§16.2.1.1 LexicallyDeclaredNames 含 ImportDeclaration 的
  /// BoundNames），因此一条声明中的重名（§16.2.2.1）与和其他声明的冲突都由声明名表报告。
  pub(super) fn import_declaration(&mut self) -> Result<NodeId, Failed> {
    let start = self.state.current_token.span.start;
    if self.options.language == Language::JavaScript
      && self.options.source_type == SourceType::Script
    {
      return Err(self.error(ParseErrorKind::ModuleDeclarationOutsideModule));
    }
    self.advance()?;
    self.state.scope_rules = true;
    let top = self.scratch.list.len();
    if self.state.current_token.kind != TokenKind::String {
      // ImportedBinding 是 `BindingIdentifier[~Yield, +Await]`：TypeScript Script 的顶层没有
      // `[Await]`，在这里补上（tsc 在模块中按 await 上下文重新解析，`import await from` 报错）。
      let context = self.state.context.with(Context::AWAIT);
      self.with_context(context, Self::import_clause)?;
      self.expect_keyword(ContextualKeyword::From)?;
    }
    let specifiers = self.flush_list(top);
    let source = self.module_specifier()?;
    let attributes = self.with_clause(false)?;
    self.statement_semicolon()?;
    Ok(self.finish(
      start,
      NodeData::ImportDeclaration {
        specifiers,
        source,
        attributes,
      },
    ))
  }

  /// ImportClause，把各项压入 `scratch.list`。当前 token 是 `import` 之后的第一个 token。
  fn import_clause(&mut self) -> Result<(), Failed> {
    if is_name_token(self.state.current_token.kind) {
      if self.is_ts() {
        self.reject_ts_import_head()?;
      } else if self.options.proposals != Proposals::NONE {
        self.reject_import_phase()?;
      }
      let start = self.state.current_token.span.start;
      let local = self.imported_binding()?;
      let specifier = self.finish(start, NodeData::ImportDefaultSpecifier { local });
      self.scratch.list.push(specifier);
      if self.state.current_token.kind != TokenKind::Comma {
        return Ok(());
      }
      self.advance()?;
    }
    match self.state.current_token.kind {
      TokenKind::Star => {
        let start = self.state.current_token.span.start;
        self.advance()?;
        self.expect_keyword(ContextualKeyword::As)?;
        let local = self.imported_binding()?;
        let specifier = self.finish(start, NodeData::ImportNamespaceSpecifier { local });
        self.scratch.list.push(specifier);
        Ok(())
      }
      TokenKind::LBrace => self.named_imports(),
      found => Err(self.error(ParseErrorKind::UnexpectedToken {
        expected: TokenKind::LBrace,
        found,
      })),
    }
  }

  /// TypeScript：`import` 之后的名称开始 TS 专有的形式时报尚未支持（parser.go 的
  /// `parseImportDeclarationOrImportEqualsDeclaration`）：
  ///
  /// - 名称后是 `=`：`import x = …`。
  /// - `type` 之后不是 `,`、`from` 时是 `import type …`；`import type from 'm'` 是名为 `type` 的
  ///   默认导入，但 `from` 之后再是 `from` 或 `=` 时仍是 type-only（`import type from from 'm'`）。
  /// - phase import，见 [`Self::reject_import_phase`]。
  ///
  /// 其余名称照常作默认导入，之后不是 `,` 或 `from` 时由调用方报错。
  fn reject_ts_import_head(&self) -> Result<(), Failed> {
    self.reject_import_phase()?;
    let mut lexer = self.lexer.clone();
    let next = lexer.next().map_err(|error| self.fail(error))?;
    let is_from = |token: crate::parser::Token| {
      token.kind == TokenKind::Ident
        && !token.contains_escape
        && self.ast.source_text(token.span) == "from"
    };
    let ts_only = if next.kind == TokenKind::Equal {
      true
    } else if next.kind == TokenKind::Comma {
      false
    } else if self.at_unescaped_word("type") {
      !is_from(next) || {
        let after = lexer.next().map_err(|error| self.fail(error))?;
        is_from(after) || after.kind == TokenKind::Equal
      }
    } else {
      false
    };
    if ts_only {
      return Err(self.unsupported(UnsupportedSyntax::TypeScriptModuleSyntax));
    }
    Ok(())
  }

  /// phase import 声明 `import defer * as ns from …`、`import source x from …` 尚未支持
  /// （[`Proposals::IMPORT_DEFER`]、[`Proposals::SOURCE_PHASE_IMPORTS`]）。当前 token 是 `import`
  /// 之后的名称。
  ///
  /// 按 tsc parser.go 的 `currentImportPhaseModifier` 与 `shouldParseImportPhaseModifier`：未转义的
  /// `defer`、`source` 之后不是 `,`、`=`，也不是后接字符串的 `from` 时是 phase 修饰符；
  /// `import defer from 'm'` 仍是名为 `defer` 的默认导入。JavaScript 关闭对应提案时它们都是
  /// 普通的默认导入名，之后由调用方按 ES2026 报错。
  fn reject_import_phase(&self) -> Result<(), Failed> {
    let proposal = if self.at_unescaped_word("defer") {
      Proposals::IMPORT_DEFER
    } else if self.at_unescaped_word("source") {
      Proposals::SOURCE_PHASE_IMPORTS
    } else {
      return Ok(());
    };
    if !self.allows(proposal) {
      return Ok(());
    }
    let mut lexer = self.lexer.clone();
    let next = lexer.next().map_err(|error| self.fail(error))?;
    let phase = match next.kind {
      TokenKind::Comma | TokenKind::Equal => false,
      TokenKind::Ident if !next.contains_escape && self.ast.source_text(next.span) == "from" => {
        lexer.next().map_err(|error| self.fail(error))?.kind != TokenKind::String
      }
      _ => true,
    };
    if phase {
      return Err(self.unsupported(UnsupportedSyntax::ImportPhase));
    }
    Ok(())
  }

  /// `{ ImportsList? ,? }`（ES2026 §16.2.2 NamedImports），各项压入 `scratch.list`。
  fn named_imports(&mut self) -> Result<(), Failed> {
    self.expect(TokenKind::LBrace)?;
    while self.state.current_token.kind != TokenKind::RBrace {
      let specifier = self.import_specifier()?;
      self.scratch.list.push(specifier);
      if self.state.current_token.kind != TokenKind::Comma {
        break;
      }
      self.advance()?;
    }
    self.expect(TokenKind::RBrace)?;
    Ok(())
  }

  /// ImportSpecifier：`ImportedBinding`，或 `ModuleExportName as ImportedBinding`。没有 `as` 时
  /// 名称必须是合法的绑定名（`import { if } from 'm'` 是语法错误），StringLiteral 必须带 `as`。
  fn import_specifier(&mut self) -> Result<NodeId, Failed> {
    let token = self.state.current_token;
    let start = token.span.start;
    if self.is_ts() && self.at_unescaped_word("type") {
      self.reject_ts_type_specifier()?;
    }
    let (imported, local) = if token.kind == TokenKind::String {
      let imported = self.module_export_name()?;
      self.expect_keyword(ContextualKeyword::As)?;
      (imported, self.imported_binding()?)
    } else if is_name_token(token.kind) && self.peek_token()?.contextual == Contextual::As {
      let imported = self.identifier(NameRole::IdentifierName)?;
      self.advance()?;
      (imported, self.imported_binding()?)
    } else {
      let local = self.imported_binding()?;
      (local, local)
    };
    Ok(self.finish(start, NodeData::ImportSpecifier { imported, local }))
  }

  /// TypeScript：以 `type` 开头的 import 或 export 说明符是内联 `type` 修饰符时报尚未支持。按 tsc
  /// parser.go `parseImportOrExportSpecifier` 的前瞻：
  ///
  /// - `{ type }`、`{ type as x }`、`{ type as as }`：名为 `type`（或以 `type` 为导入名）的普通说明符；
  /// - `{ type x }`、`{ type as }`、`{ type as as x }`：type-only 说明符。
  pub(super) fn reject_ts_type_specifier(&self) -> Result<(), Failed> {
    let can_be_name =
      |token: crate::parser::Token| is_name_token(token.kind) || token.kind == TokenKind::String;
    let mut lexer = self.lexer.clone();
    let next = lexer.next().map_err(|error| self.fail(error))?;
    let type_only = if next.contextual == Contextual::As {
      let second = lexer.next().map_err(|error| self.fail(error))?;
      if second.contextual == Contextual::As {
        can_be_name(lexer.next().map_err(|error| self.fail(error))?)
      } else {
        !can_be_name(second)
      }
    } else {
      can_be_name(next)
    };
    if type_only {
      return Err(self.unsupported(UnsupportedSyntax::TypeScriptModuleSyntax));
    }
    Ok(())
  }

  /// ImportedBinding：Module 顶层的词法名。
  fn imported_binding(&mut self) -> Result<NodeId, Failed> {
    let local = self.identifier(NameRole::Binding)?;
    self.declare(local, true);
    Ok(local)
  }

  /// ModuleExportName（ES2026 §16.2.3）：按 IdentifierName 解析的名称，或 StringLiteral。
  ///
  /// JavaScript 中 StringLiteral 的值必须是良构的 Unicode（§16.2.1.1），见
  /// [`ParseErrorKind::IllFormedModuleExportName`]。
  pub(super) fn module_export_name(&mut self) -> Result<NodeId, Failed> {
    let name = self.name_or_string()?;
    if let NodeData::StringLiteral {
      text: StringRef::Wtf8 { .. },
    } = self.ast.data(name)
      && !self.is_ts()
    {
      return Err(self.fail(ParseError {
        offset: self.ast.span(name).start,
        kind: ParseErrorKind::IllFormedModuleExportName,
      }));
    }
    Ok(name)
  }

  /// 按 IdentifierName 解析的名称或 StringLiteral：AttributeKey（ES2026 §16.2.2），以及
  /// [`Self::module_export_name`] 的语法部分。
  fn name_or_string(&mut self) -> Result<NodeId, Failed> {
    match self.state.current_token.kind {
      TokenKind::String => self.string_literal(),
      _ => self.identifier(NameRole::IdentifierName),
    }
  }

  /// ModuleSpecifier：StringLiteral（ES2026 §16.2.2）。
  pub(super) fn module_specifier(&mut self) -> Result<NodeId, Failed> {
    match self.state.current_token.kind {
      TokenKind::String => self.string_literal(),
      found => Err(self.error(ParseErrorKind::UnexpectedToken {
        expected: TokenKind::String,
        found,
      })),
    }
  }

  /// 可选的 `with { WithEntries? ,? }`（ES2026 §16.2.2 WithClause），返回 WithClause 节点。
  ///
  /// JavaScript 中同一个 WithClause 的键不能重复（§16.2.2.1），按 StringValue 比较；tsc 没有相应的
  /// 语法诊断，TypeScript 模式接受。`export … from` 之后，tsc 的 `parseExportDeclaration` 只在
  /// `with` 与前面同一行时解析 WithClause（`after_line_break_ends`），否则自动插入分号，`with`
  /// 开始下一条语句；import 声明没有这条限制。`assert { … }` 不属于 ES2026，tsc 报 TS2880，两种模式
  /// 都在 `assert` 处按缺少分号报错。
  pub(super) fn with_clause(
    &mut self,
    after_line_break_ends: bool,
  ) -> Result<Option<NodeId>, Failed> {
    let token = self.state.current_token;
    if token.kind != TokenKind::With
      || (after_line_break_ends && token.line_break_before && self.is_ts())
    {
      return Ok(None);
    }
    self.advance()?;
    self.expect(TokenKind::LBrace)?;
    let top = self.scratch.list.len();
    while self.state.current_token.kind != TokenKind::RBrace {
      let start = self.state.current_token.span.start;
      let key = self.name_or_string()?;
      self.expect(TokenKind::Colon)?;
      let value = self.module_specifier()?;
      let attribute = self.finish(start, NodeData::ImportAttribute { key, value });
      self.scratch.list.push(attribute);
      if self.state.current_token.kind != TokenKind::Comma {
        break;
      }
      self.advance()?;
    }
    self.expect(TokenKind::RBrace)?;
    if !self.is_ts() {
      self.check_duplicate_attribute_keys(top)?;
    }
    let attributes = self.flush_list(top);
    Ok(Some(self.finish(
      token.span.start,
      NodeData::WithClause { attributes },
    )))
  }

  /// `scratch.list[top..]` 中的 ImportAttribute 有重复的键时报错，位置是后出现的键。
  fn check_duplicate_attribute_keys(&mut self, top: usize) -> Result<(), Failed> {
    let ast = &self.ast;
    let key = |attribute: NodeId| match ast.data(attribute) {
      NodeData::ImportAttribute { key, .. } => key,
      other => unreachable!("expected an import attribute, got {other:?}"),
    };
    let duplicate =
      first_duplicate_name(&self.scratch.list[top..], &mut self.scratch.names, |id| {
        ast.name_or_string_bytes(key(id))
      });
    match duplicate {
      Some(attribute) => Err(self.duplicate_import_attribute(key(attribute))),
      None => Ok(()),
    }
  }

  #[cold]
  fn duplicate_import_attribute(&self, key: NodeId) -> Failed {
    self.fail(ParseError {
      offset: self.ast.span(key).start,
      kind: ParseErrorKind::DuplicateImportAttribute,
    })
  }

  /// 当前 token 是不含转义的上下文关键字 `keyword` 时消费它，否则报
  /// [`ParseErrorKind::ExpectedKeyword`]。
  pub(super) fn expect_keyword(&mut self, keyword: ContextualKeyword) -> Result<(), Failed> {
    if !self.at_unescaped_word(keyword.as_str()) {
      return Err(self.error(ParseErrorKind::ExpectedKeyword {
        keyword,
        found: self.state.current_token.kind,
      }));
    }
    self.advance()
  }

  /// 顶层语句列表中的 `import`：import 声明，或以 `import(…)`、`import.meta` 开始的表达式语句。
  ///
  /// 不内联：前瞻与两条分支并入 `statement_list` 后，其中每条语句的解析 Ir 都受影响（Callgrind
  /// 实测已有场景的 `statement_list` 多出约 21M）。
  #[inline(never)]
  pub(super) fn top_level_import(&mut self) -> Result<NodeId, Failed> {
    if self.at_import_expression()? {
      self.statement(super::StatementPosition::ListItem(super::BodyKind::Program))
    } else {
      self.import_declaration()
    }
  }

  /// 当前的 `import` 是否开始 ImportCall 或 ImportMeta（之后是 `(` 或 `.`），而不是 import 声明。
  pub(super) fn at_import_expression(&self) -> Result<bool, Failed> {
    Ok(matches!(
      self.peek_token()?.kind,
      TokenKind::LParen | TokenKind::Dot
    ))
  }

  /// 顶层之外的 `import` 或 `export` 声明。
  #[cold]
  pub(super) fn module_declaration_not_at_top_level(&self) -> Failed {
    self.error(ParseErrorKind::ModuleDeclarationNotAtTopLevel)
  }
}
