use super::case::{
  Case, Diagnostic, Unit, baseline_names, decode, in_comment, looks_like_module, mask,
  parse_errors, parse_types, same_file, split,
};
use super::codes::{Class, Codes, TYPESCRIPT_COMMIT};
use super::verdicts::{self, Verdict};
use super::{
  Baseline, Expected, Line, LineReport, Outcome, Record, Report, Skip, Source, Tally, combine,
  differences, excuse, gate, render_failures, stale_differences, stale_verdicts,
};

fn codes(sources: &[(&str, &str)]) -> Codes {
  let sources: Vec<(String, String)> = sources
    .iter()
    .map(|(path, text)| ((*path).to_owned(), (*text).to_owned()))
    .collect();
  Codes::from_sources(&sources)
}

const MESSAGES: &str = r#"
var A = &Message{code: 1, category: CategoryError, key: "A_1", text: "A"}
var B = &Message{code: 2, category: CategoryError, key: "B_2", text: "B"}
var Cannot_find_name_0 = &Message{code: 2304, category: CategoryError, key: "C", text: "C"}
var Export_assignment = &Message{code: 1203, category: CategoryError, key: "D", text: "D"}
"#;

#[test]
fn codes_follow_their_reporting_sites() {
  let messages = ("diagnostics/diagnostics_generated.go", MESSAGES);
  let parser = (
    "parser/parser.go",
    "func a() {\n\tp.error(diagnostics.A)\n}\n",
  );
  let found = codes(&[messages, parser]);
  assert_eq!(found.class(1), Some(Class::Syntax));
  assert_eq!(found.class(2), None);

  // 只取诊断码的引用和注释不是产生位置
  let references = (
    "compiler/program.go",
    "var x = []int32{\n\tdiagnostics.A.Code(),\n}\n// diagnostics.A\n",
  );
  let found = codes(&[messages, parser, references]);
  assert_eq!(found.class(1), Some(Class::Syntax));

  let plain = (
    "checker/checker.go",
    "func b() {\n\tc.error(node, diagnostics.A)\n}\n",
  );
  let found = codes(&[messages, parser, plain]);
  assert_eq!(found.class(1), Some(Class::Mixed));
}

#[test]
fn checker_codes_depend_on_the_call() {
  let messages = ("diagnostics/diagnostics_generated.go", MESSAGES);
  let class_of = |source: &str| {
    let found = codes(&[messages, ("checker/checker.go", source)]);
    (found.class(1), found.class(2))
  };
  let syntax = Some(Class::Syntax);
  assert_eq!(
    class_of(
      "func f() {\n\tc.grammarErrorOnNode(g(\")\"), diagnostics.A)\n\tc.error(node, diagnostics.B)\n}\n"
    ),
    (syntax, None)
  );
  assert_eq!(
    class_of("func f() {\n\tc.checkGrammarModuleElementContext(node, diagnostics.A)\n}\n"),
    (syntax, None)
  );
  assert_eq!(
    class_of("func (c *Checker) checkGrammarX() bool {\n\tc.error(node, diagnostics.A)\n}\n"),
    (syntax, None)
  );
  // 诊断经变量传入
  assert_eq!(
    class_of(
      "func f() {\n\tm := diagnostics.A\n\tc.checkGrammarModuleElementContext(node, m)\n\tc.error(node, diagnostics.B)\n}\n"
    ),
    (syntax, None)
  );
  assert_eq!(
    class_of(
      "func f() {\n\tm := core.IfElse(js,\n\t\tdiagnostics.A,\n\t\tdiagnostics.B)\n\tc.checkGrammarModuleElementContext(node, m)\n}\n"
    ),
    (syntax, syntax)
  );
  // 传入的变量来自函数调用：来源不明
  assert_eq!(
    class_of("func f() {\n\tc.error(node, diagnostics.A)\n\tc.grammarErrorOnNode(node, m)\n}\n"),
    (Some(Class::Mixed), None)
  );
}

#[test]
fn codes_with_fixed_classes() {
  let found = codes(&[
    ("diagnostics/diagnostics_generated.go", MESSAGES),
    (
      "checker/grammarchecks.go",
      "func (c *Checker) checkGrammarX() {\n\tf(diagnostics.Cannot_find_name_0, diagnostics.Export_assignment)\n}\n",
    ),
  ]);
  assert_eq!(found.class(2304), None);
  assert_eq!(found.class(1203), Some(Class::Options));
  assert_eq!(found.count(Class::Options), 1);
}

#[test]
fn sites_outside_the_checker() {
  let messages = ("diagnostics/diagnostics_generated.go", MESSAGES);
  let parser = (
    "parser/parser.go",
    "func a() {\n\tp.error(diagnostics.A)\n}\n",
  );
  // tsconfig 的诊断不会出现在源文件上
  let config = (
    "tsoptions/tsconfigparsing.go",
    "func b() {\n\tast.NewDiagnostic(diagnostics.A)\n}\n",
  );
  let found = codes(&[messages, parser, config]);
  assert_eq!(found.class(1), Some(Class::Syntax));
  // `GetResolutionModeOverride` 用传入的 `grammarErrorOnNode` 报告
  let callback = "func (node *X) Get(grammarErrorOnNode func(node *Node, message *diagnostics.Message) bool) {\n\tif grammarErrorOnNode != nil {\n\t\tgrammarErrorOnNode(node, diagnostics.A)\n\t}\n}\n";
  let found = codes(&[messages, ("ast/ast.go", callback)]);
  assert_eq!(found.class(1), Some(Class::Syntax));
}

#[test]
fn split_single_file_drops_option_lines() {
  let case = split(
    "// @target: es5\r\nlet a;\r\n//@Strict: true;\r\nlet b;",
    "x.ts",
  );
  assert_eq!(
    case.units,
    [Unit {
      name: "x.ts".to_owned(),
      text: "let a;\nlet b;".to_owned(),
    }]
  );
  assert!(case.has_option("target", "ES5"));
  assert!(case.has_option("strict", "true"));
}

#[test]
fn split_multiple_files() {
  let source = "// 说明\n// @Filename: a.ts\nlet a;\n// @filename: b.tsx\n\nlet b;\n";
  let units: Vec<(String, String)> = split(source, "x.ts")
    .units
    .into_iter()
    .map(|unit| (unit.name, unit.text))
    .collect();
  // 与上游一样丢掉每个文件开头的空行
  assert_eq!(
    units,
    [
      ("a.ts".to_owned(), "let a;".to_owned()),
      ("b.tsx".to_owned(), "let b;\n".to_owned()),
    ]
  );
}

#[test]
fn decode_reads_byte_order_marks() {
  assert_eq!(decode(b"\xEF\xBB\xBFlet"), "let");
  assert_eq!(decode(b"\xFF\xFEa\0b\0"), "ab");
  assert_eq!(decode(b"\xFE\xFF\0a\0b"), "ab");
  assert_eq!(decode(b"a\xFF"), "a\u{FFFD}");
}

fn diagnostic(file: &str, line: usize, column: usize, code: u32) -> Diagnostic {
  Diagnostic {
    file: file.to_owned(),
    line,
    column,
    code,
  }
}

#[test]
fn errors_come_from_the_summary() {
  let text = "error TS5101: global\r\na(1).ts(2,3): error TS1005: ';' expected.\r\n  nested\r\n\x1b[96mb.ts\x1b[0m:\x1b[93m4\x1b[0m:\x1b[93m5\x1b[0m - \x1b[91merror\x1b[0m\x1b[90m TS2304: \x1b[0mx\r\n\r\n==== a(1).ts (1 errors) ====\r\nc.ts(1,1): error TS1: source text\r\n";
  assert_eq!(
    parse_errors(text),
    [
      diagnostic("a(1).ts", 2, 3, 1005),
      diagnostic("b.ts", 4, 5, 2304),
    ]
  );
}

#[test]
fn types_list_compiled_files() {
  let text =
    "//// [tests/cases/compiler/a.ts] ////\r\n\r\n=== a.ts ===\r\nlet x;\r\n=== /b.ts ===\r\n";
  assert_eq!(parse_types(text), ["a.ts", "/b.ts"]);
}

#[test]
fn file_names_match_across_directories() {
  assert!(same_file("a.ts", "./A.ts"));
  assert!(same_file("/a.ts", "a.ts"));
  assert!(same_file("/proj/src/a.ts", "src/a.ts"));
  assert!(same_file("src/a.ts", "src/x/../a.ts"));
  assert!(!same_file("ba.ts", "a.ts"));
  assert!(!same_file("a.ts", "src/a.ts"));
}

#[test]
fn baselines_include_every_configuration() {
  let mut names: Vec<String> = [
    "a(target=es2015).errors.txt",
    "a(target=es2015).types",
    "a(target=esnext).types",
    "a.b.types",
    "a.js",
    "ab.types",
  ]
  .map(str::to_owned)
  .to_vec();
  names.sort_unstable();
  assert_eq!(
    baseline_names(&names, "a"),
    ["a", "a(target=es2015)", "a(target=esnext)"]
  );
  assert_eq!(baseline_names(&names, "a.b"), ["a.b"]);
  // 用例 `a.js.ts`：去掉后缀后比 stem 短，不能越界
  assert!(baseline_names(&names, "a.js").is_empty());
}

#[test]
fn module_detection() {
  let detect = |text: &str| looks_like_module(&mask(text));
  for text in [
    "import a from 'a';",
    "import 'a'",
    "let a;\nexport { a };",
    "/* import */ export default 1",
    "f(import.meta.url)",
    "{ }\nexport {};",
    "@dec export class C {}",
    "import a = require('a');",
    "export import a = N.a;",
  ] {
    assert!(detect(text), "{text:?}");
  }
  for text in [
    "import('a')",
    "// export {}\n/*\nexport {}\n*/ let a;",
    "'\\'\\nexport {}'; `\nexport {}\n`;",
    "namespace N {\n  export let a;\n}",
    "a.export",
    "'unterminated\\",
    "export as namespace Foo;",
    "import a = N.a;",
    "import /* c */ await = foo.await;",
  ] {
    assert!(!detect(text), "{text:?}");
  }
}

#[test]
fn diagnostics_inside_comments() {
  let text = "/**\n * @import\n */\nlet 名 = '/*'; // x\n";
  let masked = mask(text);
  assert_eq!(masked.len(), text.len());
  let inside = |line, column| in_comment(text, &masked, &diagnostic("a.js", line, column, 1));
  assert!(inside(2, 4));
  // 行末的换行仍在注释中
  assert!(inside(2, 11));
  assert!(!inside(4, 1));
  assert!(!inside(4, 10));
  assert!(inside(4, 15));
  assert!(!inside(9, 1));
  // 源码中的 NUL 不是注释
  let nul = "a\0b";
  assert!(!in_comment(
    nul,
    &mask(nul),
    &diagnostic("a.ts", 1, 2, 1127)
  ));
}

#[test]
fn lines_follow_extensions() {
  assert_eq!(Line::of("a.ts"), Some(Line::TypeScript));
  assert_eq!(Line::of("a.CTS"), Some(Line::TypeScript));
  assert_eq!(Line::of("a.d.mts"), Some(Line::Declaration));
  assert_eq!(Line::of("/b.d.css.ts"), Some(Line::Declaration));
  assert_eq!(Line::of("/b.d.x/a.ts"), Some(Line::TypeScript));
  assert_eq!(Line::of("a.jsx"), Some(Line::Jsx));
  assert_eq!(Line::of("a.cjs"), Some(Line::JavaScript));
  assert_eq!(Line::of("package.json"), None);
}

#[test]
fn expectation_uses_syntax_codes_first() {
  let found = codes(&[
    ("diagnostics/diagnostics_generated.go", MESSAGES),
    (
      "parser/parser.go",
      "func a() {\n\tp.error(diagnostics.A)\n}\n",
    ),
  ]);
  let expect = |text: &str, errors: Vec<Diagnostic>, compiled: &[&str]| {
    let unit = Unit {
      name: "a.ts".to_owned(),
      text: text.to_owned(),
    };
    let baseline = Baseline {
      errors,
      compiled: Some(compiled.iter().map(|s| (*s).to_owned()).collect()),
    };
    baseline.expect(&Source::new(&unit, &Case::default()), None, &found)
  };
  let syntax = vec![diagnostic("a.ts", 1, 1, 1), diagnostic("a.ts", 1, 1, 2)];
  assert_eq!(
    expect("x", syntax.clone(), &["a.ts"]),
    Expected::Reject(vec![1])
  );
  assert_eq!(expect("// x", syntax, &["a.ts"]), Expected::Accept);
  let other = vec![diagnostic("a.ts", 1, 1, 2), diagnostic("b.ts", 1, 1, 1)];
  assert_eq!(expect("x", other, &["a.ts"]), Expected::Accept);
  assert_eq!(
    expect("x", Vec::new(), &["b.ts"]),
    Expected::Skip(Skip::NotCompiled, Vec::new())
  );
  // 上游的占位文件没有被解析，即使 `.types` 基线列出它。
  assert_eq!(
    expect("content not parsed\n", Vec::new(), &["a.ts"]),
    Expected::Skip(Skip::NotCompiled, Vec::new())
  );
  assert_eq!(
    expect("// @ts-ignore\nx", Vec::new(), &["a.ts"]),
    Expected::Skip(Skip::Suppressed, Vec::new())
  );
}

/// 只有有意不检查的诊断时不计入；另有其他语法类诊断时仍须拒绝。
#[test]
fn unchecked_codes_do_not_count() {
  let found = codes(&[
    (
      "diagnostics/diagnostics_generated.go",
      "var A = &Message{code: 1, category: CategoryError}\nvar I = &Message{code: 2667, category: CategoryError}\nvar J = &Message{code: 7059, category: CategoryError}\nvar K = &Message{code: 7060, category: CategoryError}\n",
    ),
    (
      "checker/checker.go",
      "func f() {\n\tc.grammarErrorOnFirstToken(node, diagnostics.I)\n\tc.grammarErrorOnNode(node, diagnostics.A)\n\tc.grammarErrorOnNode(node, diagnostics.J)\n\tc.grammarErrorOnNode(node, diagnostics.K)\n}\n",
    ),
  ]);
  for code in [2667, 7059, 7060] {
    assert_eq!(found.class(code), Some(Class::Unchecked), "TS{code}");
  }
  let unit = Unit {
    name: "a.ts".to_owned(),
    text: "x".to_owned(),
  };
  let expect = |errors: &[u32]| {
    let baseline = Baseline {
      errors: errors
        .iter()
        .map(|code| diagnostic("a.ts", 1, 1, *code))
        .collect(),
      compiled: None,
    };
    baseline.expect(&Source::new(&unit, &Case::default()), None, &found)
  };
  assert_eq!(
    expect(&[2307, 2667]),
    Expected::Skip(Skip::Unchecked, vec![2667])
  );
  assert_eq!(expect(&[1, 2667]), Expected::Reject(vec![1]));
  assert_eq!(
    expect(&[7059, 7060]),
    Expected::Skip(Skip::Unchecked, vec![7059, 7060])
  );
  assert_eq!(expect(&[1, 7059, 7060]), Expected::Reject(vec![1]));
}

/// 产生位置不明的诊断按名单判定；TS2300 不在名单中时是普通诊断，由其余的诊断码决定。
#[test]
fn verdicts_decide_mixed_codes() {
  let found = codes(&[
    (
      "diagnostics/diagnostics_generated.go",
      "var A = &Message{code: 1, category: CategoryError}\nvar M = &Message{code: 2, category: CategoryError}\nvar Duplicate_identifier_0 = &Message{code: 2300, category: CategoryError}\nvar O = &Message{code: 1203, category: CategoryError}\n",
    ),
    (
      "checker/checker.go",
      "func f() {\n\tc.grammarErrorOnNode(node, diagnostics.A)\n\tc.grammarErrorOnNode(node, diagnostics.M)\n\tc.grammarErrorOnNode(node, diagnostics.Duplicate_identifier_0)\n\tc.grammarErrorOnNode(node, diagnostics.O)\n\tc.error(node, diagnostics.M)\n\tc.error(node, diagnostics.Duplicate_identifier_0)\n}\n",
    ),
  ]);
  for code in [2, 2300] {
    assert_eq!(found.class(code), Some(Class::Mixed), "TS{code}");
  }
  let unit = Unit {
    name: "a.ts".to_owned(),
    text: "x".to_owned(),
  };
  let expect = |errors: &[u32], verdict| {
    let baseline = Baseline {
      errors: errors
        .iter()
        .map(|code| diagnostic("a.ts", 1, 1, *code))
        .collect(),
      compiled: None,
    };
    baseline.expect(&Source::new(&unit, &Case::default()), verdict, &found)
  };
  let ambiguous = |codes: &[u32]| Expected::Skip(Skip::Ambiguous, codes.to_vec());
  assert_eq!(expect(&[2], None), ambiguous(&[2]));
  assert_eq!(expect(&[2, 2300], None), ambiguous(&[2, 2300]));
  assert_eq!(expect(&[2], Some(Verdict::Accept)), Expected::Accept);
  assert_eq!(
    expect(&[2], Some(Verdict::Reject)),
    Expected::Reject(vec![2])
  );
  assert_eq!(expect(&[2300], None), Expected::Accept);
  assert_eq!(
    expect(&[2300], Some(Verdict::Reject)),
    Expected::Reject(vec![2300])
  );
  assert_eq!(
    expect(&[1203, 2300], None),
    Expected::Skip(Skip::Options, vec![1203])
  );
  // 另有确定的语法类诊断时不看判定
  assert_eq!(
    expect(&[1, 2], Some(Verdict::Accept)),
    Expected::Reject(vec![1])
  );
}

#[test]
fn configurations_must_agree() {
  let not_compiled = || Expected::Skip(Skip::NotCompiled, Vec::new());
  assert_eq!(combine([]), Expected::Skip(Skip::NoBaseline, Vec::new()));
  assert_eq!(
    combine([not_compiled(), Expected::Accept]),
    Expected::Accept
  );
  assert_eq!(
    combine([Expected::Accept, not_compiled()]),
    Expected::Accept
  );
  assert_eq!(
    combine([Expected::Reject(vec![2]), Expected::Reject(vec![1, 2])]),
    Expected::Reject(vec![1, 2])
  );
  assert_eq!(
    combine([Expected::Accept, Expected::Reject(vec![1])]),
    Expected::Skip(Skip::Options, Vec::new())
  );
}

#[test]
fn report_counts_lines_separately() {
  let record = |name: &str, line, expected, outcome| Record {
    name: name.to_owned(),
    line,
    expected,
    outcome,
    judged: false,
  };
  let records = vec![vec![
    record("a.ts", Line::TypeScript, Expected::Accept, Outcome::Pass),
    record(
      "b.ts",
      Line::TypeScript,
      Expected::Reject(vec![1005]),
      Outcome::WrongAccept,
    ),
    record("c.js", Line::JavaScript, Expected::Accept, Outcome::Pass),
    // 不计入的文件 panic 时仍要报告
    record(
      "d.ts",
      Line::TypeScript,
      Expected::Skip(Skip::Ambiguous, vec![2300]),
      Outcome::Panic("x".to_owned()),
    ),
  ]];
  let report = Report::build(&["compiler/a.ts".to_owned()], &records, 2);
  let line = &report.lines[&Line::TypeScript];
  assert_eq!((line.overall.passed, line.overall.total), (1, 2));
  assert_eq!(line.missed[&1005], 1);
  assert_eq!(report.lines[&Line::JavaScript].overall.total, 1);
  assert_eq!(report.skipped[&Skip::Ambiguous][&Line::TypeScript], 1);
  assert_eq!(report.undecided[&2300], 1);
  assert_eq!(report.panics.len(), 1);
}

#[test]
fn gate_requires_every_line_at_the_pinned_commit() {
  let line = |passed, total| LineReport {
    overall: Tally { passed, total },
    ..LineReport::default()
  };
  let report = |lines: &[Line], passed| Report {
    lines: lines.iter().map(|&l| (l, line(passed, 3))).collect(),
    ..Report::default()
  };
  let pinned = Some(TYPESCRIPT_COMMIT);
  let full = report(&Line::ALL, 3);
  assert_eq!(gate(&full, pinned, ""), [""; 0]);

  let failed = gate(&report(&[Line::Jsx], 2), pinned, "conformance/jsx");
  assert_eq!(failed, ["JSX/TSX 通过 2/3，未达 100%"]);

  // 某条线没有用例：全量运行时失败，用 `--filter` 缩小范围时允许
  let partial = report(&[Line::TypeScript, Line::Jsx, Line::Declaration], 3);
  assert_eq!(gate(&partial, pinned, ""), ["JavaScript 没有计入任何用例"]);
  assert_eq!(gate(&partial, pinned, "compiler"), [""; 0]);
  for filter in ["", "compiler"] {
    assert_eq!(
      gate(&Report::default(), pinned, filter),
      ["没有计入任何用例"]
    );
  }

  let unmet = gate(&full, Some("0000000"), "");
  assert_eq!(unmet.len(), 1);
  assert!(unmet[0].contains("0000000"), "{unmet:?}");
  assert_eq!(gate(&full, None, "").len(), 1);

  // 产生位置不明的诊断必须判定，列出的是源文件与诊断码
  let mut undecided = report(&Line::ALL, 3);
  undecided
    .skipped
    .insert(Skip::Ambiguous, [(Line::Jsx, 2)].into());
  let unmet = gate(&undecided, pinned, "");
  assert_eq!(unmet.len(), 1);
  assert!(unmet[0].starts_with("2 个源文件"), "{unmet:?}");
  let record = Record {
    name: "a.tsx".to_owned(),
    line: Line::Jsx,
    expected: Expected::Skip(Skip::Ambiguous, vec![2880]),
    outcome: Outcome::Pass,
    judged: false,
  };
  let text = render_failures(&["compiler/a.tsx".to_owned()], &[vec![record]]);
  assert!(
    text.contains("- `compiler/a.tsx` [a.tsx] 待判定 TS2880"),
    "{text}"
  );
}

#[test]
fn listed_differences_are_excused_until_they_go_stale() {
  let (reason, case, unit) = differences::all().next().expect("名单非空");
  let reject = || Expected::Reject(vec![1254]);
  let excused = Expected::Skip(Skip::Difference(reason), vec![1254]);
  assert_eq!(excuse(case, unit, reject(), &Outcome::WrongAccept), excused);
  // 不在名单中的文件、尚未支持与 panic 不能免除
  assert_eq!(
    excuse(case, "other.ts", reject(), &Outcome::WrongAccept),
    reject()
  );
  for outcome in [
    Outcome::Unsupported(String::new()),
    Outcome::Panic(String::new()),
  ] {
    assert_eq!(excuse(case, unit, reject(), &outcome), reject());
  }

  let run = |outcome: Outcome| {
    let expected = excuse(case, unit, reject(), &outcome);
    let record = Record {
      name: unit.to_owned(),
      line: Line::Declaration,
      expected,
      outcome,
      judged: false,
    };
    stale_differences(&[case.to_owned()], &[vec![record]], case)
  };
  assert!(run(Outcome::WrongAccept).is_empty());
  // 结论已与 tsc 一致
  assert_eq!(run(Outcome::Pass), [format!("{case} [{unit}]")]);
  // 文件不存在；范围之外的不检查
  assert_eq!(stale_differences(&[], &[], case).len(), 1);
  assert!(stale_differences(&[], &[], "conformance/jsx").is_empty());
}

#[test]
fn verdicts_go_stale_when_they_change_nothing() {
  let (verdict, case, unit) = verdicts::all().next().expect("名单非空");
  assert_eq!(verdicts::verdict(case, unit), Some(verdict));
  assert_eq!(verdicts::verdict(case, "other.ts"), None);
  let run = |judged| {
    let record = Record {
      name: unit.to_owned(),
      line: Line::TypeScript,
      expected: Expected::Accept,
      outcome: Outcome::Pass,
      judged,
    };
    stale_verdicts(&[case.to_owned()], &[vec![record]], case)
  };
  assert!(run(true).is_empty());
  assert_eq!(run(false), [format!("{case} [{unit}]")]);
  assert!(stale_verdicts(&[], &[], "conformance/jsx").is_empty());
}

#[test]
fn listed_files_are_unique() {
  let differences = differences::all().map(|(_, case, unit)| (case, unit));
  let verdicts = verdicts::all().map(|(_, case, unit)| (case, unit));
  for mut entries in [differences.collect::<Vec<_>>(), verdicts.collect()] {
    let count = entries.len();
    entries.sort_unstable();
    entries.dedup();
    assert_eq!(entries.len(), count);
  }
}
