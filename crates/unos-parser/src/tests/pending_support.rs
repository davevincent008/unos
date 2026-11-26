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
fn string_surrogate_escape() {
  // Stage 3: JavaScript string values contain UTF-16 code units, including lone surrogates.
  let prefix = "function f() { return ";
  let source = format!(r"{prefix}'\uD800'; }}");
  assert_current_error(
    &source,
    prefix.len() + 1,
    UnsupportedSyntax::SurrogateEscape,
  );
}

#[test]
fn string_non_escape_character() {
  // Stage 3: NonEscapeCharacter permits \q and produces the string value "q".
  let prefix = "function f() { return ";
  let source = format!(r"{prefix}'\q'; }}");
  assert_current_error(&source, prefix.len() + 1, UnsupportedSyntax::Escape('q'));
}

#[test]
fn string_braced_unicode_escape() {
  // Stage 3: `\u{...}` is a valid string escape, not a malformed `\uXXXX`.
  let prefix = "function f() { return ";
  for literal in [r"'\u{41}'", r"'a\u{1F600}'"] {
    let source = format!("{prefix}{literal}; }}");
    assert_current_error(
      &source,
      prefix.len() + literal.find('\\').unwrap(),
      UnsupportedSyntax::BracedUnicodeEscape,
    );
  }
}

#[test]
fn string_line_continuation() {
  // Stage 3: a backslash before a line terminator contributes nothing to the value.
  let prefix = "function f() { return 'a";
  for newline in ["\n", "\r", "\r\n", "\u{2028}", "\u{2029}"] {
    assert_current_error(
      &format!("{prefix}\\{newline}b'; }}"),
      prefix.len(),
      UnsupportedSyntax::LineContinuation,
    );
  }
}

#[test]
fn other_numeric_literal_forms() {
  // ES2026 §12.9.3: decimals, exponents, BigInt, separators and radix prefixes.
  let prefix = "var x = ";
  for (literal, suffix) in [
    (".5", "."),
    ("1.5", "."),
    ("1e3", "e"),
    ("10n", "n"),
    ("1_000", "_"),
    ("0x1F", "x"),
    ("0o17", "o"),
    ("0b10", "b"),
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
fn assignment_and_arrow_operators() {
  // Not yet scheduled: these operators are valid after an identifier operand.
  // The lexer keeps each one as a single longest-match token.
  use TokenKind::{
    AmpersandAmpersandEqual, AmpersandEqual, Arrow, CaretEqual, Equal, MinusEqual, PercentEqual,
    PipeEqual, PipePipeEqual, PlusEqual, QuestionQuestionEqual, SlashEqual, StarEqual,
    StarStarEqual,
  };
  let prefix = "function f(a) { return ";
  for (expression, operator) in [
    ("a = 1", Equal),
    ("a += 1", PlusEqual),
    ("a -= 1", MinusEqual),
    ("a *= 1", StarEqual),
    ("a /= 1", SlashEqual),
    ("a **= 1", StarStarEqual),
    ("a %= 1", PercentEqual),
    ("a &= 1", AmpersandEqual),
    ("a ^= 1", CaretEqual),
    ("a |= 1", PipeEqual),
    ("a &&= 1", AmpersandAmpersandEqual),
    ("a ||= 1", PipePipeEqual),
    ("a ??= 1", QuestionQuestionEqual),
    ("a => a", Arrow),
  ] {
    assert_current_error(
      &format!("{prefix}{expression}; }}"),
      prefix.len() + 2,
      UnsupportedSyntax::Operator(operator),
    );
  }
}

#[test]
fn comma_expression_in_a_parenthesized_initializer() {
  // ES2026 §13.16. Parentheses allow a comma expression inside one initializer.
  let prefix = "var a = (1";
  assert_current_error(
    &format!("{prefix}, 2), b;"),
    prefix.len(),
    UnsupportedSyntax::ExpressionContinuation(TokenKind::Comma),
  );
}

#[test]
fn comma_expressions() {
  // ES2026 §13.16 comma operator; commas inside Arguments separate arguments instead.
  for source in ["function f(a, b) { return a, b; }", "var a = b[c, d];"] {
    assert_current_error(
      source,
      source.rfind(',').unwrap(),
      UnsupportedSyntax::ExpressionContinuation(TokenKind::Comma),
    );
  }
}

#[test]
fn expression_starts() {
  // ES2026 §13.2 PrimaryExpression and §13.5 UnaryExpression. Each keyword or
  // punctuator below starts a valid expression in a Script.
  use TokenKind::{Delete, Function, Import, LBrace, New, Slash, SlashEqual, Typeof, Void};
  let prefix = "var a = ";
  for (expression, kind) in [
    ("new B", New),
    ("typeof b", Typeof),
    ("void 0", Void),
    ("delete b", Delete),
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
fn assignment_in_an_initializer() {
  // ES2026 §14.3.2 and §13.15. Initializer : = AssignmentExpression, which may itself be
  // `LeftHandSideExpression AssignmentOperator AssignmentExpression`. `/=` is one
  // DivPunctuator (§12.8); `var a = b /= c;` used to report ExpectedExpression at its `=`.
  // Line breaks around `/=` do not insert a semicolon:
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/expressions/compound-assignment/div-whitespace.js
  let prefix = "var a = b ";
  for (suffix, operator) in [("= 1;", TokenKind::Equal), ("/= c;", TokenKind::SlashEqual)] {
    assert_current_error(
      &format!("{prefix}{suffix}"),
      prefix.len(),
      UnsupportedSyntax::Operator(operator),
    );
  }
  let source = "var a = b\n/=\nc;";
  assert_current_error(
    source,
    at(source, "/="),
    UnsupportedSyntax::Operator(TokenKind::SlashEqual),
  );
}

#[test]
fn continuations_after_a_line_break_do_not_insert_semicolons() {
  // ES2026 §12.10.1 rule 1 applies only to a token that no production allows. A `,` on the
  // next line continues the expression (calls after a line break are covered by the
  // member and call tests).
  let source = "function f(a) { return a\n, a; }";
  assert_current_error(
    source,
    at(source, ","),
    UnsupportedSyntax::ExpressionContinuation(TokenKind::Comma),
  );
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
fn annex_b_leading_zero_literals() {
  // Stage 19: valid only in the applicable non-strict Annex B context.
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
  // Without a preceding line break, `-->` is `--` followed by `>`.
  let source = "var a = b-->c;";
  assert_current_error(source, at(source, ">"), UnsupportedSyntax::Character('>'));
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
fn relational_shift_conditional_and_unary_operators() {
  // ES2026 §13.3, §13.5, §13.9, §13.10 and §13.14. `<` is ambiguous with type arguments in TypeScript and `>` needs
  // rescanning there, so neither is scanned yet.
  for (source, needle) in [
    ("var a = b < c;", '<'),
    ("var a = b >= c;", '>'),
    ("var a = b << c;", '<'),
    ("var a = b >>> c;", '>'),
    ("var a = b ? c : d;", '?'),
    ("var a = b?.c;", '?'),
    ("var a = !b;", '!'),
    ("var a = b && ~c;", '~'),
  ] {
    assert_current_error(
      source,
      source.find(needle).unwrap(),
      UnsupportedSyntax::Character(needle),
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
    ("var a = b?.c;", "?", UnsupportedSyntax::Character('?')),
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
  // - ES2026 §14.3.1 LexicalDeclaration and the §14.5 lookahead `let [`; a line break after
  //   `let` does not end the declaration.
  // - ES2026 §14.13 LabelledStatement; the label and `:` may be separated by a line break.
  // - ES2026 §11.2.1 Use Strict Directive in sloppy Script code and function bodies.
  // - ES2026 §14.2 Block containing a function declaration (§14.2.1, Annex B.3.2).
  // - ES2026 §15.8 `async function` declarations.
  use UnsupportedSyntax::{
    LabelledStatement, LexicalDeclaration, Statement, TopLevelStatement, UseStrictDirective,
  };
  for (source, offset, syntax) in [
    ("let x;", 0, LexicalDeclaration),
    ("let [a] = b;", 0, LexicalDeclaration),
    ("let {a} = b;", 0, LexicalDeclaration),
    ("let\nx = 1;", 0, LexicalDeclaration),
    ("{ let x; }", 2, LexicalDeclaration),
    ("a: b;", 1, LabelledStatement),
    ("a\n: b;", 2, LabelledStatement),
    ("function f() { a: b; }", 16, LabelledStatement),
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
    ("if (a) {}", 0, TopLevelStatement),
    ("function f() { for (;;) {} }", 15, Statement),
  ] {
    assert_current_error(source, offset, syntax);
  }
}
