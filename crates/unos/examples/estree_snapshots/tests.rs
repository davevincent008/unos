use super::compare::{Comparison, compare};
use super::json::Json;
use super::{Record, Report, check, decode, options, snapshot_path};
use bumpalo::Bump;
use std::borrow::Cow;
use std::collections::BTreeSet;
use std::path::Path;
use unos_parser::{Language, SourceType};

fn parse(text: &str) -> Json<'_> {
  Json::parse(text).unwrap()
}

/// `(路径, 汇总字段)`；一致时为 `None`。
fn difference(expected: &str, actual: &str) -> Option<(String, String)> {
  match compare("program", &parse(expected), &parse(actual)) {
    Comparison::Same(_) => None,
    Comparison::Differs(found) => Some((found.path, found.field)),
  }
}

fn pass() -> Record {
  Record::Pass(BTreeSet::new())
}

fn at(path: &str, field: &str) -> Option<(String, String)> {
  Some((path.to_owned(), field.to_owned()))
}

#[test]
fn json_values() {
  let string = |bytes: &'static [u8]| Json::String(Cow::Borrowed(bytes));
  for (text, value) in [
    (" null ", Json::Null),
    ("true", Json::Bool(true)),
    ("-1.5e3", Json::Number(-1500.0)),
    ("1e400", Json::Number(f64::INFINITY)),
    (r#""""#, string(b"")),
    (r#""a\n\u0041\\""#, string(b"a\nA\\")),
    (r#""\ud83d\ude00""#, string("😀".as_bytes())),
    // 孤立的代理项按 WTF-8 存放
    (r#""\ud800\u0041""#, string(b"\xED\xA0\x80A")),
    (r#""\ude00""#, string(b"\xED\xB8\x80")),
    ("[]", Json::Array(vec![])),
    (
      r#"{ "a": [1, null] }"#,
      Json::Object(vec![(
        "a",
        Json::Array(vec![Json::Number(1.0), Json::Null]),
      )]),
    ),
  ] {
    assert_eq!(parse(text), value, "{text}");
  }
  for text in [
    "",
    "nul",
    "[1",
    "[1,]",
    "{\"a\" 1}",
    "\"a",
    "1 2",
    "\"\\x\"",
  ] {
    assert!(Json::parse(text).is_err(), "{text}");
  }
}

#[test]
fn reports_the_first_difference() {
  assert_eq!(
    difference(r#"{"type":"A","a":1}"#, r#"{"a":1,"type":"A"}"#),
    None
  );
  assert_eq!(
    difference(
      r#"{"type":"A","b":[{"type":"B","end":1}]}"#,
      r#"{"type":"A","b":[{"type":"B","end":2}]}"#
    ),
    at("program.b[0].end", "B.end")
  );
  // 类型不同时只报告类型
  assert_eq!(
    difference(r#"{"start":0,"type":"A"}"#, r#"{"start":1,"type":"B"}"#),
    at("program.type", "A.type")
  );
  // 缺少与多出的字段、列表长度
  for (expected, actual) in [
    (r#"{"type":"A","b":null}"#, r#"{"type":"A"}"#),
    (r#"{"type":"A"}"#, r#"{"type":"A","b":null}"#),
    (r#"{"type":"A","b":[1]}"#, r#"{"type":"A","b":[1,2]}"#),
    (r#"{"type":"A","b":[]}"#, r#"{"type":"A","b":{}}"#),
  ] {
    assert_eq!(
      difference(expected, actual),
      at("program.b", "A.b"),
      "{expected} {actual}"
    );
  }
}

/// 名单中的字段只在快照缺少它时放过。
#[test]
fn skips_listed_missing_fields() {
  let node = |fields: &str| format!(r#"{{"type":"TSModuleDeclaration"{fields}}}"#);
  let attributes = |items: &str| node(&format!(r#","attributes":[{items}]"#));
  let compared = compare("program", &parse(&node("")), &parse(&attributes("1")));
  assert_eq!(compared, Comparison::Same(BTreeSet::from([0])));

  let differs = at("program.attributes", "TSModuleDeclaration.attributes");
  assert_eq!(difference(&attributes(""), &attributes("")), None);
  assert_eq!(difference(&attributes(""), &attributes("1")), differs);
  assert_eq!(difference(&attributes(""), &node("")), differs);
  assert_eq!(
    difference(r#"{"type":"A"}"#, r#"{"type":"A","attributes":[]}"#),
    at("program.attributes", "A.attributes")
  );
}

/// JSON 表示不了的值，快照写成带前缀的字符串。
#[test]
fn literal_values_without_a_json_form() {
  for (expected, actual) in [
    (
      r#"{"value":"(BigInt) 1n","bigint":"1"}"#,
      r#"{"value":null,"bigint":"1"}"#,
    ),
    (
      r#"{"value":"(RegExp) /a/","regex":{}}"#,
      r#"{"value":null,"regex":{}}"#,
    ),
    (r#"{"value":"(Number) Infinity"}"#, r#"{"value":1e400}"#),
  ] {
    assert_eq!(difference(expected, actual), None, "{expected}");
  }
  for (expected, actual) in [
    (r#"{"value":"(BigInt) 1n"}"#, r#"{"value":null}"#),
    (
      r#"{"value":"(BigInt) 1n","bigint":"1"}"#,
      r#"{"value":"(BigInt) 2n","bigint":"1"}"#,
    ),
    (r#"{"value":"a"}"#, r#"{"value":1e400}"#),
  ] {
    assert!(difference(expected, actual).is_some(), "{expected}");
  }
}

fn record(source: &str, program: &str) -> Record {
  let snapshot = format!(r#"{{"program":{program},"comments":[]}}"#);
  check(source, &snapshot, options("a.js"), false, &Bump::new())
}

#[test]
fn judges_a_source_file() {
  let empty =
    r#"{"type":"Program","start":0,"end":0,"sourceType":"script","hashbang":null,"body":[]}"#;
  assert_eq!(record("", empty), pass());
  assert!(matches!(record(" ", empty), Record::Mismatch(found) if found.field == "Program.end"));
  assert!(matches!(record("a b", empty), Record::Rejected(_)));
  // 语法树一致时再比较注释
  let commented = empty.replace(r#""end":0"#, r#""end":4"#);
  assert!(
    matches!(record("// a", &commented), Record::Mismatch(found) if found.path == "comments")
  );
  // 生成快照的引擎接受的正则被拒绝，是解析器的问题
  let regexp = |value: &str| format!(r#"{{"body":[{{"regex":{{}},"value":{value}}}]}}"#);
  assert_eq!(record("/(/;", &regexp("null")), Record::InvalidRegExp);
  assert!(matches!(
    record("/(/;", &regexp("\"(RegExp) /(/\"")),
    Record::Rejected(_)
  ));
}

#[test]
fn finds_the_snapshot_of_a_source_file() {
  for (case, snapshot) in [
    ("js/pass/0a.js", "suite/js/pass/snapshots/0a.snapshot.json"),
    (
      "js/pass/0a.module.js",
      "suite/js/pass/snapshots/0a.snapshot.json",
    ),
    (
      "jsx/pass/0b.jsx",
      "suite/jsx/pass/snapshots/0b.snapshot.json",
    ),
  ] {
    assert_eq!(snapshot_path(Path::new("suite"), case), Path::new(snapshot));
  }
}

#[test]
fn the_extension_selects_the_language() {
  assert_eq!(options("js/pass/0a.js").language, Language::JavaScript);
  assert_eq!(options("jsx/pass/0b.jsx").language, Language::Jsx);
  for (case, language, source_type) in [
    ("0c.ts", Language::TypeScript, SourceType::Script),
    ("0c.module.ts", Language::TypeScript, SourceType::Module),
    ("0c.module.tsx", Language::Tsx, SourceType::Module),
    (
      "0c.d.ts",
      Language::TypeScriptDeclaration,
      SourceType::Script,
    ),
    (
      "0c.module.d.ts",
      Language::TypeScriptDeclaration,
      SourceType::Module,
    ),
  ] {
    let options = options(&format!("ts/pass/{case}"));
    assert_eq!(
      (options.language, options.source_type),
      (language, source_type),
      "{case}"
    );
  }
}

#[test]
fn decodes_source_files() {
  let decoded = |bytes: &[u8]| decode(bytes.to_vec());
  assert_eq!(decoded("a😀".as_bytes()).unwrap(), "a😀");
  // 只去掉一个 BOM
  let source = "\u{FEFF}\u{FEFF}a";
  assert_eq!(decoded(source.as_bytes()).unwrap(), "\u{FEFF}a");
  let utf16: Vec<u8> = "\u{FEFF}a😀"
    .encode_utf16()
    .flat_map(u16::to_le_bytes)
    .collect();
  assert_eq!(decoded(&utf16).unwrap(), "a😀");
  assert!(decoded(&utf16[..utf16.len() - 1]).is_err());
  assert!(decoded(b"\xFF\xFE\x00\xD8").is_err());
  assert!(decoded(b"\x80").is_err());
}

/// 各行分开统计，门禁逐行检查；`ts/pass` 再按语言分行。
#[test]
fn counts_each_line_separately() {
  let cases = [
    "js/pass/a.js",
    "jsx/pass/b.jsx",
    "ts/pass/c.ts",
    "ts/pass/d.module.ts",
    "ts/pass/e.tsx",
    "ts/pass/f.d.ts",
  ]
  .map(str::to_owned);
  let totals = |report: &Report<'_>| report.tallies.map(|tally| (tally.passed, tally.total));

  let mut records = [(); 6].map(|()| pass());
  let report = Report::build(&cases, &records);
  assert_eq!(totals(&report), [(1, 1), (1, 1), (2, 2), (1, 1), (1, 1)]);
  assert!(report.gate("").is_empty());

  records[3] = Record::Rejected(String::new());
  let report = Report::build(&cases, &records);
  assert_eq!(totals(&report), [(1, 1), (1, 1), (1, 2), (1, 1), (1, 1)]);
  assert_eq!(report.gate(""), ["TypeScript 通过 1/2，未达 100%"]);

  // 只跑一部分时，其余各行可以为空
  let records = [(); 5].map(|()| pass());
  let report = Report::build(&cases[..5], &records);
  assert_eq!(report.gate(""), ["声明文件 没有计入任何文件"]);
  assert!(report.gate("ts/").is_empty());
  assert_eq!(Report::build(&[], &[]).gate("js/"), ["没有计入任何文件"]);
}

/// 缺少的字段一次都没有用到时，名单过时；只跑一部分文件时不判断。
#[test]
fn unused_missing_fields_are_stale() {
  let cases = ["ts/pass/a.ts".to_owned()];
  let records = [pass()];
  let report = Report::build(&cases, &records);
  assert_eq!(
    report.stale(""),
    ["TSModuleDeclaration.attributes 不再是差异，应从差异名单中删除"]
  );
  assert!(report.stale("ts/").is_empty());

  let records = [Record::Pass(BTreeSet::from([0]))];
  assert!(Report::build(&cases, &records).stale("").is_empty());
}

#[test]
fn listed_files_do_not_count() {
  let (_, files) = super::differences::DIFFERENCES[0];
  let listed = files[0].to_owned();
  let cases = [listed, "js/pass/a.js".to_owned(), "js/pass/b.js".to_owned()];
  let javascript = |report: &Report<'_>| (report.tallies[0].passed, report.tallies[0].total);
  let rejected = || Record::Rejected(String::new());

  let records = [rejected(), pass(), Record::NoSnapshot];
  let report = Report::build(&cases, &records);
  assert_eq!(javascript(&report), (1, 1));
  assert!(report.stale("js/").is_empty() && report.gate("js/").is_empty());

  // 名单过时、有文件未通过
  let records = [pass(), rejected(), pass()];
  let report = Report::build(&cases, &records);
  assert_eq!(javascript(&report), (1, 2));
  assert_eq!(
    (report.stale("js/").len(), report.gate("js/").len()),
    (1, 1)
  );

  // 名单不掩盖输出失败
  let records = [Record::Failed(String::new()), pass(), pass()];
  assert_eq!(Report::build(&cases, &records).gate("js/").len(), 1);
}
