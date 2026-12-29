use super::compare::compare;
use super::json::Json;
use super::{Record, Report, check, options, snapshot_path};
use bumpalo::Bump;
use std::borrow::Cow;
use std::path::Path;
use unos_parser::Language;

fn parse(text: &str) -> Json<'_> {
  Json::parse(text).unwrap()
}

/// `(路径, 汇总字段)`；一致时为 `None`。
fn difference(expected: &str, actual: &str) -> Option<(String, String)> {
  let found = compare("program", &parse(expected), &parse(actual))?;
  Some((found.path, found.field))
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
  assert_eq!(record("", empty), Record::Pass);
  assert!(matches!(record(" ", empty), Record::Mismatch(found) if found.field == "Program.end"));
  assert!(matches!(record("a b", empty), Record::Rejected(_)));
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
}

/// 各行分开统计，门禁逐行检查。
#[test]
fn counts_each_line_separately() {
  let cases = ["js/pass/a.js", "jsx/pass/b.jsx", "jsx/pass/c.jsx"].map(str::to_owned);
  let totals = |report: &Report<'_>| report.tallies.map(|tally| (tally.passed, tally.total));

  let records = [Record::Pass, Record::Pass, Record::Pass];
  let report = Report::build(&cases, &records);
  assert_eq!(totals(&report), [(1, 1), (2, 2)]);
  assert!(report.gate("").is_empty());

  let records = [Record::Pass, Record::Pass, Record::Rejected(String::new())];
  let report = Report::build(&cases, &records);
  assert_eq!(totals(&report), [(1, 1), (1, 2)]);
  assert_eq!(report.gate(""), ["JSX 通过 1/2，未达 100%"]);

  // 只跑一部分时，其余各行可以为空
  let records = [Record::Pass];
  let report = Report::build(&cases[..1], &records);
  assert_eq!(report.gate(""), ["JSX 没有计入任何文件"]);
  assert!(report.gate("js/").is_empty());
  assert_eq!(Report::build(&[], &[]).gate("js/"), ["没有计入任何文件"]);
}

#[test]
fn listed_files_do_not_count() {
  let (_, files) = super::differences::DIFFERENCES[0];
  let listed = files[0].to_owned();
  let cases = [listed, "js/pass/a.js".to_owned(), "js/pass/b.js".to_owned()];
  let javascript = |report: &Report<'_>| (report.tallies[0].passed, report.tallies[0].total);
  let rejected = || Record::Rejected(String::new());

  let records = [rejected(), Record::Pass, Record::NoSnapshot];
  let report = Report::build(&cases, &records);
  assert_eq!(javascript(&report), (1, 1));
  assert!(report.stale().is_empty() && report.gate("js/").is_empty());

  // 名单过时、有文件未通过
  let records = [Record::Pass, rejected(), Record::Pass];
  let report = Report::build(&cases, &records);
  assert_eq!(javascript(&report), (1, 2));
  assert_eq!((report.stale().len(), report.gate("js/").len()), (1, 1));

  // 名单不掩盖输出失败
  let records = [Record::Failed(String::new()), Record::Pass, Record::Pass];
  assert_eq!(Report::build(&cases, &records).gate("js/").len(), 1);
}
