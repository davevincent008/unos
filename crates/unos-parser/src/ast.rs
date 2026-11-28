use std::num::NonZeroU32;

use bumpalo::{
  Bump,
  collections::{String as ArenaString, Vec as ArenaVec},
};

pub use crate::ast_tree::NodeTree;

/// 节点编号，对应 `node_data` 与 `node_spans` 的数组下标。
///
/// 内部存下标的按位取反：下标不会等于 `u32::MAX`（`Ast::add_node` 保证），取反后不为 0，
/// `Option<NodeId>` 因此借用零值作 `None`，与 `NodeId` 同为 4 字节，可选子节点不额外占用
/// `NodeData` 的空间。
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct NodeId(NonZeroU32);

const _: () = assert!(std::mem::size_of::<Option<NodeId>>() == 4);

impl NodeId {
  /// `index` 必须小于 `u32::MAX`。
  #[inline]
  pub(crate) const fn new(index: u32) -> Self {
    match NonZeroU32::new(!index) {
      Some(raw) => Self(raw),
      None => panic!("node index must be below u32::MAX"),
    }
  }

  /// 节点在 `node_data` 与 `node_spans` 中的下标。
  #[inline]
  pub(crate) const fn index(self) -> u32 {
    !self.0.get()
  }
}

impl std::fmt::Debug for NodeId {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_tuple("NodeId").field(&self.index()).finish()
  }
}

/// 左闭右开的字节位置下标的范围
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
  pub start: u32,
  pub end: u32,
}

impl Span {
  /// 用 `usize` 字节偏移构造范围。
  ///
  /// # Panics
  ///
  /// 任一偏移超过 `u32::MAX` 时 panic。
  pub fn new(start: usize, end: usize) -> Self {
    let offset = |value: usize| u32::try_from(value).expect("span offset must fit u32");
    Self {
      start: offset(start),
      end: offset(end),
    }
  }

  /// 解析器内部使用，不做范围检查。
  ///
  /// [`crate::parse_with_options`] 入口已拒绝超过 `u32::MAX` 字节的源码，
  /// 源码内的偏移都放得进 `u32`，lexer 热路径因此不必为每个 token 多一次检查。
  #[expect(
    clippy::cast_possible_truncation,
    reason = "parse_with_options rejects sources longer than u32::MAX bytes"
  )]
  pub(crate) fn from_source_offsets(start: usize, end: usize) -> Self {
    debug_assert!(u32::try_from(end).is_ok(), "source offset must fit u32");
    Self {
      start: start as u32,
      end: end as u32,
    }
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NodeRange {
  pub(crate) start: u32,
  pub(crate) len: u32,
}

/// 文本位置记录
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextRef {
  /// 源码范围 [start, end)。比如源码里的 'hello'，Span指向引号之间的 hello
  Source(Span),
  /// 字符串池里的起始位置和长度
  Pool { start: u32, len: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinaryOp {
  Add,
  Multiply,
  Divide,
  Exponentiate,
  Subtract,
  Remainder,
  Equal,
  NotEqual,
  StrictEqual,
  StrictNotEqual,
  BitwiseAnd,
  BitwiseXor,
  BitwiseOr,
  LogicalAnd,
  LogicalOr,
  NullishCoalesce,
  In,
  Instanceof,
  LessThan,
  GreaterThan,
  LessThanEqual,
  GreaterThanEqual,
  LeftShift,
  SignedRightShift,
  UnsignedRightShift,
}

impl BinaryOp {
  pub fn symbol(self) -> &'static str {
    match self {
      Self::Add => "+",
      Self::Multiply => "*",
      Self::Divide => "/",
      Self::Exponentiate => "**",
      Self::Subtract => "-",
      Self::Remainder => "%",
      Self::Equal => "==",
      Self::NotEqual => "!=",
      Self::StrictEqual => "===",
      Self::StrictNotEqual => "!==",
      Self::BitwiseAnd => "&",
      Self::BitwiseXor => "^",
      Self::BitwiseOr => "|",
      Self::LogicalAnd => "&&",
      Self::LogicalOr => "||",
      Self::NullishCoalesce => "??",
      Self::In => "in",
      Self::Instanceof => "instanceof",
      Self::LessThan => "<",
      Self::GreaterThan => ">",
      Self::LessThanEqual => "<=",
      Self::GreaterThanEqual => ">=",
      Self::LeftShift => "<<",
      Self::SignedRightShift => ">>",
      Self::UnsignedRightShift => ">>>",
    }
  }
}

/// 一元运算符（ES2026 §13.5 UnaryExpression）。`await` 需要 `[Await]` 上下文，尚未支持。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnaryOp {
  Plus,
  Minus,
  LogicalNot,
  BitwiseNot,
  Typeof,
  Void,
  Delete,
}

impl UnaryOp {
  pub fn symbol(self) -> &'static str {
    match self {
      Self::Plus => "+",
      Self::Minus => "-",
      Self::LogicalNot => "!",
      Self::BitwiseNot => "~",
      Self::Typeof => "typeof",
      Self::Void => "void",
      Self::Delete => "delete",
    }
  }
}

/// 赋值运算符（ES2026 §13.15 AssignmentOperator 与逻辑赋值）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssignmentOp {
  Assign,
  Add,
  Subtract,
  Multiply,
  Divide,
  Remainder,
  Exponentiate,
  BitwiseAnd,
  BitwiseOr,
  BitwiseXor,
  LogicalAnd,
  LogicalOr,
  NullishCoalesce,
  LeftShift,
  SignedRightShift,
  UnsignedRightShift,
}

impl AssignmentOp {
  pub fn symbol(self) -> &'static str {
    match self {
      Self::Assign => "=",
      Self::Add => "+=",
      Self::Subtract => "-=",
      Self::Multiply => "*=",
      Self::Divide => "/=",
      Self::Remainder => "%=",
      Self::Exponentiate => "**=",
      Self::BitwiseAnd => "&=",
      Self::BitwiseOr => "|=",
      Self::BitwiseXor => "^=",
      Self::LogicalAnd => "&&=",
      Self::LogicalOr => "||=",
      Self::NullishCoalesce => "??=",
      Self::LeftShift => "<<=",
      Self::SignedRightShift => ">>=",
      Self::UnsignedRightShift => ">>>=",
    }
  }

  /// `&&=`、`||=`、`??=`：左侧必须是 simple，不适用 web-compat（ES2026 §13.15.1）。
  pub fn is_logical(self) -> bool {
    matches!(
      self,
      Self::LogicalAnd | Self::LogicalOr | Self::NullishCoalesce
    )
  }
}

/// An increment or decrement operator and its position relative to the operand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateOp {
  PrefixIncrement,
  PostfixIncrement,
  PrefixDecrement,
  PostfixDecrement,
}

/// A primitive keyword in a TypeScript type annotation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeywordTypeKind {
  String,
  Number,
  Boolean,
}

/// The keyword that introduces a variable declaration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VariableKind {
  /// A `var` declaration.
  Var,
  /// A `let` declaration.
  Let,
  /// A `const` declaration.
  Const,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NodeData {
  Program {
    statements: NodeRange,
  },
  InterfaceDeclaration {
    name: NodeId,
    members: NodeRange,
  },
  PropertySignature {
    name: NodeId,
    ty: NodeId,
  },
  KeywordType {
    kind: KeywordTypeKind,
  },
  FunctionDeclaration {
    name: NodeId,
    parameters: NodeRange,
    body: NodeRange,
  },
  Identifier {
    text: TextRef,
  },
  StringLiteral {
    text: TextRef,
  },
  NumberLiteral {
    value: f64,
  },
  BooleanLiteral {
    value: bool,
  },
  NullLiteral,
  VariableDeclaration {
    kind: VariableKind,
    declarations: NodeRange,
  },
  VariableDeclarator {
    binding: NodeId,
    initializer: Option<NodeId>,
  },
  BinaryExpression {
    operator: BinaryOp,
    left: NodeId,
    right: NodeId,
  },
  ParenthesizedExpression {
    expression: NodeId,
  },
  UnaryExpression {
    operator: UnaryOp,
    argument: NodeId,
  },
  UpdateExpression {
    operator: UpdateOp,
    argument: NodeId,
  },
  ReturnStatement {
    argument: Option<NodeId>,
  },
  /// `object.property`；`property` 是按 IdentifierName 解析的 `Identifier`，可以是保留字。
  StaticMemberExpression {
    object: NodeId,
    property: NodeId,
  },
  /// `object[property]`
  ComputedMemberExpression {
    object: NodeId,
    property: NodeId,
  },
  /// `callee(arguments)`
  CallExpression {
    callee: NodeId,
    arguments: NodeRange,
  },
  /// `expression;`，也表示指令序言中的指令（ES2026 §11.2.1、§14.5）。
  ExpressionStatement {
    expression: NodeId,
  },
  /// `;`（ES2026 §14.4）
  EmptyStatement,
  /// `{ body }`（ES2026 §14.2）
  BlockStatement {
    body: NodeRange,
  },
  /// `left operator right`（ES2026 §13.15）。`left` 是简单赋值目标：标识符、成员访问，
  /// 或非严格代码中 `=`、复合赋值左侧的调用；可以带括号。
  AssignmentExpression {
    operator: AssignmentOp,
    left: NodeId,
    right: NodeId,
  },
  /// `test ? consequent : alternate`（ES2026 §13.14）
  ConditionalExpression {
    test: NodeId,
    consequent: NodeId,
    alternate: NodeId,
  },
  /// `a, b, …`（ES2026 §13.16），至少两项，按源码顺序扁平存放。
  SequenceExpression {
    expressions: NodeRange,
  },
  /// `if (test) consequent else alternate`（ES2026 §14.6），`else` 子句可省略。
  IfStatement {
    test: NodeId,
    consequent: NodeId,
    alternate: Option<NodeId>,
  },
  /// `while (test) body`（ES2026 §14.7.3）
  WhileStatement {
    test: NodeId,
    body: NodeId,
  },
  /// `do body while (test);`（ES2026 §14.7.2）
  DoWhileStatement {
    body: NodeId,
    test: NodeId,
  },
  /// `with (object) body`（ES2026 §14.11），只出现在非严格代码中。
  WithStatement {
    object: NodeId,
    body: NodeId,
  },
  /// `throw argument;`（ES2026 §14.14）
  ThrowStatement {
    argument: NodeId,
  },
  /// `debugger;`（ES2026 §14.16）
  DebuggerStatement,
  /// `break;` 或 `break label;`（ES2026 §14.9）。`label` 是 Identifier 节点。
  BreakStatement {
    label: Option<NodeId>,
  },
  /// `continue;` 或 `continue label;`（ES2026 §14.8）。`label` 是 Identifier 节点。
  ContinueStatement {
    label: Option<NodeId>,
  },
  /// `label: body`（ES2026 §14.13）。`label` 是 Identifier 节点；`a: b: c;` 是两层嵌套。
  LabeledStatement {
    label: NodeId,
    body: NodeId,
  },
  /// `switch (discriminant) { cases }`（ES2026 §14.12）。`cases` 是按源码顺序排列的
  /// SwitchCase 节点，其中至多一个 `default`。
  SwitchStatement {
    discriminant: NodeId,
    cases: NodeRange,
  },
  /// `case test: consequent` 或 `default: consequent`（ES2026 §14.12），`test` 为 `None` 表示
  /// `default`。`consequent` 可以为空，空子句贯穿到下一个子句。
  SwitchCase {
    test: Option<NodeId>,
    consequent: NodeRange,
  },
  /// `try block handler finalizer`（ES2026 §14.15）。`block` 与 `finalizer` 是 BlockStatement
  /// 节点，`handler` 是 CatchClause 节点；二者至少有一个。
  TryStatement {
    block: NodeId,
    handler: Option<NodeId>,
    finalizer: Option<NodeId>,
  },
  /// `catch (param) body` 或省略绑定的 `catch body`（ES2026 §14.15）。`param` 是 Identifier
  /// 节点，`body` 是 BlockStatement 节点。
  CatchClause {
    param: Option<NodeId>,
    body: NodeId,
  },
  /// `for (init; test; update) body`（ES2026 §14.7.4）。`init` 是 VariableDeclaration 节点或
  /// 表达式；三项都可以省略。
  ForStatement {
    init: Option<NodeId>,
    test: Option<NodeId>,
    update: Option<NodeId>,
    body: NodeId,
  },
  /// `for (left in right) body`（ES2026 §14.7.5）。`left` 是只有一个声明符且没有初始值的
  /// VariableDeclaration 节点，或者赋值目标表达式。
  ForInStatement {
    left: NodeId,
    right: NodeId,
    body: NodeId,
  },
  /// `for (left of right) body`（ES2026 §14.7.5），`left` 与 ForInStatement 相同。
  ForOfStatement {
    left: NodeId,
    right: NodeId,
    body: NodeId,
  },
}

// 扁平 AST 的每个节点都存一份 NodeData，最大的变体决定所有节点的大小。
// 新字段放不下时改用子节点或 extras 保存，不要放宽这条断言。
const _: () = assert!(std::mem::size_of::<NodeData>() <= 24);

/// Owns no source bytes. The caller must keep `source` and `arena` alive.
/// `node_data[id]` and `node_spans[id]` refer to the same node.
///
/// AST 的深度没有上限：[`ParseOptions::max_nesting_depth`](crate::ParseOptions::max_nesting_depth)
/// 只限制解析器自身的递归，`1 + 1 + …` 这样的左结合长链会形成同样深的左子树。
/// 递归遍历 AST 的使用方须自行限制深度（参照 [`NodeTree::max_depth`]），或改用显式栈。
#[derive(Debug)]
pub struct Ast<'src, 'arena> {
  /// 源码的引用
  source: &'src str,
  /// 节点的类型和内容，例如变量声明、二元表达式、字符串字面量
  node_data: ArenaVec<'arena, NodeData>,
  /// 该节点在源代码中的位置，`Span { start, end }` 是字节范围，`end` 不包含在内
  node_spans: ArenaVec<'arena, Span>,
  /// 存放长度不固定的子节点列表
  /// 例如一个函数可能有多个参数；函数节点里不直接放一个独立的 Vec，而是保存：NodeRange { start, len }
  /// 它指向 extras 中连续的一段，里面的每个 NodeId 再指向具体节点
  /// 例如下标为 3 的 NodeId 对应 node_data[3] 和 node_spans[3]
  extras: ArenaVec<'arena, NodeId>,
  /// 存放需要额外保存的 UTF-8 文本，比如经过转义解码的字符串
  string_pool: ArenaString<'arena>,
  /// 记录整棵树的根节点。解析完成前可以是 None；完成后设为根节点的 ID
  root: Option<NodeId>,
}

impl<'src, 'arena> Ast<'src, 'arena> {
  /// 按源码长度预留节点和子节点列表的容量。
  ///
  /// 这几个数组在同一个 arena 里交替增长，bumpalo 只能原地扩展最后一次分配，其余数组每次扩容
  /// 都要另分配一块并复制，旧块要等 arena 释放才回收。预留容量减少了扩容次数。
  ///
  /// 估算值：每 4 字节源码一个节点、每 16 字节一个子节点编号。`bench_parse` 的四组输入每字节
  /// 约有 0.22–0.42 个节点；预留后解析一次的 `Bump::allocated_bytes()` 从 33.6 MB 降到 16.0 MB
  /// （`var a = b + c * d;` × 20 000）、从 16.8 MB 降到 9.0 MB 和 8.8 MB（转义名称、接口），
  /// 解析耗时变化在 ±1% 的运行波动内。代价是注释多、节点稀疏的源码会多占内存：预留量约为每字节
  /// 源码 8.25 字节（节点数据 24 字节加 Span 8 字节，按每 4 字节一个节点计；再加子节点编号）。
  pub(crate) fn new(source: &'src str, arena: &'arena Bump) -> Self {
    let nodes = source.len() / 4;
    Self {
      source,
      node_data: ArenaVec::with_capacity_in(nodes, arena),
      node_spans: ArenaVec::with_capacity_in(nodes, arena),
      extras: ArenaVec::with_capacity_in(source.len() / 16, arena),
      string_pool: ArenaString::new_in(arena),
      root: None,
    }
  }
  pub fn source(&self) -> &'src str {
    self.source
  }
  /// 根节点 `Program` 的编号。
  ///
  /// # Panics
  ///
  /// 解析完成前调用会 panic；[`crate::parse`] 返回的 AST 总有根节点。
  pub fn root(&self) -> NodeId {
    self.root.expect("parse must have completed")
  }
  pub(crate) fn set_root(&mut self, id: NodeId) {
    self.root = Some(id);
  }
  /// 节点总数。即使源码为空，解析结果也至少包含 `Program` 根节点。
  pub fn node_count(&self) -> usize {
    self.node_data.len()
  }
  /// 节点的类型和内容。
  ///
  /// # Panics
  ///
  /// `id` 不属于这棵 AST 时 panic。
  #[inline]
  pub fn data(&self, id: NodeId) -> NodeData {
    self.node_data[id.index() as usize]
  }
  /// 节点在源码中的字节范围。
  ///
  /// # Panics
  ///
  /// `id` 不属于这棵 AST 时 panic。
  #[inline]
  pub fn span(&self, id: NodeId) -> Span {
    self.node_spans[id.index() as usize]
  }
  /// `span` 覆盖的源码原文。
  ///
  /// # Panics
  ///
  /// `span` 越出源码或不落在 UTF-8 字符边界上时 panic。
  pub fn source_text(&self, span: Span) -> &'src str {
    &self.source[span.start as usize..span.end as usize]
  }
  /// 名称或字符串的文本：不含转义时是源码原文，含转义时是解码后的值。
  ///
  /// # Panics
  ///
  /// `reference` 不属于这棵 AST 时可能 panic。
  ///
  /// 跨模块的高频短函数，显式内联：未标注时，加入 `for` 语句后的 codegen 划分让参数查重排序的比较
  /// 闭包不再内联它，`bench_parse` 共有场景的 Callgrind 解析 Ir 多出约 1100 万。
  #[inline]
  pub fn text(&self, reference: TextRef) -> &str {
    match reference {
      TextRef::Source(span) => self.source_text(span),
      TextRef::Pool { start, len } => {
        let start = start as usize;
        &self.string_pool[start..start + len as usize]
      }
    }
  }
  /// Identifier 节点的名称：不含转义时是源码原文，含转义时是解码后的值。
  ///
  /// 绑定名、标签和参数在解析器里都是 Identifier 节点，查重和早期错误统一经这里取名称。
  ///
  /// # Panics
  ///
  /// `id` 不是 Identifier 节点时 panic。
  #[inline]
  pub(crate) fn identifier_name(&self, id: NodeId) -> &str {
    match self.data(id) {
      NodeData::Identifier { text } => self.text(text),
      other => unreachable!("expected an identifier, got {other:?}"),
    }
  }
  /// 一段子节点列表，例如 `Program` 的语句或函数的参数。
  ///
  /// # Panics
  ///
  /// `range` 不属于这棵 AST 时 panic。
  #[inline]
  pub fn children(&self, range: NodeRange) -> &[NodeId] {
    let s = range.start as usize;
    &self.extras[s..s + range.len as usize]
  }

  /// 最后加入的节点。只供诊断冷路径使用，由节点数算出，不另存字段。
  pub(crate) fn last_node(&self) -> Option<NodeId> {
    let index = self.node_data.len().checked_sub(1)?;
    u32::try_from(index).ok().map(NodeId::new)
  }

  /// 添加节点数据、节点span信息
  ///
  /// 每个节点调用一次。不加 `#[inline]` 时能否内联取决于 codegen unit 的划分：加入成员访问和
  /// 调用时，仅给 `NodeData` 增加变体就改变了划分，`identifier` 和二元表达式改为真正调用它。
  /// release 构建下把 `var a = b + c * d;` × 20 000 绑定到同一核心交替运行、取 200 次采样的
  /// 最小值：JavaScript 从 6.519 ms 回到 6.118 ms（改前 6.127 ms），TypeScript 从 6.376 ms
  /// 降到 6.124 ms（改前 5.919 ms）。
  #[inline]
  pub(crate) fn add_node(&mut self, data: NodeData, span: Span) -> NodeId {
    let index = u32::try_from(self.node_data.len())
      .ok()
      .filter(|&index| index < u32::MAX)
      .expect("AST node count must stay below u32::MAX");
    let id = NodeId::new(index);
    self.node_data.push(data);
    self.node_spans.push(span);
    id
  }
  /// Append a finished child list contiguously; never interleave nested lists.
  pub(crate) fn add_children(&mut self, list: &[NodeId]) -> NodeRange {
    let start = u32::try_from(self.extras.len()).expect("extras offset must fit u32");
    let len = u32::try_from(list.len()).expect("extras length must fit u32");
    self.extras.extend_from_slice(list);
    NodeRange { start, len }
  }
  /// 把 `write` 追加到字符串池的文本作为一段池文本返回。
  ///
  /// 只用于含转义、需要解码的名称和字符串；其余文本直接引用源码。
  pub(crate) fn intern_with(&mut self, write: impl FnOnce(&mut ArenaString<'arena>)) -> TextRef {
    let offset = |value: usize| u32::try_from(value).expect("string pool must fit u32");
    let start = self.string_pool.len();
    write(&mut self.string_pool);
    TextRef::Pool {
      start: offset(start),
      len: offset(self.string_pool.len() - start),
    }
  }
  pub(crate) fn node_data(&self) -> &[NodeData] {
    &self.node_data
  }
  pub(crate) fn node_spans(&self) -> &[Span] {
    &self.node_spans
  }
  pub(crate) fn extras(&self) -> &[NodeId] {
    &self.extras
  }
  pub(crate) fn pool(&self) -> &[u8] {
    self.string_pool.as_bytes()
  }
}
