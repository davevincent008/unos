//! 从 tsc 的 Go 源码得出计数单元：语法类诊断码，以及 `parser.go` 创建的节点种类。

use super::codes::{Class, Codes, function_name, functions};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::Path;

/// 语法类诊断码中不适用于本解析器的，不计入；加入新的诊断码须写明理由。
///
/// - JSON 文件（`parseJSONText`、`validateJsonValue`）：1012、1327、1328。
/// - 注释中的 `/// <reference>`（`processPragmasIntoFields`）：1084。
/// - 附在其他诊断上的相关信息：1007、1348、1349、1356、1369、1486、2752、2753、6204。
/// - 建议而不是错误：80008。
/// - 只在普通 JavaScript 文件中报告（`IsPlainJSFile`）：1111，TypeScript 对应的是普通诊断。
/// - 取决于 `experimentalDecorators`：1207（`checkGrammarModifiers` 只在 `legacyDecorators` 时报告）、
///   18036（`checkClassDeclaration`）。
const NOT_APPLICABLE: &[u32] = &[
  1007, 1012, 1084, 1111, 1207, 1327, 1328, 1348, 1349, 1356, 1369, 1486, 2752, 2753, 6204, 18036,
  80008,
];

/// 不是语法节点的工厂函数：`Token` 是修饰符、运算符等单个 token，`MissingDeclaration` 只用于错误恢复，
/// `JSDoc*` 是注释中的类型。
fn is_syntax_factory(name: &str) -> bool {
  !matches!(name, "Token" | "MissingDeclaration") && !name.starts_with("JSDoc")
}

/// 验收线。每个单元只归一条：先看 JSX，再看声明文件，其余归 TypeScript。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Line {
  TypeScript,
  Jsx,
  Declaration,
}

impl Line {
  pub const ALL: [Self; 3] = [Self::TypeScript, Self::Jsx, Self::Declaration];

  pub fn label(self) -> &'static str {
    match self {
      Self::TypeScript => "TypeScript",
      Self::Jsx => "JSX/TSX",
      Self::Declaration => "声明文件",
    }
  }

  /// 诊断：只由名称含 `Jsx` 的函数报告的归 JSX/TSX；文案涉及 ambient 上下文或声明文件的归声明文件。
  fn of_diagnostic(summary: &str, functions: &[String]) -> Self {
    let summary = summary.to_ascii_lowercase();
    if !functions.is_empty() && functions.iter().all(|f| f.contains("Jsx")) {
      Self::Jsx
    } else if ["ambient", "declaration_file", "_d_ts"]
      .iter()
      .any(|word| summary.contains(word))
    {
      Self::Declaration
    } else {
      Self::TypeScript
    }
  }

  /// 节点：`Jsx*` 归 JSX/TSX；只能写在声明文件中的 `export as namespace N` 归声明文件。
  fn of_node(factory: &str) -> Self {
    if factory.starts_with("Jsx") {
      Self::Jsx
    } else if factory == "NamespaceExportDeclaration" {
      Self::Declaration
    } else {
      Self::TypeScript
    }
  }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rule {
  Diagnostic(u32),
  /// `Kind…`，引用其中任意一个即可。关键字类型、`this` 等关键字表达式各合为一个单元，其余都只有一个。
  Node(Vec<String>),
}

#[derive(Clone, Debug)]
pub struct Unit {
  pub rule: Rule,
  pub line: Line,
  /// 诊断的文案名称，或创建节点的工厂函数。
  pub summary: String,
  /// 报告诊断或创建节点的函数。
  pub functions: Vec<String>,
}

impl Unit {
  /// 测试注释中引用它的写法。
  pub fn tag(&self) -> String {
    match &self.rule {
      Rule::Diagnostic(code) => format!("TS{code}"),
      Rule::Node(kinds) => kinds.join("|"),
    }
  }

  pub fn matches(&self, filter: &str) -> bool {
    self.tag().contains(filter)
      || self.summary.contains(filter)
      || self.functions.iter().any(|f| f.contains(filter))
  }
}

pub struct Units {
  pub units: Vec<Unit>,
  pub codes: Codes,
  /// `ast` 包声明的全部 `Kind…`。
  pub kinds: BTreeSet<String>,
  /// `parser.go` 的函数创建多少种语法节点。
  created: BTreeMap<String, usize>,
}

impl Units {
  /// 扫描 `internal`（检出中的 `tsc/internal`）。
  pub fn scan(internal: &Path, codes: Codes) -> io::Result<Self> {
    let read = |rel: &str| fs::read_to_string(internal.join(rel));
    Ok(Self::from_sources(
      codes,
      &read("ast/kind_generated.go")?,
      &read("ast/ast_generated.go")?,
      &read("parser/parser.go")?,
    ))
  }

  pub fn from_sources(codes: Codes, kinds: &str, factories: &str, parser: &str) -> Self {
    let mut units: Vec<Unit> = codes
      .iter()
      .filter(|(code, class)| {
        matches!(class, Class::Syntax | Class::Mixed) && !NOT_APPLICABLE.contains(code)
      })
      .map(|(code, _)| {
        let summary = codes.names(code).join(" / ");
        let functions: Vec<String> = codes.sites(code).map(str::to_owned).collect();
        Unit {
          rule: Rule::Diagnostic(code),
          line: Line::of_diagnostic(&summary, &functions),
          summary,
          functions,
        }
      })
      .collect();
    let factories = factory_kinds(factories);
    let mut creators: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    let mut created = BTreeMap::new();
    for function in functions(parser) {
      let Some(name) = function_name(function) else {
        continue;
      };
      let mut kinds: BTreeSet<&str> = BTreeSet::new();
      for factory in calls(function).filter(|f| is_syntax_factory(f)) {
        if let Some(found) = factories.get(factory) {
          creators.entry(factory).or_default().insert(name);
          if found[0].ends_with("Keyword") {
            kinds.insert(factory);
          } else {
            kinds.extend(found.iter().copied());
          }
        }
      }
      if !kinds.is_empty() {
        created.insert(name.to_owned(), kinds.len());
      }
    }
    for (factory, functions) in creators {
      let kinds = factories[factory].iter().map(|kind| (*kind).to_owned());
      let functions: Vec<String> = functions.into_iter().map(str::to_owned).collect();
      let rules: Vec<Rule> = if factories[factory][0].ends_with("Keyword") {
        vec![Rule::Node(kinds.collect())]
      } else {
        kinds.map(|kind| Rule::Node(vec![kind])).collect()
      };
      units.extend(rules.into_iter().map(|rule| Unit {
        rule,
        line: Line::of_node(factory),
        summary: factory.to_owned(),
        functions: functions.clone(),
      }));
    }
    Self {
      units,
      codes,
      kinds: kinds
        .lines()
        .filter_map(|line| identifier(line.strip_prefix('\t')?))
        .filter(|name| name.starts_with("Kind"))
        .map(str::to_owned)
        .collect(),
      created,
    }
  }

  /// `function` 只创建一种语法节点，引用它就等同于引用这种节点。
  pub fn creates_one_node(&self, function: &str) -> bool {
    self.created.get(function) == Some(&1)
  }
}

/// `ast_generated.go` 中 `func (f *NodeFactory) New名称(…)` 到它创建的节点种类。函数体开头的 `switch`
/// 列出全部允许的种类；没有 `switch` 时取传给 `newNode` 的种类。`…Token` 是检查子节点用的，不算。
fn factory_kinds(text: &str) -> BTreeMap<&str, Vec<&str>> {
  functions(text)
    .into_iter()
    .filter(|function| function.starts_with("func (f *NodeFactory) New"))
    .filter_map(|function| {
      let name = function_name(function)?.strip_prefix("New")?;
      // 切分以下一个 `func` 为界，其间可能有类型声明，只看到本函数的右花括号
      let body = &function[..function.find("\n}").unwrap_or(function.len())];
      let mut kinds = Vec::new();
      for (at, _) in body.match_indices("Kind") {
        let whole = !body[..at].ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_');
        let Some(kind) = identifier(&body[at..]).filter(|_| whole) else {
          continue;
        };
        if kind != "Kind" && !kind.ends_with("Token") && !kinds.contains(&kind) {
          kinds.push(kind);
        }
      }
      (!kinds.is_empty()).then_some((name, kinds))
    })
    .collect()
}

/// 函数体中 `factory.New名称(` 的名称，跳过行注释。
fn calls(function: &str) -> impl Iterator<Item = &str> {
  function.lines().flat_map(|line| {
    let code = line.split("//").next().unwrap_or(line);
    code
      .match_indices("factory.New")
      .filter_map(|(at, prefix)| identifier(&code[at + prefix.len()..]))
  })
}

/// `text` 开头的标识符。
pub fn identifier(text: &str) -> Option<&str> {
  let end = text
    .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
    .unwrap_or(text.len());
  (end > 0).then(|| &text[..end])
}
