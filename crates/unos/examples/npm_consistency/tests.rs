use super::{
  Failure, LANGUAGES, Record, Report, Setup, describe_diagnostics, describe_tokens, parse_args,
  seed, split,
};
use bumpalo::Bump;
use std::collections::BTreeSet;
use unos_parser::{Language, SourceType, syntax};

#[test]
fn parses_arguments() {
  let parse = |args: &[&str]| parse_args(args.iter().map(|arg| (*arg).to_owned()));
  assert_eq!(parse(&[]).unwrap().corpora.len(), 3);
  let args = parse(&["--corpus", "a", "--corpus", "b", "--package", "c"]).unwrap();
  assert_eq!(args.corpora, ["a", "b"]);
  assert_eq!(args.package.to_str(), Some("c"));
  assert!(parse(&["--corpus"]).is_err());
  assert!(parse(&["--timeout", "a"]).is_err());
  assert!(parse(&["--js"]).is_err());
}

#[test]
fn natural_setup_follows_name_and_content() {
  let natural = |name, text| {
    Setup::natural(name, text).map(|setup| (setup.language, setup.source_type, setup.proposals))
  };
  let cases = [
    ("a.js", "a", Language::JavaScript, SourceType::Script),
    (
      "a.mjs",
      "import a from 'a'",
      Language::JavaScript,
      SourceType::Module,
    ),
    ("a.CJS", "a", Language::JavaScript, SourceType::CommonJs),
    ("a.jsx", "a", Language::Jsx, SourceType::Script),
    ("a.tsx", "export {}", Language::Tsx, SourceType::Module),
    (
      "a.cts",
      "export {}",
      Language::TypeScript,
      SourceType::CommonJs,
    ),
    (
      "a.d.ts",
      "a",
      Language::TypeScriptDeclaration,
      SourceType::Script,
    ),
  ];
  for (name, text, language, source_type) in cases {
    assert_eq!(
      natural(name, text),
      Some((language, source_type, 0b1111)),
      "{name}"
    );
  }
  assert_eq!(natural("a.json", "{}"), None);
}

/// 每种语言恰好一次；种子变化时，其余语言用遍源类型、各项提案与是否保留 token 的 96 种组合。
#[test]
fn setups_cover_every_language_and_option() {
  let natural = Setup::natural("a.ts", "a").unwrap();
  let mut others = BTreeSet::new();
  for seed in 0..96 {
    let setups: Vec<_> = Setup::all(natural, seed).collect();
    assert_eq!(setups[0], natural);
    assert_eq!(setups.len(), LANGUAGES.len());
    for language in LANGUAGES {
      let of_language = setups.iter().filter(|setup| setup.language == language);
      assert_eq!(of_language.count(), 1, "{language:?}");
    }
    others.extend(setups[1..].iter().map(|setup| {
      format!(
        "{:?} {:?} {} {}",
        setup.language, setup.source_type, setup.proposals, setup.tokens
      )
    }));
  }
  assert_eq!(others.len(), 4 * 96);
  assert_eq!(seed("/a/b.js"), seed("/a/b.js"));
  assert_ne!(seed("/a/b.js") % 96, seed("/a/c.js") % 96);
}

#[test]
fn splits_typescript_cases_only() {
  let split = |text: &str| split("dir/a.ts", text.to_owned());
  let unit = |name: &str, text: &str| (name.to_owned(), text.to_owned());
  // 没有 @filename 的文件原样保留，包括 CRLF
  assert_eq!(
    split("a;\r\n// @b: c"),
    [unit("dir/a.ts", "a;\r\n// @b: c")]
  );
  assert_eq!(
    split("// @Filename: b.ts\nb;\n// @filename: c.json\n{}"),
    [unit("b.ts", "b;"), unit("c.json", "{}")]
  );
}

/// 位置按 UTF-16 码元计，文案不带位置。
#[test]
fn describes_diagnostics_by_utf16_offset() {
  let source = "let 名 = '😀';\nlet 名;\na = ;";
  let arena = Bump::new();
  let setup = Setup::natural("a.js", source).unwrap();
  let recovered = syntax::parse_recovering(source, &arena, setup.options());
  assert_eq!(
    describe_diagnostics(source, &recovered.diagnostics),
    "18 identifier '名' has already been declared\n25 expected expression\n"
  );
  assert_eq!(describe_diagnostics(source, &[]), "");
}

/// 位置按 UTF-16 码元计；末尾的 `Eof` 不列出，没有保留时为空。
#[test]
fn describes_tokens_by_utf16_offset() {
  let arena = Bump::new();
  let describe = |source: &str, keep: bool| {
    let setup = Setup::natural("a.js", source).unwrap();
    let options = setup.options().with_tokens(keep);
    describe_tokens(
      syntax::parse_recovering(source, &arena, options)
        .parsed
        .ast(),
    )
  };
  let source = "'😀'\n名 + 1_0";
  assert_eq!(
    describe(source, true),
    "0 4 0 0 '😀'\n5 6 1 0 名\n7 8 0 0 +\n9 12 0 1 1_0\n"
  );
  assert_eq!(describe(source, false), "");
  assert_eq!(describe("", true), "");
}

#[test]
fn reports_failures_by_kind_and_corpus() {
  let corpora = ["a".to_owned(), "b".to_owned()];
  let sources = [
    "a/1.js".to_owned(),
    "b/1.js".to_owned(),
    "b/2.js".to_owned(),
  ];
  let failure = Failure {
    kind: "program".to_owned(),
    detail: "细节".to_owned(),
  };
  let passed = Record {
    inputs: 5,
    with_errors: 2,
    failures: Vec::new(),
  };
  let failed = Record {
    failures: vec![failure],
    ..passed.clone()
  };
  let records = [passed.clone(), passed.clone(), failed];
  let report = Report::build(&corpora, &sources, &records);
  let text = report.render();
  for line in [
    "| a | 1 | 5 | 2 | 0 |",
    "| b | 2 | 10 | 4 | 1 |",
    "| program | 1 |",
    "- `b/2.js` program：细节",
  ] {
    assert!(text.lines().any(|found| found == line), "{line}\n{text}");
  }
  let records = [passed.clone(), passed.clone(), passed];
  assert!(
    Report::build(&corpora, &sources, &records)
      .failures
      .is_empty()
  );
}
