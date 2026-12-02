//! 模板字面量与带标签模板（ES2026 §12.9.6、§13.2.8、§13.3.11）。
//!
//! TypeScript 对应 main `tsc/internal/parser/parser.go` 的 `parseTemplateExpression`、
//! `parseTemplateSpan`、`parseLiteralOfTemplateSpan` 与 `parseTaggedTemplateRest`，以及
//! `tsc/internal/scanner/scanner.go` 的 `scanTemplateAndSetTokenValue`：只有不带标签的模板报告
//! 转义错误，两种模式接受与拒绝的输入相同。

use crate::ast::{Ast, NodeData, NodeId, Span, TextRef};
use crate::{
  Language, ParseError, ParseErrorKind, ParseOptions, TokenKind, UnsupportedSyntax,
  parse_with_options,
};
use bumpalo::Bump;

const PREFIX: &str = "var a = ";

fn options(language: Language) -> ParseOptions {
  ParseOptions {
    language,
    ..ParseOptions::default()
  }
}

/// 在两种模式下各解析一次 `source`。
fn parse_both(source: &str, check: impl Fn(Language, Result<Ast<'_, '_>, ParseError>)) {
  for language in [Language::JavaScript, Language::TypeScript] {
    let arena = Bump::new();
    check(
      language,
      parse_with_options(source, &arena, options(language)),
    );
  }
}

/// `var a = …;` 的初始值。
fn initializer(ast: &Ast<'_, '_>) -> NodeId {
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    panic!("program expected");
  };
  let (_, Some(initializer)) = super::only_var_declarator(ast, ast.children(statements)[0]) else {
    panic!("initializer expected");
  };
  initializer
}

/// 一个模板元素：raw、cooked（缺省为 `None`）和 span。
type Element = (String, Option<String>, Span);

/// TemplateLiteral 的元素与替换。
fn template_parts(ast: &Ast<'_, '_>, id: NodeId) -> (Vec<Element>, Vec<NodeId>) {
  let NodeData::TemplateLiteral {
    quasis,
    expressions,
  } = ast.data(id)
  else {
    panic!("template literal expected, got {:?}", ast.data(id));
  };
  let elements = ast
    .children(quasis)
    .iter()
    .map(|&quasi| {
      let NodeData::TemplateElement { raw, cooked } = ast.data(quasi) else {
        panic!("template element expected");
      };
      (
        ast.text(raw).to_owned(),
        cooked.resolve(raw).map(|text| ast.text(text).to_owned()),
        ast.span(quasi),
      )
    })
    .collect();
  (elements, ast.children(expressions).to_vec())
}

fn element(raw: &str, cooked: Option<&str>, start: usize, end: usize) -> Element {
  (
    raw.to_owned(),
    cooked.map(str::to_owned),
    Span::new(start, end),
  )
}

fn same(text: &str, start: usize) -> Element {
  element(text, Some(text), start, start + text.len())
}

fn identifier_text(ast: &Ast<'_, '_>, id: NodeId) -> String {
  ast.identifier_name(id).to_owned()
}

#[test]
fn no_substitution_template() {
  // ES2026 §13.2.8 TemplateLiteral : NoSubstitutionTemplate. The element span excludes both
  // backticks; text without escapes borrows the source.
  parse_both("var a = `x y`;", |_, ast| {
    let ast = ast.unwrap();
    let id = initializer(&ast);
    assert_eq!(ast.span(id), Span::new(8, 13));
    let (elements, expressions) = template_parts(&ast, id);
    assert_eq!(elements, [same("x y", 9)]);
    assert!(expressions.is_empty());
    let NodeData::TemplateLiteral { quasis, .. } = ast.data(id) else {
      unreachable!()
    };
    let NodeData::TemplateElement { raw, .. } = ast.data(ast.children(quasis)[0]) else {
      unreachable!()
    };
    assert!(matches!(raw, TextRef::Source(_)));
  });
  parse_both("var a = ``;", |_, ast| {
    let ast = ast.unwrap();
    assert_eq!(template_parts(&ast, initializer(&ast)).0, [same("", 9)]);
  });
}

#[test]
fn substitutions_alternate_with_elements() {
  // SubstitutionTemplate : TemplateHead Expression TemplateSpans. The quasis are one more than the
  // substitutions; spans exclude `${` and `}`.
  let source = "var a = `a${b}cd${e + f}`;";
  parse_both(source, |_, ast| {
    let ast = ast.unwrap();
    let id = initializer(&ast);
    assert_eq!(ast.span(id), Span::new(8, source.len() - 1));
    let (elements, expressions) = template_parts(&ast, id);
    assert_eq!(elements, [same("a", 9), same("cd", 14), same("", 24)]);
    assert_eq!(identifier_text(&ast, expressions[0]), "b");
    assert!(matches!(
      ast.data(expressions[1]),
      NodeData::BinaryExpression { .. }
    ));
  });
  // Substitutions may contain object literals, nested templates and comma expressions.
  parse_both("var a = `${{ b: `${c}` }}${d, e}`;", |_, ast| {
    let ast = ast.unwrap();
    let (elements, expressions) = template_parts(&ast, initializer(&ast));
    assert_eq!(elements.len(), 3);
    assert!(matches!(
      ast.data(expressions[0]),
      NodeData::ObjectExpression { .. }
    ));
    assert!(matches!(
      ast.data(expressions[1]),
      NodeData::SequenceExpression { .. }
    ));
  });
}

#[test]
fn cooked_and_raw_values() {
  // ES2026 §12.9.6.1 TV decodes escapes; §12.9.6.2 TRV keeps them. Both normalize CR and CRLF to LF,
  // and a LineContinuation contributes nothing to TV but its normalized terminator to TRV.
  for (template, raw, cooked) in [
    (r"`\x41\u{42}\n`", r"\x41\u{42}\n", "AB\n"),
    (r"`\``", r"\`", "`"),
    (r"`\${`", r"\${", "${"),
    ("`a\r\nb\rc`", "a\nb\nc", "a\nb\nc"),
    ("`a\\\r\nb`", "a\\\nb", "ab"),
    ("`\\0`", "\\0", "\0"),
  ] {
    let source = format!("{PREFIX}{template};");
    parse_both(&source, |_, ast| {
      let ast = ast.unwrap();
      let (elements, _) = template_elements(&ast);
      assert_eq!(
        elements,
        [element(
          raw,
          Some(cooked),
          9,
          PREFIX.len() + template.len() - 1
        )],
        "{template:?}"
      );
    });
  }
}

fn template_elements(ast: &Ast<'_, '_>) -> (Vec<Element>, Vec<NodeId>) {
  template_parts(ast, initializer(ast))
}

#[test]
fn untagged_templates_reject_not_escape_sequences() {
  // ES2026 §13.2.8.1: without [Tagged], a NotEscapeSequence in any template part is a Syntax Error.
  // tsc reports TS1487/TS1488 for digit escapes and the string diagnostics for `\x` and `\u`.
  for (template, kind) in [
    (
      r"`\01`",
      ParseErrorKind::DigitEscapeInTemplate { character: '0' },
    ),
    (
      r"`\1`",
      ParseErrorKind::DigitEscapeInTemplate { character: '1' },
    ),
    (
      r"`\8`",
      ParseErrorKind::DigitEscapeInTemplate { character: '8' },
    ),
    (r"`\x4`", ParseErrorKind::InvalidHexEscape),
    (r"`\unicode`", ParseErrorKind::InvalidUnicodeEscape),
    (r"`\u{110000}`", ParseErrorKind::UnicodeEscapeOutOfRange),
    (
      r"`${a}\1`",
      ParseErrorKind::DigitEscapeInTemplate { character: '1' },
    ),
    (r"`${a}${b}\x`", ParseErrorKind::InvalidHexEscape),
  ] {
    let source = format!("{PREFIX}{template};");
    let backslash = source.find('\\').unwrap();
    parse_both(&source, |_, ast| {
      let error = ast.unwrap_err();
      assert_eq!(
        (error.offset, &error.kind),
        (backslash, &kind),
        "{template:?}"
      );
      assert!(error.kind.is_syntax_error());
    });
  }
}

#[test]
fn tagged_templates() {
  // ES2026 §13.3.11 TaggedTemplate : MemberExpression TemplateLiteral[+Tagged].
  let source = "var a = tag`x${b}`;";
  parse_both(source, |_, ast| {
    let ast = ast.unwrap();
    let id = initializer(&ast);
    assert_eq!(ast.span(id), Span::new(8, source.len() - 1));
    let NodeData::TaggedTemplateExpression { tag, quasi } = ast.data(id) else {
      panic!("tagged template expected");
    };
    assert_eq!(identifier_text(&ast, tag), "tag");
    assert_eq!(ast.span(quasi), Span::new(11, source.len() - 1));
    assert_eq!(template_parts(&ast, quasi).0, [same("x", 12), same("", 17)]);
  });

  // The template continues member and call chains in any order, also after a line break (ES2026
  // §12.10.1 inserts no semicolon), and `new tag`x`` passes the tagged template to `new`.
  for (source, expected) in [
    ("var a = b.c`x`.d`y`(e);", "CallExpression"),
    ("var a = b\n`x`;", "TaggedTemplateExpression"),
    ("var a = new tag`x`;", "NewExpression"),
    ("var a = new tag`x`();", "NewExpression"),
    ("var a = f()`x`;", "TaggedTemplateExpression"),
  ] {
    parse_both(source, |_, ast| {
      let ast = ast.unwrap();
      let data = format!("{:?}", ast.data(initializer(&ast)));
      assert!(data.starts_with(expected), "{source:?}: {data}");
    });
  }
  parse_both("var a = new tag`x`;", |_, ast| {
    let ast = ast.unwrap();
    let NodeData::NewExpression { callee, arguments } = ast.data(initializer(&ast)) else {
      panic!("new expected");
    };
    assert!(ast.children(arguments).is_empty());
    assert!(matches!(
      ast.data(callee),
      NodeData::TaggedTemplateExpression { .. }
    ));
  });
}

#[test]
fn tagged_templates_allow_not_escape_sequences() {
  // ES2026 §12.9.6.1: the TV of a template containing NotEscapeSequence is undefined, so the cooked
  // value is absent; TRV is still defined. Other parts keep their cooked values.
  for (template, expected) in [
    (r"tag`\unicode`", vec![element(r"\unicode", None, 12, 20)]),
    (r"tag`\01`", vec![element(r"\01", None, 12, 15)]),
    (
      r"tag`\x${a}\u{41}${b}\8`",
      vec![
        element(r"\x", None, 12, 14),
        element(r"\u{41}", Some("A"), 18, 24),
        element(r"\8", None, 28, 30),
      ],
    ),
  ] {
    let source = format!("{PREFIX}{template};");
    parse_both(&source, |_, ast| {
      let ast = ast.unwrap();
      let NodeData::TaggedTemplateExpression { quasi, .. } = ast.data(initializer(&ast)) else {
        panic!("tagged template expected");
      };
      assert_eq!(template_parts(&ast, quasi).0, expected, "{template:?}");
    });
  }
  // A failed decode leaves nothing behind in the string pool.
  parse_both(r"var a = tag`\x`, b = '\n';", |_, ast| {
    assert_eq!(ast.unwrap().pool(), b"\n");
  });
}

#[test]
fn lone_surrogate_escapes_are_pending() {
  // A lone surrogate is a valid TV, but the UTF-8 string pool cannot hold it yet.
  for source in [r"var a = `\u{D800}`;", r"var a = tag`\u{D800}`;"] {
    parse_both(source, |_, ast| {
      let error = ast.unwrap_err();
      assert_eq!(
        (error.offset, error.kind),
        (
          source.find('\\').unwrap(),
          ParseErrorKind::Unsupported(UnsupportedSyntax::SurrogateEscape)
        ),
        "{source:?}"
      );
    });
  }
}

#[test]
fn substitutions_need_a_closing_brace() {
  // tsc parseLiteralOfTemplateSpan reports TS1005 `'}' expected` at the current token.
  for (source, offset, found) in [
    ("var a = `${b c}`;", 13, TokenKind::Ident),
    ("var a = `${b;}`;", 12, TokenKind::Semi),
  ] {
    parse_both(source, |_, ast| {
      let error = ast.unwrap_err();
      assert_eq!(
        (error.offset, error.kind),
        (
          offset,
          ParseErrorKind::UnexpectedToken {
            expected: TokenKind::RBrace,
            found
          }
        ),
        "{source:?}"
      );
    });
  }
  // An empty substitution is missing its expression.
  parse_both("var a = `${}`;", |_, ast| {
    let error = ast.unwrap_err();
    assert_eq!(
      (error.offset, error.kind),
      (11, ParseErrorKind::ExpectedExpression)
    );
  });
  // A substitution that never closes leaves the template unterminated after the rescanned `}`.
  parse_both("var a = `${b}", |_, ast| {
    let error = ast.unwrap_err();
    assert_eq!(
      (error.offset, error.kind),
      (12, ParseErrorKind::UnterminatedTemplate)
    );
  });
}

#[test]
fn substitutions_allow_in() {
  // Substitutions are Expression[+In] (ES2026 §13.2.8), also inside a `for` head's [~In] initializer.
  parse_both("for (var a = `${b in c}`; ; ) ;", |_, ast| {
    ast.unwrap();
  });
  parse_both("for (`${b in c}`; ; ) ;", |_, ast| {
    ast.unwrap();
  });
}

#[test]
fn templates_start_expressions() {
  // `yield` takes a template argument, and a template can be a statement or a computed key.
  parse_both(
    "function* g() { yield `x`; yield tag`y`; } `s`; var o = { [`k`]: 1 };",
    |_, ast| {
      ast.unwrap();
    },
  );
}

#[test]
fn template_substitutions_count_one_nesting_level() {
  let depth = 300;
  let source = format!("var a = {}x{};", "`${".repeat(depth), "}`".repeat(depth));
  let arena = Bump::new();
  let error = parse_with_options(&source, &arena, options(Language::JavaScript)).unwrap_err();
  assert!(
    matches!(error.kind, ParseErrorKind::NestingTooDeep { .. }),
    "{error}"
  );

  // The initializer is one level and each substitution one more, like a call argument.
  let limited = ParseOptions {
    max_nesting_depth: 3,
    ..options(Language::JavaScript)
  };
  assert!(parse_with_options("var a = `${`${b}`}`;", &arena, limited).is_ok());
  assert!(parse_with_options("var a = `${`${`${b}`}`}`;", &arena, limited).is_err());
  assert!(parse_with_options("var a = `${`${`b`}`}`;", &arena, limited).is_ok());
}

#[test]
fn typescript_type_arguments_before_templates_are_pending() {
  // tsc canFollowTypeArgumentsInExpression accepts a template after `>`: `f<T>`x`` is a tagged
  // template with type arguments.
  let arena = Bump::new();
  for source in ["var a = f<T>`x`;", "var a = f<T>`x${y}`;"] {
    let error = parse_with_options(source, &arena, options(Language::TypeScript)).unwrap_err();
    assert_eq!(
      (error.offset, error.kind),
      (
        9,
        ParseErrorKind::Unsupported(UnsupportedSyntax::TypeArguments)
      ),
      "{source:?}"
    );
  }
  // In JavaScript, `<` and `>` are comparisons and the template is the right operand of `>`.
  assert!(parse_with_options("var a = f<T>`x`;", &arena, options(Language::JavaScript)).is_ok());
}
