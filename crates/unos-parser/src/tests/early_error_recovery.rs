//! 语法完整、只违反早期错误的源码：[`syntax::parse_recovering`] 只报告，不丢弃语句。
//!
//! 每条规则的出处见各语法功能的测试，这里只核对三件事：同一段源码中的各处都报告，没有连带的误报，
//! 留下的语法树能用。标记的含义见 `recovery`。

use super::recovery::{Fixture, assert_recovers, assert_statements, module, script};
use crate::ParseErrorKind::{self, *};
use crate::ast::NodeData;
use crate::{Language, ParseError, ParseOptions, semantic, syntax};
use bumpalo::Bump;

/// 检查诊断，且没有丢弃任何语句：顶层语句首尾相接，覆盖整个源码。
fn assert_reports(marked: &str, options: ParseOptions, kinds: &[ParseErrorKind]) {
  let Fixture {
    source, offsets, ..
  } = Fixture::new(marked);
  let arena = Bump::new();
  let recovered = syntax::parse_recovering(&source, &arena, options);
  let expected: Vec<ParseError> = offsets
    .into_iter()
    .zip(kinds.iter().copied())
    .map(|(offset, kind)| ParseError { kind, offset })
    .collect();
  assert_eq!(recovered.diagnostics, expected, "{source:?}");
  assert_eq!(expected.len(), kinds.len(), "{source:?}");
  let ast = recovered.parsed.ast();
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    panic!("the root is a program");
  };
  let mut end = 0;
  for &statement in ast.children(statements) {
    let span = ast.span(statement);
    let gap = &source[end..span.start as usize];
    assert!(gap.trim().is_empty(), "{source:?} dropped {gap:?}");
    end = span.end as usize;
  }
  assert_eq!(source[end..].trim(), "", "{source:?}");
  // 语义分析会核对 parser 记下的声明信息
  semantic::analyze(&recovered.parsed, semantic::AnalyzeOptions::default())
    .unwrap_or_else(|error| panic!("{source:?}: {}", error.display_with(&source)));
}

#[test]
fn misplaced_jumps_and_labels() {
  let js = script(Language::JavaScript);
  assert_reports(
    "‸return a; ‸break; ‸continue; b;",
    js,
    &[
      ReturnOutsideFunction,
      BreakOutsideIteration,
      ContinueOutsideIteration,
    ],
  );
  assert_reports(
    "a: ‸a: ‸break b; ‸continue a; for (;;) { ‸continue a }",
    js,
    &[
      DuplicateLabel,
      UndefinedBreakTarget,
      UndefinedContinueTarget,
      UndefinedContinueTarget,
    ],
  );
  assert_reports("try { a } ‸b;", js, &[MissingCatchOrFinally]);
}

#[test]
fn declarations_in_statement_position() {
  let js = script(Language::JavaScript);
  assert_reports(
    "a: ‸function* b() {} while (c) ‸function d() {} if (e) ‸class F {} else ‸const f = 1;",
    js,
    &[DeclarationInStatementPosition; 4],
  );
  assert_reports(
    "if (a) ‸async function b() {} with (c) ‸let\n[d] = e;",
    js,
    &[DeclarationInStatementPosition; 2],
  );
  // 各有自己的作用域，不会再报重复声明
  assert_reports(
    "if (a) ‸class A {} else ‸class A {} class A {} b: ‸class A {}",
    js,
    &[DeclarationInStatementPosition; 3],
  );
  assert_reports(
    "if (a) ‸type B = c; else ‸interface D {} while (e) ‸abstract class F {}",
    script(Language::TypeScript),
    &[DeclarationInStatementPosition; 3],
  );
  assert_reports(
    "‸a: var b; ‸c: let d; ‸e: type F = g;",
    script(Language::TypeScript),
    &[LabelNotAllowedHere; 3],
  );
}

#[test]
fn variable_declarations() {
  let js = script(Language::JavaScript);
  assert_reports(
    "const ‸a; let ‸{b}; const c = 1, ‸[d], ‸e;",
    js,
    &[
      MissingConstInitializer,
      MissingDestructuringInitializer,
      MissingDestructuringInitializer,
      MissingConstInitializer,
    ],
  );
  assert_reports(
    "for (const ‸a = 1 of b) c; for (let d, ‸e of f) g; for (let ‸h = 1 in i) j;",
    js,
    &[
      ForInOfInitializer,
      ForInOfMultipleDeclarations,
      ForInOfInitializer,
    ],
  );
  assert_reports(
    "let a‸! = 1; let b‸!; try {} catch (c: ‸string) {}",
    script(Language::TypeScript),
    &[
      InvalidDefiniteAssignment,
      InvalidDefiniteAssignment,
      CatchTypeAnnotation,
    ],
  );
}

#[test]
fn strict_mode_restrictions() {
  let js = script(Language::JavaScript);
  assert_reports(
    "function f() { \"use strict\"; ‸with (a) b; delete ‸c; ‸eval = 1; ‸arguments++; ‸010; \"‸\\01\"; }",
    js,
    &[
      WithInStrictMode,
      DeleteOfIdentifier,
      RestrictedAssignmentIdentifier,
      RestrictedUpdateIdentifier,
      LegacyNumericLiteral,
      LegacyEscapeInStrictMode { character: '0' },
    ],
  );
  // 只在这里保留的名称仍作名称；真正的关键字不行
  assert_reports(
    "function f() { \"use strict\"; let ‸yield, ‸static; ‸public; } async () => { ‸await: b; }; function* g() { let ‸yield; }",
    js,
    &[ReservedWordAsIdentifier; 5],
  );
  assert_recovers("«let ‸if;» a;", js, &[ReservedWordAsIdentifier]);
  assert_recovers("«let ‸v\\u0061r;» a;", js, &[ReservedWordAsIdentifier]);
}

#[test]
fn module_declarations_out_of_place() {
  let module_js = module(Language::JavaScript);
  assert_reports(
    "‸import a from \"b\"; ‸export { a };",
    script(Language::JavaScript),
    &[ModuleDeclarationOutsideModule; 2],
  );
  assert_reports(
    "function f() { ‸export const a = 1; ‸import b from \"c\"; } if (d) ‸export { d }; { ‸export default e; }",
    module_js,
    &[ModuleDeclarationNotAtTopLevel; 4],
  );
  // 字符串不是引用，不查找它的声明
  assert_reports(
    "export { ‸\"a\", ‸if }; b;",
    module_js,
    &[StringLocalExport, ReservedWordAsIdentifier],
  );
  assert_reports(
    "import a from \"b\" with { c: \"1\", ‸\"c\": \"2\", ‸c: \"3\" };",
    module_js,
    &[DuplicateImportAttribute; 2],
  );
}

#[test]
fn typescript_module_declarations() {
  let ts = module(Language::TypeScript);
  assert_reports(
    "import ‸type a, { b } from \"c\"; import type { ‸type d } from \"e\"; ‸import type f = g.h;",
    ts,
    &[
      TypeOnlyImportWithDefaultAndNamed,
      TypeModifierInTypeOnlyList,
      TypeOnlyImportAlias,
    ],
  );
  assert_reports(
    "‸export as namespace A; module ‸\"b\" {} type C = import(\"d\", { with: { \"resolution-mode\": ‸\"e\" } });",
    ts,
    &[
      GlobalModuleExportOutsideDeclarationFile,
      QuotedModuleName,
      InvalidResolutionMode,
    ],
  );
  assert_reports(
    "function f() { ‸declare let a; ‸namespace N {} } if (b) ‸declare let c;",
    ts,
    &[
      ModifierNotAllowedHere,
      NamespaceNotAtTopLevel,
      ModifierNotAllowedHere,
    ],
  );
}

#[test]
fn functions_and_parameters() {
  let js = script(Language::JavaScript);
  assert_reports(
    "function f(‸...a, b) {} function g(...a ‸= 1) {} ((‸...a, b, ...c) => d); (...x ‸= 1) => e;",
    js,
    &[
      RestElementNotLast,
      RestElementInitializer,
      RestElementNotLast,
      RestElementInitializer,
    ],
  );
  assert_reports(
    "function f(a, ‸a, b, ‸a, ‸b) { \"use strict\"; }",
    js,
    &[DuplicateParameter; 3],
  );
  assert_reports(
    "function* f(a = ‸yield) {} async function g(a = ‸await b) {}",
    js,
    &[YieldInParameters, AwaitInParameters],
  );
  assert_reports(
    "({ get a‸(b) {}, set c‸() {}, set d‸(...e) {} });",
    js,
    &[InvalidAccessorParameters; 3],
  );
  assert_reports("a\n‸=> b; (c)\n‸=> d;", js, &[LineTerminatorBeforeArrow; 2]);
  let ts = script(Language::TypeScript);
  assert_reports(
    "function f(a?, ‸b, ‸c? = 1, ...d‸?) {} function g‸<>(‸@a b) {}",
    ts,
    &[
      RequiredElementAfterOptional,
      OptionalParameterInitializer,
      OptionalRestElement,
      EmptyTypeParameterList,
      DecoratorNotAllowed,
    ],
  );
  assert_reports(
    "class A { constructor(‸public { a }, ‸private ...b) {} }",
    ts,
    &[InvalidParameterModifier; 2],
  );
}

#[test]
fn expressions_and_assignment_targets() {
  let js = script(Language::JavaScript);
  assert_reports(
    "-a ‸** b; ‸c ?? d || e; ‸f && g ?? h;",
    js,
    &[
      UnaryBeforeExponentiation,
      MixedNullishCoalescing,
      MixedNullishCoalescing,
    ],
  );
  assert_reports(
    "‸1 = a; ‸b + c = d; ‸++1; (e, f)‸--; [‸g()] = h; ({ ‸i() {} } = j);",
    js,
    &[
      InvalidAssignmentTarget,
      InvalidAssignmentTarget,
      InvalidUpdateTarget,
      InvalidUpdateTarget,
      InvalidDestructuringTarget,
      InvalidDestructuringTarget,
    ],
  );
  assert_reports(
    "[‸...a, b] = c; ({ ...‸{ d } } = e); ({ ‸...f, g } = h); [...i ‸= 1] = j;",
    js,
    &[
      RestElementNotLast,
      ObjectRestPattern,
      RestElementNotLast,
      RestElementInitializer,
    ],
  );
  assert_reports(
    "({ a ‸= 1 }); ({ __proto__: b, ‸__proto__: c });",
    js,
    &[CoverInitializedName, DuplicateProto],
  );
  assert_reports(
    "new a‸?.b(); c?.d‸`e`; ‸new.target; ‸import.meta; ‸super.a; ‸super();",
    js,
    &[
      OptionalChainInNewCallee,
      OptionalChainTemplate,
      NewTargetOutsideFunction,
      ImportMetaOutsideModule,
      SuperPropertyNotAllowed,
      SuperCallNotAllowed,
    ],
  );
  assert_reports(
    "/a/g‸g; /b/u‸v; /c/‸z;",
    js,
    &[
      DuplicateRegExpFlag { flag: 'g' },
      ConflictingRegExpFlags,
      InvalidRegExpFlag { flag: 'z' },
    ],
  );
  assert_reports(
    "a?.b.‸#c; d‸<e>.f; function g() { ‸await h; } class A { b = ‸await c }",
    script(Language::TypeScript),
    &[
      PrivateNameInOptionalChain,
      InstantiationExpressionPropertyAccess,
      AwaitExpressionOutsideAsyncFunction,
      AwaitExpressionOutsideAsyncFunction,
    ],
  );
}

#[test]
fn classes() {
  let js = script(Language::JavaScript);
  assert_reports(
    "class A { constructor() {} ‸constructor() {} } class B { get ‸constructor() {} static ‸prototype() {} ‸constructor = 1 }",
    js,
    &[
      DuplicateConstructor,
      InvalidConstructor,
      StaticPrototype,
      ClassFieldNamedConstructor,
    ],
  );
  // 没有操作数的 `await` 按名称解析，不再报缺少表达式
  assert_reports(
    "class A { static { ‸await; ‸await a; ‸await = 1; ‸arguments; ‸super(); } }",
    js,
    &[
      AwaitInStaticBlock,
      AwaitInStaticBlock,
      AwaitInStaticBlock,
      ArgumentsInClassInitializer,
      SuperCallNotAllowed,
    ],
  );
  assert_reports(
    "class A { m() { delete ‸this.#a; 1 + ‸#a; ‸#b in c; super.‸#a } #a; ‸#constructor }",
    js,
    &[
      DeletePrivateName,
      UnexpectedPrivateName,
      UndeclaredPrivateName,
      ExpectedPropertyName,
      PrivateConstructorName,
    ],
  );
}

#[test]
fn typescript_class_members() {
  let ts = script(Language::TypeScript);
  assert_reports(
    "class A { private ‸public a; ‸readonly m() {} } abstract class B { private ‸abstract b; abstract get ‸c() { return 1 } }",
    ts,
    &[
      InvalidModifier,
      InvalidModifier,
      InvalidModifier,
      AbstractAccessorImplementation,
    ],
  );
  assert_reports(
    "class A { ‸accessor m() {} ‸accessor a?; constructor(): ‸void {} constructor‸<T>() {} set b(c): ‸d {} }",
    ts,
    &[
      InvalidAccessorModifier,
      InvalidAccessorModifier,
      ReturnTypeNotAllowed,
      TypeParametersNotAllowed,
      ReturnTypeNotAllowed,
    ],
  );
  assert_reports(
    "class A { ‸[a()]: 1; [b: string‸, ]: c; *‸d(); ‸@e constructor(); }",
    ts,
    &[
      DynamicClassFieldName,
      InvalidIndexSignatureParameter,
      GeneratorOverload,
      DecoratorNotAllowed,
    ],
  );
}

#[test]
fn ambient_contexts() {
  assert_reports(
    "declare namespace N { let a = ‸1; const b = ‸c; function f() ‸{} ‸d; ‸async function g(); function‸* h(); ‸declare let i; }",
    script(Language::TypeScript),
    &[
      AmbientInitializer,
      AmbientConstInitializer,
      ImplementationInAmbientContext,
      StatementInAmbientContext,
      AsyncInAmbientContext,
      GeneratorInAmbientContext,
      DeclareInAmbientContext,
    ],
  );
  assert_reports(
    "declare class A { a = ‸1; m() ‸{} static { ‸b } ‸async c(); *‸d(); } declare ‸async function e();",
    script(Language::TypeScript),
    &[
      AmbientInitializer,
      ImplementationInAmbientContext,
      StatementInAmbientContext,
      AsyncInAmbientContext,
      GeneratorInAmbientContext,
      AsyncInAmbientContext,
    ],
  );
  assert_reports(
    "‸function f() ‸{} export default ‸a + b;",
    script(Language::TypeScriptDeclaration),
    &[
      MissingDeclareModifier,
      ImplementationInAmbientContext,
      AmbientExportExpression,
    ],
  );
}

#[test]
fn types_and_type_members() {
  let ts = script(Language::TypeScript);
  assert_reports(
    "type A = | ‸() => a | b; type C = d & ‸new () => e; let f: () => g | h;",
    ts,
    &[UnparenthesizedFunctionType; 2],
  );
  assert_reports(
    "type A = [a?, ‸b, ...c[], ‸...d[], ‸...e‸?: f];",
    ts,
    &[
      RequiredElementAfterOptional,
      TupleElementAfterRest,
      TupleElementAfterRest,
      OptionalRestElement,
    ],
  );
  assert_reports(
    "type A = ‸readonly b; type C = unique ‸d; type E = ‸infer F; class B<‸public T> {}",
    ts,
    &[
      InvalidReadonlyType,
      UniqueWithoutSymbol,
      InferOutsideConditionalExtends,
      InvalidTypeParameterModifier,
    ],
  );
  assert_reports(
    "type A = { ‸a: b; [k in K]: c; ‸static d: e; ‸[f()]: g; get h‸(i); [‸j?: string]: k };",
    ts,
    &[
      MappedTypeMember,
      InvalidTypeMemberModifier,
      DynamicTypeMemberName,
      InvalidAccessorParameters,
      InvalidIndexSignatureParameter,
    ],
  );
}

#[test]
fn jsx_attributes_and_expressions() {
  let jsx = script(Language::Jsx);
  assert_reports(
    "<a b=‸{} c={‸d, e} ‸c=\"1\">{‸f, g}</a>;",
    jsx,
    &[
      EmptyJsxAttributeExpression,
      CommaInJsxExpression,
      DuplicateJsxAttribute,
      CommaInJsxExpression,
    ],
  );
  assert_reports(
    "<a:b c:d ‸c:d e ‸e ‸e />;",
    jsx,
    &[DuplicateJsxAttribute; 3],
  );
}

/// 语法树中没有位置存放的部分：报告后丢弃，语句留下。
#[test]
fn drops_only_the_parts_without_a_place() {
  let ts = script(Language::TypeScript);
  assert_recovers(
    "class A extends B‸«, C» implements D «‸implements E» {}",
    ts,
    &[InvalidClassHeritage; 2],
  );
  assert_recovers(
    "interface A extends B «‸extends C» {} interface D «‸implements E, F» {}",
    ts,
    &[DuplicateHeritageClause, InterfaceImplements],
  );
  assert_statements(
    "type A = { a: b = ‸1; c: d };",
    ts,
    &[PropertySignatureInitializer],
    &["type A = { a: b = 1; c: d };"],
  );
  // 装饰器之后不是 class：声明留下
  assert_recovers(
    "«‸@a» function f() {} «‸@b(c) @d» let e; «‸@f» interface G {}",
    ts,
    &[DecoratorNotAllowed; 3],
  );
}

/// 留下的部分没有对应的 ESTree 形状，或要猜测怎样继续的，仍丢弃整条语句。
#[test]
fn statements_without_a_usable_tree_are_dropped() {
  let ts = module(Language::TypeScript);
  for (marked, kind) in [
    // `with` 的成员在 ESTree 中是 ImportAttribute，值只能是字符串
    (
      "«declare module \"*.a\" with { type: ‸\"b\" | \"c\" } {}»\nd;",
      ModuleAttributeTypeNotString,
    ),
    // `using` 声明没有 ambient 的形式
    ("«‸declare using a;» b;", UsingInAmbientContext),
  ] {
    assert_recovers(marked, ts, &[kind]);
  }
}

/// 一处错误不会引出别的诊断。
#[test]
fn reports_one_diagnostic_per_error() {
  for (marked, options, kind) in [
    // ambient 中的 generator 不再按重载签名报告
    (
      "declare function‸* f();",
      script(Language::TypeScript),
      GeneratorInAmbientContext,
    ),
    // 导出检查只看顶层语句
    (
      "{ ‸export { a, a }; }",
      module(Language::JavaScript),
      ModuleDeclarationNotAtTopLevel,
    ),
    // 冲突的修饰符只报告第一个
    (
      "class A { static ‸public private a; }",
      script(Language::TypeScript),
      InvalidModifier,
    ),
    // 之后的每个参数都不再报告
    (
      "function f(‸...a, b, c) {}",
      script(Language::JavaScript),
      RestElementNotLast,
    ),
  ] {
    assert_reports(marked, options, &[kind]);
  }
}
