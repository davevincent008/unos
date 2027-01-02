//! 由映射表生成 `js/estree.mjs` 的构造函数：每种节点一个 `(id, at, start, end) => 对象`。`at` 是 payload 在
//! `words` 中的起点，后两项是换算好的位置；`words`、`nodes` 等状态与用到的函数在该文件的手写部分。各数组都
//! 按 tag 编号存放：`BUILD` 用于 JavaScript；`BUILD_TS` 用于 TypeScript，只重新生成与前者不同的；`LATE`、
//! `LATE_TS` 与它们相同，但 [`LATE`] 所列的节点另有一份；其余是节点在特定位置上的形状，没有列出的种类由第 0 项
//! 处理。

use super::shape::{Cond, Field, Place, Pos, Value};
use super::table::{BINDINGS, KEYWORD_TYPES, SHAPES, TYPESCRIPT};
use crate::wire::WireTag;
use crate::wire::schema::{FieldKind, NodeLayout};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// 有第二份构造函数的节点，是数量最多的几种。两份内容相同，用途见手写部分的 `toEstree`。
const LATE: [WireTag; 3] = [
  WireTag::Identifier,
  WireTag::StaticMemberExpression,
  WireTag::CallExpression,
];

/// `js/estree.mjs` 生成段的内容，不含首尾标记行。
pub(crate) fn builders() -> String {
  let mut out = String::from("const BUILD = [];\n");
  for (tag, value) in SHAPES {
    write_builder(&mut out, "BUILD", *tag, &builder(*tag, value, false));
  }
  out.push_str("const BUILD_TS = BUILD.slice();\n");
  for (tag, value) in SHAPES {
    let typescript = builder(*tag, value, true);
    if typescript != builder(*tag, value, false) {
      write_builder(&mut out, "BUILD_TS", *tag, &typescript);
    }
  }
  for (tag, value) in TYPESCRIPT {
    write_builder(&mut out, "BUILD_TS", *tag, &builder(*tag, value, true));
  }
  for (array, first, ts) in [("LATE", "BUILD", false), ("LATE_TS", "BUILD_TS", true)] {
    let _ = writeln!(out, "const {array} = {first}.slice();");
    for late in LATE {
      let (tag, value) = SHAPES
        .iter()
        .find(|&&(tag, _)| tag as u32 == late as u32)
        .expect("the table lists every JavaScript node");
      write_builder(&mut out, array, *tag, &builder(*tag, value, ts));
    }
  }
  write_shapes(&mut out, "BINDING", BINDINGS);
  for (place, array) in Place::ALL {
    write_shapes(&mut out, array, place.shapes());
    if let Some(other) = place.other() {
      // 对任何种类都适用，不会用到布局。
      let other = builder(WireTag::Program, other, true);
      let _ = writeln!(out, "{array}[0] = {other}");
    }
  }
  write_keyword_types(&mut out);
  // 手写部分要判断的 tag。
  for (name, tag) in [
    ("IDENTIFIER", WireTag::Identifier),
    ("PARENTHESIZED_EXPRESSION", WireTag::ParenthesizedExpression),
    ("PROPERTY", WireTag::Property),
  ] {
    let _ = writeln!(out, "const {name} = {};", tag as u32);
  }
  out
}

fn write_shapes(out: &mut String, array: &str, shapes: &[(WireTag, Value)]) {
  let _ = writeln!(out, "const {array} = [];");
  for (tag, value) in shapes {
    write_builder(out, array, *tag, &builder(*tag, value, true));
  }
}

fn write_builder(out: &mut String, array: &str, tag: WireTag, builder: &str) {
  let _ = writeln!(
    out,
    "// {}\n{array}[{}] = {builder}",
    tag.name(),
    tag as u32
  );
}

/// 关键字类型的节点类型，按 wire 编码存放。
fn write_keyword_types(out: &mut String) {
  let layout = NodeLayout::of(WireTag::KeywordType as u32);
  let (_, FieldKind::Enum { codes, .. }) = layout.field("kind") else {
    panic!("the keyword is an enum")
  };
  out.push_str("const KEYWORD_TYPE = [];\n");
  for (code, symbol) in codes {
    let (_, ty) = KEYWORD_TYPES
      .iter()
      .find(|(name, _)| name == symbol)
      .unwrap();
    let _ = writeln!(out, "KEYWORD_TYPE[{code}] = {ty:?};");
  }
}

/// 构造函数的参数。
const PARAMETERS: &str = "(id, at, start, end)";

/// 一个构造函数，连同末尾的分号。
fn builder(tag: WireTag, value: &Value, ts: bool) -> String {
  let mut scope = Scope {
    layout: NodeLayout::of(tag as u32),
    id: "id".to_owned(),
    children: BTreeMap::new(),
    ts,
  };
  let result = scope.value(value, 1);
  if scope.children.is_empty() {
    // 以 `{` 开头的箭头函数体是语句块。
    return if result.starts_with('{') {
      format!("{PARAMETERS} => ({result});")
    } else {
      format!("{PARAMETERS} => {result};")
    };
  }
  let mut out = format!("{PARAMETERS} => {{\n");
  for (name, child) in scope.children {
    let _ = writeln!(out, "    const {name} = {child};");
  }
  let _ = write!(out, "    return {};\n}};", scope_indent(&result));
  out
}

/// 对象的一个属性。
fn property(name: &str, value: &str) -> String {
  if name == value {
    name.to_owned()
  } else {
    format!("{name}: {value}")
  }
}

/// 节点只在 TypeScript 中出现。
fn is_typescript(tag: WireTag) -> bool {
  TYPESCRIPT
    .iter()
    .any(|&(listed, _)| listed as u32 == tag as u32)
}

/// 文本就是节点自身的名称：不含转义时与节点的范围相同，解析器总是用同一个 token 的范围创建两者。
fn is_own_text(tag: WireTag) -> bool {
  matches!(tag, WireTag::Identifier | WireTag::JsxIdentifier)
}

/// 函数体比单个表达式多缩进一层。
fn scope_indent(text: &str) -> String {
  text.replace('\n', "\n    ")
}

/// 正在生成的节点。
struct Scope {
  layout: &'static NodeLayout,
  /// 保存节点编号的变量。
  id: String,
  /// 要先取出编号的子节点：变量名与取值。
  children: BTreeMap<String, String>,
  /// 为 TypeScript 生成；否则略去只对它有意义的部分。
  ts: bool,
}

impl Scope {
  fn at(&self, name: &str) -> usize {
    self.layout.field(name).0
  }

  /// payload 的第 `offset` 个字在 `words` 中的下标。
  fn index(&self, offset: usize) -> String {
    let at = match self.id.as_str() {
      "id" => "at".to_owned(),
      id => format!("payload({id})"),
    };
    match offset {
      0 => at,
      _ => format!("{at} + {offset}"),
    }
  }

  fn read(&self, offset: usize) -> String {
    format!("words[{}]", self.index(offset))
  }

  fn is_signature(&self, name: &str) -> bool {
    self.layout.signature(name).is_some()
  }

  /// 单字字段或子节点编号。
  fn word(&mut self, name: &str) -> String {
    match self.layout.signature(name) {
      Some(_) => self.child(name),
      None => self.read(self.at(name)),
    }
  }

  /// 要多次用到的子节点编号，先存入变量。
  fn child(&mut self, name: &str) -> String {
    let value = match self.layout.signature(name) {
      Some(node) => format!(
        "signature({}, {}, {}, {})",
        self.read(node.flags),
        node.bit,
        node.later,
        self.index(node.list)
      ),
      None => self.read(self.at(name)),
    };
    if self.id != "id" {
      return value;
    }
    let mut variable = String::new();
    for (index, word) in name.split('_').enumerate() {
      let (first, rest) = word.split_at(1);
      if index == 0 {
        variable.push_str(first);
      } else {
        variable.push_str(&first.to_uppercase());
      }
      variable.push_str(rest);
    }
    variable.push_str("Id");
    self.children.insert(variable.clone(), value);
    variable
  }

  /// 在子节点上生成。
  fn within<T>(&mut self, name: &str, tag: WireTag, generate: impl FnOnce(&mut Self) -> T) -> T {
    assert_eq!(self.id, "id", "nested child access is not supported");
    let id = self.child(name);
    let layout = std::mem::replace(&mut self.layout, NodeLayout::of(tag as u32));
    let outer = std::mem::replace(&mut self.id, id);
    let result = generate(self);
    self.id = outer;
    self.layout = layout;
    result
  }

  /// 生成时就能确定的条件。
  fn known(&self, cond: Cond) -> Option<bool> {
    match cond {
      Cond::Ts => Some(self.ts),
      Cond::Kind(_, tag) | Cond::Of(_, tag, _) if !self.ts && is_typescript(tag) => Some(false),
      Cond::Has(name) if !self.ts && self.is_signature(name) => Some(false),
      Cond::All(conds) => {
        let known: Vec<_> = conds.iter().map(|&cond| self.known(cond)).collect();
        if known.contains(&Some(false)) {
          Some(false)
        } else {
          known.iter().all(Option::is_some).then_some(true)
        }
      }
      Cond::Any(conds) => {
        let known: Vec<_> = conds.iter().map(|&cond| self.known(cond)).collect();
        if known.contains(&Some(true)) {
          Some(true)
        } else {
          known.iter().all(Option::is_some).then_some(false)
        }
      }
      _ => None,
    }
  }

  fn value(&mut self, value: &Value, depth: usize) -> String {
    match *value {
      Value::Field(name) => self.field(name),
      // TypeScript 的 `Identifier` 含有数组，浅拷贝会共用它。
      Value::Copy(name) if self.ts => format!("copy({})", self.word(name)),
      Value::Copy(name) => format!("{{ ...{} }}", self.field(name)),
      Value::Target(name) => match self.layout.field(name) {
        (at, FieldKind::List) => format!("targets({})", self.index(at)),
        _ => format!("target({})", self.word(name)),
      },
      Value::Binding(name) if self.ts => match self.layout.field(name) {
        (at, FieldKind::List) => format!("bindings({})", self.index(at)),
        (_, FieldKind::OptionalNode) => {
          let child = self.child(name);
          format!("({child} === NO_NODE ? null : binding({child}))")
        }
        _ => format!("binding({})", self.word(name)),
      },
      Value::Binding(name) => self.field(name),
      Value::As(place, name) => {
        let (_, array) = Place::ALL
          .into_iter()
          .find(|&(other, _)| other == place)
          .unwrap();
        match self.layout.field(name) {
          (at, FieldKind::List) => format!("listAs({array}, {})", self.index(at)),
          _ => format!("as({array}, {})", self.word(name)),
        }
      }
      Value::Unused => "null".to_owned(),
      Value::Itself => format!("nodes[{}]", self.id),
      Value::Null => "null".to_owned(),
      Value::Empty => "[]".to_owned(),
      Value::Single(value) => format!("[{}]", self.value(value, depth)),
      Value::Str(text) => format!("{text:?}"),
      Value::Bool(value) => value.to_string(),
      Value::Test(cond) => match self.known(cond) {
        Some(value) => value.to_string(),
        None => self.cond(cond),
      },
      Value::If(cond, yes, no) => {
        if let Some(value) = self.known(cond) {
          return self.value(if value { yes } else { no }, depth);
        }
        let cond = self.cond(cond);
        let (yes, no) = (self.value(yes, depth), self.value(no, depth));
        format!("({cond} ? {yes} : {no})")
      }
      Value::In(name, tag, value) => self.within(name, tag, |scope| scope.value(value, depth)),
      Value::Node(node) => {
        let pad = "    ".repeat(depth);
        let (start, end) = (self.position(node.start), self.position(node.end));
        let fields = self.fields(node.fields, depth);
        format!(
          "{{\n{pad}type: {:?},\n{pad}{},\n{pad}{},\n{fields}{}}}",
          node.ty,
          property("start", &start),
          property("end", &end),
          "    ".repeat(depth - 1)
        )
      }
      Value::Merge(name, patch) => {
        let child = self.word(name);
        let pad = "    ".repeat(depth);
        let (start, end) = (self.position(patch.start), self.position(patch.end));
        let fields = self.fields(patch.fields, depth);
        format!(
          "Object.assign(binding({child}), {{\n{pad}{},\n{pad}{},\n{fields}{}}})",
          property("start", &start),
          property("end", &end),
          "    ".repeat(depth - 1)
        )
      }
      Value::Object(fields) => {
        let fields = self.fields(fields, depth);
        format!("{{\n{fields}{}}}", "    ".repeat(depth - 1))
      }
      Value::Statements(name) => format!("statements({})", self.index(self.at(name))),
      Value::Keyword(name) => {
        let ty = format!("KEYWORD_TYPE[{}]", self.word(name));
        let (start, end) = (self.position(Pos::Start), self.position(Pos::End));
        format!(
          "{{ type: {ty}, {}, {} }}",
          property("start", &start),
          property("end", &end)
        )
      }
      Value::ModuleName => self.module("moduleName"),
      Value::ModuleBody => self.module("moduleBody"),
      Value::Raw => {
        let (start, end) = (self.position(Pos::Start), self.position(Pos::End));
        format!("source.slice({start}, {end})")
      }
      Value::SourceType => "sourceType".to_owned(),
      Value::Hashbang => "hashbang()".to_owned(),
      Value::RegExp(pattern, flags) => {
        format!("regExp({}, {})", self.field(pattern), self.field(flags))
      }
      Value::BigInt(name) => format!("BigInt({})", self.field(name)),
      Value::Digits(name) => format!("BigInt({}).toString()", self.field(name)),
    }
  }

  fn fields(&mut self, fields: &[Field], depth: usize) -> String {
    let mut out = String::new();
    let ts = self.ts;
    for field in fields.iter().filter(|field| ts || !field.ts) {
      let value = self.value(&field.value, depth + 1);
      let _ = writeln!(
        out,
        "{}{},",
        "    ".repeat(depth),
        property(field.name, &value)
      );
    }
    out
  }

  fn field(&mut self, name: &str) -> String {
    if self.is_signature(name) {
      return format!("nodeOrNull({})", self.child(name));
    }
    let (at, kind) = self.layout.field(name);
    let (index, word) = (self.index(at), self.read(at));
    match kind {
      FieldKind::Node => format!("nodes[{word}]"),
      FieldKind::OptionalNode => format!("optional({index})"),
      FieldKind::List => format!("list({index})"),
      FieldKind::Text if self.id == "id" && is_own_text(self.layout.tag) => {
        format!("ownText({index}, start, end)")
      }
      FieldKind::Text => format!("text({index})"),
      FieldKind::OptionalText => format!("optionalText({index})"),
      FieldKind::F64 => format!("reader.f64At({index})"),
      FieldKind::Bool => format!("{word} === 1"),
      FieldKind::Flags { name, .. } => format!("letters(FLAGS.{name}, {word})"),
      FieldKind::Enum { name, .. } => format!("ENUMS.{name}[{word}]"),
    }
  }

  /// 可选的子节点，编号可能是 `NO_NODE`。
  fn is_optional(&self, name: &str) -> bool {
    self.is_signature(name) || matches!(self.layout.field(name).1, FieldKind::OptionalNode)
  }

  /// 去掉生成时已确定的各项后，用 `operator` 连接。
  fn join(&mut self, conds: &[Cond], operator: &str) -> String {
    let unknown = conds.iter().filter(|&&cond| self.known(cond).is_none());
    let unknown: Vec<Cond> = unknown.copied().collect();
    let tests: Vec<String> = unknown.into_iter().map(|cond| self.cond(cond)).collect();
    match tests.as_slice() {
      [test] => test.clone(),
      _ => format!("({})", tests.join(operator)),
    }
  }

  fn cond(&mut self, cond: Cond) -> String {
    match cond {
      Cond::Ts => unreachable!("the language is known"),
      Cond::All(conds) => self.join(conds, " && "),
      Cond::Any(conds) => self.join(conds, " || "),
      Cond::Has(name) => {
        if self.is_optional(name) {
          return format!("{} !== NO_NODE", self.word(name));
        }
        format!("{} !== 0", self.read(self.at(name) + 1))
      }
      Cond::True(name) => format!("{} === 1", self.word(name)),
      Cond::Text(name, text) => {
        format!("text({}) === {text:?}", self.index(self.at(name)))
      }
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
      Cond::Kind(name, tag) => {
        let child = self.child(name);
        let kind = format!("tagOf({child}) === {} /* {} */", tag as u32, tag.name());
        if self.is_optional(name) {
          format!("({child} !== NO_NODE && {kind})")
        } else {
          kind
        }
      }
      Cond::Of(name, tag, cond) => {
        let kind = self.cond(Cond::Kind(name, tag));
        let cond = self.within(name, tag, |scope| scope.cond(*cond));
        format!("({kind} && {cond})")
      }
      Cond::Same(left, right) => format!("{} === {}", self.word(left), self.word(right)),
      Cond::At(pos, text) => format!("source.startsWith({text:?}, {})", self.position(*pos)),
    }
  }

  /// UTF-16 偏移。
  fn position(&mut self, pos: Pos) -> String {
    match pos {
      Pos::Start if self.id == "id" => "start".to_owned(),
      Pos::End if self.id == "id" => "end".to_owned(),
      Pos::Start => format!("startOf({})", self.id),
      Pos::End => format!("endOf({})", self.id),
      Pos::StartOf(name) => format!("startOf({})", self.word(name)),
      Pos::EndOf(name) => self.end_of(&[name]),
      Pos::Plus(pos, delta) => {
        let sign = if delta < 0 { '-' } else { '+' };
        format!("{} {sign} {}", self.position(*pos), delta.unsigned_abs())
      }
      Pos::Of(name, tag, pos) => self.within(name, tag, |scope| scope.position(*pos)),
      Pos::If(cond, yes, no) => {
        if let Some(value) = self.known(cond) {
          return self.position(if value { *yes } else { *no });
        }
        let cond = self.cond(cond);
        let (yes, no) = (self.position(*yes), self.position(*no));
        format!("({cond} ? {yes} : {no})")
      }
      Pos::Skip(pos) => format!("skip({})", self.position(*pos)),
      Pos::SkipWord(pos, word) => format!("skipWord({}, {word:?})", self.position(*pos)),
      Pos::Find(anchors, target) => {
        format!("find({}, {:?})", self.end_of(anchors), target.to_string())
      }
    }
  }

  /// 调用处理嵌套模块声明的函数。
  fn module(&mut self, method: &str) -> String {
    let (name, body) = (self.at("name"), self.at("body"));
    let is_global = self.cond(Cond::Is("keyword", &["global"]));
    format!("{method}({}, {name}, {body}, {is_global})", self.id)
  }

  /// 首个存在的字段的末尾，都不存在时是节点的起点。
  fn end_of(&mut self, names: &[&str]) -> String {
    let mut out = String::from("(");
    for name in names {
      if self.is_signature(name) {
        if self.ts {
          let _ = write!(out, "endOfNode({}) ?? ", self.child(name));
        }
        continue;
      }
      let (at, kind) = self.layout.field(name);
      let _ = match kind {
        FieldKind::List => write!(out, "endOfList({}) ?? ", self.index(at)),
        FieldKind::OptionalNode => write!(out, "endOfChild({}) ?? ", self.index(at)),
        _ if out == "(" => return format!("endOf({})", self.read(at)),
        _ => {
          let _ = write!(out, "endOf({}))", self.read(at));
          return out;
        }
      };
    }
    let start = self.position(Pos::Start);
    if out == "(" {
      return start;
    }
    let _ = write!(out, "{start})");
    out
  }
}
