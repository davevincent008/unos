//! `switch` 语句：ES2026 §14.12 SwitchStatement 与 CaseBlock，以及相关早期错误：
//! §14.12.1 CaseBlock 的 LexicallyDeclaredNames 查重、§14.8.1/§14.9.1 `break`/`continue` 的目标。
//!
//! 共享语法两种模式共用同一组用例。TypeScript main（`6327ae16673fe527482c24c37814a5b55162395d`）
//! `tsc/internal/parser/parser.go` 的 `parseSwitchStatement`、`parseCaseBlock`、
//! `parseCaseOrDefaultClause` 解析同样的形式；多个 `default` 由 `tsc/internal/checker/checker.go`
//! 的 `checkSwitchStatement` 用 `grammarErrorOnNode` 对第二个报 TS1113；跳转目标由
//! `tsc/internal/checker/grammarchecks.go` 的 `checkGrammarBreakOrContinueStatement` 报告。
//! 重复声明只在 JavaScript 模式检查（tsc 的 TS2451 来自 binder 符号表，见 `parser/scope.rs`）。
//! Test262 用例见
//! https://github.com/tc39/test262/tree/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/statements/switch

use crate::ast::{Ast, NodeData, NodeId, Span};
use crate::{Language, ParseErrorKind, ParseOptions, TokenKind, parse_with_options};
use bumpalo::Bump;

const BOTH: [Language; 2] = [Language::JavaScript, Language::TypeScript];

fn options(language: Language) -> ParseOptions {
  ParseOptions {
    language,
    ..ParseOptions::default()
  }
}

/// 语句树的紧凑写法：`switch` 写成 `switch[判别式]{ 子句 }`，子句写成 `case[测试]: 语句` 或
/// `default: 语句`，其余语句写种类和原文。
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
    NodeData::FunctionDeclaration { body, .. } => format!("function{{ {} }}", list(body)),
    NodeData::SwitchStatement {
      discriminant,
      cases,
    } => format!("switch[{}]{{ {} }}", source(discriminant), list(cases)),
    NodeData::SwitchCase { test, consequent } => {
      let head = match test {
        Some(test) => format!("case[{}]:", source(test)),
        None => "default:".to_owned(),
      };
      if consequent.len == 0 {
        head
      } else {
        format!("{head} {}", list(consequent))
      }
    }
    NodeData::LabeledStatement { body, .. } => format!("label {}", outline(ast, body)),
    NodeData::BlockStatement { body } => format!("{{ {} }}", list(body)),
    NodeData::WhileStatement { body, .. } => format!("while {}", outline(ast, body)),
    NodeData::BreakStatement { .. } => format!("break[{text}]"),
    NodeData::ContinueStatement { .. } => format!("continue[{text}]"),
    NodeData::ExpressionStatement { .. } => format!("expr[{text}]"),
    NodeData::VariableDeclaration { .. } => format!("decl[{text}]"),
    NodeData::EmptyStatement => "empty".to_owned(),
    other => panic!("unexpected statement {other:?}"),
  }
}

fn assert_outline(source: &str, language: Language, expected: &str) {
  let arena = Bump::new();
  let ast = parse_with_options(source, &arena, options(language))
    .unwrap_or_else(|error| panic!("{language:?} {source:?}: {error}"));
  assert_eq!(
    outline(&ast, ast.root()),
    expected,
    "{language:?} {source:?}"
  );
}

fn assert_error(source: &str, language: Language, offset: usize, kind: ParseErrorKind) {
  let arena = Bump::new();
  let error = parse_with_options(source, &arena, options(language))
    .expect_err(&format!("{language:?} {source:?} should be rejected"));
  assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
  assert_eq!(
    (error.offset as usize, error.kind),
    (offset, kind),
    "{language:?} {source:?}"
  );
}

/// `source` 中第一次出现 `needle` 的字节偏移。
fn at(source: &str, needle: &str) -> usize {
  source
    .find(needle)
    .unwrap_or_else(|| panic!("{needle:?} not in {source:?}"))
}

/// `source` 中最后一次出现 `needle` 的字节偏移。
fn last(source: &str, needle: &str) -> usize {
  source
    .rfind(needle)
    .unwrap_or_else(|| panic!("{needle:?} not in {source:?}"))
}

#[test]
fn case_block_shapes() {
  // ES2026 §14.12 CaseBlock：`{ CaseClauses? DefaultClause? CaseClauses? }`，`default` 可以在
  // 任意位置；子句可以省略 StatementList，空子句贯穿到下一个子句。逐个产生式：
  // §14.12 CaseClauses、§14.12 CaseClause、§14.12 DefaultClause。
  for language in BOTH {
    for (source, expected) in [
      ("switch (a) {}", "switch[a]{  }"),
      ("switch (a) { default: }", "switch[a]{ default: }"),
      (
        "switch (a) { case 1: case 2: b(); break; }",
        "switch[a]{ case[1]: case[2]: expr[b();] break[break;] }",
      ),
      (
        "switch (a) { case 1: default: ; case b + c: d }",
        "switch[a]{ case[1]: default: empty case[b + c]: expr[d] }",
      ),
      (
        "switch (a, b) { default: { c } }",
        "switch[a, b]{ default: { expr[c] } }",
      ),
      // 测试表达式是完整的 Expression：逗号和条件运算符都在 `:` 之前结束。
      (
        "switch (a) { case b ? c : d: case e, f: }",
        "switch[a]{ case[b ? c : d]: case[e, f]: }",
      ),
      // `case` 子句之间不需要分号：语句在下一个 `case` 前自动插入分号也不需要换行，
      // 因为 `case` 无法延续表达式。
      (
        "switch (a) { case 1: b\ncase 2: c }",
        "switch[a]{ case[1]: expr[b] case[2]: expr[c] }",
      ),
      (
        "switch (a) { case 1: switch (b) { default: break; } }",
        "switch[a]{ case[1]: switch[b]{ default: break[break;] } }",
      ),
      // 子句中的 `let`、`const` 和 `var` 声明。
      (
        "switch (a) { case 1: let b = 1; const c = 2; var d; }",
        "switch[a]{ case[1]: decl[let b = 1;] decl[const c = 2;] decl[var d;] }",
      ),
      // `switch` 是语句，之后不需要分号。
      ("switch (a) {} b", "switch[a]{  } expr[b]"),
    ] {
      assert_outline(source, language, expected);
    }
  }
}

#[test]
fn spans_cover_keyword_to_last_statement() {
  // SwitchStatement 从 `switch` 到 `}`；SwitchCase 从 `case`/`default` 到最后一条语句，
  // 空子句结束于 `:`。
  let source = "switch (a) { case 1 : b; default:\n }";
  for language in BOTH {
    let arena = Bump::new();
    let ast = parse_with_options(source, &arena, options(language)).unwrap();
    let NodeData::Program { statements } = ast.data(ast.root()) else {
      unreachable!()
    };
    let [statement] = ast.children(statements) else {
      panic!("expected one statement")
    };
    let span = |start: usize, end: usize| Span {
      start: u32::try_from(start).unwrap(),
      end: u32::try_from(end).unwrap(),
    };
    assert_eq!(ast.span(*statement), span(0, source.len()));
    let NodeData::SwitchStatement { cases, .. } = ast.data(*statement) else {
      panic!("expected a switch statement")
    };
    let [case, default] = ast.children(cases) else {
      panic!("expected two clauses")
    };
    assert_eq!(
      ast.span(*case),
      span(at(source, "case"), at(source, ";") + 1)
    );
    assert_eq!(
      ast.span(*default),
      span(at(source, "default"), at(source, ":\n") + 1)
    );
    assert!(matches!(
      ast.data(*default),
      NodeData::SwitchCase { test: None, .. }
    ));
  }
}

#[test]
fn rejects_more_than_one_default_clause() {
  // JavaScript：CaseBlock 至多一个 DefaultClause（ES2026 §14.12）。TypeScript：
  // `checkSwitchStatement` 对第二个 `default` 报 TS1113。
  for language in BOTH {
    for source in [
      "switch (a) { default: default: }",
      "switch (a) { default: b; case 1: c; default: d; }",
    ] {
      assert_error(
        source,
        language,
        last(source, "default"),
        ParseErrorKind::DuplicateDefaultClause,
      );
    }
  }
}

#[test]
fn rejects_malformed_case_blocks() {
  for language in BOTH {
    for (source, offset, kind) in [
      // CaseBlock 中只能出现子句（tsc 的 TS1130 `'case' or 'default' expected`）。
      (
        "switch (a) { b; }",
        13,
        ParseErrorKind::UnexpectedToken {
          expected: TokenKind::Case,
          found: TokenKind::Ident,
        },
      ),
      (
        "switch (a) { ; case 1: }",
        13,
        ParseErrorKind::UnexpectedToken {
          expected: TokenKind::Case,
          found: TokenKind::Semi,
        },
      ),
      (
        "switch (a) { case 1 b }",
        20,
        ParseErrorKind::UnexpectedToken {
          expected: TokenKind::Colon,
          found: TokenKind::Ident,
        },
      ),
      (
        "switch (a) { default b }",
        21,
        ParseErrorKind::UnexpectedToken {
          expected: TokenKind::Colon,
          found: TokenKind::Ident,
        },
      ),
      // `case` 的测试表达式不能省略。
      (
        "switch (a) { case: }",
        17,
        ParseErrorKind::ExpectedExpression,
      ),
      (
        "switch (a) { case 1: b",
        22,
        ParseErrorKind::UnexpectedToken {
          expected: TokenKind::RBrace,
          found: TokenKind::Eof,
        },
      ),
      (
        "switch (a) {",
        12,
        ParseErrorKind::UnexpectedToken {
          expected: TokenKind::Case,
          found: TokenKind::Eof,
        },
      ),
      (
        "switch a {}",
        7,
        ParseErrorKind::UnexpectedToken {
          expected: TokenKind::LParen,
          found: TokenKind::Ident,
        },
      ),
      (
        "switch (a) case 1: ;",
        11,
        ParseErrorKind::UnexpectedToken {
          expected: TokenKind::LBrace,
          found: TokenKind::Case,
        },
      ),
    ] {
      assert_error(source, language, offset, kind);
    }
  }
}

#[test]
fn break_and_continue_inside_switch() {
  // ES2026 §14.9.1：不带标签的 `break` 在 `switch` 内合法；§14.8.1：`continue` 仍需要外层
  // 循环，`switch` 不是 IterationStatement。`a: switch` 的标签可作 `break` 目标，不能作
  // `continue` 目标。
  for language in BOTH {
    for (source, expected) in [
      (
        "switch (a) { case 1: { break; } }",
        "switch[a]{ case[1]: { break[break;] } }",
      ),
      (
        "a: switch (b) { default: break a; }",
        "label switch[b]{ default: break[break a;] }",
      ),
      (
        "while (a) switch (b) { default: continue; }",
        "while switch[b]{ default: continue[continue;] }",
      ),
      (
        "switch (a) { default: while (b) break; }",
        "switch[a]{ default: while break[break;] }",
      ),
    ] {
      assert_outline(source, language, expected);
    }
    for (source, needle, kind) in [
      (
        "switch (a) { default: continue; }",
        "continue",
        ParseErrorKind::ContinueOutsideIteration,
      ),
      (
        "a: switch (b) { default: continue a; }",
        "continue",
        ParseErrorKind::UndefinedContinueTarget,
      ),
      // 判别式和 `switch` 之后都不在 CaseBlock 内。
      (
        "switch (a) {} break;",
        "break",
        ParseErrorKind::BreakOutsideIteration,
      ),
      // 函数边界清空 `switch` 上下文（`in_function`），与循环相同。
      (
        "switch (a) { default: function f() { break; } }",
        "break",
        ParseErrorKind::BreakOutsideIteration,
      ),
      (
        "switch (a) { default: b = function () { break; }; }",
        "break",
        ParseErrorKind::BreakOutsideIteration,
      ),
      (
        "switch (a) { default: b = () => { break; }; }",
        "break",
        ParseErrorKind::BreakOutsideIteration,
      ),
    ] {
      assert_error(source, language, at(source, needle), kind);
    }
  }
}

#[test]
fn case_block_is_one_lexical_scope() {
  // ES2026 §14.12.1 EE#1：CaseBlock 的 LexicallyDeclaredNames 不能有重名；§14.12.1 EE#2：
  // 也不能与它的 VarDeclaredNames 相交；所有子句共享这一个作用域。var 名继续提升到外层。
  // TypeScript 模式接受这些输入（tsc 由 binder 符号表报 TS2451）。
  let redeclaration = |_: &str| ParseErrorKind::Redeclaration;
  for (source, needle) in [
    ("switch (a) { case 0: let b; case 1: let b; }", "b; }"),
    ("switch (a) { case 0: let b; default: var b; }", "b; }"),
    (
      "switch (a) { case 0: var b; default: const b = 1; }",
      "b = 1",
    ),
    ("let b; switch (a) { case 0: var b; }", "b; }"),
    ("switch (a) { case 0: var b; } let b;", "b;"),
  ] {
    let offset = if needle == "b;" {
      last(source, needle)
    } else {
      at(source, needle)
    };
    assert_error(source, Language::JavaScript, offset, redeclaration("b"));
    let arena = Bump::new();
    parse_with_options(source, &arena, options(Language::TypeScript))
      .unwrap_or_else(|error| panic!("TypeScript {source:?}: {error}"));
  }
  // 不同 `switch`、子句内的块与外层同名的词法声明各在自己的作用域中。
  for language in BOTH {
    for source in [
      "let b; switch (a) { case 0: let b; }",
      "switch (a) { case 0: let b; } switch (a) { case 0: let b; }",
      "switch (a) { case 0: { let b; } default: let b; }",
      "switch (a) { case 0: var b; default: var b; }",
    ] {
      let arena = Bump::new();
      parse_with_options(source, &arena, options(language))
        .unwrap_or_else(|error| panic!("{language:?} {source:?}: {error}"));
    }
  }
}

#[test]
fn nesting_depth_counts_switch_statements() {
  // 每层 `switch` 计一层嵌套深度，与表达式、块和其他嵌套语句共用计数：上限为 3 时两层
  // `switch` 加最内层判别式恰好用满。
  for language in BOTH {
    let limited = ParseOptions {
      max_nesting_depth: 3,
      ..options(language)
    };
    let source = "switch (a) { default: switch (b) {} }";
    let arena = Bump::new();
    parse_with_options(source, &arena, limited).unwrap_or_else(|error| panic!("{error}"));
    // 第三层 `switch` 的判别式超出上限。
    let source = "switch (a) { default: switch (b) { default: switch (c) {} } }";
    let arena = Bump::new();
    let error = parse_with_options(source, &arena, limited).unwrap_err();
    assert_eq!(
      (error.offset as usize, error.kind),
      (
        at(source, "c)"),
        ParseErrorKind::NestingTooDeep { limit: 3 }
      ),
      "{source:?}"
    );

    // 远超默认上限的嵌套报告实现上限，不耗尽线程栈。
    let source = "switch (a) { default: ".repeat(100_000);
    let arena = Bump::new();
    let error = parse_with_options(&source, &arena, options(language)).unwrap_err();
    assert!(
      matches!(error.kind, ParseErrorKind::NestingTooDeep { .. }),
      "{error}"
    );
  }
}
