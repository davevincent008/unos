//! 标签语句：ES2026 §14.13 LabelledStatement，以及 §14.8 ContinueStatement、§14.9
//! BreakStatement 的带标签形式和对应的早期错误（§14.8.1、§14.9.1、§14.13.1）。
//!
//! 共享语法两种模式共用同一组用例。TypeScript main（`6327ae16673fe527482c24c37814a5b55162395d`）
//! `tsc/internal/parser/parser.go` 的 `parseExpressionOrLabeledStatement`、
//! `parseBreakOrContinueStatement` 解析同样的形式；重复标签由 `tsc/internal/checker/checker.go` 的
//! `checkLabeledStatement` 报 TS1114，跳转目标由 `tsc/internal/checker/grammarchecks.go` 的
//! `checkGrammarBreakOrContinueStatement` 报 TS1107、TS1115、TS1116，都是 `grammarErrorOnNode`。
//! 两种模式不同的地方（标签之后的声明）单独列出并注明 tsc 的出处。标签名是 §13.1 LabelIdentifier。
//! Test262 用例见
//! https://github.com/tc39/test262/tree/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/statements/labeled

use crate::ast::{Ast, NodeData, NodeId};
use crate::{
  DEFAULT_MAX_NESTING_DEPTH, Language, ParseErrorKind, ParseOptions, SourceType, parse_with_options,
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
    source_type: SourceType::Module,
    ..options(language)
  }
}

/// 语句树的紧凑写法：标签语句写成 `名称: 体`，跳转写成 `break[原文]`，其余语句只写种类。
fn outline(ast: &Ast<'_, '_>, id: NodeId) -> String {
  let list = |range| {
    ast
      .children(range)
      .iter()
      .map(|&child| outline(ast, child))
      .collect::<Vec<_>>()
      .join(" ")
  };
  let name = |id| match ast.data(id) {
    NodeData::Identifier { text } => ast.text(text).to_owned(),
    other => panic!("label is not an identifier: {other:?}"),
  };
  let text = ast.source_text(ast.span(id));
  match ast.data(id) {
    NodeData::Program { statements } => list(statements),
    NodeData::FunctionDeclaration { body, .. } => format!("function{{ {} }}", list(body)),
    NodeData::LabeledStatement { label, body } => {
      format!("{}: {}", name(label), outline(ast, body))
    }
    NodeData::BlockStatement { body } => format!("{{ {} }}", list(body)),
    NodeData::WhileStatement { body, .. } => format!("while {}", outline(ast, body)),
    NodeData::DoWhileStatement { body, .. } => format!("do {}", outline(ast, body)),
    NodeData::IfStatement { consequent, .. } => format!("if {}", outline(ast, consequent)),
    NodeData::BreakStatement { label } | NodeData::ContinueStatement { label } => {
      let keyword = if matches!(ast.data(id), NodeData::BreakStatement { .. }) {
        "break"
      } else {
        "continue"
      };
      match label {
        Some(label) => format!("{keyword}({})[{text}]", name(label)),
        None => format!("{keyword}[{text}]"),
      }
    }
    NodeData::ExpressionStatement { .. } => format!("expr[{text}]"),
    NodeData::VariableDeclaration { .. } => format!("var[{text}]"),
    NodeData::EmptyStatement => "empty".to_owned(),
    other => panic!("unexpected statement {other:?}"),
  }
}

fn assert_outline(source: &str, options: ParseOptions, expected: &str) {
  let arena = Bump::new();
  let ast = parse_with_options(source, &arena, options)
    .unwrap_or_else(|error| panic!("{source:?} ({:?}): {error}", options.language));
  assert_eq!(outline(&ast, ast.root()), expected, "{source:?}");
}

fn assert_error(source: &str, options: ParseOptions, offset: usize, kind: &ParseErrorKind) {
  let arena = Bump::new();
  let error = parse_with_options(source, &arena, options).unwrap_err();
  assert_eq!(
    (error.offset as usize, &error.kind),
    (offset, kind),
    "{source:?} ({:?})",
    options.language
  );
}

/// `source` 中最后一次出现 `needle` 的字节偏移。
fn last(source: &str, needle: &str) -> usize {
  source
    .rfind(needle)
    .unwrap_or_else(|| panic!("{needle:?} not in {source:?}"))
}

#[test]
fn labelled_statements() {
  // ES2026 §14.13：`LabelIdentifier : Statement`；标签与 `:` 之间可以换行，标签可以成串。
  for language in BOTH {
    for (source, expected) in [
      ("a: b;", "a: expr[b;]"),
      ("a\n: b;", "a: expr[b;]"),
      ("a: ;", "a: empty"),
      ("a: b: c;", "a: b: expr[c;]"),
      ("a:\nb:\nc", "a: b: expr[c]"),
      ("a: { b; }", "a: { expr[b;] }"),
      ("a: if (x) b: ;", "a: if b: empty"),
      ("while (x) a: ;", "while a: empty"),
      // 同名标签不嵌套时互不影响。
      ("a: ; a: ;", "a: empty a: empty"),
      ("a: { b: ; } b: ;", "a: { b: empty } b: empty"),
      // 函数体不在外层标签的范围内（§14.13.1 ContainsDuplicateLabels 不进入函数）。
      ("function f() { a: ; }", "function{ a: empty }"),
      // 解码后的值与原文不同的标签。
      (r"\u0061: ;", "a: empty"),
    ] {
      assert_outline(source, options(language), expected);
    }
  }
}

#[test]
fn labelled_statement_spans() {
  // 每层标签语句从自己的标签开始，到体的结尾结束；`;` 属于体。
  for language in BOTH {
    let source = "a: b: c;";
    let arena = Bump::new();
    let ast = parse_with_options(source, &arena, options(language)).unwrap();
    let NodeData::Program { statements } = ast.data(ast.root()) else {
      unreachable!()
    };
    let [outer] = ast.children(statements) else {
      panic!("expected one statement")
    };
    let NodeData::LabeledStatement { label, body } = ast.data(*outer) else {
      panic!("expected a labelled statement")
    };
    assert_eq!(ast.source_text(ast.span(*outer)), "a: b: c;");
    assert_eq!(ast.source_text(ast.span(label)), "a");
    assert_eq!(ast.source_text(ast.span(body)), "b: c;");
  }
}

#[test]
fn labelled_break_and_continue() {
  // ES2026 §14.9.1：`break label` 可以跳出任意外层标签语句；§14.8.1：`continue label` 的标签
  // 必须直接或经过一串标签标记外层循环。
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/statements/continue/labeled-continue.js
  for language in BOTH {
    for (source, expected) in [
      ("a: { break a; }", "a: { break(a)[break a;] }"),
      ("a: break a;", "a: break(a)[break a;]"),
      ("a: while (x) break a", "a: while break(a)[break a]"),
      (
        "a: while (x) continue a;",
        "a: while continue(a)[continue a;]",
      ),
      (
        "a: do continue a; while (x)",
        "a: do continue(a)[continue a;]",
      ),
      (
        "a: b: while (x) continue a;",
        "a: b: while continue(a)[continue a;]",
      ),
      (
        "a: while (x) { b: { continue a; } }",
        "a: while { b: { continue(a)[continue a;] } }",
      ),
      (
        "a: while (x) b: while (y) { break a; continue b; }",
        "a: while b: while { break(a)[break a;] continue(b)[continue b;] }",
      ),
      // 标签与跳转按解码后的值匹配。
      (
        r"a: while (x) continue \u0061;",
        r"a: while continue(a)[continue \u0061;]",
      ),
      // 同一行的名称是标签；换行之后自动插入分号。
      ("a: while (x) break\na;", "a: while break[break] expr[a;]"),
    ] {
      assert_outline(source, options(language), expected);
    }
  }
}

#[test]
fn duplicate_labels() {
  // ES2026 §14.13.1 ContainsDuplicateLabels：外层已有同名标签时报错，位置是内层标签。
  // tsc 的 `checkLabeledStatement` 报 TS1114，同样按解码后的名称比较，不跨越函数。
  for language in BOTH {
    for (source, offset, name) in [
      ("a: a: ;", 3, "a"),
      ("a: { a: ; }", 5, "a"),
      ("a: b: { c: while (x) b: ; }", 21, "b"),
      (r"a: \u0061: ;", 3, "a"),
      ("function f() { a: a: ; }", 18, "a"),
    ] {
      assert_error(
        source,
        options(language),
        offset,
        &ParseErrorKind::DuplicateLabel,
      );
      super::assert_error_name(source, options(language), name);
    }
  }
}

#[test]
fn undefined_jump_targets() {
  // ES2026 §14.9.1 ContainsUndefinedBreakTarget、§14.8.1 ContainsUndefinedContinueTarget；
  // tsc 的 TS1116、TS1115、TS1107。位置是 `break`、`continue` 关键字。
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/statements/break/S12.8_A1_T2.js
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/statements/continue/S12.7_A1_T3.js
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/statements/continue/S12.7_A5_T1.js
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/statements/labeled/continue.js
  for language in BOTH {
    for source in [
      "break a;",
      "while (x) break a;",
      // 标签语句结束后，标签不再可见。
      "a: ; break a;",
      "a: while (x) ; while (y) break a;",
      // 函数边界（§14.8.1、§14.9.1 不进入函数体）待嵌套函数支持后补用例：顶层函数不能位于
      // 标签语句之内。
    ] {
      assert_error(
        source,
        options(language),
        last(source, "break"),
        &ParseErrorKind::UndefinedBreakTarget,
      );
      let source = source.replace("break", "continue");
      assert_error(
        &source,
        options(language),
        last(&source, "continue"),
        &ParseErrorKind::UndefinedContinueTarget,
      );
    }
    // `continue` 的标签必须属于外层循环的 label set。
    for source in [
      "a: { continue a; }",
      "a: continue a;",
      "while (x) a: { continue a; }",
      "do { a: { continue a; } } while (x)",
      "a: { while (x) continue a; }",
      "a: if (x) while (y) continue a;",
    ] {
      assert_error(
        source,
        options(language),
        last(source, "continue"),
        &ParseErrorKind::UndefinedContinueTarget,
      );
    }
  }
}

#[test]
fn unlabelled_break_still_needs_a_loop() {
  // 标签不让不带标签的 `break` 合法（ES2026 §14.9.1）：`a: { break; }` 中没有循环或 `switch`。
  for language in BOTH {
    assert_error(
      "a: { break; }",
      options(language),
      5,
      &ParseErrorKind::BreakOutsideIteration,
    );
  }
}

#[test]
fn label_names() {
  // ES2026 §13.1.1：LabelIdentifier 的名称规则与 IdentifierReference 相同。
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/statements/labeled/value-yield-non-strict.js
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/statements/labeled/value-await-non-module.js
  let js = options(Language::JavaScript);
  for (source, expected) in [
    ("yield: ;", "yield: empty"),
    ("await: ;", "await: empty"),
    (r"yi\u0065ld: ;", "yield: empty"),
    (
      "while (x) yield: break yield;",
      "while yield: break(yield)[break yield;]",
    ),
    ("let: ;", "let: empty"),
  ] {
    assert_outline(source, js, expected);
  }
  // 严格代码中的 `yield`、Module 中的 `await` 不能作标签，跳转中的标签也一样。
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/statements/labeled/value-yield-strict.js
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/statements/labeled/value-yield-strict-escaped.js
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/statements/labeled/value-await-module.js
  for (source, options, offset) in [
    ("yield: ;", module(Language::JavaScript), 0),
    ("await: ;", module(Language::JavaScript), 0),
    (r"yi\u0065ld: ;", module(Language::JavaScript), 0),
    ("a: b: yield: ;", module(Language::JavaScript), 6),
    ("while (x) break await;", module(Language::JavaScript), 16),
    ("yield: ;", options(Language::TypeScript), 0),
    ("a: let: ;", options(Language::TypeScript), 3),
  ] {
    let arena = Bump::new();
    let error = parse_with_options(source, &arena, options).unwrap_err();
    assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
    assert_eq!(error.offset as usize, offset, "{source:?}: {error}");
  }
}

#[test]
fn javascript_declarations_after_labels() {
  // ES2026 §14.13 LabelledItem 是 Statement 或 FunctionDeclaration：`var` 语句合法，词法声明、
  // class、generator 和 async 函数不是 LabelledItem。
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/statements/labeled/decl-cls.js
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/statements/labeled/decl-const.js
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/statements/labeled/decl-let.js
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/statements/labeled/decl-gen.js
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/statements/labeled/decl-async-function.js
  let js = options(Language::JavaScript);
  assert_outline("a: var x = 1;", js, "a: var[var x = 1;]");
  assert_outline(
    "a: b: var x;",
    module(Language::JavaScript),
    "a: b: var[var x;]",
  );
  // §14.5 的前瞻限制只排除 `let [`：非严格代码中 `let` 换行之后是两条表达式语句。
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/statements/labeled/let-identifier-with-newline.js
  assert_outline("a: let\nx", js, "a: expr[let] expr[x]");
  let kind = ParseErrorKind::DeclarationInStatementPosition;
  for (source, needle) in [
    ("a: const x = 1;", "const"),
    ("a: class C {}", "class"),
    ("a: let [x] = y;", "let"),
    ("a: function* g() {}", "function"),
    ("a: b: function* g() {}", "function"),
    ("a: async function f() {}", "async"),
  ] {
    assert_error(source, js, last(source, needle), &kind);
  }
}

#[test]
fn javascript_labelled_functions() {
  // ES2026 §14.13.1 EE#1：LabelledItem 中的函数声明是早期错误，Annex B.3.1 只在非严格代码中放宽；
  // 循环体和 `if` 子句中的带标签函数仍是语法错误（§14.7.1.1、§14.6.1 的 IsLabelledFunction；
  // `while` 为 §14.7.3.1 EE#1，`do-while` 为 §14.7.2.1 EE#1，`for (;;)` 为 §14.7.4.1 EE#1）。
  // 放宽后合法的形式见 `annex_b_labelled_function_declarations`。
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/statements/labeled/decl-fun-strict.js
  let kind = ParseErrorKind::DeclarationInStatementPosition;
  for (source, options) in [
    ("a: function f() {}", module(Language::JavaScript)),
    ("a: b: function f() {}", module(Language::JavaScript)),
    (
      "while (x) a: function f() {}",
      options(Language::JavaScript),
    ),
    (
      "do a: b: function f() {} while (x)",
      options(Language::JavaScript),
    ),
    ("for (;;) a: function f() {}", options(Language::JavaScript)),
    // `if` 的三种位置：§14.6.1 EE#3、§14.6.1 EE#1、§14.6.1 EE#2。
    ("if (x) a: function f() {}", options(Language::JavaScript)),
    (
      "if (x) a: function f() {} else ;",
      options(Language::JavaScript),
    ),
    (
      "if (x) ; else a: function f() {}",
      options(Language::JavaScript),
    ),
  ] {
    assert_error(source, options, last(source, "function"), &kind);
  }
}

#[test]
fn annex_b_labelled_function_declarations() {
  // ES2026 Annex B.3.1 Labelled Function Declarations：非严格代码中，语句列表里的标签（含标签
  // 链）可以标记普通函数声明。名称按标签链所在的列表声明（§14.13 的 LexicallyDeclaredNames、
  // TopLevelVarDeclaredNames 穿过标签取 LabelledItem）：块中是词法名并适用 Annex B.3.2.4 的
  // 重名放宽，Script 顶层与函数体中是 var 名。函数边界清空标签集。
  // https://github.com/tc39/test262/tree/2e58f87d8350ad51224617a041c6e041d52f8444/test/annexB/language/statements/labeled
  let js = options(Language::JavaScript);
  for (source, expected) in [
    ("a: function f() {}", "a: function{  }"),
    ("a: b: function f() {}", "a: b: function{  }"),
    ("{ a: function f() {} }", "{ a: function{  } }"),
    (
      "function g() { a: function f() { a: ; } }",
      "function{ a: function{ a: empty } }",
    ),
    // var 名之间可以重名，块中只由普通函数声明绑定的名称也可以（B.3.2.4）。
    (
      "var f; a: function f() {} function f() {}",
      "var[var f;] a: function{  } function{  }",
    ),
    (
      "{ a: function f() {} function f() {} }",
      "{ a: function{  } function{  } }",
    ),
  ] {
    assert_outline(source, js, expected);
  }
  let arena = Bump::new();
  let source = "x; a: b: function f() {}";
  let ast = parse_with_options(source, &arena, js).unwrap();
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    unreachable!()
  };
  let labelled = ast.children(statements)[1];
  assert_eq!(ast.source_text(ast.span(labelled)), "a: b: function f() {}");

  let redeclaration = ParseErrorKind::Redeclaration;
  for source in [
    "{ a: function f() {} let f; }",
    "{ let f; a: function f() {} }",
    "let f; a: function f() {}",
    "a: function f() {} let f;",
  ] {
    assert_error(source, js, last(source, "f"), &redeclaration);
  }
  // 标签不跨越函数边界。
  let source = "a: function f() { break a; }";
  assert_error(
    source,
    js,
    last(source, "break"),
    &ParseErrorKind::UndefinedBreakTarget,
  );
}

#[test]
fn typescript_declarations_after_labels() {
  // TypeScript main（`6327ae16673fe527482c24c37814a5b55162395d`）
  // `tsc/internal/binder/binder.go` 的 `checkStrictModeLabeledStatement`：体是
  // `ast.IsDeclarationStatement` 或 `ast.IsVariableStatement` 时报 TS1344，位置是直接标记它的
  // 标签。TS 7 始终严格，这条检查不看严格性。JavaScript 接受 `a: var x;`（§14.13）。
  let ts = options(Language::TypeScript);
  for (source, label) in [
    ("a: var x;", 0),
    ("a: b: var x = 1;", 3),
    ("a: const x = 1;", 0),
    ("a: let x;", 0),
    ("a: function f() {}", 0),
    ("while (x) a: function f() {}", 10),
    ("a: async function f() {}", 0),
    ("a: class C {}", 0),
    ("a: interface I {}", 0),
    ("a: enum E {}", 0),
    ("a: const enum E {}", 0),
    ("a: type T = b;", 0),
    ("if (x) a: b: type T = c;", 10),
    ("a: namespace N {}", 0),
    ("a: module 'm' {}", 0),
    ("a: global {}", 0),
    ("a: declare var x;", 0),
    ("a: declare class C {}", 0),
    ("a: abstract class C {}", 0),
  ] {
    assert_error(source, ts, label, &ParseErrorKind::LabelNotAllowedHere);
  }
  assert_outline("a: b;", ts, "a: expr[b;]");
  // 关键字之后换行时不是声明。
  assert_outline("a: type\nT", ts, "a: expr[type] expr[T]");
}

#[test]
fn label_chains_count_toward_the_nesting_limit() {
  // 每个标签计一层嵌套深度，标签链形成的 AST 深度同样有界，打印和 wire 编码不会无界递归。
  let depth = DEFAULT_MAX_NESTING_DEPTH as usize;
  let labels = |count: usize| {
    (0..count)
      .map(|index| format!("l{index}: "))
      .collect::<String>()
  };
  for language in BOTH {
    // 外层 Program 不计层数，第 256 个标签恰好用满上限。
    let source = format!("{};", labels(depth));
    let arena = Bump::new();
    parse_with_options(&source, &arena, options(language))
      .unwrap_or_else(|error| panic!("{error}"));
    let source = format!("{};", labels(depth + 1));
    assert_error(
      &source,
      options(language),
      last(&source, "l256"),
      &ParseErrorKind::NestingTooDeep {
        limit: DEFAULT_MAX_NESTING_DEPTH,
      },
    );
  }
}
