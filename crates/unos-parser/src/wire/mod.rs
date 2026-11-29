//! Explicit little-endian wire protocol. Not a Rust ABI dump.
//!
//! Header: `MAGIC`, version(u32 = `VERSION`), nodes(u32), extras(u32), pool_bytes(u32), root(u32).
//! Then fixed 36-byte records: tag(u32), start(u32), end(u32), payload[6](u32).
//! Then extras as u32 IDs, followed by UTF-8 string pool bytes.
//! The original source is supplied separately to the decoder; source references use byte offsets.
//! Unused payload words are zero.
//!
//! `crate::nodes` is the single source of tags and payload layouts: `WireTag`, the encoder
//! below and the test-only layout table in `schema` are all generated from it. The README's
//! "Wire format" section lists every tag with its payload words, and `js/read.mjs` decodes a
//! table generated from the same layout; the wire tests check both.
#[cfg(test)]
pub(crate) mod schema;
mod wire_tag;

#[cfg(test)]
mod tests;

pub(crate) use self::wire_tag::WireTag;
use crate::ast::{
  AssignmentOp, Ast, BinaryOp, FunctionFlags, KeywordTypeKind, NodeData, NodeId, NodeRange,
  PropertyKind, TextRef, UnaryOp, UpdateOp, VariableKind,
};
use std::collections::TryReserveError;
use std::error::Error;
use std::fmt;

/// Header magic. It predates the project name and is part of the wire contract.
const MAGIC: [u8; 4] = *b"RYA1";
/// Wire format version; readers reject any other value.
/// 发布到 crates.io 之前固定为 1：不兼容修改直接改布局，不递增版本。
const VERSION: u32 = 1;
const HEADER_SIZE: usize = 24;
const RECORD_SIZE: usize = 36;
/// Marks an absent optional child. [`WireLayout`] requires the node count to fit
/// `u32`, so the largest node ID is `u32::MAX - 1` and never equals this value.
const NO_NODE: u32 = u32::MAX;

/// An AST could not be represented or allocated in the wire format.
#[derive(Debug)]
pub enum WireError {
  /// A count does not fit a wire field, or the output length overflows `usize`.
  SizeOverflow { field: &'static str },
  /// Reserving the complete output buffer failed.
  AllocationFailed(TryReserveError),
}

impl fmt::Display for WireError {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Self::SizeOverflow { field } => write!(f, "wire {field} exceeds its size limit"),
      Self::AllocationFailed(error) => write!(f, "could not allocate wire output: {error}"),
    }
  }
}

impl Error for WireError {
  fn source(&self) -> Option<&(dyn Error + 'static)> {
    match self {
      Self::AllocationFailed(error) => Some(error),
      Self::SizeOverflow { .. } => None,
    }
  }
}

struct WireLayout {
  nodes: u32,
  extras: u32,
  pool_bytes: u32,
  byte_len: usize,
}

impl WireLayout {
  fn new(nodes: usize, extras: usize, pool_bytes: usize) -> Result<Self, WireError> {
    let count = |value, field| u32::try_from(value).map_err(|_| WireError::SizeOverflow { field });
    Ok(Self {
      nodes: count(nodes, "node count")?,
      extras: count(extras, "extras count")?,
      pool_bytes: count(pool_bytes, "pool byte count")?,
      byte_len: wire_byte_len(nodes, extras, pool_bytes)?,
    })
  }
}

fn wire_byte_len(nodes: usize, extras: usize, pool_bytes: usize) -> Result<usize, WireError> {
  nodes
    .checked_mul(RECORD_SIZE)
    .and_then(|records| {
      extras
        .checked_mul(4)
        .and_then(|ids| records.checked_add(ids))
    })
    .and_then(|body| body.checked_add(pool_bytes))
    .and_then(|body| HEADER_SIZE.checked_add(body))
    .ok_or(WireError::SizeOverflow {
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

fn word(dst: &mut Vec<u8>, n: u32) {
  dst.extend_from_slice(&n.to_le_bytes());
}
/// payload 的字数上限。
const PAYLOAD_WORDS: usize = 6;

/// 一种字段在 wire payload 中的写法。节点清单（[`crate::nodes`]）里的字段类型都要实现它。
pub(crate) trait WireField: Copy {
  /// 占用的 payload 字数。
  const WORDS: usize;
  /// 供测试生成 README 与 JavaScript 布局表。
  #[cfg(test)]
  const KIND: schema::FieldKind;
  /// 从 `payload[at]` 起写入 `WORDS` 个字。
  fn encode(self, payload: &mut [u32; PAYLOAD_WORDS], at: usize);
}

impl WireField for NodeId {
  const WORDS: usize = 1;
  #[cfg(test)]
  const KIND: schema::FieldKind = schema::FieldKind::Node;
  #[inline]
  fn encode(self, payload: &mut [u32; PAYLOAD_WORDS], at: usize) {
    payload[at] = self.index();
  }
}

/// 缺省的子节点写作 [`NO_NODE`]。
impl WireField for Option<NodeId> {
  const WORDS: usize = 1;
  #[cfg(test)]
  const KIND: schema::FieldKind = schema::FieldKind::OptionalNode;
  #[inline]
  fn encode(self, payload: &mut [u32; PAYLOAD_WORDS], at: usize) {
    payload[at] = self.map_or(NO_NODE, NodeId::index);
  }
}

/// `[start, count]`，指向 extras 中的一段。
impl WireField for NodeRange {
  const WORDS: usize = 2;
  #[cfg(test)]
  const KIND: schema::FieldKind = schema::FieldKind::List;
  #[inline]
  fn encode(self, payload: &mut [u32; PAYLOAD_WORDS], at: usize) {
    payload[at] = self.start;
    payload[at + 1] = self.len;
  }
}

/// `[origin, start, byte_length]`：origin 为 0 时引用源码，为 1 时引用字符串池。
impl WireField for TextRef {
  const WORDS: usize = 3;
  #[cfg(test)]
  const KIND: schema::FieldKind = schema::FieldKind::Text;
  #[inline]
  fn encode(self, payload: &mut [u32; PAYLOAD_WORDS], at: usize) {
    let (origin, start, len) = match self {
      Self::Source(span) => (0, span.start, span.end - span.start),
      Self::Pool { start, len } => (1, start, len),
    };
    payload[at] = origin;
    payload[at + 1] = start;
    payload[at + 2] = len;
  }
}

/// `f64` 的位模式拆成两个字，低 32 位在前，高 32 位在后。
impl WireField for f64 {
  const WORDS: usize = 2;
  #[cfg(test)]
  const KIND: schema::FieldKind = schema::FieldKind::F64;
  #[inline]
  #[expect(
    clippy::cast_possible_truncation,
    reason = "each cast keeps one 32-bit half of the f64 bits on purpose"
  )]
  fn encode(self, payload: &mut [u32; PAYLOAD_WORDS], at: usize) {
    let bits = self.to_bits();
    payload[at] = bits as u32;
    payload[at + 1] = (bits >> 32) as u32;
  }
}

impl WireField for bool {
  const WORDS: usize = 1;
  #[cfg(test)]
  const KIND: schema::FieldKind = schema::FieldKind::Bool;
  #[inline]
  fn encode(self, payload: &mut [u32; PAYLOAD_WORDS], at: usize) {
    payload[at] = u32::from(self);
  }
}

/// 位标志写入一个字的位掩码。
impl WireField for FunctionFlags {
  const WORDS: usize = 1;
  #[cfg(test)]
  const KIND: schema::FieldKind = schema::FieldKind::Flags {
    name: "FunctionFlags",
    bits: FunctionFlags::WIRE_BITS,
  };
  #[inline]
  fn encode(self, payload: &mut [u32; PAYLOAD_WORDS], at: usize) {
    payload[at] = self.wire_bits();
  }
}

/// `ast.rs` 里用 `wire_enum!` 声明的枚举：写入一个字的 `wire_code()`。
macro_rules! enum_wire_fields {
  ($($name:ident),* $(,)?) => {
    $(
      impl WireField for $name {
        const WORDS: usize = 1;
        #[cfg(test)]
        const KIND: schema::FieldKind = schema::FieldKind::Enum {
          name: stringify!($name),
          codes: $name::WIRE_CODES,
        };
        #[inline]
        fn encode(self, payload: &mut [u32; PAYLOAD_WORDS], at: usize) {
          payload[at] = self.wire_code();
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
  PropertyKind,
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

    /// 一个节点的 tag 和 payload。未使用的 payload 字保持为 0。
    #[inline]
    fn encode_node(data: NodeData) -> (WireTag, [u32; PAYLOAD_WORDS]) {
      #[allow(unused_mut)]
      let mut payload = [0u32; PAYLOAD_WORDS];
      // 不写 `_ =>`：清单里的每种节点都由这里生成一个分支
      let tag = match data {
        $(
          NodeData::$name $({ $($field),* })? => {
            $(
              let mut at = 0;
              $(
                WireField::encode($field, &mut payload, at);
                at += <$ty as WireField>::WORDS;
              )*
              let _ = at;
            )?
            WireTag::$name
          }
        )*
      };
      (tag, payload)
    }
  };
}

crate::nodes::for_each_node!(define_encoder);

impl<'src, 'arena> Ast<'src, 'arena> {
  /// Encodes the AST in the explicit little-endian wire format.
  ///
  /// # Errors
  ///
  /// Returns [`WireError`] if a count or the output length exceeds its size
  /// limit, or reserving the output buffer fails. This method relies on the
  /// AST invariants established by [`crate::parse`]; it is not a general AST
  /// validator.
  pub fn to_wire_bytes(&self) -> Result<Vec<u8>, WireError> {
    let layout = WireLayout::new(self.node_count(), self.extras().len(), self.pool().len())?;
    let mut out = allocate_output(layout.byte_len)?;
    out.extend_from_slice(&MAGIC);
    word(&mut out, VERSION);
    word(&mut out, layout.nodes);
    word(&mut out, layout.extras);
    word(&mut out, layout.pool_bytes);
    word(&mut out, self.root().index());
    for (&data, &span) in self.node_data().iter().zip(self.node_spans()) {
      let (tag, fields) = encode_node(data);

      // 先在栈上拼好整条定长记录，再一次追加，每条记录只检查一次容量。
      let [f0, f1, f2, f3, f4, f5] = fields;
      let words = [tag as u32, span.start, span.end, f0, f1, f2, f3, f4, f5];
      let mut record = [0u8; RECORD_SIZE];
      for (bytes, word) in record.as_chunks_mut::<4>().0.iter_mut().zip(words) {
        *bytes = word.to_le_bytes();
      }
      out.extend_from_slice(&record);
    }
    for &node in self.extras() {
      word(&mut out, node.index());
    }
    out.extend_from_slice(self.pool());
    Ok(out)
  }
}
