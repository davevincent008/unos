//! 私有名称：`#name` 的解析，以及 JavaScript 早期错误所需的私有名称表（ES2026 §15.7.1 的
//! PrivateBoundIdentifiers 查重，§15.7.1、§16.1.1、§16.2.1 的 AllPrivateIdentifiersValid）。
//!
//! 引用可以出现在声明之前（`class C { m() { this.#x; } #x; }`），所以引用先压栈，等类体结束再
//! 解析：本层没有声明的引用留在栈上交给外层 class，最外层 class 结束时仍未解析就是错误。
//! `extends` 子句在类体之外，其中的引用属于外层 class（Test262 的
//! `grammar-private-environment-on-class-heritage*.js`）。
//!
//! 声明与引用各用一个暂存栈，整次解析复用；类体结束时用 `names` 模块的散列排序查重与查找，
//! `O(n log n)`，不另外分配。
//!
//! TypeScript 不查重也不查未声明：tsc 的重复私有名（binder 的 TS2300）与未声明的私有名（checker 的
//! TS2339、TS18013 等）都不是语法诊断。它只记录声明与作赋值目标的引用：checker.go
//! `checkPropertyAccessExpressionOrQualifiedName` 用 `lookupSymbolForPrivateIdentifierDeclaration`
//! 按词法作用域找声明（与类型无关），声明是方法而引用是赋值目标时报语法类诊断 TS2803（见
//! [`Parser::record_private_write`]）。两种模式都拒绝 class 之外的 `#x in o`（grammarchecks.go
//! 的 `checkGrammarPrivateIdentifierExpression`）与 `#constructor`（binder 的
//! `checkPrivateIdentifier`，TS18012）。

use super::names::{NameKey, Named, contains_name, name_groups, name_hash, sort_by_name};
use super::{Failed, ParseError, ParseErrorKind, Parser, TokenKind, decode_identifier_into};
use crate::ast::{NodeData, NodeId, Span, TextRef};

/// 私有成员的种类，决定同名声明能否共存。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PrivateKind {
  Field,
  Method,
  Getter,
  Setter,
}

/// 一条私有名称声明。
#[derive(Clone, Copy, Debug)]
pub(super) struct PrivateDeclaration {
  key: NameKey,
  kind: PrivateKind,
  is_static: bool,
}

impl Named for PrivateDeclaration {
  #[inline]
  fn key(&self) -> NameKey {
    self.key
  }
}

/// 私有名称表的两个暂存栈，见模块文档。TypeScript 的 `references` 只放作赋值目标的引用。
#[derive(Default)]
pub(super) struct PrivateNames {
  declarations: Vec<PrivateDeclaration>,
  references: Vec<NameKey>,
}

/// 类体开始时两个栈的长度。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct PrivateScope {
  declarations: usize,
  references: usize,
}

impl PrivateNames {
  /// 两个栈的当前长度，供试探回溯截断回来，见 `parser::checkpoint`。
  pub(super) fn mark(&self) -> PrivateScope {
    PrivateScope {
      declarations: self.declarations.len(),
      references: self.references.len(),
    }
  }

  /// 截断回 `mark`。类体结束时的原地压缩只作用于该类体进入时的长度之上，同样不低于 `mark`。
  pub(super) fn rewind(&mut self, mark: PrivateScope) {
    debug_assert!(self.declarations.len() >= mark.declarations);
    self.declarations.truncate(mark.declarations);
    self.references.truncate(mark.references);
  }
}

/// 私有名称的用法，决定 class 之外的报错方式。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PrivateUse {
  /// `object.#name`
  Member,
  /// `#name in object`
  In,
}

impl<const CHECK: bool, const TOKENS: bool> Parser<'_, '_, CHECK, TOKENS> {
  /// 当前 token 是私有名称，读成 PrivateIdentifier 节点。名称不含 `#`，含转义时解码进字符串池；
  /// IdentifierName 可以是保留字（`#if`）。
  pub(super) fn private_identifier(&mut self) -> Result<NodeId, Failed> {
    let token = self.state.current_token;
    debug_assert_eq!(token.kind, TokenKind::PrivateName);
    let name = Span {
      start: token.span.start + 1,
      end: token.span.end,
    };
    let text = if token.contains_escape {
      let raw = self.ast.source_text(name);
      self
        .ast
        .intern_with(|pool| decode_identifier_into(raw, pool))
    } else {
      TextRef::Source(name)
    };
    self.advance()?;
    Ok(
      self
        .ast
        .add_node(NodeData::PrivateIdentifier { text }, token.span),
    )
  }

  /// PrivateIdentifier 节点的名称（不含 `#`）。
  fn private_name(&self, id: NodeId) -> &str {
    match self.ast.data(id) {
      NodeData::PrivateIdentifier { text } => self.ast.text(text),
      other => unreachable!("expected a private identifier, got {other:?}"),
    }
  }

  /// 是否记录全部引用并检查重复与未声明的私有名：只有 JavaScript，见模块文档。声明在两种模式下
  /// 都记录。
  #[inline]
  fn records_private_names(&self) -> bool {
    !self.is_ts()
  }

  /// 进入类体：之后的私有名称声明属于这个 class。
  pub(super) fn enter_private_scope(&mut self) -> PrivateScope {
    if self.state.class_depth == 0 {
      self.begin_private_names();
    }
    self.state.class_depth += 1;
    PrivateScope {
      declarations: self.scratch.private_names.declarations.len(),
      references: self.scratch.private_names.references.len(),
    }
  }

  /// `#constructor` 是语法错误：ES2026 §15.7.1；tsc 的 binder.go `checkPrivateIdentifier` 对任何位置的
  /// PrivateIdentifier 报 TS18012。
  pub(super) fn check_private_constructor(&self, name: NodeId) -> Result<(), Failed> {
    if self.private_name(name) == "constructor" {
      return self.report_at(name, ParseErrorKind::PrivateConstructorName);
    }
    Ok(())
  }

  /// 声明私有成员 `name`（PrivateIdentifier 节点）。
  pub(super) fn declare_private(
    &mut self,
    name: NodeId,
    kind: PrivateKind,
    is_static: bool,
  ) -> Result<(), Failed> {
    self.check_private_constructor(name)?;
    {
      // 散列只用于 JavaScript 的排序查重与查找；TypeScript 只在 `check_private_writes` 中逐个比较名称，
      // 不计算，省下每个私有成员一次散列。
      let hash = if self.records_private_names() {
        name_hash(self.private_name(name))
      } else {
        0
      };
      let key = NameKey { hash, id: name };
      self
        .scratch
        .private_names
        .declarations
        .push(PrivateDeclaration {
          key,
          kind,
          is_static,
        });
    }
    Ok(())
  }

  /// 记录对私有名称 `name` 的引用。不在任何类体中时：`#x in o` 在两种模式下都是语法错误；
  /// `o.#x` 在 JavaScript 中是语法错误，在 TypeScript 中取决于 `o` 的类型（checker.go
  /// `checkPropertyAccessExpressionOrQualifiedName` 只对 any 类型报语法类诊断 TS18016，其余是普通
  /// 诊断），一律接受。
  pub(super) fn reference_private(
    &mut self,
    name: NodeId,
    usage: PrivateUse,
  ) -> Result<(), Failed> {
    if self.state.class_depth == 0 {
      return if self.is_ts() && usage == PrivateUse::Member {
        Ok(())
      } else {
        self.report_at(name, ParseErrorKind::PrivateNameOutsideClass)
      };
    }
    if self.records_private_names() {
      let key = NameKey {
        hash: name_hash(self.private_name(name)),
        id: name,
      };
      self.scratch.private_names.references.push(key);
    }
    Ok(())
  }

  /// TypeScript：赋值目标 `target` 是 `object.#name` 时记下 `#name`，类体结束时由
  /// [`Self::check_private_writes`] 判定。目标外的括号与 `!` 不影响（ast/utilities.go
  /// `GetAssignmentTarget` 越过 ParenthesizedExpression 与 NonNullExpression），`as`、`satisfies`
  /// 与尖括号断言之内的则不是赋值目标。class 之外找不到声明，不必记录。
  #[inline]
  pub(super) fn record_private_write(&mut self, target: NodeId) {
    debug_assert!(self.is_ts());
    if self.state.class_depth != 0 {
      self.record_private_write_in_class(target);
    }
  }

  /// [`Self::record_private_write`] 在类体中的部分。不内联：赋值与更新是热路径，私有名称作目标很少。
  #[cold]
  #[inline(never)]
  fn record_private_write_in_class(&mut self, target: NodeId) {
    let mut target = target;
    loop {
      match self.ast.data(target) {
        NodeData::ParenthesizedExpression { expression }
        | NodeData::NonNullExpression { expression } => target = expression,
        NodeData::StaticMemberExpression { property, .. }
          if matches!(self.ast.data(property), NodeData::PrivateIdentifier { .. }) =>
        {
          // TypeScript 不查重，散列只在 JavaScript 中用到，见 `declare_private`。
          let key = NameKey {
            hash: 0,
            id: property,
          };
          self.scratch.private_names.references.push(key);
          return;
        }
        _ => return,
      }
    }
  }

  /// 结束类体：检查本层的重复声明，解析本层的引用；未解析的引用留给外层 class，最外层仍有
  /// 未解析的引用时报错。出错时不截断：照常解析在第一个错误处结束；带恢复时报告全部错误，照常收尾。
  pub(super) fn exit_private_scope(&mut self, scope: PrivateScope) -> Result<(), Failed> {
    self.state.class_depth -= 1;
    if !self.records_private_names() {
      self.check_private_writes(scope)?;
      self
        .scratch
        .private_names
        .declarations
        .truncate(scope.declarations);
      if self.state.class_depth == 0 {
        // 外层 class 都没有声明的引用由 checker 报普通诊断。
        self.scratch.private_names.references.clear();
      }
      return Ok(());
    }
    self.check_duplicate_private_names(scope.declarations)?;
    self.resolve_private_references(scope)?;
    self
      .scratch
      .private_names
      .declarations
      .truncate(scope.declarations);
    if self.state.class_depth == 0
      && let Some(&key) = self.scratch.private_names.references.first()
    {
      // 未解析的引用按源码顺序保留，第一项就是最早的一处。
      if !self.recovering() {
        return Err(self.error_at(key.id, ParseErrorKind::UndeclaredPrivateName));
      }
      // 声明可能就在丢弃的成员中
      if self
        .recovery
        .as_ref()
        .is_some_and(|recovery| !recovery.dropped_private())
      {
        for key in &self.scratch.private_names.references {
          self.report_at(key.id, ParseErrorKind::UndeclaredPrivateName)?;
        }
      }
      self.scratch.private_names.references.clear();
    }
    Ok(())
  }

  /// 本层私有名称不能重复，除非恰好是一个 getter 与一个 setter，且同为 static 或同为非 static
  /// （ES2026 §15.7.1）。有多处冲突时报告源码中最早出现的冲突项。
  fn check_duplicate_private_names(&mut self, base: usize) -> Result<(), Failed> {
    let declarations = &mut self.scratch.private_names.declarations;
    if declarations.len() - base < 2 {
      return Ok(());
    }
    let ast = &self.ast;
    let name = |id: NodeId| match ast.data(id) {
      NodeData::PrivateIdentifier { text } => ast.text(text),
      _ => unreachable!("private declarations name private identifiers"),
    };
    // 在栈末尾复制一份排序，同名项相邻且按源码顺序排列（见 `names` 模块），查完截断。
    let end = declarations.len();
    declarations.extend_from_within(base..end);
    let sorted = &mut declarations[end..];
    sort_by_name(sorted, |a, b| name(a).cmp(name(b)));
    let conflict = name_groups(sorted, |a, b| name(a) == name(b))
      .filter_map(|group| match group {
        [_] => None,
        [first, second, rest @ ..]
          if first.is_static == second.is_static
            && matches!(
              (first.kind, second.kind),
              (PrivateKind::Getter, PrivateKind::Setter)
                | (PrivateKind::Setter, PrivateKind::Getter)
            ) =>
        {
          rest.first().map(|third| third.key.id)
        }
        [_, second, ..] => Some(second.key.id),
        [] => None,
      })
      .min_by_key(|id| id.index());
    declarations.truncate(end);
    match conflict {
      Some(id) if !self.recovering() => {
        Err(self.error_at(id, ParseErrorKind::DuplicatePrivateName))
      }
      Some(_) => self.report_duplicate_private_names(base),
      None => Ok(()),
    }
  }

  /// 带恢复时报告本层全部冲突项，规则见 [`Self::check_duplicate_private_names`]。
  #[cold]
  fn report_duplicate_private_names(&self, base: usize) -> Result<(), Failed> {
    let mut sorted = self.scratch.private_names.declarations[base..].to_vec();
    sort_by_name(&mut sorted, |a, b| {
      self.private_name(a).cmp(self.private_name(b))
    });
    for group in name_groups(&sorted, |a, b| self.private_name(a) == self.private_name(b)) {
      let accessors = matches!(
        group,
        [first, second, ..]
          if first.is_static == second.is_static
            && matches!(
              (first.kind, second.kind),
              (PrivateKind::Getter, PrivateKind::Setter)
                | (PrivateKind::Setter, PrivateKind::Getter)
            )
      );
      let allowed = if accessors { 2 } else { 1 };
      for declaration in &group[allowed..] {
        self.report_at(declaration.key.id, ParseErrorKind::DuplicatePrivateName)?;
      }
    }
    Ok(())
  }

  /// 本层的引用（`references[scope.references..]`）中有同名声明的移出栈，其余按源码顺序压回
  /// `scope.references` 处交给外层。
  fn resolve_private_references(&mut self, scope: PrivateScope) -> Result<(), Failed> {
    let PrivateNames {
      declarations,
      references,
    } = &mut self.scratch.private_names;
    if references.len() == scope.references {
      return Ok(());
    }
    let ast = &self.ast;
    let name = |id: NodeId| match ast.data(id) {
      NodeData::PrivateIdentifier { text } => ast.text(text),
      _ => unreachable!("private names are private identifiers"),
    };
    // 本层声明的查找键排序后放在 `names` 暂存栈末尾。
    let keys = &mut self.scratch.names;
    let top = keys.len();
    keys.extend(declarations[scope.declarations..].iter().map(|d| d.key));
    let sorted = &mut keys[top..];
    sort_by_name(sorted, |a, b| name(a).cmp(name(b)));
    let mut write = scope.references;
    for read in scope.references..references.len() {
      let reference = references[read];
      if !contains_name(sorted, reference, |a, b| name(a).cmp(name(b))) {
        references[write] = reference;
        write += 1;
      }
    }
    references.truncate(write);
    keys.truncate(top);
    Ok(())
  }
  /// TypeScript：本层作赋值目标的引用中，本层有同名声明的移出栈，其余按源码顺序压回
  /// `scope.references` 处交给外层。`lookupSymbolForPrivateIdentifierDeclaration` 取到的符号的
  /// `ValueDeclaration` 是第一个同名声明，它是方法时报 TS2803，报源码中最早的一处。作赋值目标的
  /// 引用很少，逐个线性查找。带恢复时每一处都报告。
  fn check_private_writes(&mut self, scope: PrivateScope) -> Result<(), Failed> {
    let recovery = if self.recovering() {
      self.recovery.as_deref()
    } else {
      None
    };
    let PrivateNames {
      declarations,
      references,
    } = &mut self.scratch.private_names;
    if references.len() == scope.references {
      return Ok(());
    }
    let ast = &self.ast;
    let name = |id: NodeId| match ast.data(id) {
      NodeData::PrivateIdentifier { text } => ast.text(text),
      _ => unreachable!("private names are private identifiers"),
    };
    let local = &declarations[scope.declarations..];
    let mut write = scope.references;
    let mut error: Option<NodeId> = None;
    for read in scope.references..references.len() {
      let reference = references[read];
      let declaration = local
        .iter()
        .find(|declaration| name(declaration.key.id) == name(reference.id));
      match declaration {
        Some(declaration) if declaration.kind == PrivateKind::Method => {
          if let Some(recovery) = recovery {
            recovery.record(ParseError {
              offset: ast.span(reference.id).start,
              kind: ParseErrorKind::PrivateMethodAssignment,
            });
          } else if error.is_none_or(|first| reference.id.index() < first.index()) {
            error = Some(reference.id);
          }
        }
        Some(_) => {}
        None => {
          references[write] = reference;
          write += 1;
        }
      }
    }
    references.truncate(write);
    match error {
      Some(id) => Err(self.error_at(id, ParseErrorKind::PrivateMethodAssignment)),
      None => Ok(()),
    }
  }
}
