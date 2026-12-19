//! TypeScript 的类型文法。规则依据 TypeScript main（核对时为 `b7dbe4cb`）的
//! `tsc/internal/parser/parser.go`（`parseType` 及它调用的函数）与 `tsc/internal/checker` 的语法检查。

use crate::ast::{
  Ast, MethodKind, NodeData, NodeId, NodeRange, TypeMemberFlags, TypeParameterFlags,
};
use crate::{Language, ParseError, ParseErrorKind, ParseOptions, TokenKind, UnsupportedSyntax};
use bumpalo::Bump;

const PREFIX: &str = "interface I { p: ";

fn parse_type<'src, 'arena>(
  source: &'src str,
  arena: &'arena Bump,
) -> Result<Ast<'src, 'arena>, ParseError> {
  crate::parse_with_options(
    source,
    arena,
    ParseOptions::default().with_language(Language::TypeScript),
  )
}

/// 类型的紧凑写法：每个复合节点写成 `(种类 子节点…)`，名称与字面量取源码原文。
pub(super) fn describe(ast: &Ast<'_, '_>, id: NodeId) -> String {
  let list = |range: NodeRange| {
    ast
      .children(range)
      .iter()
      .map(|&id| format!(" {}", describe(ast, id)))
      .collect::<String>()
  };
  match ast.data(id) {
    NodeData::KeywordType { kind } => kind.symbol().to_owned(),
    NodeData::ThisType => "this".to_owned(),
    NodeData::TypeReference {
      name,
      type_arguments,
    } => format!("(ref {}{})", describe(ast, name), list(type_arguments)),
    NodeData::QualifiedName { left, right } => {
      format!("{}.{}", describe(ast, left), describe(ast, right))
    }
    NodeData::LiteralType { literal } => format!("(lit {})", describe(ast, literal)),
    NodeData::ArrayType { element } => format!("(array {})", describe(ast, element)),
    NodeData::TupleType { elements } => format!("(tuple{})", list(elements)),
    NodeData::NamedTupleMember {
      name,
      ty,
      optional,
      rest,
    } => format!(
      "{}{}{}:{}",
      if rest { "..." } else { "" },
      describe(ast, name),
      if optional { "?" } else { "" },
      describe(ast, ty)
    ),
    NodeData::OptionalType { ty } => format!("(optional {})", describe(ast, ty)),
    NodeData::RestType { ty } => format!("(rest {})", describe(ast, ty)),
    NodeData::UnionType { types } => format!("(|{})", list(types)),
    NodeData::IntersectionType { types } => format!("(&{})", list(types)),
    NodeData::ParenthesizedType { ty } => format!("(paren {})", describe(ast, ty)),
    NodeData::TypeParameterList { parameters } => format!("(<>{})", list(parameters)),
    NodeData::TypeParameter {
      name,
      constraint,
      default,
      flags,
    } => {
      let mut out = "(tp".to_owned();
      for (flag, word) in [
        (TypeParameterFlags::CONST, " const"),
        (TypeParameterFlags::IN, " in"),
        (TypeParameterFlags::OUT, " out"),
      ] {
        if flags.contains(flag) {
          out += word;
        }
      }
      out += &format!(" {}", describe(ast, name));
      if let Some(constraint) = constraint {
        out += &format!(" extends {}", describe(ast, constraint));
      }
      if let Some(default) = default {
        out += &format!(" = {}", describe(ast, default));
      }
      out + ")"
    }
    NodeData::TypeLiteral { members } => format!("({{}}{})", list(members)),
    NodeData::HeritageClause { types } => format!("(extends{})", list(types)),
    NodeData::PropertySignature { key, ty, modifiers } => {
      let mut out = format!("(prop {}", member_key(ast, key, modifiers));
      if let Some(ty) = ty {
        out += &format!(": {}", describe(ast, ty));
      }
      out + ")"
    }
    NodeData::MethodSignature {
      key,
      kind,
      modifiers,
      ..
    } => {
      let word = match kind {
        MethodKind::Get => "get",
        MethodKind::Set => "set",
        _ => "method",
      };
      format!(
        "({word} {}{})",
        member_key(ast, key, modifiers),
        signature(ast, id)
      )
    }
    NodeData::CallSignature { .. } => format!("(call{})", signature(ast, id)),
    NodeData::ConstructSignature { .. } => format!("(new{})", signature(ast, id)),
    NodeData::IndexSignature {
      parameter,
      ty,
      modifiers,
    } => {
      let mut out = "(index".to_owned();
      if modifiers.is_readonly() {
        out += " readonly";
      }
      out += &format!(" {}", ast.source_text(ast.span(parameter)));
      if let Some(ty) = ty {
        out += &format!(": {}", describe(ast, ty));
      }
      out + ")"
    }
    NodeData::Identifier { text } => ast.text(text).to_owned(),
    _ => ast.source_text(ast.span(id)).to_owned(),
  }
}

/// 成员名连同 `readonly`、`[ ]` 与 `?`。
fn member_key(ast: &Ast<'_, '_>, key: NodeId, modifiers: TypeMemberFlags) -> String {
  let mut out = String::new();
  if modifiers.is_readonly() {
    out += "readonly ";
  }
  let name = describe(ast, key);
  if modifiers.is_computed() {
    out += &format!("[{name}]");
  } else {
    out += &name;
  }
  if modifiers.is_optional() {
    out += "?";
  }
  out
}

/// 签名成员的类型参数、参数（取源码原文）与返回类型。
fn signature(ast: &Ast<'_, '_>, id: NodeId) -> String {
  let (NodeData::MethodSignature { parameters, .. }
  | NodeData::CallSignature { parameters, .. }
  | NodeData::ConstructSignature { parameters, .. }) = ast.data(id)
  else {
    unreachable!()
  };
  let signature = ast.function_signature(id).unwrap();
  let mut out = String::new();
  if let Some(list) = signature.type_parameters {
    out += &format!(" {}", describe(ast, list));
  }
  let parameters: Vec<_> = ast
    .children(parameters)
    .iter()
    .map(|&p| ast.source_text(ast.span(p)))
    .collect();
  out += &format!(" ({})", parameters.join(", "));
  if let Some(ty) = signature.return_type {
    out += &format!(": {}", describe(ast, ty));
  }
  out
}

/// 唯一一个接口属性的类型。
fn member_type(ast: &Ast<'_, '_>) -> NodeId {
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    panic!("expected a program")
  };
  let NodeData::InterfaceDeclaration { members, .. } = ast.data(ast.children(statements)[0]) else {
    panic!("expected an interface")
  };
  let NodeData::PropertySignature { ty: Some(ty), .. } = ast.data(ast.children(members)[0]) else {
    panic!("expected a property")
  };
  ty
}

#[track_caller]
fn assert_type(source: &str, expected: &str) {
  let arena = Bump::new();
  let program = format!("{PREFIX}{source} }}");
  let ast = parse_type(&program, &arena).unwrap_or_else(|error| panic!("{source:?}: {error}"));
  let ty = member_type(&ast);
  assert_eq!(describe(&ast, ty), expected, "{source:?}");
  assert_eq!(ast.source_text(ast.span(ty)), source, "span of {source:?}");
}

/// `offset` 从类型的开头算起。
#[track_caller]
fn assert_type_error(source: &str, offset: usize, kind: ParseErrorKind) {
  let arena = Bump::new();
  let program = format!("{PREFIX}{source} }}");
  let error = parse_type(&program, &arena).unwrap_err();
  assert_eq!(
    (error.offset as usize - PREFIX.len(), error.kind),
    (offset, kind),
    "{source:?}"
  );
}

#[test]
fn keyword_and_this_types() {
  for name in [
    "any",
    "unknown",
    "string",
    "number",
    "bigint",
    "symbol",
    "boolean",
    "undefined",
    "never",
    "object",
    "void",
    "this",
  ] {
    assert_type(name, name);
  }
  // 关键字后跟 `.`（不论换行）是限定名；含转义的拼写是类型引用。
  assert_type("string.x", "(ref string.x)");
  assert_type("string\n.x", "(ref string.x)");
  assert_type(r"str\u0069ng", "(ref string)");
}

#[test]
fn literal_types() {
  for source in [
    "'x'", "1", "1n", "-1", "-1n", "true", "false", "null", "`t`", "- 1",
  ] {
    assert_type(source, &format!("(lit {source})"));
  }
  for source in ["-a", "- -1", "-'x'"] {
    assert_type_error(source, 0, ParseErrorKind::ExpectedType);
  }
  // `+` 不能开始类型。
  assert_type_error("+1", 0, ParseErrorKind::ExpectedType);
}

#[test]
fn type_references() {
  assert_type("Foo", "(ref Foo)");
  assert_type("A.B.C", "(ref A.B.C)");
  // `.` 之后是 IdentifierName。
  assert_type("A.default", "(ref A.default)");
  assert_type("Array<string>", "(ref Array string)");
  assert_type("A.Map<K, V[]>", "(ref A.Map (ref K) (array (ref V)))");
  // 嵌套实参末尾的 `>>`、`>>>` 不合并。
  assert_type("A<B<C>>", "(ref A (ref B (ref C)))");
  assert_type("A<B<C<D>>>", "(ref A (ref B (ref C (ref D))))");
  // 类型运算符与上下文关键字后跟 `.`，或后面不能延续时，是普通名称。
  assert_type("keyof.x", "(ref keyof.x)");
  assert_type("asserts", "(ref asserts)");
  assert_type("abstract", "(ref abstract)");
  assert_type("is", "(ref is)");
  // `parseEntityNameOfTypeReference` 允许保留字，tsc 只报普通诊断（TS2304）：
  // tsc/testdata/baselines/reference/compiler/defaultIsNotVisibleInLocalScope.errors.txt
  assert_type("default", "(ref default)");
  assert_type("function", "(ref function)");
  assert_type("await", "(ref await)");
}

#[test]
fn type_reference_names_follow_strict_mode_rules() {
  // binder.go `checkContextualIdentifier` 的 TS1212；`eval`、`arguments` 只限制绑定名。
  for name in ["public", "static", "let", "yield", "interface"] {
    assert_type_error(name, 0, ParseErrorKind::ReservedWordAsIdentifier);
  }
  assert_type("eval", "(ref eval)");
  assert_type("arguments", "(ref arguments)");
}

#[test]
fn rejects_malformed_type_references() {
  let unexpected = |expected, found| ParseErrorKind::UnexpectedToken { expected, found };
  assert_type_error("A.", 3, ParseErrorKind::ExpectedPropertyName);
  assert_type_error("A.1", 1, ParseErrorKind::ExpectedMemberSeparator);
  // grammarchecks.go `checkGrammarTypeArguments`：TS1099、TS1009。
  assert_type_error("A<>", 2, ParseErrorKind::ExpectedType);
  assert_type_error("A<B,>", 4, ParseErrorKind::ExpectedType);
  assert_type_error("A<B;>", 3, unexpected(TokenKind::Greater, TokenKind::Semi));
}

#[test]
fn array_and_tuple_types() {
  assert_type("string[]", "(array string)");
  assert_type("A[][]", "(array (array (ref A)))");
  assert_type("[]", "(tuple)");
  assert_type("[A, B,]", "(tuple (ref A) (ref B))");
  assert_type("[A, B?]", "(tuple (ref A) (optional (ref B)))");
  assert_type(
    "[(A | B)?]",
    "(tuple (optional (paren (| (ref A) (ref B)))))",
  );
  assert_type("[...A[]]", "(tuple (rest (array (ref A))))");
  assert_type("[a: A, b?: B]", "(tuple a:(ref A) b?:(ref B))");
  assert_type("[...a: A[]]", "(tuple ...a:(array (ref A)))");
  // 名称是任意 IdentifierName；命名与未命名的元素可以混用。
  assert_type("[if: A, B]", "(tuple if:(ref A) (ref B))");
  // 必选元素可以在剩余元素之后。
  assert_type("[...A[], B]", "(tuple (rest (array (ref A))) (ref B))");
  // `...T` 是否为剩余元素取决于类型，不报告。
  assert_type(
    "[...A, ...B, c?: C]",
    "(tuple (rest (ref A)) (rest (ref B)) c?:(ref C))",
  );
}

#[test]
fn rejects_invalid_tuple_elements() {
  use ParseErrorKind::{
    ExpectedType, OptionalRestElement, RequiredElementAfterOptional, TupleElementAfterRest,
  };
  let unexpected = |found| ParseErrorKind::UnexpectedToken {
    expected: TokenKind::RBracket,
    found,
  };
  // checker.go `checkTupleType`：TS1257、TS1265、TS1266。
  assert_type_error("[A?, B]", 5, RequiredElementAfterOptional);
  assert_type_error("[a?: A, b: B]", 8, RequiredElementAfterOptional);
  assert_type_error("[...A[], ...B[]]", 9, TupleElementAfterRest);
  assert_type_error("[...A[], B?]", 9, TupleElementAfterRest);
  assert_type_error("[...(A[]), b?: B]", 11, TupleElementAfterRest);
  assert_type_error("[...[...A[]], ...b: B[]]", 14, TupleElementAfterRest);
  // checker.go `checkNamedTupleMember`：TS5085、TS5086、TS5087。
  assert_type_error("[...a?: A]", 5, OptionalRestElement);
  assert_type_error("[a: A?]", 5, unexpected(TokenKind::Question));
  assert_type_error("[a: ...A]", 4, ExpectedType);
  // JSDoc 后缀：checker.go `checkJSDocTypeIsInJsFile`。
  assert_type_error("[A | B?]", 6, unexpected(TokenKind::Question));
  assert_type_error("[A\n?]", 3, unexpected(TokenKind::Question));
  assert_type_error("[, A]", 1, ExpectedType);
}

#[test]
fn union_and_intersection_types() {
  assert_type("A | B | C", "(| (ref A) (ref B) (ref C))");
  assert_type(
    "A & B | C & D",
    "(| (& (ref A) (ref B)) (& (ref C) (ref D)))",
  );
  // 前导运算符，可以只有一项；运算符前后都可以换行。
  assert_type("| A", "(| (ref A))");
  assert_type("& A", "(& (ref A))");
  assert_type("| & A\n| B", "(| (& (ref A)) (ref B))");
  assert_type("A\n& B", "(& (ref A) (ref B))");
  assert_type("(A | B)[]", "(array (paren (| (ref A) (ref B))))");
  assert_type_error("A |", 4, ParseErrorKind::ExpectedType);
  assert_type_error("| | A", 2, ParseErrorKind::ExpectedType);
}

#[test]
fn a_line_break_ends_postfix_types_and_type_arguments() {
  // `parsePostfixTypeOrHigher`、`parseTypeArgumentsOfTypeReference`：换行后的 `[`、`<` 开始下一个成员。
  for (source, expected) in [
    ("A\n[k: string]: B", "(index k: string: (ref B))"),
    ("A\n<T>(): T", "(call (<> (tp T)) (): (ref T))"),
  ] {
    let arena = Bump::new();
    let program = format!("{PREFIX}{source} }}");
    let ast = parse_type(&program, &arena).unwrap_or_else(|error| panic!("{source:?}: {error}"));
    assert_eq!(describe(&ast, member_type(&ast)), "(ref A)", "{source:?}");
    let NodeData::Program { statements } = ast.data(ast.root()) else {
      unreachable!()
    };
    let NodeData::InterfaceDeclaration { members, .. } = ast.data(ast.children(statements)[0])
    else {
      unreachable!()
    };
    assert_eq!(
      describe(&ast, ast.children(members)[1]),
      expected,
      "{source:?}"
    );
  }
}

#[test]
fn parentheses_start_a_type_or_function_parameters() {
  assert_type("(A)", "(paren (ref A))");
  assert_type("((A))", "(paren (paren (ref A)))");
  assert_type("(this)", "(paren this)");
  assert_type("([A, B])[]", "(array (paren (tuple (ref A) (ref B))))");
  assert_type("([A] | B)", "(paren (| (tuple (ref A)) (ref B)))");
  // `nextIsUnambiguouslyStartOfFunctionType`。
  for source in [
    "() => A",
    "(...a: A) => B",
    "(a: A) => B",
    "(a?: A) => B",
    "(a, b) => B",
    "(a) => B",
    "(this: A) => B",
    "({ a }: A) => B",
    "([a]: A) => B",
    "([a]) => B",
    "([a = 1]) => B",
  ] {
    assert_type_error(
      source,
      0,
      ParseErrorKind::Unsupported(UnsupportedSyntax::Type),
    );
  }
  assert_type_error(
    "(A",
    3,
    ParseErrorKind::UnexpectedToken {
      expected: TokenKind::RParen,
      found: TokenKind::RBrace,
    },
  );
}

#[test]
fn pending_types() {
  // 合法但尚未支持的类型，以及 tsc 接受语法、由 checker 拒绝的 JSDoc 类型。
  for (source, offset) in [
    ("{ [K in A]: B }", 0),
    ("{ readonly [K in A]: B }", 0),
    ("{ -readonly [K in A]: B }", 0),
    ("{ +readonly [K in A]?: B }", 0),
    ("A[K]", 2),
    ("keyof A", 0),
    ("readonly A[]", 0),
    ("unique symbol", 0),
    ("typeof a", 0),
    ("import('m').A", 0),
    ("new () => A", 0),
    ("abstract new () => A", 0),
    ("<T>() => T", 0),
    ("A<<T>() => T>", 1),
    ("`a${A}`", 0),
    ("this is A", 5),
    ("asserts a", 0),
    ("A | (() => B)", 5),
    ("*", 0),
    ("?A", 0),
    ("!A", 0),
  ] {
    assert_type_error(
      source,
      offset,
      ParseErrorKind::Unsupported(UnsupportedSyntax::Type),
    );
  }
  for source in ["A extends B ? C : D", "A | B extends C ? D : E"] {
    assert_type_error(
      source,
      source.find("extends").unwrap(),
      ParseErrorKind::Unsupported(UnsupportedSyntax::ConditionalType),
    );
  }
}

#[test]
fn nested_types_count_toward_the_nesting_depth() {
  let options = ParseOptions::default();
  let limit = options.max_nesting_depth as usize;
  for (open, close) in [("(", ")"), ("[", "]"), ("A<", ">"), ("{ a: ", " }")] {
    for (depth, ok) in [(limit - 1, true), (limit + 1, false)] {
      let source = format!("{PREFIX}{}A{} }}", open.repeat(depth), close.repeat(depth));
      let arena = Bump::new();
      match parse_type(&source, &arena) {
        Ok(_) => assert!(ok, "{open} × {depth}"),
        Err(error) => {
          assert!(!ok, "{open} × {depth}: {error}");
          assert!(matches!(error.kind, ParseErrorKind::NestingTooDeep { .. }));
        }
      }
    }
  }
  // 数组后缀不递归，不计深度。
  let source = format!("{PREFIX}A{} }}", "[]".repeat(limit * 4));
  assert!(parse_type(&source, &Bump::new()).is_ok());
}

#[test]
fn operator_types_start_at_their_first_operand() {
  // `ts_type` 先解析开头的基本类型，再交给联合、交叉与后缀各层；各节点仍从首项或前导运算符开始。
  for (ty, expected) in [
    (
      "string[][] | A",
      &["string[][] | A", "string[][]", "string[]"][..],
    ),
    ("(A)[] & B | C", &["(A)[] & B | C", "(A)[] & B", "(A)[]"]),
    ("A | B & C[]", &["A | B & C[]", "B & C[]", "C[]"]),
    ("| A & B", &["| A & B", "A & B"]),
    ("& A[] | B", &["& A[] | B", "& A[]", "A[]"]),
    ("string.x[]", &["string.x[]"]),
  ] {
    let source = format!("let x: {ty};");
    let arena = Bump::new();
    let ast = parse_type(&source, &arena).unwrap_or_else(|e| panic!("{source:?}: {e}"));
    let mut spans: Vec<_> = (0..ast.root().index() + 1)
      .map(NodeId::new)
      .filter(|&id| {
        matches!(
          ast.data(id),
          NodeData::UnionType { .. }
            | NodeData::IntersectionType { .. }
            | NodeData::ArrayType { .. }
        )
      })
      .map(|id| ast.source_text(ast.span(id)))
      .collect();
    spans.sort_by_key(|text| std::cmp::Reverse(text.len()));
    assert_eq!(spans, expected, "{source:?}");
  }
}
