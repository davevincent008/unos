use crate::ast::{Ast, ImportPhase, NodeData, NodeId, Span, UpdateOp};
use crate::parser::{Language, ParseErrorKind, ParseOptions, TokenKind, parse, parse_with_options};
use bumpalo::Bump;

pub(super) const PREFIX: &str = "var x = ";

pub(super) fn initializer(ast: &Ast<'_, '_>) -> NodeId {
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    panic!("program expected");
  };
  let [statement] = ast.children(statements) else {
    panic!("one statement expected");
  };
  let (_, Some(initializer)) = super::only_var_declarator(ast, *statement) else {
    panic!("variable initializer expected");
  };
  initializer
}

// 测试辅助函数，把树转换成容易检查的结构
pub(super) fn shape(ast: &Ast<'_, '_>, id: NodeId) -> String {
  match ast.data(id) {
    NodeData::NumberLiteral { value } => value.to_string(),
    NodeData::Identifier { text } => ast.text(text).to_owned(),
    NodeData::PrivateIdentifier { text } => format!("#{}", ast.text(text)),
    NodeData::BooleanLiteral { value } => value.to_string(),
    NodeData::NullLiteral => "null".to_owned(),
    NodeData::StringLiteral { text } => format!("{:?}", ast.string_value(text)),
    NodeData::BinaryExpression {
      operator,
      left,
      right,
    } => {
      format!(
        "({} {} {})",
        operator.symbol(),
        shape(ast, left),
        shape(ast, right)
      )
    }
    NodeData::UnaryExpression { operator, argument } => {
      format!("({} {})", operator.symbol(), shape(ast, argument))
    }
    NodeData::UpdateExpression { operator, argument } => {
      let argument = shape(ast, argument);
      match operator {
        UpdateOp::PrefixIncrement => format!("(++ {argument})"),
        UpdateOp::PostfixIncrement => format!("({argument} ++)"),
        UpdateOp::PrefixDecrement => format!("(-- {argument})"),
        UpdateOp::PostfixDecrement => format!("({argument} --)"),
      }
    }
    NodeData::ParenthesizedExpression { expression } => {
      format!("(group {})", shape(ast, expression))
    }
    // 可选的一环在运算符前加 `?`：`(?. a b)`、`(?[] a b)`、`(?call f x)`。
    NodeData::StaticMemberExpression {
      object,
      property,
      optional,
    } => format!(
      "({}. {} {})",
      if optional { "?" } else { "" },
      shape(ast, object),
      shape(ast, property)
    ),
    NodeData::ComputedMemberExpression {
      object,
      property,
      optional,
    } => format!(
      "({}[] {} {})",
      if optional { "?" } else { "" },
      shape(ast, object),
      shape(ast, property)
    ),
    NodeData::ChainExpression { expression } => format!("(chain {})", shape(ast, expression)),
    NodeData::NonNullExpression { expression } => format!("({} !)", shape(ast, expression)),
    // `(as a (ref T))`、`(satisfies a (ref T))`，类型按 `types::describe` 书写。
    NodeData::AsExpression { expression, ty } => format!(
      "(as {} {})",
      shape(ast, expression),
      super::types::describe(ast, ty)
    ),
    NodeData::SatisfiesExpression { expression, ty } => format!(
      "(satisfies {} {})",
      shape(ast, expression),
      super::types::describe(ast, ty)
    ),
    // JSX：`(jsx <a 'x'="1" {...b}> "t" {c})`，结束标签不写出；JsxIdentifier 写作 `'a'`，作引用的标签名
    // 照常写作名称；类型实参写作 `<a<(ref T)>>`。
    NodeData::JsxElement {
      opening, children, ..
    } => {
      let children = ast.children(children);
      if children.is_empty() {
        format!("(jsx {})", shape(ast, opening))
      } else {
        format!(
          "(jsx {} {})",
          shape(ast, opening),
          shape_list(ast, children)
        )
      }
    }
    NodeData::JsxOpeningElement {
      name,
      type_arguments,
      attributes,
      self_closing,
    } => {
      let mut text = format!("<{}", shape(ast, name));
      let type_arguments = ast.children(type_arguments);
      if !type_arguments.is_empty() {
        let types: Vec<String> = type_arguments
          .iter()
          .map(|&ty| super::types::describe(ast, ty))
          .collect();
        text += &format!("<{}>", types.join(" "));
      }
      for &attribute in ast.children(attributes) {
        text += " ";
        text += &shape(ast, attribute);
      }
      text += if self_closing { " />" } else { ">" };
      text
    }
    NodeData::JsxFragment { children } => {
      let children = ast.children(children);
      if children.is_empty() {
        "(frag)".to_owned()
      } else {
        format!("(frag {})", shape_list(ast, children))
      }
    }
    NodeData::JsxAttribute { name, value } => match value {
      Some(value) => format!("{}={}", shape(ast, name), shape(ast, value)),
      None => shape(ast, name),
    },
    NodeData::JsxSpreadAttribute { argument } => format!("{{...{}}}", shape(ast, argument)),
    NodeData::JsxExpressionContainer { expression } => match expression {
      Some(expression) => format!("{{{}}}", shape(ast, expression)),
      None => "{}".to_owned(),
    },
    NodeData::JsxSpreadChild { expression } => format!("{{...{}}}", shape(ast, expression)),
    NodeData::JsxText { text } => format!("{:?}", ast.string_value(text)),
    NodeData::JsxIdentifier { text } => format!("'{}'", ast.text(text)),
    NodeData::JsxNamespacedName { namespace, name } => {
      format!("{}:{}", shape(ast, namespace), shape(ast, name))
    }
    // `(cast (ref T) a)`：尖括号类型断言 `<T>a`。
    NodeData::TypeAssertion { ty, expression } => format!(
      "(cast {} {})",
      super::types::describe(ast, ty),
      shape(ast, expression)
    ),
    // `(<> f (ref T) (ref U))`：带类型实参的表达式，类型按 `types::describe` 书写。
    NodeData::ExpressionWithTypeArguments {
      expression,
      type_arguments,
    } => {
      let mut text = format!("(<> {}", shape(ast, expression));
      for &argument in ast.children(type_arguments) {
        text.push(' ');
        text.push_str(&super::types::describe(ast, argument));
      }
      text.push(')');
      text
    }
    // `(tag f 模板元素数)`
    NodeData::TaggedTemplateExpression { tag, quasi } => {
      let NodeData::TemplateLiteral { quasis, .. } = ast.data(quasi) else {
        panic!("tagged template without a template literal");
      };
      format!("(tag {} {})", shape(ast, tag), ast.children(quasis).len())
    }
    NodeData::CallExpression {
      callee,
      arguments,
      optional,
    } => {
      let mut text = format!(
        "({}call {}",
        if optional { "?" } else { "" },
        shape(ast, callee)
      );
      for &argument in ast.children(arguments) {
        text.push(' ');
        text.push_str(&shape(ast, argument));
      }
      text.push(')');
      text
    }
    NodeData::AssignmentExpression {
      operator,
      left,
      right,
    } => format!(
      "({} {} {})",
      operator.symbol(),
      shape(ast, left),
      shape(ast, right)
    ),
    NodeData::ConditionalExpression {
      test,
      consequent,
      alternate,
    } => format!(
      "(? {} {} {})",
      shape(ast, test),
      shape(ast, consequent),
      shape(ast, alternate)
    ),
    NodeData::SequenceExpression { expressions } => {
      let mut text = "(,".to_owned();
      for &expression in ast.children(expressions) {
        text.push(' ');
        text.push_str(&shape(ast, expression));
      }
      text.push(')');
      text
    }
    // `(=> (a b) body)`、`(async=> (a) body)`；`{ … }` 体写作 `{语句数}`。
    NodeData::ArrowFunctionExpression {
      parameters,
      body,
      flags,
    } => {
      let body = match ast.data(body) {
        NodeData::BlockStatement { body } => format!("{{{}}}", ast.children(body).len()),
        _ => shape(ast, body),
      };
      format!(
        "({}=> ({}) {body})",
        if flags.is_async() { "async" } else { "" },
        shape_list(ast, ast.children(parameters)),
      )
    }
    // `(function f (a b) {语句数})`、`(async function (a) {0})`、`(function* g () {0})`。
    NodeData::FunctionExpression {
      name,
      parameters,
      body,
      flags,
    } => {
      let name = name.map_or(String::new(), |name| format!("{} ", shape(ast, name)));
      format!(
        "({}function{} {name}({}) {{{}}})",
        if flags.is_async() { "async " } else { "" },
        if flags.is_generator() { "*" } else { "" },
        shape_list(ast, ast.children(parameters)),
        ast.children(body).len(),
      )
    }
    // `[a <hole> (... b)]`、`(array-pattern a (rest b))`
    NodeData::ArrayExpression { elements } => {
      format!("[{}]", shape_list(ast, ast.children(elements)))
    }
    NodeData::ArrayPattern { elements } => {
      format!(
        "(array-pattern {})",
        shape_list(ast, ast.children(elements))
      )
    }
    // `{(init a 1) (shorthand b)}`、`(object-pattern (init a b))`
    NodeData::ObjectExpression { properties } => {
      format!("{{{}}}", shape_list(ast, ast.children(properties)))
    }
    NodeData::ObjectPattern { properties } => {
      format!(
        "(object-pattern {})",
        shape_list(ast, ast.children(properties))
      )
    }
    NodeData::Property {
      key,
      value,
      kind,
      computed,
    } => {
      let key = if computed {
        format!("[{}]", shape(ast, key))
      } else {
        shape(ast, key)
      };
      if value == key_id(ast, id) {
        format!("({} {key})", kind.symbol())
      } else {
        format!("({} {key} {})", kind.symbol(), shape(ast, value))
      }
    }
    NodeData::SpreadElement { argument } => format!("(... {})", shape(ast, argument)),
    NodeData::RestElement { argument } => format!("(rest {})", shape(ast, argument)),
    NodeData::AssignmentPattern { left, right } => {
      format!("(default {} {})", shape(ast, left), shape(ast, right))
    }
    NodeData::Elision => "<hole>".to_owned(),
    NodeData::ThisExpression => "this".to_owned(),
    NodeData::NewTarget => "new.target".to_owned(),
    NodeData::ImportMeta => "import.meta".to_owned(),
    NodeData::ImportExpression {
      phase,
      source,
      options,
      optional,
    } => {
      let callee = match phase {
        ImportPhase::Evaluation => "import",
        ImportPhase::Source => "import.source",
        ImportPhase::Defer if optional => "import.defer?.",
        ImportPhase::Defer => "import.defer",
        ImportPhase::Type => unreachable!("`import type` is a declaration"),
      };
      match options {
        Some(options) => format!("({callee} {} {})", shape(ast, source), shape(ast, options)),
        None => format!("({callee} {})", shape(ast, source)),
      }
    }
    NodeData::AwaitExpression { argument } => format!("(await {})", shape(ast, argument)),
    // `(yield)`、`(yield a)`、`(yield* a)`
    NodeData::YieldExpression { argument, delegate } => match argument {
      Some(argument) => format!(
        "(yield{} {})",
        if delegate { "*" } else { "" },
        shape(ast, argument)
      ),
      None => "(yield)".to_owned(),
    },
    NodeData::NewExpression { callee, arguments } => {
      let mut text = format!("(new {}", shape(ast, callee));
      for &argument in ast.children(arguments) {
        text.push(' ');
        text.push_str(&shape(ast, argument));
      }
      text.push(')');
      text
    }
    // `(class C (extends B) (method m (function () {0})) (field x 1))`，装饰器写作 `(class @d C)`
    NodeData::ClassExpression {
      decorators,
      name,
      super_class,
      body,
      ..
    }
    | NodeData::ClassDeclaration {
      decorators,
      name,
      super_class,
      body,
      ..
    } => {
      let mut text = "(class".to_owned();
      if decorators.is_some() {
        text.push(' ');
        text.push_str(decorator_shapes(ast, decorators).trim_end());
      }
      if let Some(name) = name {
        text.push(' ');
        text.push_str(&shape(ast, name));
      }
      if let Some(super_class) = super_class {
        text.push_str(&format!(" (extends {})", shape(ast, super_class)));
      }
      for &element in ast.children(body) {
        text.push(' ');
        text.push_str(&shape(ast, element));
      }
      text.push(')');
      text
    }
    // `(static get [a] (function () {0}))`、`(constructor constructor (function () {0}))`，装饰器
    // 写在最前：`(@d static method m …)`
    NodeData::MethodDefinition {
      decorators,
      key,
      value,
      kind,
      flags,
    } => format!(
      "({}{}{} {} {})",
      decorator_shapes(ast, decorators),
      if flags.is_static() { "static " } else { "" },
      kind.symbol(),
      class_key(ast, key, flags.is_computed()),
      shape(ast, value)
    ),
    // `(static-block 语句数)`
    NodeData::StaticBlock { body } => format!("(static-block {})", ast.children(body).len()),
    // `(field x)`、`(static field [a] 1)`、`(@d static accessor x 1)`
    NodeData::PropertyDefinition {
      decorators,
      key,
      value,
      flags,
    } => {
      let mut text = format!(
        "({}{}{} {}",
        decorator_shapes(ast, decorators),
        if flags.is_static() { "static " } else { "" },
        if flags.is_accessor() {
          "accessor"
        } else {
          "field"
        },
        class_key(ast, key, flags.is_computed())
      );
      if let Some(value) = value {
        text.push(' ');
        text.push_str(&shape(ast, value));
      }
      text.push(')');
      text
    }
    other => panic!("unexpected expression: {other:?}"),
  }
}

/// DecoratorList 中的装饰器，各写作 `@表达式` 并后接空格；没有装饰器时为空。
fn decorator_shapes(ast: &Ast<'_, '_>, decorators: Option<NodeId>) -> String {
  let Some(decorators) = decorators else {
    return String::new();
  };
  let NodeData::DecoratorList { decorators } = ast.data(decorators) else {
    panic!("expected a decorator list");
  };
  assert!(!ast.children(decorators).is_empty());
  ast
    .children(decorators)
    .iter()
    .map(|&decorator| match ast.data(decorator) {
      NodeData::Decorator { expression } => format!("@{} ", shape(ast, expression)),
      other => panic!("expected a decorator, got {other:?}"),
    })
    .collect()
}

/// class 元素的键：计算属性名写作 `[…]`。
fn class_key(ast: &Ast<'_, '_>, key: NodeId, computed: bool) -> String {
  if computed {
    format!("[{}]", shape(ast, key))
  } else {
    shape(ast, key)
  }
}

/// Property 节点的 `key`。
fn key_id(ast: &Ast<'_, '_>, property: NodeId) -> NodeId {
  match ast.data(property) {
    NodeData::Property { key, .. } => key,
    _ => unreachable!(),
  }
}

fn shape_list(ast: &Ast<'_, '_>, ids: &[NodeId]) -> String {
  ids
    .iter()
    .map(|&id| shape(ast, id))
    .collect::<Vec<_>>()
    .join(" ")
}

fn assert_shapes(cases: &[(&str, &str)]) {
  assert_shapes_with_options(cases, ParseOptions::default());
}

pub(super) fn assert_shapes_with_options(cases: &[(&str, &str)], options: ParseOptions) {
  for &(expression, expected) in cases {
    let source = format!("{PREFIX}{expression};");
    let arena = Bump::new();
    let ast = parse_with_options(&source, &arena, options).unwrap();
    let id = initializer(&ast);
    assert_eq!(shape(&ast, id), expected, "{expression:?}");
    assert_eq!(
      ast.span(id),
      Span::new(PREFIX.len(), PREFIX.len() + expression.len()),
      "{expression:?}"
    );
  }
}

#[test]
fn parses_binary_precedence_and_associativity() {
  assert_shapes(&[
    ("1+2+3", "(+ (+ 1 2) 3)"),
    ("1+2*3", "(+ 1 (* 2 3))"),
    ("1*2+3", "(+ (* 1 2) 3)"),
    ("8/4/2", "(/ (/ 8 4) 2)"),
    ("8/2*3", "(* (/ 8 2) 3)"),
    ("2**3**2", "(** 2 (** 3 2))"),
    ("2*3**2", "(* 2 (** 3 2))"),
    ("2**3*4", "(* (** 2 3) 4)"),
    ("a+b*c", "(+ a (* b c))"),
    ("null*true", "(* null true)"),
    ("\"中\"*2", "(* \"中\" 2)"),
  ]);
}

/// 在 JavaScript 与 TypeScript 模式下各检查一次。
fn assert_shapes_in_both_languages(cases: &[(&str, &str)]) {
  for language in [Language::JavaScript, Language::TypeScript] {
    let options = ParseOptions {
      language,
      ..ParseOptions::default()
    };
    assert_shapes_with_options(cases, options);
  }
}

#[test]
fn parses_every_binary_operator_at_its_precedence() {
  // ES2026 §13.6 ExponentiationExpression, §13.7 MultiplicativeExpression,
  // §13.7 MultiplicativeOperator, §13.8 AdditiveExpression, §13.9 ShiftExpression,
  // §13.10 RelationalExpression, §13.11 EqualityExpression, §13.12 BitwiseANDExpression,
  // §13.12 BitwiseXORExpression, §13.12 BitwiseORExpression, §13.13 LogicalANDExpression,
  // §13.13 LogicalORExpression; TypeScript main: tsc/internal/ast/precedence.go
  // (GetBinaryOperatorPrecedence). Levels from loosest to tightest. In TypeScript, every `<` here
  // must be ruled out as type arguments by the bounded lookahead (see relational_and_shift.rs).
  let levels: &[&[&str]] = &[
    &["||"],
    &["&&"],
    &["|"],
    &["^"],
    &["&"],
    &["==", "!=", "===", "!=="],
    &["<", ">", "<=", ">=", "in", "instanceof"],
    &["<<", ">>", ">>>"],
    &["+", "-"],
    &["*", "/", "%"],
  ];
  for (i, level) in levels.iter().enumerate() {
    for first in *level {
      for second in *level {
        assert_shapes_in_both_languages(&[(
          &format!("a {first} b {second} c"),
          &format!("({second} ({first} a b) c)"),
        )]);
      }
      for tighter in levels[i + 1..].iter().copied().flatten() {
        assert_shapes_in_both_languages(&[
          (
            &format!("a {first} b {tighter} c"),
            &format!("({first} a ({tighter} b c))"),
          ),
          (
            &format!("a {tighter} b {first} c"),
            &format!("({first} ({tighter} a b) c)"),
          ),
        ]);
      }
    }
  }
  assert_shapes_in_both_languages(&[
    ("a ?? b ?? c", "(?? (?? a b) c)"),
    ("a ?? b | c", "(?? a (| b c))"),
    ("a % b ** c", "(% a (** b c))"),
    ("-a % b", "(% (- a) b)"),
    // ES2026 §12: longest match.
    ("1-2", "(- 1 2)"),
    ("1 - -2", "(- 1 (- 2))"),
    ("a---b", "(- (a --) b)"),
    ("a - --b", "(- a (-- b))"),
    ("a!=b", "(!= a b)"),
  ]);
}

#[test]
fn preserves_new_binary_operator_spans_and_flat_chains() {
  let source = "var x =  a /**/ instanceof  b ;";
  let ast_arena = Bump::new();
  let ast = parse(source, &ast_arena).unwrap();
  let id = initializer(&ast);
  assert_eq!(ast.source_text(ast.span(id)), "a /**/ instanceof  b");

  // 左结合长链不累计嵌套层数
  for operator in ["-", "&&", "??"] {
    let source = format!("{PREFIX}a{};", format!(" {operator} a").repeat(5_000));
    assert!(parse(&source, &Bump::new()).is_ok(), "{operator}");
  }
}

#[test]
fn rejects_mixed_nullish_coalescing() {
  // ES2026 §13.13 ShortCircuitExpression is LogicalORExpression or §13.13 CoalesceExpression,
  // whose §13.13 CoalesceExpressionHead is another CoalesceExpression or a
  // BitwiseORExpression: `??` cannot take an unparenthesized `&&`/`||` operand. Test262 at the pinned commit:
  // https://github.com/tc39/test262/tree/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/expressions/coalesce
  // (cannot-chain-head/tail-with-logical-and/or, chainable-if-parenthesis-covered-*).
  // TypeScript main: tsc/internal/checker/checker.go (checkNullishCoalesceOperands, TS5076),
  // tsc/testdata/baselines/reference/conformance/nullishCoalescingOperator5.errors.txt.
  for (expression, offset) in [
    ("a ?? b || c;", 0),
    ("a || b ?? c;", 0),
    ("a ?? b && c;", 5),
    ("a && b ?? c;", 0),
    ("(a && b ?? c);", 1),
    ("d || a && b ?? c;", 0),
    ("a ?? b ?? c || d;", 0),
    ("a && b ?? c\nvar y;", 0),
    ("a && b ?? c, y;", 0),
  ] {
    for language in [Language::JavaScript, Language::TypeScript] {
      let options = ParseOptions {
        language,
        ..ParseOptions::default()
      };
      assert_error_with_options(
        options,
        expression,
        offset,
        ParseErrorKind::MixedNullishCoalescing,
      );
    }
  }
  assert_shapes_in_both_languages(&[
    ("a ?? (b || c)", "(?? a (group (|| b c)))"),
    ("(a ?? b) || c", "(|| (group (?? a b)) c)"),
    ("(a || b) ?? c", "(?? (group (|| a b)) c)"),
    ("a || (b ?? c)", "(|| a (group (?? b c)))"),
    ("a ?? (b && c)", "(?? a (group (&& b c)))"),
    ("(a ?? b) && c", "(&& (group (?? a b)) c)"),
    ("(a && b) ?? c", "(?? (group (&& a b)) c)"),
    ("a && (b ?? c)", "(&& a (group (?? b c)))"),
  ]);
}

#[test]
fn nullish_mixing_that_only_javascript_rejects() {
  // ES2026 §13.13 rejects all of these. TypeScript main: checkNullishCoalesceOperands
  // (tsc/internal/checker/checker.go) skips the operands of a `??` nested in another binary
  // expression, and skips the right operand when the left one is a binary expression.
  // 上游未找到对应基线；用 main 构建的 tsc 实测，下列形式均不报 TS5076。
  let javascript = ParseOptions {
    language: Language::JavaScript,
    ..ParseOptions::default()
  };
  for (expression, shape, offset) in [
    ("a && b ?? c ?? d", "(?? (?? (&& a b) c) d)", 0),
    ("a || b ?? c ?? d", "(?? (?? (|| a b) c) d)", 0),
    ("a ?? b && c ?? d", "(?? (?? a (&& b c)) d)", 5),
    ("a ?? b ?? c && d", "(?? (?? a b) (&& c d))", 10),
    ("a == b ?? c && d", "(?? (== a b) (&& c d))", 10),
    // 调用在右操作数内部，内层 `??` 的父节点仍是 `??`
    ("a && b ?? c(d) ?? e", "(?? (?? (&& a b) (call c d)) e)", 0),
  ] {
    assert_shapes(&[(expression, shape)]);
    assert_error_with_options(
      javascript,
      &format!("{expression};"),
      offset,
      ParseErrorKind::MixedNullishCoalescing,
    );
  }
  // tsc 中逗号是二元表达式：括号里的 `a && b ?? c, d` 不报 TS5076。
  let source = format!("{PREFIX}(a && b ?? c, d);");
  let arena = Bump::new();
  parse(&source, &arena).unwrap();
  // `a && b ?? c = d` 的左侧不是 LeftHandSideExpression，两种模式都是语法错误。
  assert_error(
    "a && b ?? c = d;",
    0,
    ParseErrorKind::InvalidAssignmentTarget,
  );
  // `as` 断言在 `??` 的右操作数之内；`(a && b) ?? (c as T)` 的父节点是 `??`，tsc 不检查。
  let typescript = ParseOptions {
    language: Language::TypeScript,
    ..ParseOptions::default()
  };
  assert_shapes_with_options(
    &[(
      "a && b ?? c as T ?? e",
      "(?? (?? (&& a b) (as c (ref T))) e)",
    )],
    typescript,
  );
  // 断言之后提前结束（microsoft/TypeScript#63527）：`??` 的父节点是 `*`，同样不检查。
  assert_shapes_with_options(
    &[(
      "(a && b ?? c + d as T * e)",
      "(group (* (?? (&& a b) (as (+ c d) (ref T))) e))",
    )],
    typescript,
  );
  // 父节点是条件表达式时检查（TS5076）。
  assert_error_with_options(
    typescript,
    "a && b ?? c as T ? d : e;",
    0,
    ParseErrorKind::MixedNullishCoalescing,
  );
}

#[test]
fn parses_groups_and_unary_expressions() {
  assert_shapes(&[
    ("(1)+2", "(+ (group 1) 2)"),
    ("(1+2)*3", "(* (group (+ 1 2)) 3)"),
    ("((1))", "(group (group 1))"),
    ("-((1))", "(- (group (group 1)))"),
    ("-2", "(- 2)"),
    ("-2*3", "(* (- 2) 3)"),
    ("1+-2", "(+ 1 (- 2))"),
    ("+ +2", "(+ (+ 2))"),
    ("- -2", "(- (- 2))"),
    ("x + +y", "(+ x (+ y))"),
    ("2**-2", "(** 2 (- 2))"),
    ("2**+2", "(** 2 (+ 2))"),
    ("(-2)**2", "(** (group (- 2)) 2)"),
    ("-(2**2)", "(- (group (** 2 2)))"),
    ("(2**3)**2", "(** (group (** 2 3)) 2)"),
    ("2**(-2)**3", "(** 2 (** (group (- 2)) 3))"),
  ]);
}

#[test]
fn parses_prefix_and_postfix_updates_with_correct_precedence() {
  // Release comparison with cb60986 on arm64, Rust 1.100.0. Build each library
  // with `cargo build --release --locked -p unos-parser` and link the same Rust
  // harness with `rustc --edition=2021 -O bench.rs -L dependency="$release/deps"
  // --extern unos_parser="$release/libunos_parser.rlib" --extern bumpalo="$bumpalo_rlib" -o bench`.
  // The harness parses "var a = b + c * d;\n".repeat(20_000) in a fresh arena,
  // then times wire encoding separately. Each run warms up 5 times and samples
  // 30 times. Median of three run medians (before → after): parse 4.097 → 4.075 ms,
  // wire 0.575 → 0.576 ms.
  // After adding --, the same comparison with c81aa5d measured
  // parse 4.076 → 4.097 ms and wire 0.579 → 0.579 ms.
  // ES2026 §8.6.4, §13.4, §13.5, §13.6, §13.8. TypeScript main equivalents:
  // tsc/internal/parser/parser.go (parseUpdateExpression and parseUnaryExpressionOrHigher).
  // tsc/testdata/tests/cases/compiler/prefixIncrementAsOperandOfPlusExpression.ts
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/expressions/postfix-increment/target-cover-id.js
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/expressions/postfix-decrement/target-cover-id.js
  let cases = [
    ("++a", "(++ a)"),
    ("a++", "(a ++)"),
    ("(a)++", "((group a) ++)"),
    ("++((a))", "(++ (group (group a)))"),
    (r"++\u{3B1}", "(++ α)"),
    ("1+ ++a", "(+ 1 (++ a))"),
    ("a+++2", "(+ (a ++) 2)"),
    ("+ ++a", "(+ (++ a))"),
    ("-a++", "(- (a ++))"),
    ("++a**2", "(** (++ a) 2)"),
    ("a++**2", "(** (a ++) 2)"),
    ("2**++a", "(** 2 (++ a))"),
    ("a/*注*/++", "(a ++)"),
    ("++/*\n*/a", "(++ a)"),
    ("--a", "(-- a)"),
    ("a--", "(a --)"),
    ("(a)--", "((group a) --)"),
    ("--((a))", "(-- (group (group a)))"),
    ("++a + b--", "(+ (++ a) (b --))"),
    ("--a**b++", "(** (-- a) (b ++))"),
    ("--a**2", "(** (-- a) 2)"),
    ("a--**2", "(** (a --) 2)"),
    ("2**--a", "(** 2 (-- a))"),
    ("a--+b", "(+ (a --) b)"),
    ("- --a", "(- (-- a))"),
    ("-a--", "(- (a --))"),
    ("a/*注*/--", "(a --)"),
    ("--/*\n*/a", "(-- a)"),
  ];
  for language in [Language::JavaScript, Language::TypeScript] {
    assert_shapes_with_options(
      &cases,
      ParseOptions {
        language,
        ..ParseOptions::default()
      },
    );
  }
}

#[test]
fn preserves_update_and_argument_byte_spans() {
  for (prefix, argument, suffix, operator) in [
    ("++ /*注*/ ", "((α))", "", UpdateOp::PrefixIncrement),
    ("", "(β)", " /*注*/ ++", UpdateOp::PostfixIncrement),
    ("-- /*注*/ ", "((α))", "", UpdateOp::PrefixDecrement),
    ("", "(β)", " /*注*/ --", UpdateOp::PostfixDecrement),
  ] {
    let source = format!("{PREFIX}{prefix}{argument}{suffix};");
    let arena = Bump::new();
    let ast = parse(&source, &arena).unwrap();
    let update = initializer(&ast);
    let NodeData::UpdateExpression {
      operator: actual_operator,
      argument: argument_id,
    } = ast.data(update)
    else {
      panic!("expected an update expression for {source:?}");
    };
    let argument_start = PREFIX.len() + prefix.len();
    assert_eq!(actual_operator, operator, "{source:?}");
    assert_eq!(ast.span(update), Span::new(PREFIX.len(), source.len() - 1));
    assert_eq!(
      ast.span(argument_id),
      Span::new(argument_start, argument_start + argument.len()),
    );
  }
}

#[test]
fn parses_updates_as_return_arguments() {
  for (expression, expected) in [("++a", "(++ a)"), ("--a", "(-- a)"), ("a--", "(a --)")] {
    let source = format!("function f(a) {{ return {expression}; }}");
    let arena = Bump::new();
    let ast = parse(&source, &arena).unwrap();
    let NodeData::Program { statements } = ast.data(ast.root()) else {
      panic!("expected a program");
    };
    let [function] = ast.children(statements) else {
      panic!("expected one function");
    };
    let NodeData::FunctionDeclaration { body, .. } = ast.data(*function) else {
      panic!("expected a function declaration");
    };
    let [statement] = ast.children(body) else {
      panic!("expected one statement in the function body");
    };
    let NodeData::ReturnStatement {
      argument: Some(argument),
    } = ast.data(*statement)
    else {
      panic!("expected a return statement");
    };
    assert_eq!(shape(&ast, argument), expected, "{source:?}");
    assert_eq!(
      ast.source_text(ast.span(argument)),
      expression,
      "{source:?}"
    );
  }
}

#[test]
fn preserves_group_unary_and_literal_spans() {
  // ES2026 §13.2 ParenthesizedExpression 保留为节点，Span 包含两侧括号。
  let source = format!("{PREFIX}(1)+2;");
  let arena = Bump::new();
  let ast = parse(&source, &arena).unwrap();
  let root = initializer(&ast);
  let NodeData::BinaryExpression { left, right, .. } = ast.data(root) else {
    panic!("binary expression expected");
  };
  let NodeData::ParenthesizedExpression { expression: number } = ast.data(left) else {
    panic!("group expected");
  };
  for (id, start, end) in [(root, 0, 5), (left, 0, 3), (number, 1, 2), (right, 4, 5)] {
    assert_eq!(
      ast.span(id),
      Span::new(PREFIX.len() + start, PREFIX.len() + end)
    );
  }

  type SpanCase<'a> = (&'a str, &'a [(usize, usize)], f64);
  let cases: &[SpanCase<'_>] = &[
    ("((1))", &[(0, 5), (1, 4), (2, 3)], 1.0),
    ("-((1))", &[(0, 6), (1, 6), (2, 5), (3, 4)], 1.0),
    ("-2", &[(0, 2), (1, 2)], 2.0),
  ];
  for &(expression, spans, value) in cases {
    let source = format!("{PREFIX}{expression};");
    let arena = Bump::new();
    let ast = parse(&source, &arena).unwrap();
    let mut id = initializer(&ast);
    for (index, &(start, end)) in spans.iter().enumerate() {
      assert_eq!(
        ast.span(id),
        Span::new(PREFIX.len() + start, PREFIX.len() + end),
        "{expression:?}, node {index}"
      );
      if index + 1 < spans.len() {
        id = match ast.data(id) {
          NodeData::ParenthesizedExpression { expression } => expression,
          NodeData::UnaryExpression { argument, .. } => argument,
          other => panic!("wrapper expected, got {other:?}"),
        };
      }
    }
    assert_eq!(ast.data(id), NodeData::NumberLiteral { value });
  }
}

fn assert_error(tail: &str, offset: usize, kind: ParseErrorKind) {
  assert_error_with_options(ParseOptions::default(), tail, offset, kind);
}

pub(super) fn assert_error_with_options(
  options: ParseOptions,
  tail: &str,
  offset: usize,
  kind: ParseErrorKind,
) {
  let source = format!("{PREFIX}{tail}");
  let arena = Bump::new();
  let Err(error) = parse_with_options(&source, &arena, options) else {
    panic!("expected an error for {source:?}");
  };
  assert_eq!(error.offset as usize, PREFIX.len() + offset, "{source:?}");
  assert_eq!(error.kind, kind, "{source:?}");
}

#[test]
fn reports_expression_errors_at_the_relevant_token() {
  use ParseErrorKind::{ExpectedExpression, UnaryBeforeExponentiation, UnexpectedToken};
  use TokenKind::{Eof, Number, RParen, Semi};

  let close = |found| UnexpectedToken {
    expected: RParen,
    found,
  };
  let semi = |found| UnexpectedToken {
    expected: Semi,
    found,
  };
  for (tail, offset, kind) in [
    (";", 0, ExpectedExpression),
    ("1+;", 2, ExpectedExpression),
    ("1*;", 2, ExpectedExpression),
    ("1/;", 2, ExpectedExpression),
    ("1**;", 3, ExpectedExpression),
    ("2**-;", 4, ExpectedExpression),
    // `()` is only an arrow parameter list (ES2026 §15.3), so `=>` must follow.
    (
      "();",
      2,
      UnexpectedToken {
        expected: TokenKind::Arrow,
        found: TokenKind::Semi,
      },
    ),
    ("(;", 1, ExpectedExpression),
    ("(1+);", 3, ExpectedExpression),
    ("(1;", 2, close(Semi)),
    ("1);", 1, semi(RParen)),
    ("1 2;", 2, semi(Number)),
    ("", 0, ExpectedExpression),
    ("1+", 2, ExpectedExpression),
    ("1**", 3, ExpectedExpression),
    ("2**-", 4, ExpectedExpression),
    ("(1", 2, close(Eof)),
    ("-2**2;", 2, UnaryBeforeExponentiation),
    ("+2**2;", 2, UnaryBeforeExponentiation),
    ("2**-2**3;", 5, UnaryBeforeExponentiation),
    ("(-2**2);", 3, UnaryBeforeExponentiation),
    ("-(2)**2;", 4, UnaryBeforeExponentiation),
    ("2***3;", 3, ExpectedExpression),
    ("a %;", 3, ExpectedExpression),
    ("&& a;", 0, ExpectedExpression),
    ("a || ?? b;", 5, ExpectedExpression),
    ("a in;", 4, ExpectedExpression),
    ("2 * *3;", 4, ExpectedExpression),
    // Separated by a space, `/` is division and `=` cannot start its right operand.
    ("1 / = 2;", 4, ExpectedExpression),
  ] {
    assert_error(tail, offset, kind);
  }
}

#[test]
fn postfix_updates_require_the_same_line() {
  // ES2026 §12.3, §12.4 and §13.4. TypeScript main checks the same restriction
  // in tsc/internal/parser/parser.go (parseUpdateExpression).
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/expressions/postfix-increment/line-terminator-line-feed.js
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/expressions/postfix-decrement/line-terminator-line-feed.js
  for (gap, byte_len) in [
    ("\n", 1),
    ("\r", 1),
    ("\r\n", 2),
    ("\u{2028}", 3),
    ("\u{2029}", 3),
    ("/*\n*/", 5),
    ("//注\n", 6),
  ] {
    for (spelling, found) in [("++", TokenKind::PlusPlus), ("--", TokenKind::MinusMinus)] {
      let tail = format!("(a{gap}{spelling});");
      for language in [Language::JavaScript, Language::TypeScript] {
        assert_error_with_options(
          ParseOptions {
            language,
            ..ParseOptions::default()
          },
          &tail,
          2 + byte_len,
          ParseErrorKind::UnexpectedToken {
            expected: TokenKind::RParen,
            found,
          },
        );
      }
    }
  }
}

#[test]
fn reports_update_grammar_errors() {
  // ES2026 §13.4–§13.6. A postfix update consumes one operator. The ** grammar
  // excludes an unparenthesized unary - expression on the left.
  let extra_operator = |found| ParseErrorKind::UnexpectedToken {
    expected: TokenKind::Semi,
    found,
  };
  for language in [Language::JavaScript, Language::TypeScript] {
    let options = ParseOptions {
      language,
      ..ParseOptions::default()
    };
    for (tail, offset, kind) in [
      ("++;", 2, ParseErrorKind::ExpectedExpression),
      ("--;", 2, ParseErrorKind::ExpectedExpression),
      ("a++++;", 3, extra_operator(TokenKind::PlusPlus)),
      ("a----;", 3, extra_operator(TokenKind::MinusMinus)),
      ("a--++;", 3, extra_operator(TokenKind::PlusPlus)),
      ("a++--;", 3, extra_operator(TokenKind::MinusMinus)),
      ("-a++**2;", 4, ParseErrorKind::UnaryBeforeExponentiation),
      ("-a--**2;", 4, ParseErrorKind::UnaryBeforeExponentiation),
    ] {
      assert_error_with_options(options, tail, offset, kind);
    }
  }
}

#[test]
fn counts_only_prefix_updates_toward_nesting_depth() {
  for language in [Language::JavaScript, Language::TypeScript] {
    let options = ParseOptions {
      language,
      max_nesting_depth: 1,
      ..ParseOptions::default()
    };
    let raised = ParseOptions {
      max_nesting_depth: 2,
      ..options
    };
    for (prefix, postfix) in [("++a;", "a++;"), ("--a;", "a--;")] {
      let postfix_source = format!("{PREFIX}{postfix}");
      assert!(parse_with_options(&postfix_source, &Bump::new(), options).is_ok());
      assert_error_with_options(
        options,
        prefix,
        2,
        ParseErrorKind::NestingTooDeep { limit: 1 },
      );
      let prefix_source = format!("{PREFIX}{prefix}");
      assert!(parse_with_options(&prefix_source, &Bump::new(), raised).is_ok());
    }
  }
}

#[test]
fn literal_assignment_targets_are_rejected_only_in_javascript() {
  // ES2026 §13.15.1：字面量的 AssignmentTargetType 是 invalid；`2**=3` 中 `**=` 是一个 token。
  // TypeScript 中这些是 checker 的 TS2364，不是语法诊断（见 assignments.rs）。
  // https://github.com/tc39/test262/blob/2e58f87d8350ad51224617a041c6e041d52f8444/test/language/expressions/compound-assignment/div-non-simple.js
  let javascript = ParseOptions {
    language: Language::JavaScript,
    ..ParseOptions::default()
  };
  let typescript = ParseOptions {
    language: Language::TypeScript,
    ..ParseOptions::default()
  };
  for expression in ["2**=3", "1=2", "1 += 2", "1 /= 1"] {
    let tail = format!("{expression};");
    assert_error_with_options(
      javascript,
      &tail,
      0,
      ParseErrorKind::InvalidAssignmentTarget,
    );
    let source = format!("{PREFIX}{tail}");
    let arena = Bump::new();
    parse_with_options(&source, &arena, typescript).unwrap();
  }
}

#[test]
fn limits_nesting_depth_instead_of_overflowing_the_stack() {
  use crate::DEFAULT_MAX_NESTING_DEPTH;

  // Pin the stack to the default spawned-thread size so this check covers
  // debug builds without depending on the platform's main-thread stack.
  std::thread::Builder::new()
    .stack_size(2 * 1024 * 1024)
    .spawn(|| {
      let limit = DEFAULT_MAX_NESTING_DEPTH as usize;

      // The initializer itself uses one level, so `limit - 1` groups fit.
      let source = format!("{PREFIX}{};", nested_parens(limit - 1));
      let arena = Bump::new();
      assert!(parse(&source, &arena).is_ok());

      // Inputs at and far beyond the limit report the same diagnostic; the
      // deep ones used to abort the process with a stack overflow.
      for depth in [limit, 200_000] {
        assert_error(
          &format!("{};", nested_parens(depth)),
          limit,
          ParseErrorKind::NestingTooDeep {
            limit: DEFAULT_MAX_NESTING_DEPTH,
          },
        );
        // Spaces keep adjacent signs from lexing as `--`.
        assert_error(
          &format!("{}1;", "- ".repeat(depth)),
          2 * limit,
          ParseErrorKind::NestingTooDeep {
            limit: DEFAULT_MAX_NESTING_DEPTH,
          },
        );
        assert_error(
          &format!("2{};", "**2".repeat(depth)),
          3 * limit,
          ParseErrorKind::NestingTooDeep {
            limit: DEFAULT_MAX_NESTING_DEPTH,
          },
        );
      }
    })
    .unwrap()
    .join()
    .unwrap();
}

#[test]
fn every_nesting_form_fits_the_debug_stack_budget() {
  use crate::DEFAULT_MAX_NESTING_DEPTH;

  // 各种递归形式都要在默认上限处报 NestingTooDeep，而不是先耗尽栈。CI 的 Windows 测试线程栈
  // 是 2 MiB，debug 栈帧比 Linux 大约 8%：Linux 需要约 1.9 MiB 的 300 层模板替换曾让 Windows
  // 溢出。这里固定 1.75 MiB，Linux 上先于 Windows 暴露回退。
  std::thread::Builder::new()
    .stack_size(7 * 256 * 1024)
    .spawn(|| {
      let depth = DEFAULT_MAX_NESTING_DEPTH as usize + 44;
      let nested = |open: &str, close: &str| {
        format!("var a = {}x{};", open.repeat(depth), close.repeat(depth))
      };
      for source in [
        nested("(", ")"),
        nested("f(", ")"),
        nested("`${", "}`"),
        nested("[", "]"),
        nested("{ a: ", " }"),
        nested("a[", "]"),
        nested("x => ", ""),
        format!("var a = {}x;", "!".repeat(depth)),
        format!("{}{}", "{".repeat(depth), "}".repeat(depth)),
        format!("{}x;", "if (a) ".repeat(depth)),
        format!("{}{}", "function f() {".repeat(depth), "}".repeat(depth)),
        format!("{}{}", "({ m() {".repeat(depth), "} })".repeat(depth)),
        format!("{}{}", "class A { m() {".repeat(depth), "} }".repeat(depth)),
        format!("{}{}", "() => {".repeat(depth), "}".repeat(depth)),
      ] {
        let error = parse(&source, &Bump::new()).unwrap_err();
        assert!(
          matches!(error.kind, ParseErrorKind::NestingTooDeep { .. }),
          "{}: {error}",
          &source[..20]
        );
      }
    })
    .unwrap()
    .join()
    .unwrap();
}

/// `depth` 层括号包住的 `1`
fn nested_parens(depth: usize) -> String {
  format!("{}1{}", "(".repeat(depth), ")".repeat(depth))
}

#[test]
fn nesting_limit_is_configurable() {
  use crate::DEFAULT_MAX_NESTING_DEPTH;
  use ParseErrorKind::NestingTooDeep;

  // 最外层表达式计一层，每个括号再加一层：上限 3 容得下两层括号
  let options = ParseOptions {
    max_nesting_depth: 3,
    ..ParseOptions::default()
  };
  let source = format!("{PREFIX}{};", nested_parens(2));
  assert!(parse_with_options(&source, &Bump::new(), options).is_ok());
  let tail = format!("{};", nested_parens(3));
  assert_error_with_options(options, &tail, 3, NestingTooDeep { limit: 3 });

  // 上限 0 拒绝任何表达式，诊断指向表达式开头；函数边界同样计一层，诊断指向 `(`。不含
  // 表达式与函数的程序不受影响
  let zero = ParseOptions {
    max_nesting_depth: 0,
    ..ParseOptions::default()
  };
  assert_error_with_options(zero, "1;", 0, NestingTooDeep { limit: 0 });
  let error = parse_with_options("function f(a) {}", &Bump::new(), zero).unwrap_err();
  assert_eq!(
    (error.offset, error.kind),
    (10, NestingTooDeep { limit: 0 })
  );
  assert!(parse_with_options("var a; ;", &Bump::new(), zero).is_ok());

  // 调高上限后，默认配置下超限的输入可以解析。与默认上限的测试一样固定 2 MiB 线程栈
  std::thread::Builder::new()
    .stack_size(2 * 1024 * 1024)
    .spawn(|| {
      let limit = DEFAULT_MAX_NESTING_DEPTH as usize;
      let tail = format!("{};", nested_parens(limit));
      let too_deep = NestingTooDeep {
        limit: DEFAULT_MAX_NESTING_DEPTH,
      };
      assert_error(&tail, limit, too_deep);
      let raised = ParseOptions {
        max_nesting_depth: DEFAULT_MAX_NESTING_DEPTH + 1,
        ..ParseOptions::default()
      };
      let source = format!("{PREFIX}{tail}");
      assert!(parse_with_options(&source, &Bump::new(), raised).is_ok());
    })
    .unwrap()
    .join()
    .unwrap();
}

#[test]
fn primary_literals() {
  // ES2026 §13.2.3 Literal：NullLiteral、BooleanLiteral、NumericLiteral、StringLiteral 都是
  // PrimaryExpression。
  assert_shapes_in_both_languages(&[
    ("null", "null"),
    ("true", "true"),
    ("false", "false"),
    ("1", "1"),
    ("'a'", "\"a\""),
  ]);
}

#[test]
fn parenthesized_cover_must_be_an_expression_unless_an_arrow_follows() {
  // ES2026 §13.2.9.1 EE#1：不是箭头参数时，CoverParenthesizedExpressionAndArrowParameterList
  // 必须覆盖 ParenthesizedExpression；`()`、尾逗号与剩余元素只属于 ArrowFormalParameters
  // （§15.3）。位置是 `)` 之后缺少 `=>` 的 token。TypeScript main 的
  // `parseParenthesizedArrowFunctionExpression` 同样只把它们当作箭头参数。
  // §13.2 CoverParenthesizedExpressionAndArrowParameterList 的每种形式各有一例，后跟箭头时都接受。
  for language in [Language::JavaScript, Language::TypeScript] {
    let options = ParseOptions::default().with_language(language);
    for (source, offset, found) in [
      ("();", 2, TokenKind::Semi),
      ("(a,);", 4, TokenKind::Semi),
      ("(...a);", 6, TokenKind::Semi),
      ("(a, ...b);", 9, TokenKind::Semi),
      ("x = (a, ...[b]) + 1;", 16, TokenKind::Plus),
    ] {
      let arena = Bump::new();
      let error = parse_with_options(source, &arena, options).unwrap_err();
      assert_eq!(
        (error.offset as usize, error.kind),
        (
          offset,
          ParseErrorKind::UnexpectedToken {
            expected: TokenKind::Arrow,
            found,
          }
        ),
        "{language:?} {source:?}"
      );
    }
    for source in ["(a, b);", "(a,) => a;", "(...a) => a;", "() => 1;"] {
      let arena = Bump::new();
      parse_with_options(source, &arena, options)
        .unwrap_or_else(|error| panic!("{language:?} {source:?}: {error}"));
    }
  }
}
