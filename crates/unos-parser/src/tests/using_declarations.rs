//! `using`、`await using` 声明：提案 explicit-resource-management
//! （<https://github.com/tc39/proposal-explicit-resource-management>，下文的节号取自它的 spec.emu）。
//!
//! JavaScript 由 [`Proposals::EXPLICIT_RESOURCE_MANAGEMENT`] 开启，TypeScript 总是解析：TypeScript main
//! （`b7dbe4cb744bcc727f304952257b598c750c3970`）`tsc/internal/parser/parser.go` 的
//! `isUsingDeclaration`、`isAwaitUsingDeclaration` 与 `parseVariableDeclarationList`，语法类诊断在
//! `tsc/internal/checker/grammarchecks.go`。Test262 用例见
//! https://github.com/tc39/test262/tree/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/statements/using
//! 与同目录下的 `await-using`。

use crate::ast::{Ast, NodeData, NodeId, VariableKind};
use crate::semantic::{self, AnalyzeOptions};
use crate::{
  Language, ParseErrorKind, ParseOptions, Proposals, SourceType, TokenKind, parse_with_options,
  syntax,
};
use bumpalo::Bump;

const BOTH: [Language; 2] = [Language::JavaScript, Language::TypeScript];

fn options(language: Language, source_type: SourceType) -> ParseOptions {
  ParseOptions::default()
    .with_language(language)
    .with_source_type(source_type)
    .with_proposals(Proposals::EXPLICIT_RESOURCE_MANAGEMENT)
}

/// 全部变量声明的 `kind[源码]`，按源码顺序。
fn declarations(ast: &Ast<'_, '_>) -> String {
  let mut found: Vec<_> = ast
    .node_data()
    .iter()
    .enumerate()
    .filter_map(|(index, data)| match *data {
      NodeData::VariableDeclaration { kind, .. } => {
        let span = ast.node_spans()[index];
        Some((span.start, kind, ast.source_text(span)))
      }
      _ => None,
    })
    .collect();
  found.sort_by_key(|&(start, ..)| start);
  found
    .iter()
    .map(|(_, kind, text)| format!("{}[{text}]", kind.symbol()))
    .collect::<Vec<_>>()
    .join(" ")
}

fn assert_declarations(source: &str, options: ParseOptions, expected: &str) {
  let arena = Bump::new();
  let ast = parse_with_options(source, &arena, options)
    .unwrap_or_else(|error| panic!("{options:?} {source:?}: {error}"));
  assert_eq!(declarations(&ast), expected, "{options:?} {source:?}");
}

fn assert_error(source: &str, options: ParseOptions, offset: usize, kind: ParseErrorKind) {
  let arena = Bump::new();
  let error = parse_with_options(source, &arena, options)
    .expect_err(&format!("{options:?} {source:?} should be rejected"));
  assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
  assert_eq!(
    (error.offset as usize, error.kind),
    (offset, kind),
    "{options:?} {source:?}"
  );
}

/// §14.3.1 UsingDeclaration、AwaitUsingDeclaration：绑定与 `using` 同行，初始值必需，可以有多个。
#[test]
fn declarations_in_statement_lists() {
  for language in BOTH {
    for (source, expected) in [
      ("using x = a;", "using[using x = a;]"),
      ("using x = a, y = b", "using[using x = a, y = b]"),
      ("{ using x\n= a }", "using[using x\n= a]"),
      (
        "{ using of = a; using using = b; }",
        "using[using of = a;] using[using using = b;]",
      ),
      ("function f() { using x = a; }", "using[using x = a;]"),
      ("() => { using x = a; };", "using[using x = a;]"),
      ("class C { static { using x = a; } }", "using[using x = a;]"),
      (
        "switch (a) { case 1: { using x = b; } }",
        "using[using x = b;]",
      ),
      ("await using x = a;", "await using[await using x = a;]"),
      (
        "async function f() { await using x = a, y = b; }",
        "await using[await using x = a, y = b;]",
      ),
      (
        "async () => { await /* a */ using of = a; };",
        "await using[await /* a */ using of = a;]",
      ),
    ] {
      assert_declarations(source, options(language, SourceType::Module), expected);
    }
  }
}

/// §14.7.4、§14.7.5：`for` 与 for-of 头部。`for (using of …)` 中 `using` 是标识符（提案的
/// `[lookahead ≠ using of]`），`of` 之后是 `=` 时才是绑定名；`await using of` 没有这条限制。
#[test]
fn declarations_in_for_heads() {
  for language in BOTH {
    for (source, expected) in [
      ("for (using x of xs) ;", "using[using x]"),
      ("for (using x = a, y = b;;) ;", "using[using x = a, y = b]"),
      ("for (using of = a;;) ;", "using[using of = a]"),
      ("for (await using x of xs) ;", "await using[await using x]"),
      (
        "for (await using of of xs) ;",
        "await using[await using of]",
      ),
      (
        "for (await using x = a;;) ;",
        "await using[await using x = a]",
      ),
      ("for await (using x of xs) ;", "using[using x]"),
      (
        "for await (await using x of xs) ;",
        "await using[await using x]",
      ),
      ("for (using of xs) ;", ""),
      ("for (using of of[0]) ;", ""),
    ] {
      assert_declarations(source, options(language, SourceType::Module), expected);
    }
  }
}

/// `for` 头部的 `using` 与 `of` 之间换行：提案要求同行；tsc parser.go
/// `nextTokenIsBindingIdentifierOrStartOfDestructuringOnSameLine` 的 `disallowOf` 分支先于换行检查
/// 返回，`of` 之后是 `=`、`;` 或 `:` 就开始声明。scanner.go `GetIdentifierToken` 按解码后的拼写
/// 分类，含转义的 `of` 相同。
#[test]
fn line_break_before_of_in_for_heads() {
  let typescript = options(Language::TypeScript, SourceType::Module);
  let javascript = options(Language::JavaScript, SourceType::Module);
  for of in ["of", r"o\u0066"] {
    for gap in ["\n", " /*\n*/ "] {
      for rest in [" = a", ": any = a", " = a, b = c"] {
        let source = format!("for (using{gap}{of}{rest};;) ;");
        let expected = format!("using[using{gap}{of}{rest}]");
        assert_declarations(&source, typescript, &expected);
        let error = parse_with_options(&source, &Bump::new(), javascript).unwrap_err();
        assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
      }
      // 声明必须有初始化。
      let source = format!("for (using{gap}{of};;) ;");
      assert_error(
        &source,
        typescript,
        "for (using".len() + gap.len(),
        ParseErrorKind::MissingUsingInitializer,
      );
    }
  }
  for options in [typescript, javascript] {
    // `of` 开始 for-of，`using` 是标识符。
    for source in ["for (using\nof xs) ;", "for (using\nof of) ;"] {
      assert_declarations(source, options, "");
    }
    // 只有 `of` 不看换行。
    let error = parse_with_options("for (using\nx = a;;) ;", &Bump::new(), options).unwrap_err();
    assert!(error.kind.is_syntax_error(), "{error}");
  }
  // 含转义的 `of` 在 TypeScript 中仍是关键字，后面不是 `=`、`;` 或 `:` 时不能作绑定名；JavaScript
  // 中它是普通的绑定名。
  let source = r"for (using o\u0066 of xs) ;";
  let error = parse_with_options(source, &Bump::new(), typescript).unwrap_err();
  assert!(error.kind.is_syntax_error(), "{error}");
  assert_declarations(source, javascript, r"using[using o\u0066]");
}

/// 开启提案后仍按 ES2026 解析的输入：`using`、`await using` 之后不是同一行的绑定。
#[test]
fn using_stays_an_identifier() {
  for language in BOTH {
    for source in [
      "using;",
      "using\nx = a;",
      "using\n{ a; }",
      "using[x] = a;",
      "using(x);",
      "using in x;",
      "using instanceof x;",
      "using: ;",
      "for (using in xs) ;",
      "for (using[x] of xs) ;",
      "for (using[x];;) ;",
      "for (using.x in xs) ;",
      "async function f() { await using; await using[x]; await using\nx; await using in x; }",
      "async function f() { for (await using[x];;) ; }",
    ] {
      assert_declarations(source, options(language, SourceType::Script), "");
    }
  }
}

/// §14.3.1 BindingList[~Pattern] 与 LexicalBinding。tsc `checkGrammarVariableDeclaration`：TS1492、
/// TS1155；for-in/of 头部的 TS1190、TS1188。
#[test]
fn bindings_are_initialized_identifiers() {
  use ParseErrorKind::{
    ForInOfInitializer, ForInOfMultipleDeclarations, LetInLexicalBinding, MissingUsingInitializer,
    ReservedWordAsIdentifier, UsingBindingPattern,
  };
  for language in BOTH {
    for (source, offset, kind) in [
      ("{ using x; }", 8, MissingUsingInitializer),
      ("{ using x = a, y; }", 15, MissingUsingInitializer),
      ("{ await using x; }", 14, MissingUsingInitializer),
      ("for (using x;;) ;", 11, MissingUsingInitializer),
      ("for (using of;;) ;", 11, MissingUsingInitializer),
      (
        "for (await using x = a, y;;) ;",
        24,
        MissingUsingInitializer,
      ),
      ("{ using {x} = a; }", 8, UsingBindingPattern),
      ("{ using x = a, {y} = b; }", 15, UsingBindingPattern),
      ("{ using x = a, [y] = b; }", 15, UsingBindingPattern),
      ("{ await using {x} = a; }", 14, UsingBindingPattern),
      ("for (using {x} of xs) ;", 11, UsingBindingPattern),
      ("for (await using {x} of xs) ;", 17, UsingBindingPattern),
      ("for (using x = a of xs) ;", 11, ForInOfInitializer),
      ("for (using x, y of xs) ;", 14, ForInOfMultipleDeclarations),
      ("{ using await = a; }", 8, ReservedWordAsIdentifier),
    ] {
      assert_error(source, options(language, SourceType::Module), offset, kind);
    }
  }
  // §14.3.1.1：BoundNames 含 "let"。TypeScript 始终严格，`let` 先按保留字报错（TS1212）。
  for (language, kind) in [
    (Language::JavaScript, LetInLexicalBinding),
    (Language::TypeScript, ReservedWordAsIdentifier),
  ] {
    for (source, offset) in [
      ("{ using let = a; }", 8),
      ("for (using let of xs) ;", 11),
      ("async () => { await using let = a; };", 26),
    ] {
      assert_error(source, options(language, SourceType::Script), offset, kind);
    }
  }
}

/// 声明不能出现的位置。
///
/// - for-in 头部：提案 §14.7.5 只有 for-of 的 ForDeclaration 带 `[+Using]`；TS1493、TS1494。
/// - `case`、`default` 子句：Test262 `using-invalid-switchstatement-caseclause.js` 所引的早期
///   错误（提案仓库的 spec.emu 没有这一条）；TS1547、TS1548。
/// - 子句：§14 的 Statement 不含 LexicalDeclaration；TS1156。
/// - `export`：提案 §16.2.3 的 `[lookahead ∉ { using, await }]`；TS1491、TS1495。
#[test]
fn positions_without_declarations() {
  use ParseErrorKind::{DeclarationInStatementPosition, UsingInCaseClause, UsingInForIn};
  let export = |found| ParseErrorKind::UnexpectedToken {
    expected: TokenKind::LBrace,
    found,
  };
  for language in BOTH {
    for (source, offset, kind) in [
      ("for (using x in xs) ;", 5, UsingInForIn),
      ("for (await using x in xs) ;", 5, UsingInForIn),
      ("switch (a) { case 1: using x = b; }", 21, UsingInCaseClause),
      (
        "switch (a) { default: await using x = b; }",
        22,
        UsingInCaseClause,
      ),
      ("if (a) using x = b;", 7, DeclarationInStatementPosition),
      (
        "if (a) ; else await using x = b;",
        14,
        DeclarationInStatementPosition,
      ),
      ("while (a) using x = b;", 10, DeclarationInStatementPosition),
      (
        "do using x = b; while (a)",
        3,
        DeclarationInStatementPosition,
      ),
      (
        "for (;;) await using x = b;",
        9,
        DeclarationInStatementPosition,
      ),
      ("export using x = a;", 7, export(TokenKind::Ident)),
      ("export await using x = a;", 7, export(TokenKind::Await)),
    ] {
      assert_error(source, options(language, SourceType::Module), offset, kind);
    }
  }
  // 标签：TypeScript 由 binder 报在标签上（`checkStrictModeLabeledStatement`，TS1344）。
  for (source, body) in [("a: using x = b;", 3), ("a: await using x = b;", 3)] {
    let module = |language| options(language, SourceType::Module);
    let kind = DeclarationInStatementPosition;
    assert_error(source, module(Language::JavaScript), body, kind);
    let kind = ParseErrorKind::LabelNotAllowedHere;
    assert_error(source, module(Language::TypeScript), 0, kind);
  }
}

/// 子句中的 `using as any`：tsc parser.go `parseStatement` 先按 `isUsingDeclaration`、
/// `isAwaitUsingDeclaration` 前瞻，`as` 是绑定名，之后的 `any` 报 TS1005，不是类型断言。JavaScript
/// 没有类型断言，同样拒绝。
#[test]
fn clauses_with_keyword_operator_names() {
  let kind = ParseErrorKind::DeclarationInStatementPosition;
  for language in BOTH {
    let module = options(language, SourceType::Module);
    for source in ["if (a) using\nas;", "if (a) await using\nas;"] {
      assert!(
        parse_with_options(source, &Bump::new(), module).is_ok(),
        "{source:?}"
      );
    }
    for (before, after) in [
      ("if (a) ", ";"),
      ("if (a) ; else ", ";"),
      ("while (a) ", ";"),
      ("for (;;) ", ";"),
      ("do ", "; while (a)"),
    ] {
      for using in ["using", "await using"] {
        for rest in ["as any", "satisfies any", "of", "{}"] {
          let source = format!("{before}{using} {rest}{after}");
          assert_error(&source, module, before.len(), kind);
        }
        // 不开始声明时 `using` 是标识符。
        for rest in ["", " in x", " instanceof x", "[x]", ".a"] {
          let arena = Bump::new();
          let source = format!("{before}{using}{rest}{after}");
          if let Err(error) = parse_with_options(&source, &arena, module) {
            panic!("{source:?}: {error}");
          }
        }
      }
    }
  }
}

/// TypeScript 中 `await` 之后含转义的 `using` 仍是关键字（scanner.go `GetIdentifierToken`），
/// parser.go `isAwaitUsingDeclaration` 成立时由 `nextToken` 报 TS1260。JavaScript 中它只是标识符，
/// 同一行不能再接名称。
#[test]
fn escaped_using_after_await() {
  let typescript = options(Language::TypeScript, SourceType::Module);
  let javascript = options(Language::JavaScript, SourceType::Module);
  for using in [r"us\u0069ng", r"\u{75}sing"] {
    for (before, after) in [
      ("", ";"),
      ("{ ", " }"),
      ("async function f() { ", " }"),
      ("switch (a) { case 1: ", " }"),
      ("if (a) ", ";"),
      ("l: ", ";"),
      ("for (", ";;) ;"),
    ] {
      for rest in ["as any", "satisfies any", "x = a", "of", "{}"] {
        for gap in [" ", "\n"] {
          let source = format!("{before}await{gap}{using} {rest}{after}");
          let offset = before.len() + "await".len() + gap.len();
          assert_error(&source, typescript, offset, ParseErrorKind::EscapedKeyword);
        }
        let source = format!("{before}await {using} {rest}{after}");
        let error = parse_with_options(&source, &Bump::new(), javascript).unwrap_err();
        assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
      }
      // 不开始声明时是标识符。
      for rest in ["", " in x", " instanceof x", "[x]", ".a"] {
        // `for` 头部的 `in` 开始 for-in，左侧不能是 `await`。
        if before == "for (" && rest == " in x" {
          continue;
        }
        let source = format!("{before}await {using}{rest}{after}");
        for options in [typescript, javascript] {
          if let Err(error) = parse_with_options(&source, &Bump::new(), options) {
            panic!("{source:?}: {error}");
          }
        }
      }
    }
    for source in [
      "await {}\nas;",
      "(await {} as any);",
      "a = await {} as any;",
    ] {
      let source = source.replacen("{}", using, 1);
      if let Err(error) = parse_with_options(&source, &Bump::new(), typescript) {
        panic!("{source:?}: {error}");
      }
    }
  }
}

/// `for` 头部含转义的 `using`：parser.go `parseForOrForInOrForOfStatement` 按解码后的关键字前瞻
/// （`disallowOf`），开始声明时由 `nextToken` 报 TS1260，否则是标识符。JavaScript 中它只是标识符。
#[test]
fn escaped_using_in_for_head() {
  let typescript = options(Language::TypeScript, SourceType::Module);
  let javascript = options(Language::JavaScript, SourceType::Module);
  for using in [r"us\u0069ng", r"\u{75}sing"] {
    for (before, rest) in [
      ("for (", " as any;;) ;"),
      ("for (", " satisfies any;;) ;"),
      ("for (", " x = a;;) ;"),
      ("for (", " x of xs) ;"),
      ("for (", " x in xs) ;"),
      ("for (", " {} = a;;) ;"),
      ("for (", " of = a;;) ;"),
      ("for (", " of: any = a;;) ;"),
      ("for (", " as of xs) ;"),
      ("for await (", " x of xs) ;"),
      ("for (\n", " as any;;) ;"),
    ] {
      let source = format!("{before}{using}{rest}");
      assert_error(
        &source,
        typescript,
        before.len(),
        ParseErrorKind::EscapedKeyword,
      );
      let error = parse_with_options(&source, &Bump::new(), javascript).unwrap_err();
      assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
    }
    for rest in [
      ";;", " of xs", " of of", " in xs", "[x];;", ".a;;", ".a of xs", " = a;;", "(x);;",
    ] {
      let source = format!("for ({using}{rest}) ;");
      for options in [typescript, javascript] {
        if let Err(error) = parse_with_options(&source, &Bump::new(), options) {
          panic!("{source:?}: {error}");
        }
      }
    }
    // 其他含转义的名称与不在头部开头的 `using` 不受影响。
    for source in [
      "for (({} as any);;) ;",
      "for (a = {} as any;;) ;",
      "for (;{} as any;) ;",
      r"for (\u0061 as any;;) ;",
    ] {
      let source = source.replacen("{}", using, 1);
      if let Err(error) = parse_with_options(&source, &Bump::new(), typescript) {
        panic!("{source:?}: {error}");
      }
    }
  }
}

/// §14.3.1.1：Script 顶层不能有 `using`，块、`for` 头部与函数体中可以。tsc 没有相应的诊断。
#[test]
fn script_top_level() {
  let javascript = options(Language::JavaScript, SourceType::Script);
  let typescript = options(Language::TypeScript, SourceType::Script);
  let source = "a; using x = b;";
  assert_error(source, javascript, 3, ParseErrorKind::UsingAtScriptTopLevel);
  assert_declarations(source, typescript, "using[using x = b;]");
  for options in [javascript, typescript] {
    for source in ["{ using x = b; }", "for (using x = b;;) ;"] {
      let arena = Bump::new();
      parse_with_options(source, &arena, options).unwrap();
    }
  }
}

/// `await [no LineTerminator here] using`；tsc 的
/// `nextIsUsingKeywordThenBindingIdentifierOrStartOfObjectDestructuringOnSameLine` 只要求绑定与
/// `using` 同行。
#[test]
fn line_break_between_await_and_using() {
  let source = "{ await\nusing x = a; }";
  assert_declarations(
    source,
    options(Language::TypeScript, SourceType::Module),
    "await using[await\nusing x = a;]",
  );
  let arena = Bump::new();
  let javascript = options(Language::JavaScript, SourceType::Module);
  let error = parse_with_options(source, &arena, javascript).unwrap_err();
  assert!(error.kind.is_syntax_error(), "{error}");
}

/// `[~Await]` 中 `await` 是标识符，`await using x` 是语法错误；static 块中 `await` 不能使用
/// （§15.7.1；tsc 的 TS18054）。转义的 `using` 不开始声明。
#[test]
fn lookalikes_are_syntax_errors() {
  for source in [
    "await using x = a;",
    "for (await using x of xs) ;",
    "function f() { await using x = a; }",
    "class C { static { await using x = a; } }",
    "class C { static { using await = a; } }",
    "{ us\\u0069ng x = a; }",
    "{ using if; }",
    "{ using 'a'; }",
    "{ (using) x; }",
  ] {
    let arena = Bump::new();
    let javascript = options(Language::JavaScript, SourceType::Script);
    let error = parse_with_options(source, &arena, javascript).unwrap_err();
    assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
  }
}

/// 关闭提案的 JavaScript 按 ES2026 判定：`using` 只是标识符，同一行不能再接名称（§14.5、
/// §12.10 ASI 不插入分号）。
#[test]
fn disabled_proposal_rejects_declarations() {
  let others = Proposals::ALL.difference(Proposals::EXPLICIT_RESOURCE_MANAGEMENT);
  for source in [
    "using x = a;",
    "{ using x = a; }",
    "await using x = a;",
    "for (using x of a);",
    "for (await using of of a);",
    "if (b) using x = a;",
    "async function f() { for (await using x of a); }",
  ] {
    for proposals in [Proposals::NONE, others] {
      let arena = Bump::new();
      let javascript = options(Language::JavaScript, SourceType::Module).with_proposals(proposals);
      let error = parse_with_options(source, &arena, javascript).unwrap_err();
      assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
      assert_ne!(
        error.kind,
        ParseErrorKind::DeclarationInStatementPosition,
        "{source:?}"
      );
    }
  }
}

/// TypeScript 的类型注解，JavaScript 中是语法错误。
#[test]
fn type_annotations() {
  for source in ["{ using x: T = a; }", "for (using of: T = a;;) ;"] {
    let arena = Bump::new();
    parse_with_options(source, &arena, ParseOptions::default())
      .unwrap_or_else(|error| panic!("{source:?}: {error}"));
    let javascript = options(Language::JavaScript, SourceType::Script)
      .with_proposals(Proposals::EXPLICIT_RESOURCE_MANAGEMENT);
    let error = parse_with_options(source, &arena, javascript).unwrap_err();
    assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
  }
}

/// §14.3.1.1、§14.2.1、§14.7.4.1、§14.7.5.1：绑定名是词法名，重复声明报错；一遍检查与独立检查一致。
#[test]
fn bound_names_are_lexical() {
  let javascript = options(Language::JavaScript, SourceType::Module);
  for source in [
    "{ using x = a, x = b; }",
    "{ using x = a; let x; }",
    "{ await using x = a; { var x; } }",
    "for (using x of xs) { var x; }",
    "for (await using x = a;;) { var x; }",
    "function f(x) { using x = a; }",
    "try {} catch (x) { using x = a; }",
  ] {
    let arena = Bump::new();
    let error = parse_with_options(source, &arena, javascript).unwrap_err();
    assert_eq!(error.kind, ParseErrorKind::Redeclaration, "{source:?}");
    let tree = syntax::parse(source, &arena, javascript).unwrap();
    assert_eq!(semantic::check(&tree).err(), Some(error), "{source:?}");
  }
}

/// `for` 头部的绑定有自己的作用域，体中的引用解析到它，不会落到外层的同名声明。
#[test]
fn for_heads_create_a_scope() {
  for source in [
    "let x; for (using x of xs) x;",
    "let x; for (await using x = a;;) x;",
  ] {
    let arena = Bump::new();
    let javascript = options(Language::JavaScript, SourceType::Module);
    let tree = syntax::parse(source, &arena, javascript).unwrap();
    let model = semantic::analyze(&tree, AnalyzeOptions { check: true }).unwrap();
    let ast = tree.ast();
    let named = |id: NodeId| ast.source_text(ast.span(id)) == "x";
    let names: Vec<_> = model
      .names()
      .iter()
      .filter(|name| named(name.node))
      .collect();
    let [outer, inner, reference] = names[..] else {
      panic!("{source:?}: {} names", names.len());
    };
    assert!(outer.is_declaration && inner.is_declaration && !reference.is_declaration);
    assert_ne!(outer.scope, inner.scope, "{source:?}");
    assert_eq!(reference.resolution, inner.resolution, "{source:?}");
    assert_ne!(reference.resolution, outer.resolution, "{source:?}");
  }
}

#[test]
fn kinds_have_source_spellings() {
  assert_eq!(VariableKind::Using.symbol(), "using");
  assert_eq!(VariableKind::AwaitUsing.symbol(), "await using");
}

/// §15.7.1：static 块中没有 `await using`，其中的 async 函数不受影响。
#[test]
fn static_blocks_reject_await_using() {
  for language in BOTH {
    for source in [
      "class C { static { await using x = a; } }",
      "class C { static { { await using x = a; } } }",
      "class C { static { for (await using x of xs) ; } }",
    ] {
      assert_error(
        source,
        options(language, SourceType::Module),
        source.find("await").unwrap(),
        ParseErrorKind::AwaitInStaticBlock,
      );
    }
    assert_declarations(
      "class C { static { async () => { await using x = a; }; } }",
      options(language, SourceType::Module),
      "await using[await using x = a;]",
    );
  }
}

/// TypeScript 的 `await using` 不看 `[Await]`：TypeScript main
/// （`fa381208a351c8293d38ea796aed80374e92b87a`）`tsc/internal/parser/parser.go` 的
/// `isAwaitUsingDeclaration` 只做前瞻，`[~Await]` 中的声明由 `tsc/internal/checker/grammarchecks.go`
/// 的 `checkGrammarAwaitOrAwaitUsing` 报告。函数（含普通箭头函数与方法）中是 TS2852。
/// JavaScript 中这些位置的 `await` 是标识符，同一行接 `using` 时仍是自动分号插入失败的语法错误。
#[test]
fn typescript_await_using_outside_async_functions() {
  for source in [
    "function f() { await using x = a; }",
    "function f() { { await using x = a; } }",
    "function f() { for (await using x of xs) ; }",
    "function f() { for (await using x = a;;) ; }",
    "function f() { await\nusing x = a; }",
    "async function f() { () => { await using x = a; }; }",
    "class C { m() { await using x = a; } }",
    "class C { static { () => { await using x = a; }; } }",
  ] {
    for source_type in [SourceType::Script, SourceType::Module] {
      assert_error(
        source,
        options(Language::TypeScript, source_type),
        source.rfind("await").unwrap(),
        ParseErrorKind::AwaitUsingOutsideAsyncFunction,
      );
    }
    let arena = Bump::new();
    let javascript = options(Language::JavaScript, SourceType::Script);
    let result = parse_with_options(source, &arena, javascript);
    if source.contains("await\n") {
      // JavaScript 在换行处插入分号：`await;` 与 `using x = a;` 两条语句。
      assert_eq!(declarations(&result.unwrap()), "using[using x = a;]");
    } else {
      let error = result.unwrap_err();
      assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
      assert_ne!(error.kind, ParseErrorKind::AwaitUsingOutsideAsyncFunction);
    }
  }
}

/// 命名空间的体不是顶层，也不在 await 上下文中（见 `tests/await_expression.rs` 的
/// `typescript_await_in_namespace_bodies`）：`checkGrammarAwaitOrAwaitUsing` 报 TS2852，与文件是否为
/// 模块无关。
#[test]
fn typescript_await_using_in_namespace_bodies() {
  for source in [
    "namespace N { await using x = a; }",
    "namespace N { { await using x = a; } }",
    "namespace N { for (await using x of xs) ; }",
    "namespace A { export namespace B { await using x = a; } }",
    "module M { await using x = a; }",
  ] {
    for (source, source_type) in [
      (source.to_owned(), SourceType::Script),
      (source.to_owned(), SourceType::Module),
      (format!("{source} export {{}};"), SourceType::Script),
    ] {
      assert_error(
        &source,
        options(Language::TypeScript, source_type),
        source.find("await").unwrap(),
        ParseErrorKind::AwaitUsingOutsideAsyncFunction,
      );
    }
  }
  // 文件不是模块时与顶层的 TS2853 一起比较，报最早的一处。
  assert_error(
    "await using y = b; namespace N { await using x = a; }",
    options(Language::TypeScript, SourceType::Script),
    0,
    ParseErrorKind::AwaitUsingAtScriptTopLevel,
  );
  for source_type in [SourceType::Script, SourceType::Module] {
    let arena = Bump::new();
    let source = "namespace N { async function f() { await using x = a; } }";
    parse_with_options(source, &arena, options(Language::TypeScript, source_type))
      .unwrap_or_else(|error| panic!("{source:?}: {error}"));
  }
}

/// TypeScript Script 顶层（含顶层的块与 `for` 头部）的 `await using`：文件不是模块时 tsc
/// `checkGrammarAwaitOrAwaitUsing` 报 TS2853，位置是 `await`。是否为模块见
/// `tsc/internal/ast/parseoptions.go` 的 `isFileProbablyExternalModule`，要看完整个文件，标志可以
/// 在声明之后。
#[test]
fn typescript_await_using_at_script_top_level() {
  let script = options(Language::TypeScript, SourceType::Script);
  for (source, offset) in [
    ("await using x = a;", 0),
    ("for (await using x of xs) ;", 5),
    ("for (await using x = a;;) ;", 5),
    ("{ await using x = a; } await using y = b;", 2),
    // `import a = N.b` 不引用外部模块，命名空间体中的 export 不在顶层，都不使文件成为模块。
    ("import a = N.b; await using x = a;", 16),
    ("namespace N { export const y = 1; } await using x = a;", 36),
  ] {
    assert_error(
      source,
      script,
      offset,
      ParseErrorKind::AwaitUsingAtScriptTopLevel,
    );
  }
  // 先报其他语法错误（tsc 只在没有解析诊断时报 TS2853）。
  assert_error(
    "await using x = a; let let = 1;",
    script,
    23,
    ParseErrorKind::ReservedWordAsIdentifier,
  );
}

/// 文件是模块时接受顶层的 `await using`：tsc 再按 `module`、`target` 选项报 TS2854，取决于选项。
/// 模块标志同 `isFileProbablyExternalModule`。复现 `awaitUsingDeclarations.1.ts` 一类顶层用法。
#[test]
fn typescript_await_using_in_detected_modules() {
  let script = options(Language::TypeScript, SourceType::Script);
  for source in [
    "await using x = a; export {};",
    "export {}; { await using x = a; }",
    "import 'm'; await using x = a;",
    "await using x = a; import type T from 'm';",
    "import b = require('m'); await using x = a;",
    "await using x = a; export import c = N.b;",
    "await using x = a; export interface I {}",
    "await using x = a; export = b;",
    "await using x = a; export default 1;",
    "await using x = a; export * from 'm';",
    "for (await using x of xs) ; f(() => import.meta);",
  ] {
    let arena = Bump::new();
    let ast = parse_with_options(source, &arena, script)
      .unwrap_or_else(|error| panic!("{source:?}: {error}"));
    assert!(declarations(&ast).starts_with("await using["), "{source:?}");
  }
}

/// `await using [a]` 不开始声明（`[` 不在 tsc 的前瞻中），按 `await (using[a])` 解析；
/// AwaitExpression 不是 LeftHandSideExpression，不能作 `=` 的左侧（tsc 报 TS1005）。复现
/// TypeScript main 的 `tsc/testdata/tests/cases/conformance/statements/VariableStatements/usingDeclarations/awaitUsingDeclarations.4.ts`。
#[test]
fn await_using_array_pattern_is_an_assignment_to_await() {
  for language in BOTH {
    let source = "async function f() { await using [a] = null; }";
    assert_error(
      source,
      options(language, SourceType::Script),
      21,
      ParseErrorKind::InvalidAssignmentTarget,
    );
    let source = "{ await using [a] = null; } export {};";
    assert_error(
      source,
      options(language, SourceType::Module),
      2,
      ParseErrorKind::InvalidAssignmentTarget,
    );
  }
}
