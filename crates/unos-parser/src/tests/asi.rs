//! ES2026 §12.10 自动分号插入（ASI）。
//!
//! 当前子集里以分号结尾的语句是 `var`、`return`、表达式语句、`throw`、`debugger`、`break`、
//! `continue` 和 do-while。插入的分号总是结束一条非空语句，不会成为空语句或 `for` 头部的分号；
//! §12.10.1 的这项覆盖条件留到 `for` 实现时再测。TypeScript main 的 tsc/internal/parser/parser.go
//! （canParseSemicolon、parseSemicolon、parseVariableStatement、parseReturnStatement、parseDoStatement）
//! 只看 `;`、`}`、源码末尾和前方换行，在当前子集中与 JavaScript 行为相同，
//! 因此每个用例两种模式各跑一次。

use crate::ast::{Ast, BinaryOp, NodeData, NodeId, UnaryOp};
use crate::{Language, ParseErrorKind, ParseOptions, TokenKind, parse_with_options};
use bumpalo::Bump;

const LANGUAGES: [Language; 2] = [Language::JavaScript, Language::TypeScript];

/// 五种行终止符，以及含换行的块注释和以 PS 结尾的行注释。
const LINE_BREAKS: [&str; 7] = [
  "\n",
  "\r",
  "\r\n",
  "\u{2028}",
  "\u{2029}",
  "/*\r\n*/",
  "//注释\u{2029}",
];

fn options(language: Language) -> ParseOptions {
  ParseOptions {
    language,
    ..ParseOptions::default()
  }
}

/// 两种模式下分别解析 `source`，把 AST 交给 `check`。
fn for_each_mode(source: &str, check: impl Fn(&Ast<'_, '_>)) {
  for language in LANGUAGES {
    let arena = Bump::new();
    let ast = parse_with_options(source, &arena, options(language))
      .unwrap_or_else(|error| panic!("{language:?} {source:?}: {error}"));
    check(&ast);
  }
}

fn statements<'a>(ast: &'a Ast<'_, '_>) -> &'a [NodeId] {
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    panic!("program expected");
  };
  ast.children(statements)
}

fn function_body<'a>(ast: &'a Ast<'_, '_>) -> &'a [NodeId] {
  let [function] = statements(ast) else {
    panic!("one function expected");
  };
  let NodeData::FunctionDeclaration { body, .. } = ast.data(*function) else {
    panic!("function expected");
  };
  ast.children(body)
}

/// 每个节点覆盖的源码原文。
fn texts<'src>(ast: &Ast<'src, '_>, ids: &[NodeId]) -> Vec<&'src str> {
  ids
    .iter()
    .map(|&id| ast.source_text(ast.span(id)))
    .collect()
}

fn declarator_count(ast: &Ast<'_, '_>, statement: NodeId) -> usize {
  let NodeData::VariableDeclaration { declarations, .. } = ast.data(statement) else {
    panic!("variable declaration expected");
  };
  ast.children(declarations).len()
}

fn assert_error(source: &str, offset: usize, kind: &ParseErrorKind) {
  for language in LANGUAGES {
    let arena = Bump::new();
    let error = parse_with_options(source, &arena, options(language)).unwrap_err();
    assert!(
      error.kind.is_syntax_error(),
      "{language:?} {source:?}: {error}"
    );
    assert_eq!(
      (error.offset as usize, &error.kind),
      (offset, kind),
      "{language:?} {source:?}"
    );
  }
}

#[test]
fn inserts_semicolons_at_end_of_input() {
  // ES2026 §12.10.1 rule 2. The inserted semicolon occupies no source, so each
  // declaration ends at its last token.
  for (source, statement) in [
    ("var age = 18", "var age = 18"),
    ("var x", "var x"),
    ("var x, y = 1", "var x, y = 1"),
    ("var x /*注释*/ ", "var x"),
    ("var x = (1) // 注释", "var x = (1)"),
    ("var x = a++\n", "var x = a++"),
  ] {
    for_each_mode(source, |ast| {
      assert_eq!(texts(ast, statements(ast)), [statement], "{source:?}");
    });
  }
}

#[test]
fn inserts_semicolons_before_line_breaks() {
  // ES2026 §12.10.1 rule 1: `var` and `function` cannot continue the previous declaration.
  for gap in LINE_BREAKS {
    let source = format!("var a = 1{gap}var b{gap}function f() {{}}");
    for_each_mode(&source, |ast| {
      assert_eq!(
        texts(ast, statements(ast)),
        ["var a = 1", "var b", "function f() {}"],
        "{source:?}"
      );
    });
  }
}

#[test]
fn inserts_semicolons_before_closing_brace() {
  // ES2026 §12.10.1 rule 1: the offending token is `}`.
  for (source, statement) in [
    ("function f(a) { var b = a }", "var b = a"),
    ("function f(a) { return a }", "return a"),
    ("function f(a) { return a/*注*/}", "return a"),
    ("function f(a) {return(a)}", "return(a)"),
  ] {
    for_each_mode(source, |ast| {
      assert_eq!(texts(ast, function_body(ast)), [statement], "{source:?}");
    });
  }
}

#[test]
fn return_argument_must_start_on_the_same_line() {
  // ES2026 §12.10.1 rule 3 and §14.10: `return [no LineTerminator here] Expression` is a
  // restricted production, so a line break ends an argument-less return. An explicit `;`
  // after the line break is not a restricted token and still terminates the statement.
  // Line breaks inside the argument are allowed.
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/statements/return/line-terminators.js
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/asi/S7.9_A3.js
  for gap in LINE_BREAKS {
    for (body, statement, argument) in [
      (format!("return{gap}"), "return".to_owned(), None),
      (format!("return{gap};"), format!("return{gap};"), None),
      (
        format!("return a{gap}+ 1{gap}"),
        format!("return a{gap}+ 1"),
        Some(format!("a{gap}+ 1")),
      ),
    ] {
      let source = format!("function f(a) {{ {body}}}");
      for_each_mode(&source, |ast| {
        let [statement_id] = function_body(ast) else {
          panic!("one statement expected in {source:?}");
        };
        let NodeData::ReturnStatement {
          argument: argument_id,
        } = ast.data(*statement_id)
        else {
          panic!("return statement expected in {source:?}");
        };
        assert_eq!(ast.source_text(ast.span(*statement_id)), statement);
        assert_eq!(
          argument_id.map(|id| ast.source_text(ast.span(id))),
          argument.as_deref(),
          "{source:?}"
        );
      });
    }
  }
}

#[test]
fn does_not_insert_semicolons_before_tokens_that_continue_the_declaration() {
  // ES2026 §12.10.1 rule 1 applies only to a token that no production allows.
  // Test262 var statement cases (each source ends at EOF, where rule 2 applies):
  // https://github.com/tc39/test262/tree/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/asi
  // S7.9_A7_T1, T2, T4, T5, T6, T8 and T9.
  for (source, declarators) in [
    ("var x\n= 1", 1),
    ("var x = \n1", 1),
    ("var\nx", 1),
    ("var\nx \n= \n1", 1),
    ("var x, \ny", 2),
    ("var x \n,y", 2),
    ("var \nx \n,y = 1", 2),
    // ES2026 §12.10.3.1: a leading binary operator continues the expression.
    ("var a = 1\n+ 2\n* 3\n/ 4\n** 5", 1),
    (
      "var a = b\n- c\n% d\n== e\n!== f\n& g\n^ h\n| i\n&& j\n|| k",
      1,
    ),
    ("var a = b\nin c\ninstanceof d\n?? e", 1),
  ] {
    for_each_mode(source, |ast| {
      let [statement] = statements(ast) else {
        panic!("one declaration expected in {source:?}");
      };
      assert_eq!(ast.source_text(ast.span(*statement)), source);
      assert_eq!(declarator_count(ast, *statement), declarators, "{source:?}");
    });
  }
}

#[test]
fn unary_operators_on_later_lines_stay_in_the_initializer() {
  // TypeScript main: tsc/testdata/tests/cases/compiler/asiArith.ts (no .errors.txt baseline).
  // `x + + + y` spans several lines and parses as `x + (+(+y))`; ASI only ends it
  // before the next `var`.
  let source = "var z =\n\nx\n\n+\n\n+\n\n+\n\ny\n\n\nvar a = 1;";
  for_each_mode(source, |ast| {
    let [first, second] = statements(ast) else {
      panic!("two declarations expected");
    };
    assert_eq!(
      ast.source_text(ast.span(*first)),
      "var z =\n\nx\n\n+\n\n+\n\n+\n\ny"
    );
    assert_eq!(ast.source_text(ast.span(*second)), "var a = 1;");
    let (_, Some(initializer)) = super::only_var_declarator(ast, *first) else {
      panic!("initializer expected");
    };
    let NodeData::BinaryExpression {
      operator: BinaryOp::Add,
      right,
      ..
    } = ast.data(initializer)
    else {
      panic!("addition expected");
    };
    let NodeData::UnaryExpression {
      operator: UnaryOp::Plus,
      argument,
    } = ast.data(right)
    else {
      panic!("unary plus expected");
    };
    assert!(matches!(
      ast.data(argument),
      NodeData::UnaryExpression {
        operator: UnaryOp::Plus,
        ..
      }
    ));
  });
}

#[test]
fn does_not_insert_semicolons_on_the_same_line() {
  // ES2026 §12.10.1 rule 1 requires a preceding line break, `}` or (for do-while) `)`.
  // ES2026 §12.10.2: `{ 1 2 } 3` is not a valid sentence even with ASI.
  let semi = |found| ParseErrorKind::UnexpectedToken {
    expected: TokenKind::Semi,
    found,
  };
  for (prefix, suffix, found) in [
    ("var a = 1 ", "var b = 2", TokenKind::Var),
    (
      "var a = 1 /*注释*/ ",
      "function f() {}",
      TokenKind::Function,
    ),
    ("function f(a) { return a ", "return a }", TokenKind::Return),
    (
      "function f(a) { var b = a ",
      "return b }",
      TokenKind::Return,
    ),
    ("function f(a) { return a ", "a }", TokenKind::Ident),
  ] {
    assert_error(&format!("{prefix}{suffix}"), prefix.len(), &semi(found));
  }
}

#[test]
fn inserted_semicolons_do_not_repair_the_next_token() {
  // ES2026 §12.10.1: after insertion the parse continues normally, so a stray `}`,
  // an unclosed function body or an incomplete declaration is still a syntax error.
  // TypeScript main reports TS1128 for a top-level `}` (parser.go parseStatement) and
  // TS1108 in tsc/testdata/baselines/reference/compiler/asiReturn.errors.txt.
  let stray_brace = ParseErrorKind::UnexpectedToken {
    expected: TokenKind::Eof,
    found: TokenKind::RBrace,
  };
  for source in ["var a = 1 }", "var a = 1\n}", "function f() {} }"] {
    assert_error(source, source.len() - 1, &stray_brace);
  }
  for source in ["function f() { return 1", "function f() { var a"] {
    assert_error(
      source,
      source.len(),
      &ParseErrorKind::UnterminatedFunctionBody,
    );
  }
  for gap in LINE_BREAKS {
    let source = format!("function f() {{ return{gap}");
    assert_error(
      &source,
      source.len(),
      &ParseErrorKind::UnterminatedFunctionBody,
    );
  }
  // A semicolon is never inserted where it would leave `var` without a declarator
  // or an initializer without an expression.
  for source in ["var", "var\n"] {
    assert_error(
      source,
      source.len(),
      &ParseErrorKind::UnexpectedToken {
        expected: TokenKind::Ident,
        found: TokenKind::Eof,
      },
    );
  }
  assert_error("var a =\n", 8, &ParseErrorKind::ExpectedExpression);
  assert_error(
    "// asiReturn.ts\nreturn",
    16,
    &ParseErrorKind::ReturnOutsideFunction,
  );
}

#[test]
fn do_while_ends_after_its_closing_parenthesis() {
  // ES2026 §12.10.1 规则 1 的第三种情况：`)` 之后的 offending token 前插入分号，作为 do-while
  // 的结尾分号，不要求换行。TypeScript main parser.go 的 `parseDoStatement` 用
  // `parseOptional(SemicolonToken)`，结果相同。
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/asi/do-while-same-line.js
  for (source, expected) in [
    (
      "var x; do break ; while (0) x = 42;",
      vec!["var x;", "do break ; while (0)", "x = 42;"],
    ),
    (
      "do do do ; while (x) while (x) while (x) x = 39;",
      vec!["do do do ; while (x) while (x) while (x)", "x = 39;"],
    ),
    ("do {} while (false)", vec!["do {} while (false)"]),
    ("do {} while (false);;", vec!["do {} while (false);", ";"]),
  ] {
    for_each_mode(source, |ast| {
      assert_eq!(texts(ast, statements(ast)), expected, "{source:?}");
    });
  }
  // 规则 1 只在 `)` 之后为 do-while 补分号；循环体中的表达式语句仍要求 `;`、`}` 或换行。
  assert_error(
    "do x while (0)",
    5,
    &ParseErrorKind::UnexpectedToken {
      expected: TokenKind::Semi,
      found: TokenKind::While,
    },
  );
  for line_break in LINE_BREAKS {
    let source = format!("do x{line_break}while (0)");
    for_each_mode(&source, |ast| {
      assert_eq!(texts(ast, statements(ast)), [source.as_str()]);
    });
  }
}

#[test]
fn throw_argument_must_start_on_the_same_line() {
  // ES2026 §14.14 `throw [no LineTerminator here] Expression`，换行在注释中也算。表达式不可省略，
  // 所以不能在换行处插入分号。tsc 的 `checkThrowStatement` 在 `throw` 结束处报 TS1142。
  for line_break in LINE_BREAKS {
    assert_error(
      &format!("throw{line_break}a;"),
      5,
      &ParseErrorKind::LineBreakAfterThrow,
    );
  }
  assert_error(
    "throw /* 注释 */\n  a;",
    5,
    &ParseErrorKind::LineBreakAfterThrow,
  );
  // 同一行的块注释不含换行，不影响
  for_each_mode("throw /* 注释 */ a\nb", |ast| {
    assert_eq!(texts(ast, statements(ast)), ["throw /* 注释 */ a", "b"]);
  });
}

#[test]
fn break_and_continue_end_before_a_line_break() {
  // ES2026 §14.8、§14.9 `break [no LineTerminator here] LabelIdentifier`：换行后的名称是下一条
  // 语句，不是标签。
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/statements/break/line-terminators.js
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/statements/continue/line-terminators.js
  for keyword in ["break", "continue"] {
    for line_break in LINE_BREAKS {
      let source = format!("while (a) {keyword}{line_break}b;");
      for_each_mode(&source, |ast| {
        assert_eq!(
          texts(ast, statements(ast)),
          [format!("while (a) {keyword}").as_str(), "b;"]
        );
      });
    }
  }
}
