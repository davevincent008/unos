//! TypeScript 的复合类型：函数与构造类型、条件类型与 `infer`、类型运算符、索引访问、映射类型、
//! `typeof`、`import()`、模板字面量类型与类型谓词。规则依据 TypeScript main（核对时为 `b7dbe4cb`）的
//! `tsc/internal/parser/parser.go` 与 `tsc/internal/checker` 的语法检查。

use super::types::{PREFIX, assert_type, assert_type_error, describe, parse_type};
use crate::ast::NodeData;
use crate::{Language, ParseErrorKind, ParseOptions, TokenKind, UnsupportedSyntax};
use bumpalo::Bump;

fn unexpected(expected: TokenKind, found: TokenKind) -> ParseErrorKind {
  ParseErrorKind::UnexpectedToken { expected, found }
}

/// 完整的 TypeScript 源码，`needle` 处报 `kind`；`needle` 取最后一次出现。
#[track_caller]
fn assert_error(source: &str, needle: &str, kind: ParseErrorKind) {
  let error = parse_type(source, &Bump::new()).unwrap_err();
  assert_eq!(
    (error.offset as usize, error.kind),
    (source.rfind(needle).unwrap(), kind),
    "{source:?}"
  );
}

#[track_caller]
fn assert_ok(source: &str) {
  if let Err(error) = parse_type(source, &Bump::new()) {
    panic!("{source:?}: {error}");
  }
}

#[test]
fn function_and_constructor_types() {
  // `parseFunctionOrConstructorType`。
  for (source, expected) in [
    ("() => A", "(fn (): (ref A))"),
    ("(...a: A) => B", "(fn (...a: A): (ref B))"),
    ("(a: A) => B", "(fn (a: A): (ref B))"),
    ("(a?: A) => B", "(fn (a?: A): (ref B))"),
    ("(a?) => B", "(fn (a?): (ref B))"),
    ("(a, b,) => B", "(fn (a, b): (ref B))"),
    ("(a) => B", "(fn (a): (ref B))"),
    ("(this: A) => B", "(fn (this: A): (ref B))"),
    ("({ a }: A) => B", "(fn ({ a }: A): (ref B))"),
    ("([a]: A) => B", "(fn ([a]: A): (ref B))"),
    ("([a]) => B", "(fn ([a]): (ref B))"),
    ("([a = (1)]) => B", "(fn ([a = (1)]): (ref B))"),
    (
      "({ a: [b], ...c }) => B",
      "(fn ({ a: [b], ...c }): (ref B))",
    ),
    ("({ [a()]: b }) => B", "(fn ({ [a()]: b }): (ref B))"),
    ("<T>(a: T) => T", "(fn (<> (tp T)) (a: T): (ref T))"),
    ("new () => A", "(ctor (): (ref A))"),
    ("new <T>() => A", "(ctor (<> (tp T)) (): (ref A))"),
    ("abstract new () => A", "(abstract ctor (): (ref A))"),
    // 函数类型的返回类型包含之后的联合与条件类型。
    ("() => A | B", "(fn (): (| (ref A) (ref B)))"),
    (
      "() => A extends B ? C : D",
      "(fn (): (if (ref A) (ref B) (ref C) (ref D)))",
    ),
    ("() => () => void", "(fn (): (fn (): void))"),
    ("(() => A)[]", "(array (paren (fn (): (ref A))))"),
    ("A | (() => B)", "(| (ref A) (paren (fn (): (ref B))))"),
    // `new` 之前不是 `abstract` 的写法，`abstract` 是类型名称。
    ("abstract", "(ref abstract)"),
  ] {
    assert_type(source, expected);
  }
  assert_type_error(
    "new () A",
    7,
    unexpected(TokenKind::Arrow, TokenKind::Ident),
  );
  assert_type_error("(a, b)", 7, unexpected(TokenKind::Arrow, TokenKind::RBrace));
  // 参数列表的规则与函数相同（TS1016）。
  assert_type_error(
    "(a?: A, b: B) => C",
    8,
    ParseErrorKind::RequiredElementAfterOptional,
  );
  // 参数属性尚未支持（tsc 的 TS2369 不是语法诊断）。
  assert_type_error(
    "(public a) => B",
    1,
    ParseErrorKind::Unsupported(UnsupportedSyntax::Parameter(TokenKind::Ident)),
  );
}

#[test]
fn parentheses_that_do_not_start_parameters() {
  // `nextIsUnambiguouslyStartOfFunctionType`。
  for (source, expected) in [
    ("(readonly A[])", "(paren (readonly (array (ref A))))"),
    (
      "(readonly [A, B])",
      "(paren (readonly (tuple (ref A) (ref B))))",
    ),
    ("(keyof A)", "(paren (keyof (ref A)))"),
    ("(typeof a)", "(paren (typeof a))"),
    (
      "({ a: A, b: B })",
      "(paren ({} (prop a: (ref A)) (prop b: (ref B))))",
    ),
    ("({ a: A }[])", "(paren (array ({} (prop a: (ref A)))))"),
    (
      "([A, [B, (C)]])",
      "(paren (tuple (ref A) (tuple (ref B) (paren (ref C)))))",
    ),
    (
      "({ [k: string]: A })",
      "(paren ({} (index k: string: (ref A))))",
    ),
    (
      "(abstract new () => A)",
      "(paren (abstract ctor (): (ref A)))",
    ),
    (
      "(A extends B ? C : D)",
      "(paren (if (ref A) (ref B) (ref C) (ref D)))",
    ),
  ] {
    assert_type(source, expected);
  }
}

#[test]
fn function_types_in_unions_need_parentheses() {
  // `parseFunctionOrConstructorTypeToError` 的 TS1385–TS1388；
  // tsc/testdata/tests/cases/conformance/types/specifyingTypes/typeOperators 及
  // conformance/types/union/unionTypeCallSignatures*.ts 中的正例都加了括号。
  for (source, offset) in [
    ("A | () => B", 4),
    ("| () => B", 2),
    ("A & <T>() => B", 4),
    ("A | new () => B", 4),
    ("A & abstract new () => B", 4),
  ] {
    assert_type_error(source, offset, ParseErrorKind::UnparenthesizedFunctionType);
  }
  // 类型运算符的操作数同样不能直接是函数类型。
  assert_type_error("keyof new () => A", 6, ParseErrorKind::ExpectedType);
}

#[test]
fn type_operators_and_indexed_access() {
  // `parseTypeOperatorOrHigher`、`parsePostfixTypeOrHigher`：后缀先于运算符结合。
  for (source, expected) in [
    ("keyof A", "(keyof (ref A))"),
    ("keyof A[]", "(keyof (array (ref A)))"),
    ("keyof keyof A.b", "(keyof (keyof (ref A.b)))"),
    (
      "keyof A | B & keyof C",
      "(| (keyof (ref A)) (& (ref B) (keyof (ref C))))",
    ),
    ("readonly A[]", "(readonly (array (ref A)))"),
    ("readonly [A]", "(readonly (tuple (ref A)))"),
    ("A[K]", "(at (ref A) (ref K))"),
    (
      "A['a'][][K | L]",
      "(at (array (at (ref A) (lit 'a'))) (| (ref K) (ref L)))",
    ),
    ("this[K]", "(at this (ref K))"),
    ("string[number]", "(at string number)"),
    (
      "A[B extends C ? D : E]",
      "(at (ref A) (if (ref B) (ref C) (ref D) (ref E)))",
    ),
    // 之后是 `.` 时是限定名；含转义的拼写不是运算符。
    ("keyof.x", "(ref keyof.x)"),
    ("infer.x", "(ref infer.x)"),
    (r"k\u0065yof", "(ref keyof)"),
  ] {
    assert_type(source, expected);
  }
  // `checkGrammarTypeOperatorNode` 的 TS1354。
  for source in [
    "readonly A",
    "readonly (A[])",
    "readonly A[K]",
    "readonly readonly A",
  ] {
    let offset = source.rfind("readonly").unwrap();
    assert_type_error(source, offset, ParseErrorKind::InvalidReadonlyType);
  }
}

#[test]
fn unique_symbol_positions() {
  // `checkGrammarTypeOperatorNode` 的 TS1330–TS1335；
  // tsc/testdata/tests/cases/conformance/types/uniqueSymbol/uniqueSymbolsErrors.ts。
  for source in [
    "declare const a: unique symbol;",
    "const a: (unique symbol) = b, c: unique symbol = d;",
    "interface I { readonly a: unique symbol }",
    "let a: { readonly b: unique symbol };",
  ] {
    assert_ok(source);
  }
  for source in [
    "let a: unique symbol;",
    "var a: unique symbol;",
    "const { a }: unique symbol = b;",
    "const a: unique symbol | A = b;",
    "const a: [unique symbol] = b;",
    "interface I { a: unique symbol }",
    "function f(a: unique symbol) {}",
    "function f(): unique symbol {}",
    "type A = unique symbol;",
    "class C { static a: unique symbol }",
    // 之后合法的一处不清除更早的记录。
    "let a: unique  symbol; const b: unique symbol = c;",
  ] {
    let offset = source.find("unique").unwrap();
    let error = parse_type(source, &Bump::new()).unwrap_err();
    assert_eq!(
      (error.offset as usize, error.kind),
      (offset, ParseErrorKind::MisplacedUniqueSymbol),
      "{source:?}"
    );
  }
  // 初始值中的另一处仍然报告。
  assert_error(
    "const a: unique symbol = function () { let b: unique symbol; };",
    "unique",
    ParseErrorKind::MisplacedUniqueSymbol,
  );
  assert_error(
    "const a: unique string = b;",
    "string",
    ParseErrorKind::UniqueWithoutSymbol,
  );
}

#[test]
fn conditional_types() {
  // `parseType`。
  for (source, expected) in [
    (
      "A extends B ? C : D",
      "(if (ref A) (ref B) (ref C) (ref D))",
    ),
    (
      "A | B extends C ? D : E",
      "(if (| (ref A) (ref B)) (ref C) (ref D) (ref E))",
    ),
    (
      "A extends B ? C : D extends E ? F : G",
      "(if (ref A) (ref B) (ref C) (if (ref D) (ref E) (ref F) (ref G)))",
    ),
    (
      "A extends B ? C extends D ? E : F : G",
      "(if (ref A) (ref B) (if (ref C) (ref D) (ref E) (ref F)) (ref G))",
    ),
    (
      "A extends (B extends C ? D : E) ? F : G",
      "(if (ref A) (paren (if (ref B) (ref C) (ref D) (ref E))) (ref F) (ref G))",
    ),
    (
      "A extends () => B extends C ? D : E ? F : G",
      "(if (ref A) (fn (): (if (ref B) (ref C) (ref D) (ref E))) (ref F) (ref G))",
    ),
    (
      "A extends B ? C : () => D",
      "(if (ref A) (ref B) (ref C) (fn (): (ref D)))",
    ),
    (
      "[A extends B ? C : D]",
      "(tuple (if (ref A) (ref B) (ref C) (ref D)))",
    ),
  ] {
    assert_type(source, expected);
  }
  // `extends` 类型本身、以及其中函数类型的参数注解都不能直接是条件类型。
  assert_type_error(
    "A extends B extends C ? D : E",
    12,
    unexpected(TokenKind::Question, TokenKind::Extends),
  );
  assert_type_error(
    "A extends (a: B extends C ? D : E) => F ? G : H",
    16,
    unexpected(TokenKind::RParen, TokenKind::Extends),
  );
  assert_type_error(
    "A extends B",
    12,
    unexpected(TokenKind::Question, TokenKind::RBrace),
  );
  assert_type_error(
    "A extends B ? C",
    16,
    unexpected(TokenKind::Colon, TokenKind::RBrace),
  );
  // 换行之后的 `extends` 不开始条件类型，这里是下一个成员。
  assert_ok("interface I { a: A\nextends: B }");
}

#[test]
fn infer_types() {
  // `tryParseConstraintOfInferType`；
  // tsc/testdata/tests/cases/conformance/types/conditional/inferTypesWithExtends1.ts。
  for (source, expected) in [
    (
      "A extends (infer U)[] ? U : B",
      "(if (ref A) (array (paren (infer (tp U)))) (ref U) (ref B))",
    ),
    // `extends` 类型中不能有条件类型，所以总是约束。
    (
      "A extends infer U extends B ? U : C",
      "(if (ref A) (infer (tp U extends (ref B))) (ref U) (ref C))",
    ),
    (
      "A extends [infer U extends B] ? U : C",
      "(if (ref A) (tuple (infer (tp U extends (ref B)))) (ref U) (ref C))",
    ),
    // 括号中可以有条件类型，之后是 `?` 时 `extends` 属于它。
    (
      "A extends (infer U extends B ? C : D) ? U : E",
      "(if (ref A) (paren (if (infer (tp U)) (ref B) (ref C) (ref D))) (ref U) (ref E))",
    ),
    (
      "A extends [B | keyof infer U extends C ? D : E] ? F : G",
      "(if (ref A) (tuple (if (| (ref B) (keyof (infer (tp U)))) (ref C) (ref D) (ref E))) (ref F) (ref G))",
    ),
    // 约束跨行也可以。
    (
      "A extends [infer U\nextends B] ? U : C",
      "(if (ref A) (tuple (infer (tp U extends (ref B)))) (ref U) (ref C))",
    ),
  ] {
    assert_type(source, expected);
  }
  assert_type_error(
    "A extends [infer U\nextends B ? C : D] ? U : C",
    19,
    unexpected(TokenKind::RBracket, TokenKind::Extends),
  );
  // 以 `infer X` 结尾的类型在 `X` 处结束，不含交给条件类型的部分。
  let arena = Bump::new();
  let ast = parse_type(
    "let x: A extends (keyof infer U extends B ? C : D) ? E : F;",
    &arena,
  )
  .unwrap();
  let spans: Vec<_> = ast
    .node_data()
    .iter()
    .zip(0..)
    .filter(|(data, _)| {
      matches!(
        data,
        NodeData::InferType { .. } | NodeData::TypeOperator { .. } | NodeData::TypeParameter { .. }
      )
    })
    .map(|(_, index)| ast.source_text(ast.span(crate::ast::NodeId::new(index))))
    .collect();
  assert_eq!(spans, ["U", "infer U", "keyof infer U"]);

  // checker.go `checkInferType` 的 TS1338；
  // tsc/testdata/tests/cases/conformance/types/conditional/inferTypes1.ts。
  for (source, offset) in [
    ("infer U", 0),
    ("(infer U)[]", 1),
    ("infer U extends B ? C : D", 0),
    ("A extends B ? infer U : C", 14),
    ("A extends B ? C : infer U", 18),
  ] {
    assert_type_error(
      source,
      offset,
      ParseErrorKind::InferOutsideConditionalExtends,
    );
  }
  // `infer X` 没有后缀。
  assert_type_error(
    "A extends infer U[] ? U : B",
    17,
    unexpected(TokenKind::Question, TokenKind::LBracket),
  );
}

#[test]
fn mapped_types() {
  // `parseMappedType`。
  for (source, expected) in [
    (
      "{ [K in A]: B }",
      "(mapped none none (tp K extends (ref A)): (ref B))",
    ),
    ("{ [K in A] }", "(mapped none none (tp K extends (ref A)))"),
    (
      "{ readonly [K in A]?: B; }",
      "(mapped readonly? (tp K extends (ref A)): (ref B))",
    ),
    (
      "{ +readonly [K in A]+?: B }",
      "(mapped + + (tp K extends (ref A)): (ref B))",
    ),
    (
      "{ -readonly [K in keyof A]-?: A[K] }",
      "(mapped - - (tp K extends (keyof (ref A))): (at (ref A) (ref K)))",
    ),
    (
      "{ [K in A as `x${K}`]: B\n}",
      "(mapped none none (tp K extends (ref A)) as (template x  / (ref K)): (ref B))",
    ),
  ] {
    assert_type(source, &expected.replace("readonly?", "present present"));
  }
  // `checkGrammarMappedType` 的 TS7061；
  // tsc/testdata/tests/cases/compiler/mappedTypeProperties.ts。
  assert_type_error(
    "{ [K in A]: B; c: D }",
    15,
    ParseErrorKind::MappedTypeMember,
  );
  assert_type_error(
    "{ [K in A]: B\n c: D }",
    15,
    ParseErrorKind::MappedTypeMember,
  );
  assert_type_error(
    "{ [K in A]: B, }",
    13,
    ParseErrorKind::ExpectedMemberSeparator,
  );
  assert_type_error(
    "{ -readonly K: B }",
    12,
    unexpected(TokenKind::LBracket, TokenKind::Ident),
  );
}

#[test]
fn type_queries() {
  // `parseTypeQuery`。
  for (source, expected) in [
    ("typeof a", "(typeof a)"),
    ("typeof a.b.default", "(typeof a.b.default)"),
    ("typeof this.a", "(typeof this.a)"),
    ("typeof a<T, U>", "(typeof a (ref T) (ref U))"),
    ("typeof a[]", "(array (typeof a))"),
    ("keyof typeof a", "(keyof (typeof a))"),
  ] {
    assert_type(source, expected);
  }
  // 类型实参须在同一行，否则是下一个成员。
  assert_ok("interface I { a: typeof b\n<T>(): T }");
  assert_ok("class C { #a = 1; m() { let x: typeof this.#a; } }");
  assert_error(
    "let x: typeof a.#b;",
    "#b",
    ParseErrorKind::Unsupported(UnsupportedSyntax::PrivateMemberOutsideClass),
  );
}

#[test]
fn import_types() {
  // `parseImportType`。
  for (source, expected) in [
    ("import('m')", "(import (lit 'm'))"),
    ("import('m').A.b<T>", "(import (lit 'm') A.b (ref T))"),
    ("import('m')<T>", "(import (lit 'm') (ref T))"),
    ("typeof import('m')", "(typeof import (lit 'm'))"),
    (
      "import('m', { with: { 'resolution-mode': 'import' } }).A",
      "(import (lit 'm') with: { 'resolution-mode': 'import' } A)",
    ),
    ("import('m', { with: {}, },)", ""),
    // 不是字符串字面量由 checker 报普通诊断（TS1141）。
    ("import(A)", "(import (ref A))"),
  ] {
    if expected.is_empty() {
      // 大括号之后没有尾逗号。
      assert_type_error(source, 25, unexpected(TokenKind::RParen, TokenKind::Comma));
    } else {
      assert_type(source, expected);
    }
  }
  // TS2880。
  assert_type_error(
    "import('m', { assert: {} })",
    14,
    unexpected(TokenKind::With, TokenKind::Ident),
  );
  // ast.go `GetResolutionModeOverride` 的 TS1453。
  assert_type_error(
    "import('m', { with: { 'resolution-mode': 'x' } })",
    41,
    ParseErrorKind::InvalidResolutionMode,
  );
}

#[test]
fn template_literal_types() {
  // `parseTemplateType`。
  assert_type(
    "`a${A}b${B | C}`",
    "(template a b  / (ref A) (| (ref B) (ref C)))",
  );
  assert_type("`${`${A}`}`", "(template   / (template   / (ref A)))");
  assert_type_error(
    "`a${A B}`",
    6,
    unexpected(TokenKind::RBrace, TokenKind::Ident),
  );
  // 作索引签名的键（checker.go `isValidIndexKeyType` 的 `isPatternLiteralType`）。
  assert_ok("interface I { [k: `a${string}`]: A }");
  assert_error(
    "interface I { [k: `a${T}`]: A }",
    "k:",
    ParseErrorKind::Unsupported(UnsupportedSyntax::IndexSignatureParameterType),
  );
  assert_error(
    "interface I { [k: () => A]: A }",
    "k:",
    ParseErrorKind::InvalidIndexSignatureParameterType,
  );
}

#[test]
fn type_predicates() {
  // `parseTypeOrTypePredicate`、`parseThisTypePredicate`、`parseAssertsTypePredicate`。
  for (source, expected) in [
    ("(x) => x is A", "(is x (ref A))"),
    ("(x) => string is A", "(is string (ref A))"),
    (r"(x) => \u0078 is A", "(is x (ref A))"),
    ("(x) => x is A | B", "(is x (| (ref A) (ref B)))"),
    ("() => this is A", "(is this (ref A))"),
    ("(x) => asserts x", "(asserts x)"),
    ("(x) => asserts x is A", "(asserts x (ref A))"),
    ("() => asserts this", "(asserts this)"),
    ("() => asserts this is A", "(asserts this (ref A))"),
    ("(asserts) => asserts is A", "(is asserts (ref A))"),
    ("() => asserts", "(ref asserts)"),
  ] {
    let parameters = source.split(" =>").next().unwrap();
    assert_type(source, &format!("(fn {parameters}: {expected})"));
  }
  for source in [
    "function f(x): x is T {}",
    "function f(x): asserts x {}",
    "var f = (x): x is T => a;",
    "interface I { m(x): x is T; n(): this is T }",
    // 位置不当的谓词是 checker 的普通诊断（TS1228）。
    "let x: this is A;",
  ] {
    assert_ok(source);
  }
  // 只有单个名称才能开始谓词；换行之后的 `is` 不延续类型。
  assert_error(
    "function f(x): x.y is T {}",
    "is",
    unexpected(TokenKind::LBrace, TokenKind::Ident),
  );
  assert_ok("interface I { m(): x\nis: T }");
  // 丢弃先读的类型之后不留下多余的节点。
  let arena = Bump::new();
  let ast = parse_type("let f: (x) => x is T;", &arena).unwrap();
  let references = ast
    .node_data()
    .iter()
    .filter(|data| matches!(data, NodeData::TypeReference { .. }))
    .count();
  assert_eq!(references, 1);
}

#[test]
fn generic_function_types_split_the_shift_operator() {
  // `reScanLessThanToken`。
  assert_type("A<<T>() => T>", "(ref A (fn (<> (tp T)) (): (ref T)))");
  assert_type(
    "import('m')<<T>() => T>",
    "(import (lit 'm') (fn (<> (tp T)) (): (ref T)))",
  );
}

#[test]
fn jsdoc_types_are_rejected() {
  // checker.go `checkJSDocTypeIsInJsFile` 的 TS8020、TS17019、TS17020。
  for source in ["*", "?A", "!A", "??A"] {
    assert_type_error(source, 0, ParseErrorKind::JsDocType);
  }
  for (source, found) in [("A?", TokenKind::Question), ("A!", TokenKind::Bang)] {
    let program = format!("let x: {source};");
    let error = parse_type(&program, &Bump::new()).unwrap_err();
    assert_eq!(error.offset, 8, "{source:?}");
    assert!(
      matches!(error.kind, ParseErrorKind::UnexpectedToken { found: at, .. } if at == found),
      "{source:?}: {error}"
    );
  }
  // 可选元素的 `?` 只能跟在后缀类型之后。
  for source in ["[keyof A?]", "[() => A?]"] {
    let offset = source.find('?').unwrap();
    assert_type_error(
      source,
      offset,
      unexpected(TokenKind::RBracket, TokenKind::Question),
    );
  }
}

#[test]
fn javascript_rejects_composite_types() {
  for source in [
    "let x: () => A;",
    "type A = keyof B;",
    "function f(x): x is T {}",
    "let x: { [K in A]: B };",
  ] {
    let options = ParseOptions::default().with_language(Language::JavaScript);
    let error = crate::parse_with_options(source, &Bump::new(), options).unwrap_err();
    assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
  }
}

#[test]
fn long_and_deep_types_stay_linear() {
  // `:` 分支的长链不累计嵌套深度。
  let chain = "A extends B ? C : ".repeat(20_000);
  let source = format!("type T = {chain}D;");
  let arena = Bump::new();
  let ast = parse_type(&source, &arena).unwrap();
  let conditionals = ast
    .node_data()
    .iter()
    .filter(|data| matches!(data, NodeData::ConditionalType { .. }))
    .count();
  assert_eq!(conditionals, 20_000);

  // 以下写法若逐层回退重读，耗时随层数指数增长。
  let depth = 80;
  for (open, middle, close) in [
    ("([", "A", "])"),
    ("([a, [", "A", "]])"),
    ("(infer U extends [", "A", "] ? B : C)"),
    ("(infer U\nextends [", "infer V", "])"),
    ("((a: ", "A", ") => B)"),
  ] {
    let source = format!(
      "{PREFIX}A extends {}{middle}{} ? B : C }}",
      open.repeat(depth),
      close.repeat(depth)
    );
    assert_ok(&source);
  }
}

#[test]
fn arrows_with_composite_return_types() {
  // `a ? (b): T => c : d` 先读类型再看 `=>`，复合类型不再使它无法确定。
  let arena = Bump::new();
  for source in [
    "var x = a ? (b): keyof T => c : d;",
    "var x = a ? (b) : (c);",
    "var x = a ? (b) : typeof c;",
    "var x = (b): (() => T) => c;",
  ] {
    let ast = parse_type(source, &arena).unwrap_or_else(|e| panic!("{source:?}: {e}"));
    let arrow = ast
      .node_data()
      .iter()
      .any(|data| matches!(data, NodeData::ArrowFunctionExpression { .. }));
    assert_eq!(arrow, source.contains("=> c"), "{source:?}");
    assert!(!describe(&ast, ast.root()).is_empty());
  }
}
