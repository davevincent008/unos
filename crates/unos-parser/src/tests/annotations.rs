//! TypeScript 的类型注解：变量、参数、返回值、类字段与 catch 参数。规则依据 TypeScript main（核对时为
//! `b7dbe4cb744bcc727f304952257b598c750c3970`）的 `tsc/internal/parser/parser.go`
//! （`parseVariableDeclarationWorker`、`parseParameterEx`、`parseReturnType`、
//! `parsePropertyDeclaration`）与 `tsc/internal/checker/grammarchecks.go`。

use super::types::describe;
use crate::ast::{Ast, NodeData, NodeId};
use crate::semantic::{self, AnalyzeOptions};
use crate::{
  Language, ParseErrorKind, ParseOptions, SourceType, TokenKind, UnsupportedSyntax,
  parse_with_options, syntax,
};
use bumpalo::Bump;

fn options(language: Language) -> ParseOptions {
  ParseOptions::default().with_language(language)
}

/// 全部注解，按节点编号：绑定写成 `源码[?|!]:类型`，返回类型写成 `=>类型`。
fn annotations(ast: &Ast<'_, '_>) -> String {
  let mut found = Vec::new();
  for (index, data) in ast.node_data().iter().enumerate() {
    let id = NodeId::new(u32::try_from(index).unwrap());
    if let NodeData::AnnotatedBinding { binding, ty, flags } = *data {
      let optional = if flags.is_optional() { "?" } else { "" };
      let definite = if flags.is_definite() { "!" } else { "" };
      let ty = ty.map_or(String::new(), |ty| format!(":{}", describe(ast, ty)));
      let binding = ast.source_text(ast.span(binding));
      found.push(format!("{binding}{optional}{definite}{ty}"));
    }
    if let Some(ty) = ast.function_signature(id).and_then(|s| s.return_type) {
      found.push(format!("=>{}", describe(ast, ty)));
    }
  }
  found.join(" ")
}

/// TypeScript 得到 `expected` 中的注解，一遍检查与独立检查一致；JavaScript 报语法错误。
#[track_caller]
fn assert_annotations(source: &str, expected: &str) {
  let arena = Bump::new();
  let typescript = options(Language::TypeScript);
  let ast =
    parse_with_options(source, &arena, typescript).unwrap_or_else(|e| panic!("{source:?}: {e}"));
  assert_eq!(annotations(&ast), expected, "{source:?}");
  let parsed = syntax::parse(source, &arena, typescript).unwrap();
  semantic::check(&parsed).unwrap_or_else(|e| panic!("{source:?}: {e}"));
  let error = parse_with_options(source, &arena, options(Language::JavaScript)).unwrap_err();
  assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
}

/// `needle` 首次出现的位置上的错误。
#[track_caller]
fn assert_error(source: &str, needle: &str, kind: ParseErrorKind) {
  let arena = Bump::new();
  let error = parse_with_options(source, &arena, options(Language::TypeScript)).unwrap_err();
  let offset = source.find(needle).unwrap();
  assert_eq!(
    (error.offset as usize, error.kind),
    (offset, kind),
    "{source:?}"
  );
}

#[test]
fn variables() {
  for (source, expected) in [
    ("var a: string;", "a:string"),
    (
      "let a: A.B<C> = b, c, d: D[];",
      "a:(ref A.B (ref C)) d:(array (ref D))",
    ),
    ("const { a }: T = b;", "{ a }:(ref T)"),
    (
      "let [a, b = 1]: [A, B] = c;",
      "[a, b = 1]:(tuple (ref A) (ref B))",
    ),
    ("let a!: number, b!: B;", "a!:number b!:(ref B)"),
    ("for (let i: number = 0; i; i++) ;", "i:number"),
    ("export let a: T = 1;", "a:(ref T)"),
  ] {
    assert_annotations(source, expected);
  }
  // `!` 必须与名称同行；换行后由自动分号结束声明
  let arena = Bump::new();
  let ast = parse_with_options("let a\n!b;", &arena, options(Language::TypeScript)).unwrap();
  assert_eq!(annotations(&ast), "");
}

#[test]
fn annotation_spans_cover_the_binding_and_its_type() {
  let arena = Bump::new();
  let source = "function f(a?: A, b: B = 1, ...c: C) {} class K { ['x']?: X = 1 }";
  let ast = parse_with_options(source, &arena, options(Language::TypeScript)).unwrap();
  let spans: Vec<_> = (0..ast.node_data().len())
    .map(|index| NodeId::new(u32::try_from(index).unwrap()))
    .filter(|&id| {
      matches!(
        ast.data(id),
        NodeData::AnnotatedBinding { .. }
          | NodeData::AssignmentPattern { .. }
          | NodeData::RestElement { .. }
      )
    })
    .map(|id| ast.source_text(ast.span(id)))
    .collect();
  assert_eq!(
    spans,
    ["a?: A", "b: B", "b: B = 1", "c: C", "...c: C", "['x']?: X"]
  );
}

#[test]
fn definite_assignment_assertions() {
  // `checkGrammarVariableDeclaration`、`checkGrammarProperty`：TS1263、TS1264、TS1255。
  for source in [
    "let a!: T = 1;",
    "let a! = 1;",
    "let a!;",
    "class C { x!: T = 1 }",
    "class C { x!; }",
    "class C { static x!: T }",
  ] {
    assert_error(source, "!", ParseErrorKind::InvalidDefiniteAssignment);
  }
  // 绑定模式之后没有 `!`，先报缺少初始值
  assert_error(
    "let [a]!: T = b;",
    "[a]",
    ParseErrorKind::MissingDestructuringInitializer,
  );
  // `for` 头部没有 `!`（`parseVariableDeclarationWorker` 的 `allowExclamation`）。
  let arena = Bump::new();
  for source in ["for (let a!: T;;) ;", "for (let a! of b) ;"] {
    let error = parse_with_options(source, &arena, options(Language::TypeScript)).unwrap_err();
    assert_eq!(
      (error.offset as usize, error.kind.is_syntax_error()),
      (source.find('!').unwrap(), true),
      "{source:?}: {error}"
    );
  }
}

#[test]
fn for_in_of_declarations_cannot_be_annotated() {
  // `checkGrammarForInOrForOfStatement`：TS2404、TS2483，在多个声明与初始值的检查之后。
  for source in [
    "for (let a: T of b) ;",
    "for (var a: T in b) ;",
    "for (const { a }: T of b) ;",
  ] {
    let needle = if source.contains("{ a }") {
      "{ a }"
    } else {
      "a:"
    };
    assert_error(source, needle, ParseErrorKind::ForInOfTypeAnnotation);
  }
  assert_error(
    "for (let a: T = 1 of b) ;",
    "a:",
    ParseErrorKind::ForInOfInitializer,
  );
  assert_error(
    "for (let a: T, c: T of b) ;",
    "c:",
    ParseErrorKind::ForInOfMultipleDeclarations,
  );
}

#[test]
fn parameters_and_return_types() {
  for (source, expected) in [
    ("function f(a: string) {}", "a:string"),
    ("function f(a?, b?: B) {}", "a? b?:(ref B)"),
    (
      "function f(a: A = 1, { b }: B, ...c: C[]) {}",
      "a:(ref A) { b }:(ref B) c:(array (ref C))",
    ),
    ("function f(a?: A, b = 1, ...c) {}", "a?:(ref A)"),
    ("function f(this: T, a: A) {}", "this:(ref T) a:(ref A)"),
    ("function f(): void {}", "=>void"),
    ("function f()\n: A | B {}", "=>(| (ref A) (ref B))"),
    (
      "async function* f(a: A): B<C> {}",
      "a:(ref A) =>(ref B (ref C))",
    ),
    ("x = function (a: A): B {};", "a:(ref A) =>(ref B)"),
    (
      "x = { m(a: A): B {}, get p(): P { return 1 }, set p(v: P) {} };",
      "a:(ref A) =>(ref B) =>(ref P) v:(ref P)",
    ),
    (
      "class C { constructor(a: A) {} m(): this {} static async n(a?): N {} }",
      "a:(ref A) =>this a? =>(ref N)",
    ),
    (
      "export default function (a: A): B {}",
      "a:(ref A) =>(ref B)",
    ),
  ] {
    assert_annotations(source, expected);
  }
  // 没有注解的 `this` 参数不产生包装节点
  let arena = Bump::new();
  let source = "function f(this, a) { return this; }";
  let ast = parse_with_options(source, &arena, options(Language::TypeScript)).unwrap();
  assert_eq!(annotations(&ast), "");
}

#[test]
fn parameter_grammar_errors() {
  // `checkGrammarParameterList`：TS1047、TS1015、TS1016
  assert_error(
    "function f(...a?: A) {}",
    "?",
    ParseErrorKind::OptionalRestElement,
  );
  assert_error(
    "function f(...a: A = 1) {}",
    "=",
    ParseErrorKind::RestElementInitializer,
  );
  assert_error(
    "function f(...a: A, b) {}",
    "...",
    ParseErrorKind::RestElementNotLast,
  );
  for source in ["function f(a? = 1) {}", "function f(a?: A = 1) {}"] {
    assert_error(source, "a?", ParseErrorKind::OptionalParameterInitializer);
  }
  for source in [
    "function f(a?, b) {}",
    "function f(a?: A, b: B) {}",
    "class C { m(a?, c = 1, b) {} }",
  ] {
    let needle = if source.contains("b: B") {
      "b: B"
    } else {
      "b)"
    };
    assert_error(source, needle, ParseErrorKind::RequiredElementAfterOptional);
  }
  // 嵌套模式中没有注解
  for source in [
    "function f([a: A]) {}",
    "let [a?] = b;",
    "function f({ a: b: B }) {}",
  ] {
    let arena = Bump::new();
    let error = parse_with_options(source, &arena, options(Language::TypeScript)).unwrap_err();
    assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
  }
  // `this` 参数没有 `?` 与默认值（`parseParameterEx`）
  for source in ["function f(this?: T) {}", "function f(this: T = 1) {}"] {
    let arena = Bump::new();
    let error = parse_with_options(source, &arena, options(Language::TypeScript)).unwrap_err();
    assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
  }
}

#[test]
fn accessors_and_constructors() {
  // `checkGrammarAccessor`：`this` 参数不计入个数；TS1095、TS1051、TS1052。
  assert_annotations(
    "x = { get a(this: T) { return 1 }, set a(this: T, v: V) {} };",
    "this:(ref T) this:(ref T) v:(ref V)",
  );
  for source in [
    "x = { get a(b: B) {} };",
    "x = { get a(this: T, b: B) {} };",
    "x = { set a(this: T, b: B, c: C) {} };",
    "x = { set a(b?: B) {} };",
    "x = { set a(b: B = 1) {} };",
    "x = { set a(...b: B) {} };",
  ] {
    assert_error(source, "(", ParseErrorKind::InvalidAccessorParameters);
  }
  // `checkGrammarConstructorTypeAnnotation`：TS1093。
  assert_error(
    "x = { set a(b): T {} };",
    "T",
    ParseErrorKind::ReturnTypeNotAllowed,
  );
  assert_error(
    "class K { constructor(): T {} }",
    "T",
    ParseErrorKind::ReturnTypeNotAllowed,
  );
  // 计算属性名的 constructor 是普通方法
  assert_annotations("class K { ['constructor'](): T {} }", "=>(ref T)");
}

#[test]
fn class_fields() {
  for (source, expected) in [
    ("class C { x: number }", "x:number"),
    (
      "class C { x?: number; y?; z!: Z }",
      "x?:number y? z!:(ref Z)",
    ),
    (
      "class C { static x: X = 1; #y: Y; 'z': Z; 1: N }",
      "x:(ref X) #y:(ref Y) 'z':(ref Z) 1:(ref N)",
    ),
    (
      "class C { get: G; static: S; async?: A }",
      "get:(ref G) static:(ref S) async?:(ref A)",
    ),
    ("class C { accessor x: X = 1 }", "x:(ref X)"),
  ] {
    assert_annotations(source, expected);
  }
  // 字段名的检查不受注解影响
  let arena = Bump::new();
  let source = "class C { constructor: T }";
  let error = parse_with_options(source, &arena, options(Language::TypeScript)).unwrap_err();
  assert!(error.kind.is_syntax_error(), "{error}");
  assert_error(
    "class C { m?() {} }",
    "?",
    ParseErrorKind::Unsupported(UnsupportedSyntax::ClassMember(TokenKind::Question)),
  );
}

#[test]
fn catch_parameters() {
  assert_annotations("try {} catch (e: unknown) {}", "e:unknown");
  assert_annotations("try {} catch ({ a }: any) {}", "{ a }:any");
  // `checkCatchClause` 按类型报 TS1196：别名可能是 `any`，从语法上无法确定，接受
  assert_annotations("try {} catch (e: T) {}", "e:(ref T)");
  for ty in ["string", "'a'", "T[]", "[T]", "this"] {
    assert_error(
      &format!("try {{}} catch (e: {ty}) {{}}"),
      ty,
      ParseErrorKind::CatchTypeAnnotation,
    );
  }
  // 有类型注解时 `checkCatchClause` 不检查 TS2492
  assert_annotations("try {} catch (e: any) { let e; }", "e:any");
  assert_error(
    "try {} catch (q) { let q; }",
    "q; }",
    ParseErrorKind::Redeclaration,
  );
}

#[test]
fn annotated_parameters_stay_simple() {
  // `checkGrammarForUseStrictSimpleParameterList` 只看默认值、绑定模式与剩余参数
  assert_annotations(
    "function f(this: T, a: A, b?) { 'use strict'; }",
    "this:(ref T) a:(ref A) b?",
  );
  for source in [
    "function f(a: A = 1) { 'use strict'; }",
    "function f({ a }: A) { 'use strict'; }",
    "function f(...a: A) { 'use strict'; }",
  ] {
    assert_error(
      source,
      "'use strict'",
      ParseErrorKind::UseStrictWithNonSimpleParameters,
    );
  }
}

#[test]
fn types_are_not_value_references() {
  let source = "function f(this: T1, a: T2 = v1, { b }: T3, ...c: T4): T5 { let d: T6 = v2; a; b; c; d; }\n\
                class K { [k1]: T7 = v3; } try {} catch (e: T8) { e; }";
  let arena = Bump::new();
  let parsed = syntax::parse(source, &arena, options(Language::TypeScript)).unwrap();
  let semantic = semantic::analyze(&parsed, AnalyzeOptions::default()).unwrap();
  let mut unresolved: Vec<_> = semantic
    .unresolved()
    .map(|name| parsed.ast().source_text(parsed.ast().span(name.node)))
    .collect();
  unresolved.sort_unstable();
  assert_eq!(unresolved, ["k1", "v1", "v2", "v3"]);
}

#[test]
fn exported_annotated_bindings_are_collected() {
  let arena = Bump::new();
  let module = options(Language::TypeScript).with_source_type(SourceType::Module);
  for source in [
    "export let a: T; export let { b: [c] }: U = d;",
    "let a: T; export { a };",
  ] {
    parse_with_options(source, &arena, module).unwrap_or_else(|e| panic!("{source:?}: {e}"));
  }
}

#[test]
fn type_predicates_are_pending() {
  for (source, needle) in [
    ("function f(x): x is T {}", "is"),
    ("function f(x): asserts x {}", "asserts"),
  ] {
    let arena = Bump::new();
    let error = parse_with_options(source, &arena, options(Language::TypeScript)).unwrap_err();
    assert_eq!(
      (error.offset as usize, error.kind),
      (
        source.find(needle).unwrap(),
        ParseErrorKind::Unsupported(UnsupportedSyntax::Type)
      ),
      "{source:?}"
    );
  }
}

#[test]
fn await_is_an_ordinary_type_name_outside_the_module_top_level() {
  // parser.go `parseType` 清除 `[Await]`；binder.go `checkContextualIdentifier` 的 TS1262 只看模块顶层
  // （tsc/testdata/tests/cases/conformance/async/es6/functionDeclarations/asyncFunctionDeclaration13_es6.ts）。
  let arena = Bump::new();
  let module = options(Language::TypeScript).with_source_type(SourceType::Module);
  for source in [
    "async function f(a: await): await { var v: await; }",
    "class C { x: await; static { let y: await; } }",
    "interface I { x: await }",
  ] {
    for options in [options(Language::TypeScript), module] {
      parse_with_options(source, &arena, options).unwrap_or_else(|e| panic!("{source:?}: {e}"));
    }
  }
  let source = "var v: await;";
  parse_with_options(source, &arena, options(Language::TypeScript)).unwrap();
  let error = parse_with_options(source, &arena, module).unwrap_err();
  assert_eq!(
    (error.offset, error.kind),
    (7, ParseErrorKind::ReservedWordAsIdentifier)
  );
}

#[test]
fn computed_field_names() {
  // grammarchecks.go `checkGrammarForInvalidDynamicName`：TS1166，只有字段受限
  let arena = Bump::new();
  let source = "class C { ['a']: A; [1] = 1; [-1]; [`b`]; [c]: C; static [d.e.f]?: D; [g()]() {} }";
  parse_with_options(source, &arena, options(Language::TypeScript)).unwrap();
  for source in [
    "class C { [a()] = 1 }",
    "class C { static ['a' + 'b']: T }",
    "class C { [a[0]]; }",
    "class C { [(a)]: T }",
    "class C { [this.a]: T }",
    "class C { [`a${b}`]: T }",
    "class C { [-1n]: T }",
  ] {
    assert_error(source, "[", ParseErrorKind::DynamicClassFieldName);
  }
  parse_with_options(
    "class C { [a()] = 1 }",
    &arena,
    options(Language::JavaScript),
  )
  .unwrap();
}
