//! ESTree 输出（`crate::estree` 与 `js/estree.mjs`）。
//!
//! 完整的形状由 `estree_snapshots` 示例与快照逐字段对照；这里覆盖映射表的每类写法、要在输出时扫描的
//! 位置，以及快照中少见的输入。形状依据 [ESTree](https://github.com/estree/estree)，JSX 节点依据
//! [TypeScript-ESTree](https://typescript-eslint.io/packages/typescript-estree/)。TypeScript 在 [`typescript`]。

use super::js_wire::TempDir;
use crate::estree::{comments_to_json, to_json};
use crate::{CommentMode, Language, ParseOptions, Proposals, SourceType, syntax};
use bumpalo::Bump;
use std::fs;
use std::path::Path;
use std::process::Command;

mod typescript;

fn script() -> ParseOptions {
  ParseOptions::default()
    .with_language(Language::JavaScript)
    .with_proposals(Proposals::ALL)
}

fn module() -> ParseOptions {
  script().with_source_type(SourceType::Module)
}

fn jsx() -> ParseOptions {
  script().with_language(Language::Jsx)
}

fn ts() -> ParseOptions {
  script().with_language(Language::TypeScript)
}

fn tsx() -> ParseOptions {
  script().with_language(Language::Tsx)
}

fn dts() -> ParseOptions {
  script().with_language(Language::TypeScriptDeclaration)
}

fn json(source: &str, options: ParseOptions) -> String {
  let arena = Bump::new();
  let parsed = syntax::parse_checked(source, &arena, options)
    .unwrap_or_else(|error| panic!("{source:?}: {}", error.display_with(source)));
  to_json(&parsed).unwrap()
}

/// 输出中含有每一段 `parts`。
fn assert_contains(source: &str, options: ParseOptions, parts: &[&str]) {
  let json = json(source, options);
  for part in parts {
    assert!(json.contains(part), "{source:?} 没有 {part}：\n{json}");
  }
}

/// 源码中 `text` 首次出现处的 `"start":…,"end":…`，按 UTF-16 码元计。
fn range(source: &str, text: &str) -> String {
  let start = source.find(text).unwrap();
  let units = |end: usize| source[..end].encode_utf16().count();
  format!(
    r#""start":{},"end":{}"#,
    units(start),
    units(start + text.len())
  )
}

/// 类型为 `ty` 的节点恰好覆盖 `text`。
fn assert_node(source: &str, options: ParseOptions, ty: &str, text: &str) {
  let node = format!(r#"{{"type":"{ty}",{}"#, range(source, text));
  assert_contains(source, options, &[&node]);
}

#[test]
fn writes_a_whole_program() {
  assert_eq!(
    json("x = 1;", script()),
    concat!(
      r#"{"type":"Program","start":0,"end":6,"sourceType":"script","hashbang":null,"body":["#,
      r#"{"type":"ExpressionStatement","start":0,"end":6,"expression":"#,
      r#"{"type":"AssignmentExpression","start":0,"end":5,"#,
      r#""left":{"type":"Identifier","start":0,"end":1,"name":"x"},"operator":"=","#,
      r#""right":{"type":"Literal","start":4,"end":5,"value":1,"raw":"1"}}}]}"#,
    )
  );
  assert_eq!(
    json("", module()),
    r#"{"type":"Program","start":0,"end":0,"sourceType":"module","hashbang":null,"body":[]}"#
  );
}

/// 按枚举、标志或子节点种类选择类型与字段。
#[test]
fn chooses_shapes() {
  let type_of = |ty: &str| format!(r#"{{"type":"{ty}""#);
  for (source, ty) in [
    ("a + b;", "BinaryExpression"),
    ("a && b;", "LogicalExpression"),
    ("a ?? b;", "LogicalExpression"),
    ("class C { x; }", "PropertyDefinition"),
    ("class C { accessor x; }", "AccessorProperty"),
  ] {
    assert_contains(source, script(), &[&type_of(ty)]);
  }
  for (source, fields) in [
    ("++a;", r#""operator":"++","prefix":true"#),
    ("a--;", r#""operator":"--","prefix":false"#),
    ("a?.b;", r#""computed":false,"optional":true"#),
    ("a[b];", r#""computed":true,"optional":false"#),
    ("() => {};", r#""body":[]},"expression":false"#),
    ("() => 1;", r#""raw":"1"},"expression":true"#),
    ("[, a];", r#""elements":[null,{"#),
    ("async function* f() {}", r#""generator":true,"async":true"#),
  ] {
    assert_contains(source, script(), &[fields]);
  }
  for (source, phase) in [
    ("import a from 'a';", r#""attributes":[],"phase":null"#),
    (
      "import source a from 'a';",
      r#""attributes":[],"phase":"source""#,
    ),
    (
      "import defer * as a from 'a';",
      r#""attributes":[],"phase":"defer""#,
    ),
  ] {
    assert_contains(source, module(), &[phase]);
  }
}

/// 指令是函数体与 Program 开头的字符串字面量语句（ES2026 §11.2.1），`directive` 是引号内的原文。
/// 普通语句块、带括号的字符串与其后的语句没有指令。
#[test]
fn marks_directives() {
  for (source, count) in [
    ("'use strict'; 'b'; 1; 'c';", 2),
    ("('use strict'); 'b';", 0),
    ("'a' + 'b'; 'c';", 0),
    ("{ 'a'; }", 0),
    ("function f() { 'a'; }", 1),
    ("() => { 'a'; };", 1),
    ("({ get a() { 'a'; } });", 1),
    ("class C { static { 'a'; } }", 0),
  ] {
    let found = json(source, script()).matches(r#""directive":"#).count();
    assert_eq!(found, count, "{source}");
  }
  assert_contains(r"'\u0061';", script(), &[r#""directive":"\u005cu0061""#]);
}

/// ESTree 的 Pattern 不含 `ParenthesizedExpression`：赋值目标外层的括号不输出，其他括号保留。
#[test]
fn drops_parentheses_around_assignment_targets() {
  for source in [
    "(a) = 1;",
    "((a.b)) = 1;",
    "(a)++;",
    "[(a), ...(b)] = c;",
    "({ a: (b), c: (d) = 1, ...(e) } = f);",
    "for ((a) of b);",
    "for ((a) in b);",
  ] {
    let outer = usize::from(source.starts_with("({"));
    let found = json(source, script())
      .matches("ParenthesizedExpression")
      .count();
    assert_eq!(found, outer, "{source}");
  }
  for source in ["(a);", "({ a: (b) });", "[(a)];", "a = (b);"] {
    assert!(json(source, script()).contains("ParenthesizedExpression"));
  }
}

/// AST 没有记录的 `{`：从相邻节点的末尾起扫描，注释中的 `{` 不算。
#[test]
fn finds_body_braces() {
  for (source, body) in [
    ("function f() {}", "{}"),
    ("function f(a, b = { c: 1 },) /* { */ { a }", "{ a }"),
    ("(function () // {\n{ a });", "{ a }"),
    ("function 函数() /* 😀 { */ { a }", "{ a }"),
    ("({ m({ a }) { b } });", "{ b }"),
    // Annex B 的 HTML 风格注释（§B.1.1）只在 Script 中出现
    ("function f() <!-- {\n{ a }", "{ a }"),
    ("function f()\n--> {\n{ a }", "{ a }"),
  ] {
    assert_node(source, script(), "BlockStatement", body);
  }
  for (source, body) in [
    ("class C {}", "{}"),
    ("(class {});", "{}"),
    ("(class /* { */ extends B /* { */ { a });", "{ a }"),
    ("class C extends f({ a: 1 }) { b }", "{ b }"),
    ("(@d({ a: 1 }) class { b });", "{ b }"),
  ] {
    assert_node(source, script(), "ClassBody", body);
  }
}

/// `export` 之前的装饰器属于 class，但不在 class 与 export 声明的范围内；其余写法从首个装饰器开始。
#[test]
fn decorated_class_ranges() {
  for (source, export, class) in [
    (
      "@d /* export */ export class C {}",
      "export class C {}",
      "class C {}",
    ),
    (
      "@a @b() export default class {}",
      "export default class {}",
      "class {}",
    ),
    (
      "export @d class C {}",
      "export @d class C {}",
      "@d class C {}",
    ),
    (
      "export default @d class {}",
      "export default @d class {}",
      "@d class {}",
    ),
  ] {
    // 注释中也有 `export`，取最后一处。
    let from = source.rfind(export).unwrap();
    let ty = if source.contains("default") {
      "ExportDefaultDeclaration"
    } else {
      "ExportNamedDeclaration"
    };
    let end = source.len();
    let class = source.rfind(class).unwrap();
    assert_contains(
      source,
      module(),
      &[
        &format!(r#"{{"type":"{ty}","start":{from},"end":{end}"#),
        &format!(r#"{{"type":"ClassDeclaration","start":{class},"end":{end}"#),
      ],
    );
  }
  assert_node(
    "@d class C {}",
    script(),
    "ClassDeclaration",
    "@d class C {}",
  );
}

/// `new.target` 与 `import.meta` 的两个标识符之间可以有注释。
#[test]
fn meta_property_names() {
  let source = "function f() { new /* a */ . /* b */ target; }";
  assert_node(source, script(), "Identifier", "new");
  assert_node(source, script(), "Identifier", "target");
  let source = "import /* a */ . /* b */ meta;";
  assert_node(source, module(), "Identifier", "import");
  assert_node(source, module(), "Identifier", "meta");
}

/// 位置按 UTF-16 码元计：U+FEFF 是一个码元，补充平面的字符是两个，CRLF 是两个。
#[test]
fn positions_are_utf16() {
  for source in [
    "\u{FEFF}'😀'; a;",
    "/* 汉字 */\r\n'\u{2028}'; a;",
    // 超过一个换算块
    &format!("/*{}*/ a;", "é😀".repeat(100)),
  ] {
    assert_node(source, script(), "Identifier", "a");
  }
}

/// 注释的位置同样按 UTF-16 码元计，内容按 JSON 转义；HTML 风格的注释（ES2026 §B.1.1）也是 `Line`。
#[test]
fn writes_comments() {
  let source = "/*😀\"\n*/ a; // b\\\n<!--c\n--> d";
  let arena = Bump::new();
  let options = script().with_comments(CommentMode::Collect);
  let parsed = syntax::parse(source, &arena, options).unwrap();
  let comment = |ty: &str, value: &str, text: &str| {
    format!(
      r#"{{"type":"{ty}","value":"{value}",{}}}"#,
      range(source, text)
    )
  };
  let expected = [
    comment("Block", r"😀\u0022\u000a", "/*😀\"\n*/"),
    comment("Line", r" b\u005c", r"// b\"),
    comment("Line", "c", "<!--c"),
    comment("Line", " d", "--> d"),
  ];
  assert_eq!(
    comments_to_json(parsed.ast()),
    format!("[{}]", expected.join(","))
  );

  let parsed = syntax::parse(source, &arena, script()).unwrap();
  assert_eq!(comments_to_json(parsed.ast()), "[]");
}

#[test]
fn hashbang_comment() {
  // §12.5 HashbangComment：直到行终止符，不含行终止符。
  for (source, value, end) in [
    ("#!", "", 2),
    ("#!/bin/😀\n1;", "/bin/😀", 9),
    ("#!a\r\n1;", "a", 3),
    ("#!a\u{2028}1;", "a", 3),
  ] {
    let hashbang =
      format!(r#""hashbang":{{"type":"Hashbang","start":0,"end":{end},"value":"{value}"}}"#);
    assert_contains(source, script(), &[&hashbang]);
  }
}

/// JSON 表示不了的值。
#[test]
fn literal_values() {
  for (source, fields) in [
    ("1e999;", r#""value":1e400,"raw":"1e999""#),
    ("1e21;", r#""value":1e21,"#),
    ("0x10;", r#""value":16,"raw":"0x10""#),
    ("0.1;", r#""value":0.1,"#),
    ("5e-324;", r#""value":5e-324,"#),
    ("1_0n;", r#""value":null,"raw":"1_0n","bigint":"10""#),
    ("0xffn;", r#""bigint":"255""#),
    ("0b0n;", r#""bigint":"0""#),
    (
      "0xFFFFFFFFFFFFFFFFFFFFFFFFn;",
      r#""bigint":"79228162514264337593543950335""#,
    ),
    // 低位的 0 不能丢：0o1 后接 40 个 0 是 2^120
    (
      "0o10000000000000000000000000000000000000000n;",
      r#""bigint":"1329227995784915872903807060280344576""#,
    ),
    (
      "/a\\/b/vd;",
      concat!(
        r#""value":null,"raw":"/a\u005c/b/vd","#,
        r#""regex":{"pattern":"a\u005c/b","flags":"dv"}"#
      ),
    ),
    // 孤立的代理项
    (r"'a\ud800';", r#""value":"a\ud800""#),
    (r"'\n\x00';", r#""value":"\u000a\u0000""#),
    // §12.9.6：标签模板中的非法转义没有 cooked 值
    (r"t`\u`;", r#""value":{"raw":"\u005cu","cooked":null}"#),
    ("`a${b}c`;", r#""cooked":"a"},"tail":false"#),
    ("`a${b}c`;", r#""cooked":"c"},"tail":true"#),
  ] {
    assert_contains(source, script(), &[fields]);
  }
}

#[test]
fn writes_a_whole_jsx_element() {
  assert_eq!(
    json("<a b='c'>{d}</a>", jsx()),
    concat!(
      r#"{"type":"Program","start":0,"end":16,"sourceType":"script","hashbang":null,"body":["#,
      r#"{"type":"ExpressionStatement","start":0,"end":16,"expression":"#,
      r#"{"type":"JSXElement","start":0,"end":16,"#,
      r#""openingElement":{"type":"JSXOpeningElement","start":0,"end":9,"#,
      r#""name":{"type":"JSXIdentifier","start":1,"end":2,"name":"a"},"#,
      r#""attributes":[{"type":"JSXAttribute","start":3,"end":8,"#,
      r#""name":{"type":"JSXIdentifier","start":3,"end":4,"name":"b"},"#,
      r#""value":{"type":"Literal","start":5,"end":8,"value":"c","raw":"'c'"}}],"#,
      r#""selfClosing":false},"#,
      r#""children":[{"type":"JSXExpressionContainer","start":9,"end":12,"#,
      r#""expression":{"type":"Identifier","start":10,"end":11,"name":"d"}}],"#,
      r#""closingElement":{"type":"JSXClosingElement","start":12,"end":16,"#,
      r#""name":{"type":"JSXIdentifier","start":14,"end":15,"name":"a"}}}}]}"#,
    )
  );
}

/// 标签名是 JSX 自己的节点，不是表达式的 `Identifier`、`ThisExpression` 与 `MemberExpression`；
/// 属性与子节点中的表达式不受影响。
#[test]
fn jsx_tag_names() {
  for source in ["<A />", "<a-b />", "<日本語 />", "<var></var>", "<this />"] {
    let name = source.trim_start_matches('<').split([' ', '>']).next();
    let name = name.unwrap();
    let node = format!(
      r#""name":{{"type":"JSXIdentifier",{},"name":"{name}"}}"#,
      range(source, name)
    );
    assert_contains(source, jsx(), &[&node]);
  }
  assert_contains(
    "<this . a.b />",
    jsx(),
    &[concat!(
      r#""name":{"type":"JSXMemberExpression","start":1,"end":11,"#,
      r#""object":{"type":"JSXMemberExpression","start":1,"end":9,"#,
      r#""object":{"type":"JSXIdentifier","start":1,"end":5,"name":"this"},"#,
      r#""property":{"type":"JSXIdentifier","start":8,"end":9,"name":"a"}},"#,
      r#""property":{"type":"JSXIdentifier","start":10,"end":11,"name":"b"}}"#
    )],
  );
  assert_contains(
    "<a:b-c />",
    jsx(),
    &[concat!(
      r#""name":{"type":"JSXNamespacedName","start":1,"end":6,"#,
      r#""namespace":{"type":"JSXIdentifier","start":1,"end":2,"name":"a"},"#,
      r#""name":{"type":"JSXIdentifier","start":3,"end":6,"name":"b-c"}}"#
    )],
  );
  let source = "<A.b c={d.e}>{this}</A.b>";
  assert_node(source, jsx(), "MemberExpression", "d.e");
  assert_node(source, jsx(), "ThisExpression", "this");
}

#[test]
fn jsx_attributes_and_children() {
  for (source, ty, text) in [
    ("<a {...b.c} />", "JSXSpreadAttribute", "{...b.c}"),
    ("<a>{ ...b }</a>", "JSXSpreadChild", "{ ...b }"),
    ("<a b=<c /> />", "JSXElement", "<c />"),
    ("<a b=<></> />", "JSXFragment", "<></>"),
    ("<a n:b={1} />", "JSXNamespacedName", "n:b"),
    ("<a n:b={1} />", "JSXExpressionContainer", "{1}"),
  ] {
    assert_node(source, jsx(), ty, text);
  }
  for (source, fields) in [
    ("<a b />", r#""name":"b"},"value":null}"#),
    (
      "<a />",
      r#""attributes":[],"selfClosing":true},"children":[],"closingElement":null"#,
    ),
  ] {
    assert_contains(source, jsx(), &[fields]);
  }
  // 空的表达式容器：范围在两个括号之间，含空白与注释。
  for (source, start, end) in [("<a>{}</a>", 4, 4), ("<a>{ /* } */ }</a>", 4, 13)] {
    let empty =
      format!(r#""expression":{{"type":"JSXEmptyExpression","start":{start},"end":{end}}}"#);
    assert_contains(source, jsx(), &[&empty]);
  }
}

/// AST 没有记录 `<>` 与 `</>`：两个标签都可以含空白与注释，注释中的 `>` 不算。
#[test]
fn jsx_fragment_tags() {
  for (source, opening, closing) in [
    ("<></>", "<>", "</>"),
    ("<> </>", "<>", "</>"),
    ("<>=</>", "<>", "</>"),
    ("< /* > */ ></ /* > */ >", "< /* > */ >", "</ /* > */ >"),
    ("<// >\n>a{b}</>", "<// >\n>", "</>"),
    ("<><a></a></ >", "<>", "</ >"),
  ] {
    assert_node(source, jsx(), "JSXOpeningFragment", opening);
    let start = source.len() - closing.len();
    let closing = format!(
      r#""closingFragment":{{"type":"JSXClosingFragment","start":{start},"end":{}}}"#,
      source.len()
    );
    assert_contains(source, jsx(), &[&closing]);
  }
}

/// `value` 已解码字符引用，`raw` 是原文；JSX 属性字符串不解析 `\` 转义。
#[test]
fn jsx_text_values() {
  for (source, fields) in [
    (
      "<a>&amp; &no;</a>",
      r#"{"type":"JSXText","start":3,"end":13,"value":"& &no;","raw":"&amp; &no;"}"#,
    ),
    (
      "<a>\n b\n</a>",
      r#""value":"\u000a b\u000a","raw":"\u000a b\u000a""#,
    ),
    ("<a>&#xD800;</a>", r#""value":"\ud800","raw":"&#xD800;""#),
    (
      r#"<a b="&lt;\n" />"#,
      r#""value":"<\u005cn","raw":"\u0022&lt;\u005cn\u0022""#,
    ),
  ] {
    assert_contains(source, jsx(), &[fields]);
  }
  // 位置按 UTF-16 码元计
  let source = "<é.b c='😀'>汉{a}😀</é.b>";
  for (ty, text) in [
    ("JSXText", "汉"),
    ("JSXExpressionContainer", "{a}"),
    ("JSXClosingElement", "</é.b>"),
  ] {
    assert_node(source, jsx(), ty, text);
  }
}

const LONG: usize = 100_000;

/// 不受嵌套深度限制的长链：源码、选项，以及输出中重复 [`LONG`] 次的节点类型。
fn long_chains() -> [(String, ParseOptions, &'static str); 5] {
  let names = ".b".repeat(LONG);
  [
    (
      format!("a{};", " + a".repeat(LONG)),
      script(),
      "BinaryExpression",
    ),
    (format!("<A{names} />;"), jsx(), "JSXMemberExpression"),
    (
      format!("type A = typeof this{names};"),
      ts(),
      "TSQualifiedName",
    ),
    (
      format!("class A implements a{names} {{}}"),
      ts(),
      "MemberExpression",
    ),
    (format!("namespace a{names} {{}}"), ts(), "TSQualifiedName"),
  ]
}

/// 输出长链不能递归。
#[test]
fn long_chains_do_not_recurse() {
  for (source, options, ty) in long_chains() {
    let json = json(&source, options);
    let node = format!(r#""type":"{ty}""#);
    assert_eq!(json.matches(&node).count(), LONG, "{ty}");
  }
}

/// 赋值目标 `this` 是表达式，只有 TypeScript 的参数 `this` 输出为 `Identifier`。
///
/// JavaScript 中对 `this` 赋值是早期错误（ES2026 §8.6.4 的 AssignmentTargetType 为 *invalid*），恢复解析仍把它
/// 留在树中；TypeScript 模式接受，tsc 报告的是 checker 的普通诊断。
#[test]
fn assignment_to_this_is_an_expression() {
  for source in [
    "this = a;",
    "(this) += a;",
    "this++;",
    "[this] = a;",
    "({ a: this } = a);",
    "for (this of a);",
  ] {
    for options in [script(), ts()] {
      let arena = Bump::new();
      let recovered = syntax::parse_recovering(source, &arena, options);
      let expected = usize::from(!options.language.is_typescript());
      assert_eq!(recovered.diagnostics.len(), expected, "{source}");
      let json = to_json(&recovered.parsed).unwrap();
      let node = format!(r#"{{"type":"ThisExpression",{}}}"#, range(source, "this"));
      assert!(json.contains(&node), "{source}：\n{json}");
    }
  }
  assert_node("function f(this) {}", ts(), "Identifier", "this");
}

/// `js/estree.mjs` 与 `to_json`、`comments_to_json` 的结果一致；JSON 表示不了的值在 JavaScript 中是真正的值。
#[test]
fn javascript_builds_the_same_tree() {
  let cases = [
    ("#!a\n'use strict'; 1;", script()),
    (
      "\u{FEFF}/* 😀 */ function f(a) /* { */ { 'b\\ud800'; }",
      script(),
    ),
    ("function f()\n--> {\n{ a }", script()),
    // `{` 之前的各种空白与注释；紧挨着标点的注释开头不是标点
    (
      "function f()\t\u{b}\u{a0}\u{3000}\u{feff}\r\n\u{2028}{ a } function g()/*{*/{ b }",
      script(),
    ),
    ("function f()//{\n{ a } function g()<!--{\n{ b }", script()),
    // 各种宽度的字符反复交替，父节点跨过其中多段
    (
      "f('é中😀中é', 名é, { 𠮷: '中' }); (a) => { 名.b = 'é'; /* 😀 */ }; '😀'; c;",
      script(),
    ),
    // 名称含转义时与节点的原文不同，不能直接截取源码
    (
      "'é'; \\u0061b = é名.\\u{62}c; 名é: for (;;) break 名\\u00e9;",
      script(),
    ),
    ("/**/ --> 😀\na <!-- \"\\\n// b", script()),
    ("a = { b, c: 0xFFn, d: /e/giu, f: 1e999 };", script()),
    (
      "({ a: (b), c = 1, ...(d) } = [(e), , ...(f.g)] = h);",
      script(),
    ),
    ("for ((a) of b) (c)++;", script()),
    (
      "function f(a) { 'x'; new.target } (a) => { 'b'; }, b => c;",
      script(),
    ),
    (
      "t`a${b}\\u`; `c`; a?.b?.[c]; async () => { for await (a of b); };",
      script(),
    ),
    (
      "class A extends B { static #a = 1; @d get [b]() {} accessor c; static { a; } }",
      script(),
    ),
    ("@d export class C {}", module()),
    ("@a @b() /* export */ export default class {}", module()),
    (
      "import a, { b, c as d } from 'e' with { f: 'g' }; export { a, b as 'c' };",
      module(),
    ),
    (
      "import defer * as a from 'b'; import.source('c'); export * as d from 'e';",
      module(),
    ),
    ("import /* a */ . meta;", module()),
    (
      "<A.b.c d e=\"1&lt;\" n:f={g.h} {...i}>&#xD800;{j}{...k}{/* } */}<p-q /></A.b.c>;",
      jsx(),
    ),
    ("(<this.a b=<this /> />) < /* > */ x;", jsx()),
    ("< /* > */ >😀<></>{ }<a:b></a:b></ >;", jsx()),
    // TypeScript
    (
      "'use strict'; \"b\"; function f<T>(this: A, { b }: C = d, ...[e]: F): { g: h } { 'i'; } a = { b };",
      ts(),
    ),
    (
      "declare function f(a?: B): asserts a is C; let a!: B; try {} catch (e: any) {}",
      ts(),
    ),
    (
      "class A<B> extends c.d<E> implements F.G<H>, I, j(), k[l], m?.n<O> { constructor(@a private b?, \
       @c ...d: E) {} static [f]: G; o!: p; get h(): I { } j?(); k?: l; declare readonly 'm': N }",
      ts(),
    ),
    (
      "@a abstract class A { abstract b(); protected abstract accessor c: D; abstract e; }",
      ts(),
    ),
    (
      "a<b>(); a<b>?.(); a?.<b>(); new a<b>; a<b>`c${d}e`; a?.b<c>; f<g>; <a>b!; c as d satisfies e;",
      ts(),
    ),
    // `<` 紧邻名称，或隔着空白、换行与含 `<` 的注释
    (
      "a<b>(); é <b>(); a /* < */ <b>(); 名\n<b>(); a // <\n<b>(); let \\u0061: A<B>, c: A /* < */ <B>;",
      ts(),
    ),
    (
      "namespace A.global.B { 'c'; export import d = e.f; } declare module '*.g' with { h: 'i' };",
      ts(),
    ),
    (
      "declare module 'a' { export = b; } declare global { } enum C { d = 1, 'e' }",
      ts(),
    ),
    (
      "interface A<in out B, C extends D = E> extends F.G<H>, I { j?: K; get l(): M; n<O>(p): q; \
       (): r; new (): s; readonly [t: string]: u }",
      dts(),
    ),
    (
      "type A = { -readonly [B in C as D]+?: E } | [f?: G, ...h: I[]] & [J?, ...K] | (new () => L) | M[N];",
      ts(),
    ),
    (
      "type A = typeof this.b<C> | typeof import('d', { with: { e: 'f' } }).g.h<I> | `j${K}l` | null | 1;",
      ts(),
    ),
    (
      "type A<B> = B extends (infer C extends D)[] ? keyof (readonly H[]) : <const E>(this: F) => this is G;",
      ts(),
    ),
    (
      "import type A from 'a'; import { type B, c } from 'd'; import type e = require('f'); \
       export { type B, c }; export type { B as D }; export type * as g from 'h'; export declare const i;",
      module().with_language(Language::TypeScript),
    ),
    (
      "return new.target;",
      script().with_source_type(SourceType::CommonJs),
    ),
    ("export as namespace A; export default A;", {
      module().with_language(Language::TypeScriptDeclaration)
    }),
    ("<A.b<C> d>{e as f}</A.b>; <T,>(a: T) => a;", tsx()),
  ];
  let directory = TempDir::new();
  for (index, (source, options)) in cases.iter().enumerate() {
    let arena = Bump::new();
    let options = options.with_comments(CommentMode::Collect);
    let parsed = syntax::parse_checked(source, &arena, options)
      .unwrap_or_else(|error| panic!("{source:?}: {}", error.display_with(source)));
    let write = |name: &str, bytes: &[u8]| {
      fs::write(directory.path().join(format!("{index}.{name}")), bytes).unwrap();
    };
    write("bin", &parsed.ast().to_wire_bytes().unwrap());
    write("js", source.as_bytes());
    write("json", to_json(&parsed).unwrap().as_bytes());
    write("comments", comments_to_json(parsed.ast()).as_bytes());
    let source_type = match options.source_type {
      SourceType::Script => "script",
      SourceType::Module => "module",
      SourceType::CommonJs => "commonjs",
    };
    write("type", source_type.as_bytes());
    let language = match options.language {
      Language::JavaScript => "js",
      Language::Jsx => "jsx",
      Language::TypeScript => "ts",
      Language::Tsx => "tsx",
      Language::TypeScriptDeclaration => "dts",
    };
    write("language", language.as_bytes());
  }
  // 长链只检查能够完成与节点的数量。
  for (index, (source, options, ty)) in long_chains().into_iter().enumerate() {
    let arena = Bump::new();
    let parsed = syntax::parse(&source, &arena, options).unwrap();
    let wire = parsed.ast().to_wire_bytes().unwrap();
    let write = |name: &str, bytes: &[u8]| {
      fs::write(directory.path().join(format!("long{index}.{name}")), bytes).unwrap();
    };
    write("bin", &wire);
    write("js", source.as_bytes());
    write("node", ty.as_bytes());
    let language = match options.language {
      Language::JavaScript => "js",
      Language::Jsx => "jsx",
      _ => "ts",
    };
    write("language", language.as_bytes());
  }

  let check = r#"
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
const { toComments, toEstree } = await import(pathToFileURL(process.argv[1]));
const text = (name) =>
    new TextDecoder("utf-8", { ignoreBOM: true }).decode(readFileSync(name));
// 换成 JSON 能表示的写法。
const plain = (value) => {
    if (typeof value === "bigint" || value instanceof RegExp) return null;
    if (Array.isArray(value)) return value.map(plain);
    if (value === null || typeof value !== "object") return value;
    return Object.fromEntries(Object.entries(value).map(([key, item]) => [key, plain(item)]));
};
const count = Number(process.argv[2]);
const check = (i) => {
    const options = { language: text(`${i}.language`), sourceType: text(`${i}.type`) };
    const program = toEstree(readFileSync(`${i}.bin`), text(`${i}.js`), options);
    assert.deepStrictEqual(plain(program), JSON.parse(text(`${i}.json`)), text(`${i}.js`));
    return program;
};
const values = [];
let shared = 0;
for (let i = 0; i < count; i++) {
    const program = check(i);
    const comments = toComments(readFileSync(`${i}.bin`), text(`${i}.js`));
    assert.deepStrictEqual(comments, JSON.parse(text(`${i}.comments`)), text(`${i}.js`));
    // 每个对象只属于一个父节点。
    const seen = new Set();
    const walk = (value) => {
        if (value === null || typeof value !== "object" || value instanceof RegExp) {
            if (typeof value === "bigint" || value === Infinity) values.push(value);
            return;
        }
        if (seen.has(value)) shared++;
        seen.add(value);
        for (const item of Object.values(value)) {
            if (item instanceof RegExp) values.push(item);
            walk(item);
        }
    };
    walk(program);
}
assert.equal(shared, 0);
assert.deepStrictEqual(values, [255n, /e/giu, Infinity]);

for (let i = 0; i < Number(process.argv[3]); i++) {
    const options = { language: text(`long${i}.language`), sourceType: "script" };
    const type = text(`long${i}.node`);
    let count = 0;
    const rest = [toEstree(readFileSync(`long${i}.bin`), text(`long${i}.js`), options)];
    for (let value; (value = rest.pop()) !== undefined; ) {
        if (value === null || typeof value !== "object") continue;
        if (value.type === type) count++;
        for (const item of Object.values(value)) rest.push(item);
    }
    assert.equal(count, 100_000, type);
}
// 已经生成几十万个节点，`Identifier` 改由第二份构造函数创建，结果不变。
for (let i = 0; i < count; i++) check(i);
const wire = readFileSync("0.bin");
for (const options of [
    { language: "flow", sourceType: "script" },
    { language: "toString", sourceType: "script" },
    { sourceType: "script" },
    { language: "ts", sourceType: "cjs" },
])
    assert.throws(() => toEstree(wire, text("0.js"), options), /unknown/);
// 中途出错之后可以照常使用。第一个节点的 tag 在 36 字节的头部之后。
const corrupted = Uint8Array.from(wire);
corrupted[37] = 0xff;
const options = { language: text("0.language"), sourceType: text("0.type") };
assert.throws(() => toEstree(corrupted, text("0.js"), options), /unknown tag/);
assert.deepStrictEqual(plain(toEstree(wire, text("0.js"), options)), JSON.parse(text("0.json")));
"#;
  let module = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../js/estree.mjs");
  let output = Command::new("node")
    .args(["--input-type=module", "--eval", check, "--"])
    .arg(module)
    .arg(cases.len().to_string())
    .arg(long_chains().len().to_string())
    .current_dir(directory.path())
    .output()
    .expect("Node.js must be installed and available as 'node'");
  assert!(
    output.status.success(),
    "{}",
    String::from_utf8_lossy(&output.stderr)
  );
}
