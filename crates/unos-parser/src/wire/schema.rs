//! 由 [`crate::nodes`] 的清单生成的 wire 布局表，只在测试中使用：README wire 表的 payload 字名
//! 和 `js/read.mjs` 的生成段都由它渲染，测试据此核对两者。

use super::{WireField, WireTag};
use crate::ast::{
  AssignmentOp, BinaryOp, BindingFlags, ClassElementFlags, ClassFlags, CookedText, FunctionFlags,
  ImportPhase, KeywordTypeKind, MappedTypeModifier, MethodKind, ModuleKeyword, NodeId, NodeRange,
  PropertyKind, RegExpFlags, StringRef, TextRef, TypeMemberFlags, TypeOperatorKind,
  TypeParameterFlags, UnaryOp, UpdateOp, VariableKind,
};
use std::fmt::Write;

/// 字段在 payload 中的写法，与 `WireField` 的实现一一对应。
#[derive(Clone, Copy, Debug)]
pub(crate) enum FieldKind {
  /// 一个子节点编号。
  Node,
  /// 一个子节点编号，缺省时为 `0xFFFFFFFF`。
  OptionalNode,
  /// `[start, count]`，extras 中的一段子节点。
  List,
  /// `[origin, start, byte_length]`：origin 0 引用源码，1 引用池段中的 UTF-8 文本，3 引用池段中的
  /// WTF-8 文本（含孤立代理项，只出现在字符串值中）。
  Text,
  /// 同 `Text`，`origin` 为 2 时缺省。
  OptionalText,
  /// `f64` 的低、高 32 位。
  F64,
  /// `0` 或 `1`。
  Bool,
  /// 位掩码，各位的名称见 `bits`。
  Flags {
    name: &'static str,
    bits: &'static [(u32, &'static str)],
  },
  /// 一个 `wire_enum!` 枚举的编码。
  Enum {
    name: &'static str,
    codes: &'static [(u32, &'static str)],
  },
}

pub(crate) struct NodeLayout {
  pub(crate) tag: WireTag,
  pub(crate) fields: &'static [(&'static str, FieldKind)],
}

macro_rules! define_layout {
  (
    $(
      $(#[$meta:meta])*
      $name:ident = $tag:literal $({ $($field:ident : $ty:ty),* $(,)? })?
    ),* $(,)?
  ) => {
    /// 每种节点的字段布局，按清单顺序排列。
    pub(crate) const LAYOUT: &[NodeLayout] = &[
      $(
        NodeLayout {
          tag: WireTag::$name,
          fields: &[$($((stringify!($field), <$ty as WireField>::KIND)),*)?],
        },
      )*
    ];
  };
}

crate::nodes::for_each_node!(define_layout);

impl NodeLayout {
  /// README wire 表里的 payload 字名，例如 `[left_id, right_id, operator]`。
  pub(crate) fn readme_words(&self) -> String {
    let mut words = Vec::new();
    for &(name, kind) in self.fields {
      // `ty` 避开了 Rust 关键字，对外仍叫 `type`
      let name = if name == "ty" { "type" } else { name };
      match kind {
        FieldKind::Node | FieldKind::OptionalNode => words.push(format!("{name}_id")),
        FieldKind::List => {
          words.push(format!("{name}_start"));
          words.push(format!("{name}_count"));
        }
        FieldKind::Text => words.extend(["origin", "start", "byte_length"].map(String::from)),
        FieldKind::OptionalText => {
          words.extend(["origin", "start", "byte_length"].map(|word| format!("{name}_{word}")));
        }
        FieldKind::F64 => {
          words.push(format!("{name}_low"));
          words.push(format!("{name}_high"));
        }
        FieldKind::Bool | FieldKind::Flags { .. } | FieldKind::Enum { .. } => {
          words.push(name.to_owned());
        }
      }
    }
    format!("[{}]", words.join(", "))
  }
}

/// `js/read.mjs` 生成段的内容（不含首尾标记行）：枚举编码表 `ENUMS` 和按 tag 索引的布局表 `LAYOUT`。
pub(crate) fn javascript_tables() -> String {
  let mut out = String::new();

  // 每个枚举只输出一次，按首次出现的顺序
  let mut enums: Vec<(&str, &[(u32, &str)])> = Vec::new();
  let mut flags: Vec<(&str, &[(u32, &str)])> = Vec::new();
  for layout in LAYOUT {
    for &(_, kind) in layout.fields {
      if let FieldKind::Enum { name, codes } = kind
        && !enums.iter().any(|&(seen, _)| seen == name)
      {
        enums.push((name, codes));
      }
      if let FieldKind::Flags { name, bits } = kind
        && !flags.iter().any(|&(seen, _)| seen == name)
      {
        flags.push((name, bits));
      }
    }
  }
  out.push_str("// Display names by wire code for each operator or kind enum.\n");
  out.push_str("const ENUMS = Object.freeze({\n");
  for (name, codes) in enums {
    writeln!(out, "    {name}: Object.freeze({{").unwrap();
    for &(code, symbol) in codes {
      writeln!(out, "        {code}: {symbol:?},").unwrap();
    }
    out.push_str("    }),\n");
  }
  out.push_str("});\n");
  out.push_str("// Bit names by mask for each flags field kind.\n");
  out.push_str("const FLAGS = Object.freeze({\n");
  for (name, bits) in flags {
    writeln!(out, "    {name}: Object.freeze([").unwrap();
    for &(bit, symbol) in bits {
      writeln!(out, "        [{bit}, {symbol:?}],").unwrap();
    }
    out.push_str("    ]),\n");
  }
  out.push_str("});\n");

  out.push_str(concat!(
    "// LAYOUT[tag] = [name, ...fields]; each field is [name, kind] where kind is \"node\",\n",
    "// \"node?\" (0xFFFFFFFF when absent), \"list\" ([start, count] in extras), \"text\"\n",
    "// ([origin, start, byte_length]; origin 3 is WTF-8 pool text), \"text?\" (the same,\n",
    "// origin 2 when absent), \"f64\" (two words, low first), \"bool\", a FLAGS key\n",
    "// (one bit-mask word), or an ENUMS key.\n",
  ));
  out.push_str("const LAYOUT = Object.freeze({\n");
  for layout in LAYOUT {
    let fields: Vec<String> = layout
      .fields
      .iter()
      .map(|&(name, kind)| {
        let kind = match kind {
          FieldKind::Node => "node",
          FieldKind::OptionalNode => "node?",
          FieldKind::List => "list",
          FieldKind::Text => "text",
          FieldKind::OptionalText => "text?",
          FieldKind::F64 => "f64",
          FieldKind::Bool => "bool",
          FieldKind::Flags { name, .. } | FieldKind::Enum { name, .. } => name,
        };
        format!("[{name:?}, {kind:?}]")
      })
      .collect();
    let mut entry = format!("{:?}", layout.tag.name());
    for field in fields {
      entry.push_str(", ");
      entry.push_str(&field);
    }
    writeln!(out, "    {}: [{entry}],", layout.tag as u32).unwrap();
  }
  out.push_str("});\n");
  out
}
