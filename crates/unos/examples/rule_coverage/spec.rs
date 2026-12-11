//! 从 ECMA-262 ES2026 多页版 HTML 中抽取计数单位：产生式与早期错误。
//!
//! 只做够用的手写标签扫描，不引入 HTML 依赖。约定来自 ecmarkup 的输出：
//! - 目录（`index.html`）里每个条款是 `<a href="页面.html#条款id" title="标题"><span class="secnum">节号</span>`。
//! - 产生式定义是 `<emu-grammar type="definition">` 中带 `id="prod-…"` 的 `<emu-production name="…">`，
//!   紧随其后的 `<emu-geq>` 是 `:`（语法文法）、`::`（词法文法，含正则）或 `:::`。
//! - 早期错误条款的标题是 “Static Semantics: Early Errors”：其中一组 `<emu-grammar>` 后面跟一个
//!   `<ul>`，每个第一层 `<li>` 是一条早期错误。条目序号在整个条款内从 1 连续编号，所以同一产生式
//!   出现在多组中也不会歧义。

use std::collections::{BTreeMap, BTreeSet};

/// 计入统计的规范页面：第 11–16 章的源码、词法、表达式、语句、函数与类、脚本与模块，
/// 第 22.2 节的正则表达式文法，以及 Annex B。运行期才用到的文法（如 `StringNumericLiteral`、
/// URI、日期格式）不由解析器负责，不计入。
pub const GRAMMAR_PAGES: &[&str] = &[
  "ecmascript-language-source-code",
  "ecmascript-language-lexical-grammar",
  "ecmascript-language-expressions",
  "ecmascript-language-statements-and-declarations",
  "ecmascript-language-functions-and-classes",
  "ecmascript-language-scripts-and-modules",
  "text-processing",
  "additional-ecmascript-features-for-web-browsers",
];

/// 产生式所属的文法。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Grammar {
  /// `:`
  Syntactic,
  /// `::`，含正则表达式文法。
  Lexical,
}

impl Grammar {
  pub fn label(self) -> &'static str {
    match self {
      Self::Syntactic => "产生式（语法文法 :）",
      Self::Lexical => "产生式（词法与正则 ::）",
    }
  }
}

/// 一个计数单位。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unit {
  Production {
    section: String,
    clause: String,
    name: String,
    grammar: Grammar,
  },
  EarlyError {
    section: String,
    clause: String,
    /// 条款内从 1 开始的序号。
    index: usize,
    /// 这条早期错误所属那组 `<emu-grammar>` 中的产生式名，只用于展示。
    productions: Vec<String>,
    /// 条目正文的开头，只用于展示。
    summary: String,
  },
}

impl Unit {
  pub fn section(&self) -> &str {
    match self {
      Self::Production { section, .. } | Self::EarlyError { section, .. } => section,
    }
  }

  pub fn clause(&self) -> &str {
    match self {
      Self::Production { clause, .. } | Self::EarlyError { clause, .. } => clause,
    }
  }

  /// 精确标签的写法，例如 `§14.2 Block`、`§13.15.1 EE#2`。
  pub fn tag(&self) -> String {
    match self {
      Self::Production { section, name, .. } => format!("§{section} {name}"),
      Self::EarlyError { section, index, .. } => format!("§{section} EE#{index}"),
    }
  }
}

/// 一个条款的目录信息。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clause {
  pub section: String,
  pub title: String,
}

/// 抽取结果。
#[derive(Debug, Default)]
pub struct Spec {
  /// 条款 id（不含 `#`）到节号与标题，来自目录，覆盖整部规范。
  pub clauses: BTreeMap<String, Clause>,
  /// 全部合法节号，用于校验引用。
  pub sections: BTreeSet<String>,
  pub units: Vec<Unit>,
}

impl Spec {
  /// 由目录页和各文法页构造。`pages` 是 (页面名, HTML)。
  pub fn build(index_html: &str, pages: &[(&str, String)]) -> Self {
    let clauses = parse_toc(index_html);
    let sections = clauses.values().map(|c| c.section.clone()).collect();
    let mut spec = Self {
      clauses,
      sections,
      units: Vec::new(),
    };
    for (_, html) in pages {
      extract_units(html, &spec.clauses, &mut spec.units);
    }
    spec
  }

  /// 节号 `section` 中定义的产生式名。
  pub fn defines(&self, section: &str, name: &str) -> bool {
    self.units.iter().any(
      |u| matches!(u, Unit::Production { section: s, name: n, .. } if s == section && n == name),
    )
  }

  /// 节号 `section` 是否定义了产生式（即是文法所在的节）。
  pub fn defines_any(&self, section: &str) -> bool {
    self
      .units
      .iter()
      .any(|u| matches!(u, Unit::Production { section: s, .. } if s == section))
  }

  /// 是否有哪一节定义了名为 `name` 的产生式。
  pub fn is_production_name(&self, name: &str) -> bool {
    self
      .units
      .iter()
      .any(|u| matches!(u, Unit::Production { name: n, .. } if n == name))
  }

  /// 节号 `section` 的早期错误条目数；不是早期错误条款时为 0。
  pub fn early_error_count(&self, section: &str) -> usize {
    self
      .units
      .iter()
      .filter(|u| matches!(u, Unit::EarlyError { section: s, .. } if s == section))
      .count()
  }
}

/// 从目录中取出每个条款的 id、节号与标题。
pub fn parse_toc(index_html: &str) -> BTreeMap<String, Clause> {
  let mut clauses = BTreeMap::new();
  let mut rest = index_html;
  while let Some(start) = rest.find("<a href=\"") {
    rest = &rest[start + "<a href=\"".len()..];
    let Some(end) = rest.find('>') else { break };
    let tag = &rest[..end];
    let after = &rest[end + 1..];
    let Some(secnum) = after.strip_prefix("<span class=\"secnum\">") else {
      continue;
    };
    let Some(secnum_end) = secnum.find('<') else {
      continue;
    };
    let href = tag.split('"').next().unwrap_or_default();
    let Some((_, id)) = href.split_once('#') else {
      continue;
    };
    let title = attr(tag, "title").map(decode_entities).unwrap_or_default();
    clauses.insert(
      id.to_owned(),
      Clause {
        section: secnum[..secnum_end].to_owned(),
        title,
      },
    );
  }
  clauses
}

/// 一组早期错误：当前 `<emu-grammar>` 中出现的产生式名。
#[derive(Default)]
struct EarlyErrorGroup {
  productions: Vec<String>,
  /// 上一个 `<ul>` 结束后又遇到 `<emu-grammar>`，即开始新的一组。
  closed: bool,
}

/// 扫描一个页面，追加产生式与早期错误单元。
pub fn extract_units(html: &str, clauses: &BTreeMap<String, Clause>, units: &mut Vec<Unit>) {
  // 当前所在条款的 id 栈；`emu-clause` 与 `emu-annex` 都算条款
  let mut stack: Vec<Option<(&str, &Clause)>> = Vec::new();
  let mut in_definition = false;
  let mut pending_production: Option<(String, String, String)> = None;
  let mut in_geq = false;
  let mut group = EarlyErrorGroup::default();
  let mut ee_index = 0usize;
  let mut ul_depth = 0usize;
  let mut note_depth = 0usize;
  // 正在收集正文开头的早期错误单元下标
  let mut collecting: Option<usize> = None;

  for token in Tokens::new(html) {
    match token {
      Token::Open { name, attrs } => match name {
        "emu-clause" | "emu-annex" => {
          let clause = attr(attrs, "id").and_then(|id| clauses.get_key_value(id));
          stack.push(clause.map(|(id, c)| (id.as_str(), c)));
          group = EarlyErrorGroup::default();
          ee_index = 0;
          ul_depth = 0;
          collecting = None;
        }
        "emu-grammar" => {
          if attr(attrs, "type") == Some("definition") {
            in_definition = true;
          } else if group.closed && current_early_errors(&stack).is_some() {
            group = EarlyErrorGroup::default();
          }
        }
        "emu-production" => {
          let Some(prod_name) = attr(attrs, "name") else {
            continue;
          };
          if in_definition {
            if attr(attrs, "id").is_some_and(|id| id.starts_with("prod-"))
              && let Some(Some((id, clause))) = stack.last()
            {
              pending_production = Some((
                clause.section.clone(),
                (*id).to_owned(),
                prod_name.to_owned(),
              ));
            }
          } else if current_early_errors(&stack).is_some()
            && ul_depth == 0
            && !group.productions.iter().any(|p| p == prod_name)
          {
            group.productions.push(prod_name.to_owned());
          }
        }
        "emu-geq" => in_geq = true,
        "emu-note" => note_depth += 1,
        "ul" if note_depth == 0 && current_early_errors(&stack).is_some() => ul_depth += 1,
        "li" if note_depth == 0 && ul_depth == 1 => {
          if let Some((id, clause)) = current_early_errors(&stack) {
            ee_index += 1;
            units.push(Unit::EarlyError {
              section: clause.section.clone(),
              clause: id.to_owned(),
              index: ee_index,
              productions: group.productions.clone(),
              summary: String::new(),
            });
            collecting = Some(units.len() - 1);
          }
        }
        _ => {}
      },
      Token::Close { name } => match name {
        "emu-clause" | "emu-annex" => {
          stack.pop();
          group = EarlyErrorGroup::default();
          ee_index = 0;
          ul_depth = 0;
          collecting = None;
        }
        "emu-grammar" => in_definition = false,
        "emu-geq" => in_geq = false,
        "emu-note" => note_depth = note_depth.saturating_sub(1),
        "ul" if note_depth == 0 && ul_depth > 0 => {
          ul_depth -= 1;
          if ul_depth == 0 {
            group.closed = true;
          }
        }
        "li" if ul_depth == 1 => collecting = None,
        _ => {}
      },
      Token::Text(text) => {
        if in_geq && let Some((section, clause, name)) = pending_production.take() {
          let grammar = if text.trim() == ":" {
            Grammar::Syntactic
          } else {
            Grammar::Lexical
          };
          units.push(Unit::Production {
            section,
            clause,
            name,
            grammar,
          });
        }
        if let Some(i) = collecting
          && let Unit::EarlyError { summary, .. } = &mut units[i]
        {
          append_summary(summary, text);
        }
      }
    }
  }
}

/// 栈顶条款是早期错误条款时返回它。
fn current_early_errors<'a>(
  stack: &[Option<(&'a str, &'a Clause)>],
) -> Option<(&'a str, &'a Clause)> {
  let (id, clause) = (*stack.last()?)?;
  clause
    .title
    .ends_with("Early Errors")
    .then_some((id, clause))
}

const SUMMARY_LIMIT: usize = 96;

fn append_summary(summary: &mut String, text: &str) {
  if summary.chars().count() >= SUMMARY_LIMIT {
    return;
  }
  for word in decode_entities(text).split_whitespace() {
    if !summary.is_empty() && !word.starts_with(['.', ',', ')']) {
      summary.push(' ');
    }
    summary.push_str(word);
    if summary.chars().count() >= SUMMARY_LIMIT {
      summary.push('…');
      return;
    }
  }
}

/// 取出标签属性串中 `name="值"` 的值。
fn attr<'a>(attrs: &'a str, name: &str) -> Option<&'a str> {
  let mut rest = attrs;
  loop {
    let at = rest.find(name)?;
    let before_ok = at == 0 || rest.as_bytes()[at - 1].is_ascii_whitespace();
    let after = &rest[at + name.len()..];
    if before_ok && let Some(value) = after.strip_prefix("=\"") {
      return value.split('"').next();
    }
    rest = after;
  }
}

fn decode_entities(text: &str) -> String {
  text
    .replace("&lt;", "<")
    .replace("&gt;", ">")
    .replace("&quot;", "\"")
    .replace("&nbsp;", " ")
    .replace("&amp;", "&")
}

enum Token<'a> {
  Open { name: &'a str, attrs: &'a str },
  Close { name: &'a str },
  Text(&'a str),
}

/// 极简的标签切分：不处理注释与 CDATA 之外的特殊结构，规范页面也用不到。
struct Tokens<'a> {
  rest: &'a str,
}

impl<'a> Tokens<'a> {
  fn new(html: &'a str) -> Self {
    Self { rest: html }
  }
}

impl<'a> Iterator for Tokens<'a> {
  type Item = Token<'a>;

  fn next(&mut self) -> Option<Token<'a>> {
    loop {
      if self.rest.is_empty() {
        return None;
      }
      if !self.rest.starts_with('<') {
        let end = self.rest.find('<').unwrap_or(self.rest.len());
        let (text, rest) = self.rest.split_at(end);
        self.rest = rest;
        return Some(Token::Text(text));
      }
      if let Some(comment) = self.rest.strip_prefix("<!--") {
        let end = comment.find("-->").map_or(comment.len(), |e| e + 3);
        self.rest = &comment[end..];
        continue;
      }
      let end = self.rest.find('>').unwrap_or(self.rest.len() - 1);
      let inner = &self.rest[1..end];
      self.rest = &self.rest[end + 1..];
      if let Some(name) = inner.strip_prefix('/') {
        return Some(Token::Close { name: name.trim() });
      }
      if inner.starts_with('!') {
        continue;
      }
      let inner = inner.strip_suffix('/').unwrap_or(inner);
      let split = inner
        .find(|c: char| c.is_ascii_whitespace())
        .unwrap_or(inner.len());
      let (name, attrs) = inner.split_at(split);
      return Some(Token::Open { name, attrs });
    }
  }
}
