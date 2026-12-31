use super::js_wire::{
  EVERY_TAG_DECLARATION, EVERY_TAG_JAVASCRIPT, EVERY_TAG_TSX, EVERY_TAG_TYPESCRIPT,
};
use crate::ast::{
  Ast, BinaryOp, ClassSignature, CookedText, FunctionFlags, FunctionSignature, NodeData, NodeId,
  NodeRange, PropertyKind, Span,
};
use crate::traverse::{
  Action, Context, ContextMut, EditError, Visitor, VisitorMut, traverse, traverse_mut,
};
use crate::{Language, ParseOptions, SourceType, WireError, parse_with_options};
use bumpalo::Bump;
use std::collections::HashSet;

// 修改语法树不属于 ECMAScript 规范，功能同 Yuku：新建与原地改写节点同 `ast.Tree` 的 `addNode`、`setData`
// 等（src/parser/ast.zig），边遍历边修改同 `traverser.transform`（src/parser/traverser/transform.zig），按
// 位置的替换、删除与插入同 npm 包的 `WalkContext`（npm/yuku/ast/walk.ts）。不同之处：
//
// - 插入的节点都不访问。Yuku 的 `insertAfter` 会接着访问新节点，每次都插入的回调因此没有尽头。
// - 不能省略的子节点删除时报 `EditError::Required`。Yuku 把字段设为 `null`，得到不合法的树。
// - 换掉省略写法中的名称时，保留对外的名称。Yuku 中是两个节点，`shorthand` 须由调用方改。
//
// 打印落地之前，以“改过的树与直接解析期望源码得到的树相同”（不比较 Span）核对结果。

const NOWHERE: Span = Span { start: 0, end: 0 };

fn js() -> ParseOptions {
  ParseOptions::default().with_language(Language::JavaScript)
}

fn module() -> ParseOptions {
  js().with_source_type(SourceType::Module)
}

fn ts() -> ParseOptions {
  ParseOptions::default().with_language(Language::TypeScript)
}

/// 调试树去掉 `span`。
fn shape(ast: &Ast<'_, '_>) -> String {
  let tree = format!("{:?}", ast.tree());
  let mut parts = tree.split("span: ");
  let mut out = parts.next().unwrap_or_default().to_owned();
  for part in parts {
    let rest = part.trim_start_matches(|ch: char| ch.is_ascii_digit() || ch == '.');
    out.push_str(rest.strip_prefix(", ").unwrap_or(rest));
  }
  out
}

/// 只写 `enter` 或 `exit` 之一的访问器。
struct OnEnter<F>(F);
struct OnExit<F>(F);

impl<F> VisitorMut for OnEnter<F>
where
  F: FnMut(NodeId, NodeData, &mut ContextMut<'_, '_, '_>) -> Action,
{
  fn enter(&mut self, id: NodeId, data: NodeData, ctx: &mut ContextMut<'_, '_, '_>) -> Action {
    (self.0)(id, data, ctx)
  }
}

impl<F> VisitorMut for OnExit<F>
where
  F: FnMut(NodeId, NodeData, &mut ContextMut<'_, '_, '_>),
{
  fn exit(&mut self, id: NodeId, data: NodeData, ctx: &mut ContextMut<'_, '_, '_>) {
    (self.0)(id, data, ctx);
  }
}

fn on_enter<F>(edit: F) -> OnEnter<F>
where
  F: FnMut(NodeId, NodeData, &mut ContextMut<'_, '_, '_>) -> Action,
{
  OnEnter(edit)
}

fn on_exit<F>(edit: F) -> OnExit<F>
where
  F: FnMut(NodeId, NodeData, &mut ContextMut<'_, '_, '_>),
{
  OnExit(edit)
}

/// 用 `visitor` 修改 `source` 的语法树，结果必须与 `expected` 的语法树相同。
#[track_caller]
fn assert_edit(source: &str, options: ParseOptions, expected: &str, visitor: &mut impl VisitorMut) {
  let arena = Bump::new();
  let parse = |source| {
    parse_with_options(source, &arena, options)
      .unwrap_or_else(|error| panic!("{source:?}: {}", error.display_with(source)))
  };
  let mut ast = parse(source);
  let root = ast.root();
  traverse_mut(&mut ast, root, visitor);
  assert_eq!(
    shape(&ast),
    shape(&parse(expected)),
    "{source:?} -> {expected:?}"
  );
  visit_once(&ast);
}

/// 每个节点恰好访问一次，返回能到达的节点数。
#[track_caller]
fn visit_once(ast: &Ast<'_, '_>) -> usize {
  struct Once(HashSet<NodeId>);
  impl Visitor for Once {
    fn enter(&mut self, id: NodeId, data: NodeData, _: &Context<'_, '_, '_>) -> Action {
      assert!(self.0.insert(id), "{data:?} 访问了两次");
      Action::Proceed
    }
  }
  let mut once = Once(HashSet::new());
  traverse(ast, ast.root(), &mut once);
  once.0.len()
}

fn is_name(ast: &Ast<'_, '_>, id: NodeId, name: &str) -> bool {
  matches!(ast.data(id), NodeData::Identifier { text } if ast.text(text) == name)
}

fn identifier(ast: &mut Ast<'_, '_>, name: &str) -> NodeId {
  let text = ast.create_text(name);
  ast.create_node(NodeData::Identifier { text }, NOWHERE)
}

/// 语句 `name;`。
fn statement(ast: &mut Ast<'_, '_>, name: &str) -> NodeId {
  let expression = identifier(ast, name);
  ast.create_node(NodeData::ExpressionStatement { expression }, NOWHERE)
}

/// 语句 `name;` 的名称是否为 `name`。
fn is_statement(ast: &Ast<'_, '_>, data: NodeData, name: &str) -> bool {
  matches!(data, NodeData::ExpressionStatement { expression } if is_name(ast, expression, name))
}

/// 把名称 `from` 都换成新的节点 `to`。
fn rename(from: &'static str, to: &'static str) -> impl VisitorMut {
  on_enter(move |id, _, ctx| {
    if is_name(ctx.ast(), id, from) {
      let new = identifier(ctx.ast_mut(), to);
      ctx.replace(new).unwrap();
    }
    Action::Proceed
  })
}

/// 删除 `matches` 选中的节点。
fn remove(matches: impl Fn(&Ast<'_, '_>, NodeId, NodeData) -> bool) -> impl VisitorMut {
  on_enter(move |id, data, ctx| {
    if matches(ctx.ast(), id, data) {
      ctx.remove().unwrap();
    }
    Action::Proceed
  })
}

/// 同 Yuku 文档中 `transform` 的例子。
#[test]
fn replacing_data_in_place_keeps_the_children() {
  assert_edit(
    "x = price + tax;",
    js(),
    "x = price * tax;",
    &mut on_enter(|id, data, ctx| {
      if let NodeData::BinaryExpression {
        left,
        right,
        operator: BinaryOp::Add,
      } = data
      {
        ctx.ast_mut().replace_data(
          id,
          NodeData::BinaryExpression {
            left,
            right,
            operator: BinaryOp::Multiply,
          },
        );
      }
      Action::Proceed
    }),
  );
}

#[test]
fn replacing_fields_and_list_items() {
  assert_edit(
    "f(a, b); if (a) a; else { a.a = [a]; } return_: for (a in c) ;",
    js(),
    "f(x, b); if (x) x; else { x.x = [x]; } return_: for (x in c) ;",
    &mut rename("a", "x"),
  );
  // 可选字段
  assert_edit(
    "function a() { return a; } var c = a;",
    js(),
    "function x() { return x; } var c = x;",
    &mut rename("a", "x"),
  );
}

/// 换成子节点后，接着访问的是新节点的子节点：外层与内层的括号都能去掉。
#[test]
fn a_replacement_has_its_children_visited() {
  assert_edit(
    "((a)) + (b * (c));",
    js(),
    // 没有打印器，只比较形状：右侧的 `*` 本来就先结合
    "a + b * c;",
    &mut on_exit(|_, data, ctx| {
      if let NodeData::ParenthesizedExpression { expression } = data {
        ctx.replace(expression).unwrap();
      }
    }),
  );
  let mut entered = Vec::new();
  assert_edit(
    "(f(a));",
    js(),
    "f(a);",
    &mut on_enter(|_, data, ctx| {
      entered.push(ctx.depth());
      if let NodeData::ParenthesizedExpression { expression } = data {
        ctx.replace(expression).unwrap();
      }
      Action::Proceed
    }),
  );
  // Program、语句、括号，然后是 `f(a)` 的两个子节点：`f(a)` 占据括号的位置，不再进入一次
  assert_eq!(entered, [1, 2, 3, 4, 4]);
}

fn wrap_in_call(id: NodeId, ctx: &mut ContextMut<'_, '_, '_>) {
  let ast = ctx.ast_mut();
  let callee = identifier(ast, "wrap");
  let arguments = ast.create_list(&[id]);
  let call = ast.create_node(
    NodeData::CallExpression {
      callee,
      arguments,
      optional: false,
    },
    NOWHERE,
  );
  ctx.replace(call).unwrap();
}

#[test]
fn wrapping_on_exit_or_with_skip_terminates() {
  let expected = "wrap(a) + [wrap(1), b];";
  let wrapped = |ast: &Ast<'_, '_>, id, data| {
    is_name(ast, id, "a") || matches!(data, NodeData::NumberLiteral { .. })
  };
  assert_edit(
    "a + [1, b];",
    js(),
    expected,
    &mut on_exit(|id, data, ctx| {
      if wrapped(ctx.ast(), id, data) {
        wrap_in_call(id, ctx);
      }
    }),
  );
  assert_edit(
    "a + [1, b];",
    js(),
    expected,
    &mut on_enter(|id, data, ctx| {
      if wrapped(ctx.ast(), id, data) {
        wrap_in_call(id, ctx);
        return Action::Skip;
      }
      Action::Proceed
    }),
  );
}

#[test]
fn removing_list_items() {
  let debugger = |_: &Ast<'_, '_>, _, data| data == NodeData::DebuggerStatement;
  assert_edit(
    "debugger; a; debugger; { debugger; b; } debugger;",
    js(),
    "a; { b; }",
    &mut remove(debugger),
  );
  // 列表可以删空
  assert_edit(
    "{ debugger; debugger; } switch (a) { case b: debugger; }",
    js(),
    "{} switch (a) { case b: }",
    &mut remove(debugger),
  );
  // 在 `exit` 中删除时，子节点已经访问过
  assert_edit(
    "f(a, () => { a; b; }, a);",
    js(),
    "f(() => { b; });",
    &mut on_exit(|id, data, ctx| {
      if is_name(ctx.ast(), id, "a") && ctx.remove().is_err() {
        return;
      }
      if is_statement(ctx.ast(), data, "a") {
        ctx.remove().unwrap();
      }
    }),
  );
}

#[test]
fn removing_optional_fields() {
  for (source, expected) in [
    ("function f() { return a; }", "function f() { return; }"),
    ("var b = a;", "var b;"),
    ("for (a; a; a) ;", "for (;;) ;"),
    ("(class C extends a {});", "(class C {});"),
    ("(function a() {});", "(function () {});"),
    ("x: { break x; }", "x: { break x; }"),
  ] {
    assert_edit(
      source,
      js(),
      expected,
      &mut remove(|ast, id, _| is_name(ast, id, "a")),
    );
  }
  assert_edit(
    "if (b) c; else a;",
    js(),
    "if (b) c;",
    &mut remove(|ast, _, data| is_statement(ast, data, "a")),
  );
}

#[test]
fn a_required_child_cannot_be_removed() {
  assert_edit(
    "if (a) debugger; while (a) debugger;",
    js(),
    "if (a) ; while (a) ;",
    &mut on_enter(|_, data, ctx| {
      if data == NodeData::DebuggerStatement {
        assert_eq!(ctx.remove(), Err(EditError::Required));
        let empty = ctx.ast_mut().create_node(NodeData::EmptyStatement, NOWHERE);
        ctx.replace(empty).unwrap();
      }
      Action::Proceed
    }),
  );
}

#[test]
fn inserting_around_a_list_item() {
  assert_edit(
    "a; b; { a; }",
    js(),
    "p; q; a; r; s; b; { p; q; a; r; s; }",
    &mut on_enter(|_, data, ctx| {
      if is_statement(ctx.ast(), data, "a") {
        for name in ["p", "q"] {
          let new = statement(ctx.ast_mut(), name);
          ctx.insert_before(new).unwrap();
        }
        for name in ["r", "s"] {
          let new = statement(ctx.ast_mut(), name);
          ctx.insert_after(new).unwrap();
        }
      }
      Action::Proceed
    }),
  );
}

/// 进入与离开时都可以插入，顺序与调用顺序相同；内层列表的增删不影响外层。
#[test]
fn nested_lists_are_edited_independently() {
  struct Around;
  impl VisitorMut for Around {
    fn enter(&mut self, _: NodeId, data: NodeData, ctx: &mut ContextMut<'_, '_, '_>) -> Action {
      if let NodeData::BlockStatement { .. } = data {
        let before = statement(ctx.ast_mut(), "before");
        let after = statement(ctx.ast_mut(), "after1");
        ctx.insert_before(before).unwrap();
        ctx.insert_after(after).unwrap();
      }
      Action::Proceed
    }
    fn exit(&mut self, _: NodeId, data: NodeData, ctx: &mut ContextMut<'_, '_, '_>) {
      if let NodeData::BlockStatement { .. } = data {
        let after = statement(ctx.ast_mut(), "after2");
        ctx.insert_after(after).unwrap();
      }
    }
  }
  assert_edit(
    "a; { b; {} c; } d;",
    js(),
    "a; before; { b; before; {} after1; after2; c; } after1; after2; d;",
    &mut Around,
  );
}

/// 一个换成多个：先插入后删除与先删除后插入相同。
#[test]
fn one_item_becomes_many() {
  let expand = |remove_first: bool| {
    on_enter(move |_, data, ctx: &mut ContextMut<'_, '_, '_>| {
      if is_statement(ctx.ast(), data, "a") {
        if remove_first {
          ctx.remove().unwrap();
        }
        for name in ["x", "y", "z"] {
          let new = statement(ctx.ast_mut(), name);
          ctx.insert_before(new).unwrap();
        }
        if !remove_first {
          ctx.remove().unwrap();
        }
      }
      Action::Proceed
    })
  };
  for remove_first in [false, true] {
    assert_edit(
      "b; a; c; a;",
      js(),
      "b; x; y; z; c; x; y; z;",
      &mut expand(remove_first),
    );
  }
}

/// 签名节点存放在参数列表与类体之前，列表变长而搬走时要一起搬。
#[test]
fn signatures_survive_list_edits() {
  let grow = || {
    on_enter(|id, _, ctx: &mut ContextMut<'_, '_, '_>| {
      if is_name(ctx.ast(), id, "a") {
        for name in ["b", "c"] {
          let new = identifier(ctx.ast_mut(), name);
          ctx.insert_after(new).unwrap();
        }
      }
      Action::Proceed
    })
  };
  for (source, expected) in [
    (
      "function f<T>(a): R { x; }",
      "function f<T>(a, b, c): R { x; }",
    ),
    ("function f<T>(a) {}", "function f<T>(a, b, c) {}"),
    ("(a): R => x;", "(a, b, c): R => x;"),
    (
      "interface I { m<T>(a): R; <T>(a): R; new <T>(a): R }",
      "interface I { m<T>(a, b, c): R; <T>(a, b, c): R; new <T>(a, b, c): R }",
    ),
    (
      "type F = <T>(a) => R; type C = new <T>(a) => R;",
      "type F = <T>(a, b, c) => R; type C = new <T>(a, b, c) => R;",
    ),
  ] {
    assert_edit(source, ts(), expected, &mut grow());
    // 反过来删除后加的两项
    assert_edit(
      expected,
      ts(),
      source,
      &mut remove(|ast, id, _| is_name(ast, id, "b") || is_name(ast, id, "c")),
    );
  }

  let field = |ast: &mut Ast<'_, '_>, name| {
    let key = identifier(ast, name);
    ast.create_node(
      NodeData::PropertyDefinition {
        decorators: None,
        key,
        value: None,
        flags: Default::default(),
      },
      NOWHERE,
    )
  };
  let (short, long) = (
    "class C<T> extends B implements I { a }",
    "class C<T> extends B implements I { a; b; c }",
  );
  assert_edit(
    short,
    ts(),
    long,
    &mut on_enter(|_, data, ctx| {
      if let NodeData::PropertyDefinition { .. } = data {
        for name in ["b", "c"] {
          let new = field(ctx.ast_mut(), name);
          ctx.insert_after(new).unwrap();
        }
      }
      Action::Proceed
    }),
  );
  assert_edit(
    long,
    ts(),
    short,
    &mut remove(
      |ast, _, data| matches!(data, NodeData::PropertyDefinition { key, .. } if !is_name(ast, key, "a")),
    ),
  );
}

#[test]
fn signature_nodes_can_be_replaced_and_removed() {
  let type_parameters =
    |_: &Ast<'_, '_>, _, data| matches!(data, NodeData::TypeParameterList { .. });
  let types = |_: &Ast<'_, '_>, _, data| matches!(data, NodeData::TypeReference { .. });
  let implements = |_: &Ast<'_, '_>, _, data| matches!(data, NodeData::HeritageClause { .. });

  let source = "function f<T>(a, b): R {} class C<T> extends B implements I { x }";
  assert_edit(
    source,
    ts(),
    "function f(a, b): R {} class C extends B implements I { x }",
    &mut remove(type_parameters),
  );
  assert_edit(
    source,
    ts(),
    "function f<T>(a, b): R {} class C<T> extends B { x }",
    &mut remove(implements),
  );
  assert_edit(
    source,
    ts(),
    "function f(a, b): R {} class C extends B { x }",
    &mut remove(move |ast, id, data| type_parameters(ast, id, data) || implements(ast, id, data)),
  );
  let source = "(<T>(a): R => a); (function <T>(): R {});";
  assert_edit(
    source,
    ts(),
    "(<T>(a) => a); (function <T>() {});",
    &mut remove(types),
  );
  assert_edit(
    source,
    ts(),
    "((a) => a); (function () {});",
    &mut remove(move |ast, id, data| type_parameters(ast, id, data) || types(ast, id, data)),
  );
  assert_edit(
    source,
    ts(),
    "(<T>(a): any => a); (function <T>(): any {});",
    &mut on_enter(|_, data, ctx| {
      if let NodeData::TypeReference { .. } = data {
        let kind = crate::ast::KeywordTypeKind::Any;
        let any = ctx
          .ast_mut()
          .create_node(NodeData::KeywordType { kind }, NOWHERE);
        ctx.replace(any).unwrap();
      }
      Action::Proceed
    }),
  );
}

/// 省略写法中的名称同时是绑定（或引用）与对外的名称。换掉它时只换前者，源码的含义因此不变。
#[test]
fn replacing_a_shared_name_keeps_the_outer_name() {
  for (source, expected) in [
    ("({ a, b, a: a });", "({ a: x, b, x: x });"),
    ("var { a, b } = c;", "var { a: x, b } = c;"),
    ("var { a = 1 } = c;", "var { a: x = 1 } = c;"),
    ("({ a = 1, b = a } = c);", "({ a: x = 1, b = x } = c);"),
  ] {
    // 非省略写法的键是单独的节点，`rename` 按名称替换时一样会换掉
    assert_edit(source, js(), expected, &mut rename("a", "x"));
  }
  assert_edit(
    "import { a, b as c } from 'm'; export { a, c as d };",
    module(),
    "import { a as x, b as c } from 'm'; export { x as a, c as d };",
    &mut rename("a", "x"),
  );
  // 反复替换，最后换回同一个节点，仍是省略写法
  assert_edit(
    "({ a });",
    js(),
    "({ a });",
    &mut on_enter(|id, _, ctx| {
      if is_name(ctx.ast(), id, "a") {
        let new = identifier(ctx.ast_mut(), "x");
        ctx.replace(new).unwrap();
        ctx.replace(id).unwrap();
      }
      Action::Proceed
    }),
  );
  // 对外的名称不能省略
  let mut results = Vec::new();
  assert_edit(
    "import { a } from 'm'; export { a }; ({ a });",
    module(),
    "import { a } from 'm'; export { a }; ({ a });",
    &mut on_enter(|id, _, ctx| {
      if is_name(ctx.ast(), id, "a") {
        results.push(ctx.remove());
      }
      Action::Proceed
    }),
  );
  assert_eq!(results, [Err(EditError::Required); 3]);
}

/// 简写属性的值换掉后不再使用 `key` 时改为 `key: value`；离开 `Property` 时已经改好。
#[test]
fn replacing_the_value_of_a_shorthand_property_expands_it() {
  let mut kinds = Vec::new();
  assert_edit(
    "({ a = 1, b = 1 } = c);",
    js(),
    "({ a: x, b = 1 } = c);",
    &mut on_exit(|_, data, ctx| match data {
      NodeData::AssignmentPattern { left, .. } if is_name(ctx.ast(), left, "a") => {
        let new = identifier(ctx.ast_mut(), "x");
        ctx.replace(new).unwrap();
      }
      NodeData::Property { kind, .. } => kinds.push(kind),
      _ => {}
    }),
  );
  assert_eq!(kinds, [PropertyKind::Init, PropertyKind::Shorthand]);
}

#[test]
fn template_parts_are_replaced_but_not_added_or_removed() {
  let mut errors = Vec::new();
  assert_edit(
    "`p${a}q${b}r`; tag`${a}`;",
    js(),
    "`p${x}Q${b}r`; tag`${x}`;",
    &mut on_enter(|id, data, ctx| {
      if is_name(ctx.ast(), id, "a") {
        errors.push(ctx.remove());
        let new = identifier(ctx.ast_mut(), "x");
        errors.push(ctx.insert_before(new));
        errors.push(ctx.insert_after(new));
        ctx.replace(new).unwrap();
      }
      if let NodeData::TemplateElement { raw, .. } = data
        && ctx.ast().text(raw) == "q"
      {
        let raw = ctx.ast_mut().create_text("Q");
        let cooked = CookedText::SAME_AS_RAW;
        let new = ctx
          .ast_mut()
          .create_node(NodeData::TemplateElement { raw, cooked }, NOWHERE);
        ctx.replace(new).unwrap();
      }
      Action::Proceed
    }),
  );
  let expected = [
    Err(EditError::Required),
    Err(EditError::NotInList),
    Err(EditError::NotInList),
  ];
  assert_eq!(errors, expected.repeat(2));
  assert_edit(
    "type T = `p${A}q${B}r`;",
    ts(),
    "type T = `p${any}q${any}r`;",
    &mut on_enter(|_, data, ctx| {
      if let NodeData::TypeReference { .. } = data {
        let kind = crate::ast::KeywordTypeKind::Any;
        let any = ctx
          .ast_mut()
          .create_node(NodeData::KeywordType { kind }, NOWHERE);
        ctx.replace(any).unwrap();
      }
      Action::Proceed
    }),
  );
}

/// cooked 与 raw 不同的模板元素，以及含转义的字符串。
#[test]
fn created_text_is_the_decoded_value() {
  assert_edit(
    r"a; `b`;",
    js(),
    r"'x\ny'; `x\ny`;",
    &mut on_enter(|id, data, ctx| {
      if is_name(ctx.ast(), id, "a") {
        let text = ctx.ast_mut().create_text("x\ny").into();
        let new = ctx
          .ast_mut()
          .create_node(NodeData::StringLiteral { text }, NOWHERE);
        ctx.replace(new).unwrap();
      }
      if let NodeData::TemplateElement { .. } = data {
        let raw = ctx.ast_mut().create_text(r"x\ny");
        let cooked = ctx.ast_mut().create_cooked("x\ny");
        ctx
          .ast_mut()
          .replace_data(id, NodeData::TemplateElement { raw, cooked });
      }
      Action::Proceed
    }),
  );
}

/// 记录回调，在名称 `at` 处用 `edit` 修改。
struct Log<F> {
  at: &'static str,
  edit: F,
  events: Vec<String>,
}

fn label(ast: &Ast<'_, '_>, id: NodeId) -> String {
  match ast.data(id) {
    NodeData::Identifier { text } => ast.text(text).to_owned(),
    data => {
      let debug = format!("{data:?}");
      debug.split(' ').next().unwrap_or_default().to_owned()
    }
  }
}

impl<F: FnMut(&mut ContextMut<'_, '_, '_>) -> Action> VisitorMut for Log<F> {
  fn enter(&mut self, id: NodeId, _: NodeData, ctx: &mut ContextMut<'_, '_, '_>) -> Action {
    let label = label(ctx.ast(), id);
    let action = if label == self.at {
      (self.edit)(ctx)
    } else {
      Action::Proceed
    };
    self.events.push(format!("+{label}"));
    action
  }

  fn exit(&mut self, id: NodeId, data: NodeData, ctx: &mut ContextMut<'_, '_, '_>) {
    assert_eq!(data, ctx.ast().data(id));
    assert_eq!(ctx.ancestor(0), Some(id));
    self.events.push(format!("-{}", label(ctx.ast(), id)));
  }
}

#[track_caller]
fn log(
  source: &str,
  expected: &str,
  at: &'static str,
  edit: impl FnMut(&mut ContextMut<'_, '_, '_>) -> Action,
) -> String {
  let mut log = Log {
    at,
    edit,
    events: Vec::new(),
  };
  assert_edit(source, js(), expected, &mut log);
  log.events.join(" ")
}

#[test]
fn every_enter_has_an_exit() {
  // 没有修改时与 `traverse` 相同
  assert_eq!(
    log("[a, b];", "[a, b];", "c", |_| Action::Proceed),
    "+Program +ExpressionStatement +ArrayExpression +a -a +b -b \
     -ArrayExpression -ExpressionStatement -Program"
  );
  // 离开的是换上的节点
  assert_eq!(
    log("[a, b];", "[x, b];", "a", |ctx| {
      let new = identifier(ctx.ast_mut(), "x");
      ctx.replace(new).unwrap();
      Action::Proceed
    }),
    "+Program +ExpressionStatement +ArrayExpression +a -x +b -b \
     -ArrayExpression -ExpressionStatement -Program"
  );
  // 删除的节点也会离开，但不访问它的子节点；插入的节点不访问
  assert_eq!(
    log("[a(c), b];", "[x, y, b];", "CallExpression", |ctx| {
      for name in ["x", "y"] {
        let new = identifier(ctx.ast_mut(), name);
        ctx.insert_after(new).unwrap();
      }
      ctx.remove().unwrap();
      Action::Proceed
    }),
    "+Program +ExpressionStatement +ArrayExpression +CallExpression -CallExpression +b -b \
     -ArrayExpression -ExpressionStatement -Program"
  );
  assert_eq!(
    log("a(c); b;", "a(c); b;", "CallExpression", |_| Action::Skip),
    "+Program +ExpressionStatement +CallExpression -CallExpression -ExpressionStatement \
     +ExpressionStatement +b -b -ExpressionStatement -Program"
  );
}

/// 结束遍历后，尚未访问的各项原样留在列表中。
#[test]
fn stop_keeps_the_items_not_yet_visited() {
  assert_eq!(
    log("[a, [b, c, d], e];", "[a, [b, x, d], e];", "c", |ctx| {
      let new = identifier(ctx.ast_mut(), "x");
      ctx.insert_after(new).unwrap();
      ctx.remove().unwrap();
      Action::Stop
    }),
    "+Program +ExpressionStatement +ArrayExpression +a -a +ArrayExpression +b -b +c -c \
     -ArrayExpression -ArrayExpression -ExpressionStatement -Program"
  );
  // 两层列表都有增删，内层结束遍历
  assert_edit(
    "[a, [b, c, d], e];",
    js(),
    "[a, x, [c, d], e];",
    &mut on_enter(|id, data, ctx| {
      if matches!(data, NodeData::ArrayExpression { .. }) && ctx.depth() > 3 {
        let new = identifier(ctx.ast_mut(), "x");
        ctx.insert_before(new).unwrap();
      }
      if is_name(ctx.ast(), id, "b") {
        ctx.remove().unwrap();
        return Action::Stop;
      }
      Action::Proceed
    }),
  );
}

#[test]
fn edits_that_do_not_fit_the_position_are_rejected() {
  let arena = Bump::new();
  let mut ast = parse_with_options("a(b);", &arena, js()).unwrap();
  let before = shape(&ast);
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    panic!("the root is a Program");
  };
  let start = ast.children(statements)[0];
  let mut seen = 0;
  traverse_mut(
    &mut ast,
    start,
    &mut on_enter(|id, _, ctx| {
      seen += 1;
      if id == start {
        // 起点的父节点不在遍历范围内
        assert_eq!((ctx.parent(), ctx.depth()), (None, 1));
        assert_eq!(ctx.replace(id), Err(EditError::Start));
        assert_eq!(ctx.remove(), Err(EditError::Start));
        assert_eq!(ctx.insert_before(id), Err(EditError::Start));
        assert_eq!(ctx.insert_after(id), Err(EditError::Start));
      } else if is_name(ctx.ast(), id, "a") {
        assert_eq!(ctx.insert_before(id), Err(EditError::NotInList));
        assert_eq!(ctx.insert_after(id), Err(EditError::NotInList));
      }
      Action::Proceed
    }),
  );
  assert_eq!(seen, 4);
  assert_eq!(shape(&ast), before);

  let mut removed = false;
  traverse_mut(
    &mut ast,
    start,
    &mut on_enter(|id, _, ctx| {
      if is_name(ctx.ast(), id, "b") {
        ctx.remove().unwrap();
        assert_eq!(ctx.remove(), Err(EditError::Removed));
        assert_eq!(ctx.replace(id), Err(EditError::Removed));
        removed = true;
      }
      Action::Proceed
    }),
  );
  assert!(removed);
  assert_eq!(
    shape(&ast),
    shape(&parse_with_options("a();", &arena, js()).unwrap())
  );
}

/// 祖先中被换掉的节点以新节点出现。
#[test]
fn ancestors_are_the_current_nodes() {
  let mut path = String::new();
  assert_edit(
    "(f(a));",
    js(),
    "f(a);",
    &mut on_enter(|id, data, ctx| {
      if let NodeData::ParenthesizedExpression { expression } = data {
        ctx.replace(expression).unwrap();
        assert_eq!(ctx.ancestor(0), Some(expression));
      }
      if is_name(ctx.ast(), id, "a") {
        let labels: Vec<_> = ctx.ancestors().map(|id| label(ctx.ast(), id)).collect();
        path = labels.join(" ");
      }
      Action::Proceed
    }),
  );
  assert_eq!(path, "a CallExpression ExpressionStatement Program");
}

/// wire 的读取端要求子节点的编号小于父节点，改过的树不保证这一点。
#[test]
fn an_edited_tree_is_not_encoded() {
  let arena = Bump::new();
  let mut ast = parse_with_options("a; b;", &arena, js()).unwrap();
  let before = ast.to_wire_bytes().unwrap();
  let root = ast.root();
  traverse_mut(&mut ast, root, &mut on_enter(|_, _, _| Action::Proceed));
  assert_eq!(ast.to_wire_bytes().unwrap(), before);
  traverse_mut(&mut ast, root, &mut rename("a", "x"));
  let error = ast.to_wire_bytes().unwrap_err();
  assert!(matches!(error, WireError::Edited));
  assert_eq!(
    error.to_string(),
    "an edited AST cannot be encoded in the wire format"
  );
}

#[test]
fn created_parameters_carry_the_signature_flags() {
  let arena = Bump::new();
  let mut ast =
    parse_with_options("async function f<T>(a): R {} class C<T> {}", &arena, ts()).unwrap();
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    panic!("the root is a Program");
  };
  let &[function, class] = ast.children(statements) else {
    panic!("there are two statements");
  };
  let signature = ast.function_signature(function).unwrap();
  let NodeData::FunctionDeclaration { flags, .. } = ast.data(function) else {
    panic!("the first statement is a function");
  };
  // 去掉返回类型，其余修饰符不变
  let without_return = FunctionSignature {
    return_type: None,
    ..signature
  };
  let (_, flags) = ast.create_parameters(without_return, &[], flags);
  assert_eq!(
    flags,
    FunctionFlags::ASYNC.with(FunctionFlags::TYPE_PARAMETERS)
  );
  let NodeData::ClassDeclaration { flags, .. } = ast.data(class) else {
    panic!("the second statement is a class");
  };
  let (_, flags) = ast.create_class_body(ClassSignature::default(), &[], flags);
  assert_eq!(flags, Default::default());
}

fn panics(edit: impl FnOnce(&mut Ast<'_, '_>, NodeId)) -> bool {
  let arena = Bump::new();
  let mut ast = parse_with_options("function f<T>(a): R {}", &arena, ts()).unwrap();
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    panic!("the root is a Program");
  };
  let function = ast.children(statements)[0];
  std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| edit(&mut ast, function))).is_err()
}

/// 会让遍历出错的节点在加入时就拒绝。
#[test]
fn nodes_that_break_traversal_are_rejected() {
  let foreign = NodeId::new(1_000);
  assert!(panics(|ast, _| {
    ast.create_list(&[foreign]);
  }));
  assert!(panics(|ast, _| {
    let argument = Some(foreign);
    ast.create_node(NodeData::ReturnStatement { argument }, NOWHERE);
  }));
  assert!(panics(|ast, _| {
    let body = NodeRange {
      start: 0,
      len: 1_000,
    };
    ast.create_node(NodeData::BlockStatement { body }, NOWHERE);
  }));
  // 自己的子节点
  assert!(panics(|ast, id| {
    ast.replace_data(id, NodeData::ParenthesizedExpression { expression: id });
  }));
  // 参数列表换成普通列表，而 `flags` 仍标着签名节点
  assert!(panics(|ast, id| {
    let NodeData::FunctionDeclaration {
      name, body, flags, ..
    } = ast.data(id)
    else {
      return;
    };
    let parameters = ast.create_list(&[]);
    ast.replace_data(
      id,
      NodeData::FunctionDeclaration {
        name,
        parameters,
        body,
        flags,
      },
    );
  }));
  assert!(!panics(|ast, id| ast.replace_data(id, ast.data(id))));
}

const EVERY_TAG: [(&str, Language); 4] = [
  (EVERY_TAG_TYPESCRIPT, Language::TypeScript),
  (EVERY_TAG_JAVASCRIPT, Language::JavaScript),
  (EVERY_TAG_DECLARATION, Language::TypeScriptDeclaration),
  (EVERY_TAG_TSX, Language::Tsx),
];

/// 当前节点是否是省略写法中两个字段共用的节点。
fn is_shared(ctx: &ContextMut<'_, '_, '_>, id: NodeId) -> bool {
  let shares = |parent: Option<NodeId>| match parent.map(|parent| ctx.ast().data(parent)) {
    Some(NodeData::Property { key, .. }) => key == id,
    Some(NodeData::ImportSpecifier { imported, .. }) => imported == id,
    Some(NodeData::ExportSpecifier { exported, .. }) => exported == id,
    _ => false,
  };
  let default = matches!(
    ctx.parent().map(|parent| ctx.ast().data(parent)),
    Some(NodeData::AssignmentPattern { left, .. }) if left == id
  );
  shares(ctx.parent()) || default && shares(ctx.ancestor(2))
}

/// 每个节点换成副本，语法树不变。所有节点种类的每个子节点位置都会用到。
#[test]
fn replacing_every_node_with_a_copy_changes_nothing() {
  for (source, language) in EVERY_TAG {
    for insert in [false, true] {
      let arena = Bump::new();
      let options = ParseOptions::default().with_language(language);
      let mut ast = parse_with_options(source, &arena, options).unwrap();
      let before = format!("{:?}", ast.tree());
      let count = ast.node_count();
      let root = ast.root();
      let mut copied = 0;
      traverse_mut(
        &mut ast,
        root,
        &mut on_exit(|id, data, ctx| {
          if id == root || is_shared(ctx, id) {
            return;
          }
          let span = ctx.ast().span(id);
          let copy = ctx.ast_mut().create_node(data, span);
          if insert && ctx.insert_before(copy).is_ok() {
            ctx.remove().unwrap();
          } else {
            ctx.replace(copy).unwrap();
          }
          copied += 1;
        }),
      );
      assert_eq!(format!("{:?}", ast.tree()), before, "{language:?}");
      assert!(copied > count / 2, "{language:?}");
      assert_eq!(visit_once(&ast), count, "{language:?}");
    }
  }
}

/// 每个列表都先变长后变短，语法树不变。
#[test]
fn growing_and_shrinking_every_list_changes_nothing() {
  for (source, language) in EVERY_TAG {
    let arena = Bump::new();
    let options = ParseOptions::default().with_language(language);
    let mut ast = parse_with_options(source, &arena, options).unwrap();
    let before = format!("{:?}", ast.tree());
    let count = ast.node_count();
    let root = ast.root();
    let mut markers = HashSet::new();
    traverse_mut(
      &mut ast,
      root,
      &mut on_enter(|_, _, ctx| {
        let marker = ctx.ast_mut().create_node(NodeData::Elision, NOWHERE);
        if ctx.insert_after(marker).is_ok() {
          markers.insert(marker);
        }
        Action::Proceed
      }),
    );
    assert_ne!(format!("{:?}", ast.tree()), before);
    assert_eq!(visit_once(&ast), count + markers.len());
    traverse_mut(
      &mut ast,
      root,
      &mut on_enter(|id, _, ctx| {
        if markers.contains(&id) {
          ctx.remove().unwrap();
        }
        Action::Proceed
      }),
    );
    assert_eq!(format!("{:?}", ast.tree()), before, "{language:?}");
    assert_eq!(visit_once(&ast), count);
  }
}

/// 逐项增删的开销与列表长度成正比：按平方算是 10¹⁰ 次复制，debug 构建中不能在合理时间内完成。
#[test]
fn editing_every_item_of_a_long_list_is_linear() {
  const ITEMS: usize = 100_000;
  let source = "a;".repeat(ITEMS);
  let arena = Bump::new();
  let mut ast = parse_with_options(&source, &arena, js()).unwrap();
  let root = ast.root();
  let length = |ast: &Ast<'_, '_>| match ast.data(root) {
    NodeData::Program { statements } => ast.children(statements).len(),
    _ => panic!("the root is a Program"),
  };
  traverse_mut(
    &mut ast,
    root,
    &mut on_enter(|_, data, ctx| {
      if let NodeData::ExpressionStatement { .. } = data {
        let new = ctx.ast_mut().create_node(NodeData::EmptyStatement, NOWHERE);
        ctx.insert_before(new).unwrap();
      }
      Action::Proceed
    }),
  );
  assert_eq!(length(&ast), 2 * ITEMS);
  traverse_mut(
    &mut ast,
    root,
    &mut remove(|_, _, data| matches!(data, NodeData::ExpressionStatement { .. })),
  );
  assert_eq!(length(&ast), ITEMS);
}

/// 左结合的长链与链一样深，每一层都可以换掉。
#[test]
fn deep_trees_do_not_exhaust_the_thread_stack() {
  const LINKS: usize = 100_000;
  let source = format!("a{};", " + a".repeat(LINKS));
  let arena = Bump::new();
  let mut ast = parse_with_options(&source, &arena, js()).unwrap();
  let root = ast.root();
  traverse_mut(
    &mut ast,
    root,
    &mut on_exit(|id, data, ctx| {
      if let NodeData::BinaryExpression { .. } = data {
        let expression = ctx.ast_mut().create_node(
          NodeData::ParenthesizedExpression { expression: id },
          NOWHERE,
        );
        ctx.replace(expression).unwrap();
      }
    }),
  );
  // Program、语句、最左边的 `a`，以及每一环的运算、右侧的 `a` 与括号
  assert_eq!(visit_once(&ast), 3 + 3 * LINKS);
}
