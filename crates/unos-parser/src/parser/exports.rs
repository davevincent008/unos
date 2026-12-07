//! Module 导出的早期错误所需的名称（ES2026 §16.2.1.1、§16.2.3）：从顶层语句的语法树取出
//! ExportedNames 与 ExportedBindings。
//!
//! 一遍检查的 parser 与 `semantic` 的独立检查都在退出 Module 顶层时调用
//! [`Declarations::exit_module_scope`](super::scope::Declarations::exit_module_scope)，由这里从
//! 同一批语句取出名称，两条路径的诊断因此一致。只在出现过 export 声明的 Module 中运行一次，
//! 遍历的是顶层语句与 export 声明中的绑定模式，不进入函数体或表达式。

use super::{ParseError, ParseErrorKind};
use crate::ast::{Ast, NodeData, NodeId};

/// 导出名节点 StringValue 的 WTF-8 字节：Identifier 或 StringLiteral 的值；`export default` 记为
/// ExportDefaultDeclaration 节点，名称是 `default`。TypeScript 中的 StringLiteral 可能含孤立代理项
/// （JavaScript 中是早期错误，见 `Parser::module_export_name`）。
#[inline]
pub(super) fn exported_name<'a>(ast: &'a Ast<'_, '_>, id: NodeId) -> &'a [u8] {
  match ast.data(id) {
    NodeData::ExportDefaultDeclaration { .. } => b"default",
    _ => ast.name_or_string_bytes(id),
  }
}

/// 把 `statements` 的 ExportedNames 追加到 `out`：export 声明的 BoundNames、各 ExportSpecifier
/// 的导出名、`export * as name` 的 `name`，以及代表 `default` 的 ExportDefaultDeclaration 节点。
/// `export * from` 不导出名称。
pub(super) fn exported_names(ast: &Ast<'_, '_>, statements: &[NodeId], out: &mut Vec<NodeId>) {
  for &statement in statements {
    match ast.data(statement) {
      NodeData::ExportNamedDeclaration {
        declaration: Some(declaration),
        ..
      } => bound_names(ast, declaration, out),
      NodeData::ExportNamedDeclaration { specifiers, .. } => {
        for &specifier in ast.children(specifiers) {
          if let NodeData::ExportSpecifier { exported, .. } = ast.data(specifier) {
            out.push(exported);
          }
        }
      }
      NodeData::ExportDefaultDeclaration { .. } => out.push(statement),
      NodeData::ExportAllDeclaration {
        exported: Some(exported),
        ..
      } => out.push(exported),
      _ => {}
    }
  }
}

/// 把没有 `from` 的 `export { … }` 中的本地名（ES2026 §16.2.3 ReferencedBindings，此时都是
/// Identifier）按源码顺序追加到 `out`。
pub(super) fn export_references(ast: &Ast<'_, '_>, statements: &[NodeId], out: &mut Vec<NodeId>) {
  for &statement in statements {
    if let NodeData::ExportNamedDeclaration {
      declaration: None,
      specifiers,
      source: None,
      ..
    } = ast.data(statement)
    {
      for &specifier in ast.children(specifiers) {
        if let NodeData::ExportSpecifier { local, .. } = ast.data(specifier) {
          out.push(local);
        }
      }
    }
  }
}

/// export 声明的 BoundNames（ES2026 §8.2.1）：变量声明中各绑定模式的标识符，函数或 class 的名称。
/// TypeScript 的接口声明不在 JavaScript 的检查范围内，不取名称。
///
/// 绑定模式用 `out` 末尾作显式栈展开，不递归：栈上的项在弹出时换成它的子项，标识符留在原位。
fn bound_names(ast: &Ast<'_, '_>, declaration: NodeId, out: &mut Vec<NodeId>) {
  match ast.data(declaration) {
    NodeData::VariableDeclaration { declarations, .. } => {
      let top = out.len();
      for &declarator in ast.children(declarations) {
        if let NodeData::VariableDeclarator { binding, .. } = ast.data(declarator) {
          out.push(binding);
        }
      }
      // `out[top..done]` 已展开为标识符，`out[done..]` 待展开。
      let mut done = top;
      while done < out.len() {
        match ast.data(out[done]) {
          NodeData::Identifier { .. } => done += 1,
          NodeData::Property { value, .. } => out[done] = value,
          NodeData::AssignmentPattern { left, .. } => out[done] = left,
          NodeData::RestElement { argument } => out[done] = argument,
          NodeData::ArrayPattern { elements: children }
          | NodeData::ObjectPattern {
            properties: children,
          } => {
            out.swap_remove(done);
            out.extend_from_slice(ast.children(children));
          }
          // Elision
          _ => {
            out.swap_remove(done);
          }
        }
      }
    }
    NodeData::FunctionDeclaration {
      name: Some(name), ..
    }
    | NodeData::ClassDeclaration {
      name: Some(name), ..
    } => out.push(name),
    _ => {}
  }
}

#[cold]
pub(super) fn duplicate_export(ast: &Ast<'_, '_>, id: NodeId) -> ParseError {
  ParseError {
    offset: ast.span(id).start as usize,
    kind: ParseErrorKind::DuplicateExport {
      name: match ast.data(id) {
        NodeData::ExportDefaultDeclaration { .. } => "default".to_owned(),
        _ => ast.name_or_string_value(id).to_string(),
      },
    },
  }
}

#[cold]
pub(super) fn undeclared_export(ast: &Ast<'_, '_>, local: NodeId) -> ParseError {
  ParseError {
    offset: ast.span(local).start as usize,
    kind: ParseErrorKind::UndeclaredExport {
      name: ast.identifier_name(local).to_owned(),
    },
  }
}
