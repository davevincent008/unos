use super::recovery::Attempt;
use super::type_members::TypeMemberOwner;
use super::type_parameters::TypeParameterOwner;
use super::types::EntityName;
use super::{
  Context, Failed, Language, NameRole, ParseError, ParseErrorKind, Parser, TokenKind, is_name_token,
};
use crate::ast::{NodeData, NodeId, NodeRange};
use crate::parser::identifier::{Contextual, decoded_name_is};
use crate::parser::lexer::{Lexer, Rescan};
use crate::parser::{Scratch, Token};

/// [`Parser::type_arguments_lookahead`] 最多前瞻的 token 数。
///
/// 每个 `<` 的前瞻代价因此有固定上限，`a < b < c < …` 这样的长链仍是线性的；超过上限时
/// 由真正解析类型来判断。常见的比较 `i < n;` 只需前瞻 2 个 token。
const TYPE_ARGUMENT_LOOKAHEAD: usize = 32;

/// 类型有语法错误、上面的前瞻又不能确定时，再次前瞻的 token 数，见
/// [`Parser::type_arguments_in_expression`]。上限固定，总量仍是线性的。
const ERROR_LOOKAHEAD: usize = 1024;

/// 完整类型之后不能延续该类型、也不能开始下一个类型实参的 token：`;`、`:`、`=` 与复合赋值、
/// 相等、`&&`、`||`、`+`、`/`、`%`、`**`、`^`、`~`、`++`、`--`、`?.`、`<=`、`<<=`、右括号和输入结束。
///
/// `~` 不在 parser.go 的 `isStartOfType` 中，`PCTypeArguments` 列表遇到它立即结束，随后缺少
/// `>`，所以 `a < ~b` 是比较。
///
/// 类型语法中只有对象类型的计算属性名 `{ [expr]: T }` 含表达式，它总在括号内，不受影响。
fn cannot_continue_type(kind: TokenKind) -> bool {
  matches!(
    kind,
    TokenKind::Semi
      | TokenKind::Colon
      | TokenKind::Equal
      | TokenKind::PlusEqual
      | TokenKind::MinusEqual
      | TokenKind::StarEqual
      | TokenKind::SlashEqual
      | TokenKind::StarStarEqual
      | TokenKind::PercentEqual
      | TokenKind::AmpersandEqual
      | TokenKind::AmpersandAmpersandEqual
      | TokenKind::PipeEqual
      | TokenKind::PipePipeEqual
      | TokenKind::CaretEqual
      | TokenKind::QuestionQuestionEqual
      | TokenKind::LessLessEqual
      | TokenKind::EqualEqual
      | TokenKind::EqualEqualEqual
      | TokenKind::BangEqual
      | TokenKind::BangEqualEqual
      | TokenKind::AmpersandAmpersand
      | TokenKind::PipePipe
      | TokenKind::Plus
      | TokenKind::Slash
      | TokenKind::Percent
      | TokenKind::StarStar
      | TokenKind::Caret
      | TokenKind::Tilde
      | TokenKind::PlusPlus
      | TokenKind::MinusMinus
      | TokenKind::QuestionDot
      | TokenKind::LessEqual
      | TokenKind::RParen
      | TokenKind::RBracket
      | TokenKind::RBrace
      | TokenKind::Eof
  )
}

/// [`Parser::type_arguments_lookahead`] 的结论。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Lookahead {
  /// tsc 一定不会得到类型实参：`<` 是二元运算符。
  No,
  /// 不能确定。
  Maybe,
  /// 括号配对后最外层的 `>` 之后满足 `canFollowTypeArgumentsInExpression`：只要其间的类型能解析，
  /// tsc 就得到类型实参。
  Closes,
}

/// 前瞻中尚未闭合的括号。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Open {
  Paren,
  Bracket,
  Brace,
  Angle,
  /// 模板的 `${`，由重新扫描的 `}` 闭合。
  Template,
}

impl<const CHECK: bool, const TOKENS: bool> Parser<'_, '_, CHECK, TOKENS> {
  /// 当前的 `<` 或 `<<` 能否开始类型实参列表的快速判断；返回 [`Lookahead::No`] 时它一定是二元运算符。
  ///
  /// 对应 TypeScript main（核对时为 `e0fce98e`）`tsc/internal/parser/parser.go` 的
  /// `tryParseTypeArgumentsInExpression`：`<<` 先由 `reScanLessThanToken` 拆成 `<`，再按逗号
  /// 分隔解析类型，之后必须是 `reScanGreaterThanToken` 得到的单个 `>`，并且下一个 token 满足
  /// `canFollowTypeArgumentsInExpression`。
  ///
  /// 这里不解析类型，只用克隆的 lexer 扫描至多 [`TYPE_ARGUMENT_LOOKAHEAD`] 个 token，没有堆
  /// 分配，也不回溯 AST。只有能确定 tsc 不会得到类型实参时才返回 `false`：
  ///
  /// - 最外层遇到类型之后不能接续类型实参列表的 token（`;`、`=`、`&&`、多余的右括号、输入结束
  ///   等）：`PCTypeArguments` 的列表在非逗号处结束，随后缺少 `>`。
  /// - 最外层的 `>` 紧跟 `>` 或 `=`：重新扫描得到 `>>`、`>=` 等，不是单个 `>`。
  /// - `>` 之后的 token 让 `canFollowTypeArgumentsInExpression` 返回 `false`。
  ///
  /// 这些情况返回 [`Lookahead::No`]。最外层的 `>` 之后满足 `canFollowTypeArgumentsInExpression` 时
  /// 返回 [`Lookahead::Closes`]；其余情况（类型语法、超出前瞻上限、lexer 报错）返回
  /// [`Lookahead::Maybe`]。后两者都要由 [`Self::type_arguments_in_expression`] 真正解析类型才能确定。
  #[inline]
  pub(super) fn type_arguments_lookahead(&self) -> Lookahead {
    self.type_arguments_lookahead_in::<{ 2 * TYPE_ARGUMENT_LOOKAHEAD + 1 }>(
      self.lexer.clone(),
      self.state.current_token.kind,
    )
  }

  /// 从 `lexer`（`<` 或 `<<` 之后，`less` 是它的种类）开始前瞻。`STACK` 是尚未闭合的括号栈的
  /// 长度：每个 token 至多压入两个（`<<`），`less` 是 `<<` 时开头已有一个，所以是最多前瞻的 token 数
  /// 的两倍加一。用常量泛型，短前瞻不为长前瞻付出边界检查。
  fn type_arguments_lookahead_in<const STACK: usize>(
    &self,
    mut lexer: Lexer<'_, '_>,
    less: TokenKind,
  ) -> Lookahead {
    let mut stack = [Open::Angle; STACK];
    // `<<` 中的第二个 `<` 开始第一个类型实参，即泛型函数类型 `<T>(…) => …` 的类型参数。
    // `<<` 中的第二个 `<` 开始第一个类型实参，即泛型函数类型 `<T>(…) => …` 的类型参数。
    let mut depth = usize::from(less == TokenKind::LessLess);
    // 栈中 `(`、`[`、`{` 的个数；为 0 时尚未闭合的只有 `<`。
    let mut non_angle = 0;
    // 最外层上一个 token 是否结束了一个完整的类型，如 `b`、`b[]`、`(b)`、`b<c>`。
    let mut after_type = false;
    let mut after_dot = false;
    for _ in 0..STACK / 2 {
      let Ok(token) = lexer.next() else {
        return Lookahead::Maybe;
      };
      let kind = token.kind;
      if depth > 0 {
        // 只有 `<` 未闭合时位于类型实参或类型参数列表中，其中没有表达式。tsc 在这里遇到不能延续
        // 类型的 token 时不会消费它：外层 `PCTypeArguments` 把任何非逗号 token 都当作列表结束，
        // `abortParsingListOrMoveToNextToken` 因此从不跳过 token，`parseExpected` 也不消费。各层
        // 列表都在此结束，随后缺少 `>`：`a < b < c;`、`x << y / z` 是比较和移位。`=` 可以是类型
        // 参数的默认值，`:` 保守地排除。`(`、`[`、`{` 内可能有类型成员的分隔符或计算属性名中的
        // 表达式，不适用这条规则。
        if non_angle == 0
          && cannot_continue_type(kind)
          && !matches!(kind, TokenKind::Equal | TokenKind::Colon)
        {
          return Lookahead::No;
        }
        // 括号内的内容按任意类型语法跳过，只跟踪括号配对。
        let open = match kind {
          TokenKind::LParen => Some(Open::Paren),
          TokenKind::LBracket => Some(Open::Bracket),
          TokenKind::LBrace => Some(Open::Brace),
          TokenKind::Less => Some(Open::Angle),
          TokenKind::LessLess => {
            stack[depth] = Open::Angle;
            depth += 1;
            Some(Open::Angle)
          }
          TokenKind::TemplateHead => Some(Open::Template),
          TokenKind::RBrace if stack[depth - 1] == Open::Template => {
            match lexer.rescan(token, Rescan::TemplateContinuation) {
              Ok(part) if part.kind == TokenKind::TemplateTail => {
                depth -= 1;
                non_angle -= 1;
              }
              Ok(_) => {}
              Err(_) => return Lookahead::Maybe,
            }
            None
          }
          TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace | TokenKind::Greater => {
            let open = match kind {
              TokenKind::RParen => Open::Paren,
              TokenKind::RBracket => Open::Bracket,
              TokenKind::RBrace => Open::Brace,
              _ => Open::Angle,
            };
            if stack[depth - 1] != open {
              return Lookahead::Maybe;
            }
            depth -= 1;
            if open != Open::Angle {
              non_angle -= 1;
            }
            None
          }
          // 类型中只有计算属性名含表达式；其中的正则字面量可能被 lexer 切错，不再继续判断。
          TokenKind::Slash | TokenKind::SlashEqual => {
            return Lookahead::Maybe;
          }
          // 缺少右括号时 tsc 同样找不到 `>`。
          TokenKind::Eof => return Lookahead::No,
          _ => None,
        };
        if let Some(open) = open {
          stack[depth] = open;
          depth += 1;
          if open != Open::Angle {
            non_angle += 1;
          }
        } else if depth == 0 {
          after_type = true;
        }
        continue;
      }

      if after_dot {
        // parser.go 的 `parseEntityName` 在 `.` 之后接受任意 IdentifierName；否则报错恢复，结果不确定。
        if !is_name_token(kind) {
          return Lookahead::Maybe;
        }
        after_dot = false;
        after_type = true;
        continue;
      }

      match kind {
        TokenKind::Greater => {
          return if self.can_follow_type_arguments(lexer) {
            Lookahead::Closes
          } else {
            Lookahead::No
          };
        }
        TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace | TokenKind::TemplateHead
          if kind != TokenKind::TemplateHead || !after_type =>
        {
          stack[0] = match kind {
            TokenKind::LParen => Open::Paren,
            TokenKind::LBracket => Open::Bracket,
            TokenKind::LBrace => Open::Brace,
            _ => Open::Template,
          };
          depth = 1;
          non_angle = 1;
        }
        TokenKind::Less => {
          stack[0] = Open::Angle;
          depth = 1;
        }
        TokenKind::LessLess => {
          stack[..2].fill(Open::Angle);
          depth = 2;
        }
        TokenKind::Dot => after_dot = true,
        TokenKind::Comma | TokenKind::Pipe | TokenKind::Ampersand => after_type = false,
        // `parsePostfixTypeOrHigher`：同一行的 `?` 后紧跟类型开头时类型在 `?` 之前结束，
        // `a < b ? c : d` 是条件表达式；换行后的 `?` 同样结束类型。其余的 `?` 是 JSDoc 的
        // `T?` 或前缀 `?T`。
        TokenKind::Question => {
          return if !after_type || (!token.line_break_before && !Self::type_follows(lexer)) {
            Lookahead::Maybe
          } else {
            Lookahead::No
          };
        }
        // 在类型开头时分别是负数字面量类型、JSDoc 的 `*` 和 `?`（`parseNonArrayType` 把 `??`
        // 重新扫描成 `?`）；在完整类型之后不能延续类型。
        TokenKind::Minus | TokenKind::Star | TokenKind::QuestionQuestion => {
          return if after_type {
            Lookahead::No
          } else {
            Lookahead::Maybe
          };
        }
        // 类型开头的 `!` 是 JSDoc 前缀（`parseJSDocNonNullableType`），之后还需要一个类型；完整
        // 类型之后同一行的 `!` 是 JSDoc 后缀 `T!`（`parsePostfixTypeOrHigher`），类型仍然完整。
        // 换行后的 `!` 不延续类型，列表在此结束，随后缺少 `>`。
        TokenKind::Bang => {
          if after_type && token.line_break_before {
            return Lookahead::No;
          }
        }
        // 条件类型、`infer X extends Y` 和函数类型都需要真正解析类型才能判断。
        TokenKind::Extends | TokenKind::Arrow => return Lookahead::Maybe,
        // 字面量类型和类型名称。完整类型之后的名称或字面量不能延续类型（`in`、`instanceof`
        // 等关键字运算符也在这里）；`keyof`、`typeof` 等前缀之后还需要一个类型。
        kind
          if is_name_token(kind)
            || matches!(
              kind,
              TokenKind::String
                | TokenKind::Number
                | TokenKind::BigInt
                | TokenKind::NoSubstitutionTemplate
            ) =>
        {
          if after_type {
            return Lookahead::No;
          }
          after_type = !self.is_type_operator_prefix(token);
        }
        kind if cannot_continue_type(kind) => return Lookahead::No,
        _ => return Lookahead::Maybe,
      }
    }
    Lookahead::Maybe
  }

  /// TypeScript：当前的 `<` 或 `<<` 若开始表达式中的类型实参（parser.go
  /// `tryParseTypeArgumentsInExpression`），解析它们并返回列表；否则不消费任何 token，返回 `None`，
  /// `<` 由调用方按二元运算符处理。
  ///
  /// 先用 [`Self::type_arguments_lookahead`] 排除多数比较与移位，其余情况从检查点真正解析：`<<` 拆成
  /// `<`，按逗号分隔解析类型，之后须是单个 `>`（`reScanGreaterThanToken` 不能合并出 `>>`、`>=`），
  /// 且下一个 token 满足 [`Self::can_follow_type_arguments`]。不满足时回到检查点。
  ///
  /// tsc 的列表解析带错误恢复，只看最后有没有 `>`。这里类型解析出错时：
  /// - 缺少 token（[`ParseErrorKind::UnexpectedToken`]、[`ParseErrorKind::ExpectedType`]）对应 tsc
  ///   的列表提前结束、找不到 `>`，回到检查点；词法错误同样回到检查点，见 [`is_token_error`]；
  /// - 结构完整但违反语法规则的类型（如元组元素的顺序）在 tsc 中照样得到类型实参，随后报语法类
  ///   诊断。前瞻已确认括号配对后有可接续的 `>`（[`Lookahead::Closes`]），或者按表达式解析同样非法
  ///   （[`Self::is_error_in_any_reading`]）时报这个错误。其余的再用 [`ERROR_LOOKAHEAD`] 前瞻一次，仍不能
  ///   确定时按比较处理：前瞻多半停在正则字面量处，它不能出现在类型中，tsc 找不到 `>`。源码若真是
  ///   类型实参，而 `>` 远在前瞻范围之外，会漏报这个错误；
  /// - 方法签名之后的 `{` 与映射类型之后的 `,` 不能延续成员列表，tsc 的列表就此结束，找不到 `>`：
  ///   `a < { m() {} }` 与 `f<{ [b in c]: d, e: f }>(x)` 都是与对象字面量的比较；
  /// - 回退后可能是合法表达式的错误推迟到最外层列表成立才报（[`Self::defer_type_error`]）：
  ///   `a < { [f<T>(x)]: 1 }` 是与对象字面量的比较，`a < unique * 2` 中的 `unique` 是变量；
  /// - 实现上限照常报告，这时无法判断 tsc 会不会得到 `>`（`a < a < a < …` 也可能是比较）。
  ///
  /// 试探可以嵌套：类型成员的计算属性名是表达式，其中可以再有类型实参。失败的位置都记入
  /// `Scratch::failed_type_arguments`，外层回退后重新解析时不再试探，所以每个位置至多失败一次，
  /// 每个 token 重读的次数不超过嵌套层数（受深度上限约束）。
  #[inline(never)]
  pub(super) fn type_arguments_in_expression(&mut self) -> Result<Option<NodeRange>, Failed> {
    let start = self.state.current_token.span.start;
    if self
      .scratch
      .failed_type_arguments
      .binary_search(&start)
      .is_ok()
    {
      return Ok(None);
    }
    let less = self.state.current_token.kind;
    let lookahead = self.type_arguments_lookahead();
    if lookahead == Lookahead::No {
      return Ok(None);
    }
    let outer = self.state.attempt;
    let checkpoint = self.checkpoint();
    self.state.attempt = Attempt::TypeArguments;
    let result = self.type_argument_list_in_expression();
    self.state.attempt = outer;
    match result {
      Ok(Some(list)) => match self.state.deferred_type_error {
        Some(error) if !outer.is_type_arguments() => Err(self.fail(error)),
        _ => Ok(Some(list)),
      },
      Ok(None) => {
        // 列表已完整，没有未闭合的内层列表。
        self.remember_failed_type_arguments(start, checkpoint.open_type_arguments());
        self.rewind(checkpoint);
        Ok(None)
      }
      Err(failed) => match self.failure.kind(&failed) {
        kind if !kind.is_syntax_error() => Err(failed),
        ParseErrorKind::UnexpectedToken { .. } | ParseErrorKind::ExpectedType => {
          self.remember_failed_type_arguments(start, checkpoint.open_type_arguments());
          self.rewind(checkpoint);
          Ok(None)
        }
        kind
          if is_token_error(kind)
            || matches!(
              kind,
              ParseErrorKind::ExpectedMemberSeparator | ParseErrorKind::MappedTypeMember
            ) && matches!(
              self.state.current_token.kind,
              TokenKind::LBrace | TokenKind::Comma
            ) =>
        {
          self.remember_failed_type_arguments(start, checkpoint.open_type_arguments());
          self.rewind(checkpoint);
          Ok(None)
        }
        kind => {
          let width = if less == TokenKind::LessLess { 2 } else { 1 };
          let after_less = start as usize + width;
          let is_list = lookahead == Lookahead::Closes
            || self.is_error_in_any_reading(after_less, kind)
            || self.type_arguments_lookahead_in::<{ 2 * ERROR_LOOKAHEAD + 1 }>(
              self.lexer.at_offset(after_less),
              less,
            ) == Lookahead::Closes;
          if !is_list {
            self.remember_failed_type_arguments(start, checkpoint.open_type_arguments());
            self.rewind(checkpoint);
            return Ok(None);
          }
          match self.state.deferred_type_error {
            Some(error) if !outer.is_type_arguments() => Err(self.fail(error)),
            _ => Err(failed),
          }
        }
      },
    }
  }

  /// `after_less` 处开始的类型中的错误 `kind` 是否说明源码在任何读法下都非法：同样的文本即使作表达式也有语法错误，例如
  /// `(a?, b)`、`[a?, b]`、`b | () => c`、`{ get x(a): b }`。TSX 中 `<` 之后
  /// 可能是 JSX，其文本可以是任何内容（`a < <b>(c?, d)</b>`），类型中出现过 `<` 就返回
  /// `false`。扫描的是这次试探刚解析过的源码，不增加复杂度。
  fn is_error_in_any_reading(&self, after_less: usize, kind: ParseErrorKind) -> bool {
    use ParseErrorKind::{
      EmptyTypeParameterList, InvalidAccessorParameters, InvalidIndexSignatureParameter,
      InvalidIndexSignatureParameterType, InvalidTypeParameterModifier,
      OptionalParameterInitializer, OptionalRestElement, RequiredElementAfterOptional,
      RestElementInitializer, RestElementNotLast, TupleElementAfterRest,
      UnparenthesizedFunctionType,
    };
    let parsed = after_less..self.state.current_token.span.start as usize;
    if self.options.language == Language::Tsx
      && self.ast.source().as_bytes()[parsed].contains(&b'<')
    {
      return false;
    }
    matches!(
      kind,
      EmptyTypeParameterList
        | InvalidTypeParameterModifier
        | InvalidAccessorParameters
        | InvalidIndexSignatureParameter
        | InvalidIndexSignatureParameterType
        | OptionalParameterInitializer
        | OptionalRestElement
        | RequiredElementAfterOptional
        | RestElementInitializer
        | RestElementNotLast
        | TupleElementAfterRest
        | UnparenthesizedFunctionType
    )
  }

  /// 类型中 `offset` 处的错误 `kind`：tsc 报告它之后仍继续解析，或在解析之后才检查。
  ///
  /// 试探表达式中的类型实参时还不知道这是不是类型，只记下第一处并继续，见
  /// [`Self::type_arguments_in_expression`]；其他位置立即报告。继续解析得到的节点不会留在 AST 中：
  /// 类型实参成立时报告这个错误，不成立时回退。
  #[cold]
  pub(super) fn defer_type_error(
    &mut self,
    offset: u32,
    kind: ParseErrorKind,
  ) -> Result<(), Failed> {
    let error = ParseError { offset, kind };
    if !self.state.attempt.is_type_arguments() {
      return Err(self.fail(error));
    }
    self.state.deferred_type_error.get_or_insert(error);
    Ok(())
  }

  /// [`Self::defer_type_error`]，继续解析得到的类型仍然完整：带恢复时只报告，类型留在 AST 中。
  #[cold]
  pub(super) fn report_type_error(
    &mut self,
    offset: u32,
    kind: ParseErrorKind,
  ) -> Result<(), Failed> {
    if self.state.attempt.is_type_arguments() {
      return self.defer_type_error(offset, kind);
    }
    self.report(ParseError { offset, kind })
  }

  /// 记下从 `start` 开始的试探失败，外层试探回退后不再重复。
  ///
  /// 试探因缺少 token 失败时，类型中仍未闭合的类型实参列表（`open_type_arguments` 在 `top` 之上的
  /// 部分）都包含出错位置。从这些 `<` 开始的表达式试探解析同样的 token、在同一处出错（表达式中还
  /// 要求 `>` 之后能接续，只会更严格），所以一并记下。没有这个记录时，`a < [b, …], a < [b, …], …`
  /// 中每个 `<` 的试探都要解析到末尾，总量是源码长度乘以嵌套层数。
  ///
  /// 内层先于外层失败，所以新位置不一定在末尾；插入时只移动位于它之内的记录。
  #[cold]
  fn remember_failed_type_arguments(&mut self, start: u32, top: usize) {
    let Scratch {
      open_type_arguments,
      failed_type_arguments,
      ..
    } = &mut self.scratch;
    for &less in std::iter::once(&start).chain(&open_type_arguments[top..]) {
      if let Err(index) = failed_type_arguments.binary_search(&less) {
        failed_type_arguments.insert(index, less);
      }
    }
  }

  /// [`Self::type_arguments_in_expression`] 的解析部分：列表之后不是可接续的单个 `>` 时返回 `None`。
  fn type_argument_list_in_expression(&mut self) -> Result<Option<NodeRange>, Failed> {
    if self.state.current_token.kind == TokenKind::LessLess {
      self.rescan_current(Rescan::LessThan)?;
    }
    self.advance()?;
    let top = self.scratch.list.len();
    loop {
      let ty = self.ts_type()?;
      self.scratch.list.push(ty);
      if self.state.current_token.kind != TokenKind::Comma {
        break;
      }
      self.advance()?;
    }
    if self.state.current_token.kind != TokenKind::Greater
      || !self.can_follow_type_arguments(self.lexer.clone())
    {
      return Ok(None);
    }
    self.advance()?;
    Ok(Some(self.flush_list(top)))
  }

  /// `token` 是否为需要后接类型的前缀：`keyof`、`unique`、`readonly`、`infer`、`asserts`、
  /// `abstract`、`typeof`、`new`、`function`（JSDoc）和 `import`。含转义的名称保守地视为前缀。
  fn is_type_operator_prefix(&self, token: Token) -> bool {
    match token.kind {
      TokenKind::Typeof | TokenKind::New | TokenKind::Function | TokenKind::Import => true,
      TokenKind::Ident => {
        token.contains_escape
          || matches!(
            token.contextual,
            Contextual::Keyof
              | Contextual::Unique
              | Contextual::Readonly
              | Contextual::Infer
              | Contextual::Asserts
              | Contextual::Abstract
          )
      }
      _ => false,
    }
  }

  /// `lexer` 之后的 token 是否一定能开始类型，对应 parser.go 的 `nextIsStartOfType` 中
  /// 不需要进一步前瞻的部分；`(` 再看一个 token（`nextIsParenthesizedOrFunctionType`）。
  /// 不确定时返回 `false`。
  fn type_follows(mut lexer: Lexer<'_, '_>) -> bool {
    let simple = |kind: TokenKind| {
      matches!(
        kind,
        TokenKind::Ident
          | TokenKind::String
          | TokenKind::Number
          | TokenKind::BigInt
          | TokenKind::NoSubstitutionTemplate
          | TokenKind::TemplateHead
          | TokenKind::LBrace
          | TokenKind::LBracket
          | TokenKind::Less
          | TokenKind::Pipe
          | TokenKind::Ampersand
          | TokenKind::New
          | TokenKind::Typeof
          | TokenKind::Void
          | TokenKind::Null
          | TokenKind::This
          | TokenKind::True
          | TokenKind::False
          | TokenKind::Star
          | TokenKind::Question
          | TokenKind::Bang
          | TokenKind::Import
          | TokenKind::Function
      )
    };
    match lexer.next() {
      Ok(token) if token.kind == TokenKind::LParen => lexer
        .next()
        .is_ok_and(|next| next.kind == TokenKind::RParen || simple(next.kind)),
      Ok(token) => simple(token.kind),
      Err(_) => false,
    }
  }

  /// 最外层的 `>` 能否结束类型实参列表：对应 `reScanGreaterThanToken` 与
  /// `canFollowTypeArgumentsInExpression`（parser.go）。`lexer` 紧接在这个 `>` 之后。
  ///
  /// `(` 与模板之后总是类型实参；`<`、`>`、`+`、`-` 之后总不是。其余 token 前有换行、是二元运算符
  /// （`isBinaryOperator`，`[~In]` 中不含 `in`），或不能开始表达式（`isStartOfExpression`）时是。
  pub(super) fn can_follow_type_arguments(&self, mut lexer: Lexer<'_, '_>) -> bool {
    if matches!(lexer.peek_byte(), Some(b'>' | b'=')) {
      return false;
    }
    let Ok(next) = lexer.next() else {
      // 不能扫描的字符不开始表达式。
      return true;
    };
    match next.kind {
      TokenKind::LParen | TokenKind::NoSubstitutionTemplate | TokenKind::TemplateHead => true,
      TokenKind::Less | TokenKind::Greater | TokenKind::Plus | TokenKind::Minus => false,
      _ if next.line_break_before => true,
      // `isBinaryOperator`：`GetBinaryOperatorPrecedence` 中的运算符，含 `as`、`satisfies`。
      TokenKind::QuestionQuestion
      | TokenKind::PipePipe
      | TokenKind::AmpersandAmpersand
      | TokenKind::Pipe
      | TokenKind::Caret
      | TokenKind::Ampersand
      | TokenKind::EqualEqual
      | TokenKind::BangEqual
      | TokenKind::EqualEqualEqual
      | TokenKind::BangEqualEqual
      | TokenKind::LessEqual
      | TokenKind::Instanceof
      | TokenKind::LessLess
      | TokenKind::Star
      | TokenKind::Slash
      | TokenKind::Percent
      | TokenKind::StarStar => true,
      TokenKind::In => !self.state.context.contains(Context::DISALLOW_IN),
      // 名称开始表达式；转义的 `as`、`satisfies` 在 tsc 中仍是关键字（另报 TS1260）。
      TokenKind::Ident => {
        matches!(next.contextual, Contextual::As | Contextual::Satisfies)
          || (next.contains_escape && {
            let text = self.ast.source_text(next.span);
            decoded_name_is(text, "as") || decoded_name_is(text, "satisfies")
          })
      }
      // `import` 只在后接 `(`、`<`、`.` 时开始表达式（`isStartOfLeftHandSideExpression`）。
      TokenKind::Import => !lexer.next().is_ok_and(|after| {
        matches!(
          after.kind,
          TokenKind::LParen | TokenKind::Less | TokenKind::LessLess | TokenKind::Dot
        )
      }),
      // `isStartOfExpression` 中的其余 token：`b < c > d` 是两个比较。
      TokenKind::String
      | TokenKind::Number
      | TokenKind::BigInt
      | TokenKind::LBracket
      | TokenKind::LBrace
      | TokenKind::Function
      | TokenKind::Class
      | TokenKind::At
      | TokenKind::New
      | TokenKind::SlashEqual
      | TokenKind::This
      | TokenKind::Super
      | TokenKind::Null
      | TokenKind::True
      | TokenKind::False
      | TokenKind::PlusPlus
      | TokenKind::MinusMinus
      | TokenKind::Bang
      | TokenKind::Tilde
      | TokenKind::Delete
      | TokenKind::Typeof
      | TokenKind::Void
      | TokenKind::Await
      | TokenKind::Yield
      | TokenKind::PrivateName => false,
      // 不能开始表达式的 token：`;`、`)`、`,`、`.`、`?.`、`=`、保留字、输入结束等。
      _ => true,
    }
  }

  /// 当前的 `interface` 是否开始一个接口声明。
  ///
  /// 对应 TypeScript main 的 `isStartOfDeclaration` 对 `interface` 的前瞻。
  /// 同一行紧跟标识符才进入接口声明分支，接口名随后按严格的标识符规则校验。
  ///
  /// parser.go 的 `nextTokenIsIdentifierOnSameLine` 调用 `isIdentifier()`，后者忽略严格模式，
  /// 只在 [Yield]/[Await] 上下文中排除 `yield`/`await`。这里把 `yield`、`await` 都放进来，
  /// 由接口名的 `validate_name` 按上下文拒绝：`interface yield {}` 在名称处报 TS1212
  /// （binder.go 的 `checkContextualIdentifier`）；Module 顶层的 `await` 也在名称处报错，
  /// 与 `reparseTopLevelAwait` 在 [Await] 上下文中重新解析后的位置一致。
  pub(super) fn at_interface_declaration(&self) -> Result<bool, Failed> {
    if !self.is_ts() || !self.at_contextual(Contextual::Interface) {
      return Ok(false);
    }
    let next = self.peek_token()?;
    Ok(
      matches!(
        next.kind,
        TokenKind::Ident | TokenKind::Yield | TokenKind::Await
      ) && !next.line_break_before,
    )
  }

  /// 调用前须由 [`Self::at_interface_declaration`] 确认当前位置是接口声明（parser.go
  /// `parseInterfaceDeclaration`）。声明从 `start` 开始，`declare` 表示带 `declare` 修饰符（`start`
  /// 位于 `declare`）。
  pub(super) fn interface_declaration(
    &mut self,
    start: u32,
    declare: bool,
  ) -> Result<NodeId, Failed> {
    self.advance()?;
    let name = self.identifier(NameRole::TypeBinding)?;
    let type_parameters = self.optional_type_parameters(TypeParameterOwner::Declaration)?;
    let extends = if self.state.current_token.kind == TokenKind::Extends {
      Some(self.heritage_clause()?)
    } else {
      None
    };
    // parser.go `parseHeritageClauses` 接受任意多个 `extends` 与 `implements` 子句，
    // grammarchecks.go `checkGrammarInterfaceDeclaration` 拒绝重复的 `extends`（TS1172）与
    // `implements`（TS1176）。AST 没有位置存放它们，带恢复时丢弃。
    loop {
      match self.state.current_token.kind {
        TokenKind::Extends if extends.is_some() => {
          self.report_here(ParseErrorKind::DuplicateHeritageClause)?;
        }
        TokenKind::Ident if self.at_contextual(Contextual::Implements) => {
          self.report_here(ParseErrorKind::InterfaceImplements)?;
        }
        _ => break,
      }
      self.discard(Self::heritage_clause)?;
    }
    let members = self.type_members(TypeMemberOwner::Interface)?;
    Ok(self.finish(
      start,
      NodeData::InterfaceDeclaration {
        name,
        type_parameters,
        extends,
        members,
        declare,
      },
    ))
  }

  /// 接口的 `extends` 子句或 class 的 `implements` 子句，当前 token 是这个关键字（parser.go
  /// `parseHeritageClause`）。空列表与尾逗号由 grammarchecks.go `checkGrammarHeritageClause` 拒绝
  /// （TS1097、TS1009）。
  pub(super) fn heritage_clause(&mut self) -> Result<NodeId, Failed> {
    let start = self.state.current_token.span.start;
    self.advance()?;
    let top = self.scratch.list.len();
    let mut comma = None;
    loop {
      let token = self.state.current_token;
      if token.kind == TokenKind::LBrace && !self.at_heritage_object()? {
        let offset = comma.unwrap_or(token.span.start);
        self.report(ParseError {
          offset,
          kind: ParseErrorKind::InvalidHeritageList,
        })?;
        break;
      }
      let element = self.heritage_element()?;
      self.scratch.list.push(element);
      let token = self.state.current_token;
      match token.kind {
        TokenKind::Comma => {
          comma = Some(token.span.start);
          self.advance()?;
        }
        TokenKind::LBrace | TokenKind::Extends | TokenKind::Eof => break,
        TokenKind::Ident if self.at_contextual(Contextual::Implements) => break,
        found => {
          return Err(self.error(ParseErrorKind::UnexpectedToken {
            expected: TokenKind::LBrace,
            found,
          }));
        }
      }
    }
    let types = self.flush_list(top);
    Ok(self.finish(start, NodeData::HeritageClause { types }))
  }

  /// [`Self::heritage_clause`] 的一项（parser.go `parseTypeHeritageClauseElement`）：LeftHandSideExpression
  /// 加可选的类型实参。名称与 `a.b.c` 是 TypeReference，其他表达式保留原样，它们只有 checker.go 的普通
  /// 诊断（TS2499、TS2500）。
  ///
  /// 几乎总是名称，所以先按类型引用解析，之后还有后缀（调用、`!`、`?.` 等）时再把名称原地改写为成员
  /// 访问，不回退重读。
  fn heritage_element(&mut self) -> Result<NodeId, Failed> {
    let token = self.state.current_token;
    let start = token.span.start;
    let is_name = match token.kind {
      // `async function` 是函数表达式。
      TokenKind::Ident if token.contextual == Contextual::Async => {
        self.peek_token()?.kind != TokenKind::Function
      }
      TokenKind::Ident | TokenKind::Yield | TokenKind::Await => true,
      _ => false,
    };
    if !is_name {
      return self.heritage_expression();
    }
    let mut name = self.identifier(NameRole::Reference)?;
    if self.state.current_token.kind == TokenKind::Dot {
      name = self.entity_name_rest(name, EntityName::Query)?;
    }
    let less = self.state.current_token.span.start;
    let type_arguments = self.heritage_type_arguments()?;
    let ends = match self.state.current_token.kind {
      TokenKind::Comma | TokenKind::LBrace | TokenKind::Extends | TokenKind::Eof => true,
      _ => self.at_contextual(Contextual::Implements),
    };
    if ends && !self.has_private_name(name) {
      let type_arguments = match type_arguments {
        Some(type_arguments) => type_arguments,
        None => self.ast.add_children(&[]),
      };
      return Ok(self.finish(
        start,
        NodeData::TypeReference {
          name,
          type_arguments,
        },
      ));
    }
    self.heritage_name_suffixes(name, less, type_arguments)
  }

  /// 名称 `name`（与它在 `less` 处的类型实参）不是类型引用时，改写为表达式并接上其余后缀。
  #[cold]
  #[inline(never)]
  fn heritage_name_suffixes(
    &mut self,
    name: NodeId,
    less: u32,
    type_arguments: Option<NodeRange>,
  ) -> Result<NodeId, Failed> {
    self.state.facts.heritage_expressions = true;
    let mut entity = name;
    while let NodeData::QualifiedName { left, right } = self.ast.data(entity) {
      self.ast.set_data(
        entity,
        NodeData::StaticMemberExpression {
          object: left,
          property: right,
          optional: false,
        },
      );
      entity = left;
    }
    let mut expression = name;
    if let Some(type_arguments) = type_arguments {
      expression = self.with_type_arguments(name, type_arguments);
      // 类型实参之后不能接续时（`canFollowTypeArgumentsInExpression`），tsc 把它们当作这一项的末尾。
      let after = self.lexer.at_offset(self.state.prev_token_end as usize);
      if !self.can_follow_type_arguments(after) {
        return Ok(expression);
      }
      self.check_instantiation_access(less)?;
    }
    let expression = self.with_nesting_depth(|parser| parser.member_suffixes(expression))?;
    self.heritage_expression_rest(expression)
  }

  /// 不以名称开头的一项，例如 `this`、`(a)`、`class {}`。
  #[cold]
  #[inline(never)]
  fn heritage_expression(&mut self) -> Result<NodeId, Failed> {
    self.state.facts.heritage_expressions = true;
    // parser.go `isStartOfLeftHandSideExpression` 不含装饰器与 JSX。
    if matches!(
      self.state.current_token.kind,
      TokenKind::At | TokenKind::Less
    ) {
      return Err(self.error(ParseErrorKind::ExpectedExpression));
    }
    let expression = self.with_nesting_depth(Self::left_hand_side)?;
    self.heritage_expression_rest(expression)
  }

  /// heritage 子句中 `expression` 之后的类型实参（parser.go `parseExpressionWithTypeArguments`）。
  pub(super) fn heritage_expression_rest(&mut self, expression: NodeId) -> Result<NodeId, Failed> {
    Ok(match self.heritage_type_arguments()? {
      Some(type_arguments) => self.with_type_arguments(expression, type_arguments),
      None => expression,
    })
  }

  /// parser.go `parseTypeArguments`：`<` 之前可以换行。
  #[inline]
  fn heritage_type_arguments(&mut self) -> Result<Option<NodeRange>, Failed> {
    match self.state.current_token.kind {
      TokenKind::Less => {}
      TokenKind::LessLess => self.rescan_current(Rescan::LessThan)?,
      _ => return Ok(None),
    }
    self.type_arguments().map(Some)
  }

  /// 实体名 `name` 中是否有私有名称（`a.#b`）：它不能作类型引用
  /// （`isValidHeritageTypeReferenceExpression`）。
  fn has_private_name(&self, mut name: NodeId) -> bool {
    while let NodeData::QualifiedName { left, right } = self.ast.data(name) {
      if matches!(self.ast.data(right), NodeData::PrivateIdentifier { .. }) {
        return true;
      }
      name = left;
    }
    false
  }

  /// heritage 列表中的 `{` 是否开始对象字面量（parser.go `isValidHeritageClauseObjectLiteral`）：
  /// `{}` 只有在之后还是列表或 `{` 时才是，否则是接口或 class 的体。
  #[cold]
  fn at_heritage_object(&self) -> Result<bool, Failed> {
    let mut lexer = self.lexer.clone();
    if lexer.next().map_err(|error| self.fail(error))?.kind != TokenKind::RBrace {
      return Ok(true);
    }
    let next = lexer.next().map_err(|error| self.fail(error))?;
    Ok(
      matches!(
        next.kind,
        TokenKind::Comma | TokenKind::LBrace | TokenKind::Extends
      ) || next.contextual == Contextual::Implements,
    )
  }
}

/// `kind` 是否为 lexer 扫描 token 时的错误。
///
/// 试探类型实参时遇到这样的错误就回退：按表达式重新解析会在同一处再报一次，除非它在 TSX 的 JSX
/// 文本中，如 `a < <p>#</p>`，这时源码合法。tsc 的 scanner 报告后继续，类型列表同样到此为止
/// （`scanInvalidCharacter` 得到 `KindUnknown`），或者得到类型实参而保留这个诊断。
fn is_token_error(kind: ParseErrorKind) -> bool {
  use ParseErrorKind::{
    ExpectedDigit, ExpectedUnicodeEscape, IdentifierStartAfterNumericLiteral,
    InvalidBracedUnicodeEscape, InvalidCharacter, InvalidFourDigitUnicodeEscape, InvalidHexEscape,
    InvalidIdentifierCodePoint, InvalidIdentifierPart, InvalidIdentifierStart,
    InvalidNumericSeparator, InvalidUnicodeEscape, NewlineInStringLiteral, ShortUnicodeEscape,
    UnicodeEscapeOutOfRange, UnterminatedBlockComment, UnterminatedEscape, UnterminatedString,
    UnterminatedTemplate,
  };
  matches!(
    kind,
    ExpectedDigit
      | ExpectedUnicodeEscape
      | IdentifierStartAfterNumericLiteral
      | InvalidBracedUnicodeEscape
      | InvalidCharacter { .. }
      | InvalidFourDigitUnicodeEscape
      | InvalidHexEscape
      | InvalidIdentifierCodePoint
      | InvalidIdentifierPart { .. }
      | InvalidIdentifierStart { .. }
      | InvalidNumericSeparator
      | InvalidUnicodeEscape
      | NewlineInStringLiteral
      | ShortUnicodeEscape
      | UnicodeEscapeOutOfRange
      | UnterminatedBlockComment
      | UnterminatedEscape
      | UnterminatedString
      | UnterminatedTemplate
  )
}
