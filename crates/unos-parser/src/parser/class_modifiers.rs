//! TypeScript 中 class 成员、参数与类型成员的修饰符。
//!
//! 对应 TypeScript main（核对时为 `b7dbe4cb`）`tsc/internal/parser/parser.go` 的 `parseModifiersEx`、
//! `tryParseModifier`，以及 `tsc/internal/checker/grammarchecks.go` 的 `checkGrammarModifiers`。tsc 先
//! 读取全部修饰符，再按元素的种类依次检查，这里相同。JavaScript 不经过这里。

use super::identifier::Contextual;
use super::type_members::can_follow_modifier;
use super::{Context, Failed, Lexer, ParseError, ParseErrorKind, Parser, TokenKind};
use crate::ast::{ClassElementFlags, NodeData, NodeId, TypeMemberFlags};
use crate::parser::Token;

/// ast.go `IsModifierKind` 中的各个修饰符。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Modifier {
  Public,
  Protected,
  Private,
  Static,
  Abstract,
  Override,
  Readonly,
  Declare,
  Accessor,
  Async,
  /// 总是不合法的 `const`、`export`、`default`、`in`、`out`。
  Other,
}

impl Modifier {
  /// 全部种类，下标是判别值。
  const ALL: [Self; 11] = [
    Self::Public,
    Self::Protected,
    Self::Private,
    Self::Static,
    Self::Abstract,
    Self::Override,
    Self::Readonly,
    Self::Declare,
    Self::Accessor,
    Self::Async,
    Self::Other,
  ];

  /// 对应的标志位；`async` 记在函数上，没有位。
  const fn flag(self) -> ClassElementFlags {
    match self {
      Self::Public => ClassElementFlags::PUBLIC,
      Self::Protected => ClassElementFlags::PROTECTED,
      Self::Private => ClassElementFlags::PRIVATE,
      Self::Static => ClassElementFlags::STATIC,
      Self::Abstract => ClassElementFlags::ABSTRACT,
      Self::Override => ClassElementFlags::OVERRIDE,
      Self::Readonly => ClassElementFlags::READONLY,
      Self::Declare => ClassElementFlags::DECLARE,
      Self::Accessor => ClassElementFlags::ACCESSOR,
      Self::Async | Self::Other => ClassElementFlags::NONE,
    }
  }
}

/// 最多记录的修饰符个数。[`Modifier`] 的有效种类不到这么多，写满时其中必有重复或不合法的一项，
/// 之后的不影响结果。
const MAX_MODIFIERS: u8 = 16;

/// 一个成员或参数的修饰符，按源码顺序。每个成员都会用到，所以保持在 16 字节以内：种类各占 4 位，
/// 只记首个修饰符的位置，报错时再重新扫描得到其他的（[`Parser::modifier_offset`]）。
#[derive(Clone, Copy)]
pub(super) struct Modifiers {
  kinds: u64,
  first: u32,
  flags: ClassElementFlags,
  len: u8,
  is_async: bool,
}

const _: () = assert!(size_of::<Modifiers>() <= 16);

impl Modifiers {
  pub(super) const EMPTY: Self = Self {
    kinds: 0,
    first: 0,
    flags: ClassElementFlags::NONE,
    len: 0,
    is_async: false,
  };

  fn push(&mut self, modifier: Modifier, offset: u32) {
    if self.len == 0 {
      self.first = offset;
    }
    if self.len < MAX_MODIFIERS {
      self.kinds |= (modifier as u64) << (4 * self.len);
      self.len += 1;
      self.flags = self.flags.with(modifier.flag());
      self.is_async |= modifier == Modifier::Async;
    }
  }

  fn kinds(self) -> impl Iterator<Item = Modifier> {
    (0..self.len).map(move |index| Modifier::ALL[(self.kinds >> (4 * index) & 0xf) as usize])
  }

  pub(super) fn is_empty(self) -> bool {
    self.len == 0
  }

  /// 首个修饰符的位置，没有修饰符时为 `None`。
  pub(super) fn first(self) -> Option<u32> {
    (self.len != 0).then_some(self.first)
  }

  pub(super) fn is_async(self) -> bool {
    self.is_async
  }

  pub(super) fn is_readonly(self) -> bool {
    self.flags.contains(ClassElementFlags::READONLY)
  }

  /// 首个不能出现在属性签名与索引签名上的修饰符的下标：`readonly` 之外的（TS1070、TS1071），或重复的
  /// `readonly`（TS1030）。
  fn first_invalid_on_type_member(self) -> Option<usize> {
    let mut kinds = self.kinds().enumerate();
    kinds
      .find_map(|(index, modifier)| (index > 0 || modifier != Modifier::Readonly).then_some(index))
  }

  /// 各修饰符的标志位。
  pub(super) fn flags(self) -> ClassElementFlags {
    self.flags
  }
}

/// 修饰符所修饰的元素，决定哪些修饰符可以出现。`private` 表示名称是 `#x`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ModifierTarget {
  Constructor,
  Method { private: bool },
  Accessor { private: bool },
  Property { private: bool },
  IndexSignature,
  Parameter,
}

impl<const CHECK: bool, const TOKENS: bool> Parser<'_, '_, CHECK, TOKENS> {
  /// 当前 token 是否可能是成员的修饰符，用来让多数成员不进入 [`Self::class_modifiers`]。`declare`、
  /// `accessor`、`out` 不在 lexer 的词表中，先比较长度。
  #[inline]
  pub(super) fn may_be_class_modifier(&self) -> bool {
    let token = self.state.current_token;
    match token.kind {
      TokenKind::Ident => {
        token.contextual != Contextual::None
          || token.contains_escape
          || matches!(token.span.end - token.span.start, 3 | 7 | 8)
      }
      TokenKind::Const | TokenKind::Export | TokenKind::Default | TokenKind::In => true,
      _ => false,
    }
  }

  /// 当前 token 是修饰符的拼写时返回它，不看后面的 token。
  fn modifier_word(&self) -> Option<Modifier> {
    let token = self.state.current_token;
    Some(match token.kind {
      TokenKind::Const | TokenKind::Export | TokenKind::Default | TokenKind::In => Modifier::Other,
      TokenKind::Ident => match token.contextual {
        Contextual::Public => Modifier::Public,
        Contextual::Protected => Modifier::Protected,
        Contextual::Private => Modifier::Private,
        Contextual::Static => Modifier::Static,
        Contextual::Abstract => Modifier::Abstract,
        Contextual::Override => Modifier::Override,
        Contextual::Readonly => Modifier::Readonly,
        Contextual::Async => Modifier::Async,
        _ if token.contains_escape => return None,
        _ => match self.ast.source_text(token.span) {
          "declare" => Modifier::Declare,
          "accessor" => Modifier::Accessor,
          "out" => Modifier::Other,
          _ => return None,
        },
      },
      _ => return None,
    })
  }

  /// class 成员或参数开头的修饰符，见 [`Self::modifiers`]。
  #[inline]
  pub(super) fn class_modifiers(&mut self) -> Result<Modifiers, Failed> {
    self.modifiers(false)
  }

  /// 接口或对象类型的成员开头的修饰符，见 [`Self::modifiers`]。
  #[inline]
  pub(super) fn type_member_modifiers(&mut self) -> Result<Modifiers, Failed> {
    self.modifiers(true)
  }

  /// 成员或参数开头的修饰符（parser.go `parseModifiersEx`）：其后能开始成员名时
  /// （`nextTokenCanFollowModifier`）才是修饰符，否则是成员名。`static {` 开始 static 块，第二个
  /// `static` 总是成员名。`const` 在 class 成员上与其他修饰符相同（`permitConstAsModifier`），在类型
  /// 成员上只有后接 `enum` 时才是修饰符。
  #[inline(never)]
  fn modifiers(&mut self, type_member: bool) -> Result<Modifiers, Failed> {
    let mut modifiers = Modifiers::EMPTY;
    let mut seen_static = false;
    while let Some(modifier) = self.modifier_word() {
      let token = self.state.current_token;
      let next = self.peek_token()?;
      let follows = can_follow_modifier(next);
      let same_line = !next.line_break_before;
      let is_modifier = match token.kind {
        TokenKind::Default => self.default_is_modifier(self.lexer.clone())?,
        TokenKind::Export => self.export_is_modifier()?,
        TokenKind::Const if type_member => next.kind == TokenKind::Enum,
        _ if modifier == Modifier::Static => {
          !seen_static && follows && next.kind != TokenKind::LBrace
        }
        _ => follows && same_line,
      };
      if !is_modifier {
        break;
      }
      seen_static |= modifier == Modifier::Static;
      modifiers.push(modifier, token.span.start);
      self.advance()?;
    }
    if self.state.current_token.contains_escape {
      self.check_escaped_modifier(seen_static, type_member)?;
    }
    Ok(modifiers)
  }

  /// 当前 token 含转义。解码后是 `static`、`get` 等，并且按 [`Self::modifiers`] 与 `at_accessor_keyword` 的条件是
  /// 修饰符时，tsc 由 parser.go `nextToken` 报 TS1260，否则它是成员名。须与下一个 token 同行的修饰符不必检查：
  /// 作成员名解析时也会报错。
  #[cold]
  #[inline(never)]
  fn check_escaped_modifier(&self, seen_static: bool, type_member: bool) -> Result<(), Failed> {
    let Some(word) = self.identifier_word(self.state.current_token) else {
      return Ok(());
    };
    let next = self.peek_token()?;
    let is_modifier = match &*word {
      "static" => !seen_static && can_follow_modifier(next) && next.kind != TokenKind::LBrace,
      "get" | "set" => self.at_accessor_keyword()?,
      "export" => self.export_is_modifier()?,
      "default" => self.default_is_modifier(self.lexer.clone())?,
      "const" => type_member && next.kind == TokenKind::Enum,
      _ => false,
    };
    if is_modifier {
      self.report_here(ParseErrorKind::EscapedKeyword)?;
    }
    Ok(())
  }

  /// 当前的 `export` 是否为修饰符（parser.go `nextTokenCanFollowModifier` 的 `export` 分支）。`export`
  /// 之后可以换行，所以 `export⏎a` 是修饰符，`export⏎default: T`、`export⏎type: T` 中则是成员名。
  #[cold]
  fn export_is_modifier(&self) -> Result<bool, Failed> {
    let mut lexer = self.lexer.clone();
    let mut next = lexer.next().map_err(|error| self.fail(error))?;
    if next.kind == TokenKind::Default {
      return self.default_is_modifier(lexer);
    }
    if next.kind == TokenKind::Ident && self.ast.source_text(next.span) == "type" {
      next = lexer.next().map_err(|error| self.fail(error))?;
    }
    // `canFollowExportModifier`。
    Ok(
      next.kind == TokenKind::At
        || can_follow_modifier(next)
          && !matches!(next.kind, TokenKind::Star | TokenKind::LBrace)
          && next.contextual != Contextual::As,
    )
  }

  /// `default` 是否为修饰符（parser.go `nextTokenCanFollowDefaultKeyword`），`lexer` 的游标在它之后。
  #[cold]
  fn default_is_modifier(&self, mut lexer: Lexer<'_, '_>) -> Result<bool, Failed> {
    let next = lexer.next().map_err(|error| self.fail(error))?;
    let expected = match next.contextual {
      Contextual::Interface => return Ok(true),
      Contextual::Abstract => TokenKind::Class,
      Contextual::Async => TokenKind::Function,
      _ => {
        return Ok(matches!(
          next.kind,
          TokenKind::Class | TokenKind::Function | TokenKind::At
        ));
      }
    };
    let after = lexer.next().map_err(|error| self.fail(error))?;
    Ok(after.kind == expected && !after.line_break_before)
  }

  /// 属性签名或索引签名上首个不合法的修饰符的位置（`checkGrammarModifiers`）。
  #[inline]
  pub(super) fn invalid_type_member_modifier(&self, modifiers: Modifiers) -> Option<u32> {
    if modifiers.is_empty() {
      return None;
    }
    let index = modifiers.first_invalid_on_type_member()?;
    Some(self.modifier_offset(modifiers, index))
  }

  /// 接口与对象类型中访问器签名的修饰符。`checkGrammarModifiers` 对它没有单独的规则，与非 `abstract`
  /// class 的访问器相同：可访问性修饰符、`static` 与 `override` 没有诊断。不合法时报
  /// [`ParseErrorKind::InvalidTypeMemberModifier`]。
  #[cold]
  pub(super) fn accessor_signature_modifiers(
    &mut self,
    start: u32,
    modifiers: Modifiers,
    private: bool,
  ) -> Result<TypeMemberFlags, Failed> {
    let target = ModifierTarget::Accessor { private };
    // 错误要换成类型成员的种类，不能先报告
    let checked = self.speculate(|parser| parser.check_modifiers(start, modifiers, target, false));
    if let Err(failed) = checked {
      let ParseError { offset, .. } = self.failure.take(failed);
      self.report_type_member_modifier(offset)?;
    }
    let mut flags = TypeMemberFlags::NONE;
    for (from, to) in [
      (ClassElementFlags::STATIC, TypeMemberFlags::STATIC),
      (ClassElementFlags::PUBLIC, TypeMemberFlags::PUBLIC),
      (ClassElementFlags::PROTECTED, TypeMemberFlags::PROTECTED),
      (ClassElementFlags::PRIVATE, TypeMemberFlags::PRIVATE),
      (ClassElementFlags::OVERRIDE, TypeMemberFlags::OVERRIDE),
    ] {
      if modifiers.flags.contains(from) {
        flags = flags.with(to);
      }
    }
    Ok(flags)
  }

  /// 修饰符 `offset` 不合法（[`ParseErrorKind::InvalidTypeMemberModifier`]）。
  #[cold]
  pub(super) fn report_type_member_modifier(&self, offset: u32) -> Result<(), Failed> {
    self.report(ParseError {
      offset,
      kind: ParseErrorKind::InvalidTypeMemberModifier,
    })
  }

  /// 按 `target` 检查修饰符的种类、顺序与组合（grammarchecks.go `checkGrammarModifiers`），报告第一个
  /// 不合法的修饰符。`start` 是元素的起点，
  /// `in_abstract_class` 为真时位于 `abstract` class 中。
  ///
  /// 涉及 `accessor` 的组合报 [`ParseErrorKind::InvalidAccessorModifier`]，ambient 中的 `async` 报
  /// [`ParseErrorKind::AsyncInAmbientContext`]，其余报 [`ParseErrorKind::InvalidModifier`]。
  #[inline]
  pub(super) fn check_modifiers(
    &self,
    start: u32,
    modifiers: Modifiers,
    target: ModifierTarget,
    in_abstract_class: bool,
  ) -> Result<(), Failed> {
    // 最常见的单个 `static` 可以用于一切成员。
    if modifiers.len == 1
      && modifiers.flags == ClassElementFlags::STATIC
      && target != ModifierTarget::Parameter
    {
      return Ok(());
    }
    self.check_modifier_list(start, modifiers, target, in_abstract_class)
  }

  #[inline(never)]
  fn check_modifier_list(
    &self,
    start: u32,
    modifiers: Modifiers,
    target: ModifierTarget,
    in_abstract_class: bool,
  ) -> Result<(), Failed> {
    use ClassElementFlags as Flags;
    let private_name = matches!(
      target,
      ModifierTarget::Method { private: true }
        | ModifierTarget::Accessor { private: true }
        | ModifierTarget::Property { private: true }
    );
    let property = matches!(target, ModifierTarget::Property { .. });
    let method = matches!(target, ModifierTarget::Method { .. });
    let ambient = self.state.context.contains(Context::AMBIENT);
    let mut seen = Flags::NONE;
    let mut seen_async = false;
    for (index, modifier) in modifiers.kinds().enumerate() {
      let has = |flag| seen.contains(flag);
      let accessibility = has(Flags::PUBLIC) || has(Flags::PROTECTED) || has(Flags::PRIVATE);
      let duplicate = modifier.flag() != Flags::NONE && has(modifier.flag());
      let invalid = duplicate
        || match modifier {
          // TS1248、TS1031、TS1274 等。
          Modifier::Other => true,
          // TS1028、TS1029、TS1243、TS18010；索引签名 TS1071。
          Modifier::Public | Modifier::Protected | Modifier::Private => {
            accessibility
              || has(Flags::OVERRIDE)
              || has(Flags::STATIC)
              || has(Flags::READONLY)
              || seen_async
              || has(Flags::ABSTRACT)
              || private_name
              || target == ModifierTarget::IndexSignature
          }
          // TS1029、TS1243；参数 TS1090。
          Modifier::Static => {
            has(Flags::READONLY)
              || seen_async
              || has(Flags::ABSTRACT)
              || has(Flags::OVERRIDE)
              || target == ModifierTarget::Parameter
          }
          Modifier::Override => {
            has(Flags::DECLARE)
              || has(Flags::READONLY)
              || seen_async
              || target == ModifierTarget::IndexSignature
          }
          // TS1024。
          Modifier::Readonly => {
            !property
              && !matches!(
                target,
                ModifierTarget::IndexSignature | ModifierTarget::Parameter
              )
          }
          // TS1243、TS1275。
          Modifier::Accessor => has(Flags::READONLY) || has(Flags::DECLARE) || !property,
          // TS1029、TS1040、TS1031、TS18019。
          Modifier::Declare => {
            has(Flags::ABSTRACT) || seen_async || has(Flags::OVERRIDE) || !property || private_name
          }
          // TS1242、TS1244、TS1253、TS1243、TS1029、TS18019。
          Modifier::Abstract => {
            !(method || property || matches!(target, ModifierTarget::Accessor { .. }))
              || !in_abstract_class
              || has(Flags::STATIC)
              || has(Flags::PRIVATE)
              || seen_async
              || has(Flags::OVERRIDE)
              || private_name
          }
          Modifier::Async => {
            if ambient && target != ModifierTarget::Parameter {
              return self.report(ParseError {
                offset: self.modifier_offset(modifiers, index),
                kind: ParseErrorKind::AsyncInAmbientContext,
              });
            }
            // TS1030、TS1243；方法之外 TS1042、TS1090。
            seen_async || has(Flags::ABSTRACT) || !method && target != ModifierTarget::Constructor
          }
        };
      // `accessor` 必须是最后一个修饰符，也只能修饰字段。
      if modifier == Modifier::Accessor && invalid || has(Flags::ACCESSOR) {
        return self.report_invalid_accessor(start);
      }
      if invalid {
        return self.report(ParseError {
          offset: self.modifier_offset(modifiers, index),
          kind: ParseErrorKind::InvalidModifier,
        });
      }
      seen = seen.with(modifier.flag());
      seen_async |= modifier == Modifier::Async;
    }
    Ok(())
  }

  /// 第 `index` 个修饰符的位置，从首个修饰符重新扫描。
  #[cold]
  fn modifier_offset(&self, modifiers: Modifiers, index: usize) -> u32 {
    let mut lexer = self.lexer.at_offset(modifiers.first as usize);
    let mut offset = modifiers.first;
    for _ in 0..=index {
      // 修饰符已经扫描过一次，不会出错。
      if let Ok(token) = lexer.next() {
        offset = token.span.start;
      }
    }
    offset
  }

  /// 当前 token 是否为参数的装饰器或修饰符（parser.go `parseParameterEx`）。修饰符之后要能开始参数。
  #[inline]
  pub(super) fn at_modified_parameter(&self) -> bool {
    let token: Token = self.state.current_token;
    token.kind == TokenKind::At
      || token.kind == TokenKind::Ident
        && matches!(
          token.contextual,
          Contextual::Public
            | Contextual::Private
            | Contextual::Protected
            | Contextual::Readonly
            | Contextual::Override
            | Contextual::Static
            | Contextual::Abstract
            | Contextual::Async
        )
  }

  /// 可能带装饰器或修饰符的参数，当前 token 满足 [`Self::at_modified_parameter`]。既没有装饰器也没有
  /// 修饰符时（如 `(readonly, x)` 中的参数名）原样返回参数。
  ///
  /// - 参数装饰器只能用于 class 声明中有函数体的 constructor、方法与 setter，并且只在
  ///   `experimentalDecorators` 下合法（utilities.go `NodeCanBeDecorated`，TS1206）。后一条没有对应的
  ///   选项，与 class 表达式的装饰器一样接受；有没有函数体由 [`Self::class_element`] 检查。
  /// - `this` 参数不能有装饰器与修饰符（TS1433）；参数属性不能是绑定模式（TS1187）或剩余参数
  ///   （TS1317）。constructor 之外的参数属性是 checker.go `checkParameter` 的普通诊断 TS2369，接受。
  #[cold]
  #[inline(never)]
  pub(super) fn modified_parameter(&mut self) -> Result<NodeId, Failed> {
    let start = self.state.current_token.span.start;
    let decorators = if self.state.current_token.kind == TokenKind::At {
      let decorators = self.decorators()?;
      if !self.state.context.contains(Context::PARAMETER_DECORATORS) {
        self.tolerate(self.decorator_not_allowed(decorators))?;
      }
      Some(decorators)
    } else {
      None
    };
    let modifiers = self.class_modifiers()?;
    self.check_modifiers(start, modifiers, ModifierTarget::Parameter, false)?;
    let first = modifiers.first();
    let token = self.state.current_token;
    let invalid = match token.kind {
      TokenKind::This => first.is_some() || decorators.is_some(),
      TokenKind::LBrace | TokenKind::LBracket | TokenKind::DotDotDot => first.is_some(),
      _ => false,
    };
    if invalid {
      self.report(ParseError {
        offset: start,
        kind: ParseErrorKind::InvalidParameterModifier,
      })?;
    }
    let parameter = if token.kind == TokenKind::DotDotDot {
      let rest = self.rest_parameter()?;
      self.check_rest_is_last(rest)?;
      rest
    } else {
      self.unmodified_parameter()?
    };
    if first.is_none() && decorators.is_none() {
      return Ok(parameter);
    }
    Ok(self.finish(
      start,
      NodeData::ModifiedParameter {
        decorators,
        parameter,
        modifiers: modifiers.flags(),
      },
    ))
  }
}
