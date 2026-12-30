//! 按源码顺序遍历语法树。
//!
//! [`traverse`] 从给定的节点开始深度优先访问，进入与离开每个节点时调用 [`Visitor`] 的方法。
//! [`traverse_mut`] 的顺序相同，回调（[`VisitorMut`]）还可以修改语法树。
//!
//! ```
//! use bumpalo::Bump;
//! use unos_parser::ast::{NodeData, NodeId};
//! use unos_parser::parse;
//! use unos_parser::traverse::{Action, Context, Visitor, traverse};
//!
//! /// 收集不在嵌套函数中的 `return`。
//! #[derive(Default)]
//! struct Returns(Vec<NodeId>);
//!
//! impl Visitor for Returns {
//!   fn enter(&mut self, id: NodeId, data: NodeData, ctx: &Context<'_, '_, '_>) -> Action {
//!     match data {
//!       NodeData::FunctionExpression { .. } if ctx.parent().is_some() => return Action::Skip,
//!       NodeData::ReturnStatement { .. } => self.0.push(id),
//!       _ => {}
//!     }
//!     Action::Proceed
//!   }
//! }
//!
//! let arena = Bump::new();
//! let ast = parse("function f() { g(function () { return 1; }); return 2; }", &arena)?;
//! let mut returns = Returns::default();
//! traverse(&ast, ast.root(), &mut returns);
//! let [only] = returns.0[..] else { panic!("one return belongs to f") };
//! assert_eq!(ast.source_text(ast.span(only)), "return 2;");
//! # Ok::<(), unos_parser::ParseError>(())
//! ```
//!
//! # 访问的节点
//!
//! 访问的是 [`Ast`] 的节点，不是 ESTree 的节点，形状见 [`NodeData`]。例如带类型注解的绑定外面有一层
//! [`AnnotatedBinding`](NodeData::AnnotatedBinding)，函数的类型参数与返回类型虽然不是
//! [`NodeData`] 的字段，也按它们在源码中的位置访问。
//!
//! 每个节点恰好访问一次。省略了一半的写法由两个字段共用同一个节点，这时只经后一个字段访问：
//!
//! | 源码 | 共用的节点 | 父节点 |
//! |---|---|---|
//! | `{ a }` | `key` 与 `value` | `Property` |
//! | `{ a = 1 }` | `key` 与默认值的 `left` | `AssignmentPattern` |
//! | `import { a } from 'm'` | `imported` 与 `local` | `ImportSpecifier` |
//! | `export { a }` | `local` 与 `exported` | `ExportSpecifier` |

mod edit;

pub use self::edit::{ContextMut, EditError, VisitorMut, traverse_mut};

use crate::ast::{Ast, FunctionFlags, NodeData, NodeId, NodeRange, PropertyKind};
use crate::ast_children::ChildSink;

/// 进入一个节点之后怎样继续，由 [`Visitor::enter`] 返回。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
  /// 访问子节点。
  Proceed,
  /// 不访问子节点，直接离开这个节点。
  Skip,
  /// 结束遍历。这个节点与它的全部祖先仍会依次离开。
  Stop,
}

/// 遍历时的回调。两个方法都有默认实现，只写需要的即可。
///
/// 每次 [`enter`](Self::enter) 都有一次对应的 [`exit`](Self::exit)，不论返回哪种 [`Action`]。
pub trait Visitor {
  /// 进入节点 `id`，在它的子节点之前。
  fn enter(&mut self, _id: NodeId, _data: NodeData, _ctx: &Context<'_, '_, '_>) -> Action {
    Action::Proceed
  }

  /// 离开节点 `id`，在它的子节点之后。
  fn exit(&mut self, _id: NodeId, _data: NodeData, _ctx: &Context<'_, '_, '_>) {}
}

/// 正在访问的语法树，以及从起点到当前节点的路径。
#[derive(Debug)]
pub struct Context<'tree, 'src, 'arena> {
  ast: &'tree Ast<'src, 'arena>,
  path: Vec<Frame>,
}

/// 已进入、尚未离开的节点。
#[derive(Clone, Copy, Debug)]
struct Frame {
  id: NodeId,
  /// 进入时工作栈的长度。子节点都在它之上，回落到这个长度时子树已访问完。
  todo: usize,
}

impl<'tree, 'src, 'arena> Context<'tree, 'src, 'arena> {
  /// 正在访问的语法树。
  #[inline]
  #[must_use]
  pub fn ast(&self) -> &'tree Ast<'src, 'arena> {
    self.ast
  }

  /// 当前节点的父节点；当前节点是起点时为 `None`。
  #[inline]
  #[must_use]
  pub fn parent(&self) -> Option<NodeId> {
    self.ancestor(1)
  }

  /// 往上第 `n` 层的节点，0 是当前节点；超出起点时为 `None`。
  #[inline]
  #[must_use]
  pub fn ancestor(&self, n: usize) -> Option<NodeId> {
    self.ancestors().nth(n)
  }

  /// 从当前节点（含）往上直到起点。
  #[inline]
  pub fn ancestors(&self) -> impl DoubleEndedIterator<Item = NodeId> + ExactSizeIterator + '_ {
    self.path.iter().rev().map(|frame| frame.id)
  }

  /// 当前节点的深度，起点是 1。
  #[inline]
  #[must_use]
  pub fn depth(&self) -> usize {
    self.path.len()
  }
}

/// 工作栈中的一项，由 [`Push`] 压入。
trait Pending {
  /// 字段中的节点，或签名节点。
  fn node(id: NodeId) -> Self;
  /// 模板的一个部分 `id`，存放在 extras 的 `index` 处。它在列表中，但要与另一个列表交替访问。
  fn part(id: NodeId, index: u32) -> Self;
  /// 非空的列表。
  fn list(range: NodeRange) -> Self;
  /// 其中首个要访问的节点。
  #[cfg(debug_assertions)]
  fn first(&self, ast: &Ast<'_, '_>) -> NodeId;
}

/// [`traverse`] 的工作栈中的一项。
enum Event {
  Node(NodeId),
  /// 非空的列表。
  List(NodeRange),
}

const _: () = assert!(size_of::<Event>() == 12);

impl Pending for Event {
  #[inline(always)]
  fn node(id: NodeId) -> Self {
    Self::Node(id)
  }

  #[inline(always)]
  fn part(id: NodeId, _index: u32) -> Self {
    Self::Node(id)
  }

  #[inline(always)]
  fn list(range: NodeRange) -> Self {
    Self::List(range)
  }

  #[cfg(debug_assertions)]
  fn first(&self, ast: &Ast<'_, '_>) -> NodeId {
    match *self {
      Self::Node(id) => id,
      Self::List(range) => ast.child(range.start),
    }
  }
}

/// 从 `start` 开始按源码顺序深度优先遍历。遍历整棵树时，`start` 传 [`Ast::root`]。
///
/// 不递归，任意深的语法树都不会耗尽线程栈。
///
/// # Panics
///
/// `start` 不属于 `ast` 时 panic。
pub fn traverse(ast: &Ast<'_, '_>, start: NodeId, visitor: &mut impl Visitor) {
  let mut ctx = Context {
    ast,
    path: Vec::new(),
  };
  let mut todo = Vec::new();
  let mut id = start;
  loop {
    let data = ast.data(id);
    ctx.path.push(Frame {
      id,
      todo: todo.len(),
    });
    match visitor.enter(id, data, &ctx) {
      Action::Proceed => Push {
        ast,
        todo: &mut todo,
      }
      .children(data),
      Action::Skip => {}
      // 清空工作栈，下面就会依次离开路径上的全部节点。
      Action::Stop => todo.clear(),
    }
    while let Some(&Frame { id, todo: base }) = ctx.path.last()
      && todo.len() <= base
    {
      visitor.exit(id, ast.data(id), &ctx);
      ctx.path.pop();
    }
    let Some(next) = next(ast, &mut todo) else {
      return;
    };
    id = next;
  }
}

/// 取出下一个要访问的节点。
#[inline]
fn next(ast: &Ast<'_, '_>, todo: &mut Vec<Event>) -> Option<NodeId> {
  match todo.last_mut()? {
    Event::List(NodeRange { start, len }) if *len > 1 => {
      let id = ast.child(*start);
      *start += 1;
      *len -= 1;
      Some(id)
    }
    &mut Event::List(NodeRange { start, .. }) => {
      todo.pop();
      Some(ast.child(start))
    }
    &mut Event::Node(id) => {
      todo.pop();
      Some(id)
    }
  }
}

/// 把子节点压入工作栈。按源码顺序的逆序压入，出栈时就是源码顺序。
struct Push<'a, 'src, 'arena, E> {
  ast: &'a Ast<'src, 'arena>,
  todo: &'a mut Vec<E>,
}

impl<E: Pending> ChildSink for Push<'_, '_, '_, E> {
  #[inline(always)]
  fn node(&mut self, id: NodeId) {
    self.todo.push(E::node(id));
  }

  #[inline(always)]
  fn list(&mut self, range: NodeRange) {
    if range.len != 0 {
      self.todo.push(E::list(range));
    }
  }
}

impl<E: Pending> Push<'_, '_, '_, E> {
  /// 压入 `data` 的全部子节点。
  ///
  /// 多数节点的字段顺序就是源码顺序，由节点清单生成的 [`NodeData::children_rev`] 给出子节点。这里只写
  /// 例外：子节点不全在字段中、两个字段共用一个子节点，或字段顺序不是源码顺序。
  #[inline]
  fn children(&mut self, data: NodeData) {
    #[cfg(debug_assertions)]
    let first = self.todo.len();
    match data {
      NodeData::FunctionDeclaration {
        name,
        parameters,
        body,
        flags,
      }
      | NodeData::FunctionExpression {
        name,
        parameters,
        body,
        flags,
      } => {
        self.list(body);
        self.signature(parameters, flags);
        self.optional(name);
      }
      NodeData::ArrowFunctionExpression {
        parameters,
        body,
        flags,
      } => {
        self.node(body);
        self.signature(parameters, flags);
      }
      NodeData::MethodSignature {
        key,
        parameters,
        flags,
        ..
      } => {
        self.signature(parameters, flags);
        self.node(key);
      }
      NodeData::CallSignature { parameters, flags }
      | NodeData::ConstructSignature { parameters, flags }
      | NodeData::FunctionType { parameters, flags }
      | NodeData::ConstructorType {
        parameters, flags, ..
      } => self.signature(parameters, flags),
      NodeData::ClassDeclaration {
        decorators,
        name,
        super_class,
        body,
        flags,
      }
      | NodeData::ClassExpression {
        decorators,
        name,
        super_class,
        body,
        flags,
      } => {
        let signature = self.ast.class_signature_before(body, flags);
        self.list(body);
        self.optional(signature.implements);
        self.optional(super_class);
        self.optional(signature.type_parameters);
        self.optional(name);
        self.optional(decorators);
      }
      // `key` 就是 `value`，或者是 `value`（带默认值的模式）的 `left`。
      NodeData::Property {
        value,
        kind: PropertyKind::Shorthand,
        ..
      } => self.node(value),
      NodeData::ImportSpecifier {
        imported: first,
        local: second,
        ..
      }
      | NodeData::ExportSpecifier {
        local: first,
        exported: second,
        ..
      } => {
        self.node(second);
        if first != second {
          self.node(first);
        }
      }
      NodeData::TemplateLiteral {
        quasis,
        expressions: substitutions,
      }
      | NodeData::TemplateLiteralType {
        quasis,
        types: substitutions,
      } => self.template(quasis, substitutions),
      _ => data.children_rev(self),
    }
    // 改过的树中，新节点的 Span 不反映它的位置。
    #[cfg(debug_assertions)]
    if !self.ast.is_edited() {
      self.assert_source_order(data, first);
    }
  }

  #[inline]
  fn optional(&mut self, id: Option<NodeId>) {
    if let Some(id) = id {
      self.node(id);
    }
  }

  /// 类型参数、参数与返回类型。
  #[inline]
  fn signature(&mut self, parameters: NodeRange, flags: FunctionFlags) {
    let signature = self.ast.signature_before(parameters, flags);
    self.optional(signature.return_type);
    self.list(parameters);
    self.optional(signature.type_parameters);
  }

  /// `quasis` 比 `substitutions` 多一个，两者交替：`quasis[0] substitutions[0] quasis[1] …`。
  fn template(&mut self, quasis: NodeRange, substitutions: NodeRange) {
    let ast = self.ast;
    let [head, tail @ ..] = ast.children(quasis) else {
      unreachable!("a template has at least one quasi")
    };
    let pairs = tail.iter().zip(ast.children(substitutions));
    for (at, (&quasi, &substitution)) in (0..substitutions.len).zip(pairs).rev() {
      self.todo.push(E::part(quasi, quasis.start + 1 + at));
      self
        .todo
        .push(E::part(substitution, substitutions.start + at));
    }
    self.todo.push(E::part(*head, quasis.start));
  }

  /// 核对刚压入的 `todo[first..]`：起点应不增，否则出栈时不是源码顺序。
  #[cfg(debug_assertions)]
  fn assert_source_order(&self, data: NodeData, first: usize) {
    let start = |event: &E| self.ast.span(event.first(self.ast)).start;
    assert!(
      self.todo[first..]
        .windows(2)
        .all(|pair| start(&pair[0]) >= start(&pair[1])),
      "{data:?} 的子节点没有按源码顺序访问，须在 `Push::children` 中单独处理"
    );
  }
}
