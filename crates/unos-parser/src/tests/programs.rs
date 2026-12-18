use crate::ast::{FunctionFlags, NodeData, Span, UpdateOp, VariableKind};
use crate::parser::{
  Language, ParseErrorKind, ParseOptions, SourceType, parse, parse_with_options,
};
use bumpalo::Bump;

#[test]
fn parses_example() {
  let arena = Bump::new();
  let ast = parse("function a(a, b) { var c = a + b; return c;}", &arena).unwrap();
  assert_eq!(ast.node_count(), 13);

  let NodeData::Program { statements } = ast.data(ast.root()) else {
    panic!("program expected");
  };

  let functions = ast.children(statements);
  assert_eq!(functions.len(), 1);

  let NodeData::FunctionDeclaration {
    name: Some(name),
    parameters,
    body,
    flags: FunctionFlags::NONE,
  } = ast.data(functions[0])
  else {
    panic!("function expected");
  };

  let NodeData::Identifier { text } = ast.data(name) else {
    panic!("identifier expected");
  };

  assert_eq!(ast.text(text), "a");
  assert_eq!(ast.children(parameters).len(), 2);
  assert_eq!(ast.children(body).len(), 2);
  let bytes = ast.to_wire_bytes().unwrap();
  assert_eq!(&bytes[..4], b"RYA1");
  assert_eq!(bytes.len(), 24 + 13 * 36 + 6 * 4);
}

#[test]
fn nested_lists_do_not_overlap() {
  // Every child list shares Parser::scratch.list. Release comparison with 006f6b3
  // on arm64, Rust 1.100.0, built and linked as in expressions.rs. Each input is
  // repeated 20,000 times and parsed in a fresh arena; median of three run medians
  // (5 warmups, 30 samples per run), before → after:
  // "var a = b + c * d;\n" JS 4.227 → 4.184 ms, TS 4.231 → 4.205 ms;
  // "var a = 1, b = 2, c = 3;\n" 5.735 → 5.680 ms;
  // "function f(a, b) { var x = a, y = b; return x; }\n" 10.087 → 9.541 ms;
  // "interface P { a: string; b: number }\n" (TS) 6.426 → 6.173 ms.
  // With the arena pre-sized, a counting global allocator sees the parser's own
  // heap allocations drop from 40,015 to 14 on the function input and from 20,014
  // to 14 on the interface input; the 14 grow the shared stack to 20,000 entries.
  // A fresh Vec per var list measured 6.349 ms with 40,014 allocations on the
  // var-list input. A single-declarator fast path stayed within noise, so var
  // lists always use the stack. Wire output was byte-identical in every variant.
  let arena = Bump::new();
  let ast = parse(
    "function f(a,b) { var x = a+b, y; return x; } function g() { var p, q = 'ok'; return q; } var z = 1, w;",
    &arena,
  )
  .unwrap();

  let NodeData::Program { statements } = ast.data(ast.root()) else {
    panic!("program expected");
  };
  let [f, g, top_level] = ast.children(statements) else {
    panic!("two functions and a variable declaration expected");
  };

  let NodeData::FunctionDeclaration {
    parameters, body, ..
  } = ast.data(*f)
  else {
    panic!("function expected");
  };

  let [a, b] = ast.children(parameters) else {
    panic!("two parameters expected");
  };
  assert_eq!(ast.source_text(ast.span(*a)), "a");
  assert_eq!(ast.source_text(ast.span(*b)), "b");
  let [declaration, return_statement] = ast.children(body) else {
    panic!("declaration and return expected");
  };
  let NodeData::VariableDeclaration { declarations, .. } = ast.data(*declaration) else {
    panic!("variable declaration expected");
  };
  let [x, y] = ast.children(declarations) else {
    panic!("two declarators expected");
  };
  assert_eq!(ast.source_text(ast.span(*x)), "x = a+b");
  assert_eq!(ast.source_text(ast.span(*y)), "y");
  assert!(matches!(
    ast.data(*return_statement),
    NodeData::ReturnStatement { .. }
  ));

  let NodeData::FunctionDeclaration { body, .. } = ast.data(*g) else {
    panic!("function expected");
  };
  let [declaration, _] = ast.children(body) else {
    panic!("declaration and return expected");
  };
  let NodeData::VariableDeclaration { declarations, .. } = ast.data(*declaration) else {
    panic!("variable declaration expected");
  };
  let [p, q] = ast.children(declarations) else {
    panic!("two declarators expected");
  };
  assert_eq!(ast.source_text(ast.span(*p)), "p");
  assert_eq!(ast.source_text(ast.span(*q)), "q = 'ok'");

  let NodeData::VariableDeclaration { declarations, .. } = ast.data(*top_level) else {
    panic!("variable declaration expected");
  };
  let [z, w] = ast.children(declarations) else {
    panic!("two declarators expected");
  };
  assert_eq!(ast.source_text(ast.span(*z)), "z = 1");
  assert_eq!(ast.source_text(ast.span(*w)), "w");
}

#[test]
fn rejected_invalid_source() {
  let arena = Bump::new();
  assert!(parse("function f( { return x; }", &arena).is_err());
  assert!(parse("function f() { return x;", &arena).is_err());
}

#[test]
fn parses_top_level_declarations_in_source_order() {
  let source = "var age = 18; function f() { return 1; } var next = 19;";
  let arena = Bump::new();
  let ast = parse(source, &arena).unwrap();

  let NodeData::Program { statements } = ast.data(ast.root()) else {
    panic!("program expected");
  };
  let [first_var, function, last_var] = ast.children(statements) else {
    panic!("three top-level declarations expected");
  };

  let (name, Some(initializer)) = super::only_var_declarator(&ast, *first_var) else {
    panic!("variable initializer expected");
  };
  let NodeData::Identifier { text } = ast.data(name) else {
    panic!("variable name expected");
  };
  assert_eq!(ast.text(text), "age");
  assert_eq!(
    ast.data(initializer),
    NodeData::NumberLiteral { value: 18.0 }
  );
  assert_eq!(ast.span(*first_var), Span::new(0, "var age = 18;".len()));
  assert!(matches!(
    ast.data(*function),
    NodeData::FunctionDeclaration { .. }
  ));
  assert!(matches!(
    ast.data(*last_var),
    NodeData::VariableDeclaration { .. }
  ));
}

#[test]
fn parses_var_lists_and_optional_initializers_in_both_modes() {
  // Release comparison with 3e62451 on arm64, Rust 1.100.0. Build both with
  // `cargo build --release --locked -p unos-parser` and link the same `rustc -O`
  // harness as in expressions.rs. Parse "var a = b + c * d;\n".repeat(20_000)
  // in a fresh arena and time wire encoding separately. Median of three run
  // medians (5 warmups, 30 samples per run): JS parse 3.966 → 4.073 ms, wire
  // 0.571 → 0.661 ms. TS parse 3.964 → 4.069 ms, wire 0.570 → 0.660 ms.
  // Output grew from 5,120,060 to 5,920,060 bytes, one record and child ID per var.
  // The regression is accepted: the extra VariableDeclarator record and child ID
  // are inherent to the ESTree shape, which multiple declarators, type
  // annotations, and binding patterns all build on.
  //
  // ES2026 §14.3.2 VariableStatement, §14.3.2 VariableDeclarationList and §14.3.2 VariableDeclaration
  // (initializer optional). Test262 covers a list with mixed initializers:
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/statements/variable/S12.2_A1.js
  // TypeScript main: tsc/internal/parser/parser.go (parseVariableDeclarationList, parseInitializer),
  // conformance/parser/ecmascript5/VariableDeclarations/parserVariableDeclaration9.ts and 11.ts.
  let group = concat!(
    "var 变量 /* 前 */\n, /* 后 */ ",
    r"b = (1 + 2), \u0063 = ++b;",
  );
  let source = format!("var first; {group}");

  for language in [Language::JavaScript, Language::TypeScript] {
    let arena = Bump::new();
    let options = ParseOptions {
      language,
      ..ParseOptions::default()
    };
    let ast = parse_with_options(&source, &arena, options).unwrap();
    let NodeData::Program { statements } = ast.data(ast.root()) else {
      panic!("program expected");
    };
    let [single, list] = ast.children(statements) else {
      panic!("two variable statements expected");
    };
    let (binding, initializer) = super::only_var_declarator(&ast, *single);
    assert_eq!(ast.source_text(ast.span(binding)), "first");
    assert_eq!(initializer, None);
    assert_eq!(ast.source_text(ast.span(*single)), "var first;");

    let NodeData::VariableDeclaration {
      kind: VariableKind::Var,
      declarations,
      ..
    } = ast.data(*list)
    else {
      panic!("var declaration expected");
    };
    assert_eq!(ast.source_text(ast.span(*list)), group);
    let declarators = ast.children(declarations);
    assert_eq!(declarators.len(), 3);

    for (&declarator, (raw_binding, name, raw_declarator, expression)) in declarators.iter().zip([
      ("变量", "变量", "变量", None),
      ("b", "b", "b = (1 + 2)", Some("(1 + 2)")),
      (r"\u0063", "c", r"\u0063 = ++b", Some("++b")),
    ]) {
      let NodeData::VariableDeclarator {
        binding,
        initializer,
      } = ast.data(declarator)
      else {
        panic!("variable declarator expected");
      };
      let NodeData::Identifier { text } = ast.data(binding) else {
        panic!("binding identifier expected");
      };
      assert_eq!(ast.text(text), name);
      let start = "var first; ".len() + group.find(raw_binding).unwrap();
      assert_eq!(
        ast.span(binding),
        Span::new(start, start + raw_binding.len())
      );
      assert_eq!(
        ast.span(declarator),
        Span::new(start, start + raw_declarator.len())
      );
      assert_eq!(
        initializer.map(|id| ast.source_text(ast.span(id))),
        expression
      );
    }

    let NodeData::VariableDeclarator {
      initializer: Some(initializer),
      ..
    } = ast.data(declarators[2])
    else {
      panic!("variable initializer expected");
    };
    assert!(matches!(
      ast.data(initializer),
      NodeData::UpdateExpression {
        operator: UpdateOp::PrefixIncrement,
        ..
      }
    ));
  }
}

#[test]
fn long_var_list_does_not_use_expression_nesting_depth() {
  // ES2026 §14.3.2. List length does not increase initializer nesting.
  let count = 10_000;
  let source = format!("var {}last=2;", "x=1,".repeat(count - 1));
  let arena = Bump::new();
  let options = ParseOptions {
    max_nesting_depth: 1,
    ..ParseOptions::default()
  };
  let ast = parse_with_options(&source, &arena, options).unwrap();
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    panic!("program expected");
  };
  let [statement] = ast.children(statements) else {
    panic!("one variable declaration expected");
  };
  let NodeData::VariableDeclaration { declarations, .. } = ast.data(*statement) else {
    panic!("variable declaration expected");
  };
  let declarators = ast.children(declarations);
  assert_eq!(declarators.len(), count);
  assert_eq!(ast.source_text(ast.span(declarators[0])), "x=1");
  assert_eq!(ast.source_text(ast.span(declarators[count - 1])), "last=2");
}

#[test]
fn rejects_return_outside_a_function() {
  let arena = Bump::new();
  let Err(error) = parse("return 18;", &arena) else {
    panic!("top-level return must be rejected");
  };
  assert_eq!(error.offset, 0);
  assert_eq!(error.kind, ParseErrorKind::ReturnOutsideFunction);
}

#[test]
fn trivia_integration() {
  for source in [
    "#!/usr/bin/env node\r\n/*开头*/var 变量\u{00A0}=1;//尾注释",
    "function f() { return/*无换行*/1; }",
    "function f() { return 1/*\n*/+2; }",
    "function f() { var x = 1;\nreturn x; }",
    "/*只有注释*/",
  ] {
    let arena = Bump::new();
    let ast = parse(source, &arena).unwrap();
    assert_eq!(ast.span(ast.root()), Span::new(0, source.len()));
  }
}

#[test]
fn parses_return_without_argument_in_both_modes() {
  // ES2026 §14.10 ReturnStatement : return ; — the argument is optional.
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/statements/return/S12.9_A3.js
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/statements/return/S12.9_A5.js
  // TypeScript main: tsc/internal/parser/parser.go (parseReturnStatement).
  let source = "function f(a) { return; return/*注*/; return a; }";
  for language in [Language::JavaScript, Language::TypeScript] {
    let arena = Bump::new();
    let options = ParseOptions {
      language,
      ..ParseOptions::default()
    };
    let ast = parse_with_options(source, &arena, options).unwrap();
    let NodeData::Program { statements } = ast.data(ast.root()) else {
      panic!("program expected");
    };
    let [function] = ast.children(statements) else {
      panic!("one function expected");
    };
    let NodeData::FunctionDeclaration { body, .. } = ast.data(*function) else {
      panic!("function expected");
    };
    let returns: Vec<_> = ast
      .children(body)
      .iter()
      .map(|&id| {
        let NodeData::ReturnStatement { argument } = ast.data(id) else {
          panic!("return statement expected");
        };
        (
          ast.source_text(ast.span(id)),
          argument.map(|argument| ast.source_text(ast.span(argument))),
        )
      })
      .collect();
    assert_eq!(
      returns,
      [
        ("return;", None),
        ("return/*注*/;", None),
        ("return a;", Some("a")),
      ]
    );
  }
}

#[test]
fn script_and_module_bodies() {
  // ES2026 §16.1 Script 的 §16.1 ScriptBody 可以省略；§16.2 Module 的 §16.2 ModuleBody 同样可以
  // 省略，§16.2 ModuleItemList 中的 §16.2 ModuleItem 是 ImportDeclaration、ExportDeclaration 或
  // StatementListItem。两者都按源码顺序成为 Program 的语句。
  for (source, source_type, items) in [
    ("", SourceType::Script, &[][..]),
    ("", SourceType::Module, &[][..]),
    (
      "var a; function f() {}",
      SourceType::Script,
      &["var a;", "function f() {}"][..],
    ),
    (
      "import a from 'm'; export { b }; let b;",
      SourceType::Module,
      &["import a from 'm';", "export { b };", "let b;"][..],
    ),
  ] {
    let options = ParseOptions {
      language: Language::JavaScript,
      source_type,
      ..ParseOptions::default()
    };
    let arena = Bump::new();
    let ast = parse_with_options(source, &arena, options)
      .unwrap_or_else(|error| panic!("{source:?}: {error}"));
    let NodeData::Program { statements } = ast.data(ast.root()) else {
      panic!("program expected");
    };
    let texts: Vec<_> = ast
      .children(statements)
      .iter()
      .map(|&id| ast.source_text(ast.span(id)))
      .collect();
    assert_eq!(texts, items, "{source:?}");
  }
}

#[test]
fn script_early_errors() {
  // ES2026 §16.1.1：Script 与 ScriptBody 的早期错误，逐条一例。EE#3、EE#4、EE#8 中“直接 eval
  // 的代码除外”不适用：解析器没有 eval 代码这一目标。对照：块中的同名词法声明、重复的 var、
  // 函数中的 `new.target`、有目标的跳转、并列的同名标签与 class 中声明的私有名都合法。
  use ParseErrorKind::{
    DuplicateLabel, NewTargetOutsideFunction, PrivateNameOutsideClass, Redeclaration,
    SuperCallNotAllowed, SuperPropertyNotAllowed, UndefinedBreakTarget, UndefinedContinueTarget,
  };
  let cases = [
    // §16.1.1 EE#1
    ("let a; let a = 1;", "a = 1", Redeclaration),
    // §16.1.1 EE#1
    ("let a; class a {}", "a {}", Redeclaration),
    // §16.1.1 EE#2
    ("let a; var a = 1;", "a = 1", Redeclaration),
    // §16.1.1 EE#2
    ("var a; { let b; } const a = 1;", "a = 1", Redeclaration),
    // §16.1.1 EE#3
    ("super.x;", "super", SuperPropertyNotAllowed),
    // §16.1.1 EE#3
    ("super();", "super", SuperCallNotAllowed),
    // §16.1.1 EE#4
    ("new.target;", "new", NewTargetOutsideFunction),
    // §16.1.1 EE#5
    ("a: a: ;", "a: ;", DuplicateLabel),
    // §16.1.1 EE#6
    ("break a;", "break", UndefinedBreakTarget),
    // §16.1.1 EE#7
    ("a: { continue a; }", "continue", UndefinedContinueTarget),
    // §16.1.1 EE#8
    ("this.#x;", "#x", PrivateNameOutsideClass),
  ];
  super::assert_javascript_early_errors(
    &cases,
    &[
      "let a; { let a; }",
      "var a; var a;",
      "function f() { new.target; }",
      "a: { break a; }",
      "a: ; a: ;",
      "class C { #x; m() { this.#x; } }",
    ],
  );
}
