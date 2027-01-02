//! TypeScript 的 class 扩展：类型参数与 heritage、`abstract`/`declare` class、成员修饰符、索引签名、
//! 可选方法、重载签名、参数属性与参数装饰器。规则依据 TypeScript main（核对时为
//! `b7dbe4cb744bcc727f304952257b598c750c3970`）的 `tsc/internal/parser/parser.go`
//! （`parseClassDeclarationOrExpression`、`parseHeritageClauses`、`parseClassElement`、
//! `parseModifiersEx`、`parseParameterEx`）与 `tsc/internal/checker/grammarchecks.go`
//! （`checkGrammarModifiers`、`checkGrammarClassDeclarationHeritageClauses`、`checkGrammarMethod`、
//! `checkGrammarProperty`、`checkGrammarAccessor`）。

use super::types::describe;
use super::{Binding, binding};
use crate::ast::{Ast, ClassElementFlags, FunctionFlags, NodeData, NodeId, Span};
use crate::semantic::{self, AnalyzeOptions};
use crate::{
  Language, ParseErrorKind, ParseOptions, SourceType, TokenKind, parse_with_options, syntax,
};
use bumpalo::Bump;

fn options(language: Language) -> ParseOptions {
  ParseOptions::default().with_language(language)
}

/// 标志位，写作 `[a | b]`。
fn flags(flags: impl std::fmt::Debug) -> String {
  let text = format!("{flags:?}");
  text[text.find('[').unwrap()..].to_owned()
}

fn text<'a>(ast: &'a Ast<'_, '_>, id: NodeId) -> &'a str {
  ast.source_text(ast.span(id))
}

/// 参数：修饰符写在 `[]` 中，装饰器写源码，其余写源码。
fn parameter(ast: &Ast<'_, '_>, id: NodeId) -> String {
  match ast.data(id) {
    NodeData::ModifiedParameter {
      decorators,
      parameter,
      modifiers,
    } => {
      let decorators = decorators.map_or(String::new(), |id| format!("{} ", text(ast, id)));
      format!(
        "{decorators}{}{}",
        self::flags(modifiers),
        text(ast, parameter)
      )
    }
    _ => text(ast, id).to_owned(),
  }
}

/// 函数的 `(参数)`，没有函数体时以 `;` 结尾。
fn function(ast: &Ast<'_, '_>, id: NodeId) -> String {
  let (NodeData::FunctionExpression {
    parameters, flags, ..
  }
  | NodeData::FunctionDeclaration {
    parameters, flags, ..
  }) = ast.data(id)
  else {
    panic!("expected a function: {:?}", ast.data(id));
  };
  let parameters: Vec<_> = ast
    .children(parameters)
    .iter()
    .map(|&id| parameter(ast, id))
    .collect();
  let end = if flags.contains(FunctionFlags::NO_BODY) {
    ";"
  } else {
    ""
  };
  format!("({}){end}", parameters.join(", "))
}

/// class 的紧凑写法：`标志 <类型参数> extends … (extends 列表) { 成员 }`。
fn outline(ast: &Ast<'_, '_>, id: NodeId) -> String {
  let (NodeData::ClassDeclaration {
    super_class,
    body,
    flags,
    ..
  }
  | NodeData::ClassExpression {
    super_class,
    body,
    flags,
    ..
  }) = ast.data(id)
  else {
    panic!("expected a class: {:?}", ast.data(id));
  };
  let signature = ast.class_signature(id).unwrap();
  let mut out = self::flags(flags);
  if let Some(list) = signature.type_parameters {
    out += &format!(" {}", describe(ast, list));
  }
  match super_class.map(|id| ast.data(id)) {
    Some(NodeData::ExpressionWithTypeArguments {
      expression,
      type_arguments,
    }) => {
      out += &format!(" extends {}", text(ast, expression));
      for &ty in ast.children(type_arguments) {
        out += &format!(" {}", describe(ast, ty));
      }
    }
    Some(_) => out += &format!(" extends {}", text(ast, super_class.unwrap())),
    None => {}
  }
  if let Some(clause) = signature.implements {
    assert!(matches!(ast.data(clause), NodeData::HeritageClause { .. }));
    out += &format!(" {}", text(ast, clause));
  }
  for &element in ast.children(body) {
    out += " | ";
    out += &match ast.data(element) {
      NodeData::MethodDefinition {
        key,
        value,
        kind,
        flags,
        ..
      } => format!(
        "{} {} {}{}",
        kind.symbol(),
        self::flags(flags),
        text(ast, key),
        function(ast, value)
      ),
      NodeData::PropertyDefinition { key, flags, .. } => {
        format!("field {} {}", self::flags(flags), text(ast, key))
      }
      NodeData::IndexSignature {
        parameter,
        modifiers,
        ..
      } => format!("index {} {}", self::flags(modifiers), text(ast, parameter)),
      NodeData::StaticBlock { .. } => "static-block".to_owned(),
      other => panic!("unexpected member: {other:?}"),
    };
  }
  out
}

/// `source` 中最外层的最后一个 class 写成 `expected`，一遍检查与独立检查一致，语义分析不 panic；
/// JavaScript 报语法错误。
#[track_caller]
fn assert_class(source: &str, expected: &str) {
  let arena = Bump::new();
  let typescript = options(Language::TypeScript).with_source_type(SourceType::Module);
  let ast =
    parse_with_options(source, &arena, typescript).unwrap_or_else(|e| panic!("{source:?}: {e}"));
  let class = (0..ast.node_data().len())
    .map(|index| NodeId::new(u32::try_from(index).unwrap()))
    .rfind(|&id| ast.class_signature(id).is_some())
    .expect("the source has a class");
  assert_eq!(outline(&ast, class), expected, "{source:?}");
  let parsed = syntax::parse(source, &arena, typescript).unwrap();
  semantic::check(&parsed).unwrap_or_else(|e| panic!("{source:?}: {e}"));
  let _ = semantic::analyze(&parsed, AnalyzeOptions::default());
  let javascript = options(Language::JavaScript).with_source_type(SourceType::Module);
  let error = parse_with_options(source, &arena, javascript).unwrap_err();
  assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
}

#[track_caller]
fn assert_accepts(source: &str) {
  let arena = Bump::new();
  parse_with_options(source, &arena, options(Language::TypeScript))
    .unwrap_or_else(|e| panic!("{source:?}: {e}"));
}

/// `needle` 首次出现的位置上的错误。
#[track_caller]
fn assert_error(source: &str, needle: &str, kind: ParseErrorKind) {
  let arena = Bump::new();
  let error = parse_with_options(source, &arena, options(Language::TypeScript))
    .err()
    .unwrap_or_else(|| panic!("{source:?} should be rejected"));
  assert_eq!(
    (error.offset as usize, error.kind),
    (source.find(needle).unwrap(), kind),
    "{source:?}: {error}"
  );
}

/// 成员 `member` 在 class 中、`needle` 处报错。
#[track_caller]
fn assert_member_error(member: &str, needle: &str, kind: ParseErrorKind) {
  assert_error(&format!("class C {{ {member} }}"), needle, kind);
}

#[test]
fn heritage() {
  for (source, expected) in [
    ("class C<T> {}", "[type_parameters] (<> (tp T))"),
    (
      "class C<T> extends a.B<T, U> implements I<T>, N.J { x }",
      "[type_parameters | implements] (<> (tp T)) extends a.B (ref T) (ref U) implements I<T>, N.J | field [] x",
    ),
    ("class C implements I {}", "[implements] implements I"),
    // 名称之外的表达式是 checker.go `checkClassLikeDeclaration` 的普通诊断 TS2500。
    // conformance/classes/classDeclarations/classHeritageSpecification/classExtendingOptionalChain.ts
    ("class C implements A?.B {}", "[implements] implements A?.B"),
    (
      "class C implements f<T>(x), I {}",
      "[implements] implements f<T>(x), I",
    ),
    ("class C implements {} {}", "[implements] implements {}"),
    // parser.go `isImplementsClause`：表达式中 `implements` 之后是名称时开始子句。
    ("(class implements I {})", "[implements] implements I"),
    (
      "export default class implements I {}",
      "[implements] implements I",
    ),
    (
      "(class<T> extends B<<U>() => U> {})",
      "[type_parameters] (<> (tp T)) extends B (fn (<> (tp U)) (): (ref U))",
    ),
    ("class C extends B<T>\n{}", "[] extends B (ref T)"),
    ("class C extends f()<T> {}", "[] extends f() (ref T)"),
    // 表达式中的类型实参属于其中的调用（`tryParseTypeArgumentsInExpression`）；之后不能接续表达式的
    // 类型实参由 `parseExpressionWithTypeArguments` 读取。
    ("class C extends f<T>() {}", "[] extends f<T>()"),
    (
      "class C extends mixin<T>(B)<U> {}",
      "[] extends mixin<T>(B) (ref U)",
    ),
  ] {
    assert_class(source, expected);
  }
  // 非严格保留词：其后不是名称时 `implements` 是类名，报保留字错误。
  // grammarchecks.go `checkGrammarClassDeclarationHeritageClauses`：TS1172～TS1175（TS1173 是 `extends`
  // 在 `implements` 之后，TS1174 是多个基类，TS1175 是重复的 `implements`）。
  let kind = ParseErrorKind::InvalidClassHeritage;
  for (source, needle) in [
    ("class C extends A, B {}", ", B"),
    ("class C extends A<T>, B {}", ", B"),
    ("class C extends A extends B {}", "extends B"),
    ("class C implements A extends B {}", "extends B"),
    ("class C implements A implements B {}", "implements B"),
  ] {
    assert_error(source, needle, kind);
  }
  // `checkGrammarHeritageClause`：TS1097、TS1009。
  let kind = ParseErrorKind::InvalidHeritageList;
  assert_error("class C implements {}", "{", kind);
  assert_error("class C implements A, {}", ", {", kind);
  // parser.go `parsePropertyAccessExpressionRest`：实例化表达式之后的属性访问报 TS1477，位置是 `<`。
  assert_error(
    "class C extends A<T>.B {}",
    "<",
    ParseErrorKind::InstantiationExpressionPropertyAccess,
  );
  // `[` 能开始表达式，`A<T>` 之后不是可接续的类型实参，按 heritage 的类型实参读取后缺少 `{`。
  let arena = Bump::new();
  let error = parse_with_options(
    "class C extends A<T>[0] {}",
    &arena,
    options(Language::TypeScript),
  )
  .unwrap_err();
  assert!(error.kind.is_syntax_error(), "{error}");
  // checker.go `checkClassDeclaration` 的 TS1211。
  assert_error(
    "class implements I {}",
    "implements",
    ParseErrorKind::UnexpectedToken {
      expected: TokenKind::Ident,
      found: TokenKind::Ident,
    },
  );
}

#[test]
fn class_modifiers() {
  for (source, expected) in [
    ("abstract class C {}", "[abstract]"),
    ("declare class C {}", "[declare]"),
    (
      "declare abstract class C<T> {}",
      "[type_parameters | abstract | declare] (<> (tp T))",
    ),
    ("{ abstract class C {} }", "[abstract]"),
    ("export abstract class C {}", "[abstract]"),
    ("export declare class C {}", "[declare]"),
    ("export default abstract class C {}", "[abstract]"),
    ("export default abstract class {}", "[abstract]"),
    ("@d abstract class C {}", "[abstract]"),
    ("@d export abstract class C {}", "[abstract]"),
    ("export @d abstract class C {}", "[abstract]"),
    ("@d export default abstract class C {}", "[abstract]"),
    ("export default @d abstract class C {}", "[abstract]"),
    (
      "declare namespace N { class C { m(): void } }",
      "[] | method [] m();",
    ),
  ] {
    assert_class(source, expected);
  }
  // 换行之后 `abstract`、`declare` 是表达式（`scanStartOfDeclaration`）。
  for source in [
    "var abstract; abstract\nclass C {}",
    "var declare; declare\nclass C {}",
    "var abstract; abstract = 1;",
  ] {
    assert_accepts(source);
  }
  // `checkGrammarModifiers`：块中的 `declare`，以及 ambient 中的 `declare`。
  let kind = ParseErrorKind::ModifierNotAllowedHere;
  assert_error("{ declare class C {} }", "declare", kind);
  let source = "declare namespace N { declare class C {} }";
  let arena = Bump::new();
  let error = parse_with_options(source, &arena, options(Language::TypeScript)).unwrap_err();
  assert_eq!(
    (error.offset as usize, error.kind),
    (22, ParseErrorKind::DeclareInAmbientContext)
  );
}

#[test]
fn class_spans_start_at_the_first_decorator_or_modifier() {
  for (source, start) in [
    ("; abstract class C {}", "abstract"),
    ("; declare abstract class C {}", "declare"),
    ("; @d abstract class C {}", "@d"),
    ("; export abstract class C {}", "abstract"),
    ("; export default abstract class C {}", "abstract"),
    ("; export default @d abstract class C {}", "@d"),
  ] {
    let arena = Bump::new();
    let options = options(Language::TypeScript).with_source_type(SourceType::Module);
    let ast = parse_with_options(source, &arena, options).unwrap();
    let index = ast
      .node_data()
      .iter()
      .position(|data| matches!(data, NodeData::ClassDeclaration { .. }))
      .unwrap();
    let expected = Span::new(source.find(start).unwrap(), source.len());
    assert_eq!(ast.node_spans()[index], expected, "{source:?}");
  }
}

#[test]
fn member_modifiers() {
  for (member, expected) in [
    ("public x", "field [public] x"),
    (
      "protected static override readonly x: T = 1",
      "field [static | protected | readonly | override] x: T",
    ),
    ("private declare x", "field [private | declare] x"),
    (
      "public static accessor x",
      "field [static | accessor | public] x",
    ),
    ("readonly #x = 1", "field [readonly] #x"),
    ("private async *m() {}", "method [private] m()"),
    ("public get a() { return 1 }", "get [public] a()"),
    (
      "private constructor(a) {}",
      "constructor [private] constructor(a)",
    ),
    ("override [k]() {}", "method [computed | override] k()"),
    ("readonly [k] = 1", "field [computed | readonly] k"),
    ("readonly if", "field [readonly] if"),
    // `static` 之后可以换行，其他修饰符不行。
    ("static\nreadonly x", "field [static | readonly] x"),
    ("public\nstatic x", "field [] public | field [static] x"),
    // 后面不能开始成员名时是名称。
    (
      "readonly; public() {} private: T",
      "field [] readonly | method [] public() | field [] private: T",
    ),
    ("public readonly", "field [public] readonly"),
    ("static readonly static", "field [static | readonly] static"),
    ("public static static", "field [static | public] static"),
    ("declare; out x", "field [] declare"),
  ] {
    if member.ends_with("out x") {
      assert_member_error(member, "out", ParseErrorKind::InvalidModifier);
      continue;
    }
    assert_class(
      &format!("class C extends B<T> {{ {member} }}"),
      &format!("[] extends B (ref T) | {expected}"),
    );
  }
}

#[test]
fn abstract_members() {
  assert_class(
    "abstract class C { abstract x: T; protected abstract m(): void; abstract get a(): T; abstract set a(v); abstract readonly y; abstract override z; abstract accessor w }",
    "[abstract] | field [abstract] x: T | method [protected | abstract] m(); | get [abstract] a(); | set [abstract] a(v); | field [readonly | abstract] y | field [override | abstract] z | field [accessor | abstract] w",
  );
  // checker 的普通诊断 TS1245、TS1267，接受。
  assert_accepts("abstract class C { abstract m() {} abstract x = 1 }");
  let kind = ParseErrorKind::InvalidModifier;
  for (source, needle) in [
    // 不在 abstract class 中：方法 TS1244，字段 TS1253。
    ("class C { abstract m(); }", "abstract"),
    ("class C { abstract x; }", "abstract"),
    ("(class { abstract x })", "abstract"),
    ("abstract class C { private abstract m(); }", "abstract m"),
    ("abstract class C { static abstract m(); }", "abstract m"),
    ("abstract class C { async abstract m(); }", "abstract m"),
    ("abstract class C { abstract async m(); }", "async"),
    ("abstract class C { abstract static m(); }", "static"),
    ("abstract class C { abstract private m(); }", "private"),
    ("abstract class C { override abstract m(); }", "abstract m"),
    ("abstract class C { abstract #x }", "abstract #"),
    (
      "abstract class C { abstract constructor() }",
      "abstract con",
    ),
    ("abstract class C { abstract [k: string]: T }", "abstract ["),
  ] {
    assert_error(source, needle, kind);
  }
  // `checkGrammarAccessor` 的 TS1318。
  assert_error(
    "abstract class C { abstract get a() { return 1 } }",
    "a()",
    ParseErrorKind::AbstractAccessorImplementation,
  );
}

#[test]
fn invalid_member_modifiers() {
  let kind = ParseErrorKind::InvalidModifier;
  for (member, needle) in [
    // 重复与互斥：TS1028、TS1030、TS1243。
    ("public private x", "private"),
    ("readonly readonly x", "readonly x"),
    ("override override m() {}", "override m"),
    ("async async m() {}", "async m"),
    ("override declare x", "declare"),
    ("declare override x", "override"),
    // 顺序：TS1029。
    ("static public x", "public"),
    ("readonly private x", "private"),
    ("override public x", "public"),
    ("async private m() {}", "private"),
    ("readonly static x", "static"),
    ("async static m() {}", "static"),
    ("override static x", "static"),
    ("readonly override x", "override"),
    ("async override m() {}", "override"),
    // 种类：TS1024、TS1031、TS1042、TS1071、TS1248、TS1274。
    ("readonly m() {}", "readonly"),
    ("readonly get a() { return 1 }", "readonly"),
    ("readonly constructor() {}", "readonly"),
    ("declare m();", "declare"),
    ("async x", "async"),
    ("async get a() { return 1 }", "async"),
    ("public [k: string]: T", "public"),
    ("const x = 1", "const"),
    ("export x", "export"),
    ("in x", "in x"),
    // 私有名称：TS18010、TS18019。
    ("private #x", "private"),
    ("declare #x", "declare"),
  ] {
    assert_member_error(member, needle, kind);
  }
  // 涉及 `accessor` 时报它自己的种类；带 `?` 是 TS1276。
  for member in [
    "accessor public x",
    "readonly accessor x",
    "declare accessor x",
    "accessor accessor x",
    "accessor m() {}",
    "public accessor x?",
  ] {
    let needle = member.split(' ').next().unwrap();
    assert_member_error(member, needle, ParseErrorKind::InvalidAccessorModifier);
  }
  // constructor 的 TS1089。
  for modifier in ["static", "async", "override"] {
    assert_member_error(
      &format!("{modifier} constructor() {{}}"),
      "constructor",
      ParseErrorKind::InvalidConstructor,
    );
  }
  let kind = ParseErrorKind::ModifierNotAllowedHere;
  assert_member_error("public static { }", "public", kind);
}

#[test]
fn index_signatures() {
  assert_class(
    "class C { [k: string]: T; static [k: string]: T\n readonly [k: number]: U; static readonly [k: symbol]: U }",
    "[] | index [] k: string | index [static] k: string | index [readonly] k: number | index [readonly | static] k: symbol",
  );
  assert_member_error(
    "@d [k: string]: T",
    "@d",
    ParseErrorKind::DecoratorNotAllowed,
  );
}

#[test]
fn optional_methods_and_overloads() {
  assert_class(
    "class C { m?(); n?<T>(a) {} async o?() {} constructor(); constructor(a); constructor(a?) {} static p()\n p() {} q(): T }",
    "[] | method [optional] m(); | method [optional] n(a) | method [optional] o() | constructor [] constructor(); | constructor [] constructor(a); | constructor [] constructor(a?) | method [static] p(); | method [] p() | method [] q();",
  );
  // 是否有对应的实现是 checker 的普通诊断（TS2391、TS2394）。
  for source in [
    "function f(); function f() {}",
    "function f(a: A): B\nfunction f() {}",
    "function f()",
    "{ function f(); }",
    "export function f(); export function f() {}",
    "export default function f(); export default function f() {}",
    "async function f();",
    "class C { [a.b](); 'x'(); [1](); }",
  ] {
    let arena = Bump::new();
    let typescript = options(Language::TypeScript).with_source_type(SourceType::Module);
    parse_with_options(source, &arena, typescript).unwrap_or_else(|e| panic!("{source:?}: {e}"));
  }
  // 解析器：`constructor` 之后必须是参数列表；对象字面量的方法、函数表达式必须有函数体。
  assert_member_error(
    "constructor?() {}",
    "?",
    ParseErrorKind::UnexpectedToken {
      expected: TokenKind::LParen,
      found: TokenKind::Question,
    },
  );
  for source in ["x = { m() };", "x = function ();", "class C { get a(); }"] {
    let arena = Bump::new();
    let error = parse_with_options(source, &arena, options(Language::TypeScript)).unwrap_err();
    assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
  }
  // `checkGrammarForGenerator` 的 TS1222，`checkGrammarModifiers` 的 TS1249，`checkGrammarMethod`
  // 的 TS1168。
  assert_error(
    "function* f();",
    "function",
    ParseErrorKind::GeneratorOverload,
  );
  assert_member_error("*m();", "m", ParseErrorKind::GeneratorOverload);
  assert_member_error("@d m(); m() {}", "@d", ParseErrorKind::DecoratorNotAllowed);
  assert_member_error("[a()]();", "[", ParseErrorKind::DynamicClassFieldName);
}

#[test]
fn ambient_classes() {
  assert_class(
    "declare class C { constructor(a: A); m(): T; get a(): T; static readonly x = 1; static { } }",
    "[declare] | constructor [] constructor(a: A); | method [] m(); | get [] a(); | field [static | readonly] x | static-block",
  );
  for (member, needle, kind) in [
    (
      "m() {}",
      "{}",
      ParseErrorKind::ImplementationInAmbientContext,
    ),
    (
      "get a() { return 1 }",
      "{ return",
      ParseErrorKind::ImplementationInAmbientContext,
    ),
    ("async m();", "async", ParseErrorKind::AsyncInAmbientContext),
    ("*m();", "m()", ParseErrorKind::GeneratorInAmbientContext),
    ("x = 1", "1", ParseErrorKind::AmbientInitializer),
    ("readonly x: T = 1", "1", ParseErrorKind::AmbientInitializer),
    (
      "readonly x = f()",
      "f()",
      ParseErrorKind::AmbientConstInitializer,
    ),
    ("x!: T", "!", ParseErrorKind::InvalidDefiniteAssignment),
    (
      "static { f() }",
      "f()",
      ParseErrorKind::StatementInAmbientContext,
    ),
    ("[a()]: T", "[", ParseErrorKind::DynamicClassFieldName),
  ] {
    assert_error(&format!("declare class C {{ {member} }}"), needle, kind);
  }
  // `declare` 字段单独是 ambient 的。
  assert_accepts("class C { declare readonly x = 1; declare y: T }");
  assert_member_error("declare x = 1", "1", ParseErrorKind::AmbientInitializer);
  let kind = ParseErrorKind::InvalidDefiniteAssignment;
  assert_member_error("declare x!: T", "!", kind);
  assert_member_error("static x!: T", "!", kind);
}

#[test]
fn unique_symbol_fields() {
  // `checkGrammarTypeOperatorNode` 的 TS1331。
  assert_accepts("class C { static readonly x: unique symbol }");
  for member in [
    "x: unique symbol",
    "static x: unique symbol",
    "readonly x: unique symbol",
  ] {
    let arena = Bump::new();
    let source = format!("class C {{ {member} }}");
    let error = parse_with_options(&source, &arena, options(Language::TypeScript)).unwrap_err();
    assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
    assert_eq!(error.offset as usize, source.find("unique").unwrap());
  }
}

#[test]
fn parameter_properties_and_decorators() {
  assert_class(
    "class C { constructor(private a, public readonly b: B, protected c = 1, override d?: D, readonly?, @a @b() e?, @d private f?, @d ...g) {} m(@d a) {} set s(@d v) {} }",
    "[] | constructor [] constructor([private]a, [public | readonly]b: B, [protected]c = 1, [override]d?: D, readonly?, @a @b() []e?, @d [private]f?, @d []...g) | method [] m(@d []a) | set [] s(@d []v)",
  );
  // constructor 之外的参数属性是 checker.go `checkParameter` 的普通诊断 TS2369，接受。
  for source in [
    "function F(public A) {}",
    "function f(a, private b) {}",
    "function f(public readonly a) {}",
    "type F = (public a) => B;",
    "interface I { m(private a); }",
    "function f(readonly, override: T, async, abstract = 1) {}",
  ] {
    assert_accepts(source);
  }
  let kind = ParseErrorKind::InvalidModifier;
  for (parameters, needle) in [
    ("public private a", "private"),
    ("readonly public a", "public"),
    ("static a", "static"),
    ("async a", "async"),
    ("abstract a", "abstract"),
    ("public static a", "static"),
    ("public declare a", "declare"),
  ] {
    assert_member_error(&format!("constructor({parameters}) {{}}"), needle, kind);
  }
  // parser.go `parseParameterEx` 的 TS1433、`checkGrammarModifiers` 的 TS1187 与 TS1317。
  for parameters in [
    "public { a }",
    "private [a]",
    "readonly ...a",
    "public this",
    "@d this",
  ] {
    assert_member_error(
      &format!("constructor({parameters}) {{}}"),
      parameters,
      ParseErrorKind::InvalidParameterModifier,
    );
  }
  // `checkGrammarParameterList` 的规则不受修饰符影响。
  assert_member_error(
    "constructor(public a?, public b) {}",
    "public b",
    ParseErrorKind::RequiredElementAfterOptional,
  );
  // utilities.go `NodeCanBeDecorated`：只有 class 声明中有函数体的成员。
  for source in [
    "function f(@d a) {}",
    "x = function (@d a) {};",
    "x = { m(@d a) {} };",
    "x = class { m(@d a) {} };",
    "class C { m(@d a); m(a) {} }",
    "class C { m(a = function (@d b) {}) {} }",
    "class C { m() { return { n(@d a) {} }; } }",
    "declare class C { m(@d a); }",
    "interface I { m(@d a); }",
  ] {
    assert_error(source, "@d", ParseErrorKind::DecoratorNotAllowed);
  }
  // `checkGrammarFunctionLikeDeclaration` 的 TS1346 之外，`"use strict"` 的限制把它看作简单参数。
  let arena = Bump::new();
  let source = "class C { constructor(private a) { 'use strict'; } }";
  parse_with_options(source, &arena, options(Language::TypeScript)).unwrap();
}

/// 参数属性与参数装饰器中的名称都进入语义模型：参数是绑定，装饰器与类型实参之前的表达式是引用。
#[test]
fn semantics() {
  let source = "class C extends B<T> { constructor(@d private a: A) { a; } }";
  let arena = Bump::new();
  let tree = syntax::parse(source, &arena, options(Language::TypeScript)).unwrap();
  let model = semantic::analyze(&tree, AnalyzeOptions::default()).unwrap();
  let mut names: Vec<_> = model.names().iter().collect();
  names.sort_by_key(|name| tree.ast().span(name.node).start);
  let found: Vec<_> = names
    .iter()
    .map(|name| (tree.ast().identifier_name(name.node), name.is_declaration))
    .collect();
  assert_eq!(
    found,
    [
      ("C", true),
      ("B", false),
      ("d", false),
      ("a", true),
      ("a", false)
    ]
  );
  assert_eq!(
    binding(&model, names[4]),
    Binding::Declaration(names[3].node)
  );
}

/// 修饰符数量没有上限，超出记录上限时其中必有不合法的一项。
#[test]
fn many_modifiers() {
  let source = format!("class C {{ {}x }}", "public ".repeat(1_000));
  let arena = Bump::new();
  let error = parse_with_options(&source, &arena, options(Language::TypeScript)).unwrap_err();
  assert_eq!(
    (error.offset, error.kind),
    (17, ParseErrorKind::InvalidModifier)
  );
  let source = format!("class C {{ {}() {{}} }}", "static ".repeat(2));
  parse_with_options(&source, &arena, options(Language::TypeScript)).unwrap();
  assert_eq!(ClassElementFlags::NONE, ClassElementFlags::default());
}

/// 箭头函数 cover 括号中的参数修饰符：parser.go `nextIsParenthesizedArrowFunctionExpression` 把 `(` 后的
/// 修饰符加标识符判为箭头函数，之后的参数由 `parseParameterEx` 按参数列表解析。constructor 之外的参数属性
/// 是 checker.go `checkParameter` 的普通诊断 TS2369，接受。官方用例 `compiler/ArrowFunctionExpression1.ts`、
/// `compiler/readonlyInNonPropertyParameters.ts` 与
/// `conformance/types/objectTypeLiteral/callSignatures/callSignaturesWithAccessibilityModifiersOnParameters.ts`。
#[test]
fn modified_arrow_parameters() {
  for (source, expected) in [
    ("(public a) => 0;", "[public]a"),
    ("(readonly x) => 0;", "[readonly]x"),
    (
      "(private readonly a: T = b) => {};",
      "[private | readonly]a: T = b",
    ),
    ("(override a?) => 0;", "[override]a?"),
    ("(x, private y) => {};", "x, [private]y"),
    (
      "(public x, y: T, protected z) => 0;",
      "[public]x, y: T, [protected]z",
    ),
    ("(public x, { y }, ...z): T => 0;", "[public]x, { y }, ...z"),
    ("(public x,) => 0;", "[public]x"),
    (
      "async (public a, readonly b) => 0;",
      "[public]a, [readonly]b",
    ),
    ("async (a, public b): T => 0;", "a, [public]b"),
    // 默认值中的 cover 各自独立。
    (
      "({ a = 1 }, public b = ({ c = 1 }) => c) => 0;",
      "{ a = 1 }, [public]b = ({ c = 1 }) => c",
    ),
    // 修饰符后没有同一行的名称时，它就是参数名。
    ("(readonly) => 0;", "readonly"),
    // 可选参数之后的默认值与剩余参数不算必选（TS1016）。
    ("(public a?, b = 1) => 0;", "[public]a?, b = 1"),
    (
      "async (public a?, b = 1, ...c) => 0;",
      "[public]a?, b = 1, ...c",
    ),
    ("(readonly, override) => 0;", "readonly, override"),
    // 首项之后的 `as` 可以是带修饰符的参数名。
    ("(b, readonly as) => 0;", "b, [readonly]as"),
    ("(b, public as: T, c) => 0;", "b, [public]as: T, c"),
  ] {
    let arena = Bump::new();
    let ts = options(Language::TypeScript);
    let ast = parse_with_options(source, &arena, ts).unwrap_or_else(|e| panic!("{source:?}: {e}"));
    let NodeData::Program { statements } = ast.data(ast.root()) else {
      unreachable!()
    };
    let NodeData::ExpressionStatement { expression } = ast.data(ast.children(statements)[0]) else {
      panic!("{source:?}");
    };
    let NodeData::ArrowFunctionExpression { parameters, .. } = ast.data(expression) else {
      panic!("{source:?}");
    };
    let parameters: Vec<_> = ast
      .children(parameters)
      .iter()
      .map(|&id| parameter(&ast, id))
      .collect();
    assert_eq!(parameters.join(", "), expected, "{source:?}");
    let parsed = syntax::parse(source, &arena, ts).unwrap();
    semantic::analyze(&parsed, AnalyzeOptions { check: true })
      .unwrap_or_else(|e| panic!("{source:?}: {e}"));
  }
  // `(b, readonly as T)` 是断言；首项的 `readonly as` 也不开始参数（microsoft/TypeScript#44466）。
  for source in [
    "(b, readonly as T);",
    "(readonly as T);",
    // 首项带修饰符时一定是箭头函数，`?` 分支中的 `:` 是返回类型。
    "x ? (public a): T => a : b;",
    "x ? (a, public b) => a : c;",
  ] {
    assert_accepts(source);
  }
}

#[test]
fn invalid_modified_arrow_parameters() {
  let ts = options(Language::TypeScript);
  for (source, needle, kind) in [
    // grammarchecks.go `checkGrammarModifiers`：顺序（TS1029）与重复（TS1030）
    (
      "(readonly override a) => 0;",
      "override",
      ParseErrorKind::InvalidModifier,
    ),
    (
      "(b, readonly readonly a) => 0;",
      "readonly a",
      ParseErrorKind::InvalidModifier,
    ),
    // `checkGrammarParameterList`（TS1016）
    (
      "(public a?, b) => 0;",
      "b)",
      ParseErrorKind::RequiredElementAfterOptional,
    ),
    (
      "(a?, public b) => 0;",
      "public b",
      ParseErrorKind::RequiredElementAfterOptional,
    ),
    // async 箭头的参数在 await 上下文中解析，参数名不能是 `await`。
    (
      "async (readonly await) => 0;",
      "await",
      ParseErrorKind::ReservedWordAsIdentifier,
    ),
  ] {
    let arena = Bump::new();
    let error = parse_with_options(source, &arena, ts).unwrap_err();
    assert_eq!(
      (error.offset as usize, error.kind),
      (source.find(needle).unwrap(), kind),
      "{source:?}"
    );
  }
  for source in [
    // 带修饰符的项只能是箭头参数。
    "(public a);",
    "(b, readonly a);",
    "async (readonly a);",
    "x ? (public a) : b;",
    // 一元运算的操作数不能是箭头函数。
    "-(readonly a) => 0;",
    "(readonly as) => 0;",
    "(public\na) => 0;",
    "(public static a) => 0;",
    "(b, readonly {a}) => 0;",
    "(readonly ...a) => 0;",
    "(public eval) => 0;",
  ] {
    let arena = Bump::new();
    let error = parse_with_options(source, &arena, ts).unwrap_err();
    assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
  }
  // JavaScript 没有参数修饰符。
  for source in ["(readonly a) => 0;", "async (b, readonly a) => 0;"] {
    let arena = Bump::new();
    let error = parse_with_options(source, &arena, options(Language::JavaScript)).unwrap_err();
    assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
  }
}

/// parser.go `nextTokenCanFollowModifier`：`export`、`default` 是否为修饰符取决于之后的 token，与类型
/// 成员相同（`tests/type_members.rs` 的 `export_and_default_as_type_member_names`）。
#[test]
fn export_and_default_as_field_names() {
  for (member, expected) in [
    (
      "export\n default: T",
      "[] | field [] export | field [] default: T",
    ),
    (
      "export\n type: T",
      "[] | field [] export | field [] type: T",
    ),
    ("export\n as: T", "[] | field [] export | field [] as: T"),
    ("default\n a: T", "[] | field [] default | field [] a: T"),
  ] {
    assert_class(&format!("class C {{ {member} }}"), expected);
  }
  for (member, needle) in [
    ("export a: T", "export"),
    ("export\n type a: T", "export"),
    ("default class: T", "default"),
    ("default interface: T", "default"),
    ("default abstract class: T", "default"),
  ] {
    if member.contains("type a") {
      let arena = Bump::new();
      let source = format!("class C {{ {member} }}");
      let error = parse_with_options(&source, &arena, options(Language::TypeScript)).unwrap_err();
      assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
    } else {
      assert_member_error(member, needle, ParseErrorKind::InvalidModifier);
    }
  }
}

/// 含转义的修饰符。scanner.go `GetIdentifierToken` 按解码后的拼写识别关键字，`static`、`get`、`set` 等之后可以
/// 换行，parser.go `parseAnyContextualModifier`、`parseContextualModifier` 认定它是修饰符时由 `nextToken` 报
/// TS1260；之后不能开始成员名时是成员名。JavaScript 中总是成员名。预期与 TypeScript 7.1.2 的 `tsc` 输出逐条核对。
#[test]
fn escaped_modifiers() {
  let kind = ParseErrorKind::EscapedKeyword;
  for source in [
    "class C { st\\u0061tic\nx }",
    "class C { st\\u0061tic\n#x }",
    "class C { g\\u0065t\nx() { return 1 } }",
    "class C { s\\u0065t\n'x'(a) {} }",
    "class C { static g\\u0065t\nx() { return 1 } }",
    "class C { exp\\u006frt\nx }",
    "class C { def\\u0061ult\nclass }",
    "interface I { g\\u0065t\nx(): T }",
    "interface I { s\\u0065t\nx(a) }",
    "interface I { st\\u0061tic\nx }",
    "interface I { c\\u006fnst\nenum }",
    "type X = { g\\u0065t\nx(): T }",
  ] {
    let offset = source.find('\\').unwrap();
    let start = source[..offset].rfind(' ').unwrap() + 1;
    let arena = Bump::new();
    let error = parse_with_options(source, &arena, options(Language::TypeScript)).unwrap_err();
    assert_eq!(
      (error.offset as usize, error.kind),
      (start, kind),
      "{source:?}"
    );
    if source.starts_with("class") && !source.contains("'x'(") {
      let arena = Bump::new();
      let result = parse_with_options(source, &arena, options(Language::JavaScript));
      assert!(result.is_ok(), "{source:?}: {:?}", result.err());
    }
  }
  for source in [
    "class C { st\\u0061tic }",
    "class C { st\\u0061tic() {} }",
    "class C { st\\u0061tic = 1 }",
    "class C { static st\\u0061tic\nx }",
    "class C { g\\u0065t;x }",
    "class C { g\\u0065t() {} }",
    "class C { def\\u0061ult\nx }",
    "class C { publ\\u0069c\nx }",
    "class C { as\\u0079nc\nx() {} }",
    "interface I { g\\u0065t }",
    "interface I { g\\u0065t(): any }",
    "interface I { publ\\u0069c\nx }",
  ] {
    let arena = Bump::new();
    let result = parse_with_options(source, &arena, options(Language::TypeScript));
    assert!(result.is_ok(), "{source:?}: {:?}", result.err());
  }
}

/// `declare` 字段上的装饰器（utilities.go `NodeCanBeDecorated`，TS1206）：class 表达式的字段不论编译选项都不合法。
/// class 声明的字段在 `experimentalDecorators` 下合法，没有对应的选项，接受；`abstract` 字段相同。
#[test]
fn decorators_on_ambient_fields() {
  for source in [
    "(class { @d declare b: any });",
    "(class { @d declare [b]: any });",
    "let x = class { @d static declare b: any };",
  ] {
    assert_error(source, "@d", ParseErrorKind::DecoratorNotAllowed);
  }
  for source in [
    "class A { @d declare b: any }",
    "abstract class A { @d abstract b: any }",
    "(class { @d b: any });",
    "(class { declare b: any });",
  ] {
    let arena = Bump::new();
    let result = parse_with_options(source, &arena, options(Language::TypeScript));
    assert!(result.is_ok(), "{source:?}: {:?}", result.err());
  }
}

/// ambient 上下文中的表达式里，函数不能有函数体（grammarchecks.go `checkGrammarStatementInAmbientContext`，
/// TS1183），箭头函数不能是 async（`checkGrammarModifiers`，TS1040）。没有函数体的函数，参数默认值不检查
/// （checker.go `checkParameter` 只报普通诊断 TS2371），但绑定模式中的默认值照常检查。预期与 TypeScript 7.1.2 的
/// `tsc` 输出逐条核对。
#[test]
fn function_bodies_in_ambient_expressions() {
  let body = ParseErrorKind::ImplementationInAmbientContext;
  let is_async = ParseErrorKind::AsyncInAmbientContext;
  for (source, needle, kind) in [
    ("declare class A extends f(() => {}) {}", "{}", &body),
    ("declare class A extends f(a => { b }) {}", "{ b", &body),
    (
      "declare class A extends f(<T>(a) => { b }) {}",
      "{ b",
      &body,
    ),
    ("declare class A extends f(function () {}) {}", "{}", &body),
    ("declare class A extends f({ m() {} }) {}", "{}", &body),
    (
      "declare class A extends f({ get m() { return 1 } }) {}",
      "{ return",
      &body,
    ),
    (
      "declare class A extends f(class { m() {} }) {}",
      "{}",
      &body,
    ),
    (
      "declare class A extends f((a = () => {}) => 1) {}",
      "{}",
      &body,
    ),
    (
      "declare class A extends f(<T>(a = () => {}) => 1) {}",
      "{}",
      &body,
    ),
    (
      "declare class A extends f(async () => 1) {}",
      "async",
      &is_async,
    ),
    (
      "declare class A extends f(async x => 1) {}",
      "async",
      &is_async,
    ),
    (
      "declare class A extends f(async <T>(a) => 1) {}",
      "async",
      &is_async,
    ),
    ("declare class A { @f(() => {}) b: any }", "{}", &body),
    (
      "declare class A { @f(async () => 1) b: any }",
      "async",
      &is_async,
    ),
    (
      "class A { declare readonly b = f(() => {}).c }",
      "{}",
      &body,
    ),
    (
      "class A { declare readonly b = f(async () => 1).c }",
      "async",
      &is_async,
    ),
    ("declare const x = f(() => {}).c;", "{}", &body),
    ("declare enum E { a = f(() => {}) }", "{}", &body),
    ("declare function f({ a = () => {} });", "{}", &body),
    (
      "declare class A { m([a = async () => 1]) }",
      "async",
      &is_async,
    ),
  ] {
    assert_error(source, needle, *kind);
  }
  for source in [
    "declare class A extends f(() => 1) {}",
    "declare class A extends f(async(1)) {}",
    "class A extends f(() => {}) { declare b: any }",
    "@f(() => {}) @g(async () => 1) declare class A {}",
    "declare function f(a = () => {});",
    "declare function f(a = async () => 1, b = class { m() {} }): any;",
    "declare function f(a = function () { () => {} });",
    "declare class A { m(a = { m() {} }) }",
    "declare let a: { m(a = () => {}): any };",
  ] {
    let arena = Bump::new();
    let result = parse_with_options(source, &arena, options(Language::TypeScript));
    assert!(result.is_ok(), "{source:?}: {:?}", result.err());
  }
  // 声明文件全部在 ambient 上下文中。
  let declarations = options(Language::TypeScriptDeclaration);
  for source in [
    "export class A extends f(() => {}) {}",
    "@f(() => {}) export class A {}",
  ] {
    let arena = Bump::new();
    let error = parse_with_options(source, &arena, declarations).unwrap_err();
    assert_eq!(
      (error.offset as usize, error.kind),
      (source.find("{}").unwrap(), body),
      "{source:?}"
    );
  }
}
