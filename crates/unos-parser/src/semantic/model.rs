use crate::ast::{Ast, NodeData, NodeId};
use crate::parser::names::name_hash;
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

/// 声明及引用只涉及当前文件。with 可能在运行时截获一次名称查找。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum BindingResolution {
  Declaration(NodeId),
  /// 该函数隐式的 `arguments` 绑定。函数没有形参表达式，也没有同名的形参、函数声明或词法声明时，
  /// `var arguments` 不另建绑定，声明自身与引用都是这个结果（ES2026 §10.2.11）。
  ImplicitArguments(NodeId),
  /// 非严格代码中的块级函数声明在函数或全局作用域中另有的 var 绑定（Annex B.3.2，ES2026
  /// §10.2.11、§16.1.7），以其中最早的函数名节点表示。块内的引用仍是该节点的
  /// [`Self::Declaration`]，两者是不同的绑定。作用域中已有同名 var 或函数声明时共用其绑定，
  /// 结果是那个声明。
  HoistedFunction(NodeId),
  Unresolved,
  DynamicWith,
}

/// 一个标识符出现的位置及其在本文件中的绑定。
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct Name {
  pub node: NodeId,
  /// 声明实际绑定的作用域，或引用发生的作用域。
  pub scope: ScopeId,
  pub space: NameSpace,
  /// 是否为声明。声明的 `resolution` 通常是同一绑定中最早的声明，`var arguments` 的例外见
  /// [`BindingResolution::ImplicitArguments`]。
  pub is_declaration: bool,
  pub resolution: BindingResolution,
}

/// 模型中的节点编号只属于传给 `analyze` 的那棵树。
#[derive(Debug, Default)]
pub struct Semantic {
  scopes: Vec<Scope>,
  names: Vec<Name>,
  name_by_node: Vec<u32>,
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
  /// 返回模型保留的索引和记录的缓冲容量（字节）。
  pub fn capacity_bytes(&self) -> usize {
    self.scopes.capacity() * size_of::<Scope>()
      + self.names.capacity() * size_of::<Name>()
      + self.name_by_node.capacity() * size_of::<u32>()
  }
}

#[derive(Clone, Copy)]
struct ScopeState {
  end: usize,
  var_scope: ScopeId,
  arguments: Option<ScopeId>,
  with_scope: Option<ScopeId>,
  parameter_expressions: bool,
  /// 有名为 `arguments` 的形参或函数声明，`var arguments` 因而不与隐式绑定共用。
  own_arguments: bool,
  first: Option<usize>,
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
  spelling: usize,
  next: Option<usize>,
}

#[derive(Default)]
pub(super) struct Builder<'tree> {
  model: Semantic,
  current: Option<ScopeId>,
  states: Vec<ScopeState>,
  // 借用 AST 的解码名称。固定散列让同一构建的 Callgrind 指令计数可以复测。
  spellings: HashMap<SpellingKey<'tree>, usize, BuildHasherDefault<PassThrough>>,
  occurrences: Vec<Occurrence>,
  /// 适用 Annex B.3.2 的块级函数名在 `occurrences` 中的下标。
  block_functions: Vec<usize>,
}

impl<'tree> Builder<'tree> {
  fn current(&self) -> ScopeId {
    self.current.expect("walk is inside the program scope")
  }
  pub fn enter(&mut self, owner: NodeId, kind: ScopeKind) {
    let id = ScopeId::new(self.states.len());
    let parent = self.current.map(|id| self.states[id.index()]);
    let var_scope = match (kind, parent) {
      (ScopeKind::Function | ScopeKind::Arrow | ScopeKind::StaticBlock, _) | (_, None) => id,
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
      first: None,
    });
    self.model.scopes.push(Scope {
      owner,
      parent: self.current,
      kind,
    });
    self.current = Some(id);
  }
  pub fn exit(&mut self) {
    let id = self.current();
    self.states[id.index()].end = self.states.len();
    self.current = self.model.scopes[id.index()].parent;
  }
  pub fn parameter_expression(&mut self) {
    let id = self.current();
    self.states[id.index()].parameter_expressions = true;
  }
  pub fn name(&mut self, node: NodeId, role: super::walk::Role, text: &'tree str) {
    use super::walk::Role;
    let current = self.current();
    let scope = match role {
      Role::Var => self.states[current.index()].var_scope,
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
    let count = self.spellings.len();
    let spelling = *self
      .spellings
      .entry(SpellingKey::new(space, text))
      .or_insert(count);
    let next = self.states[scope.index()]
      .first
      .replace(self.occurrences.len());
    self.occurrences.push(Occurrence { spelling, next });
    self.model.names.push(Name {
      node,
      scope,
      space,
      is_declaration: role != Role::Use,
      resolution: BindingResolution::Unresolved,
    });
  }
  /// 另有 var 绑定的块级函数：`(var 作用域, occurrences 下标)`，按此排序。
  ///
  /// 条件是换成同名 var 语句后没有早期错误，且形参不含这个名称，即从所在块到 var 作用域之间没有
  /// 同名声明；简单 catch 参数除外（B.3.4）。var 作用域自身已有的同名声明或是冲突，或是共用的
  /// 绑定，都不必新建。
  fn hoisted_functions(&mut self, ast: &Ast<'_, '_>, arguments: usize) -> Vec<(ScopeId, usize)> {
    let mut hoisted = Vec::new();
    if self.block_functions.is_empty() {
      return hoisted;
    }
    let mut candidates = std::mem::take(&mut self.block_functions);
    let key = |&j: &usize| (self.model.names[j].scope, self.occurrences[j].spelling);
    candidates.sort_unstable_by_key(key);
    // 同一块中重名时，换掉其中一个仍与另一个冲突（§14.2.1 EE#2、§14.12.1 EE#2）。
    let mut candidates = candidates
      .chunk_by(|a, b| key(a) == key(b))
      .filter_map(|group| match *group {
        [j] => Some(j),
        _ => None,
      })
      .peekable();
    let mut visible = Visible::new(self.spellings.len());
    for (i, scope) in self.states.iter().enumerate() {
      visible.enter(i, scope.end);
      // 先于本层声明检查，所以看到的是块外的绑定。
      while let Some(j) = candidates.next_if(|&j| self.model.names[j].scope.index() == i) {
        let var_scope = scope.var_scope;
        let Scope { kind, parent, .. } = self.model.scopes[var_scope.index()];
        // 有形参表达式时 var 作用域是函数体，形参在它的父作用域中。
        let outermost = match (kind, parent) {
          (ScopeKind::FunctionBody, Some(parameters)) => parameters,
          _ => var_scope,
        };
        let spelling = self.occurrences[j].spelling;
        // 函数代码不为 `arguments` 新建绑定，全局代码没有这个例外。
        if visible.bindings[spelling].is_none_or(|(id, ())| id < outermost)
          && (spelling != arguments || kind == ScopeKind::Program)
        {
          hoisted.push((var_scope, j));
        }
      }
      let Scope { owner, .. } = self.model.scopes[i];
      let catch_name = match ast.data(owner) {
        NodeData::CatchClause {
          param: Some(param), ..
        } if matches!(ast.data(param), NodeData::Identifier { .. }) => Some(param),
        _ => None,
      };
      let mut index = scope.first;
      while let Some(j) = index {
        let name = &self.model.names[j];
        if name.is_declaration && Some(name.node) != catch_name {
          visible.bind(self.occurrences[j].spelling, name.scope, ());
        }
        index = self.occurrences[j].next;
      }
    }
    hoisted.sort_unstable();
    hoisted
  }
  pub fn finish(mut self, ast: &Ast<'_, '_>) -> Semantic {
    // 文件中没有出现 `arguments` 时取不存在的下标，循环中只需比较一次整数。
    let arguments = self
      .spellings
      .get(&SpellingKey::new(NameSpace::Value, "arguments"))
      .copied()
      .unwrap_or(usize::MAX);
    let hoisted = self.hoisted_functions(ast, arguments);
    if hoisted.is_empty() {
      self.resolve::<false>(arguments, hoisted);
    } else {
      self.resolve::<true>(arguments, hoisted);
    }
    self.model.name_by_node = vec![u32::MAX; ast.node_count()];
    // 每个名称占一个 AST 节点，节点编号是 u32，所以名称下标也在 u32 以内。
    for (name, i) in self.model.names.iter().zip(0u32..) {
      self.model.name_by_node[name.node.index() as usize] = i;
    }
    self.model
  }
  /// 确定每个名称的绑定。`hoisted` 是 [`Self::hoisted_functions`] 的结果，`HOISTED` 表示它非空：
  /// 提升的 var 绑定另放一张表，没有它们的文件不为此付出代价。
  fn resolve<const HOISTED: bool>(&mut self, arguments: usize, hoisted: Vec<(ScopeId, usize)>) {
    let mut hoisted = hoisted.into_iter().peekable();
    let mut hoisted_visible = Visible::new(if HOISTED { self.spellings.len() } else { 0 });
    let mut visible = Visible::new(self.spellings.len());
    // 作用域按前序连续存放。先安装本层声明再解析引用，子作用域退出时按水位恢复外层绑定。
    // 每个名称只入链一次，两次顺序查链即可处理提升与前向引用，无需沿祖先逐层找名称。
    for (i, scope) in self.states.iter().enumerate() {
      visible.enter(i, scope.end);
      let mut index = scope.first;
      while let Some(j) = index {
        let occ = &self.occurrences[j];
        let name = &self.model.names[j];
        if name.is_declaration {
          // 链中最早出现的声明最后写入，同一绑定的所有声明都指向它。
          visible.bind(occ.spelling, name.scope, name.node);
        }
        index = occ.next;
      }
      // 本层只有 `var arguments` 时，它就是隐式绑定，不遮蔽也不另建；外层绑定仍由 `restore` 恢复。
      if let Some(binding) = visible.bindings.get_mut(arguments)
        && binding.is_some_and(|(id, _)| id.index() == i && scope.arguments == Some(id))
        && !scope.own_arguments
      {
        *binding = None;
      }
      if HOISTED {
        hoisted_visible.enter(i, scope.end);
        // 同名的块级函数按源码顺序排列，只有最早的一个新建绑定；本层已有声明时共用它的绑定。
        while let Some((var_scope, j)) = hoisted.next_if(|(id, _)| id.index() == i) {
          let spelling = self.occurrences[j].spelling;
          let is_new =
            |binding: Option<(ScopeId, NodeId)>| binding.is_none_or(|(id, _)| id != var_scope);
          if is_new(visible.bindings[spelling]) && is_new(hoisted_visible.bindings[spelling]) {
            hoisted_visible.bind(spelling, var_scope, self.model.names[j].node);
          }
        }
      }
      index = scope.first;
      while let Some(j) = index {
        let occ = &self.occurrences[j];
        let name = &mut self.model.names[j];
        let mut target = visible.bindings[occ.spelling]
          .map(|(id, node)| (id, BindingResolution::Declaration(node)));
        if HOISTED
          && let Some((var_scope, node)) = hoisted_visible.bindings[occ.spelling]
          && target.is_none_or(|(id, _)| id < var_scope)
        {
          target = Some((var_scope, BindingResolution::HoistedFunction(node)));
        }
        // 声明绑定在本层或更内层，只有上面清除的 `var arguments` 会在这里取得隐式绑定。
        if occ.spelling == arguments
          && let Some(args) = scope.arguments
          && target.is_none_or(|(id, _)| id < args)
        {
          target = Some((
            args,
            BindingResolution::ImplicitArguments(self.model.scopes[args.index()].owner),
          ));
        }
        name.resolution = if !name.is_declaration
          && let Some(object) = scope.with_scope
          && target.is_none_or(|(id, _)| id < object)
        {
          BindingResolution::DynamicWith
        } else {
          target.map_or(BindingResolution::Unresolved, |(_, binding)| binding)
        };
        index = occ.next;
      }
    }
  }
}
