//! Explicit little-endian wire protocol. Not a Rust ABI dump.
//!
//! Header: `MAGIC`, version(u32 = `VERSION`), nodes(u32), extras(u32), pool_bytes(u32), root(u32),
//! comments(u32), diagnostics(u32), tokens(u32).
//! Then fixed 36-byte records: tag(u32), start(u32), end(u32), payload[6](u32).
//! Then extras as u32 IDs, then 12-byte comments: kind(u32), start(u32), end(u32), then 16-byte
//! diagnostics: start(u32), end(u32), message_start(u32), message_len(u32), then 12-byte tokens:
//! kind and flags(u32), start(u32), end(u32). Token positions are UTF-16 offsets, all others are
//! byte offsets; see `token` for the first word.
//! The string pool comes last: UTF-8 text, then WTF-8 text (strings with lone surrogates), then the
//! UTF-8 diagnostic messages. `pool_bytes` counts all three.
//! The original source is supplied separately to the decoder; source references use byte offsets.
//! Unused payload words are zero.
//!
//! `crate::nodes` is the single source of tags and payload layouts: `WireTag`, the encoder
//! below and the layout table in `schema` are all generated from it. The README's
//! "Wire format" section lists every tag with its payload words, and `js/wire.mjs` decodes a
//! table generated from the same layout; the wire tests check both. Token kinds and flags are
//! listed in `token`, which also generates `js/tokens.mjs`.
pub(crate) mod schema;
pub(crate) mod token;
mod wire_tag;

#[cfg(test)]
mod tests;

pub(crate) use self::wire_tag::WireTag;
use crate::ast::{
  AssignmentOp, Ast, BinaryOp, BindingFlags, ClassElementFlags, ClassFlags, Comment, Cooked,
  CookedText, FunctionFlags, ImportPhase, KeywordTypeKind, MappedTypeModifier, MethodKind,
  ModuleKeyword, NodeData, NodeId, NodeRange, PropertyKind, RegExpFlags, Span, StringRef, TextRef,
  TypeMemberFlags, TypeOperatorKind, TypeParameterFlags, UnaryOp, UpdateOp, VariableKind,
};
use crate::{ParseError, syntax::Recovered};
use std::collections::TryReserveError;
use std::error::Error;
use std::fmt::{self, Write as _};

/// Header magic. It predates the project name and is part of the wire contract.
const MAGIC: [u8; 4] = *b"RYA1";
/// Wire format version; readers reject any other value.
/// 发布到 crates.io 之前固定为 1：不兼容修改直接改布局，不递增版本。
const VERSION: u32 = 1;
pub(crate) const HEADER_SIZE: usize = 36;
const PAYLOAD_WORDS: usize = 6;
pub(crate) const RECORD_WORDS: usize = 3 + PAYLOAD_WORDS;
const RECORD_SIZE: usize = RECORD_WORDS * size_of::<u32>();
/// 一条注释的字数：种类、起点与终点。
pub(crate) const COMMENT_WORDS: usize = 3;
const COMMENT_SIZE: usize = COMMENT_WORDS * size_of::<u32>();
/// 一条诊断的字数：起点、终点，以及文案在池段中的起点与字节数。
pub(crate) const DIAGNOSTIC_WORDS: usize = 4;
const DIAGNOSTIC_SIZE: usize = DIAGNOSTIC_WORDS * size_of::<u32>();
/// 一个 token 的字数：种类与标记、起点、终点。
pub(crate) const TOKEN_WORDS: usize = 3;
const TOKEN_SIZE: usize = TOKEN_WORDS * size_of::<u32>();
/// [`Ast::to_wire_bytes`] 每次补零并写入的字节数上限。
///
/// 整个缓冲一次补零，输出超出缓存后，每行内存要先后载入两次；逐块补零后立即写入只载入一次。
/// 取 2 KiB 以下：glibc 的 `memset` 从 2048 字节起改用启动较慢的 `rep stosb`，Callgrind 又把它按
/// 字节计数。每块 16、32 条记录时补零的调用开销更大。
const BLOCK_SIZE: usize = 2048 - 1;
const BLOCK_RECORDS: usize = BLOCK_SIZE / RECORD_SIZE;
const BLOCK_EXTRAS: usize = BLOCK_SIZE / size_of::<u32>();

/// 输出缓冲里一条记录的 payload 字。字段只通过 [`Payload::put`] 写入逻辑值，
/// 小端字节序只在这里处理。
pub(crate) struct Payload<'a>(&'a mut [[u8; 4]; PAYLOAD_WORDS]);

impl Payload<'_> {
  /// 把 `value` 按小端写入第 `at` 个字。
  #[inline]
  fn put(&mut self, at: usize, value: u32) {
    self.0[at] = value.to_le_bytes();
  }

  /// 把第 `from` 个字起的 `count` 个字复制到第 `at` 个字起。
  #[inline]
  fn copy_within(&mut self, from: usize, count: usize, at: usize) {
    self.0.copy_within(from..from + count, at);
  }

  /// 把 `value` 的 IEEE 754 位按小端写入第 `at`、`at + 1` 个字，低 32 位在前。
  #[inline]
  fn put_f64(&mut self, at: usize, value: f64) {
    self.0[at..at + 2].copy_from_slice(value.to_le_bytes().as_chunks::<4>().0);
  }
}
/// Marks an absent optional child. [`WireLayout`] requires the node count to fit
/// `u32`, so the largest node ID is `u32::MAX - 1` and never equals this value.
pub(crate) const NO_NODE: u32 = u32::MAX;

/// An AST could not be represented or allocated in the wire format.
#[derive(Debug)]
pub enum WireError {
  /// A count does not fit a wire field, or the output length overflows `usize`.
  SizeOverflow { field: &'static str },
  /// Reserving the complete output buffer failed.
  AllocationFailed(TryReserveError),
  /// The AST was edited after parsing. Readers rely on children being numbered before their
  /// parents and on spans that match the source, which an edited AST does not guarantee.
  Edited,
}

impl fmt::Display for WireError {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Self::SizeOverflow { field } => write!(f, "wire {field} exceeds its size limit"),
      Self::AllocationFailed(error) => write!(f, "could not allocate wire output: {error}"),
      Self::Edited => f.write_str("an edited AST cannot be encoded in the wire format"),
    }
  }
}

impl Error for WireError {
  fn source(&self) -> Option<&(dyn Error + 'static)> {
    match self {
      Self::AllocationFailed(error) => Some(error),
      Self::SizeOverflow { .. } | Self::Edited => None,
    }
  }
}

struct WireLayout {
  nodes: u32,
  extras: u32,
  comments: u32,
  diagnostics: u32,
  tokens: u32,
  pool_bytes: u32,
  byte_len: usize,
}

impl WireLayout {
  fn new(
    nodes: usize,
    extras: usize,
    comments: usize,
    diagnostics: usize,
    tokens: usize,
    pool_bytes: usize,
  ) -> Result<Self, WireError> {
    let count = |value, field| u32::try_from(value).map_err(|_| WireError::SizeOverflow { field });
    Ok(Self {
      nodes: count(nodes, "node count")?,
      extras: count(extras, "extras count")?,
      comments: count(comments, "comment count")?,
      diagnostics: count(diagnostics, "diagnostic count")?,
      tokens: count(tokens, "token count")?,
      pool_bytes: count(pool_bytes, "pool byte count")?,
      byte_len: wire_byte_len(nodes, extras, comments, diagnostics, tokens, pool_bytes)?,
    })
  }
}

fn wire_byte_len(
  nodes: usize,
  extras: usize,
  comments: usize,
  diagnostics: usize,
  tokens: usize,
  pool_bytes: usize,
) -> Result<usize, WireError> {
  let byte_len = || {
    let records = nodes.checked_mul(RECORD_SIZE)?;
    let ids = extras.checked_mul(size_of::<u32>())?;
    let comments = comments.checked_mul(COMMENT_SIZE)?;
    let diagnostics = diagnostics.checked_mul(DIAGNOSTIC_SIZE)?;
    let tokens = tokens.checked_mul(TOKEN_SIZE)?;
    HEADER_SIZE
      .checked_add(records)?
      .checked_add(ids)?
      .checked_add(comments)?
      .checked_add(diagnostics)?
      .checked_add(tokens)?
      .checked_add(pool_bytes)
  };
  byte_len().ok_or(WireError::SizeOverflow {
    field: "output byte length",
  })
}

fn allocate_output(byte_len: usize) -> Result<Vec<u8>, WireError> {
  let mut out = Vec::new();
  out
    .try_reserve_exact(byte_len)
    .map_err(WireError::AllocationFailed)?;
  Ok(out)
}

/// 一种字段在 wire payload 中的写法。节点清单（[`crate::nodes`]）里的字段类型都要实现它。
pub(crate) trait WireField: Copy {
  /// 占用的 payload 字数。
  const WORDS: usize;
  /// 供 `schema` 生成布局表。
  const KIND: schema::FieldKind;
  /// 从 `payload[at]` 起写入 `WORDS` 个字。
  fn encode(self, payload: &mut Payload<'_>, at: usize);
}

impl WireField for NodeId {
  const WORDS: usize = 1;
  const KIND: schema::FieldKind = schema::FieldKind::Node;
  #[inline]
  fn encode(self, payload: &mut Payload<'_>, at: usize) {
    payload.put(at, self.index());
  }
}

/// 缺省的子节点写作 [`NO_NODE`]。
impl WireField for Option<NodeId> {
  const WORDS: usize = 1;
  const KIND: schema::FieldKind = schema::FieldKind::OptionalNode;
  #[inline]
  fn encode(self, payload: &mut Payload<'_>, at: usize) {
    payload.put(at, self.map_or(NO_NODE, NodeId::index));
  }
}

/// `[start, count]`，指向 extras 中的一段。
impl WireField for NodeRange {
  const WORDS: usize = 2;
  const KIND: schema::FieldKind = schema::FieldKind::List;
  #[inline]
  fn encode(self, payload: &mut Payload<'_>, at: usize) {
    payload.put(at, self.start);
    payload.put(at + 1, self.len);
  }
}

/// `[origin, start, byte_length]`：origin 为 0 时引用源码，为 1 时引用池段中的 UTF-8 文本。
impl WireField for TextRef {
  const WORDS: usize = 3;
  const KIND: schema::FieldKind = schema::FieldKind::Text;
  #[inline(always)]
  fn encode(self, payload: &mut Payload<'_>, at: usize) {
    let (origin, start, len) = match self {
      Self::Source(span) => (0, span.start, span.end - span.start),
      Self::Pool { start, len } => (1, start, len),
    };
    payload.put(at, origin);
    payload.put(at + 1, start);
    payload.put(at + 2, len);
  }
}

/// 同 [`TextRef`]，另有 origin 3：池段中的 WTF-8 文本（含孤立代理项），`start` 从池段起点算起。
///
/// 这里先写 WTF-8 池内的偏移，`write_wtf8_pool` 再加上 UTF-8 池的长度：WTF-8 池只在含孤立代理项的
/// 输入中非空，每个节点的编码因此不必多带一个参数。
impl WireField for StringRef {
  const WORDS: usize = 3;
  const KIND: schema::FieldKind = schema::FieldKind::Text;
  #[inline(always)]
  fn encode(self, payload: &mut Payload<'_>, at: usize) {
    let (origin, start, len) = match self {
      Self::Source(span) => (0, span.start, span.end - span.start),
      Self::Pool { start, len } => (1, start, len),
      Self::Wtf8 { start, len } => (WTF8_ORIGIN, start, len),
    };
    payload.put(at, origin);
    payload.put(at + 1, start);
    payload.put(at + 2, len);
  }
}

/// [`StringRef::Wtf8`] 的 `origin` 字。
pub(crate) const WTF8_ORIGIN: u32 = 3;

/// 与 [`StringRef`] 同形的 `[origin, start, byte_length]`，`origin` 为 2 表示缺省。
///
/// [`CookedText::SAME_AS_RAW`] 展开为 raw 的三个字：节点清单中 cooked 紧跟在 raw 之后，
/// raw 的三个字已写在它前面。
impl WireField for CookedText {
  const WORDS: usize = 3;
  const KIND: schema::FieldKind = schema::FieldKind::OptionalText;
  #[inline]
  fn encode(self, payload: &mut Payload<'_>, at: usize) {
    match self.kind() {
      Cooked::SameAsRaw => payload.copy_within(at - TextRef::WORDS, TextRef::WORDS, at),
      Cooked::Absent => payload.put(at, COOKED_ABSENT),
      Cooked::Pool(text) => text.encode(payload, at),
    }
  }
}

/// [`CookedText`] 缺省时 `origin` 字的值；0、1、3 见 [`StringRef`]。
pub(crate) const COOKED_ABSENT: u32 = 2;

/// `f64` 的位模式拆成两个字，低 32 位在前，高 32 位在后。
impl WireField for f64 {
  const WORDS: usize = 2;
  const KIND: schema::FieldKind = schema::FieldKind::F64;
  #[inline]
  fn encode(self, payload: &mut Payload<'_>, at: usize) {
    payload.put_f64(at, self);
  }
}

impl WireField for bool {
  const WORDS: usize = 1;
  const KIND: schema::FieldKind = schema::FieldKind::Bool;
  #[inline]
  fn encode(self, payload: &mut Payload<'_>, at: usize) {
    payload.put(at, u32::from(self));
  }
}

/// `ast.rs` 里用 `bit_flags!` 声明的位标志：写入一个字的位掩码。
macro_rules! flags_wire_fields {
  ($($name:ident),* $(,)?) => {
    $(
      impl WireField for $name {
        const WORDS: usize = 1;
        const KIND: schema::FieldKind = schema::FieldKind::Flags {
          name: stringify!($name),
          bits: $name::WIRE_BITS,
        };
        #[inline]
        fn encode(self, payload: &mut Payload<'_>, at: usize) {
          payload.put(at, self.wire_bits());
        }
      }
    )*
  };
}

flags_wire_fields!(
  FunctionFlags,
  ClassElementFlags,
  ClassFlags,
  BindingFlags,
  TypeParameterFlags,
  TypeMemberFlags,
  RegExpFlags
);

/// `ast.rs` 里用 `wire_enum!` 声明的枚举：写入一个字的 `wire_code()`。
macro_rules! enum_wire_fields {
  ($($name:ident),* $(,)?) => {
    $(
      impl WireField for $name {
        const WORDS: usize = 1;
        const KIND: schema::FieldKind = schema::FieldKind::Enum {
          name: stringify!($name),
          codes: $name::WIRE_CODES,
        };
        #[inline]
        fn encode(self, payload: &mut Payload<'_>, at: usize) {
          payload.put(at, self.wire_code());
        }
      }
    )*
  };
}

enum_wire_fields!(
  BinaryOp,
  AssignmentOp,
  UnaryOp,
  UpdateOp,
  KeywordTypeKind,
  VariableKind,
  ImportPhase,
  PropertyKind,
  MethodKind,
  ModuleKeyword,
  TypeOperatorKind,
  MappedTypeModifier,
);

/// 编译期检查用；写成函数是为了让无字段节点的 `0 <= 6` 不触发 `unused_comparisons`。
const fn fits_payload(words: usize) -> bool {
  words <= PAYLOAD_WORDS
}

/// 由 [`crate::nodes`] 的清单生成 `encode_node`：按字段声明顺序依次写入 payload，
/// 并在编译期检查每种节点的 payload 不超过 [`PAYLOAD_WORDS`] 个字。
macro_rules! define_encoder {
  (
    $(
      $(#[$meta:meta])*
      $name:ident = $tag:literal $({ $($field:ident : $ty:ty),* $(,)? })?
    ),* $(,)?
  ) => {
    const _: () = {
      $(
        assert!(
          fits_payload(0 $($(+ <$ty as WireField>::WORDS)*)?),
          concat!(stringify!($name), " needs more than six payload words"),
        );
      )*
    };

    /// 把字段直接写入已清零的记录，返回该节点的 tag。
    #[inline]
    fn encode_node(data: &NodeData, payload: &mut Payload<'_>) -> WireTag {
      // 不写 `_ =>`：清单里的每种节点都由这里生成一个分支
      match *data {
        $(
          NodeData::$name $({ $($field),* })? => {
            $(
              let mut at = 0;
              $(
                WireField::encode($field, payload, at);
                at += <$ty as WireField>::WORDS;
              )*
              let _ = at;
            )?
            WireTag::$name
          }
        )*
      }
    }
  };
}

crate::nodes::for_each_node!(define_encoder);

/// 把一块节点写入已清零的 `out`，节点未使用的 payload 字保持为零。
///
/// 不内联：并入 [`Ast::to_wire_bytes`] 的分块循环后，members-js 的编码 Ir 由 7.27M 增至 7.69M。
#[inline(never)]
fn encode_records(nodes: &[NodeData], spans: &[Span], out: &mut [u8]) {
  let (words, _) = out.as_chunks_mut::<4>();
  let (records, _) = words.as_chunks_mut::<RECORD_WORDS>();
  debug_assert_eq!(records.len(), nodes.len());
  debug_assert_eq!(spans.len(), nodes.len());
  for ((data, &span), record) in nodes.iter().zip(spans).zip(records) {
    let [tag, start, end, payload @ ..] = record;
    *tag = (encode_node(data, &mut Payload(payload)) as u32).to_le_bytes();
    *start = span.start.to_le_bytes();
    *end = span.end.to_le_bytes();
  }
}

/// 每条注释写入 [`COMMENT_WORDS`] 个字。
fn write_comments(comments: &[Comment], out: &mut Vec<u8>) {
  for &Comment { kind, span, .. } in comments {
    let words: [u32; COMMENT_WORDS] = [kind.wire_code(), span.start, span.end];
    out.extend_from_slice(words.map(u32::to_le_bytes).as_flattened());
  }
}

/// 编码好的诊断段。文案在池段中排在最后。
#[derive(Default)]
struct Diagnostics {
  records: Vec<[u32; DIAGNOSTIC_WORDS]>,
  messages: String,
}

impl Diagnostics {
  /// `pool_bytes` 是池段中文案之前的字节数。
  #[cold]
  fn new(source: &str, errors: &[ParseError], pool_bytes: usize) -> Result<Self, WireError> {
    let word = |value: usize| {
      u32::try_from(value).map_err(|_| WireError::SizeOverflow {
        field: "pool byte count",
      })
    };
    let mut messages = String::new();
    let records = errors.iter().map(|error| {
      let start = messages.len();
      // 写入 `String` 不会失败
      let _ = write!(messages, "{}", error.message(source));
      let span = error.span(source);
      Ok([
        span.start,
        span.end,
        word(pool_bytes + start)?,
        word(messages.len() - start)?,
      ])
    });
    let records = records.collect::<Result<_, _>>()?;
    Ok(Self { records, messages })
  }
}

impl Recovered<'_, '_> {
  /// Encodes the tree like [`Ast::to_wire_bytes`], together with the diagnostics: their spans and
  /// messages.
  ///
  /// A diagnostic only has an offset, so its span covers the token that starts there. It covers one
  /// character if no token does, and nothing at the end of the source.
  ///
  /// # Errors
  ///
  /// Same as [`Ast::to_wire_bytes`].
  pub fn to_wire_bytes(&self) -> Result<Vec<u8>, WireError> {
    self.parsed.ast().encode(&self.diagnostics)
  }
}

impl<'src, 'arena> Ast<'src, 'arena> {
  /// Encodes the AST in the explicit little-endian wire format, together with the comments and tokens
  /// it was parsed with, and no diagnostics. See [`Recovered::to_wire_bytes`] to include them.
  ///
  /// # Errors
  ///
  /// Returns [`WireError`] if a count or the output length exceeds its size
  /// limit, reserving the output buffer fails, or the AST was edited. This method
  /// relies on the AST invariants established by [`crate::parse`]; it is not a
  /// general AST validator.
  pub fn to_wire_bytes(&self) -> Result<Vec<u8>, WireError> {
    self.encode(&[])
  }

  fn encode(&self, errors: &[ParseError]) -> Result<Vec<u8>, WireError> {
    if self.is_edited() {
      return Err(WireError::Edited);
    }
    let mut pool_bytes = self.pool().len() + self.wtf8_pool().len();
    let mut diagnostics = Diagnostics::default();
    if !errors.is_empty() {
      diagnostics = Diagnostics::new(self.source(), errors, pool_bytes)?;
      pool_bytes += diagnostics.messages.len();
    }
    let layout = WireLayout::new(
      self.node_count(),
      self.extras().len(),
      self.comments().len(),
      diagnostics.records.len(),
      self.tokens().len(),
      pool_bytes,
    )?;
    let mut out = allocate_output(layout.byte_len)?;
    let header_words = [
      u32::from_le_bytes(MAGIC),
      VERSION,
      layout.nodes,
      layout.extras,
      layout.pool_bytes,
      self.root().index(),
      layout.comments,
      layout.diagnostics,
      layout.tokens,
    ];
    out.extend_from_slice(header_words.map(u32::to_le_bytes).as_flattened());
    self.write_nodes(&mut out);
    write_comments(self.comments(), &mut out);
    for record in &diagnostics.records {
      out.extend_from_slice(record.map(u32::to_le_bytes).as_flattened());
    }
    token::write_tokens(self.source(), self.tokens(), &mut out);
    out.extend_from_slice(self.pool());
    if !self.wtf8_pool().is_empty() {
      self.write_wtf8_pool(&mut out);
    }
    out.extend_from_slice(diagnostics.messages.as_bytes());
    debug_assert_eq!(out.len(), layout.byte_len);
    Ok(out)
  }

  /// 写入节点记录与 extras。`out` 已预留全部容量，`resize` 只补零，不会重新分配。
  ///
  /// 不内联：与写头部、注释段的代码在同一个函数中时寄存器不够用，每块多出约 4 条指令，`bench_parse` 的
  /// 编码 Ir +0.26%。
  #[inline(never)]
  fn write_nodes(&self, out: &mut Vec<u8>) {
    let nodes = self.node_data().chunks(BLOCK_RECORDS);
    for (nodes, spans) in nodes.zip(self.node_spans().chunks(BLOCK_RECORDS)) {
      let block = out.len();
      out.resize(block + nodes.len() * RECORD_SIZE, 0);
      encode_records(nodes, spans, &mut out[block..]);
    }
    for nodes in self.extras().chunks(BLOCK_EXTRAS) {
      let block = out.len();
      out.resize(block + nodes.len() * size_of::<u32>(), 0);
      for (dst, node) in out[block..].as_chunks_mut().0.iter_mut().zip(nodes) {
        *dst = node.index().to_le_bytes();
      }
    }
  }

  /// 写入 WTF-8 池，并给 origin 3 的 `start` 加上 UTF-8 池的长度，使它从池段起点算起（见
  /// [`StringRef`] 的 [`WireField`] 实现）。`out` 已写好池段之前的各段与 UTF-8 池。
  ///
  /// 只在含孤立代理项的输入中调用，在节点记录写完之后另行遍历，编码循环因此与不含孤立代理项时
  /// 相同：把这一步并进循环、或让它用到循环之外的值，`bench_parse` 的编码 Ir 都会多出约 2500 万
  /// （445.2M 对 420.9M）。
  #[cold]
  #[inline(never)]
  fn write_wtf8_pool(&self, out: &mut Vec<u8>) {
    out.extend_from_slice(self.wtf8_pool());
    // 池段的字节数已由 WireLayout 检查放得进 u32，UTF-8 部分同样放得下。
    let base = u32::try_from(self.pool().len()).unwrap_or(u32::MAX);
    let records = &mut out[HEADER_SIZE..HEADER_SIZE + self.node_count() * RECORD_SIZE];
    let (words, _) = records.as_chunks_mut::<4>();
    let (records, _) = words.as_chunks_mut::<RECORD_WORDS>();
    // StringLiteral 与 JsxText 的 text 占 payload 第 0–2 字；TemplateElement 的 cooked 跟在 raw 之后。
    const STRING_START: usize = 3 + 1;
    const COOKED_START: usize = 3 + TextRef::WORDS + 1;
    for (data, record) in self.node_data().iter().zip(records) {
      let at = match *data {
        NodeData::StringLiteral {
          text: StringRef::Wtf8 { .. },
        }
        | NodeData::JsxText {
          text: StringRef::Wtf8 { .. },
        } => STRING_START,
        NodeData::TemplateElement { cooked, .. }
          if matches!(cooked.kind(), Cooked::Pool(StringRef::Wtf8 { .. })) =>
        {
          COOKED_START
        }
        _ => continue,
      };
      debug_assert_eq!(u32::from_le_bytes(record[at - 1]), WTF8_ORIGIN);
      record[at] = (u32::from_le_bytes(record[at]) + base).to_le_bytes();
    }
  }
}
