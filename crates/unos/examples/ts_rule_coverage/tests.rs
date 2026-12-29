use super::cite::Citations;
use super::codes::{Codes, TYPESCRIPT_COMMIT};
use super::units::{Line, Rule, Unit, Units};
use super::{Row, gate, problems, render_uncovered};

const MESSAGES: &str = r#"
var A = &Message{code: 1001, category: CategoryError, key: "A", text: "A"}
var B = &Message{code: 1002, category: CategoryError, key: "B", text: "B"}
var Not_in_ambient_contexts = &Message{code: 1003, category: CategoryError, key: "C", text: "C"}
var Json = &Message{code: 1327, category: CategoryError, key: "D", text: "D"}
var Module_option = &Message{code: 1202, category: CategoryError, key: "E", text: "E"}
var Plain = &Message{code: 2322, category: CategoryError, key: "F", text: "F"}
"#;

const KINDS: &str = "const (\n\tKindUnknown Kind = iota\n\tKindFoo\n\tKindIn\n\tKindOf\n\tKindJsxBar\n\tKindAnyKeyword\n\tKindThisKeyword\n\tKindCommaToken\n)\n";

const FACTORIES: &str = "
func (f *NodeFactory) NewFooNode(token *Node) *Node {
\tcheck(token, KindCommaToken)
\treturn f.newNode(KindFoo, data)
}

type NotCounted struct{ KindOther }

func (f *NodeFactory) NewInOrOf(kind Kind) *Node {
\tswitch kind {
\tcase KindIn, KindOf:
\t}
}

func (f *NodeFactory) NewJsxBar() *Node {
\treturn f.newNode(KindJsxBar, data)
}

func (f *NodeFactory) NewKeywordNode(kind Kind) *Node {
\tswitch kind {
\tcase KindAnyKeyword, KindThisKeyword:
\t}
}

func (f *NodeFactory) NewToken(kind Kind) *Node {
\tcase KindFoo:
}
";

const PARSER: &str = "
func (p *Parser) parseFoo() *Node {
\tp.error(diagnostics.A)
\treturn p.factory.NewFooNode(p.factory.NewToken(kind))
}

func (p *Parser) parseLoop() *Node {
\tp.error(diagnostics.Not_in_ambient_contexts)
\tp.error(diagnostics.Module_option)
\treturn p.factory.NewInOrOf(kind) // p.factory.NewFooNode()
}

func (p *Parser) parseJsxBar() *Node {
\tp.error(diagnostics.B)
\treturn p.factory.NewJsxBar()
}

func (p *Parser) parseKeyword() *Node {
\tp.error(diagnostics.Json)
\treturn p.factory.NewKeywordNode(kind)
}
";

fn units() -> Units {
  let codes = Codes::from_sources(&[
    (
      "diagnostics/diagnostics_generated.go".to_owned(),
      MESSAGES.to_owned(),
    ),
    ("parser/parser.go".to_owned(), PARSER.to_owned()),
  ]);
  Units::from_sources(codes, KINDS, FACTORIES, PARSER)
}

fn citations(comment: &str) -> Citations {
  Citations::scan(&[("a/tests/b.rs".to_owned(), format!("// {comment}\n"))])
}

/// 规则级与函数级覆盖的单元标签。
fn covered(comment: &str) -> (Vec<String>, Vec<String>) {
  let units = units();
  let citations = citations(comment);
  let rows: Vec<Row<'_>> = units
    .units
    .iter()
    .map(|unit| Row::new(unit, &units, &citations))
    .collect();
  let tags = |keep: fn(&Row<'_>) -> bool| {
    rows
      .iter()
      .filter(|row| keep(row))
      .map(|row| row.unit.tag())
      .collect()
  };
  (tags(|r| r.rule_level), tags(|r| r.function_level))
}

#[test]
fn units_come_from_the_sources() {
  let units = units();
  let found: Vec<(String, Line)> = units.units.iter().map(|u| (u.tag(), u.line)).collect();
  let expected = [
    // 1327 不适用，1202 取决于编译选项，2322 不是语法类
    ("TS1001", Line::TypeScript),
    ("TS1002", Line::Jsx),
    ("TS1003", Line::Declaration),
    ("KindFoo", Line::TypeScript),
    ("KindIn", Line::TypeScript),
    ("KindOf", Line::TypeScript),
    ("KindJsxBar", Line::Jsx),
    ("KindAnyKeyword|KindThisKeyword", Line::TypeScript),
  ];
  assert_eq!(
    found,
    expected.map(|(tag, line)| (tag.to_owned(), line)).to_vec()
  );
  assert_eq!(units.units[0].functions, ["parseFoo"]);
  assert!(matches!(
    units.units[0],
    Unit {
      rule: Rule::Diagnostic(1001),
      ..
    }
  ));
}

#[test]
fn tags_and_single_node_functions_cover_rules() {
  let strings = |tags: &[&str]| tags.iter().map(|t| (*t).to_owned()).collect::<Vec<_>>();
  // 诊断码与节点种类
  assert_eq!(
    covered("TS1001、`KindOf`、KindThisKeyword").0,
    strings(&["TS1001", "KindOf", "KindAnyKeyword|KindThisKeyword"])
  );
  // `parseFoo` 只创建一种节点，它报告的诊断只算函数级
  let (rule, function) = covered("parser.go `parseFoo`");
  assert_eq!(rule, strings(&["KindFoo"]));
  assert_eq!(function, strings(&["TS1001", "KindFoo"]));
  // `parseLoop` 创建两种节点
  let (rule, function) = covered("`parseLoop`");
  assert!(rule.is_empty());
  assert_eq!(function, strings(&["TS1003", "KindIn", "KindOf"]));
  // 须是完整的单词
  assert_eq!(covered("parseFooBar TS10011 XTS1001").1, strings(&[]));
}

#[test]
fn only_test_comments_and_the_diagnostic_table_count() {
  let scan = |rel: &str, text: &str| {
    let found = Citations::scan(&[(rel.to_owned(), text.to_owned())]);
    found.codes.into_iter().collect::<Vec<_>>()
  };
  let text = "// TS1001\nlet x = \"TS1002\";\n(1003, \"a\", 0),\n(\n  1004,\n  \"a\",\n),\n";
  let at = |rel: &str, items: &[(u32, usize)]| {
    items
      .iter()
      .map(|(code, line)| (*code, format!("{rel}:{line}")))
      .collect::<Vec<_>>()
  };
  assert_eq!(scan("tests/a.rs", text), at("tests/a.rs", &[(1001, 1)]));
  assert_eq!(scan("src/a.rs", text), []);
  let table = "tests/ts_diagnostics.rs";
  assert_eq!(
    scan(table, text),
    at(table, &[(1001, 1), (1003, 3), (1004, 5)])
  );
  // 节点用例表中的字符串
  let kinds = |rel: &str| {
    let text = "(\"KindFoo\", \"a KindBar\"),\n";
    let found = Citations::scan(&[(rel.to_owned(), text.to_owned())]);
    found.kinds.into_iter().collect::<Vec<_>>()
  };
  assert_eq!(kinds("tests/a.rs"), []);
  let expected = ("KindFoo".to_owned(), "tests/ts_nodes.rs:1".to_owned());
  assert_eq!(kinds("tests/ts_nodes.rs"), [expected]);
}

#[test]
fn gate_requires_every_unit_at_the_pinned_commit() {
  let units = units();
  let citations = citations("TS1001");
  let rows = |filter: &str| -> Vec<Row<'_>> {
    let matching = units.units.iter().filter(|unit| unit.matches(filter));
    matching
      .map(|unit| Row::new(unit, &units, &citations))
      .collect()
  };
  let pinned = Some(TYPESCRIPT_COMMIT);
  assert_eq!(gate(&rows("TS1001"), pinned), [""; 0]);
  let total = rows("").len();
  assert_eq!(
    gate(&rows(""), pinned),
    [format!("规则级覆盖 1/{total}，未达 100%")]
  );
  assert_eq!(gate(&rows("没有这样的单元"), pinned).len(), 1);
  assert_eq!(gate(&rows("TS1001"), Some("0000000")).len(), 1);
}

#[test]
fn unknown_tags_are_problems() {
  let units = units();
  assert_eq!(
    problems(&units, &citations("TS1001 TS2322 KindFoo")),
    [""; 0]
  );
  assert_eq!(
    problems(&units, &citations("TS9999 KindMissing")),
    [
      "a/tests/b.rs:1：没有诊断码 TS9999",
      "a/tests/b.rs:1：没有节点种类 KindMissing"
    ]
  );
}

#[test]
fn uncovered_units_show_their_functions() {
  let units = units();
  let citations = citations("parseLoop");
  let rows: Vec<Row<'_>> = units
    .units
    .iter()
    .filter(|unit| unit.matches("Loop"))
    .map(|unit| Row::new(unit, &units, &citations))
    .collect();
  let text = render_uncovered(&rows);
  assert!(
    text.contains("- ✓ [声明文件] TS1003 Not_in_ambient_contexts（parseLoop）"),
    "{text}"
  );
  assert!(text.contains("KindIn InOrOf（parseLoop）"), "{text}");
}
