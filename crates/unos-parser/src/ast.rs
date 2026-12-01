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
  /// 开始位置，从0开始
  pub start: u32,
  /// 结束为止，并不包含end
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
  pub(crate) const fn from_source_offsets(start: usize, end: usize) -> Self {
    debug_assert!(end <= u32::MAX as usize, "source offset must fit u32");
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

/// 声明一个运算符或种类枚举，同时生成 `symbol()`（源码写法或显示名）和 wire 编码。
///
/// 编码从 1 开始，0 保留给未使用的 payload 字。编码是对外契约，与 README 的 wire 表一致；
/// `js/read.mjs` 的编码表由测试从 `WIRE_CODES` 生成。
macro_rules! wire_enum {
  (
    $(#[$meta:meta])*
    pub enum $name:ident {
      $($(#[$variant_meta:meta])* $variant:ident = $code:literal => $symbol:literal),* $(,)?
    }
  ) => {
    $(#[$meta])*
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum $name {
      $($(#[$variant_meta])* $variant),*
    }

    impl $name {
      pub fn symbol(self) -> &'static str {
        match self {
          $(Self::$variant => $symbol),*
        }
      }

      #[inline]
      pub(crate) const fn wire_code(self) -> u32 {
        match self {
          $(Self::$variant => $code),*
        }
      }

      /// 全部 `(wire 编码, symbol)`，按编码排列。
      #[cfg(test)]
      pub(crate) const WIRE_CODES: &[(u32, &str)] = &[$(($code, $symbol)),*];
    }
  };
}

wire_enum! {
  pub enum BinaryOp {
    Add = 1 => "+",
    Multiply = 2 => "*",
    Divide = 3 => "/",
    Exponentiate = 4 => "**",
    Subtract = 5 => "-",
    Remainder = 6 => "%",
    Equal = 7 => "==",
    NotEqual = 8 => "!=",
    StrictEqual = 9 => "===",
    StrictNotEqual = 10 => "!==",
    BitwiseAnd = 11 => "&",
    BitwiseXor = 12 => "^",
    BitwiseOr = 13 => "|",
    LogicalAnd = 14 => "&&",
    LogicalOr = 15 => "||",
    NullishCoalesce = 16 => "??",
    In = 17 => "in",
    Instanceof = 18 => "instanceof",
    LessThan = 19 => "<",
    GreaterThan = 20 => ">",
    LessThanEqual = 21 => "<=",
    GreaterThanEqual = 22 => ">=",
    LeftShift = 23 => "<<",
    SignedRightShift = 24 => ">>",
    UnsignedRightShift = 25 => ">>>",
  }
}

wire_enum! {
  /// 一元运算符（ES2026 §13.5 UnaryExpression）。`await` 需要 `[Await]` 上下文，尚未支持。
  pub enum UnaryOp {
    Plus = 1 => "+",
    Minus = 2 => "-",
    LogicalNot = 3 => "!",
    BitwiseNot = 4 => "~",
    Typeof = 5 => "typeof",
    Void = 6 => "void",
    Delete = 7 => "delete",
  }
}

wire_enum! {
  /// 赋值运算符（ES2026 §13.15 AssignmentOperator 与逻辑赋值）。
  pub enum AssignmentOp {
    Assign = 1 => "=",
    Add = 2 => "+=",
    Subtract = 3 => "-=",
    Multiply = 4 => "*=",
    Divide = 5 => "/=",
    Remainder = 6 => "%=",
    Exponentiate = 7 => "**=",
    BitwiseAnd = 8 => "&=",
    BitwiseOr = 9 => "|=",
    BitwiseXor = 10 => "^=",
    LogicalAnd = 11 => "&&=",
    LogicalOr = 12 => "||=",
    NullishCoalesce = 13 => "??=",
    LeftShift = 14 => "<<=",
    SignedRightShift = 15 => ">>=",
    UnsignedRightShift = 16 => ">>>=",
  }
}

impl AssignmentOp {
  /// `&&=`、`||=`、`??=`：左侧必须是 simple，不适用 web-compat（ES2026 §13.15.1）。
  pub fn is_logical(self) -> bool {
    matches!(
      self,
      Self::LogicalAnd | Self::LogicalOr | Self::NullishCoalesce
    )
  }
}

wire_enum! {
  /// An increment or decrement operator and its position relative to the operand.
  pub enum UpdateOp {
    PrefixIncrement = 1 => "prefix ++",
    PostfixIncrement = 2 => "postfix ++",
    PrefixDecrement = 3 => "prefix --",
    PostfixDecrement = 4 => "postfix --",
  }
}

wire_enum! {
  /// A primitive keyword in a TypeScript type annotation.
  pub enum KeywordTypeKind {
    String = 1 => "string",
    Number = 2 => "number",
    Boolean = 3 => "boolean",
  }
}

wire_enum! {
  /// The keyword that introduces a variable declaration.
  pub enum VariableKind {
    /// A `var` declaration.
    Var = 1 => "var",
    /// A `let` declaration.
    Let = 2 => "let",
    /// A `const` declaration.
    Const = 3 => "const",
  }
}

wire_enum! {
  /// 对象字面量或对象模式中一项的形式（见 [`NodeData::Property`]）。
  pub enum PropertyKind {
    /// `key: value`
    Init = 1 => "init",
    /// `key`，或模式中带默认值的 `key = value`
    Shorthand = 2 => "shorthand",
    /// `key() {}`，包括 `async key() {}`
    Method = 3 => "method",
    /// `get key() {}`
    Get = 4 => "get",
    /// `set key(value) {}`
    Set = 5 => "set",
  }
}

wire_enum! {
  /// class 中方法的种类（见 [`NodeData::MethodDefinition`]）。
  pub enum MethodKind {
    /// `constructor() {}`（ES2026 §15.7.1 的 ConstructorMethod）
    Constructor = 1 => "constructor",
    /// `key() {}`，包括 `async`、generator 方法
    Method = 2 => "method",
    /// `get key() {}`
    Get = 3 => "get",
    /// `set key(value) {}`
    Set = 4 => "set",
  }
}

/// 声明一组打包为一个字节的布尔修饰符。
///
/// wire 中写作一个字的位掩码；各位的编号是对外契约，与 README 的 wire 表一致，
/// `js/read.mjs` 的位名表由测试从 `WIRE_BITS` 生成。`Debug` 打印已设置的位名，例如
/// `FunctionFlags[async | generator]`。
macro_rules! bit_flags {
  (
    $(#[$meta:meta])*
    pub struct $name:ident {
      $($(#[$bit_meta:meta])* $bit:ident = $value:literal => $symbol:literal),* $(,)?
    }
  ) => {
    $(#[$meta])*
    #[derive(Clone, Copy, Default, PartialEq, Eq)]
    pub struct $name(u8);

    impl $name {
      /// 没有修饰符。
      pub const NONE: Self = Self(0);
      $($(#[$bit_meta])* pub const $bit: Self = Self($value);)*

      /// 全部 `(位掩码, 名称)`，按位排列。
      pub(crate) const WIRE_BITS: &[(u32, &str)] = &[$(($value, $symbol)),*];

      #[inline]
      #[must_use]
      pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
      }

      #[inline]
      #[must_use]
      pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
      }

      #[inline]
      pub(crate) const fn wire_bits(self) -> u32 {
        self.0 as u32
      }
    }

    impl std::fmt::Debug for $name {
      fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(concat!(stringify!($name), "["))?;
        let mut names = Self::WIRE_BITS
          .iter()
          .filter(|&&(bit, _)| self.wire_bits() & bit != 0)
          .map(|&(_, name)| name);
        if let Some(first) = names.next() {
          f.write_str(first)?;
          for name in names {
            write!(f, " | {name}")?;
          }
        }
        f.write_str("]")
      }
    }
  };
}

bit_flags! {
  /// 函数的布尔修饰符。
  pub struct FunctionFlags {
    /// `async` 函数或 async 箭头函数。
    ASYNC = 1 => "async",
    /// generator：`function*`、`async function*` 与 generator 方法（ES2026 §15.5、§15.6）。
    GENERATOR = 2 => "generator",
  }
}

impl FunctionFlags {
  /// 函数是否为 `async`。
  #[inline]
  #[must_use]
  pub const fn is_async(self) -> bool {
    self.contains(Self::ASYNC)
  }

  /// 函数是否为 generator。
  #[inline]
  #[must_use]
  pub const fn is_generator(self) -> bool {
    self.contains(Self::GENERATOR)
  }
}

bit_flags! {
  /// class 元素（[`NodeData::MethodDefinition`]、[`NodeData::PropertyDefinition`]）的布尔修饰符。
  /// 以后 TypeScript 的 `readonly`、`abstract`、`override`、`declare`、`accessor`、可选与确定赋值
  /// 标记和可访问性都追加在这里。
  pub struct ClassElementFlags {
    /// `static` 成员。
    STATIC = 1 => "static",
    /// 计算属性名 `[expression]`。
    COMPUTED = 2 => "computed",
  }
}

impl ClassElementFlags {
  /// 是否为 `static` 成员。
  #[inline]
  #[must_use]
  pub const fn is_static(self) -> bool {
    self.contains(Self::STATIC)
  }

  /// 属性名是否为计算属性名。
  #[inline]
  #[must_use]
  pub const fn is_computed(self) -> bool {
    self.contains(Self::COMPUTED)
  }
}

/// 由 [`crate::nodes`] 的清单生成 [`NodeData`]。
macro_rules! define_node_data {
  (
    $(
      $(#[$meta:meta])*
      $name:ident = $tag:literal $({ $($field:ident : $ty:ty),* $(,)? })?
    ),* $(,)?
  ) => {
    /// 节点的类型和内容。字段顺序与 wire payload 一致。
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub enum NodeData {
      $(
        $(#[$meta])*
        $name $({ $($field: $ty),* })?,
      )*
    }
  };
}

crate::nodes::for_each_node!(define_node_data);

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
  /// 原地改写节点的内容，Span 不变。cover grammar 把字面量改写为解构模式时使用。
  pub(crate) fn set_data(&mut self, id: NodeId, data: NodeData) {
    self.node_data[id.index() as usize] = data;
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
