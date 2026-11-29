//! 对已有语法树执行作用域检查，或建立单文件名称绑定模型。

mod model;
mod walk;

use crate::{
  Language, ParseError, SourceType,
  ast::{NodeData, VariableKind},
  syntax::Parsed,
};
pub use model::{BindingResolution, Name, NameSpace, Scope, ScopeId, ScopeKind, Semantic};

/// 没有词法声明、catch 参数或 Module 函数声明时，所有 var 名都可以重名。
/// 只扫描已有的扁平节点，创建语法树期间无需记录标志或事件。
fn needs_scope_check(parsed: &Parsed<'_, '_>) -> bool {
  parsed.options.language == Language::JavaScript
    && parsed.ast().node_data().iter().any(|node| match node {
      NodeData::VariableDeclaration { kind, .. } => *kind != VariableKind::Var,
      NodeData::CatchClause { param: Some(_), .. } => true,
      NodeData::FunctionDeclaration { .. } => parsed.options.source_type == SourceType::Module,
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

/// 是否在建模的同一次语法树遍历中报告作用域诊断。
#[derive(Clone, Copy, Debug, Default)]
pub struct AnalyzeOptions {
  pub check: bool,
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
