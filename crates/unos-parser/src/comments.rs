//! 把注释附到节点上：[`attach`] 决定每条注释属于哪个节点，[`NodeComments`] 保存结果。
//!
//! 规则见 [`CommentMode::Attach`](crate::CommentMode::Attach)。

use crate::ast::{Ast, Comment, CommentKind, CommentPosition, NodeData, NodeId, Span};
use crate::traverse::{Action, Context, Visitor, traverse};
use bumpalo::{Bump, collections::Vec as ArenaVec};

/// 各节点的注释。
///
/// 注释的编号先是 [`Ast::comments`] 中的下标，接着是 `added` 中的。同一个节点的注释按编号从小到大连成
/// 环，节点记录最后一条，因此追加与取得第一条都是 O(1)。没有附着过注释时不分配。
#[derive(Debug)]
pub(crate) struct NodeComments<'arena> {
  /// 下标是节点编号，值是该节点最后一条注释的编号，没有时为 [`NONE`]。可以短于节点数。
  last: ArenaVec<'arena, u32>,
  /// 下标是注释编号，值是同一个节点的下一条；最后一条的下一条是第一条。
  next: ArenaVec<'arena, u32>,
  /// 由 [`Ast::add_comment`] 加入的注释。
  added: ArenaVec<'arena, Comment>,
}

const NONE: u32 = u32::MAX;

impl<'arena> NodeComments<'arena> {
  pub(crate) fn new_in(arena: &'arena Bump) -> Self {
    Self {
      last: ArenaVec::new_in(arena),
      next: ArenaVec::new_in(arena),
      added: ArenaVec::new_in(arena),
    }
  }

  /// `node` 最后一条注释的编号。
  #[inline]
  pub(crate) fn last(&self, node: NodeId) -> Option<u32> {
    let last = *self.last.get(node.index() as usize)?;
    (last != NONE).then_some(last)
  }

  /// `node` 的全部注释，`source` 是 [`Ast::comments`]。
  pub(crate) fn of<'a>(
    &'a self,
    node: NodeId,
    source: &'a [Comment],
  ) -> impl Iterator<Item = &'a Comment> {
    let last = self.last(node);
    let mut following = last.map(|last| self.next[last as usize]);
    std::iter::from_fn(move || {
      let id = following?;
      following = (Some(id) != last).then(|| self.next[id as usize]);
      let id = id as usize;
      Some(match source.get(id) {
        Some(comment) => comment,
        None => &self.added[id - source.len()],
      })
    })
  }

  /// 加入一条注释，排在 `node` 已有的注释之后。`source` 是 [`Ast::comments`] 的长度。
  pub(crate) fn add(&mut self, node: NodeId, source: usize, comment: Comment) {
    let id = u32::try_from(source + self.added.len())
      .ok()
      .filter(|&id| id != NONE)
      .expect("an AST holds fewer than u32::MAX comments");
    self.added.push(comment);
    self.append(node, id);
  }

  /// 把编号 `id` 的注释接在 `node` 的注释之后。它大于其中的每个编号。
  fn append(&mut self, node: NodeId, id: u32) {
    let at = id as usize;
    if self.next.len() <= at {
      self.next.resize(at + 1, NONE);
    }
    let first = match self.last(node) {
      Some(last) => {
        debug_assert!(last < id, "comments are appended in order");
        std::mem::replace(&mut self.next[last as usize], id)
      }
      None => id,
    };
    self.next[at] = first;
    self.set_last(node, id);
  }

  fn set_last(&mut self, node: NodeId, id: u32) {
    let at = node.index() as usize;
    if self.last.len() <= at {
      self.last.resize(at + 1, NONE);
    }
    self.last[at] = id;
  }

  /// 去掉 `node` 的全部注释，返回最后一条的编号。
  pub(crate) fn take(&mut self, node: NodeId) -> Option<u32> {
    let last = self.last(node)?;
    self.set_last(node, NONE);
    Some(last)
  }

  /// 把 `from` 的注释并入 `to`，仍按编号排列。
  pub(crate) fn merge(&mut self, from: NodeId, to: NodeId) {
    if from == to {
      return;
    }
    let Some(moved) = self.take(from) else {
      return;
    };
    let Some(kept) = self.last(to) else {
      self.set_last(to, moved);
      return;
    };
    // 从两个环的第一条开始归并，`tail` 是已归并的最后一条。
    let mut left = Some(self.next[kept as usize]);
    let mut right = Some(self.next[moved as usize]);
    let first = self.next[kept as usize].min(self.next[moved as usize]);
    let mut tail = None;
    loop {
      let id = match (left, right) {
        (Some(id), other) if other.is_none_or(|other| id < other) => {
          left = (id != kept).then(|| self.next[id as usize]);
          id
        }
        (_, Some(id)) => {
          right = (id != moved).then(|| self.next[id as usize]);
          id
        }
        (_, None) => break,
      };
      if let Some(tail) = tail.replace(id) {
        self.next[tail as usize] = id;
      }
    }
    let last = kept.max(moved);
    self.next[last as usize] = first;
    self.set_last(to, last);
  }
}

/// 把 `ast` 的源码中的全部注释 `comments` 附到节点上，并写入各条的 `position` 与 `same_line`。
#[inline(never)]
pub(crate) fn attach<'arena>(
  ast: &Ast<'_, '_>,
  comments: &mut [Comment],
  arena: &'arena Bump,
) -> NodeComments<'arena> {
  let mut nodes = NodeComments::new_in(arena);
  if comments.is_empty() {
    return nodes;
  }
  // 大小已知，一次分配。
  nodes.last.reserve_exact(ast.node_count());
  nodes.next.reserve_exact(comments.len());
  let mut attach = Attach {
    pending: start_of(comments, 0),
    comments,
    placed: 0,
    prev: None,
    nodes,
  };
  traverse(ast, ast.root(), &mut attach);
  debug_assert_eq!(attach.placed, attach.comments.len());
  attach.nodes
}

/// 第 `index` 条注释的起点；没有时为 `u32::MAX`，源码中的偏移都小于它。
fn start_of(comments: &[Comment], index: usize) -> u32 {
  comments
    .get(index)
    .map_or(u32::MAX, |comment| comment.span.start)
}

/// 遍历时依次处理相邻两个节点之间的空隙：进入节点时处理它之前的，离开时处理最后一个子节点之后的。
struct Attach<'a, 'arena> {
  comments: &'a mut [Comment],
  /// 已附着的条数。注释按源码顺序附着。
  placed: usize,
  /// 下一条注释的起点，见 [`start_of`]。
  pending: u32,
  /// 当前位置之前的同级节点；它是首个子节点，或者不能承载注释时为 `None`。
  prev: Option<NodeId>,
  nodes: NodeComments<'arena>,
}

impl Visitor for Attach<'_, '_> {
  fn enter(&mut self, id: NodeId, data: NodeData, ctx: &Context<'_, '_, '_>) -> Action {
    // 空位不承载注释，也不分隔它两边的元素。
    if data == NodeData::Elision {
      return Action::Skip;
    }
    let ast = ctx.ast();
    let Span { start, end } = ast.span(id);
    let parent = ctx.parent();
    if let Some(parent) = parent {
      // 模板的文本不承载注释，但分隔它两边的替换。
      let next = (!matches!(data, NodeData::TemplateElement { .. })).then_some(id);
      self.place(ast, parent, next, start);
    }
    self.prev = None;
    if self.pending == u32::MAX {
      Action::Stop
    } else if self.pending >= end && parent.is_some() {
      Action::Skip
    } else {
      Action::Proceed
    }
  }

  fn exit(&mut self, id: NodeId, data: NodeData, ctx: &Context<'_, '_, '_>) {
    if data == NodeData::Elision {
      return;
    }
    let ast = ctx.ast();
    let end = match ctx.parent() {
      Some(_) => ast.span(id).end,
      None => u32::MAX,
    };
    self.place(ast, id, None, end);
    self.prev = (!matches!(data, NodeData::TemplateElement { .. })).then_some(id);
  }
}

impl Attach<'_, '_> {
  /// 附着 `end` 之前的注释。它们在 `host` 中，位于子节点 [`Self::prev`] 与 `next` 之间。
  #[inline]
  fn place(&mut self, ast: &Ast<'_, '_>, host: NodeId, next: Option<NodeId>, end: u32) {
    if self.pending < end {
      self.place_gap(ast, host, next, end);
    }
  }

  /// 同 [`Self::place`]，至少有一条注释。
  fn place_gap(&mut self, ast: &Ast<'_, '_>, host: NodeId, next: Option<NodeId>, end: u32) {
    let placed = self.placed;
    let rest = &self.comments[placed..];
    self.placed += rest
      .iter()
      .take_while(|comment| comment.span.start < end)
      .count();
    self.pending = start_of(self.comments, self.placed);
    let comments = &mut self.comments[placed..self.placed];
    // Fragment 的标签没有对应的节点。其中的注释不能放到子节点旁边，在那里是文本。
    let (prev, next) = match ast.data(host) {
      NodeData::JsxFragment { .. } => (None, None),
      _ => (self.prev, next),
    };
    let gap = Gap::new(ast, prev, next, comments);
    for (id, comment) in (placed..).zip(comments) {
      let Span { start, end } = comment.span;
      let prev = prev.filter(|_| start <= gap.first_brace);
      let next =
        next.filter(|_| gap.last_brace <= start && (prev.is_none() || gap.last_paren <= start));
      let leads = next.is_some() && gap.last_line_break <= end;
      let trails = !leads && start <= gap.first_line_break;
      let (node, position, same_line) = match (prev, next) {
        (Some(prev), _) if trails => (prev, CommentPosition::After, true),
        (_, Some(next)) => (next, CommentPosition::Before, leads),
        (Some(prev), None) => (prev, CommentPosition::After, false),
        (None, None) => (host, CommentPosition::Inside, false),
      };
      comment.position = position;
      comment.same_line = same_line;
      let id = u32::try_from(id).expect("comments are shorter than the source");
      self.nodes.append(node, id);
    }
  }
}

/// 两个相邻节点之间括号与换行的位置，都是字节偏移。没有时，首个为 `u32::MAX`，最后一个为 0。
///
/// 每条注释只与它们比较，不再各自扫描空隙：同一行可以有任意多条注释，逐条扫描的总开销与条数的平方成
/// 正比。
struct Gap {
  /// 注释之外首个花括号的起点，以及最后一个的终点。函数体、类体等直接是列表，没有节点标出它们的范围，
  /// 由此区分 `{` 前后的注释。
  first_brace: u32,
  last_brace: u32,
  /// 注释之外最后一个 `)` 的终点。参数列表也没有节点，由此知道注释在其中，不能附到返回类型上。
  last_paren: u32,
  /// 首个换行的起点，以及最后一个之后的位置。注释中的换行也算，但只精确到在哪一条注释中。
  first_line_break: u32,
  last_line_break: u32,
}

impl Gap {
  /// `prev` 与 `next` 之间的空隙，其中的注释是 `comments`，至少一条。
  ///
  /// 缺少一侧时只看到这一侧的注释为止，再往外的部分用不到。
  fn new(
    ast: &Ast<'_, '_>,
    prev: Option<NodeId>,
    next: Option<NodeId>,
    comments: &[Comment],
  ) -> Self {
    let mut gap = Self {
      first_brace: u32::MAX,
      last_brace: 0,
      last_paren: 0,
      first_line_break: u32::MAX,
      last_line_break: 0,
    };
    let mut at = prev.map_or(comments[0].span.start, |prev| ast.span(prev).end);
    for comment in comments {
      let Span { start, end } = comment.span;
      gap.scan(
        ast,
        Span {
          start: at,
          end: start,
        },
      );
      // 注释中的换行只影响它与其他注释的关系。只有块注释中有换行，一处就够。
      if comments.len() > 1
        && comment.kind == CommentKind::Block
        && has_line_break(ast.source_text(comment.span))
      {
        gap.first_line_break = gap.first_line_break.min(start);
        gap.last_line_break = end;
      }
      at = end;
    }
    if let Some(next) = next {
      let end = ast.span(next).start;
      gap.scan(ast, Span { start: at, end });
    }
    gap
  }

  /// 查看注释之外的一段。其中只有空白、标点与关键字，括号都是语法的一部分。
  fn scan(&mut self, ast: &Ast<'_, '_>, span: Span) {
    let bytes = ast.source_text(span).as_bytes();
    for (at, (index, &byte)) in (span.start..).zip(bytes.iter().enumerate()) {
      match byte {
        b'{' | b'}' => {
          self.first_brace = self.first_brace.min(at);
          self.last_brace = at + 1;
        }
        b')' => self.last_paren = at + 1,
        b'\n' | b'\r' => self.line_break(at),
        // LS 与 PS
        0xE2 if matches!(bytes[index..], [_, 0x80, 0xA8 | 0xA9, ..]) => self.line_break(at),
        _ => {}
      }
    }
  }

  fn line_break(&mut self, at: u32) {
    self.first_line_break = self.first_line_break.min(at);
    self.last_line_break = at + 1;
  }
}

/// `text` 中有没有行终止符（ES2026 §12.3）。
///
/// 逐个查找，因为标准库只对单个字符按字长比较；一次查找四个时逐个解码，comments-js 中附着的 Ir 由
/// 5.56M 增至 8.16M。
fn has_line_break(text: &str) -> bool {
  ['\n', '\r', '\u{2028}', '\u{2029}']
    .iter()
    .any(|&line_break| text.contains(line_break))
}
