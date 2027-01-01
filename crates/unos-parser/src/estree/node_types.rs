//! 由映射表生成 npm 包的节点表：`js/nodes.mjs` 供 `walk` 查找子节点、供 `b` 新建节点，`js/nodes.d.ts` 是
//! TypeScript 类型。
//!
//! 同一种 ESTree 节点可以有多个形状，例如 `Literal`；这里合并成一个接口，字段的类型取各形状的并集，不是
//! 每个形状都有的字段是可选的。子节点的种类不在映射表中，类型统一是 `Node`。

use super::shape::{Cond, Field, Place, Value};
use super::table::{BINDINGS, KEYWORD_TYPES, SHAPES, TYPESCRIPT};
use crate::wire::WireTag;
use crate::wire::schema::{FieldKind, NodeLayout};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

/// 子节点字段的源码顺序，只列出与映射表的字段次序不同的。遍历的次序由 `estree_snapshots --js` 核对。
const SOURCE_ORDER: &[(&str, &[&str])] = &[
  ("ArrayPattern", &["decorators", "elements"]),
  (
    "ArrowFunctionExpression",
    &["typeParameters", "params", "returnType", "body"],
  ),
  (
    "AssignmentPattern",
    &["decorators", "left", "typeAnnotation"],
  ),
  ("CallExpression", &["callee", "typeArguments", "arguments"]),
  ("ClassDeclaration", CLASS),
  ("ClassExpression", CLASS),
  ("FunctionDeclaration", FUNCTION),
  ("FunctionExpression", FUNCTION),
  (
    "JSXOpeningElement",
    &["name", "typeArguments", "attributes"],
  ),
  ("NewExpression", &["callee", "typeArguments", "arguments"]),
  ("ObjectPattern", &["decorators", "properties"]),
  ("PropertyDefinition", CLASS_FIELD),
  ("AccessorProperty", CLASS_FIELD),
  ("RestElement", &["decorators", "argument"]),
  ("TSAbstractAccessorProperty", CLASS_FIELD),
  ("TSAbstractPropertyDefinition", CLASS_FIELD),
  ("TSDeclareFunction", FUNCTION),
  ("TSEmptyBodyFunctionExpression", FUNCTION),
  ("TSMethodSignature", &["key"]),
  ("TSModuleDeclaration", &["id", "attributes"]),
  ("TSTypeAssertion", &["typeAnnotation"]),
  (
    "TaggedTemplateExpression",
    &["tag", "typeArguments", "quasi"],
  ),
];
const FUNCTION: &[&str] = &["id", "typeParameters", "params", "returnType"];
const CLASS: &[&str] = &[
  "decorators",
  "id",
  "typeParameters",
  "superClass",
  "superTypeArguments",
  "implements",
];
const CLASS_FIELD: &[&str] = &["decorators", "key", "typeAnnotation"];

/// 文本与替换部分交替出现，不能按字段逐个访问，由 `js/walk.mjs` 处理。
const TEMPLATES: [&str; 2] = ["TemplateLiteral", "TSTemplateLiteralType"];

/// 取值范围比 unos 的字段小的字段。
const NARROWED: &[(&str, &str, &str)] = &[
  // `f<T>` 至少有一个类型实参。
  ("TSInstantiationExpression", "typeArguments", "Node"),
  // 映射类型总有 `in` 之后的部分，普通的类型参数可以没有约束。
  ("TSMappedType", "constraint", "Node"),
  // `constructor` 只是 class 成员的种类。
  ("TSMethodSignature", "kind", r#""get" | "method" | "set""#),
];

/// 由其他字段决定的字段：节点、字段与算出它的 JavaScript，`f` 是给出的各字段。
const DERIVED: &[(&str, &str, &str)] = &[
  (
    "ArrowFunctionExpression",
    "expression",
    r#"f.body.type !== "BlockStatement""#,
  ),
  ("TSModuleDeclaration", "global", r#"f.kind === "global""#),
];

/// 可以省略，但由 `js/build.mjs` 写出的字段。
const COMPLETED: (&str, &str) = ("Literal", "raw");

/// 可以是参数或变量绑定的节点，类型注解、`?` 与装饰器由 [`Value::Merge`] 写入。
const BINDING_TARGETS: [&str; 5] = [
  "ArrayPattern",
  "AssignmentPattern",
  "Identifier",
  "ObjectPattern",
  "RestElement",
];

/// `walk` 中代表多种节点的名称，同 Yuku；`JSX` 是全部 JSX 节点，由名称得出。
///
/// `TSType` 另含 `TSOptionalType` 与 `TSRestType`：typescript-eslint 的 `TypeNode` 有这两种。
const ALIASES: &[(&str, &[&str])] = &[
  (
    "Expression",
    &[
      "ArrayExpression",
      "ArrowFunctionExpression",
      "AssignmentExpression",
      "AwaitExpression",
      "BinaryExpression",
      "CallExpression",
      "ChainExpression",
      "ClassExpression",
      "ConditionalExpression",
      "FunctionExpression",
      "Identifier",
      "ImportExpression",
      "JSXElement",
      "JSXFragment",
      "Literal",
      "LogicalExpression",
      "MemberExpression",
      "MetaProperty",
      "NewExpression",
      "ObjectExpression",
      "ParenthesizedExpression",
      "SequenceExpression",
      "Super",
      "TSAsExpression",
      "TSInstantiationExpression",
      "TSNonNullExpression",
      "TSSatisfiesExpression",
      "TSTypeAssertion",
      "TaggedTemplateExpression",
      "TemplateLiteral",
      "ThisExpression",
      "UnaryExpression",
      "UpdateExpression",
      "YieldExpression",
    ],
  ),
  (
    "Statement",
    &[
      "BlockStatement",
      "BreakStatement",
      "ClassDeclaration",
      "ContinueStatement",
      "DebuggerStatement",
      "DoWhileStatement",
      "EmptyStatement",
      "ExpressionStatement",
      "ForInStatement",
      "ForOfStatement",
      "ForStatement",
      "FunctionDeclaration",
      "IfStatement",
      "LabeledStatement",
      "ReturnStatement",
      "SwitchStatement",
      "TSDeclareFunction",
      "TSEnumDeclaration",
      "TSImportEqualsDeclaration",
      "TSInterfaceDeclaration",
      "TSModuleDeclaration",
      "TSTypeAliasDeclaration",
      "ThrowStatement",
      "TryStatement",
      "VariableDeclaration",
      "WhileStatement",
      "WithStatement",
    ],
  ),
  (
    "Declaration",
    &[
      "ClassDeclaration",
      "FunctionDeclaration",
      "TSDeclareFunction",
      "TSEnumDeclaration",
      "TSImportEqualsDeclaration",
      "TSInterfaceDeclaration",
      "TSModuleDeclaration",
      "TSTypeAliasDeclaration",
      "VariableDeclaration",
    ],
  ),
  (
    "ModuleDeclaration",
    &[
      "ExportAllDeclaration",
      "ExportDefaultDeclaration",
      "ExportNamedDeclaration",
      "ImportDeclaration",
      "TSExportAssignment",
      "TSNamespaceExportDeclaration",
    ],
  ),
  (
    "Function",
    &[
      "ArrowFunctionExpression",
      "FunctionDeclaration",
      "FunctionExpression",
      "TSDeclareFunction",
      "TSEmptyBodyFunctionExpression",
    ],
  ),
  ("Class", &["ClassDeclaration", "ClassExpression"]),
  (
    "Method",
    &["MethodDefinition", "TSAbstractMethodDefinition"],
  ),
  (
    "Loop",
    &[
      "DoWhileStatement",
      "ForInStatement",
      "ForOfStatement",
      "ForStatement",
      "WhileStatement",
    ],
  ),
  (
    "Pattern",
    &[
      "ArrayPattern",
      "AssignmentPattern",
      "ObjectPattern",
      "RestElement",
    ],
  ),
  (
    "TSType",
    &[
      "TSAnyKeyword",
      "TSArrayType",
      "TSBigIntKeyword",
      "TSBooleanKeyword",
      "TSConditionalType",
      "TSConstructorType",
      "TSFunctionType",
      "TSImportType",
      "TSIndexedAccessType",
      "TSInferType",
      "TSIntersectionType",
      "TSIntrinsicKeyword",
      "TSLiteralType",
      "TSMappedType",
      "TSNamedTupleMember",
      "TSNeverKeyword",
      "TSNullKeyword",
      "TSNumberKeyword",
      "TSObjectKeyword",
      "TSOptionalType",
      "TSParenthesizedType",
      "TSRestType",
      "TSStringKeyword",
      "TSSymbolKeyword",
      "TSTemplateLiteralType",
      "TSThisType",
      "TSTupleType",
      "TSTypeLiteral",
      "TSTypeOperator",
      "TSTypePredicate",
      "TSTypeQuery",
      "TSTypeReference",
      "TSUndefinedKeyword",
      "TSUnionType",
      "TSUnknownKeyword",
      "TSVoidKeyword",
    ],
  ),
];

/// 字段可能的取值。
#[derive(Clone, Debug, Default)]
struct Type {
  /// 子节点。
  node: bool,
  /// 子节点的列表。
  list: bool,
  /// 其余取值的 TypeScript 写法，例如 `null`、`string`、`"init"`。
  other: BTreeSet<String>,
}

impl Type {
  const NULL: &str = "null";

  fn node() -> Self {
    Self {
      node: true,
      ..Self::default()
    }
  }

  fn list() -> Self {
    Self {
      list: true,
      ..Self::default()
    }
  }

  fn other(text: impl Into<String>) -> Self {
    Self {
      other: BTreeSet::from([text.into()]),
      ..Self::default()
    }
  }

  fn boolean() -> Self {
    Self::other("true").or(Self::other("false"))
  }

  fn or(mut self, other: Self) -> Self {
    self.node |= other.node;
    self.list |= other.list;
    self.other.extend(other.other);
    if self.other.contains("string") {
      // 字符串字面量已经包含在内。
      self.other.retain(|text| !text.starts_with('"'));
    }
    self
  }

  fn has_children(&self) -> bool {
    self.node || self.list
  }

  /// 新建节点时没写这个字段就用的值，是 JavaScript 源码；不能省略时为 `None`。
  fn empty(&self) -> Option<&'static str> {
    let is_only_true = !self.has_children() && self.other.iter().eq(["true"]);
    if self.list {
      Some("[]")
    } else if self.other.contains(Self::NULL) {
      Some(Self::NULL)
    } else if self.other.contains("false") {
      Some("false")
    } else {
      is_only_true.then_some("true")
    }
  }

  /// 各个取值，`null` 在最后。
  fn members(&self, holes: bool) -> Vec<String> {
    let mut members = Vec::new();
    if self.list {
      // 缺省时是空列表的子节点（DecoratorList、WithClause）自己就输出为列表。
      members.push(if holes { "(Node | null)[]" } else { "Node[]" }.to_owned());
    } else if self.node {
      members.push("Node".to_owned());
    }
    let is_boolean = ["true", "false"]
      .iter()
      .all(|&name| self.other.contains(name));
    if is_boolean {
      members.push("boolean".to_owned());
    }
    members.extend(
      self
        .other
        .iter()
        .filter(|&text| text != Self::NULL && !(is_boolean && (text == "true" || text == "false")))
        .cloned(),
    );
    if self.other.contains(Self::NULL) {
      members.push(Self::NULL.to_owned());
    }
    members
  }
}

#[derive(Debug)]
struct Member {
  name: &'static str,
  ty: Type,
  /// 有这个字段的形状数。
  shapes: usize,
  /// 各形状共同的 [`Type::empty`]，不一致时为 `None`。
  default: Option<&'static str>,
}

#[derive(Debug, Default)]
struct Interface {
  shapes: usize,
  members: Vec<Member>,
}

impl Interface {
  fn add(&mut self, name: &'static str, ty: Type, always: bool) {
    let index = match self.members.iter().position(|member| member.name == name) {
      Some(index) => index,
      None => {
        self.members.push(Member {
          name,
          default: ty.empty(),
          ty: Type::default(),
          shapes: 0,
        });
        self.members.len() - 1
      }
    };
    let member = &mut self.members[index];
    if member.default != ty.empty() {
      member.default = None;
    }
    member.ty = std::mem::take(&mut member.ty).or(ty);
    member.shapes += usize::from(always);
  }

  /// 总会输出的字段与默认值。
  fn fields(&self, ty: &str) -> impl Iterator<Item = (&'static str, Option<&'static str>)> {
    let always = self
      .members
      .iter()
      .filter(|member| member.shapes == self.shapes);
    always.map(move |member| {
      // 缩小范围的字段都不能省略。
      let default = member
        .default
        .filter(|_| narrowed(ty, member.name).is_none());
      (member.name, default)
    })
  }

  /// 字段是否可以是 null。
  fn is_nullable(&self, ty: &str, name: &str) -> bool {
    let mut members = self.members.iter();
    narrowed(ty, name).is_none()
      && members.any(|member| member.name == name && member.ty.other.contains(Type::NULL))
  }

  /// 存放子节点的字段，按源码顺序。
  fn children(&self, ty: &str) -> Vec<&Member> {
    let mut children: Vec<&Member> = self
      .members
      .iter()
      .filter(|member| member.ty.has_children())
      .collect();
    if let Some(&(_, order)) = SOURCE_ORDER.iter().find(|&&(name, _)| name == ty) {
      for name in order {
        assert!(
          children.iter().any(|member| member.name == *name),
          "{ty} has no child field {name}"
        );
      }
      // 没有列出的排在后面，次序不变。
      children.sort_by_key(|member| {
        let listed = order.iter().position(|&name| name == member.name);
        listed.unwrap_or(order.len())
      });
    }
    children
  }
}

/// 当前分支中已经确定的事实，由外层的条件得出。
#[derive(Clone, Default)]
struct Known<'a> {
  /// 枚举字段可能的取值。
  symbols: Vec<(&'a str, BTreeSet<&'static str>)>,
  /// 存在的可选子节点。
  present: Vec<&'a str>,
}

/// 收集映射表中出现的全部 ESTree 节点。
#[derive(Default)]
struct Interfaces(BTreeMap<&'static str, Interface>);

impl Interfaces {
  fn collect() -> Self {
    let mut all = Self::default();
    for (tag, value) in SHAPES.iter().chain(TYPESCRIPT).chain(BINDINGS) {
      all.value(*tag, value, &Known::default());
    }
    for (place, _) in Place::ALL {
      for (tag, value) in place.shapes() {
        all.value(*tag, value, &Known::default());
      }
      if let Some(value) = place.other() {
        // 对任何种类都适用，不会用到布局。
        all.value(WireTag::Program, value, &Known::default());
      }
    }
    for &(_, ty) in KEYWORD_TYPES {
      all.0.entry(ty).or_default().shapes += 1;
    }
    // 由 `js/estree.mjs` 的手写部分创建，不在映射表中。
    let hashbang = all.0.entry("Hashbang").or_default();
    hashbang.shapes += 1;
    hashbang.add("value", Type::other("string"), true);
    // 指令的 `directive` 由所在的语句列表写出。
    let statement = all.0.get_mut("ExpressionStatement").unwrap();
    statement.add("directive", Type::other("string"), false);
    all
  }

  fn value(&mut self, tag: WireTag, value: &Value, known: &Known<'_>) -> Type {
    let layout = NodeLayout::of(tag as u32);
    match *value {
      Value::Field(name)
      | Value::Copy(name)
      | Value::Target(name)
      | Value::Binding(name)
      | Value::As(_, name) => field(layout, name, known),
      Value::Unused => Type::default(),
      // 没有体的模块声明不经过 `ModuleBody`。
      Value::Itself | Value::ModuleName | Value::ModuleBody => Type::node(),
      Value::Hashbang => Type::node().or(Type::other(Type::NULL)),
      Value::Null => Type::other(Type::NULL),
      Value::Empty | Value::Statements(_) => Type::list(),
      Value::Single(value) => {
        assert!(self.value(tag, value, known).node, "lists hold child nodes");
        Type::list()
      }
      Value::Str(text) => Type::other(format!("{text:?}")),
      Value::Bool(value) => Type::other(value.to_string()),
      Value::Test(_) => Type::boolean(),
      Value::If(cond, yes, no) => {
        let (when_yes, when_no) = branches(layout, &cond, known);
        let yes = self.value(tag, yes, &when_yes);
        yes.or(self.value(tag, no, &when_no))
      }
      Value::In(_, tag, value) => self.value(tag, value, &Known::default()),
      Value::Node(node) => {
        let members = self.members(tag, node.fields, known);
        let interface = self.0.entry(node.ty).or_default();
        interface.shapes += 1;
        for (field, ty) in members {
          // `TS` 开头的节点只在 TypeScript 中出现，它们的字段总会输出。
          let always = !field.ts || node.ty.starts_with("TS");
          interface.add(field.name, ty, always);
        }
        Type::node()
      }
      Value::Merge(_, patch) => {
        for (field, ty) in self.members(tag, patch.fields, known) {
          for target in BINDING_TARGETS {
            let interface = self.0.entry(target).or_default();
            interface.add(field.name, ty.clone(), false);
          }
        }
        Type::node()
      }
      Value::Object(fields) => {
        let fields: Vec<String> = self
          .members(tag, fields, known)
          .iter()
          .map(|(field, ty)| format!("{}: {}", field.name, ty.members(false).join(" | ")))
          .collect();
        Type::other(format!("{{ {} }}", fields.join("; ")))
      }
      Value::Keyword(_) => Type::node(),
      Value::Raw | Value::Digits(_) => Type::other("string"),
      Value::SourceType => Type::other(r#""script""#).or(Type::other(r#""module""#)),
      Value::RegExp(..) => Type::other("RegExp").or(Type::other(Type::NULL)),
      Value::BigInt(_) => Type::other("bigint"),
    }
  }

  fn members(
    &mut self,
    tag: WireTag,
    fields: &'static [Field],
    known: &Known<'_>,
  ) -> Vec<(&'static Field, Type)> {
    let typed = fields
      .iter()
      .map(|field| (field, self.value(tag, &field.value, known)));
    typed.collect()
  }

  /// 别名与它代表的节点。
  fn aliases(&self) -> Vec<(&'static str, Vec<&'static str>)> {
    let jsx = self.0.keys().filter(|ty| ty.starts_with("JSX"));
    let mut aliases: Vec<_> = ALIASES
      .iter()
      .map(|&(alias, types)| (alias, types.to_vec()))
      .collect();
    aliases.push(("JSX", jsx.copied().collect()));
    for (alias, types) in &aliases {
      assert!(!self.0.contains_key(alias), "{alias} is also a node type");
      assert!(types.is_sorted(), "{alias} is not sorted");
      for ty in types {
        assert!(self.0.contains_key(ty), "{alias} lists unknown type {ty}");
      }
    }
    aliases
  }
}

fn field(layout: &NodeLayout, name: &str, known: &Known<'_>) -> Type {
  // 签名节点的写法同可选子节点。
  let kind = match layout.signature(name) {
    Some(_) => FieldKind::OptionalNode,
    None => layout.field(name).1,
  };
  match kind {
    FieldKind::Node => Type::node(),
    FieldKind::OptionalNode if known.present.contains(&name) => Type::node(),
    FieldKind::OptionalNode => Type::node().or(Type::other(Type::NULL)),
    FieldKind::List => Type::list(),
    FieldKind::Text | FieldKind::Flags { .. } => Type::other("string"),
    FieldKind::OptionalText => Type::other("string").or(Type::other(Type::NULL)),
    FieldKind::F64 => Type::other("number"),
    FieldKind::Bool => Type::boolean(),
    FieldKind::Enum { .. } => Type {
      other: symbols(layout, name, known)
        .iter()
        .map(|symbol| format!("{symbol:?}"))
        .collect(),
      ..Type::default()
    },
  }
}

/// 枚举字段可能的取值。
fn symbols(layout: &NodeLayout, name: &str, known: &Known<'_>) -> BTreeSet<&'static str> {
  if let Some((_, symbols)) = known.symbols.iter().rev().find(|(field, _)| *field == name) {
    return symbols.clone();
  }
  let FieldKind::Enum { codes, .. } = layout.field(name).1 else {
    panic!("{name} is not an enum field")
  };
  codes.iter().map(|&(_, symbol)| symbol).collect()
}

/// 条件成立与不成立时确定的事实。
fn branches<'a>(layout: &NodeLayout, cond: &Cond, known: &Known<'a>) -> (Known<'a>, Known<'a>) {
  let (mut yes, mut no) = (known.clone(), known.clone());
  match *cond {
    Cond::Is(name, listed) => {
      let all = symbols(layout, name, known);
      let (inside, outside) = all
        .into_iter()
        .partition(|symbol| listed.iter().any(|other| other == symbol));
      yes.symbols.push((name, inside));
      no.symbols.push((name, outside));
    }
    Cond::Has(name) | Cond::Kind(name, _) => yes.present.push(name),
    _ => {}
  }
  (yes, no)
}

/// 数组中可以有空位的字段。
fn has_holes(ty: &str, field: &str) -> bool {
  matches!(ty, "ArrayExpression" | "ArrayPattern") && field == "elements"
}

fn quoted(names: impl IntoIterator<Item = impl AsRef<str>>) -> String {
  let names: Vec<String> = names
    .into_iter()
    .map(|name| format!("{:?}", name.as_ref()))
    .collect();
  names.join(", ")
}

/// `js/nodes.mjs` 生成段的内容，不含首尾标记行。
pub(crate) fn javascript() -> String {
  let all = Interfaces::collect();
  for (ty, _) in SOURCE_ORDER {
    assert!(all.0.contains_key(ty), "unknown type {ty}");
  }

  let mut out = String::from("export const CHILD_KEYS = {\n    __proto__: null,\n");
  for (ty, interface) in &all.0 {
    let names = interface.children(ty).into_iter().map(|child| child.name);
    let _ = writeln!(out, "    {ty}: [{}],", quoted(names));
  }
  out.push_str("};\n");

  out.push_str("export const CHILD_VISITORS = {\n    __proto__: null,\n");
  for (ty, interface) in &all.0 {
    let children = interface.children(ty);
    if children.is_empty() || TEMPLATES.contains(ty) {
      continue;
    }
    let calls: Vec<String> = children
      .iter()
      .map(|child| format!("visit(ctx, node.{0}, {0:?})", child.name))
      .collect();
    let _ = writeln!(
      out,
      "    {ty}: (node, visit, ctx) =>\n        {},",
      calls.join(" &&\n        ")
    );
  }
  out.push_str("};\n");

  out.push_str("export const OPTIONAL_KEYS = {\n    __proto__: null,\n");
  for (ty, interface) in &all.0 {
    let optional = interface.children(ty).into_iter().filter(|child| {
      let is_narrowed = narrowed(ty, child.name).is_some();
      !child.ty.list && child.ty.other.contains(Type::NULL) && !is_narrowed
    });
    let names = quoted(optional.map(|child| child.name));
    if !names.is_empty() {
      let _ = writeln!(out, "    {ty}: [{names}],");
    }
  }
  out.push_str("};\n");

  // `f` 是给出的各字段，`missing` 抛出缺少字段的错误。只有 `Literal.value` 可以是 null 又不能省略。
  out.push_str("export const BUILDERS = {\n    __proto__: null,\n");
  for (ty, interface) in &all.0 {
    let _ = writeln!(
      out,
      "    {ty}: (f, missing) => ({{\n        type: {ty:?},\n        start: f.start ?? 0,\n        end: f.end ?? 0,"
    );
    for (name, default) in interface.fields(ty) {
      let derived = DERIVED
        .iter()
        .find(|&&(of, field, _)| (of, field) == (*ty, name));
      let missing = format!("missing({ty:?}, {name:?})");
      let value = match (derived, default) {
        (Some((_, _, derived)), _) => format!("f.{name} ?? {derived}"),
        (None, Some(default)) => format!("f.{name} ?? {default}"),
        (None, None) if interface.is_nullable(ty, name) => {
          format!("f.{name} === undefined ? {missing} : f.{name}")
        }
        (None, None) => format!("f.{name} ?? {missing}"),
      };
      let _ = writeln!(out, "        {name}: {value},");
    }
    out.push_str("    }),\n");
  }
  out.push_str("};\n");

  out.push_str("export const ALIASES = {\n");
  for (alias, types) in all.aliases() {
    let _ = writeln!(out, "    {alias}: [");
    for ty in types {
      let _ = writeln!(out, "        {ty:?},");
    }
    out.push_str("    ],\n");
  }
  out.push_str("};\n");
  out
}

fn narrowed(ty: &str, field: &str) -> Option<&'static str> {
  let found = NARROWED
    .iter()
    .find(|&&(of, name, _)| (of, name) == (ty, field));
  found.map(|&(_, _, text)| text)
}

/// `js/nodes.d.ts` 生成段的内容，不含首尾标记行。
pub(crate) fn typescript() -> String {
  let all = Interfaces::collect();
  let mut out = String::new();
  for (ty, interface) in &all.0 {
    let _ = writeln!(
      out,
      "export interface {ty} extends BaseNode {{\n    type: {ty:?};"
    );
    for member in &interface.members {
      let optional = if member.shapes < interface.shapes {
        "?"
      } else {
        ""
      };
      let name = format!("{}{optional}", member.name);
      let members = match narrowed(ty, member.name) {
        Some(text) => vec![text.to_owned()],
        None => member.ty.members(has_holes(ty, member.name)),
      };
      write_union(&mut out, &format!("    {name}:"), &members);
    }
    out.push_str("}\n\n");
  }
  out.push_str("/** Each node type by its `type`. */\nexport interface NodeMap {\n");
  for ty in all.0.keys() {
    let _ = writeln!(out, "    {ty}: {ty};");
  }
  out.push_str(
    "}\n\n/** The fields of each node type that `b` fills in when they are left out. */\nexport interface DefaultMap {\n",
  );
  for (ty, interface) in &all.0 {
    let names = interface
      .fields(ty)
      .filter(|&(name, default)| default.is_some() || (*ty, name) == COMPLETED);
    let mut names: Vec<String> = names.map(|(name, _)| format!("{name:?}")).collect();
    if names.is_empty() {
      names.push("never".to_owned());
    }
    write_union(&mut out, &format!("    {ty}:"), &names);
  }
  out.push_str(
    "}\n\n/** The nodes each alias of `walk` stands for. */\nexport interface AliasMap {\n",
  );
  for (alias, types) in all.aliases() {
    let types: Vec<String> = types.into_iter().map(str::to_owned).collect();
    write_union(&mut out, &format!("    {alias}:"), &types);
  }
  out.push_str("}\n");
  out
}

/// 写一个联合类型的字段，一行放不下时每个取值一行。
fn write_union(out: &mut String, start: &str, members: &[String]) {
  let line = format!("{start} {};", members.join(" | "));
  if line.len() <= 100 {
    let _ = writeln!(out, "{line}");
  } else {
    let _ = writeln!(out, "{start}\n        | {};", members.join("\n        | "));
  }
}
