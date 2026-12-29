//! TypeScript 的 ESTree 输出。形状依据 TypeScript-ESTree 的
//! [`convert.ts`](https://github.com/typescript-eslint/typescript-eslint/blob/main/packages/typescript-estree/src/convert.ts)；
//! 各种节点的完整形状由快照核对，这里是容易写错的规则与快照没有的写法。

use super::{assert_node, dts, json, module, range, script, ts, tsx};
use crate::ParseOptions;

/// 输出中共用节点缺省的 TypeScript 字段。
const DEFAULTS: &str = r#","decorators":[],"optional":false,"typeAnnotation":null"#;

/// 略去缺省字段后，输出中含有每一段 `parts`。
fn assert_brief(source: &str, options: ParseOptions, parts: &[&str]) {
  let json = json(source, options).replace(DEFAULTS, "");
  for part in parts {
    assert!(json.contains(part), "{source:?} 没有 {part}：\n{json}");
  }
}

/// `Identifier` 节点，略去缺省字段。
fn identifier(source: &str, name: &str) -> String {
  format!(
    r#"{{"type":"Identifier",{},"name":"{name}"}}"#,
    range(source, name)
  )
}

#[test]
fn writes_a_whole_program() {
  let expected = concat!(
    r#"{"type":"Program","start":0,"end":14,"sourceType":"script","hashbang":null,"#,
    r#""body":[{"type":"VariableDeclaration","start":0,"end":14,"kind":"let","declarations":["#,
    r#"{"type":"VariableDeclarator","start":4,"end":13,"id":"#,
    r#"{"type":"Identifier","start":4,"end":9,"name":"a","decorators":[],"optional":false,"#,
    r#""typeAnnotation":{"type":"TSTypeAnnotation","start":6,"end":9,"typeAnnotation":"#,
    r#"{"type":"TSAnyKeyword","start":6,"end":9}}},"#,
    r#""init":{"type":"Literal","start":12,"end":13,"value":1,"raw":"1"},"definite":false}],"#,
    r#""declare":false}]}"#,
  );
  // 位置见下：注解从 `:` 开始。
  let expected = expected.replace(
    r#""TSTypeAnnotation","start":6"#,
    r#""TSTypeAnnotation","start":5"#,
  );
  assert_eq!(json("let a:any = 1;", ts()), expected);
}

/// 共用节点只在 TypeScript 中有额外的字段。
#[test]
fn javascript_has_no_typescript_fields() {
  let source = "'use strict'; import { a } from 'b'; export { a }; export * from 'c'; \
                export default class extends A { b = 1; c() {} accessor d } \
                function f({ g } = h, ...[i]) { new.target; } (j) => k`l`(new M); let n;";
  let (javascript, typescript) = (json(source, module()), json(source, ts_module()));
  for field in [
    "typeAnnotation",
    "declare",
    "typeParameters",
    "returnType",
    "typeArguments",
    "superTypeArguments",
    "implements",
    "abstract",
    "accessibility",
    "override",
    "readonly",
    "definite",
    "importKind",
    "exportKind",
  ] {
    let key = format!("\"{field}\":");
    assert!(!javascript.contains(&key), "{field}");
    assert!(typescript.contains(&key), "{field}");
  }
  // 不是指令的语句
  let directive = r#""directive":null"#;
  assert!(!javascript.contains(directive) && typescript.contains(directive));
}

fn ts_module() -> ParseOptions {
  module().with_language(ts().language)
}

/// 类型注解从 `:` 开始，函数类型的返回类型从 `=>` 开始；其间可以有注释。
#[test]
fn annotations_start_at_the_colon() {
  for (source, texts) in [
    (
      "function f /* : */ (a /* ) : */ : T) /* : */ : U /* { */ { }",
      [": T", ": U"],
    ),
    ("(é /* 😀: */ : A): B => c;", [": A", ": B"]),
    ("class A { [b /* ]: */]?: C; [d: E]: F }", [": C", ": F"]),
    ("type A = (b: C) => /* => */ D", [": C", "=> /* => */ D"]),
    ("type A = new <B>() => C; let d: E", ["=> C", ": E"]),
    ("interface A { b<C>(): D; (): E }", [": D", ": E"]),
    (
      "try {} catch (a: any) {} for (let b: C;;);",
      [": any", ": C"],
    ),
  ] {
    for text in texts {
      assert_node(source, ts(), "TSTypeAnnotation", text);
    }
  }
  // `is` 不在类型谓词的注解中
  let source = "function f(a): asserts a is B {}";
  assert_node(source, ts(), "TSTypePredicate", "asserts a is B");
  assert_node(source, ts(), "TSTypeAnnotation", "B");
}

/// 绑定的范围包含 `?` 与类型注解。
#[test]
fn annotated_bindings() {
  for (source, ty, text) in [
    ("(a?: B) => c;", "Identifier", "a?: B"),
    ("(a?) => c;", "Identifier", "a?"),
    ("let { a }: B = c;", "ObjectPattern", "{ a }: B"),
    ("let [a]: B = c;", "ArrayPattern", "[a]: B"),
    // `...a: B` 的注解属于 RestElement
    ("(...a: B) => c;", "RestElement", "...a: B"),
    // 默认值的注解属于左侧
    ("(a: B = c) => d;", "AssignmentPattern", "a: B = c"),
    ("(a: B = c) => d;", "Identifier", "a: B"),
  ] {
    assert_node(source, ts(), ty, text);
  }
  let source = "(...a: B) => c;";
  assert_brief(source, ts(), &[&identifier(source, "a")]);
  assert_brief("let a!: B;", ts(), &[r#""init":null,"definite":true"#]);
  // class 字段的注解属于字段
  let source = "class A { b!: C; static readonly d?: E }";
  assert_brief(source, ts(), &[&identifier(source, "b")]);
  let field = r#""definite":true,"declare":false,"override":false,"readonly":false"#;
  assert_brief(source, ts(), &[field]);
  assert_node(source, ts(), "PropertyDefinition", "static readonly d?: E");
}

/// 参数的修饰符与装饰器：有可访问性等修饰符时是 `TSParameterProperty`，只有装饰器时归参数自身，剩余参数的
/// 范围包含装饰器，其他参数不包含。
#[test]
fn modified_parameters() {
  let source = "class A { constructor(@b private readonly c?: D, @e f = 1, @g ...h: I) {} }";
  for (ty, text) in [
    ("TSParameterProperty", "@b private readonly c?: D"),
    ("Identifier", "c?: D"),
    ("AssignmentPattern", "f = 1"),
    ("RestElement", "@g ...h: I"),
  ] {
    assert_node(source, ts(), ty, text);
  }
  let json = json(source, ts());
  assert_eq!(json.matches(r#""type":"Decorator""#).count(), 3);
  assert!(json.contains(r#""accessibility":"private","decorators":[{"type":"Decorator""#));
  assert!(json.contains(r#""readonly":true,"static":false"#));
}

/// 参数 `this` 是名为 `this` 的标识符，`typeof` 最左的 `this` 是表达式。
#[test]
fn this_as_a_name() {
  let source = "function f(this: A) {}";
  assert_node(source, ts(), "Identifier", "this: A");
  for source in ["type A = typeof this;", "type A = typeof this.b.c<D>;"] {
    assert_node(source, ts(), "ThisExpression", "this");
  }
  assert_node(
    "type A = typeof this.b.c<D>;",
    ts(),
    "TSQualifiedName",
    "this.b.c",
  );
  assert_node("type A = this;", ts(), "TSThisType", "this");
}

#[test]
fn members_without_a_body() {
  for (source, ty, text) in [
    (
      "declare function f(): A;",
      "TSDeclareFunction",
      "declare function f(): A;",
    ),
    (
      "function f(); function f() {}",
      "TSDeclareFunction",
      "function f();",
    ),
    (
      "class A { b(); b() {} }",
      "TSEmptyBodyFunctionExpression",
      "();",
    ),
    (
      "abstract class A { abstract b(): C }",
      "TSAbstractMethodDefinition",
      "abstract b(): C",
    ),
    (
      "abstract class A { abstract b: C }",
      "TSAbstractPropertyDefinition",
      "abstract b: C",
    ),
    (
      "abstract class A { abstract accessor b: C }",
      "TSAbstractAccessorProperty",
      "abstract accessor b: C",
    ),
  ] {
    assert_node(source, ts(), ty, text);
  }
}

/// 函数与 class 的 `{` 在返回类型、类型参数、`implements` 之后。
#[test]
fn finds_body_braces() {
  for (source, ty) in [
    ("function f(): { a: b } { }", "BlockStatement"),
    ("function f<A extends { b: c }>() { }", "BlockStatement"),
    ("class A<B extends { c: d }> { }", "ClassBody"),
    ("class A extends B<{ c: d }> { }", "ClassBody"),
    ("class A implements B<{ c: d }>, C { }", "ClassBody"),
    ("interface A<B = { c: d }> { }", "TSInterfaceBody"),
    ("interface A extends B<{ c: d }> { }", "TSInterfaceBody"),
    ("enum A /* { */ { }", "TSEnumBody"),
  ] {
    assert_node(source, ts(), ty, "{ }");
  }
}

/// 类型实参属于调用、`new`、标签模板与父类，不单独成为节点；其余情形是 `TSInstantiationExpression`。
#[test]
fn owners_of_type_arguments() {
  for source in [
    "q<B>();",
    "new q<B>;",
    "q<B>`c`;",
    "class C extends q<B> {}",
    // 类型实参在 `?.` 之后
    "q?.<B>();",
  ] {
    let json = json(source, ts());
    assert!(!json.contains("TSInstantiationExpression"), "{source}");
    assert_node(source, ts(), "TSTypeParameterInstantiation", "<B>");
    assert_brief(source, ts(), &[&identifier(source, "q")]);
  }
  // 类型实参在 `?.` 之前，属于被调用者（parser.go `parseCallExpressionRest`）
  for (source, text) in [
    ("a<B>?.();", "a<B>"),
    ("a<B>;", "a<B>"),
    ("(a<B>);", "a<B>"),
  ] {
    assert_node(source, ts(), "TSInstantiationExpression", text);
  }
  // 可选链在类型实参处结束
  for source in ["a?.b<C>;", "class D extends a?.b<C> {}"] {
    assert_node(source, ts(), "ChainExpression", "a?.b");
  }
  assert_node("a?.b<C>;", ts(), "TSInstantiationExpression", "a?.b<C>");
  // TSX 的标签
  let source = "<a.b<C> d />;";
  assert_node(source, tsx(), "JSXMemberExpression", "a.b");
  assert_node(source, tsx(), "TSTypeParameterInstantiation", "<C>");
}

/// `implements` 与接口 `extends` 的名称是表达式，不是类型引用。
#[test]
fn heritage_names_are_expressions() {
  let source = "class A implements b.c.D<E>, F {}";
  assert_node(source, ts(), "TSClassImplements", "b.c.D<E>");
  assert_node(source, ts(), "TSClassImplements", "F");
  assert_node(source, ts(), "MemberExpression", "b.c.D");
  assert_node(source, ts(), "MemberExpression", "b.c");
  let source = "interface A extends b.C<D> {}";
  assert_node(source, ts(), "TSInterfaceHeritage", "b.C<D>");
  assert_node(source, ts(), "MemberExpression", "b.C");
  // 语法允许任意 LeftHandSideExpression，checker 报的 TS2500 是普通诊断
  let source = "class A implements f(), b[c], d?.e<G> {}";
  for (ty, text) in [
    ("CallExpression", "f()"),
    ("MemberExpression", "b[c]"),
    ("ChainExpression", "d?.e"),
  ] {
    assert_node(source, ts(), ty, text);
  }
  for text in ["f()", "b[c]", "d?.e<G>"] {
    assert_node(source, ts(), "TSClassImplements", text);
  }
}

#[test]
fn module_declarations() {
  let source = "declare namespace A.global.B { }";
  assert_node(source, ts(), "TSModuleDeclaration", source);
  assert_node(source, ts(), "TSQualifiedName", "A.global.B");
  assert_node(source, ts(), "TSQualifiedName", "A.global");
  assert_node(source, ts(), "TSModuleBlock", "{ }");
  let json = json(source, ts());
  assert_eq!(json.matches("TSModuleDeclaration").count(), 1);
  assert!(json.contains(r#""kind":"namespace","declare":true,"global":false}"#));
  assert_brief(
    "declare global { }",
    dts(),
    &[r#""kind":"global","declare":true,"global":true}"#],
  );
  // 指令
  assert_brief(
    "namespace A { 'use strict'; }",
    ts(),
    &[r#""directive":"use strict""#],
  );
}

/// 名称是字符串的模块声明：没有体时没有 `body`；`attributes` 是 Oxc 的快照缺少的字段。
#[test]
fn string_named_modules() {
  let module = self::json("declare module 'a';", ts());
  assert!(!module.contains(r#""body":null"#) && module.contains(r#""attributes":[]"#));
  let source = "declare module '*.a' with { b: 'c', 'd': \"e\" /* , */, } { let f; }";
  assert_node(source, ts(), "TSModuleBlock", "{ let f; }");
  assert_node(source, ts(), "ImportAttribute", "b: 'c'");
  assert_node(source, ts(), "ImportAttribute", "'d': \"e\"");
}

#[test]
fn import_and_export_kinds() {
  let kind = |source: &str, field: &str| {
    let json = json(source, ts_module());
    let end = json.rfind(&format!(r#""{field}":""#)).unwrap() + field.len() + 4;
    json[end..].split('"').next().unwrap().to_owned()
  };
  for (source, field, expected) in [
    ("import type A from 'a';", "importKind", "type"),
    ("import type { A } from 'a';", "importKind", "type"),
    ("import { type A } from 'a';", "importKind", "value"),
    ("import type A = require('a');", "importKind", "type"),
    ("export type { A };", "exportKind", "type"),
    ("export { type A };", "exportKind", "value"),
    ("export type * from 'a';", "exportKind", "type"),
    ("export interface A {}", "exportKind", "type"),
    ("export type A = b;", "exportKind", "type"),
    ("export declare const a;", "exportKind", "type"),
    ("export declare namespace A {}", "exportKind", "type"),
    ("export enum A {}", "exportKind", "value"),
    ("export namespace A {}", "exportKind", "value"),
    ("export default interface A {}", "exportKind", "value"),
  ] {
    assert_eq!(kind(source, field), expected, "{source}");
  }
  // `type` 不是阶段
  assert_brief("import type A from 'a';", ts_module(), &[r#""phase":null"#]);
  let specifier = r#""importKind":"type"}],"source""#;
  assert_brief("import { type A } from 'a';", ts_module(), &[specifier]);
}

#[test]
fn types() {
  for (source, ty, text) in [
    ("type A = null;", "TSNullKeyword", "null"),
    ("type A = bigint;", "TSBigIntKeyword", "bigint"),
    ("type A = -1;", "TSLiteralType", "-1"),
    ("type A = (B);", "TSParenthesizedType", "(B)"),
    // 剩余的具名成员：`TSRestType` 包住从名称开始的成员
    ("type A = [...b: C[]];", "TSRestType", "...b: C[]"),
    ("type A = [...b: C[]];", "TSNamedTupleMember", "b: C[]"),
    ("type A = [b?: C];", "TSNamedTupleMember", "b?: C"),
    ("type A = `b${C}d`;", "TemplateElement", "`b${"),
    ("type A = `b${C}d`;", "TemplateElement", "}d`"),
    // `typeof import()` 是查询，`import()` 从自己的关键字开始
    (
      "type A = typeof import('b').C<D>;",
      "TSTypeQuery",
      "typeof import('b').C<D>",
    ),
    (
      "type A = typeof import('b').C<D>;",
      "TSImportType",
      "import('b').C<D>",
    ),
  ] {
    assert_node(source, ts(), ty, text);
  }
  for (modifiers, optional, readonly) in [
    (("", ""), "false", "null"),
    (("readonly", "?"), "true", "true"),
    (("+readonly", "-?"), r#""-""#, r#""+""#),
  ] {
    let source = format!("type A = {{ {} [B in C]{}: D }};", modifiers.0, modifiers.1);
    let fields = format!(r#""optional":{optional},"readonly":{readonly}"#);
    assert_brief(&source, ts(), &[&fields]);
  }
}

/// `import()` 类型的选项是嵌套的对象字面量。
#[test]
fn import_type_options() {
  let source = "type A = import('b', /* { */ { with: /* { */ { c: 'd' } /* } */ }).E;";
  for (ty, text) in [
    ("ObjectExpression", "{ with: /* { */ { c: 'd' } /* } */ }"),
    ("Property", "with: /* { */ { c: 'd' }"),
    ("ObjectExpression", "{ c: 'd' }"),
    ("Property", "c: 'd'"),
  ] {
    assert_node(source, ts(), ty, text);
  }
}

/// ESTree 的 `TemplateElement` 不含两端的标点，TypeScript-ESTree 的包含。
#[test]
fn template_elements_include_delimiters() {
  let source = "`😀${a}b${c}d`;";
  for (javascript, typescript) in [("😀", "`😀${"), ("b", "}b${"), ("d", "}d`")] {
    assert_node(source, script(), "TemplateElement", javascript);
    assert_node(source, ts(), "TemplateElement", typescript);
  }
}
