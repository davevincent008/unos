//! TypeScript 全局增强 `declare global` 体中的 import 与 export（TS2667、TS2666）。
//!
//! 出处是 TypeScript main（核对时为 `b7dbe4cb`）：checker.go `checkModuleDeclaration` 对模块增强体中的
//! 每条语句调用 `checkModuleAugmentationElement`；是否为模块增强见 ast/utilities.go
//! `IsModuleAugmentationExternal`：模块文件顶层的 ambient 模块（以字符串命名或 `global`），或非模块文件中
//! 直接位于顶层 ambient 模块体中的 ambient 模块。
//!
//! 只检查 `global`。对 `declare module "m"`，tsc 只在 `m` 能够解析、增强已并入目标模块时才检查体
//! （`checkBody`），否则至多报普通诊断 TS2664；解析器只看一个文件，无法确定输入非法，总是接受。

use super::{Failed, ParseErrorKind, Parser};
use crate::ast::{ModuleKeyword, NodeData, NodeId};

impl<const CHECK: bool> Parser<'_, '_, CHECK> {
  /// `global` 的体 `block` 解析完后调用：含有模块增强中不允许的语句时，留给
  /// [`Self::check_global_augmentations`] 在文件结束时判定。
  pub(super) fn note_global_augmentation(&mut self, block: NodeId) {
    if let NodeData::ModuleBlock { body } = self.ast.data(block)
      && self
        .ast
        .children(body)
        .iter()
        .any(|&statement| self.augmentation_element_error(statement).is_some())
    {
      self.state.global_augmentation_elements = true;
    }
  }

  /// 文件结束时检查各全局增强的体。`top` 是顶层语句在 `scratch.list` 中的起点。
  #[cold]
  #[inline(never)]
  pub(super) fn check_global_augmentations(&self, top: usize) -> Result<(), Failed> {
    let module = self.file_is_module(top);
    for &statement in &self.scratch.list[top..] {
      if module {
        self.check_global_augmentation(statement)?;
      } else if let Some((_, body)) = self.ambient_module_body(statement) {
        for &nested in body {
          self.check_global_augmentation(nested)?;
        }
      }
    }
    Ok(())
  }

  /// `statement` 是带体的 `global` 时检查它的体。
  fn check_global_augmentation(&self, statement: NodeId) -> Result<(), Failed> {
    if let Some((ModuleKeyword::Global, body)) = self.ambient_module_body(statement) {
      for &element in body {
        if let Some(kind) = self.augmentation_element_error(element) {
          return Err(self.error_at(element, kind));
        }
      }
    }
    Ok(())
  }

  /// `statement` 是 ambient 模块（ast/utilities.go `IsAmbientModule`）且有体时，返回关键字与体中的语句。
  /// 带 `export` 的已报 TS2668，不必考虑。
  fn ambient_module_body(&self, statement: NodeId) -> Option<(ModuleKeyword, &[NodeId])> {
    let NodeData::ModuleDeclaration {
      name,
      body: Some(body),
      keyword,
      ..
    } = self.ast.data(statement)
    else {
      return None;
    };
    if keyword != ModuleKeyword::Global
      && !matches!(self.ast.data(name), NodeData::StringLiteral { .. })
    {
      return None;
    }
    let NodeData::ModuleBlock { body } = self.ast.data(body) else {
      return None;
    };
    Some((keyword, self.ast.children(body)))
  }

  /// checker.go `checkModuleAugmentationElement`：`statement` 在模块增强中的错误。`import x = A.B`、带
  /// `export` 修饰符的声明（含 `export default` 的函数、class 与接口）都允许。
  fn augmentation_element_error(&self, statement: NodeId) -> Option<ParseErrorKind> {
    let element = match self.ast.data(statement) {
      // `export import x = …` 在 tsc 中是带修饰符的 ImportEqualsDeclaration。
      NodeData::ExportNamedDeclaration {
        declaration: Some(declaration),
        ..
      } => declaration,
      _ => statement,
    };
    match self.ast.data(element) {
      NodeData::ImportDeclaration { .. } => Some(ParseErrorKind::ImportInModuleAugmentation),
      NodeData::ImportEqualsDeclaration { reference, .. } => matches!(
        self.ast.data(reference),
        NodeData::ExternalModuleReference { .. }
      )
      .then_some(ParseErrorKind::ImportInModuleAugmentation),
      NodeData::ExportNamedDeclaration { .. }
      | NodeData::ExportAllDeclaration { .. }
      | NodeData::ExportAssignment { .. } => Some(ParseErrorKind::ExportInModuleAugmentation),
      NodeData::ExportDefaultDeclaration { declaration } => (!matches!(
        self.ast.data(declaration),
        NodeData::FunctionDeclaration { .. }
          | NodeData::ClassDeclaration { .. }
          | NodeData::InterfaceDeclaration { .. }
      ))
      .then_some(ParseErrorKind::ExportInModuleAugmentation),
      _ => None,
    }
  }
}
