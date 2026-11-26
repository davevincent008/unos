use super::{
  Language, NameRole, ParseError, ParseErrorKind, Parser, TokenKind, UnsupportedSyntax,
  is_name_token,
};
use crate::ast::{KeywordTypeKind, NodeData, NodeId, Span};

impl Parser<'_, '_> {
  /// 当前的 `interface` 是否开始一个接口声明。
  ///
  /// 对应 TypeScript main 的 `isStartOfDeclaration` 对 `interface` 的前瞻。
  /// 同一行紧跟标识符才进入接口声明分支，接口名随后按严格的标识符规则校验。
  /// 这里用 `Ident` 近似 TS 的 `isIdentifier()`，尚未区分 `yield`、`await` 的上下文。
  pub(super) fn at_interface_declaration(&self) -> Result<bool, ParseError> {
    if self.options.language != Language::TypeScript || !self.at_contextual_keyword("interface") {
      return Ok(false);
    }
    let next = self.peek_token()?;
    Ok(next.kind == TokenKind::Ident && !next.line_break_before)
  }

  /// 调用前须由 [`Self::at_interface_declaration`] 确认当前位置是接口声明。
  pub(super) fn interface_declaration(&mut self) -> Result<NodeId, ParseError> {
    let start = self.current_token.span.start;
    self.advance()?;
    let name = self.identifier(NameRole::TypeBinding)?;
    if self.current_token.kind == TokenKind::Extends {
      return Err(self.unsupported(UnsupportedSyntax::InterfaceHeritage));
    }
    self.expect(TokenKind::LBrace)?;
    let top = self.list_scratch.len();
    while !matches!(self.current_token.kind, TokenKind::RBrace | TokenKind::Eof) {
      let member = self.property_signature()?;
      self.list_scratch.push(member);
    }
    let end = self.expect(TokenKind::RBrace)?.end;
    let members = self.flush_list(top);
    Ok(self.ast.add_node(
      NodeData::InterfaceDeclaration { name, members },
      Span { start, end },
    ))
  }

  fn property_signature(&mut self) -> Result<NodeId, ParseError> {
    // 字符串或数字属性名、调用签名、计算属性名或索引签名
    if matches!(
      self.current_token.kind,
      TokenKind::String | TokenKind::Number | TokenKind::LParen | TokenKind::LBracket
    ) {
      return Err(self.unsupported(UnsupportedSyntax::TypeMember(self.current_token.kind)));
    }
    let name = self.identifier(NameRole::IdentifierName)?;
    let token = self.current_token;
    // 没有类型注解的属性、方法签名、可选成员 `a?`、`readonly` 等修饰符后的名称，
    // 或靠换行分隔的下一个成员
    if token.kind != TokenKind::Colon
      && token.kind != TokenKind::Eof
      && (token.line_break_before
        || is_name_token(token.kind)
        || matches!(
          token.kind,
          TokenKind::RBrace
            | TokenKind::Semi
            | TokenKind::Comma
            | TokenKind::LParen
            | TokenKind::Question
        ))
    {
      return Err(self.unsupported(UnsupportedSyntax::TypeMember(token.kind)));
    }
    self.expect(TokenKind::Colon)?;
    let ty = self.ts_type()?;
    // 联合与交叉类型；parser.go 的 parseUnionOrIntersectionType 不限制运算符前的换行，
    // 所以必须先于换行判断
    if matches!(
      self.current_token.kind,
      TokenKind::Pipe | TokenKind::Ampersand
    ) {
      return Err(self.unsupported(UnsupportedSyntax::Type));
    }
    let type_end = self.ast.span(ty).end;
    let end = match self.current_token.kind {
      TokenKind::Comma | TokenKind::Semi => {
        let end = self.current_token.span.end;
        self.advance()?;
        end
      }
      TokenKind::RBrace | TokenKind::Eof => type_end,
      _ if self.current_token.line_break_before => type_end,
      // 同一行的 `extends` 开始条件类型 `A extends B ? C : D`
      TokenKind::Extends => return Err(self.unsupported(UnsupportedSyntax::ConditionalType)),
      _ => return Err(self.error(ParseErrorKind::ExpectedMemberSeparator)),
    };
    let span = Span {
      start: self.ast.span(name).start,
      end,
    };
    Ok(
      self
        .ast
        .add_node(NodeData::PropertySignature { name, ty }, span),
    )
  }

  /// 解析一个类型，目前只支持 `string`、`number`、`boolean` 关键字类型。
  ///
  /// 与 [`Self::at_contextual_keyword`] 一样比较源码原文，含转义的拼写不算关键字类型。
  fn ts_type(&mut self) -> Result<NodeId, ParseError> {
    let span = self.current_token.span;
    let kind = match (self.current_token.kind, self.ast.source_text(span)) {
      (TokenKind::Ident, "string") => KeywordTypeKind::String,
      (TokenKind::Ident, "number") => KeywordTypeKind::Number,
      (TokenKind::Ident, "boolean") => KeywordTypeKind::Boolean,
      _ if self.can_start_type()? => return Err(self.unsupported(UnsupportedSyntax::Type)),
      _ => return Err(self.error(ParseErrorKind::ExpectedType)),
    };
    self.advance()?;
    // parser.go 的 parseNonArrayType：关键字后紧跟 `.` 时（不论换行）按限定名的类型引用解析，
    // 如 `string.x`；parsePostfixTypeOrHigher：同一行的 `[` 开始数组类型或索引访问类型。
    // 换行后的 `[` 不延续类型，而是开始下一个成员。
    let token = self.current_token;
    if token.kind == TokenKind::Dot
      || (token.kind == TokenKind::LBracket && !token.line_break_before)
    {
      return Err(self.unsupported(UnsupportedSyntax::Type));
    }
    Ok(self.ast.add_node(NodeData::KeywordType { kind }, span))
  }

  /// 当前 token 能否开始一个合法类型，用于区分“尚未支持”和“缺少类型”。
  ///
  /// 对应 TypeScript main `tsc/internal/parser/parser.go` 的 `isStartOfType(inStartOfParameter = false)`
  /// 中 lexer 已能识别的部分：`*` 是 JSDoc 类型的开头，main 无条件接受；`await`、`yield` 按
  /// `isIdentifier` 处理，只在对应的保留上下文中不能开始类型。
  ///
  /// `??` 不在 `isStartOfType` 中，但 `parseNonArrayType` 把它重新扫描成 JSDoc 的前缀 `?`，
  /// 因此也按类型开头处理。
  ///
  /// 简化：`(` 不做括号类型或函数类型的前瞻，一律视为类型开头。这样只会把个别缺少类型的输入
  /// 报成“尚未支持”，不会把合法类型报成语法错误。
  fn can_start_type(&self) -> Result<bool, ParseError> {
    Ok(match self.current_token.kind {
      TokenKind::Ident
      | TokenKind::String
      | TokenKind::Number
      | TokenKind::LBrace
      | TokenKind::LParen
      | TokenKind::LBracket
      | TokenKind::Void
      | TokenKind::Null
      | TokenKind::This
      | TokenKind::Typeof
      | TokenKind::New
      | TokenKind::True
      | TokenKind::False
      | TokenKind::Function
      | TokenKind::Import
      | TokenKind::Star
      | TokenKind::Pipe
      | TokenKind::Ampersand
      | TokenKind::Question
      | TokenKind::QuestionQuestion => true,
      TokenKind::Await => !self.name_context.await_reserved,
      TokenKind::Yield => !self.name_context.yield_reserved,
      // 负数字面量类型，如 `-1`
      TokenKind::Minus => self.peek_token()?.kind == TokenKind::Number,
      _ => false,
    })
  }
}
