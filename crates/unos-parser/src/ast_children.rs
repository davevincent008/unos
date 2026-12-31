//! 由节点清单生成的直接子节点遍历与改写。
//!
//! 语义遍历（`semantic/walk.rs`）只为带作用域或名称角色的节点手写分支，其余节点经
//! [`NodeData::children_rev`] 按字段声明顺序的逆序取得子节点，新增节点不必再手写字段遍历。公开的遍历
//! （[`crate::traverse`]）也是如此，只为字段给不出源码顺序的节点手写分支。修改语法树时用
//! [`NodeData::replace_child`] 与 [`NodeData::replace_range`] 改写父节点中的一个字段。

use crate::ast::{
  AssignmentOp, BinaryOp, BindingFlags, ClassElementFlags, ClassFlags, CookedText, FunctionFlags,
  ImportPhase, KeywordTypeKind, MappedTypeModifier, MethodKind, ModuleKeyword, NodeData, NodeId,
  NodeRange, PropertyKind, RegExpFlags, StringRef, TextRef, TypeMemberFlags, TypeOperatorKind,
  TypeParameterFlags, UnaryOp, UpdateOp, VariableKind,
};

/// 接收节点直接子节点的一方，由 [`NodeData::children_rev`] 调用。
pub(crate) trait ChildSink {
  fn node(&mut self, id: NodeId);
  /// `extras` 中一段连续子节点，可能为空。
  fn list(&mut self, range: NodeRange);
}

/// [`NodeData::replace_child`] 的结果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Replaced {
  Done,
  /// 字段不能省略，没有改动。
  Required,
  /// 没有字段是这个子节点。
  Absent,
}

/// 一种字段贡献的子节点。节点清单（[`crate::nodes`]）里的字段类型都要实现它。
trait ChildField: Sized {
  fn visit(self, sink: &mut impl ChildSink);
  /// 字段是 `old` 时换成 `new`，`None` 表示省略。
  fn replace(&mut self, _old: NodeId, _new: Option<NodeId>) -> Replaced {
    Replaced::Absent
  }
  /// 字段是列表 `old` 时换成 `new`，返回是否换了。
  fn replace_range(&mut self, _old: NodeRange, _new: NodeRange) -> bool {
    false
  }
}

impl ChildField for NodeId {
  #[inline]
  fn visit(self, sink: &mut impl ChildSink) {
    sink.node(self);
  }

  fn replace(&mut self, old: NodeId, new: Option<NodeId>) -> Replaced {
    if *self != old {
      return Replaced::Absent;
    }
    match new {
      Some(new) => {
        *self = new;
        Replaced::Done
      }
      None => Replaced::Required,
    }
  }
}

impl ChildField for Option<NodeId> {
  #[inline]
  fn visit(self, sink: &mut impl ChildSink) {
    if let Some(id) = self {
      sink.node(id);
    }
  }

  fn replace(&mut self, old: NodeId, new: Option<NodeId>) -> Replaced {
    if *self != Some(old) {
      return Replaced::Absent;
    }
    *self = new;
    Replaced::Done
  }
}

impl ChildField for NodeRange {
  #[inline]
  fn visit(self, sink: &mut impl ChildSink) {
    sink.list(self);
  }

  fn replace_range(&mut self, old: NodeRange, new: NodeRange) -> bool {
    let found = *self == old;
    if found {
      *self = new;
    }
    found
  }
}

/// 不引用节点的字段。
macro_rules! leaf_child_fields {
  ($($ty:ty),* $(,)?) => {
    $(
      impl ChildField for $ty {
        #[inline]
        fn visit(self, _sink: &mut impl ChildSink) {}
      }
    )*
  };
}

leaf_child_fields!(
  TextRef,
  StringRef,
  CookedText,
  f64,
  bool,
  FunctionFlags,
  ClassElementFlags,
  ClassFlags,
  BindingFlags,
  TypeParameterFlags,
  TypeMemberFlags,
  RegExpFlags,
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

/// 逆序展开字段：`visit_rev!(sink; a, b, c)` 依次访问 `c`、`b`、`a`。
macro_rules! visit_rev {
  ($sink:ident;) => {};
  ($sink:ident; $first:ident $(, $rest:ident)*) => {
    visit_rev!($sink; $($rest),*);
    ChildField::visit($first, $sink);
  };
}

/// 由 [`crate::nodes`] 的清单生成 [`NodeData::children_rev`]、[`NodeData::replace_child`] 与
/// [`NodeData::replace_range`]。
macro_rules! define_children {
  (
    $(
      $(#[$meta:meta])*
      $name:ident = $tag:literal $({ $($field:ident : $ty:ty),* $(,)? })?
    ),* $(,)?
  ) => {
    impl NodeData {
      /// 按字段声明顺序（与 wire payload、调试树相同）的逆序把直接子节点交给 `sink`：`NodeId`
      /// 字段、有值的 `Option<NodeId>` 字段各调用一次 [`ChildSink::node`]，`NodeRange` 字段调用
      /// 一次 [`ChildSink::list`]。逆序便于压入工作栈后按源码顺序出栈。
      ///
      /// 函数节点的 TypeScript 签名部分不是清单中的字段，不经这里给出，取用
      /// [`Ast::function_signature`](crate::ast::Ast::function_signature)；语义遍历为函数手写
      /// 分支，不调用这里。
      #[inline]
      pub(crate) fn children_rev(self, sink: &mut impl ChildSink) {
        match self {
          $(
            NodeData::$name $({ $($field),* })? => {
              $(visit_rev!(sink; $($field),*);)?
            }
          )*
        }
      }

      /// 把首个是 `old` 的 `NodeId` 字段换成 `new`，`None` 表示省略。不查找 `NodeRange` 中的各项，也
      /// 不查找签名节点。
      pub(crate) fn replace_child(&mut self, old: NodeId, new: Option<NodeId>) -> Replaced {
        match self {
          $(
            NodeData::$name $({ $($field),* })? => {
              $($(
                let replaced = ChildField::replace($field, old, new);
                if replaced != Replaced::Absent {
                  return replaced;
                }
              )*)?
            }
          )*
        }
        Replaced::Absent
      }

      /// 把等于 `old` 的 `NodeRange` 字段换成 `new`，返回是否找到。`old` 不能为空：两个空列表可以
      /// 相等。
      pub(crate) fn replace_range(&mut self, old: NodeRange, new: NodeRange) -> bool {
        debug_assert_ne!(old.len, 0, "空列表不能区分是哪个字段");
        match self {
          $(
            NodeData::$name $({ $($field),* })? => {
              false $($(|| ChildField::replace_range($field, old, new))*)?
            }
          )*
        }
      }
    }
  };
}

crate::nodes::for_each_node!(define_children);
