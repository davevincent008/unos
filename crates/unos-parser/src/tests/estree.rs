//! ESTree 输出（`crate::estree` 与 `js/estree.mjs`）。
//!
//! 完整的形状由 `estree_snapshots` 示例与快照逐字段对照；这里覆盖映射表的每类写法、要在输出时扫描的
//! 位置，以及快照中少见的输入。形状依据 [ESTree](https://github.com/estree/estree)。

use super::js_wire::TempDir;
use crate::estree::{EstreeError, to_json};
use crate::{Language, ParseOptions, Proposals, SourceType, syntax};
use bumpalo::Bump;
use std::fs;
use std::path::Path;
use std::process::Command;

fn script() -> ParseOptions {
  ParseOptions::default()
    .with_language(Language::JavaScript)
    .with_proposals(Proposals::ALL)
}

fn module() -> ParseOptions {
  script().with_source_type(SourceType::Module)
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
fn unsupported_input_is_an_error() {
  let arena = Bump::new();
  let options = ParseOptions::default();
  let parsed = syntax::parse("a;", &arena, options).unwrap();
  let error = to_json(&parsed).unwrap_err();
  assert!(matches!(error, EstreeError::Language(Language::TypeScript)));
  assert_eq!(
    error.to_string(),
    "ESTree output does not support TypeScript yet"
  );

  let parsed = syntax::parse("<a />;", &arena, options.with_language(Language::Jsx)).unwrap();
  let error = to_json(&parsed).unwrap_err();
  assert!(matches!(error, EstreeError::Node(_)));
}

/// 左结合长链不受嵌套深度限制，输出不能递归。
#[test]
fn long_chains_do_not_recurse() {
  let source = format!("a{};", " + a".repeat(100_000));
  let json = json(&source, script());
  assert_eq!(json.matches("BinaryExpression").count(), 100_000);
}

/// `js/estree.mjs` 与 `to_json` 的结果一致；JSON 表示不了的值在 JavaScript 中是真正的值。
#[test]
fn javascript_builds_the_same_tree() {
  let cases = [
    ("#!a\n'use strict'; 1;", script()),
    (
      "\u{FEFF}/* 😀 */ function f(a) /* { */ { 'b\\ud800'; }",
      script(),
    ),
    ("function f()\n--> {\n{ a }", script()),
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
  ];
  let directory = TempDir::new();
  for (index, (source, options)) in cases.iter().enumerate() {
    let arena = Bump::new();
    let parsed = syntax::parse_checked(source, &arena, *options)
      .unwrap_or_else(|error| panic!("{source:?}: {}", error.display_with(source)));
    let write = |name: &str, bytes: &[u8]| {
      fs::write(directory.path().join(format!("{index}.{name}")), bytes).unwrap();
    };
    write("bin", &parsed.ast().to_wire_bytes().unwrap());
    write("js", source.as_bytes());
    write("json", to_json(&parsed).unwrap().as_bytes());
    let source_type = match options.source_type {
      SourceType::Script => "script",
      SourceType::Module => "module",
    };
    write("type", source_type.as_bytes());
  }
  // 长链只检查能够完成，并沿 `left` 走到底。
  let source = format!("a{};", " + a".repeat(100_000));
  let arena = Bump::new();
  let parsed = syntax::parse(&source, &arena, script()).unwrap();
  let chain = parsed.ast().to_wire_bytes().unwrap();
  fs::write(directory.path().join("chain.bin"), chain).unwrap();
  fs::write(directory.path().join("chain.js"), source).unwrap();

  let check = r#"
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
const { toEstree } = await import(pathToFileURL(process.argv[1]));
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
const values = [];
let shared = 0;
for (let i = 0; i < count; i++) {
    const options = { language: "js", sourceType: text(`${i}.type`) };
    const program = toEstree(readFileSync(`${i}.bin`), text(`${i}.js`), options);
    assert.deepStrictEqual(plain(program), JSON.parse(text(`${i}.json`)), text(`${i}.js`));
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

const options = { language: "js", sourceType: "script" };
let node = toEstree(readFileSync("chain.bin"), text("chain.js"), options).body[0].expression;
let depth = 0;
for (; node.type === "BinaryExpression"; node = node.left) depth++;
assert.equal(depth, 100_000);
assert.throws(
    () => toEstree(readFileSync("0.bin"), text("0.js"), { ...options, language: "ts" }),
    /does not support ts/,
);
"#;
  let module = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../js/estree.mjs");
  let output = Command::new("node")
    .args(["--input-type=module", "--eval", check, "--"])
    .arg(module)
    .arg(cases.len().to_string())
    .current_dir(directory.path())
    .output()
    .expect("Node.js must be installed and available as 'node'");
  assert!(
    output.status.success(),
    "{}",
    String::from_utf8_lossy(&output.stderr)
  );
}
