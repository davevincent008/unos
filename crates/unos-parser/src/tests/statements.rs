//! 表达式语句、空语句和块语句：ES2026 §14.2 Block、§14.4 EmptyStatement、§14.5
//! ExpressionStatement，以及 §11.2.1 指令序言。TypeScript main（`502a981024b79219b447ed5f376a529df50118e3`）
//! `tsc/internal/parser/parser.go` 的 `parseStatement`、`parseBlock`、`parseEmptyStatement` 和
//! `parseExpressionOrLabeledStatement` 解析同样的形式，共享语法两种模式共用同一组用例。

use crate::ast::{Ast, NodeData, NodeId};
use crate::{
  DEFAULT_MAX_NESTING_DEPTH, Language, ParseErrorKind, ParseOptions, SourceType, TokenKind,
  UnsupportedSyntax, parse_with_options,
};
use bumpalo::Bump;

const BOTH: [Language; 2] = [Language::JavaScript, Language::TypeScript];

fn options(language: Language) -> ParseOptions {
  ParseOptions {
    language,
    ..ParseOptions::default()
  }
}

/// 语句树的紧凑写法：语句写成 `种类[源码原文]`，块写成 `{ … }`，函数只列出函数体。
fn outline(ast: &Ast<'_, '_>, id: NodeId) -> String {
  let list = |range| {
    ast
      .children(range)
      .iter()
      .map(|&child| outline(ast, child))
      .collect::<Vec<_>>()
      .join(" ")
  };
  let text = ast.source_text(ast.span(id));
  match ast.data(id) {
    NodeData::Program { statements } => list(statements),
    NodeData::ExpressionStatement { expression } => {
      // 语句从表达式开始；没有显式分号时也在表达式结尾结束。
      assert_eq!(ast.span(id).start, ast.span(expression).start, "{text:?}");
      format!("expr[{text}]")
    }
    NodeData::EmptyStatement => "empty".to_owned(),
    NodeData::BlockStatement { body } if body.len == 0 => "{}".to_owned(),
    NodeData::BlockStatement { body } => format!("{{ {} }}", list(body)),
    NodeData::VariableDeclaration { .. } => format!("var[{text}]"),
    NodeData::ReturnStatement { .. } => format!("return[{text}]"),
    NodeData::FunctionDeclaration { body, .. } => format!("function{{ {} }}", list(body)),
    other => panic!("unexpected statement {other:?}"),
  }
}

fn assert_outlines(cases: &[(&str, &str)], options: ParseOptions) {
  for &(source, expected) in cases {
    let arena = Bump::new();
    let ast = parse_with_options(source, &arena, options)
      .unwrap_or_else(|error| panic!("{source:?}: {error}"));
    assert_eq!(outline(&ast, ast.root()), expected, "{source:?}");
  }
}

fn assert_error(source: &str, options: ParseOptions, offset: usize, kind: ParseErrorKind) {
  let arena = Bump::new();
  let Err(error) = parse_with_options(source, &arena, options) else {
    panic!("expected an error for {source:?}");
  };
  assert_eq!((error.offset, error.kind), (offset, kind), "{source:?}");
}

#[test]
fn parses_expression_statements() {
  for language in BOTH {
    assert_outlines(
      &[
        ("f();", "expr[f();]"),
        ("a.b(c)", "expr[a.b(c)]"),
        ("a + b * c;", "expr[a + b * c;]"),
        ("(a);", "expr[(a);]"),
        ("'a' + b;", "expr['a' + b;]"),
        ("1;\n2", "expr[1;] expr[2]"),
        ("++x;\nx--", "expr[++x;] expr[x--]"),
        ("async;", "expr[async;]"),
        // ES2026 §12.10.1：`(`、`.` 在完整语法中能延续上一行，不插入分号。
        ("f()\n(g)", "expr[f()\n(g)]"),
        ("a\n.b", "expr[a\n.b]"),
        // ES2026 §12.10.2 `a\n++b`：`++` 前插入分号，它是下一条语句的前置运算符。
        ("a\n++b", "expr[a] expr[++b]"),
        ("var x = a/*\n*/++b;", "var[var x = a] expr[++b;]"),
        ("var x = a/*\n*/--b;", "var[var x = a] expr[--b;]"),
        // ES2026 §13.4：`a++(b)` 不合法，换行后的 `(` 是 offending token。
        ("var x = a++\n(b);", "var[var x = a++] expr[(b);]"),
        // `async` 之后换行，`function` 开始函数声明（ES2026 §15.8 的 [no LineTerminator here]）。
        ("async\nfunction f() {}", "expr[async] function{  }"),
      ],
      options(language),
    );
  }
}

#[test]
fn parses_empty_and_block_statements() {
  for language in BOTH {
    assert_outlines(
      &[
        (";", "empty"),
        (";;", "empty empty"),
        ("{}", "{}"),
        ("{};", "{} empty"),
        ("{ f(); ; }", "{ expr[f();] empty }"),
        ("{ var a; { b } }", "{ var[var a;] { expr[b] } }"),
        // `}` 前自动插入分号（ES2026 §12.10.1 规则 1）。
        ("{ a }\nb", "{ expr[a] } expr[b]"),
        ("{ a\nb }", "{ expr[a] expr[b] }"),
        ("{{{}}}", "{ { {} } }"),
      ],
      options(language),
    );
  }
}

#[test]
fn parses_statements_in_function_bodies() {
  for language in BOTH {
    assert_outlines(
      &[
        (
          "function f(a) { a; { return a } ; }",
          "function{ expr[a;] { return[return a] } empty }",
        ),
        ("function f() { {} }", "function{ {} }"),
      ],
      options(language),
    );
    // ES2026 §12.10.1 规则 3 与 §12.10.2 `return\na + b`：`return` 后换行时语句不带返回值，
    // 下一行开始表达式语句。
    for gap in [
      "\n",
      "\r",
      "\r\n",
      "\u{2028}",
      "\u{2029}",
      "/*\r\n*/",
      "//注释\u{2029}",
    ] {
      let source = format!("function f() {{ return{gap}1; }}");
      assert_outlines(
        &[(&source, "function{ return[return] expr[1;] }")],
        options(language),
      );
    }
  }
}

#[test]
fn sloppy_contextual_words_are_identifier_expressions() {
  // ES2026 §13.1.1：这些名称在非严格 Script 代码中是普通标识符。`let` 之后不是 `[`、`{` 或
  // 名称时不开始声明（§14.3.1）；`using` 之后换行时插入分号。
  assert_outlines(
    &[
      ("let;", "expr[let;]"),
      ("let\n", "expr[let]"),
      ("let + 1;", "expr[let + 1;]"),
      ("yield;", "expr[yield;]"),
      ("await;", "expr[await;]"),
      ("using;", "expr[using;]"),
      ("using\nx", "expr[using] expr[x]"),
    ],
    options(Language::JavaScript),
  );
  // TypeScript 的声明关键字在下一个 token 换行时是普通标识符（parser.go isStartOfDeclaration）。
  assert_outlines(
    &[
      ("type;", "expr[type;]"),
      ("declare\nvar a;", "expr[declare] var[var a;]"),
      ("namespace\nN", "expr[namespace] expr[N]"),
    ],
    options(Language::TypeScript),
  );
}

#[test]
fn let_is_reserved_in_strict_code() {
  // ES2026 §13.1.1：严格模式代码中 `let` 是保留字。TypeScript 始终严格，binder.go 的
  // checkContextualIdentifier 报 TS1212。
  let module = ParseOptions {
    source_type: SourceType::Module,
    ..options(Language::JavaScript)
  };
  for options in [module, options(Language::TypeScript)] {
    for source in ["let;", "let\n"] {
      assert_error(
        source,
        options,
        0,
        ParseErrorKind::ReservedWordAsIdentifier {
          name: "let".to_owned(),
        },
      );
    }
  }
}

#[test]
fn directive_prologues() {
  // ES2026 §11.2.1：只有恰好由字符串字面量构成的表达式语句才是指令，Use Strict Directive
  // 的原文不能含转义或续行。块没有指令序言。这些输入都不切换严格模式，按普通语句接受。
  let escaped = format!("'use{}u0020strict';", '\\');
  let cases = [
    (escaped.as_str(), "expr['use\\u0020strict';]"),
    ("('use strict');", "expr[('use strict');]"),
    ("'use strict' + 1;", "expr['use strict' + 1;]"),
    ("'use strict'\n.length;", "expr['use strict'\n.length;]"),
    ("f(); 'use strict';", "expr[f();] expr['use strict';]"),
    ("{ 'use strict'; }", "{ expr['use strict';] }"),
    ("'use strict ';", "expr['use strict ';]"),
    (
      "function f() { ; 'use strict'; }",
      "function{ empty expr['use strict';] }",
    ),
  ];
  assert_outlines(&cases, options(Language::JavaScript));
  // TypeScript 和 Module 本来就是严格模式，`"use strict"` 只是普通的表达式语句。
  let module = ParseOptions {
    source_type: SourceType::Module,
    ..options(Language::JavaScript)
  };
  for options in [module, options(Language::TypeScript)] {
    assert_outlines(
      &[
        ("'use strict'; f();", "expr['use strict';] expr[f();]"),
        (
          "function f() { \"use strict\" }",
          "function{ expr[\"use strict\"] }",
        ),
      ],
      options,
    );
  }
}

#[test]
fn rejects_unterminated_blocks() {
  for language in BOTH {
    let options = options(language);
    for source in ["{", "{ f() ", "{ {} ", "function f() { {"] {
      assert_error(
        source,
        options,
        source.len(),
        ParseErrorKind::UnexpectedToken {
          expected: TokenKind::RBrace,
          found: TokenKind::Eof,
        },
      );
    }
    // 函数体自身未闭合时仍报 UnterminatedFunctionBody。
    let source = "function f() { {} ";
    assert_error(
      source,
      options,
      source.len(),
      ParseErrorKind::UnterminatedFunctionBody,
    );
  }
}

#[test]
fn rejects_tokens_that_cannot_follow_an_expression_statement() {
  // ES2026 §12.10.1：同一行的 token 不能延续表达式时不插入分号，是语法错误。
  for language in BOTH {
    let options = options(language);
    for (source, offset, found) in [
      ("a b", 2, TokenKind::Ident),
      ("a {}", 2, TokenKind::LBrace),
      ("f() 1", 4, TokenKind::Number),
      ("{ a b }", 4, TokenKind::Ident),
      // 不是 TypeScript 的声明关键字时，同一行的名称仍是语法错误。
      ("types A = B;", 6, TokenKind::Ident),
    ] {
      assert_error(
        source,
        options,
        offset,
        ParseErrorKind::UnexpectedToken {
          expected: TokenKind::Semi,
          found,
        },
      );
    }
    // ES2026 §13.4：后置更新不能被成员访问延续，换行后插入分号，`.` 不能开始语句。
    let source = "var x = a++\n.b;";
    assert_error(source, options, 12, ParseErrorKind::ExpectedExpression);
  }
}

#[test]
fn typescript_declaration_words_are_identifiers_in_javascript() {
  // JavaScript 没有这些声明：关键字是普通标识符，同一行的名称不能接在它之后。tsc 对 JavaScript
  // 文件报告 TS8008 等诊断（program.go 的 getAdditionalJSSyntacticDiagnostics）。
  for (source, offset) in [("type A = B;", 5), ("declare var a;", 8)] {
    let arena = Bump::new();
    let error = parse_with_options(source, &arena, options(Language::JavaScript)).unwrap_err();
    assert_eq!(error.offset, offset, "{source:?}");
    assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
  }
}

#[test]
fn blocks_share_the_nesting_limit_with_expressions() {
  // 每个块加一层，块内的表达式在块的层数上继续累计。
  let options = ParseOptions {
    max_nesting_depth: 3,
    ..options(Language::JavaScript)
  };
  assert_outlines(
    &[("{{{}}}", "{ { {} } }"), ("{{ a }}", "{ { expr[a] } }")],
    options,
  );
  for (source, offset) in [("{{{{}}}}", 3), ("{{{ a }}}", 4), ("{{ (a) }}", 4)] {
    assert_error(
      source,
      options,
      offset,
      ParseErrorKind::NestingTooDeep { limit: 3 },
    );
  }

  // 默认上限下，深层嵌套的块报实现上限，不会耗尽线程栈。
  let depth = DEFAULT_MAX_NESTING_DEPTH as usize + 1;
  let source = format!("{}{}", "{".repeat(depth), "}".repeat(depth));
  for language in BOTH {
    assert_error(
      &source,
      self::options(language),
      depth - 1,
      ParseErrorKind::NestingTooDeep {
        limit: DEFAULT_MAX_NESTING_DEPTH,
      },
    );
  }
}

#[test]
fn unsupported_statement_variants_are_not_syntax_errors() {
  for syntax in [
    UnsupportedSyntax::LexicalDeclaration,
    UnsupportedSyntax::LabelledStatement,
    UnsupportedSyntax::UseStrictDirective,
  ] {
    assert!(!ParseErrorKind::Unsupported(syntax).is_syntax_error());
  }
}
