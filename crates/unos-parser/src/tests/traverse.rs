use super::js_wire::{
  EVERY_TAG_DECLARATION, EVERY_TAG_JAVASCRIPT, EVERY_TAG_TSX, EVERY_TAG_TYPESCRIPT,
};
use crate::ast::{Ast, NodeData, NodeId};
use crate::traverse::{Action, Context, Visitor, traverse};
use crate::{Language, ParseOptions, SourceType, parse_with_options};
use bumpalo::Bump;
use std::collections::HashSet;

// 遍历不属于 ECMAScript 规范，行为同 Yuku 的 `traverser.basic`（src/parser/traverser/walk.zig）。
// 不同之处：Yuku 的简写属性与说明符是两个节点，这里两个字段共用一个节点，只访问一次。

fn options(language: Language) -> ParseOptions {
  ParseOptions::default().with_language(language)
}

/// 节点种类；名称、字面量等叶子后接源码原文。
fn describe(ast: &Ast<'_, '_>, id: NodeId) -> String {
  let data = ast.data(id);
  let debug = format!("{data:?}");
  let kind = debug.split(' ').next().unwrap_or_default();
  match data {
    NodeData::Identifier { .. }
    | NodeData::PrivateIdentifier { .. }
    | NodeData::NumberLiteral { .. }
    | NodeData::StringLiteral { .. }
    | NodeData::TemplateElement { .. }
    | NodeData::KeywordType { .. } => format!("{kind} {}", ast.source_text(ast.span(id))),
    _ => kind.to_owned(),
  }
}

/// 每进入一个节点记一行，按深度缩进。
struct Outline(String);

impl Visitor for Outline {
  fn enter(&mut self, id: NodeId, _: NodeData, ctx: &Context<'_, '_, '_>) -> Action {
    self.0.push_str(&"  ".repeat(ctx.depth() - 1));
    self.0.push_str(&describe(ctx.ast(), id));
    self.0.push('\n');
    Action::Proceed
  }
}

/// `source` 的访问顺序必须是 `expected`（不含最外层的 `Program`）。
#[track_caller]
fn assert_order(source: &str, options: ParseOptions, expected: &[&str]) {
  let arena = Bump::new();
  let ast = parse_with_options(source, &arena, options)
    .unwrap_or_else(|error| panic!("{source:?}: {error}"));
  let mut outline = Outline(String::new());
  traverse(&ast, ast.root(), &mut outline);
  let lines: Vec<&str> = outline
    .0
    .lines()
    .skip(1)
    .map(|line| &line["  ".len()..])
    .collect();
  assert_eq!(lines, expected, "{source:?}");
}

/// 类型参数与返回类型存放在 extras 中，不是节点的字段。
#[test]
fn function_signatures_are_visited_in_source_order() {
  assert_order(
    "function f<T>(a: A, b): R { c; }",
    options(Language::TypeScript),
    &[
      "FunctionDeclaration",
      "  Identifier f",
      "  TypeParameterList",
      "    TypeParameter",
      "      Identifier T",
      "  AnnotatedBinding",
      "    Identifier a",
      "    TypeReference",
      "      Identifier A",
      "  Identifier b",
      "  TypeReference",
      "    Identifier R",
      "  ExpressionStatement",
      "    Identifier c",
    ],
  );
  assert_order(
    "(function g<T>(a): R {}); (<U>(b): S => c);",
    options(Language::TypeScript),
    &[
      "ExpressionStatement",
      "  ParenthesizedExpression",
      "    FunctionExpression",
      "      Identifier g",
      "      TypeParameterList",
      "        TypeParameter",
      "          Identifier T",
      "      Identifier a",
      "      TypeReference",
      "        Identifier R",
      "ExpressionStatement",
      "  ParenthesizedExpression",
      "    ArrowFunctionExpression",
      "      TypeParameterList",
      "        TypeParameter",
      "          Identifier U",
      "      Identifier b",
      "      TypeReference",
      "        Identifier S",
      "      Identifier c",
    ],
  );
}

#[test]
fn signature_members_and_function_types_are_visited_in_source_order() {
  assert_order(
    "interface I { m<T>(a): R; <U>(b): S; new <V>(c): W }",
    options(Language::TypeScript),
    &[
      "InterfaceDeclaration",
      "  Identifier I",
      "  MethodSignature",
      "    Identifier m",
      "    TypeParameterList",
      "      TypeParameter",
      "        Identifier T",
      "    Identifier a",
      "    TypeReference",
      "      Identifier R",
      "  CallSignature",
      "    TypeParameterList",
      "      TypeParameter",
      "        Identifier U",
      "    Identifier b",
      "    TypeReference",
      "      Identifier S",
      "  ConstructSignature",
      "    TypeParameterList",
      "      TypeParameter",
      "        Identifier V",
      "    Identifier c",
      "    TypeReference",
      "      Identifier W",
    ],
  );
  assert_order(
    "type F = <T>(a) => R; type C = new <U>(b) => S;",
    options(Language::TypeScript),
    &[
      "TypeAliasDeclaration",
      "  Identifier F",
      "  FunctionType",
      "    TypeParameterList",
      "      TypeParameter",
      "        Identifier T",
      "    Identifier a",
      "    TypeReference",
      "      Identifier R",
      "TypeAliasDeclaration",
      "  Identifier C",
      "  ConstructorType",
      "    TypeParameterList",
      "      TypeParameter",
      "        Identifier U",
      "    Identifier b",
      "    TypeReference",
      "      Identifier S",
    ],
  );
}

/// 类型参数在名称之后，`implements` 在 `extends` 之后。
#[test]
fn class_signatures_are_visited_in_source_order() {
  let class = [
    "  DecoratorList",
    "    Decorator",
    "      Identifier d",
    "  Identifier C",
    "  TypeParameterList",
    "    TypeParameter",
    "      Identifier T",
    "  Identifier B",
    "  HeritageClause",
    "    TypeReference",
    "      Identifier I",
    "  PropertyDefinition",
    "    Identifier x",
  ];
  let declaration: Vec<&str> = [&["ClassDeclaration"][..], &class].concat();
  assert_order(
    "@d class C<T> extends B implements I { x }",
    options(Language::TypeScript),
    &declaration,
  );
  let expression: Vec<String> = ["ClassExpression"]
    .iter()
    .chain(&class)
    .map(|line| format!("    {line}"))
    .collect();
  let expression: Vec<&str> = ["ExpressionStatement", "  ParenthesizedExpression"]
    .into_iter()
    .chain(expression.iter().map(String::as_str))
    .collect();
  assert_order(
    "(@d class C<T> extends B implements I { x });",
    options(Language::TypeScript),
    &expression,
  );
}

/// `quasis` 与替换部分在源码中交替出现，在节点中是两个列表。
#[test]
fn template_parts_alternate() {
  assert_order(
    "`a${b}c${d}e`; `f`;",
    options(Language::JavaScript),
    &[
      "ExpressionStatement",
      "  TemplateLiteral",
      "    TemplateElement a",
      "    Identifier b",
      "    TemplateElement c",
      "    Identifier d",
      "    TemplateElement e",
      "ExpressionStatement",
      "  TemplateLiteral",
      "    TemplateElement f",
    ],
  );
  assert_order(
    "type T = `a${B}c${D}e`;",
    options(Language::TypeScript),
    &[
      "TypeAliasDeclaration",
      "  Identifier T",
      "  TemplateLiteralType",
      "    TemplateElement a",
      "    TypeReference",
      "      Identifier B",
      "    TemplateElement c",
      "    TypeReference",
      "      Identifier D",
      "    TemplateElement e",
    ],
  );
}

/// 简写属性的 `key` 与 `value`（或默认值的 `left`）是同一个节点，只访问一次；父节点见输出的缩进。
#[test]
fn shorthand_properties_are_visited_once() {
  assert_order(
    "({ a, b: c, [d]: e });",
    options(Language::JavaScript),
    &[
      "ExpressionStatement",
      "  ParenthesizedExpression",
      "    ObjectExpression",
      "      Property",
      "        Identifier a",
      "      Property",
      "        Identifier b",
      "        Identifier c",
      "      Property",
      "        Identifier d",
      "        Identifier e",
    ],
  );
  // 绑定模式与由对象字面量改写的赋值模式
  assert_order(
    "var { a, b = 1 } = c; ({ d = 2 } = c);",
    options(Language::JavaScript),
    &[
      "VariableDeclaration",
      "  VariableDeclarator",
      "    ObjectPattern",
      "      Property",
      "        Identifier a",
      "      Property",
      "        AssignmentPattern",
      "          Identifier b",
      "          NumberLiteral 1",
      "    Identifier c",
      "ExpressionStatement",
      "  ParenthesizedExpression",
      "    AssignmentExpression",
      "      ObjectPattern",
      "        Property",
      "          AssignmentPattern",
      "            Identifier d",
      "            NumberLiteral 2",
      "      Identifier c",
    ],
  );
}

#[test]
fn specifiers_without_as_are_visited_once() {
  assert_order(
    "import { a, b as c } from 'm'; export { a, c as d };",
    options(Language::JavaScript).with_source_type(SourceType::Module),
    &[
      "ImportDeclaration",
      "  ImportSpecifier",
      "    Identifier a",
      "  ImportSpecifier",
      "    Identifier b",
      "    Identifier c",
      "  StringLiteral 'm'",
      "ExportNamedDeclaration",
      "  ExportSpecifier",
      "    Identifier a",
      "  ExportSpecifier",
      "    Identifier c",
      "    Identifier d",
    ],
  );
}

/// 记录进入（`+`）与离开（`-`），并在指定名称的 Identifier 或节点种类处返回 `action`。
struct Log {
  at: &'static str,
  action: Action,
  events: Vec<String>,
}

impl Visitor for Log {
  fn enter(&mut self, id: NodeId, _: NodeData, ctx: &Context<'_, '_, '_>) -> Action {
    let name = describe(ctx.ast(), id);
    let action = if name == self.at {
      self.action
    } else {
      Action::Proceed
    };
    self.events.push(format!("+{name}"));
    action
  }

  fn exit(&mut self, id: NodeId, data: NodeData, ctx: &Context<'_, '_, '_>) {
    assert_eq!(data, ctx.ast().data(id));
    assert_eq!(ctx.ancestor(0), Some(id));
    self.events.push(format!("-{}", describe(ctx.ast(), id)));
  }
}

fn log(source: &str, at: &'static str, action: Action) -> Vec<String> {
  let arena = Bump::new();
  let ast = parse_with_options(source, &arena, options(Language::JavaScript)).unwrap();
  let mut log = Log {
    at,
    action,
    events: Vec::new(),
  };
  traverse(&ast, ast.root(), &mut log);
  log.events
}

#[test]
fn skip_passes_over_the_children_but_still_exits() {
  assert_eq!(
    log("a + b; c;", "BinaryExpression", Action::Skip),
    [
      "+Program",
      "+ExpressionStatement",
      "+BinaryExpression",
      "-BinaryExpression",
      "-ExpressionStatement",
      "+ExpressionStatement",
      "+Identifier c",
      "-Identifier c",
      "-ExpressionStatement",
      "-Program",
    ]
  );
}

#[test]
fn stop_exits_the_node_and_its_ancestors() {
  assert_eq!(
    log("a + b; c;", "Identifier a", Action::Stop),
    [
      "+Program",
      "+ExpressionStatement",
      "+BinaryExpression",
      "+Identifier a",
      "-Identifier a",
      "-BinaryExpression",
      "-ExpressionStatement",
      "-Program",
    ]
  );
  assert_eq!(log("a;", "Program", Action::Stop), ["+Program", "-Program"]);
}

/// 在名称 `c` 处记下祖先。
#[derive(Default)]
struct PathAt {
  ancestors: Vec<String>,
  parent: Option<String>,
  beyond: Option<NodeId>,
  depth: usize,
}

impl Visitor for PathAt {
  fn enter(&mut self, id: NodeId, _: NodeData, ctx: &Context<'_, '_, '_>) -> Action {
    let ast = ctx.ast();
    if describe(ast, id) != "Identifier c" {
      return Action::Proceed;
    }
    self.ancestors = ctx.ancestors().map(|id| describe(ast, id)).collect();
    self.parent = ctx.parent().map(|id| describe(ast, id));
    self.beyond = ctx.ancestor(ctx.depth());
    self.depth = ctx.depth();
    Action::Stop
  }
}

/// 从子树开始时，祖先只到起点为止。
#[test]
fn ancestors_end_at_the_start_node() {
  let arena = Bump::new();
  let ast = parse_with_options("a(b + c);", &arena, options(Language::JavaScript)).unwrap();
  let mut whole = PathAt::default();
  traverse(&ast, ast.root(), &mut whole);
  assert_eq!(
    whole.ancestors,
    [
      "Identifier c",
      "BinaryExpression",
      "CallExpression",
      "ExpressionStatement",
      "Program",
    ]
  );
  assert_eq!(whole.parent.as_deref(), Some("BinaryExpression"));
  assert_eq!((whole.depth, whole.beyond), (5, None));

  let NodeData::Program { statements } = ast.data(ast.root()) else {
    panic!("the root is a Program");
  };
  let mut subtree = PathAt::default();
  let NodeData::ExpressionStatement { expression } = ast.data(ast.children(statements)[0]) else {
    panic!("expected an expression statement");
  };
  traverse(&ast, expression, &mut subtree);
  assert_eq!(
    subtree.ancestors,
    ["Identifier c", "BinaryExpression", "CallExpression"]
  );
  assert_eq!(subtree.depth, 3);
}

/// 核对没有重复访问，同级节点按源码顺序。
#[derive(Default)]
struct Count {
  visited: HashSet<NodeId>,
  exits: usize,
  /// 路径上每个节点最近访问的子节点的起点。
  starts: Vec<u32>,
}

impl Visitor for Count {
  fn enter(&mut self, id: NodeId, data: NodeData, ctx: &Context<'_, '_, '_>) -> Action {
    assert!(self.visited.insert(id), "{data:?} 访问了两次");
    let start = ctx.ast().span(id).start;
    if let Some(last) = self.starts.last_mut() {
      assert!(
        *last <= start,
        "{data:?} 在后一个同级节点之后才访问，父节点 {:?}",
        ctx.parent().map(|parent| ctx.ast().data(parent))
      );
      *last = start;
    }
    self.starts.push(start);
    Action::Proceed
  }

  fn exit(&mut self, _: NodeId, _: NodeData, _: &Context<'_, '_, '_>) {
    self.exits += 1;
    self.starts.pop();
  }
}

/// 这些源码合起来含全部节点种类（由 `javascript_reads_every_wire_tag` 核对），新增的节点也会在这里检查。
#[test]
fn every_node_is_visited_once_in_source_order() {
  for (source, language) in [
    (EVERY_TAG_TYPESCRIPT, Language::TypeScript),
    (EVERY_TAG_JAVASCRIPT, Language::JavaScript),
    (EVERY_TAG_DECLARATION, Language::TypeScriptDeclaration),
    (EVERY_TAG_TSX, Language::Tsx),
  ] {
    let arena = Bump::new();
    let ast = parse_with_options(source, &arena, options(language)).unwrap();
    let mut count = Count::default();
    traverse(&ast, ast.root(), &mut count);
    assert_eq!(count.visited.len(), ast.node_count(), "{language:?}");
    assert_eq!(count.exits, ast.node_count(), "{language:?}");
  }
}

/// 左结合的长链不受 `max_nesting_depth` 限制，语法树与链一样深。
#[test]
fn deep_trees_do_not_exhaust_the_thread_stack() {
  const LINKS: usize = 100_000;
  for link in [" + a", ".a", "[a]", "(a)"] {
    let source = format!("a{};", link.repeat(LINKS));
    let arena = Bump::new();
    let ast = parse_with_options(&source, &arena, options(Language::JavaScript)).unwrap();
    let mut count = Count::default();
    traverse(&ast, ast.root(), &mut count);
    // Program、语句、最左边的 `a`，以及每一环的两个节点
    assert_eq!(count.exits, 3 + 2 * LINKS, "{link:?}");
  }
}
