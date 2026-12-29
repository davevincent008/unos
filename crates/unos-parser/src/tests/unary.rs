//! 一元运算符 `!` `~` `typeof` `void` `delete`（ES2026 §13.5 UnaryExpression），对应 TypeScript
//! main `tsc/internal/parser/parser.go` 的 `parseSimpleUnaryExpression`。`+`、`-` 的用例在
//! expressions.rs；严格模式下 `delete` 标识符的早期错误在 early_errors.rs。

use super::expressions::{
  PREFIX, assert_error_with_options, assert_shapes_with_options, initializer,
};
use crate::ast::{NodeData, Span, UnaryOp};
use crate::{Language, ParseErrorKind, ParseOptions, TokenKind, parse_with_options};
use bumpalo::Bump;

fn options(language: Language) -> ParseOptions {
  ParseOptions {
    language,
    ..ParseOptions::default()
  }
}

const LANGUAGES: [Language; 2] = [Language::JavaScript, Language::TypeScript];

#[test]
fn parses_each_unary_operator() {
  for language in LANGUAGES {
    assert_shapes_with_options(
      &[
        ("!a", "(! a)"),
        ("~a", "(~ a)"),
        ("typeof a", "(typeof a)"),
        ("void 0", "(void 0)"),
        ("delete a.b", "(delete (. a b))"),
        ("delete a[b]", "(delete ([] a b))"),
        ("delete a()", "(delete (call a))"),
        // 操作数不是引用时只有 tsc 的类型诊断 TS2703（checker.go 的 `checkDeleteExpression`）。
        ("delete 1", "(delete 1)"),
        ("typeof\"s\"", "(typeof \"s\")"),
        ("!(a)", "(! (group a))"),
      ],
      options(language),
    );
  }
}

#[test]
fn unary_operators_nest_and_bind_tighter_than_binary_operators() {
  for language in LANGUAGES {
    assert_shapes_with_options(
      &[
        ("!!a", "(! (! a))"),
        ("!!~typeof void a", "(! (! (~ (typeof (void a)))))"),
        ("-!a", "(- (! a))"),
        ("~-a", "(~ (- a))"),
        ("!++a", "(! (++ a))"),
        ("typeof a++", "(typeof (a ++))"),
        ("!a.b(c)", "(! (call (. a b) c))"),
        ("!a && b", "(&& (! a) b)"),
        ("a + !b * c", "(+ a (* (! b) c))"),
        ("typeof a === \"b\"", "(=== (typeof a) \"b\")"),
        ("~a | ~b", "(| (~ a) (~ b))"),
        ("!a ? b : c", "(? (! a) b c)"),
        ("2 ** !a", "(** 2 (! a))"),
        ("(!a) ** 2", "(** (group (! a)) 2)"),
        ("a != !b", "(!= a (! b))"),
      ],
      options(language),
    );
  }
}

#[test]
fn update_expressions() {
  // ES2026 §13.4 UpdateExpression：前缀与后缀的 `++`、`--`，操作数是 LeftHandSideExpression。
  for language in LANGUAGES {
    assert_shapes_with_options(
      &[
        ("a++", "(a ++)"),
        ("a.b--", "((. a b) --)"),
        ("++a[0]", "(++ ([] a 0))"),
        ("--a", "(-- a)"),
      ],
      options(language),
    );
  }
}

#[test]
fn preserves_operator_and_argument_spans() {
  for (expression, operator, argument) in [
    ("!a", UnaryOp::LogicalNot, "a"),
    ("~ /*注释*/ a.b", UnaryOp::BitwiseNot, "a.b"),
    ("typeof (a)", UnaryOp::Typeof, "(a)"),
    ("void\n0", UnaryOp::Void, "0"),
    ("delete a[0]", UnaryOp::Delete, "a[0]"),
  ] {
    let source = format!("{PREFIX}{expression};");
    let arena = Bump::new();
    let ast = parse_with_options(&source, &arena, options(Language::JavaScript)).unwrap();
    let id = initializer(&ast);
    assert_eq!(
      ast.span(id),
      Span::new(PREFIX.len(), PREFIX.len() + expression.len()),
      "{expression:?}"
    );
    let NodeData::UnaryExpression {
      operator: found,
      argument: argument_id,
    } = ast.data(id)
    else {
      panic!("unary expression expected for {expression:?}");
    };
    assert_eq!(found, operator, "{expression:?}");
    assert_eq!(
      ast.source_text(ast.span(argument_id)),
      argument,
      "{expression:?}"
    );
  }
}

#[test]
fn unary_operators_cannot_be_the_left_operand_of_exponentiation() {
  // ES2026 §13.6 ExponentiationExpression 的左侧是 UpdateExpression；TypeScript main parser.go 的
  // `parseUnaryExpressionOrHigher` 对 `parseSimpleUnaryExpression` 的结果报 TS17006。
  for language in LANGUAGES {
    for (tail, offset) in [
      ("!a ** b;", 3),
      ("~a**b;", 2),
      ("typeof a ** b;", 9),
      ("void 0 ** 1;", 7),
      ("delete a.b ** 2;", 11),
      ("2 ** !a ** b;", 8),
    ] {
      assert_error_with_options(
        options(language),
        tail,
        offset,
        ParseErrorKind::UnaryBeforeExponentiation,
      );
    }
  }
}

#[test]
fn reports_missing_operands_and_misplaced_operators() {
  use ParseErrorKind::{ExpectedExpression, UnexpectedToken};
  let semi = |found| UnexpectedToken {
    expected: TokenKind::Semi,
    found,
  };
  for language in LANGUAGES {
    for (tail, offset, kind) in [
      ("!;", 1, ExpectedExpression),
      ("~", 1, ExpectedExpression),
      ("typeof;", 6, ExpectedExpression),
      ("void );", 5, ExpectedExpression),
      ("a ~ b;", 2, semi(TokenKind::Tilde)),
    ] {
      assert_error_with_options(options(language), tail, offset, kind);
    }
  }
  // ES2026 中 `!` 不能跟在 LeftHandSideExpression 之后；TypeScript 的非空断言 `a!` 见
  // non_null_assertion.rs。
  assert_error_with_options(
    options(Language::JavaScript),
    "a!;",
    1,
    semi(TokenKind::Bang),
  );
}

#[test]
fn typescript_non_null_assertion_requires_the_same_line() {
  // parser.go 的 `parseMemberExpressionRest` 只在 `!` 之前没有换行时生成 NonNullExpression；
  // 换行后的 `!` 开始下一条语句（ASI，ES2026 §12.10）。
  let source = "a\n!b";
  let arena = Bump::new();
  let ast = parse_with_options(source, &arena, options(Language::TypeScript)).unwrap();
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    panic!("program expected");
  };
  assert_eq!(ast.children(statements).len(), 2);
}

#[test]
fn bang_and_tilde_after_less_than_are_comparisons_in_typescript() {
  // TypeScript main parser.go：`canFollowTypeArgumentsInExpression` 中 `!`、`~` 能开始表达式，
  // `a < b > !c` 不按类型实参解析；`~` 不在 `isStartOfType` 中，`PCTypeArguments` 列表遇到它
  // 立即结束。类型开头的 `!` 是 JSDoc 前缀（`parseJSDocNonNullableType`），之后还需要类型。
  assert_shapes_with_options(
    &[
      ("a < b > !c", "(> (< a b) (! c))"),
      ("a < b > ~c", "(> (< a b) (~ c))"),
      ("a < ~b", "(< a (~ b))"),
      ("a < !b", "(< a (! b))"),
      ("a < b ? !c : d", "(? (< a b) (! c) d)"),
    ],
    options(Language::TypeScript),
  );
}

#[test]
fn limits_nesting_depth_of_unary_chains() {
  use crate::DEFAULT_MAX_NESTING_DEPTH;

  // 与 expressions.rs 的嵌套深度用例一样固定线程栈大小。
  std::thread::Builder::new()
    .stack_size(2 * 1024 * 1024)
    .spawn(|| {
      let limit = DEFAULT_MAX_NESTING_DEPTH as usize;
      for depth in [limit, 200_000] {
        for (operator, width) in [("!", 1), ("~", 1), ("typeof ", 7)] {
          assert_error_with_options(
            options(Language::JavaScript),
            &format!("{}a;", operator.repeat(depth)),
            width * limit,
            ParseErrorKind::NestingTooDeep {
              limit: DEFAULT_MAX_NESTING_DEPTH,
            },
          );
        }
      }
    })
    .unwrap()
    .join()
    .unwrap();
}
