//! 出错后按成员恢复，以及到源码末尾仍缺少的 `}`。
//!
//! 标记的含义与预期的来源同 `recovery`：这些是本解析器自己的约定。

use super::recovery::{assert_recovers, assert_statements, module, script};
use crate::ParseErrorKind::{
  self, EnumMemberSeparator, ExpectedExpression, ExpectedMemberSeparator, ExpectedPropertyName,
  ExpectedType, InvalidCharacter, InvalidModifier, UndeclaredExport, UndeclaredPrivateName,
  UnterminatedFunctionBody,
};
use crate::{
  Language, ParseError, ParseOptions, Proposals, TokenKind, parse_with_options, semantic, syntax,
};
use bumpalo::Bump;

const fn unexpected(expected: TokenKind, found: TokenKind) -> ParseErrorKind {
  ParseErrorKind::UnexpectedToken { expected, found }
}

const MISSING_BRACE: ParseErrorKind = unexpected(TokenKind::RBrace, TokenKind::Eof);
/// class 缺少 `}`，后面紧跟另一个 class 声明。
const NEXT_CLASS: ParseErrorKind = missing_brace_before(TokenKind::Class);

/// 列表缺少 `}`，后面紧跟以 `found` 开头的声明。
const fn missing_brace_before(found: TokenKind) -> ParseErrorKind {
  unexpected(TokenKind::RBrace, found)
}

/// 源码末尾缺少 `closers`：只有 `kind` 一条诊断，位于源码末尾；语法树与补上 `closers` 后照常解析的
/// 相同，只是没有闭合的节点结束于源码末尾。
fn assert_closes(source: &str, closers: &str, options: ParseOptions, kind: ParseErrorKind) {
  let arena = Bump::new();
  let recovered = syntax::parse_recovering(source, &arena, options);
  let offset = u32::try_from(source.len()).unwrap();
  assert_eq!(
    recovered.diagnostics,
    [ParseError { kind, offset }],
    "{source:?}"
  );
  let closed = format!("{source}{closers}");
  let reference = syntax::parse(&closed, &arena, options)
    .unwrap_or_else(|error| panic!("{closed:?}: {}", error.display_with(&closed)));
  assert_eq!(
    format!("{:#?}", recovered.parsed.ast().tree()),
    clamp_ends(&format!("{:#?}", reference.ast().tree()), source.len()),
    "{source:?}"
  );
  semantic::analyze(&recovered.parsed, semantic::AnalyzeOptions::default())
    .unwrap_or_else(|error| panic!("{source:?}: {}", error.display_with(source)));
}

/// 调试树 `tree` 中超过 `end` 的节点终点换成 `end`。
fn clamp_ends(tree: &str, end: usize) -> String {
  tree
    .lines()
    .map(|line| match line.split_once("span: ") {
      Some((indent, span)) => {
        let (start, node_end) = span.trim_end_matches(',').split_once("..").unwrap();
        let node_end = end.min(node_end.parse().unwrap());
        format!("{indent}span: {start}..{node_end},")
      }
      None => line.to_owned(),
    })
    .collect::<Vec<_>>()
    .join("\n")
}

#[test]
fn class_members_recover_separately() {
  let js = script(Language::JavaScript);
  for (marked, kinds) in [
    // 到成员末尾的 `;` 为止，没有闭合的括号也不越过它
    ("class A { a; «b = ‸;» c() {} }", &[ExpectedExpression][..]),
    (
      "class A { «a = [1, 2‸;» b() {} }",
      &[unexpected(TokenKind::RBracket, TokenKind::Semi)],
    ),
    // 方法体的 `}` 之后不必换行
    (
      "class A { «a(b ‸c) { d; }» e() {} «[‸]() {}» static f = 1 }",
      &[
        unexpected(TokenKind::RParen, TokenKind::Ident),
        ExpectedExpression,
      ],
    ),
    // 没有 `;` 时到能开始成员的下一行
    (
      "class A {\n  «a = {b: 1, c: ‸}»\n  static d\n}",
      &[ExpectedExpression],
    ),
    // class 表达式，以及 class 之后的语句
    ("a = class { «b = ‸;» c }; d;", &[ExpectedExpression]),
  ] {
    assert_recovers(marked, js, kinds);
  }
  // 能延续上一行初始值的 token 不开始成员
  assert_recovers(
    "class A {\n  «a = ‸;»\n  b\n  «c = ()\n  ‸[d]\n  * e»\n  f\n}",
    js,
    &[
      ExpectedExpression,
      unexpected(TokenKind::Arrow, TokenKind::LBracket),
    ],
  );
}

#[test]
fn a_dropped_class_member_leaves_no_trace() {
  let js = script(Language::JavaScript);
  // 丢弃的 constructor 不算
  assert_recovers(
    "class A { «constructor(a ‸b) {}» constructor() {} }",
    js,
    &[unexpected(TokenKind::RParen, TokenKind::Ident)],
  );
  // 私有名称的声明可能就在丢弃的成员中，不报告没有声明；下一个 class 不受影响
  assert_statements(
    "class A { #a = ‸; b() { this.#a } }\nclass B { c() { this.‸#a } }",
    js,
    &[ExpectedExpression, UndeclaredPrivateName],
    &[
      "class A { #a = ; b() { this.#a } }",
      "class B { c() { this.#a } }",
    ],
  );
  // 内层 class 丢弃的成员同样可能是外层引用的声明
  assert_statements(
    "class A { a() { class B { #b = ‸; } this.#b } }",
    js,
    &[ExpectedExpression],
    &["class A { a() { class B { #b = ; } this.#b } }"],
  );
  // 成员与顶层的声明无关
  assert_statements(
    "class A { a = ‸; }\nexport { ‸b };",
    module(Language::JavaScript),
    &[ExpectedExpression, UndeclaredExport],
    &["class A { a = ; }", "export { b };"],
  );
}

#[test]
fn type_members_recover_separately() {
  let ts = script(Language::TypeScript);
  for (marked, kinds) in [
    ("interface A { «a: »‸}\nb;", &[ExpectedType][..]),
    ("interface A { a: b; «c: ‸;» d(): e }", &[ExpectedType]),
    // `,` 只在括号与类型实参之外分隔成员，`;` 总是
    ("type A = { «a(b: ‸, c): d,» e: f };", &[ExpectedType]),
    ("type A = { «a: B<‸, c>,» d: e };", &[ExpectedType]),
    ("type A = { «a: B<c, ‸;» d: e };", &[ExpectedType]),
    // 没有分隔符时到能开始成员的下一行
    (
      "interface A {\n  «a: ‸= 1»\n  [b: string]: c\n  «d: ‸= 1»\n  (): e\n}",
      &[ExpectedType, ExpectedType],
    ),
    // 类型字面量中的成员，外层的声明留下
    ("let a: { «b: ‸;» c: d } = e;", &[ExpectedType]),
  ] {
    assert_recovers(marked, ts, kinds);
  }
  // 只缺少分隔符时成员都留下
  assert_statements(
    "type A = { a: b ‸c: d };\ne;",
    ts,
    &[ExpectedMemberSeparator],
    &["type A = { a: b c: d };", "e;"],
  );
}

#[test]
fn enum_members_recover_separately() {
  let ts = script(Language::TypeScript);
  for (marked, kinds) in [
    ("enum A { a, «b = ‸,» c = 1 }", &[ExpectedExpression][..]),
    ("enum A { «‸= 1,» b }", &[ExpectedPropertyName]),
    (
      "enum A {\n  «a = (1 ‸2)»\n  b,\n}",
      &[unexpected(TokenKind::RParen, TokenKind::Number)],
    ),
  ] {
    assert_recovers(marked, ts, kinds);
  }
  // 只缺少 `,` 时成员都留下，写成 `;` 的只报告一次
  assert_statements(
    "enum A { a‸; b ‸c }\nd;",
    ts,
    &[EnumMemberSeparator; 2],
    &["enum A { a; b c }", "d;"],
  );
}

#[test]
fn missing_braces_close_at_the_end() {
  let js = script(Language::JavaScript);
  let ts = script(Language::TypeScript);
  for (source, closers, options, kind) in [
    ("{ a;", "}", js, MISSING_BRACE),
    ("{ { a; } b;", "}", js, MISSING_BRACE),
    ("function f() { a;", "}", js, UnterminatedFunctionBody),
    ("function f() {", "}", js, UnterminatedFunctionBody),
    ("class A { a;", "}", js, MISSING_BRACE),
    ("class A { static { a;", "}}", js, MISSING_BRACE),
    ("switch (a) { case 1: b;", "}", js, MISSING_BRACE),
    (
      "switch (a) {",
      "}",
      js,
      unexpected(TokenKind::Case, TokenKind::Eof),
    ),
    ("try { a; } finally { b;", "}", js, MISSING_BRACE),
    ("namespace N { a;", "}", ts, MISSING_BRACE),
    ("interface A { a: b;", "}", ts, MISSING_BRACE),
    ("let a: { b: c", "}", ts, MISSING_BRACE),
    ("enum A { a,", "}", ts, ExpectedPropertyName),
    // 各层都缺少时只报告一次
    ("class A { b() { if (c) { d;", "}}}", js, MISSING_BRACE),
  ] {
    assert_closes(source, closers, options, kind);
  }
}

/// 列表缺少 `}` 时，包住它的 `)`、`]` 与对象的 `}` 也不会出现。整个文件包在一个函数表达式中很常见，
/// 不能因此丢弃整个文件。
#[test]
fn enclosing_brackets_close_with_the_list() {
  let js = script(Language::JavaScript);
  for (source, closers) in [
    ("(function () { a;", "})"),
    ("a(1, () => { b;", "})"),
    ("a = [b, class { c;", "}]"),
    ("a = { b() { c;", "}}"),
    ("a[function () { b;", "}]"),
  ] {
    let kind = if source.contains("class") {
      MISSING_BRACE
    } else {
      UnterminatedFunctionBody
    };
    assert_closes(source, closers, js, kind);
  }
  // 只缺少 `)` 时仍丢弃语句
  assert_recovers(
    "a; «b(c‸»",
    js,
    &[unexpected(TokenKind::RParen, TokenKind::Eof)],
  );
}

#[test]
fn an_unclosed_list_hides_later_declarations() {
  // 之后的声明算进了没有闭合的列表，不报告没有声明
  assert_statements(
    "export { a };\nfunction f() { b;\nlet a;\n‸",
    module(Language::JavaScript),
    &[UnterminatedFunctionBody],
    &["export { a };", "function f() { b;\nlet a;"],
  );
  assert_statements(
    "class A { a() { this.#b;\n‸#b;\n‸",
    script(Language::JavaScript),
    &[
      ParseErrorKind::UnexpectedPrivateName,
      UnterminatedFunctionBody,
    ],
    &["class A { a() { this.#b;\n#b;"],
  );
}

/// class 声明缺少 `}`、后面紧跟另一个 class 声明时，在它之前结束，同 tsc（parser.go
/// `abortParsingListOrMoveToNextToken`，基线 `parserErrorRecovery_ClassElement1.errors.txt` 只有一条
/// TS1068）。
#[test]
fn a_class_ends_before_the_next_class() {
  for language in [Language::JavaScript, Language::TypeScript] {
    let options = script(language);
    for (marked, statements) in [
      (
        "class C {\n  a;\n‸class D { b; }\nc;",
        &["class C {\n  a;", "class D { b; }", "c;"][..],
      ),
      ("class C {\n‸class D {}", &["class C {", "class D {}"]),
      (
        "class C { a() {} }\nclass D { b() {}\n‸class E extends C { c() {} }",
        &[
          "class C { a() {} }",
          "class D { b() {}",
          "class E extends C { c() {} }",
        ],
      ),
      // 包住它们的函数照常闭合
      (
        "(function () { class C { a;\n‸class D { b; } })();\nc;",
        &["(function () { class C { a;\nclass D { b; } })();", "c;"],
      ),
    ] {
      assert_statements(marked, options, &[NEXT_CLASS], statements);
    }
    // 每个 class 各报告一次
    assert_statements(
      "class C { a;\n‸class D { b;\n‸class E { c; }",
      options,
      &[NEXT_CLASS; 2],
      &["class C { a;", "class D { b;", "class E { c; }"],
    );
    assert_statements(
      "class C { a;\n‸class D { b;‸",
      options,
      &[NEXT_CLASS, MISSING_BRACE],
      &["class C { a;", "class D { b;"],
    );
  }
}

#[test]
fn a_class_ending_early_may_miss_declarations() {
  // 提前结束的 class 可能缺少私有名称的声明，下一个 class 不受影响
  assert_statements(
    "class C { a() { this.#a }\n‸class D { b() { this.‸#b } }",
    script(Language::JavaScript),
    &[NEXT_CLASS, UndeclaredPrivateName],
    &["class C { a() { this.#a }", "class D { b() { this.#b } }"],
  );
  // 下一个 class 声明在外层，其余的顶层声明是完整的
  assert_statements(
    "class C { a;\n‸class D {}\nexport { D, ‸E };",
    module(Language::JavaScript),
    &[NEXT_CLASS, UndeclaredExport],
    &["class C { a;", "class D {}", "export { D, E };"],
  );
}

/// `list` 缺少 `}`、后面另起一行跟着 `next` 时，在 `next` 之前结束：只有一条诊断，两个声明都在树中。照常解析
/// 报告的也是这一条。
fn assert_ends_before(list: &str, next: &str, options: ParseOptions, found: TokenKind) {
  let kind = missing_brace_before(found);
  assert_statements(&format!("{list}\n‸{next}"), options, &[kind], &[list, next]);
  let source = format!("{list}\n{next}");
  let error = parse_with_options(&source, &Bump::new(), options)
    .err()
    .unwrap_or_else(|| panic!("{source:?} is accepted"));
  let offset = u32::try_from(list.len() + 1).unwrap();
  assert_eq!(error, ParseError { kind, offset }, "{source:?}");
}

/// class、接口与枚举缺少 `}`、后面紧跟另一个声明时，在它之前结束。tsc 对 class 与接口多数也是这样（parser.go
/// `scanClassMemberStart`、`scanTypeMemberStart`，基线 `parserErrorRecovery_ClassElement2.errors.txt`、
/// `classBodyWithStatements.errors.txt`）；装饰器、`export const`、`export *` 与枚举中的声明在 tsc 中算作成员，
/// 这里同样结束。
#[test]
fn a_list_ends_before_the_next_declaration() {
  use TokenKind::{At, Class, Const, Enum, Export, Function, Ident, Import, Var};
  let ts = module(Language::TypeScript);
  let js = module(Language::JavaScript).with_proposals(Proposals::DECORATORS);
  let shared = [
    ("class D { b; }", Class),
    ("export class D { b; }", Export),
    ("export default class { b; }", Export),
    ("export default a;", Export),
    ("export const a = 1;", Export),
    ("export function a() { b; }", Export),
    ("export async function a() { b; }", Export),
    ("export * from 'a';", Export),
    ("export { C as a };", Export),
    ("import a from 'a';", Import),
    ("import { a } from 'a';", Import),
    ("import * as a from 'a';", Import),
    ("import 'a';", Import),
    ("function a() { b; }", Function),
    ("function* a() { b; }", Function),
    ("async function a() { b; }", Ident),
    ("var a = 1;", Var),
    ("var [a] = b;", Var),
    ("let a = 1;", Ident),
    ("const a = 1;", Const),
    ("const { a } = b;", Const),
    ("@a class D { b; }", At),
    ("@a.b\nclass D { b; }", At),
    ("@a({ b: [c()] })\n@d()\nexport class D { b; }", At),
    ("export @a class D { b; }", Export),
  ];
  let typescript = [
    ("abstract class D { b; }", Ident),
    ("declare class D { b; }", Ident),
    ("export abstract class D { b; }", Export),
    ("export declare class D { b; }", Export),
    ("export default abstract class { b; }", Export),
    ("@a() abstract class D { b; }", At),
    ("interface D { b: c }", Ident),
    ("interface D<T> { b: T }", Ident),
    ("interface D extends E { b: c }", Ident),
    ("declare interface D { b: c }", Ident),
    ("export interface D { b: c }", Export),
    ("enum D { b }", Enum),
    ("const enum D { b }", Const),
    ("declare enum D { b }", Ident),
    ("export const enum D { b }", Export),
    ("namespace D { b; }", Ident),
    ("module D.E { b; }", Ident),
    ("declare module 'a' { let b: c; }", Ident),
    ("export namespace D { b; }", Export),
    ("type D = b;", Ident),
    ("type D<T> = T;", Ident),
    ("export type D = b;", Export),
    ("export type { a } from 'a';", Export),
    ("export type * from 'a';", Export),
    ("declare function a(): b;", Ident),
    ("declare let a: b;", Ident),
    ("import a = b.c;", Import),
  ];
  for (next, found) in shared {
    assert_ends_before("class C {\n  a() {}", next, js, found);
  }
  for (next, found) in shared.into_iter().chain(typescript) {
    for list in [
      "class C {\n  a() {}",
      "interface C {\n  a: b;",
      "enum C {\n  a,",
    ] {
      assert_ends_before(list, next, ts, found);
    }
  }
  // 只有 `function`、`var` 等要求顶格，见 `misplaced_keywords_keep_the_members`
  for (next, found) in [
    ("  export class D { b; }", Export),
    ("  interface D { b: c }", Ident),
    ("  @a() class D { b; }", At),
  ] {
    assert_statements(
      &next.replacen("  ", "class C { a() {}\n  ‸", 1),
      ts,
      &[missing_brace_before(found)],
      &["class C { a() {}", next.trim_start()],
    );
  }
}

#[test]
fn unclosed_lists_end_where_they_are_nested() {
  let ts = module(Language::TypeScript);
  // 基线 `parserErrorRecovery_ClassElement2.errors.txt`：外层照常闭合
  assert_statements(
    "namespace M {\n  class C {\n\n  ‸enum E {\n  }\n}\na;",
    ts,
    &[missing_brace_before(TokenKind::Enum)],
    &["namespace M {\n  class C {\n\n  enum E {\n  }\n}", "a;"],
  );
  // 方法体中漏写的 `}` 使之后的 `}` 依次错位，最后缺少的是 class 的
  assert_statements(
    "export class C {\n  a() {\n    if (b) {\n      c();\n  }\n}\n‸export class D { e; }",
    ts,
    &[missing_brace_before(TokenKind::Export)],
    &[
      "export class C {\n  a() {\n    if (b) {\n      c();\n  }\n}",
      "export class D { e; }",
    ],
  );
  // 各自报告一次
  assert_statements(
    "class C { a;\n‸interface D { b: c;\n‸enum E { d,\n‸function f() {}",
    ts,
    &[
      missing_brace_before(TokenKind::Ident),
      missing_brace_before(TokenKind::Enum),
      missing_brace_before(TokenKind::Function),
    ],
    &[
      "class C { a;",
      "interface D { b: c;",
      "enum E { d,",
      "function f() {}",
    ],
  );
  // 最后一个成员也有错误
  assert_statements(
    "class C {\n  a = ‸;\n‸export class D { b; }",
    ts,
    &[ExpectedExpression, missing_brace_before(TokenKind::Export)],
    &["class C {\n  a = ;", "export class D { b; }"],
  );
  // 枚举的最后一个成员之后没有 `,`：同一位置只留先报告的一条
  assert_statements(
    "enum C { a\n‸class D { b; }",
    ts,
    &[EnumMemberSeparator],
    &["enum C { a", "class D { b; }"],
  );
}

/// 误写在成员之前的关键字：前面并不缺少 `}`，只报告一处，成员都留下。基线
/// `classBodyWithStatements.errors.txt` 中 tsc 在这里结束 class，并在末尾的 `}` 处再报 TS1128。
#[test]
fn misplaced_keywords_keep_the_members() {
  let js = script(Language::JavaScript);
  let ts = script(Language::TypeScript);
  for options in [js, ts] {
    for source in [
      "class C {\n  function ‸a() {}\n  b() {}\n}",
      "class C {\n  var ‸a = 1;\n  b() {}\n}",
      "class C {\n  let ‸a = 1;\n  b() {}\n}",
      "class C { function ‸a() {} b() {} }",
    ] {
      let kept = source.replace('‸', "");
      assert_statements(
        &format!("{source}\nc;"),
        options,
        &[unexpected(TokenKind::Semi, TokenKind::Ident)],
        &[&kept, "c;"],
      );
    }
  }
  for (source, kind) in [
    ("class C {\n  ‸const a = 1;\n  b() {}\n}", InvalidModifier),
    (
      "interface C {\n  function ‸a(): b;\n  c: d\n}",
      ExpectedMemberSeparator,
    ),
    // 只是漏写了 `:`
    (
      "class C {\ntype ‸string;\nb;\n}",
      unexpected(TokenKind::Semi, TokenKind::Ident),
    ),
    (
      "interface C {\ninterface ‸string;\nb: c;\n}",
      ExpectedMemberSeparator,
    ),
  ] {
    let kept = source.replace('‸', "");
    assert_statements(&format!("{source}\nc;"), ts, &[kind], &[&kept, "c;"]);
  }
}

/// 名称与声明的关键字相同的成员在带恢复时也不结束列表。
#[test]
fn members_named_like_declarations_stay() {
  for (members, language) in [
    (
      "class\nD\nexport\nclass\nfunction\na\nvar\nb\nlet\nc\nimport\nd\n",
      Language::JavaScript,
    ),
    (
      "export = 1; import() {} function() {} async function() {} get class() {} static function = 1; ",
      Language::JavaScript,
    ),
    (
      "type: T; type?: T; interface<T>() {} enum!: T; declare class; declare\ntype\nD\n",
      Language::TypeScript,
    ),
    (
      "@a class: T; @a() export; @a({}) function() {} namespace = 1; module() {} abstract\nclass\nD\n",
      Language::TypeScript,
    ),
  ] {
    assert_recovers(
      &format!("class C {{\n{members}«z = ‸;» y }}\nx;"),
      script(language),
      &[ExpectedExpression],
    );
  }
  assert_recovers(
    "interface C {\nclass: T; type?: T; function(): T; enum<T>(): T; export; class\nD\nvar\na\n«z: ‸;» y }\nx;",
    script(Language::TypeScript),
    &[ExpectedType],
  );
  assert_recovers(
    "enum C {\nclass, type = 1, function,\nexport, interface,\n«z = ‸,» y }\nx;",
    script(Language::TypeScript),
    &[ExpectedExpression],
  );
}

/// class 表达式与类型字面量不提前结束：外层的 `)`、`>` 会随之缺少，丢弃整条语句。
#[test]
fn class_expressions_and_type_literals_do_not_end_early() {
  let arena = Bump::new();
  let ts = module(Language::TypeScript);
  for source in [
    "a(class { b;\nexport class D { c; }",
    "let a: Array<{ b: c;\nexport class D { c; }",
  ] {
    let recovered = syntax::parse_recovering(source, &arena, ts);
    let export = source.find("export").unwrap();
    assert!(
      recovered
        .diagnostics
        .iter()
        .all(|error| error.kind != missing_brace_before(TokenKind::Export)),
      "{source:?}: {:?}",
      recovered.diagnostics
    );
    assert!(
      recovered
        .diagnostics
        .iter()
        .any(|error| error.offset as usize == export),
      "{source:?}: {:?}",
      recovered.diagnostics
    );
  }
}

/// class 声明写在另一个 class 里面时，单看这里与缺少 `}` 无法区分，同 tsc 一样多出一个 `}`（基线
/// `nestedClassDeclaration.errors.txt` 的 TS1128）。
#[test]
fn a_nested_class_declaration_ends_the_outer_class() {
  assert_statements(
    "class C { a; ‸class D { b; }\n‸}\nc;",
    script(Language::JavaScript),
    &[NEXT_CLASS, unexpected(TokenKind::Eof, TokenKind::RBrace)],
    &["class C { a;", "class D { b; }", "c;"],
  );
}

/// `}`、`;` 之后的词法错误属于下一项。
#[test]
fn a_lexical_error_after_a_brace_keeps_the_list() {
  let js = script(Language::JavaScript);
  let hash = InvalidCharacter { character: '#' };
  for (marked, kind) in [
    ("function f() { a; } «‸#»\nb;", hash),
    ("{ a; } «‸#»\nb;", hash),
    ("class A { a() {} «‸#;» b; }", hash),
    ("class A { a; «‸#;» b }", hash),
    ("switch (a) { case 1: b } «‸#»\nc;", hash),
  ] {
    assert_recovers(marked, js, &[kind]);
  }
  assert_recovers(
    "interface A { a; } «‸#»\nb;",
    script(Language::TypeScript),
    &[hash],
  );
}
