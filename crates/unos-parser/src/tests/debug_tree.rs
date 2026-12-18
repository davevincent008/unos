use crate::DEFAULT_TREE_DEPTH;
use crate::parser::parse;
use bumpalo::Bump;

// `Ast::tree()` 是调试视图，不属于 ECMAScript 规范。这里固定输出，
// 防止递归展开子节点、span 或文本解码出错。

#[test]
fn pretty_tree_nests_children_with_spans_and_decoded_text() {
  let arena = Bump::new();
  // `\u0061b` 解码后是 "ab"，存在 string_pool 里（TextRef::Pool）
  let ast = parse(r"var \u0061b = 123;", &arena).unwrap();

  // `{:#?}` 的缩进由标准库处理，每层固定 4 个空格
  let expected = concat!(
    "Program {\n",
    "    span: 0..18,\n",
    "    statements: [\n",
    "        VariableDeclaration {\n",
    "            span: 0..18,\n",
    "            kind: Var,\n",
    "            declarations: [\n",
    "                VariableDeclarator {\n",
    "                    span: 4..17,\n",
    "                    binding: Identifier {\n",
    "                        span: 4..11,\n",
    "                        text: \"ab\",\n",
    "                    },\n",
    "                    initializer: Some(\n",
    "                        NumberLiteral {\n",
    "                            span: 14..17,\n",
    "                            value: 123.0,\n",
    "                        },\n",
    "                    ),\n",
    "                },\n",
    "            ],\n",
    "            declare: false,\n",
    "        },\n",
    "    ],\n",
    "}",
  );
  assert_eq!(format!("{:#?}", ast.tree()), expected);
}

#[test]
fn compact_tree_covers_every_node_kind() {
  let source = concat!(
    "function f(a) { return -(a + 1); } function g() {} ",
    "var s = 'ok'; var t = true; var n = null, m;",
  );
  let arena = Bump::new();
  let ast = parse(source, &arena).unwrap();

  // `{:?}` 输出单行；`g` 的参数和函数体都是空列表
  let expected = concat!(
    "Program { span: 0..95, statements: [",
    "FunctionDeclaration { span: 0..34, ",
    "name: Some(Identifier { span: 9..10, text: \"f\" }), ",
    "parameters: [Identifier { span: 11..12, text: \"a\" }], ",
    "body: [ReturnStatement { span: 16..32, ",
    "argument: Some(UnaryExpression { span: 23..31, ",
    "argument: ParenthesizedExpression { span: 24..31, ",
    "expression: BinaryExpression { span: 25..30, ",
    "left: Identifier { span: 25..26, text: \"a\" }, ",
    "right: NumberLiteral { span: 29..30, value: 1.0 }, operator: Add } }, ",
    "operator: Minus }) }], flags: FunctionFlags[] }, ",
    "FunctionDeclaration { span: 35..50, ",
    "name: Some(Identifier { span: 44..45, text: \"g\" }), parameters: [], body: [], ",
    "flags: FunctionFlags[] }, ",
    "VariableDeclaration { span: 51..64, kind: Var, declarations: [",
    "VariableDeclarator { span: 55..63, binding: Identifier { span: 55..56, text: \"s\" }, ",
    "initializer: Some(StringLiteral { span: 59..63, text: \"ok\" }) }], declare: false }, ",
    "VariableDeclaration { span: 65..78, kind: Var, declarations: [",
    "VariableDeclarator { span: 69..77, binding: Identifier { span: 69..70, text: \"t\" }, ",
    "initializer: Some(BooleanLiteral { span: 73..77, value: true }) }], declare: false }, ",
    "VariableDeclaration { span: 79..95, kind: Var, declarations: [",
    "VariableDeclarator { span: 83..91, binding: Identifier { span: 83..84, text: \"n\" }, ",
    "initializer: Some(NullLiteral { span: 87..91 }) }, ",
    "VariableDeclarator { span: 93..94, binding: Identifier { span: 93..94, text: \"m\" }, ",
    "initializer: None }], declare: false }",
    "] }",
  );
  assert_eq!(format!("{:?}", ast.tree()), expected);
}

/// `terms` 项的左结合加法链，后面跟一条普通声明。
fn left_chain_then_declaration(terms: usize) -> String {
  format!("var x = 1{}; var y = 2;", "+1".repeat(terms - 1))
}

#[test]
fn deep_left_chain_is_truncated_without_hiding_the_next_declaration() {
  // 解析器的嵌套上限管不到左结合长链，左子树和链一样深；视图沿子树递归，
  // 修复前 2,000 项就会栈溢出。固定 2 MiB 线程栈，覆盖 debug 构建。
  std::thread::Builder::new()
    .stack_size(2 * 1024 * 1024)
    .spawn(|| {
      let limit = DEFAULT_TREE_DEPTH as usize;
      // Program 在第 0 层，VariableDeclaration 第 1 层，VariableDeclarator 第 2 层，链根第 3 层。
      // `terms` 项时最深的两个数字在第 `terms + 2` 层：`limit - 3` 项恰好全部展开，
      // 再多一项，第 `limit - 1` 层的二元节点就只剩运算符，两个子树都打印为 `…`。
      for (terms, markers) in [(limit - 3, 0), (limit - 2, 2), (100_000, 2)] {
        let source = left_chain_then_declaration(terms);
        let arena = Bump::new();
        let ast = parse(&source, &arena).unwrap();
        let y = source.find("var y").unwrap();
        let end = source.len();

        let compact = format!("{:?}", ast.tree());
        let shown = (terms - 1).min(limit - 3);
        assert_eq!(compact.matches("BinaryExpression").count(), shown);
        assert_eq!(compact.matches('…').count(), markers);
        assert_eq!(
          compact.contains("left: …, right: …, operator: Add }"),
          markers > 0
        );
        let tail = format!(
          concat!(
            "VariableDeclaration {{ span: {}..{}, kind: Var, declarations: [",
            "VariableDeclarator {{ span: {}..{}, binding: Identifier {{ span: {}..{}, text: \"y\" }}, ",
            "initializer: Some(NumberLiteral {{ span: {}..{}, value: 2.0 }}) }}], declare: false }}] }}",
          ),
          y,
          end,
          y + 4,
          y + 9,
          y + 4,
          y + 5,
          y + 8,
          y + 9,
        );
        assert!(compact.ends_with(&tail), "terms = {terms}");

        // `{:#?}` 每层还要多套一层缩进适配器，栈开销比 `{:?}` 大，单独验证
        let pretty = format!("{:#?}", ast.tree());
        assert_eq!(pretty.matches('…').count(), markers);
        let tail = format!(
          concat!(
            "        VariableDeclaration {{\n",
            "            span: {}..{},\n",
            "            kind: Var,\n",
            "            declarations: [\n",
            "                VariableDeclarator {{\n",
            "                    span: {}..{},\n",
            "                    binding: Identifier {{\n",
            "                        span: {}..{},\n",
            "                        text: \"y\",\n",
            "                    }},\n",
            "                    initializer: Some(\n",
            "                        NumberLiteral {{\n",
            "                            span: {}..{},\n",
            "                            value: 2.0,\n",
            "                        }},\n",
            "                    ),\n",
            "                }},\n",
            "            ],\n",
            "            declare: false,\n",
            "        }},\n",
            "    ],\n",
            "}}",
          ),
          y,
          end,
          y + 4,
          y + 9,
          y + 4,
          y + 5,
          y + 8,
          y + 9,
        );
        assert!(pretty.ends_with(&tail), "terms = {terms}");
      }
    })
    .unwrap()
    .join()
    .unwrap();
}

#[test]
fn max_depth_sets_how_many_levels_expand() {
  let arena = Bump::new();
  let ast = parse("var x = 1 + 2;", &arena).unwrap();

  // 根节点在第 0 层，从第 `max_depth` 层起的每棵子树打印为一个 `…`
  assert_eq!(format!("{:?}", ast.tree().max_depth(0)), "…");
  assert_eq!(
    format!("{:?}", ast.tree().max_depth(2)),
    "Program { span: 0..14, statements: [VariableDeclaration { span: 0..14, kind: Var, declarations: […], declare: false }] }"
  );
  assert_eq!(
    format!("{:?}", ast.tree().max_depth(3)),
    concat!(
      "Program { span: 0..14, statements: [VariableDeclaration { span: 0..14, kind: Var, ",
      "declarations: [VariableDeclarator { span: 4..13, binding: …, initializer: Some(…) }], declare: false }] }",
    )
  );
  assert_eq!(
    format!("{:?}", ast.tree().max_depth(4)),
    concat!(
      "Program { span: 0..14, statements: [VariableDeclaration { span: 0..14, kind: Var, ",
      "declarations: [VariableDeclarator { span: 4..13, binding: Identifier { span: 4..5, text: \"x\" }, ",
      "initializer: Some(BinaryExpression { span: 8..13, left: …, right: …, operator: Add }) }], declare: false }] }",
    )
  );
  // 最深的数字在第 4 层，5 层就能完整展开，与默认视图相同
  assert_eq!(
    format!("{:?}", ast.tree().max_depth(5)),
    format!("{:?}", ast.tree())
  );

  // 调高上限能展开默认视图里被省略的部分：300 项的链最深到第 302 层
  let source = left_chain_then_declaration(300);
  let ast = parse(&source, &arena).unwrap();
  assert_eq!(format!("{:?}", ast.tree()).matches('…').count(), 2);
  let raised = ast.tree().max_depth(DEFAULT_TREE_DEPTH + 100);
  assert!(!format!("{raised:?}").contains('…'));
}
