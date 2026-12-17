//! 装饰器与 `accessor` 字段（提案 decorators）。
//!
//! JavaScript 按并入 ECMA-262 的草案 <https://github.com/tc39/ecma262/pull/2417>（核对 2026-12-17 的
//! 内容）：DecoratorList、ClassDeclaration、ClassElement、FieldDefinition、ExportDeclaration 的产生式与
//! 早期错误。TypeScript 按 tsc main（`b7dbe4cb744bcc727f304952257b598c750c3970`）的
//! `tsc/internal/parser/parser.go` `parseModifiersEx`、`parseDecorator`，以及
//! `tsc/internal/checker/grammarchecks.go` `checkGrammarModifiers`、`checkGrammarDecorator`、
//! `checkGrammarProperty`。

use super::expressions::shape;
use super::literals::at;
use crate::ast::{Ast, ClassElementFlags, NodeData, NodeId, Span};
use crate::semantic::{self, AnalyzeOptions, ScopeKind};
use crate::{
  Language, ParseErrorKind, ParseOptions, Proposals, SourceType, TokenKind, UnsupportedSyntax,
  parse_with_options, syntax,
};
use bumpalo::Bump;

const BOTH: [Language; 2] = [Language::JavaScript, Language::TypeScript];

/// JavaScript 只开启 decorators；TypeScript 不看开关。
fn options(language: Language, source_type: SourceType) -> ParseOptions {
  let options = ParseOptions::default()
    .with_language(language)
    .with_source_type(source_type);
  match language {
    Language::JavaScript => options.with_proposals(Proposals::DECORATORS),
    Language::TypeScript => options,
  }
}

fn module(language: Language) -> ParseOptions {
  options(language, SourceType::Module)
}

/// 全部节点，按生成顺序。
fn node_ids(ast: &Ast<'_, '_>) -> impl DoubleEndedIterator<Item = NodeId> {
  let count = u32::try_from(ast.node_data().len()).unwrap();
  (0..count).map(NodeId::new)
}

/// `source` 中最外层的最后一个 class（节点按后序生成，最后完成的在最外层）的形状。
#[track_caller]
fn assert_class(source: &str, options: ParseOptions, expected: &str) {
  let arena = Bump::new();
  let ast = match parse_with_options(source, &arena, options) {
    Ok(ast) => ast,
    Err(error) => panic!("{options:?} {source:?}: {error}"),
  };
  let class = node_ids(&ast)
    .rfind(|&id| {
      matches!(
        ast.data(id),
        NodeData::ClassDeclaration { .. } | NodeData::ClassExpression { .. }
      )
    })
    .expect("the source has a class");
  assert_eq!(shape(&ast, class), expected, "{options:?} {source:?}");
}

/// `marker` 是出错位置开始的源码。
#[track_caller]
fn assert_error(source: &str, options: ParseOptions, marker: &str, kind: ParseErrorKind) {
  let arena = Bump::new();
  let error = parse_with_options(source, &arena, options)
    .err()
    .unwrap_or_else(|| panic!("{options:?} {source:?} should be rejected"));
  assert_eq!(
    (error.offset as usize, error.kind),
    (at(source, marker), kind),
    "{options:?} {source:?}"
  );
}

#[track_caller]
fn assert_syntax_error(source: &str, options: ParseOptions) {
  let arena = Bump::new();
  let error = parse_with_options(source, &arena, options)
    .err()
    .unwrap_or_else(|| panic!("{options:?} {source:?} should be rejected"));
  assert!(
    error.kind.is_syntax_error(),
    "{options:?} {source:?}: {error}"
  );
}

/// Decorator 的三种产生式，装饰 class 声明与 class 表达式。
#[test]
fn class_decorators() {
  for language in BOTH {
    for (source, expected) in [
      ("@d class C {}", "(class @d C)"),
      ("@a @b\n@c\nclass C {}", "(class @a @b @c C)"),
      ("@ d class C {}", "(class @d C)"),
      ("@a.b.if class C {}", "(class @(. (. a b) if) C)"),
      ("@a() class C {}", "(class @(call a) C)"),
      ("@a.b(1, 2) class C {}", "(class @(call (. a b) 1 2) C)"),
      ("(@d class {});", "(class @d)"),
      ("x = @d class C extends D {};", "(class @d C (extends D))"),
      ("f(@a @b() class {});", "(class @a @(call b))"),
      ("{ @d class C {} }", "(class @d C)"),
      ("function f() { @d class C {} }", "(class @d C)"),
      ("new @d class {};", "(class @d)"),
    ] {
      assert_class(source, options(language, SourceType::Script), expected);
    }
  }
}

/// DecoratorParenthesizedExpression 中可以是任意 Expression[+In]。
#[test]
fn parenthesized_decorators() {
  for language in BOTH {
    for source in [
      "@(a[b]) class C {}",
      "@(a, b) class C {}",
      "@(a().b`c`) class C {}",
      "@(x => x) class C {}",
      "for (var i = @(a in b) class {}; ;) ;",
      "class C { @(this) m() {} }",
    ] {
      let arena = Bump::new();
      if let Err(error) = parse_with_options(source, &arena, options(language, SourceType::Script))
      {
        panic!("{language:?} {source:?}: {error}");
      }
    }
  }
}

/// ClassElement 的装饰器在 `static` 与所有修饰符之前；`[` 开始计算属性名，不延续装饰器。
#[test]
fn element_decorators() {
  for language in BOTH {
    for (source, expected) in [
      (
        "class C { @d m() {} }",
        "(class C (@d method m (function () {0})))",
      ),
      (
        "class C { @a @b() static async m() {} }",
        "(class C (@a @(call b) static method m (async function () {0})))",
      ),
      (
        "class C { @d get x() {} @d set x(v) {} }",
        "(class C (@d get x (function () {0})) (@d set x (function (v) {0})))",
      ),
      (
        "class C { @d x; @d static y = 1; @d #z }",
        "(class C (@d field x) (@d static field y 1) (@d field #z))",
      ),
      ("class C { @d [x] = 1 }", "(class C (@d field [x] 1))"),
      (
        "class C { @d\n'x'; @d 1 }",
        "(class C (@d field \"x\") (@d field 1))",
      ),
      ("class C { @d static }", "(class C (@d field static))"),
      (
        "class C { static\n@d x }",
        "(class C (field static) (@d field x))",
      ),
      (
        "class C { #p; @C.#p x }",
        "(class C (field #p) (@(. C #p) field x))",
      ),
      ("(class { @d x });", "(class (@d field x))"),
    ] {
      assert_class(source, options(language, SourceType::Script), expected);
    }
  }
}

/// `accessor [no LineTerminator here] ClassElementName Initializer?`：其后没有同一行的名称时
/// `accessor` 是成员名。
#[test]
fn accessor_fields() {
  for language in BOTH {
    for (source, expected) in [
      ("class C { accessor x }", "(class C (accessor x))"),
      (
        "class C { accessor x = 1; static accessor [y] = 2 }",
        "(class C (accessor x 1) (static accessor [y] 2))",
      ),
      (
        "class C { @d accessor #x; @d static accessor 'y' }",
        "(class C (@d accessor #x) (@d static accessor \"y\"))",
      ),
      (
        "class C { accessor static; accessor get; accessor async; accessor accessor }",
        "(class C (accessor static) (accessor get) (accessor async) (accessor accessor))",
      ),
      (
        "class C { accessor\nx }",
        "(class C (field accessor) (field x))",
      ),
      (
        "class C { static accessor\nx }",
        "(class C (static field accessor) (field x))",
      ),
      (
        "class C { accessor; accessor = 1 }",
        "(class C (field accessor) (field accessor 1))",
      ),
      (
        "class C { accessor() {} }",
        "(class C (method accessor (function () {0})))",
      ),
      (
        "class C { get accessor() {} }",
        "(class C (get accessor (function () {0})))",
      ),
    ] {
      assert_class(source, options(language, SourceType::Script), expected);
    }
  }
}

/// ExportDeclaration：装饰器在 `export` 之前或之后，生成相同的结构。
#[test]
fn exported_classes() {
  for language in BOTH {
    for (source, expected) in [
      ("@d export class C {}", "(class @d C)"),
      ("export @d class C {}", "(class @d C)"),
      ("@d export default class {}", "(class @d)"),
      ("export default @d class C {}", "(class @d C)"),
      ("export default (@d class {});", "(class @d)"),
    ] {
      assert_class(source, module(language), expected);
    }
  }
}

/// 被装饰的节点从首个装饰器开始；装饰器在 `export` 之前时导出声明也是。
#[test]
fn spans_start_at_the_first_decorator() {
  let source = "@a @b() export class C { @d static accessor x; }";
  let arena = Bump::new();
  let ast = parse_with_options(source, &arena, module(Language::JavaScript)).unwrap();
  let end = source.len();
  let field = at(source, "@d");
  let mut seen = 0;
  for id in node_ids(&ast) {
    let expected = match ast.data(id) {
      NodeData::ExportNamedDeclaration { .. } | NodeData::ClassDeclaration { .. } => {
        Span::new(0, end)
      }
      NodeData::PropertyDefinition { flags, .. } => {
        assert_eq!(
          flags,
          ClassElementFlags::STATIC.with(ClassElementFlags::ACCESSOR)
        );
        Span::new(field, end - 2)
      }
      NodeData::DecoratorList { .. } if ast.span(id).start == 0 => {
        Span::new(0, at(source, " export"))
      }
      NodeData::DecoratorList { .. } => Span::new(field, field + 2),
      _ => continue,
    };
    assert_eq!(ast.span(id), expected, "{:?}", ast.data(id));
    seen += 1;
  }
  assert_eq!(seen, 5);
}

/// 不符合 Decorator 产生式的表达式。
#[test]
fn invalid_decorator_expressions() {
  for language in BOTH {
    for (source, marker) in [
      ("@a().b class C {}", ".b"),
      ("@a()() class C {}", "() class"),
      ("@a?.b class C {}", "?.b"),
      ("@a?.() class C {}", "?.("),
      ("@a`x` class C {}", "`x`"),
      ("@(a).b class C {}", ".b"),
      ("@(a)() class C {}", "() class"),
      ("@'a' class C {}", "'a'"),
      ("@[a] class C {}", "[a]"),
      ("@ @a class C {}", "@a"),
      ("class C { @a().b x }", ".b"),
    ] {
      assert_error(
        source,
        options(language, SourceType::Script),
        marker,
        ParseErrorKind::InvalidDecoratorExpression,
      );
    }
    for source in [
      "@a[b] class C {}",
      "@this class C {}",
      "@new a class C {}",
      "@() class C {}",
      "@",
      "@a",
      "class C { @d }",
      "class C { @d; }",
    ] {
      assert_syntax_error(source, options(language, SourceType::Script));
    }
  }
}

/// 装饰器不能出现的位置：非 class 声明、constructor（草案的 Method Decorators）、static 块与
/// 对象属性。
#[test]
fn misplaced_decorators() {
  for language in BOTH {
    for (source, marker) in [
      ("@d function f() {}", "@d"),
      ("@d var x;", "@d"),
      ("@d x;", "@d"),
      ("(@d function () {});", "@d"),
      ("@d export function f() {}", "@d"),
      ("@d export {};", "@d"),
      ("@d export * from 'm';", "@d"),
      ("@d export default 1;", "@d"),
      ("@d export default function () {}", "@d"),
      ("export @d var x;", "@d"),
      ("export @d default class {}", "@d"),
      ("export default @d function () {}", "@d"),
      ("class C { @d constructor() {} }", "@d"),
      ("class C { @d 'constructor'() {} }", "@d"),
      ("class C { @d static {} }", "@d"),
    ] {
      assert_error(
        source,
        module(language),
        marker,
        ParseErrorKind::DecoratorNotAllowed,
      );
    }
    for (source, marker) in [
      ("@a export @b class C {}", "@b"),
      ("@a export default @b class C {}", "@b"),
    ] {
      assert_error(
        source,
        module(language),
        marker,
        ParseErrorKind::DecoratorsAroundExport,
      );
    }
    for source in [
      "class C { static @d x }",
      "class C { x @d y }",
      "({ @d x: 1 });",
      "({ @d m() {} });",
      "(@d x) => x;",
    ] {
      assert_syntax_error(source, module(language));
    }
    let kind = ParseErrorKind::DeclarationInStatementPosition;
    assert_error("if (a) @d class C {}", module(language), "@d", kind);
    let kind = ParseErrorKind::ModuleDeclarationNotAtTopLevel;
    assert_error("{ @d export class C {} }", module(language), "export", kind);
  }
  // static 与计算属性名的 `constructor` 不是 constructor。
  for source in [
    "class C { @d static constructor() {} }",
    "class C { @d ['constructor']() {} }",
  ] {
    let arena = Bump::new();
    parse_with_options(source, &arena, module(Language::JavaScript)).unwrap();
  }
  // JavaScript 的参数没有装饰器。
  assert_syntax_error("class C { m(@d x) {} }", module(Language::JavaScript));
  let script = options(Language::JavaScript, SourceType::Script);
  let kind = ParseErrorKind::ModuleDeclarationOutsideModule;
  assert_error("@d export class C {}", script, "export", kind);
}

/// `accessor` 只用于字段，字段名的限制与其他字段相同（ES2026 §15.7.1）。
#[test]
fn invalid_accessor_fields() {
  for language in BOTH {
    let options = options(language, SourceType::Script);
    for source in [
      "class C { accessor m() {} }",
      "class C { accessor get() {} }",
      "class C { static accessor m() {} }",
      "class C { @d accessor m() {} }",
    ] {
      let marker = &source[at(source, "C { ") + 4..];
      assert_error(
        source,
        options,
        marker,
        ParseErrorKind::InvalidAccessorModifier,
      );
    }
    for source in [
      "class C { accessor get x() {} }",
      "class C { accessor async m() {} }",
      "class C { accessor *m() {} }",
      "class C { accessor static x }",
      "class C { accessor accessor x }",
      "class C { accessor x y }",
      "class C { accessor {} }",
    ] {
      assert_syntax_error(source, options);
    }
    let kind = ParseErrorKind::ClassFieldNamedConstructor;
    let source = "class C { accessor 'constructor' }";
    assert_error(source, options, "'constructor'", kind);
  }
  let javascript = options(Language::JavaScript, SourceType::Script);
  for (source, marker, kind) in [
    (
      "class C { static accessor prototype }",
      "prototype",
      ParseErrorKind::StaticPrototype,
    ),
    (
      "class C { accessor #x; get #x() {} }",
      "#x() ",
      ParseErrorKind::DuplicatePrivateName,
    ),
    (
      "class C { accessor x = arguments }",
      "arguments",
      ParseErrorKind::ArgumentsInClassInitializer,
    ),
  ] {
    assert_error(source, javascript, marker, kind);
  }
}

/// TypeScript 的 `static`、`get`、`set` 与名称之间可以换行，仍是 `accessor` 之后的修饰符；
/// JavaScript 中在换行处插入分号。
#[test]
fn typescript_accessor_grammar() {
  let typescript = options(Language::TypeScript, SourceType::Script);
  let javascript = options(Language::JavaScript, SourceType::Script);
  for (source, expected) in [
    (
      "class C { accessor static\nx }",
      "(class C (accessor static) (field x))",
    ),
    (
      "class C { accessor get\nx() {} }",
      "(class C (accessor get) (method x (function () {0})))",
    ),
  ] {
    assert_class(source, javascript, expected);
    let kind = ParseErrorKind::InvalidAccessorModifier;
    assert_error(source, typescript, "accessor", kind);
  }
  for source in [
    "class C { accessor x?: number }",
    "class C { accessor [key: string]: number }",
    "class C { accessor m<T>() {} }",
  ] {
    let kind = ParseErrorKind::InvalidAccessorModifier;
    assert_error(source, typescript, "accessor", kind);
  }
  let source = "class C { @d [key: string]: number }";
  let kind = ParseErrorKind::DecoratorNotAllowed;
  assert_error(source, typescript, "@d", kind);
}

/// TypeScript 的非空断言可以出现在装饰器中；类型实参、参数装饰器、`abstract class` 等待支持。
#[test]
fn typescript_forms() {
  let typescript = module(Language::TypeScript);
  for source in ["@a! class C {}", "@a!.b!() class C {}", "@a()! class C {}"] {
    let arena = Bump::new();
    parse_with_options(source, &arena, typescript).unwrap();
    assert_syntax_error(source, module(Language::JavaScript));
  }
  for (source, marker, pending) in [
    (
      "@a<T>() class C {}",
      "<T>",
      UnsupportedSyntax::TypeArguments,
    ),
    (
      "class C { constructor(@d x) {} }",
      "@d",
      UnsupportedSyntax::Parameter(TokenKind::At),
    ),
    (
      "@d abstract class C {}",
      "abstract",
      UnsupportedSyntax::TopLevelStatement,
    ),
    (
      "@d export abstract class C {}",
      "abstract",
      UnsupportedSyntax::TypeScriptModuleSyntax,
    ),
    (
      "export @d abstract class C {}",
      "abstract",
      UnsupportedSyntax::TypeScriptModuleSyntax,
    ),
    (
      "class C { @d readonly x }",
      "readonly",
      UnsupportedSyntax::ClassMember(TokenKind::Ident),
    ),
  ] {
    let kind = ParseErrorKind::Unsupported(pending);
    assert_error(source, typescript, marker, kind);
  }
}

/// class 的装饰器按外层的严格性与 `[Yield, Await]` 解析（Test262
/// `class-valid-memberexpr-identifierreference-yield.js`）；成员的装饰器在严格的类体中。
#[test]
fn decorators_use_the_enclosing_context() {
  let script = options(Language::JavaScript, SourceType::Script);
  assert_class("@yield class C {}", script, "(class @yield C)");
  assert_class("@await class C {}", script, "(class @await C)");
  assert_class(
    "async function f() { @(await a) class C {} }",
    script,
    "(class @(group (await a)) C)",
  );
  for source in [
    "class C { @yield x }",
    "function* g() { @yield class C {} }",
    "async function f() { @await class C {} }",
    "'use strict'; @yield class C {}",
  ] {
    assert_syntax_error(source, script);
  }
  assert_syntax_error("@await class C {}", module(Language::JavaScript));
}

/// 私有名称：成员的装饰器可以引用本类声明的名称，class 的装饰器只能引用外层 class 的。
#[test]
fn private_names_in_decorators() {
  let script = options(Language::JavaScript, SourceType::Script);
  for source in [
    "class C { @C.#p m() {} static #p; }",
    "class C { static #p; static { @C.#p class D {} } }",
  ] {
    let arena = Bump::new();
    if let Err(error) = parse_with_options(source, &arena, script) {
      panic!("{source:?}: {error}");
    }
  }
  let source = "@C.#p class C { static #p }";
  let kind = ParseErrorKind::PrivateNameOutsideClass;
  assert_error(source, script, "#p class", kind);
  let source = "class A { x = @B.#p class B { static #p } }";
  let kind = ParseErrorKind::UndeclaredPrivateName;
  assert_error(source, script, "#p class", kind);
}

/// class 的装饰器在外层作用域中求值，看不到 class 表达式自己的名称；成员的装饰器在类作用域中。
#[test]
fn decorator_scopes() {
  let source = "var C; x = @C class C { @C m() {} };";
  let arena = Bump::new();
  let options = options(Language::JavaScript, SourceType::Script);
  let tree = syntax::parse(source, &arena, options).unwrap();
  let model = semantic::analyze(&tree, AnalyzeOptions { check: true }).unwrap();
  let ast = tree.ast();
  let named = |id: NodeId| ast.source_text(ast.span(id)) == "C";
  let names: Vec<_> = model
    .names()
    .iter()
    .filter(|name| named(name.node))
    .collect();
  let find = |offset: usize| {
    names
      .iter()
      .find(|name| ast.span(name.node).start as usize == offset)
      .unwrap_or_else(|| panic!("no name at {offset}"))
  };
  let outer = find(at(source, "C;"));
  let class_decorator = find(at(source, "C class"));
  let inner = find(at(source, "C {"));
  let element_decorator = find(at(source, "C m"));
  assert_eq!(class_decorator.resolution, outer.resolution);
  assert_eq!(class_decorator.scope, outer.scope);
  assert_eq!(element_decorator.resolution, inner.resolution);
  assert_ne!(inner.resolution, outer.resolution);
  assert_eq!(
    model.scope(element_decorator.scope).unwrap().kind,
    ScopeKind::Class
  );
}

/// 类名仍是词法声明；重复的默认导出在装饰器处报告，名称仍能取回。
#[test]
fn decorated_declarations_keep_early_errors() {
  let javascript = module(Language::JavaScript);
  let source = "let C; @d class C {}";
  assert_error(source, javascript, "C {", ParseErrorKind::Redeclaration);
  let source = "export default 1; @d export default class {}";
  let arena = Bump::new();
  let error = parse_with_options(source, &arena, javascript).unwrap_err();
  assert_eq!(error.kind, ParseErrorKind::DuplicateExport);
  assert_eq!(error.offset as usize, at(source, "@d"));
  assert_eq!(error.name(source).as_deref(), Some("default"));
}

/// 装饰器中嵌套的 class 计入嵌套深度，不会耗尽线程栈。
#[test]
fn nested_decorators_are_limited() {
  let source = "@(".repeat(100_000);
  for language in BOTH {
    let arena = Bump::new();
    let error = parse_with_options(&source, &arena, module(language)).unwrap_err();
    assert!(
      matches!(error.kind, ParseErrorKind::NestingTooDeep { .. }),
      "{error}"
    );
  }
}

/// 关闭提案的 JavaScript 按 ES2026 判定：`@` 不是 §12.8 的 Punctuator，不能开始任何 token；
/// `accessor x` 是两个字段名之间缺少 `;`（§15.7、§12.10）。
#[test]
fn disabled_proposal_rejects_decorators() {
  let others = Proposals::ALL.difference(Proposals::DECORATORS);
  for proposals in [Proposals::NONE, others] {
    let options = module(Language::JavaScript).with_proposals(proposals);
    for source in ["@d class C {}", "class C { @d m() {} }", "(@d class {});"] {
      let kind = ParseErrorKind::InvalidCharacter { character: '@' };
      assert_error(source, options, "@", kind);
    }
    for source in [
      "class C { accessor x; }",
      "class C { static accessor x = 1; }",
    ] {
      assert_syntax_error(source, options);
    }
    assert_class(
      "class C { accessor\nx; accessor = 1 }",
      options,
      "(class C (field accessor) (field x) (field accessor 1))",
    );
  }
}
