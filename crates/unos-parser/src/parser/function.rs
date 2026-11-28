use super::{
  Language, NameRole, ParseError, ParseErrorKind, Parser, SourceType, StatementList, TokenKind,
  UnsupportedSyntax, is_name_token, validate_name,
};
use crate::ast::{NodeData, NodeId, NodeRange, Span};

/// 检查参数重名时，不超过这个长度的参数列表逐对比较，更长的列表改用排序。
///
/// 常见函数只有几个参数，逐对比较省掉了排序的固定开销。release 构建下用 `bench_parse` 交替运行 9 轮：
/// `function f(a, b, c) { return a; }` × 20 000 按 Module 解析，从 7.138 ms 降到 6.848 ms；
/// 同一输入按 Script 解析（不检查重名）约 6.4–6.5 ms，查重开销从约 0.71 ms 降到约 0.35 ms。
/// 同时去掉了 `check_duplicate_parameters` 上的 `#[cold]`：Module 代码里每个函数都会调用它。
pub(super) const SHORT_PARAMETER_LIST: usize = 8;

impl Parser<'_, '_> {
  pub(super) fn function_declaration(&mut self) -> Result<NodeId, ParseError> {
    let start = self.expect(TokenKind::Function)?.start;
    if self.current_token.kind == TokenKind::Star {
      return Err(self.unsupported(UnsupportedSyntax::GeneratorDeclaration));
    }
    // 函数名属于外层作用域，按外层的名称规则校验；参数和函数体在函数内的规则下解析。
    let name = self.identifier(NameRole::Binding)?;
    // 顶层函数声明在 Script 中按 var 名处理（ES2026 §16.1.1 的 TopLevelVarDeclaredNames），
    // 在 Module 中是词法名（§16.2.1.1 的 LexicallyDeclaredNames 包含 HoistableDeclaration）。
    self.declare(name, self.options.source_type == SourceType::Module);
    // parser.go 的 `parseFunctionDeclaration` 调用 `parseTypeParameters`。
    if self.current_token.kind == TokenKind::Less && self.options.language == Language::TypeScript {
      return Err(self.unsupported(UnsupportedSyntax::TypeParameters));
    }
    let (parameters, body, end) = self.in_function(Self::parameters_and_body)?;
    Ok(self.ast.add_node(
      NodeData::FunctionDeclaration {
        name,
        parameters,
        body,
      },
      Span { start, end },
    ))
  }

  /// 在函数的名称规则下运行 `parse`，结束后恢复外层规则。
  fn in_function<T>(
    &mut self,
    parse: impl FnOnce(&mut Self) -> Result<T, ParseError>,
  ) -> Result<T, ParseError> {
    let outer = (
      self.name_context,
      self.in_function,
      self.in_iteration,
      self.in_switch,
      self.label_base,
    );
    self.in_function = true;
    // `break`、`continue` 不能跨越函数边界（ES2026 §14.8.1、§14.9.1 的
    // ContainsUndefinedContinueTarget / ContainsUndefinedBreakTarget 不进入函数体），
    // 外层的标签也不参与 §14.13.1 ContainsDuplicateLabels 的检查。
    self.in_iteration = false;
    self.in_switch = false;
    self.label_base = self.labels.len();
    if self.options.language == Language::TypeScript {
      // TypeScript 只在模块顶层保留 `await`（binder.go 的 checkContextualIdentifier 与
      // ast/utilities.go 的 IsInTopLevelContext）；普通函数的参数和函数体不在 await 上下文中。
      // JavaScript 的 Module 中 `await` 处处保留（ES2026 §13.1.1），无需改动。
      self.name_context.await_reserved = false;
    }
    let result = parse(self);
    (
      self.name_context,
      self.in_function,
      self.in_iteration,
      self.in_switch,
      self.label_base,
    ) = outer;
    result
  }

  /// 解析 `(参数) { 函数体 }`，返回参数列表、函数体语句列表和右花括号的结束位置。
  fn parameters_and_body(&mut self) -> Result<(NodeRange, NodeRange, u32), ParseError> {
    self.expect(TokenKind::LParen)?;
    let typescript = self.options.language == Language::TypeScript;
    let top = self.list_scratch.len();
    if self.current_token.kind != TokenKind::RParen {
      loop {
        let parameter = self.parameter()?;
        self.list_scratch.push(parameter);
        if self.current_token.kind != TokenKind::Comma {
          break;
        }
        self.advance()?;
      }
    }
    match self.current_token.kind {
      // 参数默认值
      TokenKind::Equal => {
        return Err(self.unsupported(UnsupportedSyntax::Parameter(TokenKind::Equal)));
      }
      TokenKind::Colon if typescript => {
        return Err(self.unsupported(UnsupportedSyntax::TypeAnnotation));
      }
      // 可选参数 `a?`（TypeScript main `parser.go` 的 `parseParameterEx` 读取 QuestionToken）
      TokenKind::Question if typescript => {
        return Err(self.unsupported(UnsupportedSyntax::Parameter(TokenKind::Question)));
      }
      _ => {}
    }
    self.expect(TokenKind::RParen)?;
    if !typescript && self.name_context.strict {
      self.check_duplicate_parameters(top)?;
    }
    let parameters = self.flush_list(top);
    if typescript {
      let token = self.current_token;
      match token.kind {
        // 返回类型注解
        TokenKind::Colon => return Err(self.unsupported(UnsupportedSyntax::TypeAnnotation)),
        // 没有函数体的重载签名，分号也可以由换行或源码末尾自动插入
        TokenKind::Semi | TokenKind::Eof => {
          return Err(self.unsupported(UnsupportedSyntax::FunctionOverload));
        }
        kind if token.line_break_before && kind != TokenKind::LBrace => {
          return Err(self.unsupported(UnsupportedSyntax::FunctionOverload));
        }
        _ => {}
      }
    }
    self.expect(TokenKind::LBrace)?;
    // 参数名按 var 名进入函数作用域：函数体的词法名不能与之同名（ES2026 §15.2.1）。
    let scope = self.enter_scope();
    for i in 0..self.ast.children(parameters).len() {
      let parameter = self.ast.children(parameters)[i];
      self.declare(parameter, false);
    }
    // 参数列表已截断回 top，函数体从同一位置开始收集。
    self.statement_list(StatementList::FunctionBody)?;
    self.exit_function_scope(scope)?;
    let end = self.expect(TokenKind::RBrace)?.end;
    let body = self.flush_list(top);
    Ok((parameters, body, end))
  }

  /// 严格模式代码中，参数列表 `list_scratch[top..]` 不能有重名（ES2026 §15.2.1 把
  /// UniqueFormalParameters 的早期错误应用到严格模式的 FormalParameters，见 §15.1.1）。
  ///
  /// 不超过 [`SHORT_PARAMETER_LIST`] 个参数时逐对比较，更长的列表按名称排序后比较相邻项，
  /// 避免逐对比较的二次复杂度。排序在 `list_scratch` 末尾的一份副本上进行，检查完截断回原长度，
  /// 不另外分配内存。有多组重名时报告源码中最早出现的第二个同名参数。
  fn check_duplicate_parameters(&mut self, top: usize) -> Result<(), ParseError> {
    let ast = &self.ast;
    let name = |id: NodeId| match ast.data(id) {
      NodeData::Identifier { text } => ast.text(text),
      other => unreachable!("parameters are identifiers, got {other:?}"),
    };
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

  /// 解析一个参数。当前只支持标识符；完整语法中其他合法的参数开头报尚未支持。
  fn parameter(&mut self) -> Result<NodeId, ParseError> {
    match self.current_token.kind {
      TokenKind::LBrace | TokenKind::LBracket => {
        Err(self.unsupported(UnsupportedSyntax::BindingPattern))
      }
      // 只在逗号之后到达这里：尾逗号（ES2026 §15.1 FormalParameters）
      TokenKind::RParen => Err(self.unsupported(UnsupportedSyntax::Parameter(TokenKind::RParen))),
      // TypeScript 的 `this` 参数
      TokenKind::This if self.options.language == Language::TypeScript => {
        Err(self.unsupported(UnsupportedSyntax::Parameter(TokenKind::This)))
      }
      TokenKind::Ident
        if self.options.language == Language::TypeScript && self.at_parameter_modifier() =>
      {
        Err(self.unsupported(UnsupportedSyntax::Parameter(TokenKind::Ident)))
      }
      _ => self.identifier(NameRole::Binding),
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
        && (next.contains_escape
          || validate_name(name, NameRole::Binding, self.name_context).is_ok())
    })
  }
}
