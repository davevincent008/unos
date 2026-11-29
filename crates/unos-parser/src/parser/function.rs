use super::{
  Context, NameRole, ParseError, ParseErrorKind, Parser, SourceType, StatementList, TokenKind,
  UnsupportedSyntax, is_name_token, validate_name,
};
use crate::ast::{FunctionFlags, NodeData, NodeId, NodeRange};

/// 检查参数重名时，不超过这个长度的参数列表逐对比较，更长的列表改用排序。
///
/// 常见函数只有几个参数，逐对比较省掉了排序的固定开销。release 构建下用 `bench_parse` 交替运行 9 轮：
/// `function f(a, b, c) { return a; }` × 20 000 按 Module 解析，从 7.138 ms 降到 6.848 ms；
/// 同一输入按 Script 解析（不检查重名）约 6.4–6.5 ms，查重开销从约 0.71 ms 降到约 0.35 ms。
/// 同时去掉了 `check_duplicate_parameters` 上的 `#[cold]`：Module 代码里每个函数都会调用它。
pub(super) const SHORT_PARAMETER_LIST: usize = 8;

impl<const CHECK: bool> Parser<'_, '_, CHECK> {
  pub(super) fn function_declaration(&mut self) -> Result<NodeId, ParseError> {
    let start = self.expect(TokenKind::Function)?.start;
    if self.current_token.kind == TokenKind::Star {
      return Err(self.unsupported(UnsupportedSyntax::Generator));
    }
    // 函数名属于外层作用域，按外层的名称规则校验；参数和函数体在函数内的规则下解析。
    let name = self.identifier(NameRole::Binding)?;
    // 顶层函数声明在 Script 中按 var 名处理（ES2026 §16.1.1 的 TopLevelVarDeclaredNames），
    // 在 Module 中是词法名（§16.2.1.1 的 LexicallyDeclaredNames 包含 HoistableDeclaration）。
    let module = self.options.source_type == SourceType::Module;
    self.scope_rules |= module;
    self.declare(name, module);
    // parser.go 的 `parseFunctionDeclaration` 调用 `parseTypeParameters`。
    if self.current_token.kind == TokenKind::Less && self.is_ts() {
      return Err(self.unsupported(UnsupportedSyntax::TypeParameters));
    }
    let (parameters, body) = self.in_function(FunctionFlags::NONE, |parser| {
      parser.parameters_and_body(true, false)
    })?;
    Ok(self.finish(
      start,
      NodeData::FunctionDeclaration {
        name,
        parameters,
        body,
      },
    ))
  }

  /// ES2026 §15.2 FunctionExpression 与 §15.8 AsyncFunctionExpression。当前 token 是 `function`，
  /// `start` 是表达式的起点（`async` 或 `function`）。
  ///
  /// 名称只在函数自身的作用域中绑定，不声明到外层；它按函数内的上下文校验：普通函数表达式的
  /// 名称是 `BindingIdentifier[~Yield, ~Await]`，async 函数表达式的是 `[~Yield, +Await]`，
  /// 所以 `(function await() {})` 在 Script 中合法，`(async function await() {})` 不合法。
  pub(super) fn function_expression(
    &mut self,
    start: u32,
    flags: FunctionFlags,
  ) -> Result<NodeId, ParseError> {
    self.expect(TokenKind::Function)?;
    if self.current_token.kind == TokenKind::Star {
      return Err(self.unsupported(UnsupportedSyntax::Generator));
    }
    let (name, parameters, body) = self.in_function(flags, |parser| {
      let name = if is_name_token(parser.current_token.kind) {
        Some(parser.identifier(NameRole::Binding)?)
      } else {
        None
      };
      // parser.go 的 `parseFunctionExpression` 调用 `parseTypeParameters`。
      if parser.current_token.kind == TokenKind::Less && parser.is_ts() {
        return Err(parser.unsupported(UnsupportedSyntax::TypeParameters));
      }
      let (parameters, body) = parser.parameters_and_body(false, false)?;
      Ok((name, parameters, body))
    })?;
    Ok(self.finish(
      start,
      NodeData::FunctionExpression {
        name,
        parameters,
        body,
        flags,
      },
    ))
  }

  /// 在函数的名称规则下运行 `parse`，结束后恢复外层规则。`flags` 含 `async` 时函数体在
  /// `[Await]` 中（ES2026 §15.8 AsyncFunctionBody、§15.9 AsyncConciseBody）。
  pub(super) fn in_function<T>(
    &mut self,
    flags: FunctionFlags,
    parse: impl FnOnce(&mut Self) -> Result<T, ParseError>,
  ) -> Result<T, ParseError> {
    // 函数边界只保留严格模式与 JavaScript Module 两位，再设置 FUNCTION：
    // - `break`、`continue` 不能跨越函数边界（ES2026 §14.8.1、§14.9.1 的
    //   ContainsUndefinedContinueTarget / ContainsUndefinedBreakTarget 不进入函数体）。
    // - 参数与函数体回到 `[+In]`；普通函数不在 `[Await]`、`[Yield]` 中。JavaScript Module 中
    //   `await` 仍是保留字（`Context::MODULE`），TypeScript 的函数内可以用作名称。
    // - 外层的标签不参与 §14.13.1 ContainsDuplicateLabels 的检查。
    let mut inner = self
      .context
      .only(Context::STRICT.with(Context::MODULE))
      .with(Context::FUNCTION);
    if flags.is_async() {
      inner = inner.with(Context::AWAIT);
    }
    let label_base = std::mem::replace(&mut self.label_base, self.labels.len());
    let result = self.with_context(inner, parse);
    self.label_base = label_base;
    result
  }

  /// 解析 `(参数) { 函数体 }`，返回参数列表和函数体语句列表。
  ///
  /// `declaration` 为真时是函数声明：TypeScript 中没有函数体的重载签名只能是声明
  /// （parser.go 的 `parseFunctionBlockOrSemicolon`）；函数表达式必须有函数体。`unique` 为真时
  /// 参数是 UniqueFormalParameters（方法），不论严格性都不能重名。
  ///
  /// 参数列表允许尾逗号，剩余参数之后除外（ES2026 §15.1 FormalParameters）。
  pub(super) fn parameters_and_body(
    &mut self,
    declaration: bool,
    unique: bool,
  ) -> Result<(NodeRange, NodeRange), ParseError> {
    self.expect(TokenKind::LParen)?;
    let typescript = self.is_ts();
    let top = self.list_scratch.len();
    while self.current_token.kind != TokenKind::RParen {
      let parameter = self.parameter()?;
      self.list_scratch.push(parameter);
      match self.current_token.kind {
        TokenKind::Comma => self.advance()?,
        TokenKind::Colon if typescript => {
          return Err(self.unsupported(UnsupportedSyntax::TypeAnnotation));
        }
        // 可选参数 `a?`（TypeScript main `parser.go` 的 `parseParameterEx` 读取 QuestionToken）
        TokenKind::Question if typescript => {
          return Err(self.unsupported(UnsupportedSyntax::Parameter(TokenKind::Question)));
        }
        _ => break,
      }
    }
    self.expect(TokenKind::RParen)?;
    // ES2026 §15.1.1：非简单参数列表（§15.1.3 IsSimpleParameterList）总是不能重名，严格模式
    // 与 UniqueFormalParameters 也不能。TypeScript 的重名是 binder 的 TS2300，不是语法诊断。
    if !typescript {
      let simple = self.list_scratch[top..]
        .iter()
        .all(|&id| matches!(self.ast.data(id), NodeData::Identifier { .. }));
      if !simple {
        self.check_duplicate_bound_names(top)?;
      } else if unique || self.strict() {
        self.check_duplicate_parameters(top)?;
      }
    }
    let parameters = self.flush_list(top);
    if typescript {
      let token = self.current_token;
      match token.kind {
        // 返回类型注解
        TokenKind::Colon => return Err(self.unsupported(UnsupportedSyntax::TypeAnnotation)),
        // 没有函数体的重载签名，分号也可以由换行或源码末尾自动插入
        TokenKind::Semi | TokenKind::Eof if declaration => {
          return Err(self.unsupported(UnsupportedSyntax::FunctionOverload));
        }
        kind if declaration && token.line_break_before && kind != TokenKind::LBrace => {
          return Err(self.unsupported(UnsupportedSyntax::FunctionOverload));
        }
        _ => {}
      }
    }
    self.expect(TokenKind::LBrace)?;
    let body = self.function_body(parameters)?;
    Ok((parameters, body))
  }

  /// `list_scratch[top..]` 中各参数的绑定名不能重名：先把名称收集到暂存栈末尾，查完截断。
  pub(super) fn check_duplicate_bound_names(&mut self, top: usize) -> Result<(), ParseError> {
    let end = self.list_scratch.len();
    for i in top..end {
      let parameter = self.list_scratch[i];
      self.push_bound_names(parameter);
    }
    let result = self.check_duplicate_parameters(end);
    self.list_scratch.truncate(end);
    result
  }

  /// `{` 之后的函数体，直到并消费 `}`，返回语句列表。函数声明、函数表达式、方法和箭头函数的
  /// `{ … }` 体共用。
  ///
  /// 参数的绑定名按 var 名进入函数作用域：函数体的词法名不能与之同名（ES2026 §15.2.1、
  /// §15.3.1）。参数列表不是简单参数列表时，函数体的指令序言不能含 `"use strict"`，严格代码中
  /// 也要扫描序言（见 [`StatementList::NonSimpleFunctionBody`]）。
  pub(super) fn function_body(&mut self, parameters: NodeRange) -> Result<NodeRange, ParseError> {
    let scope = self.enter_scope();
    let mut simple = true;
    for i in 0..self.ast.children(parameters).len() {
      let parameter = self.ast.children(parameters)[i];
      if matches!(self.ast.data(parameter), NodeData::Identifier { .. }) {
        self.declare(parameter, false);
        continue;
      }
      simple = false;
      if self.checks_redeclaration() {
        let names = self.list_scratch.len();
        self.push_bound_names(parameter);
        for j in names..self.list_scratch.len() {
          let name = self.list_scratch[j];
          self.declare(name, false);
        }
        self.list_scratch.truncate(names);
      }
    }
    let top = self.list_scratch.len();
    let list = if simple {
      StatementList::FunctionBody
    } else {
      StatementList::NonSimpleFunctionBody
    };
    self.statement_list(list)?;
    self.exit_function_scope(scope)?;
    self.expect(TokenKind::RBrace)?;
    Ok(self.flush_list(top))
  }

  /// 严格模式代码中，参数列表 `list_scratch[top..]` 不能有重名（ES2026 §15.2.1 把
  /// UniqueFormalParameters 的早期错误应用到严格模式的 FormalParameters，见 §15.1.1）。
  ///
  /// 不超过 [`SHORT_PARAMETER_LIST`] 个参数时逐对比较，更长的列表按名称排序后比较相邻项，
  /// 避免逐对比较的二次复杂度。排序在 `list_scratch` 末尾的一份副本上进行，检查完截断回原长度，
  /// 不另外分配内存。有多组重名时报告源码中最早出现的第二个同名参数。
  pub(super) fn check_duplicate_parameters(&mut self, top: usize) -> Result<(), ParseError> {
    let ast = &self.ast;
    let name = |id: NodeId| ast.identifier_name(id);
    let params = &self.list_scratch[top..];
    let duplicate = if params.len() <= SHORT_PARAMETER_LIST {
      // 按源码顺序找第一个与前面某个参数同名的参数
      params.iter().enumerate().find_map(|(i, &id)| {
        params[..i]
          .iter()
          .any(|&p| name(p) == name(id))
          .then_some(id)
      })
    } else {
      let end = self.list_scratch.len();
      self.list_scratch.extend_from_within(top..end);
      let names = &mut self.list_scratch[end..];
      // 节点编号按源码顺序递增，同名参数因此按出现顺序排列
      names.sort_unstable_by(|&a, &b| name(a).cmp(name(b)).then(a.index().cmp(&b.index())));
      let duplicate = names
        .windows(2)
        .filter(|pair| name(pair[0]) == name(pair[1]))
        .map(|pair| pair[1])
        .min_by_key(|id| id.index());
      self.list_scratch.truncate(end);
      duplicate
    };
    match duplicate {
      Some(id) => Err(ParseError {
        offset: ast.span(id).start as usize,
        kind: ParseErrorKind::DuplicateParameter {
          name: name(id).to_owned(),
        },
      }),
      None => Ok(()),
    }
  }

  /// 解析一个参数：BindingElement（标识符或绑定模式，可带默认值）或剩余参数
  /// （ES2026 §15.1 FormalParameter、FunctionRestParameter）。
  fn parameter(&mut self) -> Result<NodeId, ParseError> {
    match self.current_token.kind {
      TokenKind::DotDotDot => {
        let rest = self.binding_rest_element(false)?;
        if self.is_ts() && self.current_token.kind == TokenKind::Colon {
          return Err(self.unsupported(UnsupportedSyntax::TypeAnnotation));
        }
        self.check_rest_is_last(rest)?;
        Ok(rest)
      }
      // TypeScript 的 `this` 参数
      TokenKind::This if self.is_ts() => {
        Err(self.unsupported(UnsupportedSyntax::Parameter(TokenKind::This)))
      }
      TokenKind::Ident if self.is_ts() && self.at_parameter_modifier() => {
        Err(self.unsupported(UnsupportedSyntax::Parameter(TokenKind::Ident)))
      }
      _ => self.binding_element(),
    }
  }

  /// 当前 token 是否为参数属性的修饰符，后面在同一行紧跟参数名或另一个修饰符。
  ///
  /// 构造函数之外的参数属性只有 checker.go 的 `checkParameter` 报告 TS2369，不是语法诊断。
  /// 后面的名称必须能作绑定名：`public {a}`、`readonly public a` 等由 grammarchecks.go 报告
  /// 语法诊断，仍按语法错误处理。含转义的名称不在这里解码，视为可以。
  pub(super) fn at_parameter_modifier(&self) -> bool {
    if !matches!(
      self.ast.source_text(self.current_token.span),
      "public" | "private" | "protected" | "readonly" | "override"
    ) {
      return false;
    }
    self.peek_token().is_ok_and(|next| {
      let name = self.ast.source_text(next.span);
      !next.line_break_before
        && is_name_token(next.kind)
        && (next.contains_escape || validate_name(name, NameRole::Binding, self.context).is_ok())
    })
  }
}
