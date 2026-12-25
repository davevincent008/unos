//! tsc 语法节点的最小正例，补齐其他测试没有注明节点种类的部分；`ts_rule_coverage` 示例从用例表读取
//! 节点种类。
//!
//! 节点种类见 TypeScript main（核对时为 `89f33179`）的 `tsc/internal/ast/kind_generated.go`，由
//! `tsc/internal/parser/parser.go` 创建。AST 的划分与 tsc 不同，这里固定每种写法对应的节点及其 Span；
//! 各语法的细节由各自的测试覆盖。

use crate::{Language, ParseOptions, SourceType, parse_with_options};
use bumpalo::Bump;

/// tsc 的节点种类、源码、对应的 `NodeData` 变体，以及它的源码文本。
const NODES: &[(&str, &str, &str, &str)] = &[
  // 名称与字面量
  ("KindIdentifier", "a;", "Identifier", "a"),
  (
    "KindPrivateIdentifier",
    "class C { #a; }",
    "PrivateIdentifier",
    "#a",
  ),
  ("KindNumericLiteral", "1;", "NumberLiteral", "1"),
  ("KindStringLiteral", "a = 'b';", "StringLiteral", "'b'"),
  (
    "KindRegularExpressionLiteral",
    "/a/g;",
    "RegExpLiteral",
    "/a/g",
  ),
  // 模板的各段都是 TemplateElement，Span 不含定界符。
  (
    "KindNoSubstitutionTemplateLiteral",
    "`a`;",
    "TemplateLiteral",
    "`a`",
  ),
  ("KindTemplateHead", "`a${b}c${d}e`;", "TemplateElement", "a"),
  (
    "KindTemplateMiddle",
    "`a${b}c${d}e`;",
    "TemplateElement",
    "c",
  ),
  // 表达式
  ("KindThisKeyword", "this;", "ThisExpression", "this"),
  (
    "KindObjectLiteralExpression",
    "a = { b };",
    "ObjectExpression",
    "{ b }",
  ),
  (
    "KindPropertyAssignment",
    "a = { b: 1 };",
    "Property",
    "b: 1",
  ),
  (
    "KindShorthandPropertyAssignment",
    "a = { b };",
    "Property",
    "b",
  ),
  (
    "KindSpreadAssignment",
    "a = { ...b };",
    "SpreadElement",
    "...b",
  ),
  ("KindSpreadElement", "[...a];", "SpreadElement", "...a"),
  ("KindOmittedExpression", "[a, , b];", "Elision", ""),
  (
    "KindParenthesizedExpression",
    "(a);",
    "ParenthesizedExpression",
    "(a)",
  ),
  ("KindCallExpression", "a(b);", "CallExpression", "a(b)"),
  (
    "KindNewExpression",
    "new a(b);",
    "NewExpression",
    "new a(b)",
  ),
  ("KindNonNullExpression", "a!;", "NonNullExpression", "a!"),
  (
    "KindDeleteExpression",
    "delete a.b;",
    "UnaryExpression",
    "delete a.b",
  ),
  (
    "KindTypeOfExpression",
    "typeof a;",
    "UnaryExpression",
    "typeof a",
  ),
  ("KindVoidExpression", "void a;", "UnaryExpression", "void a"),
  ("KindPrefixUnaryExpression", "-a;", "UnaryExpression", "-a"),
  (
    "KindPrefixUnaryExpression",
    "++a;",
    "UpdateExpression",
    "++a",
  ),
  (
    "KindPostfixUnaryExpression",
    "a++;",
    "UpdateExpression",
    "a++",
  ),
  (
    "KindBinaryExpression",
    "a + b;",
    "BinaryExpression",
    "a + b",
  ),
  (
    "KindClassExpression",
    "(class {});",
    "ClassExpression",
    "class {}",
  ),
  // 绑定模式
  (
    "KindObjectBindingPattern",
    "var { a } = b;",
    "ObjectPattern",
    "{ a }",
  ),
  (
    "KindArrayBindingPattern",
    "var [a] = b;",
    "ArrayPattern",
    "[a]",
  ),
  // 语句与声明
  ("KindExpressionStatement", "a;", "ExpressionStatement", "a;"),
  (
    "KindForStatement",
    "for (;;) ;",
    "ForStatement",
    "for (;;) ;",
  ),
  (
    "KindForInStatement",
    "for (a in b) ;",
    "ForInStatement",
    "for (a in b) ;",
  ),
  (
    "KindForOfStatement",
    "for (a of b) ;",
    "ForOfStatement",
    "for (a of b) ;",
  ),
  ("KindLabeledStatement", "a: b;", "LabeledStatement", "a: b;"),
  (
    "KindBreakStatement",
    "while (a) break;",
    "BreakStatement",
    "break;",
  ),
  (
    "KindContinueStatement",
    "while (a) continue;",
    "ContinueStatement",
    "continue;",
  ),
  (
    "KindDefaultClause",
    "switch (a) { default: }",
    "SwitchCase",
    "default:",
  ),
  (
    "KindClassDeclaration",
    "class C {}",
    "ClassDeclaration",
    "class C {}",
  ),
  (
    "KindGetAccessor",
    "class C { get a() {} }",
    "MethodDefinition",
    "get a() {}",
  ),
  (
    "KindSetAccessor",
    "class C { set a(b) {} }",
    "MethodDefinition",
    "set a(b) {}",
  ),
  // 模块。NamedImports、NamedExports 与 NamespaceExport 没有单独的节点，由声明直接持有各项。
  (
    "KindNamedImports",
    "import { a, b } from 'm';",
    "ImportDeclaration",
    "import { a, b } from 'm';",
  ),
  (
    "KindImportSpecifier",
    "import { a as b } from 'm';",
    "ImportSpecifier",
    "a as b",
  ),
  (
    "KindNamespaceImport",
    "import * as a from 'm';",
    "ImportNamespaceSpecifier",
    "* as a",
  ),
  (
    "KindImportAttributes",
    "import 'm' with { a: 'b' };",
    "WithClause",
    "with { a: 'b' }",
  ),
  (
    "KindImportAttribute",
    "import 'm' with { a: 'b' };",
    "ImportAttribute",
    "a: 'b'",
  ),
  (
    "KindNamedExports",
    "export { a, b } from 'm';",
    "ExportNamedDeclaration",
    "export { a, b } from 'm';",
  ),
  (
    "KindExportSpecifier",
    "export { a as b } from 'm';",
    "ExportSpecifier",
    "a as b",
  ),
  (
    "KindNamespaceExport",
    "export * as a from 'm';",
    "ExportAllDeclaration",
    "export * as a from 'm';",
  ),
  // 类型
  ("KindAnyKeyword", "var a: any;", "KeywordType", "any"),
  ("KindThisType", "class C { a: this; }", "ThisType", "this"),
  ("KindLiteralType", "type A = 'a';", "LiteralType", "'a'"),
  ("KindArrayType", "type A = B[];", "ArrayType", "B[]"),
  (
    "KindIndexedAccessType",
    "type A = B['c'];",
    "IndexedAccessType",
    "B['c']",
  ),
  ("KindTupleType", "type A = [B, C];", "TupleType", "[B, C]"),
  (
    "KindNamedTupleMember",
    "type A = [b: C];",
    "NamedTupleMember",
    "b: C",
  ),
  ("KindOptionalType", "type A = [B?];", "OptionalType", "B?"),
  ("KindRestType", "type A = [...B];", "RestType", "...B"),
  (
    "KindParenthesizedType",
    "type A = (B);",
    "ParenthesizedType",
    "(B)",
  ),
  ("KindUnionType", "type A = B | C;", "UnionType", "B | C"),
  (
    "KindIntersectionType",
    "type A = B & C;",
    "IntersectionType",
    "B & C",
  ),
  (
    "KindTypeOperator",
    "type A = keyof B;",
    "TypeOperator",
    "keyof B",
  ),
  (
    "KindInferType",
    "type A = B extends infer C ? D : E;",
    "InferType",
    "infer C",
  ),
  (
    "KindFunctionType",
    "type A = () => B;",
    "FunctionType",
    "() => B",
  ),
  (
    "KindConstructorType",
    "type A = new () => B;",
    "ConstructorType",
    "new () => B",
  ),
  // TemplateLiteralTypeSpan 没有单独的节点：其中的类型与之后的文本段由 TemplateLiteralType 直接持有。
  (
    "KindTemplateLiteralTypeSpan",
    "type A = `a${B}c`;",
    "TemplateLiteralType",
    "`a${B}c`",
  ),
  // 类型成员
  (
    "KindPropertySignature",
    "interface I { a: B }",
    "PropertySignature",
    "a: B",
  ),
  (
    "KindMethodSignature",
    "interface I { a(): B }",
    "MethodSignature",
    "a(): B",
  ),
  (
    "KindCallSignature",
    "interface I { (): B }",
    "CallSignature",
    "(): B",
  ),
  (
    "KindConstructSignature",
    "interface I { new (): B }",
    "ConstructSignature",
    "new (): B",
  ),
  // JSX。自闭合元素是没有结束标签的 JsxElement；片段的开始标签与属性列表没有单独的节点。
  ("KindJsxElement", "<a>b</a>;", "JsxElement", "<a>b</a>"),
  (
    "KindJsxOpeningElement",
    "<a b>c</a>;",
    "JsxOpeningElement",
    "<a b>",
  ),
  (
    "KindJsxAttributes",
    "<a b c />;",
    "JsxOpeningElement",
    "<a b c />",
  ),
  ("KindJsxSelfClosingElement", "<a />;", "JsxElement", "<a />"),
  ("KindJsxText", "<a>b</a>;", "JsxText", "b"),
  (
    "KindJsxNamespacedName",
    "<a:b />;",
    "JsxNamespacedName",
    "a:b",
  ),
  ("KindJsxFragment", "<>a</>;", "JsxFragment", "<>a</>"),
  ("KindJsxOpeningFragment", "<>a</>;", "JsxFragment", "<>a</>"),
];

#[test]
fn syntax_nodes() {
  let options = ParseOptions {
    language: Language::Tsx,
    source_type: SourceType::Module,
    ..ParseOptions::default()
  };
  for &(kind, source, variant, text) in NODES {
    let arena = Bump::new();
    let ast = parse_with_options(source, &arena, options)
      .unwrap_or_else(|error| panic!("{kind} {source:?}: {error}"));
    let found: Vec<(String, &str)> = ast
      .node_data()
      .iter()
      .zip(ast.node_spans())
      .map(|(data, span)| {
        let debug = format!("{data:?}");
        let name = debug.split([' ', '{']).next().unwrap_or_default();
        (name.to_owned(), ast.source_text(*span))
      })
      .collect();
    let expected = (variant.to_owned(), text);
    assert!(
      found.contains(&expected),
      "{kind} {source:?}: {expected:?} not in {found:?}"
    );
  }
}
