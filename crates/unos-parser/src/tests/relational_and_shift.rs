//! 关系运算符（ES2026 §13.10）、移位运算符（§13.9）和移位赋值（§13.15），以及它们在
//! TypeScript 中与类型实参的歧义。
//!
//! TypeScript 证据取自 microsoft/TypeScript main `e0fce98eec043375c0d9cf5906542e7922570237`：
//! `tsc/internal/parser/parser.go` 的 `parseBinaryExpressionRest`（先 `reScanGreaterThanToken`）、
//! `parseCallExpressionRest` / `parseMemberExpressionRest`（`tryParseTypeArgumentsInExpression`）
//! 与 `canFollowTypeArgumentsInExpression`。

use super::expressions::{PREFIX, assert_error_with_options, assert_shapes_with_options};
use crate::{Language, ParseErrorKind, ParseOptions, UnsupportedSyntax, parse_with_options};
use bumpalo::Bump;

fn options(language: Language) -> ParseOptions {
  ParseOptions {
    language,
    ..ParseOptions::default()
  }
}

const JS: Language = Language::JavaScript;
const TS: Language = Language::TypeScript;

fn assert_shapes_in(language: Language, cases: &[(&str, &str)]) {
  assert_shapes_with_options(cases, options(language));
}

fn assert_shapes_in_both_languages(cases: &[(&str, &str)]) {
  assert_shapes_in(JS, cases);
  assert_shapes_in(TS, cases);
}

fn assert_error_in(language: Language, tail: &str, offset: usize, kind: ParseErrorKind) {
  assert_error_with_options(options(language), tail, offset, kind);
}

fn parses_in(language: Language, source: &str) -> Result<(), crate::ParseError> {
  parse_with_options(source, &Bump::new(), options(language)).map(|_| ())
}

#[test]
fn parses_relational_and_shift_operators() {
  // ES2026 §13.9 ShiftExpression 比 §13.10 RelationalExpression 结合得紧，两者都左结合；
  // 相等运算符（§13.11）更松。各运算符与其他层级的组合见 expressions.rs 的优先级表。
  assert_shapes_in_both_languages(&[
    ("a < b", "(< a b)"),
    ("a > b", "(> a b)"),
    ("a <= b", "(<= a b)"),
    ("a >= b", "(>= a b)"),
    ("a << b", "(<< a b)"),
    ("a >> b", "(>> a b)"),
    ("a >>> b", "(>>> a b)"),
    ("a + b << c < d == e", "(== (< (<< (+ a b) c) d) e)"),
    ("a < b > c", "(> (< a b) c)"),
    ("a >> b >>> c << d", "(<< (>>> (>> a b) c) d)"),
    ("a < b in c instanceof d", "(instanceof (in (< a b) c) d)"),
    ("1<2", "(< 1 2)"),
    ("a>>>b", "(>>> a b)"),
    ("a /**/ >= b", "(>= a b)"),
    ("i < n ? a : b", "(? (< i n) a b)"),
    ("-a < +b", "(< (- a) (+ b))"),
    ("a++ < b--", "(< (a ++) (b --))"),
    // 没有换行时，`-->` 是 `--` 后接 `>`（Annex B.1.1 只在行首把它当作注释）。
    ("b-->c", "(> (b --) c)"),
  ]);
}

#[test]
fn parses_shift_assignments() {
  // ES2026 §13.15 AssignmentOperator：`<<=`、`>>=`、`>>>=`，右结合。`>>=`、`>>>=` 由运算符位置的
  // `>` 重新扫描得到。
  assert_shapes_in_both_languages(&[
    ("a <<= b", "(<<= a b)"),
    ("a >>= b", "(>>= a b)"),
    ("a >>>= b", "(>>>= a b)"),
    ("a >>= b >>>= c", "(>>= a (>>>= b c))"),
    ("a.b >>= c >> d", "(>>= (. a b) (>> c d))"),
  ]);
  for language in [JS, TS] {
    assert_error_in(
      language,
      "a < b >>= c;",
      0,
      ParseErrorKind::InvalidAssignmentTarget,
    );
  }
}

#[test]
fn greater_than_is_not_merged_across_trivia() {
  // ES2026 §12.8：`>=`、`>>` 等是单个 Punctuator。中间有空白、注释或换行时是两个 token，
  // 第二个 token 不能开始表达式。
  for language in [JS, TS] {
    for (tail, offset) in [
      ("a > > b;", 4),
      ("a > = b;", 4),
      ("a >\n= b;", 4),
      ("a >/**/> b;", 7),
      ("a >> > b;", 5),
    ] {
      assert_error_in(language, tail, offset, ParseErrorKind::ExpectedExpression);
    }
  }
}

#[test]
fn angle_bracket_cannot_start_a_javascript_expression() {
  // ES2026 §13.2 PrimaryExpression 不以 `<` 开头；JSX 不是 ECMAScript 语法，也还没有语言选项。
  for tail in ["<a>b;", "< b;"] {
    assert_error_in(JS, tail, 0, ParseErrorKind::ExpectedExpression);
  }
  assert_error_in(JS, "> b;", 0, ParseErrorKind::ExpectedExpression);
  assert_error_in(TS, "> b;", 0, ParseErrorKind::ExpectedExpression);
}

#[test]
fn javascript_never_parses_type_arguments() {
  // JavaScript 文件中 tsc 也不尝试类型实参（`tryParseTypeArgumentsInExpression` 检查
  // NodeFlagsJavaScriptFile），这些都是普通比较。
  assert_shapes_in(
    JS,
    &[
      ("f<T>(x)", "(> (< f T) (group x))"),
      ("(a < b, c > (d))", "(group (, (< a b) (> c (group d))))"),
      ("f<T>\ny", "(> (< f T) y)"),
      ("a<<b>(c)", "(> (<< a b) (group c))"),
      ("a < b ? -1 : 1", "(? (< a b) (- 1) 1)"),
    ],
  );
  assert_error_in(JS, "f<T>;", 4, ParseErrorKind::ExpectedExpression);
}

#[test]
fn typescript_relational_operators_that_cannot_be_type_arguments() {
  // 每个 `<` 都经有界前瞻排除类型实参，得到与 JavaScript 相同的 AST。
  assert_shapes_in(
    TS,
    &[
      // 类型实参列表在非逗号处结束，之后缺少 `>`。
      ("i < n", "(< i n)"),
      ("a < b.c", "(< a (. b c))"),
      ("a < f(b)", "(< a (call f b))"),
      ("a < b && c > d", "(&& (< a b) (> c d))"),
      // 只有 `<` 未闭合时，不能延续类型的 token 同样结束各层列表。
      ("a < b < c", "(< (< a b) c)"),
      ("a < b<c<d> + e", "(> (< (< (< a b) c) d) (+ e))"),
      // `canFollowTypeArgumentsInExpression`：`>` 之后能开始表达式、且不是二元运算符。
      ("a < b > c", "(> (< a b) c)"),
      ("a < b > 1", "(> (< a b) 1)"),
      // `>` 之后的 `<`、`>`、`+`、`-` 一律排除类型实参。
      ("a < b > -c", "(> (< a b) (- c))"),
      ("a < b > +c", "(> (< a b) (+ c))"),
      // 重新扫描得到 `>=`、`>>` 时不是单个 `>`。
      ("a < b >= c", "(>= (< a b) c)"),
      ("a<b>>c", "(< a (>> b c))"),
      ("a<b>>>c", "(< a (>>> b c))"),
      // `parsePostfixTypeOrHigher`：`?` 之后能开始类型时，类型在 `?` 之前结束。
      ("a < b ? c : d", "(? (< a b) c d)"),
      ("a < (b) ? c : d", "(? (< a (group b)) c d)"),
      ("a < b ? (c) : d", "(? (< a b) (group c) d)"),
      // 完整类型之后的 `-`、`*`、`??` 不能延续类型。
      ("a < b - c", "(< a (- b c))"),
      ("a < b * c", "(< a (* b c))"),
      ("a < b ?? c", "(?? (< a b) c)"),
      // `<<` 先拆成 `<`，第二个 `<` 开始泛型函数类型的类型参数，其中不能出现 `/`、`;`。
      ("x << 1", "(<< x 1)"),
      ("x << y / z", "(<< x (/ y z))"),
      ("x << y + z", "(<< x (+ y z))"),
    ],
  );
}

#[test]
fn typescript_reports_possible_type_arguments_as_unsupported() {
  // 合法的 TypeScript：tsc 把这些 `<` 解析为类型实参（调用或实例化表达式），或者有界前瞻无法
  // 排除这种可能。实现类型实参之前都报尚未支持，错误位置是 `<`。
  for tail in [
    // `(` 跟在 `>` 之后：调用。
    "f<T>(x);",
    "a < b, c > (d);",
    "f<T.U, V[]>(x);",
    "f<T | U & V>(x);",
    "f<Array<T>>(x);",
    "a<<T>() => T>(b);",
    // 换行、二元运算符或不能开始表达式的 token 跟在 `>` 之后：实例化表达式。
    "f<T>\ny;",
    "f<T>;",
    "f<T> || g;",
    "f<T> as U;",
    // 需要真正解析类型才能判断：条件类型、函数类型、负数字面量类型、JSDoc 类型。
    "a < b extends c ? d : e;",
    "a < (b) => c;",
    "a < b ? -1 : 1;",
    "a < * > (b);",
    "a < keyof * > (b);",
  ] {
    let source = format!("{PREFIX}{tail}");
    let error = parses_in(TS, &source).unwrap_err();
    assert!(!error.kind.is_syntax_error(), "{source:?}: {error}");
    assert_eq!(
      (error.offset as usize, error.kind),
      (
        PREFIX.len() + tail.find('<').unwrap(),
        ParseErrorKind::Unsupported(UnsupportedSyntax::TypeArguments)
      ),
      "{source:?}"
    );
  }
}

#[test]
fn type_argument_lookahead_stays_bounded_on_long_chains() {
  // 每个 `<` 的前瞻至多 TYPE_ARGUMENT_LOOKAHEAD 个 token，左结合长链不累计嵌套层数，总耗时
  // 是线性的。超过前瞻上限仍无法排除类型实参时报尚未支持，不报语法错误。
  for operator in ["<", "<<", "<=", ">", ">>", ">>>"] {
    let source = format!("{PREFIX}a{};", format!(" {operator} a").repeat(20_000));
    assert!(parses_in(JS, &source).is_ok(), "{operator}");
    let typescript = parses_in(TS, &source);
    if matches!(operator, "<" | "<<") {
      // 前瞻在上限内看不到 `;`：`a < a < a < …` 也可能是嵌套的类型实参。
      assert_eq!(
        typescript.unwrap_err().kind,
        ParseErrorKind::Unsupported(UnsupportedSyntax::TypeArguments),
        "{operator}"
      );
    } else {
      assert!(typescript.is_ok(), "{operator}");
    }
  }
  // 每条语句的前瞻在 `;` 处结束，不受后续语句影响。
  let statements = "i < n; x << 1; a < b ? c : d;\n".repeat(20_000);
  assert!(parses_in(TS, &statements).is_ok());

  let commas = format!("{PREFIX}(a < b{} > (c));", ", b".repeat(100));
  assert_eq!(
    parses_in(TS, &commas).unwrap_err().kind,
    ParseErrorKind::Unsupported(UnsupportedSyntax::TypeArguments)
  );
  assert!(parses_in(JS, &commas).is_ok());
}
