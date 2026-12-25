//! tsc 语法类诊断的最小用例，补齐其他测试文件没有按诊断码核对的部分。
//!
//! 依据是 TypeScript main（核对时为 `89f33179`）的 `tsc/internal`，按诊断的产生位置分组。解析器遇到
//! 首个错误就停止，也不逐一区分 tsc 错误恢复的文案，因此这里只要求拒绝并固定错误种类与位置；位置可以
//! 与 tsc 的不同。没有注明用例的源码按所列函数的触发条件编写。
//!
//! 不适用的诊断码及理由见 `ts_rule_coverage` 示例的 `NOT_APPLICABLE`；该示例也从这里的用例表读取诊断码。

use crate::TokenKind::{
  self, Arrow, At, Bang, Colon, Comma, Dot, Greater, Ident, LBrace, LBracket, LParen, Number, Plus,
  PrivateName, Question, QuestionDot, RBrace, RBracket, RParen, Semi,
};
use crate::{
  Language, ParseErrorKind as Kind, ParseOptions, RegExpError, SourceType, parse_with_options,
};
use bumpalo::Bump;

/// tsc 的诊断码、源码、错误位置与错误种类。
type Case = (u32, &'static str, usize, Kind);

const fn unexpected(expected: TokenKind, found: TokenKind) -> Kind {
  Kind::UnexpectedToken { expected, found }
}

fn options(language: Language) -> ParseOptions {
  ParseOptions {
    language,
    source_type: SourceType::Module,
    ..ParseOptions::default()
  }
}

fn assert_rejected(language: Language, cases: &[Case]) {
  for (code, source, offset, kind) in cases {
    let arena = Bump::new();
    let Err(error) = parse_with_options(source, &arena, options(language)) else {
      panic!("TS{code}: expected an error for {source:?}");
    };
    assert_eq!(
      (error.offset as usize, &error.kind),
      (*offset, kind),
      "TS{code}: {source:?}"
    );
    assert!(error.kind.is_syntax_error(), "TS{code}: {source:?}");
  }
}

fn assert_accepted(language: Language, sources: &[&str]) {
  for source in sources {
    let arena = Bump::new();
    if let Err(error) = parse_with_options(source, &arena, options(language)) {
      panic!("{source:?}: {error}");
    }
  }
}

/// scanner.go `scanString`、`scanEscapeSequence`、`Scan` 与 `scanConflictMarkerTrivia`。
#[test]
fn scanner_diagnostics() {
  assert_rejected(
    Language::TypeScript,
    &[
      // compiler/stringLiteralsErrors.ts
      (1002, "var es1 = \"line 1", 17, Kind::UnterminatedString),
      (1002, "var a = 'b\n';", 10, Kind::NewlineInStringLiteral),
      // conformance/parser/ecmascript5/parserKeywordsAsIdentifierName2.ts
      (1010, "a.public /*", 9, Kind::UnterminatedBlockComment),
      // compiler/unterminatedStringLiteralWithBackslash1.ts
      (1126, "\"\\", 2, Kind::UnterminatedEscape),
      (1126, "`\\", 0, Kind::UnterminatedTemplate),
      // compiler/conflictMarkerDiff3Trivia1.ts
      (
        1185,
        "class C {\n<<<<<<< HEAD\n  a;\n||||||| o\n=======\n  b;\n>>>>>>> B\n}",
        10,
        Kind::ExpectedPropertyName,
      ),
      (
        1185,
        "<<<<<<< HEAD\nvar a;\n=======\n>>>>>>> B\n",
        0,
        Kind::ExpectedExpression,
      ),
      // U+FFFD 在 tsc 中表示无法解码的字节。
      (
        1490,
        "a\u{FFFD}",
        1,
        Kind::InvalidCharacter {
          character: '\u{FFFD}',
        },
      ),
      // compiler/shebangError.ts
      (
        18026,
        "a;\n#!/usr/bin/env node",
        3,
        Kind::InvalidCharacter { character: '#' },
      ),
    ],
  );
  assert_accepted(
    Language::TypeScript,
    &[
      "f(\"a\\\nb\");",
      "\"\u{FFFD}\"; `\u{FFFD}`; // \u{FFFD}",
      "#!/usr/bin/env node\na;",
    ],
  );
}

/// regexp.go `scanAlternative`、`scanAtomEscape` 与 `scanCharacterEscape`。
#[test]
fn regexp_diagnostics() {
  let brace = Kind::InvalidRegExp(RegExpError::UnexpectedCharacter { character: '{' });
  assert_rejected(
    Language::TypeScript,
    &[
      (
        1504,
        "/(?-:a)/;",
        3,
        Kind::InvalidRegExp(RegExpError::EmptyModifiers),
      ),
      (1505, "/a{,1}/u;", 2, brace),
      (1505, "/a{,}/u;", 2, brace),
      (
        1511,
        "/\\q{a}/v;",
        1,
        Kind::InvalidRegExp(RegExpError::InvalidEscape),
      ),
      // `\` 之后没有字符时正则字面量已经没有结束。
      (1513, "/\\", 0, Kind::UnterminatedRegExp),
    ],
  );
  assert_accepted(
    Language::TypeScript,
    &["/(?i-:a)/;", "/(?-i:a)/;", "/a{,1}/;", "/[\\q{a}]/v;"],
  );
}

/// parser.go `parsingContextErrors`：列表中出现不能开始元素的 token。
#[test]
fn list_element_diagnostics() {
  assert_rejected(
    Language::TypeScript,
    &[
      // compiler/ClassDeclaration26.ts
      (
        1068,
        "class C { var constructor() { } }",
        14,
        unexpected(Semi, Ident),
      ),
      (1068, "class C { ( }", 10, Kind::ExpectedPropertyName),
      (
        1129,
        "switch (a) { case 1: ) }",
        21,
        Kind::ExpectedExpression,
      ),
      (1131, "interface I { + }", 14, Kind::ExpectedPropertyName),
      (1131, "var x: { + };", 9, Kind::ExpectedPropertyName),
      // conformance/decorators/invalid/decoratorOnEnum2.ts
      (1132, "enum E { @dec A }", 9, Kind::ExpectedPropertyName),
      (1134, "var ;", 4, unexpected(Ident, Semi)),
      (1134, "var a, ;", 7, unexpected(Ident, Semi)),
      (1137, "var a = [);", 9, Kind::ExpectedExpression),
      (1137, "var a = [1, )];", 12, Kind::ExpectedExpression),
      (1138, "function f(a, +) {}", 14, unexpected(Ident, Plus)),
      // compiler/reachabilityChecksNoCrash1.ts
      (1138, "function f(a!: T) {}", 12, unexpected(RParen, Bang)),
      (1139, "function f<+>() {}", 11, unexpected(Ident, Plus)),
      (1140, "var x: A<+>;", 9, Kind::ExpectedType),
      (1179, "class C + {}", 8, unexpected(LBrace, Plus)),
      (
        1179,
        "class C implements A + {}",
        21,
        unexpected(LBrace, Plus),
      ),
      (1180, "var { + } = a;", 6, Kind::ExpectedPropertyName),
      (1180, "var { a, 'b' } = a;", 13, unexpected(Colon, RBrace)),
      (1181, "var [+] = a;", 5, unexpected(Ident, Plus)),
      // compiler/invalidLetInForOfAndForIn_ES5.ts
      (
        1181,
        "for (let of [1,2,3]) {}",
        12,
        unexpected(Semi, LBracket),
      ),
      (1389, "const typeof = 1;", 6, Kind::ReservedWordAsIdentifier),
      // compiler/reservedWords3.ts
      (
        1390,
        "function f1(enum) {}",
        12,
        Kind::ReservedWordAsIdentifier,
      ),
      (
        1478,
        "import 'm' with { 1: 'a' };",
        18,
        unexpected(Ident, Number),
      ),
      (
        1478,
        "import 'm' with { [a]: 'a' };",
        18,
        unexpected(Ident, LBracket),
      ),
      // compiler/parseImportAttributesError.ts
      (
        1478,
        "type A = import('m', { with: {1234, 'resolution-mode': 'require'} }).B;",
        30,
        unexpected(Ident, Number),
      ),
    ],
  );
  assert_accepted(
    Language::TypeScript,
    &[
      "switch (a) { case 1: }",
      "class C { var() {} const = 1; let; constructor() {} }",
      "interface I { a; b(): c, (): d }",
      "enum E { a, 'b', c = 1, }",
      "var { a, 'b': c, } = d;",
      "var [, a, , ] = b;",
      "var typeOf, of; for (let of = 1;;) ;",
    ],
  );
}

/// parser.go 中缺少函数体、声明或表达式时的诊断。
#[test]
fn missing_syntax_diagnostics() {
  assert_rejected(
    Language::TypeScript,
    &[
      // `parsePrimaryExpression`、`parseDecoratorExpression`。
      (1109, "var a = ;", 8, Kind::ExpectedExpression),
      (1109, "@", 1, Kind::InvalidDecoratorExpression),
      // `parseSuperExpression`；compiler/superAccess2.ts
      (
        1034,
        "class B extends A { m() { super; } }",
        31,
        Kind::UnexpectedSuper,
      ),
      // `parseFunctionDeclaration`、`parsePropertyOrMethodDeclaration`、
      // `tryParseConstructorDeclaration`；compiler/dottedModuleName.ts
      (
        1144,
        "function f(x: number) => 2 * x;",
        22,
        unexpected(LBrace, Arrow),
      ),
      (1144, "class C { m() => 1; }", 14, unexpected(LBrace, Arrow)),
      (
        1144,
        "class C { constructor() => 1; }",
        24,
        unexpected(LBrace, Arrow),
      ),
      // `parseClassElement`；compiler/classMemberWithMissingIdentifier.ts
      (
        1146,
        "class C { public {}; }",
        17,
        Kind::ExpectedPropertyName,
      ),
      // `parseDeclarationWorker`。
      (1146, "@d if (a) {}", 0, Kind::DecoratorNotAllowed),
      // `parseBlock`；compiler/destructionAssignmentError.ts
      (2809, "{ a, b } = fn();", 9, Kind::ExpectedExpression),
      (2809, "{ } = x;", 4, Kind::ExpectedExpression),
      // checker.go `checkExportAssignment`。
      (
        1231,
        "{ export = a; }",
        2,
        Kind::ModuleDeclarationNotAtTopLevel,
      ),
      // grammarchecks.go `checkGrammarPrivateIdentifierExpression`。
      (18016, "#a in b;", 0, Kind::PrivateNameOutsideClass),
      // `parsingContextErrors`：对象字面量成员的位置上不能开始成员的 token。
      (1136, "a = { + };", 6, Kind::ExpectedPropertyName),
      (1136, "a = { b: 1, ; };", 12, Kind::ExpectedPropertyName),
      // `parseNameOfParameter`；
      // conformance/classes/members/privateNames/privateNamesNotAllowedAsParameters.ts
      (
        18009,
        "class C { setFoo(#foo: string) {} }",
        17,
        unexpected(Ident, PrivateName),
      ),
      (18009, "(#a) => 1;", 1, Kind::UnexpectedPrivateName),
      // `parseVariableDeclarationWorker`；
      // conformance/classes/members/privateNames/privateNameNotAllowedOutsideClass.ts
      (18029, "const #foo = 3;", 6, unexpected(Ident, PrivateName)),
    ],
  );
  assert_accepted(
    Language::TypeScript,
    &[
      "class A extends B { m() { super.a; super[b](); } constructor() { super(); } }",
      "({ a, b } = fn());",
      "{ a, b }\nfn();",
      "{ }\n[a] = b;",
    ],
  );
}

/// parser.go `parseErrorForMissingSemicolonAfter` 与 `parseSemicolonAfterPropertyName`。
#[test]
fn missing_semicolon_diagnostics() {
  assert_rejected(
    Language::TypeScript,
    &[
      (1435, "clas A {}", 5, unexpected(Semi, Ident)),
      (1228, "is T;", 3, unexpected(Semi, Ident)),
      // compiler/unicodeSpellingSuggestions.ts
      (1435, "classAé {}", 9, unexpected(Semi, LBrace)),
      // conformance/decorators/class/accessor/decoratorOnClassAccessor3.ts
      (
        1436,
        "class C { public @dec get accessor() { return 1; } }",
        17,
        unexpected(Semi, At),
      ),
      (1436, "class C { a @dec b; }", 12, unexpected(Semi, At)),
      // compiler/interfaceNaming1.ts；`interface` 是严格模式的保留字，在它自己的位置报错。
      (1438, "interface { }", 0, Kind::ReservedWordAsIdentifier),
      (2427, "interface 1 {}", 0, Kind::ReservedWordAsIdentifier),
      // compiler/ClassDeclaration26.ts
      (
        1440,
        "class C { public const var export foo = 10; }",
        17,
        Kind::InvalidModifier,
      ),
      (1440, "class C { let x = 1; }", 14, unexpected(Semi, Ident)),
      // conformance/classes/constructorDeclarations/superCalls/
      // derivedClassSuperCallsInNonConstructorMembers.ts；换行之后的 `(` 同样报错。
      (
        1441,
        "class C { a: super(); }",
        18,
        unexpected(Semi, LParen),
      ),
      (
        1441,
        "class C { a: b\n(c) {} }",
        15,
        Kind::ExpectedPropertyName,
      ),
      // conformance/parser/ecmascript5/ErrorRecovery/IncompleteMemberVariables/
      // parserErrorRecovery_IncompleteMemberVariable2.ts
      (
        1442,
        "class C { public con:C \"hello\"; }",
        23,
        unexpected(Semi, TokenKind::String),
      ),
      // conformance/es6/templates/templateStringInModuleName.ts
      (
        1443,
        "declare module `M1` { }",
        20,
        unexpected(Semi, LBrace),
      ),
    ],
  );
  assert_accepted(
    Language::TypeScript,
    &[
      "class C { a\n@dec b }",
      "class C { a: typeof b\n@d c }",
      "class C { a: b; static c: d = 1; e }",
      "declare module 'M1' { }",
      // `checkTypeNameIsReserved` 对能解析的接口名报的 TS2427 是普通诊断。
      "interface string {}",
    ],
  );
}

/// binder.go `getStrictModeEvalOrArgumentsMessage`、`getStrictModeIdentifierMessage`：同一错误在 class
/// 与模块中换用不同文案。
#[test]
fn strict_mode_diagnostics() {
  assert_rejected(
    Language::TypeScript,
    &[
      (
        1210,
        "class C { m() { var eval = 1; } }",
        20,
        Kind::RestrictedBindingIdentifier,
      ),
      (
        1210,
        "class C { m() { arguments = 1; } }",
        16,
        Kind::RestrictedAssignmentIdentifier,
      ),
      // compiler/jsFileCompilationBindStrictModeErrors.ts
      (
        1214,
        "export var let = 10;",
        11,
        Kind::ReservedWordAsIdentifier,
      ),
      (
        1214,
        "export {}; function static() {}",
        20,
        Kind::ReservedWordAsIdentifier,
      ),
      (
        1215,
        "export {}; var eval = 1;",
        15,
        Kind::RestrictedBindingIdentifier,
      ),
    ],
  );
  assert_accepted(
    Language::TypeScript,
    &["class C { m() { eval(arguments[0]); } }"],
  );
}

/// grammarchecks.go 的 `checkGrammar*` 与 checker.go 中直接报告的语法错误。
#[test]
fn checker_diagnostics() {
  assert_rejected(
    Language::TypeScript,
    &[
      // `checkGrammarObjectLiteralExpression`、`checkGrammarMethod`；
      // compiler/objectLiteralMemberWithQuestionMark1.ts
      (
        1162,
        "var v = { foo?() { } };",
        13,
        unexpected(Colon, Question),
      ),
      (
        1162,
        "var v = { foo?: 1 };",
        13,
        unexpected(Colon, Question),
      ),
      // `checkGrammarMethod`。
      (
        1165,
        "declare class C { [a + b](): void; }",
        18,
        Kind::DynamicClassFieldName,
      ),
      // `checkGrammarComputedPropertyName`；
      // conformance/parser/ecmascript6/ComputedPropertyNames/parserComputedPropertyName35.ts
      (
        1171,
        "var v = { [0, 1]: { } };",
        12,
        unexpected(RBracket, Comma),
      ),
      // `checkWithStatement`：TypeScript 始终是严格模式，先报 `with` 本身。
      (
        1300,
        "async function f() { with (a) {} }",
        21,
        Kind::WithInStrictMode,
      ),
      // `checkGrammarPrivateIdentifierExpression`；
      // conformance/classes/members/privateNames/privateNameInInExpression.ts
      (
        1451,
        "class C { #f; m(v) { const c = (#f) in v; } }",
        32,
        Kind::UnexpectedPrivateName,
      ),
      (
        1451,
        "class C { #f; m(v) { 1 + #f in v; } }",
        25,
        Kind::UnexpectedPrivateName,
      ),
      // `checkGrammarDecorator` 附在 TS1497 上的说明。
      (
        1498,
        "@a?.b class C {}",
        2,
        Kind::InvalidDecoratorExpression,
      ),
      (
        1498,
        "class C { @a.b().c m() {} }",
        16,
        Kind::InvalidDecoratorExpression,
      ),
      // `checkGrammarBindingElement`；compiler/objectBindingPattern_restElementWithPropertyName.ts
      (
        2566,
        "const { ...a: b } = {};",
        12,
        unexpected(RBrace, Colon),
      ),
      // `checkGrammarImportAttributeValues`；compiler/importAssertionNonstring.ts
      (
        2858,
        "import * as t from './m' with { field: 0 };",
        39,
        unexpected(TokenKind::String, Number),
      ),
      (
        2858,
        "export * from './m' with { field: `a` };",
        34,
        unexpected(TokenKind::String, TokenKind::NoSubstitutionTemplate),
      ),
      (
        2858,
        "import 'm' with { field: 'a' + 'b' };",
        29,
        unexpected(RBrace, Plus),
      ),
      // `checkGrammarMetaProperty`；conformance/importDefer/importMetaPropertyInvalidInCall.ts
      (18061, "import.foo();", 7, Kind::InvalidImportMeta),
      // `checkVariableLikeDeclaration`、`checkObjectLiteralDestructuringPropertyAssignment`；
      // conformance/classes/members/privateNames/privateNamesNotAllowedAsDestructuringPatterns.ts
      (
        18064,
        "class C { #foo; m() { const { #foo: foo } = this; } }",
        30,
        Kind::ExpectedPropertyName,
      ),
      (
        18064,
        "class C { #foo; m() { ({ #foo: x } = this); } }",
        25,
        Kind::ExpectedPropertyName,
      ),
      // `checkGrammarImportCallExpression`；conformance/importSource/importSource11.ts
      (
        18114,
        "import.source?.('m');",
        13,
        unexpected(LParen, QuestionDot),
      ),
    ],
  );
  assert_accepted(
    Language::TypeScript,
    &[
      "let v = { foo: a ? 1 : 2, [(0, 1)]: 2 };",
      "declare class C { [a](): void; [Symbol.iterator](): void; ['x'](): void; }",
      "class C { #f; m(v) { return #f in v && !(#f in v); } }",
      "@a.b.c() @(d()()) class C {}",
      "const { a: b, ...c } = {};",
      "import.meta; import.source('m');",
    ],
  );
  // `checkGrammarJsxName` 的 TS2633：`parseJsxElementName` 不在命名空间名之后找 `.`，所以先有解析错误。
  assert_rejected(
    Language::Tsx,
    &[(2633, "<a:b.c />;", 4, unexpected(Greater, Dot))],
  );
  assert_accepted(Language::Tsx, &["<a.b.c />;", "<a:b />;"]);
}
