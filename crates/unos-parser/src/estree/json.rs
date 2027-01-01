//! 解释映射表，从根节点起按源码顺序写出 JSON。
//!
//! 未写完的部分放在显式栈里，长的左结合链不会耗尽调用栈。

use super::EstreeError;
use super::shape::{Cond, Field, Node, Patch, Place, Pos, Value};
use super::table::{BINDINGS, KEYWORD_TYPES, SHAPES, TARGET_PROPERTY, TYPESCRIPT};
use crate::ast::{Ast, Comment, CommentKind, NodeId, NodeRange, StringValue, source_offset};
use crate::ast_children::ChildSink;
use crate::parser::TokenFinder;
use crate::position::Utf16Offsets;
use crate::wire::schema::{FieldKind, LAYOUT, NodeLayout};
use crate::wire::{
  COMMENT_WORDS, COOKED_ABSENT, DIAGNOSTIC_WORDS, HEADER_SIZE, NO_NODE, RECORD_WORDS, TOKEN_WORDS,
  WTF8_ORIGIN, WireTag,
};
use crate::{SourceType, syntax::Parsed};
use std::fmt::Write as _;

/// 栈中尚未写出的一项。
enum Step {
  Value(&'static Value, u32),
  /// 一个子节点，由它自己在表中的一项决定写成什么。
  Child(u32),
  /// 作赋值目标的子节点，见 [`Value::Target`]。
  Target(u32),
  /// TypeScript 中作绑定的子节点，见 [`Value::Binding`]。
  Binding(u32),
  /// 按所在位置取形状的子节点，见 [`Value::As`]。
  As(Place, u32),
  /// 指令语句，写法同 [`Self::Child`]，多一个 `directive`。
  Directive(u32),
  /// 对象的键，连同它之前的逗号。
  Key(&'static str),
  /// 列表中一项之前的逗号。
  Item,
  Close(char),
  /// `TSQualifiedName` 的开头，连同 `left` 的键，参数是首尾两个名称。
  QualifiedName(u32, u32),
}

pub(super) fn write(parsed: &Parsed<'_, '_>) -> Result<String, EstreeError> {
  let ast = parsed.ast();
  debug_assert!(children_come_first(ast), "a node precedes its child");
  let bytes = ast.to_wire_bytes()?;
  let writer = Writer {
    wire: Wire::new(&bytes, ast.source()),
    source: ast.source(),
    source_type: parsed.options.source_type,
    ts: parsed.options.language.is_typescript(),
    offsets: Utf16Offsets::new(ast.source()),
    tokens: TokenFinder::new(ast.source(), parsed.options),
    shapes: [None; LAYOUT.len() + 1],
    out: String::new(),
    steps: Vec::new(),
  };
  writer.write(ast.root().index())
}

/// 注释不在 wire 的节点记录中，直接从 [`Ast::comments`] 取得。
pub(super) fn write_comments(ast: &Ast<'_, '_>) -> String {
  let offsets = Utf16Offsets::new(ast.source());
  let mut out = String::from("[");
  for &Comment {
    kind, text, span, ..
  } in ast.comments()
  {
    if out.len() > 1 {
      out.push(',');
    }
    let ty = match kind {
      CommentKind::Block => "Block",
      CommentKind::Line | CommentKind::HtmlOpen | CommentKind::HtmlClose => "Line",
    };
    let _ = write!(out, r#"{{"type":"{ty}","value":"#);
    write_text(&mut out, ast.text(text));
    let (start, end) = (offsets.at(span.start), offsets.at(span.end));
    let _ = write!(out, r#","start":{start},"end":{end}}}"#);
  }
  out.push(']');
  out
}

/// `js/estree.mjs` 按编号从小到大创建对象，要求子节点的编号都小于父节点。
fn children_come_first(ast: &Ast<'_, '_>) -> bool {
  struct Check<'a, 'src, 'arena> {
    ast: &'a Ast<'src, 'arena>,
    parent: u32,
    ok: bool,
  }
  impl ChildSink for Check<'_, '_, '_> {
    fn node(&mut self, id: NodeId) {
      self.ok &= id.index() < self.parent;
    }
    fn list(&mut self, range: NodeRange) {
      for &id in self.ast.children(range) {
        self.node(id);
      }
    }
  }
  (0..).zip(ast.node_data()).all(|(parent, data)| {
    let mut check = Check {
      ast,
      parent,
      ok: true,
    };
    data.children_rev(&mut check);
    check.ok
  })
}

/// wire 数据的只读视图，布局见 [`crate::wire`]。
struct Wire<'a> {
  words: &'a [[u8; 4]],
  /// extras 段的起始字。
  extras: usize,
  pool: &'a [u8],
  source: &'a str,
}

impl<'a> Wire<'a> {
  fn new(bytes: &'a [u8], source: &'a str) -> Self {
    let (words, _) = bytes.as_chunks::<4>();
    let count = |at: usize| u32::from_le_bytes(words[at]) as usize;
    let extras = HEADER_SIZE / 4 + count(2) * RECORD_WORDS;
    let pool = extras
      + count(3)
      + count(6) * COMMENT_WORDS
      + count(7) * DIAGNOSTIC_WORDS
      + count(8) * TOKEN_WORDS;
    Self {
      words,
      extras,
      pool: &bytes[pool * 4..],
      source,
    }
  }

  fn word(&self, at: usize) -> u32 {
    u32::from_le_bytes(self.words[at])
  }

  fn record(&self, id: u32) -> usize {
    HEADER_SIZE / 4 + id as usize * RECORD_WORDS
  }

  fn tag(&self, id: u32) -> u32 {
    self.word(self.record(id))
  }

  fn start(&self, id: u32) -> u32 {
    self.word(self.record(id) + 1)
  }

  fn end(&self, id: u32) -> u32 {
    self.word(self.record(id) + 2)
  }

  /// 字段的首个 payload 字的位置与写法。
  fn field(&self, id: u32, name: &str) -> (usize, FieldKind) {
    let (at, kind) = NodeLayout::of(self.tag(id)).field(name);
    (self.record(id) + 3 + at, kind)
  }

  /// 单字字段的值。
  fn scalar(&self, id: u32, name: &str) -> u32 {
    self.word(self.field(id, name).0)
  }

  fn list(&self, at: usize) -> impl DoubleEndedIterator<Item = u32> + ExactSizeIterator + '_ {
    let start = self.extras + self.word(at) as usize;
    let count = self.word(at + 1) as usize;
    self.words[start..start + count]
      .iter()
      .map(|&word| u32::from_le_bytes(word))
  }

  /// `[origin, start, byte_length]` 的文本，缺省时为 `None`。
  fn text(&self, at: usize) -> Option<StringValue<'a>> {
    let range = self.word(at + 1) as usize..(self.word(at + 1) + self.word(at + 2)) as usize;
    Some(match self.word(at) {
      0 => StringValue::Utf8(&self.source[range]),
      WTF8_ORIGIN => StringValue::Wtf8(&self.pool[range]),
      COOKED_ABSENT => return None,
      _ => StringValue::Utf8(str::from_utf8(&self.pool[range]).expect("the pool text is UTF-8")),
    })
  }

  /// 字段引用的最后一个子节点，也可以是签名节点：缺省或列表为空时为 `None`。
  fn last_child(&self, id: u32, name: &str) -> Option<u32> {
    let layout = NodeLayout::of(self.tag(id));
    let payload = self.record(id) + 3;
    if let Some(node) = layout.signature(name) {
      let flags = self.word(payload + node.flags);
      let list = self.extras + self.word(payload + node.list) as usize;
      let later = (flags & node.later).count_ones() as usize;
      return (flags & node.bit != 0).then(|| self.word(list - 1 - later));
    }
    let (at, kind) = self.field(id, name);
    match kind {
      FieldKind::Node | FieldKind::OptionalNode => Some(self.word(at)).filter(|&id| id != NO_NODE),
      FieldKind::List => self.list(at).next_back(),
      _ => unreachable!("{name} is not a child field"),
    }
  }

  /// 该种类的子节点；缺省或是其他种类时为 `None`。
  fn child_of(&self, id: u32, name: &str, tag: WireTag) -> Option<u32> {
    let child = self.last_child(id, name)?;
    (self.tag(child) == tag as u32).then_some(child)
  }

  /// [`Self::child_of`]，种类已由映射表中的条件确认。
  fn expect_child(&self, id: u32, name: &str, tag: WireTag) -> u32 {
    let child = self.child_of(id, name, tag);
    child.unwrap_or_else(|| unreachable!("{name} is not a {}", tag.name()))
  }
}

struct Writer<'a> {
  wire: Wire<'a>,
  source: &'a str,
  source_type: SourceType,
  /// 语言是 TypeScript，包括 TSX 与声明文件。
  ts: bool,
  offsets: Utf16Offsets<'a>,
  tokens: TokenFinder<'a>,
  /// 各 tag 在映射表中的一项，按 tag 编号排列；编号从 1 开始，第 0 项空着。
  shapes: [Option<&'static Value>; LAYOUT.len() + 1],
  out: String,
  steps: Vec<Step>,
}

impl<'a> Writer<'a> {
  fn write(mut self, root: u32) -> Result<String, EstreeError> {
    for (tag, value) in SHAPES.iter().chain(TYPESCRIPT) {
      self.shapes[*tag as usize] = Some(value);
    }
    self.steps.push(Step::Child(root));
    while let Some(step) = self.steps.pop() {
      match step {
        Step::Child(id) => self.value(self.shape(id)?, id)?,
        Step::Target(id) => {
          let (shape, id) = self.target(id)?;
          self.value(shape, id)?;
        }
        Step::Binding(id) => {
          let (shape, id) = self.binding(id)?;
          self.value(shape, id)?;
        }
        Step::As(place, id) => {
          let shape = match find(place.shapes(), self.wire.tag(id)).or(place.other()) {
            Some(shape) => shape,
            None => self.shape(id)?,
          };
          self.value(shape, id)?;
        }
        Step::Directive(id) => self.directive(id)?,
        Step::Value(value, id) => self.value(value, id)?,
        Step::Key(name) => self.key(name),
        Step::Item => self.separate('['),
        Step::Close(close) => self.out.push(close),
        Step::QualifiedName(first, last) => {
          let (start, end) = (self.wire.start(first), self.wire.end(last));
          self.head("TSQualifiedName", start, end);
          self.key("left");
        }
      }
    }
    Ok(self.out)
  }

  /// 节点在映射表中的一项。
  fn shape(&self, id: u32) -> Result<&'static Value, EstreeError> {
    let tag = self.wire.tag(id);
    self.shapes[tag as usize].ok_or_else(|| EstreeError::Node(NodeLayout::of(tag).tag.name()))
  }

  /// 赋值目标的形状，以及去掉括号后的节点。
  fn target(&self, mut id: u32) -> Result<(&'static Value, u32), EstreeError> {
    while self.wire.tag(id) == WireTag::ParenthesizedExpression as u32 {
      id = self.wire.scalar(id, "expression");
    }
    let tag = self.wire.tag(id);
    let shape = if tag == WireTag::Property as u32 {
      &TARGET_PROPERTY
    } else {
      self.shape(id)?
    };
    Ok((shape, id))
  }

  /// 绑定的形状与节点。[`BINDINGS`] 只用于绑定：参数 `this` 是名称，而赋值目标 `this` 是（非法的）表达式。
  fn binding(&self, id: u32) -> Result<(&'static Value, u32), EstreeError> {
    match find(BINDINGS, self.wire.tag(id)) {
      Some(shape) => Ok((shape, id)),
      None => self.target(id),
    }
  }

  fn value(&mut self, value: &'static Value, id: u32) -> Result<(), EstreeError> {
    match *value {
      Value::Field(name) | Value::Copy(name) => self.field(id, name, Step::Child),
      Value::Target(name) => self.field(id, name, Step::Target),
      Value::Binding(name) if self.ts => self.field(id, name, Step::Binding),
      Value::Binding(name) => self.field(id, name, Step::Child),
      Value::As(place, name) => self.field(id, name, |child| Step::As(place, child)),
      Value::Unused => unreachable!("the parent writes this node"),
      Value::Itself => return self.value(self.shape(id)?, id),
      Value::Null | Value::RegExp(..) | Value::BigInt(_) => self.out.push_str("null"),
      Value::Empty => self.out.push_str("[]"),
      Value::Single(value) => {
        self.out.push('[');
        self.steps.push(Step::Close(']'));
        self.steps.push(Step::Value(value, id));
      }
      Value::Str(text) => self.text(text),
      Value::Bool(value) => self.bool(value),
      Value::Test(cond) => {
        let value = self.test(cond, id);
        self.bool(value);
      }
      Value::If(cond, yes, no) => {
        return self.value(if self.test(cond, id) { yes } else { no }, id);
      }
      Value::In(name, tag, value) => {
        return self.value(value, self.wire.expect_child(id, name, tag));
      }
      Value::Node(node) => self.node(node, id),
      Value::Merge(name, patch) => return self.merge(name, &[(patch, id)]),
      Value::Object(fields) => {
        self.out.push('{');
        self.fields(fields, id);
      }
      Value::Statements(name) => self.statements(id, name),
      Value::Keyword(name) => {
        let (_, ty) = KEYWORD_TYPES
          .iter()
          .find(|&&(symbol, _)| symbol == self.symbol(id, name))
          .expect("every keyword type is listed");
        self.head(ty, self.wire.start(id), self.wire.end(id));
        self.out.push('}');
      }
      Value::ModuleName => self.module_name(id),
      Value::ModuleBody => match self.wire.last_child(self.innermost_module(id), "body") {
        Some(body) => self.steps.push(Step::Child(body)),
        None => self.out.push_str("null"),
      },
      Value::Raw => {
        let raw = self.slice(self.wire.start(id), self.wire.end(id));
        self.text(raw);
      }
      Value::SourceType => self.text(match self.source_type {
        // ESTree 没有 CommonJS
        SourceType::Script | SourceType::CommonJs => "script",
        SourceType::Module => "module",
      }),
      Value::Hashbang => self.hashbang(),
      Value::Digits(name) => {
        let text = self.wire.text(self.wire.field(id, name).0);
        let text = text.and_then(StringValue::as_str).unwrap_or_default();
        self.text(&decimal_digits(text));
      }
    }
    Ok(())
  }

  /// 写出子节点 `name`，改写其中一部分。`patches` 从内到外排列，各带求值的节点，`name` 是最内层的
  /// 字段；外层的改写优先。
  fn merge(&mut self, name: &str, patches: &[(Patch, u32)]) -> Result<(), EstreeError> {
    let (_, parent) = patches[0];
    let (mut shape, child) = self.binding(self.wire.scalar(parent, name))?;
    while let Value::If(cond, yes, no) = *shape {
      shape = if self.test(cond, child) { yes } else { no };
    }
    match *shape {
      Value::Merge(name, patch) => {
        let mut inner = vec![(patch, child)];
        inner.extend_from_slice(patches);
        self.merge(name, &inner)
      }
      Value::Node(node) => {
        let &(outer, id) = patches.last().expect("there is at least one patch");
        self.head(
          node.ty,
          self.position(outer.start, id),
          self.position(outer.end, id),
        );
        self.steps.push(Step::Close('}'));
        for field in node.fields.iter().rev() {
          let patched = patches.iter().rev().find_map(|&(patch, id)| {
            let found = patch
              .fields
              .iter()
              .find(|patched| patched.name == field.name)?;
            Some((&found.value, id))
          });
          let (value, id) = patched.unwrap_or((&field.value, child));
          self.steps.push(Step::Value(value, id));
          self.steps.push(Step::Key(field.name));
        }
        Ok(())
      }
      _ => unreachable!("a binding is written as a node"),
    }
  }

  /// `A.B.C` 在 unos 中从外到内是 `A`、`B`、`C` 的声明，这里从左结合的最外层写起。
  fn module_name(&mut self, mut id: u32) {
    let mut names = vec![self.wire.scalar(id, "name")];
    while let Some(inner) = self.wire.child_of(id, "body", WireTag::ModuleDeclaration) {
      id = inner;
      names.push(self.wire.scalar(id, "name"));
    }
    // 栈是后进先出：最后压入的是最外层的开头。
    let first = names[0];
    for &right in names[1..].iter().rev() {
      self.steps.push(Step::Close('}'));
      self.steps.push(Step::Child(right));
      self.steps.push(Step::Key("right"));
    }
    self.steps.push(Step::Child(first));
    for &last in &names[1..] {
      self.steps.push(Step::QualifiedName(first, last));
    }
  }

  fn innermost_module(&self, mut id: u32) -> u32 {
    while let Some(inner) = self.wire.child_of(id, "body", WireTag::ModuleDeclaration) {
      id = inner;
    }
    id
  }

  /// 写出字段；子节点、签名节点与列表各项用 `child` 压入栈中。
  fn field(&mut self, id: u32, name: &str, child: impl Fn(u32) -> Step) {
    if NodeLayout::of(self.wire.tag(id)).signature(name).is_some() {
      match self.wire.last_child(id, name) {
        Some(node) => self.steps.push(child(node)),
        None => self.out.push_str("null"),
      }
      return;
    }
    let (at, kind) = self.wire.field(id, name);
    let word = self.wire.word(at);
    match kind {
      FieldKind::OptionalNode if word == NO_NODE => self.out.push_str("null"),
      FieldKind::Node | FieldKind::OptionalNode => self.steps.push(child(word)),
      FieldKind::List => self.list(at, |_, id| child(id)),
      FieldKind::Text | FieldKind::OptionalText => match self.wire.text(at) {
        Some(StringValue::Utf8(text)) => self.text(text),
        Some(value) => self.wtf8(value),
        None => self.out.push_str("null"),
      },
      FieldKind::F64 => {
        let high = u64::from(self.wire.word(at + 1));
        self.number(f64::from_bits(high << 32 | u64::from(word)));
      }
      FieldKind::Bool => self.bool(word == 1),
      FieldKind::Flags { bits, .. } => {
        let names: String = bits
          .iter()
          .filter(|(bit, _)| word & bit != 0)
          .map(|&(_, name)| name)
          .collect();
        self.text(&names);
      }
      FieldKind::Enum { codes, .. } => self.text(symbol(codes, word)),
    }
  }

  /// 把列表各项压入栈中，`step` 的首个参数是序号。
  fn list(&mut self, at: usize, step: impl Fn(usize, u32) -> Step) {
    self.out.push('[');
    self.steps.push(Step::Close(']'));
    for (index, id) in self.wire.list(at).enumerate().rev() {
      self.steps.push(step(index, id));
      self.steps.push(Step::Item);
    }
  }

  /// ES2026 §11.2.1：指令是只由一个字符串字面量组成的语句；带括号的不是。
  fn statements(&mut self, id: u32, name: &str) {
    let (at, _) = self.wire.field(id, name);
    let statements = self.wire.list(at);
    let directives = statements
      .take_while(|&id| self.directive_literal(id).is_some())
      .count();
    self.list(at, |index, id| {
      if index < directives {
        Step::Directive(id)
      } else {
        Step::Child(id)
      }
    });
  }

  fn directive_literal(&self, statement: u32) -> Option<u32> {
    if self.wire.tag(statement) != WireTag::ExpressionStatement as u32 {
      return None;
    }
    let expression = self.wire.scalar(statement, "expression");
    (self.wire.tag(expression) == WireTag::StringLiteral as u32).then_some(expression)
  }

  /// 指令语句。`directive` 是字面量不含引号的原文，不解码转义。
  fn directive(&mut self, statement: u32) -> Result<(), EstreeError> {
    let (Value::Node(node), Some(literal)) =
      (*self.shape(statement)?, self.directive_literal(statement))
    else {
      unreachable!("a directive is an expression statement")
    };
    self.head(
      node.ty,
      self.wire.start(statement),
      self.wire.end(statement),
    );
    let raw = self.slice(self.wire.start(literal) + 1, self.wire.end(literal) - 1);
    self.key("directive");
    self.text(raw);
    self.steps.push(Step::Close('}'));
    // TypeScript 的语句都有 `directive`，不是指令时为 `null`。
    for field in node.fields.iter().filter(|field| !field.ts).rev() {
      self.steps.push(Step::Value(&field.value, statement));
      self.steps.push(Step::Key(field.name));
    }
    Ok(())
  }

  fn node(&mut self, node: Node, id: u32) {
    let start = self.position(node.start, id);
    let end = self.position(node.end, id);
    self.head(node.ty, start, end);
    self.fields(node.fields, id);
  }

  /// 写出 `{` 与 `type`、`start`、`end`，参数是字节偏移。
  fn head(&mut self, ty: &str, start: u32, end: u32) {
    let (start, end) = (self.offsets.at(start), self.offsets.at(end));
    let _ = write!(
      self.out,
      "{{\"type\":\"{ty}\",\"start\":{start},\"end\":{end}"
    );
  }

  fn fields(&mut self, fields: &'static [Field], id: u32) {
    self.steps.push(Step::Close('}'));
    let ts = self.ts;
    for field in fields.iter().filter(|field| ts || !field.ts).rev() {
      self.steps.push(Step::Value(&field.value, id));
      self.steps.push(Step::Key(field.name));
    }
  }

  fn test(&self, cond: Cond, id: u32) -> bool {
    let wire = &self.wire;
    match cond {
      Cond::Ts => self.ts,
      Cond::Has(name) => wire.last_child(id, name).is_some(),
      Cond::True(name) => wire.scalar(id, name) != 0,
      Cond::Is(name, symbols) => symbols.contains(&self.symbol(id, name)),
      Cond::Flag(name, bit) => {
        let (at, FieldKind::Flags { bits, .. }) = wire.field(id, name) else {
          unreachable!("{name} is not a flags field")
        };
        let word = wire.word(at);
        bits
          .iter()
          .any(|&(mask, name)| name == bit && word & mask != 0)
      }
      Cond::Text(name, text) => {
        let value = wire.text(wire.field(id, name).0);
        value.and_then(StringValue::as_str) == Some(text)
      }
      Cond::Kind(name, tag) => wire.child_of(id, name, tag).is_some(),
      Cond::Of(name, tag, cond) => wire
        .child_of(id, name, tag)
        .is_some_and(|child| self.test(*cond, child)),
      Cond::Same(left, right) => wire.scalar(id, left) == wire.scalar(id, right),
      Cond::At(pos, text) => self.source[self.position(*pos, id) as usize..].starts_with(text),
      Cond::All(conds) => conds.iter().all(|&cond| self.test(cond, id)),
      Cond::Any(conds) => conds.iter().any(|&cond| self.test(cond, id)),
    }
  }

  /// 枚举字段的 `symbol()`。
  fn symbol(&self, id: u32, name: &str) -> &'static str {
    let (at, FieldKind::Enum { codes, .. }) = self.wire.field(id, name) else {
      unreachable!("{name} is not an enum field")
    };
    symbol(codes, self.wire.word(at))
  }

  /// 字节偏移。
  fn position(&self, pos: Pos, id: u32) -> u32 {
    let wire = &self.wire;
    match pos {
      Pos::Start => wire.start(id),
      Pos::End => wire.end(id),
      Pos::StartOf(name) => wire.start(wire.scalar(id, name)),
      Pos::EndOf(name) => wire
        .last_child(id, name)
        .map_or(wire.start(id), |child| wire.end(child)),
      Pos::Plus(pos, delta) => self.position(*pos, id).saturating_add_signed(delta),
      Pos::Of(name, tag, pos) => self.position(*pos, wire.expect_child(id, name, tag)),
      Pos::If(cond, yes, no) => self.position(if self.test(cond, id) { *yes } else { *no }, id),
      Pos::Skip(pos) => self.tokens.next(self.position(*pos, id)).start,
      Pos::SkipWord(pos, word) => {
        let at = self.position(*pos, id);
        if self.source[at as usize..].starts_with(word) {
          self.tokens.next(at + source_offset(word.len())).start
        } else {
          at
        }
      }
      Pos::Find(anchors, target) => {
        let anchor = anchors.iter().find_map(|name| wire.last_child(id, name));
        let mut at = anchor.map_or(wire.start(id), |child| wire.end(child));
        let end = wire.end(id);
        loop {
          let token = self.tokens.next(at);
          if token.start >= end || self.source[token.start as usize..].starts_with(target) {
            return token.start.min(end);
          }
          at = token.end;
        }
      }
    }
  }

  fn hashbang(&mut self) {
    let Some(rest) = self.source.strip_prefix("#!") else {
      self.out.push_str("null");
      return;
    };
    let value = rest
      .split(['\n', '\r', '\u{2028}', '\u{2029}'])
      .next()
      .unwrap_or_default();
    self.head("Hashbang", 0, source_offset("#!".len() + value.len()));
    self.key("value");
    self.text(value);
    self.out.push('}');
  }

  fn slice(&self, start: u32, end: u32) -> &'a str {
    &self.source[start as usize..end as usize]
  }

  /// 不是对象或列表的第一项时写逗号，`open` 是对应的左括号。
  fn separate(&mut self, open: char) {
    if !self.out.ends_with(open) {
      self.out.push(',');
    }
  }

  fn key(&mut self, name: &str) {
    self.separate('{');
    let _ = write!(self.out, "\"{name}\":");
  }

  fn bool(&mut self, value: bool) {
    self.out.push_str(if value { "true" } else { "false" });
  }

  /// JSON 没有 Infinity：写成超出双精度范围的数，`JSON.parse` 得到的正是 Infinity。
  fn number(&mut self, value: f64) {
    let _ = if value.is_infinite() {
      write!(self.out, "1e400")
    } else if value < 1e16 && value.fract() == 0.0 {
      write!(self.out, "{value}")
    } else {
      // `Debug` 对很大与很小的数用指数写法。
      write!(self.out, "{value:?}")
    };
  }

  fn text(&mut self, text: &str) {
    write_text(&mut self.out, text);
  }

  /// 含孤立代理项的值：代理项写成 `\ud800` 形式的转义。
  fn wtf8(&mut self, value: StringValue<'_>) {
    self.out.push('"');
    for code in value.code_points() {
      match char::from_u32(code) {
        Some(ch) if ch >= ' ' && ch != '"' && ch != '\\' => self.out.push(ch),
        _ => write_escaped(&mut self.out, code),
      }
    }
    self.out.push('"');
  }
}

/// JSON 字符串，含两侧引号。
fn write_text(out: &mut String, text: &str) {
  out.push('"');
  let mut rest = text;
  while let Some(at) = rest
    .bytes()
    .position(|byte| matches!(byte, b'"' | b'\\' | 0..0x20))
  {
    out.push_str(&rest[..at]);
    write_escaped(out, u32::from(rest.as_bytes()[at]));
    rest = &rest[at + 1..];
  }
  out.push_str(rest);
  out.push('"');
}

fn write_escaped(out: &mut String, code: u32) {
  let _ = write!(out, "\\u{code:04x}");
}

/// 按种类查找形状。
fn find(shapes: &'static [(WireTag, Value)], tag: u32) -> Option<&'static Value> {
  let found = shapes.iter().find(|&&(listed, _)| listed as u32 == tag);
  found.map(|(_, shape)| shape)
}

fn symbol(codes: &'static [(u32, &'static str)], word: u32) -> &'static str {
  codes
    .iter()
    .find(|&&(code, _)| code == word)
    .map_or("", |&(_, symbol)| symbol)
}

/// BigInt 字面量（不含 `n` 与 `_`，可带进制前缀）的十进制写法。
///
/// 非十进制写法的开销与位数的平方成正比；位数很多的这类字面量在实际代码中几乎不出现。
fn decimal_digits(text: &str) -> String {
  let radix = match text.get(..2) {
    Some("0x" | "0X") => 16,
    Some("0o" | "0O") => 8,
    Some("0b" | "0B") => 2,
    _ => return text.to_owned(),
  };
  // 低位在前，每项存 9 位十进制数字。
  const LIMB: u64 = 1_000_000_000;
  let mut limbs = vec![0_u64];
  for digit in text[2..].chars().filter_map(|ch| ch.to_digit(radix)) {
    let mut carry = u64::from(digit);
    for limb in &mut limbs {
      let value = *limb * u64::from(radix) + carry;
      *limb = value % LIMB;
      carry = value / LIMB;
    }
    if carry != 0 {
      limbs.push(carry);
    }
  }
  let mut out = String::new();
  let mut limbs = limbs.iter().rev();
  if let Some(high) = limbs.next() {
    let _ = write!(out, "{high}");
  }
  for limb in limbs {
    let _ = write!(out, "{limb:09}");
  }
  out
}
