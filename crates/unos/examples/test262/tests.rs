use super::meta::{
  Features, Meta, Phase, Selection, parse_frontmatter, parse_proposals, proposal_names,
};
use super::{
  Mode, Outcome, Pipeline, Report, Run, Skip, TEST262_COMMIT, Tally, dir_key, gate, run_mode,
};
use bumpalo::Bump;
use unos_parser::Proposals;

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
    run_mode(
      "x;",
      Mode::Sloppy,
      false,
      Run::es2026(Pipeline::Full),
      &arena
    ),
    Outcome::Pass
  );
  assert_eq!(
    run_mode(
      "x;",
      Mode::Module,
      true,
      Run::es2026(Pipeline::Full),
      &arena
    ),
    Outcome::WrongAccept
  );
  assert_eq!(
    run_mode(
      "var 1;",
      Mode::Sloppy,
      true,
      Run::es2026(Pipeline::Full),
      &arena
    ),
    Outcome::Pass
  );
  assert!(matches!(
    run_mode(
      "var 1;",
      Mode::Sloppy,
      false,
      Run::es2026(Pipeline::Full),
      &arena
    ),
    Outcome::WrongReject(_)
  ));
}

#[test]
fn staged_pipeline_reports_scope_errors() {
  let arena = Bump::new();
  for pipeline in [Pipeline::Full, Pipeline::Staged] {
    assert_eq!(
      run_mode(
        "let a; let a;",
        Mode::Sloppy,
        true,
        Run::es2026(pipeline),
        &arena
      ),
      Outcome::Pass,
      "{pipeline:?}"
    );
    assert_eq!(
      run_mode(
        "{ let a; } let a;",
        Mode::Module,
        false,
        Run::es2026(pipeline),
        &arena
      ),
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

#[test]
fn gate_requires_full_pass_at_pinned_commit() {
  let all = Tally {
    passed: 3,
    total: 3,
  };
  let report = Report {
    overall: all,
    ..Report::default()
  };
  assert!(gate(&report, Some(TEST262_COMMIT)).is_empty());

  let one_failed = Report {
    overall: Tally {
      passed: 2,
      total: 3,
    },
    ..Report::default()
  };
  let unmet = gate(&one_failed, Some(TEST262_COMMIT));
  assert_eq!(unmet.len(), 1);
  assert!(unmet[0].contains("2/3"), "{unmet:?}");

  let unmet = gate(&report, Some("0000000"));
  assert_eq!(unmet.len(), 1);
  assert!(unmet[0].contains("0000000"), "{unmet:?}");
  assert_eq!(gate(&report, None).len(), 1);

  let mut broken = Report {
    overall: all,
    ..Report::default()
  };
  broken.skipped.insert(Skip::NotUtf8, 2);
  broken.skipped.insert(Skip::NoFrontmatter, 5);
  let unmet = gate(&broken, Some(TEST262_COMMIT));
  assert_eq!(unmet.len(), 1);
  assert!(unmet[0].contains("UTF-8"), "{unmet:?}");

  let empty = gate(&Report::default(), Some(TEST262_COMMIT));
  assert_eq!(empty.len(), 1);
  assert!(empty[0].contains("没有计入"), "{empty:?}");
}

#[test]
fn proposal_runs_count_only_cases_using_selected_proposals() {
  let text = "## Proposed language features\ndecorators\nimport-defer\nsource-phase-imports\nsource-phase-imports-module-source\n\n## Standard language features\nBigInt\nexplicit-resource-management\n";
  let features = Features::from_features_txt(text);
  let meta = |names: &[&str]| Meta {
    features: names.iter().map(|s| (*s).to_owned()).collect(),
    ..Meta::default()
  };
  let defer = Proposals::IMPORT_DEFER;
  // ES2026 运行不计任何提案用例。
  assert_eq!(
    features.select(&meta(&["BigInt"]), Proposals::NONE),
    Selection::Counted
  );
  assert_eq!(
    features.select(&meta(&["explicit-resource-management"]), Proposals::NONE),
    Selection::OutOfScope
  );
  // 提案运行：至少用到一个所选提案，其余 feature 在 ES2026 中。
  assert_eq!(
    features.select(&meta(&["import-defer", "BigInt"]), defer),
    Selection::Counted
  );
  assert_eq!(
    features.select(&meta(&["BigInt"]), defer),
    Selection::Es2026Only
  );
  assert_eq!(
    features.select(&meta(&["import-defer", "decorators"]), defer),
    Selection::OutOfScope
  );
  assert_eq!(
    features.select(
      &meta(&["source-phase-imports-module-source"]),
      Proposals::SOURCE_PHASE_IMPORTS
    ),
    Selection::Counted
  );
}

#[test]
fn proposal_lists_parse_feature_names() {
  assert_eq!(parse_proposals("all"), Ok(Proposals::ALL));
  assert_eq!(
    parse_proposals("decorators, import-defer"),
    Ok(Proposals::DECORATORS.union(Proposals::IMPORT_DEFER))
  );
  assert!(parse_proposals("").is_err());
  assert!(parse_proposals("Temporal").is_err());
  assert_eq!(
    proposal_names(Proposals::ALL),
    [
      "explicit-resource-management",
      "decorators",
      "source-phase-imports",
      "import-defer"
    ]
  );
}
