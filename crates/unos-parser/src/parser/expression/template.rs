//! 模板字面量、带标签模板与正则字面量（ES2026 §13.2.7、§13.2.8、§13.3.11）。
//!
//! 三者都靠 parser 驱动的重新扫描（[`Rescan`]）得到 token：正则字面量在表达式开头由 `/`、`/=`
//! 重扫，模板替换之后的 `}` 重扫成 TemplateMiddle 或 TemplateTail。对应 TypeScript main
//! `tsc/internal/parser/parser.go` 的 `parseTemplateExpression`、`parseTemplateSpan`、
//! `parseTaggedTemplateRest` 与 `parsePrimaryExpression` 中的 `reScanSlashToken`。

use crate::ast::source_offset;
use crate::ast::{CookedText, NodeData, NodeId, NodeRange, RegExpFlags, Span, StringRef, TextRef};
use crate::parser::lexer::Rescan;
use crate::parser::string_literal::{
  TemplateDecodeError, Wtf8Sink, decode_template_into, normalize_line_endings_into,
};
use crate::parser::{Failed, ParseError, ParseErrorKind, Parser, TokenKind, regexp};

impl<const CHECK: bool, const TOKENS: bool> Parser<'_, '_, CHECK, TOKENS> {
  /// 模板字面量，当前 token 是 NoSubstitutionTemplate 或 TemplateHead。`tagged` 表示它是带标签
  /// 模板的 `quasi`（文法参数 `[Tagged]`）：NotEscapeSequence 此时合法，cooked 缺省。
  ///
  /// 替换是 `Expression[+In]`，与调用实参一样各计一层嵌套深度（由 `expression` 计入），模板本身
  /// 不再另计：嵌套的模板总要经过替换中的表达式，递归层数因此受上限约束。
  #[inline(never)]
  pub(in crate::parser) fn template_literal(&mut self, tagged: bool) -> Result<NodeId, Failed> {
    let start = self.state.current_token.span.start;
    if self.state.current_token.kind == TokenKind::NoSubstitutionTemplate {
      let quasi = self.template_element(tagged)?;
      self.advance()?;
      let quasis = self.ast.add_children(&[quasi]);
      let expressions = self.ast.add_children(&[]);
      return Ok(self.finish(
        start,
        NodeData::TemplateLiteral {
          quasis,
          expressions,
        },
      ));
    }
    self.substitution_template(start, tagged)
  }

  /// ES2026 §13.2.8 SubstitutionTemplate。
  fn substitution_template(&mut self, start: u32, tagged: bool) -> Result<NodeId, Failed> {
    let (quasis, expressions) =
      self.template_parts(tagged, |parser| parser.with_in_allowed(Self::expression))?;
    Ok(self.finish(
      start,
      NodeData::TemplateLiteral {
        quasis,
        expressions,
      },
    ))
  }

  /// TypeScript 的模板字面量类型，当前 token 是 TemplateHead（parser.go `parseTemplateType`）。
  #[inline(never)]
  pub(in crate::parser) fn template_literal_type(&mut self) -> Result<NodeId, Failed> {
    let start = self.state.current_token.span.start;
    let (quasis, types) = self.template_parts(false, Self::ts_type)?;
    Ok(self.finish(start, NodeData::TemplateLiteralType { quasis, types }))
  }

  /// 从 TemplateHead 到 TemplateTail，替换由 `substitution` 解析，返回元素与替换两个列表。两者先
  /// 交替压入 `scratch.list`，最后拆开。
  #[inline]
  fn template_parts(
    &mut self,
    tagged: bool,
    substitution: impl Fn(&mut Self) -> Result<NodeId, Failed>,
  ) -> Result<(NodeRange, NodeRange), Failed> {
    let top = self.scratch.list.len();
    loop {
      let element = self.template_element(tagged)?;
      self.scratch.list.push(element);
      if self.state.current_token.kind == TokenKind::TemplateTail {
        break;
      }
      self.advance()?;
      let expression = substitution(self)?;
      self.scratch.list.push(expression);
      // tsc 的 `parseLiteralOfTemplateSpan`：替换之后必须是 `}`，否则报 TS1005 `'}' expected`。
      if self.state.current_token.kind != TokenKind::RBrace {
        return Err(self.unexpected_after_expression(TokenKind::RBrace));
      }
      self.rescan_current(Rescan::TemplateContinuation)?;
    }
    self.advance()?;

    // `scratch.list[top..]` 是 `q0 e0 q1 e1 … qn`：替换先复制到末尾，元素再原地前移，
    // 两段都连续后分别写入 extras。
    let end = self.scratch.list.len();
    for at in (top + 1..end).step_by(2) {
      let expression = self.scratch.list[at];
      self.scratch.list.push(expression);
    }
    for (index, at) in (top..end).step_by(2).enumerate() {
      self.scratch.list[top + index] = self.scratch.list[at];
    }
    let quasi_count = (end - top) / 2 + 1;
    let quasis = self
      .ast
      .add_children(&self.scratch.list[top..top + quasi_count]);
    let expressions = self.ast.add_children(&self.scratch.list[end..]);
    self.scratch.list.truncate(top);
    Ok((quasis, expressions))
  }

  /// 当前模板 token 的 TemplateElement，不前进。span 去掉开头的 `` ` `` 或 `}`，以及结尾的
  /// `` ` `` 或 `${`。
  fn template_element(&mut self, tagged: bool) -> Result<NodeId, Failed> {
    let token = self.state.current_token;
    let closing = match token.kind {
      TokenKind::NoSubstitutionTemplate | TokenKind::TemplateTail => 1,
      _ => 2,
    };
    let content = Span {
      start: token.span.start + 1,
      end: token.span.end - closing,
    };
    let (raw, cooked) = if token.contains_escape {
      self.cook_template(content, tagged)?
    } else {
      (TextRef::Source(content), CookedText::SAME_AS_RAW)
    };
    Ok(
      self
        .ast
        .add_node(NodeData::TemplateElement { raw, cooked }, content),
    )
  }

  /// 含 `\` 或 CR 的模板字符：raw（TRV）只做换行规范化，cooked（TV）还要解码转义。
  ///
  /// 不带标签的模板中，NotEscapeSequence 是早期错误（ES2026 §13.2.8.1），位置是反斜杠；带标签时
  /// cooked 缺省（§12.9.6.1 TV 为 undefined）。含孤立代理项的 TV 存进 WTF-8 池；这样的 cooked 值
  /// 达到 2 GiB 时报实现上限 [`ParseErrorKind::SourceTooLarge`]（见 [`CookedText`]）。
  #[inline(never)]
  fn cook_template(
    &mut self,
    content: Span,
    tagged: bool,
  ) -> Result<(TextRef, CookedText), Failed> {
    let source = self.ast.source();
    let (start, end) = (content.start as usize, content.end as usize);
    let text = &source[start..end];
    let raw = if text.contains('\r') {
      self
        .ast
        .intern_with(|pool| normalize_line_endings_into(text, pool))
    } else {
      TextRef::Source(content)
    };
    if !text.contains('\\') {
      return Ok((raw, CookedText::SAME_AS_RAW));
    }
    let decoded = match self
      .ast
      .try_intern_with(|pool| decode_template_into(source, start, end, pool))
    {
      Ok(text) => Ok(StringRef::from(text)),
      Err(TemplateDecodeError::Invalid(error)) => Err(error),
      Err(TemplateDecodeError::LoneSurrogate) => self.ast.intern_wtf8_with(|pool| {
        let mut sink = Wtf8Sink::new(pool);
        match decode_template_into(source, start, end, &mut sink) {
          Ok(()) => Ok(sink.has_lone_surrogates()),
          Err(TemplateDecodeError::Invalid(error)) => Err(error),
          Err(TemplateDecodeError::LoneSurrogate) => {
            unreachable!("the WTF-8 pool holds lone surrogates")
          }
        }
      }),
    };
    let cooked = match decoded {
      Ok(value) => CookedText::pool(value).ok_or_else(|| {
        self.fail(ParseError {
          offset: source_offset(start),
          kind: ParseErrorKind::SourceTooLarge,
        })
      })?,
      Err(error) if tagged && error.kind.is_syntax_error() => CookedText::ABSENT,
      Err(error) => return Err(self.fail(error)),
    };
    Ok((raw, cooked))
  }

  /// `` tag`…` ``，当前 token 是 NoSubstitutionTemplate 或 TemplateHead（ES2026 §13.3
  /// MemberExpression、CallExpression 的 TemplateLiteral 后缀）。模板之前的换行不插入分号。
  #[inline(never)]
  pub(in crate::parser) fn tagged_template(&mut self, tag: NodeId) -> Result<NodeId, Failed> {
    let quasi = self.template_literal(true)?;
    Ok(self.finish(
      self.ast.span(tag).start,
      NodeData::TaggedTemplateExpression { tag, quasi },
    ))
  }

  /// 正则字面量，当前 token 是表达式开头的 `/` 或 `/=`。
  ///
  /// flags 按 ES2026 §13.2.7.2 IsValidRegularExpressionLiteral 校验：只能是 `dgimsuvy`、不能
  /// 重复，`u` 与 `v` 不能同时出现；诊断位置是出错的 flag，顺序与 tsc scanner.go 的
  /// `ReScanSlashToken` 相同（TS1499、TS1500、TS1502）。之后按 flags 校验 pattern 的语法与早期错误
  /// （§22.2.1，见 `parser/regexp.rs`）。
  #[inline(never)]
  pub(in crate::parser) fn regexp_literal(&mut self) -> Result<NodeId, Failed> {
    self.rescan_regexp()?;
    let span = self.state.current_token.span;
    let text = self.ast.source_text(span);
    // flags 中没有 `/`，最后一个 `/` 就是 pattern 的结尾。
    let close = text
      .rfind('/')
      .expect("a regular expression ends with `/` before its flags");
    let flags_start = span.start as usize + close + 1;
    let mut flags = RegExpFlags::NONE;
    for (offset, ch) in text[close + 1..].char_indices() {
      let invalid = match RegExpFlags::from_char(ch) {
        None => ParseErrorKind::InvalidRegExpFlag { flag: ch },
        Some(flag) if flags.contains(flag) => ParseErrorKind::DuplicateRegExpFlag { flag: ch },
        Some(flag) => {
          let combined = flags.with(flag);
          if !combined.contains(RegExpFlags::UNICODE.with(RegExpFlags::UNICODE_SETS)) {
            flags = combined;
            continue;
          }
          ParseErrorKind::ConflictingRegExpFlags
        }
      };
      self.report(ParseError {
        offset: source_offset(flags_start + offset),
        kind: invalid,
      })?;
    }
    let start = span.start as usize;
    if let Err(error) = regexp::validate_pattern(
      &text[1..close],
      start + 1,
      flags,
      self.is_ts(),
      &mut self.scratch.regexp,
    ) {
      self.report(error)?;
    }
    let pattern = TextRef::Source(Span::from_source_offsets(start + 1, start + close));
    self.advance()?;
    Ok(
      self
        .ast
        .add_node(NodeData::RegExpLiteral { pattern, flags }, span),
    )
  }
}
