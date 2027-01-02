//! 表达式解析。
//!
//! 本模块的强制内联都写成 `#[cfg_attr(not(debug_assertions), inline(always))]`：debug 构建也
//! 执行 `inline(always)`，被内联函数中各分支的临时变量会并入调用方的栈帧，而 `primary`、
//! `left_hand_side` 等都在递归路径上。全部内联时，Linux debug 下 300 层模板替换（在默认深度
//! 上限 256 处报错）需要约 1.9 MiB 栈，Windows 的 2 MiB 测试线程栈因此溢出；只在 release
//! 内联后降到约 1.4 MiB，release 的代码生成不变。

use super::numeric_literal::numeric_value;
use super::{
  Context, Failed, Language, LoneSurrogate, NameRole, ParseError, ParseErrorKind, Parser,
  TokenKind, Wtf8Sink, decode_string_into, is_name_token,
};
use crate::Proposals;
use crate::ast::source_offset;
use crate::ast::{
  AssignmentOp, BinaryOp, BindingFlags, FunctionFlags, ImportPhase, NodeData, NodeId, NodeRange,
  Span, StringRef, TextRef, UnaryOp, UpdateOp,
};
use crate::parser::identifier::{Contextual, decoded_name_is};
use crate::parser::private_names::PrivateUse;
use arrow::Operand;

/// 赋值表达式的下限，高于预留给逗号运算符的 1。
///
/// 下限不超过它时，二元运算链之后还可以接条件 `?:` 和赋值运算符；下限为 0 时还可以接逗号。
const ASSIGNMENT_BINDING_POWER: u8 = 2;
/// 由调用方自己接逗号链时，首项的下限：与 0 相同，只是不接逗号。
///
/// 首项之后若是逗号，它在 tsc 中仍是逗号 BinaryExpression 的操作数，`??` 混用检查按下限
/// 低于赋值层判断（[`Parser::nullish_parent_unchecked`]），所以不能直接用赋值层的下限。
const SEQUENCE_ITEM_BINDING_POWER: u8 = 1;
const PREFIX_BINDING_POWER: u8 = 40;
/// 关系运算符（`<`、`in`、`instanceof` 与 TypeScript 的 `as`、`satisfies`）的左结合力。
const RELATIONAL_BINDING_POWER: u8 = 15;

/// `kind` 对应的二元运算符与左、右结合力。
///
/// 优先级见 ES2026 §13.6–§13.13 和 TypeScript main `tsc/internal/ast/precedence.go` 的
/// `GetBinaryOperatorPrecedence`。1、2 留给逗号。
///
/// `>=`、`>>`、`>>>` 只有在 [`Parser::binary_expression_rest`] 重新扫描 `>` 之后才会出现。
#[inline(always)]
const fn infix_binding_power(kind: TokenKind) -> Option<(BinaryOp, u8, u8)> {
  Some(match kind {
    // `??` 的右操作数按 tsc 解析到 `&&` 层，混用由 check_nullish_mixing 拒绝
    TokenKind::PipePipe => (BinaryOp::LogicalOr, 3, 4),
    TokenKind::QuestionQuestion => (BinaryOp::NullishCoalesce, 3, 4),
    TokenKind::AmpersandAmpersand => (BinaryOp::LogicalAnd, 5, 6),
    TokenKind::Pipe => (BinaryOp::BitwiseOr, 7, 8),
    TokenKind::Caret => (BinaryOp::BitwiseXor, 9, 10),
    TokenKind::Ampersand => (BinaryOp::BitwiseAnd, 11, 12),
    TokenKind::EqualEqual => (BinaryOp::Equal, 13, 14),
    TokenKind::BangEqual => (BinaryOp::NotEqual, 13, 14),
    TokenKind::EqualEqualEqual => (BinaryOp::StrictEqual, 13, 14),
    TokenKind::BangEqualEqual => (BinaryOp::StrictNotEqual, 13, 14),
    TokenKind::In => (BinaryOp::In, 15, 16),
    TokenKind::Instanceof => (BinaryOp::Instanceof, 15, 16),
    // ES2026 §13.10 RelationalExpression 与 §13.9 ShiftExpression
    TokenKind::Less => (BinaryOp::LessThan, 15, 16),
    TokenKind::Greater => (BinaryOp::GreaterThan, 15, 16),
    TokenKind::LessEqual => (BinaryOp::LessThanEqual, 15, 16),
    TokenKind::GreaterEqual => (BinaryOp::GreaterThanEqual, 15, 16),
    TokenKind::LessLess => (BinaryOp::LeftShift, 17, 18),
    TokenKind::GreaterGreater => (BinaryOp::SignedRightShift, 17, 18),
    TokenKind::GreaterGreaterGreater => (BinaryOp::UnsignedRightShift, 17, 18),
    TokenKind::Plus => (BinaryOp::Add, 19, 20),
    TokenKind::Minus => (BinaryOp::Subtract, 19, 20),
    TokenKind::Star => (BinaryOp::Multiply, 21, 22),
    TokenKind::Slash => (BinaryOp::Divide, 21, 22),
    TokenKind::Percent => (BinaryOp::Remainder, 21, 22),
    TokenKind::StarStar => (BinaryOp::Exponentiate, 23, 23),
    _ => return None,
  })
}

/// 二元运算符 `operator` 的左结合力，与 [`infix_binding_power`] 一致。
const fn binary_left_binding_power(operator: BinaryOp) -> u8 {
  match operator {
    BinaryOp::LogicalOr | BinaryOp::NullishCoalesce => 3,
    BinaryOp::LogicalAnd => 5,
    BinaryOp::BitwiseOr => 7,
    BinaryOp::BitwiseXor => 9,
    BinaryOp::BitwiseAnd => 11,
    BinaryOp::Equal | BinaryOp::NotEqual | BinaryOp::StrictEqual | BinaryOp::StrictNotEqual => 13,
    BinaryOp::In
    | BinaryOp::Instanceof
    | BinaryOp::LessThan
    | BinaryOp::GreaterThan
    | BinaryOp::LessThanEqual
    | BinaryOp::GreaterThanEqual => RELATIONAL_BINDING_POWER,
    BinaryOp::LeftShift | BinaryOp::SignedRightShift | BinaryOp::UnsignedRightShift => 17,
    BinaryOp::Add | BinaryOp::Subtract => 19,
    BinaryOp::Multiply | BinaryOp::Divide | BinaryOp::Remainder => 21,
    BinaryOp::Exponentiate => 23,
  }
}

/// 赋值运算符对应的 [`AssignmentOp`]（ES2026 §13.15 AssignmentOperator 与 `&&=`、`||=`、`??=`）。
#[inline(always)]
const fn assignment_operator(kind: TokenKind) -> Option<AssignmentOp> {
  Some(match kind {
    TokenKind::Equal => AssignmentOp::Assign,
    TokenKind::PlusEqual => AssignmentOp::Add,
    TokenKind::MinusEqual => AssignmentOp::Subtract,
    TokenKind::StarEqual => AssignmentOp::Multiply,
    TokenKind::SlashEqual => AssignmentOp::Divide,
    TokenKind::PercentEqual => AssignmentOp::Remainder,
    TokenKind::StarStarEqual => AssignmentOp::Exponentiate,
    TokenKind::AmpersandEqual => AssignmentOp::BitwiseAnd,
    TokenKind::PipeEqual => AssignmentOp::BitwiseOr,
    TokenKind::CaretEqual => AssignmentOp::BitwiseXor,
    TokenKind::AmpersandAmpersandEqual => AssignmentOp::LogicalAnd,
    TokenKind::PipePipeEqual => AssignmentOp::LogicalOr,
    TokenKind::QuestionQuestionEqual => AssignmentOp::NullishCoalesce,
    TokenKind::LessLessEqual => AssignmentOp::LeftShift,
    TokenKind::GreaterGreaterEqual => AssignmentOp::SignedRightShift,
    TokenKind::GreaterGreaterGreaterEqual => AssignmentOp::UnsignedRightShift,
    _ => return None,
  })
}

/// 操作数之后的 token 能否延续表达式：下限小于返回值时才需要进入
/// [`Parser::binary_expression_rest`]，否则表达式到此结束。0 表示任何下限都不能延续（`)`、`;` 等）。
///
/// 只是 [`infix_binding_power`]、[`assignment_operator`] 等规则的快速否定；返回值大于下限不代表一定
/// 延续（如 `[~In]` 中的 `in`）。查 [`CONTINUES_BELOW`]，不直接用 [`continuation_limit`]：后者内联后
/// 编译成跳转表，每个操作数多两次跳转。
#[inline(always)]
fn continues_below(kind: TokenKind) -> u8 {
  let limit = CONTINUES_BELOW[usize::from(kind as u8)];
  debug_assert_eq!(limit, continuation_limit(kind), "{kind:?}");
  limit
}

/// 各 [`TokenKind`] 的 [`continuation_limit`]。
static CONTINUES_BELOW: [u8; 256] = {
  use TokenKind::*;
  // 能延续表达式的全部 token；遗漏时 [`continues_below`] 的断言会在 debug 构建中失败。
  let kinds = [
    Comma,
    Question,
    Arrow,
    Ident,
    PipePipe,
    QuestionQuestion,
    AmpersandAmpersand,
    Pipe,
    Caret,
    Ampersand,
    EqualEqual,
    BangEqual,
    EqualEqualEqual,
    BangEqualEqual,
    In,
    Instanceof,
    Less,
    Greater,
    LessEqual,
    GreaterEqual,
    LessLess,
    GreaterGreater,
    GreaterGreaterGreater,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    StarStar,
    Equal,
    PlusEqual,
    MinusEqual,
    StarEqual,
    SlashEqual,
    PercentEqual,
    StarStarEqual,
    AmpersandEqual,
    PipeEqual,
    CaretEqual,
    AmpersandAmpersandEqual,
    PipePipeEqual,
    QuestionQuestionEqual,
    LessLessEqual,
    GreaterGreaterEqual,
    GreaterGreaterGreaterEqual,
  ];
  let mut table = [0; 256];
  let mut i = 0;
  while i < kinds.len() {
    table[kinds[i] as usize] = continuation_limit(kinds[i]);
    i += 1;
  }
  table
};

/// 单独的名称之后能否延续表达式：[`CONTINUES_BELOW`] 加上 LeftHandSideExpression 的各种后缀与后缀
/// `++`、`--`，这些在任何下限都能延续。同样只是快速否定，JavaScript 中的 `!`、`<` 由
/// [`Parser::name_expression_rest`] 判断。
static CONTINUES_NAME_BELOW: [u8; 256] = {
  use TokenKind::*;
  // 与 [`Parser::left_hand_side_rest`]、[`Parser::postfix_update`] 匹配的 token 一致
  let suffixes = [
    Dot,
    LBracket,
    LParen,
    NoSubstitutionTemplate,
    TemplateHead,
    QuestionDot,
    Less,
    LessLess,
    Bang,
    PlusPlus,
    MinusMinus,
  ];
  let mut table = CONTINUES_BELOW;
  let mut i = 0;
  while i < suffixes.len() {
    table[suffixes[i] as usize] = u8::MAX;
    i += 1;
  }
  table
};

/// [`continues_below`] 的规则。
const fn continuation_limit(kind: TokenKind) -> u8 {
  match kind {
    TokenKind::Comma => 1,
    TokenKind::Question | TokenKind::Arrow => ASSIGNMENT_BINDING_POWER + 1,
    // 可能重新扫描为 `>>`、`>>>`，它们的优先级比 `>` 高；也可能是 `>>=`，交给后面判断。
    TokenKind::Greater => continuation_limit(TokenKind::GreaterGreater),
    // TypeScript 的 `as`、`satisfies` 与关系运算符同级。JavaScript 中运算符位置的名称总是错误，
    // 进入运算链后再报。
    TokenKind::Ident => RELATIONAL_BINDING_POWER + 1,
    _ => match infix_binding_power(kind) {
      Some((_, left_bp, _)) => left_bp + 1,
      None if assignment_operator(kind).is_some() => ASSIGNMENT_BINDING_POWER + 1,
      None => 0,
    },
  }
}

mod arrow;
mod decorator;
mod literal;
mod template;

/// 一次表达式解析从调用方得到的位置信息，随调用传递，不进入 [`Context`]：它只描述这一次
/// 调用的结果放在哪里，不向括号、实参等内层位置传播。
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::parser) struct ExpressionFlags(u8);

impl ExpressionFlags {
  const NONE: Self = Self(0);
  /// 本次调用的结果直接作 tsc 中 BinaryExpression 的操作数：赋值的右侧和逗号表达式第一项
  /// 之后的各项。只由 [`Parser::nullish_parent_unchecked`] 读取。
  const BINARY_PARENT: Self = Self(1);
  /// 表达式之后可以合法地紧跟 `:`：条件表达式的 `?` 分支和 `case` 的测试表达式。沿表达式的
  /// 右边缘（赋值右侧、条件的 `:` 分支、逗号后的项、箭头的表达式体）向下传递。只在
  /// TypeScript 中区分 `(a): T => a` 的返回类型注解，见 `Parser::ambiguous_arrow`。
  const COLON_FOLLOWS: Self = Self(1 << 1);
  /// 结果可能还会被改写为解构模式：数组元素、属性值、箭头函数 cover 中的项和 for-in/of 的
  /// 左侧。只有这些位置允许表达式结束时留下 cover 早期错误的记录（见 `parser::pattern`），
  /// 由调用方在确定结果的用途后处理。不向子表达式传递。
  const MAY_BE_PATTERN: Self = Self(1 << 2);
  /// TypeScript：带返回类型的箭头函数之后必须紧跟 `:`，否则其中的 `:` 结束条件表达式的 `?` 分支。
  /// 只与 `COLON_FOLLOWS` 同时出现，同样沿右边缘传递；对应 parser.go 的
  /// `allowReturnTypeInArrowFunction = false`。
  const ARROW_NEEDS_COLON: Self = Self(1 << 3);
  /// TypeScript：箭头函数 cover 中的项，可以是可选参数 `a?`。不向子表达式传递。
  const PARAMETER: Self = Self(1 << 4);

  #[inline]
  const fn contains(self, flag: Self) -> bool {
    self.0 & flag.0 != 0
  }

  #[inline]
  const fn with(self, flag: Self) -> Self {
    Self(self.0 | flag.0)
  }

  #[inline]
  const fn without(self, flag: Self) -> Self {
    Self(self.0 & !flag.0)
  }

  /// 传给右边缘子表达式的部分：只保留 `COLON_FOLLOWS` 与 `ARROW_NEEDS_COLON`。
  #[inline]
  const fn right_edge(self) -> Self {
    Self(self.0 & (Self::COLON_FOLLOWS.0 | Self::ARROW_NEEDS_COLON.0))
  }
}

/// ES2026 §8.6.4 AssignmentTargetType 在当前子集中的取值。
pub(in crate::parser) enum AssignmentTargetType {
  Simple,
  /// 非严格代码中的调用（ES2026 §8.6.4 的 Normative Optional 规则，见 Annex B.3.9）：
  /// 更新表达式、`=` 和复合赋值接受，求值时抛 ReferenceError；逻辑赋值不接受。
  WebCompat,
  /// 严格代码中的 `eval`、`arguments`；字段是剥去括号后的标识符。
  RestrictedIdentifier(NodeId),
  Invalid,
}

impl<const CHECK: bool, const TOKENS: bool> Parser<'_, '_, CHECK, TOKENS> {
  /// ES2026 §13.16 Expression，包括逗号表达式。
  pub(super) fn expression(&mut self) -> Result<NodeId, Failed> {
    self.expression_bp(0, ExpressionFlags::NONE)
  }

  /// 之后紧跟 `:` 的 Expression，用于 `case Expression :`。
  pub(super) fn expression_before_colon(&mut self) -> Result<NodeId, Failed> {
    self.expression_bp(0, ExpressionFlags::COLON_FOLLOWS)
  }

  /// for-in/of 头部的 Expression：可能是 LeftHandSideExpression，数组、对象字面量会被改写为
  /// 解构模式，所以允许留下 cover 早期错误的记录，由调用方处理。
  pub(super) fn expression_or_pattern(&mut self) -> Result<NodeId, Failed> {
    self.expression_bp(0, ExpressionFlags::MAY_BE_PATTERN)
  }

  /// ES2026 §13.15 AssignmentExpression，用于 `Initializer : = AssignmentExpression`、实参和
  /// 条件表达式的两个分支。
  ///
  /// 下限排除逗号运算符，初始值因此不会吞掉下一个声明项。
  pub(super) fn assignment_expression(&mut self) -> Result<NodeId, Failed> {
    self.expression_bp(ASSIGNMENT_BINDING_POWER, ExpressionFlags::NONE)
  }

  /// 按下限 `min_bp` 解析一个表达式，计一层嵌套深度。
  ///
  /// 单独一个名称（`f(a, b)`、`a = b;`）是最常见的表达式，在这里直接解析完，不经过
  /// [`Self::compound_expression`]：后者连同 [`Self::left_hand_side`] 有两层较大的栈帧。结果相同，因为不含
  /// 转义、也不是上下文关键字的名称只能是 IdentifierReference，不开始 `async` 函数或箭头函数。
  fn expression_bp(&mut self, min_bp: u8, flags: ExpressionFlags) -> Result<NodeId, Failed> {
    let token = &self.state.current_token;
    if token.kind != TokenKind::Ident
      || token.contextual != Contextual::None
      || self.state.depth == self.options.max_nesting_depth
    {
      return self.compound_expression(min_bp, flags);
    }
    let name = self.identifier(NameRole::Reference)?;
    if min_bp < CONTINUES_NAME_BELOW[usize::from(self.state.current_token.kind as u8)]
      || self.state.cover_error.is_some()
    {
      return self.name_expression_rest(name, min_bp, flags);
    }
    Ok(name)
  }

  /// [`Self::expression_bp`] 中以名称 `name` 开头、之后还有后缀或运算符的表达式。
  #[inline(never)]
  fn name_expression_rest(
    &mut self,
    name: NodeId,
    min_bp: u8,
    flags: ExpressionFlags,
  ) -> Result<NodeId, Failed> {
    self.nested_expression(flags, |parser| {
      let left = parser.postfix(name)?;
      parser.operators_after(left, min_bp, flags)
    })
  }

  /// [`Self::expression_bp`] 的一般情形。
  #[inline(never)]
  fn compound_expression(&mut self, min_bp: u8, flags: ExpressionFlags) -> Result<NodeId, Failed> {
    self.nested_expression(flags, |parser| parser.binary_expression(min_bp, flags))
  }

  /// 在多一层嵌套的深度下用 `parse` 解析表达式，再处理 cover 早期错误的记录。
  #[cfg_attr(not(debug_assertions), inline(always))]
  fn nested_expression(
    &mut self,
    flags: ExpressionFlags,
    parse: impl FnOnce(&mut Self) -> Result<NodeId, Failed>,
  ) -> Result<NodeId, Failed> {
    self.with_nesting_depth(|parser| {
      let result = parse(parser);
      // 字面量中只在它不成为模式时成立的早期错误（`parser::pattern` 的 CoverError）：表达式在
      // 不能成为模式的位置结束，记录就确定成立。没有字面量时只多一次比较，结果原样返回。
      if parser.state.cover_error.is_some() && !flags.contains(ExpressionFlags::MAY_BE_PATTERN) {
        return parser.cover_error_at_exit(result);
      }
      result
    })
  }

  /// 在多一层嵌套的深度下运行 `parse`。表达式、嵌套语句（块、`if`、循环）与函数边界（见
  /// [`Self::function_context`]）共用这一个计数器，上限是
  /// [`ParseOptions::max_nesting_depth`](crate::ParseOptions::max_nesting_depth)。
  #[cfg_attr(not(debug_assertions), inline(always))]
  pub(super) fn with_nesting_depth<T>(
    &mut self,
    parse: impl FnOnce(&mut Self) -> Result<T, Failed>,
  ) -> Result<T, Failed> {
    let limit = self.options.max_nesting_depth;
    if self.state.depth == limit {
      return Err(self.error(ParseErrorKind::NestingTooDeep { limit }));
    }
    self.state.depth += 1;
    let result = parse(self);
    self.state.depth -= 1;
    result
  }

  /// 在 `[+In]` 上下文中运行 `parse`，结束后恢复外层的 [`Context::DISALLOW_IN`]。
  ///
  /// 只有 `for` 头部会设置这一位；其余位置原本就是 `[+In]`，这里只多一个字节的读写。
  #[inline]
  pub(super) fn with_in_allowed<T>(
    &mut self,
    parse: impl FnOnce(&mut Self) -> Result<T, Failed>,
  ) -> Result<T, Failed> {
    self.with_context(self.state.context.without(Context::DISALLOW_IN), parse)
  }

  fn binary_expression(&mut self, min_bp: u8, flags: ExpressionFlags) -> Result<NodeId, Failed> {
    // 箭头函数只能出现在 AssignmentExpression 层，见 `arrow` 模块。`prefix` 只有这一个调用点，
    // cover 以外的操作数都从这里进入，热路径的调用层数与没有 cover grammar 时相同。
    let left = 'operand: {
      if min_bp <= ASSIGNMENT_BINDING_POWER {
        match self.cover_operand(flags)? {
          Operand::Complete(expression) => return self.after_arrow(expression, min_bp, flags),
          Operand::Expression(expression) => break 'operand expression,
          Operand::NotCover => {}
        }
      }
      self.prefix(min_bp)?
    };
    self.operators_after(left, min_bp, flags)
  }

  /// 操作数 `left` 之后的运算符，多数时候没有。
  #[cfg_attr(not(debug_assertions), inline(always))]
  fn operators_after(
    &mut self,
    left: NodeId,
    min_bp: u8,
    flags: ExpressionFlags,
  ) -> Result<NodeId, Failed> {
    if min_bp >= continues_below(self.state.current_token.kind) {
      return Ok(left);
    }
    self.binary_expression_rest(left, min_bp, flags)
  }

  /// 操作数 `left` 之后的二元运算链，以及下限允许时的条件、赋值和逗号。
  ///
  /// 不内联：多数操作数之后就是 `)`、`,`、`;`，由 [`continues_below`] 判断后直接返回，不必为这里的
  /// 局部变量保存寄存器。
  #[inline(never)]
  fn binary_expression_rest(
    &mut self,
    mut left: NodeId,
    min_bp: u8,
    flags: ExpressionFlags,
  ) -> Result<NodeId, Failed> {
    loop {
      // 运算符位置的 `>` 与紧随的 `>`、`=` 合并（tsc parser.go `parseBinaryExpressionRest` 先调用
      // `reScanGreaterThanToken`）。合并结果也可能是 `>>=`、`>>>=`，由下面的赋值分支处理。
      // 已合并的 token 不再是 `Greater`，所以同一个 token 不会重复扫描。
      if self.state.current_token.kind == TokenKind::Greater {
        self.state.current_token = self.lexer.rescan_greater_than(self.state.current_token);
      }
      let kind = self.state.current_token.kind;
      // `[~In]` 中 `in` 不是运算符，二元运算链在它之前结束（见 `Context::DISALLOW_IN`）。
      let operator = match infix_binding_power(kind) {
        Some((BinaryOp::In, ..)) if self.state.context.contains(Context::DISALLOW_IN) => None,
        operator => operator,
      };
      let Some((operator, left_bp, right_bp)) = operator else {
        // 二元运算链到此结束。条件、赋值和逗号的优先级都低于全部二元运算符，
        // 只在这个分支里判断，不增加二元运算链的开销。
        //
        // `x => …`：只有还没接上任何运算符或后缀时，`left` 才是标识符。不在赋值层时
        // （`-x => x`、`1 + x => x`）`=>` 留给调用方报错。
        if kind == TokenKind::Arrow
          && min_bp <= ASSIGNMENT_BINDING_POWER
          && matches!(self.ast.data(left), NodeData::Identifier { .. })
        {
          let arrow = self.simple_arrow_function(left, flags)?;
          return self.after_arrow(arrow, min_bp, flags);
        }
        // TypeScript 的 `as`、`satisfies`：parser.go 的 `parseBinaryExpressionRest` 在运算符位置、
        // 同一行遇到这两个上下文关键字时生成类型断言，优先级同关系运算符。`async as => as` 已在
        // 赋值层的第一个操作数处解析为箭头函数，不会到达这里。
        if kind == TokenKind::Ident
          && self.is_ts()
          && !self.state.current_token.line_break_before
          && (self.at_contextual(Contextual::As) || self.at_contextual(Contextual::Satisfies))
        {
          if RELATIONAL_BINDING_POWER < min_bp {
            break;
          }
          let (assertion, stop) = self.type_assertion(left)?;
          left = assertion;
          if stop {
            break;
          }
          continue;
        }
        if min_bp > ASSIGNMENT_BINDING_POWER {
          break;
        }
        return self.low_precedence_rest(left, min_bp, flags);
      };
      if left_bp < min_bp {
        break;
      }

      // 只检查直接左节点：括号包装的一元表达式是合法的。
      if operator == BinaryOp::Exponentiate
        && matches!(
          self.ast.data(left),
          NodeData::UnaryExpression { .. }
            | NodeData::AwaitExpression { .. }
            | NodeData::TypeAssertion { .. }
        )
      {
        self.report_here(ParseErrorKind::UnaryBeforeExponentiation)?;
      }

      self.advance()?;
      let right = self.expression_bp(right_bp, ExpressionFlags::NONE)?;
      if matches!(operator, BinaryOp::NullishCoalesce | BinaryOp::LogicalOr) {
        let binary_parent = flags.contains(ExpressionFlags::BINARY_PARENT);
        self.check_nullish_mixing(operator, left, right, min_bp, binary_parent)?;
      }
      left = self.finish(
        self.ast.span(left).start,
        NodeData::BinaryExpression {
          operator,
          left,
          right,
        },
      );
      if min_bp >= continues_below(self.state.current_token.kind) {
        break;
      }
    }

    Ok(left)
  }

  /// TypeScript 的类型断言 `left as T`、`left satisfies T`（TypeScript main
  /// `tsc/internal/parser/parser.go` `parseBinaryExpressionRest`）。当前 token 是同一行的 `as` 或
  /// `satisfies`，调用方已按关系运算符的优先级确认可以接上。
  ///
  /// 返回断言节点，以及运算链是否就此结束：去掉断言后，下一个运算符若比本层最后一个二元运算符
  /// 结合得更紧，tsc 不再接着解析（microsoft/TypeScript#63527），`a + b as T * c` 因此在 `*` 处报错，
  /// `a as T * c` 仍是 `(a as T) * c`。断言链最底层的操作数是一元运算或 `await` 时，其后的 `**`
  /// 同样是语法错误（`reportInvalidExponentiationLeftOperand`）。
  #[inline(never)]
  fn type_assertion(&mut self, left: NodeId) -> Result<(NodeId, bool), Failed> {
    let satisfies = self.at_contextual(Contextual::Satisfies);
    self.advance()?;
    let ty = self.ts_type()?;
    let start = self.ast.span(left).start;
    let assertion = self.finish(
      start,
      if satisfies {
        NodeData::SatisfiesExpression {
          expression: left,
          ty,
        }
      } else {
        NodeData::AsExpression {
          expression: left,
          ty,
        }
      },
    );
    if self.state.current_token.kind == TokenKind::Greater {
      self.state.current_token = self.lexer.rescan_greater_than(self.state.current_token);
    }
    let Some((next, next_bp, _)) = infix_binding_power(self.state.current_token.kind) else {
      return Ok((assertion, false));
    };
    // 本层最后一个操作数：剥去之前连续的断言。它不是本层的二元运算时，tsc 视为最高优先级。
    let mut base = left;
    while let NodeData::AsExpression { expression, .. }
    | NodeData::SatisfiesExpression { expression, .. } = self.ast.data(base)
    {
      base = expression;
    }
    let stop = match self.ast.data(base) {
      NodeData::BinaryExpression { operator, .. } => {
        let last_bp = binary_left_binding_power(operator);
        next_bp > last_bp || (next == BinaryOp::Exponentiate && next_bp == last_bp)
      }
      NodeData::UnaryExpression { .. }
      | NodeData::AwaitExpression { .. }
      | NodeData::TypeAssertion { .. }
        if next == BinaryOp::Exponentiate =>
      {
        self.report_here(ParseErrorKind::UnaryBeforeExponentiation)?;
        false
      }
      _ => false,
    };
    Ok((assertion, stop))
  }

  /// 二元运算链 `left` 之后的条件、赋值（下限不超过赋值层时）和逗号（下限为 0 时）。
  ///
  /// 赋值和条件的右侧按 AssignmentExpression 解析，会吞掉其后的条件和赋值，因此两者至多
  /// 出现一个；之后只可能再接逗号。
  fn low_precedence_rest(
    &mut self,
    left: NodeId,
    min_bp: u8,
    flags: ExpressionFlags,
  ) -> Result<NodeId, Failed> {
    let kind = self.state.current_token.kind;
    let mut expression = if let Some(operator) = assignment_operator(kind) {
      self.assignment(operator, left, flags)?
    } else if kind == TokenKind::Question {
      self.conditional(left, flags)?
    } else {
      left
    };
    if min_bp == 0 && self.state.current_token.kind == TokenKind::Comma {
      expression = self.sequence(expression, flags)?;
    }
    Ok(expression)
  }

  /// `left operator AssignmentExpression`（ES2026 §13.15），右结合。
  ///
  /// 当前 token 是赋值运算符。`=` 左侧的数组、对象字面量改写为解构赋值模式（§13.15.1：
  /// 必须覆盖 AssignmentPattern），其中的 cover 早期错误随之清除。左侧须是 LeftHandSideExpression：`a + b = c`、`++a = 1`、
  /// `a++ = 1` 在两种模式下都是语法错误（tsc 的 `parseAssignmentExpressionOrHigher` 只在
  /// `isLeftHandSideExpression` 时接赋值，否则报 TS1005）。
  fn assignment(
    &mut self,
    operator: AssignmentOp,
    left: NodeId,
    flags: ExpressionFlags,
  ) -> Result<NodeId, Failed> {
    if operator == AssignmentOp::Assign
      && matches!(
        self.ast.data(left),
        NodeData::ArrayExpression { .. } | NodeData::ObjectExpression { .. }
      )
    {
      self.rewrite_assignment_pattern(left)?;
      self.resolve_cover_errors(self.ast.span(left).start);
    } else {
      self.validate_assignment_target(operator, left)?;
    }
    self.advance()?;
    let right_flags = flags.right_edge().with(ExpressionFlags::BINARY_PARENT);
    let right = self.expression_bp(ASSIGNMENT_BINDING_POWER, right_flags)?;
    Ok(self.finish(
      self.ast.span(left).start,
      NodeData::AssignmentExpression {
        operator,
        left,
        right,
      },
    ))
  }

  /// `test ? AssignmentExpression : AssignmentExpression`（ES2026 §13.14）。当前 token 是 `?`。
  ///
  /// `?` 分支之后紧跟 `:`，所以带 `COLON_FOLLOWS` 解析；`:` 分支沿用调用方的标志。
  fn conditional(&mut self, test: NodeId, flags: ExpressionFlags) -> Result<NodeId, Failed> {
    self.expect(TokenKind::Question)?;
    // TypeScript main `parser.go` 的 `nextIsParenthesizedArrowFunctionExpression`：`(a?:`、`(a?,`、
    // `(a?=`、`(a?)` 一定是带可选参数的箭头函数；`parseParameterEx` 也接受可选的绑定模式。
    if flags.contains(ExpressionFlags::PARAMETER)
      && matches!(
        self.state.current_token.kind,
        TokenKind::Colon | TokenKind::Comma | TokenKind::Equal | TokenKind::RParen
      )
      && !matches!(self.ast.data(test), NodeData::ThisExpression)
      && self.may_be_annotated_parameter(test)
    {
      return self.annotated_cover_parameter(test, BindingFlags::OPTIONAL);
    }
    // ConditionalExpression 的 `?` 分支是 AssignmentExpression[+In]，`:` 分支沿用外层参数。
    let consequent = self.with_in_allowed(|parser| {
      parser.expression_bp(
        ASSIGNMENT_BINDING_POWER,
        ExpressionFlags::COLON_FOLLOWS.with(ExpressionFlags::ARROW_NEEDS_COLON),
      )
    })?;
    let colon = self.expect_after_expression(TokenKind::Colon)?;
    let uncertain = self.state.ambiguous_return_colon == colon.start;
    let reported = self.reported();
    let mut alternate = self.expression_bp(ASSIGNMENT_BINDING_POWER, flags.right_edge());
    if uncertain {
      alternate = self.check_uncertain_return_type(colon, alternate, reported);
    }
    let alternate = alternate?;
    Ok(self.finish(
      self.ast.span(test).start,
      NodeData::ConditionalExpression {
        test,
        consequent,
        alternate,
      },
    ))
  }

  /// `?` 分支末尾的 `( … )` 之后、位于 `colon` 的 `:` 没能确定是否开始返回类型（见
  /// `Parser::ambiguous_arrow`），已按结束 `?` 分支解析，`alternate` 是之后的 `:` 分支。
  ///
  /// `(a): T => b : c` 若被误当作 `(a)`，`:` 分支会把 `T` 当作表达式：或者报语法错误，或者停在
  /// `=>` 或同一行的名称（`keyof T`），或者得到箭头函数 `T => b` 并停在下一个 `:`。判定不了只因为返回类型
  /// 或函数体超出实现上限，遇到这些情形时就报这个上限。
  ///
  /// `reported` 是解析 `:` 分支之前 [`Self::reported`] 的值：带恢复时，分支中的语法错误可能已经记下。
  #[cold]
  fn check_uncertain_return_type(
    &self,
    colon: Span,
    alternate: Result<NodeId, Failed>,
    reported: usize,
  ) -> Result<NodeId, Failed> {
    let mistaken = match &alternate {
      Ok(_) if self.reported() != reported => true,
      Ok(id) => match self.state.current_token.kind {
        TokenKind::Arrow => true,
        TokenKind::Ident => !self.state.current_token.line_break_before,
        TokenKind::Colon => matches!(self.ast.data(*id), NodeData::ArrowFunctionExpression { .. }),
        _ => false,
      },
      Err(failed) => self.failure.is_syntax_error(failed),
    };
    if mistaken {
      return Err(self.fail(ParseError {
        offset: colon.start,
        kind: ParseErrorKind::NestingTooDeep {
          limit: self.options.max_nesting_depth,
        },
      }));
    }
    alternate
  }

  /// `first , AssignmentExpression , …`（ES2026 §13.16）。当前 token 是 `,`。
  ///
  /// 各项收集到 `scratch.list`，在同一层循环里接上：长逗号链不累计嵌套层数，也不形成深树。
  /// 括号内的逗号链由 `arrow` 模块的 `cover_items` 收集，不经过这里。
  fn sequence(&mut self, first: NodeId, flags: ExpressionFlags) -> Result<NodeId, Failed> {
    let top = self.scratch.list.len();
    self.scratch.list.push(first);
    let item_flags = flags.right_edge().with(ExpressionFlags::BINARY_PARENT);
    while self.state.current_token.kind == TokenKind::Comma {
      self.advance()?;
      let item = self.expression_bp(ASSIGNMENT_BINDING_POWER, item_flags)?;
      self.scratch.list.push(item);
    }
    let start = self.ast.span(first).start;
    let expressions = self.flush_list(top);
    Ok(self.finish(start, NodeData::SequenceExpression { expressions }))
  }

  /// 拒绝未加括号的 `??` 与 `||`、`&&` 混用，只在解析完 `??` 或 `||` 的右操作数之后调用。
  ///
  /// ES2026 §13.13：CoalesceExpression 和 LogicalORExpression 不能互为未加括号的操作数，
  /// `??` 的操作数也不能是 `&&`。
  ///
  /// TypeScript main `tsc/internal/checker/checker.go` 的 `checkNullishCoalesceOperands`
  /// （TS5076，核对时 `main` 为 `e0fce98e`）比 ES2026 宽松：`??` 的父节点是二元表达式时，
  /// 只在父运算符为 `||` 时报错；左操作数是二元表达式时不检查右操作数。
  fn check_nullish_mixing(
    &self,
    operator: BinaryOp,
    left: NodeId,
    right: NodeId,
    min_bp: u8,
    binary_parent: bool,
  ) -> Result<(), Failed> {
    use BinaryOp::{LogicalAnd, LogicalOr, NullishCoalesce};
    let binary = |id: NodeId| match self.ast.data(id) {
      NodeData::BinaryExpression { operator, .. } => Some(operator),
      _ => None,
    };
    let left_operator = binary(left);
    let conflict = if operator == LogicalOr {
      (left_operator == Some(NullishCoalesce)).then_some(left)
    } else if self.is_ts() && self.nullish_parent_unchecked(min_bp, binary_parent) {
      None
    } else if matches!(left_operator, Some(LogicalOr | LogicalAnd)) {
      Some(left)
    } else if binary(right) == Some(LogicalAnd) && (!self.is_ts() || left_operator.is_none()) {
      Some(right)
    } else {
      None
    };
    match conflict {
      Some(id) => self.report_at(id, ParseErrorKind::MixedNullishCoalescing),
      None => Ok(()),
    }
  }

  /// 刚解析完的 `??` 在 tsc 中是否以其他二元表达式为父节点，或随后必然报其他语法错误、不必在此
  /// 检查。父运算符为 `||` 时返回 `true`，由 `||` 自己检查左操作数。
  ///
  /// tsc 把赋值和逗号也表示为二元表达式：`x = a && b ?? c` 和 `a && b ?? c, d` 不报 TS5076，
  /// `var x = a && b ?? c` 和 `x = (a && b ?? c)` 报。`??` 的优先级低于其余二元运算符，只能
  /// 在下限不超过赋值层的调用里形成，成为该调用结果的根，或被其后的 `?`、`||`、`??`、`,`
  /// 包住：`?` 使父节点成为条件表达式，必须检查；其余情况由 `binary_parent` 和当前 token 判断。
  ///
  /// 比 `??` 结合更紧的运算符只在 TypeScript 断言之后的提前结束时出现（见 [`Self::type_assertion`]）：
  /// `a && b ?? c + d as T * e` 中 `??` 的父节点是 `*`，同样不检查。`[~In]` 中的 `in` 不是运算符。
  fn nullish_parent_unchecked(&self, min_bp: u8, binary_parent: bool) -> bool {
    match self.state.current_token.kind {
      TokenKind::PipePipe | TokenKind::QuestionQuestion => true,
      TokenKind::In => binary_parent,
      kind if infix_binding_power(kind).is_some() => true,
      TokenKind::Question => false,
      TokenKind::Comma => binary_parent || min_bp < ASSIGNMENT_BINDING_POWER,
      // `a && b ?? c = d` 的左侧不是 LeftHandSideExpression，随后会报语法错误。
      kind if assignment_operator(kind).is_some() => true,
      _ => binary_parent,
    }
  }

  /// 前缀运算与操作数。`min_bp` 是所在二元运算链的下限，只用于判断私有名称能否开始
  /// `#x in o`。
  ///
  /// 只有一个调用点，不强制时编译器也不内联，解析全部场景 Ir 多 1.6%。
  #[cfg_attr(not(debug_assertions), inline(always))]
  fn prefix(&mut self, min_bp: u8) -> Result<NodeId, Failed> {
    match self.state.current_token.kind {
      TokenKind::Plus => self.unary(UnaryOp::Plus),
      TokenKind::Minus => self.unary(UnaryOp::Minus),
      TokenKind::Bang => self.unary(UnaryOp::LogicalNot),
      TokenKind::Tilde => self.unary(UnaryOp::BitwiseNot),
      TokenKind::Typeof => self.unary(UnaryOp::Typeof),
      TokenKind::Void => self.unary(UnaryOp::Void),
      TokenKind::Delete => self.unary(UnaryOp::Delete),
      TokenKind::PlusPlus => self.prefix_update(UpdateOp::PrefixIncrement),
      TokenKind::MinusMinus => self.prefix_update(UpdateOp::PrefixDecrement),
      TokenKind::Await if self.state.context.contains(Context::AWAIT) => self.await_expression(),
      TokenKind::Await => self.await_outside_await_context(),
      TokenKind::PrivateName => self.private_name_in(min_bp),
      TokenKind::Less if self.is_jsx() => self.jsx_element_expression(),
      TokenKind::Less if self.is_ts() => self.angle_type_assertion(),
      _ => {
        let argument = self.left_hand_side()?;
        self.postfix_update(argument)
      }
    }
  }

  /// `[+In] PrivateIdentifier in ShiftExpression`（ES2026 §13.10 RelationalExpression）：私有名称只能
  /// 直接作关系运算 `in` 的左项，不能加括号，也不能作更高优先级运算的操作数（`1 + #x in o`）。
  /// 返回 PrivateIdentifier 节点，`in` 由调用方的二元运算链接上。tsc 的 `parseBinaryExpressionOrHigher`
  /// 同样只在 `#x` 之后紧跟 `in` 时接受。
  #[cold]
  fn private_name_in(&mut self, min_bp: u8) -> Result<NodeId, Failed> {
    if min_bp > RELATIONAL_BINDING_POWER
      || self.state.context.contains(Context::DISALLOW_IN)
      || self.peek_token()?.kind != TokenKind::In
    {
      self.report_here(ParseErrorKind::UnexpectedPrivateName)?;
      let name = self.private_identifier()?;
      return self.postfix(name);
    }
    let name = self.private_identifier()?;
    self.reference_private(name, PrivateUse::In)?;
    Ok(name)
  }

  /// 基本表达式 `primary` 之后的成员、调用和后缀 `++`、`--`：cover 没有成为箭头函数时，
  /// 括号表达式和 `async (…)` 调用从这里接着解析。
  fn postfix(&mut self, primary: NodeId) -> Result<NodeId, Failed> {
    let argument = self.left_hand_side_rest(primary)?;
    self.postfix_update(argument)
  }

  /// LeftHandSideExpression `argument` 之后同一行的后缀 `++`、`--`。
  #[cfg_attr(not(debug_assertions), inline(always))]
  fn postfix_update(&mut self, argument: NodeId) -> Result<NodeId, Failed> {
    let token = self.state.current_token;
    let operator = match token.kind {
      TokenKind::PlusPlus => UpdateOp::PostfixIncrement,
      TokenKind::MinusMinus => UpdateOp::PostfixDecrement,
      _ => return Ok(argument),
    };
    if token.line_break_before {
      return Ok(argument);
    }
    let update = self.update_expression(operator, token.span, argument)?;
    self.advance()?;
    Ok(update)
  }

  fn unary(&mut self, operator: UnaryOp) -> Result<NodeId, Failed> {
    let start = self.state.current_token.span.start;
    self.advance()?;
    let argument = self.expression_bp(PREFIX_BINDING_POWER, ExpressionFlags::NONE)?;
    if operator == UnaryOp::Delete && self.strict() {
      self.validate_delete_operand(argument)?;
    }
    Ok(self.finish(start, NodeData::UnaryExpression { operator, argument }))
  }

  /// TypeScript 的尖括号类型断言 `< Type > UnaryExpression`（parser.go `parseSimpleUnaryExpression`、
  /// `parseTypeAssertion`），与一元运算同级。泛型箭头函数 `<T>(x) => x` 已由赋值层的
  /// [`Self::cover_operand`] 试探；`++<T>x`、`new <T>x` 中的 `<` 不经过这里，是语法错误（tsc 的
  /// `parsePrimaryExpression` 不接受 `<`）。JavaScript 中 `<` 不能开始表达式；JSX 还没有语言选项。
  #[inline(never)]
  fn angle_type_assertion(&mut self) -> Result<NodeId, Failed> {
    let start = self.state.current_token.span.start;
    self.advance()?;
    let ty = self.ts_type()?;
    self.expect(TokenKind::Greater)?;
    let expression = self.expression_bp(PREFIX_BINDING_POWER, ExpressionFlags::NONE)?;
    Ok(self.finish(start, NodeData::TypeAssertion { ty, expression }))
  }

  /// `await UnaryExpression`（ES2026 §15.8 AwaitExpression，§13.5 UnaryExpression 的一种），
  /// 只在 `[+Await]` 中调用：async 函数与 async 箭头函数的参数和函数体，以及 Module 顶层
  /// （§16.2.1）。参数中的 AwaitExpression 由 [`Self::record_await`] 的记录报错。
  fn await_expression(&mut self) -> Result<NodeId, Failed> {
    if self.state.context.contains(Context::STATIC_BLOCK)
      && let Some(name) = self.await_in_static_block()?
    {
      return Ok(name);
    }
    let start = self.state.current_token.span.start;
    self.record_await(start);
    self.advance()?;
    let argument = self.expression_bp(PREFIX_BINDING_POWER, ExpressionFlags::NONE)?;
    Ok(self.finish(start, NodeData::AwaitExpression { argument }))
  }

  /// static 块中的 `await`，无论作运算符还是名称都不允许（ES2026 §15.7.1、§13.1.1）。报告后若没有
  /// 操作数，按名称解析并返回；否则返回 `None`，按 AwaitExpression 解析。
  #[cold]
  fn await_in_static_block(&mut self) -> Result<Option<NodeId>, Failed> {
    self.report_here(ParseErrorKind::AwaitInStaticBlock)?;
    if self.starts_expression(self.peek_token()?.kind) {
      return Ok(None);
    }
    let argument = self.left_hand_side()?;
    self.postfix_update(argument).map(Some)
  }

  /// `[~Await]` 中的 `await`：TypeScript 按前瞻可能是 AwaitExpression（见
  /// [`Self::at_ts_await_expression`]），否则与 JavaScript 一样是标识符。不内联，保持 [`Self::prefix`]
  /// 的分支与改动前相同。
  #[inline(never)]
  fn await_outside_await_context(&mut self) -> Result<NodeId, Failed> {
    if self.at_ts_await_expression()? {
      return self.ts_await_expression();
    }
    let argument = self.left_hand_side()?;
    let operand = self.postfix_update(argument)?;
    // parser.go `isUpdateExpression` 不看上下文，以 `await` 开头的总按一元表达式解析，所以作名称的
    // `await(1) ** 2` 也由 `reportInvalidExponentiationLeftOperand` 报 TS17006。
    if self.is_ts() && self.state.current_token.kind == TokenKind::StarStar {
      self.report_here(ParseErrorKind::UnaryBeforeExponentiation)?;
    }
    Ok(operand)
  }

  /// TypeScript `[~Await]` 中的 AwaitExpression：函数中报 TS1308，顶层的由 [`Self::script_await`]
  /// 记下、在文件结束时按是否为模块判定（TS1375）。
  ///
  /// 字段初始值总在 `[~Await]` 中（见 `Parser::class_field_initializer`）。grammarchecks.go
  /// `checkGrammarAwaitOrAwaitUsing` 的容器若是外层 static 块，报 TS18037；否则
  /// `ast.IsInTopLevelContext` 的 `getThisContainer` 停在字段声明，不是顶层，报 TS1308，与文件是否为
  /// 模块无关。
  #[cold]
  fn ts_await_expression(&mut self) -> Result<NodeId, Failed> {
    let context = self.state.context;
    if context.contains(Context::CLASS_FIELD) {
      self.report_here(if context.contains(Context::STATIC_BLOCK) {
        ParseErrorKind::AwaitInStaticBlock
      } else {
        ParseErrorKind::AwaitExpressionOutsideAsyncFunction
      })?;
    } else {
      self.script_await(
        ParseErrorKind::AwaitExpressionOutsideAsyncFunction,
        ParseErrorKind::AwaitExpressionAtScriptTopLevel,
      )?;
    }
    // 不调用 `await_expression`：它只有 `prefix` 一个调用方，才能内联进二元运算链（多一个调用方
    // 时不再内联，解析全部场景 Ir 多约 0.1%）。static 块在 `[+Await]` 中，不会到这里。
    let start = self.state.current_token.span.start;
    self.state.last_script_await_expression = start;
    self.record_await(start);
    self.advance()?;
    let argument = self.expression_bp(PREFIX_BINDING_POWER, ExpressionFlags::NONE)?;
    Ok(self.finish(start, NodeData::AwaitExpression { argument }))
  }

  /// YieldExpression（ES2026 §15.5），只在 `[+Yield]` 的赋值层调用，当前 token 是 `yield`：
  ///
  /// - `yield`、`yield AssignmentExpression`、`yield* AssignmentExpression`，`yield` 与操作数
  ///   或 `*` 之间不能换行；
  /// - 同一行的下一个 token 能开始表达式时就是操作数，否则没有操作数（如 `yield)`、`yield;`、
  ///   `yield ? a : b` 中的 `?`）。与 tsc `parser.go` 的 `parseYieldExpression` 相同；tsc 的
  ///   `isStartOfExpression` 还把二元运算符算作开始，那些写法两边都是语法错误，只是报错位置
  ///   不同。
  ///
  /// 操作数沿用外层的 `[In]` 与调用方的 `COLON_FOLLOWS`：它位于表达式的右边缘。参数中的
  /// YieldExpression 由 [`Self::record_yield`] 的记录报错。
  pub(super) fn yield_expression(&mut self, flags: ExpressionFlags) -> Result<NodeId, Failed> {
    let start = self.state.current_token.span.start;
    self.record_yield(start);
    self.advance()?;
    let token = self.state.current_token;
    let (argument, delegate) = if token.line_break_before {
      (None, false)
    } else if token.kind == TokenKind::Star {
      self.advance()?;
      let argument = self.expression_bp(ASSIGNMENT_BINDING_POWER, flags.right_edge())?;
      (Some(argument), true)
    } else if self.starts_expression(token.kind) {
      let argument = self.expression_bp(ASSIGNMENT_BINDING_POWER, flags.right_edge())?;
      (Some(argument), false)
    } else {
      (None, false)
    };
    Ok(self.finish(start, NodeData::YieldExpression { argument, delegate }))
  }

  /// `kind` 能否开始表达式（ES2026 §13 各表达式的首个 token；tsc `parser.go` 的
  /// `isStartOfExpression` 去掉为容错而算入的二元运算符）。名称 token 中只有非保留字与能开始
  /// 表达式的关键字；TypeScript 中 `<` 还能开始类型断言与泛型箭头。
  fn starts_expression(&self, kind: TokenKind) -> bool {
    match kind {
      TokenKind::Ident
      | TokenKind::String
      | TokenKind::Number
      | TokenKind::BigInt
      | TokenKind::NoSubstitutionTemplate
      | TokenKind::TemplateHead
      | TokenKind::LParen
      | TokenKind::LBracket
      | TokenKind::LBrace
      | TokenKind::Plus
      | TokenKind::Minus
      | TokenKind::Bang
      | TokenKind::Tilde
      | TokenKind::PlusPlus
      | TokenKind::MinusMinus
      | TokenKind::Slash
      | TokenKind::SlashEqual
      | TokenKind::Await
      | TokenKind::Yield
      | TokenKind::Class
      | TokenKind::At
      | TokenKind::Delete
      | TokenKind::False
      | TokenKind::Function
      | TokenKind::Import
      | TokenKind::New
      | TokenKind::Null
      | TokenKind::Super
      | TokenKind::This
      | TokenKind::True
      | TokenKind::Typeof
      | TokenKind::Void => true,
      TokenKind::Less => self.is_ts() || self.is_jsx(),
      _ => false,
    }
  }

  /// 严格代码中 `delete` 的操作数不能是标识符引用，只在严格代码中调用。
  ///
  /// JavaScript：ES2026 §13.5.1.1 把括号内的标识符也算在内，`delete ((x))` 同样是早期错误。
  /// TypeScript main（核对时为 `e0fce98e`）`tsc/internal/binder/binder.go` 的
  /// `checkStrictModeDeleteExpression` 只检查 `expr.Expression.Kind == KindIdentifier`，不跳过
  /// 括号，且不论上下文都报 TS1102；因此 TS 模式拒绝 `delete x`、接受 `delete (x)`。
  fn validate_delete_operand(&self, argument: NodeId) -> Result<(), Failed> {
    let mut operand = argument;
    if !self.is_ts() {
      while let NodeData::ParenthesizedExpression { expression } = self.ast.data(operand) {
        operand = expression;
      }
    }
    // 可选链按最后一环判断：`delete a?.#x`、`delete a?.b.#x` 对应 OptionalChain 的
    // `?. PrivateIdentifier`、`OptionalChain . PrivateIdentifier`，`delete a?.#x.y` 不是。
    // TypeScript 的可选链不含私有名称（TS18030），无需区分。
    let mut target = self.ast.data(operand);
    if let NodeData::ChainExpression { expression } = target {
      target = self.ast.data(expression);
    }
    match target {
      NodeData::Identifier { .. } => self.report_at(operand, ParseErrorKind::DeleteOfIdentifier),
      // ES2026 §13.5.1.1：`delete o.#x` 同样是早期错误（括号内亦然）。tsc 的 TS18011 来自 checker，
      // TypeScript 接受。
      NodeData::StaticMemberExpression { property, .. }
        if !self.is_ts()
          && matches!(self.ast.data(property), NodeData::PrivateIdentifier { .. }) =>
      {
        self.report_at(operand, ParseErrorKind::DeletePrivateName)
      }
      _ => Ok(()),
    }
  }

  fn prefix_update(&mut self, operator: UpdateOp) -> Result<NodeId, Failed> {
    let operator_span = self.state.current_token.span;
    self.advance()?;
    let argument = match self.options.language {
      Language::JavaScript | Language::Jsx => {
        self.expression_bp(PREFIX_BINDING_POWER, ExpressionFlags::NONE)?
      }
      // TypeScript main `parser.go` 的 `parseUpdateExpression` 在这里只解析 LeftHandSideExpression。
      Language::TypeScript | Language::TypeScriptDeclaration | Language::Tsx => {
        self.with_nesting_depth(Self::left_hand_side)?
      }
    };
    self.update_expression(operator, operator_span, argument)
  }

  fn update_expression(
    &mut self,
    operator: UpdateOp,
    operator_span: Span,
    argument: NodeId,
  ) -> Result<NodeId, Failed> {
    self.validate_update_target(argument, operator_span.start as usize)?;
    let argument_span = self.ast.span(argument);
    let span = match operator {
      UpdateOp::PrefixIncrement | UpdateOp::PrefixDecrement => Span {
        start: operator_span.start,
        end: argument_span.end,
      },
      UpdateOp::PostfixIncrement | UpdateOp::PostfixDecrement => Span {
        start: argument_span.start,
        end: operator_span.end,
      },
    };
    Ok(
      self
        .ast
        .add_node(NodeData::UpdateExpression { operator, argument }, span),
    )
  }

  fn validate_update_target(&mut self, argument: NodeId, offset: usize) -> Result<(), Failed> {
    if self.is_ts() {
      // binder.go 的 checkStrictModeEvalOrArguments 只检查直接作操作数的标识符；
      // 调用、字面量等操作数的 TS2357 由 checker 的类型检查报告，不是语法诊断。作目标的
      // `object.#name` 记下，见 `Parser::record_private_write`。
      return if self.is_restricted_identifier(argument) {
        self.report_at(argument, ParseErrorKind::RestrictedUpdateIdentifier)
      } else {
        self.record_private_write(argument);
        Ok(())
      };
    }
    match self.assignment_target_type(argument) {
      // 更新表达式接受 web-compat，求值时抛 ReferenceError。
      // Test262 `2e58f87d` 的 test/language/expressions/assignmenttargettype/direct-callexpression-in-{prefix,postfix}-update.js
      // 带 onlyStrict；test/annexB/language/expressions/assignmenttargettype/callexpression-in-{prefix,postfix}-update.js
      // 要求非严格代码接受。
      AssignmentTargetType::Simple | AssignmentTargetType::WebCompat => Ok(()),
      AssignmentTargetType::RestrictedIdentifier(id) => {
        self.report_at(id, ParseErrorKind::RestrictedUpdateIdentifier)
      }
      AssignmentTargetType::Invalid => self.report(ParseError {
        offset: source_offset(offset),
        kind: ParseErrorKind::InvalidUpdateTarget,
      }),
    }
  }

  /// 赋值运算符左侧的检查（ES2026 §13.15.1）。错误位置是左侧的起点。
  ///
  /// - 两种模式：左侧不是 LeftHandSideExpression 时报 InvalidAssignmentTarget。TypeScript 的
  ///   `a as T = 1` 同样如此（parser.go `parseAssignmentExpressionOrHigher` 先判断
  ///   `isLeftHandSideExpression`），加括号的 `(a as T) = 1` 由 checker 校验。
  /// - JavaScript：AssignmentTargetType 须为 simple；`=` 和复合赋值另外接受 web-compat，
  ///   逻辑赋值不接受。Test262 `2e58f87d` 的
  ///   test/annexB/language/expressions/assignmenttargettype/callexpression{,-in-compound-assignment}.js
  ///   要求非严格代码接受 `f() = g()`、`f() += g()`；
  ///   test/language/expressions/assignmenttargettype/direct-callexpression{,-in-compound-assignment}.js
  ///   带 onlyStrict，direct-callexpression-in-logical-assignment.js 不限严格性，都要求拒绝。
  /// - TypeScript：binder.go 的 `checkStrictModeBinaryExpression` 只对直接作左侧的 `eval`、
  ///   `arguments` 报 TS1100；`1 = 2`、`f() = 1`、`(a + b) = 1` 的 TS2364 由 checker 的
  ///   `checkReferenceExpression` 报告，不是语法诊断。
  /// - TypeScript：目标是 `object.#name` 时记下，见 `Parser::record_private_write`。只在 TypeScript
  ///   分支里调用，JavaScript 的赋值不多付指令。
  #[inline]
  pub(super) fn validate_assignment_target(
    &mut self,
    operator: AssignmentOp,
    left: NodeId,
  ) -> Result<(), Failed> {
    if matches!(
      self.ast.data(left),
      NodeData::UnaryExpression { .. }
        | NodeData::UpdateExpression { .. }
        | NodeData::BinaryExpression { .. }
        | NodeData::AssignmentExpression { .. }
        | NodeData::ConditionalExpression { .. }
        | NodeData::SequenceExpression { .. }
        | NodeData::AwaitExpression { .. }
        | NodeData::AsExpression { .. }
        | NodeData::SatisfiesExpression { .. }
        | NodeData::TypeAssertion { .. }
    ) {
      return self.report_at(left, ParseErrorKind::InvalidAssignmentTarget);
    }
    if self.is_ts() {
      return if self.is_restricted_identifier(left) {
        self.report_at(left, ParseErrorKind::RestrictedAssignmentIdentifier)
      } else {
        self.record_private_write(left);
        Ok(())
      };
    }
    match self.assignment_target_type(left) {
      AssignmentTargetType::Simple => Ok(()),
      AssignmentTargetType::WebCompat if !operator.is_logical() => Ok(()),
      AssignmentTargetType::RestrictedIdentifier(id) => {
        self.report_at(id, ParseErrorKind::RestrictedAssignmentIdentifier)
      }
      AssignmentTargetType::WebCompat | AssignmentTargetType::Invalid => {
        self.report_at(left, ParseErrorKind::InvalidAssignmentTarget)
      }
    }
  }

  /// ES2026 §8.6.4 AssignmentTargetType，只用于 JavaScript 模式。括号保留内部表达式的取值。
  pub(in crate::parser) fn assignment_target_type(&self, id: NodeId) -> AssignmentTargetType {
    let mut target_id = id;
    let mut target = self.ast.data(id);
    while let NodeData::ParenthesizedExpression { expression } = target {
      target_id = expression;
      target = self.ast.data(expression);
    }
    match target {
      // 严格模式代码中 `eval`、`arguments` 不是 simple。
      NodeData::Identifier { .. } => {
        if self.strict() && self.is_restricted_identifier(target_id) {
          AssignmentTargetType::RestrictedIdentifier(target_id)
        } else {
          AssignmentTargetType::Simple
        }
      }
      NodeData::StaticMemberExpression { .. } | NodeData::ComputedMemberExpression { .. } => {
        AssignmentTargetType::Simple
      }
      // Normative Optional 规则（Annex B.3.9）：浏览器宿主中非严格代码的调用是 web-compat，
      // 严格代码中是 invalid。
      NodeData::CallExpression { .. } if !self.strict() => AssignmentTargetType::WebCompat,
      _ => AssignmentTargetType::Invalid,
    }
  }

  /// `id` 是否是名为 `eval` 或 `arguments` 的标识符；按解码后的值比较。
  fn is_restricted_identifier(&self, id: NodeId) -> bool {
    match self.ast.data(id) {
      NodeData::Identifier { text } => matches!(self.ast.text(text), "eval" | "arguments"),
      _ => false,
    }
  }

  /// ES2026 §13.3 LeftHandSideExpression 中已支持的部分：基本表达式之后的 `.name`、`[expr]`
  /// 和 `(arguments)`，对应 TypeScript main `parser.go` 的 `parseMemberExpressionRest` 与
  /// `parseCallExpressionRest`。
  ///
  /// 后缀在同一层循环里逐个接上，长链不累计嵌套层数；索引表达式和实参各自加一层。
  /// 这三个 token 前的换行不插入分号（ES2026 §12.10.1 只在 offending token 前插入）。
  pub(in crate::parser) fn left_hand_side(&mut self) -> Result<NodeId, Failed> {
    let primary = self.primary()?;
    self.left_hand_side_rest(primary)
  }

  /// 已解析的 `expression` 之后的全部后缀，供 heritage 子句使用。
  #[cold]
  #[inline(never)]
  pub(in crate::parser) fn member_suffixes(
    &mut self,
    expression: NodeId,
  ) -> Result<NodeId, Failed> {
    self.left_hand_side_rest(expression)
  }

  /// [`Self::left_hand_side`] 中基本表达式之后的部分。`left_hand_side` 与 [`Self::postfix`]
  /// 共用，强制内联：`left_hand_side` 原本就内联了整个循环，拆出函数后不能多一层调用。
  #[cfg_attr(not(debug_assertions), inline(always))]
  fn left_hand_side_rest(&mut self, mut expression: NodeId) -> Result<NodeId, Failed> {
    loop {
      expression = match self.state.current_token.kind {
        TokenKind::Dot => self.static_member(expression)?,
        TokenKind::LBracket => self.computed_member(expression, false)?,
        TokenKind::LParen => self.call(expression, false)?,
        TokenKind::NoSubstitutionTemplate | TokenKind::TemplateHead => {
          self.tagged_template(expression)?
        }
        // 可选链（ES2026 §13.3 OptionalExpression）：链上其余后缀都由 `optional_chain` 接上，
        // 之后的 token 不能再延续 LeftHandSideExpression。
        TokenKind::QuestionDot => return self.optional_chain(expression),
        // TypeScript 的类型实参 `f<T>(x)`、`a<T>`：tsc 在这里试探 `tryParseTypeArgumentsInExpression`。
        // 先判断语言，JavaScript 的 `<` 不做额外工作。不是类型实参时 `<` 留给二元运算链（class 的
        // `extends` 之后则由 `super_class_rest` 按类型实参解析）。
        TokenKind::Less | TokenKind::LessLess if self.is_ts() => {
          match self.instantiation(expression)? {
            Some(instantiation) => instantiation,
            None => return Ok(expression),
          }
        }
        // TypeScript 的非空断言 `a!`：parser.go 的 `parseMemberExpressionRest` 在没有 `?.` 且
        // `!` 之前没有换行时生成 NonNullExpression。JavaScript 中这里的 `!` 是语法错误。
        TokenKind::Bang if self.is_ts() && !self.state.current_token.line_break_before => {
          self.non_null(expression)?
        }
        _ => return Ok(expression),
      };
    }
  }

  /// `OptionalExpression`（ES2026 §13.3）：`object` 之后是 `?.`。在同一层循环里接上 OptionalChain
  /// 的各环，最后用 ChainExpression 包住整条链。对应 TypeScript main `parser.go` 中
  /// `parseMemberExpressionRest` 与 `parseCallExpressionRest` 的 `questionDotToken` 分支。
  ///
  /// 链在 `?.` 时才进入，不给普通成员链增加分支；不内联，留在 [`Self::left_hand_side_rest`] 之外。
  #[inline(never)]
  fn optional_chain(&mut self, mut expression: NodeId) -> Result<NodeId, Failed> {
    let start = self.ast.span(expression).start;
    loop {
      expression = match self.state.current_token.kind {
        TokenKind::QuestionDot => self.optional_link(expression)?,
        TokenKind::Dot => {
          let dot = self.expect(TokenKind::Dot)?;
          // tsc 的 TS18030：可选链中的任何一环都不能是私有名称。
          if self.is_ts() && self.state.current_token.kind == TokenKind::PrivateName {
            self.report_here(ParseErrorKind::PrivateNameInOptionalChain)?;
          }
          self.member_name(expression, dot.end, false)?
        }
        TokenKind::LBracket => self.computed_member(expression, false)?,
        TokenKind::LParen => self.call(expression, false)?,
        // ES2026 §13.3.1.1：`OptionalChain TemplateLiteral` 是早期错误；模板前有换行同样如此。
        TokenKind::NoSubstitutionTemplate | TokenKind::TemplateHead => {
          self.report_here(ParseErrorKind::OptionalChainTemplate)?;
          self.tagged_template(expression)?
        }
        TokenKind::Less | TokenKind::LessLess if self.is_ts() => {
          match self.instantiation(expression)? {
            Some(instantiation) => instantiation,
            None => break,
          }
        }
        // parser.go 的 `tryReparseOptionalChain`：`!` 之后的成员访问与调用仍属同一条链。
        TokenKind::Bang if self.is_ts() && !self.state.current_token.line_break_before => {
          self.non_null(expression)?
        }
        _ => break,
      };
    }
    Ok(self.finish(start, NodeData::ChainExpression { expression }))
  }

  /// OptionalChain 中以 `?.` 开头的一环（ES2026 §13.3）：`?. Arguments`、`?. [ Expression ]`、
  /// `?. IdentifierName`、`?. PrivateIdentifier`。当前 token 是 `?.`；`?.` 之后紧跟数字时 lexer
  /// 不产生 `?.`（§12.8 的 `[lookahead ∉ DecimalDigit]`）。
  fn optional_link(&mut self, object: NodeId) -> Result<NodeId, Failed> {
    let question_dot = self.expect(TokenKind::QuestionDot)?;
    match self.state.current_token.kind {
      TokenKind::LBracket => self.computed_member(object, true),
      TokenKind::LParen => self.call(object, true),
      // ES2026 §13.3.1.1：`?. TemplateLiteral` 是早期错误。
      TokenKind::NoSubstitutionTemplate | TokenKind::TemplateHead => {
        Err(self.error(ParseErrorKind::OptionalChainTemplate))
      }
      // tsc 的 `isStartOfOptionalPropertyOrElementAccessChain` 不认私有名称，`parseCallExpressionRest`
      // 在 `?.` 之后报 TS1003 Identifier expected。
      TokenKind::PrivateName if self.is_ts() => {
        self.report_here(ParseErrorKind::ExpectedPropertyName)?;
        self.private_member(object, true)
      }
      // `a?.<T>()`：parser.go 的 `parseCallExpressionRest` 在 `?.` 之后试探
      // `tryParseTypeArgumentsInExpression`，得到类型实参时之后必须是实参列表（模板见上）。
      TokenKind::Less | TokenKind::LessLess if self.is_ts() => {
        let Some(type_arguments) = self.type_arguments_in_expression()? else {
          return Err(self.error(ParseErrorKind::ExpectedPropertyName));
        };
        match self.state.current_token.kind {
          TokenKind::NoSubstitutionTemplate | TokenKind::TemplateHead => {
            Err(self.error(ParseErrorKind::OptionalChainTemplate))
          }
          TokenKind::LParen => {
            let callee = self.with_type_arguments(object, type_arguments);
            self.call(callee, true)
          }
          found => Err(self.error(ParseErrorKind::UnexpectedToken {
            expected: TokenKind::LParen,
            found,
          })),
        }
      }
      _ => self.member_name(object, question_dot.end, true),
    }
  }

  /// TypeScript：试探 `expression` 之后的类型实参（见 [`Self::type_arguments_in_expression`]），得到时
  /// 包成 ExpressionWithTypeArguments。之后是调用、`new` 的实参或模板时，类型实参属于它们；单独出现时
  /// 是实例化表达式。parser.go `parsePropertyAccessExpressionRest`：实例化表达式之后不能接属性访问
  /// （TS1477，位置是 `<`），`a<T>?.[0]`、`a<T>?.(b)` 可以。
  fn instantiation(&mut self, expression: NodeId) -> Result<Option<NodeId>, Failed> {
    let less = self.state.current_token.span.start;
    let Some(type_arguments) = self.type_arguments_in_expression()? else {
      return Ok(None);
    };
    let instantiation = self.with_type_arguments(expression, type_arguments);
    self.check_instantiation_access(less)?;
    Ok(Some(instantiation))
  }

  /// 类型实参（`<` 在 `less` 处）之后不能是属性访问（TS1477）。
  #[inline]
  pub(in crate::parser) fn check_instantiation_access(&self, less: u32) -> Result<(), Failed> {
    let property_access = match self.state.current_token.kind {
      TokenKind::Dot => true,
      TokenKind::QuestionDot => {
        let next = self.peek_token()?.kind;
        next == TokenKind::PrivateName || is_name_token(next)
      }
      _ => false,
    };
    if property_access {
      return self.report(ParseError {
        offset: less,
        kind: ParseErrorKind::InstantiationExpressionPropertyAccess,
      });
    }
    Ok(())
  }

  /// `expression<type_arguments>` 节点，Span 到类型实参的 `>` 为止。
  pub(in crate::parser) fn with_type_arguments(
    &mut self,
    expression: NodeId,
    type_arguments: NodeRange,
  ) -> NodeId {
    self.finish(
      self.ast.span(expression).start,
      NodeData::ExpressionWithTypeArguments {
        expression,
        type_arguments,
      },
    )
  }

  /// TypeScript 的非空断言 `expression!`，当前 token 是同一行的 `!`（只在 TypeScript 中调用）。
  /// 不在 JavaScript 的路径上，不强制内联。
  fn non_null(&mut self, expression: NodeId) -> Result<NodeId, Failed> {
    self.advance()?;
    Ok(self.finish(
      self.ast.span(expression).start,
      NodeData::NonNullExpression { expression },
    ))
  }

  /// `object . IdentifierName`。属性名可以是保留字，按解码值比较的规则也不适用（ES2026 §13.3）。
  fn static_member(&mut self, object: NodeId) -> Result<NodeId, Failed> {
    let dot = self.expect(TokenKind::Dot)?;
    self.member_name(object, dot.end, false)
  }

  /// `.` 或 `?.` 之后的 IdentifierName 或 PrivateIdentifier，`dot_end` 是该 token 的终点。
  ///
  /// 有了 `static_member` 之外的调用方后不再内联，已有场景的解析 Ir 由 +0.21% 变为 +0.56%
  /// （相对未支持可选链的基线），因此强制内联。
  #[cfg_attr(not(debug_assertions), inline(always))]
  fn member_name(
    &mut self,
    object: NodeId,
    dot_end: u32,
    optional: bool,
  ) -> Result<NodeId, Failed> {
    let token = self.state.current_token;
    if !is_name_token(token.kind) {
      if token.kind == TokenKind::PrivateName {
        return self.private_member(object, optional);
      }
      return Err(self.error(ParseErrorKind::ExpectedPropertyName));
    }
    // TypeScript main `parser.go` 的 `parseRightSideOfDot`：`.` 之后换行，名称与下一个名称
    // 位于同一行时（`a.\nb in c`、`a.\nb as T`），tsc 在 `.` 之后报 TS1003 Identifier expected。
    // ES2026 没有这条限制，JavaScript 模式不检查。
    if token.line_break_before
      && self.is_ts()
      && self
        .peek_token()
        .is_ok_and(|next| is_name_token(next.kind) && !next.line_break_before)
    {
      return Err(self.fail(ParseError {
        offset: dot_end,
        kind: ParseErrorKind::ExpectedPropertyName,
      }));
    }
    if token.contains_escape || !self.ast.has_node_room(2) {
      return self.member_name_slow(object, optional);
    }
    // 成员表达式与属性名在同一处结束，两个节点都可以在前进之前加入，理由同 [`Self::identifier`]。
    let start = self.ast.span(object).start;
    let text = TextRef::Source(token.span);
    let property = self
      .ast
      .add_node_in_room(NodeData::Identifier { text }, token.span);
    let member = self.ast.add_node_in_room(
      NodeData::StaticMemberExpression {
        object,
        property,
        optional,
      },
      Span {
        start,
        end: token.span.end,
      },
    );
    self.advance()?;
    Ok(member)
  }

  /// [`Self::member_name`] 中属性名含转义，或节点数组需要扩容的情形。
  #[inline(never)]
  fn member_name_slow(&mut self, object: NodeId, optional: bool) -> Result<NodeId, Failed> {
    let property = self.property_name(self.state.current_token)?;
    Ok(self.finish(
      self.ast.span(object).start,
      NodeData::StaticMemberExpression {
        object,
        property,
        optional,
      },
    ))
  }

  /// `object . PrivateIdentifier`（ES2026 §13.3 MemberExpression、CallExpression），当前 token 是
  /// 私有名称。`super.#x` 不是 SuperProperty（§13.3.7 只有 `super . IdentifierName`）；tsc 的
  /// `parseSuperExpression` 接受它，由 checker 报普通诊断，TypeScript 模式接受。
  #[cold]
  fn private_member(&mut self, object: NodeId, optional: bool) -> Result<NodeId, Failed> {
    if !self.is_ts() && matches!(self.ast.data(object), NodeData::Super) {
      self.report_here(ParseErrorKind::ExpectedPropertyName)?;
    }
    let property = self.private_identifier()?;
    self.reference_private(property, PrivateUse::Member)?;
    Ok(self.finish(
      self.ast.span(object).start,
      NodeData::StaticMemberExpression {
        object,
        property,
        optional,
      },
    ))
  }

  /// `object [ Expression ]`，`optional` 时是 `object ?. [ Expression ]`（当前 token 已是 `[`）。
  /// 空的 `a[]` 是语法错误，tsc 报 TS1011（`parseElementAccessExpressionRest`）。
  fn computed_member(&mut self, object: NodeId, optional: bool) -> Result<NodeId, Failed> {
    self.expect(TokenKind::LBracket)?;
    let property = self.with_in_allowed(Self::expression)?;
    self.expect_after_expression(TokenKind::RBracket)?;
    Ok(self.finish(
      self.ast.span(object).start,
      NodeData::ComputedMemberExpression {
        object,
        property,
        optional,
      },
    ))
  }

  /// `callee Arguments`（ES2026 §13.3 Arguments）：逗号分隔的 AssignmentExpression，允许尾逗号。
  /// 省略的实参（`f(,)`、`f(a,,b)`）报缺少表达式，tsc 由 `checkGrammarForOmittedArgument` 报 TS1135。
  /// `optional` 时是 `callee ?. Arguments`（当前 token 已是 `(`）。
  fn call(&mut self, callee: NodeId, optional: bool) -> Result<NodeId, Failed> {
    self.expect(TokenKind::LParen)?;
    let top = self.scratch.list.len();
    self.with_in_allowed(|parser| parser.call_arguments())?;
    let arguments = self.flush_list(top);
    Ok(self.finish(
      self.ast.span(callee).start,
      NodeData::CallExpression {
        callee,
        arguments,
        optional,
      },
    ))
  }

  /// 把实参压入 `scratch.list`，消费 `)`。实参可以是 `...` 展开（ES2026 §13.3 ArgumentList）。
  ///
  /// [`Self::call`] 与 [`Self::new_expression`] 共用。有了第二个调用方后编译器不再把它内联进
  /// `call`，解析 Ir 多出约 0.2%，因此强制内联。
  #[cfg_attr(not(debug_assertions), inline(always))]
  fn call_arguments(&mut self) -> Result<(), Failed> {
    while self.state.current_token.kind != TokenKind::RParen {
      let argument = if self.state.current_token.kind == TokenKind::DotDotDot {
        let start = self.state.current_token.span.start;
        self.advance()?;
        let argument = self.assignment_expression()?;
        self.finish(start, NodeData::SpreadElement { argument })
      } else {
        self.assignment_expression()?
      };
      self.scratch.list.push(argument);
      if self.state.current_token.kind != TokenKind::Comma {
        break;
      }
      self.advance()?;
    }
    self.expect_after_expression(TokenKind::RParen)?;
    Ok(())
  }

  /// ES2026 §13.3 的 `new MemberExpression Arguments` 与 `new NewExpression`，以及 NewTarget。
  /// 当前 token 是 `new`。
  ///
  /// 先解析不含调用的成员链作为 callee，再取紧随其后的实参：实参属于最内层还没有实参的
  /// `new`，所以 `new new a()()` 是 `new (new a())()`，`new a.b()` 是 `new (a.b)()`。没有实参时
  /// 是 `new NewExpression`，`arguments` 为空。之后的成员访问和调用由调用方的
  /// [`Self::left_hand_side_rest`] 接上：`new a().b` 是 `(new a()).b`。结构与 tsc parser.go 的
  /// `parseNewExpressionOrNewDotTarget` 相同。
  ///
  /// callee 可以又是 `new`，每层加一层嵌套深度，`new new … a` 不会耗尽调用栈。
  ///
  /// 不内联：[`Self::primary`] 强制内联，两者互相调用。
  #[inline(never)]
  fn new_expression(&mut self) -> Result<NodeId, Failed> {
    let start = self.expect(TokenKind::New)?.start;
    if self.state.current_token.kind == TokenKind::Dot {
      return self.new_target(start);
    }
    let callee = self.with_nesting_depth(|parser| {
      let primary = match parser.state.current_token.kind {
        TokenKind::Super => parser.super_in_new_callee()?,
        TokenKind::Import => parser.import_expression(true)?,
        _ => parser.primary()?,
      };
      parser.member_rest(primary)
    })?;
    // `new a?.b()`、`new a?.()`：OptionalExpression 的左侧只能是 MemberExpression 或
    // CallExpression，不能是没有实参的 `new a`。`new a()?.b` 中 `?.` 在实参之后，合法。
    if self.state.current_token.kind == TokenKind::QuestionDot {
      self.report_here(ParseErrorKind::OptionalChainInNewCallee)?;
    }
    let top = self.scratch.list.len();
    if self.state.current_token.kind == TokenKind::LParen {
      self.advance()?;
      self.with_in_allowed(|parser| parser.call_arguments())?;
    }
    let arguments = self.flush_list(top);
    Ok(self.finish(start, NodeData::NewExpression { callee, arguments }))
  }

  /// `new` 的 callee：基本表达式之后的 `.name`、`[expr]`，不含调用（ES2026 §13.3
  /// MemberExpression）。TypeScript 的非空断言与类型实参同 [`Self::left_hand_side_rest`]（`new a!()`、
  /// `new C<T>()`）。
  fn member_rest(&mut self, mut expression: NodeId) -> Result<NodeId, Failed> {
    loop {
      expression = match self.state.current_token.kind {
        TokenKind::Dot => self.static_member(expression)?,
        TokenKind::LBracket => self.computed_member(expression, false)?,
        // `new tag`x``：MemberExpression TemplateLiteral（ES2026 §13.3）。
        TokenKind::NoSubstitutionTemplate | TokenKind::TemplateHead => {
          self.tagged_template(expression)?
        }
        // `new C<T>()`：parser.go `parseNewExpressionOrNewDotTarget` 经 `parseMemberExpressionRest`
        // 得到 ExpressionWithTypeArguments，类型实参属于 `new`。
        TokenKind::Less | TokenKind::LessLess if self.is_ts() => {
          match self.instantiation(expression)? {
            Some(instantiation) => instantiation,
            None => return Ok(expression),
          }
        }
        TokenKind::Bang if self.is_ts() && !self.state.current_token.line_break_before => {
          self.non_null(expression)?
        }
        _ => return Ok(expression),
      };
    }
  }

  /// `new . target`（ES2026 §13.3.12）。当前 token 是 `.`，`start` 是 `new` 的起点。
  ///
  /// - JavaScript：`target` 是文法中的终结符，必须是未转义的拼写（ES2026 §5.1.5）；只能出现在
  ///   普通函数或方法中，或其中的箭头函数里（[`Context::NEW_TARGET`]）。
  /// - TypeScript：parser.go 接受任何 IdentifierName，grammarchecks.go 的
  ///   `checkGrammarMetaProperty` 按解码后的名称要求是 `target`（TS17012）；函数之外的
  ///   `new.target` 由 checker 的 `checkNewTargetMetaProperty` 报普通诊断 TS17013，不拒绝。
  fn new_target(&mut self, start: u32) -> Result<NodeId, Failed> {
    self.advance()?;
    let token = self.state.current_token;
    if !is_name_token(token.kind) {
      return Err(self.error(ParseErrorKind::ExpectedPropertyName));
    }
    let raw = self.ast.source_text(token.span);
    let target = if !token.contains_escape {
      raw == "target"
    } else {
      self.is_ts() && decoded_name_is(raw, "target")
    };
    if !target {
      return Err(self.error(ParseErrorKind::InvalidMetaProperty));
    }
    if !self.is_ts() && !self.state.context.contains(Context::NEW_TARGET) {
      self.report(ParseError {
        offset: start,
        kind: ParseErrorKind::NewTargetOutsideFunction,
      })?;
    }
    self.advance()?;
    Ok(self.finish(start, NodeData::NewTarget))
  }

  /// `import` 开始的表达式：ImportCall `import ( … )` 与 ImportMeta `import . meta`（ES2026 §13.3、
  /// §13.3.10、§13.3.12），以及提案的 `import.source(…)`、`import.defer(…)`，之后的成员访问
  /// 与调用由调用方的 [`Self::left_hand_side_rest`] 接上。当前 token 是 `import`。
  ///
  /// `in_new_callee` 时是 `new` 的 callee：MemberExpression 含 MetaProperty 而不含 ImportCall，
  /// 所以 JavaScript 只接受 `new import.meta…`，`new import(…)` 在 `(` 处报错。TypeScript 的
  /// parser.go `parseNewExpressionOrNewDotTarget` 经 `parsePrimaryExpression` 把 `import` 读作
  /// 标识符，两种写法都在 `import` 处报保留字错误。
  ///
  /// `import` 之后不是 `(` 或 `.` 时报语法错误；TypeScript 的 `import<T>(…)` 也是语法错误
  /// （grammarchecks.go `checkGrammarImportCallExpression` 的 TS1326）。
  #[inline(never)]
  fn import_expression(&mut self, in_new_callee: bool) -> Result<NodeId, Failed> {
    let span = self.state.current_token.span;
    if in_new_callee && self.is_ts() {
      return Err(self.error(ParseErrorKind::ReservedWordAsIdentifier));
    }
    self.advance()?;
    match self.state.current_token.kind {
      TokenKind::Dot => self.import_property(span, in_new_callee),
      TokenKind::LParen if !in_new_callee => {
        self.import_call(span.start, ImportPhase::Evaluation, false)
      }
      _ => Err(self.unexpected_after_expression(if in_new_callee {
        TokenKind::Dot
      } else {
        TokenKind::LParen
      })),
    }
  }

  /// `import ( AssignmentExpression , AssignmentExpression? ,opt )`（ES2026 §13.3 ImportCall）。
  /// 当前 token 是 `(`，`start` 是 `import` 的起点。
  ///
  /// 实参在 `[+In]` 中解析，不能为空、不能展开、至多两个，这些都由文法直接拒绝。tsc 由
  /// grammarchecks.go 的 `checkGrammarImportCallExpression` 报告 TS1450（实参个数）与 TS1325
  /// （展开）；第二个实参与尾逗号的 TS1324、TS1009 只在 `module` 选项早于 esnext 时报告，按
  /// tsc 7 的默认选项接受。
  ///
  /// 提案的 `import.source`、`import.defer` 之后是同样的实参（tc39/ecma262 PR #3492 的 ImportCall；
  /// proposal-defer-import-eval 的 ImportCallArguments），只有 `phase` 不同。
  fn import_call(
    &mut self,
    start: u32,
    phase: ImportPhase,
    optional: bool,
  ) -> Result<NodeId, Failed> {
    self.advance()?;
    let (source, options) = self.with_in_allowed(|parser| {
      let source = parser.assignment_expression()?;
      let mut options = None;
      if parser.state.current_token.kind == TokenKind::Comma {
        parser.advance()?;
        if parser.state.current_token.kind != TokenKind::RParen {
          options = Some(parser.assignment_expression()?);
          if parser.state.current_token.kind == TokenKind::Comma {
            parser.advance()?;
          }
        }
      }
      parser.expect_after_expression(TokenKind::RParen)?;
      Ok((source, options))
    })?;
    Ok(self.finish(
      start,
      NodeData::ImportExpression {
        phase,
        source,
        options,
        optional,
      },
    ))
  }

  /// `import . meta`（ES2026 §13.3.12），或提案的 `import . source (…)`、`import . defer (…)`。当前
  /// token 是 `.`，`span` 是 `import`。
  ///
  /// - JavaScript：`meta` 必须是未转义的拼写（§5.1.5），只能出现在 Module 中（§13.3.1）。
  /// - TypeScript：grammarchecks.go 的 `checkGrammarMetaProperty` 按解码后的名称要求是 `meta`
  ///   （TS17012）；Script 中也接受，tsc 的模块检测把这样的文件当作模块。
  /// - phase import 见 [`Self::import_phase_call`]。它是 ImportCall，不能作 `new` 的 callee，所以
  ///   `new import.source(…)` 在名称处报 [`ParseErrorKind::InvalidImportMeta`]；JavaScript 关闭对应
  ///   提案时也这样报。
  fn import_property(&mut self, span: Span, in_new_callee: bool) -> Result<NodeId, Failed> {
    self.advance()?;
    let token = self.state.current_token;
    if !is_name_token(token.kind) {
      return Err(self.error(ParseErrorKind::ExpectedPropertyName));
    }
    let raw = self.ast.source_text(token.span);
    let is_meta = if self.is_ts() {
      decoded_name_is(raw, "meta")
    } else {
      raw == "meta"
    };
    if !is_meta {
      // 比较的是源码拼写，转义的 `import.d\u0065fer` 不算（tsc 的 TS1260）。
      let (phase, proposal) = match raw {
        "defer" => (ImportPhase::Defer, Proposals::IMPORT_DEFER),
        "source" => (ImportPhase::Source, Proposals::SOURCE_PHASE_IMPORTS),
        _ => return Err(self.error(ParseErrorKind::InvalidImportMeta)),
      };
      if in_new_callee || !self.allows(proposal) {
        return Err(self.error(ParseErrorKind::InvalidImportMeta));
      }
      return self.import_phase_call(span.start, phase);
    }
    if !self.is_ts() && !self.state.context.contains(Context::MODULE) {
      self.report(ParseError {
        offset: span.start,
        kind: ParseErrorKind::ImportMetaOutsideModule,
      })?;
    }
    self.advance()?;
    Ok(self.finish(span.start, NodeData::ImportMeta))
  }

  /// `import . source (…)`、`import . defer (…)`，Script 中也可以出现。当前 token 是阶段名，`start` 是
  /// `import` 的起点。
  ///
  /// 阶段名之后必须直接是实参：单独的 `import.defer`、`(import.defer)(…)` 都是语法错误（tsc 的
  /// `checkGrammarMetaProperty` 报 TS1005）。tsc 的 `checkGrammarImportCallExpression` 只拒绝
  /// `import.source?.(…)`（TS18114），接受 `import.defer?.(…)`；提案文法两者都不允许，JavaScript
  /// 因此都拒绝。`import.defer?.<T>(…)` 报 TS1326，`import.defer?.a` 报 TS1005。
  fn import_phase_call(&mut self, start: u32, phase: ImportPhase) -> Result<NodeId, Failed> {
    self.advance()?;
    match self.state.current_token.kind {
      TokenKind::LParen => self.import_call(start, phase, false),
      TokenKind::QuestionDot
        if self.is_ts()
          && phase == ImportPhase::Defer
          && self.peek_token()?.kind == TokenKind::LParen =>
      {
        self.advance()?;
        let call = self.import_call(start, phase, true)?;
        self.optional_chain(call)
      }
      _ => Err(self.unexpected_after_expression(TokenKind::LParen)),
    }
  }

  /// `super` 之后必须是实参或成员访问（ES2026 §13.3.7 SuperProperty `super . IdentifierName`、
  /// `super [ Expression ]` 与 SuperCall `super Arguments`），由调用方的
  /// [`Self::left_hand_side_rest`] 接上。当前 token 是 `super`。
  ///
  /// JavaScript 按 [`Context::SUPER_PROPERTY`]、[`Context::SUPER_CALL`] 检查出现位置：Script、
  /// Module 与普通函数中不能有 `super`（§16.1.1、§16.2.1、§15.2.1），只有派生类的 constructor
  /// 能调用 `super(…)`（§15.7.1、§13.2.5.1 的 HasDirectSuper）。TypeScript 中这些都由 checker 的
  /// `checkSuperExpression` 报普通诊断（TS2335、TS2337、TS2660），只有 parser.go
  /// `parseSuperExpression` 的 TS17011（`super` 之后不是 `(`、`.`、`[`）与 TS2754（`super<T>`）是语法
  /// 诊断。
  fn super_expression(&mut self) -> Result<NodeId, Failed> {
    let span = self.state.current_token.span;
    self.advance()?;
    let allowed = match self.state.current_token.kind {
      TokenKind::LParen => Context::SUPER_CALL,
      TokenKind::Dot | TokenKind::LBracket => Context::SUPER_PROPERTY,
      // parser.go `parseSuperExpression`：`super<T>` 得到类型实参时报 TS2754，否则 `super` 之后不是
      // `(`、`.`、`[`，报 TS17011。两者都是语法诊断。
      _ => return Err(self.super_without_access()),
    };
    if !self.is_ts() && !self.state.context.contains(allowed) {
      self.report(ParseError {
        offset: span.start,
        kind: if allowed == Context::SUPER_CALL {
          ParseErrorKind::SuperCallNotAllowed
        } else {
          ParseErrorKind::SuperPropertyNotAllowed
        },
      })?;
    }
    Ok(self.ast.add_node(NodeData::Super, span))
  }

  /// `super` 之后不是 `(`、`.`、`[` 时的诊断。
  #[cold]
  fn super_without_access(&mut self) -> Failed {
    let less = self.state.current_token.span.start;
    if self.is_ts()
      && matches!(
        self.state.current_token.kind,
        TokenKind::Less | TokenKind::LessLess
      )
    {
      match self.type_arguments_in_expression() {
        Err(failed) => return failed,
        // 之后是模板时 tsc 把 `super` 恢复成缺少名称的属性访问，只报 TS17011（位置是模板）。
        Ok(Some(_))
          if !matches!(
            self.state.current_token.kind,
            TokenKind::NoSubstitutionTemplate | TokenKind::TemplateHead
          ) =>
        {
          return self.fail(ParseError {
            offset: less,
            kind: ParseErrorKind::SuperTypeArguments,
          });
        }
        Ok(_) => {}
      }
    }
    self.error(ParseErrorKind::UnexpectedSuper)
  }

  /// `new` 之后的 `super`。
  ///
  /// - JavaScript：`new MemberExpression Arguments` 的 MemberExpression 可以是 SuperProperty，
  ///   不能是单独的 `super`（ES2026 §13.3），`new super()`、`new super` 是语法错误。
  /// - TypeScript：parser.go 的 `parseNewExpressionOrNewDotTarget` 经 `parsePrimaryExpression`
  ///   把 `super` 读作关键字表达式，不要求之后是成员访问；checker 的普通诊断不拒绝。
  #[cold]
  fn super_in_new_callee(&mut self) -> Result<NodeId, Failed> {
    if self.is_ts() {
      let span = self.expect(TokenKind::Super)?;
      return Ok(self.ast.add_node(NodeData::Super, span));
    }
    if !matches!(
      self.peek_token()?.kind,
      TokenKind::Dot | TokenKind::LBracket
    ) {
      return Err(self.error(ParseErrorKind::UnexpectedSuper));
    }
    self.super_expression()
  }

  /// `id` 是否为未转义拼写的标识符 `async`；含转义的拼写不是 `async`（ES2026 §5.1.5）。
  pub(super) fn is_async_identifier(&self, id: NodeId) -> bool {
    matches!(
      self.ast.data(id),
      NodeData::Identifier { text: text @ TextRef::Source(_) } if self.ast.text(text) == "async"
    )
  }

  /// 从 `current` 开始解析一个基本表达式，返回其 AST 节点编号。
  /// 解析成功后，`current` 保存紧随该表达式的 token。
  ///
  /// 原本由编译器内联进 [`Self::left_hand_side`]；[`Self::new_expression`] 成为第二个调用方后
  /// 不再内联，每个操作数多一次调用，解析 Ir 回退约 1.7%，因此强制内联。
  #[cfg_attr(not(debug_assertions), inline(always))]
  fn primary(&mut self) -> Result<NodeId, Failed> {
    match self.state.current_token.kind {
      // 赋值层的 `(` 由 `arrow` 模块的 `parenthesized_or_arrow` 处理，这里只剩运算符的操作数。
      TokenKind::LParen => self.parenthesized_expression(),

      TokenKind::Function => {
        let start = self.state.current_token.span.start;
        self.function_expression(start, FunctionFlags::NONE)
      }
      // `async [no LineTerminator here] function`（ES2026 §15.8）是 PrimaryExpression，也可以作
      // 运算符的操作数，如 `1 + async function () {}`。
      TokenKind::Ident if self.at_async_function()? => {
        let start = self.state.current_token.span.start;
        self.advance()?;
        self.function_expression(start, FunctionFlags::ASYNC)
      }

      TokenKind::True | TokenKind::False => {
        let kind = self.state.current_token.kind;
        let value = kind == TokenKind::True;
        let span = self.expect(kind)?;
        Ok(self.ast.add_node(NodeData::BooleanLiteral { value }, span))
      }

      TokenKind::Null => {
        let span = self.expect(TokenKind::Null)?;
        Ok(self.ast.add_node(NodeData::NullLiteral, span))
      }

      TokenKind::String => self.string_literal(),
      TokenKind::Number => self.number_literal(),
      TokenKind::BigInt => self.bigint_literal(),
      TokenKind::LBracket => self.array_literal(),
      TokenKind::LBrace => self.object_literal(),
      TokenKind::This => {
        let span = self.expect(TokenKind::This)?;
        Ok(self.ast.add_node(NodeData::ThisExpression, span))
      }
      TokenKind::New => self.new_expression(),
      TokenKind::Class => self.class_expression(None),
      TokenKind::Super => self.super_expression(),
      // `import(…)` 与 `import.meta`。必须位于名称分支之前，否则未转义的关键字会被当成保留字名称。
      TokenKind::Import => self.import_expression(false),
      // 这个分支必须位于 True、`False`、`Null` 字面量分支之后，否则普通字面量会被送进名称校验
      kind if is_name_token(kind) => self.identifier(NameRole::Reference),
      _ => self.primary_rest(),
    }
  }

  /// [`Self::primary`] 中需要重新扫描的基本表达式（正则字面量和模板字面量），以及少见的带装饰器的
  /// class 表达式；其余 token 不能开始表达式。
  ///
  /// 单独成函数且不内联：这两个分支直接写在 `primary` 里时，内联了 `primary` 的
  /// `left_hand_side` 变大，`Ast::add_node`、`Ast::source_text` 在其中不再内联，`bench_parse`
  /// 共有场景的解析 Ir 多出约 0.5%（Callgrind 实测）。
  #[inline(never)]
  fn primary_rest(&mut self) -> Result<NodeId, Failed> {
    match self.state.current_token.kind {
      // 表达式开头按 InputElementRegExp 扫描，`/` 和 `/=` 都开始正则字面量（ES2026 §12、§12.9.5，
      // 如 `/=/`）；tsc 的 parsePrimaryExpression 对 SlashToken 和 SlashEqualsToken 都调用
      // reScanSlashToken。
      TokenKind::Slash | TokenKind::SlashEqual => self.regexp_literal(),
      TokenKind::NoSubstitutionTemplate | TokenKind::TemplateHead => self.template_literal(false),
      TokenKind::At => self.decorated_class_expression(),
      _ => Err(self.error(ParseErrorKind::ExpectedExpression)),
    }
  }

  /// 字符串字面量，当前 token 是它。值不含引号，含转义时解码进字符串池；含孤立代理项的值
  /// 解码进 WTF-8 池（见 [`StringRef`]）。
  #[cfg_attr(not(debug_assertions), inline(always))]
  pub(in crate::parser) fn string_literal(&mut self) -> Result<NodeId, Failed> {
    let token = self.state.current_token;
    let content = Span {
      start: token.span.start + 1,
      end: token.span.end - 1,
    };
    let text = if token.contains_escape {
      let raw = self.ast.source_text(content);
      let mut legacy = None;
      let decoded = self.ast.try_intern_with(|pool| {
        legacy = decode_string_into(raw, pool)?;
        Ok(())
      });
      let text = match decoded {
        Ok(text) => StringRef::from(text),
        Err(LoneSurrogate) => self
          .ast
          .intern_wtf8_with(|pool| {
            let mut sink = Wtf8Sink::new(pool);
            legacy = decode_string_into(raw, &mut sink)?;
            Ok::<_, LoneSurrogate>(sink.has_lone_surrogates())
          })
          .expect("the WTF-8 pool holds lone surrogates"),
      };
      // ES2026 §12.9.4.1：严格代码中的 LegacyOctalEscapeSequence 与
      // NonOctalDecimalEscapeSequence 是语法错误（tsc 的 TS1487、TS1488）。序言指令中出现在
      // `"use strict"` 之前的由 `Parser::statement_list` 追溯检查。
      if let Some((backslash, digit)) = legacy
        && self.strict()
      {
        let error = legacy_escape_error(content.start as usize + backslash, digit);
        self.report(error)?;
      }
      text
    } else {
      StringRef::Source(content)
    };
    self.advance()?;
    Ok(
      self
        .ast
        .add_node(NodeData::StringLiteral { text }, token.span),
    )
  }

  /// 数字字面量，当前 token 是它。
  #[cfg_attr(not(debug_assertions), inline(always))]
  pub(in crate::parser) fn number_literal(&mut self) -> Result<NodeId, Failed> {
    let has_separator = self.state.current_token.contains_escape;
    let span = self.expect(TokenKind::Number)?;
    // ES2026 §12.9.3.1：严格代码中的 LegacyOctalIntegerLiteral 与 NonOctalDecimalIntegerLiteral
    // 是语法错误（tsc `scanNumber` 的 TS1121、TS1489）。两者都是 `0` 后接十进制数字。
    if let [b'0', b'0'..=b'9', ..] = self.ast.source_text(span).as_bytes()
      && self.strict()
    {
      self.report(legacy_numeric_error(span.start as usize))?;
    }
    let value = numeric_value(
      self.ast.source_text(span),
      has_separator,
      &mut self.scratch.numeric,
    );
    Ok(self.ast.add_node(NodeData::NumberLiteral { value }, span))
  }

  /// BigInt 字面量，当前 token 是它。值是去掉 `n` 的原文；含数字分隔符时去掉 `_` 写入字符串池。
  #[cfg_attr(not(debug_assertions), inline(always))]
  pub(in crate::parser) fn bigint_literal(&mut self) -> Result<NodeId, Failed> {
    let token = self.state.current_token;
    let digits = Span {
      start: token.span.start,
      end: token.span.end - 1,
    };
    let text = if token.contains_escape {
      let raw = self.ast.source_text(digits);
      self.ast.intern_with(|pool| {
        for part in raw.split('_') {
          pool.push_str(part);
        }
      })
    } else {
      TextRef::Source(digits)
    };
    self.advance()?;
    Ok(
      self
        .ast
        .add_node(NodeData::BigIntLiteral { text }, token.span),
    )
  }

  /// `(` 或括号内的 `,` 之后是否为带参数属性修饰符的箭头函数参数，如 `(public a) => …`、
  /// `(a, readonly b) => …`。`(a,` 开头时 `isParenthesizedArrowFunctionExpressionWorker` 返回
  /// Unknown，`parsePossibleParenthesizedArrowFunctionExpression` 按参数列表试探解析，后续参数
  /// 同样接受修饰符。
  ///
  /// TypeScript main `parser.go` 的 `nextIsParenthesizedArrowFunctionExpression` 把 `(` 后的
  /// 修饰符加标识符判为箭头函数，修饰符后紧跟 `as` 时除外（microsoft/TypeScript#44466）。
  /// 构造函数之外的参数属性只由 checker.go 的 `checkParameter` 报 TS2369，不是语法诊断，
  /// 因此这是合法输入。修饰符的判定沿用 [`Self::at_parameter_modifier`]，只接受能产生
  /// 参数属性的修饰符；`static` 等其他修饰符由 grammarchecks.go 报语法诊断。
  ///
  /// `first` 表示这是 `(` 之后的首项。之后各项没有 `as` 的例外：试探时 `as` 是参数名，只有它之后
  /// 的 token 能接在参数名之后时才成立，`(b, readonly as T)` 因此仍是断言。
  ///
  /// 只在 TypeScript 模式下调用；当前 token 不是标识符时只多一次比较。
  fn at_modifier_arrow_parameter(&self, first: bool) -> bool {
    if self.state.current_token.kind != TokenKind::Ident || !self.at_parameter_modifier() {
      return false;
    }
    let mut lexer = self.lexer.clone();
    match lexer.next() {
      Ok(next) if next.contextual == Contextual::As => {
        !first
          && lexer.next().is_ok_and(|after| {
            matches!(
              after.kind,
              TokenKind::Comma
                | TokenKind::RParen
                | TokenKind::Colon
                | TokenKind::Equal
                | TokenKind::Question
            )
          })
      }
      Ok(_) => true,
      Err(_) => false,
    }
  }

  /// 期望表达式之后紧跟 `kind`，返回它的 Span 并前进。
  pub(super) fn expect_after_expression(&mut self, kind: TokenKind) -> Result<Span, Failed> {
    if self.state.current_token.kind != kind {
      if TOKENS && self.closes_unclosed_list(kind) {
        return Ok(self.state.current_token.span);
      }
      return Err(self.unexpected_after_expression(kind));
    }
    let span = self.state.current_token.span;
    self.advance()?;
    Ok(span)
  }

  /// 表达式之后没有遇到 `expected`。完整语法中能延续表达式的 token（箭头函数、`as`、
  /// `satisfies` 等）都已在各自的语法位置处理，到这里的 token 确实不能出现在此处。
  #[cold]
  pub(in crate::parser) fn unexpected_after_expression(&self, expected: TokenKind) -> Failed {
    self.error(ParseErrorKind::UnexpectedToken {
      expected,
      found: self.state.current_token.kind,
    })
  }
}

/// 严格代码中的遗留数字字面量，见 [`ParseErrorKind::LegacyNumericLiteral`]。
#[cold]
fn legacy_numeric_error(offset: usize) -> ParseError {
  ParseError {
    offset: source_offset(offset),
    kind: ParseErrorKind::LegacyNumericLiteral,
  }
}

/// 严格代码中的遗留转义，见 [`ParseErrorKind::LegacyEscapeInStrictMode`]。
#[cold]
pub(in crate::parser) fn legacy_escape_error(offset: usize, digit: u8) -> ParseError {
  ParseError {
    offset: source_offset(offset),
    kind: ParseErrorKind::LegacyEscapeInStrictMode {
      character: char::from(digit),
    },
  }
}
