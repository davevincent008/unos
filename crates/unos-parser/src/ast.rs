use std::num::NonZeroU32;

use bumpalo::{
  Bump,
  collections::{String as ArenaString, Vec as ArenaVec},
};

use crate::TokenKind;
pub use crate::ast_tree::NodeTree;
use crate::comments::NodeComments;

/// 节点编号，对应 `node_data` 与 `node_spans` 的数组下标。
///
/// 内部存下标的按位取反：下标不会等于 `u32::MAX`（`Ast::add_node` 保证），取反后不为 0，
/// `Option<NodeId>` 因此借用零值作 `None`，与 `NodeId` 同为 4 字节，可选子节点不额外占用
/// `NodeData` 的空间。
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct NodeId(NonZeroU32);

const _: () = assert!(std::mem::size_of::<Option<NodeId>>() == 4);

impl NodeId {
  /// `index` 必须小于 `u32::MAX`。
  #[inline]
  pub(crate) const fn new(index: u32) -> Self {
    match NonZeroU32::new(!index) {
      Some(raw) => Self(raw),
      None => panic!("node index must be below u32::MAX"),
    }
  }

  /// 节点在 `node_data` 与 `node_spans` 中的下标。
  #[inline]
  pub(crate) const fn index(self) -> u32 {
    !self.0.get()
  }
}

impl std::fmt::Debug for NodeId {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_tuple("NodeId").field(&self.index()).finish()
  }
}

/// 左闭右开的字节位置下标的范围
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
  /// 开始位置，从0开始
  pub start: u32,
  /// 结束为止，并不包含end
  pub end: u32,
}

impl Span {
  /// 用 `usize` 字节偏移构造范围。
  ///
  /// # Panics
  ///
  /// 任一偏移超过 `u32::MAX` 时 panic。
  pub fn new(start: usize, end: usize) -> Self {
    let offset = |value: usize| u32::try_from(value).expect("span offset must fit u32");
    Self {
      start: offset(start),
      end: offset(end),
    }
  }

  /// 解析器内部使用，不做范围检查。
  ///
  /// [`crate::parse_with_options`] 入口已拒绝超过 `u32::MAX` 字节的源码，
  /// 源码内的偏移都放得进 `u32`，lexer 热路径因此不必为每个 token 多一次检查。
  #[expect(
    clippy::cast_possible_truncation,
    reason = "parse_with_options rejects sources longer than u32::MAX bytes"
  )]
  pub(crate) const fn from_source_offsets(start: usize, end: usize) -> Self {
    debug_assert!(end <= u32::MAX as usize, "source offset must fit u32");
    Self {
      start: start as u32,
      end: end as u32,
    }
  }
}

/// 下一个节点的下标。
#[inline]
fn node_index(len: usize) -> u32 {
  match u32::try_from(len) {
    Ok(index) if index < u32::MAX => index,
    _ => panic!("AST node count must stay below u32::MAX"),
  }
}

/// 源码内的字节偏移转为 `u32`，不做范围检查，理由同 [`Span::from_source_offsets`]。
#[expect(
  clippy::cast_possible_truncation,
  reason = "parse_with_options rejects sources longer than u32::MAX bytes"
)]
#[inline]
pub(crate) const fn source_offset(offset: usize) -> u32 {
  debug_assert!(offset <= u32::MAX as usize, "source offset must fit u32");
  offset as u32
}

/// [`Ast`] 各数组的长度，见 [`Ast::mark`]。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AstMark {
  nodes: usize,
  extras: usize,
  string_pool: usize,
  wtf8_pool: usize,
  root: Option<NodeId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NodeRange {
  pub(crate) start: u32,
  pub(crate) len: u32,
}

/// 文本位置记录
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextRef {
  /// 源码范围 [start, end)。比如源码里的 'hello'，Span指向引号之间的 hello
  Source(Span),
  /// 字符串池里的起始位置和长度
  Pool { start: u32, len: u32 },
}

/// 字符串值（ES2026 §12.9.4.2 SV、§12.9.6.1 TV）的位置。
///
/// SV、TV 是 UTF-16 码元序列，可以含孤立代理项（`'\uD800'`）。这样的值不是合法 UTF-8，
/// 以 WTF-8 存在单独的池里（[`Self::Wtf8`]）：代理码元写成三字节的 `ED A0..BF 80..BF`，
/// 能配对的代理项已合成码点。其余值与 [`TextRef`] 相同。用 [`Ast::string_value`] 取值。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StringRef {
  /// 源码范围，同 [`TextRef::Source`]。
  Source(Span),
  /// UTF-8 字符串池中的范围，同 [`TextRef::Pool`]。
  Pool { start: u32, len: u32 },
  /// WTF-8 池中的范围：值至少含一个孤立代理项。
  Wtf8 { start: u32, len: u32 },
}

impl From<TextRef> for StringRef {
  #[inline]
  fn from(text: TextRef) -> Self {
    match text {
      TextRef::Source(span) => Self::Source(span),
      TextRef::Pool { start, len } => Self::Pool { start, len },
    }
  }
}

/// [`Ast::string_value`] 取得的字符串值。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StringValue<'a> {
  /// 不含孤立代理项的值。
  Utf8(&'a str),
  /// 含孤立代理项的值，WTF-8 编码，见 [`StringRef`]。
  Wtf8(&'a [u8]),
}

impl<'a> StringValue<'a> {
  /// 不含孤立代理项时的 UTF-8 文本。
  #[must_use]
  pub fn as_str(self) -> Option<&'a str> {
    match self {
      Self::Utf8(text) => Some(text),
      Self::Wtf8(_) => None,
    }
  }

  /// WTF-8 字节。合法 UTF-8 也是 WTF-8，两个值相等当且仅当字节相等。
  #[must_use]
  pub fn as_wtf8_bytes(self) -> &'a [u8] {
    match self {
      Self::Utf8(text) => text.as_bytes(),
      Self::Wtf8(bytes) => bytes,
    }
  }

  /// 值是否为良构的 Unicode（ES2026 §7.2.7 IsStringWellFormedUnicode）。
  #[must_use]
  pub fn is_well_formed(self) -> bool {
    matches!(self, Self::Utf8(_))
  }

  /// 依次产生值的码点，孤立代理项产生代理码元本身（`0xD800..=0xDFFF`）。
  pub fn code_points(self) -> impl Iterator<Item = u32> + 'a {
    let bytes = self.as_wtf8_bytes();
    let mut at = 0;
    std::iter::from_fn(move || {
      let lead = *bytes.get(at)?;
      let (len, initial) = match lead {
        0x00..=0x7F => (1, u32::from(lead)),
        0xC0..=0xDF => (2, u32::from(lead & 0x1F)),
        0xE0..=0xEF => (3, u32::from(lead & 0x0F)),
        _ => (4, u32::from(lead & 0x07)),
      };
      // AST 中的 WTF-8 总是完整的；自行构造的截断序列只取到末尾，不 panic。
      let value = bytes[at + 1..(at + len).min(bytes.len())]
        .iter()
        .fold(initial, |value, &byte| {
          (value << 6) | u32::from(byte & 0x3F)
        });
      at += len;
      Some(value)
    })
  }

  /// 值的 UTF-16 码元，即 ECMAScript 中的字符串。
  pub fn encode_utf16(self) -> impl Iterator<Item = u16> + 'a {
    self.code_points().flat_map(|code| {
      let mut units = [0; 2];
      let len = match char::from_u32(code) {
        Some(ch) => ch.encode_utf16(&mut units).len(),
        None => {
          #[expect(
            clippy::cast_possible_truncation,
            reason = "code_points 只在代理码元 0xD800..=0xDFFF 处产生非标量值"
          )]
          let unit = code as u16;
          units[0] = unit;
          1
        }
      };
      units.into_iter().take(len)
    })
  }
}

/// 与 UTF-8 文本比较；含孤立代理项的值不等于任何 `str`。
impl PartialEq<str> for StringValue<'_> {
  fn eq(&self, other: &str) -> bool {
    self.as_str() == Some(other)
  }
}

impl PartialEq<&str> for StringValue<'_> {
  fn eq(&self, other: &&str) -> bool {
    self.as_str() == Some(*other)
  }
}

/// 按 Rust 字符串的写法显示，孤立代理项写成 `\u{d800}`。
impl std::fmt::Debug for StringValue<'_> {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    match self {
      Self::Utf8(text) => std::fmt::Debug::fmt(text, f),
      Self::Wtf8(_) => {
        f.write_str("\"")?;
        for code in self.code_points() {
          match char::from_u32(code) {
            Some(ch) => write!(f, "{}", ch.escape_debug())?,
            None => write!(f, "\\u{{{code:x}}}")?,
          }
        }
        f.write_str("\"")
      }
    }
  }
}

/// 同 [`Debug`](std::fmt::Debug)，不带引号。
impl std::fmt::Display for StringValue<'_> {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    match self {
      Self::Utf8(text) => f.write_str(text),
      Self::Wtf8(_) => self
        .code_points()
        .try_for_each(|code| match char::from_u32(code) {
          Some(ch) => write!(f, "{ch}"),
          None => write!(f, "\\u{{{code:x}}}"),
        }),
    }
  }
}

/// 模板元素的 cooked 值（ES2026 §12.9.6.1 TV），与同一元素的 raw 配合使用。
///
/// cooked 通常与 raw 相同，不同时（含转义）一定位于字符串池或 WTF-8 池中，所以这里只存池中的
/// 范围，另用两个哨兵表示“与 raw 相同”和“缺省”，不带判别字段：两个 [`TextRef`] 会让
/// [`NodeData::TemplateElement`] 超过 24 字节。WTF-8 池中的值（含孤立代理项，见 [`StringRef`]）
/// 在 `len` 的最高位标记，因此这样的值不能达到 2 GiB。用
/// [`Self::resolve`] 得到字符串引用。
///
/// wire 中写成与 [`StringRef`] 同形的三个字，`origin` 为 2 表示缺省，“与 raw 相同”在编码时
/// 展开为 raw 的三个字。
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct CookedText {
  start: u32,
  len: u32,
}

impl CookedText {
  /// cooked 与 raw 相同：没有转义的模板元素，包括只因 CR 规范化而使 raw 进入字符串池的元素。
  pub const SAME_AS_RAW: Self = Self {
    start: u32::MAX,
    len: 0,
  };
  /// cooked 缺省：带标签模板中的 NotEscapeSequence，TV 为 undefined（ES2026 §12.9.6.1、§13.2.8.2）。
  pub const ABSENT: Self = Self {
    start: u32::MAX,
    len: u32::MAX,
  };
  /// `len` 中标记 WTF-8 池的位。
  const WTF8: u32 = 1 << 31;
  /// WTF-8 池中 cooked 值的长度上限（不含）。
  pub(crate) const MAX_WTF8_LEN: u32 = Self::WTF8;

  /// 池中的 cooked 值，`None` 表示它在 WTF-8 池中且长度达到 [`Self::MAX_WTF8_LEN`]。池的起点在
  /// 实际输入中到不了 `u32::MAX`；即使碰上，被误读成哨兵的也只能是空值或超长值。
  pub(crate) fn pool(value: StringRef) -> Option<Self> {
    match value {
      StringRef::Pool { start, len } => Some(Self { start, len }),
      StringRef::Wtf8 { start, len } => (len < Self::MAX_WTF8_LEN).then_some(Self {
        start,
        len: len | Self::WTF8,
      }),
      StringRef::Source(_) => unreachable!("a decoded cooked value is in a string pool"),
    }
  }

  /// cooked 的字符串引用；`raw` 是同一元素的 raw。`None` 表示缺省。
  #[inline]
  #[must_use]
  pub fn resolve(self, raw: TextRef) -> Option<StringRef> {
    match self.kind() {
      Cooked::SameAsRaw => Some(raw.into()),
      Cooked::Absent => None,
      Cooked::Pool(value) => Some(value),
    }
  }

  /// 区分两个哨兵与池中的值。
  #[inline]
  pub(crate) fn kind(self) -> Cooked {
    match self {
      Self::SAME_AS_RAW => Cooked::SameAsRaw,
      Self::ABSENT => Cooked::Absent,
      Self { start, len } if len & Self::WTF8 != 0 => Cooked::Pool(StringRef::Wtf8 {
        start,
        len: len & !Self::WTF8,
      }),
      Self { start, len } => Cooked::Pool(StringRef::Pool { start, len }),
    }
  }
}

/// [`CookedText::kind`] 的结果。
#[derive(Clone, Copy, Debug)]
pub(crate) enum Cooked {
  SameAsRaw,
  Absent,
  Pool(StringRef),
}

impl std::fmt::Debug for CookedText {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    write!(f, "CookedText::{:?}", self.kind())
  }
}

/// 声明一个运算符或种类枚举，同时生成 `symbol()`（源码写法或显示名）和 wire 编码。
///
/// 编码从 1 开始，0 保留给未使用的 payload 字。编码是对外契约，与 README 的 wire 表一致；
/// `js/wire.mjs` 的编码表由测试从 `WIRE_CODES` 生成。
macro_rules! wire_enum {
  (
    $(#[$meta:meta])*
    pub enum $name:ident {
      $($(#[$variant_meta:meta])* $variant:ident = $code:literal => $symbol:literal),* $(,)?
    }
  ) => {
    $(#[$meta])*
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum $name {
      $($(#[$variant_meta])* $variant),*
    }

    impl $name {
      pub fn symbol(self) -> &'static str {
        match self {
          $(Self::$variant => $symbol),*
        }
      }

      #[inline]
      pub(crate) const fn wire_code(self) -> u32 {
        match self {
          $(Self::$variant => $code),*
        }
      }

      /// 全部 `(wire 编码, symbol)`，按编码排列。
      #[allow(dead_code, reason = "不作节点字段的枚举只在测试生成的 JS 表中用到它")]
      pub(crate) const WIRE_CODES: &[(u32, &str)] = &[$(($code, $symbol)),*];
    }
  };
}

wire_enum! {
  pub enum BinaryOp {
    Add = 1 => "+",
    Multiply = 2 => "*",
    Divide = 3 => "/",
    Exponentiate = 4 => "**",
    Subtract = 5 => "-",
    Remainder = 6 => "%",
    Equal = 7 => "==",
    NotEqual = 8 => "!=",
    StrictEqual = 9 => "===",
    StrictNotEqual = 10 => "!==",
    BitwiseAnd = 11 => "&",
    BitwiseXor = 12 => "^",
    BitwiseOr = 13 => "|",
    LogicalAnd = 14 => "&&",
    LogicalOr = 15 => "||",
    NullishCoalesce = 16 => "??",
    In = 17 => "in",
    Instanceof = 18 => "instanceof",
    LessThan = 19 => "<",
    GreaterThan = 20 => ">",
    LessThanEqual = 21 => "<=",
    GreaterThanEqual = 22 => ">=",
    LeftShift = 23 => "<<",
    SignedRightShift = 24 => ">>",
    UnsignedRightShift = 25 => ">>>",
  }
}

wire_enum! {
  /// 一元运算符（ES2026 §13.5 UnaryExpression）。`await` 不在其中，它是单独的 AwaitExpression 节点。
  pub enum UnaryOp {
    Plus = 1 => "+",
    Minus = 2 => "-",
    LogicalNot = 3 => "!",
    BitwiseNot = 4 => "~",
    Typeof = 5 => "typeof",
    Void = 6 => "void",
    Delete = 7 => "delete",
  }
}

wire_enum! {
  /// 赋值运算符（ES2026 §13.15 AssignmentOperator 与逻辑赋值）。
  pub enum AssignmentOp {
    Assign = 1 => "=",
    Add = 2 => "+=",
    Subtract = 3 => "-=",
    Multiply = 4 => "*=",
    Divide = 5 => "/=",
    Remainder = 6 => "%=",
    Exponentiate = 7 => "**=",
    BitwiseAnd = 8 => "&=",
    BitwiseOr = 9 => "|=",
    BitwiseXor = 10 => "^=",
    LogicalAnd = 11 => "&&=",
    LogicalOr = 12 => "||=",
    NullishCoalesce = 13 => "??=",
    LeftShift = 14 => "<<=",
    SignedRightShift = 15 => ">>=",
    UnsignedRightShift = 16 => ">>>=",
  }
}

impl AssignmentOp {
  /// `&&=`、`||=`、`??=`：左侧必须是 simple，不适用 web-compat（ES2026 §13.15.1）。
  pub fn is_logical(self) -> bool {
    matches!(
      self,
      Self::LogicalAnd | Self::LogicalOr | Self::NullishCoalesce
    )
  }
}

wire_enum! {
  /// An increment or decrement operator and its position relative to the operand.
  pub enum UpdateOp {
    PrefixIncrement = 1 => "prefix ++",
    PostfixIncrement = 2 => "postfix ++",
    PrefixDecrement = 3 => "prefix --",
    PostfixDecrement = 4 => "postfix --",
  }
}

wire_enum! {
  /// TypeScript 的关键字类型（tsc parser.go `parseKeywordTypeNode`）。`null` 是 LiteralType。
  pub enum KeywordTypeKind {
    String = 1 => "string",
    Number = 2 => "number",
    Boolean = 3 => "boolean",
    Any = 4 => "any",
    Unknown = 5 => "unknown",
    BigInt = 6 => "bigint",
    Symbol = 7 => "symbol",
    Undefined = 8 => "undefined",
    Never = 9 => "never",
    Object = 10 => "object",
    Void = 11 => "void",
    /// `intrinsic`：只在类型别名的右侧作关键字（parser.go `parseTypeAliasDeclaration`）。
    Intrinsic = 12 => "intrinsic",
  }
}

wire_enum! {
  /// TypeScript 模块声明的关键字（tsc 的 `ModuleDeclaration.Keyword`）。
  pub enum ModuleKeyword {
    /// `namespace N {}`
    Namespace = 1 => "namespace",
    /// `module N {}` 与 `module "m" {}`
    Module = 2 => "module",
    /// `global {}`（全局作用域增强）
    Global = 3 => "global",
  }
}

wire_enum! {
  /// TypeScript 的类型运算符（tsc 的 `TypeOperatorNode.Operator`）。
  pub enum TypeOperatorKind {
    /// `keyof T`
    Keyof = 1 => "keyof",
    /// `unique symbol`
    Unique = 2 => "unique",
    /// `readonly T[]`
    Readonly = 3 => "readonly",
  }
}

wire_enum! {
  /// 映射类型中 `readonly` 与 `?` 修饰符的写法（tsc 的 `MappedTypeNode` 的 `ReadonlyToken`、
  /// `QuestionToken`）。
  pub enum MappedTypeModifier {
    /// 没有修饰符。
    None = 0 => "none",
    /// `readonly`、`?`
    Present = 1 => "present",
    /// `+readonly`、`+?`
    Add = 2 => "+",
    /// `-readonly`、`-?`
    Remove = 3 => "-",
  }
}

wire_enum! {
  /// The keyword that introduces a variable declaration.
  pub enum VariableKind {
    /// A `var` declaration.
    Var = 1 => "var",
    /// A `let` declaration.
    Let = 2 => "let",
    /// A `const` declaration.
    Const = 3 => "const",
    /// `using` 声明（提案 explicit-resource-management）。
    Using = 4 => "using",
    /// `await using` 声明（同上）。
    AwaitUsing = 5 => "await using",
  }
}

wire_enum! {
  /// import 声明与 `import(…)` 调用的阶段（规范 ModuleRequest Record 的 `[[Phase]]`）。
  pub enum ImportPhase {
    /// 没有阶段修饰符，即 ES2026 的 `import x from …` 与 `import(…)`。
    Evaluation = 1 => "evaluation",
    /// `import source x from …`、`import.source(…)`（提案 source-phase-imports）。
    Source = 2 => "source",
    /// `import defer * as ns from …`、`import.defer(…)`（提案 import-defer）。
    Defer = 3 => "defer",
    /// TypeScript 的 `import type …`（tsc 同样把 `type` 记作 ImportClause 的 phaseModifier，TypeScript
    /// main `tsc/internal/parser/parser.go` `parseImportDeclarationOrImportEqualsDeclaration`），只出现在
    /// ImportDeclaration 中。
    Type = 4 => "type",
  }
}

wire_enum! {
  /// 对象字面量或对象模式中一项的形式（见 [`NodeData::Property`]）。
  pub enum PropertyKind {
    /// `key: value`
    Init = 1 => "init",
    /// `key`，或模式中带默认值的 `key = value`
    Shorthand = 2 => "shorthand",
    /// `key() {}`，包括 `async key() {}`
    Method = 3 => "method",
    /// `get key() {}`
    Get = 4 => "get",
    /// `set key(value) {}`
    Set = 5 => "set",
  }
}

wire_enum! {
  /// class 中方法的种类（见 [`NodeData::MethodDefinition`]）。
  pub enum MethodKind {
    /// `constructor() {}`（ES2026 §15.7.1 的 ConstructorMethod）
    Constructor = 1 => "constructor",
    /// `key() {}`，包括 `async`、generator 方法
    Method = 2 => "method",
    /// `get key() {}`
    Get = 3 => "get",
    /// `set key(value) {}`
    Set = 4 => "set",
  }
}

/// 声明一组打包为一个字节的布尔修饰符。
///
/// wire 中写作一个字的位掩码；各位的编号是对外契约，与 README 的 wire 表一致，
/// `js/wire.mjs` 的位名表由测试从 `WIRE_BITS` 生成。`Debug` 打印已设置的位名，例如
/// `FunctionFlags[async | generator]`。
macro_rules! bit_flags {
  (
    $(#[$meta:meta])*
    pub struct $name:ident: $repr:ty {
      $($(#[$bit_meta:meta])* $bit:ident = $value:literal => $symbol:literal),* $(,)?
    }
  ) => {
    $(#[$meta])*
    #[derive(Clone, Copy, Default, PartialEq, Eq)]
    pub struct $name($repr);

    impl $name {
      /// 没有修饰符。
      pub const NONE: Self = Self(0);
      $($(#[$bit_meta])* pub const $bit: Self = Self($value);)*

      /// 全部 `(位掩码, 名称)`，按位排列。
      pub(crate) const WIRE_BITS: &[(u32, &str)] = &[$(($value, $symbol)),*];

      #[inline]
      #[must_use]
      pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
      }

      /// 去掉 `other` 中的位。
      #[inline]
      #[must_use]
      pub const fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
      }

      #[inline]
      #[must_use]
      pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
      }

      #[inline]
      pub(crate) const fn wire_bits(self) -> u32 {
        self.0 as u32
      }
    }

    impl std::fmt::Debug for $name {
      fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(concat!(stringify!($name), "["))?;
        let mut names = Self::WIRE_BITS
          .iter()
          .filter(|&&(bit, _)| self.wire_bits() & bit != 0)
          .map(|&(_, name)| name);
        if let Some(first) = names.next() {
          f.write_str(first)?;
          for name in names {
            write!(f, " | {name}")?;
          }
        }
        f.write_str("]")
      }
    }
  };
}

bit_flags! {
  /// 函数的布尔修饰符，以及 TypeScript 签名部分是否存在。
  ///
  /// FunctionDeclaration、FunctionExpression 的载荷已用满 [`NodeData`] 的 24 字节，类型参数与
  /// 返回类型不另占字段：[`Self::TYPE_PARAMETERS`]、[`Self::RETURN_TYPE`] 置位时，对应的
  /// `NodeId` 依次（类型参数在前）存放在 extras 中紧挨参数列表之前的位置，见
  /// [`Ast::function_signature`]。JavaScript 的函数两位都不置位，不多占节点、字或 extras。
  pub struct FunctionFlags: u8 {
    /// `async` 函数或 async 箭头函数。
    ASYNC = 1 => "async",
    /// generator：`function*`、`async function*` 与 generator 方法（ES2026 §15.5、§15.6）。
    GENERATOR = 2 => "generator",
    /// TypeScript 类型参数 `<T>`：extras 中参数列表之前有它的节点。
    TYPE_PARAMETERS = 4 => "type_parameters",
    /// TypeScript 返回类型 `: T`：extras 中参数列表之前有它的节点。
    RETURN_TYPE = 8 => "return_type",
    /// TypeScript 的 `declare function`，只用于 FunctionDeclaration。
    DECLARE = 16 => "declare",
    /// TypeScript 中没有函数体：ambient 上下文中的函数与方法（如 `declare function f();`）、重载
    /// 签名和 `abstract` 方法。此时 `body` 为空列表。
    NO_BODY = 32 => "no_body",
  }
}

/// 函数的 TypeScript 签名部分，由 [`Ast::function_signature`] 取回。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FunctionSignature {
  /// 类型参数 `<T, U>` 的节点。
  pub type_parameters: Option<NodeId>,
  /// 返回类型注解 `: T` 中的类型节点。
  pub return_type: Option<NodeId>,
}

impl FunctionFlags {
  /// 标出签名节点的位。
  pub(crate) const SIGNATURE: Self = Self::TYPE_PARAMETERS.with(Self::RETURN_TYPE);

  /// 函数是否为 `async`。
  #[inline]
  #[must_use]
  pub const fn is_async(self) -> bool {
    self.contains(Self::ASYNC)
  }

  /// 函数是否为 generator。
  #[inline]
  #[must_use]
  pub const fn is_generator(self) -> bool {
    self.contains(Self::GENERATOR)
  }

  /// 普通函数：既不是 `async` 也不是 generator。签名位（[`Self::TYPE_PARAMETERS`]、
  /// [`Self::RETURN_TYPE`]）不影响结果，所以不要用 `== FunctionFlags::NONE` 判断。
  #[inline]
  #[must_use]
  pub const fn is_plain(self) -> bool {
    !self.is_async() && !self.is_generator()
  }
}

bit_flags! {
  /// class 元素（[`NodeData::MethodDefinition`]、[`NodeData::PropertyDefinition`]）的布尔修饰符。
  /// [`NodeData::ModifiedParameter`] 的 `modifiers` 也用它，只含可访问性、`readonly` 与 `override`。
  pub struct ClassElementFlags: u16 {
    /// `static` 成员。
    STATIC = 1 => "static",
    /// 计算属性名 `[expression]`。
    COMPUTED = 2 => "computed",
    /// `accessor` 字段（提案 decorators），只用于 PropertyDefinition。
    ACCESSOR = 4 => "accessor",
    /// TypeScript 的 `public`。
    PUBLIC = 8 => "public",
    /// TypeScript 的 `protected`。
    PROTECTED = 16 => "protected",
    /// TypeScript 的 `private`。
    PRIVATE = 32 => "private",
    /// TypeScript 的 `readonly`，只用于字段与参数属性。
    READONLY = 64 => "readonly",
    /// TypeScript 的 `override`。
    OVERRIDE = 128 => "override",
    /// TypeScript 的 `abstract`：只出现在 `abstract` class 的声明中。
    ABSTRACT = 256 => "abstract",
    /// TypeScript 的 `declare` 字段。
    DECLARE = 512 => "declare",
    /// TypeScript 的可选方法 `m?()`。可选字段的 `?` 在 [`BindingFlags::OPTIONAL`]。
    OPTIONAL = 1024 => "optional",
  }
}

bit_flags! {
  /// ClassDeclaration、ClassExpression 的 TypeScript 修饰符，以及签名部分是否存在。
  ///
  /// 载荷已用满 [`NodeData`] 的 24 字节，类型参数与 `implements` 子句不另占字段：对应的位置位时，
  /// `NodeId` 依次存放在 extras 中紧挨类体之前的位置，见 [`Ast::class_signature`]。JavaScript 的
  /// class 没有任何位。
  pub struct ClassFlags: u8 {
    /// 类型参数 `<T>`：extras 中类体之前有它的节点。
    TYPE_PARAMETERS = 1 => "type_parameters",
    /// `implements` 子句：extras 中类体之前有它的 HeritageClause。
    IMPLEMENTS = 2 => "implements",
    /// `abstract class`。
    ABSTRACT = 4 => "abstract",
    /// `declare class`。
    DECLARE = 8 => "declare",
  }
}

impl ClassFlags {
  /// 标出签名节点的位。
  pub(crate) const SIGNATURE: Self = Self::TYPE_PARAMETERS.with(Self::IMPLEMENTS);
}

/// class 的 TypeScript 签名部分，由 [`Ast::class_signature`] 取回。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClassSignature {
  /// 类型参数 `<T, U>` 的 TypeParameterList。
  pub type_parameters: Option<NodeId>,
  /// `implements` 子句的 HeritageClause。
  pub implements: Option<NodeId>,
}

bit_flags! {
  /// [`NodeData::AnnotatedBinding`] 的标记。
  pub struct BindingFlags: u8 {
    /// 可选参数 `a?` 或可选字段 `x?`。
    OPTIONAL = 1 => "optional",
    /// 确定赋值断言 `x!: T`。
    DEFINITE = 2 => "definite",
  }
}

bit_flags! {
  /// [`NodeData::TypeParameter`] 的修饰符（parser.go `parseTypeParameter` 的 `modifiers`）。
  pub struct TypeParameterFlags: u8 {
    /// `const T`：函数、方法与 class 的类型参数。
    CONST = 1 => "const",
    /// 变型标注 `in T`：class、interface 与类型别名的类型参数。
    IN = 2 => "in",
    /// 变型标注 `out T`，同 [`Self::IN`]。
    OUT = 4 => "out",
  }
}

bit_flags! {
  /// 接口与对象类型成员（[`NodeData::PropertySignature`]、[`NodeData::MethodSignature`]、
  /// [`NodeData::IndexSignature`]）的标记。
  pub struct TypeMemberFlags: u8 {
    /// 可选成员 `a?: T`、`m?(): T`。
    OPTIONAL = 1 => "optional",
    /// `readonly` 修饰符：只用于属性与索引签名。
    READONLY = 2 => "readonly",
    /// 计算属性名 `[expression]`。
    COMPUTED = 4 => "computed",
    /// class 中的 `static` 索引签名，或访问器签名上没有诊断的 `static`。
    STATIC = 8 => "static",
    /// 访问器签名的 `public`：tsc 对接口与对象类型的访问器没有诊断，以下三项相同。
    PUBLIC = 16 => "public",
    /// 访问器签名的 `protected`。
    PROTECTED = 32 => "protected",
    /// 访问器签名的 `private`。
    PRIVATE = 64 => "private",
    /// 访问器签名的 `override`。
    OVERRIDE = 128 => "override",
  }
}

impl TypeMemberFlags {
  /// 是否带 `?`。
  #[inline]
  #[must_use]
  pub const fn is_optional(self) -> bool {
    self.contains(Self::OPTIONAL)
  }

  /// 是否带 `readonly`。
  #[inline]
  #[must_use]
  pub const fn is_readonly(self) -> bool {
    self.contains(Self::READONLY)
  }

  /// 成员名是否为计算属性名。
  #[inline]
  #[must_use]
  pub const fn is_computed(self) -> bool {
    self.contains(Self::COMPUTED)
  }
}

bit_flags! {
  /// 正则字面量的 flags（ES2026 §22.2.6.4 `get RegExp.prototype.flags` 列出的八个）。
  pub struct RegExpFlags: u8 {
    /// `d`：hasIndices。
    HAS_INDICES = 1 => "d",
    /// `g`：global。
    GLOBAL = 2 => "g",
    /// `i`：ignoreCase。
    IGNORE_CASE = 4 => "i",
    /// `m`：multiline。
    MULTILINE = 8 => "m",
    /// `s`：dotAll。
    DOT_ALL = 16 => "s",
    /// `u`：unicode。
    UNICODE = 32 => "u",
    /// `v`：unicodeSets。
    UNICODE_SETS = 64 => "v",
    /// `y`：sticky。
    STICKY = 128 => "y",
  }
}

impl RegExpFlags {
  /// flag 字符对应的位；不是这八个字符时返回 `None`。
  #[inline]
  pub(crate) const fn from_char(flag: char) -> Option<Self> {
    Some(match flag {
      'd' => Self::HAS_INDICES,
      'g' => Self::GLOBAL,
      'i' => Self::IGNORE_CASE,
      'm' => Self::MULTILINE,
      's' => Self::DOT_ALL,
      'u' => Self::UNICODE,
      'v' => Self::UNICODE_SETS,
      'y' => Self::STICKY,
      _ => return None,
    })
  }
}

impl BindingFlags {
  /// 是否带 `?`。
  #[inline]
  #[must_use]
  pub const fn is_optional(self) -> bool {
    self.contains(Self::OPTIONAL)
  }

  /// 是否带 `!`。
  #[inline]
  #[must_use]
  pub const fn is_definite(self) -> bool {
    self.contains(Self::DEFINITE)
  }
}

impl ClassElementFlags {
  /// 是否为 `static` 成员。
  #[inline]
  #[must_use]
  pub const fn is_static(self) -> bool {
    self.contains(Self::STATIC)
  }

  /// 属性名是否为计算属性名。
  #[inline]
  #[must_use]
  pub const fn is_computed(self) -> bool {
    self.contains(Self::COMPUTED)
  }

  /// 字段是否带 `accessor`。
  #[inline]
  #[must_use]
  pub const fn is_accessor(self) -> bool {
    self.contains(Self::ACCESSOR)
  }
}

wire_enum! {
  /// 注释的写法，显示名是它的起始符。
  pub enum CommentKind {
    /// 到行尾为止的 `//`（ES2026 §12.4 SingleLineComment）。
    Line = 1 => "//",
    /// `/* … */`（ES2026 §12.4 MultiLineComment）。
    Block = 2 => "/*",
    /// JavaScript Script 中到行尾为止的 `<!--`（ES2026 §B.1.1 SingleLineHTMLOpenComment）。
    HtmlOpen = 3 => "<!--",
    /// JavaScript Script 中位于行首、到行尾为止的 `-->`（ES2026 §B.1.1 HTMLCloseComment）。
    HtmlClose = 4 => "-->",
  }
}

/// 注释与它所附着的节点的相对位置，见 [`Comment::position`]。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CommentPosition {
  /// 在节点之前。
  Before,
  /// 在节点之后。
  After,
  /// 在节点之内，旁边没有可以附着的子节点，例如空函数体中的注释。
  Inside,
}

/// 一条注释。源码中的由 [`Ast::comments`] 取得，节点上的由 [`Ast::comments_of`] 取得。
///
/// 源码开头的 `#!` 行是 Hashbang（ES2026 §12.5），不算注释。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Comment {
  /// 注释的写法。
  pub kind: CommentKind,
  /// 注释的内容，不含起始符与 `*/`，也不含行尾的换行。用 [`Ast::text`] 取值。
  pub text: TextRef,
  /// 整条注释的范围，含起始符与 `*/`，不含行尾的换行。不在源码中的注释是 `0..0`。
  pub span: Span,
  /// 相对于所附着的节点的位置。没有附到节点上时没有意义，值为 [`CommentPosition::Before`]。
  pub position: CommentPosition,
  /// 与所附着的节点之间没有换行。[`CommentPosition::Inside`] 时总为 `false`。
  pub same_line: bool,
}

const _: () = assert!(size_of::<Comment>() == 24);

impl Comment {
  /// 不在源码中的注释，用 [`Ast::add_comment`] 加到节点上；默认与节点不在同一行。
  ///
  /// `text` 由 [`Ast::create_text`] 得到，不含起始符与 `*/`。不检查它能否写成 `kind` 这种注释，例如
  /// [`CommentKind::Line`] 的内容不能含换行。
  #[must_use]
  pub const fn new(kind: CommentKind, text: TextRef, position: CommentPosition) -> Self {
    Self {
      kind,
      text,
      span: Span { start: 0, end: 0 },
      position,
      same_line: false,
    }
  }

  /// 改为与节点在同一行。
  #[must_use]
  pub const fn on_same_line(mut self) -> Self {
    self.same_line = true;
    self
  }

  /// 源码中范围为 `span` 的注释。
  pub(crate) fn in_source(kind: CommentKind, span: Span) -> Self {
    // 起始符最长 4 字节。
    let opening = source_offset(kind.symbol().len());
    let closing = if kind == CommentKind::Block { 2 } else { 0 };
    Self {
      kind,
      text: TextRef::Source(Span {
        start: span.start + opening,
        end: span.end - closing,
      }),
      span,
      position: CommentPosition::Before,
      same_line: false,
    }
  }
}

bit_flags! {
  /// [`Token`] 的标记。写入 wire 时，模板中无效的转义与值中的孤立代理项另有标记。
  pub struct TokenFlags: u8 {
    /// 与前一个 token（第一个 token 则是源码开头）之间有换行，包括块注释中的。JSX 子节点位置的 token
    /// 紧接前一个，总是没有；[`TokenKind::JsxText`] 自身可以含换行。
    LINE_BREAK_BEFORE = 1 => "line break before",
    /// 名称与字符串的原文含转义；数字的原文含分隔符 `_`；模板含 `\` 或回车；
    /// [`TokenKind::JsxText`] 与 JSX 属性字符串含 `&`，可能有字符引用。
    CONTAINS_ESCAPE = 2 => "contains escape",
  }
}

/// 一个 token，由 [`Ast::tokens`] 取得。原文用 [`Ast::source_text`] 取。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Token {
  /// 种类。上下文关键字（`async`、`interface` 等）是 [`TokenKind::Ident`]，JSX 中的名称是
  /// [`TokenKind::JsxIdentifier`]。
  pub kind: TokenKind,
  /// 布尔标记。
  pub flags: TokenFlags,
  /// 在源码中的范围，不含前后的空白与注释。
  pub span: Span,
}

const _: () = assert!(size_of::<Token>() == 12);

/// 由 [`crate::nodes`] 的清单生成 [`NodeData`]。
macro_rules! define_node_data {
  (
    $(
      $(#[$meta:meta])*
      $name:ident = $tag:literal $({ $($field:ident : $ty:ty),* $(,)? })?
    ),* $(,)?
  ) => {
    /// 节点的类型和内容。字段顺序与 wire payload 一致。
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub enum NodeData {
      $(
        $(#[$meta])*
        $name $({ $($field: $ty),* })?,
      )*
    }
  };
}

crate::nodes::for_each_node!(define_node_data);

impl NodeData {
  /// 带签名的节点（见 [`Ast::function_signature`]）的参数列表与 `flags`。
  #[inline]
  pub(crate) fn function_parts(&mut self) -> Option<(&mut NodeRange, &mut FunctionFlags)> {
    match self {
      Self::FunctionDeclaration {
        parameters, flags, ..
      }
      | Self::FunctionExpression {
        parameters, flags, ..
      }
      | Self::ArrowFunctionExpression {
        parameters, flags, ..
      }
      | Self::MethodSignature {
        parameters, flags, ..
      }
      | Self::CallSignature { parameters, flags }
      | Self::ConstructSignature { parameters, flags }
      | Self::FunctionType { parameters, flags }
      | Self::ConstructorType {
        parameters, flags, ..
      } => Some((parameters, flags)),
      _ => None,
    }
  }

  /// class 的类体与 `flags`。
  #[inline]
  pub(crate) fn class_parts(&mut self) -> Option<(&mut NodeRange, &mut ClassFlags)> {
    match self {
      Self::ClassDeclaration { body, flags, .. } | Self::ClassExpression { body, flags, .. } => {
        Some((body, flags))
      }
      _ => None,
    }
  }
}

// 扁平 AST 的每个节点都存一份 NodeData，最大的变体决定所有节点的大小。
// 新字段放不下时改用子节点或 extras 保存，不要放宽这条断言。
const _: () = assert!(std::mem::size_of::<NodeData>() <= 24);

/// Owns no source bytes. The caller must keep `source` and `arena` alive.
/// `node_data[id]` and `node_spans[id]` refer to the same node.
///
/// AST 的深度没有上限：[`ParseOptions::max_nesting_depth`](crate::ParseOptions::max_nesting_depth)
/// 只限制解析器自身的递归，`1 + 1 + …` 这样的左结合长链会形成同样深的左子树。
/// 遍历请用不递归的 [`traverse`](crate::traverse::traverse)；自行递归的使用方须限制深度（参照
/// [`NodeTree::max_depth`]），或改用显式栈。
#[derive(Debug)]
pub struct Ast<'src, 'arena> {
  /// 源码的引用
  source: &'src str,
  /// 节点的类型和内容，例如变量声明、二元表达式、字符串字面量
  node_data: ArenaVec<'arena, NodeData>,
  /// 该节点在源代码中的位置，`Span { start, end }` 是字节范围，`end` 不包含在内
  node_spans: ArenaVec<'arena, Span>,
  /// 存放长度不固定的子节点列表
  /// 例如一个函数可能有多个参数；函数节点里不直接放一个独立的 Vec，而是保存：NodeRange { start, len }
  /// 它指向 extras 中连续的一段，里面的每个 NodeId 再指向具体节点
  /// 例如下标为 3 的 NodeId 对应 node_data[3] 和 node_spans[3]
  extras: ArenaVec<'arena, NodeId>,
  /// 存放需要额外保存的 UTF-8 文本，比如经过转义解码的字符串
  string_pool: ArenaString<'arena>,
  /// 含孤立代理项的字符串值，WTF-8 编码（见 [`StringRef`]）。没有这样的值时不分配。
  wtf8_pool: ArenaVec<'arena, u8>,
  /// 源码中的注释，见 [`Self::comments`]。没有收集时不分配。
  comments: ArenaVec<'arena, Comment>,
  /// 附到各节点上的注释，见 [`Self::comments_of`]。没有附着时不分配。
  node_comments: NodeComments<'arena>,
  /// 源码中的 token，见 [`Self::tokens`]。没有保留时不分配。
  tokens: ArenaVec<'arena, Token>,
  /// 记录整棵树的根节点。解析完成前可以是 None；完成后设为根节点的 ID
  root: Option<NodeId>,
  /// 解析完成后是否改过，见 [`Self::is_edited`]。
  edited: bool,
}

/// 源码是否像压缩过的代码：正中间的 1 KB 里没有换行，空格不到 1/16。取中间是为了避开文件头的
/// 许可注释；看空格是为了排除写在一行里的普通代码。
///
/// 只影响 [`Ast::new`] 与 [`Ast::reserve_tokens`] 的预留容量，误判不影响结果。
fn is_probably_minified(source: &[u8]) -> bool {
  let middle = source.len() / 2;
  source.get(middle..middle + 1024).is_some_and(|sample| {
    !sample.contains(&b'\n') && sample.iter().filter(|&&byte| byte == b' ').count() < 64
  })
}

impl<'src, 'arena> Ast<'src, 'arena> {
  /// 按源码长度预留节点和子节点列表的容量。
  ///
  /// 这几个数组在同一个 arena 里交替增长，bumpalo 只能原地扩展最后一次分配，其余数组每次扩容
  /// 都要另分配一块并复制，旧块要等 arena 释放才回收。预留容量减少了扩容次数。
  ///
  /// 估算值：每 4 字节源码一个节点、每 16 字节一个子节点编号。`bench_parse` 的四组输入每字节
  /// 约有 0.22–0.42 个节点；预留后解析一次的 `Bump::allocated_bytes()` 从 33.6 MB 降到 16.0 MB
  /// （`var a = b + c * d;` × 20 000）、从 16.8 MB 降到 9.0 MB 和 8.8 MB（转义名称、接口），
  /// 解析耗时变化在 ±1% 的运行波动内。代价是注释多、节点稀疏的源码会多占内存：预留量约为每字节
  /// 源码 8.25 字节（节点数据 24 字节加 Span 8 字节，按每 4 字节一个节点计；再加子节点编号）。
  ///
  /// 真实代码每字节约 0.09～0.16 个节点，压缩代码 `d3.min.js` 是 0.39，按上面的估算必定扩容一次。
  /// 因此像压缩代码的源码每 16 字节预留 7 个节点、2 个子节点编号：`d3-min-js` 的 arena 由 11.8 MB
  /// 降到 8.8 MB，解析的末级缓存未命中 −43%。
  pub(crate) fn new(source: &'src str, arena: &'arena Bump) -> Self {
    let minified = is_probably_minified(source.as_bytes());
    let (nodes, extras) = if minified {
      (source.len() / 16 * 7, source.len() / 8)
    } else {
      (source.len() / 4, source.len() / 16)
    };
    Self {
      source,
      node_data: ArenaVec::with_capacity_in(nodes, arena),
      node_spans: ArenaVec::with_capacity_in(nodes, arena),
      extras: ArenaVec::with_capacity_in(extras, arena),
      string_pool: ArenaString::new_in(arena),
      wtf8_pool: ArenaVec::new_in(arena),
      comments: ArenaVec::new_in(arena),
      node_comments: NodeComments::new_in(arena),
      tokens: ArenaVec::new_in(arena),
      root: None,
      edited: false,
    }
  }
  pub fn source(&self) -> &'src str {
    self.source
  }
  /// 根节点 `Program` 的编号。
  ///
  /// # Panics
  ///
  /// 解析完成前调用会 panic；[`crate::parse`] 返回的 AST 总有根节点。
  pub fn root(&self) -> NodeId {
    self.root.expect("parse must have completed")
  }
  /// 各数组的当前长度，供解析器的试探回溯截断回来，见 `parser::checkpoint`。
  pub(crate) fn mark(&self) -> AstMark {
    AstMark {
      nodes: self.node_data.len(),
      extras: self.extras.len(),
      string_pool: self.string_pool.len(),
      wtf8_pool: self.wtf8_pool.len(),
      root: self.root,
    }
  }

  /// 截断回 `mark` 记录的长度：之后加入的节点、子节点列表与池文本全部丢弃，容量保留。
  /// 数组只在末尾增长，所以 O(1)；调用方保证此后没有原地改写 `mark` 之前的节点。
  pub(crate) fn truncate(&mut self, mark: AstMark) {
    debug_assert!(
      self.node_data.len() >= mark.nodes
        && self.extras.len() >= mark.extras
        && self.string_pool.len() >= mark.string_pool
        && self.wtf8_pool.len() >= mark.wtf8_pool,
      "AST arrays only grow between a mark and its truncation"
    );
    self.node_data.truncate(mark.nodes);
    self.node_spans.truncate(mark.nodes);
    self.extras.truncate(mark.extras);
    self.string_pool.truncate(mark.string_pool);
    self.wtf8_pool.truncate(mark.wtf8_pool);
    self.root = mark.root;
  }

  pub(crate) fn set_root(&mut self, id: NodeId) {
    self.root = Some(id);
  }
  pub(crate) fn set_comments(&mut self, comments: ArenaVec<'arena, Comment>) {
    self.comments = comments;
  }
  pub(crate) fn set_node_comments(&mut self, comments: NodeComments<'arena>) {
    self.node_comments = comments;
  }
  pub(crate) fn node_comments_mut(&mut self) -> &mut NodeComments<'arena> {
    &mut self.node_comments
  }
  /// 按源码长度预留 [`Self::tokens`] 的容量，理由同 [`Self::new`]。
  ///
  /// `bench_parse` 的真实代码每字节有 0.11～0.21 个 token，压缩代码 `d3.min.js` 是 0.52。
  pub(crate) fn reserve_tokens(&mut self) {
    let len = self.source.len();
    let tokens = if is_probably_minified(self.source.as_bytes()) {
      len / 16 * 9
    } else {
      len / 4
    };
    self.tokens.reserve_exact(tokens);
  }
  /// 在末尾加入一个 token。
  #[inline]
  pub(crate) fn push_token(&mut self, token: Token) {
    debug_assert!(
      self
        .tokens
        .last()
        .is_none_or(|last| last.span.end <= token.span.start),
      "each token is kept once, in source order"
    );
    if self.tokens.len() == self.tokens.capacity() {
      return self.grow_and_push_token(token.kind, token.flags, token.span);
    }
    self.tokens.push(token);
  }
  /// 容量用完时的 [`Self::push_token`]。
  ///
  /// 单独成函数、并把各字段分开传（走寄存器，不落栈），`Parser::advance` 就不必为扩容保存寄存器：
  /// 保留 token 时 `checker.ts` 的解析 Ir 由 79.0M 降到 78.1M。
  #[cold]
  #[inline(never)]
  fn grow_and_push_token(&mut self, kind: TokenKind, flags: TokenFlags, span: Span) {
    self.tokens.push(Token { kind, flags, span });
  }
  /// 丢弃从 `offset` 起的 token。
  pub(crate) fn discard_tokens_from(&mut self, offset: u32) {
    let kept = self
      .tokens
      .partition_point(|token| token.span.start < offset);
    self.tokens.truncate(kept);
  }
  /// 解析完成后是否改过，见 [`crate::ast_edit`]。
  ///
  /// 解析得到的树中，子节点的编号都小于父节点，同级节点的 Span 按源码顺序排列，每个节点都能从根到达；
  /// 改过的树不再保证这些。
  #[inline]
  pub(crate) fn is_edited(&self) -> bool {
    self.edited
  }
  pub(crate) fn mark_edited(&mut self) {
    self.edited = true;
  }
  /// 节点总数。即使源码为空，解析结果也至少包含 `Program` 根节点。
  ///
  /// 修改语法树时被换下或删除的节点仍计算在内。
  pub fn node_count(&self) -> usize {
    self.node_data.len()
  }
  /// 节点的类型和内容。
  ///
  /// # Panics
  ///
  /// `id` 不属于这棵 AST 时 panic。
  #[inline]
  pub fn data(&self, id: NodeId) -> NodeData {
    self.node_data[id.index() as usize]
  }
  /// 节点在源码中的字节范围。
  ///
  /// # Panics
  ///
  /// `id` 不属于这棵 AST 时 panic。
  #[inline]
  pub fn span(&self, id: NodeId) -> Span {
    self.node_spans[id.index() as usize]
  }
  /// `span` 覆盖的源码原文。
  ///
  /// # Panics
  ///
  /// `span` 越出源码或不落在 UTF-8 字符边界上时 panic。
  pub fn source_text(&self, span: Span) -> &'src str {
    &self.source[span.start as usize..span.end as usize]
  }
  /// 名称或字符串的文本：不含转义时是源码原文，含转义时是解码后的值。
  ///
  /// # Panics
  ///
  /// `reference` 不属于这棵 AST 时可能 panic。
  ///
  /// 跨模块的高频短函数，显式内联：未标注时，加入 `for` 语句后的 codegen 划分让参数查重排序的比较
  /// 闭包不再内联它，`bench_parse` 共有场景的 Callgrind 解析 Ir 多出约 1100 万。
  #[inline]
  pub fn text(&self, reference: TextRef) -> &str {
    match reference {
      TextRef::Source(span) => self.source_text(span),
      TextRef::Pool { start, len } => {
        let start = start as usize;
        &self.string_pool[start..start + len as usize]
      }
    }
  }
  /// 源码中的全部注释，按源码顺序。
  ///
  /// [`ParseOptions::comments`](crate::ParseOptions::comments) 为
  /// [`CommentMode::None`](crate::CommentMode::None) 时不收集，为空。修改语法树不影响这个列表。
  ///
  /// ```
  /// use bumpalo::Bump;
  /// use unos_parser::ast::CommentKind;
  /// use unos_parser::{CommentMode, ParseOptions, parse_with_options};
  ///
  /// let arena = Bump::new();
  /// let options = ParseOptions::default().with_comments(CommentMode::Collect);
  /// let ast = parse_with_options("/* a */ f(); // b", &arena, options)?;
  /// let [first, second] = ast.comments() else { panic!("there are two comments") };
  /// assert_eq!((first.kind, ast.text(first.text)), (CommentKind::Block, " a "));
  /// assert_eq!((second.kind, ast.text(second.text)), (CommentKind::Line, " b"));
  /// assert_eq!(ast.source_text(second.span), "// b");
  /// # Ok::<(), unos_parser::ParseError>(())
  /// ```
  #[must_use]
  pub fn comments(&self) -> &[Comment] {
    &self.comments
  }

  /// 整条都在 `span` 之内的注释，按源码顺序。
  ///
  /// ```
  /// use bumpalo::Bump;
  /// use unos_parser::ast::Span;
  /// use unos_parser::{CommentMode, ParseOptions, parse_with_options};
  ///
  /// let arena = Bump::new();
  /// let options = ParseOptions::default().with_comments(CommentMode::Collect);
  /// let ast = parse_with_options("/* a */ f(/* b */); // c", &arena, options)?;
  /// let [comment] = ast.comments_in(Span { start: 8, end: 20 }) else {
  ///   panic!("one comment is inside the call")
  /// };
  /// assert_eq!(ast.source_text(comment.span), "/* b */");
  /// # Ok::<(), unos_parser::ParseError>(())
  /// ```
  #[must_use]
  pub fn comments_in(&self, span: Span) -> &[Comment] {
    // 注释互不重叠，终点与起点同序。
    let first = self
      .comments
      .partition_point(|comment| comment.span.start < span.start);
    let rest = &self.comments[first..];
    &rest[..rest.partition_point(|comment| comment.span.end <= span.end)]
  }

  /// 源码中的全部 token，按源码顺序，以 [`TokenKind::Eof`] 结尾。它们与注释、空白、源码开头的 `#!` 行
  /// 恰好铺满源码。
  ///
  /// [`ParseOptions::tokens`](crate::ParseOptions::tokens) 为 `false` 时不保留，为空。修改语法树不影响
  /// 这个列表。
  ///
  /// 切分由文法决定：`a >> b` 中的 `>>` 是一个 token，`A<B<C>>` 末尾的是两个；`/` 开始的正则、模板的各段、
  /// JSX 文本与带连字符的 JSX 名称也各是一个。
  ///
  /// ```
  /// use bumpalo::Bump;
  /// use unos_parser::{ParseOptions, TokenKind, parse_with_options};
  ///
  /// let arena = Bump::new();
  /// let options = ParseOptions::default().with_tokens(true);
  /// let ast = parse_with_options("let x: A<B<C>>;", &arena, options)?;
  /// let texts: Vec<_> = ast.tokens().iter().map(|token| ast.source_text(token.span)).collect();
  /// assert_eq!(texts, ["let", "x", ":", "A", "<", "B", "<", "C", ">", ">", ";", ""]);
  /// assert_eq!(ast.tokens().last().map(|token| token.kind), Some(TokenKind::Eof));
  /// # Ok::<(), unos_parser::ParseError>(())
  /// ```
  #[must_use]
  pub fn tokens(&self) -> &[Token] {
    &self.tokens
  }

  /// 整个都在 `span` 之内的 token，按源码顺序。
  ///
  /// 除 `Program`、[`NodeData::TemplateElement`] 与 Span 为空的节点外，节点总是从某个 token 的起点到某个
  /// token 的终点，所以传入节点的 Span 得到的就是它的 token。
  ///
  /// ```
  /// use bumpalo::Bump;
  /// use unos_parser::ast::Span;
  /// use unos_parser::{ParseOptions, parse_with_options};
  ///
  /// let arena = Bump::new();
  /// let options = ParseOptions::default().with_tokens(true);
  /// let ast = parse_with_options("let x = f(a);", &arena, options)?;
  /// let call = ast.tokens_in(Span { start: 8, end: 12 });
  /// let texts: Vec<_> = call.iter().map(|token| ast.source_text(token.span)).collect();
  /// assert_eq!(texts, ["f", "(", "a", ")"]);
  /// # Ok::<(), unos_parser::ParseError>(())
  /// ```
  #[must_use]
  pub fn tokens_in(&self, span: Span) -> &[Token] {
    // token 互不重叠，终点与起点同序。
    let first = self
      .tokens
      .partition_point(|token| token.span.start < span.start);
    let rest = &self.tokens[first..];
    &rest[..rest.partition_point(|token| token.span.end <= span.end)]
  }

  /// `id` 的注释：先是源码中的，按源码顺序；然后是 [`Self::add_comment`] 加入的，按加入的顺序。
  ///
  /// 以 [`CommentMode::Attach`](crate::CommentMode::Attach) 解析后，源码中的每条注释恰好属于一个节点，
  /// 规则见该选项。
  ///
  /// ```
  /// use bumpalo::Bump;
  /// use unos_parser::ast::{CommentPosition, NodeData};
  /// use unos_parser::{CommentMode, ParseOptions, parse_with_options};
  ///
  /// let arena = Bump::new();
  /// let options = ParseOptions::default().with_comments(CommentMode::Attach);
  /// let ast = parse_with_options("// a\nf(); // b\ng();", &arena, options)?;
  /// let NodeData::Program { statements } = ast.data(ast.root()) else { unreachable!() };
  /// let comments: Vec<_> = ast
  ///   .comments_of(ast.children(statements)[0])
  ///   .map(|comment| (ast.text(comment.text), comment.position, comment.same_line))
  ///   .collect();
  /// assert_eq!(
  ///   comments,
  ///   [
  ///     (" a", CommentPosition::Before, false),
  ///     (" b", CommentPosition::After, true),
  ///   ],
  /// );
  /// # Ok::<(), unos_parser::ParseError>(())
  /// ```
  ///
  /// # Panics
  ///
  /// `id` 不属于这棵树时 panic。
  pub fn comments_of(&self, id: NodeId) -> impl Iterator<Item = &Comment> {
    self.assert_contains(id);
    self.node_comments.of(id, &self.comments)
  }

  /// `id` 是否有注释，即 [`Self::comments_of`] 是否非空。
  ///
  /// # Panics
  ///
  /// `id` 不属于这棵树时 panic。
  #[inline]
  #[must_use]
  pub fn has_comments(&self, id: NodeId) -> bool {
    self.assert_contains(id);
    self.node_comments.last(id).is_some()
  }

  /// Identifier 节点的名称：不含转义时是源码原文，含转义时是解码后的值。
  ///
  /// 绑定名、标签和参数在解析器里都是 Identifier 节点，查重和早期错误统一经这里取名称。
  ///
  /// # Panics
  ///
  /// `id` 不是 Identifier 节点时 panic。
  #[inline]
  pub(crate) fn identifier_name(&self, id: NodeId) -> &str {
    match self.data(id) {
      NodeData::Identifier { text } => self.text(text),
      other => unreachable!("expected an identifier, got {other:?}"),
    }
  }

  /// 字符串值（SV、TV），见 [`StringRef`]。
  ///
  /// # Panics
  ///
  /// `reference` 不属于这棵 AST 时可能 panic。
  #[inline]
  pub fn string_value(&self, reference: StringRef) -> StringValue<'_> {
    match reference {
      StringRef::Source(span) => StringValue::Utf8(self.source_text(span)),
      StringRef::Pool { start, len } => StringValue::Utf8(self.text(TextRef::Pool { start, len })),
      StringRef::Wtf8 { start, len } => {
        let start = start as usize;
        StringValue::Wtf8(&self.wtf8_pool[start..start + len as usize])
      }
    }
  }

  /// Identifier 或 StringLiteral 节点 StringValue 的 WTF-8 字节，供查重比较与散列。
  ///
  /// 导出名查重在排序的比较闭包里反复取名称，常见的 UTF-8 值复用 [`Self::text`]，不构造
  /// [`StringValue`]。强制内联：只标 `#[inline]` 时它不被内联，`bench_parse` 的解析 Ir 比
  /// `inline(always)` 多约 1280 万（6744.1M 对 6731.3M）。不在递归下降路径上。
  #[inline(always)]
  pub(crate) fn name_or_string_bytes(&self, id: NodeId) -> &[u8] {
    let text = match self.data(id) {
      NodeData::Identifier { text } => text,
      NodeData::StringLiteral { text } => match text {
        StringRef::Source(span) => TextRef::Source(span),
        StringRef::Pool { start, len } => TextRef::Pool { start, len },
        StringRef::Wtf8 { .. } => return self.string_value(text).as_wtf8_bytes(),
      },
      other => unreachable!("expected an identifier or a string literal, got {other:?}"),
    };
    self.text(text).as_bytes()
  }

  /// 一段子节点列表，例如 `Program` 的语句或函数的参数。
  ///
  /// # Panics
  ///
  /// `range` 不属于这棵 AST 时 panic。
  #[inline]
  pub fn children(&self, range: NodeRange) -> &[NodeId] {
    let s = range.start as usize;
    &self.extras[s..s + range.len as usize]
  }

  /// 列表中的一个子节点，`index` 取自 [`NodeRange::start`] 起的 `len` 项。
  #[inline]
  pub(crate) fn child(&self, index: u32) -> NodeId {
    self.extras[index as usize]
  }

  /// 去掉参数 `id` 外层的 [`NodeData::ModifiedParameter`]，其他节点原样返回。
  pub(crate) fn unmodified(&self, id: NodeId) -> NodeId {
    match self.data(id) {
      NodeData::ModifiedParameter { parameter, .. } => parameter,
      _ => id,
    }
  }

  /// 去掉 `id` 外层的 [`NodeData::ModifiedParameter`] 与 [`NodeData::AnnotatedBinding`]，返回其中的
  /// 绑定；其他节点原样返回。
  #[must_use]
  pub fn unannotated(&self, id: NodeId) -> NodeId {
    let id = self.unmodified(id);
    match self.data(id) {
      NodeData::AnnotatedBinding { binding, .. } => binding,
      _ => id,
    }
  }

  /// 函数节点（FunctionDeclaration、FunctionExpression、ArrowFunctionExpression）与签名成员
  /// （MethodSignature、CallSignature、ConstructSignature）、函数与构造类型（FunctionType、
  /// ConstructorType）的 TypeScript 签名部分；其他节点返回 `None`。
  ///
  /// 签名节点存放在 extras 中参数列表之前，由 [`FunctionFlags`] 的
  /// [`TYPE_PARAMETERS`](FunctionFlags::TYPE_PARAMETERS) 与
  /// [`RETURN_TYPE`](FunctionFlags::RETURN_TYPE) 标出：两位都置位时依次是
  /// `[type_parameters, return_type, 参数…]`。
  ///
  /// # Panics
  ///
  /// `id` 不属于这棵 AST 时 panic。
  #[must_use]
  pub fn function_signature(&self, id: NodeId) -> Option<FunctionSignature> {
    let mut data = self.data(id);
    let (&mut parameters, &mut flags) = data.function_parts()?;
    Some(self.signature_before(parameters, flags))
  }

  /// 读取参数列表 `parameters` 之前、由 `flags` 标出的签名节点。
  pub(crate) fn signature_before(
    &self,
    parameters: NodeRange,
    flags: FunctionFlags,
  ) -> FunctionSignature {
    let mut at = parameters.start as usize;
    let mut take = |present: bool| {
      present.then(|| {
        at -= 1;
        self.extras[at]
      })
    };
    // 从参数列表往前读：紧挨着的是返回类型，再往前是类型参数。
    let return_type = take(flags.contains(FunctionFlags::RETURN_TYPE));
    let type_parameters = take(flags.contains(FunctionFlags::TYPE_PARAMETERS));
    FunctionSignature {
      type_parameters,
      return_type,
    }
  }

  /// 追加函数的参数列表，签名节点放在它之前（布局见 [`Self::function_signature`]）。返回参数
  /// 列表，以及要并入函数节点 `flags` 的签名位。与 [`Self::add_children`] 一样，列表须已完整。
  pub(crate) fn add_function_parameters(
    &mut self,
    signature: FunctionSignature,
    parameters: &[NodeId],
  ) -> (NodeRange, FunctionFlags) {
    let mut flags = FunctionFlags::NONE;
    if let Some(id) = signature.type_parameters {
      self.extras.push(id);
      flags = flags.with(FunctionFlags::TYPE_PARAMETERS);
    }
    if let Some(id) = signature.return_type {
      self.extras.push(id);
      flags = flags.with(FunctionFlags::RETURN_TYPE);
    }
    (self.add_children(parameters), flags)
  }

  /// class 的 TypeScript 签名部分；`id` 不是 class 时返回 `None`。
  ///
  /// 节点存放在 extras 中类体之前，由 [`ClassFlags`] 的
  /// [`TYPE_PARAMETERS`](ClassFlags::TYPE_PARAMETERS) 与 [`IMPLEMENTS`](ClassFlags::IMPLEMENTS) 标出：
  /// 两位都置位时依次是 `[type_parameters, implements, 元素…]`。
  ///
  /// # Panics
  ///
  /// `id` 不属于这棵 AST 时 panic。
  #[must_use]
  pub fn class_signature(&self, id: NodeId) -> Option<ClassSignature> {
    let mut data = self.data(id);
    let (&mut body, &mut flags) = data.class_parts()?;
    Some(self.class_signature_before(body, flags))
  }

  /// 读取类体 `body` 之前、由 `flags` 标出的签名节点。
  pub(crate) fn class_signature_before(
    &self,
    body: NodeRange,
    flags: ClassFlags,
  ) -> ClassSignature {
    let mut at = body.start as usize;
    let mut take = |present: bool| {
      present.then(|| {
        at -= 1;
        self.extras[at]
      })
    };
    let implements = take(flags.contains(ClassFlags::IMPLEMENTS));
    let type_parameters = take(flags.contains(ClassFlags::TYPE_PARAMETERS));
    ClassSignature {
      type_parameters,
      implements,
    }
  }

  /// 追加类体的元素列表，签名节点放在它之前（布局见 [`Self::class_signature`]）。返回元素列表与
  /// 签名位。
  pub(crate) fn add_class_body(
    &mut self,
    signature: ClassSignature,
    elements: &[NodeId],
  ) -> (NodeRange, ClassFlags) {
    let mut flags = ClassFlags::NONE;
    if let Some(id) = signature.type_parameters {
      self.extras.push(id);
      flags = flags.with(ClassFlags::TYPE_PARAMETERS);
    }
    if let Some(id) = signature.implements {
      self.extras.push(id);
      flags = flags.with(ClassFlags::IMPLEMENTS);
    }
    (self.add_children(elements), flags)
  }

  /// 添加节点数据、节点span信息
  ///
  /// 每个节点调用一次。不加 `#[inline]` 时能否内联取决于 codegen unit 的划分：加入成员访问和
  /// 调用时，仅给 `NodeData` 增加变体就改变了划分，`identifier` 和二元表达式改为真正调用它。
  /// release 构建下把 `var a = b + c * d;` × 20 000 绑定到同一核心交替运行、取 200 次采样的
  /// 最小值：JavaScript 从 6.519 ms 回到 6.118 ms（改前 6.127 ms），TypeScript 从 6.376 ms
  /// 降到 6.124 ms（改前 5.919 ms）。
  #[inline]
  pub(crate) fn add_node(&mut self, data: NodeData, span: Span) -> NodeId {
    let id = NodeId::new(node_index(self.node_data.len()));
    self.node_data.push(data);
    self.node_spans.push(span);
    id
  }

  /// 再加 `count` 个节点是否不必扩容。
  #[inline]
  pub(crate) fn has_node_room(&self, count: usize) -> bool {
    self.node_data.capacity() - self.node_data.len() >= count
      && self.node_spans.capacity() - self.node_spans.len() >= count
  }

  /// 与 [`Self::add_node`] 相同，但要求 [`Self::has_node_room`] 成立，否则 panic。
  ///
  /// [`Self::add_node`] 的扩容调用会返回，所在函数即使从不扩容，也要为它把用到的寄存器存进栈；panic
  /// 不返回，没有这笔开销。用在每个名称都要经过的小函数里：先查容量，不够时整体改走慢路径。
  #[inline(always)]
  pub(crate) fn add_node_in_room(&mut self, data: NodeData, span: Span) -> NodeId {
    let index = node_index(self.node_data.len());
    // 断言要紧挨各自的 `push`：写入一个数组之后，编译器不再记得另一个的容量。
    assert!(self.node_data.len() != self.node_data.capacity());
    self.node_data.push(data);
    assert!(self.node_spans.len() != self.node_spans.capacity());
    self.node_spans.push(span);
    NodeId::new(index)
  }

  /// 原地改写节点的内容，Span 不变。cover grammar 把字面量改写为解构模式时使用。
  pub(crate) fn set_data(&mut self, id: NodeId, data: NodeData) {
    self.node_data[id.index() as usize] = data;
  }
  pub(crate) fn set_span(&mut self, id: NodeId, span: Span) {
    self.node_spans[id.index() as usize] = span;
  }
  /// 改写列表中的一个子节点，`index` 同 [`Self::child`]。
  pub(crate) fn set_child(&mut self, index: u32, id: NodeId) {
    self.extras[index as usize] = id;
  }
  /// Append a finished child list contiguously; never interleave nested lists.
  ///
  /// 写成 `match` 加 `panic!`：改用 `u32::try_from(…).expect(…)` 时编译器先把 `Result` 打包再拆开，
  /// 也不再内联，每次调用约 60 条指令，解析全部场景 Ir 多 1.9%。
  pub(crate) fn add_children(&mut self, list: &[NodeId]) -> NodeRange {
    let offset = |value: usize| match u32::try_from(value) {
      Ok(value) => value,
      Err(_) => panic!("extras offset must fit u32"),
    };
    let start = offset(self.extras.len());
    let end = offset(self.extras.len() + list.len());
    self.extras.extend_from_slice(list);
    NodeRange {
      start,
      len: end - start,
    }
  }
  /// 把 `write` 追加到字符串池的文本作为一段池文本返回。
  ///
  /// 只用于含转义、需要解码的名称和字符串；其余文本直接引用源码。
  pub(crate) fn intern_with(&mut self, write: impl FnOnce(&mut ArenaString<'arena>)) -> TextRef {
    let offset = |value: usize| u32::try_from(value).expect("string pool must fit u32");
    let start = self.string_pool.len();
    write(&mut self.string_pool);
    TextRef::Pool {
      start: offset(start),
      len: offset(self.string_pool.len() - start),
    }
  }
  /// 与 [`Self::intern_with`] 相同，但 `write` 可以失败；失败时撤销已追加的文本。
  pub(crate) fn try_intern_with<E>(
    &mut self,
    write: impl FnOnce(&mut ArenaString<'arena>) -> Result<(), E>,
  ) -> Result<TextRef, E> {
    let start = self.string_pool.len();
    let mut result = Ok(());
    let text = self.intern_with(|pool| result = write(pool));
    if result.is_err() {
      self.string_pool.truncate(start);
    }
    result.map(|()| text)
  }
  /// 把一个可能含孤立代理项的值以 WTF-8 追加到 WTF-8 池。`write` 返回值中是否还有孤立代理项；没有时字节是合法 UTF-8，改存进字符串池，
  /// 返回 [`StringRef::Pool`]。`write` 失败时撤销已追加的字节。只在冷路径上使用。
  #[cold]
  pub(crate) fn intern_wtf8_with<E>(
    &mut self,
    write: impl FnOnce(&mut ArenaVec<'arena, u8>) -> Result<bool, E>,
  ) -> Result<StringRef, E> {
    let offset = |value: usize| u32::try_from(value).expect("string pool must fit u32");
    let start = self.wtf8_pool.len();
    let lone = match write(&mut self.wtf8_pool) {
      Ok(lone) => lone,
      Err(error) => {
        self.wtf8_pool.truncate(start);
        return Err(error);
      }
    };
    if lone {
      return Ok(StringRef::Wtf8 {
        start: offset(start),
        len: offset(self.wtf8_pool.len() - start),
      });
    }
    let text =
      std::str::from_utf8(&self.wtf8_pool[start..]).expect("WTF-8 without surrogates is UTF-8");
    let pool_start = self.string_pool.len();
    self.string_pool.push_str(text);
    self.wtf8_pool.truncate(start);
    Ok(StringRef::Pool {
      start: offset(pool_start),
      len: offset(self.string_pool.len() - pool_start),
    })
  }
  pub(crate) fn node_data(&self) -> &[NodeData] {
    &self.node_data
  }
  pub(crate) fn node_spans(&self) -> &[Span] {
    &self.node_spans
  }
  pub(crate) fn extras(&self) -> &[NodeId] {
    &self.extras
  }
  pub(crate) fn pool(&self) -> &[u8] {
    self.string_pool.as_bytes()
  }
  pub(crate) fn wtf8_pool(&self) -> &[u8] {
    &self.wtf8_pool
  }
}
