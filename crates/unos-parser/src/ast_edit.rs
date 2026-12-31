//! 修改语法树：新建节点、列表与文本，改写已有的节点，增减节点的注释。
//!
//! 新内容追加到 [`Ast`] 原来的数组中，已有节点的编号不变；被换下的节点留在数组中，只是从根到达不了。
//! 边遍历边修改用 [`crate::traverse::traverse_mut`]。

use crate::ast::{
  Ast, ClassFlags, ClassSignature, Comment, CookedText, FunctionFlags, FunctionSignature, NodeData,
  NodeId, NodeRange, PropertyKind, Span, StringRef, TextRef,
};
use crate::ast_children::{ChildSink, Replaced};

/// 核对子节点都在树中。
struct Check<'a, 'src, 'arena> {
  ast: &'a Ast<'src, 'arena>,
  /// 正在改写的节点，它不能是自己的子节点。
  parent: Option<NodeId>,
}

impl ChildSink for Check<'_, '_, '_> {
  fn node(&mut self, id: NodeId) {
    self.ast.assert_contains(id);
    assert!(self.parent != Some(id), "{id:?} cannot be its own child");
  }

  fn list(&mut self, range: NodeRange) {
    let nodes = self.ast.children(range);
    // 列表可能很长，而同一个节点可能改写多次，所以只在 debug 构建中逐项查找。
    debug_assert!(
      self.parent.is_none_or(|parent| !nodes.contains(&parent)),
      "{:?} cannot be its own child",
      self.parent
    );
  }
}

impl Ast<'_, '_> {
  /// 新建一个节点，返回它的编号。放进树中之前，它从根到达不了。
  ///
  /// `span` 是新节点所取代的源码范围；没有对应的源码时用 `Span { start: 0, end: 0 }`。
  ///
  /// 一个节点只能放在一处，要在两处使用时新建两个；[`NodeData::Property`]、[`NodeData::ImportSpecifier`]
  /// 与 [`NodeData::ExportSpecifier`] 的省略写法除外，它们的两个字段须是同一个节点。
  ///
  /// 只核对子节点是否存在，不检查种类：例如把语句放在表达式的位置，得到的树没有对应的源码。
  ///
  /// ```
  /// use bumpalo::Bump;
  /// use unos_parser::ast::{NodeData, Span};
  /// use unos_parser::parse;
  ///
  /// let arena = Bump::new();
  /// let mut ast = parse("a;", &arena)?;
  /// let text = ast.create_text("b");
  /// let name = ast.create_node(NodeData::Identifier { text }, Span { start: 0, end: 1 });
  /// let statement = ast.create_node(
  ///   NodeData::ExpressionStatement { expression: name },
  ///   Span { start: 0, end: 2 },
  /// );
  /// let statements = ast.create_list(&[statement]);
  /// ast.replace_data(ast.root(), NodeData::Program { statements });
  /// assert_eq!(
  ///   format!("{:?}", ast.tree()),
  ///   format!("{:?}", parse("b;", &arena)?.tree()),
  /// );
  /// # Ok::<(), unos_parser::ParseError>(())
  /// ```
  ///
  /// # Panics
  ///
  /// `data` 中的子节点不属于这棵树，或者 `flags` 标出的签名节点不在列表之前时 panic；后者须用
  /// [`Self::create_parameters`] 或 [`Self::create_class_body`] 得到列表与 `flags`。
  pub fn create_node(&mut self, data: NodeData, span: Span) -> NodeId {
    self.assert_valid(data, None);
    self.mark_edited();
    self.add_node(data, span)
  }

  /// 新建子节点列表，例如 `Program` 的语句或调用的实参。
  ///
  /// 函数的参数列表用 [`Self::create_parameters`]，类体用 [`Self::create_class_body`]。
  ///
  /// # Panics
  ///
  /// `nodes` 中有不属于这棵树的节点时 panic。
  pub fn create_list(&mut self, nodes: &[NodeId]) -> NodeRange {
    self.assert_all(nodes);
    self.mark_edited();
    self.add_children(nodes)
  }

  /// 新建函数的参数列表，连同它的 TypeScript 签名部分（见 [`Self::function_signature`]）。返回参数
  /// 列表，以及按 `signature` 改好签名位的 `flags`，两者一起写入函数节点。
  ///
  /// ```
  /// use bumpalo::Bump;
  /// use unos_parser::ast::NodeData;
  /// use unos_parser::parse;
  ///
  /// let arena = Bump::new();
  /// let mut ast = parse("function f<T>(a, b): T {}", &arena)?;
  /// let NodeData::Program { statements } = ast.data(ast.root()) else { unreachable!() };
  /// let function = ast.children(statements)[0];
  /// let NodeData::FunctionDeclaration { name, parameters, body, flags } = ast.data(function) else {
  ///   unreachable!()
  /// };
  /// // 只留第一个参数，类型参数与返回类型不变。
  /// let signature = ast.function_signature(function).expect("it is a function");
  /// let first = ast.children(parameters)[0];
  /// let (parameters, flags) = ast.create_parameters(signature, &[first], flags);
  /// ast.replace_data(function, NodeData::FunctionDeclaration { name, parameters, body, flags });
  /// assert_eq!(ast.function_signature(function), Some(signature));
  /// # Ok::<(), unos_parser::ParseError>(())
  /// ```
  ///
  /// # Panics
  ///
  /// 有不属于这棵树的节点时 panic。
  pub fn create_parameters(
    &mut self,
    signature: FunctionSignature,
    parameters: &[NodeId],
    flags: FunctionFlags,
  ) -> (NodeRange, FunctionFlags) {
    self.assert_all(signature.type_parameters.as_slice());
    self.assert_all(signature.return_type.as_slice());
    self.assert_all(parameters);
    self.mark_edited();
    let (parameters, present) = self.add_function_parameters(signature, parameters);
    let flags = flags.without(FunctionFlags::SIGNATURE).with(present);
    (parameters, flags)
  }

  /// 新建类体的元素列表，连同 class 的 TypeScript 签名部分（见 [`Self::class_signature`]），用法同
  /// [`Self::create_parameters`]。
  ///
  /// # Panics
  ///
  /// 有不属于这棵树的节点时 panic。
  pub fn create_class_body(
    &mut self,
    signature: ClassSignature,
    elements: &[NodeId],
    flags: ClassFlags,
  ) -> (NodeRange, ClassFlags) {
    self.assert_all(signature.type_parameters.as_slice());
    self.assert_all(signature.implements.as_slice());
    self.assert_all(elements);
    self.mark_edited();
    let (body, present) = self.add_class_body(signature, elements);
    let flags = flags.without(ClassFlags::SIGNATURE).with(present);
    (body, flags)
  }

  /// 加入名称、字符串等的文本。`text` 是解码后的值，不是源码写法。
  ///
  /// 需要 [`StringRef`] 时用 `into()` 转换。已有节点的 [`TextRef`] 与 [`StringRef`] 可以直接用在新节点
  /// 中，不必重新加入。
  ///
  /// # Panics
  ///
  /// 全部文本超过 4 GiB 时 panic。
  pub fn create_text(&mut self, text: &str) -> TextRef {
    self.mark_edited();
    self.intern_with(|pool| pool.push_str(text))
  }

  /// 加入模板元素的 cooked 值。与 raw 相同时用 [`CookedText::SAME_AS_RAW`]，缺省时用
  /// [`CookedText::ABSENT`]。
  ///
  /// # Panics
  ///
  /// `text` 达到 2 GiB，或者全部文本超过 4 GiB 时 panic。
  pub fn create_cooked(&mut self, text: &str) -> CookedText {
    assert!(
      text.len() < CookedText::MAX_WTF8_LEN as usize,
      "a cooked value must be smaller than 2 GiB"
    );
    let text = StringRef::from(self.create_text(text));
    CookedText::pool(text).expect("only WTF-8 values have a length limit")
  }

  /// 原地改写节点的内容，编号与 Span 不变。
  ///
  /// 省略写法（`{ a }`、`import { a }`、`export { a }`）中的两个字段是同一个节点，改写它时两者一起变。
  /// 只改绑定、保留对外的名称时，用 [`ContextMut::replace`](crate::traverse::ContextMut::replace)。
  ///
  /// # Panics
  ///
  /// 条件同 [`Self::create_node`]；`id` 不属于这棵树，或者是 `data` 的子节点时也会 panic。
  pub fn replace_data(&mut self, id: NodeId, data: NodeData) {
    self.assert_contains(id);
    self.assert_valid(data, Some(id));
    self.mark_edited();
    self.set_data(id, data);
  }

  /// 改写节点的源码范围。
  ///
  /// # Panics
  ///
  /// `id` 不属于这棵树时 panic。
  pub fn replace_span(&mut self, id: NodeId, span: Span) {
    self.assert_contains(id);
    self.mark_edited();
    self.set_span(id, span);
  }

  /// 给节点加一条注释，排在它已有的注释之后。`comment` 的 `span` 改为 `0..0`。
  ///
  /// 解析时没有附着注释的树也可以用。
  ///
  /// ```
  /// use bumpalo::Bump;
  /// use unos_parser::ast::{Comment, CommentKind, CommentPosition};
  /// use unos_parser::parse;
  ///
  /// let arena = Bump::new();
  /// let mut ast = parse("f();", &arena)?;
  /// let text = ast.create_text(" @ts-nocheck");
  /// let comment = Comment::new(CommentKind::Line, text, CommentPosition::Before);
  /// ast.add_comment(ast.root(), comment);
  /// assert!(ast.comments_of(ast.root()).eq([&comment]));
  /// # Ok::<(), unos_parser::ParseError>(())
  /// ```
  ///
  /// # Panics
  ///
  /// `id` 不属于这棵树时 panic。
  pub fn add_comment(&mut self, id: NodeId, comment: Comment) {
    self.assert_contains(id);
    let source = self.comments().len();
    let span = Span { start: 0, end: 0 };
    let comment = Comment { span, ..comment };
    self.node_comments_mut().add(id, source, comment);
  }

  /// 把 `from` 的全部注释移到 `to`，与 `to` 已有的合在一起，顺序见 [`Self::comments_of`]；各条的
  /// [`position`](Comment::position) 与 [`same_line`](Comment::same_line) 不变。
  ///
  /// 注释跟着节点编号走：换掉或删除节点（[`ContextMut::replace`](crate::traverse::ContextMut::replace)、
  /// [`ContextMut::remove`](crate::traverse::ContextMut::remove)）时，注释留在换下的节点上，不再属于从根
  /// 能到达的节点。要保留就用这个方法移走。
  ///
  /// ```
  /// use bumpalo::Bump;
  /// use unos_parser::ast::{NodeData, NodeId};
  /// use unos_parser::traverse::{Action, ContextMut, VisitorMut, traverse_mut};
  /// use unos_parser::{CommentMode, ParseOptions, parse_with_options};
  ///
  /// /// `debugger;` 改为空语句，保留注释。
  /// struct RemoveDebugger;
  ///
  /// impl VisitorMut for RemoveDebugger {
  ///   fn enter(&mut self, id: NodeId, data: NodeData, ctx: &mut ContextMut<'_, '_, '_>) -> Action {
  ///     if data == NodeData::DebuggerStatement {
  ///       let span = ctx.ast().span(id);
  ///       let empty = ctx.ast_mut().create_node(NodeData::EmptyStatement, span);
  ///       ctx.ast_mut().move_comments(id, empty);
  ///       ctx.replace(empty).expect("a statement has a parent");
  ///     }
  ///     Action::Proceed
  ///   }
  /// }
  ///
  /// let arena = Bump::new();
  /// let options = ParseOptions::default().with_comments(CommentMode::Attach);
  /// let mut ast = parse_with_options("debugger; // a", &arena, options)?;
  /// let root = ast.root();
  /// traverse_mut(&mut ast, root, &mut RemoveDebugger);
  /// let NodeData::Program { statements } = ast.data(root) else { unreachable!() };
  /// assert!(ast.has_comments(ast.children(statements)[0]));
  /// # Ok::<(), unos_parser::ParseError>(())
  /// ```
  ///
  /// # Panics
  ///
  /// `from` 或 `to` 不属于这棵树时 panic。
  pub fn move_comments(&mut self, from: NodeId, to: NodeId) {
    self.assert_contains(from);
    self.assert_contains(to);
    self.node_comments_mut().merge(from, to);
  }

  /// 去掉节点的全部注释。[`Self::comments`] 仍列出源码中的那些。
  ///
  /// # Panics
  ///
  /// `id` 不属于这棵树时 panic。
  pub fn remove_comments(&mut self, id: NodeId) {
    self.assert_contains(id);
    self.node_comments_mut().take(id);
  }

  #[track_caller]
  pub(crate) fn assert_contains(&self, id: NodeId) {
    assert!(
      (id.index() as usize) < self.node_count(),
      "{id:?} does not belong to this AST"
    );
  }

  #[track_caller]
  fn assert_all(&self, nodes: &[NodeId]) {
    for &id in nodes {
      self.assert_contains(id);
    }
  }

  /// 核对遍历所依赖的条件，见 [`Self::create_node`]。
  fn assert_valid(&self, mut data: NodeData, parent: Option<NodeId>) {
    data.children_rev(&mut Check { ast: self, parent });
    let Some((list, len)) = data.signed_list() else {
      return;
    };
    // 返回类型可以是任何一种类型，不核对。
    let is_type_parameters =
      |id: NodeId| matches!(self.data(id), NodeData::TypeParameterList { .. });
    let is_implements = |id: NodeId| matches!(self.data(id), NodeData::HeritageClause { .. });
    let found = len <= list.start
      && if let Some((&mut parameters, &mut flags)) = data.function_parts() {
        let signature = self.signature_before(parameters, flags);
        signature.type_parameters.is_none_or(is_type_parameters)
      } else if let Some((&mut body, &mut flags)) = data.class_parts() {
        let signature = self.class_signature_before(body, flags);
        signature.type_parameters.is_none_or(is_type_parameters)
          && signature.implements.is_none_or(is_implements)
      } else {
        true
      };
    assert!(
      found,
      "the signature nodes must precede the list; use create_parameters or create_class_body"
    );
  }

  /// 把 `parent` 的一个子节点 `old` 换成 `new`，`None` 表示省略。`old` 不在列表中：列表的各项用
  /// [`Self::set_child`] 与 [`Self::write_list`]。
  ///
  /// 省略写法中两个字段共用的节点只换绑定一侧，对外的名称不变：`{ a }` 换成 `{ a: b }`，
  /// `import { a }` 换成 `import { a as b }`，`export { a }` 换成 `export { b as a }`。`Property` 的 `kind`
  /// 由 [`Self::expand_shorthand`] 更新。
  pub(crate) fn replace_child(
    &mut self,
    parent: NodeId,
    old: NodeId,
    new: Option<NodeId>,
  ) -> Replaced {
    let mut data = self.data(parent);
    let replaced = match &mut data {
      NodeData::ImportSpecifier {
        imported: name,
        local: binding,
        ..
      }
      | NodeData::ExportSpecifier {
        exported: name,
        local: binding,
        ..
      }
      | NodeData::Property {
        key: name,
        value: binding,
        ..
      } if *name == *binding && *binding == old => match new {
        Some(new) => {
          *binding = new;
          Replaced::Done
        }
        None => Replaced::Required,
      },
      data => match data.replace_child(old, new) {
        Replaced::Absent => self.replace_signature(data, old, new),
        replaced => replaced,
      },
    };
    if replaced == Replaced::Done {
      self.mark_edited();
      self.set_data(parent, data);
    }
    replaced
  }

  /// 换掉或去掉 `data` 的签名节点 `old`。
  fn replace_signature(
    &mut self,
    data: &mut NodeData,
    old: NodeId,
    new: Option<NodeId>,
  ) -> Replaced {
    let Some((list, len)) = data.signed_list() else {
      return Replaced::Absent;
    };
    let first = list.start - len;
    let Some(at) = (first..list.start).find(|&at| self.child(at) == old) else {
      return Replaced::Absent;
    };
    if let Some(new) = new {
      self.set_child(at, new);
      return Replaced::Done;
    }
    if let Some((&mut parameters, flags)) = data.function_parts() {
      let signature = self.signature_before(parameters, *flags);
      *flags = flags.without(if signature.type_parameters == Some(old) {
        FunctionFlags::TYPE_PARAMETERS
      } else {
        FunctionFlags::RETURN_TYPE
      });
    } else if let Some((&mut body, flags)) = data.class_parts() {
      let signature = self.class_signature_before(body, *flags);
      *flags = flags.without(if signature.type_parameters == Some(old) {
        ClassFlags::TYPE_PARAMETERS
      } else {
        ClassFlags::IMPLEMENTS
      });
    }
    // 留下的签名节点要紧挨着列表。
    for at in (first..at).rev() {
      self.set_child(at + 1, self.child(at));
    }
    Replaced::Done
  }

  /// 把 `parent` 的非空列表 `old` 换成 `nodes`，签名节点不变。
  ///
  /// # Panics
  ///
  /// `old` 不是 `parent` 的列表时 panic。
  pub(crate) fn write_list(&mut self, parent: NodeId, old: NodeRange, nodes: &[NodeId]) {
    let mut data = self.data(parent);
    let new = if let Ok(len) = u32::try_from(nodes.len())
      && len <= old.len
    {
      for (at, &id) in (old.start..).zip(nodes) {
        self.set_child(at, id);
      }
      NodeRange { len, ..old }
    } else {
      // 列表连同它之前的签名节点一起搬到末尾。
      if let Some((list, len)) = data.signed_list()
        && list == old
      {
        for at in old.start - len..old.start {
          self.add_children(&[self.child(at)]);
        }
      }
      self.add_children(nodes)
    };
    assert!(
      data.replace_range(old, new),
      "the list of {parent:?} was replaced while its items were being visited"
    );
    self.mark_edited();
    self.set_data(parent, data);
  }

  /// `id` 是 `{ a }` 或 `{ a = 1 }` 这样的简写属性，而 `value` 已不再使用 `key` 时，改为 `key: value`。
  #[inline]
  pub(crate) fn expand_shorthand(&mut self, id: NodeId) {
    if let NodeData::Property {
      key,
      value,
      kind: PropertyKind::Shorthand,
      computed,
    } = self.data(id)
      && key != value
      && !matches!(self.data(value), NodeData::AssignmentPattern { left, .. } if left == key)
    {
      self.mark_edited();
      self.set_data(
        id,
        NodeData::Property {
          key,
          value,
          kind: PropertyKind::Init,
          computed,
        },
      );
    }
  }
}

impl NodeData {
  /// 之前存放着签名节点的列表（函数的参数、class 的类体），以及签名节点的个数。
  fn signed_list(mut self) -> Option<(NodeRange, u32)> {
    if let Some((&mut parameters, &mut flags)) = self.function_parts() {
      let count = [FunctionFlags::TYPE_PARAMETERS, FunctionFlags::RETURN_TYPE]
        .map(|flag| u32::from(flags.contains(flag)));
      return Some((parameters, count.iter().sum()));
    }
    let (&mut body, &mut flags) = self.class_parts()?;
    let count = [ClassFlags::TYPE_PARAMETERS, ClassFlags::IMPLEMENTS]
      .map(|flag| u32::from(flags.contains(flag)));
    Some((body, count.iter().sum()))
  }
}
