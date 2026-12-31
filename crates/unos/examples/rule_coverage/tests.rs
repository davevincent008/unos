use super::cite::{Tag, scan_comment, scan_file};
use super::comments::{comment_part, is_test_path};
use super::spec::{Grammar, Spec, Unit, parse_toc};
use super::{Row, Test262Hits, check_citations, esid, gate, in_filter};
use std::collections::BTreeSet;

/// 仿照 ecmarkup 输出的最小页面：两节定义文法（其一在附录），一个早期错误条款含两组共三条。
const INDEX: &str = r#"<ol class="toc"><li><a href="p.html#sec-x" title="X Things"><span class="secnum">13.9</span> X</a></li><li><a href="p.html#sec-x-ee" title="Static Semantics: Early Errors"><span class="secnum">13.9.1</span> EE</a></li><li><a href="p.html#sec-y" title="Y &amp; Z"><span class="secnum">B.1.1</span></a></li></ol>"#;

const PAGE: &str = r##"
<emu-clause id="sec-x">
  <h1><span class="secnum">13.9</span> X Things</h1>
  <emu-grammar type="definition"><emu-production name="Foo" params="Yield" id="prod-Foo">
    <emu-nt><a href="#prod-Foo">Foo</a></emu-nt> <emu-geq>:</emu-geq> <emu-rhs><emu-t>foo</emu-t></emu-rhs>
  </emu-production>
  <emu-production name="FooChar" type="lexical" id="prod-FooChar">
    <emu-nt>FooChar</emu-nt> <emu-geq>::</emu-geq> <emu-rhs>x</emu-rhs>
  </emu-production></emu-grammar>
  <emu-clause id="sec-x-ee">
    <h1><span class="secnum">13.9.1</span> Static Semantics: Early Errors</h1>
    <emu-grammar><emu-production name="Foo" collapsed=""><emu-nt>Foo</emu-nt></emu-production></emu-grammar>
    <ul>
      <li>It is a Syntax Error if <emu-xref>IsStrict</emu-xref>(this) is <emu-val>true</emu-val>.</li>
      <li>It is a Syntax Error if foo &amp; bar.
        <ul><li>nested does not count</li></ul>
      </li>
    </ul>
    <emu-note><ul><li>notes do not count</li></ul></emu-note>
    <emu-grammar><emu-production name="Bar" collapsed=""></emu-production></emu-grammar>
    <ul><li>Third.</li></ul>
  </emu-clause>
</emu-clause>
<emu-annex id="sec-y"><emu-grammar type="definition"><emu-production name="Baz" type="lexical" id="prod-annexB-Baz">
  <emu-nt>Baz</emu-nt> <emu-geq>::</emu-geq> <emu-rhs>z</emu-rhs>
</emu-production></emu-grammar></emu-annex>"##;

fn spec() -> Spec {
  Spec::build(INDEX, &[("p", PAGE.to_owned())])
}

#[test]
fn toc_maps_clause_ids_to_sections() {
  let toc = parse_toc(INDEX);
  assert_eq!(toc["sec-x"].section, "13.9");
  assert_eq!(toc["sec-x-ee"].title, "Static Semantics: Early Errors");
  assert_eq!(toc["sec-y"].title, "Y & Z");
  assert_eq!(toc["sec-y"].section, "B.1.1");
}

#[test]
fn extracts_productions_and_numbered_early_errors() {
  let spec = spec();
  let productions: Vec<_> = spec
    .units
    .iter()
    .filter_map(|u| match u {
      Unit::Production {
        section,
        name,
        grammar,
        ..
      } => Some((section.as_str(), name.as_str(), *grammar)),
      Unit::EarlyError { .. } => None,
    })
    .collect();
  assert_eq!(
    productions,
    [
      ("13.9", "Foo", Grammar::Syntactic),
      ("13.9", "FooChar", Grammar::Lexical),
      ("B.1.1", "Baz", Grammar::Lexical),
    ]
  );
  let early: Vec<_> = spec
    .units
    .iter()
    .filter_map(|u| match u {
      Unit::EarlyError {
        section,
        index,
        productions,
        summary,
        ..
      } => Some((
        section.as_str(),
        *index,
        productions.join(","),
        summary.clone(),
      )),
      Unit::Production { .. } => None,
    })
    .collect();
  assert_eq!(early.len(), 3);
  assert_eq!(early[0].0, "13.9.1");
  assert_eq!(early[0].1, 1);
  assert_eq!(early[0].2, "Foo");
  assert_eq!(
    early[0].3,
    "It is a Syntax Error if IsStrict (this) is true."
  );
  assert!(early[1].3.contains("foo & bar"));
  assert_eq!((early[2].1, early[2].2.as_str()), (3, "Bar"));
  assert_eq!(spec.early_error_count("13.9.1"), 3);
  assert_eq!(spec.early_error_count("13.9"), 0);
}

#[test]
fn scans_citations_with_editions_and_tags() {
  let found =
    scan_comment(" ES2026 §13.15.1、§8.6.4. ES2025 §14.2 Block；续行 §B.3.2 EE#2, §12.10.1 rule");
  assert_eq!(
    found,
    [
      (2026, "13.15.1".to_owned(), None),
      (2026, "8.6.4".to_owned(), None),
      (
        2025,
        "14.2".to_owned(),
        Some(Tag::Production("Block".to_owned()))
      ),
      (2025, "B.3.2".to_owned(), Some(Tag::EarlyError(2))),
      (2025, "12.10.1".to_owned(), None),
    ]
  );
  assert_eq!(
    scan_comment(" §15.7.1"),
    [(2026, "15.7.1".to_owned(), None)]
  );
  // 其他文档的节号不计
  assert_eq!(
    scan_comment(" ES2026 §12.1；JSX 草案 `d614ce76` §1.5.2、§1.5.3.1；ES2026 §12.2"),
    [
      (2026, "12.1".to_owned(), None),
      (2026, "12.2".to_owned(), None),
    ]
  );
}

#[test]
fn finds_comments_outside_strings() {
  assert_eq!(comment_part("  // ES2026 §1"), Some(" ES2026 §1"));
  assert_eq!(comment_part(r#"let a = "https://x"; // §2"#), Some(" §2"));
  assert_eq!(comment_part(r#"let a = "// §3";"#), None);
}

#[test]
fn scans_only_test_code() {
  assert!(is_test_path("crates/unos-parser/src/tests/labels.rs"));
  assert!(is_test_path("crates/unos-parser/src/parser/lexer/tests.rs"));
  assert!(!is_test_path("crates/unos-parser/src/parser/error_kind.rs"));
  let source = "// ES2026 §1\nfn a() {\n  #[cfg(test)]\n  let x = 1;\n  // ES2026 §3\n}\n#[cfg(test)]\nmod tests {\n  // ES2026 §2\n}\n";
  let found = scan_file("crates/x/src/lib.rs", source);
  assert_eq!(found.len(), 1);
  assert_eq!((found[0].section.as_str(), found[0].line), ("2", 9));
}

#[test]
fn validates_tags_against_the_spec() {
  let spec = spec();
  let citations = scan_file(
    "crates/x/tests/a.rs",
    "// ES2026 §13.9 Foo\n// §13.9.1 EE#3\n// §13.9.1 EE#4\n// §13.9.1 Foo\n// §13.9 Baz\n// §13.9 FooBar\n// §99.1\n// ES2019 §13.9\n",
  );
  let checked = check_citations(&spec, &citations);
  assert_eq!(
    checked.productions,
    BTreeSet::from([("13.9".to_owned(), "Foo".to_owned())])
  );
  assert_eq!(
    checked.early_errors,
    BTreeSet::from([("13.9.1".to_owned(), 3)])
  );
  // `§13.9.1 Foo` 跟在早期错误条款后，是说明文字；`§13.9 FooBar` 不是产生式名，也是说明文字；
  // `§13.9 Baz` 跟在定义文法的节后，但 Baz 定义在 §B.1.1
  assert_eq!(checked.problems.len(), 3, "{:?}", checked.problems);
  assert!(checked.problems[0].contains("只有 3 条"));
  assert!(checked.problems[1].contains("§13.9 没有定义产生式 Baz"));
  assert!(checked.problems[2].contains("没有 §99.1"));
  assert_eq!(checked.old_editions.len(), 1);
}

#[test]
fn gate_requires_a_tag_for_every_unit() {
  let spec = spec();
  let unmet = |source: &str| {
    let checked = check_citations(&spec, &scan_file("crates/x/tests/a.rs", source));
    let rows: Vec<Row<'_>> = spec
      .units
      .iter()
      .map(|unit| Row::new(unit, &checked, None))
      .collect();
    gate(&rows)
  };
  let tags =
    "// ES2026 §13.9 Foo\n// §13.9 FooChar\n// §B.1.1 Baz\n// §13.9.1 EE#1\n// §13.9.1 EE#2\n";
  assert_eq!(unmet(&format!("{tags}// §13.9.1 EE#3\n")), None);
  // 只引用所在的节不算覆盖
  let reason = unmet(&format!("{tags}// §13.9.1\n"));
  assert_eq!(reason.as_deref(), Some("规则级覆盖 5/6，未达 100%"));
  assert!(gate(&[]).is_some());
}

#[test]
fn reads_esid_and_matches_units() {
  assert_eq!(
    esid("/*---\nesid: sec-x-ee\ndescription: d\n---*/"),
    Some("sec-x-ee")
  );
  assert_eq!(esid("/*---\ndescription: d\n---*/"), None);
  let spec = spec();
  let mut hits = Test262Hits {
    clauses: BTreeSet::new(),
    productions: BTreeSet::new(),
  };
  hits.add("sec-x-ee");
  hits.add("prod-FooChar");
  let covered: Vec<String> = spec
    .units
    .iter()
    .filter(|u| hits.covers(u))
    .map(Unit::tag)
    .collect();
  assert_eq!(
    covered,
    [
      "§13.9 FooChar",
      "§13.9.1 EE#1",
      "§13.9.1 EE#2",
      "§13.9.1 EE#3"
    ]
  );
}

#[test]
fn filter_matches_section_and_children() {
  assert!(in_filter("13.15", "13.15"));
  assert!(in_filter("13.15.1", "13.15"));
  assert!(!in_filter("13.151", "13.15"));
  assert!(in_filter("B.1", ""));
}
