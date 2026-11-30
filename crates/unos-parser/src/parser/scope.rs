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

use super::names::{NameKey, Named, SHORT_NAME_LIST, name_groups, name_hash, sort_by_name};
use super::{ParseError, ParseErrorKind, Parser, UnsupportedSyntax};
use crate::ast::{Ast, NodeId};

/// 声明名表中的一项：绑定名的 `Identifier` 节点、名称的哈希值，以及它是否为词法声明。
///
/// 哈希值在声明时算一次。查重先比较哈希值，相等时才取回两个名称比较原文；长名表也按哈希值
/// 排序，避免每次比较都经节点表查名称。
#[derive(Clone, Copy, Debug)]
struct Binding {
  hash: u64,
  name: NodeId,
  lexical: bool,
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
}

impl Declarations {
  /// 记录当前作用域的声明名。
  #[inline]
  pub(crate) fn declare(&mut self, ast: &Ast<'_, '_>, name: NodeId, lexical: bool) {
    let hash = name_hash(ast.identifier_name(name));
    self.bindings.push(Binding {
      hash,
      name,
      lexical,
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
  /// 内层退出时丢弃）与 VarDeclaredNames（含内层块提升上来的 var 名）。
  /// 先报确定的语法错误：参数与本层词法名同名，再是块内自身的重复声明；参数与 var 名同名只在
  /// 支持 Annex B.3.4 的宿主中合法，最后报尚未支持。每项只比较一次，`O(n)`。
  pub(crate) fn exit_catch_scope(
    &mut self,
    ast: &Ast<'_, '_>,
    mark: ScopeMark,
    param: NodeId,
  ) -> Result<(), ParseError> {
    if self.lexical_bindings != mark.lexical
      && let Some(binding) = self.find_binding(ast, mark.bindings, param, true)
    {
      return Err(self.redeclaration(ast, binding));
    }
    self.exit_block_scope(ast, mark)?;
    // 退出后本层只剩 var 名。
    match self.find_binding(ast, mark.bindings, param, false) {
      Some(binding) => Err(Self::catch_parameter_var(ast, binding)),
      None => Ok(()),
    }
  }

  /// `bindings[top..]` 中第一个与 `name`（`Identifier` 节点）同名、种类为 `lexical` 的项。
  fn find_binding(
    &self,
    ast: &Ast<'_, '_>,
    top: usize,
    name: NodeId,
    lexical: bool,
  ) -> Option<Binding> {
    let wanted = ast.identifier_name(name);
    let hash = name_hash(wanted);
    self.bindings[top..]
      .iter()
      .find(|binding| {
        binding.lexical == lexical
          && binding.hash == hash
          && ast.identifier_name(binding.name) == wanted
      })
      .copied()
  }

  #[cold]
  fn catch_parameter_var(ast: &Ast<'_, '_>, binding: Binding) -> ParseError {
    ParseError {
      offset: ast.span(binding.name).start as usize,
      kind: ParseErrorKind::Unsupported(UnsupportedSyntax::CatchParameterVar),
    }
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

  /// `bindings[top..]` 中同名的两项至少有一项是词法名时报错；var 与 var 同名合法，
  /// 参数之间的重名由 `check_duplicate_parameters` 负责。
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
          .any(|&earlier| (earlier.lexical || later.lexical) && same_name(earlier, later))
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
      .filter_map(|group| match group {
        // 第一项是词法名时与第二项冲突，否则第一个词法名与它之前的 var 名冲突
        [first, second, ..] if first.lexical => Some(*second),
        [_, rest @ ..] => rest.iter().find(|binding| binding.lexical).copied(),
        [] => None,
      })
      .min_by_key(|binding| binding.name.index());
      self.bindings.truncate(end);
      conflict
    };
    match conflict {
      Some(binding) => Err(self.redeclaration(ast, binding)),
      None => Ok(()),
    }
  }

  #[cold]
  fn redeclaration(&self, ast: &Ast<'_, '_>, binding: Binding) -> ParseError {
    ParseError {
      offset: ast.span(binding.name).start as usize,
      kind: ParseErrorKind::Redeclaration {
        name: ast.identifier_name(binding.name).to_owned(),
      },
    }
  }
}

impl<const CHECK: bool> Parser<'_, '_, CHECK> {
  #[inline]
  pub(super) fn checks_redeclaration(&self) -> bool {
    CHECK && !self.is_ts()
  }

  #[inline]
  pub(super) fn declare(&mut self, name: NodeId, lexical: bool) {
    if self.checks_redeclaration() {
      self.scratch.declarations.declare(&self.ast, name, lexical);
    }
  }

  pub(super) fn enter_scope(&self) -> ScopeMark {
    self.scratch.declarations.enter_scope()
  }

  pub(super) fn exit_block_scope(&mut self, mark: ScopeMark) -> Result<(), ParseError> {
    if CHECK {
      self
        .scratch
        .declarations
        .exit_block_scope(&self.ast, mark)?;
    }
    Ok(())
  }

  pub(super) fn exit_function_scope(&mut self, mark: ScopeMark) -> Result<(), ParseError> {
    if CHECK {
      self
        .scratch
        .declarations
        .exit_function_scope(&self.ast, mark)?;
    }
    Ok(())
  }

  pub(super) fn exit_catch_scope(
    &mut self,
    mark: ScopeMark,
    param: NodeId,
  ) -> Result<(), ParseError> {
    if self.checks_redeclaration() {
      self
        .scratch
        .declarations
        .exit_catch_scope(&self.ast, mark, param)?;
    }
    Ok(())
  }
}
