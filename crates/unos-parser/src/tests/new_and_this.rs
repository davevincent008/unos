//! `this`、`new` 与 `new.target`：ES2026 §13.2.1 `this`、§13.3 NewExpression 与
//! `new MemberExpression Arguments`、§13.3.12 NewTarget。TypeScript main
//! （核对时为 `parser.go` 的 `parseNewExpressionOrNewDotTarget`）按同样的结构解析 `new`，
//! 共享语法两种模式共用同一组用例；`new.target` 的位置限制只在 JavaScript 中是语法错误。

use super::expressions::{PREFIX, assert_error_with_options, assert_shapes_with_options, shape};
use crate::ast::NodeData;
use crate::{Language, ParseErrorKind, ParseOptions, SourceType, parse_with_options};
use bumpalo::Bump;

const BOTH: [Language; 2] = [Language::JavaScript, Language::TypeScript];

fn options(language: Language) -> ParseOptions {
  ParseOptions {
    language,
    ..ParseOptions::default()
  }
}

fn module(language: Language) -> ParseOptions {
  ParseOptions {
    source_type: SourceType::Module,
    ..options(language)
  }
}

#[test]
fn this_is_a_primary_expression() {
  for language in BOTH {
    assert_shapes_with_options(
      &[
        ("this", "this"),
        ("this.a", "(. this a)"),
        ("this[a](b)", "(call ([] this a) b)"),
        ("a + this", "(+ a this)"),
      ],
      options(language),
    );
  }
  // JavaScript：`this` 不是赋值目标（ES2026 §8.6.4 AssignmentTargetType 为 invalid）。
  // TypeScript 的 TS2364 由 checker 的 `checkReferenceExpression` 报告，不是语法诊断。
  assert_error_with_options(
    options(Language::JavaScript),
    "this = 1;",
    0,
    ParseErrorKind::InvalidAssignmentTarget,
  );
  assert_shapes_with_options(&[("this = 1", "(= this 1)")], options(Language::TypeScript));
}

#[test]
fn new_binds_arguments_to_the_innermost_new() {
  for language in BOTH {
    assert_shapes_with_options(
      &[
        ("new A", "(new A)"),
        ("new A()", "(new A)"),
        ("new A(b, ...c,)", "(new A b (... c))"),
        // callee 是不含调用的成员链
        ("new a.b.c(d)", "(new (. (. a b) c) d)"),
        ("new a[b](c)", "(new ([] a b) c)"),
        // 实参之后的成员与调用作用于 new 的结果
        ("new A().b", "(. (new A) b)"),
        ("new A()(b)", "(call (new A) b)"),
        ("new A(b)[c]", "([] (new A b) c)"),
        // 实参属于最内层还没有实参的 new
        ("new new A()()", "(new (new A))"),
        ("new new A()", "(new (new A))"),
        ("new new A", "(new (new A))"),
        ("new new A().b(c)", "(new (. (new A) b) c)"),
        // 括号中的调用可以作 callee
        ("new (f())()", "(new (group (call f)))"),
        ("new (a.b())", "(new (group (call (. a b))))"),
        ("new this.A", "(new (. this A))"),
        ("new function () {}", "(new (function () {0}))"),
        // NewExpression 是运算符的操作数
        ("-new A", "(- (new A))"),
        ("new A + new B()", "(+ (new A) (new B))"),
        ("new A instanceof B", "(instanceof (new A) B)"),
        ("new A().b++", "((. (new A) b) ++)"),
      ],
      options(language),
    );
  }
}

#[test]
fn new_errors() {
  for language in BOTH {
    let options = options(language);
    // ES2026 §13.3：OptionalChain 不能出现在 new 的 MemberExpression 中（tsc 的 TS1209）。
    assert_error_with_options(
      options,
      "new a?.b();",
      5,
      ParseErrorKind::OptionalChainInNewCallee,
    );
    assert_error_with_options(
      options,
      "new a.b?.();",
      7,
      ParseErrorKind::OptionalChainInNewCallee,
    );
    assert_error_with_options(options, "new;", 3, ParseErrorKind::ExpectedExpression);
    assert_shapes_with_options(&[("new a().b = 1", "(= (. (new a) b) 1)")], options);
  }
  // JavaScript：NewExpression 不是赋值目标（ES2026 §13.3.1 AssignmentTargetType 为 invalid），
  // 成员访问 `new a().b` 是。TypeScript 同 `this = 1`，由 checker 报告。
  assert_error_with_options(
    options(Language::JavaScript),
    "new a = 1;",
    0,
    ParseErrorKind::InvalidAssignmentTarget,
  );
  // 可选链在实参之后合法：OptionalExpression 的左侧是 MemberExpression `new a()`。
  assert_shapes_with_options(
    &[("new a()?.b", "(chain (?. (new a) b))")],
    ParseOptions::default(),
  );
  // TypeScript：parser.go `parseNewExpressionOrNewDotTarget` 经 `parseMemberExpressionRest` 得到
  // ExpressionWithTypeArguments，类型实参属于 `new`；没有实参列表时同样合法。
  assert_shapes_with_options(
    &[
      ("new A<T>()", "(new (<> A (ref T)))"),
      ("new A<T>(b)", "(new (<> A (ref T)) b)"),
      ("new a.B<T>", "(new (<> (. a B) (ref T)))"),
      ("new A<T>().b", "(. (new (<> A (ref T))) b)"),
      ("new new A<T>()()", "(new (new (<> A (ref T))))"),
    ],
    ParseOptions::default(),
  );
  assert_error_with_options(
    ParseOptions::default(),
    "new A<T>.b();",
    5,
    ParseErrorKind::InstantiationExpressionPropertyAccess,
  );
}

#[test]
fn deep_new_chains_are_bounded() {
  // 每层 `new` 加一层嵌套深度，深层输入报 NestingTooDeep 而不是耗尽调用栈。
  let source = format!("{PREFIX}{}a;", "new ".repeat(100_000));
  let arena = Bump::new();
  let error = parse_with_options(&source, &arena, options(Language::JavaScript)).unwrap_err();
  assert!(
    matches!(error.kind, ParseErrorKind::NestingTooDeep { .. }),
    "{error:?}"
  );
}

/// `source` 中函数 `f` 的 `return` 表达式的形状。
fn return_shape(source: &str, options: ParseOptions) -> String {
  let arena = Bump::new();
  let ast =
    parse_with_options(source, &arena, options).unwrap_or_else(|e| panic!("{source:?}: {e:?}"));
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    unreachable!()
  };
  let NodeData::FunctionDeclaration { body, .. } = ast.data(ast.children(statements)[0]) else {
    panic!("{source:?}");
  };
  let &last = ast.children(body).last().unwrap();
  let NodeData::ReturnStatement {
    argument: Some(argument),
  } = ast.data(last)
  else {
    panic!("{source:?}");
  };
  shape(&ast, argument)
}

#[test]
fn new_target_inside_functions() {
  // ES2026 §13.3 NewTarget。
  for language in BOTH {
    for options in [options(language), module(language)] {
      for (source, expected) in [
        ("function f() { return new.target; }", "new.target"),
        (
          "function f() { return new.target.name; }",
          "(. new.target name)",
        ),
        (
          "function f() { return new new.target(); }",
          "(new new.target)",
        ),
        // 箭头函数沿用外层函数
        (
          "function f() { return () => new.target; }",
          "(=> () new.target)",
        ),
      ] {
        assert_eq!(return_shape(source, options), expected, "{source:?}");
      }
      for source in [
        "function f(a = new.target) { return 1; }",
        "function f() { var g = () => { return new.target; }; return 1; }",
        "var f = function () { return new.target; };",
        "var o = { m() { return new.target; }, get p() { return new.target; } };",
      ] {
        let arena = Bump::new();
        if let Err(error) = parse_with_options(source, &arena, options) {
          panic!("{source:?}: {error:?}");
        }
      }
    }
  }
}

#[test]
fn new_target_outside_functions() {
  // ES2026 §16.1.1、§16.2.1：Script 与 Module 中普通函数之外的 NewTarget 是早期错误，
  // Contains 会进入箭头函数。tsc 由 checker 报普通诊断 TS17013，TypeScript 模式接受。
  let javascript = options(Language::JavaScript);
  for (tail, offset) in [
    ("new.target;", 0),
    ("() => new.target;", 6),
    ("() => { return new.target; };", 15),
    ("(a = new.target) => 1;", 5),
  ] {
    for options in [javascript, module(Language::JavaScript)] {
      assert_error_with_options(
        options,
        tail,
        offset,
        ParseErrorKind::NewTargetOutsideFunction,
      );
    }
  }
  let arena = Bump::new();
  for source in ["new.target;", "var f = () => new.target;"] {
    for options in [options(Language::TypeScript), module(Language::TypeScript)] {
      if let Err(error) = parse_with_options(source, &arena, options) {
        panic!("{source:?}: {error:?}");
      }
    }
  }
}

#[test]
fn new_target_spelling() {
  // ES2026 §13.3.12：`target` 是文法终结符，转义拼写不匹配（§5.1.5）；其他名称不是元属性。
  // tsc 的 `checkGrammarMetaProperty` 按解码后的名称比较（TS17012），接受转义拼写。
  let prefix = "function f() { return ";
  for language in BOTH {
    for name in ["foo", "targets", "Target"] {
      let source = format!("{prefix}new.{name}; }}");
      let arena = Bump::new();
      let error = parse_with_options(&source, &arena, options(language)).unwrap_err();
      assert_eq!(
        (error.offset as usize, error.kind),
        (prefix.len() + 4, ParseErrorKind::InvalidMetaProperty),
        "{source:?}"
      );
    }
    let source = format!("{prefix}new.; }}");
    let arena = Bump::new();
    let error = parse_with_options(&source, &arena, options(language)).unwrap_err();
    assert_eq!(
      error.kind,
      ParseErrorKind::ExpectedPropertyName,
      "{source:?}"
    );
  }
  let escaped = format!("{prefix}new.t\\u0061rget; }}");
  let arena = Bump::new();
  let error = parse_with_options(&escaped, &arena, options(Language::JavaScript)).unwrap_err();
  assert_eq!(
    (error.offset as usize, error.kind),
    (prefix.len() + 4, ParseErrorKind::InvalidMetaProperty)
  );
  assert_eq!(
    return_shape(&escaped, options(Language::TypeScript)),
    "new.target"
  );
}
