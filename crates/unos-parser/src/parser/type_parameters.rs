//! TypeScript 的类型参数列表 `<T, const U extends V = W>`，对应 TypeScript main
//! `tsc/internal/parser/parser.go` 的 `parseTypeParameters`、`parseTypeParameter`，以及
//! `tsc/internal/checker/grammarchecks.go` 中对类型参数的语法检查（`checkGrammarTypeParameterList`、
//! `checkGrammarModifiers`）。

use super::{Failed, NameRole, ParseError, ParseErrorKind, Parser, TokenKind, is_name_token};
use crate::ast::{NodeData, NodeId, TypeParameterFlags};
use crate::parser::identifier::Contextual;

/// 类型参数列表所属的声明，决定哪些修饰符可以出现（grammarchecks.go `checkGrammarModifiers`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TypeParameterOwner {
  /// 函数、方法与箭头函数：可以有 `const`，不能有 `in`、`out`（TS1274）。
  Function,
  /// 接口与类型别名：可以有 `in`、`out`，不能有 `const`（TS1277）。
  Declaration,
  /// class：三种修饰符都可以有。
  Class,
}

impl<const CHECK: bool, const TOKENS: bool> Parser<'_, '_, CHECK, TOKENS> {
  /// 当前 token 是 `<` 时解析类型参数列表，否则返回 `None`。
  #[inline]
  pub(super) fn optional_type_parameters(
    &mut self,
    owner: TypeParameterOwner,
  ) -> Result<Option<NodeId>, Failed> {
    if self.state.current_token.kind == TokenKind::Less {
      return self.type_parameter_list(owner).map(Some);
    }
    Ok(None)
  }

  /// 类型参数列表，当前 token 是 `<`（parser.go `parseTypeParameters`）。返回 TypeParameterList。
  ///
  /// 列表允许尾逗号（`parseBracketedList` 按 `parseDelimitedList` 解析），空列表是 TS1098
  /// （`checkGrammarTypeParameterList`），位置是 `<`。
  #[cold]
  pub(super) fn type_parameter_list(
    &mut self,
    owner: TypeParameterOwner,
  ) -> Result<NodeId, Failed> {
    let start = self.expect(TokenKind::Less)?.start;
    if self.state.current_token.kind == TokenKind::Greater {
      return Err(self.fail(ParseError {
        offset: start,
        kind: ParseErrorKind::EmptyTypeParameterList,
      }));
    }
    let top = self.scratch.list.len();
    while self.state.current_token.kind != TokenKind::Greater {
      let parameter = self.type_parameter(owner)?;
      self.scratch.list.push(parameter);
      if self.state.current_token.kind != TokenKind::Comma {
        break;
      }
      self.advance()?;
    }
    self.expect(TokenKind::Greater)?;
    let parameters = self.flush_list(top);
    Ok(self.finish(start, NodeData::TypeParameterList { parameters }))
  }

  /// 一个类型参数（parser.go `parseTypeParameter`）：修饰符、名称、`extends` 约束与 `=` 默认值。
  fn type_parameter(&mut self, owner: TypeParameterOwner) -> Result<NodeId, Failed> {
    let start = self.state.current_token.span.start;
    let mut flags = TypeParameterFlags::NONE;
    while let Some(modifier) = self.type_parameter_modifier()? {
      let offset = self.state.current_token.span.start;
      let invalid = match modifier {
        // TS1273：其他修饰符不能用在类型参数上。
        None => true,
        // TS1277：`const` 只用于函数、方法与 class 的类型参数。
        Some(TypeParameterFlags::CONST) => owner == TypeParameterOwner::Declaration,
        // TS1274：`in`、`out` 只用于 class、接口与类型别名的类型参数；重复时 TS1030，
        // `out` 之后的 `in` 是 TS1029。
        Some(variance) => {
          owner == TypeParameterOwner::Function
            || flags.contains(variance)
            || variance == TypeParameterFlags::IN && flags.contains(TypeParameterFlags::OUT)
        }
      };
      if invalid {
        return Err(self.fail(ParseError {
          offset,
          kind: ParseErrorKind::InvalidTypeParameterModifier,
        }));
      }
      if let Some(modifier) = modifier {
        flags = flags.with(modifier);
      }
      self.advance()?;
    }
    let name = self.identifier(NameRole::TypeBinding)?;
    let constraint = if self.state.current_token.kind == TokenKind::Extends {
      self.advance()?;
      Some(self.ts_type()?)
    } else {
      None
    };
    let default = if self.state.current_token.kind == TokenKind::Equal {
      self.advance()?;
      Some(self.ts_type()?)
    } else {
      None
    };
    Ok(self.finish(
      start,
      NodeData::TypeParameter {
        name,
        constraint,
        default,
        flags,
      },
    ))
  }

  /// 当前 token 是否作类型参数的修饰符（parser.go `parseModifiersEx` 在 `permitConstAsModifier`
  /// 时调用的 `tryParseModifier`）：修饰符的拼写之后同一行是名称、字符串、数字、`[`、`{`、`*` 或
  /// `...`（`nextTokenIsOnSameLineAndCanFollowModifier`），`static` 之后可以换行。
  ///
  /// 不是修饰符时返回 `None`；是修饰符时返回 `Some(位)`，`const`、`in`、`out` 以外的修饰符为
  /// `Some(None)`。不消费 token。
  fn type_parameter_modifier(&self) -> Result<Option<Option<TypeParameterFlags>>, Failed> {
    let token = self.state.current_token;
    let (flag, static_) = match token.kind {
      TokenKind::Const => (Some(TypeParameterFlags::CONST), false),
      TokenKind::In => (Some(TypeParameterFlags::IN), false),
      TokenKind::Export => (None, false),
      TokenKind::Ident => match token.contextual {
        Contextual::Static => (None, true),
        Contextual::Abstract
        | Contextual::Async
        | Contextual::Override
        | Contextual::Private
        | Contextual::Protected
        | Contextual::Public
        | Contextual::Readonly => (None, false),
        _ if self.at_unescaped_word("out") => (Some(TypeParameterFlags::OUT), false),
        _ if self.at_unescaped_word("accessor") || self.at_unescaped_word("declare") => {
          (None, false)
        }
        _ => return Ok(None),
      },
      _ => return Ok(None),
    };
    let next = self.peek_token()?;
    let follows = (static_ || !next.line_break_before)
      && (is_name_token(next.kind)
        || matches!(
          next.kind,
          TokenKind::String
            | TokenKind::Number
            | TokenKind::BigInt
            | TokenKind::LBracket
            | TokenKind::LBrace
            | TokenKind::Star
            | TokenKind::DotDotDot
        ));
    Ok(follows.then_some(flag))
  }
}
