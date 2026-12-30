use super::{
  Context, Failed, Language, NameRole, ParseError, ParseErrorKind, Parser, TokenKind, is_name_token,
};
use crate::ast::{FunctionFlags, NodeData, NodeId, VariableKind};
use crate::parser::checkpoint::Checkpoint;
use crate::parser::expression::legacy_escape_error;
use crate::parser::identifier::{Contextual, decoded_name_is};
use crate::parser::recovery::{ItemList, Settled};
use crate::parser::statement_modifiers::DeclarationStart;
use crate::parser::string_literal::first_legacy_escape;

pub(super) mod declaration;
mod export;
mod for_statement;
mod labelled;
mod module;
mod switch;
mod try_statement;

/// 语句列表所在的位置，决定它以哪个 token 结束、能包含哪些声明、有没有序言指令。
///
/// 变体的顺序让常用的分组各自连续，编译为一次范围比较：以 `}` 结束的四种、函数声明是 var 名的
/// 三种（[`Self::FunctionBody`] 到 [`Self::StaticBlock`]）、函数声明是词法名的两种（块与 `case`
/// 子句）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BodyKind {
  /// Script、Module 或 CommonJS 的顶层，以 `Eof` 结束，有序言指令。
  Program,
  /// 函数体，以 `}` 结束，有序言指令。
  FunctionBody,
  /// 参数列表不是简单参数列表（ES2026 §15.1.3 IsSimpleParameterList）的函数体：与
  /// [`Self::FunctionBody`] 相同，但严格代码中也扫描序言指令，`"use strict"` 是语法错误
  /// （ES2026 §15.2.1、§15.3.1、§15.4.1、§15.8.1、§15.9.1；tsc grammarchecks.go 的
  /// `checkGrammarForUseStrictSimpleParameterList` 报 TS1347）。
  NonSimpleFunctionBody,
  /// class 的 `static {}` 块：与块语句相同以 `}` 结束、没有序言指令，但与函数体一样是 var
  /// 作用域，其中的函数声明是 var 名（ES2026 §15.7.1 ClassStaticBlockStatementList 取
  /// TopLevelLexicallyDeclaredNames）。
  StaticBlock,
  /// 块语句，以 `}` 结束，没有序言指令（ES2026 §11.2.1 只列出脚本、模块和函数体）。
  Block,
  /// TypeScript 模块声明的体 `{ … }`（parser.go `parseModuleBlock`）：以 `}` 结束、没有序言
  /// 指令，与顶层一样可以有 import、export 与模块声明，其中的函数声明是 var 名。
  ModuleBlock,
  /// `switch` 的 `case`/`default` 子句，在下一个 `case`、`default` 或 `}` 前结束，没有序言指令。
  CaseClause,
}

/// [`Parser::statement`] 所在的位置。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum StatementPosition {
  /// 语句列表中的一项，带所在列表的种类。标签语句的体沿用标签语句所在的位置：Annex B.3.1
  /// 的带标签函数声明按这个列表声明名称。
  ListItem(BodyKind),
  /// `if` 的子句：Annex B.3.3 在非严格代码中允许那里出现普通函数声明。
  IfClause,
  /// 循环体或 `with` 的体：与 `if` 子句不同，没有 Annex B 的函数声明放宽，带标签的函数
  /// 也是语法错误（ES2026 §14.7.1.1、§14.11.1 的 IsLabelledFunction）。
  Body,
}

/// 外层标签语句的一个标签（ES2026 §14.13）。
#[derive(Clone, Copy, Debug)]
pub(super) struct Label {
  /// 标签的 Identifier 节点。
  label: NodeId,
  /// 是否属于循环的 label set（ES2026 §14.7.1.2 LoopEvaluation 的 labelSet）：标签直接或经过
  /// 一串标签标记循环语句时，`continue label` 才合法。
  iteration: bool,
}

impl BodyKind {
  /// `kind` 是否结束这个列表。除 `case` 子句外都只比较一种 token。
  #[inline]
  pub(super) fn at_end(self, kind: TokenKind) -> bool {
    match self {
      Self::Program => kind == TokenKind::Eof,
      Self::FunctionBody
      | Self::NonSimpleFunctionBody
      | Self::Block
      | Self::StaticBlock
      | Self::ModuleBlock => kind == TokenKind::RBrace,
      Self::CaseClause => matches!(
        kind,
        TokenKind::RBrace | TokenKind::Case | TokenKind::Default
      ),
    }
  }
}

impl<const CHECK: bool, const TOKENS: bool> Parser<'_, '_, CHECK, TOKENS> {
  /// 逐条解析语句并压入 `scratch.list`，遇到 `body_kind` 对应的结束 token 时停在该 token 上。
  ///
  /// 调用方记录 `top` 并负责 [`Self::flush_list`]。带恢复时丢弃出错的语句，见 `recovery` 模块。
  pub(super) fn statement_list(&mut self, body_kind: BodyKind) -> Result<(), Failed> {
    // 序言指令（Directive Prologue，ES2026 §11.2.1）只影响非严格代码：TypeScript 和 Module
    // 本来就是严格模式，`"use strict"` 在其中只是普通的表达式语句，不必逐条检查。
    // 非简单参数列表的函数体例外，严格代码中也要找出 `"use strict"` 报错。
    let mut prologue = (matches!(body_kind, BodyKind::Program | BodyKind::FunctionBody)
      && !self.strict())
      || body_kind == BodyKind::NonSimpleFunctionBody;
    // 序言中已解析的指令里首个遗留转义（反斜杠位置与数字），见 [`Self::directive`]。
    let mut legacy_escape = None;
    let recovering = self.recovering();
    while !body_kind.at_end(self.state.current_token.kind) {
      if recovering {
        self.begin_item();
      }
      // 带恢复时也只有这一个调用处，多一个就不再内联。
      #[cfg(not(test))]
      let statement = self.statement_list_item(body_kind);
      #[cfg(test)]
      let statement = self.speculative_statement_list_item(body_kind);
      let statement = if recovering {
        match self.settle(statement, ItemList::Statements(body_kind))? {
          Settled::Item(statement) => statement,
          Settled::Dropped => {
            prologue = false;
            continue;
          }
          Settled::Unclosed => break,
        }
      } else {
        statement?
      };
      if prologue {
        prologue = self.directive(statement, body_kind, &mut legacy_escape)?;
      }
      self.scratch.list.push(statement);
    }
    Ok(())
  }

  /// `statement` 是否为序言指令中的一条：恰好由一个字符串字面量构成的表达式语句
  /// （ES2026 §11.2.1）。`("a");`、`"a" + b;` 不是指令，序言到此结束。比较的是源码原文，
  /// 含转义或续行的拼写不是严格模式指令（Use Strict Directive）。
  ///
  /// 遇到严格模式指令时，所在的脚本或函数代码成为严格模式代码（ES2026 §11.2.2）：
  /// - 置上 [`Context::STRICT`]，其后的语句按严格规则解析。函数体的上下文在函数结束时由
  ///   `in_function` 恢复，顶层则保持到源码末尾。
  /// - 函数体还要对已按非严格规则解析的函数名和参数（`State::function_head`）追溯校验，见
  ///   [`Self::check_strict_function_head`]。序言中只有字符串，没有其他需要重查的代码；lexer
  ///   不区分严格性，已预读的下一个 token 不受影响。
  /// - 参数列表不是简单参数列表时是语法错误（[`BodyKind::NonSimpleFunctionBody`]）。
  /// - 序言中在它之前的指令也是严格模式代码（ES2026 §11.2.2），其中的遗留八进制或 `\8`、`\9`
  ///   转义在当时按非严格规则接受，这里追溯报错（§12.9.4.1；Test262
  ///   `language/literals/string/legacy-octal-escape-sequence-prologue-strict.js`）。
  ///   `legacy_escape` 记录序言中已解析指令里的首个这类转义；只有含 `\` 的指令才扫描。
  ///
  /// 返回序言是否继续。切换为严格模式后序言里不再有需要处理的指令，直接结束。
  /// 非严格代码中每个函数体都会对首条语句调用一次，因此不标 `#[cold]`。
  ///
  /// 不内联：并入 `statement_list` 后，后者不再内联到各个调用方。`bench_parse` 的 `labels-js` 到
  /// `try-js` 五个场景的解析 Ir 合计因此多 3.0%（467.5M 对 453.8M）。
  #[inline(never)]
  fn directive(
    &mut self,
    statement: NodeId,
    body_kind: BodyKind,
    legacy_escape: &mut Option<(usize, u8)>,
  ) -> Result<bool, Failed> {
    let NodeData::ExpressionStatement { expression } = self.ast.data(statement) else {
      return Ok(false);
    };
    if !matches!(self.ast.data(expression), NodeData::StringLiteral { .. }) {
      return Ok(false);
    }
    let span = self.ast.span(expression);
    let raw = self.ast.source_text(span);
    let content = &raw[1..raw.len() - 1];
    if content != "use strict" {
      if legacy_escape.is_none() && content.contains('\\') {
        *legacy_escape = first_legacy_escape(content)
          .map(|(backslash, digit)| (span.start as usize + 1 + backslash, digit));
      }
      return Ok(true);
    }
    if let Some((offset, digit)) = *legacy_escape {
      self.report(legacy_escape_error(offset, digit))?;
    }
    if body_kind == BodyKind::NonSimpleFunctionBody {
      self.report(ParseError {
        offset: span.start,
        kind: ParseErrorKind::UseStrictWithNonSimpleParameters,
      })?;
    }
    if body_kind == BodyKind::FunctionBody {
      self.check_strict_function_head(self.state.function_head)?;
    }
    self.state.context = self.state.context.with(Context::STRICT);
    Ok(false)
  }

  /// ES2026 §14 StatementListItem：一条语句或声明，顶层、函数体与块共用。
  ///
  /// 先处理只能出现在这里的声明和列表的结束 token，其余交给 [`Self::statement`]。
  pub(super) fn statement_list_item(&mut self, body_kind: BodyKind) -> Result<NodeId, Failed> {
    match self.state.current_token.kind {
      // 函数声明可以出现在任何语句列表中，名称按所在位置声明，见 [`Self::function_declaration`]。
      TokenKind::Function => {
        let start = self.state.current_token.span.start;
        self.function_declaration(start, FunctionFlags::NONE, body_kind, false)
      }
      TokenKind::Ident => {
        self.identifier_statement(Some(body_kind), StatementPosition::ListItem(body_kind))
      }
      TokenKind::Eof
        if matches!(
          body_kind,
          BodyKind::Block | BodyKind::CaseClause | BodyKind::StaticBlock | BodyKind::ModuleBlock
        ) =>
      {
        Err(self.error(ParseErrorKind::UnexpectedToken {
          expected: TokenKind::RBrace,
          found: TokenKind::Eof,
        }))
      }
      TokenKind::Eof => Err(self.error(ParseErrorKind::UnterminatedFunctionBody)),
      // `}` 不能开始任何语句，前面自动插入分号后仍是语法错误
      TokenKind::RBrace => Err(self.error(ParseErrorKind::UnexpectedToken {
        expected: TokenKind::Eof,
        found: TokenKind::RBrace,
      })),
      // TypeScript 的枚举（parser.go `parseDeclarationWorker`），`const enum` 以 `const` 开始。
      TokenKind::Const if self.is_ts() && self.peek_token()?.kind == TokenKind::Enum => {
        let start = self.state.current_token.span.start;
        self.advance()?;
        self.enum_declaration(start, true, false, body_kind != BodyKind::Program)
      }
      TokenKind::Enum if self.is_ts() => {
        let start = self.state.current_token.span.start;
        self.enum_declaration(start, false, false, body_kind != BodyKind::Program)
      }
      TokenKind::Const => self.variable_declaration(VariableKind::Const),
      // class 声明可以出现在任何语句列表中（ES2026 §14 Declaration）。
      TokenKind::Class => self.class_declaration(None),
      TokenKind::At => self.decorated_declaration(body_kind),
      // 顶层的 import 声明（ES2026 §16.2 ModuleItem）；`import(…)`、`import.meta` 开始表达式语句，
      // 其他位置的 import 声明由 [`Self::statement`] 报错。
      // TypeScript 模块声明的体中也可以有 import、export 声明（parser.go `parseModuleBlock` 按
      // `parseStatement` 解析，其中的诊断大多在 checker 中报告，见 [`Self::module_block_export`]）。
      TokenKind::Import if matches!(body_kind, BodyKind::Program | BodyKind::ModuleBlock) => {
        self.top_level_import()
      }
      TokenKind::Export if body_kind == BodyKind::Program => self.export_declaration(None),
      TokenKind::Export if body_kind == BodyKind::ModuleBlock => self.module_block_export(),
      TokenKind::Await if self.at_await_using_declaration()? => {
        self.using_declaration(VariableKind::AwaitUsing, body_kind)
      }
      _ => self.statement(StatementPosition::ListItem(body_kind)),
    }
  }

  /// TypeScript 模块声明的体中的 export 声明，当前 token 是 `export`。`export default` 与顶层
  /// 相同，命名空间中带 `default` 的声明报 TS1319，见 [`Self::check_namespace_default_export`]。
  #[inline(never)]
  fn module_block_export(&mut self) -> Result<NodeId, Failed> {
    let next = self.peek_token()?;
    let statement = self.export_declaration(None)?;
    if next.kind == TokenKind::Default {
      self.check_namespace_default_export(statement, next.span.start)?;
    }
    Ok(statement)
  }

  /// 语句列表中以装饰器开头的声明，当前 token 是 `@`：class 声明，或顶层的 `@d export class C {}`
  /// （提案 decorators 的 ExportDeclaration），TypeScript 中还有 `@d abstract class` 等。
  #[inline(never)]
  fn decorated_declaration(&mut self, body_kind: BodyKind) -> Result<NodeId, Failed> {
    let checkpoint = TOKENS.then(|| self.checkpoint());
    let decorators = self.decorators()?;
    match self.state.current_token.kind {
      TokenKind::Class => self.class_declaration(Some(decorators)),
      TokenKind::Export => {
        if body_kind != BodyKind::Program {
          self.report_here(ParseErrorKind::ModuleDeclarationNotAtTopLevel)?;
        }
        self.export_declaration(Some(decorators))
      }
      _ => match self.decorated_modified_class(decorators, body_kind)? {
        Some(class) => Ok(class),
        None => {
          let failed = self.decorator_not_allowed(decorators);
          match checkpoint {
            Some(checkpoint) => self.undecorated_declaration(failed, &checkpoint, body_kind),
            None => Err(failed),
          }
        }
      },
    }
  }

  /// 装饰器之后不是 class：带恢复时报告 `failed`，丢弃装饰器的节点（AST 没有位置存放），照常解析之后的
  /// 语句。`checkpoint` 是装饰器之前的位置。
  #[cold]
  fn undecorated_declaration(
    &mut self,
    failed: Failed,
    checkpoint: &Checkpoint,
    body_kind: BodyKind,
  ) -> Result<NodeId, Failed> {
    if !TOKENS
      || matches!(
        self.state.current_token.kind,
        TokenKind::RBrace | TokenKind::Eof
      )
    {
      return Err(failed);
    }
    self.tolerate(failed)?;
    self.abandon(checkpoint);
    self.statement_list_item(body_kind)
  }

  /// ES2026 §14 Statement：语句列表中的语句，以及 `if`、循环的子句。
  ///
  /// 子句不能是声明（[`ParseErrorKind::DeclarationInStatementPosition`]）。`position` 为
  /// [`StatementPosition::IfClause`] 时，Annex B.3.3 在非严格代码中允许那里出现函数声明。
  /// TypeScript 的子句可以是函数与枚举声明：tsc 的 `parseStatement` 不区分语句与声明，checker
  /// 只对 `class`、`interface`、`type` 与块级变量报 TS1156。
  ///
  /// 嵌套的语句（块、`if`、循环）各加一层嵌套深度，深层嵌套不会耗尽线程栈。
  fn statement(&mut self, position: StatementPosition) -> Result<NodeId, Failed> {
    match self.state.current_token.kind {
      TokenKind::Var => self.variable_declaration(VariableKind::Var),
      TokenKind::Return => {
        if !self.state.context.contains(Context::RETURN) {
          self.report_here(ParseErrorKind::ReturnOutsideFunction)?;
        }
        self.return_statement()
      }
      TokenKind::Ident => self.identifier_statement(None, position),
      // `yield`、`await` 后紧跟 `:` 只能是标签：AwaitExpression 和 YieldExpression 的操作数不能以
      // `:` 开始。直接按 LabelIdentifier 校验名称，Module 中的 `await: ;` 因此报保留字，而不是
      // 由表达式解析报 `await` 缺少操作数。
      //
      // 子句与标签的体中的 `await using x` 与 `using x` 一样不能是声明，见
      // [`Self::identifier_statement`]；先看已预读的 token，普通的 `await x` 不再多扫描。
      TokenKind::Yield | TokenKind::Await => {
        let next = self.peek_token()?;
        if next.kind == TokenKind::Colon {
          let label = self.label_identifier()?;
          return self.labelled_statement(label, position);
        }
        // 含转义的拼写没有分类，交给它解码。
        if (next.contextual == Contextual::Using || next.contains_escape)
          && self.at_await_using_declaration()?
        {
          return self.misplaced_declaration(position);
        }
        self.expression_statement(position)
      }
      TokenKind::Semi => {
        let span = self.expect(TokenKind::Semi)?;
        Ok(self.ast.add_node(NodeData::EmptyStatement, span))
      }
      TokenKind::LBrace => self.block_statement(),
      TokenKind::If => self.if_statement(),
      TokenKind::While => self.while_statement(),
      TokenKind::Do => self.do_while_statement(),
      TokenKind::Throw => self.throw_statement(),
      TokenKind::Debugger => self.debugger_statement(),
      TokenKind::Break | TokenKind::Continue => self.break_or_continue_statement(),
      TokenKind::Switch => self.switch_statement(),
      TokenKind::Try => self.try_statement(),
      TokenKind::With => self.with_statement(),
      TokenKind::Function => self.function_in_statement_position(position),
      TokenKind::Class | TokenKind::At => self.misplaced_declaration(position),
      TokenKind::Const => self.const_in_statement_position(position),
      TokenKind::For => self.for_statement(),
      // `import(…)`、`import.meta` 开始的表达式语句（ES2026 §14.5 的前瞻限制不含 `import`）；
      // 其余是顶层之外的 import 声明。
      TokenKind::Import if self.at_import_expression()? => self.expression_statement(position),
      TokenKind::Import | TokenKind::Export => self.nested_module_declaration(),
      // JavaScript 中 `enum` 总是保留字，按表达式解析时报保留字错误。
      TokenKind::Enum if self.is_ts() => self.enum_in_statement_position(),
      _ => self.expression_statement(position),
    }
  }

  /// 子句位置的 `function`。
  ///
  /// - JavaScript：ES2026 §14 的 Statement 不含函数声明，ExpressionStatement 的前瞻限制也排除
  ///   `function`，所以是语法错误。例外是 Annex B.3.3 FunctionDeclarations in IfStatement
  ///   Statement Clauses：非严格代码中 `if` 的子句可以是普通函数声明（不含 generator 与
  ///   async），见 [`Self::if_clause_function`]。
  /// - TypeScript：`tsc/internal/parser/parser.go` 的 `parseStatement` 在任何语句位置都解析
  ///   函数声明，binder 中针对块内函数的 `getStrictModeBlockScopeFunctionDeclarationMessage`
  ///   没有调用方，没有语法诊断。名称属于外层作用域，见 [`Self::clause_function`]。
  #[cold]
  fn function_in_statement_position(
    &mut self,
    position: StatementPosition,
  ) -> Result<NodeId, Failed> {
    if self.is_ts() {
      let start = self.state.current_token.span.start;
      return self.clause_function(start, FunctionFlags::NONE);
    }
    if position == StatementPosition::IfClause
      && !self.strict()
      && self.peek_token()?.kind != TokenKind::Star
    {
      return self.if_clause_function();
    }
    self.misplaced_declaration(position)
  }

  /// 子句或标签的体中不允许出现的声明（[`ParseErrorKind::DeclarationInStatementPosition`]），当前
  /// token 是它的开头。带恢复时照常解析，见 [`Self::scoped_declaration`]。
  #[cold]
  pub(in crate::parser) fn misplaced_declaration(
    &mut self,
    position: StatementPosition,
  ) -> Result<NodeId, Failed> {
    let failed = self.error(ParseErrorKind::DeclarationInStatementPosition);
    if !TOKENS {
      return Err(failed);
    }
    self.tolerate(failed)?;
    self.scoped_declaration(position)
  }

  /// 顶层之外的 import 与 export 声明，当前 token 是它的关键字。带恢复时照常解析；常见的原因是前面缺少
  /// `}`。导出的名称只在顶层语句中收集，这里的不参与检查。
  #[cold]
  fn nested_module_declaration(&mut self) -> Result<NodeId, Failed> {
    let failed = self.error(ParseErrorKind::ModuleDeclarationNotAtTopLevel);
    if !TOKENS {
      return Err(failed);
    }
    self.tolerate(failed)?;
    if self.state.current_token.kind == TokenKind::Import {
      self.import_declaration()
    } else {
      self.export_declaration(None)
    }
  }

  /// 已报告过的声明。它有自己的作用域，名称不会与外层或另一个子句的声明冲突，误报重复声明。标签的体
  /// 按标签所在的列表解析，子句如同一个块。
  #[cold]
  fn scoped_declaration(&mut self, position: StatementPosition) -> Result<NodeId, Failed> {
    let body_kind = match position {
      StatementPosition::ListItem(body_kind) => body_kind,
      StatementPosition::IfClause | StatementPosition::Body => BodyKind::Block,
    };
    let scope = self.enter_scope();
    let declaration = self.statement_list_item(body_kind)?;
    self.exit_function_scope(scope)?;
    Ok(declaration)
  }

  /// TypeScript 子句位置的函数声明，当前 token 是 `function`。binder 的 `bindFunctionDeclaration`
  /// 把名称声明在外层的 `blockScopeContainer` 中，`if` 与循环体本身不是作用域。TypeScript 不检查
  /// 重复声明，这里的 [`BodyKind::Block`] 只表示不在顶层。
  fn clause_function(&mut self, start: u32, flags: FunctionFlags) -> Result<NodeId, Failed> {
    self.function_declaration(start, flags, BodyKind::Block, false)
  }

  /// Annex B.3.3：`if` 子句中的函数声明如同独占一个块语句的唯一语句项。它有自己的块作用域，
  /// 名称是其中的词法名，因此不会与任何声明冲突；AST 中子句直接是 `FunctionDeclaration`，
  /// 不生成块节点（semantic 遍历同样为它建立块作用域）。B.3.2 另建的 var 绑定由
  /// semantic 模型表示。
  fn if_clause_function(&mut self) -> Result<NodeId, Failed> {
    let start = self.state.current_token.span.start;
    let scope = self.enter_scope();
    let function = self.function_declaration(start, FunctionFlags::NONE, BodyKind::Block, false)?;
    self.exit_block_scope(scope)?;
    Ok(function)
  }

  /// 子句位置的 `const`：JavaScript 中 `const` 是保留字，不能开始表达式语句；TypeScript 中
  /// checker 的 `checkGrammarForDisallowedBlockScopedVariableStatement` 报 TS1156。TypeScript 的
  /// `const enum` 不经过这条检查，照常解析。
  #[cold]
  fn const_in_statement_position(&mut self, position: StatementPosition) -> Result<NodeId, Failed> {
    if self.is_ts() && self.peek_token()?.kind == TokenKind::Enum {
      let start = self.state.current_token.span.start;
      self.advance()?;
      return self.enum_declaration(start, true, false, true);
    }
    self.misplaced_declaration(position)
  }

  /// TypeScript 子句位置的 `enum`，tsc 没有语法诊断。
  #[cold]
  fn enum_in_statement_position(&mut self) -> Result<NodeId, Failed> {
    let start = self.state.current_token.span.start;
    self.enum_declaration(start, false, false, true)
  }

  /// 以标识符开头的语句：TypeScript 的声明（见 [`Self::ts_declaration`]）、`let` 声明，或表达式语句。
  ///
  /// `body_kind` 为 `None` 表示 Statement 位置（[`Self::statement`]：子句或标签语句的体），那里只能有
  /// TypeScript 的一部分声明。
  fn identifier_statement(
    &mut self,
    body_kind: Option<BodyKind>,
    position: StatementPosition,
  ) -> Result<NodeId, Failed> {
    if self.at_interface_declaration()? {
      // 接口声明可以出现在任何语句列表中：顶层、函数体、块、`case` 子句、`static {}` 块与命名空间体
      // （parser.go `parseStatement` 经 `isStartOfDeclaration` 进入 `parseDeclaration`）。子句中的
      // 由 checker.go `checkInterfaceDeclaration` 报 TS1156，与类型别名、class 相同。
      if body_kind.is_none() {
        return self.misplaced_declaration(position);
      }
      let start = self.state.current_token.span.start;
      return self.interface_declaration(start, false);
    }
    // 其他 TypeScript 声明以 `type`、`namespace`、`module`、`global`、`declare`、`abstract` 开始，
    // 先按长度（4、6、7、8、9）粗筛，见 [`Self::ts_declaration`]。
    // 含转义的拼写长度不定，一律交给它。
    let token = self.state.current_token;
    if self.is_ts()
      && (matches!(token.span.end - token.span.start, 4 | 6 | 7 | 8 | 9) || token.contains_escape)
      && let Some(declaration) = self.ts_declaration(body_kind)?
    {
      return Ok(declaration);
    }
    if let Some(body_kind) = body_kind {
      if self.at_let_declaration()? {
        return self.variable_declaration(VariableKind::Let);
      }
      if self.at_using_declaration(false)? {
        return self.using_declaration(VariableKind::Using, body_kind);
      }
      // async 函数声明（ES2026 §15.8）。必须先于表达式语句：`async function` 能开始表达式，
      // 但 ExpressionStatement 的前瞻限制排除它（§14.5）。
      if self.at_async_function()? {
        let start = self.state.current_token.span.start;
        self.advance()?;
        return self.function_declaration(start, FunctionFlags::ASYNC, body_kind, false);
      }
    } else if self.at_let_in_statement_position()? || self.at_using_declaration(false)? {
      // 提案 explicit-resource-management §14.3 的 Statement 不含 LexicalDeclaration。tsc 的
      // `parseStatement` 在子句中也先按 `isUsingDeclaration` 前瞻，`using as any` 因此是名为 `as`
      // 的声明，不是类型断言；完整的声明由 checker 报 TS1156。
      return self.misplaced_declaration(position);
    } else if self.at_async_function()? {
      return self.async_function_in_statement_position(position);
    }
    // class 初始值与 static 块中，`arguments:` 是标签而不是 IdentifierReference，不受
    // ContainsArguments 限制；表达式会把它按引用拒绝，所以先按标签解析。
    if self.state.context.contains(Context::NO_ARGUMENTS) && self.at_arguments_label()? {
      let label = self.label_identifier()?;
      return self.labelled_statement(label, position);
    }
    self.expression_statement(position)
  }

  /// LabelIdentifier（ES2026 §13.1.1）：名称规则与 IdentifierReference 相同，但不是引用，class
  /// 初始值与 static 块中的 `arguments:`、`break arguments` 因此合法（§15.7.1 ContainsArguments
  /// 只看 IdentifierReference）。不另设 `NameRole`：多一个变体会让热路径上的角色比较变慢。
  pub(super) fn label_identifier(&mut self) -> Result<NodeId, Failed> {
    let context = self.state.context;
    if context.contains(Context::NO_ARGUMENTS) {
      return self.with_context(context.without(Context::NO_ARGUMENTS), |parser| {
        parser.identifier(NameRole::Reference)
      });
    }
    self.identifier(NameRole::Reference)
  }

  /// 当前标识符是否为 `arguments`（按解码后的名称）且后接 `:`。
  #[cold]
  fn at_arguments_label(&self) -> Result<bool, Failed> {
    let token = self.state.current_token;
    let raw = self.ast.source_text(token.span);
    let arguments = if token.contains_escape {
      decoded_name_is(raw, "arguments")
    } else {
      raw == "arguments"
    };
    Ok(arguments && self.peek_token()?.kind == TokenKind::Colon)
  }

  /// 当前未转义的 `async` 之后是否在同一行紧跟 `function`（ES2026 §15.8 的
  /// `async [no LineTerminator here] function`）。
  #[inline]
  pub(in crate::parser) fn at_async_function(&self) -> Result<bool, Failed> {
    if !self.at_contextual(Contextual::Async) {
      return Ok(false);
    }
    let next = self.peek_token()?;
    Ok(next.kind == TokenKind::Function && !next.line_break_before)
  }

  /// 子句位置的 `async function`。
  ///
  /// - JavaScript：ExpressionStatement 的前瞻限制排除 `async [no LineTerminator here] function`
  ///   （ES2026 §14.5），Statement 也不含 async 函数声明，是语法错误。
  /// - TypeScript：`parseStatement` 照常解析 async 函数声明，与 `function` 相同（见
  ///   [`Self::function_in_statement_position`]）。
  #[cold]
  fn async_function_in_statement_position(
    &mut self,
    position: StatementPosition,
  ) -> Result<NodeId, Failed> {
    match self.options.language {
      Language::TypeScript | Language::TypeScriptDeclaration | Language::Tsx => {
        let start = self.state.current_token.span.start;
        self.advance()?;
        self.clause_function(start, FunctionFlags::ASYNC)
      }
      Language::JavaScript | Language::Jsx => self.misplaced_declaration(position),
    }
  }

  /// 子句位置的未转义 `let` 是否开始一个不允许的声明。
  ///
  /// - JavaScript：子句只能是 Statement，`let` 只能开始表达式语句。ExpressionStatement 的前瞻
  ///   限制 `[lookahead ∉ { let [ }]`（ES2026 §14.5）使 `let [` 成为确定的语法错误；其余形式
  ///   按表达式解析：非严格代码中 `if (a) let` 换行 `x` 是两条表达式语句，严格代码中由名称校验
  ///   报保留字。
  /// - TypeScript：`parseStatement` 按 `isLetDeclaration` 照常解析 `let` 声明，checker 的
  ///   `checkGrammarForDisallowedBlockScopedVariableStatement` 报 TS1156，前瞻与
  ///   [`Self::at_let_declaration`] 相同。
  fn at_let_in_statement_position(&self) -> Result<bool, Failed> {
    if !self.at_contextual(Contextual::Let) {
      return Ok(false);
    }
    match self.options.language {
      Language::TypeScript | Language::TypeScriptDeclaration | Language::Tsx => {
        self.at_let_declaration()
      }
      Language::JavaScript | Language::Jsx => Ok(self.peek_token()?.kind == TokenKind::LBracket),
    }
  }

  /// 当前未转义的 `let` 是否开始 `let` 声明。
  ///
  /// ES2026 §14.3.1 LexicalDeclaration 与 §14.5 ExpressionStatement 的前瞻限制
  /// `[lookahead ∉ { let [ }]`：`let` 之后是 `[`、`{` 或名称时按声明解析，换行也不改变这一点
  /// （`let` 与绑定名之间没有 [no LineTerminator here]）。TypeScript main
  /// `tsc/internal/parser/parser.go` 的 `isLetDeclaration` 用同样的前瞻。
  ///
  /// 必须在表达式之前判断：严格模式下 `let` 是保留字，按表达式解析会误报语法错误。
  /// 只多一次源码比较，名称不是 `let` 时不预读。
  fn at_let_declaration(&self) -> Result<bool, Failed> {
    if !self.at_contextual(Contextual::Let) {
      return Ok(false);
    }
    let next = self.peek_token()?.kind;
    Ok(matches!(next, TokenKind::LBracket | TokenKind::LBrace) || is_name_token(next))
  }

  /// ES2026 §14.5 ExpressionStatement：`Expression ;`。
  ///
  /// 前瞻限制由 [`Self::statement_list_item`] 的分派保证：`{` 开始块，`function`、`class` 开始
  /// 声明，`let [` 开始 `let` 声明，同一行的 `async function` 开始 async 函数声明
  /// （见 [`Self::identifier_statement`]）。
  /// TypeScript main `tsc/internal/parser/parser.go` 的 `parseExpressionOrLabeledStatement`。
  fn expression_statement(&mut self, position: StatementPosition) -> Result<NodeId, Failed> {
    let expression = self.expression()?;
    // `Identifier :` 是标签语句（ES2026 §14.13）。标签与 `:` 之间可以换行，因此必须在
    // 自动插入分号之前判断。括号中的名称不是 LabelIdentifier：`(a): b` 是语法错误。
    if self.state.current_token.kind == TokenKind::Colon
      && matches!(self.ast.data(expression), NodeData::Identifier { .. })
    {
      return self.labelled_statement(expression, position);
    }
    if let Err(failed) = self.semicolon() {
      if self.is_ts() && self.declare_ends_statement(expression) {
        return Ok(self.finish(
          self.ast.span(expression).start,
          NodeData::ExpressionStatement { expression },
        ));
      }
      let failed = self.expression_statement_error(expression, failed, position);
      self.tolerate(failed)?;
    }
    Ok(self.finish(
      self.ast.span(expression).start,
      NodeData::ExpressionStatement { expression },
    ))
  }

  /// 表达式语句之后不能插入分号时的诊断。
  ///
  /// 单独一个上下文关键字，在同一行后接名称、`{` 或字符串时可能开始一个声明，
  /// 报告 tsc 对修饰符组合的诊断：TypeScript 的 `type`、`declare`、`namespace`、`module`、
  /// `abstract`、`global`，对应
  /// `tsc/internal/parser/parser.go` 的 `isStartOfDeclaration`，它们之后的 token 须与关键字
  /// 位于同一行（`nextTokenIsIdentifierOrKeywordOnSameLine` 等）。TypeScript `[~Await]` 中的
  /// `await x` 按 AwaitExpression 解析（`Parser::at_ts_await_expression`），不会到这里。
  ///
  /// 只在出错时调用，不增加成功路径的开销。
  #[cold]
  fn expression_statement_error(
    &self,
    expression: NodeId,
    failed: Failed,
    position: StatementPosition,
  ) -> Failed {
    let error = self.failure.take(failed);
    let token = self.state.current_token;
    if !error.kind.is_syntax_error()
      || token.line_break_before
      || !(is_name_token(token.kind) || matches!(token.kind, TokenKind::LBrace | TokenKind::String))
    {
      return self.fail(error);
    }
    let start = self.ast.span(expression).start;
    // 与 tsc 一样比较解码后的名称。
    let word = match self.ast.data(expression) {
      NodeData::Identifier { text } => Some(self.ast.text(text)),
      _ => None,
    };
    let word = match word {
      Some(word @ ("type" | "declare" | "namespace" | "module" | "abstract" | "global"))
        if self.is_ts() =>
      {
        word
      }
      _ => return self.fail(error),
    };
    match self.scan_declaration_start(start) {
      // tsc 按表达式语句解析，`parseErrorForMissingSemicolonAfter` 总是报错（`declare` 见
      // `Self::declare_ends_statement`）：`namespace`、`module`、`type` 之后不是名称时报缺少名称。
      DeclarationStart::Expression => match word {
        "namespace" | "module" | "type" => self.error(ParseErrorKind::InvalidDeclarationName),
        _ => self.fail(error),
      },
      DeclarationStart::Declaration { modifiers, kind } => {
        let body_kind = match position {
          StatementPosition::ListItem(body_kind) => body_kind,
          _ => BodyKind::Block,
        };
        self.fail(self.statement_modifier_error(start, &modifiers, kind, body_kind))
      }
      DeclarationStart::Invalid(error) => self.fail(error),
    }
  }

  /// TypeScript：表达式语句只是一个 `declare`，之后不能插入分号，而 tsc 不把它当作声明的开头
  /// （parser.go `scanStartOfDeclaration`）。`parseErrorForMissingSemicolonAfter` 认为 `declare`
  /// 开始的声明解析失败时已经报过错，不再报错，语句就此结束，例如 `declare foo;` 是两条表达式语句，
  /// `declare module {}` 之后的 `module {}` 再报缺少名称。tsc 比较解码后的名称，`de\u0063lare` 相同。
  ///
  /// 扫描跳过 `declare` 后从当前 token 继续，所以从当前 token 开始的扫描结论相同。记下它，
  /// `declare declare …` 才不会在每条语句的开头都扫描到末尾。
  #[cold]
  fn declare_ends_statement(&mut self, expression: NodeId) -> bool {
    let ends = matches!(
      self.ast.data(expression),
      NodeData::Identifier { text } if self.ast.text(text) == "declare"
    ) && matches!(
      self.scan_declaration_start(self.ast.span(expression).start),
      DeclarationStart::Expression
    );
    if ends {
      self.state.expression_statement = self.state.current_token.span.start;
    }
    ends
  }

  /// ES2026 §14.2 Block：`{ StatementList? }`。与表达式和其他嵌套语句共用嵌套深度计数，
  /// 深层嵌套的块不会耗尽线程栈。
  ///
  /// 块是词法作用域：§14.2.1 的 LexicallyDeclaredNames 早期错误在块结束时检查，块内的
  /// var 名继续参与外层的检查（见 `scope` 模块）。
  fn block_statement(&mut self) -> Result<NodeId, Failed> {
    self.with_nesting_depth(|parser| {
      let start = parser.expect(TokenKind::LBrace)?.start;
      let top = parser.scratch.list.len();
      let scope = parser.enter_scope();
      parser.statement_list(BodyKind::Block)?;
      parser.exit_block_scope(scope)?;
      parser.close_brace()?;
      let body = parser.flush_list(top);
      Ok(parser.finish(start, NodeData::BlockStatement { body }))
    })
  }

  /// ES2026 §14.6 IfStatement：`if ( Expression ) Statement [else Statement]`。
  ///
  /// `else` 与最近的 `if` 配对：解析 consequent 时，内层的 `if` 已经消费了它后面的 `else`。
  /// TypeScript main `tsc/internal/parser/parser.go` 的 `parseIfStatement`。
  fn if_statement(&mut self) -> Result<NodeId, Failed> {
    self.with_nesting_depth(|parser| {
      let start = parser.expect(TokenKind::If)?.start;
      let test = parser.parenthesized_condition()?;
      let consequent = parser.statement(StatementPosition::IfClause)?;
      let alternate = if parser.state.current_token.kind == TokenKind::Else {
        parser.advance()?;
        Some(parser.statement(StatementPosition::IfClause)?)
      } else {
        None
      };
      Ok(parser.finish(
        start,
        NodeData::IfStatement {
          test,
          consequent,
          alternate,
        },
      ))
    })
  }

  /// ES2026 §14.7.3 WhileStatement：`while ( Expression ) Statement`。
  fn while_statement(&mut self) -> Result<NodeId, Failed> {
    self.with_nesting_depth(|parser| {
      let start = parser.expect(TokenKind::While)?.start;
      let test = parser.parenthesized_condition()?;
      let body = parser.loop_body()?;
      Ok(parser.finish(start, NodeData::WhileStatement { test, body }))
    })
  }

  /// ES2026 §14.11 WithStatement：`with ( Expression ) Statement`。
  ///
  /// - §14.11.1：严格模式代码中是语法错误，在 `with` 处立即报告。TypeScript 的 binder
  ///   `checkStrictModeWithStatement` 不判断严格性，总是对首个 token 报 TS1101，与 TS 始终严格
  ///   一致；binder 诊断只在没有解析错误时出现，验收只要求拒绝，所以提前报告不改变结果。
  /// - §14.11.1：IsLabelledFunction(Statement) 为真是语法错误，体按 [`StatementPosition::Body`]
  ///   解析。
  /// - `with` 不建立词法作用域，也不改变循环、`switch` 与标签上下文。
  ///
  /// TypeScript main `tsc/internal/parser/parser.go` 的 `parseWithStatement`。
  fn with_statement(&mut self) -> Result<NodeId, Failed> {
    if self.strict() {
      self.report_here(ParseErrorKind::WithInStrictMode)?;
    }
    self.with_nesting_depth(|parser| {
      let start = parser.expect(TokenKind::With)?.start;
      let object = parser.parenthesized_condition()?;
      let body = parser.statement(StatementPosition::Body)?;
      Ok(parser.finish(start, NodeData::WithStatement { object, body }))
    })
  }

  /// ES2026 §14.7.2 DoWhileStatement：`do Statement while ( Expression ) ;`。
  ///
  /// 结尾的分号总可以省略：§12.10.1 规则 1 的第三种情况在 `)` 之后为 do-while 插入分号，
  /// 不要求换行，所以 `do ; while (0) x` 合法。TypeScript main `parseDoStatement` 同样用
  /// `parseOptional(SemicolonToken)`。插入的分号不占源码，语句结束于 `)`。
  fn do_while_statement(&mut self) -> Result<NodeId, Failed> {
    self.with_nesting_depth(|parser| {
      let start = parser.expect(TokenKind::Do)?.start;
      let body = parser.loop_body()?;
      parser.expect(TokenKind::While)?;
      let test = parser.parenthesized_condition()?;
      if parser.state.current_token.kind == TokenKind::Semi {
        parser.advance()?;
      }
      Ok(parser.finish(start, NodeData::DoWhileStatement { body, test }))
    })
  }

  /// 解析 `( Expression )`，返回其中的表达式。
  ///
  /// 条件后的 `)` 与其他表达式后的 `)` 一样由 [`Self::expect_after_expression`] 判定。
  fn parenthesized_condition(&mut self) -> Result<NodeId, Failed> {
    self.expect(TokenKind::LParen)?;
    let test = self.expression()?;
    self.expect_after_expression(TokenKind::RParen)?;
    Ok(test)
  }

  /// 在循环上下文中解析循环体，结束后恢复外层上下文。
  fn loop_body(&mut self) -> Result<NodeId, Failed> {
    self.with_context(self.state.context.with(Context::ITERATION), |parser| {
      parser.statement(StatementPosition::Body)
    })
  }

  /// ES2026 §14.14 ThrowStatement：`throw [no LineTerminator here] Expression ;`。
  ///
  /// 换行之后不能插入分号结束 `throw`，因为表达式不可省略；tsc 在这里生成缺失的标识符，
  /// 由 checker 的 `checkThrowStatement` 在 `throw` 结束处报 TS1142（语法诊断）。
  fn throw_statement(&mut self) -> Result<NodeId, Failed> {
    let keyword = self.expect(TokenKind::Throw)?;
    if self.state.current_token.line_break_before {
      return Err(self.fail(ParseError {
        offset: keyword.end,
        kind: ParseErrorKind::LineBreakAfterThrow,
      }));
    }
    let argument = self.expression()?;
    self.statement_semicolon()?;
    Ok(self.finish(keyword.start, NodeData::ThrowStatement { argument }))
  }

  /// ES2026 §14.16 DebuggerStatement：`debugger ;`。
  fn debugger_statement(&mut self) -> Result<NodeId, Failed> {
    let keyword = self.expect(TokenKind::Debugger)?;
    self.statement_semicolon()?;
    Ok(self.finish(keyword.start, NodeData::DebuggerStatement))
  }

  /// ES2026 §14.8 ContinueStatement 与 §14.9 BreakStatement。
  ///
  /// `break [no LineTerminator here] LabelIdentifier ;`：同一行的名称是标签；换行之后自动插入
  /// 分号，下一行是新语句。
  ///
  /// 早期错误（§14.8.1、§14.9.1）：
  /// - 不带标签的 `continue` 只能在循环内（[`Context::ITERATION`]），`break` 只能在循环或
  ///   `switch` 内（另看 [`Context::SWITCH`]）。
  /// - `break label` 的标签必须标记外层语句，`continue label` 的标签必须属于外层循环的 label set。
  ///   外层标签数不超过嵌套深度上限，线性查找。
  /// - 两者都不能跨越函数边界。
  ///
  /// TypeScript main `tsc/internal/checker/grammarchecks.go` 的
  /// `checkGrammarBreakOrContinueStatement` 报 TS1104、TS1105、TS1107、TS1115、TS1116，规则相同，
  /// 位置都是语句本身。
  fn break_or_continue_statement(&mut self) -> Result<NodeId, Failed> {
    let keyword = self.state.current_token;
    let is_break = keyword.kind == TokenKind::Break;
    self.advance()?;
    let token = self.state.current_token;
    let label = if !token.line_break_before
      && matches!(
        token.kind,
        TokenKind::Ident | TokenKind::Yield | TokenKind::Await
      ) {
      Some(self.label_identifier()?)
    } else {
      None
    };
    let valid = match label {
      Some(label) => {
        let name = self.ast.identifier_name(label);
        self.scratch.labels[self.state.label_base..]
          .iter()
          .rev()
          .find(|outer| self.ast.identifier_name(outer.label) == name)
          .is_some_and(|outer| is_break || outer.iteration)
      }
      None => {
        self.state.context.contains(Context::ITERATION)
          || (is_break && self.state.context.contains(Context::SWITCH))
      }
    };
    if !valid {
      self.report(ParseError {
        offset: keyword.span.start,
        kind: match (is_break, label.is_some()) {
          (true, false) => ParseErrorKind::BreakOutsideIteration,
          (false, false) => ParseErrorKind::ContinueOutsideIteration,
          (true, true) => ParseErrorKind::UndefinedBreakTarget,
          (false, true) => ParseErrorKind::UndefinedContinueTarget,
        },
      })?;
    }
    self.statement_semicolon()?;
    let data = if is_break {
      NodeData::BreakStatement { label }
    } else {
      NodeData::ContinueStatement { label }
    };
    Ok(self.finish(keyword.span.start, data))
  }

  fn return_statement(&mut self) -> Result<NodeId, Failed> {
    let keyword = self.expect(TokenKind::Return)?;
    let token = self.state.current_token;
    // `return [no LineTerminator here] Expression` 是受限产生式：换行后不再解析返回值
    let argument = if token.line_break_before
      || matches!(
        token.kind,
        TokenKind::Semi | TokenKind::RBrace | TokenKind::Eof
      ) {
      None
    } else {
      Some(self.expression()?)
    };
    self.statement_semicolon()?;
    Ok(self.finish(keyword.start, NodeData::ReturnStatement { argument }))
  }

  /// 结束一条以分号结尾的语句。
  ///
  /// 遇到显式的 `;` 时消费它。在 `}`、源码末尾或换行之前自动插入分号（ES2026 §12.10.1
  /// 规则 1、2），不消费 token；插入的分号不占源码。两种情况下 [`Self::finish`] 都以最后一个
  /// 已消费 token 的结尾作为语句结尾。
  ///
  /// 能延续表达式的 token（运算符、`?`、`,`、赋值运算符等）已经被表达式解析消费，
  /// 其余 token 不能出现在这里。带恢复时语句到此为止，从这个 token 开始下一条。
  pub(super) fn statement_semicolon(&mut self) -> Result<(), Failed> {
    if !TOKENS {
      return self.semicolon();
    }
    match self.semicolon() {
      Ok(()) => Ok(()),
      Err(failed) => self.tolerate(failed),
    }
  }

  /// [`Self::statement_semicolon`]，带恢复时也返回缺少分号的错误，由调用方决定怎样报告。
  #[cfg_attr(not(debug_assertions), inline(always))]
  fn semicolon(&mut self) -> Result<(), Failed> {
    let token = self.state.current_token;
    if token.kind == TokenKind::Semi {
      return self.advance_past_separator();
    }
    if matches!(token.kind, TokenKind::RBrace | TokenKind::Eof) || token.line_break_before {
      return Ok(());
    }
    Err(self.unexpected_after_expression(TokenKind::Semi))
  }
}
