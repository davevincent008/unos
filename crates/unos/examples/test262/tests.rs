use super::meta::{Features, Meta, Phase, parse_frontmatter};
use super::{Mode, Outcome, Pipeline, dir_key, run_mode};
use bumpalo::Bump;

#[test]
fn frontmatter_reads_inline_and_block_lists() {
  let source = "// Copyright\n/*---\nesid: sec-x\nflags: [onlyStrict, async]\nfeatures:\n  - BigInt\n  - class # 注释\ndescription: >\n  flags: [module]\n---*/\nx;";
  let meta = parse_frontmatter(source).unwrap();
  assert_eq!(meta.flags, ["onlyStrict", "async"]);
  assert_eq!(meta.features, ["BigInt", "class"]);
  assert_eq!(meta.negative, None);
}

#[test]
fn frontmatter_reads_negative_phase() {
  let parse = "/*---\nnegative:\n  phase: parse\n  type: SyntaxError\nflags: [module]\n---*/";
  let meta = parse_frontmatter(parse).unwrap();
  assert_eq!(meta.negative, Some(Phase::Parse));
  assert_eq!(meta.flags, ["module"]);
  let runtime = "/*---\nnegative:\n  type: Test262Error\n  phase: runtime\n---*/";
  assert_eq!(
    parse_frontmatter(runtime).unwrap().negative,
    Some(Phase::Later)
  );
  assert_eq!(parse_frontmatter("x;"), None);
}

#[test]
fn features_keep_only_es2026() {
  let text = "## Proposed language features\n# 注释\ndecorators\n\n## Standard language features\nBigInt\nTemporal\nIntl.Segmenter\narbitrary-module-namespace-names  # https://x\n\n## Test-Harness Features\nIsHTMLDDA\n";
  let features = Features::from_features_txt(text);
  let meta = |names: &[&str]| Meta {
    features: names.iter().map(|s| (*s).to_owned()).collect(),
    ..Meta::default()
  };
  assert_eq!(
    features.first_excluded(&meta(&["BigInt", "IsHTMLDDA"])),
    None
  );
  assert_eq!(
    features.first_excluded(&meta(&["arbitrary-module-namespace-names"])),
    None
  );
  assert_eq!(
    features.first_excluded(&meta(&["BigInt", "decorators"])),
    Some("decorators")
  );
  assert_eq!(
    features.first_excluded(&meta(&["Temporal"])),
    Some("Temporal")
  );
  assert_eq!(
    features.first_excluded(&meta(&["Intl.Segmenter"])),
    Some("Intl.Segmenter")
  );
  assert_eq!(
    features.first_excluded(&meta(&["unknown"])),
    Some("unknown")
  );
}

#[test]
fn flags_select_modes() {
  let meta = |flags: &[&str]| Meta {
    flags: flags.iter().map(|s| (*s).to_owned()).collect(),
    ..Meta::default()
  };
  assert_eq!(Mode::for_meta(&meta(&[])), [Mode::Sloppy, Mode::Strict]);
  assert_eq!(Mode::for_meta(&meta(&["module", "async"])), [Mode::Module]);
  assert_eq!(Mode::for_meta(&meta(&["raw"])), [Mode::Sloppy]);
  assert_eq!(Mode::for_meta(&meta(&["noStrict"])), [Mode::Sloppy]);
  assert_eq!(Mode::for_meta(&meta(&["onlyStrict"])), [Mode::Strict]);
}

#[test]
fn outcomes_follow_is_syntax_error() {
  let arena = Bump::new();
  assert_eq!(
    run_mode("x;", Mode::Sloppy, false, Pipeline::Full, &arena),
    Outcome::Pass
  );
  assert_eq!(
    run_mode("x;", Mode::Module, true, Pipeline::Full, &arena),
    Outcome::WrongAccept
  );
  assert_eq!(
    run_mode("var 1;", Mode::Sloppy, true, Pipeline::Full, &arena),
    Outcome::Pass
  );
  assert!(matches!(
    run_mode("var 1;", Mode::Sloppy, false, Pipeline::Full, &arena),
    Outcome::WrongReject(_)
  ));
}

#[test]
fn staged_pipeline_reports_scope_errors() {
  let arena = Bump::new();
  for pipeline in [Pipeline::Full, Pipeline::Staged] {
    assert_eq!(
      run_mode("let a; let a;", Mode::Sloppy, true, pipeline, &arena),
      Outcome::Pass,
      "{pipeline:?}"
    );
    assert_eq!(
      run_mode("{ let a; } let a;", Mode::Module, false, pipeline, &arena),
      Outcome::Pass,
      "{pipeline:?}"
    );
  }
}

#[test]
fn dir_key_takes_leading_directories() {
  assert_eq!(
    dir_key("language/expressions/class/a.js", 2),
    "language/expressions"
  );
  assert_eq!(dir_key("language/a.js", 2), "language");
  assert_eq!(dir_key("built-ins/Array/from/a.js", 1), "built-ins");
}
