use crate::ast::NodeData;
use crate::parser::{parse, parse_with_options};
use crate::syntax::parse_recovering;
use crate::wire::WireTag;
use crate::wire::schema::LAYOUT;
use crate::{CommentMode, Language, ParseOptions, SourceType};
use bumpalo::Bump;

fn read_u32(bytes: &[u8], offset: usize) -> u32 {
  u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

#[test]
fn encodes_number_values_as_little_endian_f64() {
  let cases: [(String, f64); 7] = [
    ("0".into(), 0.0),
    ("0.1".into(), 0.1),
    ("0x1_F".into(), 31.0),
    ("42".into(), 42.0),
    ("4294967297".into(), 4_294_967_297.0),
    ("9007199254740993".into(), 9_007_199_254_740_992.0),
    ("9".repeat(400), f64::INFINITY),
  ];

  let prefix = "function f() { return ";

  for (literal, expected) in cases {
    let source = format!("{prefix}{literal}; }}");
    let arena = Bump::new();
    let ast = parse(&source, &arena).unwrap();
    let bytes = ast.to_wire_bytes().unwrap();

    assert_eq!(&bytes[..4], b"RYA1");
    assert_eq!(read_u32(&bytes, 4), 1);
    assert_eq!(read_u32(&bytes, 8) as usize, ast.node_count());
    assert_eq!(read_u32(&bytes, 16), 0);
    assert_eq!(read_u32(&bytes, 20), ast.root().index());

    let extras = read_u32(&bytes, 12) as usize;
    assert_eq!(bytes.len(), 32 + ast.node_count() * 36 + extras * 4);

    let number_id = ast
      .node_data()
      .iter()
      .position(|data| matches!(data, NodeData::NumberLiteral { .. }))
      .unwrap();

    let record = 32 + number_id * 36;

    assert_eq!(read_u32(&bytes, record), 8);
    assert_eq!(read_u32(&bytes, record + 4) as usize, prefix.len());
    assert_eq!(
      read_u32(&bytes, record + 8) as usize,
      prefix.len() + literal.len()
    );

    let decoded = f64::from_le_bytes(bytes[record + 12..record + 20].try_into().unwrap());
    assert_eq!(decoded.to_bits(), expected.to_bits());

    // 数字只占前两个 payload 字，剩余字段应保持为 0。
    assert_eq!(&bytes[record + 20..record + 36], &[0u8; 16]);

    if literal == "4294967297" {
      // 固定期望值，检查低、高 32 位都被正确写入。
      assert_eq!(read_u32(&bytes, record + 12), 0x0010_0000);
      assert_eq!(read_u32(&bytes, record + 16), 0x41f0_0000);
    }
  }
}

#[test]
fn encodes_function_with_variable_declaration() {
  let source = "function f(a) { var n = 'x'; return a + n; }";
  let arena = Bump::new();
  let ast = parse(source, &arena).unwrap();

  // 每行是 tag、start、end，以及 6 个 payload 字。
  let records: [[u32; 9]; 12] = [
    [3, 9, 10, 0, 9, 1, 0, 0, 0],
    [3, 11, 12, 0, 11, 1, 0, 0, 0],
    [3, 20, 21, 0, 20, 1, 0, 0, 0],
    [4, 24, 27, 0, 25, 1, 0, 0, 0],
    [17, 20, 27, 2, 3, 0, 0, 0, 0],
    [5, 16, 28, 1, 1, 1, 0, 0, 0],
    [3, 36, 37, 0, 36, 1, 0, 0, 0],
    [3, 40, 41, 0, 40, 1, 0, 0, 0],
    [6, 36, 41, 6, 7, 1, 0, 0, 0],
    [7, 29, 42, 8, 0, 0, 0, 0, 0],
    [2, 0, 44, 0, 0, 1, 2, 2, 0],
    [1, 0, 44, 4, 1, 0, 0, 0, 0],
  ];

  let mut expected = b"RYA1".to_vec();

  // version、nodes、extras、pool bytes、root、comments、diagnostics。
  for word in [1u32, 12, 5, 0, 11, 0, 0] {
    expected.extend_from_slice(&word.to_le_bytes());
  }

  for record in records {
    for word in record {
      expected.extend_from_slice(&word.to_le_bytes());
    }
  }

  // 参数列表、变量声明项列表、函数体列表、顶层列表依次存入 extras。
  for id in [1u32, 4, 5, 9, 10] {
    expected.extend_from_slice(&id.to_le_bytes());
  }

  assert_eq!(expected.len(), 484);
  assert_eq!(ast.to_wire_bytes().unwrap(), expected);
}

#[test]
fn encodes_return_without_argument_as_no_node() {
  let source = "function f() { return; }";
  let arena = Bump::new();
  let ast = parse(source, &arena).unwrap();
  let bytes = ast.to_wire_bytes().unwrap();
  let record =
    |id: usize| -> [u32; 9] { std::array::from_fn(|i| read_u32(&bytes, 32 + id * 36 + i * 4)) };

  assert_eq!(read_u32(&bytes, 8), 4);
  assert_eq!(record(1), [7, 15, 22, u32::MAX, 0, 0, 0, 0, 0]);
}

#[test]
fn encodes_multiple_declarators_with_optional_initializers() {
  let arena = Bump::new();
  let ast = parse("var x, y = 1;", &arena).unwrap();
  let bytes = ast.to_wire_bytes().unwrap();
  let record =
    |id: usize| -> [u32; 9] { std::array::from_fn(|i| read_u32(&bytes, 32 + id * 36 + i * 4)) };

  assert_eq!(&bytes[..4], b"RYA1");
  assert_eq!(
    [4, 8, 12, 16, 20].map(|offset| read_u32(&bytes, offset)),
    [1, 7, 3, 0, 6]
  );
  assert_eq!(record(1), [17, 4, 5, 0, u32::MAX, 0, 0, 0, 0]);
  assert_eq!(record(4), [17, 7, 12, 2, 3, 0, 0, 0, 0]);
  assert_eq!(record(5), [5, 0, 13, 1, 0, 2, 0, 0, 0]);
  assert_eq!(record(6), [1, 0, 13, 2, 1, 0, 0, 0, 0]);
  let extras = 32 + 7 * 36;
  assert_eq!(
    [0, 4, 8].map(|offset| read_u32(&bytes, extras + offset)),
    [1, 4, 5]
  );
  assert_eq!(bytes.len(), extras + 3 * 4);
}

#[test]
fn encodes_every_variable_declaration_kind() {
  // VariableDeclaration 的第一个 payload 字：1 = var，2 = let，3 = const，4 = using，5 = await using。
  let arena = Bump::new();
  let source = "var a; let b; const c = 1; using d = 1; async () => { await using e = 1; };";
  let ast = parse(source, &arena).unwrap();
  let bytes = ast.to_wire_bytes().unwrap();
  let kinds: Vec<u32> = ast
    .node_data()
    .iter()
    .enumerate()
    .filter(|(_, data)| matches!(data, NodeData::VariableDeclaration { .. }))
    .map(|(id, _)| {
      let record = 32 + id * 36;
      assert_eq!(
        read_u32(&bytes, record),
        WireTag::VariableDeclaration as u32
      );
      read_u32(&bytes, record + 12)
    })
    .collect();
  assert_eq!(kinds, [1, 2, 3, 4, 5]);
}

#[test]
fn encodes_interface_members_and_primitive_types() {
  let source = "interface I { a: string; b: number; c: boolean }";
  let arena = Bump::new();
  let options = crate::ParseOptions {
    language: crate::Language::TypeScript,
    ..Default::default()
  };
  let ast = crate::parse_with_options(source, &arena, options).unwrap();
  let bytes = ast.to_wire_bytes().unwrap();
  let record =
    |id: usize| -> [u32; 9] { std::array::from_fn(|i| read_u32(&bytes, 32 + id * 36 + i * 4)) };
  assert_eq!(record(2), [15, 17, 23, 1, 0, 0, 0, 0, 0]);
  assert_eq!(record(5), [15, 28, 34, 2, 0, 0, 0, 0, 0]);
  assert_eq!(record(8), [15, 39, 46, 3, 0, 0, 0, 0, 0]);
  assert_eq!(record(3), [14, 14, 24, 1, 2, 0, 0, 0, 0]);
  assert_eq!(record(10), [13, 0, 48, 0, u32::MAX, u32::MAX, 0, 3, 0]);
  let extras = 32 + ast.node_count() * 36;
  for (i, id) in [3, 6, 9, 10].into_iter().enumerate() {
    assert_eq!(read_u32(&bytes, extras + i * 4), id);
  }
}

#[test]
fn encodes_type_member_flags_and_signatures() {
  // TypeMemberFlags 写作一个字的位掩码：optional 1、readonly 2、computed 4。
  let source = "interface I extends J { readonly a?; [b]?(): T }";
  let arena = Bump::new();
  let options = crate::ParseOptions::default().with_language(crate::Language::TypeScript);
  let ast = crate::parse_with_options(source, &arena, options).unwrap();
  let bytes = ast.to_wire_bytes().unwrap();
  let record =
    |id: usize| -> [u32; 9] { std::array::from_fn(|i| read_u32(&bytes, 32 + id * 36 + i * 4)) };
  // 0 I、1 J、2 TypeReference、3 HeritageClause、4 a、5 PropertySignature、6 b、7 T、
  // 8 TypeReference、9 MethodSignature、10 InterfaceDeclaration。
  assert_eq!(record(3), [115, 12, 21, 0, 1, 0, 0, 0, 0]);
  assert_eq!(record(5), [14, 24, 36, 4, u32::MAX, 3, 0, 0, 0]);
  // 方法签名：key、参数列表（返回类型在 extras 中参数之前）、kind method、computed | optional、
  // FunctionFlags::RETURN_TYPE。
  assert_eq!(record(9), [110, 37, 46, 6, 2, 0, 2, 5, 8]);
  assert_eq!(read_u32(&bytes, 32 + ast.node_count() * 36 + 4), 8);
  assert_eq!(record(10), [13, 0, 48, 0, u32::MAX, 3, 2, 2, 0]);
}

#[test]
fn encodes_accessor_signature_modifiers() {
  // static 8、public 16、protected 32、private 64、override 128。
  let source = "type A = { public static get a(); protected set b(v); private override get c() }";
  let arena = Bump::new();
  let options = crate::ParseOptions::default().with_language(crate::Language::TypeScript);
  let ast = crate::parse_with_options(source, &arena, options).unwrap();
  let bytes = ast.to_wire_bytes().unwrap();
  let modifiers: Vec<u32> = (0..ast.node_count())
    .map(|id| 32 + id * 36)
    .filter(|&record| read_u32(&bytes, record) == 110)
    .map(|record| read_u32(&bytes, record + 7 * 4))
    .collect();
  assert_eq!(modifiers, [8 | 16, 32, 64 | 128]);
}

#[test]
fn encodes_null_with_zero_payload() {
  let prefix = "function f() { return ";
  let source = format!("{prefix}null; }}");
  let arena = Bump::new();
  let ast = parse(&source, &arena).unwrap();
  let bytes = ast.to_wire_bytes().unwrap();

  assert_eq!(&bytes[..4], b"RYA1");
  assert_eq!(read_u32(&bytes, 4), 1);
  assert_eq!(read_u32(&bytes, 8) as usize, ast.node_count());
  assert_eq!(read_u32(&bytes, 16), 0);
  assert_eq!(read_u32(&bytes, 20), ast.root().index());

  let extras = read_u32(&bytes, 12) as usize;
  assert_eq!(bytes.len(), 32 + ast.node_count() * 36 + extras * 4);

  let null_id = ast
    .node_data()
    .iter()
    .position(|data| matches!(data, NodeData::NullLiteral))
    .unwrap();

  let record = 32 + null_id * 36;

  assert_eq!(read_u32(&bytes, record), 9);
  assert_eq!(read_u32(&bytes, record + 4) as usize, prefix.len());
  assert_eq!(read_u32(&bytes, record + 8) as usize, prefix.len() + 4);

  // payload 从记录内偏移 12 开始，共 6 个 u32，即 24 字节。
  assert_eq!(&bytes[record + 12..record + 36], &[0u8; 24]);
}

#[test]
fn encodes_booleans_with_zero_or_one_and_zero_padding() {
  for (literal, expected) in [("false", 0), ("true", 1)] {
    let source = format!("var value = {literal};");
    let arena = Bump::new();
    let ast = parse(&source, &arena).unwrap();
    let bytes = ast.to_wire_bytes().unwrap();
    let boolean_id = ast
      .node_data()
      .iter()
      .position(|data| matches!(data, NodeData::BooleanLiteral { .. }))
      .unwrap();
    let record = 32 + boolean_id * 36;

    assert_eq!(read_u32(&bytes, record), 10);
    assert_eq!(read_u32(&bytes, record + 4), 12);
    assert_eq!(
      read_u32(&bytes, record + 8),
      12 + u32::try_from(literal.len()).unwrap()
    );
    assert_eq!(read_u32(&bytes, record + 12), expected);
    assert_eq!(&bytes[record + 16..record + 36], &[0; 20]);
  }
}

#[test]
fn encodes_arithmetic_nodes_spans_and_payloads() {
  let source = "var x = +2 + (-3) * 8 / 2 ** 3 ** 2;";
  let arena = Bump::new();
  let ast = parse(source, &arena).unwrap();

  // tag、start、end，然后是六个 payload 字。
  let records: [[u32; 9]; 18] = [
    [3, 4, 5, 0, 4, 1, 0, 0, 0],
    [8, 9, 10, 0, 0x4000_0000, 0, 0, 0, 0],
    [12, 8, 10, 1, 1, 0, 0, 0, 0],
    [8, 15, 16, 0, 0x4008_0000, 0, 0, 0, 0],
    [12, 14, 16, 3, 2, 0, 0, 0, 0],
    [11, 13, 17, 4, 0, 0, 0, 0, 0],
    [8, 20, 21, 0, 0x4020_0000, 0, 0, 0, 0],
    [6, 13, 21, 5, 6, 2, 0, 0, 0],
    [8, 24, 25, 0, 0x4000_0000, 0, 0, 0, 0],
    [8, 29, 30, 0, 0x4008_0000, 0, 0, 0, 0],
    [8, 34, 35, 0, 0x4000_0000, 0, 0, 0, 0],
    [6, 29, 35, 9, 10, 4, 0, 0, 0],
    [6, 24, 35, 8, 11, 4, 0, 0, 0],
    [6, 13, 35, 7, 12, 3, 0, 0, 0],
    [6, 8, 35, 2, 13, 1, 0, 0, 0],
    [17, 4, 35, 0, 14, 0, 0, 0, 0],
    [5, 0, 36, 1, 0, 1, 0, 0, 0],
    [1, 0, 36, 1, 1, 0, 0, 0, 0],
  ];

  let mut expected = b"RYA1".to_vec();
  for word in [1_u32, 18, 2, 0, 17, 0, 0] {
    expected.extend_from_slice(&word.to_le_bytes());
  }
  for record in records {
    for word in record {
      expected.extend_from_slice(&word.to_le_bytes());
    }
  }
  for id in [15_u32, 16] {
    expected.extend_from_slice(&id.to_le_bytes());
  }

  assert_eq!(expected.len(), 688);
  assert_eq!(ast.to_wire_bytes().unwrap(), expected);
}

#[test]
fn encodes_update_operands_positions_and_spans() {
  let source = "var b = ++a; var c = a++; var d = --a; var e = a--;";
  let arena = Bump::new();
  let ast = parse(source, &arena).unwrap();
  let bytes = ast.to_wire_bytes().unwrap();
  let record =
    |id: usize| -> [u32; 9] { std::array::from_fn(|i| read_u32(&bytes, 32 + id * 36 + i * 4)) };

  assert_eq!(read_u32(&bytes, 4), 1);
  assert_eq!(record(2), [16, 8, 11, 1, 1, 0, 0, 0, 0]);
  assert_eq!(record(7), [16, 21, 24, 6, 2, 0, 0, 0, 0]);
  assert_eq!(record(12), [16, 34, 37, 11, 3, 0, 0, 0, 0]);
  assert_eq!(record(17), [16, 47, 50, 16, 4, 0, 0, 0, 0]);
}

#[test]
fn encodes_every_unary_operator_code() {
  let source = "var a = !~typeof void delete b.c;";
  let arena = Bump::new();
  let ast = parse(source, &arena).unwrap();
  let bytes = ast.to_wire_bytes().unwrap();
  let record =
    |id: usize| -> [u32; 9] { std::array::from_fn(|i| read_u32(&bytes, 32 + id * 36 + i * 4)) };

  // 节点 0–3 是 `a`、`b`、`c` 和 `b.c`；一元表达式从内到外依次是 delete、void、typeof、`~`、`!`。
  assert_eq!(record(3)[0], 18);
  assert_eq!(record(4), [12, 22, 32, 3, 7, 0, 0, 0, 0]);
  assert_eq!(record(5), [12, 17, 32, 4, 6, 0, 0, 0, 0]);
  assert_eq!(record(6), [12, 10, 32, 5, 5, 0, 0, 0, 0]);
  assert_eq!(record(7), [12, 9, 32, 6, 4, 0, 0, 0, 0]);
  assert_eq!(record(8), [12, 8, 32, 7, 3, 0, 0, 0, 0]);
}

#[test]
fn encodes_member_and_call_expressions() {
  let source = "var x = a.b[c](d, 1);";
  let arena = Bump::new();
  let ast = parse(source, &arena).unwrap();

  // 每行是 tag、start、end，以及 6 个 payload 字。
  let records: [[u32; 9]; 12] = [
    [3, 4, 5, 0, 4, 1, 0, 0, 0],
    [3, 8, 9, 0, 8, 1, 0, 0, 0],
    [3, 10, 11, 0, 10, 1, 0, 0, 0],
    [18, 8, 11, 1, 2, 0, 0, 0, 0],
    [3, 12, 13, 0, 12, 1, 0, 0, 0],
    [19, 8, 14, 3, 4, 0, 0, 0, 0],
    [3, 15, 16, 0, 15, 1, 0, 0, 0],
    [8, 18, 19, 0, 0x3ff0_0000, 0, 0, 0, 0],
    [20, 8, 20, 5, 0, 2, 0, 0, 0],
    [17, 4, 20, 0, 8, 0, 0, 0, 0],
    [5, 0, 21, 1, 2, 1, 0, 0, 0],
    [1, 0, 21, 3, 1, 0, 0, 0, 0],
  ];

  let mut expected = b"RYA1".to_vec();
  // version、nodes、extras、pool bytes、root、comments、diagnostics。
  for word in [1u32, 12, 4, 0, 11, 0, 0] {
    expected.extend_from_slice(&word.to_le_bytes());
  }
  for word in records.into_iter().flatten() {
    expected.extend_from_slice(&word.to_le_bytes());
  }
  // 实参列表、变量声明项列表、顶层列表依次存入 extras。
  for id in [6u32, 7, 9, 10] {
    expected.extend_from_slice(&id.to_le_bytes());
  }
  assert_eq!(ast.to_wire_bytes().unwrap(), expected);
}

#[test]
fn encodes_switch_cases_with_no_node_for_default() {
  let source = "switch (a) { case 1: b; default: }";
  let arena = Bump::new();
  let ast = parse(source, &arena).unwrap();
  let bytes = ast.to_wire_bytes().unwrap();
  let record =
    |id: usize| -> [u32; 9] { std::array::from_fn(|i| read_u32(&bytes, 32 + id * 36 + i * 4)) };

  // 节点 0–3 依次是 `a`、`1`、`b` 和 `b;`。`case` 子句的语句列表是 extras[0..1]，`default`
  // 子句为空（`0xFFFFFFFF` 表示没有测试），`switch` 的子句列表是 extras[1..3]。
  assert_eq!(record(4), [36, 13, 23, 1, 0, 1, 0, 0, 0]);
  assert_eq!(record(5), [36, 24, 32, u32::MAX, 1, 0, 0, 0, 0]);
  assert_eq!(record(6), [35, 0, 34, 0, 1, 2, 0, 0, 0]);
  let extras = 32 + 8 * 36;
  assert_eq!(
    [0, 4, 8].map(|offset| read_u32(&bytes, extras + offset)),
    [3, 4, 5]
  );
}

#[test]
fn encodes_try_statements_with_no_node_for_absent_parts() {
  let record = |bytes: &[u8], id: usize| -> [u32; 9] {
    std::array::from_fn(|i| read_u32(bytes, 32 + id * 36 + i * 4))
  };
  let arena = Bump::new();
  // 节点 0、1、3 依次是 try 块、catch 块和 finally 块；省略绑定的 catch 参数为 `0xFFFFFFFF`。
  let bytes = parse("try {} catch {} finally {}", &arena)
    .unwrap()
    .to_wire_bytes()
    .unwrap();
  assert_eq!(record(&bytes, 2), [38, 7, 15, u32::MAX, 1, 0, 0, 0, 0]);
  assert_eq!(record(&bytes, 4), [37, 0, 26, 0, 2, 3, 0, 0, 0]);

  // 节点 0、1 是 try 块和 `e`，没有 finally 块。
  let bytes = parse("try {} catch (e) {}", &arena)
    .unwrap()
    .to_wire_bytes()
    .unwrap();
  assert_eq!(record(&bytes, 3), [38, 7, 19, 1, 2, 0, 0, 0, 0]);
  assert_eq!(record(&bytes, 4), [37, 0, 19, 0, 3, u32::MAX, 0, 0, 0]);

  // 没有 catch 子句。
  let bytes = parse("try {} finally {}", &arena)
    .unwrap()
    .to_wire_bytes()
    .unwrap();
  assert_eq!(record(&bytes, 2), [37, 0, 17, 0, u32::MAX, 1, 0, 0, 0]);
}

#[test]
fn encodes_with_statement_object_and_body() {
  let arena = Bump::new();
  let options = ParseOptions {
    language: Language::JavaScript,
    ..ParseOptions::default()
  };
  // 节点 0、1 是 `o` 和空语句 `;`。
  let bytes = parse_with_options("with (o) ;", &arena, options)
    .unwrap()
    .to_wire_bytes()
    .unwrap();
  let record: [u32; 9] = std::array::from_fn(|i| read_u32(&bytes, 32 + 2 * 36 + i * 4));
  assert_eq!(record, [39, 0, 10, 0, 1, 0, 0, 0, 0]);
}

#[test]
fn encodes_for_statements_with_no_node_for_absent_parts() {
  let arena = Bump::new();
  let record = |bytes: &[u8], id: usize| -> [u32; 9] {
    std::array::from_fn(|i| read_u32(bytes, 32 + id * 36 + i * 4))
  };
  // 节点 0、1 是 `a` 和空语句 `;`，节点 2 是 ForStatement。
  let bytes = parse("for (; a;) ;", &arena)
    .unwrap()
    .to_wire_bytes()
    .unwrap();
  assert_eq!(
    record(&bytes, 2),
    [40, 0, 12, u32::MAX, 0, u32::MAX, 1, 0, 0]
  );
  // 节点 0–3 是 `x`、`o`、`;` 与 ForInStatement；4–7 是 `y`、`p`、`;` 与 ForOfStatement。
  let bytes = parse("for (x in o) ; for (y of p) ;", &arena)
    .unwrap()
    .to_wire_bytes()
    .unwrap();
  assert_eq!(record(&bytes, 3), [41, 0, 14, 0, 1, 2, 0, 0, 0]);
  assert_eq!(record(&bytes, 7), [42, 15, 29, 4, 5, 6, 0, 0, 0]);
}

/// 第 `n` 个满足 `is_kind` 的节点记录中的 tag、span 与 6 个 payload 字。
fn record_of(
  bytes: &[u8],
  ast: &crate::ast::Ast<'_, '_>,
  n: usize,
  is_kind: fn(&NodeData) -> bool,
) -> [u32; 9] {
  let id = ast
    .node_data()
    .iter()
    .enumerate()
    .filter(|(_, data)| is_kind(data))
    .nth(n)
    .unwrap()
    .0;
  let record = 32 + id * 36;
  std::array::from_fn(|word| read_u32(bytes, record + word * 4))
}

#[test]
fn encodes_template_elements_with_raw_and_optional_cooked_text() {
  // raw 先写 3 个字；cooked 再写 3 个字，与 raw 相同时复制 raw 的三个字，缺省时 origin 为 2。
  let source = "var x = t`a\r\n${b}\\x41`, y = t`\\x`;";
  let arena = Bump::new();
  let ast = parse(source, &arena).unwrap();
  let bytes = ast.to_wire_bytes().unwrap();
  let element = |data: &NodeData| matches!(data, NodeData::TemplateElement { .. });

  // `a\r\n`：raw 含 CR，规范化后的 `a\n` 进入字符串池；cooked 与 raw 相同。
  assert_eq!(
    record_of(&bytes, &ast, 0, element),
    [67, 10, 13, 1, 0, 2, 1, 0, 2]
  );
  // `\x41`：raw 引用源码，cooked `A` 在池中 `a\n` 之后。
  assert_eq!(
    record_of(&bytes, &ast, 1, element),
    [67, 17, 21, 0, 17, 4, 1, 2, 1]
  );
  // 带标签模板中的 `\x`：cooked 缺省，不在池中留下内容。
  assert_eq!(
    record_of(&bytes, &ast, 2, element),
    [67, 30, 32, 0, 30, 2, 2, 0, 0]
  );
  assert_eq!(read_u32(&bytes, 16), 3, "pool bytes");
}

#[test]
fn encodes_lone_surrogates_as_wtf8_after_the_utf8_pool() {
  // 含孤立代理项的字符串值（见 `StringRef`）origin 为 3：池段先是 UTF-8 字符串池，再是 WTF-8 池，
  // `start` 从池段起点算起。代理码元是三字节的 `ED A0..BF 80..BF`。
  let source = r"var x = '\uD800', y = '\n', z = t`\uDC00`;";
  let arena = Bump::new();
  let ast = parse(source, &arena).unwrap();
  let bytes = ast.to_wire_bytes().unwrap();
  let string = |data: &NodeData| matches!(data, NodeData::StringLiteral { .. });
  let element = |data: &NodeData| matches!(data, NodeData::TemplateElement { .. });

  // UTF-8 池只有 `\n` 一个字节，WTF-8 池中的 `\uD800` 从池段的第 1 字节开始。
  assert_eq!(
    record_of(&bytes, &ast, 0, string),
    [4, 8, 16, 3, 1, 3, 0, 0, 0]
  );
  assert_eq!(
    record_of(&bytes, &ast, 1, string),
    [4, 22, 26, 1, 0, 1, 0, 0, 0]
  );
  // 模板的 cooked 同样用 origin 3；raw 引用源码。
  assert_eq!(
    record_of(&bytes, &ast, 0, element),
    [67, 34, 40, 0, 34, 6, 3, 4, 3]
  );
  assert_eq!(read_u32(&bytes, 16), 7, "pool bytes");
  assert_eq!(bytes[bytes.len() - 7..], *b"\n\xED\xA0\x80\xED\xB0\x80");
}

#[test]
fn encodes_decoded_jsx_text() {
  // 字符引用解码后 origin 为 1（UTF-8 池）或 3（WTF-8 池，`start` 同样从池段起点算起）；没有合法
  // 引用时 origin 为 0。
  let source = "x = <a b='&lt;'>&no;{c}&#xD800;</a>;";
  let arena = Bump::new();
  let options = ParseOptions::default().with_language(Language::Tsx);
  let ast = parse_with_options(source, &arena, options).unwrap();
  let bytes = ast.to_wire_bytes().unwrap();
  let string = |data: &NodeData| matches!(data, NodeData::StringLiteral { .. });
  let text = |data: &NodeData| matches!(data, NodeData::JsxText { .. });

  assert_eq!(
    record_of(&bytes, &ast, 0, string),
    [4, 9, 15, 1, 0, 1, 0, 0, 0]
  );
  assert_eq!(
    record_of(&bytes, &ast, 0, text),
    [141, 16, 20, 0, 16, 4, 0, 0, 0]
  );
  assert_eq!(
    record_of(&bytes, &ast, 1, text),
    [141, 23, 31, 3, 1, 3, 0, 0, 0]
  );
  assert_eq!(read_u32(&bytes, 16), 4, "pool bytes");
  assert_eq!(bytes[bytes.len() - 4..], *b"<\xED\xA0\x80");
}

#[test]
fn encodes_regular_expression_pattern_and_flag_bits() {
  let source = "var x = /a[/]b/dgimsy, y = /c/v;";
  let arena = Bump::new();
  let ast = parse(source, &arena).unwrap();
  let bytes = ast.to_wire_bytes().unwrap();
  let regexp = |data: &NodeData| matches!(data, NodeData::RegExpLiteral { .. });

  // `d g i m s y` 是 1 | 2 | 4 | 8 | 16 | 128；pattern 是两个 `/` 之间的源码。
  assert_eq!(
    record_of(&bytes, &ast, 0, regexp),
    [69, 8, 21, 0, 9, 5, 159, 0, 0]
  );
  assert_eq!(
    record_of(&bytes, &ast, 1, regexp),
    [69, 27, 31, 0, 28, 1, 64, 0, 0]
  );
}

#[test]
fn encodes_bigint_text_from_source_or_pool() {
  // 不含分隔符时 text 引用源码中去掉 `n` 的部分（origin 0）；含分隔符时去掉 `_` 写入池（origin 1）。
  let source = "var x = 0x1Fn, y = 1_000n;";
  let arena = Bump::new();
  let ast = parse(source, &arena).unwrap();
  let bytes = ast.to_wire_bytes().unwrap();
  let bigint = |data: &NodeData| matches!(data, NodeData::BigIntLiteral { .. });

  assert_eq!(
    record_of(&bytes, &ast, 0, bigint),
    [70, 8, 13, 0, 8, 4, 0, 0, 0]
  );
  assert_eq!(
    record_of(&bytes, &ast, 1, bigint),
    [70, 19, 25, 1, 0, 4, 0, 0, 0]
  );
  assert_eq!(read_u32(&bytes, 16), 4, "pool bytes");
}

#[test]
fn readme_wire_tables_list_every_tag() {
  // README.md and README.zh-CN.md document the wire contract. Each row starts with the tag, the
  // node name and the payload words generated from the node list in `crate::nodes`; the prose
  // after the words is hand-written.
  let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
  for readme in ["README.md", "README.zh-CN.md"] {
    let text = std::fs::read_to_string(root.join(readme)).unwrap();
    for layout in LAYOUT {
      let tag = layout.tag;
      let row = format!(
        "| {} | `{}` | `{}`",
        tag as u32,
        tag.name(),
        layout.readme_words()
      );
      assert!(text.contains(&row), "{readme} is missing the row {row:?}");
    }
  }
}

// 记录每 56 条、extras 每 511 个字为一块写入；语句数让两者的最后一块恰好写满、差一个或多一个。
#[test]
fn encodes_records_extras_and_pool_across_write_blocks() {
  for statements in [1, 27, 28, 55, 56, 510, 511, 512, 1022, 1023] {
    // 末尾的两个字符串分别进入 UTF-8 池与 WTF-8 池。
    let numbers: String = (1..=statements).map(|n| format!("{n};")).collect();
    let source = format!(r"{numbers}'\x41b';'\uD800'");
    let arena = Bump::new();
    let ast = parse(&source, &arena).unwrap();
    let bytes = ast.to_wire_bytes().unwrap();

    let extras_at = 32 + ast.node_count() * 36;
    let pool_at = extras_at + ast.extras().len() * 4;
    assert_eq!(ast.extras().len(), statements + 2);
    assert_eq!(&bytes[pool_at..], b"Ab\xED\xA0\x80");

    let mut expected = 1.0_f64;
    for (id, (data, span)) in ast.node_data().iter().zip(ast.node_spans()).enumerate() {
      let record = &bytes[32 + id * 36..][..36];
      assert_eq!(read_u32(record, 4), span.start, "node {id}");
      assert_eq!(read_u32(record, 8), span.end, "node {id}");
      if matches!(data, NodeData::NumberLiteral { .. }) {
        assert_eq!(read_u32(record, 0), WireTag::NumberLiteral as u32);
        assert_eq!(record[12..20], expected.to_le_bytes());
        assert_eq!(record[20..], [0; 16]);
        expected += 1.0;
      }
    }
    for (at, node) in ast.extras().iter().enumerate() {
      assert_eq!(read_u32(&bytes, extras_at + at * 4), node.index());
    }
  }
}

#[test]
fn encodes_comments_between_extras_and_the_pool() {
  // 每条注释是 [种类, 起点, 终点]，位置是 UTF-8 字节偏移；四种写法依次编码为 1 至 4。
  let source = "'\\x41'; // é\n/* b */ c; <!-- d\n--> e";
  let options = ParseOptions::default()
    .with_language(Language::JavaScript)
    .with_source_type(SourceType::Script)
    .with_comments(CommentMode::Collect);
  let arena = Bump::new();
  let ast = parse_with_options(source, &arena, options).unwrap();
  let bytes = ast.to_wire_bytes().unwrap();

  assert_eq!(read_u32(&bytes, 24), 4, "comment count");
  let comments_at = 32 + ast.node_count() * 36 + ast.extras().len() * 4;
  let words: Vec<u32> = (0..4 * 3)
    .map(|word| read_u32(&bytes, comments_at + word * 4))
    .collect();
  let at = |text: &str| u32::try_from(source.find(text).unwrap()).unwrap();
  let expected = [
    [1, at("// é"), at("\n/*")],
    [2, at("/* b"), at(" c;")],
    [3, at("<!--"), at("\n-->")],
    [4, at("-->"), u32::try_from(source.len()).unwrap()],
  ];
  assert_eq!(words, expected.as_flattened());
  assert_eq!(&bytes[comments_at + 4 * 12..], b"A", "the pool comes last");
}

#[test]
fn encodes_diagnostics_after_comments() {
  // 每条诊断是 [起点, 终点, 文案起点, 文案字节数]。文案在池段的最后，前面是 UTF-8 池（`A`）与 WTF-8 池
  // （`\ud800` 的三个字节）。
  let source = "'\\x41'; '\\ud800'; /* é */ let b; let b; let = 1;";
  let options = ParseOptions::default()
    .with_language(Language::JavaScript)
    .with_source_type(SourceType::Module)
    .with_comments(CommentMode::Collect);
  let arena = Bump::new();
  let recovered = parse_recovering(source, &arena, options);
  let bytes = recovered.to_wire_bytes().unwrap();
  let ast = recovered.parsed.ast();

  let messages = [
    "identifier 'b' has already been declared",
    "reserved word 'let' cannot be used as an identifier",
  ];
  let count = |value: usize| u32::try_from(value).unwrap();
  let second_b = count(source.rfind("b;").unwrap());
  let last_let = count(source.rfind("let").unwrap());
  let pool_bytes = 1 + 3 + messages[0].len() + messages[1].len();
  assert_eq!(read_u32(&bytes, 16), count(pool_bytes), "pool bytes");
  assert_eq!(read_u32(&bytes, 24), 1, "comment count");
  assert_eq!(read_u32(&bytes, 28), 2, "diagnostic count");
  let records_at = 32 + ast.node_count() * 36 + ast.extras().len() * 4 + 12;
  let words: Vec<u32> = (0..2 * 4)
    .map(|word| read_u32(&bytes, records_at + word * 4))
    .collect();
  let expected = [
    [second_b, second_b + 1, 4, count(messages[0].len())],
    [
      last_let,
      last_let + 3,
      count(4 + messages[0].len()),
      count(messages[1].len()),
    ],
  ];
  assert_eq!(words, expected.as_flattened());
  let mut pool = b"A\xED\xA0\x80".to_vec();
  pool.extend_from_slice(messages.concat().as_bytes());
  assert_eq!(&bytes[records_at + 2 * 16..], pool);

  // 除头部与诊断之外，与不带诊断的编码相同。
  let tree = ast.to_wire_bytes().unwrap();
  assert_eq!(read_u32(&tree, 28), 0);
  assert_eq!(tree[32..records_at], bytes[32..records_at]);
  assert_eq!(tree[records_at..], pool[..4]);
}
