//! 由节点清单生成的直接子节点遍历。
//!
//! 语义遍历（`semantic/walk.rs`）只为带作用域或名称角色的节点手写分支，其余节点经
//! [`NodeData::children_rev`] 按字段声明顺序的逆序取得子节点，新增节点不必再手写字段遍历。公开的遍历
//! （[`crate::traverse`]）也是如此，只为字段给不出源码顺序的节点手写分支。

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

/// 一种字段贡献的子节点。节点清单（[`crate::nodes`]）里的字段类型都要实现它。
trait ChildField {
  fn visit(self, sink: &mut impl ChildSink);
}

impl ChildField for NodeId {
  #[inline]
  fn visit(self, sink: &mut impl ChildSink) {
    sink.node(self);
  }
}

impl ChildField for Option<NodeId> {
  #[inline]
  fn visit(self, sink: &mut impl ChildSink) {
    if let Some(id) = self {
      sink.node(id);
    }
  }
}

impl ChildField for NodeRange {
  #[inline]
  fn visit(self, sink: &mut impl ChildSink) {
    sink.list(self);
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

/// 由 [`crate::nodes`] 的清单生成 [`NodeData::children_rev`]。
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
    }
  };
}

crate::nodes::for_each_node!(define_children);
