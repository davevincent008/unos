//! Annex B.1.1 的 HTML 风格注释（ES2026 §B.1.1）：只在 JavaScript Script 中识别。
//!
//! 合法用例与“把注释换成等长 `//` 注释”的源码比较 `Ast::tree()`，节点、span 与换行
//! 引起的 ASI 都必须一致。
//!
//! Test262 `2e58f87d8350ad51224617a041c6e041d52f8444`：
//! `test/annexB/language/comments/single-line-html-{open,close}*.js`、
//! `multi-line-html-close.js`、`single-line-html-close-first-line-{1,2,3}.js`，以及
//! `test/language/module-code/comment-*-html-*.js`（Module 中不识别）。

use super::expressions::{assert_shapes_with_options, shape};
use crate::ast::NodeData;
use crate::{Language, ParseErrorKind, ParseOptions, SourceType, TokenKind, parse_with_options};
use bumpalo::Bump;

fn options(language: Language, source_type: SourceType) -> ParseOptions {
  ParseOptions {
    language,
    source_type,
    ..ParseOptions::default()
  }
}

/// `source` 与 `expected` 等长，只把 HTML 风格注释的起始符换成 `//` 加空格。
fn assert_same_tree(source: &str, expected: &str) {
  assert_eq!(source.len(), expected.len(), "{source:?}");
  let script = options(Language::JavaScript, SourceType::Script);
  let arena = Bump::new();
  let actual = parse_with_options(source, &arena, script)
    .unwrap_or_else(|error| panic!("{source:?}: {error}"));
  let reference = parse_with_options(expected, &arena, script)
    .unwrap_or_else(|error| panic!("{expected:?}: {error}"));
  assert_eq!(
    format!("{:#?}", actual.tree()),
    format!("{:#?}", reference.tree()),
    "{source:?}"
  );
}

#[test]
fn html_open_comments_anywhere_in_scripts() {
  // §B.1.1 Comment 新增的 §B.1.1 SingleLineHTMLOpenComment :: `<!--` SingleLineCommentChars?，
  // 不要求位于行首；
  // 注释结束处的换行照常参与 ASI。
  for (source, expected) in [
    ("var a = 1; <!-- x", "var a = 1; //   x"),
    ("var a = b <!-- c\n;", "var a = b //   c\n;"),
    ("<!--\nvar a;", "//  \nvar a;"),
    ("var a = 1 <!-- x\nvar b", "var a = 1 //   x\nvar b"),
  ] {
    assert_same_tree(source, expected);
  }
}

#[test]
fn html_close_comments_at_the_start_of_a_line() {
  // §B.1.1 SingleLineHTMLCloseComment :: LineTerminatorSequence HTMLCloseComment，以及
  // §B.1.1 MultiLineComment 含换行时后接的 §B.1.1 HTMLCloseComment（换行前的部分是
  // §B.1.1 FirstCommentLine）。HTMLCloseComment 前可以有 §B.1.1 WhiteSpaceSequence 与
  // §B.1.1 SingleLineDelimitedCommentSequence，即不含换行的 §B.1.1 SingleLineDelimitedComment。
  // 块注释主体是 §B.1.1 SingleLineDelimitedCommentChars：§B.1.1 SingleLineNotAsteriskChar（含 `/`），
  // 或 `*` 后接 §B.1.1 SingleLinePostAsteriskCommentChars（连续的 `*`，或
  // §B.1.1 SingleLineNotForwardSlashOrAsteriskChar）。
  for (source, expected) in [
    ("function f(\n--> c\n){}", "function f(\n//  c\n){}"),
    ("var a\n-->x", "var a\n// x"),
    ("var a = b\r\n  --> x", "var a = b\r\n  //  x"),
    ("var a = 1/*\n*/--> x\n;", "var a = 1/*\n*///  x\n;"),
    ("var a\n/* 1 */ /* 2 */-->", "var a\n/* 1 */ /* 2 */// "),
    ("var a = 1/* a*b\n*/--> x\n;", "var a = 1/* a*b\n*///  x\n;"),
    (
      "var a\n /* a*b** */\t/*/ **/--> x",
      "var a\n /* a*b** */\t/*/ **///  x",
    ),
  ] {
    assert_same_tree(source, expected);
  }
}

#[test]
fn html_close_comments_on_the_first_line() {
  // 源码起点的词法目标是 §B.1.1 InputElementHashbangOrRegExp，它接受 HTMLCloseComment
  // （single-line-html-close-first-line-*.js）。
  for (source, expected) in [
    ("-->", "// "),
    ("--> a\nvar b;", "//  a\nvar b;"),
    ("  --> a\nvar b;", "  //  a\nvar b;"),
    (
      "/* a */ /* b */ --> c\nvar d;",
      "/* a */ /* b */ //  c\nvar d;",
    ),
    ("#!x\n--> a\nvar b;", "#!x\n//  a\nvar b;"),
  ] {
    assert_same_tree(source, expected);
  }
}

#[test]
fn minus_minus_greater_without_a_preceding_line_break() {
  // 不在行首时 `-->` 是 `--` 后接 `>`：源码第一个 token 之后的 `-->` 也不是注释。
  let script = options(Language::JavaScript, SourceType::Script);
  assert_shapes_with_options(&[("b --> c", "(> (b --) c)")], script);
  for source in ["a-->b", "a /* x */ --> b"] {
    let arena = Bump::new();
    let ast = parse_with_options(source, &arena, script).unwrap();
    let NodeData::Program { statements } = ast.data(ast.root()) else {
      panic!("program expected");
    };
    let [statement] = ast.children(statements) else {
      panic!("{source:?}: expected one statement");
    };
    let NodeData::ExpressionStatement { expression } = ast.data(*statement) else {
      panic!("{source:?}: expected an expression statement");
    };
    assert_eq!(shape(&ast, expression), "(> (a --) b)", "{source:?}");
  }
}

#[test]
fn html_close_comments_only_in_javascript_scripts() {
  // ES2026 §12.4 与 Annex B.1.1：Module 不识别。
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/module-code/comment-single-line-html-close.js
  // TypeScript main: tsc/internal/scanner/scanner.go (Scan) has no HTML-like comments.
  let source = "function f(\n--> c\n){}";
  for (language, source_type) in [
    (Language::JavaScript, SourceType::Module),
    (Language::TypeScript, SourceType::Script),
    (Language::TypeScript, SourceType::Module),
  ] {
    let arena = Bump::new();
    let error = parse_with_options(source, &arena, options(language, source_type)).unwrap_err();
    assert_eq!(error.offset as usize, source.find("--").unwrap());
    assert_eq!(
      error.kind,
      ParseErrorKind::UnexpectedToken {
        expected: TokenKind::Ident,
        found: TokenKind::MinusMinus,
      }
    );
  }
  // 首行的 `-->` 在 Module 中同样是 `--` 后接 `>`。
  let arena = Bump::new();
  let module = options(Language::JavaScript, SourceType::Module);
  assert!(
    parse_with_options("--> a", &arena, module)
      .unwrap_err()
      .kind
      .is_syntax_error()
  );
}
