//! 对已有语法树执行作用域检查，或建立单文件名称绑定模型。

mod model;
mod walk;

use crate::{ParseError, syntax::Parsed};
pub use model::{
  Access, BindingResolution, Name, NameSpace, Scope, ScopeId, ScopeKind, Semantic, Symbol,
  SymbolId, SymbolIndex, SymbolKind,
};

/// 没有词法声明（含 class 声明与块级函数声明）、catch 参数或 Module 函数声明时，所有 var 名都
/// 可以重名，无需遍历语法树。
/// 是否出现这些语法由 parser 记录（见 `SemanticFacts::scope_rules`）。
fn needs_scope_check(parsed: &Parsed<'_, '_>) -> bool {
  #[cfg(debug_assertions)]
  assert_eq!(
    parsed.facts.scope_rules,
    scan_scope_rules(parsed),
    "parser 记录的 scope_rules 与逐节点扫描不一致：新增的声明类语法须在 parser 中置位"
  );
  !parsed.options.language.is_typescript() && parsed.facts.scope_rules
}

/// 逐节点扫描得出的 `scope_rules`，只在 debug 构建中核对 parser 的记录。
#[cfg(debug_assertions)]
fn scan_scope_rules(parsed: &Parsed<'_, '_>) -> bool {
  use crate::{
    SourceType,
    ast::{NodeData, VariableKind},
  };
  let ast = parsed.ast();
  // 箭头函数的 `{ … }` 体也是块语句节点，但其中的函数声明是 var 名。
  let mut arrow_bodies: Vec<usize> = ast
    .node_data()
    .iter()
    .filter_map(|node| match *node {
      NodeData::ArrowFunctionExpression { body, .. } => Some(body.index() as usize),
      _ => None,
    })
    .collect();
  arrow_bodies.sort_unstable();
  // 块与 `case` 子句中的函数声明是词法声明；catch 块也是块语句节点。Annex B.3.1 的带标签
  // 函数声明按标签链所在的列表声明。
  let has_function = |list| {
    ast.children(list).iter().any(|&item| {
      let mut item = item;
      while let NodeData::LabeledStatement { body, .. } = ast.data(item) {
        item = body;
      }
      matches!(ast.data(item), NodeData::FunctionDeclaration { .. })
    })
  };
  ast
    .node_data()
    .iter()
    .enumerate()
    .any(|(index, node)| match *node {
      NodeData::VariableDeclaration { kind, .. } => kind != VariableKind::Var,
      NodeData::CatchClause { param: Some(_), .. } => true,
      // Module 顶层的函数声明是词法名，函数体中的仍是 var 名。
      NodeData::Program { statements } => {
        parsed.options.source_type == SourceType::Module && has_function(statements)
      }
      NodeData::ClassDeclaration { .. } => true,
      NodeData::ImportDeclaration { .. }
      | NodeData::ExportNamedDeclaration { .. }
      | NodeData::ExportDefaultDeclaration { .. }
      | NodeData::ExportAllDeclaration { .. }
      | NodeData::ImportEqualsDeclaration { .. }
      | NodeData::ExportAssignment { .. }
      | NodeData::NamespaceExportDeclaration { .. } => true,
      NodeData::BlockStatement { body } => {
        arrow_bodies.binary_search(&index).is_err() && has_function(body)
      }
      NodeData::SwitchCase { consequent, .. } => has_function(consequent),
      // Annex B.3.3：`if` 子句中的函数声明是它自己的块中的词法名。
      NodeData::IfStatement {
        consequent,
        alternate,
        ..
      } => [Some(consequent), alternate]
        .into_iter()
        .flatten()
        .any(|clause| matches!(ast.data(clause), NodeData::FunctionDeclaration { .. })),
      // TypeScript 的循环体可以是函数声明，与 `if` 子句中的一样按块中的函数记录。
      NodeData::WhileStatement { body, .. }
      | NodeData::DoWhileStatement { body, .. }
      | NodeData::ForStatement { body, .. }
      | NodeData::ForInStatement { body, .. }
      | NodeData::ForOfStatement { body, .. } => {
        matches!(ast.data(body), NodeData::FunctionDeclaration { .. })
      }
      _ => false,
    })
}

/// heritage 子句中是否有类型引用之外的表达式，由 parser 记录（见 `SemanticFacts::heritage_expressions`）。
fn has_heritage_expressions(parsed: &Parsed<'_, '_>) -> bool {
  #[cfg(debug_assertions)]
  assert_eq!(
    parsed.facts.heritage_expressions,
    scan_heritage_expressions(parsed),
    "parser 记录的 heritage_expressions 与逐节点扫描不一致"
  );
  parsed.facts.heritage_expressions
}

/// 逐节点扫描得出的 `heritage_expressions`，只在 debug 构建中核对 parser 的记录。
#[cfg(debug_assertions)]
fn scan_heritage_expressions(parsed: &Parsed<'_, '_>) -> bool {
  use crate::ast::NodeData;
  let ast = parsed.ast();
  ast.node_data().iter().any(|node| match *node {
    NodeData::HeritageClause { types } => ast
      .children(types)
      .iter()
      .any(|&element| !matches!(ast.data(element), NodeData::TypeReference { .. })),
    _ => false,
  })
}

/// 检查 JS 声明名的作用域冲突。TS 的语法类诊断已由语法入口处理。
///
/// # Errors
/// 返回首个作用域规则的诊断，包括尚未实现的 Annex B 情形。
pub fn check(parsed: &Parsed<'_, '_>) -> Result<(), ParseError> {
  if needs_scope_check(parsed) {
    walk::run::<true, false>(parsed)?;
  }
  Ok(())
}

/// [`analyze`] 的选项。以后会增加字段，crate 外从 [`Default`] 开始用 `with_*` 方法设置。
///
/// ```
/// let options = unos_parser::semantic::AnalyzeOptions::default().with_check(true);
/// assert!(options.check);
/// ```
#[derive(Clone, Copy, Debug, Default)]
#[non_exhaustive]
pub struct AnalyzeOptions {
  /// 是否在建模的同一次语法树遍历中报告作用域诊断。
  pub check: bool,
}

impl AnalyzeOptions {
  /// 设置 [`Self::check`]。
  #[must_use]
  pub const fn with_check(mut self, check: bool) -> Self {
    self.check = check;
    self
  }
}

/// 建立当前文件中显式声明和标识符引用的静态绑定模型。
///
/// # Errors
/// 开启检查时返回与 [`check`] 相同的诊断。
pub fn analyze(parsed: &Parsed<'_, '_>, options: AnalyzeOptions) -> Result<Semantic, ParseError> {
  if options.check && needs_scope_check(parsed) {
    walk::run::<true, true>(parsed)
  } else {
    walk::run::<false, true>(parsed)
  }
}
