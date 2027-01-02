//! 数组与对象字面量（ES2026 §13.2.4 ArrayLiteral、§13.2.5 ObjectLiteral）。
//!
//! 字面量同时是解构赋值模式与箭头参数的 cover grammar（见 `parser::pattern`）：元素与属性值按
//! 可能成为模式的项解析（[`Parser::pattern_candidate`]），只在字面量没有成为模式时才成立的早期
//! 错误记在 `Parser::cover_error` 中。
//!
//! 对应 TypeScript main `tsc/internal/parser/parser.go` 的 `parseArrayLiteralExpression`、
//! `parseObjectLiteralExpression` 与 `parseObjectLiteralElement`。

use super::{ASSIGNMENT_BINDING_POWER, ExpressionFlags};
use crate::ast::{FunctionFlags, NodeData, NodeId, PropertyKind, Span};
use crate::parser::function::MethodShape;
use crate::parser::identifier::Contextual;
use crate::parser::names::{NameKey, name_groups, name_hash_bytes, sort_by_name};
use crate::parser::pattern::CoverErrorKind;
use crate::parser::{
  Context, Failed, NameRole, ParseErrorKind, Parser, TokenKind, is_name_token, validate_name,
};
use std::fmt::Write as _;

/// TypeScript 同名属性检查中一项的种类，对应 checker.go 的 `DeclarationMeaning`。
#[derive(Clone, Copy, PartialEq, Eq)]
struct Meaning(u8);

impl Meaning {
  const GET: Self = Self(1);
  const SET: Self = Self(1 << 1);
  const PROPERTY: Self = Self(1 << 2);
  const METHOD: Self = Self(1 << 3);
  const GET_OR_SET: Self = Self(Self::GET.0 | Self::SET.0);

  fn of(kind: PropertyKind) -> Self {
    match kind {
      PropertyKind::Init | PropertyKind::Shorthand => Self::PROPERTY,
      PropertyKind::Method => Self::METHOD,
      PropertyKind::Get => Self::GET,
      PropertyKind::Set => Self::SET,
    }
  }

  const fn intersects(self, other: Self) -> bool {
    self.0 & other.0 != 0
  }
}

/// 静态可知的属性名（tsc `GetPropertyNameForPropertyNameNode` 的结果）：名称或字符串原值，
/// 或按 Number::toString 规范化的数字（计算属性名中可带负号）。
#[derive(Clone, Copy)]
enum StaticName<'a> {
  /// 名称或字符串值的字节（字符串值可能含孤立代理项，WTF-8）。
  Text(&'a [u8]),
  Number {
    value: f64,
    negative: bool,
  },
}

/// 放得下任何 Number::toString 结果的栈上缓冲（最长如 `-1.7976931348623157e+308`）。
struct NumberText {
  bytes: [u8; 32],
  len: usize,
}

impl NumberText {
  fn new() -> Self {
    Self {
      bytes: [0; 32],
      len: 0,
    }
  }

  fn as_str(&self) -> &str {
    std::str::from_utf8(&self.bytes[..self.len]).unwrap_or("")
  }
}

impl std::fmt::Write for NumberText {
  fn write_str(&mut self, s: &str) -> std::fmt::Result {
    let end = self.len + s.len();
    if end > self.bytes.len() {
      return Err(std::fmt::Error);
    }
    self.bytes[self.len..end].copy_from_slice(s.as_bytes());
    self.len = end;
    Ok(())
  }
}

/// ES2026 §6.1.6.1.20 Number::toString(value, 10)，写入栈上缓冲，不分配。
fn write_js_number(value: f64, out: &mut NumberText) {
  if value.is_nan() {
    let _ = out.write_str("NaN");
    return;
  }
  if value == 0.0 {
    let _ = out.write_str("0");
    return;
  }
  if value < 0.0 {
    let _ = out.write_str("-");
  }
  let value = value.abs();
  if value.is_infinite() {
    let _ = out.write_str("Infinity");
    return;
  }
  // `{:e}` 给出最短的往返数字串，如 `1.2345e-7`、`1e21`。
  let mut scientific = NumberText::new();
  let _ = write!(scientific, "{value:e}");
  let text = scientific.as_str();
  let (mantissa, exponent) = text.split_once('e').unwrap_or((text, "0"));
  let exponent: i32 = exponent.parse().unwrap_or(0);
  let mut digits = [0u8; 20];
  let mut k = 0;
  for &byte in mantissa.as_bytes() {
    if byte != b'.' && k < digits.len() {
      digits[k] = byte;
      k += 1;
    }
  }
  let digits = std::str::from_utf8(&digits[..k]).unwrap_or("0");
  let k = i32::try_from(k).unwrap_or(i32::MAX);
  let n = exponent + 1;
  let zeros = |out: &mut NumberText, count: i32| {
    for _ in 0..count {
      let _ = out.write_str("0");
    }
  };
  if k <= n && n <= 21 {
    let _ = out.write_str(digits);
    zeros(out, n - k);
  } else if 0 < n && n <= 21 {
    let (int, frac) = digits.split_at(n as usize);
    let _ = write!(out, "{int}.{frac}");
  } else if -6 < n && n <= 0 {
    let _ = out.write_str("0.");
    zeros(out, -n);
    let _ = out.write_str(digits);
  } else {
    let (first, rest) = digits.split_at(1);
    let _ = out.write_str(first);
    if !rest.is_empty() {
      let _ = write!(out, ".{rest}");
    }
    let sign = if n > 0 { '+' } else { '-' };
    let _ = write!(out, "e{sign}{}", (n - 1).abs());
  }
}

impl StaticName<'_> {
  fn with_text<T>(self, f: impl FnOnce(&[u8]) -> T) -> T {
    match self {
      Self::Text(text) => f(text),
      Self::Number { value, negative } => {
        let mut buffer = NumberText::new();
        if negative {
          let _ = buffer.write_str("-");
        }
        write_js_number(value, &mut buffer);
        f(buffer.as_str().as_bytes())
      }
    }
  }

  /// 规范化名称的散列，见 [`name_hash_bytes`]。
  fn hash(self) -> u64 {
    self.with_text(name_hash_bytes)
  }

  fn same(self, other: Self) -> bool {
    match (self, other) {
      (Self::Text(a), Self::Text(b)) => a == b,
      (a, b) => a.with_text(|a| b.with_text(|b| a == b)),
    }
  }

  fn cmp(self, other: Self) -> std::cmp::Ordering {
    self.with_text(|a| other.with_text(|b| a.cmp(b)))
  }
}

impl<const CHECK: bool, const TOKENS: bool> Parser<'_, '_, CHECK, TOKENS> {
  /// 可能成为解构目标的一项：数组元素、展开的参数、属性值和箭头函数 cover 中的项。
  ///
  /// 这一项从没有 cover 记录开始解析；结束时若留下了记录（见 `parser::pattern`），它只能出自
  /// 一个仍可能成为模式的字面量，否则这一项已确定是表达式，立即报告。
  #[inline]
  pub(in crate::parser) fn pattern_candidate(
    &mut self,
    min_bp: u8,
    flags: ExpressionFlags,
  ) -> Result<NodeId, Failed> {
    let outer = self.take_cover_error();
    let item = self.expression_bp(min_bp, flags.with(ExpressionFlags::MAY_BE_PATTERN))?;
    if self.state.cover_error.is_some()
      && !matches!(
        self.ast.data(item),
        NodeData::ArrayExpression { .. } | NodeData::ObjectExpression { .. }
      )
    {
      self.report_cover_error()?;
    }
    self.merge_cover_error(outer);
    Ok(item)
  }

  /// 数组元素、属性值等赋值层的 [`Self::pattern_candidate`]。
  fn assignment_candidate(&mut self) -> Result<NodeId, Failed> {
    self.pattern_candidate(ASSIGNMENT_BINDING_POWER, ExpressionFlags::NONE)
  }

  /// 当前 `,` 处的空位：Span 为空，位于这个逗号。
  pub(in crate::parser) fn elision(&mut self) -> NodeId {
    let at = self.state.current_token.span.start;
    self
      .ast
      .add_node(NodeData::Elision, Span { start: at, end: at })
  }

  /// `[ ElementList ]`：元素是 AssignmentExpression[+In]、`...` 展开或空位，允许尾逗号。
  pub(super) fn array_literal(&mut self) -> Result<NodeId, Failed> {
    self.with_nesting_depth(|parser| {
      let start = parser.expect(TokenKind::LBracket)?.start;
      let top = parser.scratch.list.len();
      parser.with_in_allowed(|parser| {
        while parser.state.current_token.kind != TokenKind::RBracket {
          let element = match parser.state.current_token.kind {
            TokenKind::Comma => {
              let hole = parser.elision();
              parser.scratch.list.push(hole);
              parser.advance()?;
              continue;
            }
            TokenKind::DotDotDot => {
              let start = parser.state.current_token.span.start;
              parser.advance()?;
              let argument = parser.assignment_candidate()?;
              parser.finish(start, NodeData::SpreadElement { argument })
            }
            _ => parser.assignment_candidate()?,
          };
          parser.scratch.list.push(element);
          if parser.state.current_token.kind != TokenKind::Comma {
            break;
          }
          parser.advance()?;
        }
        parser.expect_after_expression(TokenKind::RBracket)?;
        Ok(())
      })?;
      let elements = parser.flush_list(top);
      Ok(parser.finish(start, NodeData::ArrayExpression { elements }))
    })
  }

  /// `{ PropertyDefinitionList }`，允许尾逗号。
  ///
  /// ES2026 §13.2.5.1：`__proto__: value` 形式的属性至多一个。TypeScript 另按
  /// `checkGrammarObjectLiteralExpression` 检查同名属性（[`Self::check_duplicate_properties`]）。
  /// 两者都只在字面量没有成为模式时成立，记为 cover 早期错误。
  pub(super) fn object_literal(&mut self) -> Result<NodeId, Failed> {
    self.with_nesting_depth(|parser| {
      let start = parser.expect(TokenKind::LBrace)?.start;
      let top = parser.scratch.list.len();
      parser.with_in_allowed(|parser| {
        let mut proto_seen = false;
        while parser.state.current_token.kind != TokenKind::RBrace {
          // 每一项从没有记录开始：计算属性名、方法体等表达式位置不受前面各项的记录影响。
          let outer = parser.take_cover_error();
          let property = parser.property_definition(&mut proto_seen)?;
          parser.merge_cover_error(outer);
          parser.scratch.list.push(property);
          if parser.state.current_token.kind != TokenKind::Comma {
            break;
          }
          parser.advance()?;
        }
        parser.expect_after_expression(TokenKind::RBrace)?;
        Ok(())
      })?;
      if parser.is_ts() {
        parser.check_duplicate_properties(top);
      }
      let properties = parser.flush_list(top);
      Ok(parser.finish(start, NodeData::ObjectExpression { properties }))
    })
  }

  /// PropertyName（ES2026 §13.2.5）：IdentifierName（可以是保留字）、字符串、数字（含 BigInt），或
  /// `[ AssignmentExpression[+In] ]`。返回属性名节点和它是否为计算属性名。对象字面量与对象
  /// 绑定模式共用。
  pub(in crate::parser) fn property_key(&mut self) -> Result<(NodeId, bool), Failed> {
    match self.state.current_token.kind {
      TokenKind::String => Ok((self.string_literal()?, false)),
      TokenKind::Number => Ok((self.number_literal()?, false)),
      TokenKind::BigInt => Ok((self.bigint_literal()?, false)),
      TokenKind::LBracket => {
        let await_names = self.state.await_names;
        self.advance()?;
        let key = match self.with_in_allowed(Self::assignment_expression) {
          Ok(key) => key,
          Err(failed) => {
            // 属性名中的名称 `await` 不使 tsc 重新解析语句，其中的语法错误因此是确定的
            self.state.await_names = await_names;
            return Err(failed);
          }
        };
        self.check_computed_key_await(key)?;
        self.expect_after_expression(TokenKind::RBracket)?;
        if self.state.await_names != await_names {
          self.restore_computed_key_await(await_names, key);
        }
        Ok((key, true))
      }
      kind if is_name_token(kind) => Ok((self.identifier(NameRole::IdentifierName)?, false)),
      _ => Err(self.error(ParseErrorKind::ExpectedPropertyName)),
    }
  }

  /// 当前 token 之后的 `next` 能否开始属性名：`get`、`set`、`async` 之后是属性名时才是修饰符
  /// （parser.go 的 `parseContextualModifier` 与 `canFollowModifier`）。私有名称也算：类体中它开始
  /// 私有成员名，对象字面量随后在属性名处报错。
  pub(in crate::parser) fn starts_property_name(next: TokenKind) -> bool {
    matches!(
      next,
      TokenKind::String
        | TokenKind::Number
        | TokenKind::BigInt
        | TokenKind::LBracket
        | TokenKind::PrivateName
    ) || is_name_token(next)
  }

  /// PropertyDefinition（ES2026 §13.2.5）：`...` 展开、`key: value`、简写、CoverInitializedName
  /// `key = value`，以及方法、`async` 方法、generator 方法（`*m() {}`、`async *m() {}`，ES2026
  /// §15.5 GeneratorMethod、§15.6 AsyncGeneratorMethod）、getter 和 setter。
  fn property_definition(&mut self, proto_seen: &mut bool) -> Result<NodeId, Failed> {
    let start = self.state.current_token.span.start;
    match self.state.current_token.kind {
      TokenKind::DotDotDot => {
        self.advance()?;
        let argument = self.assignment_expression()?;
        return Ok(self.finish(start, NodeData::SpreadElement { argument }));
      }
      TokenKind::Star => {
        self.advance()?;
        let (key, computed) = self.property_key()?;
        return self.method_property(
          start,
          key,
          computed,
          PropertyKind::Method,
          FunctionFlags::GENERATOR,
        );
      }
      TokenKind::Ident => {
        let word = self.state.current_token.contextual;
        if matches!(word, Contextual::Get | Contextual::Set | Contextual::Async) {
          let next = self.peek_token()?;
          let modifier = match word {
            // `async [no LineTerminator here] PropertyName`（ES2026 §15.8 AsyncMethod）
            Contextual::Async => {
              !next.line_break_before
                && (Self::starts_property_name(next.kind) || next.kind == TokenKind::Star)
            }
            _ => Self::starts_property_name(next.kind),
          };
          if modifier {
            let (kind, mut flags) = match word {
              Contextual::Get => (PropertyKind::Get, FunctionFlags::NONE),
              Contextual::Set => (PropertyKind::Set, FunctionFlags::NONE),
              _ => (PropertyKind::Method, FunctionFlags::ASYNC),
            };
            self.advance()?;
            // 只有 `async` 之后可以是 `*`：`get`、`set` 之后的 `*` 不开始属性名，上面已按普通
            // 属性名处理。
            if self.state.current_token.kind == TokenKind::Star {
              self.advance()?;
              flags = flags.with(FunctionFlags::GENERATOR);
            }
            let (key, computed) = self.property_key()?;
            return self.method_property(start, key, computed, kind, flags);
          }
        }
      }
      _ => {}
    }
    let (key, computed) = self.property_key()?;
    match self.state.current_token.kind {
      TokenKind::Colon => {
        // tsc `checkGrammarObjectLiteralExpression` 对 PropertyAssignment 的 BigInt 名称报 TS1539，
        // 不论对象字面量是否成为解构模式。
        if self.is_ts() && matches!(self.ast.data(key), NodeData::BigIntLiteral { .. }) {
          self.report_at(key, ParseErrorKind::BigIntPropertyName)?;
        }
        self.advance()?;
        let value = self.assignment_candidate()?;
        if !computed && self.is_proto_key(key) {
          if *proto_seen {
            self.record_cover_error(self.ast.span(key).start, CoverErrorKind::DuplicateProto);
          }
          *proto_seen = true;
        }
        Ok(self.finish(
          start,
          NodeData::Property {
            key,
            value,
            kind: PropertyKind::Init,
            computed,
          },
        ))
      }
      // parser.go 的 `parseObjectLiteralElement`：TypeScript 中属性名后的 `<` 开始方法的类型参数。
      TokenKind::LParen => self.method_property(
        start,
        key,
        computed,
        PropertyKind::Method,
        FunctionFlags::NONE,
      ),
      TokenKind::Less if self.is_ts() => self.method_property(
        start,
        key,
        computed,
        PropertyKind::Method,
        FunctionFlags::NONE,
      ),
      TokenKind::Comma | TokenKind::RBrace | TokenKind::Equal
        if !computed && matches!(self.ast.data(key), NodeData::Identifier { .. }) =>
      {
        self.shorthand_property(start, key)
      }
      _ => Err(self.unexpected_after_expression(TokenKind::Colon)),
    }
  }

  /// `key` 是否为 `__proto__`：标识符或字符串，按 StringValue（解码后的值）比较。
  fn is_proto_key(&self, key: NodeId) -> bool {
    match self.ast.data(key) {
      NodeData::Identifier { .. } | NodeData::StringLiteral { .. } => {
        // 含孤立代理项的 WTF-8 字节不会等于任何 UTF-8 文本。
        self.ast.name_or_string_bytes(key) == b"__proto__"
      }
      _ => false,
    }
  }

  /// 简写属性 `key`，或 CoverInitializedName `key = AssignmentExpression[+In]`。
  ///
  /// 名称必须是 IdentifierReference（ES2026 §13.2.5），按引用校验：`{ if }`、async 函数中的
  /// `{ await }` 是语法错误。CoverInitializedName 只能出现在解构模式中（§13.2.5.1），记为 cover
  /// 早期错误，位置是 `=`；它在 AST 中一开始就是以 `key` 为左侧的 AssignmentPattern，改写为模式时不再
  /// 变化。
  fn shorthand_property(&mut self, start: u32, key: NodeId) -> Result<NodeId, Failed> {
    let name = self.ast.identifier_name(key);
    let is_await = name == "await";
    match validate_name(name, NameRole::Reference, self.state.context) {
      Ok(()) if is_await => self.record_shorthand_await(start),
      Ok(()) => {}
      Err(kind) => self.report_at(key, kind)?,
    }
    let value = if self.state.current_token.kind == TokenKind::Equal {
      let equal = self.state.current_token.span.start;
      self.advance()?;
      let right = self.assignment_expression()?;
      self.record_cover_error(equal, CoverErrorKind::InitializedName);
      self.finish(start, NodeData::AssignmentPattern { left: key, right })
    } else {
      key
    };
    Ok(self.finish(
      start,
      NodeData::Property {
        key,
        value,
        kind: PropertyKind::Shorthand,
        computed: false,
      },
    ))
  }

  /// 对象字面量中的方法、getter 或 setter（ES2026 §15.4 MethodDefinition、§15.8 AsyncMethod）。
  /// 值是 [`Self::method_function`] 解析的 FunctionExpression。
  fn method_property(
    &mut self,
    start: u32,
    key: NodeId,
    computed: bool,
    kind: PropertyKind,
    flags: FunctionFlags,
  ) -> Result<NodeId, Failed> {
    let accessor = match kind {
      PropertyKind::Get => MethodShape::Getter,
      PropertyKind::Set => MethodShape::Setter,
      _ => MethodShape::Method,
    };
    let value = self.method_function(flags, accessor, false, Context::default())?;
    Ok(self.finish(
      start,
      NodeData::Property {
        key,
        value,
        kind,
        computed,
      },
    ))
  }

  /// TypeScript：对象字面量 `scratch.list[top..]` 中的同名属性（tsc grammarchecks.go 的
  /// `checkGrammarObjectLiteralExpression`，`inDestructuring` 为假时）。对每个名称按源码顺序
  /// 模拟 tsc 的 `seen` 表：两个方法报 TS2300，两个属性赋值（含简写）报 TS1117，getter 与
  /// setter 各一个可以共存、再重复报 TS1118，访问器与属性或方法报 TS1119。最早的冲突记为
  /// cover 早期错误，位置是后一项的属性名。
  ///
  /// 有静态名称的项把（散列、节点）压到暂存栈末尾，按（散列、名称、源码顺序）排序后逐组检查
  /// （见 `names` 模块），`O(n log n)`，检查完截断回原长度，不另外分配。
  fn check_duplicate_properties(&mut self, top: usize) {
    let end = self.scratch.list.len();
    if end - top < 2 {
      return;
    }
    let ast = &self.ast;
    let name = |id: NodeId| match ast.data(id) {
      NodeData::Property { key, computed, .. } => static_property_name(ast, key, computed),
      _ => None,
    };
    let keys = &mut self.scratch.names;
    let base = keys.len();
    keys.extend(self.scratch.list[top..end].iter().filter_map(|&id| {
      name(id).map(|static_name| NameKey {
        hash: static_name.hash(),
        id,
      })
    }));
    let named = &mut keys[base..];
    let static_name = |id: NodeId| name(id).expect("keys hold properties with static names");
    // 节点编号按源码顺序递增，同名项按出现顺序排列（见 `names` 模块）
    sort_by_name(named, |a, b| static_name(a).cmp(static_name(b)));
    let meaning = |id: NodeId| match ast.data(id) {
      NodeData::Property { kind, .. } => Meaning::of(kind),
      _ => unreachable!("named object members are properties"),
    };
    let mut conflict: Option<(NodeId, CoverErrorKind)> = None;
    for group in name_groups(named, |a, b| static_name(a).same(static_name(b))) {
      let mut existing = meaning(group[0].id);
      for &NameKey { id: property, .. } in &group[1..] {
        let current = meaning(property);
        let kind = if current == Meaning::METHOD && existing == Meaning::METHOD {
          Some(CoverErrorKind::DuplicateMethod)
        } else if current == Meaning::PROPERTY && existing == Meaning::PROPERTY {
          Some(CoverErrorKind::DuplicateProperty)
        } else if current.intersects(Meaning::GET_OR_SET)
          && existing.intersects(Meaning::GET_OR_SET)
        {
          if existing != Meaning::GET_OR_SET && current != existing {
            existing = Meaning(existing.0 | current.0);
            None
          } else {
            Some(CoverErrorKind::DuplicateAccessor)
          }
        } else {
          Some(CoverErrorKind::PropertyAndAccessor)
        };
        if let Some(kind) = kind {
          if conflict.is_none_or(|(earlier, _)| property.index() < earlier.index()) {
            conflict = Some((property, kind));
          }
          break;
        }
      }
    }
    keys.truncate(base);
    if let Some((property, kind)) = conflict {
      let NodeData::Property { key, .. } = self.ast.data(property) else {
        unreachable!("conflicts are properties");
      };
      self.record_cover_error(self.ast.span(key).start, kind);
    }
  }
}

/// 属性的静态名称：非计算属性名，以及字符串、数字或带负号的数字作计算属性名
/// （tsc ast/utilities.go 的 `GetPropertyNameForPropertyNameNode`）。
///
/// tsc 的 `getEffectivePropertyNameForPropertyNameNode` 对其余计算属性名再取表达式的字面量
/// 类型（如 `const k = "a"` 时的 `[k]`），那需要类型检查，不在解析阶段的范围内，这里不处理。
/// 括号中的字面量（`[("a")]`）的类型就是该字面量，一并处理。
fn static_property_name<'a>(
  ast: &'a crate::ast::Ast<'_, '_>,
  key: NodeId,
  computed: bool,
) -> Option<StaticName<'a>> {
  let mut key = key;
  if computed {
    while let NodeData::ParenthesizedExpression { expression } = ast.data(key) {
      key = expression;
    }
  }
  match ast.data(key) {
    NodeData::Identifier { text } if !computed => Some(StaticName::Text(ast.text(text).as_bytes())),
    NodeData::StringLiteral { text } => {
      Some(StaticName::Text(ast.string_value(text).as_wtf8_bytes()))
    }
    NodeData::NumberLiteral { value } => Some(StaticName::Number {
      value,
      negative: false,
    }),
    NodeData::UnaryExpression {
      operator: crate::ast::UnaryOp::Minus,
      argument,
    } if computed => match ast.data(argument) {
      NodeData::NumberLiteral { value } => Some(StaticName::Number {
        value,
        negative: true,
      }),
      _ => None,
    },
    _ => None,
  }
}
