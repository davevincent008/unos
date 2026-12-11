//! 正则 pattern 的语法与早期错误（ES2026 §22.2.1、§22.2.1.1，非 Unicode 模式按 Annex B.1.2）。
//!
//! lexer 只切出正则字面量（§12.9.5），parser 校验完 flags 后在这里按 §13.2.7.2
//! IsValidRegularExpressionLiteral 解析 pattern：`u` 或 `v` 时是 Unicode 模式（`v` 另有 UnicodeSetsMode），
//! 否则按 Annex B.1.2 的扩展文法（浏览器宿主的语法，`/]/`、`/{/`、`/\c/`、`/\8/`、`/(?=a)*/` 合法）。
//! 只做校验，不生成节点。
//!
//! TypeScript 模式的 pattern 诊断来自 checker 的 `checkGrammarRegularExpressionLiteral`
//! （TypeScript main `23091b54` 的 `tsc/internal/checker/grammarchecks.go`），它以
//! `ReScanSlashToken(true)` 运行 `tsc/internal/scanner/regexp.go` 的 `regExpParser`（固定
//! `annexB: true`），属于语法类诊断。它在非 Unicode 模式下比 Annex B 更严格，TS 模式因此额外拒绝：
//! 遗留八进制转义与字符类中的 `\1`～`\9`（TS1487、TS1536、TS1537）、不完整的 `\x`、`\u`（TS1125）、
//! `\u{…}`（TS1538）、`\p{…}`（TS1530）、指向不存在分组的 `\N`（TS1533、TS1534），以及没有命名分组时的
//! `\k<name>`（TS1532）。其余规则两种模式相同。
//!
//! 性能：按字节扫描，只在非 ASCII 字节处解码；分组与 v 模式嵌套字符类都用 [`RegExpScratch`] 中的
//! 显式栈，不递归，任意嵌套深度都不耗调用栈；一遍扫描，命名分组的引用、重复和反向引用的上限在结尾
//! 统一检查（查重按名称排序，O(n log n)）。暂存缓冲在整次解析中复用。

mod unicode_property;

use super::identifier::{is_identifier_part, is_identifier_start};
use super::{ParseError, ParseErrorKind};
use crate::ast::RegExpFlags;
use crate::ast::source_offset;
use std::fmt;
use unicode_property::{
  is_binary_property, is_general_category_value, is_property_of_strings, is_property_value,
  non_binary_property,
};

/// 正则 pattern 的语法错误（ES2026 §22.2.1 文法与 §22.2.1.1、B.1.2.1 早期错误）。
///
/// 括号中是 tsc 对应的诊断编号；标注“仅 TS”的只在 TypeScript 模式报告。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegExpError {
  /// 此处不能出现的语法字符，例如多余的 `)`、Unicode 模式中的 `]`、`{`、`}`，v 模式字符类中的
  /// `(`、`-`、`|` 等（TS1508）。
  UnexpectedCharacter { character: char },
  /// 缺少 `character`，例如未闭合的分组、字符类、`\p{`、`\q{`（TS1005）。
  ExpectedCharacter { character: char },
  /// 量词前没有可重复的项，包括 Annex B 的 InvalidBracedQuantifier（如 `/{1}/`）、lookbehind 与
  /// Unicode 模式的 lookahead 后的量词（TS1507）。
  NothingToRepeat,
  /// `{n,m}` 中 n 大于 m（TS1506）。
  QuantifierOutOfOrder,
  /// 修饰符分组 `(?ims-ims:…)` 中有 `i`、`m`、`s` 以外的字符（TS1499、TS1509）。
  InvalidModifier,
  /// 修饰符重复，或同时出现在 `-` 两侧（TS1500）。
  DuplicateModifier,
  /// `(?-:…)`：`-` 两侧都没有修饰符（TS1504）。
  EmptyModifiers,
  /// `(?<`、`\k<` 之后不是合法的 RegExpIdentifierName（TS1514）。
  GroupNameExpected,
  /// 同名的命名分组可能同时参与匹配（§22.2.1.1 MightBothParticipate；TS1515）。
  DuplicateGroupName,
  /// `\k<name>` 引用的分组不存在（TS1532）。
  UnknownGroupName,
  /// 有命名分组（或 Unicode 模式）时，`\k` 之后不是 `<name>`（TS1510）。
  InvalidNamedReference,
  /// Unicode 模式中 `\N` 大于捕获分组数（TS1533、TS1534；仅 TS 时也适用于非 Unicode 模式）。
  BackreferenceOutOfRange,
  /// Unicode 模式中不能转义的字符，例如 `\a`、`\-`（字符类外）（TS1535）。
  InvalidEscape,
  /// Unicode 模式中 `\c` 之后不是 ASCII 字母（TS1512）。
  InvalidControlEscape,
  /// `\x`、`\u` 之后的十六进制数字不足（TS1125；非 Unicode 模式仅 TS）。
  HexDigitExpected,
  /// `\u{…}` 超过 0x10FFFF（TS1198）。
  UnicodeEscapeOutOfRange,
  /// `\u{…` 缺少 `}`（TS1199）。
  UnterminatedUnicodeEscape,
  /// `\0` 后接数字：Unicode 模式中非法，非 Unicode 模式的遗留八进制转义仅 TS 拒绝（TS1487）。
  OctalEscape,
  /// 字符类中的 `\1`～`\9`：Unicode 模式中非法，非 Unicode 模式仅 TS 拒绝（TS1536、TS1537）。
  ClassDecimalEscape,
  /// 仅 TS：非 Unicode 模式中的 `\u{…}`（TS1538）。
  UnicodeEscapeRequiresUnicodeMode,
  /// 仅 TS：非 Unicode 模式中的 `\p{…}`、`\P{…}`（TS1530）。
  PropertyEscapeRequiresUnicodeMode,
  /// Unicode 模式中 `\p`、`\P` 之后不是 `{`（TS1531）。
  InvalidPropertyEscape,
  /// `\p{名=值}` 的名不是 `General_Category`、`Script`、`Script_Extensions` 或其别名（TS1523、TS1524）。
  UnknownPropertyName,
  /// `\p{名=值}` 的值不属于该属性（TS1525、TS1526）。
  UnknownPropertyValue,
  /// `\p{…}` 既不是 General_Category 的值，也不是二元属性或字符串属性（TS1527、TS1529）。
  UnknownPropertyNameOrValue,
  /// 字符串属性（如 `RGI_Emoji`）只能在 v 模式中使用（TS1528）。
  PropertyOfStringsRequiresUnicodeSets,
  /// `[^…]` 或 `\P{…}` 可能匹配多于一个字符（§22.2.1.1 MayContainStrings；TS1518）。
  NegatedClassMayContainStrings,
  /// 字符类范围的起点大于终点（TS1517）。
  ClassRangeOutOfOrder,
  /// Unicode 模式中字符类范围的端点是 `\d`、`\p{…}` 等字符类（TS1516）。
  ClassRangeBoundedByClass,
  /// v 模式字符类混用并集、`&&` 与 `--`（TS1519）。
  MixedClassSetOperators,
  /// v 模式中 `&&`、`--` 的两侧缺少操作数（TS1520）。
  ClassSetOperandExpected,
  /// v 模式字符类中的保留双标点，例如 `&&&`、`!!`（TS1522）。
  ReservedDoublePunctuator,
  /// v 模式字符类中 `\q` 之后不是 `{`（TS1521）。
  InvalidClassStringDisjunction,
}

impl fmt::Display for RegExpError {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Self::UnexpectedCharacter { character } => {
        write!(
          f,
          "unexpected {character:?} in regular expression; escape it with a backslash"
        )
      }
      Self::ExpectedCharacter { character } => {
        write!(f, "expected {character:?} in regular expression")
      }
      Self::NothingToRepeat => f.write_str("nothing to repeat in regular expression"),
      Self::QuantifierOutOfOrder => f.write_str("numbers out of order in quantifier"),
      Self::InvalidModifier => {
        f.write_str("only `i`, `m` and `s` can be toggled within a subpattern")
      }
      Self::DuplicateModifier => f.write_str("duplicate regular expression modifier"),
      Self::EmptyModifiers => {
        f.write_str("subpattern flags must be present when there is a minus sign")
      }
      Self::GroupNameExpected => f.write_str("expected a capturing group name"),
      Self::DuplicateGroupName => f.write_str(
        "named capturing groups with the same name must be mutually exclusive to each other",
      ),
      Self::UnknownGroupName => {
        f.write_str("there is no capturing group with this name in the regular expression")
      }
      Self::InvalidNamedReference => {
        f.write_str("`\\k` must be followed by a capturing group name enclosed in angle brackets")
      }
      Self::BackreferenceOutOfRange => {
        f.write_str("this backreference refers to a group that does not exist")
      }
      Self::InvalidEscape => {
        f.write_str("this character cannot be escaped in a regular expression")
      }
      Self::InvalidControlEscape => f.write_str("`\\c` must be followed by an ASCII letter"),
      Self::HexDigitExpected => f.write_str("hexadecimal digit expected"),
      Self::UnicodeEscapeOutOfRange => f.write_str("unicode escape exceeds 0x10FFFF"),
      Self::UnterminatedUnicodeEscape => f.write_str("unterminated unicode escape"),
      Self::OctalEscape => {
        f.write_str("octal escape sequences are not allowed in regular expressions")
      }
      Self::ClassDecimalEscape => f.write_str(
        "decimal escape sequences and backreferences are not allowed in a character class",
      ),
      Self::UnicodeEscapeRequiresUnicodeMode => f.write_str(
        "`\\u{...}` escapes are only available with the `u` or `v` regular expression flag",
      ),
      Self::PropertyEscapeRequiresUnicodeMode => f.write_str(
        "unicode property escapes are only available with the `u` or `v` regular expression flag",
      ),
      Self::InvalidPropertyEscape => f.write_str(
        "`\\p` must be followed by a Unicode property value expression enclosed in braces",
      ),
      Self::UnknownPropertyName => f.write_str("unknown Unicode property name"),
      Self::UnknownPropertyValue => f.write_str("unknown Unicode property value"),
      Self::UnknownPropertyNameOrValue => f.write_str("unknown Unicode property name or value"),
      Self::PropertyOfStringsRequiresUnicodeSets => f.write_str(
        "Unicode properties of strings are only available with the `v` regular expression flag",
      ),
      Self::NegatedClassMayContainStrings => f.write_str(
        "anything that may match more than a single character is invalid inside a negated class",
      ),
      Self::ClassRangeOutOfOrder => f.write_str("range out of order in character class"),
      Self::ClassRangeBoundedByClass => {
        f.write_str("a character class range must not be bounded by another character class")
      }
      Self::MixedClassSetOperators => f.write_str(
        "operators must not be mixed within a character class; wrap it in a nested class",
      ),
      Self::ClassSetOperandExpected => f.write_str("expected a class set operand"),
      Self::ReservedDoublePunctuator => {
        f.write_str("a character class must not contain a reserved double punctuator")
      }
      Self::InvalidClassStringDisjunction => {
        f.write_str("`\\q` must be followed by string alternatives enclosed in braces")
      }
    }
  }
}

/// 校验正则 pattern 时复用的暂存缓冲，每次校验前清空，整次解析只按最大用量分配一次。
#[derive(Default)]
pub(super) struct RegExpScratch {
  /// 尚未闭合的分组，由外到内。
  groups: Vec<Group>,
  /// v 模式中尚未闭合的字符类，由外到内。
  classes: Vec<ClassFrame>,
  /// 每个 Alternative 按先序编号，值是它结束时的编号上界：编号在 `[id, ends[id])` 内的
  /// Alternative 都嵌套在它之中（结束前为 `u32::MAX`）。
  alternative_ends: Vec<u32>,
  /// 命名分组的 GroupSpecifier。
  names: Vec<Name>,
  /// `\k<name>` 引用。
  references: Vec<Name>,
  /// 需要检查上限的 DecimalEscape：（值，位置）。
  backreferences: Vec<(u32, u32)>,
  /// 含转义的分组名解码后的文本。
  decoded: String,
}

impl RegExpScratch {
  fn clear(&mut self) {
    self.groups.clear();
    self.classes.clear();
    self.alternative_ends.clear();
    self.names.clear();
    self.references.clear();
    self.backreferences.clear();
    self.decoded.clear();
  }
}

/// 分组名：文本位于 pattern（`decoded` 为假）或 [`RegExpScratch::decoded`] 的 `start..end`。
#[derive(Clone, Copy)]
struct Name {
  start: u32,
  end: u32,
  decoded: bool,
  /// 名称在 pattern 中的起点，用作诊断位置。
  offset: u32,
  /// 所在的 Alternative（引用不用）。
  alternative: u32,
}

impl Name {
  fn text<'a>(self, pattern: &'a str, decoded: &'a str) -> &'a str {
    let text = if self.decoded { decoded } else { pattern };
    &text[self.start as usize..self.end as usize]
  }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum GroupKind {
  /// 捕获、非捕获与修饰符分组：之后可接量词。
  Atom,
  /// `(?=`、`(?!`：Annex B 中可接量词（QuantifiableAssertion），Unicode 模式中不可。
  Lookahead,
  /// `(?<=`、`(?<!`：不可接量词。
  Lookbehind,
}

#[derive(Clone, Copy)]
struct Group {
  kind: GroupKind,
  /// 分组所在的外层 Alternative。
  outer: u32,
}

/// 字符类中的一个原子：单个字符（值是非 Unicode 模式的码元或 Unicode 模式的码点），或 `\d`、
/// `\p{…}`、嵌套类等字符集合。
#[derive(Clone, Copy)]
enum ClassAtom {
  Char(u32),
  /// `strings`：§22.2.1 MayContainStrings。
  Set {
    strings: bool,
  },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EscapeContext {
  /// Term 中的 AtomEscape。
  Atom,
  /// 非 v 模式字符类中的 ClassEscape。
  Class,
  /// v 模式字符类中的 ClassSetCharacter 与 NestedClass 的 `\` CharacterClassEscape。
  ClassSet,
}

/// v 模式字符类（ClassSetExpression）已确定的形式。
#[derive(Clone, Copy, PartialEq, Eq)]
enum SetShape {
  Empty,
  /// 恰好一个操作数，还可能成为交集或差集的第一项。
  Single,
  Union,
  Intersection,
  Subtraction,
}

#[derive(Clone, Copy)]
struct ClassFrame {
  /// `[` 的位置。
  open: u32,
  shape: SetShape,
  /// [`ClassFrame::NEGATED`] 等位标志。
  flags: u8,
}

impl ClassFrame {
  /// `[^`。
  const NEGATED: u8 = 1 << 0;
  /// 刚读过 `&&` 或 `--`，下一项必须是操作数。
  const EXPECT_OPERAND: u8 = 1 << 1;
  /// 第一个操作数 MayContainStrings。
  const FIRST_STRINGS: u8 = 1 << 2;
  /// 某个操作数 MayContainStrings。
  const ANY_STRINGS: u8 = 1 << 3;
  /// 每个操作数都 MayContainStrings（还没有操作数时为真）。
  const ALL_STRINGS: u8 = 1 << 4;

  #[inline]
  fn has(self, flag: u8) -> bool {
    self.flags & flag != 0
  }

  #[inline]
  fn set(&mut self, flag: u8, on: bool) {
    if on {
      self.flags |= flag;
    } else {
      self.flags &= !flag;
    }
  }
}

/// pattern 内的错误：相对 pattern 起点的偏移与种类。
type Error = (usize, RegExpError);

/// 校验正则 pattern。`base` 是 pattern 在源码中的起点（开头 `/` 之后），诊断位置按源码计。
#[inline(never)]
pub(super) fn validate_pattern(
  pattern: &str,
  base: usize,
  flags: RegExpFlags,
  typescript: bool,
  scratch: &mut RegExpScratch,
) -> Result<(), ParseError> {
  scratch.clear();
  let mut validator = Validator {
    pattern,
    bytes: pattern.as_bytes(),
    pos: 0,
    unicode: flags.contains(RegExpFlags::UNICODE) || flags.contains(RegExpFlags::UNICODE_SETS),
    sets: flags.contains(RegExpFlags::UNICODE_SETS),
    typescript,
    scratch,
    captures: 0,
    bare_k: None,
    bad_k_name: None,
    pending_trail: None,
  };
  validator
    .pattern()
    .and_then(|()| validator.finish())
    .map_err(|(offset, error)| regexp_error(base + offset, error))
}

#[cold]
fn regexp_error(offset: usize, error: RegExpError) -> ParseError {
  ParseError {
    offset: source_offset(offset),
    kind: ParseErrorKind::InvalidRegExp(error),
  }
}

struct Validator<'p, 's> {
  pattern: &'p str,
  bytes: &'p [u8],
  pos: usize,
  /// `u` 或 `v`：UnicodeMode。否则按 Annex B.1.2。
  unicode: bool,
  /// `v`：UnicodeSetsMode。
  sets: bool,
  typescript: bool,
  scratch: &'s mut RegExpScratch,
  captures: u32,
  /// 非 Unicode 模式中后面不是 `<` 的 `\k`（含字符类中的）：pattern 有 GroupName 时
  /// （[+NamedCaptureGroups]，§22.2.3.4 ParsePattern）不是合法的 IdentityEscape。
  bare_k: Option<usize>,
  /// 非 Unicode 模式中 `\k<` 之后的名称不合法：有 GroupName 时是错误，否则 `\k` 是 IdentityEscape。
  bad_k_name: Option<Error>,
  /// 非 Unicode 模式的字符类中，刚按码元读出前导代理的星芒字符的后尾代理；游标仍在该字符上。
  pending_trail: Option<u32>,
}

impl Validator<'_, '_> {
  #[inline]
  fn peek(&self) -> Option<u8> {
    self.bytes.get(self.pos).copied()
  }

  #[inline]
  fn peek_at(&self, offset: usize) -> Option<u8> {
    self.bytes.get(self.pos + offset).copied()
  }

  /// 期望当前字节是 `byte` 并跳过它。
  fn expect(&mut self, byte: u8) -> Result<(), Error> {
    if self.peek() == Some(byte) {
      self.pos += 1;
      Ok(())
    } else {
      Err((
        self.pos,
        RegExpError::ExpectedCharacter {
          character: char::from(byte),
        },
      ))
    }
  }

  /// 当前位置的字符及其 UTF-8 长度。
  fn char_at_cursor(&self) -> (u32, usize) {
    let byte = self.bytes[self.pos];
    if byte < 0x80 {
      return (u32::from(byte), 1);
    }
    let ch = self.pattern[self.pos..]
      .chars()
      .next()
      .expect("the cursor is on a character boundary");
    (u32::from(ch), ch.len_utf8())
  }

  fn enter_alternative(&mut self) -> u32 {
    let id = u32::try_from(self.scratch.alternative_ends.len()).unwrap_or(u32::MAX);
    self.scratch.alternative_ends.push(u32::MAX);
    id
  }

  fn exit_alternative(&mut self, id: u32) {
    let end = u32::try_from(self.scratch.alternative_ends.len()).unwrap_or(u32::MAX);
    self.scratch.alternative_ends[id as usize] = end;
  }

  /// Pattern :: Disjunction。分组用显式栈，不递归。
  fn pattern(&mut self) -> Result<(), Error> {
    let mut alternative = self.enter_alternative();
    let mut quantifiable = false;
    while let Some(byte) = self.peek() {
      let at = self.pos;
      match byte {
        b'|' => {
          self.pos += 1;
          self.exit_alternative(alternative);
          alternative = self.enter_alternative();
          quantifiable = false;
        }
        b'(' => {
          let kind = self.group_open(alternative)?;
          self.scratch.groups.push(Group {
            kind,
            outer: alternative,
          });
          alternative = self.enter_alternative();
          quantifiable = false;
        }
        b')' => {
          let Some(group) = self.scratch.groups.pop() else {
            return Err((at, RegExpError::UnexpectedCharacter { character: ')' }));
          };
          self.pos += 1;
          self.exit_alternative(alternative);
          alternative = group.outer;
          quantifiable = match group.kind {
            GroupKind::Atom => true,
            GroupKind::Lookahead => !self.unicode,
            GroupKind::Lookbehind => false,
          };
        }
        b'^' | b'$' => {
          self.pos += 1;
          quantifiable = false;
        }
        b'\\' => quantifiable = self.atom_escape()?,
        b'*' | b'+' | b'?' => {
          self.pos += 1;
          self.quantifier_suffix(at, quantifiable)?;
          quantifiable = false;
        }
        b'{' => {
          if self.braced_quantifier()? {
            self.quantifier_suffix(at, quantifiable)?;
            quantifiable = false;
          } else if self.unicode {
            return Err((at, RegExpError::UnexpectedCharacter { character: '{' }));
          } else {
            // Annex B.1.2 ExtendedPatternCharacter。
            self.pos += 1;
            quantifiable = true;
          }
        }
        b'}' | b']' => {
          if self.unicode {
            return Err((
              at,
              RegExpError::UnexpectedCharacter {
                character: char::from(byte),
              },
            ));
          }
          self.pos += 1;
          quantifiable = true;
        }
        b'[' => {
          self.pos += 1;
          if self.sets {
            self.class_set(at)?;
          } else {
            self.class_ranges()?;
          }
          quantifiable = true;
        }
        _ => {
          // PatternCharacter 与 `.`：整个字符一起跳过。
          self.pos += if byte < 0x80 {
            1
          } else {
            self.char_at_cursor().1
          };
          quantifiable = true;
        }
      }
    }
    if !self.scratch.groups.is_empty() {
      return Err((self.pos, RegExpError::ExpectedCharacter { character: ')' }));
    }
    self.exit_alternative(alternative);
    Ok(())
  }

  /// 量词前缀之后：可选的 `?`，并检查前一项能否重复。`at` 是量词的起点。
  fn quantifier_suffix(&mut self, at: usize, quantifiable: bool) -> Result<(), Error> {
    if !quantifiable {
      return Err((at, RegExpError::NothingToRepeat));
    }
    if self.peek() == Some(b'?') {
      self.pos += 1;
    }
    Ok(())
  }

  /// 游标在 `{`。是 `{n}`、`{n,}`、`{n,m}` 时跳过它并返回真（n > m 是早期错误）；否则不动游标。
  fn braced_quantifier(&mut self) -> Result<bool, Error> {
    let digits = |from: usize| {
      self.bytes[from..]
        .iter()
        .take_while(|byte| byte.is_ascii_digit())
        .count()
    };
    let min_start = self.pos + 1;
    let min_len = digits(min_start);
    if min_len == 0 {
      return Ok(false);
    }
    let mut end = min_start + min_len;
    let mut max = None;
    if self.bytes.get(end) == Some(&b',') {
      let max_len = digits(end + 1);
      if max_len > 0 {
        max = Some(end + 1..end + 1 + max_len);
      }
      end += 1 + max_len;
    }
    if self.bytes.get(end) != Some(&b'}') {
      return Ok(false);
    }
    if let Some(max) = max
      && decimal_greater(
        &self.pattern[min_start..min_start + min_len],
        &self.pattern[max],
      )
    {
      return Err((min_start, RegExpError::QuantifierOutOfOrder));
    }
    self.pos = end + 1;
    Ok(true)
  }

  /// 游标在 `(`。返回分组种类；GroupSpecifier 记入名称表。
  fn group_open(&mut self, alternative: u32) -> Result<GroupKind, Error> {
    let open = self.pos;
    self.pos += 1;
    if self.peek() != Some(b'?') {
      self.captures += 1;
      return Ok(GroupKind::Atom);
    }
    self.pos += 1;
    match self.peek() {
      Some(b'=' | b'!') => {
        self.pos += 1;
        Ok(GroupKind::Lookahead)
      }
      Some(b'<') if matches!(self.peek_at(1), Some(b'=' | b'!')) => {
        self.pos += 2;
        Ok(GroupKind::Lookbehind)
      }
      Some(b'<') => {
        self.pos += 1;
        let mut name = self.group_name()?;
        name.alternative = alternative;
        self.scratch.names.push(name);
        self.captures += 1;
        Ok(GroupKind::Atom)
      }
      _ => {
        self.modifiers(open)?;
        Ok(GroupKind::Atom)
      }
    }
  }

  /// `(?` RegularExpressionModifiers (`-` RegularExpressionModifiers)? `:`，游标在 `(?` 之后。
  fn modifiers(&mut self, open: usize) -> Result<(), Error> {
    let mut seen = 0u8;
    let added = self.modifier_list(&mut seen)?;
    if self.peek() == Some(b'-') {
      self.pos += 1;
      let removed = self.modifier_list(&mut seen)?;
      if added == 0 && removed == 0 {
        return Err((open + 2, RegExpError::EmptyModifiers));
      }
    }
    match self.peek() {
      Some(b':') => {
        self.pos += 1;
        Ok(())
      }
      Some(byte) if byte.is_ascii_alphanumeric() || byte >= 0x80 => {
        Err((self.pos, RegExpError::InvalidModifier))
      }
      _ => Err((self.pos, RegExpError::ExpectedCharacter { character: ':' })),
    }
  }

  fn modifier_list(&mut self, seen: &mut u8) -> Result<u32, Error> {
    let mut count = 0;
    loop {
      let bit = match self.peek() {
        Some(b'i') => 1,
        Some(b'm') => 2,
        Some(b's') => 4,
        _ => return Ok(count),
      };
      if *seen & bit != 0 {
        return Err((self.pos, RegExpError::DuplicateModifier));
      }
      *seen |= bit;
      count += 1;
      self.pos += 1;
    }
  }

  /// GroupName :: `<` RegExpIdentifierName `>`，游标在 `<` 之后，结束后在 `>` 之后。
  ///
  /// RegExpIdentifierName 的转义总按 [+UnicodeMode] 解析（`\u{…}`、`\uLead\uTrail`），转义值须是
  /// IdentifierStartChar / IdentifierPartChar（§22.2.1.1）。含转义的名称解码进
  /// [`RegExpScratch::decoded`]，查重按解码后的值比较。
  fn group_name(&mut self) -> Result<Name, Error> {
    let start = self.pos;
    let mut decoded_start = None;
    loop {
      let at = self.pos;
      let Some(byte) = self.peek() else {
        let error = if at == start {
          RegExpError::GroupNameExpected
        } else {
          RegExpError::ExpectedCharacter { character: '>' }
        };
        return Err((at, error));
      };
      if byte == b'>' && at > start {
        break;
      }
      let ch = if byte == b'\\' {
        let ch = (self.peek_at(1) == Some(b'u'))
          .then(|| self.unicode_escape(at + 2, true).ok())
          .flatten()
          .and_then(|(value, end)| char::from_u32(value).map(|ch| (ch, end)));
        ch.map(|(ch, end)| {
          if decoded_start.is_none() {
            decoded_start = Some(self.scratch.decoded.len());
            self.scratch.decoded.push_str(&self.pattern[start..at]);
          }
          self.pos = end;
          ch
        })
      } else {
        let (value, len) = self.char_at_cursor();
        self.pos += len;
        char::from_u32(value)
      };
      let valid = ch.filter(|&ch| {
        if at == start {
          is_identifier_start(ch)
        } else {
          is_identifier_part(ch)
        }
      });
      let Some(ch) = valid else {
        let error = if at == start {
          RegExpError::GroupNameExpected
        } else {
          RegExpError::ExpectedCharacter { character: '>' }
        };
        return Err((at, error));
      };
      if decoded_start.is_some() {
        self.scratch.decoded.push(ch);
      }
    }
    let end = self.pos;
    self.pos += 1;
    let offset = to_u32(start);
    Ok(match decoded_start {
      Some(decoded) => Name {
        start: to_u32(decoded),
        end: to_u32(self.scratch.decoded.len()),
        decoded: true,
        offset,
        alternative: 0,
      },
      None => Name {
        start: offset,
        end: to_u32(end),
        decoded: false,
        offset,
        alternative: 0,
      },
    })
  }

  /// RegExpUnicodeEscapeSequence，`at` 在 `\u` 之后。返回值与结束位置。
  ///
  /// Unicode 模式接受 `{CodePoint}` 并把 `\uLead\uTrail` 合成一个码点；非 Unicode 模式只有
  /// Hex4Digits。失败时的错误位置供 Unicode 模式与 TS 报告。
  fn unicode_escape(&self, at: usize, unicode: bool) -> Result<(u32, usize), Error> {
    if self.bytes.get(at) == Some(&b'{') {
      if !unicode {
        return Err((at - 2, RegExpError::UnicodeEscapeRequiresUnicodeMode));
      }
      let digits_start = at + 1;
      let mut value = 0u32;
      let mut end = digits_start;
      while let Some(digit) = self.bytes.get(end).and_then(|&byte| hex_value(byte)) {
        value = value.saturating_mul(16).saturating_add(digit);
        end += 1;
      }
      if end == digits_start {
        return Err((end, RegExpError::HexDigitExpected));
      }
      if value > 0x10_FFFF {
        return Err((digits_start, RegExpError::UnicodeEscapeOutOfRange));
      }
      if self.bytes.get(end) != Some(&b'}') {
        return Err((end, RegExpError::UnterminatedUnicodeEscape));
      }
      return Ok((value, end + 1));
    }
    let Some(value) = self.hex4(at) else {
      return Err((at, RegExpError::HexDigitExpected));
    };
    let end = at + 4;
    if unicode
      && (0xD800..0xDC00).contains(&value)
      && self.bytes.get(end..end + 2) == Some(b"\\u")
      && let Some(trail) = self.hex4(end + 2)
      && (0xDC00..0xE000).contains(&trail)
    {
      let value = 0x1_0000 + ((value - 0xD800) << 10) + (trail - 0xDC00);
      return Ok((value, end + 6));
    }
    Ok((value, end))
  }

  fn hex4(&self, at: usize) -> Option<u32> {
    let digits = self.bytes.get(at..at + 4)?;
    digits
      .iter()
      .try_fold(0, |value, &byte| Some(value * 16 + hex_value(byte)?))
  }

  /// Term 中的 `\`，游标在 `\`。返回之后能否接量词。
  fn atom_escape(&mut self) -> Result<bool, Error> {
    let at = self.pos;
    self.pos += 1;
    match self.peek() {
      Some(b'b' | b'B') => {
        self.pos += 1;
        Ok(false)
      }
      Some(b'1'..=b'9') => {
        // Unicode 模式的 DecimalEscape 不能超过捕获分组数（§22.2.1.1）。非 Unicode 模式中超出时按
        // Annex B 退回 LegacyOctalEscapeSequence 或 IdentityEscape，都合法；tsc 仍当作反向引用检查。
        let start = self.pos;
        let len = self.bytes[start..]
          .iter()
          .take_while(|byte| byte.is_ascii_digit())
          .count();
        self.pos += len;
        if self.unicode || self.typescript {
          let value = self.pattern[start..start + len]
            .bytes()
            .fold(0u32, |value, digit| {
              value
                .saturating_mul(10)
                .saturating_add(u32::from(digit - b'0'))
            });
          self.scratch.backreferences.push((value, to_u32(start)));
        }
        Ok(true)
      }
      Some(b'k') => {
        self.named_reference(at)?;
        Ok(true)
      }
      _ => {
        self.escape(at, EscapeContext::Atom)?;
        Ok(true)
      }
    }
  }

  /// `\k`，游标在 `k`。
  fn named_reference(&mut self, at: usize) -> Result<(), Error> {
    self.pos += 1;
    if self.peek() == Some(b'<') {
      let after_k = self.pos;
      self.pos += 1;
      match self.group_name() {
        Ok(name) => self.scratch.references.push(name),
        Err(error) if self.unicode => return Err(error),
        Err(error) => {
          // 没有 GroupName 时 `\k` 是 IdentityEscape，`<` 起按普通字符继续。
          self.bad_k_name.get_or_insert(error);
          self.pos = after_k;
        }
      }
      return Ok(());
    }
    if self.unicode {
      return Err((at, RegExpError::InvalidNamedReference));
    }
    self.bare_k.get_or_insert(at);
    Ok(())
  }

  /// `\` 之后的 CharacterClassEscape、CharacterEscape 或 ClassEscape，`at` 是 `\`，游标在其后。
  /// 调用方已处理 Term 中的 `\b`、`\B`、DecimalEscape、`\k`。
  fn escape(&mut self, at: usize, context: EscapeContext) -> Result<ClassAtom, Error> {
    let Some(byte) = self.peek() else {
      // lexer 保证 `\` 之后还有字符；防御性处理。
      return Err((at, RegExpError::InvalidEscape));
    };
    let char_value = |value: u8| Ok(ClassAtom::Char(u32::from(value)));
    match byte {
      b'd' | b'D' | b's' | b'S' | b'w' | b'W' => {
        self.pos += 1;
        Ok(ClassAtom::Set { strings: false })
      }
      b'p' | b'P' if self.unicode => {
        self.pos += 1;
        self.property(at, byte == b'P')
      }
      b'p' | b'P' if self.typescript && self.peek_at(1) == Some(b'{') => {
        Err((at, RegExpError::PropertyEscapeRequiresUnicodeMode))
      }
      b'c' => {
        let next = self.peek_at(1);
        if let Some(letter) = next.filter(u8::is_ascii_alphabetic) {
          self.pos += 2;
          return char_value(letter % 32);
        }
        if self.unicode {
          return Err((at, RegExpError::InvalidControlEscape));
        }
        if context == EscapeContext::Class
          && let Some(control) = next.filter(|&byte| byte.is_ascii_digit() || byte == b'_')
        {
          // Annex B.1.2 ClassControlLetter。
          self.pos += 2;
          return char_value(control % 32);
        }
        // Annex B.1.2：`\` [lookahead = c] 是字符 `\` 本身，`c` 留给下一项。
        char_value(b'\\')
      }
      b'f' | b'n' | b'r' | b't' | b'v' => {
        self.pos += 1;
        char_value(match byte {
          b'f' => 0x0C,
          b'n' => b'\n',
          b'r' => b'\r',
          b't' => b'\t',
          _ => 0x0B,
        })
      }
      b'0' if !self.peek_at(1).is_some_and(|byte| byte.is_ascii_digit()) => {
        self.pos += 1;
        char_value(0)
      }
      b'0'..=b'9' => self.digit_escape(at, byte),
      b'x' => {
        if let Some(high) = self.peek_at(1).and_then(hex_value)
          && let Some(low) = self.peek_at(2).and_then(hex_value)
        {
          self.pos += 3;
          return Ok(ClassAtom::Char(high * 16 + low));
        }
        if self.unicode || self.typescript {
          return Err((self.pos + 1, RegExpError::HexDigitExpected));
        }
        self.pos += 1;
        char_value(b'x')
      }
      b'u' => match self.unicode_escape(self.pos + 1, self.unicode) {
        Ok((value, end)) => {
          self.pos = end;
          Ok(ClassAtom::Char(value))
        }
        Err(error) if self.unicode || self.typescript => Err(error),
        Err(_) => {
          self.pos += 1;
          char_value(b'u')
        }
      },
      b'-' if self.unicode && context != EscapeContext::Atom => {
        self.pos += 1;
        char_value(b'-')
      }
      b'b' if context != EscapeContext::Atom => {
        self.pos += 1;
        char_value(0x08)
      }
      _ if context == EscapeContext::ClassSet && is_class_set_reserved_punctuator(byte) => {
        self.pos += 1;
        char_value(byte)
      }
      _ if self.unicode => {
        // IdentityEscape[+UnicodeMode] :: SyntaxCharacter | `/`
        if is_syntax_character(byte) || byte == b'/' {
          self.pos += 1;
          char_value(byte)
        } else {
          Err((at, RegExpError::InvalidEscape))
        }
      }
      _ => {
        // Annex B.1.2 SourceCharacterIdentityEscape：有 GroupName 时不含 `k`。
        if byte == b'k' {
          self.bare_k.get_or_insert(at);
        }
        Ok(ClassAtom::Char(
          self.code_unit(context != EscapeContext::Atom),
        ))
      }
    }
  }

  /// 数字开头的转义（`\0` 单独出现之外），游标在数字上。Term 中的 `\1`～`\9` 由调用方处理。
  ///
  /// Unicode 模式没有遗留八进制转义；tsc 在非 Unicode 模式同样拒绝（`scanEscapeSequence` 的
  /// TS1487、TS1536、TS1537）。
  fn digit_escape(&mut self, at: usize, digit: u8) -> Result<ClassAtom, Error> {
    if self.unicode || self.typescript {
      let error = if digit == b'0' {
        RegExpError::OctalEscape
      } else {
        RegExpError::ClassDecimalEscape
      };
      return Err((at, error));
    }
    if digit >= b'8' {
      // Annex B.1.2 IdentityEscape。
      self.pos += 1;
      return Ok(ClassAtom::Char(u32::from(digit)));
    }
    // LegacyOctalEscapeSequence（§12.9.4）：`[0-3]` 后最多两位八进制数字，`[4-7]` 后最多一位。
    let max_len = if digit <= b'3' { 3 } else { 2 };
    let mut value = 0;
    let mut len = 0;
    while len < max_len
      && let Some(next @ b'0'..=b'7') = self.peek_at(len)
    {
      value = value * 8 + u32::from(next - b'0');
      len += 1;
    }
    self.pos += len;
    Ok(ClassAtom::Char(value))
  }

  /// 游标处的一个字符的值，游标移到其后。非 Unicode 模式的星芒字符按 UTF-16 码元计：`split` 时先
  /// 返回前导代理，后尾代理留在 [`Self::pending_trail`]，游标暂不移动。
  fn code_unit(&mut self, split: bool) -> u32 {
    let (value, len) = self.char_at_cursor();
    if !self.unicode && split && value > 0xFFFF {
      let offset = value - 0x1_0000;
      self.pending_trail = Some(0xDC00 + (offset & 0x3FF));
      return 0xD800 + (offset >> 10);
    }
    self.pos += len;
    value
  }

  /// `\p{…}`、`\P{…}`（Unicode 模式），游标在 `p`/`P` 之后。
  fn property(&mut self, at: usize, negated: bool) -> Result<ClassAtom, Error> {
    if self.peek() != Some(b'{') {
      return Err((at, RegExpError::InvalidPropertyEscape));
    }
    self.pos += 1;
    let word = |validator: &mut Self| {
      let start = validator.pos;
      while validator
        .peek()
        .is_some_and(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
      {
        validator.pos += 1;
      }
      start
    };
    let name_start = word(self);
    let name = &self.pattern[name_start..self.pos];
    let mut strings = false;
    if self.peek() == Some(b'=') {
      self.pos += 1;
      let value_start = word(self);
      let value = &self.pattern[value_start..self.pos];
      let Some(property) = non_binary_property(name) else {
        return Err((name_start, RegExpError::UnknownPropertyName));
      };
      if !is_property_value(property, value) {
        return Err((value_start, RegExpError::UnknownPropertyValue));
      }
    } else if is_property_of_strings(name) {
      if !self.sets {
        return Err((
          name_start,
          RegExpError::PropertyOfStringsRequiresUnicodeSets,
        ));
      }
      if negated {
        return Err((name_start, RegExpError::NegatedClassMayContainStrings));
      }
      strings = true;
    } else if !is_general_category_value(name) && !is_binary_property(name) {
      return Err((name_start, RegExpError::UnknownPropertyNameOrValue));
    }
    self.expect(b'}')?;
    Ok(ClassAtom::Set { strings })
  }

  /// 非 v 模式的 CharacterClass，游标在 `[` 之后，结束后在 `]` 之后。
  fn class_ranges(&mut self) -> Result<(), Error> {
    if self.peek() == Some(b'^') {
      self.pos += 1;
    }
    loop {
      if self.pending_trail.is_none() {
        match self.peek() {
          None => {
            return Err((self.pos, RegExpError::ExpectedCharacter { character: ']' }));
          }
          Some(b']') => {
            self.pos += 1;
            return Ok(());
          }
          Some(_) => {}
        }
      }
      let first_at = self.pos;
      let first = self.class_atom()?;
      if self.pending_trail.is_none()
        && self.peek() == Some(b'-')
        && self.peek_at(1).is_some_and(|byte| byte != b']')
      {
        self.pos += 1;
        let second = self.class_atom()?;
        match (first, second) {
          (ClassAtom::Char(min), ClassAtom::Char(max)) => {
            if min > max {
              return Err((first_at, RegExpError::ClassRangeOutOfOrder));
            }
          }
          // Annex B.1.2.1：非 Unicode 模式允许类转义作端点。
          _ if self.unicode => return Err((first_at, RegExpError::ClassRangeBoundedByClass)),
          _ => {}
        }
      }
    }
  }

  /// 非 v 模式字符类中的 ClassAtom。
  fn class_atom(&mut self) -> Result<ClassAtom, Error> {
    if let Some(trail) = self.pending_trail.take() {
      // 星芒字符的 UTF-8 编码总是 4 字节。
      self.pos += 4;
      return Ok(ClassAtom::Char(trail));
    }
    if self.peek() == Some(b'\\') {
      let at = self.pos;
      self.pos += 1;
      return self.escape(at, EscapeContext::Class);
    }
    Ok(ClassAtom::Char(self.code_unit(true)))
  }

  /// v 模式的 CharacterClass（ClassSetExpression），`open` 是 `[`，游标在其后。嵌套类用显式栈。
  fn class_set(&mut self, open: usize) -> Result<(), Error> {
    self.push_class(open);
    loop {
      let at = self.pos;
      let Some(byte) = self.peek() else {
        return Err((at, RegExpError::ExpectedCharacter { character: ']' }));
      };
      let next = self.peek_at(1);
      match byte {
        b']' => {
          self.pos += 1;
          let frame = self.scratch.classes.pop().expect("an open class");
          if frame.has(ClassFrame::EXPECT_OPERAND) {
            return Err((at, RegExpError::ClassSetOperandExpected));
          }
          // §22.2.1 MayContainStrings：并集任一项、交集每一项、差集第一项。
          let strings = match frame.shape {
            SetShape::Empty => false,
            SetShape::Single | SetShape::Union => frame.has(ClassFrame::ANY_STRINGS),
            SetShape::Intersection => frame.has(ClassFrame::ALL_STRINGS),
            SetShape::Subtraction => frame.has(ClassFrame::FIRST_STRINGS),
          };
          let negated = frame.has(ClassFrame::NEGATED);
          if negated && strings {
            return Err((
              frame.open as usize,
              RegExpError::NegatedClassMayContainStrings,
            ));
          }
          if self.scratch.classes.is_empty() {
            return Ok(());
          }
          self.add_operand(!negated && strings, false);
        }
        b'&' if next == Some(b'&') => {
          self.set_operator(at, SetShape::Intersection)?;
          self.pos += 2;
          // ClassIntersection :: ClassSetOperand `&&` [lookahead ≠ &] ClassSetOperand
          if self.peek() == Some(b'&') {
            return Err((
              self.pos,
              RegExpError::UnexpectedCharacter { character: '&' },
            ));
          }
        }
        b'-' if next == Some(b'-') => {
          self.set_operator(at, SetShape::Subtraction)?;
          self.pos += 2;
        }
        _ => {
          self.before_operand(at)?;
          if byte == b'[' {
            self.pos += 1;
            self.push_class(at);
            continue;
          }
          if byte == b'\\' && next == Some(b'q') {
            self.pos += 2;
            if self.peek() != Some(b'{') {
              return Err((at, RegExpError::InvalidClassStringDisjunction));
            }
            self.pos += 1;
            let strings = self.class_strings()?;
            self.add_operand(strings, false);
            continue;
          }
          if byte == b'\\' && is_class_escape_letter(next) {
            self.pos += 1;
            let ClassAtom::Set { strings } = self.escape(at, EscapeContext::ClassSet)? else {
              unreachable!("a character class escape is a set");
            };
            if self.peek() == Some(b'-') && self.peek_at(1) != Some(b'-') {
              return Err((at, RegExpError::ClassRangeBoundedByClass));
            }
            self.add_operand(strings, false);
            continue;
          }
          let min = self.class_set_character()?;
          let range = self.peek() == Some(b'-') && self.peek_at(1) != Some(b'-');
          if range {
            let frame = self.scratch.classes.last().expect("an open class");
            if matches!(frame.shape, SetShape::Intersection | SetShape::Subtraction) {
              return Err((self.pos, RegExpError::MixedClassSetOperators));
            }
            self.pos += 1;
            let max_at = self.pos;
            let next = self.peek_at(1);
            match self.peek() {
              Some(b'[') => return Err((max_at, RegExpError::ClassRangeBoundedByClass)),
              Some(b'\\') if next == Some(b'q') || is_class_escape_letter(next) => {
                return Err((max_at, RegExpError::ClassRangeBoundedByClass));
              }
              Some(b']') | None => {
                return Err((
                  max_at - 1,
                  RegExpError::UnexpectedCharacter { character: '-' },
                ));
              }
              _ => {}
            }
            let max = self.class_set_character()?;
            if min > max {
              return Err((at, RegExpError::ClassRangeOutOfOrder));
            }
          }
          self.add_operand(false, range);
        }
      }
    }
  }

  fn push_class(&mut self, open: usize) {
    let negated = self.peek() == Some(b'^');
    if negated {
      self.pos += 1;
    }
    self.scratch.classes.push(ClassFrame {
      open: to_u32(open),
      shape: SetShape::Empty,
      flags: ClassFrame::ALL_STRINGS | if negated { ClassFrame::NEGATED } else { 0 },
    });
  }

  /// 交集或差集中，两个操作数之间必须是运算符。
  fn before_operand(&self, at: usize) -> Result<(), Error> {
    let frame = self.scratch.classes.last().expect("an open class");
    if matches!(frame.shape, SetShape::Intersection | SetShape::Subtraction)
      && !frame.has(ClassFrame::EXPECT_OPERAND)
    {
      return Err((at, RegExpError::MixedClassSetOperators));
    }
    Ok(())
  }

  /// `&&` 或 `--`：只能跟在单个操作数之后，或继续同一种运算。
  fn set_operator(&mut self, at: usize, operator: SetShape) -> Result<(), Error> {
    let frame = self.scratch.classes.last_mut().expect("an open class");
    if frame.shape == SetShape::Empty || frame.has(ClassFrame::EXPECT_OPERAND) {
      return Err((at, RegExpError::ClassSetOperandExpected));
    }
    if frame.shape == SetShape::Single {
      frame.shape = operator;
    } else if frame.shape != operator {
      return Err((at, RegExpError::MixedClassSetOperators));
    }
    frame.set(ClassFrame::EXPECT_OPERAND, true);
    Ok(())
  }

  /// 记入一个操作数；`range` 是 ClassSetRange，只能出现在并集中。
  fn add_operand(&mut self, strings: bool, range: bool) {
    let frame = self.scratch.classes.last_mut().expect("an open class");
    match frame.shape {
      SetShape::Empty => {
        frame.shape = if range {
          SetShape::Union
        } else {
          SetShape::Single
        };
        frame.set(ClassFrame::FIRST_STRINGS, strings);
      }
      SetShape::Single => frame.shape = SetShape::Union,
      SetShape::Union | SetShape::Intersection | SetShape::Subtraction => {}
    }
    frame.set(ClassFrame::EXPECT_OPERAND, false);
    if strings {
      frame.set(ClassFrame::ANY_STRINGS, true);
    } else {
      frame.set(ClassFrame::ALL_STRINGS, false);
    }
  }

  /// ClassStringDisjunctionContents，游标在 `\q{` 之后，结束后在 `}` 之后。返回 MayContainStrings：
  /// 任一 ClassString 的长度不是 1。
  fn class_strings(&mut self) -> Result<bool, Error> {
    let mut length = 0;
    let mut strings = false;
    loop {
      match self.peek() {
        None => {
          return Err((self.pos, RegExpError::ExpectedCharacter { character: '}' }));
        }
        Some(b'}') => {
          self.pos += 1;
          return Ok(strings || length != 1);
        }
        Some(b'|') => {
          self.pos += 1;
          strings |= length != 1;
          length = 0;
        }
        Some(_) => {
          self.class_set_character()?;
          length += 1;
        }
      }
    }
  }

  /// v 模式的 ClassSetCharacter，返回码点。
  fn class_set_character(&mut self) -> Result<u32, Error> {
    let at = self.pos;
    let byte = self.bytes[at];
    if byte == b'\\' {
      self.pos += 1;
      return match self.escape(at, EscapeContext::ClassSet)? {
        ClassAtom::Char(value) => Ok(value),
        // 操作数位置与范围端点的 `\d`、`\p{…}` 由调用方先行处理，到这里的只能在 `\q{…}` 中，
        // 而 ClassString 只由 ClassSetCharacter 组成。
        ClassAtom::Set { .. } => Err((at, RegExpError::InvalidEscape)),
      };
    }
    if self.peek_at(1) == Some(byte) && is_class_set_reserved_double_punctuator(byte) {
      return Err((at, RegExpError::ReservedDoublePunctuator));
    }
    if is_class_set_syntax_character(byte) {
      return Err((
        at,
        RegExpError::UnexpectedCharacter {
          character: char::from(byte),
        },
      ));
    }
    Ok(self.code_unit(false))
  }

  /// 一遍扫描之后的检查：命名分组引用、`\k` 的形式、反向引用上限与重复的分组名。
  fn finish(&mut self) -> Result<(), Error> {
    let has_names = !self.scratch.names.is_empty();
    // [+NamedCaptureGroups]：Unicode 模式，或 pattern 含 GroupName（§22.2.3.4 ParsePattern）。
    let named = self.unicode || has_names;
    let mut first: Option<Error> = None;
    let mut report = |error: Error| {
      if first.is_none_or(|(offset, _)| error.0 < offset) {
        first = Some(error);
      }
    };
    if named {
      if let Some(at) = self.bare_k {
        report((at, RegExpError::InvalidNamedReference));
      }
      if let Some(error) = self.bad_k_name {
        report(error);
      }
    } else if self.typescript
      && let Some(error) = self.bad_k_name
    {
      report(error);
    }
    if let Some(&(_, at)) = self
      .scratch
      .backreferences
      .iter()
      .find(|&&(value, _)| value > self.captures)
    {
      report((at as usize, RegExpError::BackreferenceOutOfRange));
    }
    let RegExpScratch {
      names,
      references,
      decoded,
      alternative_ends,
      ..
    } = &mut *self.scratch;
    let pattern = self.pattern;
    if names.len() > 1 {
      names.sort_unstable_by(|a, b| {
        a.text(pattern, decoded)
          .cmp(b.text(pattern, decoded))
          .then(a.alternative.cmp(&b.alternative))
      });
      // 同名分组按所在 Alternative 的先序编号排好后，只需比较相邻两项：Alternative 的编号区间
      // 要么嵌套要么不相交，若某项的区间包含后面任一同名项，也必然包含紧随其后的那一项。区间包含
      // 意味着两者不在同一个 Disjunction 的不同分支中，可能同时参与匹配（MightBothParticipate）。
      for pair in names.windows(2) {
        let [a, b] = [pair[0], pair[1]];
        if a.text(pattern, decoded) == b.text(pattern, decoded)
          && b.alternative < alternative_ends[a.alternative as usize]
        {
          report((
            a.offset.max(b.offset) as usize,
            RegExpError::DuplicateGroupName,
          ));
        }
      }
    }
    // 没有 GroupName 的非 Unicode 模式中 `\k<name>` 是 IdentityEscape 加普通字符；tsc 仍按引用检查。
    if named || self.typescript {
      for reference in references.iter() {
        let text = reference.text(pattern, decoded);
        let found = names
          .binary_search_by(|name| name.text(pattern, decoded).cmp(text))
          .is_ok();
        if !found {
          report((reference.offset as usize, RegExpError::UnknownGroupName));
        }
      }
    }
    first.map_or(Ok(()), Err)
  }
}

fn to_u32(offset: usize) -> u32 {
  // 源码不超过 u32::MAX 字节（否则报 SourceTooLarge），pattern 内的偏移同样放得下。
  u32::try_from(offset).unwrap_or(u32::MAX)
}

fn hex_value(byte: u8) -> Option<u32> {
  char::from(byte).to_digit(16)
}

/// 两个十进制数字串按数值比较，`a > b`；不转换成整数，任意长度都不溢出。
fn decimal_greater(a: &str, b: &str) -> bool {
  let a = a.trim_start_matches('0');
  let b = b.trim_start_matches('0');
  (a.len(), a) > (b.len(), b)
}

/// `\` 之后开始 CharacterClassEscape 的字母（`p`、`P` 仅在 Unicode 模式中，调用方只在 v 模式使用）。
fn is_class_escape_letter(byte: Option<u8>) -> bool {
  matches!(
    byte,
    Some(b'd' | b'D' | b's' | b'S' | b'w' | b'W' | b'p' | b'P')
  )
}

/// SyntaxCharacter :: one of `^ $ \ . * + ? ( ) [ ] { } |`
fn is_syntax_character(byte: u8) -> bool {
  matches!(
    byte,
    b'^'
      | b'$'
      | b'\\'
      | b'.'
      | b'*'
      | b'+'
      | b'?'
      | b'('
      | b')'
      | b'['
      | b']'
      | b'{'
      | b'}'
      | b'|'
  )
}

/// ClassSetSyntaxCharacter :: one of `( ) [ ] { } / - \ |`
fn is_class_set_syntax_character(byte: u8) -> bool {
  matches!(
    byte,
    b'(' | b')' | b'[' | b']' | b'{' | b'}' | b'/' | b'-' | b'\\' | b'|'
  )
}

/// ClassSetReservedDoublePunctuator 的单个字符：`&& !! ## $$ %% ** ++ ,, .. :: ;; << == >> ?? @@ ^^ `` ~~`
fn is_class_set_reserved_double_punctuator(byte: u8) -> bool {
  matches!(
    byte,
    b'&'
      | b'!'
      | b'#'
      | b'$'
      | b'%'
      | b'*'
      | b'+'
      | b','
      | b'.'
      | b':'
      | b';'
      | b'<'
      | b'='
      | b'>'
      | b'?'
      | b'@'
      | b'^'
      | b'`'
      | b'~'
  )
}

/// ClassSetReservedPunctuator :: one of `& - ! # % , : ; < = > @ ` ~`
fn is_class_set_reserved_punctuator(byte: u8) -> bool {
  matches!(
    byte,
    b'&' | b'-' | b'!' | b'#' | b'%' | b',' | b':' | b';' | b'<' | b'=' | b'>' | b'@' | b'`' | b'~'
  )
}
