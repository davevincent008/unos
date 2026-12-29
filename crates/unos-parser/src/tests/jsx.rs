//! JSX 与 TSX：元素、Fragment、属性、子节点，以及 TSX 中 `<` 的歧义。
//!
//! TypeScript main（核对时为 `fa381208`）：
//! - `tsc/internal/parser/parser.go` `parseJsxElementOrSelfClosingElementOrFragment` 及其调用的
//!   `parseJsxOpeningOrSelfClosingElementOrOpeningFragment`、`parseJsxChildren`、`parseJsxChild`、
//!   `parseJsxExpression`、`parseJsxElementName`、`parseJsxTagName`、`parseJsxAttribute`、
//!   `parseJsxAttributeValue`、`parseJsxSpreadAttribute`、`parseJsxClosingElement`、
//!   `parseJsxClosingFragment`；入口是 `parseUpdateExpression` 与 `parseSimpleUnaryExpression` 的 JSX
//!   分支，TSX 中的泛型箭头由 `isParenthesizedArrowFunctionExpressionWorker` 的 JSX 分支判定。
//! - `tsc/internal/scanner/scanner.go` `ScanJsxTokenEx`（TS1381、TS1382）、`ScanJsxIdentifier`、
//!   `ScanJsxAttributeValue` 与 `scanString(jsxAttributeString)`。
//! - `tsc/internal/checker/grammarchecks.go` `checkGrammarJsxElement`（TS17000、TS17001）与
//!   `checkGrammarJsxExpression`（TS18007）。
//! - `tsc/internal/parser/utilities.go` `getLanguageVariant`：`.tsx`、`.jsx` 与 `.js` 都按 JSX 解析。

use super::expressions::{PREFIX, assert_error_with_options, assert_shapes_with_options};
use crate::ast::{NodeData, StringRef};
use crate::{
  Language, ParseErrorKind, ParseOptions, SourceType, TokenKind, parse_with_options,
  semantic::{self, AnalyzeOptions},
  syntax,
};
use bumpalo::Bump;

fn tsx() -> ParseOptions {
  ParseOptions::default().with_language(Language::Tsx)
}

fn jsx() -> ParseOptions {
  ParseOptions::default().with_language(Language::Jsx)
}

#[track_caller]
fn assert_accepts(source: &str, options: ParseOptions) {
  let arena = Bump::new();
  if let Err(error) = parse_with_options(source, &arena, options) {
    panic!("{source:?}: {error}");
  }
}

#[track_caller]
fn assert_error(source: &str, options: ParseOptions, offset: usize, kind: ParseErrorKind) {
  let arena = Bump::new();
  let Err(error) = parse_with_options(source, &arena, options) else {
    panic!("expected an error for {source:?}");
  };
  assert_eq!(
    (error.offset as usize, error.kind),
    (offset, kind),
    "{source:?}"
  );
}

#[test]
fn language_helpers() {
  for (language, typescript, jsx) in [
    (Language::JavaScript, false, false),
    (Language::Jsx, false, true),
    (Language::TypeScript, true, false),
    (Language::TypeScriptDeclaration, true, false),
    (Language::Tsx, true, true),
  ] {
    assert_eq!(language.is_typescript(), typescript, "{language:?}");
    assert_eq!(language.is_jsx(), jsx, "{language:?}");
  }
}

#[test]
fn parses_elements_and_fragments() {
  for options in [jsx(), tsx()] {
    assert_shapes_with_options(
      &[
        ("<a />", "(jsx <'a' />)"),
        ("<a/>", "(jsx <'a' />)"),
        ("<a></a>", "(jsx <'a'>)"),
        ("<a>text</a>", r#"(jsx <'a'> "text")"#),
        (
          "<div className=\"c\">hello {name}!</div>",
          r#"(jsx <'div' 'className'="c"> "hello " {name} "!")"#,
        ),
        (
          "<a><b /><c></c></a>",
          "(jsx <'a'> (jsx <'b' />) (jsx <'c'>))",
        ),
        ("<></>", "(frag)"),
        ("<><a />x</>", r#"(frag (jsx <'a' />) "x")"#),
        ("<a><></></a>", "(jsx <'a'> (frag))"),
        ("< a / >", "(jsx <'a' />)"),
        ("<a  ></a  >", "(jsx <'a'>)"),
      ],
      options,
    );
  }
}

#[test]
fn tag_names() {
  assert_shapes_with_options(
    &[
      // 小写字母开头或含 `-` 的名称是固有元素名，不是引用（scanner/utilities.go `IsIntrinsicJsxName`）。
      ("<div />", "(jsx <'div' />)"),
      ("<Foo />", "(jsx <Foo />)"),
      ("<_foo />", "(jsx <_foo />)"),
      ("<$ />", "(jsx <$ />)"),
      ("<Foo-bar />", "(jsx <'Foo-bar' />)"),
      ("<my-element />", "(jsx <'my-element' />)"),
      ("<a- />", "(jsx <'a-' />)"),
      ("<class />", "(jsx <'class' />)"),
      ("<this />", "(jsx <this />)"),
      ("<this-x />", "(jsx <'this-x' />)"),
      ("<A.B.C />", "(jsx <(. (. A B) C) />)"),
      ("<a.b>x</a.b>", r#"(jsx <(. a b)> "x")"#),
      ("<a.class />", "(jsx <(. a class) />)"),
      ("<this.x />", "(jsx <(. this x) />)"),
      ("<svg:rect />", "(jsx <'svg':'rect' />)"),
      ("<a : b></a:b>", "(jsx <'a':'b'>)"),
      ("<a:b-c />", "(jsx <'a':'b-c' />)"),
    ],
    tsx(),
  );
}

#[test]
fn attributes() {
  assert_shapes_with_options(
    &[
      ("<a b />", "(jsx <'a' 'b' />)"),
      ("<a b c />", "(jsx <'a' 'b' 'c' />)"),
      (r#"<a b="1" />"#, r#"(jsx <'a' 'b'="1" />)"#),
      ("<a b='1' />", r#"(jsx <'a' 'b'="1" />)"#),
      ("<a b = \"1\" />", r#"(jsx <'a' 'b'="1" />)"#),
      ("<a b={c} />", "(jsx <'a' 'b'={c} />)"),
      ("<a b={c + d} />", "(jsx <'a' 'b'={(+ c d)} />)"),
      ("<a {...b} />", "(jsx <'a' {...b} />)"),
      ("<a {...b} {...c} />", "(jsx <'a' {...b} {...c} />)"),
      ("<a data-id=\"x\" />", r#"(jsx <'a' 'data-id'="x" />)"#),
      (
        "<a xlink:href=\"x\" />",
        r#"(jsx <'a' 'xlink':'href'="x" />)"#,
      ),
      (
        "<a class=\"x\" for=\"y\" />",
        r#"(jsx <'a' 'class'="x" 'for'="y" />)"#,
      ),
      ("<a b=<c /> />", "(jsx <'a' 'b'=(jsx <'c' />) />)"),
      ("<a b=<></> />", "(jsx <'a' 'b'=(frag) />)"),
      ("<a b={<c />} />", "(jsx <'a' 'b'={(jsx <'c' />)} />)"),
      // 同名的普通属性与命名空间属性不冲突；展开属性不参与查重。
      (
        "<a b b:c {...d} {...d} />",
        "(jsx <'a' 'b' 'b':'c' {...d} {...d} />)",
      ),
    ],
    tsx(),
  );
}

#[test]
fn attribute_strings_have_no_backslash_escapes() {
  // tsc `scanString(jsxAttributeString)`：不解析转义，可以跨行。
  assert_shapes_with_options(
    &[
      (r#"<a b="\" />"#, r#"(jsx <'a' 'b'="\\" />)"#),
      (r#"<a b="\n" />"#, r#"(jsx <'a' 'b'="\\n" />)"#),
      ("<a b=\"x\ny\" />", r#"(jsx <'a' 'b'="x\ny" />)"#),
      (r#"<a b='"' />"#, r#"(jsx <'a' 'b'="\"" />)"#),
      ("<a b=\n'x' />", r#"(jsx <'a' 'b'="x" />)"#),
      // `=` 与引号之间有注释时，tsc 回到常规扫描，得到普通字符串。
      (
        r#"<a b=/**/"\x41&amp;" />"#,
        r#"(jsx <'a' 'b'="A&amp;" />)"#,
      ),
    ],
    tsx(),
  );
  assert_error(
    "<a b=\"x />;",
    tsx(),
    11,
    ParseErrorKind::UnterminatedString,
  );
}

#[test]
fn children() {
  assert_shapes_with_options(
    &[
      // 文本按原文保留首尾空白与换行；`//`、`/*` 在文本中不是注释。
      ("<a> x </a>", r#"(jsx <'a'> " x ")"#),
      ("<a>\n  x\n</a>", r#"(jsx <'a'> "\n  x\n")"#),
      ("<a>// x</a>", r#"(jsx <'a'> "// x")"#),
      ("<a>/* x */</a>", r#"(jsx <'a'> "/* x */")"#),
      ("<a>it's \"q\"</a>", r#"(jsx <'a'> "it's \"q\"")"#),
      ("<a>{}</a>", "(jsx <'a'> {})"),
      ("<a>{/* c */}</a>", "(jsx <'a'> {})"),
      ("<a>{b}{c}</a>", "(jsx <'a'> {b} {c})"),
      ("<a>{...b}</a>", "(jsx <'a'> {...b})"),
      ("<a>{(b, c)}</a>", "(jsx <'a'> {(group (, b c))})"),
      ("<a>{b + c}</a>", "(jsx <'a'> {(+ b c)})"),
      (
        "<a>{b ? <c /> : <d />}</a>",
        "(jsx <'a'> {(? b (jsx <'c' />) (jsx <'d' />))})",
      ),
      (
        "<a>{[<b />, <c />]}</a>",
        "(jsx <'a'> {[(jsx <'b' />) (jsx <'c' />)]})",
      ),
      ("<a>x<b />y</a>", r#"(jsx <'a'> "x" (jsx <'b' />) "y")"#),
    ],
    tsx(),
  );
}

/// `text` 作 JSX 文本与属性字符串时的值，两处相同，JSX 与 TSX 也相同。
#[track_caller]
fn assert_decodes(text: &str, expected: &str) {
  for options in [jsx(), tsx()] {
    assert_shapes_with_options(
      &[
        (
          format!("<a>{text}</a>").as_str(),
          format!("(jsx <'a'> \"{expected}\")").as_str(),
        ),
        (
          format!("<a b='{text}' />").as_str(),
          format!("(jsx <'a' 'b'=\"{expected}\" />)").as_str(),
        ),
      ],
      options,
    );
  }
}

// JSX 草案 `d614ce76` §1.5.2 HTML Character References、§1.5.3.1 SV
// （<https://github.com/react/jsx/tree/d614ce76e6ea996ea6dfa122f2a7be71ed96e6eb>）；TypeScript main
// `89f33179` 的 `tsc/internal/transformers/jsxtransforms/jsx.go` `decodeEntities`、`decodeEntity`。
#[test]
fn character_references_are_decoded() {
  for (text, expected) in [
    // HTMLNamedCharacterReference：区分大小写。
    ("&amp;", "&"),
    ("x&lt;y&gt;z", "x<y>z"),
    ("&quot;", "\\\""),
    ("&pi;&Pi;", "πΠ"),
    ("&dagger;&Dagger;", "†‡"),
    ("&prime;&Prime;", "′″"),
    ("&frac14;&there4;", "¼∴"),
    ("&thetasym;", "ϑ"),
    ("&diams;", "♦"),
    // 不在 HTML4 的 252 个名称中，但 tsc 的 `entities` 有它。
    ("&apos;", "'"),
    // HTMLDecimalCharacterReference、HTMLHexCharacterReference，前导零不限。
    ("&#123;&#0125;", "{}"),
    ("&#x7b;&#x7D;&#x0000000007d;", "{}}"),
    ("&#x1F408;&#128007;", "🐈🐇"),
    ("&#x10FFFF;", "\\u{10ffff}"),
    // 解码的结果不再参与解码。
    ("&amp;lt;", "&lt;"),
    // 非 ASCII 的原文与引用交替。
    ("猫&amp;狗&hellip;", "猫&狗…"),
    // 相邻的高低代理项在 SV 中是一个码点，孤立代理项保留。
    ("&#xD83D;&#xDC08;", "🐈"),
    ("&#xD83D;&amp;&#56328;", "\\u{d83d}&\\u{dc08}"),
  ] {
    assert_decodes(text, expected);
  }
}

#[test]
fn invalid_character_references_stay_as_written() {
  for text in [
    "&",
    "a & b",
    "&;",
    "&amp",
    "&amp ;",
    "&notAnEntity;",
    // HTML5 增加的名称有意不支持（草案 §1.5.2 Note 2）；名称区分大小写。
    "&half;",
    "&AMP;",
    "&thetasymb;",
    "&#;",
    "&#x;",
    "&#12a;",
    "&#x7g;",
    // 只有小写 `x` 表示十六进制。
    "&#X7D;",
    "&#+1;",
    // 草案 §1.5.2：but only if MV ≤ 0x10FFFF。tsc 对不超过 `int32` 的值输出 U+FFFD，这里保持原文。
    "&#x110000;",
    "&#99999999999999999999;",
  ] {
    assert_decodes(text, text);
  }
  // tsc 跳过 `;` 之前多余的 `&`，从最后一个开始识别。
  assert_decodes("&&amp;", "&&");
  assert_decodes("&a&lt;", "&a<");
}

#[test]
fn entities_match_the_typescript_baseline() {
  // TypeScript main 的 `tests/cases/conformance/jsx/tsxReactEmitEntities.tsx`，预期取自
  // `baselines/reference/conformance/tsxReactEmitEntities.js`。
  assert_shapes_with_options(
    &[
      (
        "<div>Dot goes here: &middot; &notAnEntity; </div>",
        r#"(jsx <'div'> "Dot goes here: · &notAnEntity; ")"#,
      ),
      (
        "<div>Be careful of &quot;-ed strings!</div>",
        r#"(jsx <'div'> "Be careful of \"-ed strings!")"#,
      ),
      (
        "<div>&#0123;&#123;braces&#x7d;&#x7D;</div>",
        r#"(jsx <'div'> "{{braces}}")"#,
      ),
      (r"<div>\n</div>", r#"(jsx <'div'> "\\n")"#),
      (
        r#"<div attr="&#0123;&hellip;&#x7D;\"></div>"#,
        r#"(jsx <'div' 'attr'="{…}\\">)"#,
      ),
      // 表达式容器中是普通字符串：不解码引用，`\` 转义有效。
      (
        r#"<div attr={"&#0123;&hellip;&#x7D;\""}></div>"#,
        r#"(jsx <'div' 'attr'={"&#0123;&hellip;&#x7D;\""}>)"#,
      ),
      (
        "<div>&#x1F408;&#x1F415;&#128007;&#128017;</div>",
        r#"(jsx <'div'> "🐈🐕🐇🐑")"#,
      ),
    ],
    tsx(),
  );
}

#[test]
fn text_without_entities_borrows_the_source() {
  // 没有合法引用时零拷贝；有引用时值在字符串池中，原文仍是节点的 Span。
  let arena = Bump::new();
  let source = "<a b='x' c='&no;' d='&lt;'>t & u{e}&gt;</a>;";
  let ast = parse_with_options(source, &arena, tsx()).unwrap();
  let mut found = Vec::new();
  for id in 0..ast.node_count() {
    let id = crate::ast::NodeId::new(u32::try_from(id).unwrap());
    if let NodeData::StringLiteral { text } | NodeData::JsxText { text } = ast.data(id) {
      let span = ast.span(id);
      found.push((
        &source[span.start as usize..span.end as usize],
        matches!(text, StringRef::Source(_)),
      ));
    }
  }
  assert_eq!(
    found,
    [
      ("'x'", true),
      ("'&no;'", true),
      ("'&lt;'", false),
      ("t & u", true),
      ("&gt;", false),
    ]
  );
  assert_eq!(ast.pool(), b"<>");

  // 试探回退时一并丢弃已解码的文本：先把 `c` 读作返回类型，之后没有 `:` 而回退。
  let source = "a ? (b) : c => <d>&amp;</d>;";
  let ast = parse_with_options(source, &arena, tsx()).unwrap();
  assert_eq!(ast.pool(), b"&");
}

#[test]
fn character_reference_scan_is_linear() {
  // 不成引用的 `&` 只看有限个字节，长数字只扫描一次。
  for text in [
    "&".repeat(1 << 20),
    "&a".repeat(1 << 19),
    "&#".repeat(1 << 19),
    format!("&#{}", "0".repeat(1 << 20)),
  ] {
    assert_accepts(&format!("<a b='{text}'>{text};</a>;"), tsx());
  }
}

#[test]
fn spans_cover_tags_and_children() {
  let arena = Bump::new();
  let source = "var x = <a b=\"1\">t{c}</a>;";
  let ast = parse_with_options(source, &arena, tsx()).unwrap();
  let mut found = Vec::new();
  for id in 0..ast.node_count() {
    let id = crate::ast::NodeId::new(u32::try_from(id).unwrap());
    let name = match ast.data(id) {
      NodeData::JsxElement { .. } => "element",
      NodeData::JsxOpeningElement { .. } => "opening",
      NodeData::JsxClosingElement { .. } => "closing",
      NodeData::JsxAttribute { .. } => "attribute",
      NodeData::JsxText { .. } => "text",
      NodeData::JsxExpressionContainer { .. } => "container",
      _ => continue,
    };
    let span = ast.span(id);
    found.push((name, &source[span.start as usize..span.end as usize]));
  }
  found.sort_unstable();
  assert_eq!(
    found,
    [
      ("attribute", "b=\"1\""),
      ("closing", "</a>"),
      ("container", "{c}"),
      ("element", "<a b=\"1\">t{c}</a>"),
      ("opening", "<a b=\"1\">"),
      ("text", "t"),
    ]
  );
}

#[test]
fn elements_are_unary_operands() {
  assert_shapes_with_options(
    &[
      ("!<a />", "(! (jsx <'a' />))"),
      ("<a /> + 1", "(+ (jsx <'a' />) 1)"),
      ("1 < <a />", "(< 1 (jsx <'a' />))"),
      ("<a /> > 1", "(> (jsx <'a' />) 1)"),
      ("<a /> <= 1", "(<= (jsx <'a' />) 1)"),
      ("c ? <a /> : <b />", "(? c (jsx <'a' />) (jsx <'b' />))"),
      ("(<a />)", "(group (jsx <'a' />))"),
    ],
    tsx(),
  );
  // 元素不接成员访问、调用与后缀运算（tsc `parseUpdateExpression` 直接返回元素）。
  assert_error_with_options(
    tsx(),
    "<a />.b;",
    5,
    ParseErrorKind::UnexpectedToken {
      expected: TokenKind::Semi,
      found: TokenKind::Dot,
    },
  );
  assert_accepts("<a />;\n<b />;", tsx());
  assert_accepts("function f() { return <a />; }", jsx());
  assert_accepts("const f = () => <a>{x}</a>;", jsx());
  assert_accepts("f(<a />, <b />);", jsx());
  assert_accepts("async function f() { await <a />; }", jsx());
}

#[test]
fn adjacent_elements_are_errors() {
  // parser.go `parseJsxElementOrSelfClosingElementOrFragment` 的 TS2657。
  for (source, offset) in [
    ("<a /><b />", 5),
    ("<a></a><b />", 7),
    ("<></><></>", 5),
    // 元素之后的 `<` 总是开始另一个元素，不是关系运算。
    ("<a /> < b", 6),
    ("<a />\n<b />", 6),
  ] {
    assert_error_with_options(tsx(), source, offset, ParseErrorKind::AdjacentJsxElements);
  }
}

#[test]
fn closing_tags_must_match() {
  // 名称不同是 TS17002，没有结束标签的元素与片段是 TS17008、TS17014，片段的结束标签带名称是 TS17015。
  for (source, offset) in [
    ("<a></b>;", 5),
    ("<a.b></a.c>;", 7),
    ("<a.b></a>;", 7),
    ("<a:b></a:c>;", 7),
    ("<a:b></a>;", 7),
    ("<this></This>;", 8),
    ("<a><b></a></b>;", 8),
  ] {
    assert_error_with_options(tsx(), source, offset, ParseErrorKind::JsxClosingTagMismatch);
  }
  assert_error_with_options(tsx(), "<a>", 1, ParseErrorKind::UnclosedJsxElement);
  assert_error_with_options(tsx(), "<a.b>x", 1, ParseErrorKind::UnclosedJsxElement);
  assert_error_with_options(tsx(), "<a><b></b>", 1, ParseErrorKind::UnclosedJsxElement);
  assert_error_with_options(tsx(), "<>x", 0, ParseErrorKind::UnclosedJsxFragment);
  assert_error_with_options(
    tsx(),
    "<></a>;",
    4,
    ParseErrorKind::JsxFragmentClosingTagName,
  );
  assert_error_with_options(
    tsx(),
    "<a></>;",
    5,
    ParseErrorKind::UnexpectedToken {
      expected: TokenKind::Ident,
      found: TokenKind::Greater,
    },
  );
}

#[test]
fn text_cannot_contain_greater_than_or_right_brace() {
  // tsc `ScanJsxTokenEx` 的 TS1382、TS1381。
  for (source, offset, character) in [
    ("<a>></a>;", 3, '>'),
    ("<a>x > y</a>;", 5, '>'),
    ("<a>}</a>;", 3, '}'),
    ("<a>{b}}</a>;", 6, '}'),
    ("<a>-></a>;", 4, '>'),
  ] {
    assert_error_with_options(
      tsx(),
      source,
      offset,
      ParseErrorKind::UnexpectedJsxTextCharacter { character },
    );
  }
}

#[test]
fn grammar_errors_in_attributes_and_containers() {
  assert_error_with_options(
    tsx(),
    "<a b={} />;",
    5,
    ParseErrorKind::EmptyJsxAttributeExpression,
  );
  assert_error_with_options(
    tsx(),
    "<a b={/* c */} />;",
    5,
    ParseErrorKind::EmptyJsxAttributeExpression,
  );
  assert_error_with_options(
    tsx(),
    "<a b c b />;",
    7,
    ParseErrorKind::DuplicateJsxAttribute,
  );
  assert_error_with_options(
    tsx(),
    "<a x:y z x:y />;",
    9,
    ParseErrorKind::DuplicateJsxAttribute,
  );
  // 长列表按散列查重。
  let many: String = (0..20).map(|i| format!(" p{i}")).collect();
  assert_error_with_options(
    tsx(),
    &format!("<a{many} p7 />;"),
    3 + many.len(),
    ParseErrorKind::DuplicateJsxAttribute,
  );
  assert_accepts(&format!("var x = <a{many} />;"), tsx());
  assert_error_with_options(
    tsx(),
    "<a>{b, c}</a>;",
    4,
    ParseErrorKind::CommaInJsxExpression,
  );
  assert_error_with_options(
    tsx(),
    "<a b={c, d} />;",
    6,
    ParseErrorKind::CommaInJsxExpression,
  );
  assert_error_with_options(
    tsx(),
    "<a>{...b, c}</a>;",
    7,
    ParseErrorKind::CommaInJsxExpression,
  );
  // 展开属性不经过 `checkGrammarJsxExpression`。
  assert_accepts("var x = <a {...(b, c)} {...b, c} />;", tsx());
  // parser.go `parseJsxAttributeValue` 的 TS1145。
  assert_error_with_options(
    tsx(),
    "<a b=1 />;",
    5,
    ParseErrorKind::ExpectedJsxAttributeValue,
  );
  assert_error_with_options(
    tsx(),
    "<a b= />;",
    6,
    ParseErrorKind::ExpectedJsxAttributeValue,
  );
  assert_error_with_options(
    tsx(),
    "<a {b} />;",
    4,
    ParseErrorKind::UnexpectedToken {
      expected: TokenKind::DotDotDot,
      found: TokenKind::Ident,
    },
  );
  assert_error_with_options(
    tsx(),
    "<a b={...c} />;",
    6,
    ParseErrorKind::ExpectedExpression,
  );
  assert_error_with_options(
    tsx(),
    "<a {...b, c} {/>;",
    14,
    ParseErrorKind::UnexpectedToken {
      expected: TokenKind::DotDotDot,
      found: TokenKind::Slash,
    },
  );
}

#[test]
fn names_cannot_contain_escapes() {
  for (source, offset) in [
    (r"<\u0061 />;", 1),
    (r"<a \u0062 />;", 3),
    (r"<a.\u0062 />;", 3),
    (r"<a:\u0062 />;", 3),
    (r"<A></\u0041>;", 5),
  ] {
    assert_error_with_options(tsx(), source, offset, ParseErrorKind::EscapeInJsxName);
  }
  // `-` 之后的转义不并入名称，作下一个属性名同样报错。
  assert_error_with_options(tsx(), r"<a-\u0062 />;", 3, ParseErrorKind::EscapeInJsxName);
}

#[test]
fn malformed_names() {
  assert_error_with_options(
    tsx(),
    "<#a />;",
    1,
    ParseErrorKind::UnexpectedToken {
      expected: TokenKind::Ident,
      found: TokenKind::PrivateName,
    },
  );
  assert_error_with_options(
    tsx(),
    "<a #b />;",
    3,
    ParseErrorKind::UnexpectedToken {
      expected: TokenKind::Ident,
      found: TokenKind::PrivateName,
    },
  );
  assert_error_with_options(tsx(), "<a.#b />;", 3, ParseErrorKind::ExpectedPropertyName);
  // `a:b.c` 之后的 `.` 由属性列表报错（tsc `parseJsxElementName` 不在命名空间名之后找 `.`）。
  assert_error_with_options(
    tsx(),
    "<a:b.c />;",
    4,
    ParseErrorKind::UnexpectedToken {
      expected: TokenKind::Greater,
      found: TokenKind::Dot,
    },
  );
  assert_error_with_options(
    tsx(),
    "<1 />;",
    1,
    ParseErrorKind::UnexpectedToken {
      expected: TokenKind::Ident,
      found: TokenKind::Number,
    },
  );
  assert_error_with_options(
    tsx(),
    "</a>;",
    1,
    ParseErrorKind::UnexpectedToken {
      expected: TokenKind::Ident,
      found: TokenKind::Slash,
    },
  );
}

#[test]
fn tsx_type_arguments_on_tags() {
  assert_shapes_with_options(
    &[
      ("<C<T> />", "(jsx <C<(ref T)> />)"),
      (
        "<C<T, U> p=\"1\">x</C>",
        r#"(jsx <C<(ref T) (ref U)> 'p'="1"> "x")"#,
      ),
      ("<C<A<B>>></C>", "(jsx <C<(ref A (ref B))>>)"),
    ],
    tsx(),
  );
  assert_error_with_options(tsx(), "<C<> />;", 3, ParseErrorKind::ExpectedType);
  // JavaScript 文件不解析标签的类型实参（tsc 的 `NodeFlagsJavaScriptFile`）。
  assert_error_with_options(
    jsx(),
    "<C<T> />;",
    2,
    ParseErrorKind::UnexpectedToken {
      expected: TokenKind::Greater,
      found: TokenKind::Less,
    },
  );
}

#[test]
fn tsx_generic_arrows_and_assertions() {
  for source in [
    "var f = <T,>(x: T) => x;",
    "var f = <T, U>(x: T) => x;",
    "var f = <T = U>(x: T) => x;",
    "var f = <T extends U>(x: T) => x;",
    "var f = <T extends {}>(x: T) => x;",
    "var f = <const T,>(x: T) => x;",
    "var f = <const T extends U>(x: T) => x;",
    "var f = async <T,>(x: T) => x;",
    "var f = async <T extends U>(x: T) => x;",
    "f(<T,>(x: T) => x);",
  ] {
    assert_accepts(source, tsx());
  }
  // 其余形式按 JSX 解析：`<T>` 是开始标签，`(x: T) =` 是文本，随后的 `>` 不能出现在文本中。
  assert_error_with_options(
    tsx(),
    "<T>(x: T) => x;",
    11,
    ParseErrorKind::UnexpectedJsxTextCharacter { character: '>' },
  );
  // `async <T>` 不是泛型箭头时 `async` 是名称，`<`、`>` 是关系运算，随后的 `:` 是语法错误（tsc 同样
  // 报 TS1005）。
  assert_error_with_options(
    tsx(),
    "async <T>(x: T) => x;",
    11,
    ParseErrorKind::UnexpectedToken {
      expected: TokenKind::RParen,
      found: TokenKind::Colon,
    },
  );
  // 尖括号类型断言在 TSX 中不存在。
  assert_error_with_options(tsx(), "<T>x;", 1, ParseErrorKind::UnclosedJsxElement);
  // `<T extends="…">` 与 `<T extends>` 是带 `extends` 属性的元素。
  assert_shapes_with_options(
    &[
      ("<T extends=\"x\" />", r#"(jsx <T 'extends'="x" />)"#),
      ("<T extends>x</T>", r#"(jsx <T 'extends'> "x")"#),
      ("<T extends />", "(jsx <T 'extends' />)"),
    ],
    tsx(),
  );
  // TypeScript 模式照旧。
  let ts = ParseOptions::default();
  assert_accepts("var f = <T>(x: T) => x; var y = <T>x;", ts);
}

#[test]
fn jsx_follows_javascript() {
  // JavaScript 的规则不变：没有类型，严格模式由 Module 或指令决定。
  assert_accepts("with (a) <b />;", jsx());
  assert_error(
    "var x: T = <a />;",
    jsx(),
    5,
    ParseErrorKind::UnexpectedToken {
      expected: TokenKind::Semi,
      found: TokenKind::Colon,
    },
  );
  assert_error(
    "with (a) <b />;",
    jsx().with_source_type(SourceType::Module),
    0,
    ParseErrorKind::WithInStrictMode,
  );
  // 不识别 Annex B 的 HTML 风格注释（tsc 的 scanner 不识别）。
  assert_error(
    "x = 1; <!-- c\n",
    jsx(),
    8,
    ParseErrorKind::UnexpectedToken {
      expected: TokenKind::Ident,
      found: TokenKind::Bang,
    },
  );
  // JavaScript 模式中 `<` 不能开始表达式。
  assert_error(
    "var x = <a />;",
    ParseOptions::default().with_language(Language::JavaScript),
    8,
    ParseErrorKind::ExpectedExpression,
  );
}

#[test]
fn nesting_depth_counts_elements() {
  let deep = "<a>".repeat(100_000) + &"</a>".repeat(100_000);
  assert_error(
    &format!("{PREFIX}{deep};"),
    tsx(),
    // 初始值表达式计一层，第 256 层是第 255 个元素。
    PREFIX.len() + 3 * 255,
    ParseErrorKind::NestingTooDeep { limit: 256 },
  );
  let options = tsx().with_max_nesting_depth(4);
  assert_accepts("var x = <a><b><c /></b></a>;", options);
  assert_error(
    "var x = <a><b><c><d /></c></b></a>;",
    options,
    17,
    ParseErrorKind::NestingTooDeep { limit: 4 },
  );
}

/// 标签名 `A.b.b…` 的长度不受嵌套深度限制，比较首尾标签的名称时不能递归（tsc
/// `tsc/internal/ast/utilities.go` `TagNamesAreEquivalent`）。
#[test]
fn long_tag_names_do_not_recurse() {
  let members = ".b".repeat(100_000);
  for options in [jsx(), tsx()] {
    assert_accepts(&format!("<A{members}></A{members}>;"), options);
    // 只有最左的名称不同，要比较到最后一段。
    assert_error(
      &format!("<A{members}></B{members}>;"),
      options,
      "<A></".len() + members.len(),
      ParseErrorKind::JsxClosingTagMismatch,
    );
  }
}

#[test]
fn semantic_model_reads_component_names() {
  let arena = Bump::new();
  let src = "<A.B c={d} {...e}><F /><div g={h} />{i}</A.B>;";
  for language in [Language::Jsx, Language::Tsx] {
    let options = ParseOptions::default().with_language(language);
    let tree = syntax::parse(src, &arena, options).unwrap();
    let model = semantic::analyze(&tree, AnalyzeOptions { check: true }).unwrap();
    let names: Vec<_> = model
      .unresolved()
      .map(|n| tree.ast().identifier_name(n.node))
      .collect();
    // 结束标签不再访问；固有元素名、属性名与成员名不是引用。
    assert_eq!(names, ["A", "d", "e", "F", "h", "i"], "{language:?}");
  }
  // JavaScript 的作用域检查照常进行。
  assert_error(
    "let a; let a = <b />;",
    jsx(),
    11,
    ParseErrorKind::Redeclaration,
  );
}
