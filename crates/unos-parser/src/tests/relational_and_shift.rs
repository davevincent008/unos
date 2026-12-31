//! 关系运算符（ES2026 §13.10）、移位运算符（§13.9）和移位赋值（§13.15），以及它们在
//! TypeScript 中与类型实参的歧义。
//!
//! TypeScript 证据取自 microsoft/TypeScript main `e0fce98eec043375c0d9cf5906542e7922570237`：
//! `tsc/internal/parser/parser.go` 的 `parseBinaryExpressionRest`（先 `reScanGreaterThanToken`）、
//! `parseCallExpressionRest` / `parseMemberExpressionRest`（`tryParseTypeArgumentsInExpression`）
//! 与 `canFollowTypeArgumentsInExpression`。

use super::expressions::{PREFIX, assert_error_with_options, assert_shapes_with_options};
use crate::{
  DEFAULT_MAX_NESTING_DEPTH, Language, ParseErrorKind, ParseOptions, parse_with_options,
};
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
fn typescript_parses_type_arguments_in_expressions() {
  // `tryParseTypeArgumentsInExpression`：`<` 之后能解析出类型列表、单个 `>`，且下一个 token 满足
  // `canFollowTypeArgumentsInExpression` 时是类型实参；之后是 `(` 时为调用，否则为实例化表达式。
  // 调用的类型实参挂在被调用者的 ExpressionWithTypeArguments 上。
  assert_shapes_in(
    TS,
    &[
      // `(` 跟在 `>` 之后：调用。
      ("f<T>(x)", "(call (<> f (ref T)) x)"),
      ("a < b, c > (d)", "(call (<> a (ref b) (ref c)) d)"),
      (
        "f<T.U, V[]>(x)",
        "(call (<> f (ref T.U) (array (ref V))) x)",
      ),
      ("f<Array<T>>(x)", "(call (<> f (ref Array (ref T))) x)"),
      (
        "a<<T>() => T>(b)",
        "(call (<> a (fn (<> (tp T)) (): (ref T))) b)",
      ),
      ("f<T>(x)(y)", "(call (call (<> f (ref T)) x) y)"),
      ("a.b<T>(x)", "(call (<> (. a b) (ref T)) x)"),
      ("f<T>`x`", "(tag (<> f (ref T)) 1)"),
      // 换行、二元运算符或不能开始表达式的 token 跟在 `>` 之后：实例化表达式。
      ("f<T>", "(<> f (ref T))"),
      ("f<T> || g", "(|| (<> f (ref T)) g)"),
      ("f<T> as U", "(as (<> f (ref T)) (ref U))"),
      // `[` 能开始表达式，`>` 之后不能接续：比较。
      ("f<T>[0]", "(> (< f T) [0])"),
      // 需要真正解析类型才能判断：条件类型、函数类型、负数字面量类型。
      (
        "a < b extends c ? d : e > (f)",
        "(call (<> a (if (ref b) (ref c) (ref d) (ref e))) f)",
      ),
      ("a < (b) => c > (d)", "(call (<> a (fn (b): (ref c))) d)"),
      // 类型解析失败、没有 `>`，或 `>` 之后不能接续时回退为比较。
      ("a < b ? -1 : 1", "(? (< a b) (- 1) 1)"),
      ("a < b > c", "(> (< a b) c)"),
      ("a < b > -c", "(> (< a b) (- c))"),
      ("f < T > (x) && g", "(&& (call (<> f (ref T)) x) g)"),
    ],
  );
}

#[test]
fn typescript_type_argument_errors() {
  // `f<T>` 之后换行：实例化表达式，下一行是新语句（`canFollowTypeArgumentsInExpression` 在换行时
  // 返回 true）。
  assert!(parses_in(TS, "f<T>\ny;").is_ok());
  // 类型实参试探失败后按比较解析：`a < b` 之后的 `extends` 是语法错误（tsc 的 TS1005）。
  assert!(
    parses_in(TS, "a < b extends c ? d : e;")
      .unwrap_err()
      .kind
      .is_syntax_error()
  );
  // parser.go `parsePropertyAccessExpressionRest`：实例化表达式之后的属性访问报 TS1477，位置是 `<`。
  let kind = ParseErrorKind::InstantiationExpressionPropertyAccess;
  for tail in ["f<T>.x;", "f<T>?.x;", "f<T>?.#x;", "f<T>.x();"] {
    assert_error_in(TS, tail, 1, kind);
  }
  // `?.[` 与 `?.(` 不是属性访问。
  assert!(parses_in(TS, "f<T>?.[0];").is_ok());
  assert!(parses_in(TS, "f<T>?.(x);").is_ok());
  // 结构完整但违反语法规则的类型：前瞻已确认 `>` 之后能接续时，tsc 照样得到类型实参并报语法类
  // 诊断（`checkTupleType` 的 TS1257）。
  assert_error_in(
    TS,
    "f<[a?, b]>(x);",
    7,
    ParseErrorKind::RequiredElementAfterOptional,
  );
}

/// 类型有语法错误，而 `TYPE_ARGUMENT_LOOKAHEAD` 个 token 的前瞻不能确定 tsc 会不会得到类型实参。预期与
/// TypeScript 7.1.2 的 `tsc` 输出逐条核对。
#[test]
fn errors_in_undecided_type_arguments() {
  use ParseErrorKind::{
    EmptyTypeParameterList, InvalidAccessorParameters, InvalidTypeParameterModifier,
    OptionalRestElement, PropertySignatureInitializer, RequiredElementAfterOptional,
    RestElementInitializer, UnparenthesizedFunctionType,
  };
  // 按表达式解析同样非法，直接报错。
  for (source, needle, kind) in [
    // TS1385
    ("f<c | () => void>(x);", "()", UnparenthesizedFunctionType),
    // TS1098
    ("f<<>(a: c) => void>(x);", "<>", EmptyTypeParameterList),
    // TS1274
    (
      "f<<in T>(a: c) => void>(x);",
      "in",
      InvalidTypeParameterModifier,
    ),
    // TS1016
    ("f<(a?, b) => c>(x);", "b)", RequiredElementAfterOptional),
    // TS1047
    ("f<(...a?) => c>(x);", "?", OptionalRestElement),
    // TS1048
    ("f<(...a = 1) => c>(x);", "=", RestElementInitializer),
    // TS1257
    ("f<[a?, b, `${c}`]>(x);", "b,", RequiredElementAfterOptional),
    // TS1054
    (
      "f<{ get a(b): c, x: `${c}` }>(x);",
      "(b",
      InvalidAccessorParameters,
    ),
    // TS1247：模板的 `${` 与 `}` 配对之后才找到 `>`
    (
      "f<{ a: b = 1, x: `${c}` }>(x);",
      "1",
      PropertySignatureInitializer,
    ),
  ] {
    assert_error_in(TS, source, source.find(needle).unwrap(), kind);
  }
  // 第一次前瞻不够长时再前瞻一次。
  let many: String = (0..40).map(|index| format!("y{index}: z, ")).collect();
  let source = format!("f<{{ a: b = 1, {many} }}>(x);");
  assert_error_in(TS, &source, 11, PropertySignatureInitializer);
  assert!(parses_in(TS, &format!("a < {{ a: b = 1, {many} }};")).is_ok());
}

/// 对象字面量的方法不是类型成员：`{` 不能开始类型成员（parser.go `isListElement`），tsc 找不到 `>`，回退为
/// 比较。`f<{ m() {} }>(x)` 因此是 `(f < {…}) > (x)`，与 JavaScript 相同。
#[test]
fn object_literals_after_less_than() {
  for source in [
    "a < { m() {}, x: b }",
    "f<{ m() {} }>(x)",
    "a < { m() {}, x: b } > (c)",
    "a < { m() {}, x: `${b}` }",
    "a < { async m() {}, x: `${b}` }",
    "a < { get m() { return 1 }, x: `${b}` }",
    "a < { set m(x) {}, x: `${b}` }",
    "a < { [b in c]: d, e: `${f}` }",
    // 映射类型之后只能是 `;`、换行或 `}`：`,` 使 tsc 放弃成员列表（parser.go `parseMappedType`、
    // `isInSomeParsingContext`），与之后有没有 `>` 无关
    "a < { [b in c]: d, e: f }",
    "f<{ [b in c]: d, e: f }>(x)",
    "f<[{ [b in c]: d, e }]>(x)",
    "f<{ g: { [b in c]: d, e: f } }>(x)",
    "f<{ [b in c]: d\n, e: f }>(x)",
  ] {
    let dump = |language| {
      let arena = Bump::new();
      let ast = parse_with_options(source, &arena, options(language)).unwrap();
      format!("{:#?}", ast.tree())
    };
    assert_eq!(dump(TS), dump(JS), "{source}");
  }
}

/// 按类型解析有错误，而两次前瞻都停在正则字面量处：类型中不能有正则字面量，tsc 找不到 `>`，回退为比较。
/// 预期与 TypeScript 7.1.2 的 `tsc` 输出逐条核对，TS 与 TSX 相同。
#[test]
fn regular_expressions_end_undecided_type_arguments() {
  for source in [
    "a < { [b in c]: d, e: /f/ };",
    "a < { [b in c]: d, e: /[>]/g } > (c);",
    "a < [{ [b in c]: d, e: /f/ }];",
    "f(a < { [b in c]: d, e: () => /f/ }, 1);",
    "f<{ [b in c]: d, e: /f/ }>(x);",
    // TS1247
    "a < { b: c = 1, e: /f/ };",
    "a < { b: a < { b: c = 1, e: /f/ }, e: /f/ };",
    // TS1170
    "a < { [b = 1]: d, e: /f/ };",
  ] {
    let dump = |language| {
      let arena = Bump::new();
      let ast = parse_with_options(source, &arena, options(language)).unwrap();
      format!("{:#?}", ast.tree())
    };
    assert_eq!(dump(TS), dump(JS), "{source}");
    assert_eq!(dump(Language::Tsx), dump(JS), "{source}");
  }
  // 按对象字面量解析也非法的仍是语法错误：TS1005、TS1162、TS1042、TS1005。
  for source in [
    "a < { [b in c]: d; e: /f/ };",
    "a < { [b in c]?: d, e: /f/ };",
    "a < { readonly [b in c]: d, e: /f/ };",
    "a < { get x(): d, e: /f/ };",
  ] {
    for language in [TS, Language::Tsx] {
      let kind = parses_in(language, source).unwrap_err().kind;
      assert!(kind.is_syntax_error(), "{source}: {kind:?}");
    }
  }
  // 每个 `<` 至多试探一次，嵌套与重复都不会使回溯超线性。
  let depth = 80;
  let nested = format!(
    "{}1{};",
    "a < { b: c = 1, e: /f/, g: ".repeat(depth),
    " }".repeat(depth)
  );
  let result = parses_in(TS, &nested);
  assert!(result.is_ok(), "{result:?}");
  // 超出深度上限时与 JavaScript 报在同一处，试探不多占层数。
  let deeper = nested.replace("g: 1", &format!("g: {}", &nested[..nested.len() - 1]));
  assert_eq!(
    parses_in(TS, &deeper).map_err(|e| (e.kind, e.offset)),
    parses_in(JS, &deeper).map_err(|e| (e.kind, e.offset))
  );
  let repeated = "a < { b: c = 1, e: /f/ };\n".repeat(20_000);
  assert!(parses_in(TS, &repeated).is_ok());
}

/// TSX 中 `<` 之后可能是 JSX 元素，其中的文本不是类型，不能据此报语法错误。
#[test]
fn jsx_after_less_than_is_not_a_type_error() {
  for source in [
    "a < <b>(c?, d)</b>;",
    "a < <b>(c: [d?, e])</b>;",
    "a < <b>(...c, d)</b>;",
    "a < <in T />;",
  ] {
    let result = parses_in(Language::Tsx, source);
    assert!(result.is_ok(), "{source}: {result:?}");
  }
  let kind = ParseErrorKind::RequiredElementAfterOptional;
  assert_error_in(Language::Tsx, "f<(a?, b) => c>(x);", 7, kind);
}

#[test]
fn type_argument_lookahead_stays_bounded_on_long_chains() {
  // `<` 处先用有界前瞻（至多 TYPE_ARGUMENT_LOOKAHEAD 个 token）过滤，再在检查点上试探解析类型
  // 实参；试探只解析类型，嵌套受深度上限约束，左结合长链的总耗时是线性的。
  for operator in ["<", "<<", "<=", ">", ">>", ">>>"] {
    let source = format!("{PREFIX}a{};", format!(" {operator} a").repeat(20_000));
    assert!(parses_in(JS, &source).is_ok(), "{operator}");
    let typescript = parses_in(TS, &source);
    if operator == "<" {
      // tsc 把 `a < a < a < …` 逐层解析为嵌套的类型实参，直到遇到 `;` 才回退为比较；嵌套超出
      // 深度上限时无法判断，报这个上限，不报语法错误。
      assert_eq!(
        typescript.unwrap_err().kind,
        ParseErrorKind::NestingTooDeep {
          limit: DEFAULT_MAX_NESTING_DEPTH
        },
        "{operator}"
      );
    } else {
      // `<<` 拆开后，第二个 `<` 开始泛型函数类型的类型参数，之后的运算符不是 `,` 或 `>`，试探
      // 立即回退。
      assert!(typescript.is_ok(), "{operator}");
    }
  }
  // 第一个 `<` 的试探把之后的每个 `<` 都读作更深一层的类型实参，到末尾才失败；这些仍未闭合的
  // 列表记为必然失败，之后的 `<` 不再重复试探，总耗时线性。
  let wide = format!(
    "{PREFIX}({}a);",
    format!("a < [{}], ", "b, ".repeat(1_000)).repeat(200)
  );
  assert_eq!(parses_in(TS, &wide), Ok(()));
  let chains = format!("x = a{};\n", " < a".repeat(200)).repeat(1_000);
  assert_eq!(parses_in(TS, &chains), Ok(()));
  // 每条语句的前瞻在 `;` 处结束，不受后续语句影响。
  let statements = "i < n; x << 1; a < b ? c : d;\n".repeat(20_000);
  assert!(parses_in(TS, &statements).is_ok());

  // 开头的 `<<` 与其后的每个 `<<` 都压入两层，正好用满前瞻的括号栈。
  for count in 1..=100 {
    let source = format!("{PREFIX}a{};", "<<".repeat(count));
    let error = parses_in(TS, &source).unwrap_err();
    assert!(error.kind.is_syntax_error(), "{count}: {error}");
  }

  // 前瞻看不到列表结尾时照样试探解析。
  let commas = format!("{PREFIX}(a < b{} > (c));", ", b".repeat(100));
  assert!(parses_in(TS, &commas).is_ok());
  assert!(parses_in(JS, &commas).is_ok());
}

/// 超出前瞻上限的属性，使对象字面量前的 `<` 必须真正试探。
fn long_properties() -> String {
  (0..12).map(|index| format!("p{index}: 1, ")).collect()
}

#[test]
fn nested_type_arguments_in_successful_type_arguments() {
  // TypeScript main `89f33179f4362995cc4a9d523e49493f52127b31`：parser.go 的
  // `tryParseTypeArgumentsInExpression` 可以嵌套，类型成员的计算属性名（`parseComputedPropertyName`）
  // 是任意表达式。外层类型实参成立后，grammarchecks.go 的 `checkGrammarForInvalidDynamicName` 在 `[`
  // 处报 TS1170，因为属性名不是 `a.b` 形式的名称。
  let kind = ParseErrorKind::DynamicTypeMemberName;
  for tail in [
    // 内层是调用、实例化表达式、可选链调用、`new` 与带标签模板
    "f<{ [g<T>(x)]: U }>(y);",
    "f<{ [g<T>]: U }>(y);",
    "f<{ [g?.<T>(x)]: U }>(y);",
    "f<{ [new G<T>(x)]: U }>(y);",
    "f<{ [g<T>`x`]: U }>(y);",
    // 外层是实例化表达式、带标签模板；成员是方法
    "f<{ [g<T>(x)]: U }>;",
    "f<{ [g<T>(x)]: U }>`y`;",
    "f<{ [g<T>(x)](): U }>(y);",
    // 属性名中的箭头函数与函数体
    "f<{ [() => g<T>(x)]: U }>(y);",
    "f<{ [function () { return g<T>(x); }]: U }>(y);",
    // 内层试探失败，是普通比较
    "f<{ [i < j ? a : b]: U }>(y);",
    "f<{ [i < j]: U }>(y);",
    // 没有内层类型实参的属性名同样推迟，报第一处
    "f<{ [h()]: U; [g<T>(x)]: V }>(y);",
  ] {
    assert_error_in(TS, tail, 4, kind);
  }
  // 三层：内层的成员先读完，先记下
  assert_error_in(TS, "f<{ [g<{ [h<T>(x)]: U }>(y)]: V }>(z);", 9, kind);
  // 可选链的 `<` 之前多两个字符
  assert_error_in(TS, "f?.<{ [g<T>(x)]: U }>(y);", 6, kind);
  // 前瞻看不到列表结尾时同样成立并报错
  let types = format!("f<{{ {}[g<T>(x)]: U }}>(y);", long_properties());
  let offset = types.find('[').unwrap();
  assert_error_in(TS, &types, offset, kind);
  // 之后又有其他语法类错误时，先报位置靠前的属性名（元组元素顺序 TS1257）
  assert_error_in(TS, "f<{ [g<T>(x)]: U; b: [c?, d] }>(y);", 4, kind);
  // 名称形式的属性名不受影响
  assert!(parses_in(TS, "f<{ [a.b]: U; ['c']: V }>(y);").is_ok());
}

#[test]
fn nested_type_arguments_in_failed_type_arguments() {
  // 外层没有 `>`，回退为与对象字面量的比较；其中的计算属性名是普通表达式，不报 TS1170，内层的
  // 类型实参仍然成立（parser.go `tryParseTypeArgumentsInExpression` 回退后重新解析）。
  let long = long_properties();
  let parse = |source: String| parses_in(TS, &source).map_err(|error| (source, error));
  for key in [
    "f<T>(x)",
    "f<T>",
    "f?.<T>(x)",
    "() => f<T>(x)",
    "function () { return f<T>(x); }",
    "i < j ? a : b",
    "i < j",
    "g()",
    "a < { [f<T>(x)]: 1 }",
    // 内层的错误同样只在类型实参成立时才报
    "i < unique * 2",
  ] {
    assert_eq!(parse(format!("x = a < {{ {long}[{key}]: 1 }};")), Ok(()));
    // 属性在前，之后的 token 超出前瞻上限
    assert_eq!(parse(format!("x = a < {{ [{key}]: 1, {long} }};")), Ok(()));
    // `>` 之后不能接续（`canFollowTypeArgumentsInExpression`）
    assert_eq!(
      parse(format!("x = a < {{ {long}[{key}]: 1 }} > c;")),
      Ok(())
    );
  }
  let tail = format!("a < {{ {long}[f<T>(x)]: 1 }}");
  let properties: String = (0..12).map(|index| format!("(init p{index} 1) ")).collect();
  let expected = format!("(< a {{{properties}(init [(call (<> f (ref T)) x)] 1)}})");
  assert_shapes_in(TS, &[(&tail, &expected)]);
  // JavaScript 中 `<`、`>` 总是比较（ES2026 §13.10），不试探。
  let expected = format!("(< a {{{properties}(init [(> (< f T) (group x))] 1)}})");
  assert_shapes_in(JS, &[(&tail, &expected)]);
}

#[test]
fn nested_type_argument_speculation_stays_polynomial() {
  // 逐层嵌套在计算属性名中的 `a < { …, [ … ]: 1 }`：每个位置至多失败一次，外层回退后不再试探内层
  // （见 `Scratch::failed_type_arguments`）。没有记录时试探次数随层数指数增长。
  let long = long_properties();
  let arena = Bump::new();
  let parse = |source: &str| parse_with_options(source, &arena, options(TS)).map(|_| ());
  for (depth, kind, open) in [10, 20, 40].into_iter().flat_map(|depth| {
    // 属性值 `!i` 在类型里是 JSDoc 类型，同样要推迟报告（见 `Parser::defer_type_error`）
    [
      (
        depth,
        ParseErrorKind::DynamicTypeMemberName,
        format!("a < {{ {long}["),
      ),
      (
        depth,
        ParseErrorKind::JsDocType,
        format!("a < {{ {long}q: !i, ["),
      ),
    ]
  }) {
    // 每层都缺少 `>`
    let missing = format!("x = {}b{};\n", open.repeat(depth), "]: 1 }".repeat(depth));
    assert_eq!(parse(&missing.repeat(5)), Ok(()), "{depth}");
    // 每层都有 `>`，但之后不能接续
    let unfollowed = format!(
      "x = {}b{};\n",
      open.repeat(depth),
      "]: 1 } > c".repeat(depth)
    );
    assert_eq!(parse(&unfollowed.repeat(5)), Ok(()), "{depth}");
    // 内层都成立、只有最外层缺少 `>`：外层回退后，次外层成立并报错
    let closed = format!(
      "x = {}b{}]: 1 }};",
      open.repeat(depth),
      "]: 1 }>(c)".repeat(depth - 1)
    );
    assert_eq!(parse(&closed).unwrap_err().kind, kind, "{depth}");
    // 与泛型箭头的试探交错：参数默认值不成立，回退为类型断言
    let arrows = format!(
      "x = {}b{};\n",
      format!("<T>(y = {open}").repeat(depth / 2),
      "]: 1 })".repeat(depth / 2)
    );
    assert_eq!(parse(&arrows.repeat(5)), Ok(()), "{depth}");
  }
}

#[test]
fn deferred_errors_in_successful_type_arguments() {
  // TypeScript main `89f33179f4362995cc4a9d523e49493f52127b31`：`tryParseTypeArgumentsInExpression` 只看
  // 有没有单个 `>` 与之后能否接续，类型中的错误不会让它回退。
  for (tail, offset, kind) in [
    // 缺少类型：parser.go `parseTypeReference` 报 TS1110，得到缺失的名称，不消费 token。前两个取自
    // `compiler/expressionWithJSDocTypeArguments.ts`。
    ("foo<?>;", 5, ParseErrorKind::ExpectedType),
    ("Bar<?>;", 5, ParseErrorKind::ExpectedType),
    ("f<keyof >(x);", 8, ParseErrorKind::ExpectedType),
    ("f<T | >(x);", 6, ParseErrorKind::ExpectedType),
    ("f<{ a: }>(x);", 7, ParseErrorKind::ExpectedType),
    // grammarchecks.go `checkGrammarTypeArguments` 的 TS1099 与 TS1009，也在 `>` 处报缺少类型
    ("f<>(x);", 2, ParseErrorKind::ExpectedType),
    ("f<T,>(x);", 4, ParseErrorKind::ExpectedType),
    // JSDoc 类型：checker.go `checkJSDocTypeIsInJsFile` 的 TS8020、TS17019、TS17020
    ("foo<?T>;", 4, ParseErrorKind::JsDocType),
    ("foo<??T>;", 4, ParseErrorKind::JsDocType),
    ("foo<*>(x);", 4, ParseErrorKind::JsDocType),
    ("foo<!T[]>(x);", 4, ParseErrorKind::JsDocType),
    ("f<T!>(x);", 2, ParseErrorKind::JsDocType),
    ("f<U, T![]!>(x);", 5, ParseErrorKind::JsDocType),
    ("f<[T!, U?]>(x);", 3, ParseErrorKind::JsDocType),
    // grammarchecks.go `checkGrammarTypeOperatorNode`；`infer` 见 checker.go
    // `checkInferType` 的 TS1338
    ("f<unique T>(x);", 9, ParseErrorKind::UniqueWithoutSymbol),
    ("f<readonly T>(x);", 2, ParseErrorKind::InvalidReadonlyType),
    (
      "f<infer T>(x);",
      2,
      ParseErrorKind::InferOutsideConditionalExtends,
    ),
    (
      "f<infer>(x);",
      2,
      ParseErrorKind::InferOutsideConditionalExtends,
    ),
  ] {
    assert_error_in(TS, tail, offset, kind);
  }
}

#[test]
fn deferred_errors_in_failed_type_arguments() {
  // 同上，没有 `>` 时回退为比较。`unique`、`readonly`、`infer`、`keyof` 不是保留字
  // （ES2026 §12.7.2），这里是变量；`tryParseTypeArgumentsInExpression` 先把它们读作类型运算符。
  assert_shapes_in_both_languages(&[
    ("i < unique * 2", "(< i (* unique 2))"),
    ("a < readonly * 2", "(< a (* readonly 2))"),
    ("a < infer * 2", "(< a (* infer 2))"),
    ("a < infer - 2", "(< a (- infer 2))"),
    ("a < keyof ? x : y", "(? (< a keyof) x y)"),
    ("a < unique ? x : y", "(? (< a unique) x y)"),
    ("a < unique ?? b", "(?? (< a unique) b)"),
    ("a < !b", "(< a (! b))"),
    // `-` 之后不是数字，不能开始类型（`isStartOfType`），列表到此为止
    ("a < -b", "(< a (- b))"),
    ("f<-a>(x)", "(> (< f (- a)) (group x))"),
  ]);
  // `*=` 的 `=` 不能延续类型（parser.go `ReScanAsteriskEqualsToken`），回退后左侧不能赋值。
  assert_error_in(
    TS,
    "a < unique *= 2;",
    0,
    ParseErrorKind::InvalidAssignmentTarget,
  );
}

#[test]
fn token_errors_in_type_arguments() {
  // `conformance/parser/ecmascript5/ErrorRecovery/TypeArgumentLists/TypeArgumentList1.ts`：scanner.go
  // `scanInvalidCharacter` 报 TS1127，得到的 `KindUnknown` 不能开始类型，列表到此为止。回退后按表达式
  // 解析，在同一处报告；`\` 之后应是 `u`（ES2026 §12.7），诊断位置在它之后。
  assert_error_in(
    TS,
    "Foo<A,B,\\ C>(4, 5, 6);",
    9,
    ParseErrorKind::ExpectedUnicodeEscape,
  );
  assert_error_in(
    TS,
    "Foo<A,B,# C>(4, 5, 6);",
    8,
    ParseErrorKind::InvalidCharacter { character: '#' },
  );
  // TSX 中 `<p>` 先被读作泛型函数类型的类型参数，之后的 JSX 文本不是 token（ScanJsxTokenEx）。
  for text in ["#", "\\", "'t", "0x", "text"] {
    let source = format!("x = a < <p>{text}</p>;");
    assert_eq!(parses_in(Language::Tsx, &source), Ok(()), "{text}");
  }
}
