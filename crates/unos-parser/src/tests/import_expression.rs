//! `import(…)` 与 `import.meta`：ES2026 §13.3 ImportCall、MetaProperty，§13.3.10 Import Calls，
//! §13.3.12 Meta Properties。TypeScript main（核对时为 `7141cc0`）：parser.go 的
//! `parseLeftHandSideExpressionOrHigher`、`parseNewExpressionOrNewDotTarget`，grammarchecks.go 的
//! `checkGrammarImportCallExpression`、`checkGrammarMetaProperty`，checker.go 的
//! `checkImportMetaProperty`。

use super::expressions::{PREFIX, assert_error_with_options, assert_shapes_with_options, shape};
use crate::{
  Language, ParseErrorKind, ParseOptions, SourceType, TokenKind, UnsupportedSyntax,
  parse_with_options,
};
use bumpalo::Bump;

const BOTH: [Language; 2] = [Language::JavaScript, Language::TypeScript];

fn script(language: Language) -> ParseOptions {
  ParseOptions {
    language,
    ..ParseOptions::default()
  }
}

fn module(language: Language) -> ParseOptions {
  ParseOptions {
    source_type: SourceType::Module,
    ..script(language)
  }
}

fn unexpected(expected: TokenKind, found: TokenKind) -> ParseErrorKind {
  ParseErrorKind::UnexpectedToken { expected, found }
}

fn assert_accepts(source: &str, options: ParseOptions) {
  let arena = Bump::new();
  if let Err(error) = parse_with_options(source, &arena, options) {
    panic!("{source:?} ({options:?}): {error:?}");
  }
}

fn assert_source_error(source: &str, options: ParseOptions, offset: usize, kind: ParseErrorKind) {
  let arena = Bump::new();
  let Err(error) = parse_with_options(source, &arena, options) else {
    panic!("accepted {source:?} ({options:?})");
  };
  assert_eq!((error.offset, error.kind), (offset, kind), "{source:?}");
}

#[test]
fn import_call_arguments() {
  // ES2026 §13.3 ImportCall：一个或两个 AssignmentExpression[+In]，允许尾逗号。tsc 的 TS1324 与
  // 尾逗号诊断只在 `module` 早于 esnext 时报告，按 tsc 7 的默认选项接受。
  for language in BOTH {
    for options in [script(language), module(language)] {
      assert_shapes_with_options(
        &[
          ("import('m')", "(import \"m\")"),
          ("import('m',)", "(import \"m\")"),
          ("import('m', o)", "(import \"m\" o)"),
          ("import('m', o,)", "(import \"m\" o)"),
          ("import(a, b).then(f)", "(call (. (import a b) then) f)"),
          ("import(a)?.b", "(chain (?. (import a) b))"),
          ("import(a = b, c ? d : e)", "(import (= a b) (? c d e))"),
          ("import(a in b)", "(import (in a b))"),
          ("1 + import(a)", "(+ 1 (import a))"),
        ],
        options,
      );
    }
  }
  // 实参位于 `[+In]` 中，`for` 头部的 `[~In]` 不影响括号内部。
  for language in BOTH {
    assert_accepts("for (import('a' in b);;);", script(language));
    assert_accepts(
      "import('m');\nimport('m', { with: { type: 'json' } }).then(f);",
      script(language),
    );
    assert_accepts(
      "async function f() { await import('m'); }",
      script(language),
    );
    assert_accepts("await import('m');", module(language));
  }
}

#[test]
fn import_call_argument_errors() {
  // ES2026 §13.3 ImportCall 的文法：不能为空、不能展开、至多两个实参；它也不是 MemberExpression，
  // 不能作 `new` 的 callee，也不能接 `?.`。tsc 报 TS1450、TS1325（grammarchecks.go 的
  // `checkGrammarImportCallExpression`）与 parser 的诊断，两种模式都拒绝。
  for language in BOTH {
    let options = script(language);
    assert_error_with_options(options, "import();", 7, ParseErrorKind::ExpectedExpression);
    assert_error_with_options(
      options,
      "import(,a);",
      7,
      ParseErrorKind::ExpectedExpression,
    );
    assert_error_with_options(
      options,
      "import(a,,);",
      9,
      ParseErrorKind::ExpectedExpression,
    );
    assert_error_with_options(
      options,
      "import(...a);",
      7,
      ParseErrorKind::ExpectedExpression,
    );
    assert_error_with_options(
      options,
      "import(a, ...b);",
      10,
      ParseErrorKind::ExpectedExpression,
    );
    assert_error_with_options(
      options,
      "import(a, b, c);",
      13,
      unexpected(TokenKind::RParen, TokenKind::Ident),
    );
    assert_error_with_options(
      options,
      "import(a;",
      8,
      unexpected(TokenKind::RParen, TokenKind::Semi),
    );
    assert_error_with_options(
      options,
      "import;",
      6,
      unexpected(TokenKind::LParen, TokenKind::Semi),
    );
    assert_error_with_options(
      options,
      "import?.('m');",
      6,
      unexpected(TokenKind::LParen, TokenKind::QuestionDot),
    );
  }
  assert_error_with_options(
    script(Language::JavaScript),
    "new import('m');",
    10,
    unexpected(TokenKind::Dot, TokenKind::LParen),
  );
  // tsc 的 `parseNewExpressionOrNewDotTarget` 经 `parsePrimaryExpression` 把 `import` 读作标识符。
  assert_error_with_options(
    script(Language::TypeScript),
    "new import('m');",
    4,
    ParseErrorKind::ReservedWordAsIdentifier {
      name: "import".to_owned(),
    },
  );
  // TypeScript 的 `import<T>('m')`：grammarchecks.go 的 TS1326。
  assert_error_with_options(
    script(Language::TypeScript),
    "import<T>('m');",
    6,
    unexpected(TokenKind::LParen, TokenKind::Less),
  );
}

#[test]
fn import_statements_are_still_pending() {
  // `import` 之后不是 `(` 或 `.` 时是 import 声明（ES2026 §16.2.2），尚未支持。
  for language in BOTH {
    for source in [
      "import a from 'm';",
      "import 'm';",
      "import * as a from 'm';",
    ] {
      for options in [script(language), module(language)] {
        let arena = Bump::new();
        let error = parse_with_options(source, &arena, options).unwrap_err();
        assert!(
          matches!(error.kind, ParseErrorKind::Unsupported(_)),
          "{source:?}: {error:?}"
        );
      }
    }
  }
}

#[test]
fn import_meta_in_modules() {
  // ES2026 §13.3 MetaProperty：ImportMeta 是 MemberExpression，可以作 `new` 的 callee。
  assert_shapes_with_options(
    &[
      ("import.meta", "import.meta"),
      ("import.meta.url", "(. import.meta url)"),
      ("import.meta[a]()", "(call ([] import.meta a))"),
      ("import.meta?.a", "(chain (?. import.meta a))"),
      ("new import.meta.A()", "(new (. import.meta A))"),
    ],
    module(Language::JavaScript),
  );
  for language in BOTH {
    assert_accepts("import.meta;\nimport.meta.url;", module(language));
    assert_accepts(
      "function f() { return () => import.meta; }",
      module(language),
    );
  }
  // tsc 的 `parseNewExpressionOrNewDotTarget` 不识别 `import.meta`，在 `import` 处报错。
  assert_error_with_options(
    module(Language::TypeScript),
    "new import.meta.A();",
    4,
    ParseErrorKind::ReservedWordAsIdentifier {
      name: "import".to_owned(),
    },
  );
}

#[test]
fn import_meta_outside_modules() {
  // ES2026 §13.3.1：ImportMeta 的语法目标不是 Module 时是早期错误，函数内同样适用。
  for (source, offset) in [
    ("import.meta;", 0),
    ("var a = import.meta.url;", 8),
    ("function f() { return import.meta; }", 22),
  ] {
    assert_source_error(
      source,
      script(Language::JavaScript),
      offset,
      ParseErrorKind::ImportMetaOutsideModule,
    );
  }
  // tsc 的模块检测把含 `import.meta` 的文件当作模块；checker 的 `checkImportMetaProperty`
  // 按 `module` 选项报普通诊断，不是语法诊断。
  assert_accepts(
    "import.meta;\nvar a = import.meta.url;",
    script(Language::TypeScript),
  );
}

#[test]
fn import_meta_spelling() {
  // ES2026 §13.3：`meta` 是文法终结符，转义拼写不匹配（§5.1.5）。tsc 的
  // `checkGrammarMetaProperty` 按解码后的名称比较（TS17012），接受转义拼写。
  for language in BOTH {
    for name in ["foo", "metas", "Meta"] {
      assert_error_with_options(
        module(language),
        &format!("import.{name};"),
        7,
        ParseErrorKind::InvalidImportMeta,
      );
    }
    assert_error_with_options(
      module(language),
      "import.;",
      7,
      ParseErrorKind::ExpectedPropertyName,
    );
  }
  assert_error_with_options(
    module(Language::JavaScript),
    "import.m\\u0065ta;",
    7,
    ParseErrorKind::InvalidImportMeta,
  );
  let source = format!("{PREFIX}import.m\\u0065ta;");
  let arena = Bump::new();
  let ast = parse_with_options(&source, &arena, module(Language::TypeScript)).unwrap();
  assert_eq!(
    shape(&ast, super::expressions::initializer(&ast)),
    "import.meta"
  );
  // phase import 未进入 ES2026；tsc 在 `module` 为 esnext 时接受，尚未支持。
  for name in ["defer", "source"] {
    assert_error_with_options(
      module(Language::JavaScript),
      &format!("import.{name}('m');"),
      7,
      ParseErrorKind::InvalidImportMeta,
    );
    assert_error_with_options(
      module(Language::TypeScript),
      &format!("import.{name}('m');"),
      7,
      ParseErrorKind::Unsupported(UnsupportedSyntax::ImportPhase),
    );
  }
  // 转义的 `import` 不是关键字（ES2026 §12.7.2）。
  let arena = Bump::new();
  let source = "im\\u0070ort.meta;";
  let error = parse_with_options(source, &arena, module(Language::JavaScript)).unwrap_err();
  assert!(error.kind.is_syntax_error(), "{error:?}");
}

#[test]
fn import_expressions_are_not_assignment_targets() {
  // ES2026 §8.6.4：ImportCall 与 ImportMeta 的 AssignmentTargetType 是 invalid，非严格代码中的
  // ImportCall 也不是 web-compat（Annex B.3.9 只放宽 `CallExpression Arguments`）。
  let javascript = module(Language::JavaScript);
  for (tail, offset) in [("import.meta = 1;", 0), ("import.meta += 1;", 0)] {
    assert_error_with_options(
      javascript,
      tail,
      offset,
      ParseErrorKind::InvalidAssignmentTarget,
    );
  }
  for (tail, offset) in [("[import.meta] = a;", 1), ("({ a: import.meta } = a);", 6)] {
    assert_error_with_options(
      javascript,
      tail,
      offset,
      ParseErrorKind::InvalidDestructuringTarget,
    );
  }
  for (tail, offset) in [("import.meta++;", 11), ("--import.meta;", 0)] {
    assert_error_with_options(
      javascript,
      tail,
      offset,
      ParseErrorKind::InvalidUpdateTarget,
    );
  }
  assert_source_error(
    "for (import.meta of x);",
    javascript,
    5,
    ParseErrorKind::InvalidAssignmentTarget,
  );
  assert_error_with_options(
    script(Language::JavaScript),
    "import('m') = 1;",
    0,
    ParseErrorKind::InvalidAssignmentTarget,
  );
  // TypeScript 的 TS2364 由 checker 的 `checkReferenceExpression` 报告，不是语法诊断。
  assert_shapes_with_options(
    &[("import.meta = 1", "(= import.meta 1)")],
    module(Language::TypeScript),
  );
}
