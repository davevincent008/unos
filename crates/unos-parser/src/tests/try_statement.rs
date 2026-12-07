//! `try` 语句：ES2026 §14.15 TryStatement、Catch、Finally，以及 §14.15.1 catch 参数的早期错误。
//!
//! 共享语法两种模式共用同一组用例。TypeScript main（`6327ae16673fe527482c24c37814a5b55162395d`）
//! `tsc/internal/parser/parser.go` 的 `parseTryStatement`、`parseCatchClause` 解析同样的形式，
//! 缺少 `catch` 与 `finally` 时报 TS1472；`tsc/internal/checker/checker.go` 的 `checkCatchClause`
//! 用 `grammarErrorOnNode` 对 catch 块中与参数同名的块级变量报 TS2492，对初始值报 TS1197。
//! catch 块自身的重复声明只在 JavaScript 模式检查（见 `parser/scope.rs`）。
//! Test262 用例见
//! https://github.com/tc39/test262/tree/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/statements/try

use crate::ast::{Ast, NodeData, NodeId, Span};
use crate::{Language, ParseErrorKind, ParseOptions, SourceType, TokenKind, parse_with_options};
use bumpalo::Bump;

const BOTH: [Language; 2] = [Language::JavaScript, Language::TypeScript];

fn options(language: Language) -> ParseOptions {
  ParseOptions {
    language,
    ..ParseOptions::default()
  }
}

/// 语句树的紧凑写法：`try` 写成 `try{ … } catch[参数]{ … } finally{ … }`，省略绑定的 catch 写成
/// `catch{ … }`，其余语句写种类和原文。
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
    NodeData::TryStatement {
      block,
      handler,
      finalizer,
    } => {
      let mut out = format!("try{}", outline(ast, block));
      if let Some(handler) = handler {
        out.push(' ');
        out.push_str(&outline(ast, handler));
      }
      if let Some(finalizer) = finalizer {
        out.push_str(" finally");
        out.push_str(&outline(ast, finalizer));
      }
      out
    }
    NodeData::CatchClause { param, body } => match param {
      Some(param) => format!("catch[{}]{}", source(param), outline(ast, body)),
      None => format!("catch{}", outline(ast, body)),
    },
    NodeData::BlockStatement { body } => format!("{{ {} }}", list(body)),
    NodeData::LabeledStatement { body, .. } => format!("label {}", outline(ast, body)),
    NodeData::WhileStatement { body, .. } => format!("while {}", outline(ast, body)),
    NodeData::IfStatement { consequent, .. } => format!("if {}", outline(ast, consequent)),
    NodeData::BreakStatement { .. } => format!("break[{text}]"),
    NodeData::ContinueStatement { .. } => format!("continue[{text}]"),
    NodeData::ReturnStatement { .. } => format!("return[{text}]"),
    NodeData::ThrowStatement { .. } => format!("throw[{text}]"),
    NodeData::ExpressionStatement { .. } => format!("expr[{text}]"),
    NodeData::VariableDeclaration { .. } => format!("decl[{text}]"),
    other => panic!("unexpected statement {other:?}"),
  }
}

fn parse_ok(source: &str, options: ParseOptions) -> String {
  let arena = Bump::new();
  let ast = parse_with_options(source, &arena, options)
    .unwrap_or_else(|error| panic!("{options:?} {source:?}: {error}"));
  outline(&ast, ast.root())
}

fn assert_outline(source: &str, language: Language, expected: &str) {
  assert_eq!(
    parse_ok(source, options(language)),
    expected,
    "{language:?} {source:?}"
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

/// `source` 中最后一次出现 `needle` 的字节偏移。
fn last(source: &str, needle: &str) -> usize {
  source
    .rfind(needle)
    .unwrap_or_else(|| panic!("{needle:?} not in {source:?}"))
}

#[test]
fn try_statement_shapes() {
  // ES2026 §14.15：`try Block Catch`、`try Block Finally`、`try Block Catch Finally`；
  // Catch 的绑定可以省略（`catch Block`）。
  for language in BOTH {
    for (source, expected) in [
      ("try {} catch (e) {}", "try{  } catch[e]{  }"),
      ("try {} finally {}", "try{  } finally{  }"),
      (
        "try {} catch {} finally {}",
        "try{  } catch{  } finally{  }",
      ),
      (
        "try { a(); } catch (e) { b(e); } finally { c(); }",
        "try{ expr[a();] } catch[e]{ expr[b(e);] } finally{ expr[c();] }",
      ),
      (
        "try { try {} finally {} } catch { try {} catch (e) {} }",
        "try{ try{  } finally{  } } catch{ try{  } catch[e]{  } }",
      ),
      // 块内的声明；`try` 是语句，之后不需要分号。
      (
        "try { let a; var b; } catch (e) { const c = e; } a",
        "try{ decl[let a;] decl[var b;] } catch[e]{ decl[const c = e;] } expr[a]",
      ),
      // 关键字之间可以换行。
      (
        "try\n{}\ncatch\n(\ne\n)\n{}\nfinally\n{}",
        "try{  } catch[e]{  } finally{  }",
      ),
      // 子句位置的 `try`。
      ("if (a) try {} catch {}", "if try{  } catch{  }"),
      ("a: try {} finally {}", "label try{  } finally{  }"),
      (
        "throw a; try {} catch {}",
        "throw[throw a;] try{  } catch{  }",
      ),
    ] {
      assert_outline(source, language, expected);
    }
  }
}

#[test]
fn jumps_inside_try() {
  // `return`、`break`、`continue` 在 try、catch、finally 块中照常按外层函数、循环与标签判断。
  for language in BOTH {
    for (source, expected) in [
      (
        "function f() { try { return 1; } finally { return; } }",
        "function{ try{ return[return 1;] } finally{ return[return;] } }",
      ),
      (
        "while (a) try { break; } catch { continue; }",
        "while try{ break[break;] } catch{ continue[continue;] }",
      ),
      (
        "a: try { break a; } finally {}",
        "label try{ break[break a;] } finally{  }",
      ),
    ] {
      assert_outline(source, language, expected);
    }
    for (source, needle, kind) in [
      (
        "try { break; } catch {}",
        "break",
        ParseErrorKind::BreakOutsideIteration,
      ),
      (
        "try {} catch { continue; }",
        "continue",
        ParseErrorKind::ContinueOutsideIteration,
      ),
      (
        "try {} finally { return; }",
        "return",
        ParseErrorKind::ReturnOutsideFunction,
      ),
    ] {
      assert_error(source, options(language), at(source, needle), kind);
    }
  }
}

#[test]
fn spans_cover_keyword_to_last_block() {
  let source = "try {} catch (e) { a }  finally { }";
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
    let NodeData::TryStatement {
      block,
      handler: Some(handler),
      finalizer: Some(finalizer),
    } = ast.data(*statement)
    else {
      panic!("expected try/catch/finally")
    };
    assert_eq!(
      ast.span(block),
      span(at(source, "{}"), at(source, "{}") + 2)
    );
    // CatchClause 从 `catch` 到块的 `}`。
    assert_eq!(
      ast.span(handler),
      span(at(source, "catch"), at(source, "a }") + 3)
    );
    assert_eq!(ast.span(finalizer), span(last(source, "{ }"), source.len()));
  }
  // 没有 `finally` 时语句结束于 catch 块。
  let source = "try {} catch {} ;";
  let arena = Bump::new();
  let ast = parse_with_options(source, &arena, options(Language::JavaScript)).unwrap();
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    unreachable!()
  };
  assert_eq!(
    ast.span(ast.children(statements)[0]).end as usize,
    at(source, " ;")
  );
}

#[test]
fn rejects_malformed_try_statements() {
  for language in BOTH {
    for (source, offset, kind) in [
      // `try` 块之后必须有 `catch` 或 `finally`（tsc 的 TS1472）。
      ("try {}", 6, ParseErrorKind::MissingCatchOrFinally),
      ("try {} a", 7, ParseErrorKind::MissingCatchOrFinally),
      ("try {}; catch {}", 6, ParseErrorKind::MissingCatchOrFinally),
      // 三处都必须是块。
      (
        "try ; catch {}",
        4,
        ParseErrorKind::UnexpectedToken {
          expected: TokenKind::LBrace,
          found: TokenKind::Semi,
        },
      ),
      (
        "try {} catch (e) a;",
        17,
        ParseErrorKind::UnexpectedToken {
          expected: TokenKind::LBrace,
          found: TokenKind::Ident,
        },
      ),
      (
        "try {} finally a;",
        15,
        ParseErrorKind::UnexpectedToken {
          expected: TokenKind::LBrace,
          found: TokenKind::Ident,
        },
      ),
      // CatchParameter 不能省略，也不能带初始值（JS 文法；tsc 的 TS1197）。
      (
        "try {} catch () {}",
        14,
        ParseErrorKind::UnexpectedToken {
          expected: TokenKind::Ident,
          found: TokenKind::RParen,
        },
      ),
      (
        "try {} catch (e = 1) {}",
        16,
        ParseErrorKind::UnexpectedToken {
          expected: TokenKind::RParen,
          found: TokenKind::Equal,
        },
      ),
      (
        "try {} catch (e, f) {}",
        15,
        ParseErrorKind::UnexpectedToken {
          expected: TokenKind::RParen,
          found: TokenKind::Comma,
        },
      ),
      // 一个 `try` 至多一个 `catch`、一个 `finally`。
      (
        "try {} catch {} catch {}",
        16,
        ParseErrorKind::ReservedWordAsIdentifier {
          name: "catch".to_owned(),
        },
      ),
      (
        "try {} finally {} finally {}",
        18,
        ParseErrorKind::ReservedWordAsIdentifier {
          name: "finally".to_owned(),
        },
      ),
      (
        "try {} finally {} catch {}",
        18,
        ParseErrorKind::ReservedWordAsIdentifier {
          name: "catch".to_owned(),
        },
      ),
      (
        "try {",
        5,
        ParseErrorKind::UnexpectedToken {
          expected: TokenKind::RBrace,
          found: TokenKind::Eof,
        },
      ),
    ] {
      assert_error(source, options(language), offset, kind);
    }
  }
}

#[test]
fn catch_parameter_is_a_binding_identifier() {
  // CatchParameter 是 BindingIdentifier：严格代码中不能是 `eval`、`arguments`（ES2026
  // §13.1.1），也不能是保留字。非严格 Script 中 `eval` 合法。
  let module = ParseOptions {
    source_type: SourceType::Module,
    ..options(Language::JavaScript)
  };
  for (source, options) in [
    ("try {} catch (eval) {}", module),
    ("try {} catch (arguments) {}", module),
    (
      "try {} catch (eval) {}",
      self::options(Language::TypeScript),
    ),
  ] {
    let name = &source[14..source.len() - 4];
    assert_error(
      source,
      options,
      14,
      ParseErrorKind::RestrictedBindingIdentifier {
        name: name.to_owned(),
      },
    );
  }
  for language in BOTH {
    assert_error(
      "try {} catch (if) {}",
      options(language),
      14,
      ParseErrorKind::ReservedWordAsIdentifier {
        name: "if".to_owned(),
      },
    );
  }
  assert_eq!(
    parse_ok("try {} catch (eval) {}", options(Language::JavaScript)),
    "try{  } catch[eval]{  }"
  );
}

#[test]
fn catch_parameter_conflicts_with_block_lexical_names() {
  // ES2026 §14.15.1：catch 参数不能出现在 catch 块的 LexicallyDeclaredNames 中。tsc 的
  // `checkCatchClause` 对块 locals 中同名的块级变量报 TS2492，两种模式都是语法错误，位置是
  // 块中的绑定名；名称按解码后的值比较。
  let redeclaration = |name: &str| ParseErrorKind::Redeclaration {
    name: name.to_owned(),
  };
  for language in BOTH {
    for source in [
      "try {} catch (e) { let e; }",
      "try {} catch (e) { const a = 1, e = 2; }",
      "try {} catch (e) { a; let e = 1; }",
      "try {} catch (\\u0065) { let e; }",
    ] {
      assert_error(
        source,
        options(language),
        last(source, "e"),
        redeclaration("e"),
      );
    }
  }
  // 参数名超过 `SHORT_NAME_LIST` 个时按名称散列排序后二分查找（TS 模式走这条检查）。
  let names: Vec<String> = (0..20).map(|i| format!("e{i}")).collect();
  let source = format!(
    "try {{}} catch ({{ {} }}) {{ let a, e13; }}",
    names.join(", ")
  );
  for language in BOTH {
    assert_error(
      &source,
      options(language),
      last(&source, "e13"),
      redeclaration("e13"),
    );
  }
  // 块内自身的重复声明仍只在 JavaScript 模式报告。
  let source = "try {} catch (e) { let a; let a; }";
  assert_error(
    source,
    options(Language::JavaScript),
    last(source, "a"),
    redeclaration("a"),
  );
  parse_ok(source, options(Language::TypeScript));
  // 与参数的冲突优先于块内其他冲突。
  let source = "try {} catch (e) { let a; let a; let e; }";
  for language in BOTH {
    assert_error(
      source,
      options(language),
      last(source, "e"),
      redeclaration("e"),
    );
  }
  // 内层块、省略绑定的 catch、try 与 finally 块中的同名词法声明都不冲突。
  for language in BOTH {
    for source in [
      "try {} catch (e) { { let e; } }",
      "try {} catch { let e; }",
      "try { let e; } catch (e) {} finally { let e; }",
      "let e; try {} catch (e) {}",
      "try {} catch (e) {} let e;",
      "try {} catch (e) { let f; }",
    ] {
      parse_ok(source, options(language));
    }
  }
}

#[test]
fn catch_scope_hoists_var_names() {
  // catch 块中的 var 名提升到外层，参与外层的重复声明检查（JavaScript）；参数不提升。
  let source = "let a; try {} catch (e) { var a; }";
  assert_error(
    source,
    options(Language::JavaScript),
    last(source, "a"),
    ParseErrorKind::Redeclaration {
      name: "a".to_owned(),
    },
  );
  parse_ok(source, options(Language::TypeScript));
}

#[test]
fn annex_b_var_redeclaring_catch_parameter() {
  // ES2026 §14.15.1 的 normative-optional 条款与 Annex B.3.4 VariableStatements in Catch Blocks：
  // 支持该特性的宿主（Web 浏览器）中，catch 块的 VarDeclaredNames（含内层块与 for 头部的 `var`）
  // 可以与 BindingIdentifier 形式的参数同名，不限严格性与 Module；ES2026 不再排除 for-of。
  // tsc 不对此报语法诊断。
  // https://github.com/tc39/test262/tree/2e58f87d8350ad51224617a041c6e041d52f8444/test/annexB/language/statements/try
  let module = ParseOptions {
    source_type: SourceType::Module,
    ..options(Language::JavaScript)
  };
  for source in [
    "try {} catch (e) { var e; }",
    "try {} catch (e) { var a, e = 1; }",
    "try {} catch (e) { var e; { var e; } }",
    "try {} catch (e) { if (a) var e; }",
    "try {} catch (e) { for (var e;;) ; }",
    "try {} catch (e) { for (var e in a) ; }",
    "try {} catch (e) { for (var e of a) ; }",
    "function f() { try {} catch (e) { var e; } }",
    "'use strict'; try {} catch (e) { var e; }",
    // var 名照常提升，与外层的 var 同名不冲突。
    "var e; try {} catch (e) { var e; }",
  ] {
    for options in [
      options(Language::JavaScript),
      module,
      options(Language::TypeScript),
    ] {
      let arena = Bump::new();
      if let Err(error) = parse_with_options(source, &arena, options) {
        panic!("{options:?} {source:?}: {error}");
      }
    }
  }
  assert_outline(
    "try {} catch (e) { var e = 1; }",
    Language::JavaScript,
    "try{  } catch[e]{ decl[var e = 1;] }",
  );
  // 放宽只针对参数本身：提升到外层的 var 名仍与外层词法名冲突。
  let source = "let e; try {} catch (e) { var e; }";
  assert_error(
    source,
    options(Language::JavaScript),
    last(source, "e"),
    ParseErrorKind::Redeclaration {
      name: "e".to_owned(),
    },
  );
}

#[test]
fn nesting_depth_counts_try_statements() {
  // 每层 `try` 计一层，它的块再计一层，与表达式、块和其他嵌套语句共用计数：上限为 4 时两层
  // `try` 恰好用满。
  for language in BOTH {
    let limited = ParseOptions {
      max_nesting_depth: 4,
      ..options(language)
    };
    let source = "try { try {} finally {} } catch (e) {}";
    parse_ok(source, limited);
    let source = "try { try { a } finally {} } catch (e) {}";
    assert_error_kind(source, limited, at(source, "a }"));
    let source = "try {} catch (e) { try {} catch { a } }";
    assert_error_kind(source, limited, at(source, "a }"));

    // 远超默认上限的嵌套报告实现上限，不耗尽线程栈。
    for prefix in ["try { ", "try {} catch (e) { ", "try {} finally { "] {
      let source = prefix.repeat(100_000);
      let arena = Bump::new();
      let error = parse_with_options(&source, &arena, options(language)).unwrap_err();
      assert!(
        matches!(error.kind, ParseErrorKind::NestingTooDeep { .. }),
        "{error}"
      );
    }
  }
}

fn assert_error_kind(source: &str, options: ParseOptions, offset: usize) {
  let arena = Bump::new();
  let error = parse_with_options(source, &arena, options).unwrap_err();
  assert_eq!(
    (error.offset, error.kind),
    (
      offset,
      ParseErrorKind::NestingTooDeep {
        limit: options.max_nesting_depth
      }
    ),
    "{source:?}"
  );
}
