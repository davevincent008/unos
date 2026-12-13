//! 函数的 TypeScript 签名部分（类型参数、返回类型）的 AST 布局：载荷已用满 24 字节，签名节点
//! 放在 extras 中参数列表之前，由 `FunctionFlags` 的两位标出（见 `Ast::function_signature`）。
//!
//! 解析器要到阶段四才产生签名节点，这里手工构造 AST，用 `KeywordType` 节点代替类型参数与返回
//! 类型的节点。

use crate::ast::{
  Ast, FunctionFlags, FunctionSignature, KeywordTypeKind, NodeData, NodeId, Span, TextRef,
};
use crate::parse;
use bumpalo::Bump;

pub(super) const SOURCE: &str = "function f<number>(a): string {}";

fn span_of(text: &str) -> Span {
  let start = SOURCE.find(text).unwrap();
  Span::new(start, start + text.len())
}

/// 手工构造 `function f<number>(a): string {}`，按 `type_parameters`、`return_type` 决定签名
/// 节点是否存在。返回 AST 与函数节点。
pub(super) fn build(
  arena: &Bump,
  type_parameters: bool,
  return_type: bool,
) -> (Ast<'_, '_>, NodeId) {
  let mut ast = Ast::new(SOURCE, arena);
  let identifier = |ast: &mut Ast<'_, '_>, text: &str| {
    let span = span_of(text);
    ast.add_node(
      NodeData::Identifier {
        text: TextRef::Source(span),
      },
      span,
    )
  };
  let keyword = |ast: &mut Ast<'_, '_>, text: &str, kind| {
    ast.add_node(NodeData::KeywordType { kind }, span_of(text))
  };
  let name = identifier(&mut ast, "f");
  let signature = FunctionSignature {
    type_parameters: type_parameters.then(|| keyword(&mut ast, "number", KeywordTypeKind::Number)),
    return_type: return_type.then(|| keyword(&mut ast, "string", KeywordTypeKind::String)),
  };
  let parameter = identifier(&mut ast, "a");
  let (parameters, signature_flags) = ast.add_function_parameters(signature, &[parameter]);
  let body = ast.add_children(&[]);
  let function = ast.add_node(
    NodeData::FunctionDeclaration {
      name: Some(name),
      parameters,
      body,
      flags: FunctionFlags::ASYNC.with(signature_flags),
    },
    Span::new(0, SOURCE.len()),
  );
  let statements = ast.add_children(&[function]);
  let root = ast.add_node(NodeData::Program { statements }, Span::new(0, SOURCE.len()));
  ast.set_root(root);
  (ast, function)
}

fn keyword_kind(ast: &Ast<'_, '_>, id: Option<NodeId>) -> Option<KeywordTypeKind> {
  id.map(|id| match ast.data(id) {
    NodeData::KeywordType { kind } => kind,
    other => panic!("expected a keyword type, got {other:?}"),
  })
}

#[test]
fn signature_nodes_precede_the_parameter_list() {
  for (type_parameters, return_type) in [(false, false), (true, false), (false, true), (true, true)]
  {
    let arena = Bump::new();
    let (ast, function) = build(&arena, type_parameters, return_type);
    let NodeData::FunctionDeclaration {
      parameters, flags, ..
    } = ast.data(function)
    else {
      panic!("function declaration expected");
    };
    let case = (type_parameters, return_type);
    assert_eq!(
      flags.contains(FunctionFlags::TYPE_PARAMETERS),
      type_parameters,
      "{case:?}"
    );
    assert_eq!(
      flags.contains(FunctionFlags::RETURN_TYPE),
      return_type,
      "{case:?}"
    );
    // 签名位不改变原有的修饰符，也不算作 async 或 generator 以外的函数种类。
    assert!(flags.is_async() && !flags.is_generator(), "{case:?}");
    let [parameter] = ast.children(parameters) else {
      panic!("{case:?}: one parameter expected");
    };
    assert_eq!(ast.span(*parameter), span_of("a"), "{case:?}");

    let signature = ast.function_signature(function).unwrap();
    assert_eq!(
      keyword_kind(&ast, signature.type_parameters),
      type_parameters.then_some(KeywordTypeKind::Number),
      "{case:?}"
    );
    assert_eq!(
      keyword_kind(&ast, signature.return_type),
      return_type.then_some(KeywordTypeKind::String),
      "{case:?}"
    );
    // extras 中依次是类型参数、返回类型、参数。
    let prefix = usize::from(type_parameters) + usize::from(return_type);
    let start = parameters.start as usize;
    let expected: Vec<NodeId> = [signature.type_parameters, signature.return_type]
      .into_iter()
      .flatten()
      .chain([*parameter])
      .collect();
    assert_eq!(
      ast.extras()[start - prefix..=start],
      expected[..],
      "{case:?}"
    );
  }
}

#[test]
fn javascript_functions_have_no_signature() {
  // 解析出的 JavaScript 函数两位都不置位；非函数节点没有签名。
  let arena = Bump::new();
  let ast = parse(
    "function f(a) {} (function (b) {}); (c) => c; async function* g() {}",
    &arena,
  )
  .unwrap();
  let mut functions = 0;
  for (index, data) in ast.node_data().iter().enumerate() {
    let id = NodeId::new(u32::try_from(index).unwrap());
    match data {
      NodeData::FunctionDeclaration { flags, .. }
      | NodeData::FunctionExpression { flags, .. }
      | NodeData::ArrowFunctionExpression { flags, .. } => {
        functions += 1;
        assert!(!flags.contains(FunctionFlags::TYPE_PARAMETERS));
        assert!(!flags.contains(FunctionFlags::RETURN_TYPE));
        assert_eq!(
          ast.function_signature(id),
          Some(FunctionSignature::default())
        );
      }
      _ => assert_eq!(ast.function_signature(id), None, "{data:?}"),
    }
  }
  assert_eq!(functions, 4);
}

#[test]
fn debug_tree_prints_signature_nodes_after_the_fields() {
  let arena = Bump::new();
  let (ast, _) = build(&arena, true, true);
  let tree = format!("{:?}", ast.tree());
  assert!(
    tree.contains(concat!(
      "flags: FunctionFlags[async | type_parameters | return_type], ",
      "type_parameters: KeywordType { span: 11..17, kind: Number }, ",
      "return_type: KeywordType { span: 23..29, kind: String } }"
    )),
    "{tree}"
  );
  // 没有签名时不打印这两个字段。
  let arena = Bump::new();
  let (ast, _) = build(&arena, false, false);
  let tree = format!("{:?}", ast.tree());
  assert!(tree.contains("flags: FunctionFlags[async] }"), "{tree}");
}

#[test]
fn signature_bits_do_not_make_a_function_non_plain() {
  // Annex B.3.2 等规则按“普通函数”（非 async、非 generator）判断，签名位不参与。
  assert!(
    FunctionFlags::RETURN_TYPE
      .with(FunctionFlags::TYPE_PARAMETERS)
      .is_plain()
  );
  assert!(
    !FunctionFlags::ASYNC
      .with(FunctionFlags::RETURN_TYPE)
      .is_plain()
  );
  assert!(!FunctionFlags::GENERATOR.is_plain());
}
