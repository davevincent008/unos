//! `let`、`const` 声明：ES2026 §14.3.1 LexicalDeclaration。TypeScript main
//! （`6327ae16673fe527482c24c37814a5b55162395d`）`tsc/internal/parser/parser.go` 的
//! `parseVariableStatement` 与 `isLetDeclaration` 解析同样的形式，两种模式共用正例。
//! 早期错误见 `early_errors.rs` 的 `lexical_declarations` 模块。

use crate::ast::{Ast, NodeData, NodeId, Span, VariableKind};
use crate::{Language, ParseOptions, SourceType, parse_with_options};
use bumpalo::Bump;

const BOTH: [Language; 2] = [Language::JavaScript, Language::TypeScript];

fn options(language: Language, source_type: SourceType) -> ParseOptions {
  ParseOptions {
    language,
    source_type,
    ..ParseOptions::default()
  }
}

/// 声明的紧凑写法：`kind(name=init, name)`，块写成 `{ … }`，其余语句写成 `stmt`。
fn outline(ast: &Ast<'_, '_>, id: NodeId) -> String {
  let list = |range| {
    ast
      .children(range)
      .iter()
      .map(|&child| outline(ast, child))
      .collect::<Vec<_>>()
      .join(" ")
  };
  match ast.data(id) {
    NodeData::Program { statements } => list(statements),
    NodeData::BlockStatement { body } => format!("{{ {} }}", list(body)),
    NodeData::FunctionDeclaration { body, .. } => format!("function{{ {} }}", list(body)),
    NodeData::VariableDeclaration {
      kind, declarations, ..
    } => {
      let kind = match kind {
        VariableKind::Var => "var",
        VariableKind::Let => "let",
        VariableKind::Const => "const",
        VariableKind::Using | VariableKind::AwaitUsing => panic!("see using_declarations.rs"),
      };
      let declarators = ast
        .children(declarations)
        .iter()
        .map(|&declarator| {
          let NodeData::VariableDeclarator {
            binding,
            initializer,
          } = ast.data(declarator)
          else {
            panic!("expected a declarator");
          };
          let name = ast.source_text(ast.span(binding));
          match initializer {
            Some(init) => format!("{name}={}", ast.source_text(ast.span(init))),
            None => name.to_owned(),
          }
        })
        .collect::<Vec<_>>()
        .join(", ");
      format!("{kind}({declarators})")
    }
    _ => "stmt".to_owned(),
  }
}

fn assert_outline(source: &str, options: ParseOptions, expected: &str) {
  let arena = Bump::new();
  let ast = parse_with_options(source, &arena, options)
    .unwrap_or_else(|error| panic!("{source:?}: {error}"));
  assert_eq!(
    outline(&ast, ast.root()),
    expected,
    "{source:?} {options:?}"
  );
}

#[test]
fn let_and_const_declarations() {
  // ES2026 §14.3.1 LetOrConst、§14.3.1 BindingList 与 §14.3.1 LexicalBinding（初始化可省略）。
  for language in BOTH {
    for source_type in [SourceType::Script, SourceType::Module] {
      let options = options(language, source_type);
      for (source, expected) in [
        ("let a;", "let(a)"),
        ("let a = 1, b, c = a;", "let(a=1, b, c=a)"),
        ("const a = 1;", "const(a=1)"),
        ("const a = 1, b = a + 1;", "const(a=1, b=a + 1)"),
        // `let` 与绑定名之间可以换行（§14.3.1 没有 [no LineTerminator here]）
        ("let\na = 1", "let(a=1)"),
        ("const\na = 1", "const(a=1)"),
        // 自动插入分号
        ("let a\nlet b", "let(a) let(b)"),
        ("{ let a; const b = 1; }", "{ let(a) const(b=1) }"),
        (
          "function f() { let a = 1; { const b = a; } }",
          "function{ let(a=1) { const(b=a) } }",
        ),
        // 不同块中的同名词法声明互不冲突
        (
          "{ let a; } { let a; } let a;",
          "{ let(a) } { let(a) } let(a)",
        ),
        (
          "let a; function f() { let a; }",
          "let(a) function{ let(a) }",
        ),
        ("var a; { let a; }", "var(a) { let(a) }"),
        ("var a; var a; { var a; }", "var(a) var(a) { var(a) }"),
        (
          "function f(a) { var a; { let a; } }",
          "function{ var(a) { let(a) } }",
        ),
      ] {
        assert_outline(source, options, expected);
      }
    }
  }
}

#[test]
fn spans_cover_keyword_and_semicolon() {
  for language in BOTH {
    let arena = Bump::new();
    let source = "let a = 1, b; const c = 2";
    let ast = parse_with_options(source, &arena, options(language, SourceType::Script)).unwrap();
    let NodeData::Program { statements } = ast.data(ast.root()) else {
      panic!("expected a program");
    };
    let [first, second] = ast.children(statements) else {
      panic!("expected two statements");
    };
    assert_eq!(ast.span(*first), Span::new(0, 13));
    // 省略分号时结束于最后一个声明符
    assert_eq!(ast.span(*second), Span::new(14, 25));
    let NodeData::VariableDeclaration {
      kind: VariableKind::Let,
      declarations,
      ..
    } = ast.data(*first)
    else {
      panic!("expected a let declaration");
    };
    let spans: Vec<_> = ast
      .children(declarations)
      .iter()
      .map(|&id| ast.span(id))
      .collect();
    assert_eq!(spans, [Span::new(4, 9), Span::new(11, 12)]);
  }
}

#[test]
fn sloppy_let_and_yield_bindings() {
  // 非严格代码中 `yield`、`static` 等可作词法声明的绑定名；`let` 本身不行（见早期错误）。
  // ES2026 §14.3.1.1 只排除 "let"。
  let options = options(Language::JavaScript, SourceType::Script);
  for (source, expected) in [
    ("let yield = 1;", "let(yield=1)"),
    ("const static = 1;", "const(static=1)"),
    ("let await;", "let(await)"),
  ] {
    assert_outline(source, options, expected);
  }
}

#[test]
fn redeclarations_are_accepted_in_typescript() {
  // tsc 的 TS2451 和 TS2300 由 `tsc/internal/binder/binder.go` 的 `declareSymbolEx` 在符号表上
  // 报告，不是语法诊断，TypeScript 模式接受。
  // https://github.com/microsoft/TypeScript/blob/main/tsc/testdata/tests/cases/compiler/letDeclarations-scopes-duplicates.ts
  // 基线 tsc/testdata/baselines/reference/compiler/letDeclarations-scopes-duplicates.errors.txt
  // 只有 TS2451、TS2300。
  for source_type in [SourceType::Script, SourceType::Module] {
    let options = options(Language::TypeScript, source_type);
    for (source, expected) in [
      ("let a; let a;", "let(a) let(a)"),
      ("let a; var a;", "let(a) var(a)"),
      ("var a; const a = 1;", "var(a) const(a=1)"),
      ("{ let a; { var a; } }", "{ let(a) { var(a) } }"),
      ("function f(a) { let a; }", "function{ let(a) }"),
      (
        "function f() {} function f() {}",
        "function{  } function{  }",
      ),
    ] {
      assert_outline(source, options, expected);
    }
  }
}
