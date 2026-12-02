use super::{
  Context, NameRole, ParseError, ParseErrorKind, Parser, TokenKind, UnsupportedSyntax,
  is_name_token,
};
use crate::ast::{KeywordTypeKind, NodeData, NodeId};
use crate::parser::Token;
use crate::parser::identifier::Contextual;
use crate::parser::lexer::Lexer;

/// [`Parser::may_start_type_arguments_in_expression`] 最多前瞻的 token 数。
///
/// 每个 `<` 的前瞻代价因此有固定上限，`a < b < c < …` 这样的长链仍是线性的；超过上限时
/// 保守地报尚未支持。常见的比较 `i < n;` 只需前瞻 2 个 token。
const TYPE_ARGUMENT_LOOKAHEAD: usize = 32;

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

/// 前瞻中尚未闭合的括号。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Open {
  Paren,
  Bracket,
  Brace,
  Angle,
}

impl<const CHECK: bool> Parser<'_, '_, CHECK> {
  /// 当前的 `<` 或 `<<` 是否可能开始类型实参列表；返回 `false` 时它一定是二元运算符。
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
  /// 其余情况（类型语法、超出前瞻上限、lexer 报错）返回 `true`，由调用方报尚未支持。
  pub(super) fn may_start_type_arguments_in_expression(&self) -> bool {
    let mut lexer = self.lexer.clone();
    let mut stack = [Open::Angle; 2 * TYPE_ARGUMENT_LOOKAHEAD];
    // `<<` 中的第二个 `<` 开始第一个类型实参，即泛型函数类型 `<T>(…) => …` 的类型参数。
    // `<<` 中的第二个 `<` 开始第一个类型实参，即泛型函数类型 `<T>(…) => …` 的类型参数。
    let mut depth = usize::from(self.state.current_token.kind == TokenKind::LessLess);
    // 栈中 `(`、`[`、`{` 的个数；为 0 时尚未闭合的只有 `<`。
    let mut non_angle = 0;
    // 最外层上一个 token 是否结束了一个完整的类型，如 `b`、`b[]`、`(b)`、`b<c>`。
    let mut after_type = false;
    let mut after_dot = false;
    for _ in 0..TYPE_ARGUMENT_LOOKAHEAD {
      let Ok(token) = lexer.next() else {
        return true;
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
          return false;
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
          TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace | TokenKind::Greater => {
            let open = match kind {
              TokenKind::RParen => Open::Paren,
              TokenKind::RBracket => Open::Bracket,
              TokenKind::RBrace => Open::Brace,
              _ => Open::Angle,
            };
            if stack[depth - 1] != open {
              return true;
            }
            depth -= 1;
            if open != Open::Angle {
              non_angle -= 1;
            }
            None
          }
          // 类型中只有计算属性名含表达式；其中的正则字面量可能被 lexer 切错，不再继续判断。
          // 模板字面量类型的 `${` 之后，克隆的 lexer 不会重扫 `}`，同样停下。
          TokenKind::Slash | TokenKind::SlashEqual | TokenKind::TemplateHead => return true,
          // 缺少右括号时 tsc 同样找不到 `>`。
          TokenKind::Eof => return false,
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
          return true;
        }
        after_dot = false;
        after_type = true;
        continue;
      }

      match kind {
        TokenKind::Greater => return self.can_follow_type_arguments(lexer),
        TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => {
          stack[0] = match kind {
            TokenKind::LParen => Open::Paren,
            TokenKind::LBracket => Open::Bracket,
            _ => Open::Brace,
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
          return !after_type || (!token.line_break_before && !Self::type_follows(lexer));
        }
        // 在类型开头时分别是负数字面量类型、JSDoc 的 `*` 和 `?`（`parseNonArrayType` 把 `??`
        // 重新扫描成 `?`）；在完整类型之后不能延续类型。
        TokenKind::Minus | TokenKind::Star | TokenKind::QuestionQuestion => return !after_type,
        // 类型开头的 `!` 是 JSDoc 前缀（`parseJSDocNonNullableType`），之后还需要一个类型；完整
        // 类型之后同一行的 `!` 是 JSDoc 后缀 `T!`（`parsePostfixTypeOrHigher`），类型仍然完整。
        // 换行后的 `!` 不延续类型，列表在此结束，随后缺少 `>`。
        TokenKind::Bang => {
          if after_type && token.line_break_before {
            return false;
          }
        }
        // 条件类型、`infer X extends Y` 和函数类型都需要真正解析类型才能判断。
        TokenKind::Extends | TokenKind::Arrow => return true,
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
            return false;
          }
          after_type = !self.is_type_operator_prefix(token);
        }
        kind if cannot_continue_type(kind) => return false,
        _ => return true,
      }
    }
    true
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
  fn type_follows(mut lexer: Lexer<'_>) -> bool {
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
  /// `canFollowTypeArgumentsInExpression`。`lexer` 紧接在这个 `>` 之后。
  fn can_follow_type_arguments(&self, mut lexer: Lexer<'_>) -> bool {
    if matches!(lexer.peek_byte(), Some(b'>' | b'=')) {
      return false;
    }
    let Ok(next) = lexer.next() else {
      // `@` 等尚不能扫描的 token
      return true;
    };
    match next.kind {
      // `f<T>(…)` 与带类型实参的标签模板 `` f<T>`…` ``。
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
      | TokenKind::In
      | TokenKind::Instanceof
      | TokenKind::LessLess
      | TokenKind::Star
      | TokenKind::Slash
      | TokenKind::Percent
      | TokenKind::StarStar => true,
      TokenKind::Ident => {
        next.contains_escape || matches!(next.contextual, Contextual::As | Contextual::Satisfies)
      }
      // `isStartOfExpression` 中不需要再前瞻的 token：`b < c > d` 是两个比较。
      TokenKind::String
      | TokenKind::Number
      | TokenKind::BigInt
      | TokenKind::LBracket
      | TokenKind::LBrace
      | TokenKind::Function
      | TokenKind::Class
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
      | TokenKind::Void => false,
      // 其余 token 不能开始表达式（`;`、`)`、`,`、输入结束等），或需要更多前瞻（`import`、
      // 上下文中的 `await`、`yield`）。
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
  pub(super) fn at_interface_declaration(&self) -> Result<bool, ParseError> {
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

  /// 调用前须由 [`Self::at_interface_declaration`] 确认当前位置是接口声明。
  pub(super) fn interface_declaration(&mut self) -> Result<NodeId, ParseError> {
    let start = self.state.current_token.span.start;
    self.advance()?;
    let name = self.identifier(NameRole::TypeBinding)?;
    // parser.go 的 `parseInterfaceDeclaration` 调用 `parseTypeParameters`。
    if self.state.current_token.kind == TokenKind::Less {
      return Err(self.unsupported(UnsupportedSyntax::TypeParameters));
    }
    if self.state.current_token.kind == TokenKind::Extends {
      return Err(self.unsupported(UnsupportedSyntax::InterfaceHeritage));
    }
    self.expect(TokenKind::LBrace)?;
    let top = self.scratch.list.len();
    while !matches!(
      self.state.current_token.kind,
      TokenKind::RBrace | TokenKind::Eof
    ) {
      let member = self.property_signature()?;
      self.scratch.list.push(member);
    }
    self.expect(TokenKind::RBrace)?;
    let members = self.flush_list(top);
    Ok(self.finish(start, NodeData::InterfaceDeclaration { name, members }))
  }

  fn property_signature(&mut self) -> Result<NodeId, ParseError> {
    // 字符串或数字属性名、调用签名、计算属性名或索引签名
    if matches!(
      self.state.current_token.kind,
      TokenKind::String
        | TokenKind::Number
        | TokenKind::BigInt
        | TokenKind::LParen
        | TokenKind::LBracket
    ) {
      return Err(self.unsupported(UnsupportedSyntax::TypeMember(self.state.current_token.kind)));
    }
    let name = self.identifier(NameRole::IdentifierName)?;
    let token = self.state.current_token;
    // 没有类型注解的属性、方法签名、可选成员 `a?`、`readonly` 等修饰符后的名称，
    // 或靠换行分隔的下一个成员
    if token.kind != TokenKind::Colon
      && token.kind != TokenKind::Eof
      && (token.line_break_before
        || is_name_token(token.kind)
        || matches!(
          token.kind,
          TokenKind::RBrace
            | TokenKind::Semi
            | TokenKind::Comma
            | TokenKind::LParen
            | TokenKind::Question
        ))
    {
      return Err(self.unsupported(UnsupportedSyntax::TypeMember(token.kind)));
    }
    self.expect(TokenKind::Colon)?;
    let ty = self.ts_type()?;
    // 联合与交叉类型；parser.go 的 parseUnionOrIntersectionType 不限制运算符前的换行，
    // 所以必须先于换行判断
    if matches!(
      self.state.current_token.kind,
      TokenKind::Pipe | TokenKind::Ampersand
    ) {
      return Err(self.unsupported(UnsupportedSyntax::Type));
    }
    // 显式的分隔符计入成员；靠 `}`、源码末尾或换行分隔时成员结束于类型。
    match self.state.current_token.kind {
      TokenKind::Comma | TokenKind::Semi => self.advance()?,
      TokenKind::RBrace | TokenKind::Eof => {}
      _ if self.state.current_token.line_break_before => {}
      // 同一行的 `extends` 开始条件类型 `A extends B ? C : D`
      TokenKind::Extends => return Err(self.unsupported(UnsupportedSyntax::ConditionalType)),
      _ => return Err(self.error(ParseErrorKind::ExpectedMemberSeparator)),
    }
    Ok(self.finish(
      self.ast.span(name).start,
      NodeData::PropertySignature { name, ty },
    ))
  }

  /// 解析一个类型，目前只支持 `string`、`number`、`boolean` 关键字类型。
  ///
  /// 与 [`Self::at_contextual`] 一样按 lexer 的分类判断，含转义的拼写不算关键字类型。
  fn ts_type(&mut self) -> Result<NodeId, ParseError> {
    let span = self.state.current_token.span;
    let kind = match self.state.current_token.contextual {
      Contextual::String => KeywordTypeKind::String,
      Contextual::Number => KeywordTypeKind::Number,
      Contextual::Boolean => KeywordTypeKind::Boolean,
      _ if self.can_start_type()? => return Err(self.unsupported(UnsupportedSyntax::Type)),
      _ => return Err(self.error(ParseErrorKind::ExpectedType)),
    };
    self.advance()?;
    // parser.go 的 parseNonArrayType：关键字后紧跟 `.` 时（不论换行）按限定名的类型引用解析，
    // 如 `string.x`；parsePostfixTypeOrHigher：同一行的 `[` 开始数组类型或索引访问类型。
    // 换行后的 `[` 不延续类型，而是开始下一个成员。
    let token = self.state.current_token;
    if token.kind == TokenKind::Dot
      || (token.kind == TokenKind::LBracket && !token.line_break_before)
    {
      return Err(self.unsupported(UnsupportedSyntax::Type));
    }
    Ok(self.ast.add_node(NodeData::KeywordType { kind }, span))
  }

  /// 当前 token 能否开始一个合法类型，用于区分“尚未支持”和“缺少类型”。
  ///
  /// 对应 TypeScript main `tsc/internal/parser/parser.go` 的 `isStartOfType(inStartOfParameter = false)`
  /// 中 lexer 已能识别的部分：`*` 是 JSDoc 类型的开头，main 无条件接受；`await`、`yield` 按
  /// `isIdentifier` 处理，只在对应的保留上下文中不能开始类型。
  ///
  /// `??` 不在 `isStartOfType` 中，但 `parseNonArrayType` 把它重新扫描成 JSDoc 的前缀 `?`，
  /// 因此也按类型开头处理。
  ///
  /// 简化：`(` 不做括号类型或函数类型的前瞻，一律视为类型开头。这样只会把个别缺少类型的输入
  /// 报成“尚未支持”，不会把合法类型报成语法错误。
  fn can_start_type(&self) -> Result<bool, ParseError> {
    Ok(match self.state.current_token.kind {
      TokenKind::Ident
      | TokenKind::String
      | TokenKind::Number
      | TokenKind::BigInt
      // 模板字面量类型
      | TokenKind::NoSubstitutionTemplate
      | TokenKind::TemplateHead
      | TokenKind::LBrace
      | TokenKind::LParen
      | TokenKind::LBracket
      // 泛型函数类型 `<T>() => T`
      | TokenKind::Less
      | TokenKind::Void
      | TokenKind::Null
      | TokenKind::This
      | TokenKind::Typeof
      | TokenKind::New
      | TokenKind::True
      | TokenKind::False
      | TokenKind::Function
      | TokenKind::Import
      | TokenKind::Star
      | TokenKind::Pipe
      | TokenKind::Ampersand
      | TokenKind::Question
      // JSDoc 的 `!T`
      | TokenKind::Bang
      | TokenKind::QuestionQuestion => true,
      TokenKind::Await => !self.state.context.await_reserved(),
      TokenKind::Yield => !self.state.context.contains(Context::YIELD),
      // 负数字面量类型，如 `-1`、`-1n`（parser.go `nextTokenIsNumericOrBigIntLiteral`）
      TokenKind::Minus => matches!(
        self.peek_token()?.kind,
        TokenKind::Number | TokenKind::BigInt
      ),
      _ => false,
    })
  }
}
