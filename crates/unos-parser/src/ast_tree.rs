//! 把扁平 AST 还原成嵌套结构的调试视图。
//!
//! 节点之间靠 `NodeId` 和 `NodeRange` 互相引用。格式化时沿这些编号递归，
//! 缩进交给标准库的 `debug_struct` / `debug_list` 处理。
//!
//! 解析器的嵌套上限只约束 `expression_bp` 的递归层数。左结合运算符由 Pratt 循环在
//! 同一层里逐个接上，长链会形成同样深的左子树，所以这里另行限制展开深度。

use std::fmt;

use crate::DEFAULT_TREE_DEPTH;
use crate::ast::{
  AssignmentOp, Ast, BinaryOp, BindingFlags, ClassElementFlags, ClassFlags, Cooked, CookedText,
  FunctionFlags, ImportPhase, KeywordTypeKind, MappedTypeModifier, MethodKind, ModuleKeyword,
  NodeData, NodeId, NodeRange, PropertyKind, RegExpFlags, Span, StringRef, StringValue, TextRef,
  TypeMemberFlags, TypeOperatorKind, TypeParameterFlags, UnaryOp, UpdateOp, VariableKind,
};

impl<'src, 'arena> Ast<'src, 'arena> {
  /// 从根节点开始的树形调试视图：`{:?}` 输出单行，`{:#?}` 输出带缩进的多行。
  ///
  /// 每个节点附带源码字节范围 `span`，文本显示解码后的内容。
  /// 默认展开 [`DEFAULT_TREE_DEPTH`] 层，更深的子树显示为 `…`，很长的运算链也不会耗尽调用栈；
  /// 用 [`NodeTree::max_depth`] 调整层数。
  /// 只用于调试和测试信息，不承诺稳定的输出格式。
  pub fn tree(&self) -> NodeTree<'_, 'src, 'arena> {
    NodeTree {
      ast: self,
      id: self.root(),
      remaining_depth: DEFAULT_TREE_DEPTH,
    }
  }
}

/// 一个节点及其全部后代的调试视图，由 [`Ast::tree`] 创建。
pub struct NodeTree<'a, 'src, 'arena> {
  ast: &'a Ast<'src, 'arena>,
  id: NodeId,
  /// 从该节点算起还能展开的层数；为 0 时整棵子树打印为 `…`
  remaining_depth: u32,
}

impl NodeTree<'_, '_, '_> {
  /// 设置最多展开的节点层数，默认 [`DEFAULT_TREE_DEPTH`]。
  ///
  /// 根节点在第 0 层，从第 `max_depth` 层起的每棵子树都打印为一个 `…`，设为 0 时只输出 `…`。
  /// 格式化每深入一层都会多占一段栈；默认值使 debug 构建在 2 MiB 线程栈上也有余量，
  /// 调高时须由调用方保证线程栈足够大。
  ///
  /// ```
  /// use bumpalo::Bump;
  /// use unos_parser::parse;
  ///
  /// let arena = Bump::new();
  /// let ast = parse("var x = 1 + 2;", &arena)?;
  /// assert_eq!(
  ///   format!("{:?}", ast.tree().max_depth(1)),
  ///   "Program { span: 0..14, statements: […] }"
  /// );
  /// # Ok::<(), Box<dyn std::error::Error>>(())
  /// ```
  #[must_use]
  pub fn max_depth(mut self, max_depth: u32) -> Self {
    self.remaining_depth = max_depth;
    self
  }
}

/// `extras` 中一段连续子节点的调试视图。
struct NodeListTree<'a, 'src, 'arena> {
  ast: &'a Ast<'src, 'arena>,
  range: NodeRange,
  /// 列表中各子节点还能展开的层数
  remaining_depth: u32,
}

/// 一种字段在调试视图里的样子。节点清单（[`crate::nodes`]）里的字段类型都要实现它。
trait TreeField {
  /// `remaining_depth` 是子节点还能展开的层数。
  fn view<'a, 'src, 'arena>(
    self,
    ast: &'a Ast<'src, 'arena>,
    remaining_depth: u32,
  ) -> impl fmt::Debug + 'a;
}

impl TreeField for NodeId {
  fn view<'a, 'src, 'arena>(
    self,
    ast: &'a Ast<'src, 'arena>,
    remaining_depth: u32,
  ) -> impl fmt::Debug + 'a {
    NodeTree {
      ast,
      id: self,
      remaining_depth,
    }
  }
}

impl TreeField for Option<NodeId> {
  fn view<'a, 'src, 'arena>(
    self,
    ast: &'a Ast<'src, 'arena>,
    remaining_depth: u32,
  ) -> impl fmt::Debug + 'a {
    self.map(|id| id.view(ast, remaining_depth))
  }
}

impl TreeField for NodeRange {
  fn view<'a, 'src, 'arena>(
    self,
    ast: &'a Ast<'src, 'arena>,
    remaining_depth: u32,
  ) -> impl fmt::Debug + 'a {
    NodeListTree {
      ast,
      range: self,
      remaining_depth,
    }
  }
}

/// 文本显示解码后的内容。
impl TreeField for TextRef {
  fn view<'a, 'src, 'arena>(
    self,
    ast: &'a Ast<'src, 'arena>,
    _remaining_depth: u32,
  ) -> impl fmt::Debug + 'a {
    ast.text(self)
  }
}

/// 字符串值按 Rust 字符串的写法显示，孤立代理项写成 `\u{d800}`。
impl TreeField for StringRef {
  fn view<'a, 'src, 'arena>(
    self,
    ast: &'a Ast<'src, 'arena>,
    _remaining_depth: u32,
  ) -> impl fmt::Debug + 'a {
    ast.string_value(self)
  }
}

/// 池中的 cooked 显示解码后的内容，两个哨兵显示为 `SameAsRaw`、`Absent`。
impl TreeField for CookedText {
  fn view<'a, 'src, 'arena>(
    self,
    ast: &'a Ast<'src, 'arena>,
    _remaining_depth: u32,
  ) -> impl fmt::Debug + 'a {
    match self.kind() {
      Cooked::SameAsRaw => CookedView::SameAsRaw,
      Cooked::Absent => CookedView::Absent,
      Cooked::Pool(text) => CookedView::Text(ast.string_value(text)),
    }
  }
}

#[derive(Debug)]
enum CookedView<'a> {
  SameAsRaw,
  Absent,
  #[allow(dead_code, reason = "只经 Debug 读取")]
  Text(StringValue<'a>),
}

/// 标量和枚举原样打印。
macro_rules! scalar_tree_fields {
  ($($ty:ty),* $(,)?) => {
    $(
      impl TreeField for $ty {
        fn view<'a, 'src, 'arena>(
          self,
          _ast: &'a Ast<'src, 'arena>,
          _remaining_depth: u32,
        ) -> impl fmt::Debug + 'a {
          self
        }
      }
    )*
  };
}

scalar_tree_fields!(
  f64,
  FunctionFlags,
  ClassElementFlags,
  ClassFlags,
  BindingFlags,
  TypeParameterFlags,
  TypeMemberFlags,
  RegExpFlags,
  bool,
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

/// 由 [`crate::nodes`] 的清单生成 `fmt_node`：先打印 `span`，再按声明顺序打印字段。
macro_rules! define_tree_fmt {
  (
    $(
      $(#[$meta:meta])*
      $name:ident = $tag:literal $({ $($field:ident : $ty:ty),* $(,)? })?
    ),* $(,)?
  ) => {
    fn fmt_node(
      f: &mut fmt::Formatter<'_>,
      ast: &Ast<'_, '_>,
      data: NodeData,
      span: std::ops::Range<u32>,
      remaining_depth: u32,
    ) -> fmt::Result {
      // 不写 `_ =>`：清单里的每种节点都由这里生成一个分支。每个分支的临时值放在各自函数的栈帧
      // 里：debug 构建不复用各分支的栈槽，全部写在 `fmt_node` 中时它的栈帧随节点种数增长，深层
      // 递归（见 `max_depth` 的测试）会溢出测试线程的栈。
      match data {
        $(
          NodeData::$name { .. } => {
            #[inline(never)]
            fn fmt_fields(
              f: &mut fmt::Formatter<'_>,
              ast: &Ast<'_, '_>,
              data: NodeData,
              span: std::ops::Range<u32>,
              remaining_depth: u32,
            ) -> fmt::Result {
              let NodeData::$name $({ $($field),* })? = data else {
                unreachable!("dispatched on the node kind")
              };
              let _ = (ast, remaining_depth);
              let mut out = f.debug_struct(stringify!($name));
              out
                .field("span", &span)
                $($(.field(stringify!($field), &TreeField::view($field, ast, remaining_depth)))*)?;
              signature_fields(&mut out, ast, data, remaining_depth);
              out.finish()
            }
            fmt_fields(f, ast, data, span, remaining_depth)
          }
        )*
      }
    }
  };
}

crate::nodes::for_each_node!(define_tree_fmt);

/// 函数节点与 class 的 TypeScript 签名部分（[`Ast::function_signature`]、[`Ast::class_signature`]）不是清单中的字段，存在时接在
/// 生成的字段之后打印；不存在时什么也不打印，JavaScript 的调试树因此不变。
fn signature_fields(
  out: &mut fmt::DebugStruct<'_, '_>,
  ast: &Ast<'_, '_>,
  data: NodeData,
  remaining_depth: u32,
) {
  if let NodeData::ClassDeclaration { body, flags, .. }
  | NodeData::ClassExpression { body, flags, .. } = data
  {
    let signature = ast.class_signature_before(body, flags);
    if let Some(id) = signature.type_parameters {
      out.field("type_parameters", &id.view(ast, remaining_depth));
    }
    if let Some(id) = signature.implements {
      out.field("implements", &id.view(ast, remaining_depth));
    }
    return;
  }
  let (NodeData::FunctionDeclaration {
    parameters, flags, ..
  }
  | NodeData::FunctionExpression {
    parameters, flags, ..
  }
  | NodeData::ArrowFunctionExpression {
    parameters, flags, ..
  }
  | NodeData::MethodSignature {
    parameters, flags, ..
  }
  | NodeData::CallSignature { parameters, flags }
  | NodeData::ConstructSignature { parameters, flags }
  | NodeData::FunctionType { parameters, flags }
  | NodeData::ConstructorType {
    parameters, flags, ..
  }) = data
  else {
    return;
  };
  let signature = ast.signature_before(parameters, flags);
  if let Some(id) = signature.type_parameters {
    out.field("type_parameters", &id.view(ast, remaining_depth));
  }
  if let Some(id) = signature.return_type {
    out.field("return_type", &id.view(ast, remaining_depth));
  }
}

impl fmt::Debug for NodeTree<'_, '_, '_> {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    // 递归只在这里停止：一个 `…` 代替整棵子树，更深的节点不再读取
    let Some(remaining_depth) = self.remaining_depth.checked_sub(1) else {
      return f.write_str("…");
    };
    let Span { start, end } = self.ast.span(self.id);
    // Range 的 Debug 输出 `4..11`，比 `Span { start: 4, end: 11 }` 紧凑
    fmt_node(
      f,
      self.ast,
      self.ast.data(self.id),
      start..end,
      remaining_depth,
    )
  }
}

impl fmt::Debug for NodeListTree<'_, '_, '_> {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    let (ast, remaining_depth) = (self.ast, self.remaining_depth);
    let children = ast.children(self.range).iter().map(|&id| NodeTree {
      ast,
      id,
      remaining_depth,
    });
    f.debug_list().entries(children).finish()
  }
}
