//! wire 的 token 段：种类的编号与分类、各标记，以及编码。
//!
//! 种类比 [`TokenKind`] 细：上下文关键字（`async`、`type` 等）与各种进制的数字各有编号，由原文得出。名称、分类
//! 与优先级同 Yuku 的 `TokenKind`，`js/tokens.mjs` 与 `js/tokens.d.ts` 中的表由这里生成。
//!
//! 与其他各段不同，token 的位置是 UTF-16 偏移：在 JavaScript 中换算要扫描一遍源码，而读出全部 token 时每个位置
//! 都用得到。

use super::TOKEN_WORDS;
use crate::TokenKind;
use crate::ast::{Token, TokenFlags};
use crate::parser::{TemplateProblem, string_has_lone_surrogate, template_problem};
use crate::position::AscendingUtf16Offsets;
#[cfg(test)]
use std::fmt::Write as _;

/// token 第一个字的各个位：低 8 位是种类的编号，其后依次是 4 位标记、9 位分类与 5 位优先级。
///
/// 分类与优先级由种类决定，仍写入 wire：JavaScript 读取时不必再按种类查表。
mod bits {
  /// 种类的编号。
  #[cfg(test)]
  pub(super) const KIND: u32 = 0xff;
  /// [`TokenFlags`](crate::ast::TokenFlags) 的两位从这里开始。
  pub(super) const FLAGS_SHIFT: u32 = 8;
  /// 模板的一段中有格式错误的转义。
  pub(super) const INVALID_ESCAPE: u32 = 1 << 10;
  /// 字符串或模板的一段的值中有孤立代理项。
  pub(super) const LONE_SURROGATE: u32 = 1 << 11;

  pub(super) const NUMERIC: u32 = 1 << 12;
  pub(super) const BINARY: u32 = 1 << 13;
  pub(super) const LOGICAL: u32 = 1 << 14;
  pub(super) const UNARY: u32 = 1 << 15;
  pub(super) const ASSIGNMENT: u32 = 1 << 16;
  /// 标识符或关键字。
  pub(super) const IDENTIFIER_LIKE: u32 = 1 << 17;
  /// 总是保留，不能作标识符。
  pub(super) const ALWAYS_RESERVED: u32 = 1 << 18;
  /// 只在严格模式中保留。
  pub(super) const STRICT_RESERVED: u32 = 1 << 19;
  /// 保留字或上下文关键字。
  pub(super) const KEYWORD: u32 = 1 << 20;
  pub(super) const PRECEDENCE_SHIFT: u32 = 21;

  pub(super) const CONTEXTUAL: u32 = KEYWORD | IDENTIFIER_LIKE;
  pub(super) const RESERVED: u32 = CONTEXTUAL | ALWAYS_RESERVED;
  pub(super) const STRICT: u32 = CONTEXTUAL | STRICT_RESERVED;
}
const _: () = assert!(
  TokenFlags::LINE_BREAK_BEFORE
    .with(TokenFlags::CONTAINS_ESCAPE)
    .wire_bits()
    == 0b11
);

/// 每行是 `名称 = 编号 [分类] 优先级;`，后两项可以省略。
macro_rules! token_codes {
  ($($name:ident = $code:literal $([$($class:ident)|+])? $($precedence:literal)?;)*) => {
    /// token 的种类。值是第一个字中除标记以外的部分，见 [`bits`]；编号从 1 开始连续。
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    #[repr(u32)]
    #[allow(clippy::upper_case_acronyms, reason = "变体名就是 JavaScript 中的名称，同 Yuku")]
    pub(crate) enum TokenCode {
      $($name = $code $($(| bits::$class)+)? $(| $precedence << bits::PRECEDENCE_SHIFT)?,)*
    }

    /// 各个种类与它在 JavaScript 中的名称，按编号排列。
    #[cfg(test)]
    pub(crate) const TOKEN_CODES: &[(TokenCode, &str)] =
      &[$((TokenCode::$name, stringify!($name)),)*];
  };
}

token_codes! {
  NumericLiteral = 1 [NUMERIC];
  HexLiteral = 2 [NUMERIC];
  OctalLiteral = 3 [NUMERIC];
  BinaryLiteral = 4 [NUMERIC];
  BigintLiteral = 5 [NUMERIC];
  StringLiteral = 6;
  RegexLiteral = 7;
  NoSubstitutionTemplate = 8 17;
  TemplateHead = 9 17;
  TemplateMiddle = 10;
  TemplateTail = 11;
  True = 12 [RESERVED];
  False = 13 [RESERVED];
  NullLiteral = 14 [RESERVED];

  Plus = 15 [BINARY | UNARY] 11;
  Minus = 16 [BINARY | UNARY] 11;
  Star = 17 [BINARY] 12;
  Slash = 18 [BINARY] 12;
  Percent = 19 [BINARY] 12;
  Exponent = 20 [BINARY] 13;
  Assign = 21 [ASSIGNMENT] 2;
  PlusAssign = 22 [ASSIGNMENT] 2;
  MinusAssign = 23 [ASSIGNMENT] 2;
  StarAssign = 24 [ASSIGNMENT] 2;
  SlashAssign = 25 [ASSIGNMENT] 2;
  PercentAssign = 26 [ASSIGNMENT] 2;
  ExponentAssign = 27 [ASSIGNMENT] 2;
  Increment = 28 15;
  Decrement = 29 15;
  Equal = 30 [BINARY] 8;
  NotEqual = 31 [BINARY] 8;
  StrictEqual = 32 [BINARY] 8;
  StrictNotEqual = 33 [BINARY] 8;
  LessThan = 34 [BINARY] 9;
  GreaterThan = 35 [BINARY] 9;
  LessThanEqual = 36 [BINARY] 9;
  GreaterThanEqual = 37 [BINARY] 9;
  LogicalAnd = 38 [LOGICAL] 4;
  LogicalOr = 39 [LOGICAL] 3;
  LogicalNot = 40 [UNARY] 14;
  BitwiseAnd = 41 [BINARY] 7;
  BitwiseOr = 42 [BINARY] 5;
  BitwiseXor = 43 [BINARY] 6;
  BitwiseNot = 44 [UNARY];
  LeftShift = 45 [BINARY] 10;
  RightShift = 46 [BINARY] 10;
  UnsignedRightShift = 47 [BINARY] 10;
  BitwiseAndAssign = 48 [ASSIGNMENT] 2;
  BitwiseOrAssign = 49 [ASSIGNMENT] 2;
  BitwiseXorAssign = 50 [ASSIGNMENT] 2;
  LeftShiftAssign = 51 [ASSIGNMENT] 2;
  RightShiftAssign = 52 [ASSIGNMENT] 2;
  UnsignedRightShiftAssign = 53 [ASSIGNMENT] 2;
  NullishCoalescing = 54 [LOGICAL] 3;
  NullishAssign = 55 [ASSIGNMENT] 2;
  LogicalAndAssign = 56 [ASSIGNMENT] 2;
  LogicalOrAssign = 57 [ASSIGNMENT] 2;
  OptionalChaining = 58 17;
  LeftParen = 59 17;
  RightParen = 60;
  LeftBrace = 61;
  RightBrace = 62;
  LeftBracket = 63 17;
  RightBracket = 64;
  Semicolon = 65;
  Comma = 66 1;
  Dot = 67 17;
  Spread = 68;
  Arrow = 69 2;
  Question = 70 2;
  Colon = 71;
  At = 72;

  If = 73 [RESERVED];
  Else = 74 [RESERVED];
  Switch = 75 [RESERVED];
  Case = 76 [RESERVED];
  Default = 77 [RESERVED];
  For = 78 [RESERVED];
  While = 79 [RESERVED];
  Do = 80 [RESERVED];
  Break = 81 [RESERVED];
  Continue = 82 [RESERVED];
  Function = 83 [RESERVED];
  Return = 84 [RESERVED];
  Async = 85 [CONTEXTUAL];
  Await = 86 [CONTEXTUAL];
  Yield = 87 [STRICT];
  Var = 88 [RESERVED];
  Let = 89 [STRICT];
  Const = 90 [RESERVED];
  Using = 91 [CONTEXTUAL];
  Class = 92 [RESERVED];
  Extends = 93 [RESERVED];
  Super = 94 [RESERVED];
  Static = 95 [STRICT];
  Enum = 96 [RESERVED];
  Public = 97 [STRICT];
  Private = 98 [STRICT];
  Protected = 99 [STRICT];
  Interface = 100 [STRICT];
  Implements = 101 [STRICT];
  Package = 102 [STRICT];
  Import = 103 [RESERVED];
  Export = 104 [RESERVED];
  From = 105 [CONTEXTUAL];
  As = 106 [CONTEXTUAL] 9;
  Namespace = 107 [CONTEXTUAL];
  Assert = 108 [CONTEXTUAL];
  Source = 109 [CONTEXTUAL];
  Defer = 110 [CONTEXTUAL];
  Try = 111 [RESERVED];
  Catch = 112 [RESERVED];
  Finally = 113 [RESERVED];
  Throw = 114 [RESERVED];
  New = 115 [RESERVED];
  This = 116 [RESERVED];
  Typeof = 117 [RESERVED | UNARY];
  Instanceof = 118 [RESERVED | BINARY] 9;
  In = 119 [RESERVED | BINARY] 9;
  Of = 120 [CONTEXTUAL];
  Delete = 121 [RESERVED | UNARY];
  Void = 122 [RESERVED | UNARY];
  With = 123 [RESERVED];
  Debugger = 124 [RESERVED];
  Identifier = 125 [IDENTIFIER_LIKE];
  PrivateIdentifier = 126;
  Get = 127 [CONTEXTUAL];
  Set = 128 [CONTEXTUAL];
  Accessor = 129 [IDENTIFIER_LIKE];
  Constructor = 130 [IDENTIFIER_LIKE];
  Declare = 131 [CONTEXTUAL];
  Type = 132 [CONTEXTUAL];
  Abstract = 133 [CONTEXTUAL];
  Override = 134 [CONTEXTUAL];
  Readonly = 135 [CONTEXTUAL];
  Keyof = 136 [CONTEXTUAL];
  Unique = 137 [CONTEXTUAL];
  Infer = 138 [CONTEXTUAL];
  Out = 139 [CONTEXTUAL];
  Asserts = 140 [CONTEXTUAL];
  Satisfies = 141 [CONTEXTUAL] 9;
  Intrinsic = 142 [CONTEXTUAL];
  Is = 143 [CONTEXTUAL];
  Global = 144 [CONTEXTUAL];
  Module = 145 [CONTEXTUAL];
  Require = 146 [CONTEXTUAL];
  Any = 147 [CONTEXTUAL];
  Bigint = 148 [CONTEXTUAL];
  Boolean = 149 [CONTEXTUAL];
  Never = 150 [CONTEXTUAL];
  Number = 151 [CONTEXTUAL];
  Object = 152 [CONTEXTUAL];
  String = 153 [CONTEXTUAL];
  Symbol = 154 [CONTEXTUAL];
  Undefined = 155 [CONTEXTUAL];
  Unknown = 156 [CONTEXTUAL];

  JSXIdentifier = 157;
  JSXText = 158;
  LessThanSlash = 159;
  EOF = 160;
}

/// 标识符是不是上下文关键字。含转义的原文总不是（ES2026 §5.1.5）。
fn word_code(word: &[u8]) -> TokenCode {
  match word {
    b"abstract" => TokenCode::Abstract,
    b"accessor" => TokenCode::Accessor,
    b"any" => TokenCode::Any,
    b"as" => TokenCode::As,
    b"assert" => TokenCode::Assert,
    b"asserts" => TokenCode::Asserts,
    b"async" => TokenCode::Async,
    b"bigint" => TokenCode::Bigint,
    b"boolean" => TokenCode::Boolean,
    b"constructor" => TokenCode::Constructor,
    b"declare" => TokenCode::Declare,
    b"defer" => TokenCode::Defer,
    b"from" => TokenCode::From,
    b"get" => TokenCode::Get,
    b"global" => TokenCode::Global,
    b"implements" => TokenCode::Implements,
    b"infer" => TokenCode::Infer,
    b"interface" => TokenCode::Interface,
    b"intrinsic" => TokenCode::Intrinsic,
    b"is" => TokenCode::Is,
    b"keyof" => TokenCode::Keyof,
    b"let" => TokenCode::Let,
    b"module" => TokenCode::Module,
    b"namespace" => TokenCode::Namespace,
    b"never" => TokenCode::Never,
    b"number" => TokenCode::Number,
    b"object" => TokenCode::Object,
    b"of" => TokenCode::Of,
    b"out" => TokenCode::Out,
    b"override" => TokenCode::Override,
    b"package" => TokenCode::Package,
    b"private" => TokenCode::Private,
    b"protected" => TokenCode::Protected,
    b"public" => TokenCode::Public,
    b"readonly" => TokenCode::Readonly,
    b"require" => TokenCode::Require,
    b"satisfies" => TokenCode::Satisfies,
    b"set" => TokenCode::Set,
    b"source" => TokenCode::Source,
    b"static" => TokenCode::Static,
    b"string" => TokenCode::String,
    b"symbol" => TokenCode::Symbol,
    b"type" => TokenCode::Type,
    b"undefined" => TokenCode::Undefined,
    b"unique" => TokenCode::Unique,
    b"unknown" => TokenCode::Unknown,
    b"using" => TokenCode::Using,
    _ => TokenCode::Identifier,
  }
}

/// 数字的进制。`017` 是八进制，`089` 是十进制（ES2026 §12.9.3）。
fn number_code(number: &[u8]) -> TokenCode {
  match number {
    [b'0', b'x' | b'X', ..] => TokenCode::HexLiteral,
    [b'0', b'o' | b'O', ..] => TokenCode::OctalLiteral,
    [b'0', b'b' | b'B', ..] => TokenCode::BinaryLiteral,
    [b'0', digits @ ..]
      if !digits.is_empty() && digits.iter().all(|digit| matches!(digit, b'0'..=b'7')) =>
    {
      TokenCode::OctalLiteral
    }
    _ => TokenCode::NumericLiteral,
  }
}

/// `kind` 的编号。标识符与数字还要看原文，见 [`word_code`] 与 [`number_code`]。不写 `_ =>`：新增的种类须在这里给出编号。
#[inline]
fn fixed_code(kind: TokenKind) -> TokenCode {
  match kind {
    TokenKind::Ident => TokenCode::Identifier,
    TokenKind::Number => TokenCode::NumericLiteral,
    TokenKind::BigInt => TokenCode::BigintLiteral,
    TokenKind::String => TokenCode::StringLiteral,
    TokenKind::RegExp => TokenCode::RegexLiteral,
    TokenKind::NoSubstitutionTemplate => TokenCode::NoSubstitutionTemplate,
    TokenKind::TemplateHead => TokenCode::TemplateHead,
    TokenKind::TemplateMiddle => TokenCode::TemplateMiddle,
    TokenKind::TemplateTail => TokenCode::TemplateTail,
    TokenKind::PrivateName => TokenCode::PrivateIdentifier,
    TokenKind::JsxIdentifier => TokenCode::JSXIdentifier,
    TokenKind::JsxText => TokenCode::JSXText,

    TokenKind::Await => TokenCode::Await,
    TokenKind::Break => TokenCode::Break,
    TokenKind::Case => TokenCode::Case,
    TokenKind::Catch => TokenCode::Catch,
    TokenKind::Class => TokenCode::Class,
    TokenKind::Const => TokenCode::Const,
    TokenKind::Continue => TokenCode::Continue,
    TokenKind::Debugger => TokenCode::Debugger,
    TokenKind::Default => TokenCode::Default,
    TokenKind::Delete => TokenCode::Delete,
    TokenKind::Do => TokenCode::Do,
    TokenKind::Else => TokenCode::Else,
    TokenKind::Enum => TokenCode::Enum,
    TokenKind::Export => TokenCode::Export,
    TokenKind::Extends => TokenCode::Extends,
    TokenKind::False => TokenCode::False,
    TokenKind::Finally => TokenCode::Finally,
    TokenKind::For => TokenCode::For,
    TokenKind::Function => TokenCode::Function,
    TokenKind::If => TokenCode::If,
    TokenKind::Import => TokenCode::Import,
    TokenKind::In => TokenCode::In,
    TokenKind::Instanceof => TokenCode::Instanceof,
    TokenKind::New => TokenCode::New,
    TokenKind::Null => TokenCode::NullLiteral,
    TokenKind::Return => TokenCode::Return,
    TokenKind::Super => TokenCode::Super,
    TokenKind::Switch => TokenCode::Switch,
    TokenKind::This => TokenCode::This,
    TokenKind::Throw => TokenCode::Throw,
    TokenKind::True => TokenCode::True,
    TokenKind::Try => TokenCode::Try,
    TokenKind::Typeof => TokenCode::Typeof,
    TokenKind::Var => TokenCode::Var,
    TokenKind::Void => TokenCode::Void,
    TokenKind::While => TokenCode::While,
    TokenKind::With => TokenCode::With,
    TokenKind::Yield => TokenCode::Yield,

    TokenKind::At => TokenCode::At,
    TokenKind::LParen => TokenCode::LeftParen,
    TokenKind::RParen => TokenCode::RightParen,
    TokenKind::LBrace => TokenCode::LeftBrace,
    TokenKind::RBrace => TokenCode::RightBrace,
    TokenKind::LBracket => TokenCode::LeftBracket,
    TokenKind::RBracket => TokenCode::RightBracket,
    TokenKind::Dot => TokenCode::Dot,
    TokenKind::DotDotDot => TokenCode::Spread,
    TokenKind::Comma => TokenCode::Comma,
    TokenKind::Colon => TokenCode::Colon,
    TokenKind::Semi => TokenCode::Semicolon,
    TokenKind::Equal => TokenCode::Assign,
    TokenKind::EqualEqual => TokenCode::Equal,
    TokenKind::EqualEqualEqual => TokenCode::StrictEqual,
    TokenKind::BangEqual => TokenCode::NotEqual,
    TokenKind::BangEqualEqual => TokenCode::StrictNotEqual,
    TokenKind::Bang => TokenCode::LogicalNot,
    TokenKind::Tilde => TokenCode::BitwiseNot,
    TokenKind::Arrow => TokenCode::Arrow,
    TokenKind::Plus => TokenCode::Plus,
    TokenKind::PlusEqual => TokenCode::PlusAssign,
    TokenKind::Minus => TokenCode::Minus,
    TokenKind::MinusEqual => TokenCode::MinusAssign,
    TokenKind::Star => TokenCode::Star,
    TokenKind::StarEqual => TokenCode::StarAssign,
    TokenKind::Slash => TokenCode::Slash,
    TokenKind::SlashEqual => TokenCode::SlashAssign,
    TokenKind::StarStar => TokenCode::Exponent,
    TokenKind::StarStarEqual => TokenCode::ExponentAssign,
    TokenKind::Percent => TokenCode::Percent,
    TokenKind::PercentEqual => TokenCode::PercentAssign,
    TokenKind::Ampersand => TokenCode::BitwiseAnd,
    TokenKind::AmpersandEqual => TokenCode::BitwiseAndAssign,
    TokenKind::AmpersandAmpersand => TokenCode::LogicalAnd,
    TokenKind::AmpersandAmpersandEqual => TokenCode::LogicalAndAssign,
    TokenKind::Pipe => TokenCode::BitwiseOr,
    TokenKind::PipeEqual => TokenCode::BitwiseOrAssign,
    TokenKind::PipePipe => TokenCode::LogicalOr,
    TokenKind::PipePipeEqual => TokenCode::LogicalOrAssign,
    TokenKind::Caret => TokenCode::BitwiseXor,
    TokenKind::CaretEqual => TokenCode::BitwiseXorAssign,
    TokenKind::QuestionQuestion => TokenCode::NullishCoalescing,
    TokenKind::QuestionQuestionEqual => TokenCode::NullishAssign,
    TokenKind::Question => TokenCode::Question,
    TokenKind::QuestionDot => TokenCode::OptionalChaining,
    TokenKind::Less => TokenCode::LessThan,
    TokenKind::LessEqual => TokenCode::LessThanEqual,
    TokenKind::LessLess => TokenCode::LeftShift,
    TokenKind::LessLessEqual => TokenCode::LeftShiftAssign,
    TokenKind::LessSlash => TokenCode::LessThanSlash,
    TokenKind::Greater => TokenCode::GreaterThan,
    TokenKind::GreaterEqual => TokenCode::GreaterThanEqual,
    TokenKind::GreaterGreater => TokenCode::RightShift,
    TokenKind::GreaterGreaterEqual => TokenCode::RightShiftAssign,
    TokenKind::GreaterGreaterGreater => TokenCode::UnsignedRightShift,
    TokenKind::GreaterGreaterGreaterEqual => TokenCode::UnsignedRightShiftAssign,
    TokenKind::PlusPlus => TokenCode::Increment,
    TokenKind::MinusMinus => TokenCode::Decrement,
    TokenKind::Eof => TokenCode::EOF,
  }
}

/// 含转义的 `token` 另外的标记：[`bits::INVALID_ESCAPE`] 或 [`bits::LONE_SURROGATE`]。
#[cold]
#[inline(never)]
fn escape_flags(source: &str, tokens: &[Token], token: Token) -> u32 {
  let Token { kind, span, .. } = token;
  let (start, end) = (span.start as usize, span.end as usize);
  // 模板各段的界定符：开头是 `` ` `` 或 `}`，末尾是 `` ` `` 或 `${`。
  let closing = match kind {
    TokenKind::NoSubstitutionTemplate | TokenKind::TemplateTail => 1,
    TokenKind::TemplateHead | TokenKind::TemplateMiddle => 2,
    TokenKind::String if !is_jsx_string(source, tokens, token) => {
      return if string_has_lone_surrogate(&source[start + 1..end - 1]) {
        bits::LONE_SURROGATE
      } else {
        0
      };
    }
    _ => return 0,
  };
  match template_problem(source, start + 1, end - closing) {
    Some(TemplateProblem::InvalidEscape) => bits::INVALID_ESCAPE,
    Some(TemplateProblem::LoneSurrogate) => bits::LONE_SURROGATE,
    None => 0,
  }
}

/// 字符串 `string` 是否为 JSX 属性值，其中的 `\` 不是转义。
///
/// `=` 与引号之间只有空白时才是，有注释时按普通字符串扫描（见 lexer 的 `scan_jsx_attribute_string`）。
fn is_jsx_string(source: &str, tokens: &[Token], string: Token) -> bool {
  let start = string.span.start;
  let index = tokens.partition_point(|token| token.span.start < start);
  let [.., name, equal] = &tokens[..index] else {
    return false;
  };
  name.kind == TokenKind::JsxIdentifier
    && equal.kind == TokenKind::Equal
    && !source[equal.span.end as usize..start as usize].contains('/')
}

/// 每个 token 写入 [`TOKEN_WORDS`] 个字：见 [`bits`] 的第一个字、起点与终点。
pub(super) fn write_tokens(source: &str, tokens: &[Token], out: &mut Vec<u8>) {
  /// 每块的 token 数。整块补零再写入，写每个 token 时不必检查容量。
  const BLOCK: usize = 128;
  // 没有保留 token 时不扫描源码。
  if tokens.is_empty() {
    return;
  }
  let mut offsets = AscendingUtf16Offsets::new(source);
  for kept in tokens.chunks(BLOCK) {
    let start = out.len();
    out.resize(start + kept.len() * TOKEN_WORDS * 4, 0);
    let (words, _) = out[start..].as_chunks_mut::<4>();
    let (records, _) = words.as_chunks_mut::<TOKEN_WORDS>();
    for (record, token) in records.iter_mut().zip(kept) {
      let Token { kind, flags, span } = *token;
      let text = || &source.as_bytes()[span.start as usize..span.end as usize];
      let code = match kind {
        TokenKind::Ident => word_code(text()),
        TokenKind::Number => number_code(text()),
        _ => fixed_code(kind),
      };
      let mut word = code as u32 | flags.wire_bits() << bits::FLAGS_SHIFT;
      if flags.contains(TokenFlags::CONTAINS_ESCAPE) {
        word |= escape_flags(source, tokens, *token);
      }
      *record = [word, offsets.at(span.start), offsets.at(span.end)].map(u32::to_le_bytes);
    }
  }
}

/// `js/tokens.mjs` 的生成段：`TokenKind`，以及 [`bits`] 中的各个位。
#[cfg(test)]
pub(crate) fn javascript() -> String {
  let mut out = String::from("export const TokenKind = Object.freeze({\n");
  for &(code, name) in TOKEN_CODES {
    writeln!(out, "    {name}: {},", code as u32 & bits::KIND).unwrap();
  }
  out.push_str("});\n");
  let flag = |flag: TokenFlags| flag.wire_bits() << bits::FLAGS_SHIFT;
  for (name, value) in [
    ("NEWLINE_BEFORE", flag(TokenFlags::LINE_BREAK_BEFORE)),
    ("ESCAPED", flag(TokenFlags::CONTAINS_ESCAPE)),
    ("INVALID_ESCAPE", bits::INVALID_ESCAPE),
    ("LONE_SURROGATE", bits::LONE_SURROGATE),
    ("NUMERIC", bits::NUMERIC),
    ("BINARY", bits::BINARY),
    ("LOGICAL", bits::LOGICAL),
    ("UNARY", bits::UNARY),
    ("ASSIGNMENT", bits::ASSIGNMENT),
    ("IDENTIFIER_LIKE", bits::IDENTIFIER_LIKE),
    ("ALWAYS_RESERVED", bits::ALWAYS_RESERVED),
    ("STRICT_RESERVED", bits::STRICT_RESERVED),
    ("RESERVED", bits::ALWAYS_RESERVED | bits::STRICT_RESERVED),
    ("KEYWORD", bits::KEYWORD),
    ("PRECEDENCE_SHIFT", bits::PRECEDENCE_SHIFT),
  ] {
    writeln!(out, "const {name} = {value};").unwrap();
  }
  out
}

/// `js/tokens.d.ts` 的生成段。
#[cfg(test)]
pub(crate) fn typescript() -> String {
  let mut out = String::from("export interface TokenKindMap {\n");
  for &(code, name) in TOKEN_CODES {
    writeln!(out, "    readonly {name}: {};", code as u32 & bits::KIND).unwrap();
  }
  out.push_str("}\n");
  out
}
