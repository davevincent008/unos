//! `CommentMode::Attach` 把注释附到哪个节点，以及 `add_comment`、`move_comments`、`remove_comments`。
//!
//! 注释属于哪个节点没有规范，规则同 Yuku（`src/parser/comments.zig`）。不同之处：
//!
//! - 花括号隔开它两边的节点。Yuku 的函数体、类体等是单独的节点，自然不会越过；这里它们直接是列表。
//!   Yuku 会把 `import a, { /* b */ c }` 换行时的注释附到 `a` 上，这里附到 `c` 上。
//! - `)` 之前的注释留在前一个节点之后。Yuku 的参数列表是单独的节点，注释不会附到返回类型上；但它把
//!   `if (a /* b */) c` 中的注释附到 `c` 上，这里附到 `a` 上。
//! - 模板的文本隔开它两边的替换。Yuku 把 `${a /* b */}${c}` 中的注释附到 `c` 上，移到了另一个替换中。
//! - Fragment 标签中的注释在 Fragment 之内，因为标签没有单独的节点。

use crate::ast::{Ast, Comment, CommentKind, CommentPosition, NodeData, NodeId, Span};
use crate::traverse::{Action, Context, ContextMut, Visitor, VisitorMut, traverse, traverse_mut};
use crate::{CommentMode, Language, ParseOptions, SourceType, parse_with_options};
use bumpalo::Bump;

fn options(language: Language) -> ParseOptions {
  ParseOptions::default()
    .with_language(language)
    .with_comments(CommentMode::Attach)
}

fn parse<'src, 'arena>(
  source: &'src str,
  arena: &'arena Bump,
  options: ParseOptions,
) -> Ast<'src, 'arena> {
  parse_with_options(source, arena, options)
    .unwrap_or_else(|error| panic!("{source:?}: {}", error.display_with(source)))
}

/// 从根能到达的全部节点的注释。
#[derive(Default)]
struct Owners(Vec<(NodeId, Comment)>);

impl Visitor for Owners {
  fn enter(&mut self, id: NodeId, _data: NodeData, ctx: &Context<'_, '_, '_>) -> Action {
    let comments = ctx.ast().comments_of(id);
    let before = self.0.len();
    self.0.extend(comments.map(|&comment| (id, comment)));
    assert_eq!(ctx.ast().has_comments(id), self.0.len() > before);
    Action::Proceed
  }
}

/// 源码中的注释各在何处，按源码顺序：`注释原文 位置 节点种类 节点原文`。位置是 `before`、`after`（同一行）、
/// `above`、`below`（不同行）或 `inside`。
fn places(ast: &Ast<'_, '_>) -> Vec<String> {
  let mut owners = Owners::default();
  traverse(ast, ast.root(), &mut owners);
  owners.0.sort_by_key(|(_, comment)| comment.span.start);
  // 每条恰好属于一个节点。
  assert!(
    owners
      .0
      .iter()
      .map(|(_, comment)| comment)
      .eq(ast.comments()),
    "{:?}",
    ast.source()
  );
  let place = |&(id, comment): &(NodeId, Comment)| {
    let position = match (comment.position, comment.same_line) {
      (CommentPosition::Before, true) => "before",
      (CommentPosition::Before, false) => "above",
      (CommentPosition::After, true) => "after",
      (CommentPosition::After, false) => "below",
      (CommentPosition::Inside, false) => "inside",
      (CommentPosition::Inside, true) => unreachable!("only siblings share a line"),
    };
    let data = format!("{:?}", ast.data(id));
    let kind = data.split([' ', '(']).next().unwrap_or_default();
    let raw = ast.source_text(comment.span);
    format!("{raw} {position} {kind} {}", ast.source_text(ast.span(id)))
      .trim_end()
      .to_owned()
  };
  owners.0.iter().map(place).collect()
}

#[track_caller]
fn assert_places(source: &str, options: ParseOptions, expected: &[&str]) {
  let arena = Bump::new();
  let ast = parse(source, &arena, options);
  assert_eq!(places(&ast), expected, "{source:?}");
}

/// JavaScript 与 TypeScript 模式结果相同。
#[track_caller]
fn assert_js(source: &str, expected: &[&str]) {
  for language in [Language::JavaScript, Language::TypeScript] {
    assert_places(source, options(language), expected);
  }
}

#[track_caller]
fn assert_ts(source: &str, expected: &[&str]) {
  assert_places(source, options(Language::TypeScript), expected);
}

#[test]
fn picks_the_nearer_sibling() {
  // 规则 1、2：同一行时，后一个优先。
  assert_js(
    "f(a, /*1*/ b /*2*/); /*3*/ g();",
    &[
      "/*1*/ before Identifier b",
      "/*2*/ after Identifier b",
      "/*3*/ before ExpressionStatement g();",
    ],
  );
  assert_js("a; //1\nb;", &["//1 after ExpressionStatement a;"]);
  // 规则 3、4：都不在同一行。
  assert_js(
    "a;\n//1\nb;\n//2",
    &[
      "//1 above ExpressionStatement b;",
      "//2 below ExpressionStatement b;",
    ],
  );
  // 注释自身的换行也算：`/*1` 起点与 `a` 同行，终点与 `b` 同行；`/*2*/` 与 `b` 不同行。
  assert_js(
    "a; /*1\n*/ b; /*x\n*/ /*2*/\nc;",
    &[
      "/*1\n*/ before ExpressionStatement b;",
      "/*x\n*/ after ExpressionStatement b;",
      "/*2*/ above ExpressionStatement c;",
    ],
  );
  // 从同一位置开始或在同一位置结束的节点，取最外层的。
  assert_js(
    "/*1*/ a.b /*2*/",
    &[
      "/*1*/ before ExpressionStatement a.b",
      "/*2*/ after ExpressionStatement a.b",
    ],
  );
}

#[test]
fn every_line_terminator_ends_a_line() {
  // ES2026 §12.3 LineTerminator
  for line_break in ["\n", "\r", "\r\n", "\u{2028}", "\u{2029}"] {
    assert_js(
      &format!("a; /*1*/{line_break}b;"),
      &["/*1*/ after ExpressionStatement a;"],
    );
    assert_js(
      &format!("a;{line_break}/*1*/ b;"),
      &["/*1*/ before ExpressionStatement b;"],
    );
  }
}

#[test]
fn falls_back_to_the_enclosing_node() {
  // 规则 5。
  assert_js("/*1*/", &["/*1*/ inside Program /*1*/"]);
  assert_js("f(/*1*/);", &["/*1*/ after Identifier f"]);
  for source in [
    "{ /*1*/ }",
    "[/*1*/];",
    "({ /*1*/ });",
    "(function (/*1*/) {});",
    "(class { /*1*/ });",
    "(() => { /*1*/ });",
  ] {
    let arena = Bump::new();
    let ast = parse(source, &arena, options(Language::JavaScript));
    assert!(places(&ast)[0].starts_with("/*1*/ inside "), "{source:?}");
  }
  // 没有子节点的节点
  assert_places(
    "import /*1*/ . /*2*/ meta;",
    options(Language::JavaScript).with_source_type(SourceType::Module),
    &[
      "/*1*/ inside ImportMeta import /*1*/ . /*2*/ meta",
      "/*2*/ inside ImportMeta import /*1*/ . /*2*/ meta",
    ],
  );
  // §12.5 Hashbang 不算注释，其中的花括号也没有影响。
  assert_js("#!/bin/{}\n//1\na;", &["//1 above ExpressionStatement a;"]);
  // §B.1.1 的 HTML 风格注释
  assert_places(
    "a; <!--1\n--> 2\nb;",
    options(Language::JavaScript),
    &[
      "<!--1 after ExpressionStatement a;",
      "--> 2 above ExpressionStatement b;",
    ],
  );
}

#[test]
fn braces_separate_their_two_sides() {
  let source = "function f(a) /*1*/ { //2\nb; }";
  assert_js(
    source,
    &[
      "/*1*/ after Identifier a",
      "//2 above ExpressionStatement b;",
    ],
  );
  let source = "function f(a) { /*1*/ }";
  assert_js(
    source,
    &[&format!("/*1*/ inside FunctionDeclaration {source}")],
  );
  // 没有名称与参数时，`{` 之前的注释也在函数之内，不附到函数体的语句上。
  assert_js(
    "(function () /*1*/ { /*2*/ a; });",
    &[
      "/*1*/ inside FunctionExpression function () /*1*/ { /*2*/ a; }",
      "/*2*/ before ExpressionStatement a;",
    ],
  );
  let source = "class A extends B /*1*/ { //2\n}";
  assert_js(
    source,
    &[
      "/*1*/ after Identifier B",
      &format!("//2 inside ClassDeclaration {source}"),
    ],
  );
  assert_js(
    "class A { //1\n a() { //2\n } //3\n b; }",
    &[
      "//1 above MethodDefinition a() { //2\n }",
      "//2 inside FunctionExpression () { //2\n }",
      "//3 after MethodDefinition a() { //2\n }",
    ],
  );
  assert_js(
    "switch (a) /*1*/ { //2\n case b: }",
    &["/*1*/ after Identifier a", "//2 above SwitchCase case b:"],
  );
  let source = "switch (a) { /*1*/ }";
  assert_js(source, &[&format!("/*1*/ inside SwitchStatement {source}")]);

  let module = |source: &str, expected: &[&str]| {
    for language in [Language::JavaScript, Language::TypeScript] {
      assert_places(
        source,
        options(language).with_source_type(SourceType::Module),
        expected,
      );
    }
  };
  module(
    "import a, { //1\n b /*2*/ } from 'c';",
    &[
      "//1 above ImportSpecifier b",
      "/*2*/ after ImportSpecifier b",
    ],
  );
  let source = "import a, { /*1*/ } from /*2*/ 'c';";
  module(
    source,
    &[
      &format!("/*1*/ inside ImportDeclaration {source}"),
      "/*2*/ before StringLiteral 'c'",
    ],
  );
  let source = "export { /*1*/ };";
  module(
    source,
    &[&format!("/*1*/ inside ExportNamedDeclaration {source}")],
  );
}

#[test]
fn a_closing_parenthesis_keeps_comments_inside() {
  assert_js(
    "if (a /*1*/) /*2*/ b;",
    &[
      "/*1*/ after Identifier a",
      "/*2*/ before ExpressionStatement b;",
    ],
  );
  assert_js(
    "(a, b /*1*/) /*2*/ => /*3*/ c;",
    &[
      "/*1*/ after Identifier b",
      "/*2*/ before Identifier c",
      "/*3*/ before Identifier c",
    ],
  );
  // 前面没有节点时仍附到 `)` 之后。
  assert_js(
    "for (; ; /*1*/) a;",
    &["/*1*/ before ExpressionStatement a;"],
  );
  assert_ts(
    "function f(/*1*/): A { } type B = (a: C /*2*/) => D;",
    &[
      "/*1*/ after Identifier f",
      "/*2*/ after AnnotatedBinding a: C",
    ],
  );
}

#[test]
fn typescript_nodes() {
  let source = "interface A<T> /*1*/ { //2\n}";
  assert_ts(
    source,
    &[
      "/*1*/ after TypeParameterList <T>",
      &format!("//2 inside InterfaceDeclaration {source}"),
    ],
  );
  assert_ts(
    "interface A { //1\n a: B; //2\n c(): D }",
    &[
      "//1 above PropertySignature a: B;",
      "//2 after PropertySignature a: B;",
    ],
  );
  assert_ts(
    "enum A { //1\n B, //2\n C }",
    &["//1 above EnumMember B", "//2 after EnumMember B"],
  );
  let source = "namespace A { /*1*/ }";
  assert_ts(source, &["/*1*/ inside ModuleBlock { /*1*/ }"]);
  // 带注解的绑定外面有一层 AnnotatedBinding；签名节点不在字段中，也按源码顺序参与。
  assert_ts(
    "function f</*1*/ T>(/*2*/ a /*3*/ : /*4*/ T /*5*/): /*6*/ T { return a; }",
    &[
      "/*1*/ before TypeParameter T",
      "/*2*/ before AnnotatedBinding a /*3*/ : /*4*/ T",
      "/*3*/ before TypeReference T",
      "/*4*/ before TypeReference T",
      "/*5*/ after AnnotatedBinding a /*3*/ : /*4*/ T",
      "/*6*/ before TypeReference T",
    ],
  );
}

#[test]
fn templates_and_holes() {
  assert_js(
    "`/*x*/${a /*1*/}/*y*/${/*2*/ b}${//3\nc //4\n}`;",
    &[
      "/*1*/ after Identifier a",
      "/*2*/ before Identifier b",
      "//3 above Identifier c",
      "//4 after Identifier c",
    ],
  );
  assert_ts(
    "type A = `${B /*1*/}${/*2*/ C}`;",
    &[
      "/*1*/ after TypeReference B",
      "/*2*/ before TypeReference C",
    ],
  );
  // 空位（ES2026 §13.2.4 Elision）没有原文，看它两边的元素。
  assert_js(
    "[a, /*1*/, b]; [/*2*/, ,]; [, c, /*3*/,];",
    &[
      "/*1*/ before Identifier b",
      "/*2*/ inside ArrayExpression [/*2*/, ,]",
      "/*3*/ after Identifier c",
    ],
  );
}

#[test]
fn comments_in_jsx_stay_out_of_the_text() {
  for language in [Language::Jsx, Language::Tsx] {
    let source = "< /*1*/ ><a/></ /*2*/ >";
    let inside = |comment: &str| format!("{comment} inside JsxFragment {source}");
    assert_places(
      source,
      options(language),
      &[&inside("/*1*/"), &inside("/*2*/")],
    );
    assert_places(
      "<a /*1*/ b /*2*/ = /*3*/ 'c' /*4*/>/*x*/{/*5*/}{/*6*/ d /*7*/}</ /*8*/ a /*9*/>;",
      options(language),
      &[
        "/*1*/ before JsxAttribute b /*2*/ = /*3*/ 'c'",
        "/*2*/ before StringLiteral 'c'",
        "/*3*/ before StringLiteral 'c'",
        "/*4*/ after JsxAttribute b /*2*/ = /*3*/ 'c'",
        "/*5*/ inside JsxExpressionContainer {/*5*/}",
        "/*6*/ before Identifier d",
        "/*7*/ after Identifier d",
        "/*8*/ before JsxIdentifier a",
        "/*9*/ after JsxIdentifier a",
      ],
    );
  }
}

#[test]
fn attaching_only_adds_the_owners() {
  let source = "/* a */ f( /* b */ c, d // e\n); // f";
  let arena = Bump::new();
  let attached = parse(source, &arena, options(Language::TypeScript));
  let collect = options(Language::TypeScript).with_comments(CommentMode::Collect);
  let collected = parse(source, &arena, collect);
  assert_eq!(
    format!("{:?}", attached.tree()),
    format!("{:?}", collected.tree())
  );
  let texts = |ast: &Ast<'_, '_>| -> Vec<_> {
    let comments = ast.comments().iter();
    comments
      .map(|comment| (comment.kind, comment.text, comment.span))
      .collect()
  };
  assert_eq!(texts(&attached), texts(&collected));

  let mut owners = Owners::default();
  traverse(&collected, collected.root(), &mut owners);
  assert_eq!(owners.0, []);
}

#[test]
fn allocates_only_for_comments() {
  let used = |mode: CommentMode| {
    let mut arena = Bump::new();
    let options = options(Language::JavaScript).with_comments(mode);
    parse("f(b);", &arena, options);
    arena.iter_allocated_chunks().map(<[_]>::len).sum::<usize>()
  };
  assert_eq!(used(CommentMode::Attach), used(CommentMode::Collect));
}

#[test]
fn many_comments_take_linear_time() {
  // 每条都扫描到空隙的另一端时，下面每份源码要比较上百亿字节。
  let count = 50_000;
  let blocks = "/**/".repeat(count);
  for (source, position) in [
    (format!("a; {blocks} b;"), CommentPosition::Before),
    (format!("a; {blocks}\nb;"), CommentPosition::After),
    (format!("a;\n{blocks}\nb;"), CommentPosition::Before),
    (
      format!("a;{}b;", "//\n".repeat(count)),
      CommentPosition::Before,
    ),
    (
      format!("function f(a) {{ {blocks} }}"),
      CommentPosition::Inside,
    ),
  ] {
    let arena = Bump::new();
    let ast = parse(&source, &arena, options(Language::JavaScript));
    assert_eq!(ast.comments().len(), count);
    let last = ast.comments()[count - 1];
    assert_eq!(last.position, position, "{:?}", &source[..20]);
  }
  // 深的左结合链
  let source = format!("a{} /*1*/;", " + /**/ a".repeat(count));
  let arena = Bump::new();
  let ast = parse(&source, &arena, options(Language::JavaScript));
  assert_eq!(ast.comments()[count].position, CommentPosition::After);
}

/// `id` 的注释内容。
fn texts<'a>(ast: &'a Ast<'_, '_>, id: NodeId) -> Vec<&'a str> {
  let texts: Vec<&str> = ast
    .comments_of(id)
    .map(|comment| ast.text(comment.text))
    .collect();
  assert_eq!(ast.has_comments(id), !texts.is_empty());
  texts
}

fn statements(ast: &Ast<'_, '_>) -> Vec<NodeId> {
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    panic!("the root is a Program")
  };
  ast.children(statements).to_vec()
}

fn comment(ast: &mut Ast<'_, '_>, text: &str) -> Comment {
  let text = ast.create_text(text);
  Comment::new(CommentKind::Block, text, CommentPosition::Before)
}

#[test]
fn adds_moves_and_removes_comments() {
  let arena = Bump::new();
  let source = "/*1*/ a; //2\n/*3*/ b; //4\nc;";
  let mut ast = parse(source, &arena, options(Language::JavaScript));
  let [a, b, c] = statements(&ast)[..] else {
    panic!("there are three statements")
  };
  assert_eq!(texts(&ast, a), ["1", "2"]);
  assert_eq!(texts(&ast, b), ["3", "4"]);
  assert_eq!(texts(&ast, c), [""; 0]);

  // 加入的排在源码中的之后，`span` 为空，其余不变。
  let mut added = comment(&mut ast, "5").on_same_line();
  added.span = Span { start: 0, end: 5 };
  ast.add_comment(a, added);
  added.span = Span { start: 0, end: 0 };
  assert_eq!(ast.comments_of(a).last(), Some(&added));
  let sixth = comment(&mut ast, "6");
  ast.add_comment(b, sixth);
  let seventh = comment(&mut ast, "7");
  ast.add_comment(a, seventh);
  assert_eq!(texts(&ast, a), ["1", "2", "5", "7"]);
  assert_eq!(texts(&ast, b), ["3", "4", "6"]);

  // 合并后仍按源码顺序、加入的顺序排列，方向不影响结果。
  ast.move_comments(b, a);
  assert_eq!(texts(&ast, a), ["1", "2", "3", "4", "5", "6", "7"]);
  assert_eq!(texts(&ast, b), [""; 0]);
  ast.move_comments(b, a);
  ast.move_comments(a, a);
  assert_eq!(texts(&ast, a).len(), 7);
  ast.move_comments(a, c);
  assert_eq!(texts(&ast, a), [""; 0]);
  assert_eq!(texts(&ast, c), ["1", "2", "3", "4", "5", "6", "7"]);

  ast.remove_comments(c);
  assert_eq!(texts(&ast, c), [""; 0]);
  ast.remove_comments(c);
  let eighth = comment(&mut ast, "8");
  ast.add_comment(c, eighth);
  assert_eq!(texts(&ast, c), ["8"]);
  // 源码中的注释仍然都在。
  assert_eq!(ast.comments().len(), 4);
}

#[test]
fn merges_in_order() {
  // 四条注释分给 `a` 与 `b` 的每种分法，两个方向都合并一次。
  for assignment in 0_u32..16 {
    for swap in [false, true] {
      let arena = Bump::new();
      let options = options(Language::JavaScript).with_comments(CommentMode::None);
      let mut ast = parse("a; b;", &arena, options);
      let [a, b] = statements(&ast)[..] else {
        panic!("there are two statements")
      };
      for (at, text) in ["1", "2", "3", "4"].into_iter().enumerate() {
        let added = comment(&mut ast, text);
        let owner = if assignment >> at & 1 == 0 { a } else { b };
        ast.add_comment(owner, added);
      }
      let (from, to) = if swap { (a, b) } else { (b, a) };
      ast.move_comments(from, to);
      assert_eq!(texts(&ast, to), ["1", "2", "3", "4"], "{assignment:04b}");
      assert_eq!(texts(&ast, from), [""; 0], "{assignment:04b}");
      // 合并后还能继续追加。
      let fifth = comment(&mut ast, "5");
      ast.add_comment(to, fifth);
      assert_eq!(texts(&ast, to), ["1", "2", "3", "4", "5"]);
    }
  }
}

#[test]
fn editing_the_tree_leaves_comments_on_the_old_node() {
  /// 把每条语句换成空语句。
  struct Replace {
    keep_comments: bool,
  }
  impl VisitorMut for Replace {
    fn exit(&mut self, id: NodeId, data: NodeData, ctx: &mut ContextMut<'_, '_, '_>) {
      if let NodeData::ExpressionStatement { .. } = data {
        let empty = ctx
          .ast_mut()
          .create_node(NodeData::EmptyStatement, Span { start: 0, end: 0 });
        if self.keep_comments {
          ctx.ast_mut().move_comments(id, empty);
        }
        ctx.replace(empty).expect("a statement has a parent");
      }
    }
  }
  for keep_comments in [false, true] {
    let arena = Bump::new();
    let mut ast = parse("/*1*/ a; //2\nb;", &arena, options(Language::JavaScript));
    let old = statements(&ast)[0];
    let root = ast.root();
    traverse_mut(&mut ast, root, &mut Replace { keep_comments });
    let new = statements(&ast)[0];
    let (has, has_not) = if keep_comments {
      (new, old)
    } else {
      (old, new)
    };
    assert_eq!(texts(&ast, has), ["1", "2"]);
    assert_eq!(texts(&ast, has_not), [""; 0]);
  }
}

#[test]
#[should_panic(expected = "does not belong to this AST")]
fn rejects_foreign_nodes() {
  let arena = Bump::new();
  let large = parse("a; b; c;", &arena, options(Language::JavaScript));
  let small = parse("", &arena, options(Language::JavaScript));
  let _ = small.has_comments(large.root());
}
