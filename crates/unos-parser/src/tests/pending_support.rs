//! Valid ECMAScript forms that this parser does not yet support.
//!
//! These are active regressions for current diagnostics, not conformance passes.
//! Every case must report `ParseErrorKind::Unsupported`: a valid input may never be
//! reported as a syntax error. Move each case to positive syntax/value tests when its
//! target stage lands.

use super::parse_js;
use crate::{
  Language, ParseErrorKind, ParseOptions, SourceType, TokenKind, UnsupportedSyntax,
  parse_with_options,
};
use bumpalo::Bump;

fn assert_current_error(source: &str, offset: usize, syntax: UnsupportedSyntax) {
  let arena = Bump::new();
  let Err(error) = parse_js(source, &arena) else {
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

/// `source` 中第一次出现 `needle` 的字节偏移。
fn at(source: &str, needle: &str) -> usize {
  source
    .find(needle)
    .unwrap_or_else(|| panic!("{needle:?} not in {source:?}"))
}

#[test]
fn string_lone_surrogate_escape() {
  // ES2026 §12.9.4.2 SV: string values are UTF-16 code units, so lone surrogates are
  // valid. The UTF-8 string pool cannot represent them yet; surrogate pairs are supported.
  let prefix = "function f() { return ";
  for (literal, backslash) in [
    (r"'\uD800'", 1),
    (r"'\u{DC00}'", 1),
    (r"'\uDE00\uD83D'", 1),
    (r"'a\uD83Dx'", 2),
    (r"'\uD83DA'", 1),
  ] {
    let source = format!("{prefix}{literal}; }}");
    assert_current_error(
      &source,
      prefix.len() + backslash,
      UnsupportedSyntax::SurrogateEscape,
    );
  }
}

#[test]
fn string_legacy_octal_escape() {
  // ES2026 §12.9.4 LegacyOctalEscapeSequence and NonOctalDecimalEscapeSequence are valid
  // in non-strict code; strict code (§12.9.4.1) and tsc (TS1487, TS1488) reject them.
  // They wait for the directive prologue.
  let prefix = "var a = ";
  for (literal, digit) in [
    (r"'\1'", '1'),
    (r"'\00'", '0'),
    (r"'\08'", '0'),
    (r"'\8'", '8'),
  ] {
    let source = format!("{prefix}{literal};");
    assert_current_error(
      &source,
      prefix.len() + 1,
      UnsupportedSyntax::LegacyOctalEscape(digit),
    );
  }
}

#[test]
fn bigint_literals() {
  // ES2026 §12.9.3 BigIntLiteralSuffix: `n` after an integer form. The BigInt value
  // representation is not decided yet.
  let prefix = "var x = ";
  for (literal, suffix) in [
    ("10n", "n"),
    ("0n", "n"),
    ("1_0n", "n"),
    ("0x1Fn", "n"),
    ("0o17n", "n"),
    ("0b10n", "n"),
  ] {
    let source = format!("{prefix}{literal};");
    assert_current_error(
      &source,
      prefix.len() + at(literal, suffix),
      UnsupportedSyntax::NumericLiteral,
    );
  }
}

#[test]
fn expression_starts() {
  // ES2026 §13.2 PrimaryExpression. Each keyword or punctuator below starts a
  // valid expression in a Script.
  use TokenKind::{Function, Import, LBrace, New, Slash, SlashEqual};
  let prefix = "var a = ";
  for (expression, kind) in [
    ("new B", New),
    ("function () {}", Function),
    ("import('m')", Import),
    ("{}", LBrace),
    ("/x/", Slash),
    // ES2026 §12.9.5: RegularExpressionFirstChar may be `=`, so `/=/` is a regular expression.
    ("/=/", SlashEqual),
  ] {
    assert_current_error(
      &format!("{prefix}{expression};"),
      prefix.len(),
      UnsupportedSyntax::ExpressionStart(kind),
    );
  }
  assert_current_error(
    "var a = class {};",
    prefix.len(),
    UnsupportedSyntax::ExpressionStart(TokenKind::Class),
  );
  // ES2026 §12: the operand after a binary `/` is read with InputElementRegExp.
  let source = "var a = b / /=/;";
  assert_current_error(
    source,
    source.rfind("/=").unwrap(),
    UnsupportedSyntax::ExpressionStart(SlashEqual),
  );
}

#[test]
fn arrow_functions() {
  // ES2026 §15.3 ArrowFunction with an empty parameter list.
  let source = "var a = () => 1;";
  assert_current_error(source, at(source, ")"), UnsupportedSyntax::ArrowFunction);
  // A single identifier parameter: `=>` follows a complete operand.
  let source = "function f(a) { return a => a; }";
  assert_current_error(
    source,
    at(source, "=>"),
    UnsupportedSyntax::Operator(TokenKind::Arrow),
  );
}

#[test]
fn async_function_expressions() {
  // ES2026 §15.8 AsyncFunctionExpression and §15.6 AsyncGeneratorExpression are
  // PrimaryExpressions (§13.2), so they may also be operands. `++async function(){}.x`
  // has a member expression as its operand.
  for source in [
    "var a = async function () {};",
    "var a = async function* () {};",
    "var a = 1, b = async function f() {};",
    "var a = async/* 注释 */function () {};",
    "var a = (async function () {});",
    "function f() { return async function () {}; }",
    "var a = 1 + async function () {};",
    "var a = -async function () {};",
    "var a = ++async function () {}.x;",
  ] {
    assert_current_error(
      source,
      source.rfind("function").unwrap(),
      UnsupportedSyntax::AsyncFunction,
    );
  }
}

#[test]
fn async_function_after_a_deep_right_spine() {
  let prefix = format!("var a = {}async ", "1 ** ".repeat(200));
  assert_current_error(
    &format!("{prefix}function () {{}};"),
    prefix.len(),
    UnsupportedSyntax::AsyncFunction,
  );
}

#[test]
fn async_arrow_functions() {
  // ES2026 §15.9 AsyncArrowFunction with an AsyncArrowBindingIdentifier. `yield` is a
  // valid binding name in non-strict code outside generators (§13.1.1).
  for (prefix, suffix) in [
    ("var a = async ", "x => x;"),
    ("var a = 1, b = async ", "x => x;"),
    ("var a = async/* 注释 */", "x/**/=> x;"),
    ("var a = (async ", "x => x);"),
    ("function f() { return async ", "x => x; }"),
    ("var a = async ", "async => async;"),
    ("var a = async ", "yield => 1;"),
    // ES2026 §14.6、§14.7.2、§14.7.3：`( Expression )` 中的 Expression 包含 AsyncArrowFunction。
    ("if (async ", "x => x) {}"),
    ("while (async ", "x => x) {}"),
    ("do {} while (async ", "x => x)"),
    ("var a = async ", r"\u0061 => 1;"),
  ] {
    assert_current_error(
      &format!("{prefix}{suffix}"),
      prefix.len(),
      UnsupportedSyntax::ArrowFunction,
    );
  }
  // CoverCallExpressionAndAsyncArrowHead parses as a call until `=>`.
  for source in ["var a = async (x) => x;", "var a = async () => 1;"] {
    assert_current_error(
      source,
      at(source, "=>"),
      UnsupportedSyntax::Operator(TokenKind::Arrow),
    );
  }
}

#[test]
fn generator_and_parameter_forms() {
  // ES2026 §15.1 FormalParameters (trailing comma, initializers, patterns) and
  // §15.5 GeneratorDeclaration.
  for (source, needle, syntax) in [
    (
      "function* g() {}",
      "*",
      UnsupportedSyntax::GeneratorDeclaration,
    ),
    (
      "function f(a,) {}",
      ")",
      UnsupportedSyntax::Parameter(TokenKind::RParen),
    ),
    (
      "function f(a = 1) {}",
      "=",
      UnsupportedSyntax::Parameter(TokenKind::Equal),
    ),
    ("function f({a}) {}", "{", UnsupportedSyntax::BindingPattern),
  ] {
    assert_current_error(source, at(source, needle), syntax);
  }
}

#[test]
fn binding_patterns_in_var_declarations() {
  // ES2026 §14.3.2: VariableDeclaration : BindingPattern Initializer.
  assert_current_error("var {a} = b;", 4, UnsupportedSyntax::BindingPattern);
  assert_current_error("var [a] = b;", 4, UnsupportedSyntax::BindingPattern);
}

#[test]
fn this_expression() {
  // Stage 7: raw `this` is a primary expression, not an identifier reference.
  // Escaped `this` and binding names spelled `this` remain invalid.
  let prefix = "function f() { return ";
  assert_current_error(
    &format!("{prefix}this; }}"),
    prefix.len(),
    UnsupportedSyntax::ExpressionStart(TokenKind::This),
  );
}

#[test]
fn legacy_leading_zero_literals() {
  // ES2026 §12.9.3 LegacyOctalIntegerLiteral / NonOctalDecimalIntegerLiteral: valid only in
  // non-strict code (§12.9.3.1).
  // The current JavaScript subset rejects these forms.
  let prefix = "function f() { return ";
  for literal in ["00", "0123", "08"] {
    assert_current_error(
      &format!("{prefix}{literal}; }}"),
      prefix.len() + 1,
      UnsupportedSyntax::LeadingZeroLiteral,
    );
  }
}

#[test]
fn annex_b_html_close_comments() {
  // ES2026 Annex B.1.1 SingleLineHTMLCloseComment and MultiLineComment HTMLCloseComment.
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/annexB/language/comments/single-line-html-close.js
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/annexB/language/comments/multi-line-html-close.js
  for source in [
    "function f(\n--> c\n){}",
    "var a\n-->x",
    "var a = b\r\n  --> x",
    "var a = 1/*\n*/--> x\n;",
    "var a\n/* 1 */ /* 2 */-->",
  ] {
    assert_current_error(
      source,
      at(source, "-->"),
      UnsupportedSyntax::HtmlLikeComment,
    );
  }
  // Without a preceding line break, `-->` is `--` followed by `>`; relational_and_shift.rs parses it.
}

#[test]
fn annex_b_html_open_comments() {
  // ES2026 Annex B.1.1 SingleLineHTMLOpenComment: `<!--` anywhere in Script code.
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/annexB/language/comments/single-line-html-open.js
  for source in ["var a = 1; <!-- x", "var a = b <!-- c\n;", "<!--\nvar a;"] {
    assert_current_error(
      source,
      at(source, "<!--"),
      UnsupportedSyntax::HtmlLikeComment,
    );
  }
}

#[test]
fn html_close_comments_only_in_javascript_scripts() {
  // ES2026 §12.4 and Annex B.1.1: not available when parsing Module code.
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/module-code/comment-single-line-html-close.js
  // TypeScript main: tsc/internal/scanner/scanner.go (Scan) has no HTML-like comments.
  let source = "function f(\n--> c\n){}";
  for (language, source_type) in [
    (Language::JavaScript, SourceType::Module),
    (Language::TypeScript, SourceType::Script),
    (Language::TypeScript, SourceType::Module),
  ] {
    let options = ParseOptions {
      language,
      source_type,
      ..ParseOptions::default()
    };
    let arena = Bump::new();
    let error = parse_with_options(source, &arena, options).unwrap_err();
    assert_eq!(error.offset, at(source, "--"));
    assert_eq!(
      error.kind,
      ParseErrorKind::UnexpectedToken {
        expected: TokenKind::Ident,
        found: TokenKind::MinusMinus,
      }
    );
  }
}

#[test]
fn typescript_non_null_assertion() {
  // TypeScript main tsc/internal/parser/parser.go (parseMemberExpressionRest):
  // `!` after a member expression on the same line is a NonNullExpression.
  let options = ParseOptions {
    language: Language::TypeScript,
    ..ParseOptions::default()
  };
  for source in [
    "var a = b!;",
    "var a = b!.c;",
    "var a = b.c!(d);",
    "b! = c;",
  ] {
    let arena = Bump::new();
    let error = parse_with_options(source, &arena, options).unwrap_err();
    assert_eq!(
      (error.offset, error.kind),
      (
        source.find('!').unwrap(),
        ParseErrorKind::Unsupported(UnsupportedSyntax::Operator(TokenKind::Bang))
      ),
      "{source:?}"
    );
  }
}

#[test]
fn bracket_and_spread_forms_next_to_member_access() {
  // ES2026 §13.2.4 ArrayLiteral, §14.3.3 ArrayBindingPattern, §15.1 FormalParameters with a
  // pattern, and §13.3 Arguments / ArrayLiteral with `...`. `[` and `.` are now tokens, so each
  // form must still be reported as unsupported rather than as a syntax error.
  for (source, needle, syntax) in [
    (
      "var a = [1];",
      "[",
      UnsupportedSyntax::ExpressionStart(TokenKind::LBracket),
    ),
    (
      "var a = b + [c];",
      "[",
      UnsupportedSyntax::ExpressionStart(TokenKind::LBracket),
    ),
    ("function f([a]) {}", "[", UnsupportedSyntax::BindingPattern),
    ("var a = f(...b);", "...", UnsupportedSyntax::Character('.')),
    (
      "var a = b?.c;",
      "?.",
      UnsupportedSyntax::Operator(TokenKind::QuestionDot),
    ),
    ("var a = b.#c;", "#", UnsupportedSyntax::Character('#')),
    // ASI ends the second line before `[d]`, which starts an array destructuring assignment.
    (
      "var a = b\n[c];\n[d] = e;",
      "\n[d",
      UnsupportedSyntax::ExpressionStart(TokenKind::LBracket),
    ),
  ] {
    let offset = at(source, needle) + usize::from(needle.starts_with('\n'));
    assert_current_error(source, offset, syntax);
  }
}

#[test]
fn statements_after_a_postfix_update_and_a_line_break() {
  // ES2026 §12.10.1 rule 1 and §13.4: `a++[b]` is not valid, so the token after the line
  // break is offending and a semicolon is inserted; the next line starts an expression
  // statement with an array literal, which is not supported yet. The `(b);` and `.b;`
  // variants are covered by the statement tests.
  let prefix = "var x = a++\n";
  assert_current_error(
    &format!("{prefix}[b];"),
    prefix.len(),
    UnsupportedSyntax::ExpressionStart(TokenKind::LBracket),
  );
}

#[test]
fn statement_forms_next_to_expression_statements() {
  // Valid statements that share a prefix with an expression statement.
  // - ES2026 §14.3.1 LexicalDeclaration with a binding pattern (§14.3.3); the §14.5 lookahead
  //   `let [` and `let {` start a declaration, not an expression.
  // - ES2026 §11.2.1 Use Strict Directive in sloppy Script code and function bodies.
  // - ES2026 §14.2 Block containing a function declaration (§14.2.1, Annex B.3.2).
  // - ES2026 §15.8 `async function` declarations.
  use UnsupportedSyntax::{BindingPattern, Statement, TopLevelStatement, UseStrictDirective};
  for (source, offset, syntax) in [
    ("let [a] = b;", 4, BindingPattern),
    ("let {a} = b;", 4, BindingPattern),
    ("const [a] = b;", 6, BindingPattern),
    ("\"use strict\";", 0, UseStrictDirective),
    ("'use strict'", 0, UseStrictDirective),
    ("\"a\";\n'use strict';", 5, UseStrictDirective),
    ("function f() { \"use strict\"; }", 15, UseStrictDirective),
    ("{ function f() {} }", 2, TopLevelStatement),
    ("function f() { function g() {} }", 15, Statement),
    ("function f() { { function g() {} } }", 17, Statement),
    ("async function f() {}", 6, UnsupportedSyntax::AsyncFunction),
    ("using x = a;", 0, TopLevelStatement),
    ("await using x = a;", 0, TopLevelStatement),
  ] {
    assert_current_error(source, offset, syntax);
  }
}

#[test]
fn annex_b_function_declarations_in_if_clauses() {
  // ES2026 Annex B.3.3 FunctionDeclarations in IfStatement Statement Clauses：非严格代码中
  // `if` 的子句可以是普通函数声明（不含 generator 和 async）。严格代码中的拒绝见 control_flow.rs。
  // https://github.com/tc39/test262/tree/2e58f87d8350ad51224617a041c6e041d52f8444/test/annexB/language/statements/if
  for source in [
    "if (a) function f() {}",
    "if (a) function f() {} else b;",
    "if (a) ; else function f() {}",
    "while (a) if (b) function f() {}",
  ] {
    assert_current_error(
      source,
      at(source, "function"),
      UnsupportedSyntax::TopLevelStatement,
    );
  }
}

#[test]
fn annex_b_labelled_function_declarations() {
  // ES2026 Annex B.3.1 Labelled Function Declarations：非严格代码中，语句列表里的标签可以标记
  // 普通函数声明。它需要嵌套函数的语义。严格代码、循环体和 `if` 子句中的拒绝见 labels.rs。
  // https://github.com/tc39/test262/tree/2e58f87d8350ad51224617a041c6e041d52f8444/test/annexB/language/statements/labeled
  for source in [
    "a: function f() {}",
    "a: b: function f() {}",
    "{ a: function f() {} }",
  ] {
    assert_current_error(
      source,
      at(source, "function"),
      UnsupportedSyntax::TopLevelStatement,
    );
  }
}

#[test]
fn typescript_functions_in_statement_position() {
  // TypeScript main（`6327ae16673fe527482c24c37814a5b55162395d`）`tsc/internal/parser/parser.go`
  // 的 `parseStatement` 在任何语句位置都解析函数声明和 async 函数声明；binder 的
  // `getStrictModeBlockScopeFunctionDeclarationMessage` 没有调用方，没有语法诊断。嵌套函数尚未支持。
  let options = ParseOptions {
    language: Language::TypeScript,
    ..ParseOptions::default()
  };
  for (source, needle) in [
    ("if (a) function f() {}", "function"),
    ("while (a) function f() {}", "function"),
    ("do function f() {} while (a)", "function"),
    ("if (a) async function f() {}", "async"),
    ("if (a) const enum E {}", "const"),
    ("if (a) interface I {}", "interface"),
  ] {
    let arena = Bump::new();
    let error = parse_with_options(source, &arena, options).unwrap_err();
    assert_eq!(
      (error.offset, error.kind),
      (
        at(source, needle),
        ParseErrorKind::Unsupported(UnsupportedSyntax::TopLevelStatement)
      ),
      "{source:?}"
    );
  }
}

#[test]
fn declarations_in_case_clauses() {
  // ES2026 §14.12：CaseClause 的 StatementList 可以含函数和 class 声明，与块相同（§14.12.1、
  // Annex B.3.2 的块级函数语义）；TypeScript 的接口声明同样可以出现在子句中。尚未支持。
  for (language, source, needle) in [
    (
      Language::JavaScript,
      "switch (a) { case 1: function f() {} }",
      "function",
    ),
    (
      Language::JavaScript,
      "switch (a) { default: class C {} }",
      "class",
    ),
    (
      Language::TypeScript,
      "switch (a) { case 1: function f() {} }",
      "function",
    ),
    (
      Language::TypeScript,
      "switch (a) { default: interface I {} }",
      "interface",
    ),
  ] {
    let arena = Bump::new();
    let options = ParseOptions {
      language,
      ..ParseOptions::default()
    };
    let error = parse_with_options(source, &arena, options).unwrap_err();
    assert_eq!(
      (error.offset, error.kind),
      (
        at(source, needle),
        ParseErrorKind::Unsupported(UnsupportedSyntax::TopLevelStatement)
      ),
      "{language:?} {source:?}"
    );
  }
}

#[test]
fn typescript_assertions_in_case_tests() {
  // TypeScript main `parseCaseClause` 用 `parseExpressionAllowIn` 解析测试表达式，`as`、
  // `satisfies` 断言可以出现在 `:` 之前。类型断言尚未支持，由 `expect_after_expression` 报告。
  let options = ParseOptions {
    language: Language::TypeScript,
    ..ParseOptions::default()
  };
  for (source, needle) in [
    ("switch (a) { case b as T: }", "as T"),
    ("switch (a) { case b satisfies T: }", "satisfies"),
    ("switch (a as T) {}", "as T"),
  ] {
    let arena = Bump::new();
    let error = parse_with_options(source, &arena, options).unwrap_err();
    assert_eq!(
      (error.offset, error.kind),
      (
        at(source, needle),
        ParseErrorKind::Unsupported(UnsupportedSyntax::TypeAssertion)
      ),
      "{source:?}"
    );
  }
}

#[test]
fn catch_parameter_forms() {
  // ES2026 §14.15：CatchParameter 可以是 BindingPattern（§14.3.3）；TypeScript main
  // `parseCatchClause` 用 `parseVariableDeclaration` 解析参数，允许类型注解（`checkCatchClause`
  // 只对 `any`、`unknown` 之外的类型报 TS1196，需要类型信息）。尚未支持。
  for language in [Language::JavaScript, Language::TypeScript] {
    for (source, syntax) in [
      ("try {} catch ({a}) {}", UnsupportedSyntax::BindingPattern),
      ("try {} catch ([a]) {}", UnsupportedSyntax::BindingPattern),
    ] {
      let arena = Bump::new();
      let options = ParseOptions {
        language,
        ..ParseOptions::default()
      };
      let error = parse_with_options(source, &arena, options).unwrap_err();
      assert_eq!(
        (error.offset, error.kind),
        (14, ParseErrorKind::Unsupported(syntax)),
        "{language:?} {source:?}"
      );
    }
  }
  let arena = Bump::new();
  for source in ["try {} catch (e: unknown) {}", "try {} catch (e: any) {}"] {
    let error = parse_with_options(source, &arena, ParseOptions::default()).unwrap_err();
    assert_eq!(
      (error.offset, error.kind),
      (
        at(source, ":"),
        ParseErrorKind::Unsupported(UnsupportedSyntax::TypeAnnotation)
      ),
      "{source:?}"
    );
  }
}

#[test]
fn annex_b_var_redeclaring_catch_parameter() {
  // ES2026 §14.15.1 的 normative-optional 条款与 Annex B.3.4 VariableStatements in Catch Blocks：
  // 支持该特性的宿主（Web 浏览器）中，catch 块的 `var` 可以与 BindingIdentifier 形式的参数同名，
  // 不限严格性；VarDeclaredNames 包含内层块中的 `var`。tsc 接受，见 try_statement.rs。
  // https://github.com/tc39/test262/tree/2e58f87d8350ad51224617a041c6e041d52f8444/test/annexB/language/statements/try
  for source in [
    "try {} catch (e) { var e; }",
    "try {} catch (e) { var a, e = 1; }",
    "try {} catch (e) { { var e; } }",
    "try {} catch (e) { if (a) var e; }",
    "function f() { try {} catch (e) { var e; } }",
  ] {
    assert_current_error(
      source,
      source.rfind("e;").or_else(|| source.rfind("e =")).unwrap(),
      UnsupportedSyntax::CatchParameterVar,
    );
  }
  let module = ParseOptions {
    language: Language::JavaScript,
    source_type: SourceType::Module,
    ..ParseOptions::default()
  };
  let arena = Bump::new();
  let source = "try {} catch (e) { var e; }";
  let error = parse_with_options(source, &arena, module).unwrap_err();
  assert_eq!(
    (error.offset, error.kind),
    (
      source.rfind('e').unwrap(),
      ParseErrorKind::Unsupported(UnsupportedSyntax::CatchParameterVar)
    )
  );
}

#[test]
fn for_statement_forms_waiting_for_other_features() {
  // ES2026 Annex B.3.5 Initializers in ForIn Statement Heads：非严格代码中
  // `for (var BindingIdentifier Initializer in Expression)` 合法，严格代码与 TS 拒绝（见
  // for_statement.rs）。
  // https://github.com/tc39/test262/tree/2e58f87d8350ad51224617a041c6e041d52f8444/test/annexB/language/statements/for-in
  for source in [
    "for (var a = 0 in o) ;",
    "function f() { for (var a = b in c) ; }",
  ] {
    assert_current_error(
      source,
      at(source, "a ="),
      UnsupportedSyntax::ForInInitializer,
    );
  }
  // ES2026 §14.7.5 ForBinding 的 BindingPattern 与 ForDeclaration 的解构（§14.3.3）。
  for source in [
    "for (var [a] of b) ;",
    "for (let {a} in b) ;",
    "for (const [a] = b;;) ;",
  ] {
    assert_current_error(
      source,
      source.find(['[', '{']).unwrap(),
      UnsupportedSyntax::BindingPattern,
    );
  }
  let arena = Bump::new();
  // `for await` 在 Module 顶层合法（ES2026 §14.7.5 `[+Await]`、§16.2 Module 顶层是 await 上下文）；
  // tsc 的 TS1431/TS1432 取决于文件是否为模块与 `module`/`target` 选项。
  let module = ParseOptions {
    language: Language::JavaScript,
    source_type: SourceType::Module,
    ..ParseOptions::default()
  };
  for options in [module, ParseOptions::default()] {
    let error = parse_with_options("for await (x of xs) ;", &arena, options).unwrap_err();
    assert_eq!(
      (error.offset, error.kind),
      (4, ParseErrorKind::Unsupported(UnsupportedSyntax::ForAwait)),
      "{options:?}"
    );
  }
  // TypeScript 的 `using` 声明（tsc `parseForOrForInOrForOfStatement` 的
  // `nextTokenIsBindingIdentifierOrStartOfDestructuringOnSameLineDisallowOf`）。
  for source in ["for (using x of xs) ;", "for (using x = a;;) ;"] {
    let error = parse_with_options(source, &arena, ParseOptions::default()).unwrap_err();
    assert_eq!(
      (error.offset, error.kind),
      (
        5,
        ParseErrorKind::Unsupported(UnsupportedSyntax::TopLevelStatement)
      ),
      "{source:?}"
    );
  }
}
