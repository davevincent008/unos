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
  Language, ParseErrorKind, ParseOptions, SourceType, TokenKind, UnsupportedSyntax,
  parse_with_options, semantic, syntax,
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
  // 取决于类型信息：类型引用可能是 `string` 的别名，也可能是泛型或字面量类型。
  for (source, needle) in [
    ("interface I { [a: K]: T }", "a:"),
    ("interface I { [a: 'x' | K]: T }", "a:"),
    ("interface I { [a: string & K]: T }", "a:"),
  ] {
    assert_error(
      source,
      needle,
      ParseErrorKind::Unsupported(UnsupportedSyntax::IndexSignatureParameterType),
    );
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
  // 访问器签名前的修饰符与作修饰符的 `export`、`default` 尚未核对。
  for (source, needle, token) in [
    ("interface I { public get a(): T }", "get", TokenKind::Ident),
    ("interface I { export a: T }", "export", TokenKind::Export),
    (
      "interface I { default a: T }",
      "default",
      TokenKind::Default,
    ),
  ] {
    assert_error(
      source,
      needle,
      ParseErrorKind::Unsupported(UnsupportedSyntax::TypeMember(token)),
    );
  }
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
  // 其他表达式是否合法取决于 checker（TS2499）。
  for (source, needle) in [
    ("interface I extends f() {}", "("),
    ("interface I extends a?.b {}", "?."),
    ("interface I extends this {}", "this"),
    ("interface I extends A! {}", "!"),
    ("interface I extends void {}", "void"),
  ] {
    assert_error(
      source,
      needle,
      ParseErrorKind::Unsupported(UnsupportedSyntax::InterfaceHeritage),
    );
  }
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
