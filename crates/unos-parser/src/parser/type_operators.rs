//! TypeScript 的复合类型：函数与构造类型、条件类型与 `infer`、类型运算符、映射类型、`typeof`、
//! `import()` 与类型谓词。对应 TypeScript main `tsc/internal/parser/parser.go` 中 `parseType`、
//! `parseTypeOperatorOrHigher`、`parseNonArrayType` 调用的各函数，以及 `tsc/internal/checker` 对它们的
//! 语法检查。类型的骨架在 [`types`](super::types)。

use super::identifier::Contextual;
use super::type_members::{can_follow_modifier, is_identifier, is_modifier_kind};
use super::types::EntityName;
use super::{Context, Failed, NameRole, ParseErrorKind, Parser, TokenKind, is_name_token};
use crate::ast::{
  KeywordTypeKind, MappedTypeModifier, NodeData, NodeId, TypeOperatorKind, TypeParameterFlags,
};
use crate::parser::lexer::Lexer;

impl<const CHECK: bool> Parser<'_, '_, CHECK> {
  /// 当前 token 是否开始函数类型或构造类型（parser.go `isStartOfFunctionTypeOrConstructorType`）。
  pub(super) fn at_function_type(&self) -> Result<bool, Failed> {
    Ok(match self.state.current_token.kind {
      TokenKind::Less | TokenKind::New => true,
      // 扫描出错时按括号类型解析，由正常解析在同一位置报告。
      TokenKind::LParen => starts_function_parameters(self.lexer.clone()),
      _ => self.at_contextual(Contextual::Abstract) && self.peek_token()?.kind == TokenKind::New,
    })
  }

  /// `<T>(parameters) => R`、`new (…) => R` 与 `abstract new (…) => R`（parser.go
  /// `parseFunctionOrConstructorType`）。同接口的签名，参数不在 `[Yield]`、`[Await]` 中解析。
  #[inline(never)]
  pub(super) fn function_type(&mut self) -> Result<NodeId, Failed> {
    let start = self.state.current_token.span.start;
    let is_abstract = self.state.current_token.kind == TokenKind::Ident;
    if is_abstract {
      self.advance()?;
    }
    let constructor = self.state.current_token.kind == TokenKind::New;
    if constructor {
      self.advance()?;
    }
    let context = self
      .state
      .context
      .without(Context::AWAIT.with(Context::YIELD));
    let (parameters, flags) =
      self.with_context(context, |parser| parser.signature(TokenKind::Arrow))?;
    Ok(self.finish(
      start,
      if constructor {
        NodeData::ConstructorType {
          parameters,
          flags,
          is_abstract,
        }
      } else {
        NodeData::FunctionType { parameters, flags }
      },
    ))
  }

  /// 刚解析的类型之后是否接条件类型的 `extends`（须在同一行），或 [`Self::infer_type`] 已读过
  /// `extends` 类型、当前 token 是其后的 `?`。
  pub(super) fn at_conditional_type(&self) -> bool {
    let token = self.state.current_token;
    if token.kind == TokenKind::Question {
      return self.state.pending_extends.is_some();
    }
    token.kind == TokenKind::Extends
      && !token.line_break_before
      && !self.state.context.contains(Context::NO_CONDITIONAL_TYPE)
  }

  /// `check extends E ? T : F`（parser.go `parseType`），调用方已用 [`Self::at_conditional_type`]
  /// 确认。
  ///
  /// `F` 又是条件类型时在同一层循环中接上，不累计嵌套深度：各层的 `check`、`E`、`T` 压入
  /// `scratch.list`，最后从右向左建节点。
  #[inline(never)]
  pub(super) fn conditional_type(&mut self, mut check: NodeId) -> Result<NodeId, Failed> {
    let top = self.scratch.list.len();
    let mut result = loop {
      let extends = match self.state.pending_extends.take() {
        Some(extends) => extends,
        None => {
          self.advance()?;
          let context = self
            .state
            .context
            .with(Context::NO_CONDITIONAL_TYPE.with(Context::CONDITIONAL_EXTENDS));
          self.with_context(context, Self::ts_type)?
        }
      };
      self.expect(TokenKind::Question)?;
      let true_type = self.ts_type()?;
      self.expect(TokenKind::Colon)?;
      self
        .scratch
        .list
        .extend_from_slice(&[check, extends, true_type]);
      let false_type = self.non_conditional_type()?;
      if !self.at_conditional_type() {
        break false_type;
      }
      check = false_type;
    };
    while self.scratch.list.len() > top {
      let at = self.scratch.list.len() - 3;
      let (check, extends, true_type) = (
        self.scratch.list[at],
        self.scratch.list[at + 1],
        self.scratch.list[at + 2],
      );
      self.scratch.list.truncate(at);
      result = self.finish(
        self.ast.span(check).start,
        NodeData::ConditionalType {
          check,
          extends,
          true_type,
          false_type: result,
        },
      );
    }
    Ok(result)
  }

  /// `infer X`、`infer X extends C`，当前 token 是 `infer`（parser.go `parseInferType`）。
  ///
  /// `C` 之后是 `?`、且此处可以有条件类型时，`infer X` 没有约束，`extends C ?` 属于以它结尾的条件
  /// 类型的 `extends` 部分。tsc 的 `tryParseConstraintOfInferType` 此时回退，再由 `parseType` 重读
  /// `C`，嵌套时是指数级的；两次解析 `C` 的上下文相同，这里把它交给外层的 [`Self::ts_type`]。
  #[inline(never)]
  pub(super) fn infer_type(&mut self) -> Result<NodeId, Failed> {
    let outer = self.state.context;
    let start = self.state.current_token.span.start;
    let misplaced = !outer.contains(Context::CONDITIONAL_EXTENDS);
    if misplaced {
      self.defer_type_error(start, ParseErrorKind::InferOutsideConditionalExtends)?;
    }
    self.advance()?;
    if misplaced && !is_identifier(self.state.current_token.kind) {
      // `a < infer * 2`：tsc 在这里得到缺失的名称，不消费 token。
      return Ok(self.placeholder_type());
    }
    let name = self.identifier(NameRole::TypeBinding)?;
    let token = self.state.current_token;
    let mut constraint = None;
    if token.kind == TokenKind::Extends {
      let name_end = self.state.prev_token_end;
      let inner = outer.with(Context::NO_CONDITIONAL_TYPE);
      let ambiguous = !outer.contains(Context::NO_CONDITIONAL_TYPE);
      if ambiguous && token.line_break_before {
        // 换行之后的 `extends` 不开始条件类型，`C` 之后是 `?` 时只能回到 `extends` 之前。它留给外层
        // 处理，不会再按类型读一遍。
        let checkpoint = self.checkpoint();
        self.advance()?;
        match self.with_context(inner, Self::ts_type) {
          Ok(ty) if self.state.current_token.kind != TokenKind::Question => constraint = Some(ty),
          _ => self.rewind(checkpoint),
        }
      } else {
        self.advance()?;
        let ty = self.with_context(inner, Self::ts_type)?;
        if ambiguous && self.state.current_token.kind == TokenKind::Question {
          self.state.pending_extends = Some(ty);
          // `infer X` 与以它结尾的类型在 `X` 处结束。
          self.state.prev_token_end = name_end;
        } else {
          constraint = Some(ty);
        }
      }
    }
    let type_parameter = self.finish(
      self.ast.span(name).start,
      NodeData::TypeParameter {
        name,
        constraint,
        default: None,
        flags: TypeParameterFlags::NONE,
      },
    );
    Ok(self.finish(start, NodeData::InferType { type_parameter }))
  }

  /// `keyof T`、`unique symbol`、`readonly T[]`，当前 token 是运算符（parser.go
  /// `parseTypeOperator`）。每个运算符计一层嵌套深度。
  ///
  /// grammarchecks.go `checkGrammarTypeOperatorNode`：`unique` 之后必须是 `symbol`，`readonly` 之后
  /// 必须是数组或元组类型，都不能加括号。
  #[inline(never)]
  pub(super) fn type_operator(&mut self, operator: TypeOperatorKind) -> Result<NodeId, Failed> {
    let start = self.state.current_token.span.start;
    self.advance()?;
    let ty = self.with_nesting_depth(|parser| parser.postfix_type(None))?;
    match operator {
      TypeOperatorKind::Keyof => {}
      TypeOperatorKind::Unique => {
        if !matches!(
          self.ast.data(ty),
          NodeData::KeywordType {
            kind: KeywordTypeKind::Symbol
          }
        ) {
          self.defer_type_error(self.ast.span(ty).start, ParseErrorKind::UniqueWithoutSymbol)?;
        } else if self.state.unique_symbol_offset == u32::MAX {
          self.state.unique_symbol_offset = start;
        }
      }
      TypeOperatorKind::Readonly => {
        if !matches!(
          self.ast.data(ty),
          NodeData::ArrayType { .. } | NodeData::TupleType { .. }
        ) {
          self.defer_type_error(start, ParseErrorKind::InvalidReadonlyType)?;
        }
      }
    }
    Ok(self.finish(start, NodeData::TypeOperator { operator, ty }))
  }

  /// 声明的类型 `ty` 可以是 `unique symbol`（可以加括号）：它就是记下的那一处时清除记录。`ty` 是
  /// `unique symbol` 时其中没有别的类型，更早的记录则属于别处，仍然保留。
  #[cold]
  pub(super) fn allow_unique_symbol(&mut self, ty: Option<NodeId>) {
    let Some(mut ty) = ty else {
      return;
    };
    while let NodeData::ParenthesizedType { ty: inner } = self.ast.data(ty) {
      ty = inner;
    }
    if matches!(
      self.ast.data(ty),
      NodeData::TypeOperator {
        operator: TypeOperatorKind::Unique,
        ..
      }
    ) && self.ast.span(ty).start == self.state.unique_symbol_offset
    {
      self.state.unique_symbol_offset = u32::MAX;
    }
  }

  /// 同 [`Self::allow_unique_symbol`]，`annotated` 是带类型注解的绑定。
  #[cold]
  pub(super) fn allow_unique_symbol_annotation(&mut self, annotated: NodeId) {
    if let NodeData::AnnotatedBinding { ty, .. } = self.ast.data(annotated) {
      self.allow_unique_symbol(ty);
    }
  }

  /// 映射类型 `{ readonly [K in C as N]?: T }`，当前的 `{` 已由 `at_mapped_type` 确认（parser.go
  /// `parseMappedType`）。类型之后只能有一个 `;`，再有成员时报 grammarchecks.go
  /// `checkGrammarMappedType` 的 TS7061。
  #[inline(never)]
  pub(super) fn mapped_type(&mut self) -> Result<NodeId, Failed> {
    let start = self.expect(TokenKind::LBrace)?.start;
    let readonly = self.mapped_type_sign()?;
    let readonly = if self.at_contextual(Contextual::Readonly) {
      self.advance()?;
      readonly.unwrap_or(MappedTypeModifier::Present)
    } else {
      MappedTypeModifier::None
    };
    self.expect(TokenKind::LBracket)?;
    let name = self.identifier(NameRole::TypeBinding)?;
    self.expect(TokenKind::In)?;
    let constraint = self.ts_type()?;
    let type_parameter = self.finish(
      self.ast.span(name).start,
      NodeData::TypeParameter {
        name,
        constraint: Some(constraint),
        default: None,
        flags: TypeParameterFlags::NONE,
      },
    );
    let name_type = if self.at_contextual(Contextual::As) {
      self.advance()?;
      Some(self.ts_type()?)
    } else {
      None
    };
    self.expect(TokenKind::RBracket)?;
    let sign = self.mapped_type_sign()?;
    let optional = if sign.is_some() || self.state.current_token.kind == TokenKind::Question {
      self.expect(TokenKind::Question)?;
      sign.unwrap_or(MappedTypeModifier::Present)
    } else {
      MappedTypeModifier::None
    };
    let ty = self.type_annotation()?;
    let token = self.state.current_token;
    match token.kind {
      TokenKind::Semi => self.advance()?,
      TokenKind::RBrace | TokenKind::Eof => {}
      _ if token.line_break_before => {}
      _ => return Err(self.error(ParseErrorKind::ExpectedMemberSeparator)),
    }
    if !matches!(
      self.state.current_token.kind,
      TokenKind::RBrace | TokenKind::Eof
    ) {
      return Err(self.error(ParseErrorKind::MappedTypeMember));
    }
    self.expect(TokenKind::RBrace)?;
    Ok(self.finish(
      start,
      NodeData::MappedType {
        type_parameter,
        name_type,
        ty,
        readonly,
        optional,
      },
    ))
  }

  /// 映射类型修饰符之前可选的 `+`、`-`。
  fn mapped_type_sign(&mut self) -> Result<Option<MappedTypeModifier>, Failed> {
    let sign = match self.state.current_token.kind {
      TokenKind::Plus => MappedTypeModifier::Add,
      TokenKind::Minus => MappedTypeModifier::Remove,
      _ => return Ok(None),
    };
    self.advance()?;
    Ok(Some(sign))
  }

  /// `typeof a.b<T>` 或 `typeof import(…)`，当前 token 是 `typeof`（parser.go `parseTypeQuery`）。
  /// 类型实参须在同一行；tsc 在这里不拆 `<<`。
  #[inline(never)]
  pub(super) fn type_query(&mut self) -> Result<NodeId, Failed> {
    let start = self.expect(TokenKind::Typeof)?.start;
    if self.state.current_token.kind == TokenKind::Import {
      return self.import_type(start, true);
    }
    let name = self.identifier(NameRole::TypeReference)?;
    let name = self.entity_name_rest(name, EntityName::Query)?;
    let token = self.state.current_token;
    let type_arguments = if token.kind == TokenKind::Less && !token.line_break_before {
      self.type_arguments()?
    } else {
      self.ast.add_children(&[])
    };
    Ok(self.finish(
      start,
      NodeData::TypeQuery {
        name,
        type_arguments,
      },
    ))
  }

  /// `import(T, { with: { … } }).a.b<U>`，当前 token 是 `import`（parser.go `parseImportType`）。
  /// `start` 是类型的起点，有 `typeof` 时从它开始。
  ///
  /// 大括号中只能是 `with`，`assert` 是 TS2880。`T` 不是字符串字面量时 checker 报普通诊断 TS1141，
  /// 接受。
  #[inline(never)]
  pub(super) fn import_type(&mut self, start: u32, is_typeof: bool) -> Result<NodeId, Failed> {
    self.expect(TokenKind::Import)?;
    self.expect(TokenKind::LParen)?;
    let argument = self.ts_type()?;
    let attributes = if self.state.current_token.kind == TokenKind::Comma {
      self.advance()?;
      Some(self.import_type_attributes()?)
    } else {
      None
    };
    self.expect(TokenKind::RParen)?;
    let qualifier = if self.state.current_token.kind == TokenKind::Dot {
      self.advance()?;
      let name = self.identifier(NameRole::IdentifierName)?;
      Some(self.entity_name_rest(name, EntityName::Type)?)
    } else {
      None
    };
    let type_arguments = self.optional_type_arguments()?;
    Ok(self.finish(
      start,
      NodeData::ImportType {
        argument,
        attributes,
        qualifier,
        type_arguments,
        is_typeof,
      },
    ))
  }

  /// `{ with: { … }, }`，返回 WithClause。`resolution-mode` 只能是 `"import"` 或 `"require"`
  /// （ast.go `GetResolutionModeOverride`），只看首个同名属性。
  fn import_type_attributes(&mut self) -> Result<NodeId, Failed> {
    self.expect(TokenKind::LBrace)?;
    let start = self.expect(TokenKind::With)?.start;
    self.expect(TokenKind::Colon)?;
    let attributes = self.import_attributes()?;
    let clause = self.finish(start, NodeData::WithClause { attributes });
    let mode = self.ast.children(attributes).iter().find_map(|&attribute| {
      let NodeData::ImportAttribute { key, value } = self.ast.data(attribute) else {
        unreachable!("a with clause holds import attributes")
      };
      (self.ast.name_or_string_bytes(key) == b"resolution-mode").then_some(value)
    });
    if let Some(value) = mode
      && !matches!(self.ast.name_or_string_bytes(value), b"import" | b"require")
    {
      return Err(self.error_at(value, ParseErrorKind::InvalidResolutionMode));
    }
    if self.state.current_token.kind == TokenKind::Comma {
      self.advance()?;
    }
    self.expect(TokenKind::RBrace)?;
    Ok(clause)
  }

  /// 返回类型：类型，或以单个名称开头的类型谓词 `x is T`（parser.go `parseTypeOrTypePredicate`）。
  ///
  /// 多数返回类型不是谓词，所以先按类型解析；之后是 `is` 时丢弃它，把名称重新读作 Identifier。
  pub(super) fn type_or_predicate(&mut self) -> Result<NodeId, Failed> {
    let token = self.state.current_token;
    // `asserts is T` 中 `asserts` 是参数名，不能先按断言谓词解析。
    if token.contextual == Contextual::Asserts {
      let next = self.peek_token()?;
      if !next.line_break_before && self.ast.source_text(next.span) == "is" {
        let name = self.identifier(NameRole::TypeReference)?;
        return self.type_predicate_rest(name);
      }
    }
    let mark = self.ast.mark();
    let ty = self.ts_type()?;
    if !self.at_type_predicate()
      || !matches!(
        token.kind,
        TokenKind::Ident | TokenKind::Await | TokenKind::Yield
      )
    {
      return Ok(ty);
    }
    let name = match self.ast.data(ty) {
      NodeData::KeywordType { .. } => true,
      NodeData::TypeReference {
        name,
        type_arguments,
      } => type_arguments.len == 0 && matches!(self.ast.data(name), NodeData::Identifier { .. }),
      _ => false,
    };
    if !name {
      return Ok(ty);
    }
    self.ast.truncate(mark);
    let is = std::mem::replace(&mut self.state.current_token, token);
    let text = self.unusual_name(NameRole::TypeReference)?;
    self.state.current_token = is;
    let name = self.ast.add_node(NodeData::Identifier { text }, token.span);
    self.type_predicate_rest(name)
  }

  /// 类型谓词 `name is T` 中名称之后的部分，当前 token 是 `is`。谓词是否位于返回类型由 checker.go
  /// `checkTypePredicate` 以普通诊断 TS1228 报告，接受。
  #[cold]
  pub(super) fn type_predicate_rest(&mut self, name: NodeId) -> Result<NodeId, Failed> {
    self.advance()?;
    let ty = Some(self.ts_type()?);
    Ok(self.finish(
      self.ast.span(name).start,
      NodeData::TypePredicate {
        name,
        ty,
        asserts: false,
      },
    ))
  }

  /// 断言谓词 `asserts x`、`asserts x is T`，当前 token 是 `asserts`（parser.go
  /// `parseAssertsTypePredicate`）。tsc 不要求 `is` 与名称在同一行。
  #[cold]
  pub(super) fn asserts_predicate(&mut self) -> Result<NodeId, Failed> {
    let start = self.state.current_token.span.start;
    self.advance()?;
    let token = self.state.current_token;
    let name = if token.kind == TokenKind::This {
      self.advance()?;
      self.ast.add_node(NodeData::ThisType, token.span)
    } else {
      self.identifier(NameRole::TypeBinding)?
    };
    let ty = if self.at_unescaped_word("is") {
      self.advance()?;
      Some(self.ts_type()?)
    } else {
      None
    };
    Ok(self.finish(
      start,
      NodeData::TypePredicate {
        name,
        ty,
        asserts: true,
      },
    ))
  }
}

/// `(` 之后的内容是否开始函数类型的参数列表（parser.go `nextIsUnambiguouslyStartOfFunctionType` 与
/// `skipParameterStart`）。`lexer` 的游标在 `(` 之后；扫描出错时返回 `false`。
fn starts_function_parameters(mut lexer: Lexer<'_>) -> bool {
  let mut scan = || -> Option<bool> {
    let mut token = lexer.next().ok()?;
    if token.kind == TokenKind::RParen {
      return Some(true);
    }
    // 参数属性的修饰符；`readonly T[]` 中的 `readonly` 也先当作修饰符，由之后的 token 排除。
    while is_modifier_kind(token) {
      let next = lexer.clone().next().ok()?;
      if next.line_break_before || !can_follow_modifier(next) {
        break;
      }
      token = lexer.next().ok()?;
    }
    if token.kind == TokenKind::DotDotDot {
      return Some(true);
    }
    match token.kind {
      TokenKind::Ident | TokenKind::This | TokenKind::Await | TokenKind::Yield => {}
      TokenKind::LBracket | TokenKind::LBrace => {
        match skip_binding_pattern(&mut lexer, token.kind)? {
          Pattern::Skipped => {}
          Pattern::Certain => return Some(true),
          Pattern::No => return Some(false),
        }
      }
      _ => return Some(false),
    }
    Some(match lexer.next().ok()?.kind {
      TokenKind::Colon | TokenKind::Comma | TokenKind::Question | TokenKind::Equal => true,
      TokenKind::RParen => lexer.next().ok()?.kind == TokenKind::Arrow,
      _ => false,
    })
  };
  scan().unwrap_or(false)
}

/// [`skip_binding_pattern`] 的结果。
enum Pattern {
  /// 已跳过配对的括号，是模式还是类型由之后的 token 决定。
  Skipped,
  /// 只有模式中才合法的内容，而且无法继续跳过。
  Certain,
  /// 不是绑定模式。
  No,
}

/// 跳过 `(` 之后的 `[ … ]` 或 `{ … }`，`open` 是已读的左括号。tsc 试探解析绑定模式，这里只配对括号：
/// 内容同时像模式和类型时，配对括号之后的 token 足以区分合法的输入。
///
/// 默认值与计算属性名之外，模式中只有名称、字面量属性名、`,`、`:`、`...` 与括号，遇到其他 token 立即
/// 停止；`([([…` 因此在第二个 `(` 处停下，嵌套时总的扫描仍是线性的。默认值与计算属性名中可以是任意
/// 表达式，同一个 token 被重复扫描的次数不超过嵌套深度的上限。
fn skip_binding_pattern(lexer: &mut Lexer<'_>, open: TokenKind) -> Option<Pattern> {
  let mut depth = 1_usize;
  // 已经过默认值的 `=` 或可能的计算属性名，之后可以有表达式。
  let mut expression = false;
  let mut previous = open;
  loop {
    let kind = lexer.next().ok()?.kind;
    match kind {
      TokenKind::LBracket => {
        expression |= matches!(previous, TokenKind::LBrace | TokenKind::Comma);
        depth += 1;
      }
      TokenKind::LBrace => depth += 1,
      TokenKind::RBracket | TokenKind::RBrace => {
        depth -= 1;
        if depth == 0 {
          return Some(Pattern::Skipped);
        }
      }
      TokenKind::Equal => expression = true,
      TokenKind::Eof => return Some(Pattern::No),
      TokenKind::LParen if expression => depth += 1,
      TokenKind::RParen if expression => {
        depth -= 1;
        if depth == 0 {
          return Some(Pattern::No);
        }
      }
      // 克隆的 lexer 不会重扫模板与正则。类型的计算属性名中有它们时也是语法错误（TS1170）。
      TokenKind::TemplateHead | TokenKind::Slash | TokenKind::SlashEqual if expression => {
        return Some(Pattern::Certain);
      }
      TokenKind::Comma
      | TokenKind::Colon
      | TokenKind::DotDotDot
      | TokenKind::String
      | TokenKind::Number
      | TokenKind::BigInt => {}
      kind if expression || is_name_token(kind) => {}
      _ => return Some(Pattern::No),
    }
    previous = kind;
  }
}
