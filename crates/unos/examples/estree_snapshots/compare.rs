//! 逐字段比较快照与输出，报告首个不一致之处。对象的键不计顺序。

use super::differences::MISSING_FIELDS;
use super::json::Json;
use std::collections::BTreeSet;
use std::fmt::Write as _;

/// 比较的结果。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Comparison {
  /// 一致。参数是快照缺少、已列入 [`MISSING_FIELDS`] 的各项的序号。
  Same(BTreeSet<usize>),
  Differs(Mismatch),
}

/// 首个不一致之处。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mismatch {
  /// 例如 `program.body[0].id.end`。
  pub path: String,
  /// 所在节点的类型与字段，例如 `Identifier.end`，用于汇总。
  pub field: String,
  pub expected: String,
  pub actual: String,
}

/// 路径中的一段。
enum Segment<'a> {
  Key(&'a str),
  Index(usize),
}

/// 找到不一致后沿调用栈返回，沿途从内到外补上路径。
struct Found<'a> {
  path: Vec<Segment<'a>>,
  /// 最内层带 `type` 的对象。
  node: Option<String>,
  expected: String,
  actual: String,
}

/// `expected` 来自快照，`root` 是路径的开头。
pub fn compare(root: &str, expected: &Json<'_>, actual: &Json<'_>) -> Comparison {
  let mut missing = BTreeSet::new();
  let Some(found) = walk(expected, actual, &mut missing) else {
    return Comparison::Same(missing);
  };
  let mut path = root.to_owned();
  let mut last = root;
  for segment in found.path.iter().rev() {
    match segment {
      Segment::Key(key) => {
        last = key;
        let _ = write!(path, ".{key}");
      }
      Segment::Index(index) => {
        let _ = write!(path, "[{index}]");
      }
    }
  }
  let node = found.node.unwrap_or_default();
  Comparison::Differs(Mismatch {
    field: format!("{node}.{last}"),
    path,
    expected: found.expected,
    actual: found.actual,
  })
}

fn walk<'a>(
  expected: &'a Json<'_>,
  actual: &'a Json<'_>,
  missing: &mut BTreeSet<usize>,
) -> Option<Found<'a>> {
  let differs = |expected: String, actual: String| {
    Some(Found {
      path: Vec::new(),
      node: None,
      expected,
      actual,
    })
  };
  match (expected, actual) {
    (Json::Array(left), Json::Array(right)) => {
      let items = left.iter().zip(right).enumerate();
      for (index, (left, right)) in items {
        if let Some(mut found) = walk(left, right, missing) {
          found.path.push(Segment::Index(index));
          return Some(found);
        }
      }
      if left.len() == right.len() {
        return None;
      }
      differs(format!("{} 项", left.len()), format!("{} 项", right.len()))
    }
    (Json::Object(left), Json::Object(_)) => {
      // 先比较 `type`：类型不同时，其余字段的差异没有意义。
      let (types, others): (Vec<_>, Vec<_>) = left.iter().partition(|(key, _)| *key == "type");
      for (key, left) in types.into_iter().chain(others) {
        let found = match actual.get(key) {
          Some(right) if *key == "value" && same_literal_value(expected, left, right) => None,
          Some(right) => walk(left, right, missing),
          None => differs(describe(left), "没有这个字段".to_owned()),
        };
        if let Some(found) = found {
          return Some(locate(found, expected, key));
        }
      }
      let Json::Object(right) = actual else {
        unreachable!()
      };
      let ty = expected.get("type").and_then(Json::as_str);
      for (key, right) in right {
        if expected.get(key).is_some() {
          continue;
        }
        let mut listed = MISSING_FIELDS.iter();
        if let Some(index) = listed.position(|&(of, field, _)| ty == Some(of) && *key == field) {
          missing.insert(index);
          continue;
        }
        let found = differs("没有这个字段".to_owned(), describe(right))?;
        return Some(locate(found, expected, key));
      }
      None
    }
    _ if expected == actual => None,
    _ => differs(describe(expected), describe(actual)),
  }
}

fn locate<'a>(mut found: Found<'a>, parent: &Json<'_>, key: &'a str) -> Found<'a> {
  found.path.push(Segment::Key(key));
  if found.node.is_none() {
    found.node = parent.get("type").and_then(Json::as_str).map(str::to_owned);
  }
  found
}

/// `Literal.value` 中 JSON 表示不了的值。快照写成带前缀的字符串：`(BigInt) 1n`、`(RegExp) /a/g`、
/// `(Number) Infinity`；我们的 JSON 写成 `null` 或超出范围的数，内容由 `bigint`、`regex`、`raw` 核对。
///
/// 正则的值取决于 JavaScript 引擎是否支持其中的语法，任一边为 `null` 都算一致。
fn same_literal_value(literal: &Json<'_>, expected: &Json<'_>, actual: &Json<'_>) -> bool {
  let is_null = |value: &Json<'_>| *value == Json::Null;
  if literal.get("regex").is_some() {
    return is_null(expected) || is_null(actual) || expected == actual;
  }
  if literal.get("bigint").is_some() {
    return is_null(actual) || expected == actual;
  }
  matches!(actual, Json::Number(value) if value.is_infinite())
    && expected.as_str() == Some("(Number) Infinity")
}

/// 差异中显示的值：对象与列表只显示类型与长度。
fn describe(value: &Json<'_>) -> String {
  match value {
    Json::Null => "null".to_owned(),
    Json::Bool(value) => value.to_string(),
    Json::Number(value) => value.to_string(),
    Json::String(bytes) => {
      let text = String::from_utf8_lossy(bytes);
      let short: String = text.chars().take(60).collect();
      format!("{short:?}")
    }
    Json::Array(items) => format!("{} 项的列表", items.len()),
    Json::Object(_) => value
      .get("type")
      .and_then(Json::as_str)
      .unwrap_or("对象")
      .to_owned(),
  }
}
