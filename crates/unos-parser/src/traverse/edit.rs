//! 边遍历边修改语法树。

use super::{Action, Pending, Push};
use crate::ast::{Ast, NodeData, NodeId, NodeRange};
use crate::ast_children::Replaced;
use std::error::Error;
use std::fmt;

/// 遍历时可以修改语法树的回调。两个方法都有默认实现，只写需要的即可。
///
/// 每次 [`enter`](Self::enter) 都有一次对应的 [`exit`](Self::exit)，不论返回哪种 [`Action`]，也不论节点
/// 是否已被删除。当前节点被换掉之后，`exit` 收到的是新节点。
pub trait VisitorMut {
  /// 进入节点 `id`，在它的子节点之前。
  ///
  /// 返回 [`Action::Proceed`] 时，接着访问的是修改之后的子节点：换掉当前节点后访问新节点的子节点，但不
  /// 再为新节点调用 `enter`；删除当前节点后不访问它的子节点。
  fn enter(&mut self, _id: NodeId, _data: NodeData, _ctx: &mut ContextMut<'_, '_, '_>) -> Action {
    Action::Proceed
  }

  /// 离开节点 `id`，在它的子节点之后。
  fn exit(&mut self, _id: NodeId, _data: NodeData, _ctx: &mut ContextMut<'_, '_, '_>) {}
}

/// 不能在当前位置做这种修改，语法树没有变化。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum EditError {
  /// 当前节点是遍历的起点，它的位置在遍历的范围之外。
  Start,
  /// 当前节点不能省略，例如 `if` 语句的条件。
  Required,
  /// 当前节点不在列表中，前后不能插入节点。模板的各部分也不能单独增删。
  NotInList,
  /// 当前节点已被删除。
  Removed,
}

impl fmt::Display for EditError {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str(match self {
      Self::Start => "the start node of a traversal cannot be replaced or removed",
      Self::Required => "the node cannot be omitted from its parent",
      Self::NotInList => "the node is not in a list",
      Self::Removed => "the node has already been removed",
    })
  }
}

impl Error for EditError {}

/// 正在修改的语法树，以及从起点到当前节点的路径。
///
/// [`replace`](Self::replace)、[`remove`](Self::remove)、[`insert_before`](Self::insert_before) 与
/// [`insert_after`](Self::insert_after) 修改当前节点所在的位置，包括父节点的字段与列表。新节点用
/// [`ast_mut`](Self::ast_mut) 创建。
#[derive(Debug)]
pub struct ContextMut<'tree, 'src, 'arena> {
  ast: &'tree mut Ast<'src, 'arena>,
  path: Vec<Frame>,
  todo: Vec<Event>,
  /// 正在访问的、有增删的各个列表中已确定的内容，外层在下。见 [`List::edited`]。
  items: Vec<NodeId>,
  /// 路径上各节点之后要插入的节点，离开该节点时移入 [`Self::items`]。
  after: Vec<NodeId>,
}

/// 已进入、尚未离开的节点。
#[derive(Clone, Copy, Debug)]
struct Frame {
  /// 占据这个位置的节点。被换掉时改为新节点，被删除时不变。
  id: NodeId,
  place: Place,
  removed: bool,
  /// 进入时 [`ContextMut::todo`] 的长度。
  todo: usize,
  /// 进入时 [`ContextMut::after`] 的长度。
  after: usize,
}

/// 节点所在的位置。
#[derive(Clone, Copy, Debug)]
enum Place {
  Start,
  /// 父节点的字段，或签名节点。
  Field,
  /// extras 中模板的一个部分。
  Part(u32),
  /// extras 中列表的一项。它的 [`Event::List`] 留在工作栈中，紧挨在 [`Frame::todo`] 之下。
  Item(u32),
}

/// 工作栈中的一项。
#[derive(Debug)]
enum Event {
  Node(NodeId),
  Part(u32),
  /// 访问完全部各项才出栈。
  List(List),
}

#[derive(Debug)]
struct List {
  range: NodeRange,
  /// 已取出的项数。
  taken: u32,
  /// 有增删时，新内容在 [`ContextMut::items`] 中的起点。访问完整个列表后写回一次，逐项增删的总开销
  /// 因此与列表长度成正比。
  edited: Option<usize>,
}

impl Pending for Event {
  fn node(id: NodeId) -> Self {
    Self::Node(id)
  }

  fn part(_id: NodeId, index: u32) -> Self {
    Self::Part(index)
  }

  fn list(range: NodeRange) -> Self {
    Self::List(List {
      range,
      taken: 0,
      edited: None,
    })
  }

  #[cfg(debug_assertions)]
  fn first(&self, ast: &Ast<'_, '_>) -> NodeId {
    match *self {
      Self::Node(id) => id,
      Self::Part(index) => ast.child(index),
      Self::List(List { range, .. }) => ast.child(range.start),
    }
  }
}

impl<'src, 'arena> ContextMut<'_, 'src, 'arena> {
  /// 正在修改的语法树。
  #[inline]
  #[must_use]
  pub fn ast(&self) -> &Ast<'src, 'arena> {
    self.ast
  }

  /// 正在修改的语法树，用来新建节点。
  ///
  /// 也可以用 [`Ast::replace_data`] 改写任意节点。改写祖先时，正在访问的列表须保持不变：列表各项有增删
  /// 时，访问完后要写回祖先。
  #[inline]
  #[must_use]
  pub fn ast_mut(&mut self) -> &mut Ast<'src, 'arena> {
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

  /// 从当前节点（含）往上直到起点。被换掉的节点以新节点出现。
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

  /// 在当前节点的位置换上 `new`。当前节点本身不变，可以放进 `new` 中，即给它包一层：
  ///
  /// ```
  /// use bumpalo::Bump;
  /// use unos_parser::ast::{NodeData, NodeId, UnaryOp};
  /// use unos_parser::parse;
  /// use unos_parser::traverse::{ContextMut, VisitorMut, traverse_mut};
  ///
  /// /// `a` 改为 `!a`。
  /// struct Negate;
  ///
  /// impl VisitorMut for Negate {
  ///   fn exit(&mut self, id: NodeId, data: NodeData, ctx: &mut ContextMut<'_, '_, '_>) {
  ///     if let NodeData::Identifier { .. } = data {
  ///       let span = ctx.ast().span(id);
  ///       let negated = NodeData::UnaryExpression { argument: id, operator: UnaryOp::LogicalNot };
  ///       let negated = ctx.ast_mut().create_node(negated, span);
  ///       ctx.replace(negated).expect("the identifier is not the start node");
  ///     }
  ///   }
  /// }
  ///
  /// let arena = Bump::new();
  /// let mut ast = parse("a;", &arena)?;
  /// let root = ast.root();
  /// traverse_mut(&mut ast, root, &mut Negate);
  /// assert!(format!("{:?}", ast.tree()).contains("LogicalNot"));
  /// # Ok::<(), unos_parser::ParseError>(())
  /// ```
  ///
  /// 包一层要在 [`VisitorMut::exit`] 中做，或在 `enter` 中返回 [`Action::Skip`]；否则接着访问新节点的
  /// 子节点时又会遇到原来的节点，没有尽头。
  ///
  /// 省略写法中两个字段共用的节点，只换绑定一侧，对外的名称不变：把 `a` 换成 `b` 时，`{ a }` 成为
  /// `{ a: b }`，`import { a }` 成为 `import { a as b }`，`export { a }` 成为 `export { b as a }`。
  ///
  /// # Errors
  ///
  /// 当前节点是起点（[`EditError::Start`]）或已被删除（[`EditError::Removed`]）。
  ///
  /// # Panics
  ///
  /// `new` 不属于这棵树，或者父节点已被改写、不再含有当前节点时 panic。
  pub fn replace(&mut self, new: NodeId) -> Result<(), EditError> {
    self.ast.assert_contains(new);
    let frame = *self.frame();
    if frame.removed {
      return Err(EditError::Removed);
    }
    match frame.place {
      Place::Start => return Err(EditError::Start),
      Place::Field => self.replace_field(Some(new))?,
      Place::Part(at) | Place::Item(at) => {
        self.ast.mark_edited();
        self.ast.set_child(at, new);
      }
    }
    self.frame_mut().id = new;
    Ok(())
  }

  /// 删除当前节点：从列表中去掉，或省略父节点的可选字段。
  ///
  /// 不检查留下的树是否还有对应的源码，例如删去 `var` 声明中唯一的一项。
  ///
  /// # Errors
  ///
  /// - 字段不能省略（[`EditError::Required`]），例如 `if (a) debugger;` 中的 `debugger;`，可以改为换成
  ///   [`NodeData::EmptyStatement`]；
  /// - 当前节点是起点（[`EditError::Start`]）或已被删除（[`EditError::Removed`]）。
  ///
  /// # Panics
  ///
  /// 父节点已被改写、不再含有当前节点时 panic。
  pub fn remove(&mut self) -> Result<(), EditError> {
    let frame = *self.frame();
    if frame.removed {
      return Err(EditError::Removed);
    }
    match frame.place {
      Place::Start => return Err(EditError::Start),
      Place::Field => self.replace_field(None)?,
      Place::Part(_) => return Err(EditError::Required),
      Place::Item(_) => self.edit_list()?,
    }
    self.frame_mut().removed = true;
    Ok(())
  }

  /// 在当前节点之前插入 `new`。遍历不访问它。
  ///
  /// 多次插入时按调用的顺序排列。当前节点删除之后仍可以插入，所以把一个节点换成多个时，先插入再删除，
  /// 或先删除再插入都可以。
  ///
  /// # Errors
  ///
  /// 当前节点不在列表中（[`EditError::NotInList`]）或是起点（[`EditError::Start`]）。
  ///
  /// # Panics
  ///
  /// `new` 不属于这棵树时 panic。
  pub fn insert_before(&mut self, new: NodeId) -> Result<(), EditError> {
    self.ast.assert_contains(new);
    self.edit_list()?;
    self.items.push(new);
    Ok(())
  }

  /// 在当前节点之后插入 `new`，其余同 [`Self::insert_before`]。
  ///
  /// # Errors
  ///
  /// 同 [`Self::insert_before`]。
  ///
  /// # Panics
  ///
  /// 同 [`Self::insert_before`]。
  pub fn insert_after(&mut self, new: NodeId) -> Result<(), EditError> {
    self.ast.assert_contains(new);
    self.edit_list()?;
    self.after.push(new);
    Ok(())
  }

  /// 当前节点。
  #[inline]
  fn frame(&self) -> &Frame {
    self.path.last().expect("a callback runs inside a node")
  }

  #[inline]
  fn frame_mut(&mut self) -> &mut Frame {
    self.path.last_mut().expect("a callback runs inside a node")
  }

  /// 改写父节点中存放当前节点的字段，`None` 表示省略。
  fn replace_field(&mut self, new: Option<NodeId>) -> Result<(), EditError> {
    let old = self.frame().id;
    let parent = self.parent().expect("a field belongs to a parent");
    match self.ast.replace_child(parent, old, new) {
      Replaced::Done => Ok(()),
      Replaced::Required => Err(EditError::Required),
      Replaced::Absent => panic!("{parent:?} was rewritten and no longer contains {old:?}"),
    }
  }

  /// 当前节点所在列表即将有增删：首次时把它之前的各项移入 [`Self::items`]。
  fn edit_list(&mut self) -> Result<(), EditError> {
    let &Frame { place, todo, .. } = self.frame();
    match place {
      Place::Item(_) => {}
      Place::Start => return Err(EditError::Start),
      Place::Field | Place::Part(_) => return Err(EditError::NotInList),
    }
    let list = list_of(&mut self.todo[..todo]);
    if list.edited.is_none() {
      list.edited = Some(self.items.len());
      let done = NodeRange {
        len: list.taken - 1,
        ..list.range
      };
      self.items.extend_from_slice(self.ast.children(done));
    }
    Ok(())
  }

  /// 进入一个节点，把它的子节点压入工作栈。返回是否结束遍历。
  fn enter(&mut self, id: NodeId, place: Place, visitor: &mut impl VisitorMut) -> bool {
    self.path.push(Frame {
      id,
      place,
      removed: false,
      todo: self.todo.len(),
      after: self.after.len(),
    });
    let action = visitor.enter(id, self.ast.data(id), self);
    let &Frame { id, removed, .. } = self.frame();
    if action == Action::Proceed && !removed {
      Push {
        ast: self.ast,
        todo: &mut self.todo,
      }
      .children(self.ast.data(id));
    }
    action == Action::Stop
  }

  /// 离开当前节点，它的子节点都已访问完。
  fn exit(&mut self, visitor: &mut impl VisitorMut) {
    let id = self.frame().id;
    self.ast.expand_shorthand(id);
    visitor.exit(id, self.ast.data(id), self);
    let Some(frame) = self.path.pop() else {
      return;
    };
    if let Place::Item(_) = frame.place
      && list_of(&mut self.todo).edited.is_some()
    {
      if !frame.removed {
        self.items.push(frame.id);
      }
      self.items.extend(self.after.drain(frame.after..));
    }
  }

  /// 取出下一个要访问的节点，途中离开子节点都已访问完的节点。`stopped` 时不再访问新的节点，只依次离开。
  fn next(&mut self, stopped: bool, visitor: &mut impl VisitorMut) -> Option<(NodeId, Place)> {
    loop {
      if self.todo.len() == self.path.last()?.todo {
        self.exit(visitor);
        continue;
      }
      match self.todo.last_mut()? {
        Event::List(list) if list.taken < list.range.len && !stopped => {
          let at = list.range.start + list.taken;
          list.taken += 1;
          return Some((self.ast.child(at), Place::Item(at)));
        }
        Event::List(_) => self.finish_list(),
        &mut Event::Node(id) => {
          self.todo.pop();
          if !stopped {
            return Some((id, Place::Field));
          }
        }
        &mut Event::Part(at) => {
          self.todo.pop();
          if !stopped {
            return Some((self.ast.child(at), Place::Part(at)));
          }
        }
      }
    }
  }

  /// 栈顶的列表已访问完，或因遍历结束而不再访问：有增删时写回父节点。
  fn finish_list(&mut self) {
    let Some(Event::List(list)) = self.todo.pop() else {
      unreachable!("a list is on top of the stack")
    };
    let Some(first) = list.edited else {
      return;
    };
    let rest = NodeRange {
      start: list.range.start + list.taken,
      len: list.range.len - list.taken,
    };
    self.items.extend_from_slice(self.ast.children(rest));
    let parent = self.frame().id;
    self
      .ast
      .write_list(parent, list.range, &self.items[first..]);
    self.items.truncate(first);
  }
}

/// 当前节点所在的列表，它紧挨在当前节点的子节点之下，即 `below` 的末尾。
#[inline]
fn list_of(below: &mut [Event]) -> &mut List {
  match below.last_mut() {
    Some(Event::List(list)) => list,
    _ => unreachable!("the list of an item stays on the stack"),
  }
}

/// 从 `start` 开始按源码顺序深度优先遍历，`visitor` 可以修改语法树。顺序与 [`traverse`](super::traverse)
/// 相同。
///
/// 不递归，任意深的语法树都不会耗尽线程栈。遍历的总开销与节点数成正比，逐项增删长列表也是如此。
///
/// 改过的语法树可以继续遍历、修改和用 [`Ast::tree`] 查看，但不能编码为 wire 数据
/// （[`WireError::Edited`](crate::WireError::Edited)），因而也不能输出 ESTree。
///
/// ```
/// use bumpalo::Bump;
/// use unos_parser::ast::{NodeData, NodeId};
/// use unos_parser::parse;
/// use unos_parser::traverse::{Action, ContextMut, VisitorMut, traverse_mut};
///
/// /// 删除 `debugger` 语句。
/// struct RemoveDebugger;
///
/// impl VisitorMut for RemoveDebugger {
///   fn enter(&mut self, id: NodeId, data: NodeData, ctx: &mut ContextMut<'_, '_, '_>) -> Action {
///     if data == NodeData::DebuggerStatement && ctx.remove().is_err() {
///       // `if (a) debugger;`：语句不能省略，改为 `if (a) ;`。
///       let span = ctx.ast().span(id);
///       let empty = ctx.ast_mut().create_node(NodeData::EmptyStatement, span);
///       ctx.replace(empty).expect("a statement has a parent");
///     }
///     Action::Proceed
///   }
/// }
///
/// let arena = Bump::new();
/// let mut ast = parse("debugger; if (a) debugger;", &arena)?;
/// let root = ast.root();
/// traverse_mut(&mut ast, root, &mut RemoveDebugger);
/// let NodeData::Program { statements } = ast.data(root) else { unreachable!() };
/// let [only] = ast.children(statements) else { panic!("one statement is left") };
/// assert!(matches!(ast.data(*only), NodeData::IfStatement { .. }));
/// # Ok::<(), unos_parser::ParseError>(())
/// ```
///
/// # Panics
///
/// `start` 不属于 `ast` 时 panic。回调改写了祖先的列表，而该列表中正在访问的各项又有增删时，也会 panic。
pub fn traverse_mut(ast: &mut Ast<'_, '_>, start: NodeId, visitor: &mut impl VisitorMut) {
  let mut ctx = ContextMut {
    ast,
    path: Vec::new(),
    todo: Vec::new(),
    items: Vec::new(),
    after: Vec::new(),
  };
  let mut next = Some((start, Place::Start));
  while let Some((id, place)) = next {
    let stopped = ctx.enter(id, place, visitor);
    next = ctx.next(stopped, visitor);
  }
  debug_assert!(ctx.items.is_empty() && ctx.after.is_empty() && ctx.todo.is_empty());
}
