//! Explicit little-endian wire protocol. Not a Rust ABI dump.
//!
//! Header: `MAGIC`, version(u32 = `VERSION`), nodes(u32), extras(u32), pool_bytes(u32), root(u32).
//! Then fixed 36-byte records: tag(u32), start(u32), end(u32), payload[6](u32).
//! Then extras as u32 IDs, followed by UTF-8 string pool bytes.
//! The original source is supplied separately to the decoder; source references use byte offsets.
//! Unused payload words are zero.
//!
//! `WireTag` is the single source of tag numbers. The README's "Wire format" section lists every
//! tag with its payload, and `js/read.mjs` decodes the same table; the wire tests check both.
mod wire_tag;

#[cfg(test)]
mod tests;

pub(crate) use self::wire_tag::WireTag;
use crate::ast::{
  AssignmentOp, Ast, BinaryOp, KeywordTypeKind, NodeData, TextRef, UnaryOp, UpdateOp, VariableKind,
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
// 运算符和种类在 payload 中的编码，与 README 的 wire 表和 js/read.mjs 一致。
// 编码从 1 开始，0 保留给未使用的 payload 字。
impl BinaryOp {
  const fn wire_code(self) -> u32 {
    match self {
      Self::Add => 1,
      Self::Multiply => 2,
      Self::Divide => 3,
      Self::Exponentiate => 4,
      Self::Subtract => 5,
      Self::Remainder => 6,
      Self::Equal => 7,
      Self::NotEqual => 8,
      Self::StrictEqual => 9,
      Self::StrictNotEqual => 10,
      Self::BitwiseAnd => 11,
      Self::BitwiseXor => 12,
      Self::BitwiseOr => 13,
      Self::LogicalAnd => 14,
      Self::LogicalOr => 15,
      Self::NullishCoalesce => 16,
      Self::In => 17,
      Self::Instanceof => 18,
      Self::LessThan => 19,
      Self::GreaterThan => 20,
      Self::LessThanEqual => 21,
      Self::GreaterThanEqual => 22,
      Self::LeftShift => 23,
      Self::SignedRightShift => 24,
      Self::UnsignedRightShift => 25,
    }
  }
}

impl AssignmentOp {
  const fn wire_code(self) -> u32 {
    match self {
      Self::Assign => 1,
      Self::Add => 2,
      Self::Subtract => 3,
      Self::Multiply => 4,
      Self::Divide => 5,
      Self::Remainder => 6,
      Self::Exponentiate => 7,
      Self::BitwiseAnd => 8,
      Self::BitwiseOr => 9,
      Self::BitwiseXor => 10,
      Self::LogicalAnd => 11,
      Self::LogicalOr => 12,
      Self::NullishCoalesce => 13,
      Self::LeftShift => 14,
      Self::SignedRightShift => 15,
      Self::UnsignedRightShift => 16,
    }
  }
}

impl UnaryOp {
  const fn wire_code(self) -> u32 {
    match self {
      Self::Plus => 1,
      Self::Minus => 2,
      Self::LogicalNot => 3,
      Self::BitwiseNot => 4,
      Self::Typeof => 5,
      Self::Void => 6,
      Self::Delete => 7,
    }
  }
}

impl UpdateOp {
  const fn wire_code(self) -> u32 {
    match self {
      Self::PrefixIncrement => 1,
      Self::PostfixIncrement => 2,
      Self::PrefixDecrement => 3,
      Self::PostfixDecrement => 4,
    }
  }
}

impl KeywordTypeKind {
  const fn wire_code(self) -> u32 {
    match self {
      Self::String => 1,
      Self::Number => 2,
      Self::Boolean => 3,
    }
  }
}

impl VariableKind {
  const fn wire_code(self) -> u32 {
    match self {
      Self::Var => 1,
      Self::Let => 2,
      Self::Const => 3,
    }
  }
}

/// 把 `f64` 的位模式拆成两个字，低 32 位在前，高 32 位在后。
#[expect(
  clippy::cast_possible_truncation,
  reason = "each cast keeps one 32-bit half of the f64 bits on purpose"
)]
fn split_f64(value: f64) -> [u32; 2] {
  let bits = value.to_bits();
  [bits as u32, (bits >> 32) as u32]
}
fn text_fields(reference: TextRef, payload: &mut [u32; 6]) {
  match reference {
    TextRef::Source(span) => {
      payload[0] = 0;
      payload[1] = span.start;
      payload[2] = span.end - span.start;
    }
    TextRef::Pool { start, len } => {
      payload[0] = 1;
      payload[1] = start;
      payload[2] = len;
    }
  }
}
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
      let mut fields = [0u32; 6];

      // Keep node and operator matches exhaustive: additions must deliberately
      // receive an encoding.
      let tag = match data {
        NodeData::Program { statements } => {
          fields[0] = statements.start;
          fields[1] = statements.len;
          WireTag::Program
        }
        NodeData::FunctionDeclaration {
          name,
          parameters,
          body,
        } => {
          fields[0] = name.index();
          fields[1] = parameters.start;
          fields[2] = parameters.len;
          fields[3] = body.start;
          fields[4] = body.len;
          WireTag::FunctionDeclaration
        }
        NodeData::Identifier { text } => {
          text_fields(text, &mut fields);
          WireTag::Identifier
        }
        NodeData::InterfaceDeclaration { name, members } => {
          fields[0] = name.index();
          fields[1] = members.start;
          fields[2] = members.len;
          WireTag::InterfaceDeclaration
        }
        NodeData::PropertySignature { name, ty } => {
          fields[0] = name.index();
          fields[1] = ty.index();
          WireTag::PropertySignature
        }
        NodeData::KeywordType { kind } => {
          fields[0] = kind.wire_code();
          WireTag::KeywordType
        }
        NodeData::StringLiteral { text } => {
          text_fields(text, &mut fields);
          WireTag::StringLiteral
        }
        NodeData::NumberLiteral { value } => {
          [fields[0], fields[1]] = split_f64(value);
          WireTag::NumberLiteral
        }
        NodeData::NullLiteral => WireTag::NullLiteral,
        NodeData::BooleanLiteral { value } => {
          fields[0] = value as u32;
          WireTag::BooleanLiteral
        }
        NodeData::VariableDeclaration { kind, declarations } => {
          fields[0] = kind.wire_code();
          fields[1] = declarations.start;
          fields[2] = declarations.len;
          WireTag::VariableDeclaration
        }
        NodeData::VariableDeclarator {
          binding,
          initializer,
        } => {
          fields[0] = binding.index();
          fields[1] = initializer.map_or(NO_NODE, |id| id.index());
          WireTag::VariableDeclarator
        }
        NodeData::BinaryExpression {
          operator,
          left,
          right,
        } => {
          fields[0] = left.index();
          fields[1] = right.index();
          fields[2] = operator.wire_code();
          WireTag::BinaryExpression
        }
        NodeData::ParenthesizedExpression { expression } => {
          fields[0] = expression.index();
          WireTag::ParenthesizedExpression
        }
        NodeData::UnaryExpression { operator, argument } => {
          fields[0] = argument.index();
          fields[1] = operator.wire_code();
          WireTag::UnaryExpression
        }
        NodeData::UpdateExpression { operator, argument } => {
          fields[0] = argument.index();
          fields[1] = operator.wire_code();
          WireTag::UpdateExpression
        }
        NodeData::ReturnStatement { argument } => {
          fields[0] = argument.map_or(NO_NODE, |id| id.index());
          WireTag::ReturnStatement
        }
        NodeData::StaticMemberExpression { object, property } => {
          fields[0] = object.index();
          fields[1] = property.index();
          WireTag::StaticMemberExpression
        }
        NodeData::ComputedMemberExpression { object, property } => {
          fields[0] = object.index();
          fields[1] = property.index();
          WireTag::ComputedMemberExpression
        }
        NodeData::CallExpression { callee, arguments } => {
          fields[0] = callee.index();
          fields[1] = arguments.start;
          fields[2] = arguments.len;
          WireTag::CallExpression
        }
        NodeData::ExpressionStatement { expression } => {
          fields[0] = expression.index();
          WireTag::ExpressionStatement
        }
        NodeData::EmptyStatement => WireTag::EmptyStatement,
        NodeData::BlockStatement { body } => {
          fields[0] = body.start;
          fields[1] = body.len;
          WireTag::BlockStatement
        }
        NodeData::AssignmentExpression {
          operator,
          left,
          right,
        } => {
          fields[0] = left.index();
          fields[1] = right.index();
          fields[2] = operator.wire_code();
          WireTag::AssignmentExpression
        }
        NodeData::ConditionalExpression {
          test,
          consequent,
          alternate,
        } => {
          fields[0] = test.index();
          fields[1] = consequent.index();
          fields[2] = alternate.index();
          WireTag::ConditionalExpression
        }
        NodeData::SequenceExpression { expressions } => {
          fields[0] = expressions.start;
          fields[1] = expressions.len;
          WireTag::SequenceExpression
        }
        NodeData::IfStatement {
          test,
          consequent,
          alternate,
        } => {
          fields[0] = test.index();
          fields[1] = consequent.index();
          fields[2] = alternate.map_or(NO_NODE, |id| id.index());
          WireTag::IfStatement
        }
        NodeData::WhileStatement { test, body } => {
          fields[0] = test.index();
          fields[1] = body.index();
          WireTag::WhileStatement
        }
        NodeData::DoWhileStatement { body, test } => {
          fields[0] = body.index();
          fields[1] = test.index();
          WireTag::DoWhileStatement
        }
        NodeData::WithStatement { object, body } => {
          fields[0] = object.index();
          fields[1] = body.index();
          WireTag::WithStatement
        }
        NodeData::ThrowStatement { argument } => {
          fields[0] = argument.index();
          WireTag::ThrowStatement
        }
        NodeData::DebuggerStatement => WireTag::DebuggerStatement,
        NodeData::BreakStatement { label } => {
          fields[0] = label.map_or(NO_NODE, |id| id.index());
          WireTag::BreakStatement
        }
        NodeData::ContinueStatement { label } => {
          fields[0] = label.map_or(NO_NODE, |id| id.index());
          WireTag::ContinueStatement
        }
        NodeData::LabeledStatement { label, body } => {
          fields[0] = label.index();
          fields[1] = body.index();
          WireTag::LabeledStatement
        }
        NodeData::SwitchStatement {
          discriminant,
          cases,
        } => {
          fields[0] = discriminant.index();
          fields[1] = cases.start;
          fields[2] = cases.len;
          WireTag::SwitchStatement
        }
        NodeData::SwitchCase { test, consequent } => {
          fields[0] = test.map_or(NO_NODE, |id| id.index());
          fields[1] = consequent.start;
          fields[2] = consequent.len;
          WireTag::SwitchCase
        }
        NodeData::TryStatement {
          block,
          handler,
          finalizer,
        } => {
          fields[0] = block.index();
          fields[1] = handler.map_or(NO_NODE, |id| id.index());
          fields[2] = finalizer.map_or(NO_NODE, |id| id.index());
          WireTag::TryStatement
        }
        NodeData::CatchClause { param, body } => {
          fields[0] = param.map_or(NO_NODE, |id| id.index());
          fields[1] = body.index();
          WireTag::CatchClause
        }
        NodeData::ForStatement {
          init,
          test,
          update,
          body,
        } => {
          fields[0] = init.map_or(NO_NODE, |id| id.index());
          fields[1] = test.map_or(NO_NODE, |id| id.index());
          fields[2] = update.map_or(NO_NODE, |id| id.index());
          fields[3] = body.index();
          WireTag::ForStatement
        }
        NodeData::ForInStatement { left, right, body } => {
          fields[0] = left.index();
          fields[1] = right.index();
          fields[2] = body.index();
          WireTag::ForInStatement
        }
        NodeData::ForOfStatement { left, right, body } => {
          fields[0] = left.index();
          fields[1] = right.index();
          fields[2] = body.index();
          WireTag::ForOfStatement
        }
      };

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
