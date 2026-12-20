//! TypeScript 的类型参数列表。规则依据 TypeScript main（核对时为
//! `b7dbe4cb744bcc727f304952257b598c750c3970`）的 `tsc/internal/parser/parser.go`
//! （`parseTypeParameters`、`parseTypeParameter`、`parseModifiersEx`、`tryParseModifier`、
//! `nextTokenIsOnSameLineAndCanFollowModifier`）与 `tsc/internal/checker/grammarchecks.go`
//! （`checkGrammarTypeParameterList`、`checkGrammarModifiers`、`checkGrammarAccessor`、
//! `checkGrammarConstructorTypeParameters`）。

use super::types::describe;
use crate::ast::{Ast, NodeData, NodeId};
use crate::{
  Language, ParseErrorKind, ParseOptions, TokenKind, parse_with_options, semantic, syntax,
};
use bumpalo::Bump;

fn options(language: Language) -> ParseOptions {
  ParseOptions::default().with_language(language)
}

/// 全部类型参数列表，按节点编号，用 [`describe`] 写出。
fn lists(ast: &Ast<'_, '_>) -> String {
  ast
    .node_data()
    .iter()
    .enumerate()
    .filter(|(_, data)| matches!(data, NodeData::TypeParameterList { .. }))
    .map(|(index, _)| describe(ast, NodeId::new(u32::try_from(index).unwrap())))
    .collect::<Vec<_>>()
    .join(" ")
}

/// TypeScript 得到 `expected` 中的类型参数列表，一遍检查与独立检查一致；JavaScript 报语法错误。
#[track_caller]
fn assert_lists(source: &str, expected: &str) {
  let arena = Bump::new();
  let typescript = options(Language::TypeScript);
  let ast =
    parse_with_options(source, &arena, typescript).unwrap_or_else(|e| panic!("{source:?}: {e}"));
  assert_eq!(lists(&ast), expected, "{source:?}");
  let parsed = syntax::parse(source, &arena, typescript).unwrap();
  semantic::check(&parsed).unwrap_or_else(|e| panic!("{source:?}: {e}"));
  let error = parse_with_options(source, &arena, options(Language::JavaScript)).unwrap_err();
  assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
}

/// `needle` 首次出现的位置上的错误。
#[track_caller]
fn assert_error(source: &str, needle: &str, kind: ParseErrorKind) {
  let arena = Bump::new();
  let error = parse_with_options(source, &arena, options(Language::TypeScript)).unwrap_err();
  let offset = source.find(needle).unwrap();
  assert_eq!(
    (error.offset as usize, error.kind),
    (offset, kind),
    "{source:?}: {error}"
  );
}

#[test]
fn type_parameters_of_functions_and_methods() {
  // parser.go `parseFunctionDeclaration`、`parseFunctionExpression`、`parseMethodDeclaration` 与
  // `parseObjectLiteralElement` 在参数之前调用 `parseTypeParameters`。
  for (source, expected) in [
    ("function f<T>(a: T): T { return a; }", "(<> (tp T))"),
    ("function f<T, U,>() {}", "(<> (tp T) (tp U))"),
    ("var f = function <T>() {};", "(<> (tp T))"),
    ("var f = function g<T>() {};", "(<> (tp T))"),
    ("async function* f<T>() {}", "(<> (tp T))"),
    (
      "function f<T extends string | number = string>() {}",
      "(<> (tp T extends (| string number) = string))",
    ),
    (
      "function f<T extends A<B>>() {}",
      "(<> (tp T extends (ref A (ref B))))",
    ),
    (
      "function f<const T, const U extends T[]>() {}",
      "(<> (tp const T) (tp const U extends (array (ref T))))",
    ),
    (
      "x = { m<T>() {}, async n<T>() {}, *o<T>() {} };",
      "(<> (tp T)) (<> (tp T)) (<> (tp T))",
    ),
    ("x = { m<const T>() {} };", "(<> (tp const T))"),
    (
      "class C { m<T>() {} static s<const T>() {} #p<T>() {} }",
      "(<> (tp T)) (<> (tp const T)) (<> (tp T))",
    ),
    ("declare function f<T>(a: T): T;", "(<> (tp T))"),
    // `>=`、`>>` 不会粘连：lexer 总是单独切出 `>`。
    ("type A<T>= T;", "(<> (tp T))"),
    (
      "function f<T extends A<B<C>>>() {}",
      "(<> (tp T extends (ref A (ref B (ref C)))))",
    ),
  ] {
    assert_lists(source, expected);
  }
}

#[test]
fn function_type_parameters_are_stored_in_the_signature() {
  let arena = Bump::new();
  let ast = parse_with_options(
    "function f<T>(a): T {}",
    &arena,
    options(Language::TypeScript),
  )
  .unwrap();
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    panic!("expected a program");
  };
  let function = ast.children(statements)[0];
  let signature = ast.function_signature(function).unwrap();
  let list = signature.type_parameters.unwrap();
  assert_eq!(ast.source_text(ast.span(list)), "<T>");
  assert_eq!(describe(&ast, signature.return_type.unwrap()), "(ref T)");
}

#[test]
fn type_parameters_of_interfaces_and_type_aliases() {
  // parser.go `parseInterfaceDeclaration`、`parseTypeAliasDeclaration`。
  for (source, expected) in [
    ("interface I<T> { a: T }", "(<> (tp T))"),
    (
      "interface I<in T, out U, in out V> {}",
      "(<> (tp in T) (tp out U) (tp in out V))",
    ),
    ("type A<T> = T[];", "(<> (tp T))"),
    ("type A<T = unknown> = T;", "(<> (tp T = unknown))"),
    ("declare type A<out T> = T;", "(<> (tp out T))"),
    ("export type A<T,> = T;", "(<> (tp T))"),
    // `out` 之后不是名称时是类型参数的名称。
    ("type A<out> = out;", "(<> (tp out))"),
    ("type A<out = 1> = out;", "(<> (tp out = (lit 1)))"),
    ("type A<out, in T> = T;", "(<> (tp out) (tp in T))"),
    // 修饰符与名称之间换行时不是修饰符（`nextTokenIsOnSameLineAndCanFollowModifier`）。
    ("type A<out\n> = out;", "(<> (tp out))"),
  ] {
    assert_lists(source, expected);
  }
}

#[test]
fn type_alias_keeps_its_type_parameters() {
  let arena = Bump::new();
  let ast = parse_with_options("type A<T> = T;", &arena, options(Language::TypeScript)).unwrap();
  assert_eq!(
    format!("{:?}", ast.tree()),
    concat!(
      "Program { span: 0..14, statements: [TypeAliasDeclaration { span: 0..14, ",
      "name: Identifier { span: 5..6, text: \"A\" }, ",
      "type_parameters: Some(TypeParameterList { span: 6..9, parameters: [",
      "TypeParameter { span: 7..8, name: Identifier { span: 7..8, text: \"T\" }, ",
      "constraint: None, default: None, flags: TypeParameterFlags[] }] }), ",
      "ty: TypeReference { span: 12..13, name: Identifier { span: 12..13, text: \"T\" }, ",
      "type_arguments: [] }, declare: false }] }",
    )
  );
}

#[test]
fn empty_type_parameter_list() {
  // grammarchecks.go `checkGrammarTypeParameterList`：TS1098。
  for source in [
    "function f<>() {}",
    "interface I<> {}",
    "type A<> = 1;",
    "x = { m<>() {} };",
  ] {
    assert_error(source, "<", ParseErrorKind::EmptyTypeParameterList);
  }
}

#[test]
fn invalid_type_parameter_modifiers() {
  use ParseErrorKind::InvalidTypeParameterModifier as Invalid;
  for (source, needle) in [
    // TS1274：`in`、`out` 只用于 class、接口与类型别名。
    ("function f<in T>() {}", "in"),
    ("function f<out T>() {}", "out"),
    ("x = { m<in T>() {} };", "in"),
    // TS1277：`const` 只用于函数、方法与 class。
    ("interface I<const T> {}", "const"),
    ("type A<const T> = T;", "const"),
    // TS1030：重复的修饰符；TS1029：`in` 在 `out` 之后。
    ("type A<in in T> = T;", "in T"),
    ("type A<out out T> = T;", "out T"),
    ("type A<out in T> = T;", "in"),
    // TS1273：其他修饰符不能用在类型参数上。
    ("function f<public T>() {}", "public"),
    ("type A<readonly T> = T;", "readonly"),
    ("function f<static T>() {}", "static"),
    ("function f<declare T>() {}", "declare"),
    ("function f<export T>() {}", "export"),
  ] {
    let offset = if needle == "in T" || needle == "out T" {
      // 第二个修饰符。
      let first = source.find(needle.split(' ').next().unwrap()).unwrap();
      first + needle.split(' ').next().unwrap().len() + 1
    } else {
      source.find(needle).unwrap()
    };
    let arena = Bump::new();
    let error = parse_with_options(source, &arena, options(Language::TypeScript)).unwrap_err();
    assert_eq!(
      (error.offset as usize, error.kind),
      (offset, Invalid),
      "{source:?}: {error}"
    );
  }
}

#[test]
fn type_parameters_not_allowed_on_constructors_and_accessors() {
  // grammarchecks.go `checkGrammarConstructorTypeParameters`（TS1092）、`checkGrammarAccessor`
  // （TS1094）。
  for source in [
    "class C { constructor<T>() {} }",
    "class C { get a<T>() { return 1; } }",
    "class C { set a<T>(v) {} }",
    "x = { get a<T>() { return 1; } };",
    "x = { set a<T>(v) {} };",
  ] {
    assert_error(source, "<", ParseErrorKind::TypeParametersNotAllowed);
  }
}

#[test]
fn malformed_type_parameters() {
  for (source, needle, kind) in [
    (
      "function f<T U>() {}",
      "U",
      ParseErrorKind::UnexpectedToken {
        expected: TokenKind::Greater,
        found: TokenKind::Ident,
      },
    ),
    (
      "function f<T extends>() {}",
      ">",
      ParseErrorKind::ExpectedType,
    ),
    ("function f<T = >() {}", ">", ParseErrorKind::ExpectedType),
  ] {
    assert_error(source, needle, kind);
  }
}

#[test]
fn type_parameters_of_classes() {
  // parser.go `parseClassDeclarationOrExpression`；grammarchecks.go `checkGrammarModifiers` 允许
  // class 的类型参数带 `const`、`in`、`out`。
  for (source, expected) in [
    ("class C<T> {}", "(<> (tp T))"),
    (
      "var C = class<T, U extends T = A> {};",
      "(<> (tp T) (tp U extends (ref T) = (ref A)))",
    ),
    ("class C<const in out T> {}", "(<> (tp const in out T))"),
  ] {
    assert_lists(source, expected);
  }
  assert_error("class C<> {}", "<", ParseErrorKind::EmptyTypeParameterList);
}
