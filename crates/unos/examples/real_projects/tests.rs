use super::case::Line;
use super::conformance::Outcome;
use super::projects::{PROJECTS, REJECTED};
use super::{Record, Report, gate, options_for, parse_args, project_of};
use unos_parser::{Language, ParseOptions, SourceType};

const LISTED: &[(&str, &[&str])] = &[("理由", &["zod/a.ts", "zod/b.ts"])];

fn report(entries: &[(&str, Outcome)]) -> Report {
  let files: Vec<String> = entries.iter().map(|(file, _)| (*file).to_owned()).collect();
  let records: Vec<Record> = entries
    .iter()
    .map(|(file, outcome)| Record {
      line: Line::of(file).unwrap(),
      outcome: outcome.clone(),
    })
    .collect();
  Report::build(&files, &records, LISTED)
}

fn wrong_reject() -> Outcome {
  Outcome::WrongReject("detail".to_owned())
}

#[test]
fn arguments() {
  let parse = |args: &[&str]| parse_args(args.iter().map(|arg| (*arg).to_owned()));
  let args = parse(&["--fetch", "--timeout", "3", "--dir", "x", "--require-all"]).unwrap();
  assert!(args.fetch && args.require_all);
  assert_eq!(args.timeout.as_secs(), 3);
  assert_eq!(args.dir.to_str(), Some("x"));
  assert!(!parse(&[]).unwrap().require_all);
  assert!(parse(&["--dir"]).is_err());
  assert!(parse(&["--timeout", "x"]).is_err());
  assert!(parse(&["--other"]).is_err());
}

#[test]
fn project_list_is_well_formed() {
  for (index, project) in PROJECTS.iter().enumerate() {
    assert_eq!(project.commit.len(), 40, "{}", project.name);
    assert!(!project.paths.is_empty(), "{}", project.name);
    let earlier = &PROJECTS[..index];
    assert!(earlier.iter().all(|other| other.name != project.name));
  }
  // 名单中的文件都属于某个项目
  for file in REJECTED.iter().flat_map(|(_, files)| *files) {
    project_of(file);
  }
}

#[test]
fn options_follow_extension_and_project() {
  let check = |file: &str, text: &str, language, source_type| {
    let expected = ParseOptions::default()
      .with_language(language)
      .with_source_type(source_type);
    let found = options_for(project_of(file), Line::of(file).unwrap(), file, text);
    assert_eq!(found, expected, "{file}");
  };
  let export = "export {};";
  check("node/a.js", "", Language::JavaScript, SourceType::CommonJs);
  check("node/a.mjs", "", Language::JavaScript, SourceType::Module);
  check("zod/a.js", "", Language::JavaScript, SourceType::Module);
  check("zod/a.cjs", "", Language::JavaScript, SourceType::CommonJs);
  check("material-ui/a.js", "", Language::Jsx, SourceType::Module);
  check("zod/a.jsx", "", Language::Jsx, SourceType::Module);
  check("zod/a.ts", "", Language::TypeScript, SourceType::Script);
  check("zod/a.ts", export, Language::TypeScript, SourceType::Module);
  check("zod/a.mts", "", Language::TypeScript, SourceType::Module);
  check("zod/a.tsx", export, Language::Tsx, SourceType::Module);
  let declaration = Language::TypeScriptDeclaration;
  check("zod/a.d.ts", "", declaration, SourceType::Script);
  check("zod/a.d.mts", "", declaration, SourceType::Module);
}

#[test]
fn listed_files_are_excused_only_for_syntax_errors() {
  let found = report(&[
    ("zod/a.ts", wrong_reject()),
    ("zod/b.ts", Outcome::Unsupported("X".to_owned())),
    ("zod/c.ts", wrong_reject()),
    ("zod/d.ts", Outcome::Pass),
  ]);
  assert_eq!(found.excused, 1);
  assert_eq!(found.projects["zod"].total, 3);
  assert_eq!(found.projects["zod"].passed, 1);
  assert_eq!(found.failures.len(), 2);
  assert_eq!(found.stale, ["zod/b.ts"]);
}

#[test]
fn accepted_or_missing_listed_files_are_stale() {
  let found = report(&[("zod/a.ts", Outcome::Pass)]);
  assert_eq!(found.stale, ["zod/a.ts", "zod/b.ts"]);
}

#[test]
fn panics_are_reported_and_counted_as_failures() {
  let found = report(&[("zod/c.ts", Outcome::Panic("boom".to_owned()))]);
  assert_eq!(found.panics, ["zod/c.ts boom"]);
  assert_eq!(found.failures.len(), 1);
}

#[test]
fn gate_requires_every_project_at_its_commit() {
  let files: Vec<String> = PROJECTS
    .iter()
    .map(|project| format!("{}/c.ts", project.name))
    .collect();
  let mut entries: Vec<(&str, Outcome)> = files
    .iter()
    .map(|file| (file.as_str(), Outcome::Pass))
    .collect();
  let mut commits: Vec<Option<String>> = PROJECTS
    .iter()
    .map(|project| Some(project.commit.to_owned()))
    .collect();
  assert!(gate(&report(&entries), &commits).is_empty());

  // 依次破坏三个条件：没有源文件、有文件未被接受、提交不符
  entries[1].1 = wrong_reject();
  entries.remove(0);
  commits[2] = None;
  let unmet = gate(&report(&entries), &commits);
  assert_eq!(unmet.len(), 3, "{unmet:?}");
  assert!(unmet[0].contains("没有计入任何源文件"));
  assert!(unmet[1].contains("0/1"));
  assert!(unmet[2].contains("未知"));
}
