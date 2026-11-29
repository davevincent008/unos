//! 赋值、条件和逗号表达式：ES2026 §13.14 ConditionalExpression、§13.15 AssignmentExpression
//! （含 §13.15.1 早期错误）、§13.16 Expression。
//!
//! TypeScript 行为核对自 microsoft/TypeScript main（`e0fce98eec043375c0d9cf5906542e7922570237`）：
//! `tsc/internal/parser/parser.go` 的 `parseAssignmentExpressionOrHigher`、
//! `parseConditionalExpressionRest`，`tsc/internal/binder/binder.go` 的
//! `checkStrictModeBinaryExpression`，以及 `tsc/internal/checker/checker.go` 的
//! `checkNullishCoalesceOperands`。共享语法在两种模式下使用同一组用例。

use super::expressions::{assert_error_with_options, assert_shapes_with_options, shape};
use crate::ast::{Ast, NodeData, NodeId, Span};
use crate::{
  Language, ParseError, ParseErrorKind, ParseOptions, SourceType, TokenKind, UnsupportedSyntax,
  parse_with_options,
};
use bumpalo::Bump;

const BOTH: [Language; 2] = [Language::JavaScript, Language::TypeScript];

fn options(language: Language) -> ParseOptions {
  ParseOptions {
    language,
    ..ParseOptions::default()
  }
}

fn module(language: Language) -> ParseOptions {
  ParseOptions {
    language,
    source_type: SourceType::Module,
    ..ParseOptions::default()
  }
}

/// 第一条语句是表达式语句时返回它的表达式。
fn statement_expression(ast: &Ast<'_, '_>) -> NodeId {
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    panic!("program expected");
  };
  let NodeData::ExpressionStatement { expression } = ast.data(ast.children(statements)[0]) else {
    panic!("expression statement expected");
  };
  expression
}

/// 逐条把 `source` 作为语句解析，比较第一条表达式语句的形状。
fn assert_statement_shapes(cases: &[(&str, &str)], options: ParseOptions) {
  for &(source, expected) in cases {
    let arena = Bump::new();
    let ast = parse_with_options(source, &arena, options)
      .unwrap_or_else(|error| panic!("{source:?} with {options:?}: {error}"));
    assert_eq!(
      shape(&ast, statement_expression(&ast)),
      expected,
      "{source:?} with {options:?}"
    );
  }
}

fn parse_error(source: &str, options: ParseOptions) -> ParseError {
  let arena = Bump::new();
  let Err(error) = parse_with_options(source, &arena, options) else {
    panic!("accepted {source:?} with {options:?}");
  };
  error
}

fn assert_parses(source: &str, options: ParseOptions) {
  let arena = Bump::new();
  if let Err(error) = parse_with_options(source, &arena, options) {
    panic!("{source:?} with {options:?}: {error}");
  }
}

/// 合法但尚未支持的输入：必须报 `Unsupported(syntax)`，不能报语法错误。
fn assert_unsupported(
  source: &str,
  offset: usize,
  syntax: UnsupportedSyntax,
  options: ParseOptions,
) {
  let error = parse_error(source, options);
  assert!(
    !error.kind.is_syntax_error(),
    "valid input {source:?} reported as a syntax error: {error}"
  );
  assert_eq!(
    (error.offset, error.kind),
    (offset, ParseErrorKind::Unsupported(syntax)),
    "{source:?} with {options:?}"
  );
}

fn at(source: &str, needle: &str) -> usize {
  source
    .find(needle)
    .unwrap_or_else(|| panic!("{needle:?} not in {source:?}"))
}

#[test]
fn parses_every_assignment_operator() {
  // ES2026 §13.15 AssignmentOperator 与 LogicalAssignment，以及 `=`。
  for language in BOTH {
    assert_statement_shapes(
      &[
        ("a = 1;", "(= a 1)"),
        ("a += 1;", "(+= a 1)"),
        ("a -= 1;", "(-= a 1)"),
        ("a *= 1;", "(*= a 1)"),
        ("a /= 1;", "(/= a 1)"),
        ("a %= 1;", "(%= a 1)"),
        ("a **= 1;", "(**= a 1)"),
        ("a &= 1;", "(&= a 1)"),
        ("a |= 1;", "(|= a 1)"),
        ("a ^= 1;", "(^= a 1)"),
        ("a &&= 1;", "(&&= a 1)"),
        ("a ||= 1;", "(||= a 1)"),
        ("a ??= 1;", "(??= a 1)"),
      ],
      options(language),
    );
  }
}

#[test]
fn assignment_is_right_associative_and_lowest_after_comma() {
  for language in BOTH {
    assert_statement_shapes(
      &[
        ("a = b = c;", "(= a (= b c))"),
        ("a += b -= c;", "(+= a (-= b c))"),
        ("a = b + c * d;", "(= a (+ b (* c d)))"),
        ("a = b ?? c ?? d;", "(= a (?? (?? b c) d))"),
        ("a = b ? c : d;", "(= a (? b c d))"),
        ("a.b = c;", "(= (. a b) c)"),
        ("a[b] += c;", "(+= ([] a b) c)"),
        ("f().x = 1;", "(= (. (call f) x) 1)"),
        ("(a) = 1;", "(= (group a) 1)"),
        ("((a.b)) = 1;", "(= (group (group (. a b))) 1)"),
        ("f(a = 1, b);", "(call f (= a 1) b)"),
        ("a[b = c];", "([] a (= b c))"),
        ("(a = b);", "(group (= a b))"),
        ("async = 1;", "(= async 1)"),
      ],
      options(language),
    );
    assert_shapes_with_options(
      &[("a = 1", "(= a 1)"), ("a = b = c", "(= a (= b c))")],
      options(language),
    );
  }
}

#[test]
fn parses_conditional_expressions() {
  // ES2026 §13.14：test 是 ShortCircuitExpression，两个分支都是 AssignmentExpression，
  // 因此条件右结合，分支里可以有赋值。
  for language in BOTH {
    assert_statement_shapes(
      &[
        ("a ? b : c;", "(? a b c)"),
        ("a ? b : c ? d : e;", "(? a b (? c d e))"),
        ("a ? b ? c : d : e;", "(? a (? b c d) e)"),
        ("a || b ? c : d;", "(? (|| a b) c d)"),
        ("a ?? b ? c : d;", "(? (?? a b) c d)"),
        ("a + b ? c * d : e - f;", "(? (+ a b) (* c d) (- e f))"),
        ("a ? b = 1 : c = 2;", "(? a (= b 1) (= c 2))"),
        ("a ? (b, c) : d;", "(? a (group (, b c)) d)"),
        ("(a) ? (b) : (c);", "(? (group a) (group b) (group c))"),
        ("f(a ? b : c);", "(call f (? a b c))"),
      ],
      options(language),
    );
  }
}

#[test]
fn parses_flat_comma_expressions() {
  // ES2026 §13.16；实参列表中的逗号仍然分隔实参。
  for language in BOTH {
    assert_statement_shapes(
      &[
        ("a, b;", "(, a b)"),
        ("a, b, c;", "(, a b c)"),
        ("a = 1, b = 2;", "(, (= a 1) (= b 2))"),
        ("a ? b : c, d;", "(, (? a b c) d)"),
        ("(a, b);", "(group (, a b))"),
        ("f((a, b), c);", "(call f (group (, a b)) c)"),
        ("a[b, c];", "([] a (, b c))"),
        ("a, (b, c);", "(, a (group (, b c)))"),
      ],
      options(language),
    );
    assert_shapes_with_options(&[("(1, 2)", "(group (, 1 2))")], options(language));
    // 初始值是 AssignmentExpression：逗号结束声明项，不形成逗号表达式。
    assert_parses("var a = 1, b = (2, 3), c;", options(language));
    assert_parses("function f(a, b) { return a, b; }", options(language));
  }
}

#[test]
fn spans_cover_both_operands() {
  let source = "x = a ? b : c, y += 1;";
  let arena = Bump::new();
  let ast = parse_with_options(source, &arena, options(Language::JavaScript)).unwrap();
  let sequence = statement_expression(&ast);
  assert_eq!(ast.span(sequence), Span::new(0, 21));
  let NodeData::SequenceExpression { expressions } = ast.data(sequence) else {
    panic!("sequence expected");
  };
  let [first, second] = *ast.children(expressions) else {
    panic!("two expressions expected");
  };
  assert_eq!(ast.span(first), Span::new(0, 13));
  assert_eq!(ast.span(second), Span::new(15, 21));
  let NodeData::AssignmentExpression { right, .. } = ast.data(first) else {
    panic!("assignment expected");
  };
  assert_eq!(ast.span(right), Span::new(4, 13));
}

#[test]
fn rejects_operands_that_are_not_left_hand_side_expressions() {
  // ES2026 §13.15：赋值的左侧是 LeftHandSideExpression；二元、一元和更新表达式都不是，
  // 语法本身不匹配。tsc 的 `parseAssignmentExpressionOrHigher` 只在 `isLeftHandSideExpression`
  // 时接赋值，否则 `=` 留给语句报 TS1005，两种模式都拒绝。错误位置是左侧的起点。
  for language in BOTH {
    for (tail, offset) in [
      ("a + b = c;", 0),
      ("1 + a = 2;", 0),
      ("-a = 1;", 0),
      ("++a = 1;", 0),
      ("a++ = 1;", 0),
      ("a || b ??= c;", 0),
      ("x = a * b += c;", 4),
      ("x ? a : b + c = d;", 8),
    ] {
      assert_error_with_options(
        options(language),
        tail,
        offset,
        ParseErrorKind::InvalidAssignmentTarget,
      );
    }
  }
}

#[test]
fn rejects_javascript_targets_that_are_not_simple() {
  // ES2026 §13.15.1 与 §8.6.4 AssignmentTargetType：字面量、括号中的非目标表达式都是 invalid；
  // 括号把取值交给内部表达式。
  for tail in [
    "1 = 2;",
    "'a' = 1;",
    "null = 1;",
    "true += 1;",
    "(a + b) = 1;",
    "(a, b) = 1;",
    "(a = b) = 1;",
    "((1)) &&= 1;",
    "(-a) = 1;",
  ] {
    assert_error_with_options(
      options(Language::JavaScript),
      tail,
      0,
      ParseErrorKind::InvalidAssignmentTarget,
    );
  }
}

#[test]
fn call_targets_follow_the_web_compat_rule() {
  // ES2026 §8.6.4 CallExpression 的 Normative Optional 规则（Annex B.3.9 Runtime Errors for
  // Function Call Assignment Targets）：非严格代码中的调用是 web-compat。§13.15.1 中 `=` 和
  // 复合赋值只拒绝 invalid，逻辑赋值要求 simple。
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/annexB/language/expressions/assignmenttargettype/callexpression.js
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/annexB/language/expressions/assignmenttargettype/callexpression-in-compound-assignment.js
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/expressions/assignmenttargettype/direct-callexpression.js
  // （onlyStrict）
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/expressions/assignmenttargettype/direct-callexpression-in-logical-assignment.js
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/expressions/assignmenttargettype/parenthesized-callexpression-in-logical-assignment.js
  let script = options(Language::JavaScript);
  let strict = module(Language::JavaScript);
  for source in ["f() = g();", "f() += g();", "(f()) = 1;", "a.b(c) **= 1;"] {
    assert_parses(source, script);
    assert_eq!(
      parse_error(source, strict).kind,
      ParseErrorKind::InvalidAssignmentTarget,
      "{source:?}"
    );
  }
  for source in ["f() &&= 1;", "(f()) ||= 1;", "f() ??= 1;"] {
    for options in [script, strict] {
      let error = parse_error(source, options);
      assert_eq!(
        (error.offset, error.kind),
        (0, ParseErrorKind::InvalidAssignmentTarget),
        "{source:?}"
      );
    }
  }
}

#[test]
fn strict_javascript_cannot_assign_eval_or_arguments() {
  // ES2026 §8.6.4：严格模式代码中 `eval`、`arguments` 的 AssignmentTargetType 是 invalid；
  // 括号保留内部的取值。
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/expressions/assignment/id-eval-strict.js
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/expressions/assignment/id-arguments-strict.js
  let script = options(Language::JavaScript);
  let strict = module(Language::JavaScript);
  for (source, offset, name) in [
    ("eval = 1;", 0, "eval"),
    ("arguments += 1;", 0, "arguments"),
    ("(eval) ??= 1;", 1, "eval"),
    ("x = ((arguments)) = 1;", 6, "arguments"),
    (r"eval = 1;", 0, "eval"),
  ] {
    assert_parses(source, script);
    let error = parse_error(source, strict);
    assert_eq!(
      (error.offset, error.kind),
      (
        offset,
        ParseErrorKind::RestrictedAssignmentIdentifier {
          name: name.to_owned()
        }
      ),
      "{source:?}"
    );
  }
  assert_parses("eval.x = 1; arguments[0] = 1; evil = 1;", strict);
}

#[test]
fn typescript_reports_only_grammar_diagnostics_for_targets() {
  // binder.go 的 `checkStrictModeBinaryExpression` 只把直接作左侧的 `eval`、`arguments`
  // 交给 `checkStrictModeEvalOrArguments`（TS1100）；TS 模式始终严格。其余非法目标的 TS2364
  // 由 checker 的 `checkReferenceExpression` 报告，属于类型诊断，必须接受。
  let typescript = options(Language::TypeScript);
  for source in [
    "1 = 2;",
    "f() = 1;",
    "f() &&= 1;",
    "(a + b) = 1;",
    "(eval) = 1;",
    "(arguments) += 1;",
    "'a' = 1;",
  ] {
    assert_parses(source, typescript);
  }
  for (source, offset, name) in [
    ("eval = 1;", 0, "eval"),
    ("x = arguments ||= 1;", 4, "arguments"),
  ] {
    let error = parse_error(source, typescript);
    assert_eq!(
      (error.offset, error.kind),
      (
        offset,
        ParseErrorKind::RestrictedAssignmentIdentifier {
          name: name.to_owned()
        }
      ),
      "{source:?}"
    );
  }
}

#[test]
fn nullish_mixing_under_assignment_and_comma() {
  // ES2026 §13.13：JavaScript 中 `??` 不能与未加括号的 `&&`、`||` 混用，与所在位置无关。
  // checker.go 的 `checkNullishCoalesceOperands`：`??` 的父节点是二元表达式（tsc 中包括赋值和
  // 逗号）时只在父运算符为 `||` 时报 TS5076；父节点是变量声明、括号、条件或调用时检查操作数。
  let javascript = options(Language::JavaScript);
  let typescript = options(Language::TypeScript);
  for source in [
    "x = a && b ?? c;",
    "x += a ?? b && c;",
    "a && b ?? c, d;",
    "d, a && b ?? c;",
    "x = a || b ?? c, d;",
  ] {
    assert_eq!(
      parse_error(source, javascript).kind,
      ParseErrorKind::MixedNullishCoalescing,
      "{source:?}"
    );
    assert_parses(source, typescript);
  }
  for source in [
    "var x = a && b ?? c;",
    "x = (a && b ?? c);",
    "x = a && b ?? c ? d : e;",
    "f(a && b ?? c);",
    "x ? a && b ?? c : d;",
    "x ? d : a && b ?? c;",
  ] {
    for options in [javascript, typescript] {
      assert_eq!(
        parse_error(source, options).kind,
        ParseErrorKind::MixedNullishCoalescing,
        "{source:?} with {options:?}"
      );
    }
  }
}

#[test]
fn reports_missing_operands_and_colons() {
  use TokenKind::{Colon, Semi};
  for language in BOTH {
    for (tail, offset, kind) in [
      ("a = ;", 4, ParseErrorKind::ExpectedExpression),
      (
        "a ? b;",
        5,
        ParseErrorKind::UnexpectedToken {
          expected: Colon,
          found: Semi,
        },
      ),
      ("a ? b : ;", 8, ParseErrorKind::ExpectedExpression),
      ("a ? : b;", 4, ParseErrorKind::ExpectedExpression),
      (
        "a ? b, c : d;",
        5,
        ParseErrorKind::UnexpectedToken {
          expected: Colon,
          found: TokenKind::Comma,
        },
      ),
    ] {
      if language == Language::TypeScript && tail == "a ? : b;" {
        // TS 中 `(a?:` 是可选参数的开头，见 typescript_optional_parameters_are_pending。
        continue;
      }
      assert_error_with_options(options(language), tail, offset, kind);
    }
    for (source, offset) in [("a, ;", 3), ("(a, , b);", 4), ("a[b, ];", 5)] {
      let error = parse_error(source, options(language));
      assert_eq!(
        (error.offset, error.kind),
        (offset, ParseErrorKind::ExpectedExpression),
        "{source:?}"
      );
    }
  }
}

#[test]
fn line_breaks_before_continuations_do_not_insert_semicolons() {
  // ES2026 §12.10.1 规则 1 只在 offending token 前插入分号；这些 token 都能延续表达式。
  // `/=` 前后的换行：
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/expressions/compound-assignment/div-whitespace.js
  for language in BOTH {
    assert_statement_shapes(
      &[
        ("a\n= 1", "(= a 1)"),
        ("a\n/=\nb", "(/= a b)"),
        ("a\n? b\n: c", "(? a b c)"),
        ("a\n, b", "(, a b)"),
        ("a =\nb\nc = d", "(= a b)"),
      ],
      options(language),
    );
    assert_parses("var a = b\n/=\nc;", options(language));
    assert_parses("function f(a) { return a\n, a; }", options(language));
  }
}

#[test]
fn right_nested_assignments_and_conditionals_count_nesting_depth() {
  // 右结合的赋值和条件每层递归一次，超过上限报 NestingTooDeep，不会耗尽调用栈；
  // 逗号表达式的各项在同一层循环里接上，不累计层数。
  let limited = ParseOptions {
    max_nesting_depth: 8,
    ..ParseOptions::default()
  };
  for source in [
    format!("{}1;", "a = ".repeat(8)),
    format!("{}1{};", "a ? ".repeat(8), " : 1".repeat(8)),
    format!("{}1;", "a ? 1 : ".repeat(8)),
  ] {
    assert_eq!(
      parse_error(&source, limited).kind,
      ParseErrorKind::NestingTooDeep { limit: 8 },
      "{source:?}"
    );
  }
  assert_parses(&format!("{}1;", "a = ".repeat(6)), limited);
  assert_parses(&format!("{}a;", "a, ".repeat(10_000)), limited);
}

#[test]
fn arrow_and_function_expressions_in_assignment_positions() {
  // ES2026 §13.15 AssignmentExpression 包含 ArrowFunction 与 AsyncArrowFunction（§15.3、§15.9），
  // §13.2 PrimaryExpression 包含 FunctionExpression 与 AsyncFunctionExpression（§15.2、§15.8）。
  // 箭头参数先按括号中的逗号或赋值表达式解析；`(a, b,)` 只能是
  // CoverParenthesizedExpressionAndArrowParameterList 的箭头参数形式。
  for language in BOTH {
    for source in [
      "x = a => a;",
      "x = (a, b) => a;",
      "x = (a, b,) => a;",
      "x = async function () {};",
      "a, async function () {};",
      "x ? y : async function () {};",
      "x = async y => y;",
      "a ? b : async y => y;",
    ] {
      assert_parses(source, options(language));
    }
    // 默认值参数（ES2026 §15.1 FormalParameters 的 Initializer）尚未支持，位置是那一项。
    for source in ["x = (a = 1, b) => a;", "x = async (a = 1) => a;"] {
      assert_unsupported(
        source,
        at(source, "a = 1"),
        UnsupportedSyntax::Parameter(TokenKind::Equal),
        options(language),
      );
    }
  }
}

#[test]
fn optional_chaining_is_pending() {
  // ES2026 §13.3 OptionalExpression。`?.` 在成员访问循环中报告：TS 的 `++eval?.x` 若等到
  // 操作数解析完再校验，会先报 TS1100。
  for language in BOTH {
    for source in [
      "x = a?.b;",
      "a?.b = 1;",
      "x = a.b?.(c);",
      "x = ++eval?.x;",
      "a?.[0];",
    ] {
      assert_unsupported(
        source,
        at(source, "?."),
        UnsupportedSyntax::Operator(TokenKind::QuestionDot),
        options(language),
      );
    }
  }
}

#[test]
fn destructuring_assignment_is_pending() {
  // ES2026 §13.15.5 AssignmentPattern：对象和数组字面量开头的表达式尚未支持。
  for language in BOTH {
    assert_unsupported(
      "[a] = b;",
      0,
      UnsupportedSyntax::ExpressionStart(TokenKind::LBracket),
      options(language),
    );
    assert_unsupported(
      "x = [a] = b;",
      4,
      UnsupportedSyntax::ExpressionStart(TokenKind::LBracket),
      options(language),
    );
  }
}

#[test]
fn typescript_optional_parameters_are_pending() {
  // parser.go 的 `isParenthesizedArrowFunctionExpressionWorker`：`(a?:`、`(a?,`、`(a?=`、`(a?)`
  // 一定是箭头函数；`parseParameterEx` 读取可选参数的 `?`，`parsePropertyOrMethodSignature`
  // 读取可选成员的 `?`。这些在 JavaScript 中都不合法。
  let typescript = options(Language::TypeScript);
  for source in [
    "var f = (a?: number) => a;",
    "var f = (a?) => 1;",
    "var f = (a?, b) => 1;",
    "var f = (a?= 1) => a;",
    "var f = async (a?: number) => a;",
  ] {
    assert_unsupported(
      source,
      at(source, "?") + 1,
      UnsupportedSyntax::ArrowFunction,
      typescript,
    );
    assert!(
      parse_error(source, options(Language::JavaScript))
        .kind
        .is_syntax_error(),
      "{source:?}"
    );
  }
  for (source, needle, syntax) in [
    (
      "function f(a?) {}",
      "?",
      UnsupportedSyntax::Parameter(TokenKind::Question),
    ),
    (
      "interface I { a?: string }",
      "?",
      UnsupportedSyntax::TypeMember(TokenKind::Question),
    ),
    (
      "interface I { a?(): void }",
      "?",
      UnsupportedSyntax::TypeMember(TokenKind::Question),
    ),
    ("interface I { a: ?string }", "?", UnsupportedSyntax::Type),
    // 参数类型和返回类型注解
    (
      "var f = (a, b: number) => a;",
      ":",
      UnsupportedSyntax::TypeAnnotation,
    ),
    (
      "var f = (a, b): number => a;",
      ":",
      UnsupportedSyntax::TypeAnnotation,
    ),
    (
      "var f = (a = 1): number => a;",
      ":",
      UnsupportedSyntax::TypeAnnotation,
    ),
    (
      "x = (a): number => a;",
      ":",
      UnsupportedSyntax::TypeAnnotation,
    ),
    (
      "x, (a): number => a;",
      ":",
      UnsupportedSyntax::TypeAnnotation,
    ),
  ] {
    assert_unsupported(source, at(source, needle), syntax, typescript);
  }
  // `a ? b : c` 和括号中的条件仍是条件表达式。
  assert_parses("var f = (a ? b : c); x = (a) ? (b) : c;", typescript);
  // `?` 分支和 `case` 的测试表达式之后本来就跟着 `:`：parser.go 的
  // `parseConditionalExpressionRest` 以 `allowReturnTypeInArrowFunction = false` 解析 `?` 分支，
  // `case (a):` 的箭头试探因 `:` 之后不是类型加 `=>` 而回退为括号表达式。
  assert_parses(
    "x = a ? (b) : c; x = a ? b ? (c) : (d) : e; switch (x) { case (a): break; }",
    typescript,
  );
  // `?` 分支中 `(b)` 后的 `:` 也可能是返回类型注解：箭头函数之后紧跟 `:` 时 tsc 接受它
  // （`parseParenthesizedArrowFunctionExpression`）。回溯检查点与类型解析实现之前报尚未支持。
  let source = "x = a ? (b): string => b : c;";
  assert_unsupported(
    source,
    source.rfind(':').unwrap(),
    UnsupportedSyntax::TypeAnnotation,
    typescript,
  );
}
