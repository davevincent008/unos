use crate::ast::{Ast, NodeId};
use std::{
  collections::HashMap,
  hash::{BuildHasherDefault, DefaultHasher},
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
pub enum NameSpace {
  Value,
  Type,
}

/// 声明及引用只涉及当前文件。with 可能在运行时截获一次名称查找。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum BindingResolution {
  Declaration(NodeId),
  ImplicitArguments(NodeId),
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
  first: Option<usize>,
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
  // 借用 AST 的解码名称。固定散列器让同一构建的 Callgrind 指令计数可以复测。
  spellings: HashMap<(NameSpace, &'tree str), usize, BuildHasherDefault<DefaultHasher>>,
  occurrences: Vec<Occurrence>,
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
    let scope = if role == Role::Var {
      self.states[self.current().index()].var_scope
    } else {
      self.current()
    };
    let space = if role == Role::Type {
      NameSpace::Type
    } else {
      NameSpace::Value
    };
    let count = self.spellings.len();
    let spelling = *self.spellings.entry((space, text)).or_insert(count);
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
  pub fn finish(mut self, ast: &Ast<'_, '_>) -> Semantic {
    let mut visible = vec![None; self.spellings.len()];
    let arguments = self
      .spellings
      .get(&(NameSpace::Value, "arguments"))
      .copied();
    let mut restore: Vec<(usize, Option<(ScopeId, NodeId)>)> = Vec::new();
    let mut open: Vec<(usize, usize)> = Vec::new();
    // 作用域按前序连续存放。先安装本层声明再解析引用，子作用域退出时按水位恢复外层绑定。
    // 每个名称只入链一次，两次顺序查链即可处理提升与前向引用，无需沿祖先逐层找名称。
    for (i, scope) in self.states.iter().enumerate() {
      while let Some(&(end, mark)) = open.last()
        && end <= i
      {
        for (spelling, previous) in restore.drain(mark..).rev() {
          visible[spelling] = previous;
        }
        open.pop();
      }
      open.push((scope.end, restore.len()));
      let mut index = scope.first;
      while let Some(j) = index {
        let occ = &self.occurrences[j];
        let name = &self.model.names[j];
        if name.is_declaration {
          if visible[occ.spelling].is_none_or(|(id, _)| id != name.scope) {
            restore.push((occ.spelling, visible[occ.spelling]));
          }
          // 链中最早出现的声明最后写入，同一绑定的所有声明都指向它。
          visible[occ.spelling] = Some((name.scope, name.node));
        }
        index = occ.next;
      }
      index = scope.first;
      while let Some(j) = index {
        let occ = &self.occurrences[j];
        let name = &mut self.model.names[j];
        let mut target =
          visible[occ.spelling].map(|(id, node)| (id, BindingResolution::Declaration(node)));
        if !name.is_declaration
          && Some(occ.spelling) == arguments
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
    self.model.name_by_node = vec![u32::MAX; ast.node_count()];
    for (i, name) in self.model.names.iter().enumerate() {
      self.model.name_by_node[name.node.index() as usize] =
        u32::try_from(i).expect("at most one name per AST node");
    }
    self.model
  }
}
