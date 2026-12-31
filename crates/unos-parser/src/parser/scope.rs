//! 重复声明的早期错误所需的声明名表（只在 JavaScript 模式下记录）。
//!
//! ES2026 在 Script（§16.1.1）、Module（§16.2.1.1）、Block（§14.2.1）和 FunctionBody
//! （§15.2.1）上规定：LexicallyDeclaredNames 不能有重名，也不能与 VarDeclaredNames 相交；
//! 函数体的 LexicallyDeclaredNames 还不能与参数名相交。var 名会穿过块提升到函数或顶层，
//! 所以 `let a; { var a; }` 与 `{ var a; } let a;` 都是错误。
//!
//! TypeScript 模式不记录：tsc 的重复声明（TS2451、TS2300）由 `tsc/internal/binder/binder.go`
//! 的 `declareSymbol` 在符号表上报告，可以跨文件合并，不属于语法诊断。
//!
//! 所有作用域共用 [`Declarations`] 一个暂存栈，整次解析复用同一块内存。进入作用域时
//! 记下 [`ScopeMark`]；退出时只有本层有词法名才查重，查完块作用域只保留 var 名，让它们
//! 继续参与外层的检查。因此一个 var 名会在每层含词法声明的外层块里各被检查一次，层数受
//! `max_nesting_depth` 约束。

use super::exports;
use super::names::{
  NameKey, Named, SHORT_NAME_LIST, contains_name, first_duplicate_name, name_groups, name_hash,
  name_hash_bytes, sort_by_name,
};
use super::{Failed, ParseError, ParseErrorKind, Parser};
use crate::ast::{Ast, NodeId};

/// CommonJS 包装函数的形参，见 [`SourceType::CommonJs`](crate::SourceType::CommonJs)。
pub(crate) const WRAPPER_PARAMETERS: [&str; 5] =
  ["exports", "require", "module", "__filename", "__dirname"];

/// 声明名表中的一项：绑定名的 `Identifier` 节点、名称的哈希值，以及它是否为词法声明。
///
/// 哈希值在声明时算一次。查重先比较哈希值，相等时才取回两个名称比较原文；长名表也按哈希值
/// 排序，避免每次比较都经节点表查名称。
#[derive(Clone, Copy, Debug)]
struct Binding {
  hash: u64,
  name: NodeId,
  lexical: bool,
  /// 非严格代码中块或 `case` 子句里的普通函数声明（总是词法名）。两项都是这种声明时同名
  /// 不冲突（Annex B.3.2.4、B.3.2.5），与其他声明同名仍冲突。
  annex_b: bool,
}

impl Binding {
  /// 同名的 `self` 与 `earlier` 是否冲突。
  #[inline]
  fn conflicts_with(self, earlier: Self) -> bool {
    (self.lexical || earlier.lexical) && !(self.annex_b && earlier.annex_b)
  }
}

impl Named for Binding {
  #[inline]
  fn key(&self) -> NameKey {
    NameKey {
      hash: self.hash,
      id: self.name,
    }
  }
}

/// 作用域开始时声明名表的状态。
#[derive(Clone, Copy, Debug)]
pub(crate) struct ScopeMark {
  bindings: usize,
  lexical: usize,
}

#[derive(Default)]
pub(crate) struct Declarations {
  /// 变量声明的绑定记录列表
  /// 每遇到一个声明的名字，解析器就往清单里放一条 Binding 记录
  bindings: Vec<Binding>,

  /// `bindings` 里有多少项的 `lexical`(词法绑定) 标记为 true
  ///
  /// 只统计 `let` 和 `const` 声明的变量. `var` 不计入统计
  lexical_bindings: usize,

  /// Module 中出现过 export 声明：退出顶层时检查 ExportedNames 与 ExportedBindings，见
  /// [`Self::exit_module_scope`]。
  exports: bool,
  /// 导出检查暂存的节点：导出名，或待解析的本地名。
  export_nodes: Vec<NodeId>,
  /// 导出检查中长名单的查重键，见 `names` 模块。
  export_keys: Vec<NameKey>,
}

/// [`Declarations`] 的全部状态：各栈的长度与两个标量，见 `parser::checkpoint`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DeclarationsMark {
  bindings: usize,
  lexical_bindings: usize,
  exports: bool,
  export_nodes: usize,
  export_keys: usize,
}

impl Declarations {
  /// 记下全部状态，供试探回溯恢复。
  pub(crate) fn mark(&self) -> DeclarationsMark {
    DeclarationsMark {
      bindings: self.bindings.len(),
      lexical_bindings: self.lexical_bindings,
      exports: self.exports,
      export_nodes: self.export_nodes.len(),
      export_keys: self.export_keys.len(),
    }
  }

  /// 恢复 `mark`。各栈只在末尾增长；作用域退出时的原地压缩只作用于该作用域进入时的长度之上，
  /// 而试探中进入的作用域都不低于 `mark`，所以截断即可。
  pub(crate) fn rewind(&mut self, mark: DeclarationsMark) {
    debug_assert!(self.bindings.len() >= mark.bindings);
    self.bindings.truncate(mark.bindings);
    self.lexical_bindings = mark.lexical_bindings;
    self.exports = mark.exports;
    self.export_nodes.truncate(mark.export_nodes);
    self.export_keys.truncate(mark.export_keys);
  }

  /// 记录当前作用域的声明名。`annex_b` 只用于非严格代码中块或 `case` 子句里的普通函数声明
  /// （此时 `lexical` 也为真）：它与同样标记的声明同名不冲突，见 [`Binding::annex_b`]。
  #[inline]
  pub(crate) fn declare(&mut self, ast: &Ast<'_, '_>, name: NodeId, lexical: bool, annex_b: bool) {
    let hash = name_hash(ast.identifier_name(name));
    self.bindings.push(Binding {
      hash,
      name,
      lexical,
      annex_b,
    });
    self.lexical_bindings += usize::from(lexical);
  }

  pub(crate) fn enter_scope(&self) -> ScopeMark {
    ScopeMark {
      bindings: self.bindings.len(),
      lexical: self.lexical_bindings,
    }
  }

  /// 结束块作用域：检查本层的名称，丢弃词法名，保留 var 名给外层。
  pub(crate) fn exit_block_scope(
    &mut self,
    ast: &Ast<'_, '_>,
    mark: ScopeMark,
  ) -> Result<(), ParseError> {
    if self.lexical_bindings == mark.lexical {
      return Ok(());
    }
    self.check_redeclarations(ast, mark.bindings)?;
    let mut write = mark.bindings;
    for read in mark.bindings..self.bindings.len() {
      let binding = self.bindings[read];
      if !binding.lexical {
        self.bindings[write] = binding;
        write += 1;
      }
    }
    self.bindings.truncate(write);
    self.lexical_bindings = mark.lexical;
    Ok(())
  }

  /// 结束带参数的 catch 块作用域（ES2026 §14.15.1）。参数不进入声明名表，也不向外传。
  ///
  /// 退出前，`bindings[mark..]` 恰好是 catch 块的 LexicallyDeclaredNames（内层块的词法名已在
  /// 内层退出时丢弃）与 VarDeclaredNames（含内层块提升上来的 var 名）。参数与本层词法名同名是
  /// 语法错误，先于块内自身的重复声明报告。参数与 var 名同名按 Annex B.3.4 VariableStatements
  /// in Catch Blocks 接受（§14.15.1 的 normative-optional 条款，不限严格性），不检查。
  /// 每项只比较一次，`O(n)`。
  pub(crate) fn exit_catch_scope(
    &mut self,
    ast: &Ast<'_, '_>,
    mark: ScopeMark,
    param: NodeId,
  ) -> Result<(), ParseError> {
    if self.lexical_bindings != mark.lexical
      && let Some(binding) = self.find_lexical_binding(ast, mark.bindings, param)
    {
      return Err(self.redeclaration(ast, binding));
    }
    self.exit_block_scope(ast, mark)
  }

  /// `bindings[top..]` 中第一个与 `name`（`Identifier` 节点）同名的词法名。
  fn find_lexical_binding(&self, ast: &Ast<'_, '_>, top: usize, name: NodeId) -> Option<Binding> {
    let wanted = ast.identifier_name(name);
    let hash = name_hash(wanted);
    self.bindings[top..]
      .iter()
      .find(|binding| {
        binding.lexical && binding.hash == hash && ast.identifier_name(binding.name) == wanted
      })
      .copied()
  }

  /// 结束函数体或顶层：检查本层的名称后全部丢弃，var 名不再向外传。
  pub(crate) fn exit_function_scope(
    &mut self,
    ast: &Ast<'_, '_>,
    mark: ScopeMark,
  ) -> Result<(), ParseError> {
    if self.lexical_bindings != mark.lexical {
      self.check_redeclarations(ast, mark.bindings)?;
    }
    self.bindings.truncate(mark.bindings);
    self.lexical_bindings = mark.lexical;
    Ok(())
  }

  /// 记下 Module 中出现过 export 声明。
  #[inline]
  pub(crate) fn note_export(&mut self) {
    self.exports = true;
  }

  /// 结束 Module 的顶层（ES2026 §16.2.1.1）：先与 [`Self::exit_function_scope`] 一样检查声明
  /// 冲突，出现过 export 声明时再检查 ExportedNames 不重复、ExportedBindings 都在模块顶层声明过。
  ///
  /// `wrapped` 表示顶层是 CommonJS 包装函数的函数体，词法名还不能与它的形参同名（ES2026 §15.2.1）。
  ///
  /// `statements` 是 Module 的顶层语句。退出前 `bindings[mark..]` 恰好是模块的 VarDeclaredNames
  /// （含块中提升上来的 var 名）与 LexicallyDeclaredNames（块中的词法名已在退出块时丢弃）。
  pub(crate) fn exit_module_scope(
    &mut self,
    ast: &Ast<'_, '_>,
    mark: ScopeMark,
    statements: &[NodeId],
    wrapped: bool,
  ) -> Result<(), ParseError> {
    if self.lexical_bindings != mark.lexical {
      let redeclared = self.check_redeclarations(ast, mark.bindings);
      if wrapped {
        let parameter = self.wrapper_redeclarations(ast, mark).next();
        let first = redeclared.err().into_iter().chain(parameter);
        if let Some(error) = first.min_by_key(|error| error.offset) {
          return Err(error);
        }
      } else {
        redeclared?;
      }
    }
    if std::mem::take(&mut self.exports) {
      self.check_exported_names(ast, statements)?;
      self.check_exported_bindings(ast, mark.bindings, statements)?;
    }
    self.bindings.truncate(mark.bindings);
    self.lexical_bindings = mark.lexical;
    Ok(())
  }

  /// 顶层与 [`WRAPPER_PARAMETERS`] 同名的词法声明，按源码顺序。块中的词法名已在退出块时丢弃。
  fn wrapper_redeclarations(
    &self,
    ast: &Ast<'_, '_>,
    mark: ScopeMark,
  ) -> impl Iterator<Item = ParseError> {
    self.bindings[mark.bindings..]
      .iter()
      .filter(|binding| {
        binding.lexical && WRAPPER_PARAMETERS.contains(&ast.identifier_name(binding.name))
      })
      .map(|&binding| self.redeclaration(ast, binding))
  }

  /// ExportedNames 不能重复，按 StringValue 比较；有多处重复时报告源码中最早出现的后项。
  fn check_exported_names(
    &mut self,
    ast: &Ast<'_, '_>,
    statements: &[NodeId],
  ) -> Result<(), ParseError> {
    let names = &mut self.export_nodes;
    names.clear();
    exports::exported_names(ast, statements, names);
    // 节点按源码顺序编号，排序后短名单的逐对比较也按源码顺序报告。
    names.sort_unstable_by_key(|id| id.index());
    let duplicate = first_duplicate_name(names, &mut self.export_keys, |id| {
      exports::exported_name(ast, id)
    });
    match duplicate {
      Some(id) => Err(exports::duplicate_export(ast, id)),
      None => Ok(()),
    }
  }

  /// ExportedBindings（没有 `from` 的 `export { a }` 中的本地名）都必须是模块顶层的 var 名或词法名。
  /// export 声明自己声明的名称总是满足这一条，不必检查。
  ///
  /// 短名表逐个比较；长名表把查重键复制到暂存栈，排序后对每个本地名二分查找，`O((m + n) log n)`。
  fn check_exported_bindings(
    &mut self,
    ast: &Ast<'_, '_>,
    top: usize,
    statements: &[NodeId],
  ) -> Result<(), ParseError> {
    let locals = &mut self.export_nodes;
    locals.clear();
    exports::export_references(ast, statements, locals);
    if locals.is_empty() {
      return Ok(());
    }
    let declared = &self.bindings[top..];
    let name = |id: NodeId| ast.identifier_name(id);
    let undeclared = if declared.len() <= SHORT_NAME_LIST {
      locals.iter().copied().find(|&local| {
        !declared
          .iter()
          .any(|binding| name(binding.name) == name(local))
      })
    } else {
      let keys = &mut self.export_keys;
      keys.clear();
      keys.extend(declared.iter().map(Named::key));
      sort_by_name(keys, |a, b| name(a).cmp(name(b)));
      locals.iter().copied().find(|&local| {
        !contains_name(keys, NameKey::identifier(ast, local), |a, b| {
          name(a).cmp(name(b))
        })
      })
    };
    match undeclared {
      Some(local) => Err(exports::undeclared_export(ast, local)),
      None => Ok(()),
    }
  }

  /// `bindings[top..]` 中同名的两项至少有一项是词法名时报错（[`Binding::conflicts_with`]）；
  /// var 与 var 同名合法，参数之间的重名由 `check_duplicate_parameters` 负责。
  ///
  /// 有多处冲突时报告源码中最早出现的冲突后项。短名表逐对比较；长名表复制到暂存栈末尾，
  /// 按（哈希值、名称、节点编号）排序后逐组检查（见 `names` 模块），`O(n log n)`，检查完截断
  /// 回原长度，不另外分配。
  fn check_redeclarations(&mut self, ast: &Ast<'_, '_>, top: usize) -> Result<(), ParseError> {
    let name = |binding: Binding| ast.identifier_name(binding.name);
    let same_name = |a: Binding, b: Binding| a.hash == b.hash && name(a) == name(b);
    let list = &self.bindings[top..];
    let conflict = if list.len() <= SHORT_NAME_LIST {
      // 按源码顺序找第一个与前面某项冲突的名称
      list.iter().enumerate().find_map(|(i, &later)| {
        list[..i]
          .iter()
          .any(|&earlier| later.conflicts_with(earlier) && same_name(earlier, later))
          .then_some(later)
      })
    } else {
      let end = self.bindings.len();
      self.bindings.extend_from_within(top..end);
      let sorted = &mut self.bindings[end..];
      // 同名项相邻，并按出现顺序排列（见 `names` 模块）
      sort_by_name(sorted, |a, b| {
        ast.identifier_name(a).cmp(ast.identifier_name(b))
      });
      let conflict = name_groups(sorted, |a, b| {
        ast.identifier_name(a) == ast.identifier_name(b)
      })
      .filter_map(|group| conflicts(group).next())
      .min_by_key(|binding| binding.name.index());
      self.bindings.truncate(end);
      conflict
    };
    match conflict {
      Some(binding) => Err(self.redeclaration(ast, binding)),
      None => Ok(()),
    }
  }

  /// 作用域有冲突，但解析要继续（见 `recovery` 模块）：移除本层与前面某项冲突的各个声明，返回它们的
  /// 诊断，之后就能照常退出。`catch_param` 是 catch 子句的参数，与它同名的词法名也冲突。
  ///
  /// 移除后 var 名不再传给外层，同一处冲突只报告一次。
  #[cold]
  fn remove_redeclarations(
    &mut self,
    ast: &Ast<'_, '_>,
    mark: ScopeMark,
    catch_param: Option<NodeId>,
  ) -> Vec<ParseError> {
    let mut sorted = self.bindings[mark.bindings..].to_vec();
    sort_by_name(&mut sorted, |a, b| {
      ast.identifier_name(a).cmp(ast.identifier_name(b))
    });
    let mut conflicting: Vec<NodeId> = name_groups(&sorted, |a, b| {
      ast.identifier_name(a) == ast.identifier_name(b)
    })
    .flat_map(conflicts)
    .map(|binding| binding.name)
    .collect();
    conflicting.sort_unstable_by_key(|name| name.index());
    let catch_name = catch_param.map(|param| ast.identifier_name(param));
    let removed: Vec<Binding> = self
      .bindings
      .extract_if(mark.bindings.., |binding| {
        conflicting
          .binary_search_by_key(&binding.name.index(), |name| name.index())
          .is_ok()
          || (binding.lexical && catch_name == Some(ast.identifier_name(binding.name)))
      })
      .collect();
    self.lexical_bindings -= removed.iter().filter(|binding| binding.lexical).count();
    removed
      .into_iter()
      .map(|binding| self.redeclaration(ast, binding))
      .collect()
  }

  /// 顶层有冲突或导出错误，但解析要继续：与 [`Self::exit_module_scope`] 相同，但返回全部诊断。
  /// `complete` 为假时有的声明没有记录，不检查导出的本地名是否声明过。
  #[cold]
  fn exit_module_scope_with_errors(
    &mut self,
    ast: &Ast<'_, '_>,
    mark: ScopeMark,
    statements: &[NodeId],
    wrapped: bool,
    complete: bool,
  ) -> Vec<ParseError> {
    let mut errors = self.remove_redeclarations(ast, mark, None);
    if wrapped {
      errors.extend(self.wrapper_redeclarations(ast, mark));
    }
    let mut nodes = Vec::new();
    exports::exported_names(ast, statements, &mut nodes);
    let name = |id: NodeId| exports::exported_name(ast, id);
    let mut names: Vec<NameKey> = nodes
      .iter()
      .map(|&id| NameKey {
        hash: name_hash_bytes(name(id)),
        id,
      })
      .collect();
    sort_by_name(&mut names, |a, b| name(a).cmp(name(b)));
    errors.extend(
      name_groups(&names, |a, b| name(a) == name(b))
        .flat_map(|group| &group[1..])
        .map(|key| exports::duplicate_export(ast, key.id)),
    );
    if complete {
      nodes.clear();
      exports::export_references(ast, statements, &mut nodes);
      let compare = |a: NodeId, b: NodeId| ast.identifier_name(a).cmp(ast.identifier_name(b));
      let mut declared: Vec<NameKey> = self.bindings[mark.bindings..]
        .iter()
        .map(Named::key)
        .collect();
      sort_by_name(&mut declared, compare);
      errors.extend(
        nodes
          .iter()
          .filter(|&&local| !contains_name(&declared, NameKey::identifier(ast, local), compare))
          .map(|&local| exports::undeclared_export(ast, local)),
      );
    }
    self.bindings.truncate(mark.bindings);
    self.lexical_bindings = mark.lexical;
    self.exports = false;
    errors
  }

  #[cold]
  fn redeclaration(&self, ast: &Ast<'_, '_>, binding: Binding) -> ParseError {
    ParseError {
      offset: ast.span(binding.name).start,
      kind: ParseErrorKind::Redeclaration,
    }
  }
}

/// 一组按出现顺序排列的同名声明中，与前面某项冲突的各个声明（[`Binding::conflicts_with`]）。
/// 只需记住前面出现过的种类，`O(n)`。
fn conflicts(group: &[Binding]) -> impl Iterator<Item = Binding> {
  let (mut var, mut lexical, mut annex_b) = (false, false, false);
  group.iter().copied().filter(move |binding| {
    let conflict = if binding.annex_b {
      var || lexical
    } else if binding.lexical {
      var || lexical || annex_b
    } else {
      lexical || annex_b
    };
    if binding.annex_b {
      annex_b = true;
    } else if binding.lexical {
      lexical = true;
    } else {
      var = true;
    }
    conflict
  })
}

impl<const CHECK: bool, const TOKENS: bool> Parser<'_, '_, CHECK, TOKENS> {
  #[inline]
  pub(super) fn checks_redeclaration(&self) -> bool {
    CHECK && !self.is_ts()
  }

  #[inline]
  pub(super) fn declare(&mut self, name: NodeId, lexical: bool) {
    if self.checks_redeclaration() {
      self
        .scratch
        .declarations
        .declare(&self.ast, name, lexical, false);
    }
  }

  /// 函数声明的名称，`annex_b` 见 [`Declarations::declare`]。
  #[inline]
  pub(super) fn declare_function(&mut self, name: NodeId, lexical: bool, annex_b: bool) {
    if self.checks_redeclaration() {
      self
        .scratch
        .declarations
        .declare(&self.ast, name, lexical, annex_b);
    }
  }

  pub(super) fn enter_scope(&self) -> ScopeMark {
    self.scratch.declarations.enter_scope()
  }

  pub(super) fn exit_block_scope(&mut self, mark: ScopeMark) -> Result<(), Failed> {
    if CHECK && let Err(error) = self.scratch.declarations.exit_block_scope(&self.ast, mark) {
      self.redeclared(error, mark, None)?;
      return self.exit_block_scope(mark);
    }
    Ok(())
  }

  /// 退出作用域时有冲突，`error` 是其中第一处。带恢复时报告并移除全部冲突，调用方可以再退出一次；
  /// 否则返回 `error`。
  #[inline]
  fn redeclared(
    &mut self,
    error: ParseError,
    mark: ScopeMark,
    catch_param: Option<NodeId>,
  ) -> Result<(), Failed> {
    if !self.recovering() {
      return Err(self.fail(error));
    }
    self
      .scratch
      .declarations
      .remove_redeclarations(&self.ast, mark, catch_param)
      .into_iter()
      .for_each(|error| self.record(error));
    Ok(())
  }

  pub(super) fn exit_function_scope(&mut self, mark: ScopeMark) -> Result<(), Failed> {
    if CHECK
      && let Err(error) = self
        .scratch
        .declarations
        .exit_function_scope(&self.ast, mark)
    {
      self.redeclared(error, mark, None)?;
      return self.exit_function_scope(mark);
    }
    Ok(())
  }

  /// 结束 Script、Module 或 CommonJS 的顶层，`top` 是顶层语句在 `scratch.list` 中的起点。没有出现 export
  /// 声明时与 [`Self::exit_function_scope`] 相同，见 [`Declarations::exit_module_scope`]。
  pub(super) fn exit_module_scope(&mut self, mark: ScopeMark, top: usize) -> Result<(), Failed> {
    let wrapped = self.options.has_module_wrapper();
    if CHECK
      && let Err(error) = self.scratch.declarations.exit_module_scope(
        &self.ast,
        mark,
        &self.scratch.list[top..],
        wrapped,
      )
    {
      let Some(recovery) = self.active_recovery() else {
        return Err(self.fail(error));
      };
      let complete = !recovery.dropped();
      self
        .scratch
        .declarations
        .exit_module_scope_with_errors(
          &self.ast,
          mark,
          &self.scratch.list[top..],
          wrapped,
          complete,
        )
        .into_iter()
        .for_each(|error| self.record(error));
    }
    Ok(())
  }

  /// 记下 Module 中出现过 export 声明，顶层结束时检查导出的早期错误。只在 JavaScript 中检查：
  /// tsc 由 binder 与 checker 报告重复与未声明的导出，不是语法诊断。
  #[inline]
  pub(super) fn note_export(&mut self) {
    if self.checks_redeclaration() {
      self.scratch.declarations.note_export();
    }
  }

  pub(super) fn exit_catch_scope(&mut self, mark: ScopeMark, param: NodeId) -> Result<(), Failed> {
    if self.checks_redeclaration()
      && let Err(error) = self
        .scratch
        .declarations
        .exit_catch_scope(&self.ast, mark, param)
    {
      self.redeclared(error, mark, Some(param))?;
      return self.exit_catch_scope(mark, param);
    }
    Ok(())
  }
}
