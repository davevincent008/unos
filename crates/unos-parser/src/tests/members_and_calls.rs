//! 成员访问 `a.b`、`a[b]` 与调用 `f(x)`：ES2026 §13.3（MemberExpression、CallExpression、
//! Arguments）。TypeScript main（`502a981024b79219b447ed5f376a529df50118e3`）在
//! `tsc/internal/parser/parser.go` 的 `parseMemberExpressionRest` 和 `parseCallExpressionRest`
//! 中用同样的循环解析这些后缀，两种模式共用同一组用例。

use super::expressions::{PREFIX, assert_error_with_options, assert_shapes_with_options};
use crate::ast::{NodeData, Span};
use crate::{Language, ParseErrorKind, ParseOptions, SourceType, TokenKind, parse_with_options};
use bumpalo::Bump;

fn options(language: Language) -> ParseOptions {
  ParseOptions {
    language,
    ..ParseOptions::default()
  }
}

const BOTH: [Language; 2] = [Language::JavaScript, Language::TypeScript];

#[test]
fn parses_member_and_call_chains() {
  // ES2026 §13.3 MemberExpression（`.`、`[]`）与 §13.3 CallExpression；首次调用 `f(a)` 是
  // §13.3 CallMemberExpression（CoverCallExpressionAndAsyncArrowHead 覆盖的形式），实参是
  // §13.3 Arguments。
  for language in BOTH {
    assert_shapes_with_options(
      &[
        ("a.b", "(. a b)"),
        ("a[b]", "([] a b)"),
        ("f()", "(call f)"),
        ("f(a, b)", "(call f a b)"),
        // ES2017 起 Arguments 允许尾逗号（ES2026 §13.3 `( ArgumentList , )`）
        ("f(a, b,)", "(call f a b)"),
        ("a.b[c](d).e", "(. (call ([] (. a b) c) d) e)"),
        ("f()()", "(call (call f))"),
        ("a[b][c]", "([] ([] a b) c)"),
        ("a[b + c]", "([] a (+ b c))"),
        ("f(g(x), y + 1)", "(call f (call g x) (+ y 1))"),
        ("(a).b", "(. (group a) b)"),
        ("(f)(a)", "(call (group f) a)"),
        ("'s'.length", "(. \"s\" length)"),
        // 数字后紧跟的 `.` 属于小数；空格之后才是成员访问
        ("1 .x", "(. 1 x)"),
        ("1(0)", "(call 1 0)"),
        ("null.x", "(. null x)"),
        ("true[0]", "([] true 0)"),
        ("async(x)", "(call async x)"),
        ("async.x", "(. async x)"),
      ],
      options(language),
    );
  }
}

#[test]
fn members_and_calls_bind_tighter_than_operators() {
  // ES2026 §13.3 LeftHandSideExpression 是一元、更新和 `**` 运算的操作数。
  for language in BOTH {
    assert_shapes_with_options(
      &[
        ("-a.b", "(- (. a b))"),
        ("a.b ** c", "(** (. a b) c)"),
        ("a ** b.c", "(** a (. b c))"),
        ("++a.b", "(++ (. a b))"),
        ("a[0]--", "(([] a 0) --)"),
        ("a.b + f(c) * d[e]", "(+ (. a b) (* (call f c) ([] d e)))"),
        ("a ?? b(c)", "(?? a (call b c))"),
      ],
      options(language),
    );
    // §13.6：`-a.b` 仍是未加括号的一元表达式
    assert_error_with_options(
      options(language),
      "-a.b ** c;",
      5,
      ParseErrorKind::UnaryBeforeExponentiation,
    );
  }
}

#[test]
fn property_names_are_identifier_names() {
  // ES2026 §13.3 `MemberExpression . IdentifierName`：保留字和 Module 中的 `await` 都可以作属性名；
  // 转义按解码值保存。TypeScript main 的 parseRightSideOfDot 对属性访问允许转义。
  let source = r"var x = a.if.null.class.await.if;";
  for (language, source_type) in [
    (Language::JavaScript, SourceType::Script),
    (Language::JavaScript, SourceType::Module),
    (Language::TypeScript, SourceType::Module),
  ] {
    let arena = Bump::new();
    let options = ParseOptions {
      language,
      source_type,
      ..ParseOptions::default()
    };
    let ast = parse_with_options(source, &arena, options).unwrap();
    let names: Vec<&str> = ast
      .node_data()
      .iter()
      .filter_map(|data| match *data {
        NodeData::StaticMemberExpression { property, .. } => match ast.data(property) {
          NodeData::Identifier { text } => Some(ast.text(text)),
          other => panic!("property must be an identifier, got {other:?}"),
        },
        _ => None,
      })
      .collect();
    assert_eq!(names, ["if", "null", "class", "await", "if"], "{options:?}");
  }
}

#[test]
fn records_member_and_call_spans() {
  let source = "var x = a.b[c](d, e,);";
  let arena = Bump::new();
  let ast = parse_with_options(source, &arena, options(Language::JavaScript)).unwrap();
  let span = |kind: fn(&NodeData) -> bool| {
    let id = ast.node_data().iter().position(kind).unwrap();
    ast.node_spans()[id]
  };
  let at = |text: &str| {
    let start = PREFIX.len();
    Span::new(start, start + text.len())
  };
  assert_eq!(
    span(|data| matches!(data, NodeData::StaticMemberExpression { .. })),
    at("a.b")
  );
  assert_eq!(
    span(|data| matches!(data, NodeData::ComputedMemberExpression { .. })),
    at("a.b[c]")
  );
  assert_eq!(
    span(|data| matches!(data, NodeData::CallExpression { .. })),
    at("a.b[c](d, e,)")
  );
  let NodeData::CallExpression { arguments, .. } = ast
    .node_data()
    .iter()
    .copied()
    .find(|data| matches!(data, NodeData::CallExpression { .. }))
    .unwrap()
  else {
    unreachable!()
  };
  assert_eq!(ast.children(arguments).len(), 2);
}

#[test]
fn reports_malformed_members_and_calls() {
  use ParseErrorKind::{ExpectedExpression, ExpectedPropertyName, UnexpectedToken};
  use TokenKind::{Dot, Ident, LBracket, LParen, RBracket, RParen, Semi};
  for language in BOTH {
    for (tail, offset, kind) in [
      ("a.;", 2, ExpectedPropertyName),
      ("a.(b);", 2, ExpectedPropertyName),
      ("a.'b';", 2, ExpectedPropertyName),
      // TS1011（parseElementAccessExpressionRest）与 ES2026 §13.3 都要求索引表达式
      ("a[];", 2, ExpectedExpression),
      // TS1135（checkGrammarForOmittedArgument）：省略的实参
      ("f(,);", 2, ExpectedExpression),
      ("f(a,,b);", 4, ExpectedExpression),
      (
        "f(a b);",
        4,
        UnexpectedToken {
          expected: RParen,
          found: Ident,
        },
      ),
      (
        "a[b c];",
        4,
        UnexpectedToken {
          expected: RBracket,
          found: Ident,
        },
      ),
      (
        "a[b;",
        3,
        UnexpectedToken {
          expected: RBracket,
          found: Semi,
        },
      ),
      // ES2026 §13.4：后置更新表达式不是 LeftHandSideExpression，不能再被调用或访问成员
      (
        "a++(b);",
        3,
        UnexpectedToken {
          expected: Semi,
          found: LParen,
        },
      ),
      (
        "a++.b;",
        3,
        UnexpectedToken {
          expected: Semi,
          found: Dot,
        },
      ),
      (
        "a++[b];",
        3,
        UnexpectedToken {
          expected: Semi,
          found: LBracket,
        },
      ),
      // `.` 和 `]` 不能开始表达式
      ("a + .b;", 4, ExpectedExpression),
      ("];", 0, ExpectedExpression),
    ] {
      assert_error_with_options(options(language), tail, offset, kind);
    }
  }
}

#[test]
fn line_breaks_before_suffixes_do_not_insert_semicolons() {
  // ES2026 §12.10.1 规则 1 只在 offending token 前插入分号；`(`、`[`、`.` 能延续表达式。
  // §12.10.2 的例子 `a = b + c\n(d + e).print()` 是调用。
  for language in BOTH {
    assert_shapes_with_options(
      &[
        ("a\n(b)", "(call a b)"),
        ("a\n[b]", "([] a b)"),
        ("a\n.b", "(. a b)"),
        ("a.\nb", "(. a b)"),
        ("a /* \n */ .b\n(c)", "(call (. a b) c)"),
      ],
      options(language),
    );
  }
  let source = "function f(a) { return a\n.b; }";
  let arena = Bump::new();
  parse_with_options(source, &arena, options(Language::JavaScript)).unwrap();
}

#[test]
fn typescript_rejects_a_name_pair_after_a_dot_and_line_break() {
  // TypeScript main parser.go 的 parseRightSideOfDot：`.` 之后换行、名称后在同一行紧跟另一个
  // 名称或关键字时报 TS1003 Identifier expected，位置在 `.` 之后。ES2026 §13.3 没有这条限制。
  for tail in ["a.\nb in c;", "a.\nb as T;", "a.\nif x;"] {
    let source = format!("{PREFIX}{tail}");
    let arena = Bump::new();
    let error = parse_with_options(&source, &arena, options(Language::TypeScript)).unwrap_err();
    assert_eq!(
      (error.offset as usize, error.kind),
      (PREFIX.len() + 2, ParseErrorKind::ExpectedPropertyName),
      "{source:?}"
    );
  }
  assert_shapes_with_options(
    &[("a.\nb in c", "(in (. a b) c)")],
    options(Language::JavaScript),
  );
  // 名称后换行时不适用
  assert_shapes_with_options(
    &[("a.\nb\n+ c", "(+ (. a b) c)")],
    options(Language::TypeScript),
  );
}

#[test]
fn long_member_and_call_chains_do_not_accumulate_depth() {
  // 后缀在同一层循环里接上，长链不受嵌套上限约束，解析耗时线性增长。
  for language in BOTH {
    for chain in [
      format!("a{}", ".b".repeat(10_000)),
      format!("f{}", "()".repeat(10_000)),
      format!("a{}", "[0]".repeat(10_000)),
    ] {
      let source = format!("{PREFIX}{chain};");
      let arena = Bump::new();
      parse_with_options(&source, &arena, options(language)).unwrap();
    }
  }
}

#[test]
fn nested_indexes_and_arguments_count_toward_the_nesting_limit() {
  for language in BOTH {
    let options = ParseOptions {
      max_nesting_depth: 3,
      ..options(language)
    };
    for (accepted, rejected, offset) in [
      ("a[a[a]];", "a[a[a[a]]];", 6),
      ("f(f(a));", "f(f(f(a)));", 6),
    ] {
      let arena = Bump::new();
      parse_with_options(&format!("{PREFIX}{accepted}"), &arena, options).unwrap();
      assert_error_with_options(
        options,
        rejected,
        offset,
        ParseErrorKind::NestingTooDeep { limit: 3 },
      );
    }
  }
}
