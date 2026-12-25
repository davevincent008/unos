//! TypeScript 接口与对象类型的成员，以及接口的 `extends`。规则依据 TypeScript main（核对时为
//! `fa381208a351c8293d38ea796aed80374e92b87a`）的 `tsc/internal/parser/parser.go`
//! （`parseInterfaceDeclaration`、`parseHeritageClause`、`parseObjectTypeMembers`、`parseTypeMember`、
//! `parseSignatureMember`、`parsePropertyOrMethodSignature`、`parseAccessorDeclaration`、
//! `isIndexSignature`、`parseIndexSignatureDeclaration`、`parseTypeMemberSemicolon`、
//! `parseModifiersEx`、`nextTokenCanFollowModifier`、`isStartOfMappedType`）与
//! `tsc/internal/checker/grammarchecks.go`（`checkGrammarModifiers`、
//! `checkGrammarIndexSignatureParameters`、`checkGrammarProperty`、`checkGrammarMethod`、
//! `checkGrammarAccessor`、`checkGrammarInterfaceDeclaration`、`checkGrammarHeritageClause`）。

use super::types::describe;
use crate::ast::{Ast, NodeData, NodeId};
use crate::{
  Language, ParseErrorKind, ParseOptions, SourceType, TokenKind, parse_with_options, semantic,
  syntax,
};
use bumpalo::Bump;

fn options(language: Language) -> ParseOptions {
  ParseOptions::default().with_language(language)
}

/// 首条语句：接口时写出 `extends` 与各成员，变量时写出类型注解，都用 [`describe`]。
fn first_statement(ast: &Ast<'_, '_>) -> String {
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    unreachable!()
  };
  let statement = ast.children(statements)[0];
  match ast.data(statement) {
    NodeData::InterfaceDeclaration {
      extends, members, ..
    } => {
      let mut parts: Vec<String> = extends.iter().map(|&id| describe(ast, id)).collect();
      parts.extend(ast.children(members).iter().map(|&id| describe(ast, id)));
      parts.join(" ")
    }
    NodeData::VariableDeclaration { declarations, .. } => {
      let NodeData::VariableDeclarator { binding, .. } = ast.data(ast.children(declarations)[0])
      else {
        unreachable!()
      };
      let NodeData::AnnotatedBinding { ty: Some(ty), .. } = ast.data(binding) else {
        panic!("expected an annotated binding")
      };
      describe(ast, ty)
    }
    other => panic!("unexpected statement {other:?}"),
  }
}

/// TypeScript 接受 `source`，首条语句写作 `expected`；一遍检查与独立检查一致，JavaScript 拒绝。
#[track_caller]
fn assert_members(source: &str, expected: &str) {
  let arena = Bump::new();
  let typescript = options(Language::TypeScript);
  let ast =
    parse_with_options(source, &arena, typescript).unwrap_or_else(|e| panic!("{source:?}: {e}"));
  assert_eq!(first_statement(&ast), expected, "{source:?}");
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
    "{source:?}: {error}"
  );
}

#[test]
fn property_signatures() {
  // `parsePropertyOrMethodSignature`：名称、可选的 `?` 与类型注解；`parseModifiers` 读取 `readonly`。
  for (source, expected) in [
    ("interface I { a }", "(prop a)"),
    ("interface I { a?: string }", "(prop a?: string)"),
    ("interface I { a? }", "(prop a?)"),
    (
      "interface I { readonly a: T }",
      "(prop readonly a: (ref T))",
    ),
    (
      "interface I { readonly a?: T }",
      "(prop readonly a?: (ref T))",
    ),
    ("interface I { 'a': T }", "(prop 'a': (ref T))"),
    (
      "interface I { 0: T; 1n: U }",
      "(prop 0: (ref T)) (prop 1n: (ref U))",
    ),
    ("interface I { [a.b]: T }", "(prop [a.b]: (ref T))"),
    ("interface I { ['a']?: T }", "(prop ['a']?: (ref T))"),
    ("interface I { [-1]: T }", "(prop [-1]: (ref T))"),
    (
      "interface I { default: T; new: U }",
      "(prop default: (ref T)) (prop new: (ref U))",
    ),
    // 修饰符之后不能开始成员名时，它是成员名（`nextTokenCanFollowModifier`）。
    ("interface I { readonly: T }", "(prop readonly: (ref T))"),
    ("interface I { readonly? }", "(prop readonly?)"),
    (
      "interface I { readonly\n a: T }",
      "(prop readonly) (prop a: (ref T))",
    ),
    (
      "interface I { get: T; set? }",
      "(prop get: (ref T)) (prop set?)",
    ),
    ("interface I { public: T }", "(prop public: (ref T))"),
    // 类体之外的私有名称由 checker.go 以普通诊断报告。
    ("interface I { #a: T }", "(prop #a: (ref T))"),
  ] {
    assert_members(source, expected);
  }
}

#[test]
fn member_separators() {
  // `parseTypeMemberSemicolon`：`,` 或 `;`，或在 `}`、源码末尾与换行处省略。
  for (source, expected) in [
    ("interface I { a; b: T }", "(prop a) (prop b: (ref T))"),
    ("interface I { a, b: T, }", "(prop a) (prop b: (ref T))"),
    (
      "interface I { a\n b(): T }",
      "(prop a) (method b (): (ref T))",
    ),
    (
      "interface I { a: T\n [k: string]: U }",
      "(prop a: (ref T)) (index k: string: (ref U))",
    ),
  ] {
    assert_members(source, expected);
  }
  for (source, needle) in [
    ("interface I { a b }", "b"),
    ("interface I { a: T b: U }", "b"),
    ("interface I { m() n() }", "n()"),
    ("interface I { (): T x }", "x"),
  ] {
    assert_error(source, needle, ParseErrorKind::ExpectedMemberSeparator);
  }
}

#[test]
fn method_call_and_construct_signatures() {
  // `parsePropertyOrMethodSignature`（`(`、`<` 之后是方法签名）与 `parseSignatureMember`。
  for (source, expected) in [
    ("interface I { m(): void }", "(method m (): void)"),
    (
      "interface I { m?(a: T, b?): U }",
      "(method m? (a: T, b?): (ref U))",
    ),
    (
      "interface I { m<T>(a: T): T }",
      "(method m (<> (tp T)) (a: T): (ref T))",
    ),
    ("interface I { m() }", "(method m ())"),
    ("interface I { [a.b](): T }", "(method [a.b] (): (ref T))"),
    (
      "interface I { get(): T; set?(v) }",
      "(method get (): (ref T)) (method set? (v))",
    ),
    ("interface I { new?(): T }", "(method new? (): (ref T))"),
    ("interface I { (): T }", "(call (): (ref T))"),
    (
      "interface I { <const T>(...a: T[]): T }",
      "(call (<> (tp const T)) (...a: T[]): (ref T))",
    ),
    ("interface I { new (a: T): I }", "(new (a: T): (ref I))"),
    (
      "interface I { new <T>(): T }",
      "(new (<> (tp T)) (): (ref T))",
    ),
    // 参数可以有初始值与绑定模式（TS2371 来自 checker.go `checkParameter`），也可以是 `this`。
    (
      "interface I { m(a = 1, { b }: T): void }",
      "(method m (a = 1, { b }: T): void)",
    ),
    (
      "interface I { m(this: T): void }",
      "(method m (this: T): void)",
    ),
  ] {
    assert_members(source, expected);
  }
  // `checkGrammarParameterList`：可选参数之后的必选参数（TS1016）。
  assert_error(
    "interface I { m(a?, b): void }",
    "b)",
    ParseErrorKind::RequiredElementAfterOptional,
  );
  // 方法签名的类型参数不能有 `in`（TS1274）。
  assert_error(
    "interface I { m<in T>(): void }",
    "in T",
    ParseErrorKind::InvalidTypeParameterModifier,
  );
}

#[test]
fn accessor_signatures() {
  // `parseTypeMember`：`get`、`set` 之后是 `[` 或字面量属性名时开始访问器，可以换行
  // （`canFollowGetOrSetKeyword`）。
  for (source, expected) in [
    ("interface I { get a(): T }", "(get a (): (ref T))"),
    ("interface I { set a(v: T) }", "(set a (v: T))"),
    (
      "interface I { get [a.b](): T; set 'c'(v) }",
      "(get [a.b] (): (ref T)) (set 'c' (v))",
    ),
    ("interface I { get\n a(): T }", "(get a (): (ref T))"),
    (
      "interface I { get a(this: I): T }",
      "(get a (this: I): (ref T))",
    ),
  ] {
    assert_members(source, expected);
  }
  use ParseErrorKind::{
    ImplementationInAmbientContext, InvalidAccessorParameters, ReturnTypeNotAllowed,
    TypeParametersNotAllowed,
  };
  for (source, needle, kind) in [
    // `checkGrammarAccessor`：函数体（TS1183）、类型参数（TS1094）、参数（TS1054、TS1049、TS1051、
    // TS1052、TS1053）、setter 的返回类型（TS1095）。
    (
      "interface I { get a() {} }",
      "{}",
      ImplementationInAmbientContext,
    ),
    (
      "var x: { set a(v) {} };",
      "{}",
      ImplementationInAmbientContext,
    ),
    (
      "interface I { get a<T>(): T }",
      "<",
      TypeParametersNotAllowed,
    ),
    (
      "interface I { get a(b): T }",
      "(",
      InvalidAccessorParameters,
    ),
    ("interface I { set a() }", "(", InvalidAccessorParameters),
    (
      "interface I { set a(b, c) }",
      "(",
      InvalidAccessorParameters,
    ),
    ("interface I { set a(b?) }", "(", InvalidAccessorParameters),
    (
      "interface I { set a(b = 1) }",
      "(",
      InvalidAccessorParameters,
    ),
    (
      "interface I { set a(...b) }",
      "(",
      InvalidAccessorParameters,
    ),
    ("interface I { set a(b): T }", "T", ReturnTypeNotAllowed),
  ] {
    assert_error(source, needle, kind);
  }
}

#[test]
fn index_signatures() {
  // `isIndexSignature` 与 `parseIndexSignatureDeclaration`；`checkGrammarIndexSignatureParameters`
  // 接受 `string`、`number`、`symbol` 与它们的联合（`isValidIndexKeyType`）。
  for (source, expected) in [
    (
      "interface I { [k: string]: T }",
      "(index k: string: (ref T))",
    ),
    (
      "interface I { readonly [k: number]: T }",
      "(index readonly k: number: (ref T))",
    ),
    ("interface I { [k: symbol] }", "(index k: symbol)"),
    (
      "interface I { [k: string | number]: T }",
      "(index k: string | number: (ref T))",
    ),
    (
      "interface I { [k: (string)]: T }",
      "(index k: (string): (ref T))",
    ),
    // 联合中的字面量被同类的基本类型吸收：`"a" | string` 就是 `string`。
    (
      "interface I { [k: 'a' | string]: T }",
      "(index k: 'a' | string: (ref T))",
    ),
    (
      "interface I { [k: 1 | number | symbol]: T }",
      "(index k: 1 | number | symbol: (ref T))",
    ),
    (
      "var x: { [k: string]: T };",
      "({} (index k: string: (ref T)))",
    ),
  ] {
    assert_members(source, expected);
  }
  use ParseErrorKind::{InvalidIndexSignatureParameter, InvalidIndexSignatureParameterType};
  for (source, needle, kind) in [
    // TS1096：参数不是恰好一个（没有参数时报在成员上，多于一个时报在首个参数上）。
    ("interface I { []: T }", "[", InvalidIndexSignatureParameter),
    (
      "interface I { readonly []: T }",
      "readonly",
      InvalidIndexSignatureParameter,
    ),
    (
      "interface I { [a: string, b: string]: T }",
      "a:",
      InvalidIndexSignatureParameter,
    ),
    // TS1025 尾逗号、TS1017 剩余参数、TS1018 修饰符、TS1019 `?`、TS1020 初始值、TS1022 缺少注解。
    (
      "interface I { [a: string,]: T }",
      ",",
      InvalidIndexSignatureParameter,
    ),
    (
      "interface I { [...a: string[]]: T }",
      "...",
      InvalidIndexSignatureParameter,
    ),
    (
      "interface I { [public a: string]: T }",
      "a:",
      InvalidIndexSignatureParameter,
    ),
    (
      "interface I { [a?: string]: T }",
      "a?",
      InvalidIndexSignatureParameter,
    ),
    (
      "interface I { [a: string = '']: T }",
      "a:",
      InvalidIndexSignatureParameter,
    ),
    (
      "interface I { [a, b]: T }",
      "a,",
      InvalidIndexSignatureParameter,
    ),
    // TS1337 字面量类型、TS1268 其他类型。
    (
      "interface I { [a: 'x']: T }",
      "a:",
      InvalidIndexSignatureParameterType,
    ),
    (
      "interface I { [a: 1 | 2]: T }",
      "a:",
      InvalidIndexSignatureParameterType,
    ),
    (
      "interface I { [a: 'x' | number]: T }",
      "a:",
      InvalidIndexSignatureParameterType,
    ),
    (
      "interface I { [a: boolean]: T }",
      "a:",
      InvalidIndexSignatureParameterType,
    ),
    (
      "interface I { [a: any]: T }",
      "a:",
      InvalidIndexSignatureParameterType,
    ),
    (
      "interface I { [a: string | null]: T }",
      "a:",
      InvalidIndexSignatureParameterType,
    ),
    (
      "interface I { [a: string[]]: T }",
      "a:",
      InvalidIndexSignatureParameterType,
    ),
    (
      "interface I { [a: {}]: T }",
      "a:",
      InvalidIndexSignatureParameterType,
    ),
    (
      "interface I { [a: this]: T }",
      "a:",
      InvalidIndexSignatureParameterType,
    ),
    (
      "interface I { [a: boolean | K]: T }",
      "a:",
      InvalidIndexSignatureParameterType,
    ),
  ] {
    assert_error(source, needle, kind);
  }
  // 取决于类型信息：类型引用可能是 `string` 的别名，也可能是泛型或字面量类型。单文件无法判定，接受。
  for source in [
    "interface I { [a: K]: T }",
    "interface I { [a: 'x' | K]: T }",
    "interface I { [a: string & K]: T }",
  ] {
    let arena = Bump::new();
    let options = ParseOptions::default().with_language(Language::TypeScript);
    let result = parse_with_options(source, &arena, options);
    assert!(result.is_ok(), "{source}: {result:?}");
  }
}

#[test]
fn brackets_that_are_not_index_signatures_are_computed_names() {
  // `nextIsUnambiguouslyIndexSignature` 之外的 `[` 开始计算属性名。
  assert_members("interface I { [a]: T }", "(prop [a]: (ref T))");
  assert_members("interface I { [a]?(): T }", "(method [a]? (): (ref T))");
}

#[test]
fn invalid_type_member_modifiers() {
  use ParseErrorKind::InvalidTypeMemberModifier;
  // `checkGrammarModifiers`：属性与方法签名上 `readonly` 之外的修饰符（TS1070），索引签名上的
  // （TS1071），方法签名上的 `readonly`（TS1024），重复的 `readonly`（TS1030）。
  for (source, needle) in [
    ("interface I { public a: T }", "public"),
    ("interface I { static a: T }", "static"),
    ("interface I { readonly declare a: T }", "declare"),
    ("interface I { async m(): T }", "async"),
    ("interface I { readonly m(): T }", "readonly"),
    ("interface I { private [k: string]: T }", "private"),
    ("interface I { readonly readonly a: T }", "readonly a"),
    ("interface I { in a: T }", "in a"),
    ("interface I { const enum: T }", "const"),
    ("var x: { abstract a: T };", "abstract"),
  ] {
    assert_error(source, needle, InvalidTypeMemberModifier);
  }
}

#[test]
fn export_and_default_as_type_member_names() {
  // `nextTokenCanFollowModifier`：`export` 之后（可以换行）是 `canFollowExportModifier` 接受的 token 时
  // 才是修饰符，`default` 之后须是 `nextTokenCanFollowDefaultKeyword` 接受的声明关键字；否则是成员名。
  for (source, expected) in [
    ("interface I { export: T }", "(prop export: (ref T))"),
    ("interface I { export(): T }", "(method export (): (ref T))"),
    (
      "interface I { default\n a: T }",
      "(prop default) (prop a: (ref T))",
    ),
    (
      "interface I { export\n default: T }",
      "(prop export) (prop default: (ref T))",
    ),
    (
      "interface I { export\n type: T }",
      "(prop export) (prop type: (ref T))",
    ),
    (
      "interface I { export\n as: T }",
      "(prop export) (prop as: (ref T))",
    ),
    (
      "interface I { default\n abstract\n class: T }",
      "(prop default) (prop abstract) (prop class: (ref T))",
    ),
    (
      "interface I { default\n async: T }",
      "(prop default) (prop async: (ref T))",
    ),
  ] {
    assert_members(source, expected);
  }
  // 是修饰符时报 TS1070。
  for (source, needle) in [
    ("interface I { export a: T }", "export"),
    ("interface I { export\n a: T }", "export"),
    ("interface I { export type a: T }", "export"),
    ("interface I { export default class: T }", "export"),
    ("interface I { default class: T }", "default"),
    ("interface I { default\n interface: T }", "default"),
    ("interface I { default abstract class: T }", "default"),
    ("interface I { default async function(): T }", "default"),
    ("interface I { export get a(): T }", "export"),
    ("interface I { export [k: string]: T }", "export"),
  ] {
    assert_error(source, needle, ParseErrorKind::InvalidTypeMemberModifier);
  }
  // 是成员名时，同一行的下一个名称之前缺少分隔符（TS1005）。
  for (source, needle) in [
    ("interface I { default a: T }", "a: T"),
    ("interface I { export default: T }", "default"),
    ("interface I { export type: T }", "type"),
    ("interface I { default abstract\n class: T }", "abstract"),
    ("interface I { const a: T }", "a: T"),
  ] {
    assert_error(source, needle, ParseErrorKind::ExpectedMemberSeparator);
  }
}

#[test]
fn accessor_signature_modifiers() {
  // `checkGrammarModifiers` 对接口与对象类型中的访问器没有单独的规则：可访问性修饰符、`static` 与
  // `override` 没有诊断。
  for (source, expected) in [
    (
      "interface I { public get a(): T }",
      "(get public a (): (ref T))",
    ),
    (
      "interface I { protected set a(v) }",
      "(set protected a (v))",
    ),
    (
      "interface I { private static override get [a](): T }",
      "(get private static override [a] (): (ref T))",
    ),
    ("interface I { static get #a() }", "(get static #a ())"),
    (
      "var x: { static set a(v); b: T };",
      "({} (set static a (v)) (prop b: (ref T)))",
    ),
    // `get` 之后不能开始成员名时，它是方法名。
    ("interface I { get #a() }", "(get #a ())"),
  ] {
    assert_members(source, expected);
  }
  for (member, needle) in [
    // TS1024、TS1242、TS1031、TS1275、TS1040/TS1042、TS1274
    ("readonly get a(): T", "readonly"),
    ("abstract get a(): T", "abstract"),
    ("declare get a(): T", "declare"),
    ("accessor get a(): T", "accessor"),
    ("async get a(): T", "async"),
    ("in get a(): T", "in "),
    ("out get a(): T", "out"),
    // TS1028、TS1029、TS1030
    ("public private get a(): T", "private"),
    ("static public set a(v)", "public"),
    ("override static get a(): T", "static"),
    ("override override get a(): T", "override get"),
    // TS18010
    ("private get #a(): T", "private"),
  ] {
    for source in [
      format!("type A = {{ {member} }}"),
      format!("namespace N {{ export var x: {{ {member} }} }}"),
    ] {
      assert_error(&source, needle, ParseErrorKind::InvalidTypeMemberModifier);
    }
  }
  // 修饰符先于 `checkGrammarAccessor` 检查。
  assert_error(
    "interface I { readonly get a(b): T }",
    "readonly",
    ParseErrorKind::InvalidTypeMemberModifier,
  );
  assert_error(
    "interface I { public get a() {} }",
    "{}",
    ParseErrorKind::ImplementationInAmbientContext,
  );
  // 私有名称同样能跟在修饰符之后（`tokenIsIdentifierOrKeyword`）。
  assert_members(
    "interface I { readonly #a: T }",
    "(prop readonly #a: (ref T))",
  );
}

#[test]
fn computed_names_must_be_literals_or_entity_names() {
  // `checkGrammarForInvalidDynamicName`：接口 TS1169，对象类型 TS1170（属性与方法）。
  for (source, needle) in [
    ("interface I { [f()]: T }", "["),
    ("interface I { [a + b](): T }", "["),
    ("var x: { [a[0]]: T };", "[a"),
    ("interface I { [a ? b : c] }", "["),
  ] {
    assert_error(source, needle, ParseErrorKind::DynamicTypeMemberName);
  }
  // `checkGrammarProperty`：形如映射类型的 `[k in K]` 报在首个成员上（TS7061）。
  assert_error(
    "interface I { a: T; [k in K]: T }",
    "a:",
    ParseErrorKind::MappedTypeMember,
  );
  // 初始值（TS1246、TS1247）报在初始值上。
  assert_error(
    "interface I { a: T = 1 }",
    "1",
    ParseErrorKind::PropertySignatureInitializer,
  );
  assert_error(
    "var x: { a = 1 };",
    "1",
    ParseErrorKind::PropertySignatureInitializer,
  );
}

#[test]
fn computed_names_in_interfaces_keep_the_outer_context() {
  // ast/utilities.go `GetThisContainer` 越过计算属性名与成员：接口成员的计算属性名在外层上下文中，
  // 成员的类型与签名不是模块顶层（binder.go `checkContextualIdentifier`）。
  let module = options(Language::TypeScript).with_source_type(SourceType::Module);
  let arena = Bump::new();
  assert!(parse_with_options("interface I { a: await }", &arena, module).is_ok());
  assert!(parse_with_options("interface I { m(a: await): void }", &arena, module).is_ok());
}

#[test]
fn object_type_literals() {
  // parser.go `parseNonArrayType`：`{` 不是映射类型时是对象类型（`parseTypeLiteral`）。
  for (source, expected) in [
    ("var x: {};", "({})"),
    ("var x: { a: T };", "({} (prop a: (ref T)))"),
    (
      "var x: { a: { b?: T }[] };",
      "({} (prop a: (array ({} (prop b?: (ref T))))))",
    ),
    (
      "var x: { readonly a; (): T; new (): T };",
      "({} (prop readonly a) (call (): (ref T)) (new (): (ref T)))",
    ),
    ("var x: { a } | { b };", "(| ({} (prop a)) ({} (prop b)))"),
    (
      "var x: { [k: string]: T }[];",
      "(array ({} (index k: string: (ref T))))",
    ),
    (
      "var x: { readonly [a]: T };",
      "({} (prop readonly [a]: (ref T)))",
    ),
  ] {
    assert_members(source, expected);
  }
  // 对象类型可以作函数的参数与返回类型、类字段与泛型实参。
  for source in [
    "function f(a: { b: T }): { c: U } { return a; }",
    "class C { a: { b(): void } = c; }",
    "let x: A<{ a: T }, { b }>;",
    "var f = (a: { b }): { c } => a;",
  ] {
    let arena = Bump::new();
    parse_with_options(source, &arena, options(Language::TypeScript))
      .unwrap_or_else(|e| panic!("{source:?}: {e}"));
  }
}

#[test]
fn interface_heritage() {
  // `parseHeritageClause` 与 `parseTypeHeritageClauseElement`：名称、`a.b.c` 与同一行的类型实参。
  for (source, expected) in [
    ("interface I extends A {}", "(extends (ref A))"),
    (
      "interface I extends A.B<C>, D<E, F> { a }",
      "(extends (ref A.B (ref C)) (ref D (ref E) (ref F))) (prop a)",
    ),
    (
      "interface I<T> extends A<T> {}",
      "(extends (ref A (ref T)))",
    ),
    (
      "interface I extends A.default {}",
      "(extends (ref A.default))",
    ),
  ] {
    assert_members(source, expected);
  }
  use ParseErrorKind::{DuplicateHeritageClause, InterfaceImplements, InvalidHeritageList};
  for (source, needle, kind) in [
    // `checkGrammarInterfaceDeclaration`：TS1172、TS1176；`checkGrammarHeritageClause`：TS1097、TS1009。
    (
      "interface I extends A extends B {}",
      "extends B",
      DuplicateHeritageClause,
    ),
    (
      "interface I implements A {}",
      "implements",
      InterfaceImplements,
    ),
    (
      "interface I extends A implements B {}",
      "implements",
      InterfaceImplements,
    ),
    ("interface I extends {}", "{", InvalidHeritageList),
    ("interface I extends A, {}", ",", InvalidHeritageList),
    (
      "interface I extends A<> {}",
      ">",
      ParseErrorKind::ExpectedType,
    ),
  ] {
    assert_error(source, needle, kind);
  }
}

#[test]
fn heritage_expressions() {
  // parser.go `parseTypeHeritageClauseElement`：每一项是 LeftHandSideExpression 加类型实参，不是名称时
  // 保留为表达式；checker.go `checkInterfaceDeclaration` 的 TS2499 是普通诊断，接受。
  for (source, expected) in [
    // compiler/interfaceMayNotBeExtendedWitACall.ts
    ("interface I extends f() {}", "(extends f())"),
    // conformance/interfaces/interfaceDeclarations/interfaceExtendingOptionalChain.ts
    ("interface I extends A?.B {}", "(extends A?.B)"),
    (
      "interface I extends A, b.c.d(1).e, B<T> {}",
      "(extends (ref A) b.c.d(1).e (ref B (ref T)))",
    ),
    ("interface I extends this {}", "(extends this)"),
    ("interface I extends (A) {}", "(extends (A))"),
    ("interface I extends A! {}", "(extends A!)"),
    ("interface I extends a[0] {}", "(extends a[0])"),
    ("interface I extends 'a' {}", "(extends 'a')"),
    ("interface I extends `a` {}", "(extends `a`)"),
    ("interface I extends new A {}", "(extends new A)"),
    ("interface I extends class {} {}", "(extends class {})"),
    (
      "interface I extends async function () {} {}",
      "(extends async function () {})",
    ),
    ("interface I extends async() {}", "(extends async())"),
    ("interface I extends async {}", "(extends (ref async))"),
    // 类型实参：之后能接续时属于表达式，否则是这一项的末尾。
    ("interface I extends f<T>(x) {}", "(extends f<T>(x))"),
    ("interface I extends a.f<T>`x` {}", "(extends a.f<T>`x`)"),
    ("interface I extends A<T>?.[0] {}", "(extends A<T>?.[0])"),
    ("interface I extends f()<T> {}", "(extends f()<T>)"),
    (
      "interface I extends (A)<T>, B {}",
      "(extends (A)<T> (ref B))",
    ),
    (
      "interface I extends f<<T>(a: T) => T>(x) {}",
      "(extends f<<T>(a: T) => T>(x))",
    ),
    // `parseTypeArguments` 不要求 `<` 在同一行。
    ("interface I extends A\n<T> {}", "(extends (ref A (ref T)))"),
    // `isValidHeritageClauseObjectLiteral`：`{}` 之后是 `,`、`{` 或另一个子句时是对象字面量。
    ("interface I extends {} {}", "(extends {})"),
    ("interface I extends {}, A {}", "(extends {} (ref A))"),
    (
      "interface I extends A, { a: 1 } {}",
      "(extends (ref A) { a: 1 })",
    ),
  ] {
    assert_members(source, expected);
  }
  let expected = |expected, found| ParseErrorKind::UnexpectedToken { expected, found };
  for (source, needle, kind) in [
    // `isStartOfLeftHandSideExpression` 不含一元运算符、装饰器与 JSX。
    (
      "interface I extends void {}",
      "void",
      ParseErrorKind::ReservedWordAsIdentifier,
    ),
    (
      "interface I extends @d class {} {}",
      "@",
      ParseErrorKind::ExpectedExpression,
    ),
    (
      "interface I extends A.B, {}",
      ",",
      ParseErrorKind::InvalidHeritageList,
    ),
    (
      "interface I extends f(), {}",
      ",",
      ParseErrorKind::InvalidHeritageList,
    ),
    (
      "interface I extends A B {}",
      "B",
      expected(TokenKind::LBrace, TokenKind::Ident),
    ),
    // 类型实参之后不能接续（`canFollowTypeArgumentsInExpression`）。
    (
      "interface I extends A<T>[0] {}",
      "[",
      expected(TokenKind::LBrace, TokenKind::LBracket),
    ),
    (
      "interface I extends A<T>! {}",
      "!",
      expected(TokenKind::LBrace, TokenKind::Bang),
    ),
    // `{` 之后不是 `}` 时总是对象字面量，之后缺少接口体。
    (
      "interface I extends { a: 1 }",
      "never",
      expected(TokenKind::LBrace, TokenKind::Eof),
    ),
    // TS1477。
    (
      "interface I extends A<T>.B {}",
      "<",
      ParseErrorKind::InstantiationExpressionPropertyAccess,
    ),
    (
      "interface I extends A extends f() {}",
      "extends f",
      ParseErrorKind::DuplicateHeritageClause,
    ),
    (
      "interface I extends f() implements B {}",
      "implements",
      ParseErrorKind::InterfaceImplements,
    ),
  ] {
    if needle == "never" {
      let arena = Bump::new();
      let error = parse_with_options(source, &arena, options(Language::TypeScript)).unwrap_err();
      assert_eq!((error.offset as usize, error.kind), (source.len(), kind));
    } else {
      assert_error(source, needle, kind);
    }
  }
  // TSX 中 `<` 同样不能开始一项。
  let arena = Bump::new();
  let error = parse_with_options(
    "interface I extends <a/> {}",
    &arena,
    options(Language::Tsx),
  )
  .unwrap_err();
  assert_eq!(
    (error.offset, error.kind),
    (20, ParseErrorKind::ExpectedExpression)
  );
}

#[test]
fn heritage_names_become_member_expressions() {
  // 名称先读作实体名，之后有后缀时原地改写，得到的节点与直接按表达式解析的相同。
  let arena = Bump::new();
  let shape = |ast: &Ast<'_, '_>| {
    let last_call = (0..ast.node_count())
      .map(|index| NodeId::new(u32::try_from(index).unwrap()))
      .rfind(|&id| matches!(ast.data(id), NodeData::CallExpression { .. }))
      .unwrap();
    let mut out = Vec::new();
    let mut todo = vec![last_call];
    while let Some(id) = todo.pop() {
      let children: Vec<NodeId> = match ast.data(id) {
        NodeData::CallExpression { callee, .. } => vec![callee],
        NodeData::StaticMemberExpression {
          object,
          property,
          optional: false,
        } => vec![object, property],
        NodeData::ExpressionWithTypeArguments { expression, .. } => vec![expression],
        NodeData::Identifier { .. } | NodeData::PrivateIdentifier { .. } => vec![],
        other => panic!("unexpected {other:?}"),
      };
      out.push(ast.source_text(ast.span(id)).to_owned());
      todo.extend(children);
    }
    out
  };
  let parse = |source: &str| {
    let ast = parse_with_options(source, &arena, options(Language::TypeScript))
      .unwrap_or_else(|e| panic!("{source:?}: {e}"));
    shape(&ast)
  };
  for expression in ["f()", "a.b.c()", "a.b<T>(c)", "a.default.b(c)"] {
    assert_eq!(
      parse(&format!("interface I extends {expression} {{}}")),
      parse(&format!("{expression};")),
      "{expression}"
    );
  }
  // 私有名称不能组成类型引用（`isValidHeritageTypeReferenceExpression` 只接受 Identifier 的链）。
  let source = "class C { static #b; m() { interface I extends C.#b, C.#b.c<T>, C.d {} } }";
  let ast = parse_with_options(source, &arena, options(Language::TypeScript)).unwrap();
  let types = ast
    .node_data()
    .iter()
    .find_map(|&data| match data {
      NodeData::HeritageClause { types } => Some(types),
      _ => None,
    })
    .unwrap();
  let kinds: Vec<_> = ast
    .children(types)
    .iter()
    .map(|&id| describe(&ast, id))
    .collect();
  assert_eq!(kinds, ["C.#b", "C.#b.c<T>", "(ref C.d)"]);
}

#[test]
fn heritage_expressions_reference_values() {
  // 表达式中的名称是值引用，类型引用中的不是；其中的函数照常建立作用域。
  let arena = Bump::new();
  for (source, expected) in [
    (
      "interface I extends a.b(c), D, E<F>, g<H>(k) {}",
      ["a", "c", "g", "k"].as_slice(),
    ),
    (
      "class C extends B implements f(x), D {}",
      ["B", "f", "x"].as_slice(),
    ),
    (
      "interface I extends f(function (p) { return p + q; }) {}",
      ["f", "q"].as_slice(),
    ),
    // 只有类型引用的子句不访问；有一处表达式时全部访问，类型引用仍不是值引用。
    (
      "interface I extends A, B.C<D> {} class E implements A {}",
      [].as_slice(),
    ),
    (
      "interface I extends A {} class E implements B {} interface J extends C, f() {}",
      ["f"].as_slice(),
    ),
    (
      "class C { static #b; m() { interface I extends D.#b {} } }",
      ["D"].as_slice(),
    ),
    // `?` 分支先试探箭头函数体，失败后回退重读。
    (
      "a ? (b): T => { interface I extends f() {} };",
      ["a", "b", "f"].as_slice(),
    ),
  ] {
    let parsed = syntax::parse(source, &arena, options(Language::TypeScript)).unwrap();
    let model = semantic::analyze(&parsed, semantic::AnalyzeOptions { check: true }).unwrap();
    let ast = parsed.ast();
    let mut names: Vec<_> = model
      .unresolved()
      .map(|name| ast.source_text(ast.span(name.node)))
      .collect();
    names.sort_unstable();
    assert_eq!(names, expected, "{source:?}");
  }
}

#[test]
fn long_and_nested_heritage_expressions() {
  let arena = Bump::new();
  // 长链在循环中改写与接续，不计嵌套深度。
  let chain = ".a".repeat(50_000);
  for source in [
    format!("interface I extends a{chain} {{}}"),
    format!("interface I extends a{chain}() {{}}"),
    format!("interface I extends a{}{chain} {{}}", "()".repeat(50_000)),
  ] {
    let ast = parse_with_options(&source, &arena, options(Language::TypeScript)).unwrap();
    assert!(ast.to_wire_bytes().is_ok());
  }
  // 每层实参中再嵌一个 heritage 表达式：名称不回退重读，节点数与层数成正比。
  let nodes = |depth: usize| {
    let open = "interface I extends A.b<T>(function () { ";
    let source = format!("{}{}", open.repeat(depth), " }) {}".repeat(depth));
    let arena = Bump::new();
    let ast = parse_with_options(&source, &arena, options(Language::TypeScript)).unwrap();
    ast.node_count()
  };
  assert_eq!(nodes(41) - nodes(21), nodes(21) - nodes(1));
  let deep = format!(
    "interface I extends {}a{} {{}}",
    "(".repeat(5_000),
    ")".repeat(5_000)
  );
  let error = parse_with_options(&deep, &arena, options(Language::TypeScript)).unwrap_err();
  assert!(matches!(error.kind, ParseErrorKind::NestingTooDeep { .. }));
}

#[test]
fn signature_members_store_their_signature_before_the_parameters() {
  let arena = Bump::new();
  let source = "interface I { m<T>(a: T): T; (): void; new (b) }";
  let ast = parse_with_options(source, &arena, options(Language::TypeScript)).unwrap();
  let signatures: Vec<_> = (0..ast.node_count())
    .map(|index| NodeId::new(u32::try_from(index).unwrap()))
    .filter_map(|id| ast.function_signature(id).map(|signature| (id, signature)))
    .map(|(id, signature)| {
      (
        ast.source_text(ast.span(id)),
        signature
          .type_parameters
          .map(|id| ast.source_text(ast.span(id))),
        signature
          .return_type
          .map(|id| ast.source_text(ast.span(id))),
      )
    })
    .collect();
  assert_eq!(
    signatures,
    [
      ("m<T>(a: T): T;", Some("<T>"), Some("T")),
      ("(): void;", None, Some("void")),
      ("new (b)", None, None),
    ]
  );
}

#[test]
fn nested_object_types_count_toward_the_nesting_depth() {
  let limit = ParseOptions::default().max_nesting_depth as usize;
  for (depth, ok) in [(limit / 2, true), (limit * 4, false)] {
    let source = format!("var x: {}T{};", "{ a: ".repeat(depth), " }".repeat(depth));
    let arena = Bump::new();
    match parse_with_options(&source, &arena, options(Language::TypeScript)) {
      Ok(_) => assert!(ok, "depth {depth}"),
      Err(error) => {
        assert!(!ok, "depth {depth}: {error}");
        assert!(matches!(error.kind, ParseErrorKind::NestingTooDeep { .. }));
      }
    }
  }
}
