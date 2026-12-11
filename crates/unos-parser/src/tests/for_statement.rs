//! `for` 语句：ES2026 §14.7.4 ForStatement、§14.7.5 ForInOfStatement 与它们的早期错误
//! （§14.7.4.1、§14.7.5.1）。
//!
//! TypeScript main（`6327ae16673fe527482c24c37814a5b55162395d`）`tsc/internal/parser/parser.go` 的
//! `parseForOrForInOrForOfStatement` 同样先解析一项 `[~In]` 的声明或表达式，再按 `of`、`in`、`;`
//! 分派；语法类诊断来自 `tsc/internal/checker/grammarchecks.go` 的
//! `checkGrammarForInOrForOfStatement`（TS1091、TS1188、TS1189、TS1190、TS1106）与
//! `checkGrammarVariableDeclaration`（TS1155）。左侧不是引用时的 TS2406 是 checker 的普通诊断，
//! binder 的 `bindForInOrForOfStatement` 也不对左侧做严格模式检查，所以 TS 模式接受
//! `for (a + b in c)`、`for (eval in c)`。
//! Test262 用例见
//! https://github.com/tc39/test262/tree/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/statements/for
//! 与同目录下的 `for-in`、`for-of`。

use crate::ast::{Ast, NodeData, NodeId, Span};
use crate::{Language, ParseErrorKind, ParseOptions, SourceType, TokenKind, parse_with_options};
use bumpalo::Bump;

fn script() -> ParseOptions {
  ParseOptions {
    language: Language::JavaScript,
    ..ParseOptions::default()
  }
}

fn module() -> ParseOptions {
  ParseOptions {
    source_type: SourceType::Module,
    ..script()
  }
}

fn typescript() -> ParseOptions {
  ParseOptions {
    language: Language::TypeScript,
    ..ParseOptions::default()
  }
}

/// 语句树的紧凑写法：`for(初始化;条件;更新) 体`、`for(左 in 右) 体`、`for(左 of 右) 体`，
/// 省略的部分写 `_`，各部分写源码原文；其余语句写种类和原文。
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
  let part = |id: Option<NodeId>| id.map_or("_", source);
  let text = source(id);
  match ast.data(id) {
    NodeData::Program { statements } => list(statements),
    NodeData::FunctionDeclaration { body, .. } => format!("function{{ {} }}", list(body)),
    NodeData::ForStatement {
      init,
      test,
      update,
      body,
    } => format!(
      "for({};{};{}) {}",
      part(init),
      part(test),
      part(update),
      outline(ast, body)
    ),
    NodeData::ForInStatement { left, right, body } => {
      format!(
        "for({} in {}) {}",
        source(left),
        source(right),
        outline(ast, body)
      )
    }
    NodeData::ForOfStatement {
      left,
      right,
      body,
      is_await,
    } => {
      format!(
        "for{}({} of {}) {}",
        if is_await { " await" } else { "" },
        source(left),
        source(right),
        outline(ast, body)
      )
    }
    NodeData::BlockStatement { body } if body.len == 0 => "{}".to_owned(),
    NodeData::BlockStatement { body } => format!("{{ {} }}", list(body)),
    NodeData::LabeledStatement { body, .. } => format!("label {}", outline(ast, body)),
    NodeData::BreakStatement { .. } => format!("break[{text}]"),
    NodeData::ContinueStatement { .. } => format!("continue[{text}]"),
    NodeData::ReturnStatement { .. } => format!("return[{text}]"),
    NodeData::ExpressionStatement { .. } => format!("expr[{text}]"),
    NodeData::VariableDeclaration { .. } => format!("decl[{text}]"),
    NodeData::EmptyStatement => "empty".to_owned(),
    other => panic!("unexpected statement {other:?}"),
  }
}

fn assert_outline(source: &str, options: ParseOptions, expected: &str) {
  let arena = Bump::new();
  let ast = parse_with_options(source, &arena, options)
    .unwrap_or_else(|error| panic!("{options:?} {source:?}: {error}"));
  assert_eq!(
    outline(&ast, ast.root()),
    expected,
    "{options:?} {source:?}"
  );
}

fn assert_error(source: &str, options: ParseOptions, offset: usize, kind: ParseErrorKind) {
  let arena = Bump::new();
  let error = parse_with_options(source, &arena, options)
    .expect_err(&format!("{options:?} {source:?} should be rejected"));
  assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
  assert_eq!(
    (error.offset, error.kind),
    (offset, kind),
    "{options:?} {source:?}"
  );
}

/// `source` 中第一次出现 `needle` 的字节偏移。
fn at(source: &str, needle: &str) -> usize {
  source
    .find(needle)
    .unwrap_or_else(|| panic!("{needle:?} not in {source:?}"))
}

#[test]
fn parses_for_statements() {
  // ES2026 §14.7.4：三项都可省略；初始化可以是 `var`、`let`、`const` 声明或表达式。头部的 `;`
  // 不做自动插入，换行不影响解析。
  for options in [script(), module(), typescript()] {
    for (source, expected) in [
      ("for (;;) ;", "for(_;_;_) empty"),
      (
        "for (i = 0; i < n; i++) x;",
        "for(i = 0;i < n;i++) expr[x;]",
      ),
      ("for (var i = 0, j; i;) {}", "for(var i = 0, j;i;_) {}"),
      (
        "for (let i = 0;;) break;",
        "for(let i = 0;_;_) break[break;]",
      ),
      (
        "for (const a = 1, b = 2; a; b) {}",
        "for(const a = 1, b = 2;a;b) {}",
      ),
      ("for (; a; ) ;", "for(_;a;_) empty"),
      ("for (;; a, b) ;", "for(_;_;a, b) empty"),
      ("for (a, b;;) ;", "for(a, b;_;_) empty"),
      ("for (\n;\n;\n)\n;", "for(_;_;_) empty"),
      ("for (let\ni;;) ;", "for(let\ni;_;_) empty"),
      ("for (;;) for (;;) {}", "for(_;_;_) for(_;_;_) {}"),
      (
        "function f() { for (;;) return; }",
        "function{ for(_;_;_) return[return;] }",
      ),
    ] {
      assert_outline(source, options, expected);
    }
  }
}

#[test]
fn parses_for_in_and_for_of_statements() {
  // ES2026 §14.7.5：左侧是 `var ForBinding`、ForDeclaration 或 LeftHandSideExpression；for-in 的
  // 右侧是 Expression，for-of 的右侧是 AssignmentExpression，都是 `[+In]`。
  for options in [script(), module(), typescript()] {
    for (source, expected) in [
      ("for (x in o) ;", "for(x in o) empty"),
      ("for (a.b in o) ;", "for(a.b in o) empty"),
      ("for (a[0] in o) ;", "for(a[0] in o) empty"),
      ("for ((a) in o) ;", "for((a) in o) empty"),
      ("for (x in a, b) ;", "for(x in a, b) empty"),
      ("for (var x in o) {}", "for(var x in o) {}"),
      ("for (let x in o) {}", "for(let x in o) {}"),
      ("for (const x in o) {}", "for(const x in o) {}"),
      ("for (x of xs) ;", "for(x of xs) empty"),
      ("for (a.b of xs) ;", "for(a.b of xs) empty"),
      ("for (var x of xs) {}", "for(var x of xs) {}"),
      ("for (let x of xs) {}", "for(let x of xs) {}"),
      ("for (const x of xs) {}", "for(const x of xs) {}"),
      ("for (x of y in z) ;", "for(x of y in z) empty"),
      // `of` 只是上下文关键字，可以作绑定名和右侧的名称。
      ("for (let of of of) ;", "for(let of of of) empty"),
      ("for (var of in of) ;", "for(var of in of) empty"),
      // 括号中的 `async` 不受 for-of 的前瞻限制；for-in 没有这条限制。
      ("for ((async) of xs) ;", "for((async) of xs) empty"),
      ("for (async in o) ;", "for(async in o) empty"),
      ("for (async.x of xs) ;", "for(async.x of xs) empty"),
      (
        "for (x in o) for (y of x) ;",
        "for(x in o) for(y of x) empty",
      ),
    ] {
      assert_outline(source, options, expected);
    }
  }
}

#[test]
fn in_operator_is_allowed_inside_nested_for_head_expressions() {
  // `[~In]` 只作用于头部第一项的顶层：括号、实参、计算成员和条件表达式的 `?` 分支是 `[+In]`
  // （ES2026 §13.2.9、§13.3、§13.14）。第二、三项与右侧本身就是 `[+In]`。
  for options in [script(), typescript()] {
    for (source, expected) in [
      ("for ((a in b);;) ;", "for((a in b);_;_) empty"),
      (
        "for (var i = (a in b);;) ;",
        "for(var i = (a in b);_;_) empty",
      ),
      ("for (f(a in b);;) ;", "for(f(a in b);_;_) empty"),
      ("for (a[b in c];;) ;", "for(a[b in c];_;_) empty"),
      ("for (a ? b in c : d;;) ;", "for(a ? b in c : d;_;_) empty"),
      ("for (; a in b; c in d) ;", "for(_;a in b;c in d) empty"),
      ("for (a[b in c] in d) ;", "for(a[b in c] in d) empty"),
      ("for (f(a in b).c of d) ;", "for(f(a in b).c of d) empty"),
    ] {
      assert_outline(source, options, expected);
    }
  }
  // 条件表达式的 `:` 分支沿用外层的 `[~In]`：`a ? b : c in d` 中的 `in` 开始 for-in，左侧是
  // 条件表达式，不是赋值目标。
  let source = "for (a ? b : c in d) ;";
  assert_error(source, script(), 5, ParseErrorKind::InvalidAssignmentTarget);
}

#[test]
fn sloppy_let_and_web_compat_calls_on_the_left() {
  // 非严格代码中 `let` 是标识符：for-in 的左侧只排除 `let [`，普通 `for` 也是。
  // ES2026 §14.7.5.1：左侧的 AssignmentTargetType 只要不是 invalid 即可，非严格代码中调用是
  // web-compat（§8.6.4 与 Annex B.3.9）。
  // https://github.com/tc39/test262/tree/2e58f87d8350ad51224617a041c6e041d52f8444/test/annexB/language/statements/for-in
  for (source, expected) in [
    ("for (let in o) ;", "for(let in o) empty"),
    ("for (let.x in o) ;", "for(let.x in o) empty"),
    ("for (let;;) ;", "for(let;_;_) empty"),
    ("for (let = 1;;) ;", "for(let = 1;_;_) empty"),
    ("for ((let) of xs) ;", "for((let) of xs) empty"),
    ("for (f() in o) ;", "for(f() in o) empty"),
    ("for (f() of xs) ;", "for(f() of xs) empty"),
  ] {
    assert_outline(source, script(), expected);
  }
}

#[test]
fn typescript_accepts_any_expression_on_the_left() {
  // tsc 只在 checker 中报 TS2406（不是语法诊断），binder 不检查左侧的 `eval`、`arguments`。
  for (source, expected) in [
    ("for (a + b in c) ;", "for(a + b in c) empty"),
    ("for (1 of c) ;", "for(1 of c) empty"),
    ("for (eval in c) ;", "for(eval in c) empty"),
    ("for (f() of c) ;", "for(f() of c) empty"),
    // `using of` 不开始 using 声明（`...DisallowOf`），`using` 是左侧的标识符。
    ("for (using of c) ;", "for(using of c) empty"),
  ] {
    assert_outline(source, typescript(), expected);
  }
}

#[test]
fn for_statement_spans() {
  let arena = Bump::new();
  let source = " for (var a = 1; ;) ; ";
  let ast = parse_with_options(source, &arena, script()).unwrap();
  let statement = ast.children(match ast.data(ast.root()) {
    NodeData::Program { statements } => statements,
    other => panic!("{other:?}"),
  })[0];
  assert_eq!(ast.span(statement), Span { start: 1, end: 21 });
  let NodeData::ForStatement {
    init: Some(init),
    test: None,
    update: None,
    ..
  } = ast.data(statement)
  else {
    panic!("{:?}", ast.data(statement));
  };
  // 头部的声明不含 `;`。
  assert_eq!(ast.source_text(ast.span(init)), "var a = 1");

  let source = "for (let x of xs) {}";
  let ast = parse_with_options(source, &arena, script()).unwrap();
  let statement = ast.children(match ast.data(ast.root()) {
    NodeData::Program { statements } => statements,
    other => panic!("{other:?}"),
  })[0];
  assert_eq!(ast.span(statement), Span::new(0, source.len()));
  let NodeData::ForOfStatement { left, .. } = ast.data(statement) else {
    panic!("{:?}", ast.data(statement));
  };
  assert_eq!(ast.source_text(ast.span(left)), "let x");
}

#[test]
fn for_bodies_are_loops() {
  // 体是循环体：不带标签的 `continue` 合法；标记 `for` 的标签可作 `continue` 的目标
  // （§14.7.1.2 LoopEvaluation）。体之外不再是循环。
  for options in [script(), typescript()] {
    for (source, expected) in [
      ("for (;;) continue;", "for(_;_;_) continue[continue;]"),
      (
        "a: for (x in o) continue a;",
        "label for(x in o) continue[continue a;]",
      ),
      (
        "a: b: for (x of xs) { continue a; }",
        "label label for(x of xs) { continue[continue a;] }",
      ),
    ] {
      assert_outline(source, options, expected);
    }
    assert_error(
      "for (;;) {} continue;",
      options,
      12,
      ParseErrorKind::ContinueOutsideIteration,
    );
    // 体是 Statement：声明报错（§14.7.4、§14.7.5 的 Statement 位置；tsc 的 TS1156）。
    assert_error(
      "for (;;) const a = 1;",
      options,
      9,
      ParseErrorKind::DeclarationInStatementPosition,
    );
  }
  // 体中的带标签函数满足 IsLabelledFunction（§14.7.4.1、§14.7.5.1 EE#1）。
  assert_error(
    "for (x of xs) a: function f() {}",
    script(),
    at("for (x of xs) a: function f() {}", "function"),
    ParseErrorKind::DeclarationInStatementPosition,
  );
}

#[test]
fn rejects_malformed_heads() {
  // 头部的两个 `;` 不能自动插入（ES2026 §12.10.1；tsc 的 TS1005）。
  for options in [script(), typescript()] {
    for (source, needle, expected) in [
      ("for (a) ;", ")", TokenKind::Semi),
      ("for (a; b) ;", ")", TokenKind::Semi),
      ("for (a\n b;;) ;", "b;", TokenKind::Semi),
      ("for (var a b;;) ;", "b;", TokenKind::Semi),
      ("for (x of a, b) ;", ",", TokenKind::RParen),
    ] {
      let found = match &source[at(source, needle)..][..1] {
        ")" => TokenKind::RParen,
        "," => TokenKind::Comma,
        _ => TokenKind::Ident,
      };
      assert_error(
        source,
        options,
        at(source, needle),
        ParseErrorKind::UnexpectedToken { expected, found },
      );
    }
    // 声明列表不能为空（tsc 的 TS1123）。
    assert_error(
      "for (var;;) ;",
      options,
      8,
      ParseErrorKind::UnexpectedToken {
        expected: TokenKind::Ident,
        found: TokenKind::Semi,
      },
    );
  }
}

#[test]
fn for_in_and_for_of_declarations_bind_one_name_without_initializer() {
  // ES2026 §14.7.5：`var ForBinding` 与 ForDeclaration 只有一个绑定且没有初始化。tsc 报 TS1091、
  // TS1188（位置是第二个声明符）和 TS1189、TS1190（位置是绑定名）。
  for options in [script(), module(), typescript()] {
    for source in [
      "for (var a, b in c) ;",
      "for (let a, b of c) ;",
      "for (const a = 1, b in c) ;",
    ] {
      assert_error(
        source,
        options,
        at(source, "b "),
        ParseErrorKind::ForInOfMultipleDeclarations,
      );
    }
    for source in [
      "for (var a = 1 of c) ;",
      "for (let a = 1 in c) ;",
      "for (const a = 1 of c) ;",
    ] {
      assert_error(
        source,
        options,
        at(source, "a "),
        ParseErrorKind::ForInOfInitializer,
      );
    }
  }
  // Annex B.3.5 只放宽非严格代码中的 `var`；严格代码和 TypeScript 报错（tsc 的 TS1189）。
  for options in [module(), typescript()] {
    assert_error(
      "for (var a = 1 in c) ;",
      options,
      9,
      ParseErrorKind::ForInOfInitializer,
    );
  }
  let source = "'use strict'; for (var a = 1 in c) ;";
  assert_error(
    source,
    script(),
    at(source, "a ="),
    ParseErrorKind::ForInOfInitializer,
  );
}

#[test]
fn annex_b_initializers_in_for_in_heads() {
  // ES2026 Annex B.3.5 Initializers in ForIn Statement Heads：非严格代码中
  // `for (var BindingIdentifier Initializer[~In] in Expression) Statement` 合法；
  // 初始值按 `[~In]` 解析，所以第一个 `in` 结束初始值。绑定模式总是被拒绝。
  // https://github.com/tc39/test262/tree/2e58f87d8350ad51224617a041c6e041d52f8444/test/annexB/language/statements/for-in
  for (source, expected) in [
    ("for (var a = 0 in o) ;", "for(var a = 0 in o) empty"),
    (
      "for (var a = b ? c : d in e) ;",
      "for(var a = b ? c : d in e) empty",
    ),
    (
      "function f() { for (var a = (b in c) in d) ; }",
      "function{ for(var a = (b in c) in d) empty }",
    ),
    (
      "for (var a = 0 in o) { var a; }",
      "for(var a = 0 in o) { decl[var a;] }",
    ),
  ] {
    assert_outline(source, script(), expected);
  }
  let arena = Bump::new();
  let ast = parse_with_options("for (var a = 0 in o) ;", &arena, script()).unwrap();
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    unreachable!()
  };
  let NodeData::ForInStatement { left, .. } = ast.data(ast.children(statements)[0]) else {
    panic!("expected for-in");
  };
  let NodeData::VariableDeclaration { declarations, .. } = ast.data(left) else {
    panic!("expected declaration");
  };
  assert!(matches!(
    ast.data(ast.children(declarations)[0]),
    NodeData::VariableDeclarator {
      initializer: Some(_),
      ..
    }
  ));
  // 只放宽 BindingIdentifier 与 for-in：模式、for-of 和 `let`、`const` 仍报错。
  for source in [
    "for (var [a] = 0 in o) ;",
    "for (var {a} = 0 in o) ;",
    "for (var a = 0 of o) ;",
    "for (let a = 0 in o) ;",
  ] {
    let arena = Bump::new();
    let error = parse_with_options(source, &arena, script()).unwrap_err();
    assert_eq!(
      (error.offset, error.kind),
      (9, ParseErrorKind::ForInOfInitializer),
      "{source:?}"
    );
  }
}

#[test]
fn for_heads_check_const_initializers_and_let_names() {
  // 普通 `for` 的 LexicalDeclaration 与语句位置的规则相同（§14.3.1.1；tsc 的 TS1155、TS2480）。
  for options in [script(), typescript()] {
    assert_error(
      "for (const a;;) ;",
      options,
      11,
      ParseErrorKind::MissingConstInitializer,
    );
    assert_error(
      "for (const a = 1, b;;) ;",
      options,
      18,
      ParseErrorKind::MissingConstInitializer,
    );
  }
  // §14.7.5.1 EE#4：ForDeclaration 的绑定名不能是 `let`。
  for source in ["for (let let in o) ;", "for (const let of xs) ;"] {
    assert_error(
      source,
      script(),
      source.rfind("let").unwrap(),
      ParseErrorKind::LetInLexicalBinding,
    );
  }
}

#[test]
fn for_of_left_cannot_start_with_let_or_be_async() {
  // ES2026 §14.7.5 for-of 的 `[lookahead ∉ { let, async of }]`；tsc 对 `async` 报 TS1106。
  // `let[` 开始 `let` 声明，按解构绑定报尚未支持；这里只有 `let.x`、`let()`。
  for source in ["for (let.x of xs) ;", "for (let().x of xs) ;"] {
    assert_error(source, script(), 5, ParseErrorKind::ForOfLeftStartsWithLet);
  }
  for options in [script(), module(), typescript()] {
    assert_error(
      "for (async of xs) ;",
      options,
      5,
      ParseErrorKind::ForOfLeftIsAsync,
    );
    // `async` 与 `of` 之间换行时不是 async 箭头函数，仍是 `async of`。
    assert_error(
      "for (async\nof => x;;) ;",
      options,
      5,
      ParseErrorKind::ForOfLeftIsAsync,
    );
  }
}

#[test]
fn rejects_invalid_assignment_targets_on_the_left() {
  // ES2026 §14.7.5.1 EE#3：左侧不是 Object/ArrayLiteral 时，AssignmentTargetType 不能是 invalid。
  for (source, options, offset, kind) in [
    (
      "for (a + b in c) ;",
      script(),
      5,
      ParseErrorKind::InvalidAssignmentTarget,
    ),
    (
      "for (a = b in c) ;",
      script(),
      5,
      ParseErrorKind::InvalidAssignmentTarget,
    ),
    (
      "for ((a = b) of c) ;",
      script(),
      5,
      ParseErrorKind::InvalidAssignmentTarget,
    ),
    (
      "for (1 of c) ;",
      script(),
      5,
      ParseErrorKind::InvalidAssignmentTarget,
    ),
    // 严格代码中调用是 invalid，`eval`、`arguments` 也是（§8.6.4）。
    (
      "for (f() in c) ;",
      module(),
      5,
      ParseErrorKind::InvalidAssignmentTarget,
    ),
    (
      "for (eval in c) ;",
      module(),
      5,
      ParseErrorKind::RestrictedAssignmentIdentifier {
        name: "eval".to_owned(),
      },
    ),
    (
      "for ((arguments) of c) ;",
      module(),
      6,
      ParseErrorKind::RestrictedAssignmentIdentifier {
        name: "arguments".to_owned(),
      },
    ),
  ] {
    assert_error(source, options, offset, kind);
  }
}

#[test]
fn for_heads_form_a_lexical_scope() {
  // §14.7.4.1、§14.7.5.1：`let`/`const` 的绑定名不重复（LexicalDeclaration 的 §14.3.1.1），也不
  // 出现在体的 VarDeclaredNames 中（for-in/of 为 §14.7.5.1 EE#5）。体中的块是内层作用域；`var` 名照常提升到外层。
  for (source, needle) in [
    ("for (let a;;) { var a; }", "a; }"),
    ("for (let a, a;;) ;", "a;;"),
    ("for (const a in b) var a;", "a;"),
    ("for (let a of b) { { var a; } }", "a; }"),
    ("let a; for (var a;;) ;", "a;;"),
  ] {
    assert_error(
      source,
      script(),
      source.rfind(needle).unwrap(),
      ParseErrorKind::Redeclaration {
        name: "a".to_owned(),
      },
    );
  }
  for (source, expected) in [
    (
      "for (let a;;) { let a; }",
      "for(let a;_;_) { decl[let a;] }",
    ),
    (
      "for (var a;;) { let a; }",
      "for(var a;_;_) { decl[let a;] }",
    ),
    (
      "let a; for (let a;;) ;",
      "decl[let a;] for(let a;_;_) empty",
    ),
    (
      "for (let a;;) ; for (let a;;) ;",
      "for(let a;_;_) empty for(let a;_;_) empty",
    ),
  ] {
    assert_outline(source, script(), expected);
  }
}

#[test]
fn for_await_outside_await_context_is_a_syntax_error() {
  // `for await` 只在 `[+Await]` 中（§14.7.5）。Script 和非 async 函数中 `await` 之后缺少 `(`；
  // tsc 在函数中报 TS1103。Module 与 TS 顶层见 pending_support.rs。
  let expected = || ParseErrorKind::UnexpectedToken {
    expected: TokenKind::LParen,
    found: TokenKind::Await,
  };
  assert_error("for await (x of xs) ;", script(), 4, expected());
  for options in [module(), typescript()] {
    let source = "function f() { for await (x of xs) ; }";
    assert_error(source, options, at(source, "await"), expected());
  }
}

#[test]
fn for_statements_count_nesting_depth() {
  let options = ParseOptions {
    max_nesting_depth: 3,
    ..script()
  };
  let arena = Bump::new();
  assert!(parse_with_options("for (;;) for (;;) for (;;) ;", &arena, options).is_ok());
  let error =
    parse_with_options("for (;;) for (;;) for (;;) for (;;) ;", &arena, options).unwrap_err();
  assert_eq!(
    (error.offset, error.kind),
    (27, ParseErrorKind::NestingTooDeep { limit: 3 })
  );
}
