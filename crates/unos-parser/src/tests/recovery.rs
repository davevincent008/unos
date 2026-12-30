//! 出错后继续解析：[`syntax::parse_recovering`] 的诊断与留下的语法树。
//!
//! 用例在源码中标出预期：`‸` 是一条诊断的位置，`«…»` 是整个丢弃的部分。留下的语法树应与把丢弃的部分
//! 换成等长空白后照常解析的相同，位置也相同。
//!
//! 怎样继续解析不在 ECMA-262 的范围内，tsc 与 Yuku 的做法也不同：tsc 用缺失节点占位，Yuku 只在语句列表
//! 与 `switch` 子句处恢复。这里的预期是本解析器自己的约定，见 `parser::recovery`。诊断是否成立仍以各
//! 语法功能的测试为准。只违反早期错误、因此不丢弃的语句见 `early_error_recovery`，按成员恢复与源码末尾缺少的
//! `}` 见 `member_recovery`。

use crate::ParseErrorKind::{
  self, AmbientInitializer, AwaitExpressionAtScriptTopLevel, AwaitExpressionOutsideAsyncFunction,
  DuplicateDefaultClause, DuplicateExport, DuplicateParameter, DuplicatePrivateName,
  ExpectedExpression, ExpectedType, GlobalModuleExportOutsideDeclarationFile,
  MisplacedUniqueSymbol, MissingDeclareModifier, NewlineInStringLiteral, PrivateMethodAssignment,
  Redeclaration, ReservedWordAsIdentifier, ReturnOutsideFunction, StatementInAmbientContext,
  UndeclaredExport, UndeclaredPrivateName, UnterminatedBlockComment, UnterminatedRegExp,
  UnterminatedTemplate, UseStrictWithNonSimpleParameters,
};
use crate::ast::NodeData;
use crate::{
  CommentMode, Language, ParseError, ParseOptions, SourceType, TokenKind, parse_with_options,
  semantic, syntax,
};
use bumpalo::Bump;

pub(super) fn script(language: Language) -> ParseOptions {
  ParseOptions::default().with_language(language)
}

pub(super) fn module(language: Language) -> ParseOptions {
  script(language).with_source_type(SourceType::Module)
}

const fn unexpected(expected: TokenKind, found: TokenKind) -> ParseErrorKind {
  ParseErrorKind::UnexpectedToken { expected, found }
}

/// 带标记的用例。
pub(super) struct Fixture {
  pub(super) source: String,
  /// 丢弃的部分换成空白。
  kept: String,
  pub(super) offsets: Vec<u32>,
}

impl Fixture {
  pub(super) fn new(marked: &str) -> Self {
    let mut fixture = Self {
      source: String::new(),
      kept: String::new(),
      offsets: Vec::new(),
    };
    let mut dropping = false;
    for ch in marked.chars() {
      match ch {
        '‸' => fixture
          .offsets
          .push(fixture.source.len().try_into().unwrap()),
        '«' => dropping = true,
        '»' => dropping = false,
        _ => {
          fixture.source.push(ch);
          if dropping && !ch.is_whitespace() {
            fixture.kept.extend(std::iter::repeat_n(' ', ch.len_utf8()));
          } else {
            fixture.kept.push(ch);
          }
        }
      }
    }
    fixture
  }
}

/// 检查诊断；`marked` 中的 `«…»` 之外就是留下的语法树。
pub(super) fn assert_recovers(marked: &str, options: ParseOptions, kinds: &[ParseErrorKind]) {
  let Fixture {
    source,
    kept,
    offsets,
  } = Fixture::new(marked);
  let arena = Bump::new();
  let recovered = syntax::parse_recovering(&source, &arena, options);
  let expected: Vec<ParseError> = offsets
    .into_iter()
    .zip(kinds.iter().copied())
    .map(|(offset, kind)| ParseError { kind, offset })
    .collect();
  assert_eq!(recovered.diagnostics, expected, "{source:?}");
  assert_eq!(expected.len(), kinds.len(), "{source:?}");
  // `syntax::parse` 不检查作用域，留下的部分可以有重复声明
  let reference = syntax::parse(&kept, &arena, options)
    .unwrap_or_else(|error| panic!("{kept:?}: {}", error.display_with(&kept)));
  assert_eq!(
    format!("{:#?}", recovered.parsed.ast().tree()),
    format!("{:#?}", reference.ast().tree()),
    "{source:?}"
  );
}

/// 检查诊断与留下的顶层语句的原文，用于留下的部分照常解析也有错误时。
pub(super) fn assert_statements(
  marked: &str,
  options: ParseOptions,
  kinds: &[ParseErrorKind],
  statements: &[&str],
) {
  let Fixture {
    source, offsets, ..
  } = Fixture::new(marked);
  let arena = Bump::new();
  let recovered = syntax::parse_recovering(&source, &arena, options);
  let expected: Vec<ParseError> = offsets
    .into_iter()
    .zip(kinds.iter().copied())
    .map(|(offset, kind)| ParseError { kind, offset })
    .collect();
  assert_eq!(recovered.diagnostics, expected, "{source:?}");
  assert_eq!(expected.len(), kinds.len(), "{source:?}");
  let ast = recovered.parsed.ast();
  let NodeData::Program { statements: range } = ast.data(ast.root()) else {
    panic!("the root is a program");
  };
  let actual: Vec<&str> = ast
    .children(range)
    .iter()
    .map(|&statement| ast.source_text(ast.span(statement)))
    .collect();
  assert_eq!(actual, statements, "{source:?}");
}

#[test]
fn valid_sources_have_no_diagnostics() {
  for (source, options) in [
    ("", script(Language::JavaScript)),
    ("let a = 1; a;", script(Language::JavaScript)),
    // 需要按顶层 `await` 重新解析
    ("export {}; await (1);", script(Language::TypeScript)),
    ("a ? (b) : c => d;", script(Language::TypeScript)),
  ] {
    let arena = Bump::new();
    let recovered = syntax::parse_recovering(source, &arena, options);
    assert_eq!(recovered.diagnostics, [], "{source:?}");
    let parsed = parse_with_options(source, &arena, options).unwrap();
    assert_eq!(
      format!("{:?}", recovered.parsed.ast().tree()),
      format!("{:?}", parsed.tree()),
      "{source:?}"
    );
  }
}

#[test]
fn drops_a_broken_statement_and_continues_after_it() {
  let js = script(Language::JavaScript);
  for marked in [
    // 到语句末尾的 `;` 为止
    "a; «let b = ‸;» c;",
    // 没有 `;` 时到能开始语句的下一行
    "«let a = {b: 1, c: ‸}»\nb",
    // 能延续上一行的 token 不开始语句
    "«let a = ‸;»\n(b)",
    // 列表的结束 token 留给列表
    "{ a; «b = »‸} c;",
    "function f() { «let a = ‸;» return 1 }",
    "x = () => { «a = ‸;» b };",
    "x = { m() { «a = ‸;» b } };",
    "class A { m() { «a = ‸;» b } static { «a = ‸;» c } }",
    "if (a) { «b = ‸;» } else { «c = ‸;» d }",
  ] {
    let count = marked.matches('‸').count();
    assert_recovers(marked, js, &vec![ExpectedExpression; count]);
  }
  // 出错的 token 自己开始下一条语句
  assert_recovers("«a =»\n‸var b;", js, &[ReservedWordAsIdentifier]);
  // 顶层多余的 `}`
  assert_recovers(
    "a;\n«‸}»\nb;",
    js,
    &[unexpected(TokenKind::Eof, TokenKind::RBrace)],
  );
}

#[test]
fn skips_nested_brackets_as_a_whole() {
  let js = script(Language::JavaScript);
  // `{` 之内的 `;` 与行首的关键字不是继续的位置
  assert_recovers(
    "«a = {b: ‸, c: function () {\n  let d;\n  return e;\n}};»\nf;",
    js,
    &[ExpectedExpression],
  );
  // 出错时已经在 `{` 之前
  assert_recovers(
    "«if (a ‸{ b;\nlet c; }»\nd;",
    js,
    &[unexpected(TokenKind::RParen, TokenKind::LBrace)],
  );
  // 模板中的 `}` 继续模板，其中的 `;` 不是分隔符
  assert_recovers(
    "«a = `b ${ c ‸d } ; ${ e } ; `;» f;",
    js,
    &[unexpected(TokenKind::RBrace, TokenKind::Ident)],
  );
  // 正则中的括号与引号不是 token
  assert_recovers("«a = ‸= /[(\"]/;» b;", js, &[ExpectedExpression]);
}

#[test]
fn an_unclosed_parenthesis_ends_at_the_next_statement() {
  let js = script(Language::JavaScript);
  // 行首只能开始语句的关键字，它自己就是出错的 token
  assert_recovers(
    "«foo(a, [b,»\n‸const c = 1;",
    js,
    &[ReservedWordAsIdentifier],
  );
  // `;` 之后的行首
  assert_recovers(
    "«foo(a‸;»\nb;",
    js,
    &[unexpected(TokenKind::RParen, TokenKind::Semi)],
  );
}

#[test]
fn continues_after_lexical_errors() {
  let js = script(Language::JavaScript);
  // 字符串没有结束：下一行照常
  assert_recovers("«a = \"b‸»\nc;", js, &[NewlineInStringLiteral]);
  // 错误属于下一条语句，`;` 之前的留下
  assert_recovers("a; «\"b‸»\nc;", js, &[NewlineInStringLiteral]);
  // 字符串中的其余内容不当作代码
  assert_statements(
    "a = \"‸\\u{zz}; b(\"; c;",
    js,
    &[ParseErrorKind::InvalidUnicodeEscape],
    &["c;"],
  );
  // 没有结束的注释与模板延伸到源码末尾
  assert_recovers("a; «‸/* b;\nc;»", js, &[UnterminatedBlockComment]);
  assert_recovers("a; «b = `c ${ d ‸} e;\nf;»", js, &[UnterminatedTemplate]);
  // 源码开头，且跳到字符边界上
  assert_statements(
    "‸\u{20ac}; a;",
    js,
    &[ParseErrorKind::InvalidCharacter {
      character: '\u{20ac}',
    }],
    &[";", "a;"],
  );
}

#[test]
fn a_missing_semicolon_keeps_the_statement() {
  let js = script(Language::JavaScript);
  let semicolon = unexpected(TokenKind::Semi, TokenKind::Ident);
  assert_statements("a ‸b ‸c", js, &[semicolon, semicolon], &["a", "b", "c"]);
  assert_statements("let a = 1 ‸b;", js, &[semicolon], &["let a = 1", "b;"]);
  // 表达式之后多余的 `)` 自成一项，同一位置不重复报告
  assert_statements(
    "a‸); b;",
    js,
    &[unexpected(TokenKind::Semi, TokenKind::RParen)],
    &["a", "b;"],
  );
}

#[test]
fn switch_clauses_recover_separately() {
  let js = script(Language::JavaScript);
  assert_recovers(
    "switch (a) { case 1: b; «case ‸: c;» case 2: «d = ‸;» e; default: f }",
    js,
    &[ExpectedExpression, ExpectedExpression],
  );
  // 子句之外的语句：跳到下一个子句
  assert_recovers(
    "switch (a) { «‸b; c;» case 1: d }",
    js,
    &[unexpected(TokenKind::Case, TokenKind::Ident)],
  );
  // 丢弃的 `default` 不算
  assert_recovers(
    "switch (a) { «default ‸b;» default: c }",
    js,
    &[unexpected(TokenKind::Colon, TokenKind::Ident)],
  );
  // 重复的 `default` 留在树中
  assert_statements(
    "switch (a) { default: b; ‸default: c } d;",
    js,
    &[DuplicateDefaultClause],
    &["switch (a) { default: b; default: c }", "d;"],
  );
}

#[test]
fn a_dropped_statement_leaves_no_trace() {
  let js = script(Language::JavaScript);
  // 其中的声明与标签不影响后面
  assert_recovers("«let a = 1, b = ‸;» let a;", js, &[ExpectedExpression]);
  assert_recovers("a: { «b: c = ‸;» } a: b: c;", js, &[ExpectedExpression]);
  assert_recovers(
    "class A { #a; m() { «this.#b = ‸;» this.#a } }",
    js,
    &[ExpectedExpression],
  );
  // 函数、循环与严格模式的上下文恢复到语句之前
  assert_statements(
    "function f() { \"use strict\"; while (a) { b = ‸; } }\n‸return;\nwith (c) d;",
    js,
    &[ExpectedExpression, ReturnOutsideFunction],
    &[
      "function f() { \"use strict\"; while (a) { b = ; } }",
      "return;",
      "with (c) d;",
    ],
  );
  // 导出的声明可能就在丢弃的语句中，不报告没有声明
  assert_recovers(
    "«let a = ‸;»\nexport { a };",
    module(Language::JavaScript),
    &[ExpectedExpression],
  );
  // 函数中丢弃的语句与顶层的声明无关
  assert_statements(
    "function f() { a = ‸; }\nexport { ‸a };",
    module(Language::JavaScript),
    &[ExpectedExpression, UndeclaredExport],
    &["function f() { a = ; }", "export { a };"],
  );
}

#[test]
fn reports_every_scope_conflict_once() {
  let js = script(Language::JavaScript);
  // var 名穿过两层块，只报告一次
  assert_recovers(
    "let a; { let a; { var ‸a; } var ‸a; let ‸a; } let ‸a;",
    js,
    &[Redeclaration; 4],
  );
  assert_recovers(
    "function f(a) { let ‸a; let b; let ‸b }",
    js,
    &[Redeclaration; 2],
  );
  assert_recovers(
    "try {} catch (a) { let ‸a; let ‸a; var ‸a }",
    js,
    &[Redeclaration; 3],
  );
  // 名单较长时按散列排序
  let names: Vec<String> = (0..40).map(|i| format!("a{i}")).collect();
  let marked = format!("let {};\nlet ‸a7, ‸a3;", names.join(", "));
  assert_recovers(&marked, js, &[Redeclaration; 2]);
  assert_recovers(
    "let a; let ‸a;\nexport { a, a as ‸a, ‸b, ‸b as c, ‸d };\nexport { a as ‸c };",
    module(Language::JavaScript),
    &[
      Redeclaration,
      DuplicateExport,
      UndeclaredExport,
      UndeclaredExport,
      UndeclaredExport,
      DuplicateExport,
    ],
  );
}

#[test]
fn reports_every_private_name_error() {
  assert_statements(
    "class A { #a; ‸#a; get #b() {} set #b(c) {} ‸#b; m() { this.‸#c; this.‸#d; } }\ne;",
    script(Language::JavaScript),
    &[
      DuplicatePrivateName,
      DuplicatePrivateName,
      UndeclaredPrivateName,
      UndeclaredPrivateName,
    ],
    &[
      "class A { #a; #a; get #b() {} set #b(c) {} #b; m() { this.#c; this.#d; } }",
      "e;",
    ],
  );
  assert_statements(
    "class A { #a() {} m() { this.‸#a = 1; this.‸#a = 2; } }",
    script(Language::TypeScript),
    &[PrivateMethodAssignment; 2],
    &["class A { #a() {} m() { this.#a = 1; this.#a = 2; } }"],
  );
}

#[test]
fn strict_directives_report_and_take_effect() {
  assert_statements(
    "function f(‸eval, a, ‸a) { \"use strict\"; ‸with (b) c; }",
    script(Language::JavaScript),
    &[
      ParseErrorKind::RestrictedBindingIdentifier,
      DuplicateParameter,
      ParseErrorKind::WithInStrictMode,
    ],
    &["function f(eval, a, a) { \"use strict\"; with (b) c; }"],
  );
  assert_statements(
    "function f(a = 1) { ‸\"use strict\"; b; }",
    script(Language::JavaScript),
    &[UseStrictWithNonSimpleParameters],
    &["function f(a = 1) { \"use strict\"; b; }"],
  );
}

#[test]
fn speculative_readings_stay_unaffected() {
  let ts = script(Language::TypeScript);
  // 参数、类型实参的错误仍决定读法，函数体中的才恢复
  assert_recovers(
    "x = <T>(a: T) => { «b = ‸;» c };",
    ts,
    &[ExpectedExpression],
  );
  assert_recovers(
    "x = a ? (b) : c => { «d = ‸;» e };",
    ts,
    &[ExpectedExpression],
  );
  assert_recovers(
    "x = async (a): Promise<b> => { «c = ‸;» d };",
    ts,
    &[ExpectedExpression],
  );
  assert_recovers(
    "f<T>(() => { «a = ‸;» b }); g < h > (i);",
    ts,
    &[ExpectedExpression],
  );
  // 泛型箭头函数的函数体在 `?` 分支中先试探一次
  assert_recovers(
    "x = a ? (b) => { «c = ‸;» d } : e;",
    ts,
    &[ExpectedExpression],
  );
  assert_recovers(
    "x = <div>{() => { «a = ‸;» b }}</div>;",
    script(Language::Tsx),
    &[ExpectedExpression],
  );
}

#[test]
fn typescript_statements_recover() {
  let ts = script(Language::TypeScript);
  assert_recovers(
    "«interface A ‸a: b }»\nc;",
    ts,
    &[unexpected(TokenKind::LBrace, TokenKind::Ident)],
  );
  assert_recovers("«type A = ‸;»\nb;", ts, &[ExpectedType]);
  assert_recovers(
    "namespace N { «let a = ‸;» let b; }",
    ts,
    &[ExpectedExpression],
  );
  assert_statements(
    "type A = ‸unique symbol;\nlet a: ‸= 1;\nb;",
    ts,
    &[MisplacedUniqueSymbol, ExpectedType],
    &["type A = unique symbol;", "b;"],
  );
  assert_statements(
    "‸let a;\n‸b();\ndeclare let c = ‸d;\n‸export as namespace N;\n‸var e = ‸1;",
    script(Language::TypeScriptDeclaration),
    &[
      MissingDeclareModifier,
      StatementInAmbientContext,
      AmbientInitializer,
      GlobalModuleExportOutsideDeclarationFile,
      MissingDeclareModifier,
      AmbientInitializer,
    ],
    &[
      "let a;",
      "b();",
      "declare let c = d;",
      "export as namespace N;",
      "var e = 1;",
    ],
  );
}

#[test]
fn top_level_await_keeps_the_last_pass() {
  let ts = script(Language::TypeScript);
  // 不是模块：顶层与命名空间体各报告最早的一处
  assert_statements(
    "‸await a;\nlet b = ‸;\nawait c;\nnamespace N { ‸await d; await e }",
    ts,
    &[
      AwaitExpressionAtScriptTopLevel,
      ExpectedExpression,
      AwaitExpressionOutsideAsyncFunction,
    ],
    &["await a;", "await c;", "namespace N { await d; await e }"],
  );
  // 模块：含名称 `await` 的语句重新解析，别处的错误只报告一次
  assert_recovers(
    "export {};\nawait (1);\n«let a = ‸;»\nawait [b];",
    ts,
    &[ExpectedExpression],
  );
  // 语句在 `[~Await]` 与 `[+Await]` 中都有错误
  assert_recovers(
    "export {};\n«await (1, ‸);»\nawait (2);",
    ts,
    &[ExpectedExpression],
  );
  // 丢弃的 import 仍使文件成为模块
  assert_statements(
    "import a ‸frm \"b\";\nawait c;",
    ts,
    &[ParseErrorKind::ExpectedKeyword {
      keyword: crate::ContextualKeyword::From,
      found: TokenKind::Ident,
    }],
    &["await c;"],
  );
}

#[test]
fn each_position_keeps_the_first_diagnostic() {
  // 三层块都缺少 `}`，位置与缺少表达式的相同
  let arena = Bump::new();
  let recovered = syntax::parse_recovering("{ { { a = ", &arena, script(Language::JavaScript));
  assert_eq!(
    recovered.diagnostics,
    [ParseError {
      kind: ExpectedExpression,
      offset: 10,
    }]
  );
}

#[test]
fn implementation_limits_end_the_parse() {
  let source = format!("let a = ;\nlet b;\n{}", "(".repeat(300));
  let arena = Bump::new();
  let options = script(Language::JavaScript)
    .with_comments(CommentMode::Attach)
    .with_tokens(true);
  let recovered = syntax::parse_recovering(&source, &arena, options);
  let [syntax_error, limit] = recovered.diagnostics[..] else {
    panic!("{:?}", recovered.diagnostics);
  };
  assert_eq!(
    (syntax_error.kind, syntax_error.offset),
    (ExpectedExpression, 8)
  );
  assert_eq!(limit.kind, ParseErrorKind::NestingTooDeep { limit: 256 });
  let ast = recovered.parsed.ast();
  assert_eq!(ast.node_count(), 1);
  assert_eq!(ast.tokens().len(), 1);
}

#[test]
fn recovered_trees_support_semantic_analysis() {
  let source = "let a = 1;\nlet b = ;\nfunction f() { return a }";
  let arena = Bump::new();
  let recovered = syntax::parse_recovering(source, &arena, script(Language::JavaScript));
  assert_eq!(recovered.diagnostics.len(), 1);
  let model = semantic::analyze(&recovered.parsed, semantic::AnalyzeOptions::default()).unwrap();
  // `a` 的声明与引用都在树中
  assert_eq!(model.symbols().len(), 2);
  assert_eq!(model.unresolved().count(), 0);
}

#[test]
fn tokens_and_comments_survive_dropped_statements() {
  let source = "a; // 1\nlet b = /* 2 */ ;\n// 3\nc;";
  let arena = Bump::new();
  let options = script(Language::JavaScript).with_comments(CommentMode::Attach);
  let recovered = syntax::parse_recovering(source, &arena, options);
  let ast = recovered.parsed.ast();
  assert_eq!(ast.comments().len(), 3);
  // 没有要求时不返回 token
  assert!(ast.tokens().is_empty());

  let recovered = syntax::parse_recovering(source, &arena, options.with_tokens(true));
  let ast = recovered.parsed.ast();
  let tokens: Vec<&str> = ast
    .tokens()
    .iter()
    .map(|token| ast.source_text(token.span))
    .collect();
  assert_eq!(tokens, ["a", ";", "let", "b", "=", ";", "c", ";", ""]);
}

/// 没有结束的正则之后，同一行与下一行的正则都照常解析。同一行失败多次之后不再扫描，余下的正则都当作没有
/// 结束，见 `FailedRegexps`；下一行恢复正常。
#[test]
fn unterminated_regexps_are_limited_per_line() {
  let js = script(Language::JavaScript);
  assert_recovers(
    "{ «‸/[a» } { /b/ } { c / d / e }\n/f/;",
    js,
    &[UnterminatedRegExp],
  );
  for line_break in ["\n", "\u{2028}"] {
    let source = format!(
      "{}{{ «‸/b/» }} {{ c / d / e }}{line_break}/f/;",
      "{ «‸/[a» }".repeat(20)
    );
    assert_recovers(&source, js, &[UnterminatedRegExp; 21]);
  }
}

/// 大量错误时工作量与诊断占用的内存保持线性；超时即退化。
#[test]
fn many_errors_stay_linear() {
  let js = script(Language::JavaScript);
  let count = 20_000;
  for (source, expected) in [
    ("let a = ;\n".repeat(count), count),
    ("a b\n".repeat(count), count),
    // 不能开始语句的 token 一起跳过
    (")\n".repeat(count), 1),
    // 每行都跳出没有闭合的括号
    ("foo([(\nvar a;\n".repeat(count), count),
    // 每个块都有冲突，var 名逐层向外传
    (
      format!(
        "{}{}{}",
        "{ let a;".repeat(200),
        "var a;".repeat(count),
        "}".repeat(200)
      ),
      count,
    ),
    // 每层各有一条出错的语句
    (
      format!("{}{}", "{ a = ;\n".repeat(200), "}".repeat(200)),
      200,
    ),
    // 一长串没有闭合的括号，每个 `{` 都没有对应的 `}`
    (format!("a = [;{}", "[{".repeat(count)), 1),
    // 同一行中许多没有结束的正则，每个都要扫到行末才知道没有结束
    ("[ /= ".repeat(count), 1),
    (r"/[\];".repeat(count), 1),
    ("[/]".repeat(count), 1),
    (r"x=/[\];y=1;".repeat(count), 1),
    // 每个块都是一条新的语句
    (r"{/[\]}".repeat(count), count),
    // 成员各自恢复，包括每个成员都有没有闭合的括号
    (format!("class A {{{}}}", "a = ;\n".repeat(count)), count),
    (format!("class A {{{}}}", "a([;".repeat(count)), count),
    (format!("class A {{{}}}", "a() {} b(".repeat(count)), 1),
    // 每层都缺少 `}`
    ("class A { a = ; b() { ".repeat(80), 81),
    // 每个 class 都在下一个之前结束
    (
      (0..count).map(|i| format!("class A{i} {{ a; ")).collect(),
      count,
    ),
  ] {
    let arena = Bump::new();
    let recovered = syntax::parse_recovering(&source, &arena, js);
    assert_eq!(recovered.diagnostics.len(), expected, "{:?}", &source[..20]);
  }

  for (source, expected) in [
    (format!("type A = {{{}}}", "a: ;".repeat(count)), count),
    (format!("type A = {{{}}}", "a: B<;".repeat(count)), count),
    (format!("enum A {{{}}}", "a = ,".repeat(count)), count),
    (format!("enum A {{{}}}", "a;".repeat(count)), count),
    (format!("interface A {{{}", "a: ; b: {".repeat(80)), 81),
    // 每个声明都在下一个之前结束
    (
      (0..count)
        .map(|i| format!("abstract class A{i} {{ a; interface B{i} {{ a: b; enum C{i} {{ a, "))
        .collect(),
      3 * count,
    ),
    // 每个成员的装饰器都没有闭合，要向后找它的 `)`
    (
      format!("class A {{{}}}", "@a({;}\nb\n".repeat(count / 10)),
      count / 10,
    ),
    // 装饰器的参数中嵌套 class，每层都缺少 `}`
    (
      format!(
        "{}{}",
        "class A { @a(() => { ".repeat(40),
        "}) export class D {} ".repeat(40)
      ),
      81,
    ),
  ] {
    let arena = Bump::new();
    let recovered = syntax::parse_recovering(&source, &arena, script(Language::TypeScript));
    assert_eq!(recovered.diagnostics.len(), expected, "{:?}", &source[..20]);
  }

  // `[~Await]` 中是除号，`[+Await]` 的重试中是没有结束的正则
  let source = r"{await /[\]}".repeat(count);
  let arena = Bump::new();
  let recovered = syntax::parse_recovering(&source, &arena, script(Language::TypeScript));
  assert_eq!(recovered.diagnostics.len(), count);
}
