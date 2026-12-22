//! TypeScript 语句开头的修饰符组合。
//!
//! tsc 先用 parser.go `scanStartOfDeclaration` 判断语句是否开始声明：修饰符（`declare`、`abstract`、
//! `export` 等）之后是声明关键字时按声明解析，修饰符再由 grammarchecks.go `checkGrammarModifiers`
//! 检查；否则按表达式语句解析，表达式之后不能插入分号时由 `parseErrorForMissingSemicolonAfter` 报错，
//! 但 `declare` 例外（tsc 认为 `declare` 开始的声明解析失败时已经报过错，不再报）。
//!
//! 合法的组合（`declare class`、`export declare abstract class` 等）由各声明的解析函数处理。这里只在
//! 它们之外的冷路径上调用：重新按 tsc 扫描，确定的语法错误照常报告，无法判定的仍报尚未支持。

use super::identifier::is_name_token;
use super::{BodyKind, Context, ParseError, ParseErrorKind, Parser, TokenKind};

/// `scanStartOfDeclaration` 循环中跳过的修饰符。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Modifier {
  Abstract,
  Accessor,
  Async,
  Declare,
  Private,
  Protected,
  Public,
  Readonly,
  Static,
  Export,
}

impl Modifier {
  const fn bit(self) -> u16 {
    1 << self as u16
  }
}

/// 修饰符之后的声明，只区分 `checkGrammarModifiers` 用到的种类。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DeclarationKind {
  Class,
  Function,
  /// import 声明与 `import x = …`。
  Import,
  /// `export =` 与 `export default`：tsc 的 ExportAssignment 不能有修饰符（TS1120）。
  ExportAssignment,
  /// `export *`、`export { … }`、`export as namespace`、`export type { … }`：不能有修饰符（TS1193、
  /// TS1184）。
  ExportDeclaration,
  /// 变量、枚举、接口、类型别名与模块声明。
  Other,
}

/// [`Parser::scan_declaration_start`] 的结果。
#[derive(Debug)]
pub(super) enum DeclarationStart {
  /// tsc 按声明解析：语句开头的修饰符（按出现顺序，带位置）与之后的声明。
  Declaration {
    modifiers: Vec<(Modifier, u32)>,
    kind: DeclarationKind,
  },
  /// tsc 按表达式语句解析。
  Expression,
  /// 无法判定：`using` 声明、装饰器、lexer 报错等。
  Unknown,
}

impl<const CHECK: bool> Parser<'_, '_, CHECK> {
  /// 从语句开头 `start`（token 边界）按 tsc parser.go `scanStartOfDeclaration` 扫描。只用于冷路径：
  /// 克隆 lexer 逐个预读，修饰符记在堆上。
  pub(super) fn scan_declaration_start(&self, start: u32) -> DeclarationStart {
    let mut lexer = self.lexer.at_offset(start as usize);
    let mut modifiers = Vec::new();
    let Ok(mut token) = lexer.next() else {
      return DeclarationStart::Unknown;
    };
    let declaration = |modifiers, kind| DeclarationStart::Declaration { modifiers, kind };
    loop {
      let word = (token.kind == TokenKind::Ident && !token.contains_escape)
        .then(|| self.ast.source_text(token.span));
      let Ok(next) = lexer.clone().next() else {
        return DeclarationStart::Unknown;
      };
      // tsc `isIdentifier`：标识符与上下文关键字；`yield`、`await` 只在相应上下文之外。
      let identifier = match next.kind {
        TokenKind::Ident => true,
        TokenKind::Yield => !self.state.context.contains(Context::YIELD),
        TokenKind::Await => !self.state.context.contains(Context::AWAIT),
        _ => false,
      };
      let modifier = match (token.kind, word) {
        (TokenKind::Class, _) => return declaration(modifiers, DeclarationKind::Class),
        (TokenKind::Function, _) => return declaration(modifiers, DeclarationKind::Function),
        (TokenKind::Var | TokenKind::Const | TokenKind::Enum, _) | (_, Some("let")) => {
          return declaration(modifiers, DeclarationKind::Other);
        }
        (TokenKind::Await, _) | (_, Some("using")) => return DeclarationStart::Unknown,
        (_, Some("interface" | "type" | "defer" | "source")) => {
          return if identifier && !next.line_break_before {
            declaration(modifiers, DeclarationKind::Other)
          } else {
            DeclarationStart::Expression
          };
        }
        (_, Some("module" | "namespace")) => {
          return if (identifier || next.kind == TokenKind::String) && !next.line_break_before {
            declaration(modifiers, DeclarationKind::Other)
          } else {
            DeclarationStart::Expression
          };
        }
        (_, Some("global")) => {
          return if matches!(
            next.kind,
            TokenKind::LBrace | TokenKind::Ident | TokenKind::Export
          ) {
            declaration(modifiers, DeclarationKind::Other)
          } else {
            DeclarationStart::Expression
          };
        }
        (TokenKind::Import, _) => {
          return if is_name_token(next.kind)
            || matches!(
              next.kind,
              TokenKind::String | TokenKind::Star | TokenKind::LBrace
            ) {
            declaration(modifiers, DeclarationKind::Import)
          } else {
            DeclarationStart::Expression
          };
        }
        (TokenKind::Export, _) => {
          let next_word = (next.kind == TokenKind::Ident && !next.contains_escape)
            .then(|| self.ast.source_text(next.span));
          match (next.kind, next_word) {
            (TokenKind::Equal | TokenKind::Default, _) => {
              return declaration(modifiers, DeclarationKind::ExportAssignment);
            }
            (TokenKind::Star | TokenKind::LBrace, _) | (_, Some("as")) => {
              return declaration(modifiers, DeclarationKind::ExportDeclaration);
            }
            (TokenKind::At, _) | (_, Some("type")) => return DeclarationStart::Unknown,
            _ => Modifier::Export,
          }
        }
        (_, Some("static")) => Modifier::Static,
        (_, Some(word)) => {
          let modifier = match word {
            "abstract" => Modifier::Abstract,
            "accessor" => Modifier::Accessor,
            "async" => Modifier::Async,
            "declare" => Modifier::Declare,
            "private" => Modifier::Private,
            "protected" => Modifier::Protected,
            "public" => Modifier::Public,
            "readonly" => Modifier::Readonly,
            _ => return DeclarationStart::Expression,
          };
          // 这些修饰符之后换行时按 ASI 结束；`declare type` 总是开始类型别名。
          if next.line_break_before {
            return DeclarationStart::Expression;
          }
          if modifier == Modifier::Declare
            && next.kind == TokenKind::Ident
            && !next.contains_escape
            && self.ast.source_text(next.span) == "type"
          {
            modifiers.push((modifier, token.span.start));
            return declaration(modifiers, DeclarationKind::Other);
          }
          modifier
        }
        _ => return DeclarationStart::Expression,
      };
      modifiers.push((modifier, token.span.start));
      token = match lexer.next() {
        Ok(next) => next,
        Err(_) => return DeclarationStart::Unknown,
      };
    }
  }

  /// tsc 按声明解析时，修饰符的第一个语法类诊断（grammarchecks.go `checkGrammarModifiers`，先经
  /// `reportObviousModifierErrors`；export 声明另见 checker.go `checkExportAssignment`、
  /// `checkExportDeclaration`）。`body_kind` 是语句所在的列表。没有确定的诊断时返回 `None`，由调用方
  /// 报尚未支持。
  pub(super) fn statement_modifier_error(
    &self,
    modifiers: &[(Modifier, u32)],
    kind: DeclarationKind,
    body_kind: BodyKind,
  ) -> Option<ParseError> {
    use Modifier::{
      Abstract, Accessor, Async, Declare, Export, Private, Protected, Public, Readonly, Static,
    };
    let error = |offset, kind| Some(ParseError { offset, kind });
    let invalid = |offset| error(offset, ParseErrorKind::InvalidModifier);
    let top_level = matches!(body_kind, BodyKind::Program | BodyKind::ModuleBlock);
    // `findFirstIllegalModifier`：模块与命名空间体之外，第一个修饰符须是函数的 `async` 或 class 的
    // `abstract`，变量、枚举、接口与类型别名不能带修饰符（TS1184）；模块、import 与 export 声明不在这里
    // 检查。
    if !top_level && let Some(&(first, offset)) = modifiers.first() {
      let allowed = match kind {
        DeclarationKind::Function => first == Async,
        DeclarationKind::Class => first == Abstract,
        DeclarationKind::Other => false,
        _ => true,
      };
      if !allowed {
        return error(offset, ParseErrorKind::ModifierNotAllowedHere);
      }
    }
    let ambient_module = self
      .state
      .context
      .only(Context::AMBIENT.with(Context::NAMESPACE))
      == Context::AMBIENT.with(Context::NAMESPACE);
    let mut seen = 0u16;
    let has = |seen: u16, modifiers: &[Modifier]| modifiers.iter().any(|m| seen & m.bit() != 0);
    for &(modifier, offset) in modifiers {
      let found = match modifier {
        // TS1028、TS1029；语句上的可访问性修饰符与 `static` 报 TS1044。
        Public | Protected | Private => {
          has(
            seen,
            &[
              Public, Protected, Private, Static, Accessor, Readonly, Async,
            ],
          ) || top_level
        }
        Static => has(seen, &[Static, Readonly, Async, Accessor]) || top_level,
        // TS1275、TS1024：语句不是属性声明。
        Accessor | Readonly => true,
        Export => has(seen, &[Export, Declare, Abstract, Async]),
        Declare => {
          if has(seen, &[Declare, Abstract]) {
            return invalid(offset);
          }
          if has(seen, &[Async]) {
            return error(offset, ParseErrorKind::AsyncInAmbientContext);
          }
          if ambient_module {
            return error(offset, ParseErrorKind::DeclareInAmbientContext);
          }
          has(seen, &[Accessor])
        }
        // TS1030；TS1242：只有 class 可以是 abstract。
        Abstract => has(seen, &[Abstract]) || kind != DeclarationKind::Class,
        Async => {
          if has(seen, &[Async]) {
            return invalid(offset);
          }
          if has(seen, &[Declare]) || self.state.context.contains(Context::AMBIENT) {
            return error(offset, ParseErrorKind::AsyncInAmbientContext);
          }
          has(seen, &[Abstract])
        }
      };
      if found {
        return invalid(offset);
      }
      seen |= modifier.bit();
    }
    let first = modifiers.first().map(|&(_, offset)| offset)?;
    match kind {
      // TS1079：import 声明不能带 `declare`，位置是最后一个 `declare`。
      DeclarationKind::Import if has(seen, &[Declare]) => modifiers
        .iter()
        .rev()
        .find(|&&(modifier, _)| modifier == Declare)
        .and_then(|&(_, offset)| invalid(offset)),
      DeclarationKind::ExportAssignment | DeclarationKind::ExportDeclaration => {
        error(first, ParseErrorKind::ExportWithModifiers)
      }
      // `checkGrammarAsyncModifier` 的 TS1042：`async` 只能修饰函数。
      _ if has(seen, &[Async]) && kind != DeclarationKind::Function => modifiers
        .iter()
        .find(|&&(modifier, _)| modifier == Async)
        .and_then(|&(_, offset)| invalid(offset)),
      _ => None,
    }
  }

  /// 语句开头的修饰符组合不是已支持的声明时（冷路径）：tsc 按声明解析就报告修饰符的诊断，没有确定的
  /// 诊断时报尚未支持。`start` 是语句开头（含 `export`），`body_kind` 是语句所在的列表。返回 `None`
  /// 表示 tsc 按表达式语句解析。
  pub(super) fn unusual_modifiers(&self, start: u32, body_kind: BodyKind) -> Option<super::Failed> {
    match self.scan_declaration_start(start) {
      DeclarationStart::Expression => None,
      DeclarationStart::Declaration { modifiers, kind } => Some(
        match self.statement_modifier_error(&modifiers, kind, body_kind) {
          Some(error) => self.fail(error),
          None => self.unsupported_statement(),
        },
      ),
      DeclarationStart::Unknown => Some(self.unsupported_statement()),
    }
  }
}
