//! JSX 元素与 Fragment（<https://facebook.github.io/jsx/>），只在 [`Language::Jsx`](crate::Language::Jsx)
//! 与 [`Language::Tsx`](crate::Language::Tsx) 中解析，按 TypeScript main `tsc/internal/parser/parser.go`
//! 的 `parseJsxElementOrSelfClosingElementOrFragment` 及其调用的函数实现。
//!
//! 标签与属性用常规词法扫描，名称之后由 [`Lexer::extend_jsx_identifier`](super::lexer::Lexer) 并入
//! `-`；属性 `=` 之后的字符串按 JSX 规则重新扫描。开始标签的 `>`、子节点中表达式容器的 `}` 与
//! 嵌套元素的结束 `>` 之后不做常规扫描，改由 `Lexer::scan_jsx_child` 扫描下一个子节点
//! （tsc 的 `scanJsxText`）；最外层元素（以及作属性值的元素）结束之后照常扫描。

use super::identifier::is_name_token;
use super::jsx_entities::{decode_entities_into, next_entity};
use super::{Failed, LoneSurrogate, ParseError, ParseErrorKind, Parser, TokenKind, Wtf8Sink};
use crate::ast::{NodeData, NodeId, NodeRange, Span, StringRef, TextRef};

/// JSX 名称在 tsc 中是否为固有元素名（scanner/utilities.go `IsIntrinsicJsxName`）：小写 ASCII 字母开头
/// 或含 `-`。这样的标签名不是引用。
fn is_intrinsic_name(name: &str) -> bool {
  name.as_bytes().first().is_some_and(u8::is_ascii_lowercase) || name.contains('-')
}

impl<const CHECK: bool, const TOKENS: bool> Parser<'_, '_, CHECK, TOKENS> {
  /// 表达式开头的 `<` 开始的 JSX 元素或 Fragment（tsc `parseUpdateExpression` 与
  /// `parseSimpleUnaryExpression` 的 JSX 分支），与一元运算同级，之后不接成员、调用或后缀运算。
  ///
  /// 元素之后紧跟的 `<` 总是开始并列的另一个元素（tsc 解析它，再报 TS2657），所以 `<a /> < b` 也是
  /// 语法错误。
  #[inline(never)]
  pub(super) fn jsx_element_expression(&mut self) -> Result<NodeId, Failed> {
    let element = self.jsx_element(true)?;
    if self.state.current_token.kind == TokenKind::Less {
      return Err(self.error(ParseErrorKind::AdjacentJsxElements));
    }
    Ok(element)
  }

  /// JSX 元素或 Fragment，当前 token 是 `<`。`in_expression` 为真时元素位于表达式中（不在另一个元素的
  /// 子节点中），结束标签的 `>` 之后照常扫描；否则按 JSX 子节点扫描。
  fn jsx_element(&mut self, in_expression: bool) -> Result<NodeId, Failed> {
    self.with_nesting_depth(|parser| {
      let start = parser.state.current_token.span.start;
      parser.advance()?;
      if parser.state.current_token.kind == TokenKind::Greater {
        return parser.jsx_fragment(start, in_expression);
      }
      let opening = parser.jsx_opening_element(start, in_expression)?;
      let NodeData::JsxOpeningElement {
        name,
        self_closing: false,
        ..
      } = parser.ast.data(opening)
      else {
        return Ok(parser.finish(
          start,
          NodeData::JsxElement {
            opening,
            children: NodeRange { start: 0, len: 0 },
            closing: None,
          },
        ));
      };
      let children = parser.jsx_children(name)?;
      let closing_start = parser.state.current_token.span.start;
      parser.advance()?;
      let closing_name = parser.jsx_element_name()?;
      if !parser.jsx_names_equal(name, closing_name) {
        return Err(parser.error_at(closing_name, ParseErrorKind::JsxClosingTagMismatch));
      }
      parser.jsx_tag_end(in_expression)?;
      let closing = parser.finish(
        closing_start,
        NodeData::JsxClosingElement { name: closing_name },
      );
      Ok(parser.finish(
        start,
        NodeData::JsxElement {
          opening,
          children,
          closing: Some(closing),
        },
      ))
    })
  }

  /// `<>children</>`，当前 token 是 `<` 之后的 `>`。
  fn jsx_fragment(&mut self, start: u32, in_expression: bool) -> Result<NodeId, Failed> {
    self.advance_jsx_child()?;
    let top = self.scratch.list.len();
    loop {
      if self.state.current_token.kind == TokenKind::Eof {
        return Err(self.fail(ParseError {
          offset: start,
          kind: ParseErrorKind::UnclosedJsxFragment,
        }));
      }
      if !self.jsx_child()? {
        break;
      }
    }
    let children = self.flush_list(top);
    self.advance()?;
    if is_name_token(self.state.current_token.kind) {
      return Err(self.error(ParseErrorKind::JsxFragmentClosingTagName));
    }
    self.jsx_tag_end(in_expression)?;
    Ok(self.finish(start, NodeData::JsxFragment { children }))
  }

  /// 开始标签 `<name<type_arguments> attributes>` 或 `<name … />`，当前 token 是 `<` 之后的名称。
  /// 消费结束的 `>`：开始标签之后按子节点扫描，自闭合元素之后的扫描方式同 [`Self::jsx_tag_end`]。
  fn jsx_opening_element(&mut self, start: u32, in_expression: bool) -> Result<NodeId, Failed> {
    let name = self.jsx_element_name()?;
    // tsc 只在非 JavaScript 文件中解析标签的类型实参（`NodeFlagsJavaScriptFile`）。
    let type_arguments = if self.is_ts() && self.state.current_token.kind == TokenKind::Less {
      self.type_arguments()?
    } else {
      NodeRange { start: 0, len: 0 }
    };
    let top = self.scratch.list.len();
    loop {
      let token = self.state.current_token;
      let attribute = match token.kind {
        TokenKind::Greater | TokenKind::Slash => break,
        TokenKind::LBrace => self.jsx_spread_attribute()?,
        kind if is_name_token(kind) || kind == TokenKind::PrivateName => self.jsx_attribute()?,
        found => {
          return Err(self.error(ParseErrorKind::UnexpectedToken {
            expected: TokenKind::Greater,
            found,
          }));
        }
      };
      self.scratch.list.push(attribute);
    }
    self.check_duplicate_jsx_attributes(top)?;
    let attributes = self.flush_list(top);
    let self_closing = self.state.current_token.kind == TokenKind::Slash;
    if self_closing {
      self.advance()?;
      self.jsx_tag_end(in_expression)?;
    } else {
      self.advance_jsx_child()?;
    }
    Ok(self.finish(
      start,
      NodeData::JsxOpeningElement {
        name,
        type_arguments,
        attributes,
        self_closing,
      },
    ))
  }

  /// 标签最后的 `>`（tsc `parseExpectedWithoutAdvancing` 之后的 `nextToken` 或 `scanJsxText`）：
  /// `in_expression` 为真时照常扫描下一个 token，否则按 JSX 子节点扫描。
  fn jsx_tag_end(&mut self, in_expression: bool) -> Result<(), Failed> {
    let found = self.state.current_token.kind;
    if found != TokenKind::Greater {
      return Err(self.error(ParseErrorKind::UnexpectedToken {
        expected: TokenKind::Greater,
        found,
      }));
    }
    if in_expression {
      self.advance()
    } else {
      self.advance_jsx_child()
    }
  }

  /// 消费当前 token（标签的 `>` 或表达式容器的 `}`），按 JSX 子节点扫描下一个 token（tsc
  /// `scanJsxText`）。当前 token 须是 lexer 最近一次扫描的结果。
  fn advance_jsx_child(&mut self) -> Result<(), Failed> {
    self.commit_token();
    self.state.current_token = self
      .lexer
      .scan_jsx_child()
      .map_err(|error| self.fail(error))?;
    Ok(())
  }

  /// 开始标签之后、`</` 之前的子节点（tsc `parseJsxChildren`），当前 token 是按子节点扫描的 token。
  /// 返回时当前 token 是 `</`。源码末尾报 TS17008，位置是开始标签的名称 `name`。
  fn jsx_children(&mut self, name: NodeId) -> Result<NodeRange, Failed> {
    let top = self.scratch.list.len();
    loop {
      if self.state.current_token.kind == TokenKind::Eof {
        return Err(self.error_at(name, ParseErrorKind::UnclosedJsxElement));
      }
      if !self.jsx_child()? {
        break;
      }
    }
    Ok(self.flush_list(top))
  }

  /// 解析一个子节点压入 `scratch.list`；当前 token 是 `</` 时返回 `false`。当前 token 不是源码末尾。
  fn jsx_child(&mut self) -> Result<bool, Failed> {
    let token = self.state.current_token;
    let child = match token.kind {
      TokenKind::LessSlash => return Ok(false),
      TokenKind::JsxText => {
        let text = self.jsx_string_value(token.span, token.contains_escape);
        let text = self.ast.add_node(NodeData::JsxText { text }, token.span);
        self.advance_jsx_child()?;
        text
      }
      TokenKind::LBrace => self.jsx_child_expression()?,
      TokenKind::Less => self.jsx_element(false)?,
      _ => unreachable!("scan_jsx_child yields only these tokens"),
    };
    self.scratch.list.push(child);
    Ok(true)
  }

  /// JSX 文本或属性字符串 `content` 的 SV（JSX 草案 §1.5.3.1）：解码字符引用，没有时引用源码原文。
  /// `may_have_entity` 表示其中有 `&`。
  fn jsx_string_value(&mut self, content: Span, may_have_entity: bool) -> StringRef {
    if !may_have_entity {
      return StringRef::Source(content);
    }
    let raw = self.ast.source_text(content);
    let Some(first) = next_entity(raw, 0) else {
      return StringRef::Source(content);
    };
    match self
      .ast
      .try_intern_with(|pool| decode_entities_into(raw, first, pool))
    {
      Ok(text) => StringRef::from(text),
      Err(LoneSurrogate) => self
        .ast
        .intern_wtf8_with(|pool| {
          let mut sink = Wtf8Sink::new(pool);
          decode_entities_into(raw, first, &mut sink)?;
          Ok::<_, LoneSurrogate>(sink.has_lone_surrogates())
        })
        .expect("the WTF-8 pool holds lone surrogates"),
    }
  }

  /// 子节点中的 `{expression}`、`{...expression}` 或空的 `{}`（tsc `parseJsxExpression(false)`），当前
  /// token 是 `{`。`}` 之后按子节点扫描。
  fn jsx_child_expression(&mut self) -> Result<NodeId, Failed> {
    let start = self.state.current_token.span.start;
    self.advance()?;
    let data = match self.state.current_token.kind {
      TokenKind::RBrace => NodeData::JsxExpressionContainer { expression: None },
      TokenKind::DotDotDot => {
        self.advance()?;
        NodeData::JsxSpreadChild {
          expression: self.jsx_expression()?,
        }
      }
      _ => NodeData::JsxExpressionContainer {
        expression: Some(self.jsx_expression()?),
      },
    };
    let found = self.state.current_token.kind;
    if found != TokenKind::RBrace {
      return Err(self.error(ParseErrorKind::UnexpectedToken {
        expected: TokenKind::RBrace,
        found,
      }));
    }
    self.advance_jsx_child()?;
    Ok(self.finish(start, data))
  }

  /// 表达式容器中的表达式：tsc 照常解析逗号表达式，再由 grammarchecks.go `checkGrammarJsxExpression`
  /// 报 TS18007。
  fn jsx_expression(&mut self) -> Result<NodeId, Failed> {
    let expression = self.expression()?;
    if matches!(
      self.ast.data(expression),
      NodeData::SequenceExpression { .. }
    ) {
      self.report_at(expression, ParseErrorKind::CommaInJsxExpression)?;
    }
    Ok(expression)
  }

  /// 标签名（tsc `parseJsxElementName`）：`name`、`ns:name`、`this` 或成员表达式 `A.B.C`，当前 token
  /// 是名称。命名空间名之后不再接 `.`，之后的 `.` 由属性列表报错。
  fn jsx_element_name(&mut self) -> Result<NodeId, Failed> {
    let start = self.state.current_token.span.start;
    let head = self.jsx_name_token()?;
    if self.state.current_token.kind == TokenKind::Colon {
      return self.jsx_namespaced_name(start, head);
    }
    let mut name = if head.kind == TokenKind::This {
      self.ast.add_node(NodeData::ThisExpression, head.span)
    } else if self.state.current_token.kind != TokenKind::Dot
      && is_intrinsic_name(self.ast.source_text(head.span))
    {
      self.ast.add_node(
        NodeData::JsxIdentifier {
          text: TextRef::Source(head.span),
        },
        head.span,
      )
    } else {
      self.ast.add_node(
        NodeData::Identifier {
          text: TextRef::Source(head.span),
        },
        head.span,
      )
    };
    while self.state.current_token.kind == TokenKind::Dot {
      self.advance()?;
      // tsc `parseRightSideOfDot(allowIdentifierNames, !allowPrivateIdentifiers,
      // !allowUnicodeEscapeSequenceInIdentifierName)`：任意 IdentifierName，不能含转义，不并入 `-`。
      let token = self.state.current_token;
      if !is_name_token(token.kind) {
        return Err(self.error(ParseErrorKind::ExpectedPropertyName));
      }
      if token.contains_escape {
        return Err(self.error(ParseErrorKind::EscapeInJsxName));
      }
      self.mark_jsx_identifier();
      let property = self.property_name(token)?;
      name = self.finish(
        start,
        NodeData::StaticMemberExpression {
          object: name,
          property,
          optional: false,
        },
      );
    }
    Ok(name)
  }

  /// 属性名（tsc `parseJsxAttributeName`）：JsxIdentifier 或 JsxNamespacedName。
  fn jsx_attribute_name(&mut self) -> Result<NodeId, Failed> {
    let start = self.state.current_token.span.start;
    let head = self.jsx_name_token()?;
    if self.state.current_token.kind == TokenKind::Colon {
      return self.jsx_namespaced_name(start, head);
    }
    Ok(self.ast.add_node(
      NodeData::JsxIdentifier {
        text: TextRef::Source(head.span),
      },
      head.span,
    ))
  }

  /// `namespace:name` 的 `:` 之后，`head` 是已消费的 `namespace`。
  fn jsx_namespaced_name(&mut self, start: u32, head: super::Token) -> Result<NodeId, Failed> {
    let namespace = self.ast.add_node(
      NodeData::JsxIdentifier {
        text: TextRef::Source(head.span),
      },
      head.span,
    );
    self.advance()?;
    let tail = self.jsx_name_token()?;
    let name = self.ast.add_node(
      NodeData::JsxIdentifier {
        text: TextRef::Source(tail.span),
      },
      tail.span,
    );
    Ok(self.finish(start, NodeData::JsxNamespacedName { namespace, name }))
  }

  /// 消费一个 JSX 名称 token（tsc `scanJsxIdentifier` 与 `parseJsxIdentifierName`）并返回它：IdentifierName
  /// 并入其后的 `-` 与标识符字符，不能含转义（TS17021），`#name` 报缺少标识符。
  fn jsx_name_token(&mut self) -> Result<super::Token, Failed> {
    let token = self.state.current_token;
    if !is_name_token(token.kind) {
      return Err(self.error(ParseErrorKind::UnexpectedToken {
        expected: TokenKind::Ident,
        found: token.kind,
      }));
    }
    if token.contains_escape {
      return Err(self.error(ParseErrorKind::EscapeInJsxName));
    }
    let token = self.lexer.extend_jsx_identifier(token);
    self.state.current_token = token;
    self.mark_jsx_identifier();
    self.advance()?;
    Ok(token)
  }

  /// 当前 token 是即将消费的 JSX 名称：保留 token 时记作 [`TokenKind::JsxIdentifier`]。解析仍看原来的种类，所以
  /// 调用方须先取得 token。
  #[inline]
  fn mark_jsx_identifier(&mut self) {
    if TOKENS {
      self.state.current_token.kind = TokenKind::JsxIdentifier;
    }
  }

  /// `name`、`name=value`（tsc `parseJsxAttribute`、`parseJsxAttributeValue`），当前 token 是名称。
  fn jsx_attribute(&mut self) -> Result<NodeId, Failed> {
    let start = self.state.current_token.span.start;
    let name = self.jsx_attribute_name()?;
    let value = if self.state.current_token.kind == TokenKind::Equal {
      Some(self.jsx_attribute_value()?)
    } else {
      None
    };
    Ok(self.finish(start, NodeData::JsxAttribute { name, value }))
  }

  /// 属性 `=` 之后的值，当前 token 是 `=`：JSX 属性字符串、`{expression}` 或 JSX 元素。
  fn jsx_attribute_value(&mut self) -> Result<NodeId, Failed> {
    let string = self
      .lexer
      .scan_jsx_attribute_string()
      .map_err(|error| self.fail(error))?;
    if let Some(string) = string {
      self.commit_token();
      self.state.current_token = string;
      let content = Span {
        start: string.span.start + 1,
        end: string.span.end - 1,
      };
      let text = self.jsx_string_value(content, string.contains_escape);
      self.advance()?;
      return Ok(
        self
          .ast
          .add_node(NodeData::StringLiteral { text }, string.span),
      );
    }
    self.advance()?;
    match self.state.current_token.kind {
      TokenKind::String => self.string_literal(),
      TokenKind::LBrace => {
        let start = self.state.current_token.span.start;
        self.advance()?;
        let expression = if self.state.current_token.kind == TokenKind::RBrace {
          self.report(ParseError {
            offset: start,
            kind: ParseErrorKind::EmptyJsxAttributeExpression,
          })?;
          None
        } else {
          Some(self.jsx_expression()?)
        };
        self.expect(TokenKind::RBrace)?;
        Ok(self.finish(start, NodeData::JsxExpressionContainer { expression }))
      }
      // 属性值只能是一个元素，tsc 在这里不做并列元素的恢复（`mustBeUnary`）。
      TokenKind::Less => self.jsx_element(true),
      _ => Err(self.error(ParseErrorKind::ExpectedJsxAttributeValue)),
    }
  }

  /// `{...argument}`（tsc `parseJsxSpreadAttribute`），当前 token 是 `{`。展开属性中的逗号表达式不报错：
  /// grammarchecks.go 只检查 JsxExpression。
  fn jsx_spread_attribute(&mut self) -> Result<NodeId, Failed> {
    let start = self.state.current_token.span.start;
    self.advance()?;
    self.expect(TokenKind::DotDotDot)?;
    let argument = self.expression()?;
    self.expect(TokenKind::RBrace)?;
    Ok(self.finish(start, NodeData::JsxSpreadAttribute { argument }))
  }

  /// 同一元素的属性名查重（tsc grammarchecks.go `checkGrammarJsxElement` 的 TS17001），属性是
  /// `scratch.list[top..]`。名称按文本比较，命名空间名是 `namespace:name`；两种名称不会相同（JSX
  /// 标识符不含 `:`），分开比较。
  fn check_duplicate_jsx_attributes(&mut self, top: usize) -> Result<(), Failed> {
    let attributes = &self.scratch.list[top..];
    if attributes.len() < 2 {
      return Ok(());
    }
    let mut names = Vec::new();
    let mut namespaced = Vec::new();
    for &attribute in attributes {
      if let NodeData::JsxAttribute { name, .. } = self.ast.data(attribute) {
        match self.ast.data(name) {
          NodeData::JsxNamespacedName { namespace, name } => namespaced.push((namespace, name)),
          _ => names.push(name),
        }
      }
    }
    let ast = &self.ast;
    let text = |id: NodeId| match ast.data(id) {
      NodeData::JsxIdentifier { text } => ast.text(text).as_bytes(),
      other => unreachable!("expected a JSX identifier, got {other:?}"),
    };
    let mut duplicate = super::names::first_duplicate_name(&names, &mut self.scratch.names, text);
    for (index, &(namespace, name)) in namespaced.iter().enumerate() {
      if namespaced[..index]
        .iter()
        .any(|&(a, b)| text(a) == text(namespace) && text(b) == text(name))
      {
        let span = self.ast.span(namespace);
        if duplicate.is_none_or(|first| self.ast.span(first).start > span.start) {
          duplicate = Some(namespace);
        }
        break;
      }
    }
    match duplicate {
      Some(name) => {
        self.report_duplicate_names(name, &names, ParseErrorKind::DuplicateJsxAttribute, text)
      }
      None => Ok(()),
    }
  }

  /// 两个标签名是否相同（tsc ast/utilities.go `TagNamesAreEquivalent`）。`A.B.C` 的长度不受嵌套深度
  /// 限制，所以从最右的成员名起逐段比较，不递归。
  fn jsx_names_equal(&self, mut a: NodeId, mut b: NodeId) -> bool {
    let text = |id: NodeId| match self.ast.data(id) {
      NodeData::Identifier { text } | NodeData::JsxIdentifier { text } => Some(self.ast.text(text)),
      _ => None,
    };
    loop {
      return match (self.ast.data(a), self.ast.data(b)) {
        (NodeData::ThisExpression, NodeData::ThisExpression) => true,
        (
          NodeData::JsxNamespacedName {
            namespace: a_namespace,
            name: a_name,
          },
          NodeData::JsxNamespacedName {
            namespace: b_namespace,
            name: b_name,
          },
        ) => text(a_namespace) == text(b_namespace) && text(a_name) == text(b_name),
        (
          NodeData::StaticMemberExpression {
            object: a_object,
            property: a_property,
            ..
          },
          NodeData::StaticMemberExpression {
            object: b_object,
            property: b_property,
            ..
          },
        ) => {
          if text(a_property) == text(b_property) {
            (a, b) = (a_object, b_object);
            continue;
          }
          false
        }
        _ => text(a).is_some() && text(a) == text(b),
      };
    }
  }

  /// TSX：赋值层的 `<`（或 `async <`）之后是否一定是泛型箭头函数的类型参数（tsc parser.go
  /// `isParenthesizedArrowFunctionExpressionWorker` 的 JSX 分支）：`<T,`、`<T =`、`<T extends U` 且
  /// `U` 不以 `=`、`>`、`/` 开始，前面可以有 `const`。`lexer` 位于 `<` 之后的名称之后，`after` 是
  /// 名称 `const` 时的下一个 token。其余情形都按 JSX 解析。lexer 报错时返回假，由 JSX 解析报告。
  pub(super) fn tsx_generic_arrow_ahead(
    &self,
    mut lexer: super::lexer::Lexer<'_, '_>,
    name: super::Token,
  ) -> bool {
    let mut third = lexer.next();
    if name.kind == TokenKind::Const {
      third = lexer.next();
    }
    match third.map(|token| token.kind) {
      Ok(TokenKind::Extends) => !matches!(
        lexer.next().map(|token| token.kind),
        Ok(TokenKind::Equal | TokenKind::Greater | TokenKind::Slash) | Err(_)
      ),
      Ok(TokenKind::Comma | TokenKind::Equal) => true,
      _ => false,
    }
  }
}
