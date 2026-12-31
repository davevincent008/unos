//! `ParseOptions::comments` 收集的注释：种类、内容与范围（ES2026 §12.4 与 §B.1.1）。
//!
//! 解析器会前瞻，也会试探后回退，同一条注释可能扫描多次；这里检查每条恰好记一次。识别哪些字符是注释
//! 由 lexer 的 trivia 测试与 [`super::comments`] 覆盖。

use crate::ast::{Ast, CommentKind, Span};
use crate::{CommentMode, Language, ParseOptions, SourceType, parse_with_options};
use bumpalo::Bump;

fn options(language: Language) -> ParseOptions {
  ParseOptions::default()
    .with_language(language)
    .with_comments(CommentMode::Collect)
}

fn parse<'src, 'arena>(
  source: &'src str,
  arena: &'arena Bump,
  options: ParseOptions,
) -> Ast<'src, 'arena> {
  parse_with_options(source, arena, options)
    .unwrap_or_else(|error| panic!("{source:?}: {}", error.display_with(source)))
}

/// 每条注释的种类、内容与原文。
fn collected<'a>(ast: &'a Ast<'_, '_>) -> Vec<(CommentKind, &'a str, &'a str)> {
  ast
    .comments()
    .iter()
    .map(|comment| {
      (
        comment.kind,
        ast.text(comment.text),
        ast.source_text(comment.span),
      )
    })
    .collect()
}

/// `source` 中的注释依次是 `/*1*/`、`/*2*/`……，其余的 `//` 与 `/*` 都不是注释。
fn assert_numbered(source: &str, options: ParseOptions) {
  let expected: Vec<String> = (1..)
    .map(|number| format!("/*{number}*/"))
    .take_while(|comment| source.contains(comment))
    .collect();
  assert!(!expected.is_empty(), "{source:?} has no comments");
  let arena = Bump::new();
  let ast = parse(source, &arena, options);
  let actual: Vec<&str> = collected(&ast).into_iter().map(|(.., raw)| raw).collect();
  assert_eq!(actual, expected, "{source:?}");
}

#[test]
fn records_kind_text_and_span() {
  use CommentKind::{Block, HtmlClose, HtmlOpen, Line};

  // §12.4 的注释不含行尾的换行；`/**/` 与 `//` 的内容可以为空。
  let source = "// a\r\n/* b\n * c */ x; /**/ y; //\u{2028}/* // */ z; // /* é";
  for language in [Language::JavaScript, Language::TypeScript] {
    let arena = Bump::new();
    let ast = parse(source, &arena, options(language));
    assert_eq!(
      collected(&ast),
      [
        (Line, " a", "// a"),
        (Block, " b\n * c ", "/* b\n * c */"),
        (Block, "", "/**/"),
        (Line, "", "//"),
        (Block, " // ", "/* // */"),
        (Line, " /* é", "// /* é"),
      ],
      "{language:?}"
    );
  }

  // §B.1.1：第一行的 `-->` 之前可以有块注释。
  let source = "/* a */ /* b */ --> c\nx <!-- d\n/* e\n */ --> f\n-->";
  let arena = Bump::new();
  let ast = parse(source, &arena, options(Language::JavaScript));
  assert_eq!(
    collected(&ast),
    [
      (Block, " a ", "/* a */"),
      (Block, " b ", "/* b */"),
      (HtmlClose, " c", "--> c"),
      (HtmlOpen, " d", "<!-- d"),
      (Block, " e\n ", "/* e\n */"),
      (HtmlClose, " f", "--> f"),
      (HtmlClose, "", "-->"),
    ]
  );
}

#[test]
fn a_hashbang_is_not_a_comment() {
  // §12.5 Hashbang；只有它之后的注释收集。
  let arena = Bump::new();
  let ast = parse(
    "#!/usr/bin/env // a\n// b\nx;",
    &arena,
    options(Language::JavaScript),
  );
  assert_eq!(collected(&ast), [(CommentKind::Line, " b", "// b")]);
}

#[test]
fn skips_text_that_looks_like_a_comment() {
  for source in [
    r#"/*1*/ "//"; '/* */'; /*2*/"#,
    // 正则与除号
    "a = /*1*/ /[/*]//*2*/.b; a /*3*/ / /*4*/ b / c;",
    "`// ${/*1*/ a /*2*/} /* ${`//${b/*3*/}`} */`; /*4*/",
  ] {
    for language in [
      Language::JavaScript,
      Language::Jsx,
      Language::TypeScript,
      Language::Tsx,
    ] {
      assert_numbered(source, options(language));
    }
  }
  // JSX 文本与属性字符串（JSX 草案的 JSXText、JSXAttributeValue）中没有注释，标签内有。
  for source in [
    "/*1*/ <a /*2*/ b /*3*/ = /*4*/ \"//\" /*5*/>// {/*6*/} /* */ <b/> // </ /*7*/ a /*8*/> /*9*/;",
    "<>//</>; <a-b /*1*/ />; </*2*/ a.b /*3*/ c-d:e='/*' /*4*/ {/*5*/ ...f /*6*/}>//{g /*7*/}//</a.b>;",
  ] {
    for language in [Language::Jsx, Language::Tsx] {
      assert_numbered(source, options(language));
    }
  }
}

#[test]
fn records_each_comment_once_across_lookahead_and_backtracking() {
  for source in [
    "/*1*/ async /*2*/ ( /*3*/ a /*4*/ ) /*5*/ => /*6*/ b; async /*7*/ ( /*8*/ a /*9*/ );",
    "( /*1*/ a, /*2*/ { b /*3*/ = 1 } /*4*/ ) /*5*/ => /*6*/ { /*7*/ };",
    "for ( /*1*/ let /*2*/ of /*3*/ of /*4*/ a) ; for (/*5*/ async /*6*/ of /*7*/ => /*8*/ 1; ; ) break;",
    "let /*1*/ a /*2*/; /*3*/ label /*4*/ : /*5*/ a /*6*/\n++ /*7*/ b",
  ] {
    for language in [Language::JavaScript, Language::TypeScript] {
      assert_numbered(source, options(language));
    }
  }

  for source in [
    // 泛型箭头、泛型调用与比较
    "a = < /*1*/ T, /*2*/ >( /*3*/ x /*4*/ : /*5*/ T /*6*/ ) /*7*/ : /*8*/ T => /*9*/ x;",
    "f < /*1*/ T /*2*/ > /*3*/ ( /*4*/ a /*5*/ ); f < /*6*/ T /*7*/ > /*8*/ a;",
    // `<<`、`>>` 的拆分
    "f<</*1*/ T>(/*2*/ x: T) => /*3*/ void /*4*/ >( /*5*/ ); let a: A<B< /*6*/ C>/*7*/> /*8*/ = b >> /*9*/ c;",
    // 条件表达式中的箭头函数
    "a /*1*/ ? ( /*2*/ b /*3*/ ) /*4*/ : /*5*/ c /*6*/ => /*7*/ d; a ? (b /*8*/ ) : ( /*9*/ c);",
    // 函数类型、带括号的类型、类型谓词与索引签名
    "type A = ( /*1*/ a /*2*/ ? /*3*/ : B) => /*4*/ C; type D = ( /*5*/ E /*6*/ )[ /*7*/ ];",
    "function f(a): /*1*/ asserts /*2*/ a /*3*/ is /*4*/ B {} type C = { [ /*5*/ a /*6*/ : string]: /*7*/ D };",
    // 上下文关键字
    "abstract /*1*/ class A { /*2*/ static /*3*/ readonly /*4*/ a /*5*/; /*6*/ get /*7*/ () {} }",
    "type /*1*/ A /*2*/ = /*3*/ B; declare /*4*/ module /*5*/ 'a' /*6*/ { /*7*/ } namespace /*8*/ C {}",
    "import /*1*/ type /*2*/ A /*3*/ from /*4*/ 'a'; import /*5*/ type /*6*/ from /*7*/ 'b';",
  ] {
    assert_numbered(source, options(Language::TypeScript));
  }
  assert_numbered(
    "a = < /*1*/ T, /*2*/ >( /*3*/ x: T) => < /*4*/ b>// {x /*5*/}</b /*6*/ >;",
    options(Language::Tsx),
  );
}

#[test]
fn records_each_comment_once_when_reparsing_top_level_await() {
  // 含 `import`、`export` 的 TypeScript 文件把顶层 `await` 重新按 [+Await] 解析。
  let source = "/*1*/ await /*2*/ ( /*3*/ a /*4*/ ); /*5*/ export /*6*/ {}; /*7*/ await /*8*/ b;";
  for source_type in [SourceType::Script, SourceType::Module] {
    assert_numbered(
      source,
      options(Language::TypeScript).with_source_type(source_type),
    );
  }
}

#[test]
fn collects_nothing_by_default() {
  let used = |source: &str| {
    let mut arena = Bump::new();
    let options = options(Language::JavaScript).with_comments(CommentMode::None);
    assert!(parse(source, &arena, options).comments().is_empty());
    arena.iter_allocated_chunks().map(<[_]>::len).sum::<usize>()
  };
  // 与没有注释的源码占用同样多的 arena。
  assert_eq!(used("/* a */ f(b); // c"), used("        f(b);     "));
}

#[test]
fn collecting_does_not_change_the_tree() {
  let source = "/* a */ f( /* b */ c, d // e\n); // f";
  let arena = Bump::new();
  let with = parse(source, &arena, options(Language::TypeScript));
  let without = parse(source, &arena, ParseOptions::default());
  assert_eq!(with.comments().len(), 4);
  assert_eq!(
    format!("{:#?}", with.tree()),
    format!("{:#?}", without.tree())
  );
}

#[test]
fn finds_comments_inside_a_span() {
  let source = "/*a*/x/*b*//*c*/;/*d*/";
  let arena = Bump::new();
  let ast = parse(source, &arena, options(Language::JavaScript));
  let inside = |start: usize, end: usize| -> Vec<&str> {
    let span = Span::from_source_offsets(start, end);
    let comments = ast.comments_in(span).iter();
    comments
      .map(|comment| ast.source_text(comment.span))
      .collect()
  };
  assert_eq!(
    inside(0, source.len()),
    ["/*a*/", "/*b*/", "/*c*/", "/*d*/"]
  );
  // 边界重合的计入，只有一部分在内的不计入。
  assert_eq!(inside(6, 16), ["/*b*/", "/*c*/"]);
  assert_eq!(inside(7, 16), ["/*c*/"]);
  assert_eq!(inside(6, 15), ["/*b*/"]);
  assert_eq!(inside(1, 4), [""; 0]);
  assert_eq!(inside(5, 5), [""; 0]);
}
