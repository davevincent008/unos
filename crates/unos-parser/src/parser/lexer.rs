use super::identifier::{
  Contextual, MAX_KEYWORD_LEN, MIN_KEYWORD_LEN, SHORT_WORD_LEN, classify_short_word, classify_word,
  is_identifier_part, is_identifier_start, keyword_kind, read_unicode_escape,
};
use super::string_literal::read_string_escape;
use super::token_kind::TokenKind;
use super::{ParseError, ParseErrorKind};
use crate::ast::{self, Comment, CommentKind, Span, TokenFlags, source_offset};
use crate::parser::identifier::can_start_identifier;
use bumpalo::collections::Vec as ArenaVec;
use std::cell::RefCell;

/// 可以开始 ASCII 标识符的字节（`A-Za-z$_`），用作 `match` 模式。
///
/// 与 [`is_identifier_start`] 的 ASCII 分支是同一集合，由测试
/// `ascii_id_start_matches_is_identifier_start` 校验。
macro_rules! ascii_id_start {
  () => {
    b'A'..=b'Z' | b'a'..=b'z' | b'_' | b'$'
  };
}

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
  /// 对模板 token 表示含 `\` 或 CR，cooked、raw 需要另行计算（转义尚未校验）。对 JSX 文本与 JSX
  /// 属性字符串表示含 `&`，可能有字符引用。
  pub(super) contains_escape: bool,
  /// 不含转义的标识符是哪个上下文关键字；其余 token 为 [`Contextual::None`]。
  pub(super) contextual: Contextual,
}

impl Token {
  /// 源码起点的零长度 `Eof`，用作 parser 读第一个 token 之前的占位值。
  pub(super) const EOF_AT_START: Self = Self {
    kind: TokenKind::Eof,
    span: Span::from_source_offsets(0, 0),
    line_break_before: false,
    contains_escape: false,
    contextual: Contextual::None,
  };
}

impl From<Token> for ast::Token {
  #[inline]
  fn from(token: Token) -> Self {
    let mut flags = TokenFlags::NONE;
    if token.line_break_before {
      flags = flags.with(TokenFlags::LINE_BREAK_BEFORE);
    }
    if token.contains_escape {
      flags = flags.with(TokenFlags::CONTAINS_ESCAPE);
    }
    Self {
      kind: token.kind,
      flags,
      span: token.span,
    }
  }
}

// 每个 token 都会按值传递与暂存，保持紧凑的 Copy 布局，不要往 Token 里塞字面量值或堆类型。
const _: () = assert!(std::mem::size_of::<Token>() <= 16);

/// [`Lexer::next_into`] 的错误：装箱后只占一个指针，`Result<(), LexError>` 经寄存器返回。
///
/// rustc 把大于 8 字节的返回值放在内存里，`ParseError` 使每个 token 都要写一次、再读一次成功标记。
/// 只在出错时分配；lexer 没有语法函数那样的诊断槽（见 `parser::failure`），前瞻会克隆它。
#[derive(Debug)]
pub(super) struct LexError(Box<ParseError>);

impl From<ParseError> for LexError {
  #[cold]
  #[inline(never)]
  fn from(error: ParseError) -> Self {
    Self(Box::new(error))
  }
}

impl From<LexError> for ParseError {
  #[cold]
  #[inline(never)]
  fn from(error: LexError) -> Self {
    *error.0
  }
}

/// 收集到的注释，按源码顺序。前瞻中的 lexer 是 parser 所用 lexer 的副本，所以放在它们之外。
pub(super) type CommentSink<'arena> = RefCell<ArenaVec<'arena, Comment>>;

/// 随语言与源类型变化的词法规则。合为一个结构，前瞻复制 [`Lexer`] 时才会一次读写，而不是逐个字段复制。
#[derive(Clone, Copy)]
struct Features {
  /// 是否识别 Annex B.1.1 的 HTML 风格注释：只用于 JavaScript Script
  ///
  /// 传统 JavaScript 脚本（Script）里，`<!--` 也可以开始一条**单行注释**，效果和 `//` 类似，到行尾就结束，不需要配对的 `-->`
  html_comments: bool,

  /// `@` 是否为 token（[`TokenKind::At`]）：TypeScript 与开启装饰器提案的 JavaScript。ES2026 中
  /// `@` 不是 token，报 [`ParseErrorKind::InvalidCharacter`]。
  decorators: bool,
}

pub(super) struct Lexer<'src, 'arena> {
  /// 源代码字符序列
  source: &'src str,

  /// 当前解析的游标
  cursor: usize,

  features: Features,

  /// 跳过注释时记到这里；`None` 表示不收集，此时只在遇到注释时多一次判断。
  comments: Option<&'arena CommentSink<'arena>>,
}

/// 副本只用于前瞻，不收集注释：同一段源码随后由原来的 lexer 再扫描一次，而且前瞻可能越过还没有按
/// 正则、模板或 JSX 文本重新扫描的位置，其中的 `//` 不是注释。
impl Clone for Lexer<'_, '_> {
  #[inline]
  fn clone(&self) -> Self {
    Self {
      comments: None,
      ..*self
    }
  }
}

/// parser 驱动的重新扫描：同一段源码在不同位置属于不同的词法目标（ES2026 §12 的
/// InputElementDiv、InputElementRegExp、InputElementTemplateTail 等）。lexer 总是先按除号与
/// 右花括号扫描，parser 在需要另一种目标的位置调用 [`Lexer::rescan`]。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Rescan {
  /// 表达式开头的 `/`、`/=` 改为正则字面量（tsc scanner.go 的 `ReScanSlashToken`）。
  RegExp,
  /// 模板替换之后的 `}` 改为 TemplateMiddle 或 TemplateTail（tsc 的 `ReScanTemplateToken`）。
  TemplateContinuation,
  /// 类型实参开头的 `<<` 只取第一个 `<`（tsc 的 `ReScanLessThanToken`）。
  LessThan,
}

/// 数字字面量的诊断，与热循环分开
#[cold]
fn number_error(offset: usize, kind: ParseErrorKind) -> ParseError {
  ParseError {
    offset: source_offset(offset),
    kind,
  }
}

/// 不内联，让 [`Lexer::next_slow`] 的分派循环保持紧凑。
#[inline(never)]
fn push_comment(comments: &CommentSink<'_>, comment: Comment) {
  let mut comments = comments.borrow_mut();
  debug_assert!(
    comments
      .last()
      .is_none_or(|last| last.span.end <= comment.span.start),
    "each comment is collected once, in source order"
  );
  comments.push(comment);
}

/// 丢弃从 `cursor` 起的注释。不内联，让每次回退只多一次判断。
#[inline(never)]
fn discard_comments_from(comments: &CommentSink<'_>, cursor: usize) {
  let mut comments = comments.borrow_mut();
  let kept = comments.partition_point(|comment| (comment.span.start as usize) < cursor);
  comments.truncate(kept);
}

fn is_unicode_whitespace(ch: char) -> bool {
  matches!(
    ch,
    '\u{00A0}' | '\u{1680}' | '\u{2000}'
      ..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}' | '\u{FEFF}'
  )
}

/// 可继续 ASCII 标识符的字节（`A-Za-z0-9$_`），逐字节扫描时用；成块扫描用 [`ends_ascii_name`]。
///
/// 非 ASCII 字节都为假，[`Lexer::scan_ascii_identifier`] 依靠这一点落入 UTF-8 慢路径。
static IS_ID_PART: [bool; 256] = {
  let mut table = [false; 256];
  let mut byte = 0u8;
  while byte < 0x80 {
    table[byte as usize] = byte.is_ascii_alphanumeric() || byte == b'$' || byte == b'_';
    byte += 1;
  }
  table
};

/// [`BYTE_INFO`] 的一项：[`Lexer::next_into`] 的快路径凭 token 的前两个字节决定怎样扫描。
#[derive(Clone, Copy)]
struct ByteInfo {
  /// 该字节单独成为 token 时的种类；`continued_by` 含 [`GROUP_ANY`] 时没有意义。
  kind: TokenKind,
  /// 该字节作为第二个字节时所属的组，总是含 [`GROUP_ANY`]。
  group: u8,
  /// 第二个字节属于这些组时，该字节不单独成为 token。
  continued_by: u8,
  /// 该字节不单独成为 token 时怎样继续。
  longer: LongerToken,
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum LongerToken {
  /// 交给 [`Lexer::next_slow`]。
  Slow,
  /// ASCII 标识符，见 [`ascii_id_start`]。
  Identifier,
  /// `\n`、`\r` 不是 token，跳过后再扫描。
  LineBreak,
  /// 字符串的引号，见 [`Lexer::next_short_string`]。
  String,
  /// `#`，见 [`Lexer::next_private_name`]。
  PrivateName,
}

/// 所有字节都属于这一组，用在不能单独成为 token 的字节的 `continued_by` 中。
const GROUP_ANY: u8 = 1;
const GROUP_EQUAL: u8 = 2;
const GROUP_GREATER: u8 = 4;
const GROUP_DOT: u8 = 8;
const GROUP_DIGIT: u8 = 16;
/// 能继续标识符的其余字节：字母、`$`、`_`，以及可能是 Unicode 字符或转义的非 ASCII 字节与 `\\`。
const GROUP_NAME: u8 = 32;
/// 其余能作第二个字节的标点。不再细分：误判（如 `+-`）只是多走一次慢路径。
const GROUP_OTHER: u8 = 64;

/// 按 token 首字节查的 256 项表。最长匹配仍由 [`Lexer::next_slow`] 完成，所以 `continued_by`
/// 只能多、不能少，由测试 `fast_path_agrees_with_slow_path` 校验。
static BYTE_INFO: [ByteInfo; 256] = {
  const fn single(table: &mut [ByteInfo; 256], byte: u8, kind: TokenKind, continued_by: u8) {
    let info = &mut table[byte as usize];
    info.kind = kind;
    info.continued_by = continued_by;
  }
  let mut table = [ByteInfo {
    kind: TokenKind::Eof,
    group: GROUP_ANY,
    continued_by: GROUP_ANY,
    longer: LongerToken::Slow,
  }; 256];
  let t = &mut table;

  let mut i = 0;
  while i < t.len() {
    if i >= 0x80 || i == b'\\' as usize {
      t[i].group |= GROUP_NAME;
    }
    i += 1;
  }
  let mut byte = 0u8;
  while byte < 0x80 {
    if matches!(byte, ascii_id_start!()) {
      t[byte as usize].group |= GROUP_NAME;
      t[byte as usize].longer = LongerToken::Identifier;
      single(t, byte, TokenKind::Ident, GROUP_NAME | GROUP_DIGIT);
    }
    if byte.is_ascii_digit() {
      t[byte as usize].group |= GROUP_DIGIT;
      single(
        t,
        byte,
        TokenKind::Number,
        GROUP_NAME | GROUP_DIGIT | GROUP_DOT,
      );
    }
    byte += 1;
  }
  t[b'\n' as usize].longer = LongerToken::LineBreak;
  t[b'\r' as usize].longer = LongerToken::LineBreak;
  t[b'\'' as usize].longer = LongerToken::String;
  t[b'"' as usize].longer = LongerToken::String;
  t[b'#' as usize].longer = LongerToken::PrivateName;

  t[b'=' as usize].group |= GROUP_EQUAL;
  t[b'>' as usize].group |= GROUP_GREATER;
  t[b'.' as usize].group |= GROUP_DOT;
  let others = b"+-*/&|?<!";
  let mut i = 0;
  while i < others.len() {
    t[others[i] as usize].group |= GROUP_OTHER;
    i += 1;
  }

  single(t, b'(', TokenKind::LParen, 0);
  single(t, b')', TokenKind::RParen, 0);
  single(t, b'{', TokenKind::LBrace, 0);
  single(t, b'}', TokenKind::RBrace, 0);
  single(t, b'[', TokenKind::LBracket, 0);
  single(t, b']', TokenKind::RBracket, 0);
  single(t, b',', TokenKind::Comma, 0);
  single(t, b';', TokenKind::Semi, 0);
  single(t, b':', TokenKind::Colon, 0);
  single(t, b'~', TokenKind::Tilde, 0);
  // `>=`、`>>` 等由 parser 驱动重新扫描，见 `rescan_greater_than`。
  single(t, b'>', TokenKind::Greater, 0);
  single(t, b'.', TokenKind::Dot, GROUP_DOT | GROUP_DIGIT);
  single(t, b'=', TokenKind::Equal, GROUP_EQUAL | GROUP_GREATER);
  single(t, b'!', TokenKind::Bang, GROUP_EQUAL);
  single(t, b'%', TokenKind::Percent, GROUP_EQUAL);
  single(t, b'^', TokenKind::Caret, GROUP_EQUAL);
  single(t, b'+', TokenKind::Plus, GROUP_EQUAL | GROUP_OTHER);
  single(t, b'-', TokenKind::Minus, GROUP_EQUAL | GROUP_OTHER);
  single(t, b'*', TokenKind::Star, GROUP_EQUAL | GROUP_OTHER);
  single(t, b'/', TokenKind::Slash, GROUP_EQUAL | GROUP_OTHER);
  single(t, b'&', TokenKind::Ampersand, GROUP_EQUAL | GROUP_OTHER);
  single(t, b'|', TokenKind::Pipe, GROUP_EQUAL | GROUP_OTHER);
  single(t, b'<', TokenKind::Less, GROUP_EQUAL | GROUP_OTHER);
  single(t, b'?', TokenKind::Question, GROUP_DOT | GROUP_OTHER);
  table
};

/// [`Lexer::scan_non_ascii`] 扫到的输入元素。
enum NonAscii {
  /// 非 ASCII 开头的标识符：kind 和是否含转义。
  Token(TokenKind, bool),
  /// Unicode 空白（ES2026 §12.2），不产生 token。
  Whitespace,
  /// LS 或 PS（§12.3），不产生 token，但记入 `line_break_before`。
  LineTerminator,
}

/// `bytes[at..]` 是否以 LS（U+2028，`E2 80 A8`）或 PS（U+2029，`E2 80 A9`）开头。
#[inline]
fn is_ls_or_ps(bytes: &[u8], at: usize) -> bool {
  matches!(bytes.get(at..at + 3), Some([0xE2, 0x80, 0xA8 | 0xA9]))
}

/// 一次扫描的字节数，见 [`block_mask`]。
const BLOCK: usize = 16;

/// `block` 中哪些字节满足 `matches`：第 i 位对应第 i 个字节，高 16 位为 0。
///
/// LLVM 把这个循环整体编译成向量比较，x86-64 上用 `pmovmskb` 取出掩码，不需要 `unsafe`。`matches` 须不含
/// 分支（用 `|` 而不是 `||`）、不查表，否则不能向量化。
#[inline(always)]
fn block_mask(block: &[u8; BLOCK], matches: impl Fn(u8) -> bool) -> u32 {
  let mut mask = 0u16;
  for (i, &byte) in block.iter().enumerate() {
    mask |= u16::from(matches(byte)) << i;
  }
  u32::from(mask)
}

/// `bytes[from..]` 中第一个满足 `matches` 的字节的下标，没有时返回 `None`。`matches` 的要求见
/// [`block_mask`]。
#[inline(always)]
fn find_byte(bytes: &[u8], from: usize, matches: impl Fn(u8) -> bool) -> Option<usize> {
  let mut at = from;
  while let Some(block) = bytes.get(at..).and_then(|tail| tail.first_chunk()) {
    let mask = block_mask(block, &matches);
    if mask != 0 {
      return Some(at + mask.trailing_zeros() as usize);
    }
    at += BLOCK;
  }
  let offset = bytes.get(at..)?.iter().position(|&byte| matches(byte))?;
  Some(at + offset)
}

/// 不能继续 ASCII 标识符的字节，即 [`IS_ID_PART`] 为假的字节，写成 [`block_mask`] 能向量化的形式：范围比较用有符号数，
/// SSE2 没有无符号比较。由测试 `block_and_table_name_classes_agree` 校验。
#[inline(always)]
fn ends_ascii_name(byte: u8) -> bool {
  let letter = (byte | 0x20).wrapping_sub(b'a' ^ 0x80).cast_signed() < i8::MIN + 26;
  let digit = byte.wrapping_sub(b'0' ^ 0x80).cast_signed() < i8::MIN + 10;
  !(letter | digit | (byte == b'$') | (byte == b'_'))
}

/// 引号为 `quote` 的字符串主体中须停下细看的字节：结束的引号、转义与行终止符。
#[inline(always)]
fn ends_string_run(byte: u8, quote: u8) -> bool {
  (byte == quote) | (byte == b'\\') | (byte == b'\n') | (byte == b'\r')
}

impl<'src, 'arena> Lexer<'src, 'arena> {
  pub(super) fn new(source: &'src str) -> Self {
    Self {
      source,
      cursor: 0,
      features: Features {
        html_comments: false,
        decorators: false,
      },
      comments: None,
    }
  }

  /// 设置 `comments` 字段。须先于 [`Self::with_html_comments`] 调用，它可能就要读入注释。
  pub(super) fn with_comments(mut self, comments: Option<&'arena CommentSink<'arena>>) -> Self {
    self.comments = comments;
    self
  }

  /// `comments` 字段。
  pub(super) fn comments(&self) -> Option<&'arena CommentSink<'arena>> {
    self.comments
  }

  /// 收集注释时记下从 `start` 到游标的一条。
  #[inline]
  fn record_comment(&self, kind: CommentKind, start: usize) {
    if let Some(comments) = self.comments {
      let span = Span::from_source_offsets(start, self.cursor);
      push_comment(comments, Comment::in_source(kind, span));
    }
  }

  /// 设置 [`Features::decorators`]。
  pub(super) fn with_decorators(mut self, enabled: bool) -> Self {
    self.features.decorators = enabled;
    self
  }

  /// 传统 JavaScript 脚本（Script）里，`<!--` 也可以开始一条 **单行注释** ，效果和 `//` 类似，到行尾就结束，不需要配对的 `-->`
  ///
  /// ES2026 Annex B.1.1：Module 没有 HTML 风格注释；tsc 的 scanner 也不识别
  pub(super) fn with_html_comments(mut self, enabled: bool) -> Self {
    self.features.html_comments = enabled;
    if enabled {
      self.skip_html_close_comment_at_start();
    }
    self
  }

  /// 源码起点的词法目标是 InputElementHashbangOrRegExp，它也接受 HTMLCloseComment
  /// （ES2026 Annex B.1.1）：第一个 token 之前只有空白和不含换行的块注释时，`-->` 开始
  /// 单行注释。前方有换行的情形由 [`Self::next_slow`] 处理。
  ///
  /// 构造时只做一次，不给每个 token 的分派循环加判断：放进 `next_into` 后本地 `bench_ci`
  /// 解析 Ir 增加 0.44%。
  #[cold]
  fn skip_html_close_comment_at_start(&mut self) {
    let mut probe = Lexer::new(self.source);
    let Ok(token) = probe.next() else {
      return;
    };
    let end = token.span.end as usize;
    if token.kind == TokenKind::MinusMinus
      && !token.line_break_before
      && self.source.as_bytes().get(end) == Some(&b'>')
    {
      // `probe` 不收集注释；再读一遍，记下 `-->` 之前的块注释。
      let reread = self.next();
      debug_assert!(reread.is_ok_and(|reread| reread.span == token.span));
      self.skip_line_comment();
      self.record_comment(CommentKind::HtmlClose, token.span.start as usize);
    }
  }

  fn err(&self, kind: ParseErrorKind) -> ParseError {
    ParseError {
      offset: source_offset(self.cursor),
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

  /// 换行之后跳过连续的换行与缩进（空格、tab、`\n`、`\r`），按 [`BLOCK`] 成块；离源码末尾不足一块时
  /// 原样返回，由 [`Self::next_slow`] 的分派循环逐字节处理。
  ///
  /// 只在换行之后调用：token 之间多是单个空格，在那里加块判断只会变慢。缩进占 react-dom 开发版
  /// 源码的 28%、pdf.js 的 16%。
  #[inline(always)]
  fn skip_line_breaks(bytes: &[u8], mut at: usize) -> usize {
    while let Some(block) = bytes.get(at..).and_then(|tail| tail.first_chunk()) {
      let stops = block_mask(block, |byte| {
        (byte != b' ') & (byte != b'\t') & (byte != b'\n') & (byte != b'\r')
      });
      if stops != 0 {
        return at + stops.trailing_zeros() as usize;
      }
      at += BLOCK;
    }
    at
  }

  /// 跳过单行注释主体，游标停在行终止符（不消费）或源码末尾。
  ///
  /// 行终止符里只有 LS、PS 不是 ASCII，它们的 UTF-8 编码都以 `E2` 开头，所以只需在
  /// `\n`、`\r`、`E2` 三种字节上停下来细看，其余字节（含其他非 ASCII 字符）整段跳过。
  ///
  /// 不内联，让 [`Self::next_slow`] 的分派循环保持紧凑。
  #[inline(never)]
  fn skip_line_comment(&mut self) {
    let bytes = self.source.as_bytes();
    let mut from = self.cursor;
    while let Some(at) = find_byte(bytes, from, |byte| {
      (byte == b'\n') | (byte == b'\r') | (byte == 0xE2)
    }) {
      if bytes[at] != 0xE2 || is_ls_or_ps(bytes, at) {
        self.cursor = at;
        return;
      }
      from = at + 1;
    }
    self.cursor = bytes.len();
  }

  /// 从 `/*` 的起点跳过整段注释，返回其中是否有行终止符。
  ///
  /// 先找行终止符或 `*`；一旦确认有换行，后面只需找 `*/`，按 16 字节块跳过。
  ///
  /// 不内联，让 [`Self::next_slow`] 的分派循环保持紧凑。
  #[inline(never)]
  fn skip_block_comment(&mut self, start: usize) -> Result<bool, ParseError> {
    let bytes = self.source.as_bytes();
    let mut at = start + 2;
    let mut line_break = false;

    loop {
      let next = if line_break {
        find_byte(bytes, at, |byte| byte == b'*')
      } else {
        find_byte(bytes, at, |byte| {
          (byte == b'*') | (byte == b'\n') | (byte == b'\r') | (byte == 0xE2)
        })
      };
      let Some(found) = next else {
        break;
      };
      at = found;
      match bytes[at] {
        b'*' if bytes.get(at + 1) == Some(&b'/') => {
          self.cursor = at + 2;
          return Ok(line_break);
        }
        b'\n' | b'\r' => line_break = true,
        0xE2 => line_break = is_ls_or_ps(bytes, at),
        _ => {}
      }
      at += 1;
    }

    Err(ParseError {
      offset: source_offset(start),
      kind: ParseErrorKind::UnterminatedBlockComment,
    })
  }

  /// [`Self::next_slow`] 中的 ASCII 标识符：首字节已确认，游标位于它之后。从首个非 ASCII 字节或转义
  /// 接续慢路径。
  #[inline(never)]
  fn scan_ascii_identifier(
    &mut self,
    start: usize,
  ) -> Result<(TokenKind, bool, Contextual), ParseError> {
    let bytes = self.source.as_bytes();
    let mut end = start + 1;
    while let Some(&byte) = bytes.get(end) {
      if !IS_ID_PART[usize::from(byte)] {
        if byte >= 0x80 || byte == b'\\' {
          self.cursor = end;
          // 含转义或非 ASCII 字符的名称不是上下文关键字
          let (kind, escaped) = self.scan_identifier_slow(start)?;
          return Ok((kind, escaped, Contextual::None));
        }
        break;
      }
      end += 1;
    }
    self.cursor = end;
    Ok(if end - start < MIN_KEYWORD_LEN {
      (TokenKind::Ident, false, Contextual::None)
    } else {
      let (kind, contextual) = classify_word(&bytes[start..end]);
      (kind, false, contextual)
    })
  }

  /// `#` 之后的 IdentifierName，游标位于 `#` 之后。返回名称是否含转义；`#` 之后不能开始
  /// 标识符时报 `#` 是无效字符。
  ///
  /// ASCII 名称在这里单独扫描：私有名称不是关键字，不必查词表。
  #[inline(never)]
  fn scan_private_name(&mut self, start: usize) -> Result<bool, ParseError> {
    let name_start = start + 1;
    let bytes = self.source.as_bytes();
    if let Some(ascii_id_start!()) = bytes.get(name_start) {
      let end = find_byte(bytes, name_start + 1, ends_ascii_name).unwrap_or(bytes.len());
      // 停在非 ASCII 字节或转义上时，从头走慢路径
      if !matches!(bytes.get(end), Some(b'\\' | 0x80..)) {
        self.cursor = end;
        return Ok(false);
      }
    }
    let starts_name = match self.peek() {
      Some('\\') => true,
      Some(ch) => is_identifier_start(ch),
      None => false,
    };
    if !starts_name {
      return Err(ParseError {
        offset: source_offset(start),
        kind: ParseErrorKind::InvalidCharacter { character: '#' },
      });
    }
    let (_, escaped) = self.scan_identifier_slow(name_start)?;
    Ok(escaped)
  }

  /// 标识符的慢路径：从游标处继续，逐 `char` 处理 Unicode 字符和 `\u` 转义。
  #[inline(never)]
  fn scan_identifier_slow(&mut self, start: usize) -> Result<(TokenKind, bool), ParseError> {
    let mut first = self.cursor == start;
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
            offset: source_offset(position),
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
      let maybe_keyword = keyword_kind(&self.source.as_bytes()[start..self.cursor]);
      maybe_keyword.unwrap_or(TokenKind::Ident)
    };

    Ok((kind, contains_escape))
  }

  /// 扫描数字字面量的其余部分（ES2026 §12.9.3 NumericLiteral），返回 token 种类（`Number` 或
  /// 带 BigIntLiteralSuffix `n` 的 `BigInt`）和是否含数字分隔符 `_`。
  ///
  /// 调用时游标已越过首字节 `first`：一位十进制数字，或后接十进制数字的 `.`。只在 ASCII
  /// 字节上循环；字面量之后的字符才可能落入 UTF-8 解码（检查是否紧跟 IdentifierStart）。
  fn scan_number(&mut self, first: u8) -> Result<(TokenKind, bool), ParseError> {
    // 绝大多数数字是普通整数：后面不是小数点、`\`、非 ASCII 字节或 [`IS_ID_PART`]（含 `_`、`e`、`x`、
    // `n` 与 `0` 之后的数字）时到此结束。否则游标停在首段数字之后，由下面的完整流程继续。
    if first != b'.' {
      let bytes = self.source.as_bytes();
      if first != b'0' {
        while bytes.get(self.cursor).is_some_and(u8::is_ascii_digit) {
          self.cursor += 1;
        }
      }
      let continues = bytes.get(self.cursor).is_some_and(|&byte| {
        byte >= 0x80 || matches!(byte, b'.' | b'\\') || IS_ID_PART[usize::from(byte)]
      });
      if !continues {
        return Ok((TokenKind::Number, false));
      }
    }

    let mut has_separator = false;
    // 能否接 BigIntLiteralSuffix：只有非遗留形式的整数可以，`1.5n`、`1e3n`、`01n` 是语法错误
    let mut allows_bigint = true;

    match (first, self.peek_byte()) {
      (b'.', _) => {
        allows_bigint = false;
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
      // LegacyOctalIntegerLiteral 与 NonOctalDecimalIntegerLiteral（ES2026 §12.9.3）：`0` 后接
      // 十进制数字。严格代码中的拒绝（§12.9.3.1）由 parser 判定，lexer 不区分严格性。两者都不能含
      // 数字分隔符或带 BigIntLiteralSuffix：`00_0`、`08_0n`（分隔符处）与 `01n`、`08n`（`n` 处）
      // 无论严格与否都是语法错误。
      // - 全是八进制数字时是 LegacyOctalIntegerLiteral，到此结束：`07.5` 是 `07` 后接 `.5`，
      //   `07.x` 是成员访问。
      // - 含 `8`、`9` 时是 NonOctalDecimalIntegerLiteral，它属于 DecimalIntegerLiteral，可以接
      //   小数与指数（`08.5`、`09e1`，其中可以有分隔符），但仍不能带 `n`。
      // tsc `scanner.go` 的 `scanNumber`（`scanDigits` 的 `isOctal`）切分方式相同。
      (b'0', Some(b'0'..=b'9')) => {
        let bytes = self.source.as_bytes();
        let mut octal = true;
        while let Some(&digit) = bytes.get(self.cursor)
          && digit.is_ascii_digit()
        {
          octal &= digit <= b'7';
          self.cursor += 1;
        }
        if self.peek_byte() == Some(b'_') {
          return Err(number_error(
            self.cursor,
            ParseErrorKind::InvalidNumericSeparator,
          ));
        }
        allows_bigint = false;
        if !octal {
          if self.take_ascii(b'.') {
            has_separator |= self.scan_digits(u8::is_ascii_digit, false)?;
          }
          has_separator |= self.scan_exponent()?;
        }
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
          allows_bigint = false;
          has_separator |= self.scan_digits(u8::is_ascii_digit, false)?;
        }
        if matches!(self.peek_byte(), Some(b'e' | b'E')) {
          allows_bigint = false;
        }
        has_separator |= self.scan_exponent()?;
      }
    }

    // BigIntLiteralSuffix 只能跟在整数形式之后（ES2026 §12.9.3）；`1.5n`、`1e3n` 中的 `n` 落入
    // 下面的 IdentifierStart 检查。
    let kind = if allows_bigint && self.take_ascii(b'n') {
      TokenKind::BigInt
    } else {
      TokenKind::Number
    };

    // ES2026 §12.9.3：紧跟 NumericLiteral 的字符不能是 IdentifierStart 或 DecimalDigit。
    match self.peek() {
      Some(next) if next.is_ascii_digit() || can_start_identifier(next) => Err(number_error(
        self.cursor,
        ParseErrorKind::IdentifierStartAfterNumericLiteral,
      )),
      _ => Ok((kind, has_separator)),
    }
  }

  /// 扫描一段数字，其间可以有 NumericLiteralSeparator；返回是否含分隔符。
  ///
  /// `after_digit` 表示游标前一个字节是否属于同一段的数字。`_` 只能夹在两位数字之间
  /// （ES2026 §12.9.3），否则在这个 `_` 处报错，对应 tsc `scanner.go` `scanNumberFragment`
  /// 的 TS6188、TS6189。
  ///
  /// 保持逐字节循环。试过在每段开头和每个 `_` 之后按 8 字节 `as_chunks` 整块跳过数字：逐场景
  /// Callgrind 中 numbers-js +12.8%（字面量大多只有几位，每次都多一轮失败的块判断），
  /// long-literals-js 只多降 2 个百分点，所以没有采用。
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
  /// 按字节扫描：非 ASCII 字节不可能等于引号、反斜杠或 CR/LF，不必解码（LS、PS 在字符串中
  /// 合法，ES2026 §12.9.4）。用 [`find_byte`] 成块跳过，只在停止字节上细看。
  ///
  /// 不内联：内联进 [`Self::next_into`] 会占用寄存器，使每个 token 多几次栈上的存取。本地
  /// Callgrind 中解析全部场景 Ir −1.53%、数据访问 −3.27%，three-webgl-renderer-mjs 为 −1.4%、−3.1%。
  #[inline(never)]
  fn scan_string(&mut self, quote: u8) -> Result<bool, ParseError> {
    let bytes = self.source.as_bytes();
    let mut contains_escape = false;
    let mut at = self.cursor;
    while let Some(found) = find_byte(bytes, at, |byte| ends_string_run(byte, quote)) {
      at = found;
      match bytes[at] {
        b'\\' => {
          self.cursor = at;
          read_string_escape(self.source, &mut self.cursor)?;
          at = self.cursor;
          contains_escape = true;
        }
        b'\n' | b'\r' => {
          self.cursor = at;
          return Err(self.err(ParseErrorKind::NewlineInStringLiteral));
        }
        _ => {
          self.cursor = at + 1;
          return Ok(contains_escape);
        }
      }
    }

    self.cursor = bytes.len();
    Err(self.err(ParseErrorKind::UnterminatedString))
  }

  /// 扫描模板的字符部分（ES2026 §12.9.6 TemplateCharacters），直到 `` ` `` 或 `${`。
  ///
  /// 游标位于起始的 `` ` `` 或 `}` 之后，`start` 是这个界定符的位置，未闭合时诊断指向它。
  /// 返回是否以 `` ` `` 结束，以及 cooked、raw 是否与源码不同（含 `\` 或 CR，见
  /// [`Token::contains_escape`]）。反斜杠后的字符一律跳过：模板中任何 `\` 序列在词法上都
  /// 合法，NotEscapeSequence 是否报错取决于是否带标签，由 parser 判定。跳过一个字节就够了：
  /// UTF-8 的后续字节都不是 ASCII，不会被当成界定符。
  #[inline(never)]
  fn scan_template_characters(&mut self, start: usize) -> Result<(bool, bool), ParseError> {
    let bytes = self.source.as_bytes();
    let mut at = self.cursor;
    let mut needs_cooking = false;
    while let Some(found) = find_byte(bytes, at, |byte| {
      (byte == b'`') | (byte == b'$') | (byte == b'\\') | (byte == b'\r')
    }) {
      at = found;
      match bytes[at] {
        b'`' => {
          self.cursor = at + 1;
          return Ok((true, needs_cooking));
        }
        b'$' if bytes.get(at + 1) == Some(&b'{') => {
          self.cursor = at + 2;
          return Ok((false, needs_cooking));
        }
        b'$' => at += 1,
        b'\\' => {
          needs_cooking = true;
          at = (at + 2).min(bytes.len());
        }
        // CR 与 CRLF 在 TV、TRV 中都规范化为 LF（ES2026 §12.9.6）。
        _ => {
          needs_cooking = true;
          at += 1;
        }
      }
    }
    Err(ParseError {
      offset: source_offset(start),
      kind: ParseErrorKind::UnterminatedTemplate,
    })
  }

  /// 扫描正则字面量（ES2026 §12.9.5 RegularExpressionLiteral）。游标位于开头的 `/` 之后，
  /// `start` 是这个 `/` 的位置。
  ///
  /// 字符类 `[…]` 中的 `/` 不结束正则，`]` 总是结束字符类（v 模式的嵌套字符类也不例外，与 tsc
  /// 的 `ReScanSlashToken` 相同）；反斜杠后接任意非行终止符。flags 是 IdentifierPartChar 序列，
  /// 不含转义。flags 的取值与 pattern 语法（§22.2.1）由 parser 校验，见 `parser/regexp.rs`。
  #[inline(never)]
  fn scan_regexp(&mut self, start: usize) -> Result<(), ParseError> {
    let bytes = self.source.as_bytes();
    let unterminated = || ParseError {
      offset: source_offset(start),
      kind: ParseErrorKind::UnterminatedRegExp,
    };
    let ends_line = |at: usize| match bytes.get(at) {
      None | Some(b'\n' | b'\r') => true,
      Some(0xE2) => is_ls_or_ps(bytes, at),
      Some(_) => false,
    };
    let mut at = self.cursor;
    let mut in_class = false;
    loop {
      if ends_line(at) {
        return Err(unterminated());
      }
      match bytes[at] {
        b'\\' => {
          at += 1;
          if ends_line(at) {
            return Err(unterminated());
          }
        }
        b'/' if !in_class => break,
        b'[' => in_class = true,
        b']' => in_class = false,
        _ => {}
      }
      at += 1;
    }
    self.cursor = at + 1;
    while let Some(byte) = self.peek_byte() {
      if IS_ID_PART[usize::from(byte)] {
        self.cursor += 1;
      } else if byte >= 0x80 && self.peek().is_some_and(is_identifier_part) {
        self.bump();
      } else {
        break;
      }
    }
    Ok(())
  }

  /// 扫描非 ASCII 首字节开始的输入元素，只有这里需要解码 `char`。
  ///
  /// 不内联，让 [`Self::next_slow`] 的分派循环保持紧凑。
  #[inline(never)]
  fn scan_non_ascii(&mut self, start: usize) -> Result<NonAscii, ParseError> {
    self.cursor = start;
    let ch = self.peek().expect("a non-ASCII byte starts here");
    if matches!(ch, '\u{2028}' | '\u{2029}') {
      self.cursor += ch.len_utf8();
      return Ok(NonAscii::LineTerminator);
    }
    if is_identifier_start(ch) {
      let (kind, contains_escape) = self.scan_identifier_slow(start)?;
      return Ok(NonAscii::Token(kind, contains_escape));
    }
    self.cursor += ch.len_utf8();
    if is_unicode_whitespace(ch) {
      return Ok(NonAscii::Whitespace);
    }
    Err(ParseError {
      offset: source_offset(start),
      kind: ParseErrorKind::InvalidCharacter { character: ch },
    })
  }

  /// 跳过空白、行终止符和注释，扫描并返回下一个 token。
  ///
  /// 按首字节分派：空白和注释与 token 在同一个循环里处理，普通 token 只做一次首字节分类。
  /// `span` 只覆盖 token 自身的源码字节。`line_break_before` 记录
  /// 跳过的内容中是否有行终止符，块注释内的换行也算。
  /// 若跳过后已到源码末尾，则返回零长度的 `TokenKind::Eof`
  ///
  /// 用于前瞻和诊断；parser 推进当前 token 用 [`Self::next_into`]。
  pub(super) fn next(&mut self) -> Result<Token, ParseError> {
    let mut token = Token::EOF_AT_START;
    self.next_into(&mut token)?;
    Ok(token)
  }

  /// 与 [`Self::next`] 相同，但把 token 直接写入调用方的槽位（`Parser::current_token`）。
  ///
  /// 出错时不改动 `*token`。本地 `bench_ci` 中，`Parser::advance` 改用按值返回的
  /// `next` 后解析 Ir 增加约 1.5%，所以热路径保留出参形式。
  ///
  /// 这里只处理单字节就能确定的 token（标点、单字符名称、一位数字）、不含转义与非 ASCII 字符的标识符，
  /// 以及它们之前的一个空格，其余输入尾调用不内联的各条路径。快路径因此不必保存寄存器，也保持短小；
  /// 但不要内联进 `Parser::advance`，7 份真实代码的解析 Ir 会增加约 3%。
  ///
  /// 一次取出可能用到的全部字节，只检查一次边界；离源码末尾不足这么多时走慢路径。
  pub(super) fn next_into(&mut self, token: &mut Token) -> Result<(), LexError> {
    let cursor = self.cursor;
    let tail = &self.source.as_bytes()[cursor..];
    let Some(window) = tail.first_chunk::<{ BLOCK + 1 }>() else {
      return self.next_slow(token, cursor, false);
    };
    let space = usize::from(window[0] == b' ');
    let Some(head) = window[space..].first_chunk() else {
      unreachable!("the window holds one byte more than a block");
    };
    self.next_at(token, cursor + space, head, false)
  }

  /// 扫描 `start` 处的 token，`head` 是从那里开始的一块；`line_break_before` 是此前已跳过的内容中是否有
  /// 行终止符。
  #[inline(always)]
  fn next_at(
    &mut self,
    token: &mut Token,
    start: usize,
    head: &[u8; BLOCK],
    line_break_before: bool,
  ) -> Result<(), LexError> {
    let info = &BYTE_INFO[usize::from(head[0])];
    if BYTE_INFO[usize::from(head[1])].group & info.continued_by == 0 {
      let end = start + 1;
      self.cursor = end;
      *token = Token {
        kind: info.kind,
        span: Span::from_source_offsets(start, end),
        line_break_before,
        contains_escape: false,
        contextual: Contextual::None,
      };
      return Ok(());
    }
    match info.longer {
      LongerToken::Identifier => self.next_identifier(token, start, head, line_break_before),
      LongerToken::LineBreak if !line_break_before => self.next_after_line_break(token, start),
      LongerToken::String => self.next_short_string(token, start, line_break_before),
      LongerToken::PrivateName => self.next_private_name(token, start, line_break_before),
      _ => self.next_slow(token, start, line_break_before),
    }
  }

  /// 以 ASCII 字符开头、至少两个字节的标识符，`head` 是从它的首字节开始的一块。名称中有转义或非 ASCII
  /// 字符时交给 [`Self::next_slow`]。
  ///
  /// 不内联：内联后 LLVM 把 `head` 拆成几次读取再拼成向量，7 份真实代码的解析 Ir 增加约 5%。
  #[inline(never)]
  fn next_identifier(
    &mut self,
    token: &mut Token,
    start: usize,
    head: &[u8; BLOCK],
    line_break_before: bool,
  ) -> Result<(), LexError> {
    let stops = block_mask(head, ends_ascii_name);
    if stops == 0 {
      return self.next_long_identifier(token, start, line_break_before);
    }
    // 掩码不为 0 时下标小于块长；取余只为省去边界检查
    let len = stops.trailing_zeros() as usize % BLOCK;
    if BYTE_INFO[usize::from(head[len])].group & GROUP_NAME != 0 {
      return self.next_slow(token, start, line_break_before);
    }
    let (kind, contextual) = match head.first_chunk() {
      Some(&short) if len <= SHORT_WORD_LEN => classify_short_word(short, len),
      _ if len > MAX_KEYWORD_LEN => (TokenKind::Ident, Contextual::None),
      _ => return self.next_medium_identifier(token, start, &head[..len], line_break_before),
    };
    let end = start + len;
    self.cursor = end;
    *token = Token {
      kind,
      span: Span::from_source_offsets(start, end),
      line_break_before,
      contains_escape: false,
      contextual,
    };
    Ok(())
  }

  /// 放不进 [`classify_short_word`]、但仍可能是关键字的标识符 `name`。不内联，[`Self::next_identifier`]
  /// 因此不必保存寄存器。
  #[inline(never)]
  fn next_medium_identifier(
    &mut self,
    token: &mut Token,
    start: usize,
    name: &[u8],
    line_break_before: bool,
  ) -> Result<(), LexError> {
    let (kind, contextual) = classify_word(name);
    let end = start + name.len();
    self.cursor = end;
    *token = Token {
      kind,
      span: Span::from_source_offsets(start, end),
      line_break_before,
      contains_escape: false,
      contextual,
    };
    Ok(())
  }

  /// 前 [`BLOCK`] 个字节都属于名称的标识符：比所有关键字都长，不必查词表。
  ///
  /// 多数在第二块中结束，所以先单独看这一块，更长的交给 [`Self::next_very_long_identifier`] 的循环。
  #[inline(never)]
  fn next_long_identifier(
    &mut self,
    token: &mut Token,
    start: usize,
    line_break_before: bool,
  ) -> Result<(), LexError> {
    let second = start + BLOCK;
    let Some(block) = self.source.as_bytes()[second..].first_chunk() else {
      return self.next_slow(token, start, line_break_before);
    };
    let stops = block_mask(block, ends_ascii_name);
    if stops == 0 {
      return self.next_very_long_identifier(token, start, line_break_before);
    }
    let len = stops.trailing_zeros() as usize % BLOCK;
    if BYTE_INFO[usize::from(block[len])].group & GROUP_NAME != 0 {
      return self.next_slow(token, start, line_break_before);
    }
    let end = second + len;
    self.cursor = end;
    *token = Token {
      kind: TokenKind::Ident,
      span: Span::from_source_offsets(start, end),
      line_break_before,
      contains_escape: false,
      contextual: Contextual::None,
    };
    Ok(())
  }

  /// 前两块都属于名称的标识符。
  #[inline(never)]
  fn next_very_long_identifier(
    &mut self,
    token: &mut Token,
    start: usize,
    line_break_before: bool,
  ) -> Result<(), LexError> {
    let bytes = self.source.as_bytes();
    if let Some(end) = find_byte(bytes, start + 2 * BLOCK, ends_ascii_name)
      && BYTE_INFO[usize::from(bytes[end])].group & GROUP_NAME == 0
    {
      self.cursor = end;
      *token = Token {
        kind: TokenKind::Ident,
        span: Span::from_source_offsets(start, end),
        line_break_before,
        contains_escape: false,
        contextual: Contextual::None,
      };
      return Ok(());
    }
    self.next_slow(token, start, line_break_before)
  }

  /// 引号在 `start` 处的字符串，主体没有转义而且在一块之内结束；其余（含错误）交给 [`Self::next_slow`]。
  #[inline(never)]
  fn next_short_string(
    &mut self,
    token: &mut Token,
    start: usize,
    line_break_before: bool,
  ) -> Result<(), LexError> {
    let bytes = self.source.as_bytes();
    let quote = bytes[start];
    let body = start + 1;
    if let Some(block) = bytes[body..].first_chunk() {
      let stops = block_mask(block, |byte| ends_string_run(byte, quote));
      let len = stops.trailing_zeros() as usize;
      if block.get(len) == Some(&quote) {
        let end = body + len + 1;
        self.cursor = end;
        *token = Token {
          kind: TokenKind::String,
          span: Span::from_source_offsets(start, end),
          line_break_before,
          contains_escape: false,
          contextual: Contextual::None,
        };
        return Ok(());
      }
    }
    self.next_slow(token, start, line_break_before)
  }

  /// `#` 在 `start` 处的私有名称，只含 ASCII 字符而且在一块之内结束；其余（含错误）交给
  /// [`Self::next_slow`]。
  #[inline(never)]
  fn next_private_name(
    &mut self,
    token: &mut Token,
    start: usize,
    line_break_before: bool,
  ) -> Result<(), LexError> {
    let name = start + 1;
    if let Some(block) = self.source.as_bytes()[name..].first_chunk::<BLOCK>()
      && matches!(block[0], ascii_id_start!())
    {
      let stops = block_mask(block, ends_ascii_name);
      let len = stops.trailing_zeros() as usize;
      if let Some(&stop) = block.get(len)
        && BYTE_INFO[usize::from(stop)].group & GROUP_NAME == 0
      {
        let end = name + len;
        self.cursor = end;
        *token = Token {
          kind: TokenKind::PrivateName,
          span: Span::from_source_offsets(start, end),
          line_break_before,
          contains_escape: false,
          contextual: Contextual::None,
        };
        return Ok(());
      }
    }
    self.next_slow(token, start, line_break_before)
  }

  /// 跳过 `start` 处连续的换行与缩进，再扫描之后的 token。
  #[inline(never)]
  fn next_after_line_break(&mut self, token: &mut Token, start: usize) -> Result<(), LexError> {
    let bytes = self.source.as_bytes();
    let start = Self::skip_line_breaks(bytes, start + 1);
    match bytes[start..].first_chunk() {
      Some(head) => self.next_at(token, start, head, true),
      None => self.next_slow(token, start, true),
    }
  }

  /// 能扫描任何 token 的完整版本，从 `start` 处继续；快路径只处理其中常见的几种，结果必须与它一致。
  #[inline(never)]
  fn next_slow(
    &mut self,
    token: &mut Token,
    start: usize,
    mut line_break_before: bool,
  ) -> Result<(), LexError> {
    self.cursor = start;
    loop {
      let start = self.cursor;
      let Some(&byte) = self.source.as_bytes().get(start) else {
        *token = Token {
          kind: TokenKind::Eof,
          span: Span::from_source_offsets(start, start),
          line_break_before,
          contains_escape: false,
          contextual: Contextual::None,
        };
        return Ok(());
      };
      self.cursor = start + 1;
      let mut contains_escape = false;
      let mut contextual = Contextual::None;
      // 运算符按最长匹配。此处先扫描除法标点，表达式开头的 `/` 由 parser 决定是否重扫。
      let kind = match byte {
        b' ' | b'\t' | 0x0B | 0x0C => continue,
        b'\n' | b'\r' => {
          line_break_before = true;
          self.cursor = Self::skip_line_breaks(self.source.as_bytes(), self.cursor);
          continue;
        }
        b'#' if start == 0 && self.take_ascii(b'!') => {
          self.skip_line_comment();
          continue;
        }
        ascii_id_start!() => {
          let (kind, escaped, word) = self.scan_ascii_identifier(start)?;
          contains_escape = escaped;
          contextual = word;
          kind
        }
        b'\\' => {
          self.cursor = start;
          let (kind, escaped) = self.scan_identifier_slow(start)?;
          contains_escape = escaped;
          kind
        }
        0x80..=0xFF => match self.scan_non_ascii(start)? {
          NonAscii::Token(kind, escaped) => {
            contains_escape = escaped;
            kind
          }
          NonAscii::LineTerminator => {
            line_break_before = true;
            continue;
          }
          NonAscii::Whitespace => continue,
        },
        b'(' => TokenKind::LParen,
        b')' => TokenKind::RParen,
        b'{' => TokenKind::LBrace,
        b'}' => TokenKind::RBrace,
        b',' => TokenKind::Comma,
        b';' => TokenKind::Semi,
        b':' => TokenKind::Colon,
        b'[' => TokenKind::LBracket,
        b']' => TokenKind::RBracket,
        // `.5` 是小数（ES2026 §12.9.3 DecimalLiteral）；`...` 是展开与剩余元素的标点（§12.8）
        b'.' if self.peek_byte().is_some_and(|byte| byte.is_ascii_digit()) => {
          // 对数字 token，`contains_escape` 表示原文含数字分隔符
          let (kind, has_separator) = self.scan_number(b'.')?;
          contains_escape = has_separator;
          kind
        }
        b'.' if self.source.as_bytes()[self.cursor..].starts_with(b"..") => {
          self.cursor += 2;
          TokenKind::DotDotDot
        }
        b'.' => TokenKind::Dot,
        b'=' if self.take_ascii(b'>') => TokenKind::Arrow,
        b'=' if self.take_ascii(b'=') => {
          if self.take_ascii(b'=') {
            TokenKind::EqualEqualEqual
          } else {
            TokenKind::EqualEqual
          }
        }
        b'=' => TokenKind::Equal,
        // 第一个 `+` 已读走，这里尝试消费紧跟的第二个 `+`。
        b'+' if self.take_ascii(b'+') => TokenKind::PlusPlus,
        b'+' if self.take_ascii(b'=') => TokenKind::PlusEqual,
        b'+' => TokenKind::Plus,
        b'-' if self.take_ascii(b'-') => {
          // ES2026 Annex B.1.1 SingleLineHTMLCloseComment：行首的 `-->` 开始单行注释，不是
          // `--` 和 `>`。前面可以有空白和不含换行的块注释；含换行的块注释也算行首
          // （MultiLineComment 后的 HTMLCloseComment）。源码起点的情形见
          // `skip_html_close_comment_at_start`。
          if line_break_before && self.features.html_comments && self.peek_byte() == Some(b'>') {
            self.skip_line_comment();
            self.record_comment(CommentKind::HtmlClose, start);
            continue;
          }
          TokenKind::MinusMinus
        }
        b'-' if self.take_ascii(b'=') => TokenKind::MinusEqual,
        b'-' => TokenKind::Minus,
        b'*' if self.take_ascii(b'*') => {
          if self.take_ascii(b'=') {
            TokenKind::StarStarEqual
          } else {
            TokenKind::StarStar
          }
        }
        b'*' if self.take_ascii(b'=') => TokenKind::StarEqual,
        b'*' => TokenKind::Star,
        b'/' if self.take_ascii(b'/') => {
          self.skip_line_comment();
          self.record_comment(CommentKind::Line, start);
          continue;
        }
        b'/' if self.peek_byte() == Some(b'*') => {
          line_break_before |= self.skip_block_comment(start)?;
          self.record_comment(CommentKind::Block, start);
          continue;
        }
        b'/' if self.take_ascii(b'=') => TokenKind::SlashEqual,
        b'/' => TokenKind::Slash,
        b'%' if self.take_ascii(b'=') => TokenKind::PercentEqual,
        b'%' => TokenKind::Percent,
        b'&' if self.take_ascii(b'&') => {
          if self.take_ascii(b'=') {
            TokenKind::AmpersandAmpersandEqual
          } else {
            TokenKind::AmpersandAmpersand
          }
        }
        b'&' if self.take_ascii(b'=') => TokenKind::AmpersandEqual,
        b'&' => TokenKind::Ampersand,
        b'|' if self.take_ascii(b'|') => {
          if self.take_ascii(b'=') {
            TokenKind::PipePipeEqual
          } else {
            TokenKind::PipePipe
          }
        }
        b'|' if self.take_ascii(b'=') => TokenKind::PipeEqual,
        b'|' => TokenKind::Pipe,
        b'^' if self.take_ascii(b'=') => TokenKind::CaretEqual,
        b'^' => TokenKind::Caret,
        b'!' if self.take_ascii(b'=') => {
          if self.take_ascii(b'=') {
            TokenKind::BangEqualEqual
          } else {
            TokenKind::BangEqual
          }
        }
        b'!' => TokenKind::Bang,
        b'~' => TokenKind::Tilde,
        b'?' if self.take_ascii(b'?') => {
          if self.take_ascii(b'=') {
            TokenKind::QuestionQuestionEqual
          } else {
            TokenKind::QuestionQuestion
          }
        }
        // ES2026 §12.8 OptionalChainingPunctuator :: `?.` [lookahead ∉ DecimalDigit]：
        // `a?.5:1` 是条件表达式 `a ? .5 : 1`。
        b'?'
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
        b'?' => TokenKind::Question,
        b'<' if self.take_ascii(b'<') => {
          if self.take_ascii(b'=') {
            TokenKind::LessLessEqual
          } else {
            TokenKind::LessLess
          }
        }
        b'<' if self.take_ascii(b'=') => TokenKind::LessEqual,
        // ES2026 Annex B.1.1 SingleLineHTMLOpenComment：Script 中任意位置的 `<!--` 开始注释。
        // 最长匹配先取 `<<`，所以 `a<<!--b` 是 `<<` 后接 `!`、`--`。
        b'<' if self.features.html_comments && self.source[self.cursor..].starts_with("!--") => {
          self.skip_line_comment();
          self.record_comment(CommentKind::HtmlOpen, start);
          continue;
        }
        b'<' => TokenKind::Less,
        // `>=`、`>>` 等由 parser 驱动重新扫描，见 `rescan_greater_than`。
        b'>' => TokenKind::Greater,
        b'0'..=b'9' => {
          // 对数字与 BigInt token，`contains_escape` 表示原文含数字分隔符
          let (kind, has_separator) = self.scan_number(byte)?;
          contains_escape = has_separator;
          kind
        }
        b'\'' | b'"' => {
          contains_escape = self.scan_string(byte)?;
          TokenKind::String
        }
        // NoSubstitutionTemplate 或 TemplateHead（ES2026 §12.9.6）。对模板 token，
        // `contains_escape` 表示 cooked 或 raw 与源码不同。
        b'`' => {
          let (tail, needs_cooking) = self.scan_template_characters(start)?;
          contains_escape = needs_cooking;
          if tail {
            TokenKind::NoSubstitutionTemplate
          } else {
            TokenKind::TemplateHead
          }
        }
        // PrivateIdentifier :: # IdentifierName（ES2026 §12.7）。源码起点的 `#!` 已按 hashbang
        // 跳过；`#` 本身不能写成转义。
        b'#' => {
          contains_escape = self.scan_private_name(start)?;
          TokenKind::PrivateName
        }
        b'@' if self.features.decorators => TokenKind::At,
        _ => {
          return Err(LexError::from(ParseError {
            offset: source_offset(start),
            kind: ParseErrorKind::InvalidCharacter {
              character: char::from(byte),
            },
          }));
        }
      };
      *token = Token {
        kind,
        span: Span::from_source_offsets(start, self.cursor),
        line_break_before,
        contains_escape,
        contextual,
      };
      return Ok(());
    }
  }

  /// 游标位置：lexer 唯一随扫描变化的状态，试探回溯只需记下它，见 `parser::checkpoint`。
  #[inline]
  pub(super) fn cursor(&self) -> usize {
    self.cursor
  }

  /// 把游标移回 `cursor`（之前由 [`Self::cursor`] 取得的 token 边界），丢弃其后收集的注释。
  #[inline]
  pub(super) fn reset_to(&mut self, cursor: usize) {
    self.cursor = cursor;
    if let Some(comments) = self.comments {
      discard_comments_from(comments, cursor);
    }
  }

  /// 从源码偏移 `offset` 起扫描的副本：回看已解析节点之后的 token，只用于少见的诊断路径。
  /// `offset` 必须是某个 token 的边界。
  pub(super) fn at_offset(&self, offset: usize) -> Self {
    Self {
      cursor: offset,
      ..self.clone()
    }
  }

  /// 游标处的字节，不跳过空白或注释。到达末尾时返回 `None`。
  pub(super) fn peek_byte(&self) -> Option<u8> {
    self.source.as_bytes().get(self.cursor).copied()
  }

  /// 把刚扫描出的单个 `>` 与紧随其后的 `>`、`=` 合并成 `>=`、`>>`、`>>=`、`>>>`、`>>>=`，
  /// 对应 TypeScript main `tsc/internal/scanner/scanner.go` 的 `ReScanGreaterThanToken`。
  ///
  /// 只由 parser 在二元运算符位置调用：类型实参和类型参数的 `>` 不能合并（`a<b<c>>`）。
  /// `token` 必须是最近一次 [`Self::next`] 或 [`Self::next_into`] 的结果，游标正好在它之后；中间有空白或注释时不合并，
  /// `a > = b`、`a >/**/> b` 不是复合运算符（ES2026 §12.8 的 Punctuator 是单个 token）。
  pub(super) fn rescan_greater_than(&mut self, token: Token) -> Token {
    debug_assert_eq!(token.kind, TokenKind::Greater);
    self.debug_assert_last_token(token);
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

  /// 重新扫描刚扫描出的 1 字节 token `token`：从它之后按 `goal` 的词法目标继续，返回从同一起点
  /// 开始的新 token，`line_break_before` 不变。
  ///
  /// - [`Rescan::RegExp`]：`token` 是 `/` 或 `/=`，结果是 [`TokenKind::RegExp`]；`/=/` 中的 `=`
  ///   是正则的第一个字符（ES2026 §12.9.5 RegularExpressionFirstChar）。
  /// - [`Rescan::TemplateContinuation`]：`token` 是 `}`，结果是 [`TokenKind::TemplateMiddle`] 或
  ///   [`TokenKind::TemplateTail`]，`contains_escape` 的含义与模板开头相同。
  ///
  /// 与 [`Self::rescan_greater_than`] 一样，`token` 必须是最近一次扫描的结果。克隆出来做前瞻的
  /// lexer 不会重新扫描，越过 `/` 或 `}` 之后的 token 可能切错，前瞻要在这里保守地停下。
  pub(super) fn rescan(&mut self, token: Token, goal: Rescan) -> Result<Token, ParseError> {
    self.debug_assert_last_token(token);
    let start = token.span.start as usize;
    self.cursor = start + 1;
    let (kind, contains_escape) = match goal {
      Rescan::RegExp => {
        debug_assert!(matches!(
          token.kind,
          TokenKind::Slash | TokenKind::SlashEqual
        ));
        self.scan_regexp(start)?;
        (TokenKind::RegExp, false)
      }
      Rescan::TemplateContinuation => {
        debug_assert_eq!(token.kind, TokenKind::RBrace);
        let (tail, needs_cooking) = self.scan_template_characters(start)?;
        let kind = if tail {
          TokenKind::TemplateTail
        } else {
          TokenKind::TemplateMiddle
        };
        (kind, needs_cooking)
      }
      Rescan::LessThan => {
        debug_assert_eq!(token.kind, TokenKind::LessLess);
        (TokenKind::Less, false)
      }
    };
    Ok(Token {
      kind,
      span: Span::from_source_offsets(start, self.cursor),
      contains_escape,
      ..token
    })
  }

  /// JSX 子节点位置的 token（tsc scanner.go `ScanJsxTokenEx`）：从游标起扫描，不跳过空白与注释。
  ///
  /// 结果是 `<`、`</`（[`TokenKind::LessSlash`]，两个字符紧连）、`{`、源码末尾，或直到下一个 `{`、`<`
  /// 之前的 [`TokenKind::JsxText`]（含空白、换行与 `//`、`/*` 之类的原文）。文本中的 `>` 与 `}` 是
  /// 语法错误（tsc 的 TS1382、TS1381），报 [`ParseErrorKind::UnexpectedJsxTextCharacter`]。由 parser
  /// 在开始标签的 `>`、子节点之后调用，游标须在上一个 token 之后。
  pub(super) fn scan_jsx_child(&mut self) -> Result<Token, ParseError> {
    let start = self.cursor;
    let bytes = self.source.as_bytes();
    let mut has_ampersand = false;
    let (kind, end) = match bytes.get(start) {
      None => (TokenKind::Eof, start),
      Some(b'<') if bytes.get(start + 1) == Some(&b'/') => (TokenKind::LessSlash, start + 2),
      Some(b'<') => (TokenKind::Less, start + 1),
      Some(b'{') => (TokenKind::LBrace, start + 1),
      Some(_) => {
        let mut at = start;
        while let Some(&byte) = bytes.get(at) {
          match byte {
            b'{' | b'<' => break,
            b'>' | b'}' => {
              self.cursor = at;
              return Err(self.err(ParseErrorKind::UnexpectedJsxTextCharacter {
                character: char::from(byte),
              }));
            }
            // 在循环内记下，比扫描完再查一遍整段少 3% 的解析 Ir（`jsx-text-tsx`）。
            b'&' => {
              has_ampersand = true;
              at += 1;
            }
            // `>`、`}`、`{`、`<` 都是 ASCII，UTF-8 的多字节字符不会被误认。
            _ => at += 1,
          }
        }
        (TokenKind::JsxText, at)
      }
    };
    self.cursor = end;
    Ok(Token {
      kind,
      span: Span::from_source_offsets(start, end),
      line_break_before: false,
      contains_escape: has_ampersand,
      contextual: Contextual::None,
    })
  }

  /// 把刚扫描出的名称 token `token` 与紧随其后的 `-`、标识符字符合并成 JSX 标识符（tsc scanner.go
  /// `ScanJsxIdentifier`，`IsIdentifierPartEx` 的 JSX 变体多出 `-`），例如 `data-id`、`aria-label`。
  /// 合并后的 token 总是 [`TokenKind::Ident`]；之后没有 `-` 时原样返回。
  ///
  /// 不合并转义：tsc 合并后也对含转义的 JSX 名称报 TS17021，`-` 之后的 `\` 在这里留给下一个
  /// token，同样是语法错误。
  pub(super) fn extend_jsx_identifier(&mut self, token: Token) -> Token {
    self.debug_assert_last_token(token);
    let bytes = self.source.as_bytes();
    let mut at = self.cursor;
    while let Some(&byte) = bytes.get(at) {
      if byte == b'-' || IS_ID_PART[usize::from(byte)] {
        at += 1;
      } else if byte >= 0x80
        && let Some(ch) = self.source[at..].chars().next()
        && is_identifier_part(ch)
      {
        at += ch.len_utf8();
      } else {
        break;
      }
    }
    if at == self.cursor {
      return token;
    }
    self.cursor = at;
    Token {
      kind: TokenKind::Ident,
      span: Span::from_source_offsets(token.span.start as usize, at),
      contextual: Contextual::None,
      ..token
    }
  }

  /// JSX 属性 `=` 之后的字符串（tsc scanner.go `ScanJsxAttributeValue` 与 `scanString` 的
  /// `jsxAttributeString`）：游标在 `=` 之后，先跳过空白与换行，若是引号就扫描到同一种引号为止，
  /// 不解析 `\` 转义，可以跨行，返回 [`TokenKind::String`]（`contains_escape` 表示含 `&`，字符引用
  /// 由 parser 解码）。其余情形不移动游标、返回 `None`，由 parser 照常扫描下一个 token（tsc 同样回到常规扫描，
  /// `=` 与引号之间有注释时得到的是普通字符串）。
  pub(super) fn scan_jsx_attribute_string(&mut self) -> Result<Option<Token>, ParseError> {
    let bytes = self.source.as_bytes();
    let mut at = self.cursor;
    let mut line_break_before = false;
    loop {
      match bytes.get(at) {
        Some(b' ' | b'\t' | 0x0B | 0x0C) => at += 1,
        Some(b'\n' | b'\r') => {
          line_break_before = true;
          at += 1;
        }
        Some(0x80..) => {
          if is_ls_or_ps(bytes, at) {
            line_break_before = true;
            at += 3;
          } else if let Some(ch) = self.source[at..].chars().next()
            && is_unicode_whitespace(ch)
          {
            at += ch.len_utf8();
          } else {
            break;
          }
        }
        _ => break,
      }
    }
    let Some(&quote @ (b'"' | b'\'')) = bytes.get(at) else {
      return Ok(None);
    };
    let Some(length) = bytes[at + 1..].iter().position(|&byte| byte == quote) else {
      self.cursor = bytes.len();
      return Err(self.err(ParseErrorKind::UnterminatedString));
    };
    let end = at + 1 + length + 1;
    self.cursor = end;
    Ok(Some(Token {
      kind: TokenKind::String,
      span: Span::from_source_offsets(at, end),
      line_break_before,
      contains_escape: bytes[at + 1..end - 1].contains(&b'&'),
      contextual: Contextual::None,
    }))
  }

  /// 重新扫描的共同前提：`token` 是最近一次扫描的结果，游标正好在它之后。
  #[inline]
  fn debug_assert_last_token(&self, token: Token) {
    debug_assert_eq!(token.span.end as usize, self.cursor);
  }
}
