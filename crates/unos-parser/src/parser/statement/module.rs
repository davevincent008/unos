//! Module 的 import 声明（ES2026 §16.2.2）。
//!
//! 只在顶层的语句列表中解析，见 `statement_list_item` 的分派；其他位置的 `import` 声明由
//! [`Parser::module_declaration_not_at_top_level`] 报错。TypeScript 按 tsc parser.go 的
//! `parseImportDeclarationOrImportEqualsDeclaration` 解析同样的形状，另有 TS 专有的 `import type`、
//! 内联 `type` 修饰符与 `import x = …`。phase import（提案 source-phase-imports、import-defer）两种
//! 语言共用。

use crate::ast::{ImportPhase, NodeData, NodeId, NodeRange, StringRef};
use crate::parser::identifier::{Contextual, decoded_name_is};
use crate::parser::names::first_duplicate_name;
use crate::parser::types::EntityName;
use crate::parser::{
  Context, ContextualKeyword, Failed, NameRole, ParseError, ParseErrorKind, Parser, Proposals,
  SourceType, TokenKind, is_name_token,
};

/// [`Parser::import_clause`] 的结果。
enum ImportHead {
  /// ImportClause 已压入 `scratch.list`，之后是 FromClause。
  Clause(ImportPhase),
  /// TypeScript 的 `import x = …`，整条声明已解析完。
  Equals(NodeId),
}

impl<const CHECK: bool, const TOKENS: bool> Parser<'_, '_, CHECK, TOKENS> {
  /// ES2026 §16.2.2 ImportDeclaration，当前 token 是 `import`，之后不是 `(` 或 `.`。
  ///
  /// - `import ModuleSpecifier WithClause? ;`
  /// - `import ImportClause FromClause WithClause? ;`，ImportClause 是默认导入、`* as ns`、
  ///   `{ … }`，或默认导入后接 `,` 与后两者之一。
  /// - 提案：`import source ImportedBinding FromClause WithClause? ;`（tc39/ecma262 PR #3492）与
  ///   `import defer NameSpaceImport FromClause WithClause? ;`（proposal-defer-import-eval）。
  ///
  /// 导入的绑定是 Module 顶层的词法名（§16.2.1.1 LexicallyDeclaredNames 含 ImportDeclaration 的
  /// BoundNames），因此一条声明中的重名（§16.2.2.1）与和其他声明的冲突都由声明名表报告。
  pub(super) fn import_declaration(&mut self) -> Result<NodeId, Failed> {
    let start = self.state.current_token.span.start;
    if !self.is_ts() && self.options.source_type == SourceType::Script {
      return Err(self.error(ParseErrorKind::ModuleDeclarationOutsideModule));
    }
    self.advance()?;
    self.state.facts.scope_rules = true;
    let top = self.scratch.list.len();
    let mut phase = ImportPhase::Evaluation;
    if self.state.current_token.kind != TokenKind::String {
      // ImportedBinding 是 `BindingIdentifier[~Yield, +Await]`：TypeScript Script 的顶层没有
      // `[Await]`，在这里补上（tsc 在模块中按 await 上下文重新解析，`import await from` 报错）。
      // `import x = …` 中的名称不在 await 上下文中，见 `Parser::import_alias_name`。
      let context = self.state.context.with(Context::AWAIT);
      match self.with_context(context, |parser| parser.import_clause(start))? {
        ImportHead::Clause(clause_phase) => phase = clause_phase,
        ImportHead::Equals(declaration) => return Ok(declaration),
      }
      self.expect_keyword(ContextualKeyword::From)?;
    }
    let specifiers = self.flush_list(top);
    let source = self.module_specifier()?;
    let attributes = self.with_clause(false, phase == ImportPhase::Type)?;
    self.statement_semicolon()?;
    Ok(self.finish(
      start,
      NodeData::ImportDeclaration {
        phase,
        specifiers,
        source,
        attributes,
      },
    ))
  }

  /// ImportClause，连同之前可能有的阶段修饰符，把各项压入 `scratch.list`。当前 token 是 `import`
  /// 之后的第一个 token，`start` 是 `import` 的位置。
  ///
  /// `source` 之后只能是一个 ImportedBinding，`defer` 之后只能是 NameSpaceImport。tsc 先按普通的
  /// ImportClause 解析，再由 grammarchecks.go 的 `checkGrammarImportClause` 报告其他形式。
  ///
  /// TypeScript 按 parser.go 的 `parseImportDeclarationOrImportEqualsDeclaration` 另外识别：
  ///
  /// - `import type …`（见 [`Self::at_type_only_import`]）：不能同时有默认导入与具名绑定（TS1363），
  ///   具名导入不能再带 `type`（TS2206）；
  /// - 名称之后是 `=`：`import x = …` 与 `import type x = …`，见 [`Self::import_equals`]。
  fn import_clause(&mut self, start: u32) -> Result<ImportHead, Failed> {
    let top = self.scratch.list.len();
    let mut phase = ImportPhase::Evaluation;
    let mut type_start = 0;
    if is_name_token(self.state.current_token.kind)
      && (self.is_ts() || self.options.proposals != Proposals::NONE)
    {
      match self.import_phase()? {
        ImportPhase::Source => {
          self.advance()?;
          self.default_import()?;
          return Ok(ImportHead::Clause(ImportPhase::Source));
        }
        ImportPhase::Defer => {
          self.advance()?;
          self.namespace_import()?;
          return Ok(ImportHead::Clause(ImportPhase::Defer));
        }
        ImportPhase::Evaluation | ImportPhase::Type => {}
      }
      if self.at_type_word() && self.at_type_only_import()? {
        type_start = self.state.current_token.span.start;
        phase = ImportPhase::Type;
        self.advance()?;
      }
    }
    if is_name_token(self.state.current_token.kind) {
      let local_start = self.state.current_token.span.start;
      let token = self.state.current_token;
      let local =
        if self.is_ts() && self.is_await_word(token) && self.peek_token()?.kind == TokenKind::Equal
        {
          let local = self.import_alias_name(NameRole::Binding)?;
          self.declare(local, true);
          local
        } else {
          self.imported_binding()?
        };
      if self.is_ts() && self.state.current_token.kind == TokenKind::Equal {
        let type_only = phase == ImportPhase::Type;
        return self
          .import_equals(start, local, type_only)
          .map(ImportHead::Equals);
      }
      let specifier = self.finish(local_start, NodeData::ImportDefaultSpecifier { local });
      self.scratch.list.push(specifier);
      if self.state.current_token.kind != TokenKind::Comma {
        return Ok(ImportHead::Clause(phase));
      }
      if phase == ImportPhase::Type {
        return Err(self.fail(ParseError {
          offset: type_start,
          kind: ParseErrorKind::TypeOnlyImportWithDefaultAndNamed,
        }));
      }
      self.advance()?;
    }
    match self.state.current_token.kind {
      TokenKind::Star => self.namespace_import()?,
      TokenKind::LBrace => self.named_imports()?,
      found => {
        return Err(self.error(ParseErrorKind::UnexpectedToken {
          expected: TokenKind::LBrace,
          found,
        }));
      }
    }
    if phase == ImportPhase::Type {
      self.check_type_only_list(top)?;
    }
    Ok(ImportHead::Clause(phase))
  }

  /// ImportedDefaultBinding，压入 `scratch.list`。
  fn default_import(&mut self) -> Result<(), Failed> {
    let start = self.state.current_token.span.start;
    let local = self.imported_binding()?;
    let specifier = self.finish(start, NodeData::ImportDefaultSpecifier { local });
    self.scratch.list.push(specifier);
    Ok(())
  }

  /// NameSpaceImport `* as ImportedBinding`，压入 `scratch.list`。
  fn namespace_import(&mut self) -> Result<(), Failed> {
    let start = self.state.current_token.span.start;
    self.expect(TokenKind::Star)?;
    self.expect_keyword(ContextualKeyword::As)?;
    let local = self.imported_binding()?;
    let specifier = self.finish(start, NodeData::ImportNamespaceSpecifier { local });
    self.scratch.list.push(specifier);
    Ok(())
  }

  /// TypeScript：当前 token 是 `import` 之后未转义的 `type`，判断它是不是 `import type` 的修饰符
  /// （不消费）。按 parser.go 的 `parseImportDeclarationOrImportEqualsDeclaration`，设 `type` 之后的
  /// token 为 N：
  ///
  /// - N 是 `{` 或 `*`：修饰符（`import type { a } from 'm'`）；
  /// - N 是 `from` 以外的名称：修饰符（`import type a from 'm'`、`import type a = require('m')`）；
  /// - N 是 `from`：再后一个 token 是 `from` 或 `=` 时 `from` 是绑定名，`type` 是修饰符
  ///   （`import type from from 'm'`）；否则 `type` 是默认导入名（`import type from 'm'`）；
  /// - 其余（`,`、`=` 等）：`type` 是绑定名。
  fn at_type_only_import(&self) -> Result<bool, Failed> {
    let mut lexer = self.lexer.clone();
    let next = lexer.next().map_err(|error| self.fail(error))?;
    Ok(match next.kind {
      TokenKind::LBrace | TokenKind::Star => true,
      TokenKind::Ident if !next.contains_escape && self.ast.source_text(next.span) == "from" => {
        let after = lexer.next().map_err(|error| self.fail(error))?;
        after.kind == TokenKind::Equal
          || (after.kind == TokenKind::Ident
            && !after.contains_escape
            && self.ast.source_text(after.span) == "from")
      }
      TokenKind::Ident => true,
      _ => false,
    })
  }

  /// TypeScript 的 `import name = reference;`（parser.go `parseImportEqualsDeclaration`），当前 token
  /// 是 `=`；`start` 是 `import` 的位置，`name` 已作为导入的绑定声明。
  ///
  /// `reference` 是 `require("m")`（`parseModuleReference` 要求 `require` 后紧跟 `(`），或首个名称
  /// 不能是保留字的实体名（`parseEntityName`）。`import type a = N.b` 由 checker.go
  /// `checkImportEqualsDeclaration` 报语法类诊断 TS1392；`import a = require("m")` 在 ES 模块输出时的
  /// TS1202 取决于 `module` 选项，按 tsc 7 的默认选项接受。
  fn import_equals(&mut self, start: u32, name: NodeId, type_only: bool) -> Result<NodeId, Failed> {
    self.expect(TokenKind::Equal)?;
    let reference =
      if self.at_unescaped_word("require") && self.peek_token()?.kind == TokenKind::LParen {
        self.external_module_reference()?
      } else {
        let first = self.import_alias_name(NameRole::Reference)?;
        let reference = self.entity_name_rest(first, EntityName::Module)?;
        if type_only {
          return Err(self.fail(ParseError {
            offset: start,
            kind: ParseErrorKind::TypeOnlyImportAlias,
          }));
        }
        reference
      };
    self.statement_semicolon()?;
    Ok(self.finish(
      start,
      NodeData::ImportEqualsDeclaration {
        name,
        reference,
        type_only,
      },
    ))
  }

  /// `require(source)`（parser.go `parseExternalModuleReference`），当前 token 是 `require`。
  fn external_module_reference(&mut self) -> Result<NodeId, Failed> {
    let start = self.state.current_token.span.start;
    self.advance()?;
    self.expect(TokenKind::LParen)?;
    let source = self.module_specifier()?;
    self.expect(TokenKind::RParen)?;
    Ok(self.finish(start, NodeData::ExternalModuleReference { source }))
  }

  /// 当前 token 是 `import` 之后的名称，判断它是不是阶段修饰符（不消费）。
  ///
  /// 按 tsc parser.go 的 `currentImportPhaseModifier` 与 `shouldParseImportPhaseModifier`：未转义的
  /// `defer`、`source` 之后不是 `,`、`=`，也不是后接字符串的 `from` 时是修饰符；
  /// `import source from 'm'` 仍是名为 `source` 的默认导入，`import source from from 'm'` 则以 `from`
  /// 为绑定名。提案文法给出同样的划分。JavaScript 关闭对应提案时它们都是普通的默认导入名，之后由
  /// 调用方按 ES2026 报错。
  fn import_phase(&self) -> Result<ImportPhase, Failed> {
    let (phase, proposal) = if self.at_unescaped_word("defer") {
      (ImportPhase::Defer, Proposals::IMPORT_DEFER)
    } else if self.at_unescaped_word("source") {
      (ImportPhase::Source, Proposals::SOURCE_PHASE_IMPORTS)
    } else {
      return Ok(ImportPhase::Evaluation);
    };
    if !self.allows(proposal) {
      return Ok(ImportPhase::Evaluation);
    }
    let mut lexer = self.lexer.clone();
    let next = lexer.next().map_err(|error| self.fail(error))?;
    let is_modifier = match next.kind {
      TokenKind::Comma | TokenKind::Equal => false,
      TokenKind::Ident if !next.contains_escape && self.ast.source_text(next.span) == "from" => {
        lexer.next().map_err(|error| self.fail(error))?.kind != TokenKind::String
      }
      _ => true,
    };
    Ok(if is_modifier {
      phase
    } else {
      ImportPhase::Evaluation
    })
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
  /// TypeScript 中可以带内联 `type` 修饰符，见 [`Self::type_modifier`]。
  fn import_specifier(&mut self) -> Result<NodeId, Failed> {
    let start = self.state.current_token.span.start;
    let type_only = self.at_type_word() && self.type_modifier()?;
    let token = self.state.current_token;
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
    Ok(self.finish(
      start,
      NodeData::ImportSpecifier {
        imported,
        local,
        type_only,
      },
    ))
  }

  /// TypeScript：当前 token 是否为名称 `type`，即 [`Self::type_modifier`] 与
  /// [`Self::at_type_only_import`] 的前件。先判断语言，JavaScript 的说明符不多付函数调用。
  #[inline]
  pub(super) fn at_type_word(&self) -> bool {
    self.is_ts() && self.at_decoded_type_word()
  }

  /// [`Self::at_type_word`] 的 TypeScript 部分。`type` 可以含转义：parser.go 的
  /// `parseImportOrExportSpecifier` 与 `parseImportDeclarationOrImportEqualsDeclaration` 先把它读作
  /// 标识符，再比较解码后的 `Text()`。`export type { … }` 不同，那里要求 `type` 是未转义的关键字
  /// （TS1260）。
  ///
  /// 内联会使 JavaScript 的说明符多保存寄存器：`exports-mjs` 解析 Ir +0.12%，不内联时 +0.004%。
  #[inline(never)]
  fn at_decoded_type_word(&self) -> bool {
    let token = self.state.current_token;
    if token.kind != TokenKind::Ident {
      return false;
    }
    let text = self.ast.source_text(token.span);
    if token.contains_escape {
      decoded_name_is(text, "type")
    } else {
      text == "type"
    }
  }

  /// TypeScript：import 或 export 说明符开头的 `type`（[`Self::at_type_word`]）是内联修饰符时消费它并
  /// 返回 `true`。按 tsc parser.go `parseImportOrExportSpecifier` 的前瞻：
  ///
  /// - `{ type }`、`{ type as x }`、`{ type as as }`：名为 `type`（或以 `type` 为导入名）的普通说明符；
  /// - `{ type x }`、`{ type as }`、`{ type as as x }`：type-only 说明符，`type` 之后照常解析。
  #[inline(never)]
  pub(super) fn type_modifier(&mut self) -> Result<bool, Failed> {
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
      self.advance()?;
    }
    Ok(type_only)
  }

  /// `import type { … }` 与 `export type { … }` 中的说明符不能再带 `type` 修饰符（tsc grammarchecks.go
  /// `checkGrammarTypeOnlyNamedImportsOrExports`，TS2206、TS2207），位置是首个这样的说明符。
  /// `scratch.list[top..]` 是这条声明的说明符。
  pub(super) fn check_type_only_list(&self, top: usize) -> Result<(), Failed> {
    for &specifier in &self.scratch.list[top..] {
      let type_only = match self.ast.data(specifier) {
        NodeData::ImportSpecifier { type_only, .. }
        | NodeData::ExportSpecifier { type_only, .. } => type_only,
        _ => false,
      };
      if type_only {
        return Err(self.fail(ParseError {
          offset: self.ast.span(specifier).start,
          kind: ParseErrorKind::TypeModifierInTypeOnlyList,
        }));
      }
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

  /// ModuleSpecifier：StringLiteral（ES2026 §16.2.2）。TypeScript 中不以字符串开头时可以是任意
  /// Expression（parser.go `parseModuleSpecifier`），checker.go `checkExternalImportOrExportDeclaration`
  /// 报的 TS1141 是普通诊断。
  pub(super) fn module_specifier(&mut self) -> Result<NodeId, Failed> {
    match self.state.current_token.kind {
      TokenKind::String => self.string_literal(),
      _ if self.is_ts() => self.expression(),
      _ => Err(self.expected_string()),
    }
  }

  /// AttributeKey 之后的值：StringLiteral（ES2026 §16.2.2）。tsc 解析任意表达式，但非字符串由
  /// `checkGrammarImportAttributeValues` 报语法类诊断 TS2858。
  fn attribute_value(&mut self) -> Result<NodeId, Failed> {
    match self.state.current_token.kind {
      TokenKind::String => self.string_literal(),
      _ => Err(self.expected_string()),
    }
  }

  #[cold]
  fn expected_string(&self) -> Failed {
    self.error(ParseErrorKind::UnexpectedToken {
      expected: TokenKind::String,
      found: self.state.current_token.kind,
    })
  }

  /// 可选的 `with { WithEntries? ,? }`（ES2026 §16.2.2 WithClause），返回 WithClause 节点。
  ///
  /// JavaScript 中同一个 WithClause 的键不能重复（§16.2.2.1），按 StringValue 比较；tsc 没有相应的
  /// 语法诊断，TypeScript 模式接受。`export … from` 之后，tsc 的 `parseExportDeclaration` 只在
  /// `with` 与前面同一行时解析 WithClause（`after_line_break_ends`），否则自动插入分号，`with`
  /// 开始下一条语句；import 声明没有这条限制。`assert { … }` 不属于 ES2026，tsc 报 TS2880，两种模式
  /// 都在 `assert` 处按缺少分号报错。`type_only` 表示 TypeScript 的 `import type`、`export type` 声明，
  /// 见 [`Self::check_resolution_mode`]。
  pub(super) fn with_clause(
    &mut self,
    after_line_break_ends: bool,
    type_only: bool,
  ) -> Result<Option<NodeId>, Failed> {
    let token = self.state.current_token;
    if token.kind != TokenKind::With
      || (after_line_break_ends && token.line_break_before && self.is_ts())
    {
      return Ok(None);
    }
    self.advance()?;
    let attributes = self.import_attributes()?;
    if self.is_ts() {
      self.check_resolution_mode(token.span.start, attributes, type_only)?;
    }
    Ok(Some(self.finish(
      token.span.start,
      NodeData::WithClause { attributes },
    )))
  }

  /// TypeScript 的 `resolution-mode` 属性，只看首个同名的（ast.go `GetResolutionModeOverride`）。
  /// type-only 声明与 import 类型中，它的值只能是 `"import"` 或 `"require"`（TS1453）。
  ///
  /// 其他声明中，checker.go `checkImportAttributes` 对有效的值总是在 `with`（偏移 `start`）处报错，
  /// 只是错误码取决于 `module` 选项：TS2823、TS2856 或 TS1454；其他值不影响解析模式，接受。说明符自己的
  /// `type` 不算 type-only（`IsExclusivelyTypeOnlyImportOrExport`）。
  pub(in crate::parser) fn check_resolution_mode(
    &self,
    start: u32,
    attributes: NodeRange,
    type_only: bool,
  ) -> Result<(), Failed> {
    // 键含连字符，只能写成字符串，转义只会更长：较短的属性（如 `type: 'json'`）不必比较文本。
    const MIN_LENGTH: usize = "'resolution-mode':''".len();
    let mode = self.ast.children(attributes).iter().find_map(|&attribute| {
      let span = self.ast.span(attribute);
      if ((span.end - span.start) as usize) < MIN_LENGTH {
        return None;
      }
      let NodeData::ImportAttribute { key, value } = self.ast.data(attribute) else {
        unreachable!("a with clause holds import attributes")
      };
      (self.ast.name_or_string_bytes(key) == b"resolution-mode").then_some(value)
    });
    let Some(value) = mode else {
      return Ok(());
    };
    let valid = matches!(self.ast.name_or_string_bytes(value), b"import" | b"require");
    match (type_only, valid) {
      (true, false) => Err(self.error_at(value, ParseErrorKind::InvalidResolutionMode)),
      (false, true) => Err(self.fail(ParseError {
        offset: start,
        kind: ParseErrorKind::ResolutionModeOnValueImport,
      })),
      _ => Ok(()),
    }
  }

  /// `{ WithEntries? ,? }`，返回 ImportAttribute 列表。import 类型的属性也用它（tsc parser.go
  /// `parseImportAttributes`）。
  pub(in crate::parser) fn import_attributes(&mut self) -> Result<NodeRange, Failed> {
    self.expect(TokenKind::LBrace)?;
    let top = self.scratch.list.len();
    while self.state.current_token.kind != TokenKind::RBrace {
      let start = self.state.current_token.span.start;
      let key = self.name_or_string()?;
      self.expect(TokenKind::Colon)?;
      let value = self.attribute_value()?;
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
    Ok(self.flush_list(top))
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
    // 逐个与常量比较，编译成定长比较；写成 `at_unescaped_word(keyword.as_str())` 时长度在运行时才
    // 知道，要调用 `memcmp`（Callgrind 实测 imports-ts 的解析 Ir +2%）。
    let found = match keyword {
      ContextualKeyword::From => self.at_unescaped_word("from"),
      ContextualKeyword::As => self.at_unescaped_word("as"),
      ContextualKeyword::Namespace => self.at_unescaped_word("namespace"),
    };
    if !found {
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
