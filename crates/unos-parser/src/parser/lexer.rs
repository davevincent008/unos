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
  /// 用于 IdentifierName 和字符串，表示原文中含有已验证的转义。对数字表示原文含数字分隔符 `_`。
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

/// 数字字面量的诊断，与热循环分开
#[cold]
fn number_error(offset: usize, kind: ParseErrorKind) -> ParseError {
  ParseError { offset, kind }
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

  /// 扫描数字字面量的其余部分（ES2026 §12.9.3 NumericLiteral），返回是否含数字分隔符 `_`。
  ///
  /// 调用时游标已越过首字节 `first`：一位十进制数字，或后接十进制数字的 `.`。只在 ASCII
  /// 字节上循环；字面量之后的字符才可能落入 UTF-8 解码（检查是否紧跟 IdentifierStart）。
  fn scan_number(&mut self, start: usize, first: u8) -> Result<bool, ParseError> {
    let mut has_separator = false;
    // BigInt 只能是整数形式：`1.5n`、`1e3n` 是语法错误
    let mut is_integer = true;

    match (first, self.peek_byte()) {
      (b'.', _) => {
        is_integer = false;
        // 调用方保证 `.` 后至少有一位数字
        has_separator |= self.scan_digits(u8::is_ascii_digit, false)?;
        has_separator |= self.scan_exponent()?;
      }
      // NonDecimalIntegerLiteral：`0x`、`0o`、`0b` 后至少一位对应进制的数字
      (b'0', Some(prefix @ (b'x' | b'X' | b'o' | b'O' | b'b' | b'B'))) => {
        self.cursor += 1;
        let is_digit: fn(&u8) -> bool = match prefix {
          b'x' | b'X' => u8::is_ascii_hexdigit,
          b'o' | b'O' => |byte| matches!(byte, b'0'..=b'7'),
          _ => |byte| matches!(byte, b'0' | b'1'),
        };
        if !self
          .peek_byte()
          .is_some_and(|byte| is_digit(&byte) || byte == b'_')
        {
          return Err(number_error(self.cursor, ParseErrorKind::ExpectedDigit));
        }
        has_separator = self.scan_digits(is_digit, false)?;
      }
      // LegacyOctalIntegerLiteral、NonOctalDecimalIntegerLiteral（ES2026 §12.9.3，严格模式下按 §12.9.3.1 拒绝）尚未支持
      (b'0', Some(b'0'..=b'9')) => {
        return Err(number_error(
          start + 1,
          ParseErrorKind::Unsupported(UnsupportedSyntax::LeadingZeroLiteral),
        ));
      }
      // DecimalIntegerLiteral :: `0` 后不能接分隔符，`0_1` 是语法错误
      (b'0', Some(b'_')) => {
        return Err(number_error(
          self.cursor,
          ParseErrorKind::InvalidNumericSeparator,
        ));
      }
      (first, _) => {
        if first != b'0' {
          has_separator = self.scan_digits(u8::is_ascii_digit, true)?;
        }
        // 数字后的 `.` 属于小数（`1.5`、`1.`、`1.e3`），不是成员访问；`1..x` 是 `1.` 后接 `.x`，
        // 成员访问要写成 `1 .x`。
        if self.take_ascii(b'.') {
          is_integer = false;
          has_separator |= self.scan_digits(u8::is_ascii_digit, false)?;
        }
        if matches!(self.peek_byte(), Some(b'e' | b'E')) {
          is_integer = false;
        }
        has_separator |= self.scan_exponent()?;
      }
    }

    // ES2026 §12.9.3：紧跟 NumericLiteral 的字符不能是 IdentifierStart 或 DecimalDigit。
    match self.peek() {
      Some('n') if is_integer => Err(number_error(
        self.cursor,
        ParseErrorKind::Unsupported(UnsupportedSyntax::NumericLiteral),
      )),
      Some(next) if next.is_ascii_digit() || can_start_identifier(next) => Err(number_error(
        self.cursor,
        ParseErrorKind::IdentifierStartAfterNumericLiteral,
      )),
      _ => Ok(has_separator),
    }
  }

  /// 扫描一段数字，其间可以有 NumericLiteralSeparator；返回是否含分隔符。
  ///
  /// `after_digit` 表示游标前一个字节是否属于同一段的数字。`_` 只能夹在两位数字之间
  /// （ES2026 §12.9.3），否则在这个 `_` 处报错，对应 tsc `scanner.go` `scanNumberFragment`
  /// 的 TS6188、TS6189。
  #[inline]
  fn scan_digits(
    &mut self,
    is_digit: impl Fn(&u8) -> bool,
    mut after_digit: bool,
  ) -> Result<bool, ParseError> {
    let bytes = self.source.as_bytes();
    let mut has_separator = false;
    while let Some(&byte) = bytes.get(self.cursor) {
      if is_digit(&byte) {
        after_digit = true;
      } else if byte == b'_' {
        if !after_digit {
          return Err(number_error(
            self.cursor,
            ParseErrorKind::InvalidNumericSeparator,
          ));
        }
        after_digit = false;
        has_separator = true;
      } else {
        break;
      }
      self.cursor += 1;
    }
    if has_separator && !after_digit {
      return Err(number_error(
        self.cursor - 1,
        ParseErrorKind::InvalidNumericSeparator,
      ));
    }
    Ok(has_separator)
  }

  /// 扫描可选的 ExponentPart：`e` 或 `E`，可选的符号，至少一位数字。
  fn scan_exponent(&mut self) -> Result<bool, ParseError> {
    if !(self.take_ascii(b'e') || self.take_ascii(b'E')) {
      return Ok(false);
    }
    if !self.take_ascii(b'+') {
      self.take_ascii(b'-');
    }
    if !self
      .peek_byte()
      .is_some_and(|byte| byte.is_ascii_digit() || byte == b'_')
    {
      return Err(number_error(self.cursor, ParseErrorKind::ExpectedDigit));
    }
    self.scan_digits(u8::is_ascii_digit, false)
  }

  /// 在返回 token 前校验全部转义，使错误按源码顺序报告；返回是否含有转义。
  ///
  /// 按字节扫描：非 ASCII 字节不可能等于引号、反斜杠或 CR/LF，逐字节跳过即可，
  /// 不必解码（LS、PS 在字符串中合法，ES2026 §12.9.4）。
  fn scan_string(&mut self, quote: u8) -> Result<bool, ParseError> {
    let bytes = self.source.as_bytes();
    let mut contains_escape = false;

    while let Some(&byte) = bytes.get(self.cursor) {
      match byte {
        b'\\' => {
          read_string_escape(self.source, &mut self.cursor)?;
          contains_escape = true;
        }
        b'\n' | b'\r' => return Err(self.err(ParseErrorKind::NewlineInStringLiteral)),
        _ if byte == quote => {
          self.cursor += 1;
          return Ok(contains_escape);
        }
        _ => self.cursor += 1,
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
        // `.5` 是小数（ES2026 §12.9.3 DecimalLiteral）；`...` 是展开运算符，尚未支持
        '.' if self.peek_byte().is_some_and(|byte| byte.is_ascii_digit()) => {
          // 对数字 token，`contains_escape` 表示原文含数字分隔符
          contains_escape = self.scan_number(start, b'.')?;
          TokenKind::Number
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
          // 对数字 token，`contains_escape` 表示原文含数字分隔符
          contains_escape = self.scan_number(start, ch as u8)?;
          TokenKind::Number
        }
        '\'' | '"' => {
          contains_escape = self.scan_string(ch as u8)?;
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
