use super::parse_js;

mod nulls {
  use crate::parser::{ParseErrorKind, parse};
  use bumpalo::Bump;

  fn assert_reserved_null_error(source: &str, expected_offset: usize) {
    let arena = Bump::new();

    let Err(error) = parse(source, &arena) else {
      panic!("expected a reserved-word error for {source:?}");
    };

    assert_eq!(error.offset, expected_offset, "{source:?}");
    assert_eq!(
      error.kind,
      ParseErrorKind::ReservedWordAsIdentifier {
        name: "null".to_owned(),
      },
      "{source:?}"
    );
  }

  #[test]
  fn rejects_null_as_a_binding_name() {
    for (prefix, suffix) in [
      ("function ", "() {}"),
      ("function f(", ") {}"),
      ("function f() { var ", " = 1; }"),
    ] {
      let source = format!("{prefix}null{suffix}");
      assert_reserved_null_error(&source, prefix.len());
    }
  }

  #[test]
  fn rejects_escaped_null_as_an_identifier() {
    // 提取 Test262 的测试意图，用现有 lexer 支持的 \uXXXX
    // 拼写构造最小 Rust 用例；不直接执行上游 fixture。
    // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/literals/null/null-with-unicode.js
    for name in [
      r"\u006eull",
      r"n\u0075ll",
      r"nu\u006cl",
      r"nul\u006c",
      r"\u006e\u0075\u006c\u006c",
    ] {
      for (prefix, suffix) in [
        ("function ", "() {}"),
        ("function f(", ") {}"),
        ("function f() { var ", " = 1; }"),
        ("function f() { return ", "; }"),
      ] {
        let source = format!("{prefix}{name}{suffix}");
        assert_reserved_null_error(&source, prefix.len());
      }
    }
  }
}

#[test]
fn rejects_boolean_spellings_as_identifiers() {
  use crate::parser::{ParseErrorKind, parse};
  use bumpalo::Bump;

  for (prefix, raw, suffix, name) in [
    ("function ", "true", "() {}", "true"),
    ("function f(", "false", ") {}", "false"),
    ("function f() { var ", "false", " = 1; }", "false"),
    ("function f() { return ", r"tr\u0075e", "; }", "true"),
  ] {
    let source = format!("{prefix}{raw}{suffix}");
    let arena = Bump::new();
    let Err(error) = parse(&source, &arena) else {
      panic!("expected a reserved-word error for {source:?}");
    };
    assert_eq!(error.offset, prefix.len(), "{source:?}");
    assert_eq!(
      error.kind,
      ParseErrorKind::ReservedWordAsIdentifier {
        name: name.to_owned(),
      },
      "{source:?}"
    );
  }
}

// ES2026 §12.7.2、§13.1.1：独立列出预期，避免实现词表漏词时测试也漏掉。
pub(super) const UNCONDITIONAL_RESERVED_WORDS: &str = "break case catch class const continue debugger default delete do else enum \
   export extends false finally for function if import in instanceof new null return \
   super switch this throw true try typeof var void while with";

#[test]
fn reserved_words_cannot_be_binding_names() {
  for name in UNCONDITIONAL_RESERVED_WORDS.split_whitespace() {
    let escaped = format!(r"\u{:04X}{}", name.as_bytes()[0], &name[1..]);
    let braced = format!(r"\u{{{:X}}}{}", name.as_bytes()[0], &name[1..]);

    for raw in [name, escaped.as_str(), braced.as_str()] {
      for (prefix, suffix) in [
        ("var ", " = 1;"),
        ("/*中文*/var ", " = 1;"),
        ("function ", "() {}"),
        ("function f(", ") {}"),
        ("function f() { var ", " = 1; }"),
      ] {
        let source = format!("{prefix}{raw}{suffix}");
        for language in [crate::Language::JavaScript, crate::Language::TypeScript] {
          let options = crate::ParseOptions {
            language,
            ..crate::ParseOptions::default()
          };
          let arena = bumpalo::Bump::new();
          let Err(error) = crate::parse_with_options(&source, &arena, options) else {
            panic!("accepted {source}");
          };
          // TypeScript accepts an unescaped `this` parameter (tsc/internal/parser/parser.go,
          // parseParameter); it is not supported yet.
          let expected = if language == crate::Language::TypeScript
            && raw == "this"
            && prefix == "function f("
          {
            crate::ParseErrorKind::Unsupported(crate::UnsupportedSyntax::Parameter(
              crate::TokenKind::This,
            ))
          } else {
            crate::ParseErrorKind::ReservedWordAsIdentifier {
              name: name.to_owned(),
            }
          };
          assert_eq!(
            (error.offset, error.kind),
            (prefix.len(), expected),
            "{source} {language:?}"
          );
        }
      }
    }
  }
}

#[test]
fn escaped_reserved_words_cannot_be_identifier_references() {
  let prefix = "function f() { return ";
  for name in UNCONDITIONAL_RESERVED_WORDS.split_whitespace() {
    let escaped = format!(r"\u{:04X}{}", name.as_bytes()[0], &name[1..]);
    let braced = format!(r"\u{{{:X}}}{}", name.as_bytes()[0], &name[1..]);
    for raw in [escaped, braced] {
      let source = format!("{prefix}{raw}; }}");
      let arena = bumpalo::Bump::new();
      let Err(error) = crate::parse(&source, &arena) else {
        panic!("accepted {source}");
      };
      assert_eq!(error.offset, prefix.len(), "{source}");
      assert_eq!(
        error.kind,
        crate::ParseErrorKind::ReservedWordAsIdentifier {
          name: name.to_owned()
        },
        "{source}"
      );
    }
  }
}

#[test]
fn strict_identifier_rules_differ_by_language() {
  use crate::ast::NodeData;
  use crate::{Language, ParseError, ParseErrorKind, ParseOptions, parse_with_options};
  use bumpalo::Bump;

  // Release comparison with f9aa916 on arm64, Rust 1.100.0. Build with
  // `cargo build --offline --release --locked -p unos-parser` and follow the
  // rustc link command in expressions.rs. Time only parse_with_options on
  // "var a = b + c * d;\n".repeat(20_000) with an explicit language and fresh arena.
  // Five warmups and 30 samples per run, median of 11 interleaved run medians:
  // JS 4.184 → 4.235 ms, TS 4.148 → 4.193 ms. Differences were within run variation.
  // ES2026 §13.1.1. TypeScript main: tsc/internal/binder/binder.go
  // (checkContextualIdentifier) and tsc/testdata/baselines/reference/compiler/strictModeReservedWord.errors.txt.
  let typescript = ParseOptions {
    language: Language::TypeScript,
    ..ParseOptions::default()
  };
  for (prefix, raw, suffix, name) in [
    ("var x = ++", "interface", ";", "interface"),
    ("var x = (", "package", ")++;", "package"),
    ("var α = --", r"\u0069nterface", ";", "interface"),
    ("var ", "interface", " = 1;", "interface"),
  ] {
    let source = format!("{prefix}{raw}{suffix}");
    let arena = Bump::new();
    let ast = parse_js(&source, &arena).unwrap_or_else(|error| panic!("{source:?}: {error}"));
    let has_identifier = ast
      .node_data()
      .iter()
      .any(|node| matches!(node, NodeData::Identifier { text } if ast.text(*text) == name));
    assert!(has_identifier, "{source:?}");
    assert_eq!(
      parse_with_options(&source, &arena, typescript).unwrap_err(),
      ParseError {
        offset: prefix.len(),
        kind: ParseErrorKind::ReservedWordAsIdentifier {
          name: name.to_owned(),
        },
      },
      "{source:?}"
    );
  }
}

#[test]
fn rejects_invalid_javascript_update_targets() {
  // ES2026 §8.6.4 and §13.4.1. A group delegates target validation to its contents.
  for (expression, offset) in [
    ("++2", 0),
    ("1++", 1),
    ("1+++2", 1),
    ("++(-a)", 0),
    ("(a + b)++", 7),
    ("++a++", 0),
    ("(++a)++", 5),
    ("((α + β))++", 11),
    ("--2", 0),
    ("1--", 1),
    ("1--2", 1),
    ("(a + b)--", 7),
    ("++a--", 0),
    ("--a++", 0),
    // §13.4: `(` continues only the inner operand; the outer target is still not simple.
    ("++-1(0)", 0),
    ("++ ++a(0)", 0),
    ("(++2)(0)", 1),
  ] {
    let prefix = "var x = ";
    let source = format!("{prefix}{expression};");
    let arena = bumpalo::Bump::new();
    let error = parse_js(&source, &arena).unwrap_err();
    assert_eq!(error.offset, prefix.len() + offset, "{source:?}");
    assert_eq!(
      error.kind,
      crate::ParseErrorKind::InvalidUpdateTarget,
      "{source:?}"
    );
  }
}

#[test]
fn accepts_eval_and_arguments_updates_in_non_strict_javascript() {
  // ES2026 §8.6.4 restricts these identifier targets in strict code.
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/expressions/postfix-increment/eval-nostrict.js
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/expressions/prefix-decrement/eval-nostrict.js
  let arena = bumpalo::Bump::new();
  parse_js("var x = ++eval; var y = arguments++;", &arena).unwrap();
  parse_js("var x = --eval; var y = arguments--;", &arena).unwrap();
}

mod module_code {
  use crate::{
    Language, ParseError, ParseErrorKind, ParseOptions, SourceType, TokenKind, UnsupportedSyntax,
    parse_with_options,
  };
  use bumpalo::Bump;

  fn options(language: Language, source_type: SourceType) -> ParseOptions {
    ParseOptions {
      language,
      source_type,
      ..ParseOptions::default()
    }
  }

  fn parse_error(source: &str, options: ParseOptions) -> ParseError {
    let arena = Bump::new();
    let Err(error) = parse_with_options(source, &arena, options) else {
      panic!("accepted {source:?} with {options:?}");
    };
    error
  }

  fn assert_parses(source: &str, options: ParseOptions) {
    let arena = Bump::new();
    if let Err(error) = parse_with_options(source, &arena, options) {
      panic!("{source:?} with {options:?}: {error}");
    }
  }

  fn reserved(name: &str) -> ParseErrorKind {
    ParseErrorKind::ReservedWordAsIdentifier {
      name: name.to_owned(),
    }
  }

  #[test]
  fn module_code_is_strict_and_reserves_await() {
    // ES2026 §11.2.2: Module code is always strict mode code. §13.1.1: `await` cannot be an
    // identifier when the goal symbol is Module, and strict mode reserves `yield` and the
    // FutureReservedWords. §8.6.4 and §13.4.1: `eval` and `arguments` are not simple update
    // targets in strict code, even when parenthesized.
    // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/reserved-words/await-module.js
    // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/module-code/early-strict-mode.js
    // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/expressions/postfix-increment/eval.js
    let module = options(Language::JavaScript, SourceType::Module);
    let script = options(Language::JavaScript, SourceType::Script);
    let restricted_update = |name: &str| ParseErrorKind::RestrictedUpdateIdentifier {
      name: name.to_owned(),
    };
    for (source, offset, kind) in [
      ("var await;", 4, reserved("await")),
      (r"var aw\u0061it;", 4, reserved("await")),
      ("function await() {}", 9, reserved("await")),
      ("function f(await) {}", 11, reserved("await")),
      ("function f() { var await; }", 19, reserved("await")),
      ("function f() { return await; }", 22, reserved("await")),
      ("var public;", 4, reserved("public")),
      ("var yield;", 4, reserved("yield")),
      (
        "var eval;",
        4,
        ParseErrorKind::RestrictedBindingIdentifier {
          name: "eval".to_owned(),
        },
      ),
      ("var x = eval++;", 8, restricted_update("eval")),
      ("var x = ++(arguments);", 11, restricted_update("arguments")),
      (
        "function f() { return --eval; }",
        24,
        restricted_update("eval"),
      ),
    ] {
      let error = parse_error(source, module);
      assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
      assert_eq!((error.offset, error.kind), (offset, kind), "{source:?}");
      assert_parses(source, script);
    }
  }

  #[test]
  fn module_updates_of_members_reached_through_eval_or_arguments() {
    // ES2026 §8.6.4, §13.3 and §13.4: the target of `++eval(1).x` is a member expression, so
    // the strict-mode restriction on `eval` and `arguments` does not apply.
    let module = options(Language::JavaScript, SourceType::Module);
    for source in [
      "var a = ++eval(1).x;",
      "var a = ++arguments(1).x;",
      "var a = --(arguments)(1).x;",
      "var a = eval.x++;",
      "var a = arguments[0]--;",
    ] {
      assert_parses(source, module);
    }
  }

  #[test]
  fn call_update_targets_are_web_compat_only_in_non_strict_code() {
    // ES2026 §8.6.4 AssignmentTargetType of CallExpression: web-compat (Normative Optional)
    // only when IsStrict is false, otherwise invalid; §13.4.1 rejects invalid update targets.
    // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/expressions/assignmenttargettype/direct-callexpression-in-postfix-update.js
    // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/annexB/language/expressions/assignmenttargettype/callexpression-in-prefix-update.js
    // TypeScript main reports TS2357 from checker.go's checkReferenceExpression, a type
    // diagnostic, so TypeScript accepts these forms.
    let module = options(Language::JavaScript, SourceType::Module);
    let script = options(Language::JavaScript, SourceType::Script);
    for source in ["var a = f()++;", "var a = --f(1);", "var a = ++(f());"] {
      assert_parses(source, script);
      assert_parses(source, options(Language::TypeScript, SourceType::Module));
      let error = parse_error(source, module);
      assert_eq!(
        error.kind,
        ParseErrorKind::InvalidUpdateTarget,
        "{source:?}"
      );
      let operator = source.find("++").or_else(|| source.find("--")).unwrap();
      assert_eq!(error.offset, operator, "{source:?}");
    }
  }

  #[test]
  fn module_code_rejects_duplicate_parameters() {
    // ES2026 §15.2.1: strict FormalParameters follow the UniqueFormalParameters early error
    // (§15.1.1), so duplicate names are a SyntaxError in Module code. Script code with a simple
    // parameter list allows them. Names compare by StringValue, so escapes count.
    let module = options(Language::JavaScript, SourceType::Module);
    let script = options(Language::JavaScript, SourceType::Script);
    let duplicate = |name: &str| ParseErrorKind::DuplicateParameter {
      name: name.to_owned(),
    };
    for (source, offset, name) in [
      ("function f(a, a) {}", 14, "a"),
      (r"function f(a, b, \u0061) {}", 17, "a"),
      ("function f(b, a, a, b) {}", 17, "a"),
      ("function f(x, y, z, y, x) {}", 20, "y"),
      // Longer lists take the sorting path; the first repeated name in source order is reported.
      (
        "function f(p0, p1, p2, p3, p4, p5, p6, p7, p8, p3, p1) {}",
        47,
        "p3",
      ),
    ] {
      let error = parse_error(source, module);
      assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
      assert_eq!(
        (error.offset, error.kind),
        (offset, duplicate(name)),
        "{source:?}"
      );
      assert_parses(source, script);
    }
    assert_parses("function f(a, b, c) {} function g(a) {}", module);
    assert_parses(
      "function f(p0, p1, p2, p3, p4, p5, p6, p7, p8, p9) {}",
      module,
    );
  }

  #[test]
  fn typescript_modules_reserve_await_only_at_the_top_level() {
    // TypeScript mode is always strict; Module only changes `await`. TypeScript main:
    // tsc/internal/binder/binder.go (checkContextualIdentifier) reports `await` only when the
    // file is an external module and tsc/internal/ast/utilities.go (IsInTopLevelContext) holds.
    // A function name is bound in the surrounding scope, so it counts as top level.
    // tsc/testdata/tests/cases/conformance/externalModules/topLevelAwaitErrors.2.ts
    // This differs from ES2026 §13.1.1, which reserves `await` throughout Module code.
    let module = options(Language::TypeScript, SourceType::Module);
    let script = options(Language::TypeScript, SourceType::Script);
    for (source, offset) in [("var await = 1;", 4), ("function await() {}", 9)] {
      let error = parse_error(source, module);
      assert_eq!(
        (error.offset, error.kind),
        (offset, reserved("await")),
        "{source:?}"
      );
      assert_parses(source, script);
    }
    for source in [
      "function f(await) { var await; return await; }",
      "var x = 1; function g() { var await = x; }",
    ] {
      assert_parses(source, module);
      let error = parse_error(source, options(Language::JavaScript, SourceType::Module));
      assert_eq!(error.kind, reserved("await"), "{source:?}");
    }
  }

  #[test]
  fn top_level_await_is_not_supported_yet() {
    // ES2026 §16.2.1 and §15.8: Module code allows `await` expressions at the top level.
    // The same input is a syntax error in a Script, where `await` is an identifier.
    for language in [Language::JavaScript, Language::TypeScript] {
      let error = parse_error("var x = await y;", options(language, SourceType::Module));
      assert_eq!(
        (error.offset, error.kind),
        (
          8,
          ParseErrorKind::Unsupported(UnsupportedSyntax::ExpressionStart(TokenKind::Await))
        ),
        "{language:?}"
      );
      let error = parse_error("var x = await y;", options(language, SourceType::Script));
      assert_eq!(
        (error.offset, error.kind),
        (
          14,
          ParseErrorKind::UnexpectedToken {
            expected: TokenKind::Semi,
            found: TokenKind::Ident
          }
        ),
        "{language:?}"
      );
    }
  }

  #[test]
  fn strict_code_cannot_delete_identifier_references() {
    // ES2026 §13.5.1.1：严格代码中 `delete` 的操作数不能是 IdentifierReference，括号内的也不行。
    // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/expressions/delete/identifier-strict.js
    // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/expressions/delete/identifier-strict-recursive.js
    //
    // TypeScript main（核对时为 `e0fce98e`）tsc/internal/binder/binder.go 的
    // `checkStrictModeDeleteExpression` 只检查直接操作数是否为 Identifier，不跳过括号，也不看
    // `"use strict"`：tsc/testdata/baselines/reference/compiler/deleteOperator1.errors.txt 中
    // 没有指令的文件同样报 TS1102。因此 TS 模式接受 `delete (x)`，与 JS 严格代码不同。
    // parserStrictMode16.errors.txt：`delete 1`、`delete this` 只有类型诊断 TS2703。
    let delete_of = |name: &str| ParseErrorKind::DeleteOfIdentifier {
      name: name.to_owned(),
    };
    let module = options(Language::JavaScript, SourceType::Module);
    for (source, offset, name) in [
      ("delete x;", 7, "x"),
      ("delete ((x));", 9, "x"),
      ("var a = !delete x;", 16, "x"),
      ("function f(a) { return delete a; }", 30, "a"),
      ("delete eval;", 7, "eval"),
    ] {
      let error = parse_error(source, module);
      assert_eq!(
        (error.offset, error.kind),
        (offset, delete_of(name)),
        "{source:?}"
      );
    }
    for source in [
      "delete x.y;",
      "delete x[0];",
      "delete (x).y;",
      "delete 1;",
      "delete x();",
    ] {
      assert_parses(source, module);
    }

    for source_type in [SourceType::Script, SourceType::Module] {
      let typescript = options(Language::TypeScript, source_type);
      let error = parse_error("delete x;", typescript);
      assert_eq!((error.offset, error.kind), (7, delete_of("x")));
      for source in ["delete (x);", "delete ((x));", "delete x.y;", "delete 1;"] {
        assert_parses(source, typescript);
      }
    }

    // 非严格的 Script 中都合法。
    let script = options(Language::JavaScript, SourceType::Script);
    for source in ["delete x;", "delete ((x));", "delete eval;"] {
      assert_parses(source, script);
    }
  }

  #[test]
  fn source_type_does_not_change_the_ast() {
    let source = "var x = 1 + y; function f(a) { return a; }";
    let script_arena = Bump::new();
    let module_arena = Bump::new();
    for language in [Language::JavaScript, Language::TypeScript] {
      let script =
        parse_with_options(source, &script_arena, options(language, SourceType::Script)).unwrap();
      let module =
        parse_with_options(source, &module_arena, options(language, SourceType::Module)).unwrap();
      assert_eq!(
        format!("{:?}", script.tree()),
        format!("{:?}", module.tree())
      );
    }
  }
}

mod break_and_continue {
  use crate::{Language, ParseErrorKind, ParseOptions, SourceType, parse_with_options};
  use bumpalo::Bump;

  /// ES2026 §14.8.1、§14.9.1：不带标签的 `continue` 必须在循环内，`break` 必须在循环或 `switch`
  /// 内，且不跨越函数边界（ContainsUndefinedContinueTarget、ContainsUndefinedBreakTarget 不进入
  /// 函数体）。与严格性和目标符号无关。TypeScript main（`6327ae16673fe527482c24c37814a5b55162395d`）
  /// `tsc/internal/checker/grammarchecks.go` 的 `checkGrammarBreakOrContinueStatement` 报
  /// TS1104、TS1105，规则相同。
  /// https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/statements/break/S12.8_A1_T1.js
  /// https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/statements/continue/S12.7_A1_T1.js
  #[test]
  fn must_be_inside_a_loop() {
    for language in [Language::JavaScript, Language::TypeScript] {
      for source_type in [SourceType::Script, SourceType::Module] {
        let options = ParseOptions {
          language,
          source_type,
          ..ParseOptions::default()
        };
        for (source, offset) in [
          ("break;", 0),
          ("var x = 1;\nbreak;", 11),
          ("if (a) break;", 7),
          ("{ break }", 2),
          ("while (a) {} break;", 13),
          ("do ; while (a) break;", 15),
          ("function f() { break; }", 15),
          ("break\na;", 0),
        ] {
          for keyword in ["break", "continue"] {
            let source = source.replace("break", keyword);
            let kind = if keyword == "break" {
              ParseErrorKind::BreakOutsideIteration
            } else {
              ParseErrorKind::ContinueOutsideIteration
            };
            let arena = Bump::new();
            let error = parse_with_options(&source, &arena, options).unwrap_err();
            assert!(error.kind.is_syntax_error());
            assert_eq!((error.offset, error.kind), (offset, kind), "{source:?}");
          }
        }
        // 循环体内任意嵌套的语句都在循环内。
        for source in [
          "while (a) break;",
          "while (a) { if (b) { continue; } else break; }",
          "do { { break; } } while (a)",
          "if (a) while (b) continue;",
          "while (a) {} while (b) break;",
          "function f() { while (a) break; }",
        ] {
          let arena = Bump::new();
          parse_with_options(source, &arena, options)
            .unwrap_or_else(|error| panic!("{source:?}: {error}"));
        }
      }
    }
  }
}
