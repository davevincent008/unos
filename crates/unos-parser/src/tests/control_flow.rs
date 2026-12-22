//! 控制流语句：ES2026 §14.6 IfStatement、§14.7.2 DoWhileStatement、§14.7.3 WhileStatement、
//! §14.8 ContinueStatement、§14.9 BreakStatement、§14.14 ThrowStatement、§14.16
//! DebuggerStatement，以及 §14 中 Statement 与声明的分界。
//!
//! 共享语法两种模式共用同一组用例。TypeScript main（`6327ae16673fe527482c24c37814a5b55162395d`）
//! `tsc/internal/parser/parser.go` 的 `parseStatement`、`parseIfStatement`、`parseDoStatement`、
//! `parseWhileStatement`、`parseThrowStatement`、`parseDebuggerStatement` 解析同样的形式；
//! 两种模式不同的地方（子句位置的声明）单独列出并注明 tsc 的出处。
//! `break`、`continue` 位置的早期错误在 `early_errors.rs`，ASI 相关用例在 `asi.rs`。

use crate::ast::{Ast, NodeData, NodeId};
use crate::{Language, ParseErrorKind, ParseOptions, SourceType, TokenKind, parse_with_options};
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
    source_type: SourceType::Module,
    ..options(language)
  }
}

/// 语句树的紧凑写法。条件写源码原文，子句递归展开；简单语句写成 `种类[源码原文]`，
/// 原文就是语句的 Span。
fn outline(ast: &Ast<'_, '_>, id: NodeId) -> String {
  let list = |range| {
    ast
      .children(range)
      .iter()
      .map(|&child| outline(ast, child))
      .collect::<Vec<_>>()
      .join(" ")
  };
  let source = |id| ast.source_text(ast.span(id));
  let text = source(id);
  match ast.data(id) {
    NodeData::Program { statements } => list(statements),
    NodeData::IfStatement {
      test,
      consequent,
      alternate: None,
    } => format!("if({}) {}", source(test), outline(ast, consequent)),
    NodeData::IfStatement {
      test,
      consequent,
      alternate: Some(alternate),
    } => format!(
      "if({}) {} else {}",
      source(test),
      outline(ast, consequent),
      outline(ast, alternate)
    ),
    NodeData::WhileStatement { test, body } => {
      format!("while({}) {}", source(test), outline(ast, body))
    }
    NodeData::DoWhileStatement { body, test } => {
      format!("do {} while({})", outline(ast, body), source(test))
    }
    NodeData::ThrowStatement { .. } => format!("throw[{text}]"),
    NodeData::DebuggerStatement => format!("debugger[{text}]"),
    NodeData::BreakStatement { .. } => format!("break[{text}]"),
    NodeData::ContinueStatement { .. } => format!("continue[{text}]"),
    NodeData::ExpressionStatement { .. } => format!("expr[{text}]"),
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
      .unwrap_or_else(|error| panic!("{:?} {source:?}: {error}", options.language));
    assert_eq!(outline(&ast, ast.root()), expected, "{source:?}");
  }
}

fn assert_error(source: &str, options: ParseOptions, offset: usize, kind: &ParseErrorKind) {
  let arena = Bump::new();
  let Err(error) = parse_with_options(source, &arena, options) else {
    panic!("expected an error for {:?} {source:?}", options.language);
  };
  assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
  assert_eq!(
    (error.offset as usize, &error.kind),
    (offset, kind),
    "{:?} {source:?}",
    options.language
  );
}

/// 每个顶层语句覆盖的源码原文。
fn statement_texts<'src>(ast: &Ast<'src, '_>) -> Vec<&'src str> {
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    panic!("program expected");
  };
  ast
    .children(statements)
    .iter()
    .map(|&id| ast.source_text(ast.span(id)))
    .collect()
}

#[test]
fn parses_if_statements() {
  // ES2026 §14.6；Test262 `2e58f87d` language/statements/if/S12.5_A*.js、empty-statement.js。
  // https://github.com/tc39/test262/tree/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/statements/if
  for language in BOTH {
    assert_outlines(
      &[
        ("if (a) b;", "if(a) expr[b;]"),
        ("if (a) ;", "if(a) empty"),
        ("if (a) {} else {}", "if(a) {} else {}"),
        (
          "if (a, b) c(); else d = 1;",
          "if(a, b) expr[c();] else expr[d = 1;]",
        ),
        ("if (a)\nb\nelse\nc", "if(a) expr[b] else expr[c]"),
        (
          "if (a) var x = 1; else var y;",
          "if(a) var[var x = 1;] else var[var y;]",
        ),
        (
          "if (a) {} else if (b) {} else {}",
          "if(a) {} else if(b) {} else {}",
        ),
        ("if (a) { b; c; }", "if(a) { expr[b;] expr[c;] }"),
        (
          "function f() { if (a) return; else return b; }",
          "function{ if(a) return[return;] else return[return b;] }",
        ),
      ],
      options(language),
    );
  }
}

#[test]
fn else_belongs_to_the_nearest_if() {
  // ES2026 §14.6：`else` 与最近的、尚未配对的 `if` 配对（dangling else）。
  // Test262 `2e58f87d` language/statements/if/S12.5_A8.js 的反向：多余的 `else` 是语法错误。
  for language in BOTH {
    assert_outlines(
      &[
        (
          "if (a) if (b) c; else d;",
          "if(a) if(b) expr[c;] else expr[d;]",
        ),
        (
          "if (a) if (b) c; else d; else e;",
          "if(a) if(b) expr[c;] else expr[d;] else expr[e;]",
        ),
        (
          "if (a) { if (b) c; } else d;",
          "if(a) { if(b) expr[c;] } else expr[d;]",
        ),
      ],
      options(language),
    );
    let source = "if (a) b; else c; else d;";
    let arena = Bump::new();
    let error = parse_with_options(source, &arena, options(language)).unwrap_err();
    assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
    assert_eq!(error.offset as usize, source.rfind("else").unwrap());
  }
}

#[test]
fn parses_while_and_do_while_statements() {
  // ES2026 §14.7.2、§14.7.3；Test262 `2e58f87d` language/statements/while/S12.6.2_A*.js、
  // language/statements/do-while/S12.6.1_A*.js。
  for language in BOTH {
    assert_outlines(
      &[
        ("while (a) b();", "while(a) expr[b();]"),
        ("while (a) ;", "while(a) empty"),
        ("while (a < b) { b--; }", "while(a < b) { expr[b--;] }"),
        ("while (a) while (b) c;", "while(a) while(b) expr[c;]"),
        ("do a(); while (b);", "do expr[a();] while(b)"),
        ("do {} while (a)", "do {} while(a)"),
        ("do ; while (a)", "do empty while(a)"),
        (
          "do if (a) b; else c; while (d)",
          "do if(a) expr[b;] else expr[c;] while(d)",
        ),
        (
          "do do ; while (a) while (b)",
          "do do empty while(a) while(b)",
        ),
        ("while (a) do b; while (c)", "while(a) do expr[b;] while(c)"),
        (
          "if (a) while (b) c; else d;",
          "if(a) while(b) expr[c;] else expr[d;]",
        ),
      ],
      options(language),
    );
  }
}

#[test]
fn parses_throw_and_debugger_statements() {
  // ES2026 §14.14、§14.16 DebuggerStatement；Test262 `2e58f87d` language/statements/throw/S12.13_A2_T*.js。
  for language in BOTH {
    assert_outlines(
      &[
        ("throw a;", "throw[throw a;]"),
        ("throw a + b, c", "throw[throw a + b, c]"),
        ("throw (a)\nb", "throw[throw (a)] expr[b]"),
        (
          "if (a) throw b; else throw c;",
          "if(a) throw[throw b;] else throw[throw c;]",
        ),
        ("debugger;", "debugger[debugger;]"),
        ("debugger", "debugger[debugger]"),
        ("debugger\na", "debugger[debugger] expr[a]"),
        ("{ debugger }", "{ debugger[debugger] }"),
      ],
      options(language),
    );
  }
}

#[test]
fn parses_break_and_continue_in_loops() {
  // ES2026 §14.8、§14.9 的不带标签形式。`break`/`continue` 在循环体的任意嵌套语句中都在循环内。
  // Test262 `2e58f87d` language/statements/continue/no-label-continue.js。
  for language in BOTH {
    assert_outlines(
      &[
        ("while (a) break;", "while(a) break[break;]"),
        ("while (a) continue", "while(a) continue[continue]"),
        (
          "while (a) { if (b) break; continue; }",
          "while(a) { if(b) break[break;] continue[continue;] }",
        ),
        (
          "do { { break } } while (a)",
          "do { { break[break] } } while(a)",
        ),
        (
          "do if (a) continue; while (b)",
          "do if(a) continue[continue;] while(b)",
        ),
        (
          "while (a) while (b) break; ",
          "while(a) while(b) break[break;]",
        ),
        (
          "function f() { while (a) { return; } }",
          "function{ while(a) { return[return;] } }",
        ),
      ],
      options(language),
    );
  }
}

#[test]
fn statement_spans_cover_their_last_token() {
  // 没有显式分号时语句结束于最后一个 token，不包含插入的分号；do-while 结束于 `)`。
  for language in BOTH {
    for (source, expected) in [
      ("if (a) b; else c; x", vec!["if (a) b; else c;", "x"]),
      ("if (a) b\nx", vec!["if (a) b", "x"]),
      ("if (a) {} x", vec!["if (a) {}", "x"]),
      ("while (a) {}\nx", vec!["while (a) {}", "x"]),
      ("while (a) break\nx", vec!["while (a) break", "x"]),
      ("do x(); while (a)\ny", vec!["do x(); while (a)", "y"]),
      ("do x(); while (a); y", vec!["do x(); while (a);", "y"]),
      ("do ; while ((a)\n)\ny", vec!["do ; while ((a)\n)", "y"]),
      ("throw a\nb", vec!["throw a", "b"]),
      ("debugger\nb", vec!["debugger", "b"]),
    ] {
      let arena = Bump::new();
      let ast = parse_with_options(source, &arena, options(language)).unwrap();
      assert_eq!(statement_texts(&ast), expected, "{language:?} {source:?}");
    }
  }
}

#[test]
fn let_in_a_javascript_clause_is_an_expression() {
  // ES2026 §14.5：ExpressionStatement 只对 `let [` 有前瞻限制，非严格代码中 `let` 换行后的名称或
  // `{` 开始下一条语句。
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/statements/if/let-identifier-with-newline.js
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/statements/if/let-block-with-newline.js
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/statements/while/let-identifier-with-newline.js
  assert_outlines(
    &[
      (
        "if (false) let // ASI\nx = 1;",
        "if(false) expr[let] expr[x = 1;]",
      ),
      ("if (false) let // ASI\n{}", "if(false) expr[let] {}"),
      (
        "while (false) let\nx = 1;",
        "while(false) expr[let] expr[x = 1;]",
      ),
      ("if (a) let;", "if(a) expr[let;]"),
      // `async` 之后换行不是 async 函数（ES2026 §15.8 的 [no LineTerminator here]），下一行是
      // 顶层的函数声明。
      (
        "if (a) async\nfunction f() {}",
        "if(a) expr[async] function{  }",
      ),
    ],
    options(Language::JavaScript),
  );
}

#[test]
fn statement_alternatives() {
  // ES2026 §14 Statement 的每个分支都能作 `if` 的子句，该位置只接受 Statement：§14.2 BlockStatement、
  // VariableStatement、EmptyStatement、ExpressionStatement、IfStatement，§14 BreakableStatement
  // （§14.7 IterationStatement 的五种循环与 SwitchStatement），ContinueStatement、BreakStatement、
  // ReturnStatement、WithStatement、LabelledStatement、ThrowStatement、TryStatement 与
  // §14.16 DebuggerStatement。外层的函数、标签和循环让跳转语句都有目标。`with` 只在非严格代码中合法。
  type Check = fn(NodeData) -> bool;
  let cases: &[(&str, Check)] = &[
    ("{}", |d| matches!(d, NodeData::BlockStatement { .. })),
    ("var b;", |d| {
      matches!(d, NodeData::VariableDeclaration { .. })
    }),
    (";", |d| matches!(d, NodeData::EmptyStatement)),
    ("b;", |d| matches!(d, NodeData::ExpressionStatement { .. })),
    ("if (b) ;", |d| matches!(d, NodeData::IfStatement { .. })),
    ("do ; while (b);", |d| {
      matches!(d, NodeData::DoWhileStatement { .. })
    }),
    ("while (b) ;", |d| {
      matches!(d, NodeData::WhileStatement { .. })
    }),
    ("for (;;) ;", |d| matches!(d, NodeData::ForStatement { .. })),
    ("for (b in c) ;", |d| {
      matches!(d, NodeData::ForInStatement { .. })
    }),
    ("for (b of c) ;", |d| {
      matches!(d, NodeData::ForOfStatement { .. })
    }),
    ("switch (b) {}", |d| {
      matches!(d, NodeData::SwitchStatement { .. })
    }),
    ("continue x;", |d| {
      matches!(d, NodeData::ContinueStatement { .. })
    }),
    ("break;", |d| matches!(d, NodeData::BreakStatement { .. })),
    ("return;", |d| matches!(d, NodeData::ReturnStatement { .. })),
    ("with (b) ;", |d| {
      matches!(d, NodeData::WithStatement { .. })
    }),
    ("y: ;", |d| matches!(d, NodeData::LabeledStatement { .. })),
    ("throw b;", |d| matches!(d, NodeData::ThrowStatement { .. })),
    ("try {} finally {}", |d| {
      matches!(d, NodeData::TryStatement { .. })
    }),
    ("debugger;", |d| matches!(d, NodeData::DebuggerStatement)),
  ];
  for &(statement, check) in cases {
    let source = format!("function f() {{ x: while (a) if (a) {statement} }}");
    let arena = Bump::new();
    let ast = parse_with_options(&source, &arena, options(Language::JavaScript))
      .unwrap_or_else(|error| panic!("{source:?}: {error}"));
    let NodeData::Program { statements } = ast.data(ast.root()) else {
      unreachable!()
    };
    let NodeData::FunctionDeclaration { body, .. } = ast.data(ast.children(statements)[0]) else {
      panic!("{source:?}: function expected");
    };
    let NodeData::LabeledStatement { body: loop_, .. } = ast.data(ast.children(body)[0]) else {
      panic!("{source:?}: label expected");
    };
    let NodeData::WhileStatement { body: if_, .. } = ast.data(loop_) else {
      panic!("{source:?}: while expected");
    };
    let NodeData::IfStatement { consequent, .. } = ast.data(if_) else {
      panic!("{source:?}: if expected");
    };
    assert!(
      check(ast.data(consequent)),
      "{source:?}: {:?}",
      ast.data(consequent)
    );
    assert_eq!(
      ast.source_text(ast.span(consequent)),
      statement,
      "{source:?}"
    );
  }

  // §14.2 StatementList 由 §14.2 StatementListItem 组成，后者是 Statement 或 §14 Declaration：
  // §14 HoistableDeclaration、ClassDeclaration 与 LexicalDeclaration。
  for language in BOTH {
    let source = "{ a; function f() {} function* g() {} async function h() {} class C {} let b; const c = 1; }";
    let arena = Bump::new();
    let ast = parse_with_options(source, &arena, options(language))
      .unwrap_or_else(|error| panic!("{language:?}: {error}"));
    let NodeData::Program { statements } = ast.data(ast.root()) else {
      unreachable!()
    };
    let NodeData::BlockStatement { body } = ast.data(ast.children(statements)[0]) else {
      panic!("{language:?}: block expected");
    };
    let items: Vec<_> = ast
      .children(body)
      .iter()
      .map(|&item| ast.source_text(ast.span(item)))
      .collect();
    assert_eq!(
      items,
      [
        "a;",
        "function f() {}",
        "function* g() {}",
        "async function h() {}",
        "class C {}",
        "let b;",
        "const c = 1;"
      ],
      "{language:?}"
    );
  }
}

#[test]
fn declarations_are_not_statements() {
  // ES2026 §14：Statement 不含声明，ExpressionStatement 的前瞻限制（§14.5）排除 `function`、
  // `async [no LineTerminator here] function`、`class`、`let [`；`const` 是保留字。
  // Test262 `2e58f87d` language/statements/{if,while,do-while}/decl-*.js、if-cls-*.js、
  // if-const-*.js、if-gen-*.js、if-async-fun-*.js、let-array-with-newline.js。
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/statements/while/decl-async-fun.js
  //
  // TypeScript 中 `parseStatement` 照常解析这些声明，诊断来自 checker（语法类）：
  // `checkClassDeclaration` 与 `checkGrammarForDisallowedBlockScopedVariableStatement` 对
  // `class`、`const`、`let` 报 TS1156，所以两种模式都拒绝下面这组输入。
  let kind = ParseErrorKind::DeclarationInStatementPosition;
  for language in BOTH {
    for (source, needle) in [
      ("if (a) const x = 1;", "const"),
      ("if (a) b; else const x = 1;", "const"),
      ("while (a) class C {}", "class"),
      ("if (a) class C {}", "class"),
      ("do class C {} while (a)", "class"),
      ("if (a) let [b] = c;", "let"),
      ("while (a) let\n[b] = c;", "let"),
      ("do let [a] = b; while (c)", "let"),
    ] {
      for options in [options(language), module(language)] {
        assert_error(source, options, source.find(needle).unwrap(), &kind);
      }
    }
  }

  // JavaScript：函数声明只在非严格代码的 `if` 子句中由 Annex B.3.3 放宽（见下面的用例），
  // 循环体、严格代码、generator 和 async 函数都不行。
  let script = options(Language::JavaScript);
  for source in [
    "while (a) function f() {}",
    "do function f() {} while (a)",
    "if (a) function* g() {}",
    "if (a) ; else function* g() {}",
    "while (false) async function f() {}",
    "if (a) async function f() {}",
  ] {
    let offset = source.find("function").map_or(0, |at| {
      // `async function` 指向 `async`
      source[..at].rfind("async").unwrap_or(at)
    });
    assert_error(source, script, offset, &kind);
  }
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/statements/if/if-fun-no-else-strict.js
  for source in ["if (a) function f() {}", "if (a) ; else function f() {}"] {
    let offset = source.find("function").unwrap();
    assert_error(source, module(Language::JavaScript), offset, &kind);
  }
}

#[test]
fn annex_b_function_declarations_in_if_clauses() {
  // ES2026 Annex B.3.3 FunctionDeclarations in IfStatement Statement Clauses（§B.3.3 IfStatement）：非严格代码中
  // `if` 的子句可以是普通函数声明（不含 generator 和 async），如同它是一个块语句中唯一的
  // 语句项。名称因此是这个块的词法名，不与外层任何声明冲突；AST 中子句直接是函数声明。
  // 严格代码、循环体、generator 与 async 的拒绝见上面的用例。
  // https://github.com/tc39/test262/tree/2e58f87d8350ad51224617a041c6e041d52f8444/test/annexB/language/function-code
  // https://github.com/tc39/test262/tree/2e58f87d8350ad51224617a041c6e041d52f8444/test/annexB/language/global-code
  let script = options(Language::JavaScript);
  assert_outlines(
    &[
      ("if (a) function f() {}", "if(a) function{  }"),
      (
        "if (a) function f() { return; } else b;",
        "if(a) function{ return[return;] } else expr[b;]",
      ),
      (
        "if (a) ; else function f() {}",
        "if(a) empty else function{  }",
      ),
      (
        "if (a) function f() {} else function f() {}",
        "if(a) function{  } else function{  }",
      ),
      (
        "while (a) if (b) function f() {}",
        "while(a) if(b) function{  }",
      ),
      // 与外层的 `let`、`var`、函数声明同名都不冲突。
      (
        "let f; if (a) function f() {}",
        "var[let f;] if(a) function{  }",
      ),
      (
        "if (a) function f() {} let f;",
        "if(a) function{  } var[let f;]",
      ),
      (
        "{ let f; if (a) function f() {} }",
        "{ var[let f;] if(a) function{  } }",
      ),
      (
        "function g(f) { if (a) function f() {} }",
        "function{ if(a) function{  } }",
      ),
    ],
    script,
  );
  // 子句中的函数本身照常检查：函数体内的重复声明、严格模式函数体中的名称。
  let source = "if (a) function f() { let x; var x; }";
  assert_error(
    source,
    script,
    source.rfind('x').unwrap(),
    &ParseErrorKind::Redeclaration,
  );
}

#[test]
fn function_declarations_in_typescript_clauses() {
  // TypeScript main（`b7dbe4cb744bcc727f304952257b598c750c3970`）`parser.go` 的 `parseStatement` 在
  // 任何语句位置都解析函数声明与 async 函数声明；binder 的
  // `getStrictModeBlockScopeFunctionDeclarationMessage` 没有调用方，没有语法诊断。JavaScript 的
  // 拒绝见 `declarations_are_not_statements`。
  let cases = [
    ("if (a) function f() {}", "if(a) function{  }"),
    (
      "if (a) function f() {} else async function g() {}",
      "if(a) function{  } else function{  }",
    ),
    ("while (a) function f() {}", "while(a) function{  }"),
    ("do function f() {} while (a)", "do function{  } while(a)"),
    ("if (a) function* g() {}", "if(a) function{  }"),
    ("if (a) async function f() {}", "if(a) function{  }"),
    ("while (a) async function* f() {}", "while(a) function{  }"),
    // 换行之后的 `function` 是新语句，子句是表达式语句 `async`。
    (
      "if (a) async\nfunction f() {}",
      "if(a) expr[async] function{  }",
    ),
  ];
  assert_outlines(&cases, options(Language::TypeScript));
  assert_outlines(&cases, module(Language::TypeScript));
  // 循环上下文不进入函数体。
  assert_error(
    "while (a) function f() { break; }",
    options(Language::TypeScript),
    25,
    &ParseErrorKind::BreakOutsideIteration,
  );
}

#[test]
fn let_declarations_in_typescript_clauses() {
  // TypeScript main `parser.go` 的 `parseStatement` 按 `isLetDeclaration` 解析 `let` 声明，换行
  // 不影响判断；checker 的 `checkGrammarForDisallowedBlockScopedVariableStatement` 报 TS1156。
  // JavaScript 非严格代码中同样的输入是表达式语句或 ASI 失败的语法错误，见上面的用例。
  let typescript = options(Language::TypeScript);
  for source in [
    "if (a) let x = 1;",
    "while (a) let\nx;",
    "if (a) let {b} = c;",
  ] {
    assert_error(
      source,
      typescript,
      source.find("let").unwrap(),
      &ParseErrorKind::DeclarationInStatementPosition,
    );
  }
  // JavaScript 严格代码中 `let` 是保留字，不是声明。
  assert_error(
    "if (a) let\nx",
    module(Language::JavaScript),
    7,
    &ParseErrorKind::ReservedWordAsIdentifier,
  );
}

#[test]
fn rejects_malformed_control_flow() {
  use TokenKind::{LParen, RParen, While};
  for language in BOTH {
    let options = options(language);
    for (source, offset, kind) in [
      (
        "if a) b;",
        3,
        ParseErrorKind::UnexpectedToken {
          expected: LParen,
          found: TokenKind::Ident,
        },
      ),
      (
        "if (a b;",
        6,
        ParseErrorKind::UnexpectedToken {
          expected: RParen,
          found: TokenKind::Ident,
        },
      ),
      (
        "do a; (b);",
        6,
        ParseErrorKind::UnexpectedToken {
          expected: While,
          found: LParen,
        },
      ),
      ("if () b;", 4, ParseErrorKind::ExpectedExpression),
      ("while (a)", 9, ParseErrorKind::ExpectedExpression),
      // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/asi/S7.9_A9_T6.js
      ("do\nwhile (false)", 16, ParseErrorKind::ExpectedExpression),
    ] {
      assert_error(source, options, offset, &kind);
    }
  }
}

#[test]
fn nested_statements_count_toward_the_nesting_limit() {
  // `if`、`while`、`do` 与块语句一样各加一层，条件和子句中的表达式在这一层上继续累计。
  for language in BOTH {
    let limited = ParseOptions {
      max_nesting_depth: 3,
      ..options(language)
    };
    for source in [
      "if (a) if (b) c;",
      "while (a) do b; while (c)",
      "if (a) {} else if (b) c;",
    ] {
      let arena = Bump::new();
      parse_with_options(source, &arena, limited)
        .unwrap_or_else(|error| panic!("{source:?}: {error}"));
    }
    for (source, needle) in [
      ("if (a) if (b) if (c) d;", "c)"),
      ("while (a) while (b) while (c) d;", "c)"),
      ("do do do a; while (b) while (c) while (d)", "a;"),
      ("if (a) {} else if (b) {} else if (c) d;", "c)"),
    ] {
      let arena = Bump::new();
      let error = parse_with_options(source, &arena, limited).unwrap_err();
      assert_eq!(
        (error.offset as usize, error.kind),
        (
          source.find(needle).unwrap(),
          ParseErrorKind::NestingTooDeep { limit: 3 }
        ),
        "{source:?}"
      );
    }

    // 远超默认上限的嵌套报告实现上限，不耗尽线程栈。
    for source in [
      format!("{}a;", "if (a) ".repeat(100_000)),
      format!("{}a;", "while (a) ".repeat(100_000)),
      format!("{}a;", "do ".repeat(100_000)),
      format!("{}a;", "if (a) ; else ".repeat(100_000)),
    ] {
      let arena = Bump::new();
      let error = parse_with_options(&source, &arena, options(language)).unwrap_err();
      assert!(
        matches!(error.kind, ParseErrorKind::NestingTooDeep { .. }),
        "{error}"
      );
    }
  }
}
