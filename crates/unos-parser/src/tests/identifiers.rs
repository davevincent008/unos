use super::parse_js;
use crate::ast::{NodeData, Span, TextRef};
use crate::parser::parse;
use bumpalo::Bump;

#[test]
fn decoded_identifier() {
  // ES2026 §13.1 BindingIdentifier（函数名）与 §13.1 IdentifierReference（`return` 的操作数），
  // 都按解码后的 StringValue 取名；含转义的名称仍是 §13.1 Identifier。
  let arena = Bump::new();
  let ast = parse(r"function \u0061() { return \u0061; }", &arena).unwrap();

  let NodeData::Program { statements } = ast.data(ast.root()) else {
    panic!("program expected");
  };
  let NodeData::FunctionDeclaration {
    name: Some(name), ..
  } = ast.data(ast.children(statements)[0])
  else {
    panic!("function expected");
  };
  let NodeData::Identifier { text } = ast.data(name) else {
    panic!("identifier expected");
  };

  assert_eq!(ast.text(text), "a");
  assert!(matches!(text, TextRef::Pool { .. }));
}

#[test]
fn rejects_invalid_binding_identifier_start() {
  // Parser integration of the IdentifierStart early error (ES2026 12.7.1),
  // enforced during lexing after decoding the Unicode escape.
  let source = r"var \u0030x = 1;";
  let arena = Bump::new();
  let Err(error) = parse(source, &arena) else {
    panic!("accepted {source}");
  };
  assert_eq!(error.offset, 4);
  assert_eq!(
    error.kind,
    crate::ParseErrorKind::InvalidIdentifierStart { character: '0' }
  );
}

#[test]
fn unicode_values_sources_and_spans() {
  // ES2026 §12.7.1、§13.1.2：解码名称，但保留原始源码的字节范围。
  for (raw, expected) in [
    ("变量", "变量"),
    (r"\u53D8\u91CF", "变量"),
    (r"\u{53D8}\u{91CF}", "变量"),
    ("𐐀", "𐐀"),
    (r"\u{10400}", "𐐀"),
    ("é", "é"),
    (r"e\u0301", "e\u{0301}"),
    (r"\u{000000000061}", "a"),
    // 转义之间、首尾的原文整段拷贝；相邻转义之间没有原文。
    (r"ab中c\u{64}", "ab中cd"),
    (r"\u0061bc\u0064", "abcd"),
    (r"\u0061\u0062", "ab"),
    (r"a\u0062中", "ab中"),
  ] {
    let prefix = "/*中文*/ var ";
    let source = format!("{prefix}{raw} = 1;");
    let arena = Bump::new();
    let ast = parse(&source, &arena).unwrap();

    let NodeData::Program { statements } = ast.data(ast.root()) else {
      panic!("program expected");
    };
    let (name, _) = super::only_var_declarator(&ast, ast.children(statements)[0]);
    let NodeData::Identifier { text } = ast.data(name) else {
      panic!("binding name expected");
    };

    assert_eq!(ast.text(text), expected, "{raw}");
    assert_eq!(matches!(text, TextRef::Pool { .. }), raw.contains('\\'));
    assert_eq!(
      ast.span(name),
      Span::new(prefix.len(), prefix.len() + raw.len())
    );
    assert_eq!(ast.source_text(ast.span(name)), raw);
  }
}

#[test]
fn sloppy_context_names_work_in_all_existing_positions() {
  // ES2026 §13.1.1：这些名字在当前非严格、非 async/generator 子集中允许。
  for raw in [
    "await",
    "yield",
    "let",
    "static",
    "implements",
    "interface",
    "package",
    "private",
    "protected",
    "public",
    "eval",
    "arguments",
    "async",
    "as",
    "from",
    "get",
    "meta",
    "of",
    "set",
    "target",
    r"\u0061wait",
    r"yi\u0065ld",
    r"l\u0065t",
  ] {
    let source = format!("function {raw}({raw}) {{ var {raw} = 1; return {raw}; }}");
    let arena = Bump::new();
    let ast = parse_js(&source, &arena).unwrap();
    let expected = match raw {
      r"\u0061wait" => "await",
      r"yi\u0065ld" => "yield",
      r"l\u0065t" => "let",
      _ => raw,
    };
    let names: Vec<_> = ast
      .node_data()
      .iter()
      .filter_map(|data| match data {
        NodeData::Identifier { text } => Some(ast.text(*text)),
        _ => None,
      })
      .collect();
    assert_eq!(names, vec![expected; 4], "{source}");
  }
}

#[test]
fn identifier_early_errors() {
  use crate::{Language, ParseErrorKind, ParseOptions, SourceType, parse_with_options};
  use ParseErrorKind::{ReservedWordAsIdentifier as Reserved, RestrictedBindingIdentifier};

  let script = ParseOptions {
    language: Language::JavaScript,
    ..ParseOptions::default()
  };
  let module = ParseOptions {
    source_type: SourceType::Module,
    ..script
  };
  // 每行：源码、诊断所在的名称、诊断种类、上下文；最后一列是去掉该上下文后的对照源码（非严格
  // Script、外层不在 `[Yield]`/`[Await]` 中），必须被接受，用来确认命中的是这一条规则。
  let cases: &[(&str, &str, ParseErrorKind, ParseOptions, Option<&str>)] = &[
    // ES2026 §13.1.1 EE#1：严格代码中 `eval`、`arguments` 不能作 BindingIdentifier。
    (
      r#""use strict"; var eval;"#,
      "eval",
      RestrictedBindingIdentifier,
      script,
      Some("var eval;"),
    ),
    (
      r#""use strict"; function f(arguments) {}"#,
      "arguments",
      RestrictedBindingIdentifier,
      script,
      Some("function f(arguments) {}"),
    ),
    // §13.1.1 EE#2：严格代码中的 `yield`，分别作 BindingIdentifier、IdentifierReference、LabelIdentifier。
    (
      r#""use strict"; var yield;"#,
      "yield",
      Reserved,
      script,
      Some("var yield;"),
    ),
    (
      r#""use strict"; f(yield);"#,
      "yield",
      Reserved,
      script,
      Some("f(yield);"),
    ),
    (
      r#""use strict"; yield: ;"#,
      "yield",
      Reserved,
      script,
      Some("yield: ;"),
    ),
    // §13.1.1 EE#3：Module 中的 `await`（作引用时是 AwaitExpression，不经过本规则）。
    ("var await;", "await", Reserved, module, Some("var await;")),
    ("await: ;", "await", Reserved, module, Some("await: ;")),
    // §13.1.1 EE#4：`[+Yield]` 中的 BindingIdentifier : yield。
    (
      "function* g(yield) {}",
      "yield",
      Reserved,
      script,
      Some("function g(yield) {}"),
    ),
    // §13.1.1 EE#5：`[+Await]` 中的 BindingIdentifier : await。
    (
      "async function f(await) {}",
      "await",
      Reserved,
      script,
      Some("function f(await) {}"),
    ),
    // §13.1.1 EE#6：`[+Yield]` 中 StringValue 为 "yield" 的 Identifier（含转义，不是 `yield` 关键字）。
    (
      r"function* g() { var yi\u0065ld; }",
      "yi",
      Reserved,
      script,
      Some(r"function g() { var yi\u0065ld; }"),
    ),
    // §13.1.1 EE#7：`[+Await]` 中 StringValue 为 "await" 的 Identifier。
    (
      r"async function f() { var aw\u0061it; }",
      "aw",
      Reserved,
      script,
      Some(r"function f() { var aw\u0061it; }"),
    ),
    // §13.1.1 EE#8：严格代码中的 FutureReservedWord 与 `let`、`static`、`yield`（含转义）。
    (
      r#""use strict"; var implements;"#,
      "implements",
      Reserved,
      script,
      Some("var implements;"),
    ),
    (
      r#""use strict"; var l\u0065t;"#,
      "l",
      Reserved,
      script,
      Some(r"var l\u0065t;"),
    ),
    (
      r#""use strict"; var yi\u0065ld;"#,
      "yi",
      Reserved,
      script,
      Some(r"var yi\u0065ld;"),
    ),
    // §13.1.1 EE#9：Module 中 StringValue 为 "await" 的 Identifier。
    (
      r"var aw\u0061it;",
      "aw",
      Reserved,
      module,
      Some(r"var aw\u0061it;"),
    ),
    // §13.1.1 EE#10：含转义、StringValue 等于其余 ReservedWord 的 Identifier，任何上下文都不行。
    (r"var \u0069f;", r"\u0069f", Reserved, script, None),
    (r"f(n\u0065w);", r"n\u0065w", Reserved, script, None),
  ];
  for &(source, needle, kind, options, accepted) in cases {
    let arena = Bump::new();
    let Err(error) = parse_with_options(source, &arena, options) else {
      panic!("accepted {source:?}");
    };
    let offset = source.find(needle).unwrap();
    assert_eq!(
      (error.offset as usize, error.kind),
      (offset, kind),
      "{source:?}"
    );
    if let Some(accepted) = accepted {
      parse_with_options(accepted, &arena, script)
        .unwrap_or_else(|error| panic!("{accepted:?}: {error}"));
    }
  }
}
