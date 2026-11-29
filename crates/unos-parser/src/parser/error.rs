use super::token_kind::TokenKind;
use std::fmt;

/// 解析诊断的种类。
///
/// 变体分三类：
/// - 实现上限：[`Self::SourceTooLarge`]、[`Self::NestingTooDeep`]。
/// - 语法错误：输入确实违反 ECMAScript 规范或 TypeScript 的语法规则，包括早期错误。
/// - 尚未支持：[`Self::Unsupported`]，输入用到了尚未实现的语法，解析器没有判断它是否合法。
///
/// 只有第二类的 [`Self::is_syntax_error`] 返回 `true`。统计一致性测试时，其余两类的拒绝
/// 不能算作“正确拒绝”。
#[derive(Debug, PartialEq, Eq)]
pub enum ParseErrorKind {
  /// 源码超过 `u32::MAX` 字节。
  SourceTooLarge,
  /// 表达式嵌套超过 [`ParseOptions::max_nesting_depth`](crate::ParseOptions::max_nesting_depth)；`limit` 是本次解析使用的上限。
  NestingTooDeep { limit: u32 },

  /// 块注释没有闭合。
  UnterminatedBlockComment,
  /// 不能开始任何 token 的字符，例如控制字符、不属于标识符或空白的 Unicode 字符，
  /// 以及后面不是标识符的 `#`。
  InvalidCharacter { character: char },
  /// 标识符中的反斜杠后面不是 `u`。
  ExpectedUnicodeEscape,
  /// 标识符中的 `\u` 后面不是恰好四个十六进制数字。
  InvalidFourDigitUnicodeEscape,
  /// 标识符中的 `\u{...}` 格式错误。
  InvalidBracedUnicodeEscape,
  /// 标识符转义表示的码点超出范围或是代理码点。
  InvalidIdentifierCodePoint,
  /// 转义得到的字符不能作为标识符的首字符。
  InvalidIdentifierStart { character: char },
  /// 转义得到的字符不能出现在标识符中。
  InvalidIdentifierPart { character: char },
  /// 数字字面量后紧跟 IdentifierStart 或十进制数字，例如 `123abc`、`0b12`（ES2026 §12.9.3）。
  IdentifierStartAfterNumericLiteral,
  /// 数字分隔符 `_` 不在两位数字之间，例如 `1_`、`1__0`、`0_1`、`1_.5`、`0x_1`（ES2026 §12.9.3
  /// NumericLiteralSeparator；tsc 的 TS6188、TS6189）；位置是这个 `_`。
  InvalidNumericSeparator,
  /// 数字字面量的进制前缀、指数标记后缺少数字，例如 `0x`、`0b2`、`1e`、`1e+`（ES2026 §12.9.3；
  /// tsc 的 TS1124、TS1125、TS1177、TS1178）；位置是应出现数字的地方。
  ExpectedDigit,
  /// 字符串中的 `\uXXXX` 不足四位、或 `\u{...}` 缺少 `}` 就遇到了引号、换行或源码末尾
  /// （tsc 的 TS1125、TS1199）。
  ShortUnicodeEscape,
  /// 字符串中的 `\u` 转义出现了非十六进制字符，或 `\u{}` 中没有数字（ES2026 §12.9.4）。
  InvalidUnicodeEscape,
  /// 字符串中的 `\u{...}` 超过 0x10FFFF（ES2026 §12.9.4.1；tsc 的 TS1198）。
  UnicodeEscapeOutOfRange,
  /// 字符串中的 `\x` 后面不是恰好两个十六进制数字（ES2026 §12.9.4 HexEscapeSequence；
  /// tsc 的 TS1125）。
  InvalidHexEscape,
  /// 反斜杠位于源码末尾。
  UnterminatedEscape,
  /// 字符串中出现了 LF 或 CR。
  NewlineInStringLiteral,
  /// 字符串没有闭合。
  UnterminatedString,

  /// 当前位置只能是 `expected`，实际遇到了 `found`。
  UnexpectedToken {
    expected: TokenKind,
    found: TokenKind,
  },
  /// 当前位置缺少表达式。
  ExpectedExpression,
  /// 成员访问的 `.` 之后缺少属性名。
  ExpectedPropertyName,
  /// 当前位置缺少类型。
  ExpectedType,
  /// 接口属性后缺少分隔符。
  ExpectedMemberSeparator,
  /// 函数体在源码末尾仍未闭合。
  UnterminatedFunctionBody,
  /// `return` 出现在函数体之外。
  ReturnOutsideFunction,
  /// 未加括号的一元表达式作为 `**` 的左操作数。
  UnaryBeforeExponentiation,
  /// `??` 与 `||` 或 `&&` 混用而没有加括号；位置是冲突的操作数。
  MixedNullishCoalescing,
  /// `++`、`--` 的操作数不是可以赋值的目标。
  InvalidUpdateTarget,
  /// 赋值运算符的左侧不是可以赋值的目标，或根本不是 LeftHandSideExpression
  /// （如 `1 = 2`、`a + b = c`）；位置是左侧的起点。
  InvalidAssignmentTarget,
  /// 保留字用作名称。
  ReservedWordAsIdentifier { name: String },
  /// 参数重名：严格模式代码中的函数，以及任何箭头函数（ES2026 §15.2.1、§15.3.1 的
  /// UniqueFormalParameters）。
  DuplicateParameter { name: String },
  /// 严格模式下用 `eval` 或 `arguments` 作绑定名。
  RestrictedBindingIdentifier { name: String },
  /// 严格模式下更新 `eval` 或 `arguments`。
  RestrictedUpdateIdentifier { name: String },
  /// 严格模式下给 `eval` 或 `arguments` 赋值。
  RestrictedAssignmentIdentifier { name: String },
  /// 严格模式下 `delete` 的操作数是标识符引用（ES2026 §13.5.1.1；tsc 的 TS1102）。
  DeleteOfIdentifier { name: String },
  /// 不带标签的 `break` 不在循环内（ES2026 §14.9.1；tsc 的 TS1105）。
  BreakOutsideIteration,
  /// 不带标签的 `continue` 不在循环内（ES2026 §14.8.1；tsc 的 TS1104）。
  ContinueOutsideIteration,
  /// 外层已有同名的标签（ES2026 §14.13.1 ContainsDuplicateLabels；tsc 的 TS1114）；位置是
  /// 内层的标签。按解码后的名称比较，不跨越函数边界。
  DuplicateLabel { name: String },
  /// `break label` 的标签不在外层（ES2026 §14.9.1 ContainsUndefinedBreakTarget；tsc 的 TS1116、
  /// TS1107）；位置是 `break`。
  UndefinedBreakTarget,
  /// `continue label` 的标签不在外层，或不是循环的标签（ES2026 §14.8.1
  /// ContainsUndefinedContinueTarget；tsc 的 TS1115、TS1107）；位置是 `continue`。
  UndefinedContinueTarget,
  /// TypeScript 中标签语句的体是声明或 `var` 语句（tsc binder 的
  /// `checkStrictModeLabeledStatement` 报 TS1344）；位置是直接标记该声明的标签。
  LabelNotAllowedHere,
  /// `switch` 中出现第二个 `default` 子句（ES2026 §14.12 CaseBlock 至多一个 DefaultClause；tsc
  /// checker 的 `checkSwitchStatement` 报 TS1113）；位置是第二个 `default`。
  DuplicateDefaultClause,
  /// `try` 块之后既没有 `catch` 也没有 `finally`（ES2026 §14.15；tsc `parseTryStatement` 的
  /// TS1472）；位置是 `try` 块之后的 token。
  MissingCatchOrFinally,
  /// `throw` 与表达式之间换行（ES2026 §14.14 `[no LineTerminator here]`；tsc 的 TS1142）；
  /// 位置是 `throw` 的结束处。
  LineBreakAfterThrow,
  /// 严格模式代码中的 `with` 语句（ES2026 §14.11.1）；TypeScript 中总是报告（tsc binder 的
  /// `checkStrictModeWithStatement` 报 TS1101）。位置是 `with`。
  WithInStrictMode,
  /// 声明出现在只允许 Statement 的位置，例如 `if (a) const x = 1;`、`while (a) class C {}`
  /// （ES2026 §14 Statement 不含声明；tsc 的 TS1156）。
  DeclarationInStatementPosition,
  /// 同一作用域中的名称重复声明，且至少一处是 `let`、`const` 或 Module 顶层函数这类词法声明
  /// （ES2026 §14.2.1、§15.2.1、§16.1.1、§16.2.1.1）；位置是冲突中靠后的绑定名。
  /// 一般只在 JavaScript 模式下报告：tsc 的 TS2451、TS2300 来自 binder 的符号表，不是语法诊断。
  /// 例外是 catch 块直接声明的 `let`、`const` 与 catch 参数同名（ES2026 §14.15.1），tsc 的
  /// `checkCatchClause` 用 `grammarErrorOnNode` 报 TS2492，两种模式都报告。
  Redeclaration { name: String },
  /// `let` 或 `const` 声明的绑定名是 `let`（ES2026 §14.3.1.1；tsc 的 TS2480）。
  LetInLexicalBinding,
  /// `const` 声明缺少初始化（ES2026 §14.3.1.1；tsc 的 TS1155）；位置是绑定名。
  MissingConstInitializer,
  /// for-in/of 的头部声明了多个变量（ES2026 §14.7.5 只允许一个 ForBinding；tsc 的 TS1091、
  /// TS1188）；位置是第二个声明符。
  ForInOfMultipleDeclarations,
  /// for-in/of 的头部声明带初始化（ES2026 §14.7.5；tsc 的 TS1189、TS1190）；位置是绑定名。
  /// 非严格 JavaScript 中 `for (var x = a in b)` 属于 Annex B.3.5，报尚未支持。
  ForInOfInitializer,
  /// for-of 的左侧表达式以 `let` 开头（ES2026 §14.7.5 `[lookahead ∉ { let, async of }]`）；
  /// 位置是左侧的起点。
  ForOfLeftStartsWithLet,
  /// for-of 的左侧是标识符 `async`（ES2026 §14.7.5 的同一前瞻限制；tsc checker
  /// `checkGrammarForInOrForOfStatement` 的 TS1106）；位置是 `async`。
  ForOfLeftIsAsync,
  /// 箭头函数的 `=>` 之前换行（ES2026 §15.3、§15.9 的 `[no LineTerminator here]`；tsc checker
  /// `checkGrammarArrowFunction` 的 TS1200）；位置是 `=>`。
  LineTerminatorBeforeArrow,
  /// `=>` 之前的括号内容或 `async (…)` 的实参不能作箭头函数的参数，例如 `((a)) => 1`、
  /// `(a.b) => 1`（ES2026 §15.3.1、§15.9.1：cover 必须覆盖 ArrowFormalParameters）；
  /// 位置是那一项的起点。
  InvalidArrowParameter,
  /// 对象字面量中的 CoverInitializedName `{ a = 1 }` 没有成为解构模式（ES2026 §13.2.5.1；
  /// tsc checker `checkGrammarObjectLiteralExpression` 的 TS1312）；位置是 `=`。
  CoverInitializedName,
  /// 对象字面量中有两个 `__proto__: value` 形式的属性（ES2026 §13.2.5.1）；位置是第二个属性名。
  /// 对象字面量成为解构模式时不适用。
  DuplicateProto,
  /// TypeScript：对象字面量中两个同名的属性赋值（tsc `checkGrammarObjectLiteralExpression` 的
  /// TS1117）；位置是后一个属性名。
  DuplicateObjectProperty,
  /// TypeScript：对象字面量中两个同名的方法（同一函数的 TS2300）；位置是后一个方法名。
  DuplicateObjectMethod,
  /// TypeScript：对象字面量中同名的两个 getter 或两个 setter（同一函数的 TS1118）；位置是后一个名称。
  DuplicateObjectAccessor,
  /// TypeScript：对象字面量中同名的访问器与属性或方法（同一函数的 TS1119）；位置是后一个名称。
  ObjectPropertyAndAccessor,
  /// 解构赋值模式中的目标不能被赋值，例如 `[a + b] = c`、`[f()] = c`、`({ a() {} } = b)`
  /// （ES2026 §13.15.5.1 要求 AssignmentTargetType 为 simple）；位置是该目标的起点。
  InvalidDestructuringTarget,
  /// 剩余元素后面还有元素，例如 `[...a, b] = c`、`function f(...a, b) {}`（ES2026 §13.15.5、
  /// §14.3.3、§15.1 的文法；tsc 的 TS2462、TS1014）；位置是剩余元素的起点。
  RestElementNotLast,
  /// 剩余元素之后有尾逗号，例如 `[...a,] = b`、`(...a,) => 1`（ES2026 的同一文法；tsc 的
  /// TS1013）；位置是这个逗号。
  RestElementTrailingComma,
  /// 剩余元素带默认值，例如 `[...a = 1] = b`、`function f(...a = 1) {}`（ES2026 的同一文法；
  /// tsc 的 TS1186、TS1048）；位置是 `=` 或剩余元素的起点。
  RestElementInitializer,
  /// 对象模式的剩余元素是嵌套模式，例如 `({ ...{ a } } = b)`（ES2026 §13.15.5.1；tsc 的
  /// TS2501）；位置是嵌套模式的起点。
  ObjectRestPattern,
  /// 解构声明缺少初始化，例如 `var [a];`（ES2026 §14.3.1、§14.3.2 的文法；tsc 的 TS1182）；
  /// 位置是模式的起点。
  MissingDestructuringInitializer,
  /// 参数列表不是简单参数列表（含默认值、解构或剩余参数），函数体却有 `"use strict"` 指令
  /// （ES2026 §15.2.1、§15.3.1 等；tsc 的 TS1347）；位置是该指令。
  UseStrictWithNonSimpleParameters,
  /// getter 带参数，或 setter 不是恰好一个非剩余参数（ES2026 §15.4 的文法；tsc 的 TS1054、
  /// TS1049、TS1053）；位置是参数列表的 `(`。
  InvalidAccessorParameters,

  /// 输入用到了尚未实现的语法，合法与否未知。
  Unsupported(UnsupportedSyntax),
}

impl ParseErrorKind {
  /// 是否确定输入违反了语法规则。
  ///
  /// 对实现上限和 [`Self::Unsupported`] 返回 `false`：这些拒绝不说明输入非法。
  ///
  /// ```
  /// use bumpalo::Bump;
  /// use unos_parser::parse;
  ///
  /// let arena = Bump::new();
  /// // 合法但尚未支持的语法
  /// assert!(!parse("var a = b?.c;", &arena).unwrap_err().kind.is_syntax_error());
  /// // 确定非法的输入
  /// assert!(parse("var a = ;", &arena).unwrap_err().kind.is_syntax_error());
  /// ```
  #[must_use]
  pub fn is_syntax_error(&self) -> bool {
    !matches!(
      self,
      Self::SourceTooLarge | Self::NestingTooDeep { .. } | Self::Unsupported(_)
    )
  }
}

/// 解析器尚未实现、因而无法判断合法性的语法。
///
/// 支持对应语法后，相应变体会被移除：输入改为生成 AST，或报告确定的语法错误。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnsupportedSyntax {
  /// 以该字符开头的 token 还不能扫描，例如 `...`、`@`、私有名称的 `#`。
  Character(char),
  /// BigInt 字面量，例如 `10n`、`0x1Fn`。
  NumericLiteral,
  /// 以 `0` 开头的多位数字，例如 `0123`、`08`（ES2026 §12.9.3 的遗留形式，严格模式下非法）。
  LeadingZeroLiteral,
  /// Annex B.1.1 的 HTML 风格注释：Script 中的 `<!--`，以及行首的 `-->`。
  HtmlLikeComment,
  /// 字符串中表示代理码元的 `\uD800`–`\uDFFF` 转义。
  SurrogateEscape,
  /// 字符串中的 LegacyOctalEscapeSequence 与 NonOctalDecimalEscapeSequence，例如 `\1`、
  /// `\00`、`\8`；载荷是反斜杠后的数字。JS 严格代码和 tsc 拒绝，非严格代码合法。
  LegacyOctalEscape(char),

  /// 函数之外尚未支持的语句或声明，例如 `if`、`for`、`class`，以及 TypeScript 的 `type`、
  /// `declare`。块内的语句按所在位置归类。
  TopLevelStatement,
  /// 函数体内尚未支持的语句或声明，包括嵌套的函数声明。
  Statement,
  /// 非严格代码中的 `"use strict"` 指令（ES2026 §11.2.1）：切换到严格模式尚未实现。
  UseStrictDirective,
  /// `function*` 与 `async function*`：generator 声明或表达式。
  Generator,
  /// catch 块中与 catch 参数同名的 `var` 声明：只有支持 Annex B.3.4 VariableStatements in
  /// Catch Blocks 的宿主接受（ES2026 §14.15.1 的 normative-optional 条款，不限严格性）。
  CatchParameterVar,
  /// `for await`：await 上下文（async 函数与 Module 顶层）尚未实现。
  ForAwait,
  /// Annex B.3.5 Initializers in ForIn Statement Heads：非严格代码中的 `for (var x = a in b)`。
  ForInInitializer,
  /// 参数列表中的其他形式，例如尾逗号、默认值、TypeScript 的 `this` 参数；字段是遇到的 token。
  Parameter(TokenKind),

  /// 尚未实现的运算符。
  Operator(TokenKind),
  /// 以该 token 开头的表达式，例如 `this`、`new`、对象字面量、正则字面量、模块顶层的 `await`。
  ExpressionStart(TokenKind),
  /// 箭头函数，包括 async 箭头函数。
  ArrowFunction,
  /// 语句列表中的 `async function` 声明（ES2026 §15.8）。async 函数表达式已经支持。
  AsyncFunction,
  /// TypeScript 的 `as` 或 `satisfies` 表达式。
  TypeAssertion,

  /// TypeScript 的类型注解。
  TypeAnnotation,
  /// TypeScript 的函数重载签名。
  FunctionOverload,
  /// `string`、`number`、`boolean` 以外的类型。
  Type,
  /// 接口的 `extends` 子句。
  InterfaceHeritage,
  /// 接口中的其他成员形式，例如无类型注解的属性、方法签名、修饰符、字符串属性名；字段是遇到的 token。
  TypeMember(TokenKind),
  /// 条件类型 `A extends B ? C : D`。
  ConditionalType,
  /// TypeScript 表达式中的类型实参，如 `f<T>(x)`、`a<T>`；包括有界前瞻无法排除类型实参的 `<`。
  TypeArguments,
  /// TypeScript 的类型参数列表，如 `interface I<T>`、`function f<T>()`。
  TypeParameters,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ParseError {
  /// 诊断位置在原始源码中的 UTF-8 字节偏移量，从 0 开始。
  pub offset: usize,
  pub kind: ParseErrorKind,
}

impl fmt::Display for ParseErrorKind {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Self::SourceTooLarge => f.write_str("source exceeds 4 GiB"),
      Self::NestingTooDeep { limit } => {
        write!(f, "nesting depth exceeds the parser limit of {limit}")
      }
      Self::UnterminatedBlockComment => f.write_str("unterminated block comment"),
      Self::InvalidCharacter { character } => write!(f, "invalid character {character:?}"),
      Self::ExpectedUnicodeEscape => f.write_str("expected a Unicode escape"),
      Self::InvalidFourDigitUnicodeEscape => f.write_str("invalid 4-digit unicode escape"),
      Self::InvalidBracedUnicodeEscape => f.write_str("invalid braced unicode escape"),
      Self::InvalidIdentifierCodePoint => f.write_str("invalid identifier Unicode code point"),
      Self::InvalidIdentifierStart { character } => {
        write!(f, "{character:?} cannot start an identifier")
      }
      Self::InvalidIdentifierPart { character } => {
        write!(f, "{character:?} cannot continue an identifier")
      }
      Self::IdentifierStartAfterNumericLiteral => {
        f.write_str("a numeric literal cannot be immediately followed by an identifier")
      }
      Self::InvalidNumericSeparator => {
        f.write_str("numeric separators are only allowed between digits")
      }
      Self::ExpectedDigit => f.write_str("expected a digit in numeric literal"),
      Self::ShortUnicodeEscape => f.write_str("short unicode escape"),
      Self::InvalidUnicodeEscape => f.write_str("invalid unicode escape"),
      Self::UnicodeEscapeOutOfRange => f.write_str("unicode escape exceeds 0x10FFFF"),
      Self::InvalidHexEscape => f.write_str("invalid hexadecimal escape"),
      Self::UnterminatedEscape => f.write_str("unterminated escape"),
      Self::NewlineInStringLiteral => f.write_str("newline in string literal"),
      Self::UnterminatedString => f.write_str("unterminated string"),
      Self::UnexpectedToken { expected, found } => {
        write!(f, "expected {expected}, found {found}")
      }
      Self::ExpectedExpression => f.write_str("expected expression"),
      Self::ExpectedPropertyName => f.write_str("expected a property name after `.`"),
      Self::ExpectedType => f.write_str("expected a type"),
      Self::ExpectedMemberSeparator => {
        f.write_str("expected a semicolon, comma, line break, or closing brace after property")
      }
      Self::UnterminatedFunctionBody => f.write_str("unterminated function body"),
      Self::ReturnOutsideFunction => f.write_str("return is only valid inside a function"),
      Self::UnaryBeforeExponentiation => {
        f.write_str("unparenthesized unary expression cannot be the left operand of **")
      }
      Self::MixedNullishCoalescing => {
        f.write_str("`??` cannot be mixed with `||` or `&&` without parentheses")
      }
      Self::InvalidUpdateTarget => f.write_str("invalid operand for update operator"),
      Self::InvalidAssignmentTarget => f.write_str("invalid left-hand side in assignment"),
      Self::ReservedWordAsIdentifier { name } => {
        write!(f, "reserved word '{name}' cannot be used as an identifier")
      }
      Self::DuplicateParameter { name } => {
        write!(f, "duplicate parameter name '{name}'")
      }
      Self::RestrictedBindingIdentifier { name } => {
        write!(f, "'{name}' cannot be a binding name in strict code")
      }
      Self::RestrictedUpdateIdentifier { name } => {
        write!(f, "'{name}' cannot be updated in strict code")
      }
      Self::RestrictedAssignmentIdentifier { name } => {
        write!(f, "'{name}' cannot be assigned in strict code")
      }
      Self::DeleteOfIdentifier { name } => {
        write!(
          f,
          "'delete' cannot be applied to identifier '{name}' in strict code"
        )
      }
      Self::BreakOutsideIteration => f.write_str("'break' is only valid inside a loop"),
      Self::ContinueOutsideIteration => f.write_str("'continue' is only valid inside a loop"),
      Self::DuplicateLabel { name } => write!(f, "label '{name}' has already been declared"),
      Self::UndefinedBreakTarget => f.write_str("'break' must target an enclosing label"),
      Self::UndefinedContinueTarget => {
        f.write_str("'continue' must target the label of an enclosing loop")
      }
      Self::LabelNotAllowedHere => f.write_str("a label is not allowed here"),
      Self::DuplicateDefaultClause => {
        f.write_str("a 'default' clause cannot appear more than once in a 'switch' statement")
      }
      Self::MissingCatchOrFinally => f.write_str("'catch' or 'finally' expected"),
      Self::LineBreakAfterThrow => f.write_str("line break is not permitted after 'throw'"),
      Self::WithInStrictMode => f.write_str("'with' statements are not allowed in strict code"),
      Self::DeclarationInStatementPosition => {
        f.write_str("a declaration cannot be the body of a statement")
      }
      Self::Redeclaration { name } => write!(f, "identifier '{name}' has already been declared"),
      Self::LetInLexicalBinding => {
        f.write_str("'let' cannot be a name in 'let' or 'const' declarations")
      }
      Self::MissingConstInitializer => f.write_str("'const' declarations must be initialized"),
      Self::ForInOfMultipleDeclarations => {
        f.write_str("only a single variable declaration is allowed in a 'for...in' or 'for...of' statement")
      }
      Self::ForInOfInitializer => f.write_str(
        "the variable declaration of a 'for...in' or 'for...of' statement cannot have an initializer",
      ),
      Self::ForOfLeftStartsWithLet => {
        f.write_str("the left-hand side of a 'for...of' statement cannot start with 'let'")
      }
      Self::LineTerminatorBeforeArrow => f.write_str("line terminator not permitted before arrow"),
      Self::InvalidArrowParameter => f.write_str("invalid arrow function parameter"),
      Self::ForOfLeftIsAsync => {
        f.write_str("the left-hand side of a 'for...of' statement may not be 'async'")
      }
      Self::CoverInitializedName => f.write_str(
        "'=' can only follow a property name when the object literal is a destructuring pattern",
      ),
      Self::DuplicateProto => {
        f.write_str("duplicate '__proto__' fields are not allowed in object literals")
      }
      Self::DuplicateObjectProperty => {
        f.write_str("an object literal cannot have multiple properties with the same name")
      }
      Self::DuplicateObjectMethod => {
        f.write_str("an object literal cannot have multiple methods with the same name")
      }
      Self::DuplicateObjectAccessor => f.write_str(
        "an object literal cannot have multiple get/set accessors with the same name",
      ),
      Self::ObjectPropertyAndAccessor => {
        f.write_str("an object literal cannot have property and accessor with the same name")
      }
      Self::InvalidDestructuringTarget => f.write_str("invalid destructuring assignment target"),
      Self::RestElementNotLast => f.write_str("a rest element must be last"),
      Self::RestElementTrailingComma => {
        f.write_str("a rest element may not have a trailing comma")
      }
      Self::RestElementInitializer => f.write_str("a rest element cannot have an initializer"),
      Self::ObjectRestPattern => {
        f.write_str("the rest element of an object pattern cannot be a pattern")
      }
      Self::MissingDestructuringInitializer => {
        f.write_str("a destructuring declaration must have an initializer")
      }
      Self::UseStrictWithNonSimpleParameters => f.write_str(
        "'use strict' directive cannot be used with a non-simple parameter list",
      ),
      Self::InvalidAccessorParameters => f.write_str(
        "a getter cannot have parameters and a setter must have exactly one parameter",
      ),
      Self::Unsupported(syntax) => syntax.fmt(f),
    }
  }
}

impl fmt::Display for UnsupportedSyntax {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Self::Character(character) => {
        write!(
          f,
          "tokens starting with {character:?} are not supported yet"
        )
      }
      Self::NumericLiteral => f.write_str("BigInt literals are not supported yet"),
      Self::LeadingZeroLiteral => {
        f.write_str("leading-zero numeric literals are not supported yet")
      }
      Self::HtmlLikeComment => f.write_str("HTML-like comments are not supported yet"),
      Self::SurrogateEscape => f.write_str("surrogate escapes are not supported yet"),
      Self::LegacyOctalEscape(digit) => {
        write!(f, "legacy octal escape \\{digit} is not supported yet")
      }
      Self::TopLevelStatement => f.write_str("this top-level statement is not supported yet"),
      Self::Statement => f.write_str("this statement is not supported inside functions yet"),
      Self::UseStrictDirective => {
        f.write_str("\"use strict\" directives in sloppy code are not supported yet")
      }
      Self::Generator => f.write_str("generator functions are not supported yet"),
      Self::CatchParameterVar => {
        f.write_str("`var` declarations that redeclare a catch parameter are not supported yet")
      }
      Self::ForAwait => f.write_str("'for await' loops are not supported yet"),
      Self::ForInInitializer => {
        f.write_str("initializers in 'for...in' heads (Annex B) are not supported yet")
      }
      Self::Parameter(found) => write!(f, "parameters with {found} are not supported yet"),
      Self::Operator(operator) => write!(f, "operator {operator} is not supported yet"),
      Self::ExpressionStart(found) => {
        write!(f, "expressions starting with {found} are not supported yet")
      }
      Self::ArrowFunction => f.write_str("arrow functions are not supported yet"),
      Self::AsyncFunction => f.write_str("async function declarations are not supported yet"),
      Self::TypeAssertion => f.write_str("`as` and `satisfies` expressions are not supported yet"),
      Self::TypeAnnotation => f.write_str("type annotations are not supported yet"),
      Self::FunctionOverload => f.write_str("function overload signatures are not supported yet"),
      Self::Type => f.write_str("type is not supported yet (only string, number, and boolean)"),
      Self::InterfaceHeritage => f.write_str("interface extends clauses are not supported yet"),
      Self::TypeMember(found) => {
        write!(f, "interface members with {found} are not supported yet")
      }
      Self::ConditionalType => f.write_str("conditional types are not supported yet"),
      Self::TypeArguments => f.write_str("type arguments are not supported yet"),
      Self::TypeParameters => f.write_str("type parameters are not supported yet"),
    }
  }
}

impl fmt::Display for ParseError {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    write!(f, "at byte {}: {}", self.offset, self.kind)
  }
}

impl std::error::Error for ParseError {}

#[cfg(test)]
mod tests {
  use super::{ParseError, ParseErrorKind, TokenKind, UnsupportedSyntax};

  #[test]
  fn formats_fixed_error_with_offset() {
    let error = ParseError {
      offset: 7,
      kind: ParseErrorKind::ExpectedExpression,
    };
    assert_eq!(error.to_string(), "at byte 7: expected expression");
  }

  #[test]
  fn formats_expected_and_found_tokens() {
    let error = ParseError {
      offset: 23,
      kind: ParseErrorKind::UnexpectedToken {
        expected: TokenKind::Semi,
        found: TokenKind::RBrace,
      },
    };

    assert_eq!(error.to_string(), "at byte 23: expected `;`, found `}`");
  }

  #[test]
  fn formats_dynamic_details() {
    let cases = [
      (
        ParseErrorKind::ReservedWordAsIdentifier {
          name: "null".to_owned(),
        },
        "at byte 7: reserved word 'null' cannot be used as an identifier",
      ),
      (
        ParseErrorKind::Unsupported(UnsupportedSyntax::LegacyOctalEscape('1')),
        r"at byte 7: legacy octal escape \1 is not supported yet",
      ),
      (
        ParseErrorKind::Unsupported(UnsupportedSyntax::Character('@')),
        "at byte 7: tokens starting with '@' are not supported yet",
      ),
      (
        ParseErrorKind::Unsupported(UnsupportedSyntax::Operator(TokenKind::EqualEqual)),
        "at byte 7: operator `==` is not supported yet",
      ),
      (
        ParseErrorKind::InvalidCharacter { character: '\u{1}' },
        r"at byte 7: invalid character '\u{1}'",
      ),
      (
        ParseErrorKind::NestingTooDeep { limit: 3 },
        "at byte 7: nesting depth exceeds the parser limit of 3",
      ),
    ];

    for (kind, expected) in cases {
      let error = ParseError { offset: 7, kind };
      assert_eq!(error.to_string(), expected);
    }
  }

  #[test]
  fn only_definite_rule_violations_are_syntax_errors() {
    for kind in [
      ParseErrorKind::SourceTooLarge,
      ParseErrorKind::NestingTooDeep { limit: 1 },
      ParseErrorKind::Unsupported(UnsupportedSyntax::Statement),
      ParseErrorKind::Unsupported(UnsupportedSyntax::Character('@')),
      ParseErrorKind::Unsupported(UnsupportedSyntax::CatchParameterVar),
    ] {
      assert!(!kind.is_syntax_error(), "{kind:?}");
    }
    for kind in [
      ParseErrorKind::ExpectedExpression,
      ParseErrorKind::InvalidCharacter { character: '\u{1}' },
      ParseErrorKind::IdentifierStartAfterNumericLiteral,
      ParseErrorKind::InvalidNumericSeparator,
      ParseErrorKind::ExpectedDigit,
      ParseErrorKind::UnexpectedToken {
        expected: TokenKind::Semi,
        found: TokenKind::Number,
      },
      ParseErrorKind::ReservedWordAsIdentifier {
        name: "if".to_owned(),
      },
      ParseErrorKind::MissingCatchOrFinally,
    ] {
      assert!(kind.is_syntax_error(), "{kind:?}");
    }
  }
}
