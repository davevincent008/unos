use super::walk::Role;
use crate::ast::{Ast, NodeId};
use crate::parser::{names::name_hash, scope::WRAPPER_PARAMETERS};
use std::{
  collections::HashMap,
  hash::{BuildHasherDefault, Hash, Hasher},
  mem::size_of,
  num::NonZeroU32,
};

/// 所属语法树中的词法作用域，按前序编号。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ScopeId(NonZeroU32);

impl ScopeId {
  fn new(index: usize) -> Self {
    // 每个作用域至少消耗一个源码字节。零值留给 Option<ScopeId>。
    let encoded = u32::try_from(index + 1).expect("scope count fits u32");
    Self(NonZeroU32::new(encoded).expect("scope count fits u32"))
  }

  pub const fn index(self) -> usize {
    (self.0.get() - 1) as usize
  }
}

/// 变量查找时跨越的作用域边界。参数环境与函数体分开，支持默认参数中的引用。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ScopeKind {
  Program,
  Block,
  For,
  Switch,
  Catch,
  CatchBody,
  FunctionName,
  /// class 的作用域：类表达式的名称、`extends` 子句与类体。
  Class,
  /// class 的 static 块：与函数体一样是 var 作用域。
  StaticBlock,
  Function,
  Arrow,
  FunctionBody,
  With,
  /// TypeScript 模块声明（`namespace N {}`、`module "m" {}`、`global {}`）的体：与函数一样是 var
  /// 作用域，其中的函数声明是 var 名。点分名称的每一层各有一个作用域。
  Namespace,
}

#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct Scope {
  pub owner: NodeId,
  pub parent: Option<ScopeId>,
  pub kind: ScopeKind,
}

/// TypeScript 的接口声明和运行时变量使用不同的名称空间。
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
#[non_exhaustive]
#[repr(u8)]
pub enum NameSpace {
  Value,
  Type,
}

/// 一个绑定在 [`Semantic::symbols`] 中的编号。编号相同就是同一个绑定。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SymbolId(NonZeroU32);

impl SymbolId {
  fn new(index: usize) -> Self {
    // 每个绑定都对应不同的声明，或是有引用的隐式 `arguments`，个数不超过名称数。
    let encoded = u32::try_from(index + 1).expect("symbol count fits u32");
    Self(NonZeroU32::new(encoded).expect("symbol count fits u32"))
  }

  pub const fn index(self) -> usize {
    (self.0.get() - 1) as usize
  }
}

/// 绑定的来源，决定 [`Symbol::node`] 指向什么。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SymbolKind {
  /// 显式声明，以其中最早的声明的标识符节点表示。
  Declaration,
  /// 该函数隐式的 `arguments` 绑定；[`SourceType::CommonJs`](crate::SourceType::CommonJs) 的顶层也有，属于
  /// 包装函数。函数没有形参表达式，也没有同名的形参、函数声明或词法声明时，`var arguments` 不另建绑定，
  /// 声明自身与引用都是这个结果（ES2026 §10.2.11）。
  ImplicitArguments,
  /// 非严格代码中的块级函数声明在函数或全局作用域中另有的 var 绑定（Annex B.3.2，ES2026
  /// §10.2.11、§16.1.7），以其中最早的函数名节点表示。块内的引用绑定到该节点的
  /// [`Self::Declaration`]，两者是不同的绑定。作用域中已有同名 var 或函数声明时共用其绑定，
  /// 不另建。
  HoistedFunction,
}

/// 文件中的一个绑定。没有引用的隐式 `arguments` 不列出。
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct Symbol {
  /// 声明的标识符节点；[`SymbolKind::ImplicitArguments`] 是所属的函数节点，CommonJS 的顶层则是 `Program`。
  pub node: NodeId,
  pub scope: ScopeId,
  pub space: NameSpace,
  pub kind: SymbolKind,
}

/// 声明及引用只涉及当前文件。with 可能在运行时截获一次名称查找。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum BindingResolution {
  Symbol(SymbolId),
  Unresolved,
  DynamicWith,
}

/// 一处出现对它所解析到的绑定的读写。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
  /// 声明自身没有写入：没有初始值的变量，以及形参、catch 参数、函数、class、import 等。
  None,
  /// 包括 `typeof x`、`delete x` 与 `export { x }`。
  Read,
  /// `x = …`、解构赋值与 for-in/of 的目标，以及带初始值或位于 for-in/of 头部的变量声明。
  Write,
  /// 复合赋值（含 `&&=`、`||=`、`??=`）与 `++`、`--`。
  ReadWrite,
}

impl Access {
  #[inline]
  #[must_use]
  pub const fn is_read(self) -> bool {
    matches!(self, Self::Read | Self::ReadWrite)
  }
  #[inline]
  #[must_use]
  pub const fn is_write(self) -> bool {
    matches!(self, Self::Write | Self::ReadWrite)
  }
}

/// 一个标识符出现的位置及其在本文件中的绑定。
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct Name {
  pub node: NodeId,
  /// 声明实际绑定的作用域，或引用发生的作用域。
  pub scope: ScopeId,
  pub space: NameSpace,
  /// 是否为声明。声明的 `resolution` 是它所声明的绑定，`var arguments` 可能是隐式绑定，见
  /// [`SymbolKind::ImplicitArguments`]。
  pub is_declaration: bool,
  /// 对 `resolution` 所指绑定的读写，另见 [`Semantic::implicit_writes`]。`with` 中的
  /// `var x = 1` 可能在运行时写入对象的属性，这里仍记为写入 `x`。
  pub access: Access,
  pub resolution: BindingResolution,
}

const _: () = assert!(size_of::<Name>() <= 20);

/// 模型中的节点编号只属于传给 `analyze` 的那棵树。
#[derive(Debug, Default)]
pub struct Semantic {
  scopes: Vec<Scope>,
  names: Vec<Name>,
  name_by_node: Vec<u32>,
  symbols: Vec<Symbol>,
  /// 绑定与写入它的名称在 `names` 中的下标，按下标排序。
  implicit_writes: Vec<(SymbolId, usize)>,
}

impl Semantic {
  pub fn scopes(&self) -> &[Scope] {
    &self.scopes
  }
  pub fn scope(&self, id: ScopeId) -> Option<&Scope> {
    self.scopes.get(id.index())
  }
  /// 按语法树遍历顺序列出声明和引用，静态属性名与语句标签不参加名称绑定。
  pub fn names(&self) -> &[Name] {
    &self.names
  }
  /// 查询本树的声明或引用。其他节点返回 None。
  pub fn name(&self, node: NodeId) -> Option<&Name> {
    let idx = *self.name_by_node.get(node.index() as usize)?;
    self.names.get(idx as usize)
  }
  /// 列出全部绑定，下标即 [`SymbolId::index`]。绑定按作用域前序编号，同一作用域内的次序不作保证；
  /// 隐式 `arguments` 可能排在内层作用域的绑定之后。
  pub fn symbols(&self) -> &[Symbol] {
    &self.symbols
  }
  pub fn symbol(&self, id: SymbolId) -> Option<&Symbol> {
    self.symbols.get(id.index())
  }
  /// 文件内没有绑定的引用，通常是全局变量。同一名称每次出现都列出；`with` 中可能取自对象的引用
  /// 是 [`BindingResolution::DynamicWith`]，不在其中。
  pub fn unresolved(&self) -> impl Iterator<Item = &Name> {
    self
      .names
      .iter()
      .filter(|name| name.resolution == BindingResolution::Unresolved)
  }
  /// 声明对另一个绑定的写入，按遍历顺序给出被写入的绑定与执行写入的声明：
  ///
  /// - 块级函数声明求值时写入函数或全局作用域的同名 var 绑定（Annex B.3.2）；
  /// - `catch (e) { var e = 1; }` 的初始值写入 catch 参数（Annex B.3.4），这个声明的
  ///   [`Name::access`] 因而是 [`Access::None`]。
  pub fn implicit_writes(&self) -> impl Iterator<Item = (SymbolId, &Name)> {
    self
      .implicit_writes
      .iter()
      .map(|&(symbol, name)| (symbol, &self.names[name]))
  }
  /// 返回模型保留的索引和记录的缓冲容量（字节）。
  pub fn capacity_bytes(&self) -> usize {
    self.scopes.capacity() * size_of::<Scope>()
      + self.names.capacity() * size_of::<Name>()
      + self.name_by_node.capacity() * size_of::<u32>()
      + self.symbols.capacity() * size_of::<Symbol>()
      + self.implicit_writes.capacity() * size_of::<(SymbolId, usize)>()
  }
}

/// 从绑定查询它的全部声明与引用。
///
/// [`super::analyze`] 不建立它，需要时由 [`Self::new`] 以线性时间建立。
///
/// ```
/// use bumpalo::Bump;
/// use unos_parser::{ParseOptions, semantic, syntax};
///
/// let arena = Bump::new();
/// let parsed = syntax::parse("let a = 1; a++; a;", &arena, ParseOptions::default())?;
/// let model = semantic::analyze(&parsed, semantic::AnalyzeOptions::default())?;
/// let semantic::BindingResolution::Symbol(a) = model.names()[0].resolution else {
///   unreachable!()
/// };
/// let index = semantic::SymbolIndex::new(&model);
/// assert_eq!(index.names(a).count(), 3);
/// assert_eq!(index.names(a).filter(|name| name.access.is_write()).count(), 2);
/// # Ok::<(), unos_parser::ParseError>(())
/// ```
#[derive(Debug)]
pub struct SymbolIndex<'m> {
  model: &'m Semantic,
  /// 绑定 `i` 的名称是 `items[starts[i]..starts[i + 1]]`。
  starts: Vec<usize>,
  items: Vec<u32>,
}

impl<'m> SymbolIndex<'m> {
  #[must_use]
  pub fn new(model: &'m Semantic) -> Self {
    // 先在 `i + 2` 处计数，前缀和后 `starts[i + 1]` 是绑定 i 的起点，填充时前移到终点。
    let mut starts = vec![0; model.symbols.len() + 2];
    for_each_symbol_name(model, |symbol, _| starts[symbol.index() + 2] += 1);
    let mut total = 0;
    for start in &mut starts {
      total += *start;
      *start = total;
    }
    let mut items = vec![0; total];
    for_each_symbol_name(model, |symbol, name| {
      let next = &mut starts[symbol.index() + 1];
      items[*next] = name;
      *next += 1;
    });
    Self {
      model,
      starts,
      items,
    }
  }
  /// 按遍历顺序列出绑定的声明、引用与隐式写入。`resolution` 不是 `id` 的名称是
  /// [`Semantic::implicit_writes`] 中的写入，它的 [`Name::access`] 属于另一个绑定。
  ///
  /// # Panics
  /// `id` 来自另一个模型时可能越界。
  pub fn names(&self, id: SymbolId) -> impl Iterator<Item = &'m Name> {
    let model = self.model;
    self.items[self.starts[id.index()]..self.starts[id.index() + 1]]
      .iter()
      .map(move |&name| &model.names[name as usize])
  }
}

/// 按遍历顺序给出各绑定的名称下标，隐式写入也在其中。
fn for_each_symbol_name(model: &Semantic, mut f: impl FnMut(SymbolId, u32)) {
  let mut writes = model.implicit_writes.iter().peekable();
  // 名称下标在 u32 以内，见 `Builder::finish`。
  for (i, (name, index)) in model.names.iter().zip(0u32..).enumerate() {
    if let BindingResolution::Symbol(symbol) = name.resolution {
      f(symbol, index);
    }
    while let Some(&(symbol, _)) = writes.next_if(|&&(_, name)| name == i) {
      f(symbol, index);
    }
  }
}

/// 名称链的末尾。链中存 `names` 与 `occurrences` 的下标；每个名称占一个 AST 节点，节点编号是
/// u32，所以下标也在 u32 以内。这个值总是越界，循环用 `get` 取名称时一并判断是否到了末尾。
const END: u32 = u32::MAX;

#[derive(Clone, Copy)]
struct ScopeState {
  /// 最后一个后代作用域的下标加一；作用域尚未结束时为 0。
  end: u32,
  var_scope: ScopeId,
  arguments: Option<ScopeId>,
  with_scope: Option<ScopeId>,
  parameter_expressions: bool,
  /// 有名为 `arguments` 的形参或函数声明，`var arguments` 因而不与隐式绑定共用。CommonJS 的顶层还包括
  /// 词法声明：它与 var 在同一个作用域中，不像函数那样分成两层。
  own_arguments: bool,
  /// 最后出现的名称的下标，没有名称时是 [`END`]。
  first: u32,
}

/// 名称表的键：名称空间与解码后的名称，散列值预先用 [`name_hash`] 算好。
///
/// 每个标识符出现一次就查一次表。标准库的 SipHash 要分别写入枚举判别值、字符串字节和结束标记，
/// 占 `analyze` 指令数的约四成；这里只把预先算好的 64 位散列交给 [`PassThrough`]。
#[derive(Clone, Copy, PartialEq, Eq)]
struct SpellingKey<'tree> {
  hash: u64,
  space: NameSpace,
  text: &'tree str,
}

impl<'tree> SpellingKey<'tree> {
  #[inline]
  fn new(space: NameSpace, text: &'tree str) -> Self {
    // 两个名称空间的同名键落在不同的位置；相等仍由 `space` 与 `text` 判断。
    let hash = name_hash(text) ^ (space as u64);
    Self { hash, space, text }
  }
}

impl Hash for SpellingKey<'_> {
  #[inline]
  fn hash<H: Hasher>(&self, state: &mut H) {
    state.write_u64(self.hash);
  }
}

/// 只接收 [`SpellingKey`] 预先算好的散列。乘法散列的低位混合较弱，而 `HashMap` 用低位选桶、
/// 高 7 位作控制字节，所以输出前循环移位，把混合充分的高位也带到低位（同 rustc-hash 2 的
/// `finish`）。
#[derive(Default)]
struct PassThrough(u64);

impl Hasher for PassThrough {
  #[inline]
  fn write(&mut self, _bytes: &[u8]) {
    unreachable!("SpellingKey writes its precomputed hash with write_u64");
  }
  #[inline]
  fn write_u64(&mut self, hash: u64) {
    self.0 = hash;
  }
  #[inline]
  fn finish(&self) -> u64 {
    self.0.rotate_left(26)
  }
}

/// 按前序扫描作用域时，各名称当前可见的绑定。绑定按水位记录，离开作用域时恢复外层绑定。
struct Visible<T> {
  bindings: Vec<Option<(ScopeId, T)>>,
  restore: Vec<(usize, Option<(ScopeId, T)>)>,
  /// 未结束的作用域：结束位置与进入时的 `restore` 长度。
  open: Vec<(usize, usize)>,
}

impl<T: Copy> Visible<T> {
  fn new(spellings: usize) -> Self {
    Self {
      bindings: vec![None; spellings],
      restore: Vec::new(),
      open: Vec::new(),
    }
  }
  /// 离开在 `index` 之前结束的作用域，进入作用域 `index`。
  #[inline(always)]
  fn enter(&mut self, index: usize, end: usize) {
    while let Some(&(end, mark)) = self.open.last()
      && end <= index
    {
      for (spelling, previous) in self.restore.drain(mark..).rev() {
        self.bindings[spelling] = previous;
      }
      self.open.pop();
    }
    self.open.push((end, self.restore.len()));
  }
  /// `spelling` 在作用域 `scope` 自身中的绑定，不含外层的。
  #[inline(always)]
  fn bound_in(&self, spelling: usize, scope: ScopeId) -> Option<T> {
    self.bindings[spelling]
      .filter(|&(id, _)| id == scope)
      .map(|(_, value)| value)
  }
  #[inline(always)]
  fn bind(&mut self, spelling: usize, scope: ScopeId, value: T) {
    let binding = &mut self.bindings[spelling];
    if binding.is_none_or(|(id, _)| id != scope) {
      self.restore.push((spelling, *binding));
    }
    *binding = Some((scope, value));
  }
}

struct Occurrence {
  spelling: u32,
  role: Role,
  /// 同一作用域中上一个名称的下标，或 [`END`]。
  next: u32,
}

// 每个名称、作用域各写一份；直接用 `usize` 与 `Option<usize>` 时是 24 与 40 字节。
const _: () = assert!(size_of::<Occurrence>() <= 12 && size_of::<ScopeState>() <= 24);

impl Occurrence {
  #[inline(always)]
  fn spelling(&self) -> usize {
    self.spelling as usize
  }
}

/// 尚未离开的简单 catch 参数。
struct CatchParameter {
  scope: ScopeId,
  spelling: u32,
  name: usize,
}

#[derive(Default)]
pub(super) struct Builder<'tree> {
  model: Semantic,
  current: Option<ScopeId>,
  states: Vec<ScopeState>,
  // 借用 AST 的解码名称。固定散列让同一构建的 Callgrind 指令计数可以复测。
  spellings: HashMap<SpellingKey<'tree>, u32, BuildHasherDefault<PassThrough>>,
  occurrences: Vec<Occurrence>,
  /// 适用 Annex B.3.2 的块级函数名在 `occurrences` 中的下标。
  block_functions: Vec<usize>,
  catch_parameters: Vec<CatchParameter>,
  /// 写入 catch 参数的 var 声明：`(catch 参数, 声明)`，都是 `names` 中的下标。
  catch_writes: Vec<(usize, usize)>,
  /// 见 [`Self::wrap_program`]。
  wrapped: bool,
}

impl<'tree> Builder<'tree> {
  /// 按节点数预留各数组：每个名称、作用域都对应不同的节点，节点数是它们的上界。多数文件的名称
  /// 与作用域远少于节点，未写入的容量不占物理页；[`Self::finish`] 把保留的数组收缩到实际长度。
  pub fn new(nodes: usize) -> Self {
    let mut builder = Self::default();
    builder.model.names.reserve_exact(nodes);
    builder.occurrences.reserve_exact(nodes);
    builder.model.scopes.reserve_exact(nodes);
    builder.states.reserve_exact(nodes);
    builder
  }
  fn current(&self) -> ScopeId {
    self.current.expect("walk is inside the program scope")
  }
  pub fn enter(&mut self, owner: NodeId, kind: ScopeKind) {
    let id = ScopeId::new(self.states.len());
    let parent = self.current.map(|id| self.states[id.index()]);
    let var_scope = match (kind, parent) {
      (
        ScopeKind::Function | ScopeKind::Arrow | ScopeKind::StaticBlock | ScopeKind::Namespace,
        _,
      )
      | (_, None) => id,
      (ScopeKind::FunctionBody, Some(p)) if p.parameter_expressions => id,
      (_, Some(p)) => p.var_scope,
    };
    self.states.push(ScopeState {
      end: 0,
      var_scope,
      // static 块中没有可用的 `arguments`（JavaScript 是早期错误）。
      arguments: match kind {
        ScopeKind::Function => Some(id),
        ScopeKind::StaticBlock => None,
        _ => parent.and_then(|p| p.arguments),
      },
      with_scope: if kind == ScopeKind::With {
        Some(id)
      } else {
        parent.and_then(|p| p.with_scope)
      },
      parameter_expressions: false,
      own_arguments: false,
      first: END,
    });
    self.model.scopes.push(Scope {
      owner,
      parent: self.current,
      kind,
    });
    self.current = Some(id);
  }
  /// 刚进入的 `Program` 作用域是 CommonJS 包装函数的函数体：有隐式的 `arguments`。包装函数的形参没有
  /// 声明节点，对它们的引用仍是 [`BindingResolution::Unresolved`]。
  pub fn wrap_program(&mut self) {
    let id = self.current();
    self.states[id.index()].arguments = Some(id);
    self.wrapped = true;
  }
  pub fn exit(&mut self) {
    let id = self.current();
    #[expect(clippy::cast_possible_truncation, reason = "`ScopeId::new` 已检查")]
    let end = self.states.len() as u32;
    self.states[id.index()].end = end;
    if self.catch_parameters.last().is_some_and(|p| p.scope == id) {
      self.catch_parameters.pop();
    }
    self.current = self.model.scopes[id.index()].parent;
  }
  pub fn parameter_expression(&mut self) {
    let id = self.current();
    self.states[id.index()].parameter_expressions = true;
  }
  pub fn name(&mut self, node: NodeId, role: Role, text: &'tree str) {
    let current = self.current();
    let scope = match role {
      Role::Var { .. } => self.states[current.index()].var_scope,
      Role::Function | Role::Parameter => {
        let scope = if role == Role::Function {
          self.states[current.index()].var_scope
        } else {
          current
        };
        if text == "arguments" {
          self.states[scope.index()].own_arguments = true;
        }
        scope
      }
      Role::BlockFunction { annex_b: true } => {
        self.block_functions.push(self.occurrences.len());
        current
      }
      _ => current,
    };
    let space = if role == Role::Type {
      NameSpace::Type
    } else {
      NameSpace::Value
    };
    // 每个拼写至少有一处名称，每个名称占一个 AST 节点，节点编号是 u32，所以拼写编号也在 u32
    // 以内。不用 `u32::try_from`：它的检查每次出现都要执行，约占本函数的 3%。
    #[expect(clippy::cast_possible_truncation, reason = "拼写数不超过节点数")]
    let count = self.spellings.len() as u32;
    let spelling = *self
      .spellings
      .entry(SpellingKey::new(space, text))
      .or_insert(count);
    #[expect(clippy::cast_possible_truncation, reason = "见 `END`")]
    let index = self.occurrences.len() as u32;
    let next = std::mem::replace(&mut self.states[scope.index()].first, index);
    let mut access = role.access();
    match role {
      Role::CatchName => self.catch_parameters.push(CatchParameter {
        scope,
        spelling,
        name: self.occurrences.len(),
      }),
      // var 声明在 catch 之外，初始值却按名称查找写入 catch 参数（ES2026 §14.3.2.1）。
      Role::Var { write: true } if !self.catch_parameters.is_empty() => {
        let target = self.catch_parameters.iter().rev();
        let target = target
          .take_while(|p| p.scope > scope)
          .find(|p| p.spelling == spelling);
        if let Some(target) = target {
          self
            .catch_writes
            .push((target.name, self.occurrences.len()));
          access = Access::None;
        }
      }
      _ => {}
    }
    self.occurrences.push(Occurrence {
      spelling,
      role,
      next,
    });
    self.model.names.push(Name {
      node,
      scope,
      space,
      is_declaration: !matches!(role, Role::Use(_)),
      access,
      resolution: BindingResolution::Unresolved,
    });
  }
  /// 求值时写入 var 绑定的块级函数：`(var 作用域, occurrences 下标)`，按此排序。
  ///
  /// 条件是换成同名 var 语句后没有早期错误，且形参不含这个名称，即从所在块到 var 作用域之间没有
  /// 同名声明；简单 catch 参数除外（B.3.4）。var 作用域中已有的同名 var 或函数声明是共用的绑定，
  /// 同名的形参或词法声明则使条件不成立。
  ///
  /// 只有与候选函数同名的声明影响结果，所以只把它们按作用域归拢，不再遍历全部作用域与名称。
  fn hoisted_functions(&mut self, arguments: usize) -> Vec<(ScopeId, usize)> {
    let mut hoisted = Vec::new();
    if self.block_functions.is_empty() {
      return hoisted;
    }
    // CommonJS 的顶层：包装函数的形参不为同名的块级函数另建绑定，只在 `wrapped` 时使用。
    let is_wrapper_parameter = |j: usize| {
      let name = &self.model.names[j];
      let var_scope = self.states[name.scope.index()].var_scope;
      self.model.scopes[var_scope.index()].kind == ScopeKind::Program
        && WRAPPER_PARAMETERS.iter().any(|parameter| {
          let key = SpellingKey::new(NameSpace::Value, parameter);
          self.spellings.get(&key) == Some(&self.occurrences[j].spelling)
        })
    };
    let mut candidates = std::mem::take(&mut self.block_functions);
    let key = |&j: &usize| (self.model.names[j].scope, self.occurrences[j].spelling);
    candidates.sort_unstable_by_key(key);
    // 同一块中重名时，换掉其中一个仍与另一个冲突（§14.2.1 EE#2、§14.12.1 EE#2）。
    let mut relevant = vec![false; self.spellings.len()];
    let candidates: Vec<usize> = candidates
      .chunk_by(|a, b| key(a) == key(b))
      .filter_map(|group| match *group {
        [j] => Some(j),
        _ => None,
      })
      .inspect(|&j| relevant[self.occurrences[j].spelling()] = true)
      .collect();
    let mut candidates = candidates.into_iter().peekable();
    let mut declarations: Vec<(ScopeId, usize)> = self
      .occurrences
      .iter()
      .enumerate()
      .filter(|(_, occ)| {
        relevant[occ.spelling()] && !matches!(occ.role, Role::Use(_) | Role::CatchName)
      })
      .map(|(j, _)| (self.model.names[j].scope, j))
      .collect();
    declarations.sort_unstable();
    // 绑定的值表示它只由 var 或函数声明产生，可与块级函数共用。
    let mut visible = Visible::new(self.spellings.len());
    // 候选函数自身也是声明，所以这里包含它们所在的全部作用域。
    for group in declarations.chunk_by(|(a, _), (b, _)| a == b) {
      let id = group[0].0;
      let scope = &self.states[id.index()];
      visible.enter(id.index(), scope.end as usize);
      // 先于本层声明检查，所以看到的是块外的绑定。
      while let Some(j) = candidates.next_if(|&j| self.model.names[j].scope == id) {
        let var_scope = scope.var_scope;
        let outermost = self.parameter_scope(var_scope);
        let spelling = self.occurrences[j].spelling();
        let writes = match visible.bindings[spelling] {
          // 建有 arguments 对象的函数把 `arguments` 算作形参名。
          Some((id, shared)) if id == var_scope => {
            shared
              && (spelling != arguments
                || self.states[outermost.index()].arguments != Some(outermost)
                || (var_scope == outermost && self.states[var_scope.index()].own_arguments))
          }
          // 函数代码（包括 CommonJS 的顶层）不为 `arguments` 新建绑定，全局代码没有这个例外。
          binding => {
            binding.is_none_or(|(id, _)| id < outermost)
              && (spelling != arguments
                || (!self.wrapped
                  && self.model.scopes[var_scope.index()].kind == ScopeKind::Program))
          }
        };
        if writes && !(self.wrapped && is_wrapper_parameter(j)) {
          hoisted.push((var_scope, j));
        }
      }
      // 各声明的条件取“与”，与处理顺序无关。
      for &(_, j) in group {
        let occ = &self.occurrences[j];
        // 函数体单独的 var 作用域中，与形参同名的 var 仍使名称属于形参名。
        let shared = matches!(occ.role, Role::Var { .. } | Role::Function)
          && visible.bindings[occ.spelling()].is_none_or(|(bound, shared)| {
            if bound == id {
              shared
            } else {
              bound != self.parameter_scope(id)
            }
          });
        visible.bind(occ.spelling(), id, shared);
      }
    }
    hoisted.sort_unstable();
    hoisted
  }
  /// var 作用域所属函数的形参所在的作用域：有形参表达式时 var 作用域是函数体，形参在它的父作用域
  /// 中；其余情形是它自身。
  fn parameter_scope(&self, var_scope: ScopeId) -> ScopeId {
    let Scope { kind, parent, .. } = self.model.scopes[var_scope.index()];
    match (kind, parent) {
      (ScopeKind::FunctionBody, Some(parameters)) => parameters,
      _ => var_scope,
    }
  }
  pub fn finish(mut self, ast: &Ast<'_, '_>) -> Semantic {
    // 文件中没有出现 `arguments` 时取不存在的下标，循环中只需比较一次整数。
    let arguments = self
      .spellings
      .get(&SpellingKey::new(NameSpace::Value, "arguments"))
      .map_or(usize::MAX, |&spelling| spelling as usize);
    if self.wrapped && arguments != usize::MAX {
      let root = ScopeId::new(0);
      self.states[root.index()].own_arguments |= self
        .occurrences
        .iter()
        .zip(&self.model.names)
        .any(|(occ, name)| {
          name.scope == root
            && occ.spelling() == arguments
            && matches!(occ.role, Role::Lexical { .. })
        });
    }
    // 每个绑定都由一处名称建立（隐式 `arguments` 由首次引用建立），名称数是上界。
    self.model.symbols.reserve_exact(self.model.names.len());
    let hoisted = self.hoisted_functions(arguments);
    if hoisted.is_empty() {
      self.resolve::<false>(arguments, hoisted);
    } else {
      self.resolve::<true>(arguments, hoisted);
    }
    for &(parameter, name) in &self.catch_writes {
      if let BindingResolution::Symbol(symbol) = self.model.names[parameter].resolution {
        self.model.implicit_writes.push((symbol, name));
      }
    }
    self
      .model
      .implicit_writes
      .sort_unstable_by_key(|&(_, name)| name);
    self.model.names.shrink_to_fit();
    self.model.scopes.shrink_to_fit();
    self.model.symbols.shrink_to_fit();
    self.model.name_by_node = vec![u32::MAX; ast.node_count()];
    // 每个名称占一个 AST 节点，节点编号是 u32，所以名称下标也在 u32 以内。
    for (name, i) in self.model.names.iter().zip(0u32..) {
      self.model.name_by_node[name.node.index() as usize] = i;
    }
    self.model
  }
  /// 建立绑定并确定每个名称的绑定。`hoisted` 是 [`Self::hoisted_functions`] 的结果，`HOISTED`
  /// 表示它非空：提升的 var 绑定另放一张表，没有它们的文件不为此付出代价。
  fn resolve<const HOISTED: bool>(&mut self, arguments: usize, hoisted: Vec<(ScopeId, usize)>) {
    let Semantic {
      scopes,
      names,
      symbols,
      implicit_writes,
      ..
    } = &mut self.model;
    let mut hoisted = hoisted.into_iter().peekable();
    let mut hoisted_visible = Visible::new(if HOISTED { self.spellings.len() } else { 0 });
    let mut visible = Visible::<SymbolId>::new(self.spellings.len());
    // 没有同名 var 的隐式 `arguments` 在首次引用时建立，按函数作用域记录。
    let mut implicit: Vec<Option<SymbolId>> = if arguments == usize::MAX {
      Vec::new()
    } else {
      vec![None; self.states.len()]
    };
    // 作用域按前序连续存放。先安装本层声明再解析引用，子作用域退出时按水位恢复外层绑定。
    // 每个名称只入链一次，两次顺序查链即可处理提升与前向引用，无需沿祖先逐层找名称。
    for (i, scope) in self.states.iter().enumerate() {
      visible.enter(i, scope.end as usize);
      let mut index = scope.first;
      while let Some(name) = names.get(index as usize) {
        let occ = &self.occurrences[index as usize];
        if name.is_declaration {
          // 链中最早出现的声明最后写入，绑定以它表示。
          if let Some(symbol) = visible.bound_in(occ.spelling(), name.scope) {
            symbols[symbol.index()].node = name.node;
          } else {
            let symbol = add_symbol(symbols, name, name.scope, SymbolKind::Declaration);
            visible.bind(occ.spelling(), name.scope, symbol);
          }
        }
        index = occ.next;
      }
      // 本层只有 `var arguments` 时，它就是隐式绑定，不另建。
      if let Some(&Some((id, symbol))) = visible.bindings.get(arguments)
        && id.index() == i
        && scope.arguments == Some(id)
        && !scope.own_arguments
      {
        let binding = &mut symbols[symbol.index()];
        binding.kind = SymbolKind::ImplicitArguments;
        binding.node = scopes[i].owner;
      }
      if HOISTED {
        hoisted_visible.enter(i, scope.end as usize);
        // 同名的块级函数按源码顺序排列，只有最早的一个新建绑定；本层已有声明时共用它的绑定。
        while let Some((var_scope, j)) = hoisted.next_if(|(id, _)| id.index() == i) {
          let spelling = self.occurrences[j].spelling();
          let shared = visible
            .bound_in(spelling, var_scope)
            .or_else(|| hoisted_visible.bound_in(spelling, var_scope));
          let symbol = shared.unwrap_or_else(|| {
            let symbol = add_symbol(symbols, &names[j], var_scope, SymbolKind::HoistedFunction);
            hoisted_visible.bind(spelling, var_scope, symbol);
            symbol
          });
          implicit_writes.push((symbol, j));
        }
      }
      index = scope.first;
      while let Some(name) = names.get_mut(index as usize) {
        let occ = &self.occurrences[index as usize];
        let mut target = visible.bindings[occ.spelling()];
        if HOISTED
          && let Some((var_scope, symbol)) = hoisted_visible.bindings[occ.spelling()]
          && target.is_none_or(|(id, _)| id < var_scope)
        {
          target = Some((var_scope, symbol));
        }
        // 声明绑定在本层或更内层，只有引用会在这里取得隐式绑定。
        if occ.spelling() == arguments
          && let Some(args) = scope.arguments
          && target.is_none_or(|(id, _)| id < args)
        {
          let symbol = *implicit[args.index()].get_or_insert_with(|| {
            let id = add_symbol(symbols, name, args, SymbolKind::ImplicitArguments);
            symbols[id.index()].node = scopes[args.index()].owner;
            id
          });
          target = Some((args, symbol));
        }
        name.resolution = if !name.is_declaration
          && let Some(object) = scope.with_scope
          && target.is_none_or(|(id, _)| id < object)
        {
          BindingResolution::DynamicWith
        } else {
          target.map_or(BindingResolution::Unresolved, |(_, symbol)| {
            BindingResolution::Symbol(symbol)
          })
        };
        index = occ.next;
      }
    }
  }
}

/// 以 `name` 为代表节点建立绑定。
#[inline]
fn add_symbol(
  symbols: &mut Vec<Symbol>,
  name: &Name,
  scope: ScopeId,
  kind: SymbolKind,
) -> SymbolId {
  let id = SymbolId::new(symbols.len());
  symbols.push(Symbol {
    node: name.node,
    scope,
    space: name.space,
    kind,
  });
  id
}
