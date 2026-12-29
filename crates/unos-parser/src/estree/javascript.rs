//! 由映射表生成 `js/estree.mjs` 的构造函数：每种节点一个 `(b, id) => 对象`，`b` 是该文件中的
//! `Builder`。`BUILD` 来自 [`SHAPES`]，`JSX_NAME` 来自 [`JSX_NAMES`]，都按 tag 编号存放。

use super::shape::{Cond, Field, Node, Pos, Value};
use super::table::{JSX_NAMES, SHAPES};
use crate::wire::WireTag;
use crate::wire::schema::{FieldKind, LAYOUT, NodeLayout};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// `js/estree.mjs` 生成段的内容，不含首尾标记行。
pub(crate) fn builders() -> String {
  let mut out = String::new();
  write_builders(&mut out, "BUILD", SHAPES);
  write_builders(&mut out, "JSX_NAME", JSX_NAMES);
  out
}

fn write_builders(out: &mut String, array: &str, shapes: &[(WireTag, Value)]) {
  let _ = writeln!(out, "const {array} = [];");
  for (tag, value) in shapes {
    let mut scope = Scope {
      layout: NodeLayout::of(*tag as u32),
      id: "id",
      children: BTreeMap::new(),
    };
    let result = scope.value(value, 1);
    let _ = writeln!(out, "// {}", tag.name());
    let _ = write!(out, "{array}[{}] = (b, id) => ", *tag as u32);
    if scope.children.is_empty() {
      let _ = match value {
        Value::Node(_) => writeln!(out, "({result});"),
        _ => writeln!(out, "{result};"),
      };
      continue;
    }
    out.push_str("{\n");
    for (name, at) in scope.children {
      let _ = writeln!(out, "    const {name} = b.field(id, {at});");
    }
    let result = scope_indent(&result);
    let _ = writeln!(out, "    return {result};\n}};");
  }
}

/// 函数体比单个表达式多缩进一层。
fn scope_indent(text: &str) -> String {
  text.replace('\n', "\n    ")
}

/// 正在生成的节点。
struct Scope {
  layout: &'static NodeLayout,
  /// 保存节点编号的变量。
  id: &'static str,
  /// 要先取出编号的子节点：名称与 payload 字。
  children: BTreeMap<&'static str, usize>,
}

impl Scope {
  fn at(&self, name: &str) -> usize {
    self.layout.field(name).0
  }

  fn word(&self, name: &str) -> String {
    format!("b.field({}, {})", self.id, self.at(name))
  }

  /// 在子节点上生成。`layout` 是子节点的布局。
  fn within<T>(
    &mut self,
    name: &'static str,
    layout: &'static NodeLayout,
    generate: impl FnOnce(&mut Self) -> T,
  ) -> T {
    assert_eq!(self.id, "id", "nested child access is not supported");
    self.children.insert(name, self.at(name));
    let outer = std::mem::replace(&mut self.layout, layout);
    self.id = name;
    let result = generate(self);
    self.id = "id";
    self.layout = outer;
    result
  }

  fn value(&mut self, value: &Value, depth: usize) -> String {
    match *value {
      Value::Field(name) => self.field(name),
      Value::Copy(name) => format!("{{ ...{} }}", self.field(name)),
      Value::Target(name) => match self.layout.field(name).1 {
        FieldKind::List => format!("targets({})", self.field(name)),
        _ => format!("target({})", self.field(name)),
      },
      Value::JsxName(name) => format!("b.jsxName({}, {})", self.id, self.at(name)),
      Value::Null => "null".to_owned(),
      Value::Empty => "[]".to_owned(),
      Value::Str(text) => format!("{text:?}"),
      Value::Bool(value) => value.to_string(),
      Value::Test(cond) => self.cond(cond),
      Value::If(cond, yes, no) => {
        let cond = self.cond(cond);
        let (yes, no) = (self.value(yes, depth), self.value(no, depth));
        format!("({cond} ? {yes} : {no})")
      }
      Value::In(name, value) => {
        let Value::Node(Node { ty, .. }) = value else {
          panic!("{name}: only a node can be built on a child")
        };
        let layout = LAYOUT.iter().find(|layout| layout.tag.name() == *ty);
        let layout = layout.expect("the child has the same name in ESTree");
        self.within(name, layout, |scope| scope.value(value, depth))
      }
      Value::Node(node) => {
        let pad = "    ".repeat(depth);
        let (start, end) = (self.position(node.start), self.position(node.end));
        let fields = self.fields(node.fields, depth);
        format!(
          "{{\n{pad}type: {:?},\n{pad}start: {start},\n{pad}end: {end},\n{fields}{}}}",
          node.ty,
          "    ".repeat(depth - 1)
        )
      }
      Value::Object(fields) => {
        let fields = self.fields(fields, depth);
        format!("{{\n{fields}{}}}", "    ".repeat(depth - 1))
      }
      Value::Statements(name) => format!("b.statements({}, {})", self.id, self.at(name)),
      Value::Raw => format!("b.raw({})", self.id),
      Value::SourceType => "b.sourceType".to_owned(),
      Value::Hashbang => "b.hashbang()".to_owned(),
      Value::RegExp(pattern, flags) => {
        format!("regExp({}, {})", self.field(pattern), self.field(flags))
      }
      Value::BigInt(name) => format!("BigInt({})", self.field(name)),
      Value::Digits(name) => format!("BigInt({}).toString()", self.field(name)),
    }
  }

  fn fields(&mut self, fields: &[Field], depth: usize) -> String {
    let mut out = String::new();
    for field in fields {
      let value = self.value(&field.value, depth + 1);
      let _ = writeln!(out, "{}{}: {value},", "    ".repeat(depth), field.name);
    }
    out
  }

  fn field(&self, name: &str) -> String {
    let (at, kind) = self.layout.field(name);
    let id = self.id;
    match kind {
      FieldKind::Node => format!("b.child({id}, {at})"),
      FieldKind::OptionalNode => format!("b.optional({id}, {at})"),
      FieldKind::List => format!("b.list({id}, {at})"),
      FieldKind::Text => format!("b.text({id}, {at})"),
      FieldKind::OptionalText => format!("b.optionalText({id}, {at})"),
      FieldKind::F64 => format!("b.f64({id}, {at})"),
      FieldKind::Bool => format!("b.field({id}, {at}) === 1"),
      FieldKind::Flags { name, .. } => format!("letters(FLAGS.{name}, b.field({id}, {at}))"),
      FieldKind::Enum { name, .. } => format!("ENUMS.{name}[b.field({id}, {at})]"),
    }
  }

  fn cond(&mut self, cond: Cond) -> String {
    match cond {
      Cond::Has(name) => match self.layout.field(name) {
        (at, FieldKind::List) => format!("b.field({}, {}) !== 0", self.id, at + 1),
        _ => format!("{} !== NO_NODE", self.word(name)),
      },
      Cond::Is(name, symbols) => {
        let FieldKind::Enum { codes, .. } = self.layout.field(name).1 else {
          panic!("{name} is not an enum field")
        };
        let tests: Vec<String> = symbols
          .iter()
          .map(|symbol| {
            let (code, _) = codes.iter().find(|(_, name)| name == symbol).unwrap();
            format!("{} === {code}", self.word(name))
          })
          .collect();
        match tests.as_slice() {
          [test] => test.clone(),
          _ => format!("({})", tests.join(" || ")),
        }
      }
      Cond::Flag(name, bit) => {
        let FieldKind::Flags { bits, .. } = self.layout.field(name).1 else {
          panic!("{name} is not a flags field")
        };
        let (mask, _) = bits.iter().find(|(_, name)| *name == bit).unwrap();
        format!("({} & {mask}) !== 0", self.word(name))
      }
      Cond::Kind(name, tag) => format!(
        "b.tag({}) === {} /* {} */",
        self.word(name),
        tag as u32,
        tag.name()
      ),
      Cond::Same(left, right) => format!("{} === {}", self.word(left), self.word(right)),
      Cond::At(pos, text) => format!("b.source.startsWith({text:?}, {})", self.position(*pos)),
    }
  }

  /// UTF-16 偏移。
  fn position(&mut self, pos: Pos) -> String {
    let id = self.id;
    match pos {
      Pos::Start => format!("b.start({id})"),
      Pos::End => format!("b.end({id})"),
      Pos::EndOf(name) => self.end_of(&[name]),
      Pos::Plus(pos, delta) => {
        let sign = if delta < 0 { '-' } else { '+' };
        format!("{} {sign} {}", self.position(*pos), delta.unsigned_abs())
      }
      Pos::Of(name, pos) => {
        // 只有 export 声明用到：声明是带装饰器的 class。
        let layout = NodeLayout::of(WireTag::ClassDeclaration as u32);
        self.within(name, layout, |scope| scope.position(*pos))
      }
      Pos::If(cond, yes, no) => {
        let cond = self.cond(cond);
        let (yes, no) = (self.position(*yes), self.position(*no));
        format!("({cond} ? {yes} : {no})")
      }
      Pos::Skip(pos) => format!("b.skip({})", self.position(*pos)),
      Pos::SkipWord(pos, word) => format!("b.skipWord({}, {word:?})", self.position(*pos)),
      Pos::Find(anchors, target) => {
        format!("b.find({}, {:?})", self.end_of(anchors), target.to_string())
      }
    }
  }

  /// 首个存在的字段的末尾，都不存在时是节点的起点。
  fn end_of(&self, names: &[&str]) -> String {
    let id = self.id;
    let mut out = String::from("(");
    for name in names {
      let (at, kind) = self.layout.field(name);
      let method = match kind {
        FieldKind::List => "endOfList",
        _ => "endOfChild",
      };
      let _ = write!(out, "b.{method}({id}, {at}) ?? ");
    }
    let _ = write!(out, "b.start({id}))");
    out
  }
}
