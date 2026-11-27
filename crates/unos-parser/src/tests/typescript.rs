use super::parse_js;
use crate::ast::{Ast, KeywordTypeKind, NodeData, NodeId, UpdateOp};
use crate::{
  Language, ParseError, ParseErrorKind, ParseOptions, TokenKind, UnsupportedSyntax, parse,
  parse_with_options,
};
use bumpalo::Bump;

fn parse_ts<'src, 'arena>(
  source: &'src str,
  arena: &'arena Bump,
) -> Result<Ast<'src, 'arena>, ParseError> {
  let options = ParseOptions {
    language: Language::TypeScript,
    ..ParseOptions::default()
  };
  parse_with_options(source, arena, options)
}

fn statements<'a>(ast: &'a Ast<'_, '_>) -> &'a [NodeId] {
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    panic!("expected Program");
  };
  ast.children(statements)
}

#[test]
fn parses_typescript_interface_by_default() {
  let arena = Bump::new();
  let ast = parse("interface Person { name: string }", &arena).unwrap();
  assert_eq!(ast.node_count(), 6);
  assert_eq!(
    format!("{:?}", ast.tree()),
    concat!(
      "Program { span: 0..33, statements: [InterfaceDeclaration { span: 0..33, ",
      "name: Identifier { span: 10..16, text: \"Person\" }, members: [",
      "PropertySignature { span: 19..31, name: Identifier { span: 19..23, text: \"name\" }, ",
      "ty: KeywordType { span: 25..31, kind: String } }] }] }",
    )
  );
}

#[test]
fn parses_primitive_properties_in_source_order() {
  // Primitive members from the TypeScript main compiler fixture
  // tsc/testdata/tests/cases/conformance/interfaces/interfaceDeclarations/interfaceWithPropertyOfEveryType.ts
  let source = "interface Empty {} var string = 0; interface 人 { 姓名: string; age: number, default: boolean/*\n*/编号: number }";
  let arena = Bump::new();
  let ast = parse_ts(source, &arena).unwrap();
  let &[empty, variable, person] = statements(&ast) else {
    panic!("expected three declarations")
  };
  let NodeData::InterfaceDeclaration { members, .. } = ast.data(empty) else {
    panic!("expected Empty")
  };
  assert!(ast.children(members).is_empty());
  assert!(matches!(
    ast.data(variable),
    NodeData::VariableDeclaration { .. }
  ));
  let NodeData::InterfaceDeclaration { name, members } = ast.data(person) else {
    panic!("expected 人")
  };
  assert_eq!(ast.source_text(ast.span(name)), "人");
  let expected = [
    ("姓名", "string", KeywordTypeKind::String, "姓名: string;"),
    ("age", "number", KeywordTypeKind::Number, "age: number,"),
    (
      "default",
      "boolean",
      KeywordTypeKind::Boolean,
      "default: boolean",
    ),
    ("编号", "number", KeywordTypeKind::Number, "编号: number"),
  ];
  let members = ast.children(members);
  assert_eq!(members.len(), expected.len());
  for (&id, (key, spelling, kind, signature)) in members.iter().zip(expected) {
    let NodeData::PropertySignature { name, ty } = ast.data(id) else {
      panic!("expected property {key}")
    };
    assert_eq!(ast.source_text(ast.span(id)), signature);
    assert_eq!(ast.source_text(ast.span(name)), key);
    assert_eq!(ast.source_text(ast.span(ty)), spelling);
    assert_eq!(ast.data(ty), NodeData::KeywordType { kind });
  }
}

#[test]
fn recognizes_interface_only_in_typescript_declaration_context() {
  // JavaScript has no interface declarations: `interface` is an identifier expression in
  // sloppy Script code, and the name on the same line cannot follow it (ES2026 §12.10.1).
  // tsc reports TS8006 for the same input in a JavaScript file
  // (`getAdditionalJSSyntacticDiagnostics` in tsc/internal/compiler/program.go).
  let arena = Bump::new();
  let source = "interface Person { name: string }";
  assert_eq!(
    parse_js(source, &arena).unwrap_err(),
    ParseError {
      offset: 10,
      kind: ParseErrorKind::UnexpectedToken {
        expected: TokenKind::Semi,
        found: TokenKind::Ident,
      },
    }
  );
  // A reserved word after `interface`, or an escaped spelling, does not start an interface
  // (parser.go isStartOfDeclaration). The identifier expression `interface` is then a strict
  // mode reserved word: binder.go checkContextualIdentifier reports TS1212.
  for error in [
    parse_ts("interface var {}", &arena).unwrap_err(),
    parse_ts(r"interf\u0061ce Person {}", &arena).unwrap_err(),
  ] {
    assert_eq!(
      error,
      ParseError {
        offset: 0,
        kind: ParseErrorKind::ReservedWordAsIdentifier {
          name: "interface".to_owned(),
        },
      }
    );
  }
}

#[test]
fn interface_without_a_same_line_name_is_an_identifier_expression() {
  // Without an identifier on the same line, `interface` is an identifier expression
  // (parser.go isStartOfDeclaration). TypeScript is always strict, so binder.go
  // checkContextualIdentifier reports TS1212 for it. TypeScript main:
  // tsc/testdata/tests/cases/conformance/interfaces/interfaceDeclarations/asiPreventsParsingAsInterface01.ts
  let arena = Bump::new();
  for source in [
    "interface\nPerson {}",
    "interface/*\n*/Person {}",
    "interface = 1;",
    "interface;",
  ] {
    assert_eq!(
      parse_ts(source, &arena).unwrap_err(),
      ParseError {
        offset: 0,
        kind: ParseErrorKind::ReservedWordAsIdentifier {
          name: "interface".to_owned(),
        },
      },
      "{source:?}",
    );
  }
  // ES2026 §13.1.1: `interface` is reserved only in strict mode code, so a sloppy Script
  // accepts it as an expression statement.
  let ast = parse_js("interface;\ninterface\n", &arena).unwrap();
  let &[first, second] = statements(&ast) else {
    panic!("expected two statements");
  };
  assert_eq!(ast.source_text(ast.span(first)), "interface;");
  assert_eq!(ast.source_text(ast.span(second)), "interface");
}

#[test]
fn as_and_satisfies_after_a_line_break_are_calls() {
  // parser.go (parseBinaryExpressionRest) stops before `as` after a line break, so ASI ends
  // the declaration and `as(Foo)` is a call statement. TypeScript main:
  // tsc/testdata/tests/cases/conformance/expressions/asOperator/asOperatorASI.ts
  let arena = Bump::new();
  for (source, callee) in [
    ("var y = 20\nas(Foo);", "as"),
    ("var y = 20\nsatisfies(Foo);", "satisfies"),
  ] {
    let ast = parse_ts(source, &arena).unwrap_or_else(|error| panic!("{source:?}: {error}"));
    let &[_, statement] = statements(&ast) else {
      panic!("expected two statements for {source:?}");
    };
    let NodeData::ExpressionStatement { expression } = ast.data(statement) else {
      panic!("expected an expression statement for {source:?}");
    };
    let NodeData::CallExpression { callee: id, .. } = ast.data(expression) else {
      panic!("expected a call for {source:?}");
    };
    assert_eq!(ast.source_text(ast.span(id)), callee);
    assert_eq!(ast.source_text(ast.span(statement)), &source[11..]);
  }
}

#[test]
fn a_statement_cannot_start_with_a_colon() {
  // ASI ends `var f = (a)` before the line break, and `:` cannot start a statement: tsc reports
  // TS1128 Declaration or statement expected (parser.go parseStatement). ES2026 §14.5 has no
  // ExpressionStatement starting with `:` either.
  let arena = Bump::new();
  let source = "var f = (a)\n: number => a;";
  assert_eq!(
    parse_ts(source, &arena).unwrap_err(),
    ParseError {
      offset: 12,
      kind: ParseErrorKind::ExpectedExpression,
    }
  );
}

#[test]
fn strict_identifier_rules_distinguish_interface_names() {
  // TypeScript main: tsc/internal/binder/binder.go (bindWorker, checkContextualIdentifier,
  // bindVariableDeclarationOrBindingElement) and tsc/internal/ast/utilities.go (IsIdentifierName).
  // tsc/testdata/baselines/reference/compiler/strictModeReservedWord2.errors.txt
  let arena = Bump::new();
  for (source, expected_name) in [
    ("interface eval { package: number }", "eval"),
    ("interface arguments {}", "arguments"),
    // parser.go (isIdentifier): `await` outside an [Await] context is an identifier, and
    // checkContextualIdentifier reports it only in a module's top level.
    ("interface await {}", "await"),
  ] {
    let ast = parse_ts(source, &arena).unwrap_or_else(|error| panic!("{source:?}: {error}"));
    let &[declaration] = statements(&ast) else {
      panic!("expected one statement for {source:?}");
    };
    let NodeData::InterfaceDeclaration { name, .. } = ast.data(declaration) else {
      panic!("expected an interface for {source:?}");
    };
    assert_eq!(ast.source_text(ast.span(name)), expected_name, "{source:?}");
  }

  // isIdentifier ignores strict mode, so `yield` also starts an interface and binder.go
  // checkContextualIdentifier reports TS1212 at the name.
  for name in ["public", "yield"] {
    assert_eq!(
      parse_ts(&format!("interface {name} {{}}"), &arena).unwrap_err(),
      ParseError {
        offset: "interface ".len(),
        kind: ParseErrorKind::ReservedWordAsIdentifier {
          name: name.to_owned(),
        },
      },
      "{name:?}"
    );
  }

  for name in ["eval", "arguments"] {
    let source = format!("var {name} = 1;");
    assert_eq!(
      parse_ts(&source, &arena).unwrap_err(),
      ParseError {
        offset: "var ".len(),
        kind: ParseErrorKind::RestrictedBindingIdentifier {
          name: name.to_owned(),
        },
      },
      "{source:?}"
    );
  }
}

#[test]
fn reports_member_errors_at_the_offending_token_or_eof() {
  use ParseErrorKind::{ExpectedMemberSeparator, ExpectedType, UnexpectedToken};
  let arena = Bump::new();
  for (prefix, suffix, kind) in [
    ("interface 人 { 名: ", "}", ExpectedType),
    ("interface I { a: ", "-}", ExpectedType),
    ("interface I { a: ", "var }", ExpectedType),
    (
      "interface I { a: number ",
      "b: string }",
      ExpectedMemberSeparator,
    ),
    (
      "interface I { a: string",
      "",
      UnexpectedToken {
        expected: TokenKind::RBrace,
        found: TokenKind::Eof,
      },
    ),
    // A name token after the member name may be a modifier such as `readonly a`, so only
    // tokens that cannot follow a member name are syntax errors.
    (
      "interface I { a ",
      "1 }",
      UnexpectedToken {
        expected: TokenKind::Colon,
        found: TokenKind::Number,
      },
    ),
  ] {
    let source = format!("{prefix}{suffix}");
    let error = parse_ts(&source, &arena).unwrap_err();
    assert_eq!((error.offset, error.kind), (prefix.len(), kind), "{source}");
  }
}

#[test]
fn parses_typescript_update_targets_validated_by_the_checker() {
  // ES2026 §13.4.1 makes literal targets early errors in JavaScript. TypeScript main
  // accepts the syntax in tsc/internal/parser/parser.go (parseUpdateExpression).
  // The checker reports TS2357 in tsc/internal/checker/checker.go (checkReferenceExpression).
  // tsc/testdata/baselines/reference/compiler/decrementAndIncrementOperators.errors.txt
  // The binder checks direct identifiers in tsc/internal/binder/binder.go
  // (checkStrictModeEvalOrArguments), so these parenthesized names parse as well.
  for (left, right, operator, argument) in [
    ("++", "2", UpdateOp::PrefixIncrement, "2"),
    ("2", "++", UpdateOp::PostfixIncrement, "2"),
    ("++", "(eval)", UpdateOp::PrefixIncrement, "(eval)"),
    (
      "(arguments)",
      "++",
      UpdateOp::PostfixIncrement,
      "(arguments)",
    ),
    ("--", "1", UpdateOp::PrefixDecrement, "1"),
    ("1", "--", UpdateOp::PostfixDecrement, "1"),
    ("--", "(eval)", UpdateOp::PrefixDecrement, "(eval)"),
    (
      "(arguments)",
      "--",
      UpdateOp::PostfixDecrement,
      "(arguments)",
    ),
  ] {
    let source = format!("var x = {left}{right};");
    let arena = Bump::new();
    let ast = parse_ts(&source, &arena).unwrap();
    let [statement] = statements(&ast) else {
      panic!("expected one statement for {source:?}");
    };
    let (_, Some(initializer)) = super::only_var_declarator(&ast, *statement) else {
      panic!("expected a variable initializer for {source:?}");
    };
    let NodeData::UpdateExpression {
      operator: actual_operator,
      argument: argument_id,
    } = ast.data(initializer)
    else {
      panic!("expected an update expression for {source:?}");
    };
    assert_eq!(actual_operator, operator, "{source:?}");
    assert_eq!(
      ast.source_text(ast.span(argument_id)),
      argument,
      "{source:?}"
    );
  }
}

#[test]
fn rejects_direct_eval_and_arguments_updates_in_typescript() {
  // ES2026 §8.6.4 and §13.4.1. TypeScript main checks the decoded name in
  // tsc/internal/binder/binder.go (checkStrictModeEvalOrArguments).
  let arena = Bump::new();
  for (prefix, raw, suffix, name) in [
    ("var x = ++", "eval", ";", "eval"),
    ("var x = ", "arguments", "++;", "arguments"),
    ("var α = ++", r"\u0065val", ";", "eval"),
    ("var α = ", r"argum\u0065nts", "++;", "arguments"),
    ("var x = --", "eval", ";", "eval"),
    ("var x = ", "arguments", "--;", "arguments"),
    ("var α = --", r"\u0065val", ";", "eval"),
    ("var α = ", r"argum\u0065nts", "--;", "arguments"),
  ] {
    let source = format!("{prefix}{raw}{suffix}");
    assert_eq!(
      parse_ts(&source, &arena).unwrap_err(),
      ParseError {
        offset: prefix.len(),
        kind: ParseErrorKind::RestrictedUpdateIdentifier {
          name: name.to_owned(),
        },
      },
      "{source:?}",
    );
  }
}

#[test]
fn typescript_updates_of_members_reached_through_eval_or_arguments() {
  // ES2026 §13.3 and §13.4. In TypeScript main, parseUpdateExpression
  // (tsc/internal/parser/parser.go) takes a LeftHandSideExpression, and the binder's
  // checkStrictModeEvalOrArguments (tsc/internal/binder/binder.go) checks a direct identifier.
  let arena = Bump::new();
  for source in [
    "var a = ++eval(1).x;",
    "var a = --arguments(1).x;",
    "var a = eval.x++;",
    "var a = f()++;",
  ] {
    if let Err(error) = parse_ts(source, &arena) {
      panic!("{source:?}: {error}");
    }
  }
}

#[test]
fn rejects_extra_tokens_after_typescript_updates() {
  // In ES2026 §13.4, the prefix operand is a UnaryExpression. TypeScript main
  // consumes a LeftHandSideExpressionOrHigher in tsc/internal/parser/parser.go
  // (parseUpdateExpression), leaving a second update token for the statement parser.
  let arena = Bump::new();
  for (prefix, suffix, found) in [
    ("var x = ++a", "++;", TokenKind::PlusPlus),
    ("var x = ++a", "--;", TokenKind::MinusMinus),
    ("var x = --a", "++;", TokenKind::PlusPlus),
    ("var x = --a", "--;", TokenKind::MinusMinus),
    ("var x = 1--", "2;", TokenKind::Number),
  ] {
    let source = format!("{prefix}{suffix}");
    assert_eq!(
      parse_ts(&source, &arena).unwrap_err(),
      ParseError {
        offset: prefix.len(),
        kind: ParseErrorKind::UnexpectedToken {
          expected: TokenKind::Semi,
          found,
        },
      },
      "{source:?}",
    );
  }
}

fn assert_pending_ts(source: &str, offset: usize, syntax: UnsupportedSyntax) {
  let arena = Bump::new();
  let Err(error) = parse_ts(source, &arena) else {
    panic!("pending support changed for {source:?}; promote this case to a positive test");
  };
  assert!(
    !error.kind.is_syntax_error(),
    "valid input {source:?} reported as a syntax error: {error}"
  );
  assert_eq!(
    (error.offset, error.kind),
    (offset, ParseErrorKind::Unsupported(syntax)),
    "{source:?}"
  );
}

#[test]
fn pending_typescript_forms() {
  // Valid TypeScript that this parser does not yet support. These are active
  // regressions for current diagnostics, not conformance passes; promote each
  // case to a positive test when its syntax lands.
  use TokenKind::{Comma, Ident, LParen, Less, Number, RBrace, Semi, SlashEqual, This};
  use UnsupportedSyntax::{
    ConditionalType, ExpressionStart, FunctionOverload, InterfaceHeritage, Parameter, Statement,
    TopLevelStatement, Type, TypeAnnotation, TypeAssertion, TypeMember, TypeParameters,
  };
  for (source, offset, syntax) in [
    // Interfaces inside function bodies and blocks.
    ("function f() { interface I {} }", 15, Statement),
    ("{ interface I {} }", 2, TopLevelStatement),
    // parser.go (isStartOfDeclaration): these contextual keywords start declarations when the
    // next token is on the same line.
    ("type A = B;", 0, TopLevelStatement),
    ("declare var a;", 0, TopLevelStatement),
    ("namespace N {}", 0, TopLevelStatement),
    ("module 'm' {}", 0, TopLevelStatement),
    ("abstract class C {}", 0, TopLevelStatement),
    ("declare global {}", 0, TopLevelStatement),
    ("function f() { type A = B; }", 15, Statement),
    ("enum E {}", 0, TopLevelStatement),
    // TypeScript main: tsc/internal/parser/parser.go (parseTypeMemberSemicolon,
    // parsePropertyOrMethodSignature, parseSignatureMember).
    ("interface I { a }", 16, TypeMember(RBrace)),
    ("interface I { a; b: string }", 15, TypeMember(Semi)),
    ("interface I { a, b: string }", 15, TypeMember(Comma)),
    ("interface I { a\n b: string }", 17, TypeMember(Ident)),
    (
      "interface I { a?: string }",
      15,
      TypeMember(TokenKind::Question),
    ),
    ("interface I { readonly a: string }", 23, TypeMember(Ident)),
    ("interface I { a(): void }", 15, TypeMember(LParen)),
    ("interface I { (): void }", 14, TypeMember(LParen)),
    (
      "interface I { 'a': string }",
      14,
      TypeMember(TokenKind::String),
    ),
    ("interface I { 0: string }", 14, TypeMember(Number)),
    // parser.go (parseIndexSignatureDeclaration, parsePropertyName with a computed name).
    (
      "interface I { [k: string]: number }",
      14,
      TypeMember(TokenKind::LBracket),
    ),
    (
      "interface I { a: string\n[k: string]: number }",
      24,
      TypeMember(TokenKind::LBracket),
    ),
    // parser.go (parsePostfixTypeOrHigher): a same-line `[` continues the type. parseNonArrayType:
    // a keyword followed by `.` is a qualified type reference.
    ("interface I { a: string[] }", 23, Type),
    ("interface I { a: string.x }", 23, Type),
    ("interface I { a: string\n.x }", 24, Type),
    ("interface I { a: [string] }", 17, Type),
    ("interface I { a: Foo }", 17, Type),
    ("interface I { a: 'x' }", 17, Type),
    ("interface I { a: -1 }", 17, Type),
    // parser.go (parseUnionOrIntersectionType): leading operators are allowed, and a line break
    // before `|` or `&` does not end the member.
    ("interface I { a: string | number }", 24, Type),
    ("interface I { a: string & number }", 24, Type),
    ("interface I { a: string\n| number }", 24, Type),
    ("interface I { a: string\n& number }", 24, Type),
    ("interface I { a: | string }", 17, Type),
    ("interface I { a: & string }", 17, Type),
    // parser.go (parseNonArrayType) rescans `??` as a JSDoc prefix `?`.
    ("interface I { a: ??string }", 17, Type),
    // `await` is an identifier outside await contexts (parser.go isIdentifier), so it starts a type reference.
    ("interface I { a: await }", 17, Type),
    // parser.go (parseType): a same-line `extends` starts a conditional type.
    (
      "interface I { a: string extends number ? 1 : 2 }",
      24,
      ConditionalType,
    ),
    ("interface I extends J {}", 12, InterfaceHeritage),
    // parser.go (parseInterfaceDeclaration, parseFunctionDeclaration): type parameter lists.
    ("interface I<T> {}", 11, TypeParameters),
    ("function f<T>() {}", 10, TypeParameters),
    // parser.go (parseTypeReference, isStartOfType): type arguments and generic function types.
    ("interface I { a: Array<string> }", 17, Type),
    ("interface I { a: <T>() => T }", 17, Type),
    // parser.go (parseSimpleUnaryExpression, isParenthesizedArrowFunctionExpressionWorker):
    // angle-bracket assertions and generic arrow functions.
    ("var a = <T>b;", 8, ExpressionStart(Less)),
    ("var a = <T>(b) => b;", 8, ExpressionStart(Less)),
    ("++<T>a;", 2, ExpressionStart(Less)),
    // TypeScript main: tsc/internal/parser/parser.go (parseVariableDeclaration, parseTypeAnnotation,
    // parseParameter, parseFunctionDeclaration, parseAsExpression, parseSatisfiesExpression).
    ("var a: string;", 5, TypeAnnotation),
    ("function f(a: string) {}", 12, TypeAnnotation),
    ("function f(): void {}", 12, TypeAnnotation),
    ("function f(this) {}", 11, Parameter(This)),
    ("function f();", 12, FunctionOverload),
    ("function f()\nfunction f() {}", 13, FunctionOverload),
    ("function f()", 12, FunctionOverload),
    ("var a = b as string;", 10, TypeAssertion),
    ("var a = b satisfies string;", 10, TypeAssertion),
    (
      "var a = (b: string) => b;",
      10,
      UnsupportedSyntax::ArrowFunction,
    ),
    // parser.go (nextIsParenthesizedArrowFunctionExpression, parseParenthesizedArrowFunctionExpression).
    (
      "var f = (a): number => a;",
      11,
      UnsupportedSyntax::ArrowFunction,
    ),
    (
      "var x, f = (a): number => a;",
      14,
      UnsupportedSyntax::ArrowFunction,
    ),
    (
      "function g() { return (a): number => a; }",
      25,
      UnsupportedSyntax::ArrowFunction,
    ),
    // ES2026 §15.9 CoverCallExpressionAndAsyncArrowHead parses `async (…)` as a call first;
    // parser.go (isParenthesizedArrowFunctionExpression) also accepts TypeScript parameter
    // annotations, return types and modifiers there.
    (
      "var a = async (x: number) => x;",
      16,
      UnsupportedSyntax::ArrowFunction,
    ),
    (
      "var a = async (x): number => x;",
      17,
      UnsupportedSyntax::ArrowFunction,
    ),
    (
      "var a = async (): void => 1;",
      16,
      UnsupportedSyntax::ArrowFunction,
    ),
    (
      "var a = async (public x) => x;",
      15,
      UnsupportedSyntax::ArrowFunction,
    ),
    (
      "var a = async (readonly x) => x;",
      24,
      UnsupportedSyntax::ArrowFunction,
    ),
    // TS2369 comes from checkParameter (checker.go), not from a grammar check. TypeScript main:
    // tsc/testdata/baselines/reference/compiler/ParameterList4.errors.txt
    ("function F(public A) {}", 11, Parameter(Ident)),
    ("function f(a, private b) {}", 14, Parameter(Ident)),
    ("function f(protected a) {}", 11, Parameter(Ident)),
    ("function f(readonly a) {}", 11, Parameter(Ident)),
    ("function f(override a) {}", 11, Parameter(Ident)),
    ("function f(public readonly a) {}", 11, Parameter(Ident)),
    // parser.go (nextIsParenthesizedArrowFunctionExpression): `(` followed by a modifier and an
    // identifier is an arrow function; the modifiers again only draw TS2369.
    (
      "var f = (public a) => 1;",
      9,
      UnsupportedSyntax::ArrowFunction,
    ),
    (
      "var f = (private a, b) => 1;",
      9,
      UnsupportedSyntax::ArrowFunction,
    ),
    (
      "var f = (protected a) => 1;",
      9,
      UnsupportedSyntax::ArrowFunction,
    ),
    (
      "var f = (readonly a) => 1;",
      9,
      UnsupportedSyntax::ArrowFunction,
    ),
    (
      "var f = (override a) => 1;",
      9,
      UnsupportedSyntax::ArrowFunction,
    ),
    (
      "var f = (public readonly a) => 1;",
      9,
      UnsupportedSyntax::ArrowFunction,
    ),
    (
      "function g() { return (public a) => a; }",
      23,
      UnsupportedSyntax::ArrowFunction,
    ),
    // parser.go (isParenthesizedArrowFunctionExpressionWorker returns Unknown for `(a,`;
    // parsePossibleParenthesizedArrowFunctionExpression then parses the parameter list):
    // later parameters accept modifiers too, which again only draw TS2369 (checkParameter).
    (
      "var f = (a, public b) => 1;",
      12,
      UnsupportedSyntax::ArrowFunction,
    ),
    (
      "var f = (a, readonly b) => 1;",
      12,
      UnsupportedSyntax::ArrowFunction,
    ),
    (
      "var f = (a, override b) => 1;",
      12,
      UnsupportedSyntax::ArrowFunction,
    ),
    (
      "var f = (a = 1, private b) => 1;",
      16,
      UnsupportedSyntax::ArrowFunction,
    ),
    (
      "var f = (a, b, protected c) => 1;",
      15,
      UnsupportedSyntax::ArrowFunction,
    ),
    // parser.go (parsePrimaryExpression, nextTokenIsFunctionKeywordOnSameLine).
    (
      "var a = async function () {};",
      14,
      UnsupportedSyntax::AsyncFunction,
    ),
    // parser.go (tryParseAsyncSimpleArrowFunctionExpression, nextIsUnParenthesizedAsyncArrowFunction).
    // The parameter is not parsed in an await context, so `await` is not definitely invalid.
    (
      "var a = async x => x;",
      14,
      UnsupportedSyntax::ArrowFunction,
    ),
    (
      "var a = async as => as;",
      14,
      UnsupportedSyntax::ArrowFunction,
    ),
    (
      "var a = async await => 1;",
      14,
      UnsupportedSyntax::ArrowFunction,
    ),
    ("var a = async as string;", 14, TypeAssertion),
    // parser.go (parseIfStatement, parseWhileStatement, parseDoStatement) parse the condition with
    // parseExpressionAllowIn, which includes parseAsExpression and parseSatisfiesExpression.
    ("if (a as boolean) {}", 6, TypeAssertion),
    ("while (a satisfies T) {}", 9, TypeAssertion),
    ("do {} while (a as boolean)", 15, TypeAssertion),
    ("if ((a): T => a) {}", 7, UnsupportedSyntax::ArrowFunction),
    // tsc/internal/scanner/scanner.go (Scan) produces one SlashEqualsToken. parser.go rescans it as a
    // regular expression at an expression start (parsePrimaryExpression, reScanSlashToken); after an
    // operand it is a compound assignment (assignments.rs).
    ("var a = /=/;", 8, ExpressionStart(SlashEqual)),
  ] {
    assert_pending_ts(source, offset, syntax);
  }
}

#[test]
fn typescript_only_forms_are_syntax_errors_in_javascript() {
  // getAdditionalJSSyntacticDiagnostics (tsc/internal/compiler/program.go) rejects type
  // annotations in JavaScript files; ES2026 has no `:` after a binding or parameter.
  use TokenKind::{Colon, Ident, LBrace, RParen, Semi};
  for (source, offset, expected, found) in [
    ("var a: string;", 5, Semi, Colon),
    ("function f(a: string) {}", 12, RParen, Colon),
    ("function f(): void {}", 12, LBrace, Colon),
    ("function f();", 12, LBrace, Semi),
    ("var a = (b: string);", 10, RParen, Colon),
    ("var f = (a): number => a;", 11, Semi, Colon),
    ("function f(public a) {}", 18, RParen, Ident),
    ("function f(readonly a) {}", 20, RParen, Ident),
    ("var a = b as string;", 10, Semi, Ident),
    ("if (a as boolean) {}", 6, RParen, Ident),
    ("while (a satisfies T) {}", 9, RParen, Ident),
    ("if ((a): T => a) {}", 7, RParen, Colon),
  ] {
    let arena = Bump::new();
    let error = parse_js(source, &arena).unwrap_err();
    assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
    assert_eq!(
      (error.offset, error.kind),
      (offset, ParseErrorKind::UnexpectedToken { expected, found }),
      "{source:?}"
    );
  }
}

#[test]
fn records_type_starts_that_typescript_rejects_later() {
  // TypeScript main: tsc/internal/parser/parser.go (isStartOfType, isIdentifier) accepts both as
  // the start of a type. The inputs are still invalid: checker.go (checkJSDocTypeIsInJsFile)
  // reports TS8020 for a JSDoc `*` type in a .ts file, and binder.go (checkContextualIdentifier)
  // rejects `yield` as a strict-mode reserved word. The current diagnostic only records that the
  // type is not supported yet; it does not verify those rules.
  let arena = Bump::new();
  for source in ["interface I { a: * }", "interface I { a: yield }"] {
    assert_eq!(
      parse_ts(source, &arena).unwrap_err(),
      ParseError {
        offset: 17,
        kind: ParseErrorKind::Unsupported(UnsupportedSyntax::Type)
      },
      "{source:?}"
    );
  }
}

#[test]
fn inserts_semicolon_before_an_interface_on_the_next_line() {
  // ES2026 §12.10.1 rule 1; TypeScript main: tsc/internal/parser/parser.go (parseSemicolon).
  let source = "var a = 1\ninterface I {}";
  let arena = Bump::new();
  let ast = parse_ts(source, &arena).unwrap();
  let &[declaration, interface] = statements(&ast) else {
    panic!("expected two statements");
  };
  assert_eq!(ast.source_text(ast.span(declaration)), "var a = 1");
  assert!(matches!(
    ast.data(interface),
    NodeData::InterfaceDeclaration { .. }
  ));
}

#[test]
fn type_assertion_operators_must_be_on_the_same_line() {
  // TypeScript main: tsc/internal/parser/parser.go (parseBinaryExpressionRest) does not take
  // `as` or `satisfies` after a line break, so `)` is expected (TS1005). In JavaScript the
  // name cannot follow the operand either.
  for (source, offset) in [
    ("var a = (b\nas string);", 11),
    ("var a = (b/*\n*/satisfies string);", 15),
  ] {
    for language in [Language::JavaScript, Language::TypeScript] {
      let arena = Bump::new();
      let options = ParseOptions {
        language,
        ..ParseOptions::default()
      };
      let error = parse_with_options(source, &arena, options).unwrap_err();
      assert_eq!(
        (error.offset, error.kind),
        (
          offset,
          ParseErrorKind::UnexpectedToken {
            expected: TokenKind::RParen,
            found: TokenKind::Ident,
          }
        ),
        "{language:?} {source:?}"
      );
    }
  }
}

#[test]
fn rejects_return_types_after_expressions_that_are_not_arrow_parameters() {
  // TypeScript main: tsc/internal/parser/parser.go. nextIsParenthesizedArrowFunctionExpression
  // requires an identifier and then `)`; an arrow function is not a binary or unary operand.
  for source in [
    "var f = 1 + (a): number => a;",
    "var f = -(a): number => a;",
    "var f = ((a)): number => a;",
    "var f = (a + b): number => a;",
    "var f = (1): number => a;",
  ] {
    let arena = Bump::new();
    let error = parse_ts(source, &arena).unwrap_err();
    assert_eq!(
      (error.offset, error.kind),
      (
        source.find(':').unwrap(),
        ParseErrorKind::UnexpectedToken {
          expected: TokenKind::Semi,
          found: TokenKind::Colon,
        }
      ),
      "{source:?}"
    );
  }
}

#[test]
fn rejects_invalid_parameter_modifiers() {
  // TypeScript main: tsc/internal/parser/parser.go (nextTokenIsOnSameLineAndCanFollowModifier) and
  // the grammar checks in tsc/internal/checker/grammarchecks.go (checkGrammarModifiers): repeated
  // or misordered modifiers, `static`, and parameter properties with binding patterns.
  for source in [
    "function f(public) {}",
    "function f(public\na) {}",
    "function f(public public a) {}",
    "function f(readonly public a) {}",
    "function f(readonly\na) {}",
    "function f(static a) {}",
    "function f(public static a) {}",
    "function f(public {a}) {}",
    "function f(public [a]) {}",
    "function f(public if) {}",
    // Escaped spellings are not modifiers.
    "function f(read\\u006fnly a) {}",
  ] {
    let arena = Bump::new();
    let error = parse_ts(source, &arena).unwrap_err();
    assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
  }
  // Without a following name, `readonly` and `override` are ordinary parameter names.
  let arena = Bump::new();
  assert!(parse_ts("function f(readonly, override) {}", &arena).is_ok());
}

#[test]
fn modifiers_in_parentheses_that_are_not_arrow_parameters() {
  // TypeScript main parser.go (nextIsParenthesizedArrowFunctionExpression) does not treat
  // `(modifier as …` as an arrow function (microsoft/TypeScript#44466), so `public` is parsed
  // as an expression and is a strict-mode reserved word (binder.go checkContextualIdentifier).
  // JavaScript mode rejects parameter modifiers, which are TypeScript-only syntax.
  let arena = Bump::new();
  let source = "var a = (public as T);";
  let error = parse_ts(source, &arena).unwrap_err();
  assert_eq!(
    (error.offset, error.kind),
    (
      9,
      ParseErrorKind::ReservedWordAsIdentifier {
        name: "public".to_owned()
      }
    )
  );
  // The same exception applies after a comma inside the parentheses.
  let error = parse_ts("var a = (b, public as T);", &arena).unwrap_err();
  assert_eq!(
    (error.offset, error.kind),
    (
      12,
      ParseErrorKind::ReservedWordAsIdentifier {
        name: "public".to_owned()
      }
    )
  );
  // `readonly` is not reserved: `(readonly)` is an ordinary parenthesized identifier.
  parse_ts("var a = (readonly);", &arena).unwrap();
  parse_ts("var a = (b, readonly);", &arena).unwrap();
  // Only a comma list directly inside `(` can be arrow parameters; a condition cannot.
  let error = parse_ts("if (a, readonly b) {}", &arena).unwrap_err();
  assert!(error.kind.is_syntax_error(), "{error}");
  assert_eq!(error.offset, 16);
  for source in [
    "var f = (public a) => 1;",
    "var f = (readonly a) => 1;",
    "var f = (b, public a) => 1;",
    "var f = (b, readonly a) => 1;",
  ] {
    let error = parse_js(source, &arena).unwrap_err();
    assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
    assert_eq!(error.offset, source.find(" a)").unwrap() + 1, "{source:?}");
  }
}
