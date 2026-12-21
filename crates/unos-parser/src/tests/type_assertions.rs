//! TypeScript 的类型断言 `expression as T`、`expression satisfies T`。
//!
//! TypeScript main（核对时为 `fa381208`）`tsc/internal/parser/parser.go`：
//! - `parseBinaryExpressionRest`：运算符位置的 `as`、`satisfies` 优先级同关系运算符
//!   （`tsc/internal/ast/precedence.go` `GetBinaryOperatorPrecedence`），之前有换行时按 ASI 结束
//!   表达式；之后用 `parseType` 读类型，`makeAsExpression`、`makeSatisfiesExpression` 建节点。
//!   断言之后的运算符若比本层最后一个二元运算符结合更紧，运算链就此结束
//!   （microsoft/TypeScript#63527）；断言链底层是一元运算或 `await` 时，其后的 `**` 由
//!   `reportInvalidExponentiationLeftOperand` 报错。
//! - `as const` 中的 `const` 由 `parseTypeReference`（`parseEntityName` 允许保留字）读成类型引用。
//! - `parseAssignmentExpressionOrHigher` 只在 `isLeftHandSideExpression` 时接赋值运算符，断言不是，
//!   `a as T = b` 是语法错误；括号中的断言作赋值、更新、解构与 for-in/of 目标时由 checker 的
//!   `checkReferenceExpression` 校验（TS2364 等普通诊断），接受。
//! - JavaScript 文件中由 `checkJSSyntax` 报 TS8016/TS8037，JavaScript 模式按 ES2026 拒绝：运算符
//!   位置的名称不能延续表达式。

use super::expressions::{assert_error_with_options, assert_shapes_with_options};
use crate::ast::{NodeData, Span};
use crate::{Language, ParseErrorKind, ParseOptions, TokenKind, parse_with_options};
use bumpalo::Bump;

fn options(language: Language) -> ParseOptions {
  ParseOptions {
    language,
    ..ParseOptions::default()
  }
}

#[track_caller]
fn assert_accepts_ts(source: &str) {
  let arena = Bump::new();
  if let Err(error) = parse_with_options(source, &arena, options(Language::TypeScript)) {
    panic!("{source:?}: {error}");
  }
}

#[test]
fn parses_as_and_satisfies_expressions() {
  assert_shapes_with_options(
    &[
      ("a as T", "(as a (ref T))"),
      ("a satisfies T", "(satisfies a (ref T))"),
      ("a as const", "(as a (ref const))"),
      ("a as T as U", "(as (as a (ref T)) (ref U))"),
      (
        "a as const satisfies T",
        "(satisfies (as a (ref const)) (ref T))",
      ),
      ("a.b(c) as T[]", "(as (call (. a b) c) (array (ref T)))"),
      ("a as () => void", "(as a (fn (): void))"),
      ("a as A<B> | C", "(as a (| (ref A (ref B)) (ref C)))"),
      ("(a as T)", "(group (as a (ref T)))"),
      // 断言之后的 `?` 开始条件表达式，类型停在 JSDoc 后缀 `T?` 之前。
      ("a as T ? b : c", "(? (as a (ref T)) b c)"),
      ("a ? b as T : c", "(? a (as b (ref T)) c)"),
      ("x = a as T", "(= x (as a (ref T)))"),
      // `as` 之后可以换行，之前不能。
      ("a as\nT", "(as a (ref T))"),
    ],
    options(Language::TypeScript),
  );
}

#[test]
fn assertions_bind_like_relational_operators() {
  assert_shapes_with_options(
    &[
      // 比 `as` 结合更紧的运算符留在左操作数里。
      ("a + b as T", "(as (+ a b) (ref T))"),
      ("a << b as T", "(as (<< a b) (ref T))"),
      ("!a as T", "(as (! a) (ref T))"),
      ("a ** b as T", "(as (** a b) (ref T))"),
      // 同级左结合。
      ("a < b as T", "(as (< a b) (ref T))"),
      ("a as T > b", "(> (as a (ref T)) b)"),
      ("a instanceof B as T", "(as (instanceof a B) (ref T))"),
      // 更松的运算符把断言留在右操作数里。
      ("a == b as T", "(== a (as b (ref T)))"),
      ("a && b satisfies T", "(&& a (satisfies b (ref T)))"),
      ("a ?? b as T", "(?? a (as b (ref T)))"),
      // 本层还没有二元运算时，断言之后照常接任何运算符。
      ("a as T * b", "(* (as a (ref T)) b)"),
      ("a as T ** b", "(** (as a (ref T)) b)"),
      ("a + b as T + c", "(+ (as (+ a b) (ref T)) c)"),
      ("a * b as T > c", "(> (as (* a b) (ref T)) c)"),
      // microsoft/TypeScript#63527 只结束当前一层：外层的 `==` 之后照常接 `*`。
      ("a == b + c as T * d", "(* (== a (as (+ b c) (ref T))) d)"),
    ],
    options(Language::TypeScript),
  );
}

#[test]
fn operators_that_bind_tighter_after_an_assertion_end_the_chain() {
  // parser.go `parseBinaryExpressionRest`：去掉断言后 `$$` 会先于 `##` 结合时，`a ## b as T $$ c`
  // 在 `$$` 处结束，随后的 token 不能接在变量声明之后。
  let typescript = options(Language::TypeScript);
  for (tail, offset, found) in [
    ("a + b as T * c;", 11, TokenKind::Star),
    ("a < b as T >> c;", 11, TokenKind::GreaterGreater),
    ("a * b as T ** c;", 11, TokenKind::StarStar),
    ("a ** b as T ** c;", 12, TokenKind::StarStar),
    ("a + b as T as U * c;", 16, TokenKind::Star),
  ] {
    assert_error_with_options(
      typescript,
      tail,
      offset,
      ParseErrorKind::UnexpectedToken {
        expected: TokenKind::Semi,
        found,
      },
    );
  }
  // `reportInvalidExponentiationLeftOperand`：一元运算与 `await` 不能经断言作 `**` 的左操作数。
  for (tail, offset) in [
    ("!a as T ** b;", 8),
    ("-a satisfies T ** b;", 15),
    ("typeof a as T as U ** b;", 19),
  ] {
    assert_error_with_options(
      typescript,
      tail,
      offset,
      ParseErrorKind::UnaryBeforeExponentiation,
    );
  }
  let source = "async function f() { await a as T ** b; }";
  let arena = Bump::new();
  let error = parse_with_options(source, &arena, typescript).unwrap_err();
  assert_eq!(
    (error.offset as usize, error.kind),
    (
      source.find("**").unwrap(),
      ParseErrorKind::UnaryBeforeExponentiation
    )
  );
  // 加括号后合法。
  assert_shapes_with_options(
    &[
      ("(!a as T) ** b", "(** (group (as (! a) (ref T))) b)"),
      ("(a + b as T) * c", "(* (group (as (+ a b) (ref T))) c)"),
    ],
    typescript,
  );
}

#[test]
fn line_break_before_as_inserts_a_semicolon() {
  // `var x = foo\nas (Bar)` 是变量声明之后调用名为 `as` 的函数。
  let arena = Bump::new();
  let source = "var x = a\nas(T);\nvar y = b\nsatisfies;";
  let ast = parse_with_options(source, &arena, options(Language::TypeScript)).unwrap();
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    panic!("program expected");
  };
  assert_eq!(ast.children(statements).len(), 4);
}

#[test]
fn assertion_spans_cover_the_type() {
  let arena = Bump::new();
  let source = "var x = a + b as T satisfies U[];";
  let ast = parse_with_options(source, &arena, options(Language::TypeScript)).unwrap();
  let outer = super::expressions::initializer(&ast);
  assert_eq!(ast.span(outer), Span::new(8, 32));
  let NodeData::SatisfiesExpression { expression, ty } = ast.data(outer) else {
    panic!("expected SatisfiesExpression, got {:?}", ast.data(outer));
  };
  assert_eq!(ast.span(expression), Span::new(8, 18));
  assert_eq!(ast.source_text(ast.span(ty)), "U[]");
}

#[test]
fn assertions_in_statement_heads_and_case_tests() {
  // parser.go `parseIfStatement`、`parseWhileStatement`、`parseDoStatement`、`parseSwitchStatement`
  // 与 `parseCaseClause` 用 `parseExpressionAllowIn` 解析，其中包括断言。
  for source in [
    "if (a as boolean) {}",
    "while (a satisfies T) {}",
    "do {} while (a as boolean)",
    "switch (a as T) { case b as T: case c satisfies U: }",
    "for (a as T;;);",
    "for (;; a as T);",
    "var f = (a): T => a as T;",
    "var g = a ? (b) : c => c as T;",
  ] {
    assert_accepts_ts(source);
  }
}

#[test]
fn assertions_are_not_left_hand_side_expressions() {
  // parser.go `parseAssignmentExpressionOrHigher`：断言不是 LeftHandSideExpression。
  let typescript = options(Language::TypeScript);
  for tail in ["a as T = b;", "a satisfies T += b;", "a as T >>= b;"] {
    assert_error_with_options(typescript, tail, 0, ParseErrorKind::InvalidAssignmentTarget);
  }
  // 括号中的断言作目标时由 checker 校验（`checkReferenceExpression`），语法上接受；binder 的
  // `checkStrictModeEvalOrArguments` 只检查直接的标识符。
  for source in [
    "(a as T) = b;",
    "(a satisfies T) += b;",
    "(a as T)++; --(a as T);",
    "[a as T] = b; ({ a: b as T, ...(c as U) } = d);",
    "for (a as T in b); for (a as T of b);",
    "(eval as any) = 1;",
  ] {
    assert_accepts_ts(source);
  }
  // `isParenthesizedArrowFunctionExpression` 在 `a` 之后见 `as` 判定不是箭头函数。
  let arena = Bump::new();
  let error = parse_with_options("(a as T) => a;", &arena, typescript).unwrap_err();
  assert!(error.kind.is_syntax_error(), "{error}");
}

#[test]
fn assertions_are_syntax_errors_in_javascript() {
  let javascript = options(Language::JavaScript);
  for (tail, offset) in [("a as T;", 2), ("a satisfies T;", 2), ("a as const;", 2)] {
    assert_error_with_options(
      javascript,
      tail,
      offset,
      ParseErrorKind::UnexpectedToken {
        expected: TokenKind::Semi,
        found: TokenKind::Ident,
      },
    );
  }
  // 换行之后是新的语句：`as` 只是标识符。
  let arena = Bump::new();
  parse_with_options("var x = a\nas(T);", &arena, javascript).unwrap();
}
