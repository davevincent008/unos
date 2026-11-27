use super::identifier::{
  is_identifier_part, is_identifier_start, keyword_kind, read_unicode_escape,
};
use super::string_literal::read_string_escape;
use super::token_kind::TokenKind;
use super::{ParseError, ParseErrorKind, UnsupportedSyntax};
use crate::ast::Span;
use crate::parser::identifier::can_start_identifier;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug)]
pub(super) struct Token {
  pub(super) kind: TokenKind,
  pub(super) span: Span,
  /// 表示扫描当前 token 前跳过的空白或注释中是否含有行终止符。
  /// “a/*\n*/b” 比如这里注释中的换行，这个换行符会记录在 b的Identifier的结构中
  pub(super) line_break_before: bool,
  /// 用于 IdentifierName 和字符串，表示原文中含有已验证的转义。
  pub(super) contains_escape: bool,
}

// 每个 token 都会按值传递与暂存，保持紧凑的 Copy 布局，不要往 Token 里塞字面量值或堆类型。
const _: () = assert!(std::mem::size_of::<Token>() <= 16);

#[derive(Clone)]
pub(super) struct Lexer<'src> {
  source: &'src str,
  cursor: usize,
  /// 是否识别 Annex B.1.1 的 HTML 风格注释：只用于 JavaScript Script
  html_comments: bool,
}

fn is_line_terminator(ch: char) -> bool {
  matches!(ch, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// `ch` 在完整语法中可以开始 token，但当前 lexer 还不能扫描；`next` 是它后面的字符。
///
/// 其余字符不能开始任何 token，报告 [`ParseErrorKind::InvalidCharacter`]。`@` 在 ES2026 中
/// 不是 token，但 TypeScript 用它写装饰器；lexer 不区分语言，统一按尚未支持处理。
fn starts_unsupported_token(ch: char, next: Option<char>) -> bool {
  match ch {
    '@' | '`' => true,
    // PrivateIdentifier :: # IdentifierName（ES2026 §12.7）。源码起点的 hashbang 由 skip_trivia 处理。
    '#' => next.is_some_and(can_start_identifier),
    _ => false,
  }
}

fn is_whitespace(ch: char) -> bool {
  matches!(
    ch,
    '\t' | '\u{000B}' | '\u{000C}' | ' ' | '\u{00A0}' | '\u{1680}' | '\u{2000}'
      ..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}' | '\u{FEFF}'
  )
}

impl<'src> Lexer<'src> {
  pub(super) fn new(source: &'src str) -> Self {
    Self {
      source,
      cursor: 0,
      html_comments: false,
    }
  }

  pub(super) fn with_html_comments(mut self, enabled: bool) -> Self {
    self.html_comments = enabled;
    self
  }

  fn err(&self, kind: ParseErrorKind) -> ParseError {
    ParseError {
      offset: self.cursor,
      kind,
    }
  }

  /// 查看当前char, 不移动游标
  ///
  /// 到达末尾时返回 `None`。
  fn peek(&self) -> Option<char> {
    let tail = &self.source[self.cursor..];
    match tail.as_bytes().first() {
      Some(&byte) if byte.is_ascii() => Some(char::from(byte)),
      Some(_) => tail.chars().next(),
      None => None,
    }
  }

  /// 向前挪动一格(“推一下”/“顶一下”)
  ///
  /// 读取并返回当前字符，将游标前移该字符的 UTF-8 字节数
  ///
  /// 到达输入末尾时返回 `None`。
  fn bump(&mut self) -> Option<char> {
    let ch = self.peek()?;
    // 计算ch包含多少字节数
    self.cursor += ch.len_utf8();
    Some(ch)
  }

  /// 匹配游标处的指定 ASCII 字节。匹配成功时前移游标一字节并返回 `true`。
  ///
  /// 不匹配或到达输入末尾时返回 `false`。调用方须传入 ASCII 字节，以保证游标始终落在 UTF-8 字符边界上。
  fn take_ascii(&mut self, byte: u8) -> bool {
    if self.source.as_bytes().get(self.cursor) == Some(&byte) {
      self.cursor += 1;
      true
    } else {
      false
    }
  }

  fn consume_line_terminator(&mut self) -> bool {
    match self.peek() {
      Some('\r') => {
        self.cursor += 1;
        self.take_ascii(b'\n');
        true
      }
      Some('\n' | '\u{2028}' | '\u{2029}') => {
        self.bump();
        true
      }
      _ => false,
    }
  }

  fn skip_trivia(&mut self) -> Result<bool, ParseError> {
    let mut line_break = false;

    loop {
      if self.consume_line_terminator() {
        line_break = true;
        continue;
      }

      if self.peek().is_some_and(is_whitespace) {
        self.bump();
        continue;
      }

      let tail = &self.source[self.cursor..];

      if tail.starts_with("//") || (self.cursor == 0 && tail.starts_with("#!")) {
        self.cursor += 2;

        while self.peek().is_some_and(|ch| !is_line_terminator(ch)) {
          self.bump();
        }

        continue;
      }

      if tail.starts_with("/*") {
        let start = self.cursor;
        self.cursor += 2;

        loop {
          if self.source[self.cursor..].starts_with("*/") {
            self.cursor += 2;
            break;
          }

          if self.cursor == self.source.len() {
            return Err(ParseError {
              offset: start,
              kind: ParseErrorKind::UnterminatedBlockComment,
            });
          }

          if self.consume_line_terminator() {
            line_break = true;
          } else {
            self.bump();
          }
        }

        continue;
      }

      return Ok(line_break);
    }
  }

  /// 识别标识符
  fn scan_identifier(&mut self) -> Result<(TokenKind, bool), ParseError> {
    let start = self.cursor;
    let mut first = true;
    // 是否包含了转义字符 '\'
    let mut contains_escape = false;

    while let Some(ch) = self.peek() {
      let position = self.cursor;
      if ch == '\\' {
        let decoded = read_unicode_escape(self.source, &mut self.cursor)?;
        let valid = if first {
          is_identifier_start(decoded)
        } else {
          is_identifier_part(decoded)
        };

        if !valid {
          return Err(ParseError {
            offset: position,
            kind: if first {
              ParseErrorKind::InvalidIdentifierStart { character: decoded }
            } else {
              ParseErrorKind::InvalidIdentifierPart { character: decoded }
            },
          });
        }

        contains_escape = true;
      } else {
        let valid = if first {
          is_identifier_start(ch)
        } else {
          is_identifier_part(ch)
        };

        if !valid {
          break;
        }

        self.bump();
      }

      first = false;
    }

    let kind = if contains_escape {
      TokenKind::Ident
    } else {
      let maybe_keyword = keyword_kind(&self.source[start..self.cursor]);
      maybe_keyword.unwrap_or(TokenKind::Ident)
    };

    Ok((kind, contains_escape))
  }

  /// 识别数字
  fn scan_number(&mut self, start: usize, first: char) -> Result<(), ParseError> {
    // 重复识别数字字符
    while self.peek().is_some_and(|ch| ch.is_ascii_digit()) {
      self.bump();
    }
    // 不支持0前缀的数字
    if first == '0'
    // 数字的整体长度(这里比如判断：02这种带0开头的数字,cursor已经是2的下一位了)
    && self.cursor - start > 1
    {
      return Err(ParseError {
        offset: start + 1,
        kind: ParseErrorKind::Unsupported(UnsupportedSyntax::LeadingZeroLiteral),
      });
    }

    // ES2026 §12.9.3：数字后的 `.` 属于小数（`1.5`、`1.`、`1.e3`），不是成员访问；`1..x` 是 `1.` 后接
    // `.x`。小数尚未支持。成员访问要写成 `1 .x`。
    if self.peek() == Some('.') {
      return Err(self.err(ParseErrorKind::Unsupported(
        UnsupportedSyntax::NumericLiteral,
      )));
    }

    if let Some(next) = self.peek().filter(|&ch| can_start_identifier(ch)) {
      // ES2026 §12.9.3：数字字面量后不能紧跟 IdentifierStart。`n`（BigInt）、`e`/`E`（指数）、
      // `_`（数字分隔符）和单独 `0` 之后的进制前缀可能组成尚未支持的合法字面量。
      let other_form = matches!(next, 'n' | 'e' | 'E' | '_')
        || (self.cursor - start == 1
          && matches!(next, 'x' | 'X' | 'o' | 'O' | 'b' | 'B')
          && first == '0');
      return Err(self.err(if other_form {
        ParseErrorKind::Unsupported(UnsupportedSyntax::NumericLiteral)
      } else {
        ParseErrorKind::IdentifierStartAfterNumericLiteral
      }));
    }

    Ok(())
  }

  /// 在返回 token 前校验全部转义，使错误按源码顺序报告；返回是否含有转义。
  fn scan_string(&mut self, quote: char) -> Result<bool, ParseError> {
    let mut contains_escape = false;

    while let Some(ch) = self.peek() {
      if ch == '\\' {
        read_string_escape(self.source, &mut self.cursor)?;
        contains_escape = true;
      } else if ch == quote {
        self.bump();
        return Ok(contains_escape);
      } else if matches!(ch, '\n' | '\r') {
        return Err(self.err(ParseErrorKind::NewlineInStringLiteral));
      } else {
        self.bump();
      }
    }

    Err(self.err(ParseErrorKind::UnterminatedString))
  }

  /// 跳过空白、行终止符和注释，扫描并返回下一个 token。
  ///
  /// `span` 只覆盖 token 自身的源码字节。`line_break_before` 记录
  /// 跳过的内容中是否有行终止符，块注释内的换行也算。
  /// 若跳过后已到源码末尾，则返回零长度的 `TokenKind::Eof`
  pub(super) fn next(&mut self) -> Result<Token, ParseError> {
    let line_break_before = self.skip_trivia()?;
    // 记录当前位置
    let start = self.cursor;

    let Some(ch) = self.peek() else {
      return Ok(Token {
        kind: TokenKind::Eof,
        span: Span::from_source_offsets(start, start),
        line_break_before,
        contains_escape: false,
      });
    };
    // 先看看能不能识别成标识符
    let (kind, contains_escape) = if can_start_identifier(ch) {
      self.scan_identifier()?
    } else {
      // 其他情况，尝试识别：数字、字符串、标点符号等
      self.bump();
      let mut contains_escape = false;
      // 运算符按最长匹配切分。`/` 和 `/=` 按 InputElementDiv 切分成 DivPunctuator（ES2026 §12、§12.8）；
      // 它们出现在表达式开头时是正则字面量，由 parser 决定是否重新扫描（对应 tsc scanner.go 的
      // Scan 与 ReScanSlashToken）。`//`、`/*` 已在 skip_trivia 中作为注释消费。
      let kind = match ch {
        '(' => TokenKind::LParen,
        ')' => TokenKind::RParen,
        '{' => TokenKind::LBrace,
        '}' => TokenKind::RBrace,
        ',' => TokenKind::Comma,
        ';' => TokenKind::Semi,
        ':' => TokenKind::Colon,
        '[' => TokenKind::LBracket,
        ']' => TokenKind::RBracket,
        // `.5` 是小数（ES2026 §12.9.3 DecimalLiteral），`...` 是展开运算符，都尚未支持
        '.' if self.peek().is_some_and(|ch| ch.is_ascii_digit()) => {
          return Err(ParseError {
            offset: start,
            kind: ParseErrorKind::Unsupported(UnsupportedSyntax::NumericLiteral),
          });
        }
        '.' if self.source[self.cursor..].starts_with("..") => {
          return Err(ParseError {
            offset: start,
            kind: ParseErrorKind::Unsupported(UnsupportedSyntax::Character('.')),
          });
        }
        '.' => TokenKind::Dot,
        '=' if self.take_ascii(b'>') => TokenKind::Arrow,
        '=' if self.take_ascii(b'=') => {
          if self.take_ascii(b'=') {
            TokenKind::EqualEqualEqual
          } else {
            TokenKind::EqualEqual
          }
        }
        '=' => TokenKind::Equal,
        // 第一个 `+` 已读走，这里尝试消费紧跟的第二个 `+`。
        '+' if self.take_ascii(b'+') => TokenKind::PlusPlus,
        '+' if self.take_ascii(b'=') => TokenKind::PlusEqual,
        '+' => TokenKind::Plus,
        '-' if self.take_ascii(b'-') => {
          // 行首的 `-->` 是注释（ES2026 Annex B.1.1），不是 `--` 和 `>`
          if line_break_before && self.html_comments && self.peek() == Some('>') {
            return Err(ParseError {
              offset: start,
              kind: ParseErrorKind::Unsupported(UnsupportedSyntax::HtmlLikeComment),
            });
          }
          TokenKind::MinusMinus
        }
        '-' if self.take_ascii(b'=') => TokenKind::MinusEqual,
        '-' => TokenKind::Minus,
        '*' if self.take_ascii(b'*') => {
          if self.take_ascii(b'=') {
            TokenKind::StarStarEqual
          } else {
            TokenKind::StarStar
          }
        }
        '*' if self.take_ascii(b'=') => TokenKind::StarEqual,
        '*' => TokenKind::Star,
        '/' if self.take_ascii(b'=') => TokenKind::SlashEqual,
        '/' => TokenKind::Slash,
        '%' if self.take_ascii(b'=') => TokenKind::PercentEqual,
        '%' => TokenKind::Percent,
        '&' if self.take_ascii(b'&') => {
          if self.take_ascii(b'=') {
            TokenKind::AmpersandAmpersandEqual
          } else {
            TokenKind::AmpersandAmpersand
          }
        }
        '&' if self.take_ascii(b'=') => TokenKind::AmpersandEqual,
        '&' => TokenKind::Ampersand,
        '|' if self.take_ascii(b'|') => {
          if self.take_ascii(b'=') {
            TokenKind::PipePipeEqual
          } else {
            TokenKind::PipePipe
          }
        }
        '|' if self.take_ascii(b'=') => TokenKind::PipeEqual,
        '|' => TokenKind::Pipe,
        '^' if self.take_ascii(b'=') => TokenKind::CaretEqual,
        '^' => TokenKind::Caret,
        '!' if self.take_ascii(b'=') => {
          if self.take_ascii(b'=') {
            TokenKind::BangEqualEqual
          } else {
            TokenKind::BangEqual
          }
        }
        '!' => TokenKind::Bang,
        '~' => TokenKind::Tilde,
        '?' if self.take_ascii(b'?') => {
          if self.take_ascii(b'=') {
            TokenKind::QuestionQuestionEqual
          } else {
            TokenKind::QuestionQuestion
          }
        }
        // ES2026 §12.8 OptionalChainingPunctuator :: `?.` [lookahead ∉ DecimalDigit]：
        // `a?.5:1` 是条件表达式 `a ? .5 : 1`。
        '?'
          if self.source.as_bytes().get(self.cursor) == Some(&b'.')
            && !self
              .source
              .as_bytes()
              .get(self.cursor + 1)
              .is_some_and(u8::is_ascii_digit) =>
        {
          self.cursor += 1;
          TokenKind::QuestionDot
        }
        '?' => TokenKind::Question,
        '<' if self.take_ascii(b'<') => {
          if self.take_ascii(b'=') {
            TokenKind::LessLessEqual
          } else {
            TokenKind::LessLess
          }
        }
        '<' if self.take_ascii(b'=') => TokenKind::LessEqual,
        // ES2026 Annex B.1.1 SingleLineHTMLOpenComment：Script 中任意位置的 `<!--` 开始注释。
        // 最长匹配先取 `<<`，所以 `a<<!--b` 是 `<<` 后接 `!`、`--`。
        '<' if self.html_comments && self.source[self.cursor..].starts_with("!--") => {
          return Err(ParseError {
            offset: start,
            kind: ParseErrorKind::Unsupported(UnsupportedSyntax::HtmlLikeComment),
          });
        }
        '<' => TokenKind::Less,
        // `>=`、`>>` 等由 parser 驱动重新扫描，见 `rescan_greater_than`。
        '>' => TokenKind::Greater,
        '0'..='9' => {
          self.scan_number(start, ch)?;
          TokenKind::Number
        }
        '\'' | '"' => {
          contains_escape = self.scan_string(ch)?;
          TokenKind::String
        }
        _ => {
          return Err(ParseError {
            offset: start,
            kind: if starts_unsupported_token(ch, self.peek()) {
              ParseErrorKind::Unsupported(UnsupportedSyntax::Character(ch))
            } else {
              ParseErrorKind::InvalidCharacter { character: ch }
            },
          });
        }
      };

      (kind, contains_escape)
    };

    Ok(Token {
      kind,
      span: Span::from_source_offsets(start, self.cursor),
      line_break_before,
      contains_escape,
    })
  }

  /// 游标处的字节，不跳过空白或注释。到达末尾时返回 `None`。
  pub(super) fn peek_byte(&self) -> Option<u8> {
    self.source.as_bytes().get(self.cursor).copied()
  }

  /// 把刚扫描出的单个 `>` 与紧随其后的 `>`、`=` 合并成 `>=`、`>>`、`>>=`、`>>>`、`>>>=`，
  /// 对应 TypeScript main `tsc/internal/scanner/scanner.go` 的 `ReScanGreaterThanToken`。
  ///
  /// 只由 parser 在二元运算符位置调用：类型实参和类型参数的 `>` 不能合并（`a<b<c>>`）。
  /// `token` 必须是最近一次 [`Self::next`] 的结果，游标正好在它之后；中间有空白或注释时不合并，
  /// `a > = b`、`a >/**/> b` 不是复合运算符（ES2026 §12.8 的 Punctuator 是单个 token）。
  pub(super) fn rescan_greater_than(&mut self, token: Token) -> Token {
    debug_assert_eq!(token.kind, TokenKind::Greater);
    debug_assert_eq!(token.span.end as usize, self.cursor);
    let kind = if self.take_ascii(b'>') {
      if self.take_ascii(b'>') {
        if self.take_ascii(b'=') {
          TokenKind::GreaterGreaterGreaterEqual
        } else {
          TokenKind::GreaterGreaterGreater
        }
      } else if self.take_ascii(b'=') {
        TokenKind::GreaterGreaterEqual
      } else {
        TokenKind::GreaterGreater
      }
    } else if self.take_ascii(b'=') {
      TokenKind::GreaterEqual
    } else {
      return token;
    };
    Token {
      kind,
      span: Span::from_source_offsets(token.span.start as usize, self.cursor),
      ..token
    }
  }
}
