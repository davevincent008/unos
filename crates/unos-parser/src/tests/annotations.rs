//! TypeScript 的类型注解：变量、参数、返回值、类字段与 catch 参数。规则依据 TypeScript main（核对时为
//! `b7dbe4cb744bcc727f304952257b598c750c3970`）的 `tsc/internal/parser/parser.go`
//! （`parseVariableDeclarationWorker`、`parseParameterEx`、`parseReturnType`、
//! `parsePropertyDeclaration`）与 `tsc/internal/checker/grammarchecks.go`。

use super::types::describe;
use crate::ast::{Ast, NodeData, NodeId};
use crate::semantic::{self, AnalyzeOptions};
use crate::{Language, ParseErrorKind, ParseOptions, SourceType, parse_with_options, syntax};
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
  // `checkGrammarParameterList`：TS1047、TS1048、TS1014、TS1015、TS1016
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
  assert_annotations("class C { m?(): T {} }", "=>(ref T)");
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

/// 表达式语句 `source` 的结构：条件写成 `(? 条件 真 假)`，箭头函数写成 `(参数=>返回类型 体)`，
/// 其余取源码原文。
fn arrow_shape(ast: &Ast<'_, '_>, id: NodeId) -> String {
  match ast.data(id) {
    NodeData::ConditionalExpression {
      test,
      consequent,
      alternate,
    } => format!(
      "(? {} {} {})",
      arrow_shape(ast, test),
      arrow_shape(ast, consequent),
      arrow_shape(ast, alternate)
    ),
    NodeData::ArrowFunctionExpression {
      parameters,
      body,
      flags,
    } => {
      let parameters: Vec<_> = ast
        .children(parameters)
        .iter()
        .map(|&id| ast.source_text(ast.span(id)))
        .collect();
      let return_type = ast
        .function_signature(id)
        .and_then(|signature| signature.return_type)
        .map_or(String::new(), |ty| describe(ast, ty));
      format!(
        "({}{}=>{return_type} {})",
        if flags.is_async() { "async " } else { "" },
        parameters.join(","),
        arrow_shape(ast, body)
      )
    }
    _ => ast.source_text(ast.span(id)).to_owned(),
  }
}

fn shape_of(source: &str, language: Language) -> Result<String, crate::ParseError> {
  let arena = Bump::new();
  let ast = parse_with_options(source, &arena, options(language))?;
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    panic!("expected a program")
  };
  let NodeData::ExpressionStatement { expression } = ast.data(ast.children(statements)[0]) else {
    panic!("expected an expression statement")
  };
  Ok(arrow_shape(&ast, expression))
}

#[track_caller]
fn assert_arrow(source: &str, expected: &str) {
  let shape = shape_of(source, Language::TypeScript).unwrap_or_else(|e| panic!("{source:?}: {e}"));
  assert_eq!(shape, expected, "{source:?}");
}

#[test]
fn arrow_parameters_and_return_types() {
  for (source, expected) in [
    ("(a: A) => a;", "a:(ref A)"),
    (
      "(a: A, b?: B, c: C = 1, ...d: D) => a;",
      "a:(ref A) b?:(ref B) c:(ref C) d:(ref D)",
    ),
    ("(a?, b?) => a;", "a? b?"),
    ("(a, b?) => a;", "b?"),
    (
      "({ a = 1 }: A, [b]?: B, { c }: C = d) => a;",
      "{ a = 1 }:(ref A) [b]?:(ref B) { c }:(ref C)",
    ),
    ("({ a = 1 }, b: B = c) => a;", "b:(ref B)"),
    ("(this: T, a) => a;", "this:(ref T)"),
    ("(a: A,) => a;", "a:(ref A)"),
    ("(...a: A): B => a;", "a:(ref A) =>(ref B)"),
    ("(): void => {};", "=>void"),
    ("(a): A => a;", "=>(ref A)"),
    ("(a, { b }, c = 1): A => a;", "=>(ref A)"),
    ("(a)\n: A | B => a;", "=>(| (ref A) (ref B))"),
    (
      "async (a: A, ...b: B): C => a;",
      "a:(ref A) b:(ref B) =>(ref C)",
    ),
    ("async (): A => a;", "=>(ref A)"),
    ("async (a): A => a;", "=>(ref A)"),
    ("async (...a): A => a;", "=>(ref A)"),
    ("async (a?) => a;", "a?"),
    (
      "f((a: A): B => a, (): C => 1);",
      "a:(ref A) =>(ref B) =>(ref C)",
    ),
    ("if ((a): T => a) {}", "=>(ref T)"),
  ] {
    assert_annotations(source, expected);
  }
  assert_arrow("(this) => 1;", "(this=> 1)");
}

#[test]
fn arrow_grammar_errors() {
  assert_error(
    "(a?: A = 1) => a;",
    "a?",
    ParseErrorKind::OptionalParameterInitializer,
  );
  assert_error(
    "(a?= 1) => a;",
    "a?",
    ParseErrorKind::OptionalParameterInitializer,
  );
  assert_error(
    "(a?, b) => a;",
    "b)",
    ParseErrorKind::RequiredElementAfterOptional,
  );
  assert_error(
    "async (a?: A, b: B) => a;",
    "b: B",
    ParseErrorKind::RequiredElementAfterOptional,
  );
  assert_error("(...a?: A) => a;", "?", ParseErrorKind::OptionalRestElement);
  assert_error(
    "(a: A)\n=> a;",
    "=>",
    ParseErrorKind::LineTerminatorBeforeArrow,
  );
  assert_error(
    "(a): A\n=> a;",
    "=>",
    ParseErrorKind::LineTerminatorBeforeArrow,
  );
  assert_error(
    "async (await: A) => a;",
    "await",
    ParseErrorKind::ReservedWordAsIdentifier,
  );
  assert_error(
    "(eval: A) => a;",
    "eval",
    ParseErrorKind::RestrictedBindingIdentifier,
  );
  for source in [
    // 带标注的参数不能是表达式
    "(a: A);",
    "(a?);",
    "(a: A, b);",
    "async (a: A);",
    "-(a: A) => a;",
    "(a.b: A) => a;",
    "((a): A) => a;",
    "({ a: 1 }: A) => a;",
    "([a: A]) => a;",
    "({ b: a?: A }) => a;",
    "(this?: A) => a;",
    "(this: A = 1) => a;",
    "([this]) => a;",
    "(a) : b;",
    "a ? : b;",
    // `async x =>` 与 `x =>` 没有注解
    "x: A => a: b;",
    "async x: A => a;",
  ] {
    let arena = Bump::new();
    let error = parse_with_options(source, &arena, options(Language::TypeScript)).unwrap_err();
    assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
  }
}

#[test]
fn types_in_async_arrow_parameters_are_not_await_expressions() {
  let arena = Bump::new();
  for source in [
    "async (a: await): await => a;",
    "async (a, b: await[] = 1) => a;",
  ] {
    parse_with_options(source, &arena, options(Language::TypeScript))
      .unwrap_or_else(|e| panic!("{source:?}: {e}"));
  }
  assert_error(
    "async function f() { async (a: A = await b) => a; }",
    "await",
    ParseErrorKind::AwaitInParameters,
  );
}

#[test]
fn arrow_return_types_in_conditional_expressions() {
  // parser.go `parseParenthesizedArrowFunctionExpression` 与 `parseConditionalExpressionRest`。前 10 项取自
  // tsc/testdata/tests/cases/conformance/parser/ecmascript5/ArrowFunctionExpressions/
  // parserArrowFunctionExpression8.ts 至 17.ts。
  for (source, expected) in [
    (
      "x ? y => ({ y }) : z => ({ z });",
      "(? x (y=> ({ y })) (z=> ({ z })))",
    ),
    ("b ? (c) : d => e;", "(? b (c) (d=> e))"),
    (
      "a ? (b) : c => (d) : e => f;",
      "(? a (b=>(ref c) (d)) (e=> f))",
    ),
    ("a ? b ? c : (d) : e => f;", "(? a (? b c (d)) (e=> f))"),
    ("a ? (b) => (c): d => e;", "(? a (b=> (c)) (d=> e))"),
    (
      "a ? () => a() : (): any => null;",
      "(? a (=> a()) (=>any null))",
    ),
    (
      "a() ? (b: number, c?: string): void => d() : e;",
      "(? a() (b: number,c?: string=>void d()) e)",
    ),
    (
      "false ? (param): string => param : null;",
      "(? false (param=>string param) null)",
    ),
    (
      "true ? false ? (param): string => param : null : null;",
      "(? true (? false (param=>string param) null) null)",
    ),
    ("a ? b : (c) : d => e;", "(? a b (c=>(ref d) e))"),
    ("a ? (b) : c;", "(? a (b) c)"),
    ("a ? (b) : (c, d) => e;", "(? a (b) (c,d=> e))"),
    ("a ? (b) : (c) => d;", "(? a (b) (c=> d))"),
    ("a ? (b) : { c: d };", "(? a (b) { c: d })"),
    (
      "a ? ({ b }) : c => { return d; };",
      "(? a ({ b }) (c=> { return d; }))",
    ),
    (
      "a ? ({ b }): T[] => { return d; } : e;",
      "(? a ({ b }=>(array (ref T)) { return d; }) e)",
    ),
    (
      "a ? ([b = 1], c = 2): T => b : e;",
      "(? a ([b = 1],c = 2=>(ref T) b) e)",
    ),
    ("a ? async (b): T => b : c;", "(? a (async b=>(ref T) b) c)"),
    ("a ? async (b) : c => d;", "(? a async (b) (c=> d))"),
    ("a ? async (b) : c;", "(? a async (b) c)"),
    ("a ? b ? (c) : (d) : e;", "(? a (? b (c) (d)) e)"),
    ("a ? b ? (c) : { d } : e;", "(? a (? b (c) { d }) e)"),
    ("a ? x = (b): T => b : c;", "(? a x = (b): T => b c)"),
  ] {
    assert_arrow(source, expected);
  }
  // 确定的箭头函数体不受 `?` 分支限制（`parseParenthesizedArrowFunctionExpression` 的
  // `allowReturnTypeInArrowFunction = true`）：`(b): c => d` 是函数体，之后缺少 `:`。
  for source in ["a ? () => (b) : c => d;", "a ? (x: X) => (b) : c => d;"] {
    let error = shape_of(source, Language::TypeScript).unwrap_err();
    assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
  }
  assert_arrow("a ? () => (b) : c;", "(? a (=> (b)) c)");
  assert_arrow("a ? () => (b): c => d : e;", "(? a (=> (b=>(ref c) d)) e)");
}

#[test]
fn javascript_conditional_arrows_are_unaffected() {
  for (source, expected) in [
    ("b ? (c) : d => e;", "(? b (c) (d=> e))"),
    ("a ? () => (b) : c => d;", "(? a (=> (b)) (c=> d))"),
    ("a ? (b) => (c) : d => e;", "(? a (b=> (c)) (d=> e))"),
  ] {
    assert_eq!(
      shape_of(source, Language::JavaScript).unwrap(),
      expected,
      "{source:?}"
    );
  }
  for source in [
    "a ? (b): T => c : d;",
    "(a): T => a;",
    "(a?) => a;",
    "(this) => a;",
  ] {
    let error = shape_of(source, Language::JavaScript).unwrap_err();
    assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
  }
}

#[test]
fn arrow_return_types_in_case_clauses() {
  // `parseCaseClause` 允许返回类型：`(a): T => b` 总是箭头函数，之后还要有 `:`。
  let arena = Bump::new();
  for source in [
    "switch (x) { case (a): b; case (c): { d; } case (e): f(); }",
    "switch (x) { case (a): T => b: c; }",
  ] {
    parse_with_options(source, &arena, options(Language::TypeScript))
      .unwrap_or_else(|e| panic!("{source:?}: {e}"));
  }
  let source = "switch (x) { case (a): b => c; }";
  let error = parse_with_options(source, &arena, options(Language::TypeScript)).unwrap_err();
  assert_eq!(error.offset as usize, source.find("; }").unwrap());
}

#[test]
fn nested_return_types_in_conditionals() {
  // parser.go `parseConditionalExpressionRest`、`parsePossibleParenthesizedArrowFunctionExpression`：
  // 试探中的函数体可以再试探，失败的位置记入 `notParenthesizedArrow`。
  assert_arrow(
    "a ? (b): T => c ? (d): U => e : f : g;",
    "(? a (b=>(ref T) (? c (d=>(ref U) e) f)) g)",
  );
  assert_arrow(
    "a ? (b): T => c ? (d): U[] => e : f : g;",
    "(? a (b=>(ref T) (? c (d=>(array (ref U)) e) f)) g)",
  );
  assert_arrow(
    "a ? (b): T => { return c ? (d): U | V => e : f; } : g;",
    "(? a (b=>(ref T) { return c ? (d): U | V => e : f; }) g)",
  );
  assert_arrow(
    "a ? async (b): T => c ? async (d): U => e : f : g;",
    "(? a (async b=>(ref T) (? c (async d=>(ref U) e) f)) g)",
  );
  // 函数体之后的 `:` 归内层：外层的 `(b)` 之后没有第二个 `:`，回退为括号表达式。
  assert_arrow(
    "a ? (b) : T => c ? (d) : U => e;",
    "(? a (b) (T=> (? c (d) (U=> e))))",
  );
  assert_arrow(
    "a ? (b) : T => c ? (d): U[] => e : f;",
    "(? a (b) (T=> (? c (d=>(array (ref U)) e) f)))",
  );
  // 内层的函数体之后没有 `:`，外层有。
  assert_arrow(
    "a ? (b): T => (c) : d => e;",
    "(? a (b=>(ref T) (c)) (d=> e))",
  );
  // 两种解析都不成立：缺少条件表达式的 `:`。
  for source in [
    "a ? (b): T => c ? (d): U[] => e;",
    "a ? (b): T[] => c ? (d): U => e : f;",
  ] {
    let error = shape_of(source, Language::TypeScript).unwrap_err();
    assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
  }
  assert_arrow(
    "a ? (b): T => { return c ? (d) : e; } : f;",
    "(? a (b=>(ref T) { return c ? (d) : e; }) f)",
  );
  assert_arrow(
    "a ? (b): T => c ? (d) : e : f;",
    "(? a (b=>(ref T) (? c (d) e)) f)",
  );
  assert_arrow(
    "a ? (b): ((c) => D) => b : c;",
    "(? a (b=>(paren (fn (c): (ref D))) b) c)",
  );
  assert_arrow(
    "a ? (b): keyof D => b : c;",
    "(? a (b=>(keyof (ref D)) b) c)",
  );
  // 对象类型的返回类型（parser.go `parseTypeLiteral`）。
  assert_arrow(
    "a ? (b): { c: D } => b : c;",
    "(? a (b=>({} (prop c: (ref D))) b) c)",
  );
  assert_arrow(
    "a ? (b) : T => c ? (d): U => e : g;",
    "(? a (b) (T=> (? c (d=>(ref U) e) g)))",
  );
  assert_arrow(
    "a ? (b): T[] => <T>b : c;",
    "(? a (b=>(array (ref T)) <T>b) c)",
  );
  // 函数体超出深度上限：不能确定，不误报语法错误
  let deep = format!("{}b{}", "[".repeat(300), "]".repeat(300));
  for source in [
    format!("a ? (b): T => {deep} : d;"),
    format!("a ? (b): T => c ? (d): U => {deep} : e : f;"),
  ] {
    let error = shape_of(&source, Language::TypeScript).unwrap_err();
    assert!(!error.kind.is_syntax_error(), "{source:?}: {error}");
  }
}

#[test]
fn long_chains_of_ambiguous_arrows_stay_fast() {
  // 每个位置至多试探失败一次；不记下失败的位置时这些输入需要 2^n 步。
  for depth in [30, 60] {
    let chain = format!("{}x;", "a ? (b) : c => ".repeat(depth));
    let error = shape_of(&format!("{chain}:"), Language::TypeScript).unwrap_err();
    assert!(error.kind.is_syntax_error(), "{error}");
    let shape = shape_of(&chain, Language::TypeScript).unwrap();
    assert_eq!(shape.matches("(? a (b)").count(), depth);
    let nested = format!(
      "{}x{};",
      "a ? (b): T => ".repeat(depth),
      " : c".repeat(depth)
    );
    let shape = shape_of(&nested, Language::TypeScript).unwrap();
    assert_eq!(shape.matches("(b=>(ref T) ").count(), depth);
    // 少一个 `:`：最外层回退为括号表达式，其余仍是箭头函数
    let missing = nested.replacen(" : c", "", 1);
    let shape = shape_of(&missing, Language::TypeScript).unwrap();
    assert!(shape.starts_with("(? a (b) (T=> "), "{shape}");
    assert_eq!(shape.matches("(b=>(ref T) ").count(), depth - 1);
    // 不确定的判定同样只试探一次
    let deep = format!("{}x{} :", "[".repeat(300), "]".repeat(300));
    let too_deep = nested.replacen("x :", &deep, 1);
    let error = shape_of(&too_deep, Language::TypeScript).unwrap_err();
    assert!(!error.kind.is_syntax_error(), "{error}");
  }
  // 深度达到上限时返回结构化错误，不耗尽栈
  for (open, close) in [
    ("a ? (b): T => ", " : c"),
    ("a ? <T>(b): T => ", " : c"),
    ("a ? (b): T => { return ", " } : c"),
  ] {
    let source = format!("{}x{};", open.repeat(2_000), close.repeat(2_000));
    let error = shape_of(&source, Language::TypeScript).unwrap_err();
    assert!(!error.kind.is_syntax_error(), "{open}: {error}");
  }
  // 默认值中的嵌套歧义
  let source = format!("{}1{};", "a ? (b = ".repeat(30), ") : c => d".repeat(30));
  assert!(shape_of(&source, Language::TypeScript).is_ok());
  // 深层嵌套的类型返回上限错误，不耗尽栈
  let source = format!("(a: {}T{}) => a;", "(".repeat(5_000), ")".repeat(5_000));
  let error = shape_of(&source, Language::TypeScript).unwrap_err();
  assert!(matches!(error.kind, ParseErrorKind::NestingTooDeep { .. }));
}
