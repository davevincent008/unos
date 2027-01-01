//! `ParseOptions::tokens` 保留的 token：切分、范围与标记。
//!
//! 同一段源码在不同位置属于不同的词法目标（ES2026 §12），由 parser 决定怎样切分；这里检查保留下来的是最终
//! 的切分，并且前瞻、试探回退与重新解析之后每个 token 恰好记一次。

use crate::ast::{Ast, Span, Token, TokenFlags};
use crate::{CommentMode, Language, ParseOptions, SourceType, TokenKind, parse_with_options};
use bumpalo::Bump;

fn options(language: Language) -> ParseOptions {
  ParseOptions::default()
    .with_language(language)
    .with_tokens(true)
}

fn parse<'src, 'arena>(
  source: &'src str,
  arena: &'arena Bump,
  options: ParseOptions,
) -> Ast<'src, 'arena> {
  parse_with_options(source, arena, options)
    .unwrap_or_else(|error| panic!("{source:?}: {}", error.display_with(source)))
}

/// 检查 `source` 的 token。`expected` 是各 token 的原文，以一个空格或换行隔开；原文本身含空白的 token
/// 不能这样写，用 [`assert_kinds`]。末尾的 `Eof` 不写。
fn assert_split(source: &str, expected: &str, options: ParseOptions) {
  let arena = Bump::new();
  let ast = parse(source, &arena, options);
  let (last, tokens) = ast.tokens().split_last().expect("`Eof` is always kept");
  assert_eq!(last.kind, TokenKind::Eof, "{source:?}");
  assert_eq!(
    last.span,
    Span::from_source_offsets(source.len(), source.len()),
    "{source:?}"
  );
  let actual: Vec<&str> = tokens
    .iter()
    .map(|token| ast.source_text(token.span))
    .collect();
  let expected: Vec<&str> = expected.split_whitespace().collect();
  assert_eq!(actual, expected, "{source:?}");
}

/// `source` 的 token 就是以空白隔开的各段。
fn assert_spaced(source: &str, options: ParseOptions) {
  assert_split(source, source, options);
}

/// 检查 `source` 中从第 `skip` 个起的 token 的种类与原文。
fn assert_kinds(source: &str, skip: usize, expected: &[(TokenKind, &str)], options: ParseOptions) {
  let arena = Bump::new();
  let ast = parse(source, &arena, options);
  let actual: Vec<_> = ast
    .tokens()
    .iter()
    .skip(skip)
    .take(expected.len())
    .map(|token| (token.kind, ast.source_text(token.span)))
    .collect();
  assert_eq!(actual, expected, "{source:?}");
}

#[test]
fn keeps_every_token_and_ends_with_eof() {
  for language in [
    Language::JavaScript,
    Language::Jsx,
    Language::TypeScript,
    Language::Tsx,
  ] {
    assert_split("", "", options(language));
    // §12.5 Hashbang、注释与空白都不是 token。
    assert_split(
      "#!/bin/node\n/* a */ let x=f(a,...b); // c\n",
      "let x = f ( a , ... b ) ;",
      options(language),
    );
    // §12.10 自动插入的分号不在源码中，没有 token。
    assert_split("a\n++b", "a ++ b", options(language));
  }
  assert_split(
    "interface A{b?:string}",
    "interface A { b ? : string }",
    options(Language::TypeScriptDeclaration),
  );
}

#[test]
fn greater_than_is_merged_only_in_operators() {
  use TokenKind::{Greater, GreaterEqual, GreaterGreater, GreaterGreaterGreaterEqual, Ident};

  // scanner.go `ReScanGreaterThanToken`：运算符位置合并。
  for language in [Language::JavaScript, Language::TypeScript] {
    assert_kinds(
      "a>>b>=c;d>>>=e",
      1,
      &[(GreaterGreater, ">>"), (Ident, "b"), (GreaterEqual, ">=")],
      options(language),
    );
    assert_kinds(
      "d>>>=e",
      1,
      &[(GreaterGreaterGreaterEqual, ">>>="), (Ident, "e")],
      options(language),
    );
  }
  // 类型实参末尾的不合并。
  assert_kinds(
    "let a:A<B<C>>=d>>e",
    8,
    &[(Greater, ">"), (Greater, ">"), (TokenKind::Equal, "=")],
    options(Language::TypeScript),
  );
  assert_split(
    "a as B<C<D>>>>e",
    "a as B < C < D > > >> e",
    options(Language::TypeScript),
  );
}

#[test]
fn less_less_is_split_before_type_arguments() {
  // scanner.go `ReScanLessThanToken`；JavaScript 中总是左移。
  for (source, expected) in [
    ("f<<T>(x:T)=>void>()", "f < < T > ( x : T ) => void > ( )"),
    ("let a:A<<T>()=>T>", "let a : A < < T > ( ) => T >"),
    (
      "class A extends B<<T>()=>T>{}",
      "class A extends B < < T > ( ) => T > { }",
    ),
    ("a<<b;c<<=d", "a << b ; c <<= d"),
  ] {
    assert_split(source, expected, options(Language::TypeScript));
  }
  assert_split("a<<b>(c)", "a << b > ( c )", options(Language::JavaScript));
}

#[test]
fn slash_starts_a_regexp_only_where_an_expression_starts() {
  use TokenKind::{Ident, RegExp, Slash, SlashEqual};

  // §12.9.5；`/=/` 的 `=` 是正则的第一个字符。
  for language in [Language::JavaScript, Language::TypeScript] {
    assert_kinds(
      "a=/[/ ]b/gu/c/d",
      2,
      &[
        (RegExp, "/[/ ]b/gu"),
        (Slash, "/"),
        (Ident, "c"),
        (Slash, "/"),
        (Ident, "d"),
      ],
      options(language),
    );
    assert_kinds("a=/=/", 2, &[(RegExp, "/=/")], options(language));
    assert_kinds("a/=b", 1, &[(SlashEqual, "/=")], options(language));
  }
}

#[test]
fn a_template_is_one_token_per_part() {
  use TokenKind::{
    Ident, LBrace, NoSubstitutionTemplate, RBrace, TemplateHead, TemplateMiddle, TemplateTail,
  };

  // §12.9.6；替换中的花括号与内层模板不影响外层。
  for language in [Language::JavaScript, Language::TypeScript] {
    assert_kinds(
      "`a ${{b}} c ${`d ${e}`}`;f` g `",
      0,
      &[
        (TemplateHead, "`a ${"),
        (LBrace, "{"),
        (Ident, "b"),
        (RBrace, "}"),
        (TemplateMiddle, "} c ${"),
        (TemplateHead, "`d ${"),
        (Ident, "e"),
        (TemplateTail, "}`"),
        (TemplateTail, "}`"),
        (TokenKind::Semi, ";"),
        (Ident, "f"),
        (NoSubstitutionTemplate, "` g `"),
        (TokenKind::Eof, ""),
      ],
      options(language),
    );
  }
  // 模板字面量类型。
  assert_kinds(
    "type A=`a${B}c`",
    3,
    &[(TemplateHead, "`a${"), (Ident, "B"), (TemplateTail, "}c`")],
    options(Language::TypeScript),
  );
}

#[test]
fn jsx_names_strings_and_text_are_single_tokens() {
  use TokenKind::{
    Colon, Dot, Eof, Equal, Greater, Ident, JsxIdentifier, JsxText, LBrace, Less, LessSlash,
    RBrace, Slash, String,
  };

  for language in [Language::Jsx, Language::Tsx] {
    // JSX 草案的 JSXIdentifier、JSXAttributeValue（可以跨行）与 JSXText（含空白，没有注释）。
    assert_kinds(
      "<a-b c-d:e-f=\"g\n&amp;\" class-h = 'i'> j // k {l}<A.b/></a-b >",
      0,
      &[
        (Less, "<"),
        (JsxIdentifier, "a-b"),
        (JsxIdentifier, "c-d"),
        (Colon, ":"),
        (JsxIdentifier, "e-f"),
        (Equal, "="),
        (String, "\"g\n&amp;\""),
        (JsxIdentifier, "class-h"),
        (Equal, "="),
        (String, "'i'"),
        (Greater, ">"),
        (JsxText, " j // k "),
        (LBrace, "{"),
        (Ident, "l"),
        (RBrace, "}"),
        (Less, "<"),
        (JsxIdentifier, "A"),
        (Dot, "."),
        (JsxIdentifier, "b"),
        (Slash, "/"),
        (Greater, ">"),
        (LessSlash, "</"),
        (JsxIdentifier, "a-b"),
        (Greater, ">"),
        (Eof, ""),
      ],
      options(language),
    );
    assert_split("<></>", "< > </ >", options(language));
    assert_split(
      "<a b=<c/>>{}{...d}</a>",
      "< a b = < c / > > { } { ... d } </ a >",
      options(language),
    );
  }
}

#[test]
fn jsx_names_spelled_like_keywords_are_jsx_identifiers() {
  use TokenKind::{
    Class, Colon, Dot, Equal, For, Greater, Ident, JsxIdentifier, LBrace, Less, LessSlash, RBrace,
    String, This,
  };

  // JSX 草案的 JSXIdentifier 是 IdentifierName，与关键字同形的名称不是关键字；花括号中的表达式与
  // 类型实参不受影响。
  for language in [Language::Jsx, Language::Tsx] {
    assert_kinds(
      "<this.for class='a' in:if={this}></this.for>",
      0,
      &[
        (Less, "<"),
        (JsxIdentifier, "this"),
        (Dot, "."),
        (JsxIdentifier, "for"),
        (JsxIdentifier, "class"),
        (Equal, "="),
        (String, "'a'"),
        (JsxIdentifier, "in"),
        (Colon, ":"),
        (JsxIdentifier, "if"),
        (Equal, "="),
        (LBrace, "{"),
        (This, "this"),
        (RBrace, "}"),
        (Greater, ">"),
        (LessSlash, "</"),
        (JsxIdentifier, "this"),
      ],
      options(language),
    );
    assert_kinds(
      "class a {} for (;;);",
      0,
      &[(Class, "class"), (Ident, "a")],
      options(language),
    );
    assert_kinds("for (;;);", 0, &[(For, "for")], options(language));
  }
  assert_kinds(
    "<A<B> c />",
    1,
    &[
      (JsxIdentifier, "A"),
      (Less, "<"),
      (Ident, "B"),
      (Greater, ">"),
      (JsxIdentifier, "c"),
    ],
    options(Language::Tsx),
  );
}

#[test]
fn keeps_each_token_once_across_lookahead_and_backtracking() {
  for language in [Language::JavaScript, Language::TypeScript] {
    for source in [
      "async ( a , b ) => c ; async ( a , b ) ;",
      "( a , { b = 1 } , ... [ c ] ) => { } ; ( a , b ) ;",
      "for ( let of of a ) ; for ( async of => 1 ; ; ) break ;",
      "label : for ( ; ; ) { continue label ; }",
      "class A { static async * #a ( ) { } get ( ) { } static { } }",
    ] {
      assert_spaced(source, options(language));
    }
  }
  for source in [
    // 泛型箭头、泛型调用与比较
    "a = < T , > ( x : T ) : T => x ;",
    "f < T > ( a ) ; f < T > a ; f < A < B > > ( ) ;",
    // 条件表达式中的箭头函数
    "a ? ( b ) : c => d ; a ? ( b ) : ( c ) ; a ? ( b ) : c => { } : d ;",
    // 函数类型、带括号的类型、`infer` 的约束
    "type A = ( a ? : B ) => C ; type D = ( E ) [ ] ;",
    "type A = B extends [ infer C extends D ] ? C : B extends infer E extends F ? E : G ;",
    // 换行之后的 `extends` 要试探
    "type A = B extends [ infer C\nextends D ] ? C : E ;",
    // 类型谓词：`x` 先按类型读，再改作名称
    "function f ( x ) : x is A { } function g ( x ) : asserts x is B { } function h ( ) : asserts is C ;",
    // 上下文关键字
    "abstract class A { declare readonly a ; static [ b : string ] : C ; }",
    "type A = B ; declare module 'a' { } namespace C . D { }",
    "import type A from 'a' ; import type from 'b' ; import a = b . c ;",
  ] {
    assert_spaced(source, options(Language::TypeScript));
  }
  assert_split(
    "a = <T,>(x: T) => <b>{x}</b>;",
    "a = < T , > ( x : T ) => < b > { x } </ b > ;",
    options(Language::Tsx),
  );
}

#[test]
fn keeps_each_token_once_when_reparsing_top_level_await() {
  // 含 `import`、`export` 的 TypeScript 文件把顶层 `await` 重新按 [+Await] 解析。
  let source = "await ( a ) ; export { } ; await b ; `c` ;";
  for source_type in [SourceType::Script, SourceType::Module] {
    assert_spaced(
      source,
      options(Language::TypeScript).with_source_type(source_type),
    );
  }
}

#[test]
fn flags_line_breaks_and_escapes() {
  const NONE: TokenFlags = TokenFlags::NONE;
  const LINE: TokenFlags = TokenFlags::LINE_BREAK_BEFORE;
  const ESCAPE: TokenFlags = TokenFlags::CONTAINS_ESCAPE;

  let check = |source: &str, expected: &[(&str, TokenFlags)], language| {
    let arena = Bump::new();
    let ast = parse(source, &arena, options(language));
    let actual: Vec<_> = ast
      .tokens()
      .iter()
      .map(|token| (ast.source_text(token.span), token.flags))
      .collect();
    assert_eq!(actual, expected, "{source:?}");
  };
  for language in [Language::JavaScript, Language::TypeScript] {
    // §12.3 的各种换行，以及块注释中的换行（§12.4）。
    check(
      "a\nb\u{2028}c/*\r*/d//\ne /**/ + f",
      &[
        ("a", NONE),
        ("b", LINE),
        ("c", LINE),
        ("d", LINE),
        ("e", LINE),
        ("+", NONE),
        ("f", NONE),
        ("", NONE),
      ],
      language,
    );
    check(
      r"\u0061+'\n'+'n'+1_0+`\n`+`n`",
      &[
        (r"\u0061", ESCAPE),
        ("+", NONE),
        (r"'\n'", ESCAPE),
        ("+", NONE),
        ("'n'", NONE),
        ("+", NONE),
        ("1_0", ESCAPE),
        ("+", NONE),
        (r"`\n`", ESCAPE),
        ("+", NONE),
        ("`n`", NONE),
        ("", NONE),
      ],
      language,
    );
  }
  // 重新扫描的 token 保留换行标记。
  check(
    "a\n>>b;\n/c/",
    &[
      ("a", NONE),
      (">>", LINE),
      ("b", NONE),
      (";", NONE),
      ("/c/", LINE),
      ("", NONE),
    ],
    Language::TypeScript,
  );
  check(
    "<a b=\n'&lt;'>\n&lt;</a>",
    &[
      ("<", NONE),
      ("a", NONE),
      ("b", NONE),
      ("=", NONE),
      ("'&lt;'", LINE.with(ESCAPE)),
      (">", NONE),
      ("\n&lt;", ESCAPE),
      ("</", NONE),
      ("a", NONE),
      (">", NONE),
      ("", NONE),
    ],
    Language::Tsx,
  );
}

#[test]
fn keeps_nothing_by_default() {
  let source = "let a = f(b) + `c${d}`;";
  let used = |options: ParseOptions| {
    let mut arena = Bump::new();
    let kept = parse(source, &arena, options).tokens().len();
    let used: usize = arena.iter_allocated_chunks().map(<[_]>::len).sum();
    (kept, used)
  };
  let (kept, with) = used(options(Language::TypeScript));
  let (none, without) = used(ParseOptions::default());
  assert_eq!((kept, none), (13, 0));
  // 多出的只有 token 数组；关闭时不分配。
  assert!(with >= without + kept * size_of::<Token>());
}

#[test]
fn keeping_tokens_does_not_change_the_tree_or_the_comments() {
  let source = "/* a */ f<T>(b, `c${d}`); // e";
  let arena = Bump::new();
  let options = ParseOptions::default().with_comments(CommentMode::Collect);
  let with = parse(source, &arena, options.with_tokens(true));
  let without = parse(source, &arena, options);
  assert_eq!(with.comments(), without.comments());
  assert_eq!(
    format!("{:#?}", with.tree()),
    format!("{:#?}", without.tree())
  );
}

#[test]
fn finds_tokens_inside_a_span() {
  let source = "let x = f(a, b);";
  let arena = Bump::new();
  let ast = parse(source, &arena, options(Language::TypeScript));
  let inside = |start: usize, end: usize| -> Vec<&str> {
    let tokens = ast.tokens_in(Span::from_source_offsets(start, end)).iter();
    tokens.map(|token| ast.source_text(token.span)).collect()
  };
  assert_eq!(inside(8, 15), ["f", "(", "a", ",", "b", ")"]);
  // `Eof` 是源码末尾的空范围，也计入。
  assert_eq!(inside(15, 16), [";", ""]);
  // `let` 与 `b` 只有一部分在内。
  assert_eq!(inside(1, 13), ["x", "=", "f", "(", "a", ","]);
  assert_eq!(inside(10, 10), [""; 0]);
  assert_eq!(inside(1, 2), [""; 0]);
}
