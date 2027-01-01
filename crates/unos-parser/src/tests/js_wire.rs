use crate::ast::{NodeData, StringRef};
use crate::parser::{parse, parse_with_options};
use crate::wire::WireTag;
use crate::{Language, ParseOptions, syntax::parse_recovering};
use bumpalo::Bump;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

const SOURCE: &str = "var x = +2 + (-3) * 8 / 2 ** 3 ** 2;";
static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(0);

pub(super) struct TempDir(PathBuf);

impl TempDir {
  pub(super) fn new() -> Self {
    for _ in 0..1000 {
      let sequence = NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed);
      let path =
        std::env::temp_dir().join(format!("unos-js-wire-{}-{sequence}", std::process::id()));
      match fs::create_dir(&path) {
        Ok(()) => {
          let directory = Self(path);
          fs::create_dir(directory.0.join("out")).expect("create fixture output");
          return directory;
        }
        Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
        Err(error) => panic!("create temporary directory: {error}"),
      }
    }
    panic!("could not reserve a unique temporary directory");
  }

  pub(super) fn path(&self) -> &Path {
    &self.0
  }

  fn run_reader(&self, bytes: &[u8]) -> Output {
    self.run_reader_with_source(bytes, SOURCE)
  }

  fn run_reader_with_source(&self, bytes: &[u8], source: &str) -> Output {
    self.run_reader_with_args(bytes, source, &[])
  }

  fn run_reader_with_args(&self, bytes: &[u8], source: &str, args: &[&str]) -> Output {
    fs::write(self.0.join("out/ast.bin"), bytes).expect("write AST fixture");
    fs::write(self.0.join("out/source.js"), source).expect("write source fixture");
    let reader = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../js/read.mjs");
    Command::new("node")
      .arg(reader)
      .args(args)
      .current_dir(&self.0)
      .output()
      .expect("Node.js must be installed and available as 'node'")
  }
}

impl Drop for TempDir {
  fn drop(&mut self) {
    // 只清理由本测试成功创建的目录。
    let _ = fs::remove_dir_all(&self.0);
  }
}

fn fixture() -> (Vec<u8>, usize, usize, usize) {
  let arena = Bump::new();
  let ast = parse(SOURCE, &arena).unwrap();
  let binary_id = ast
    .node_data()
    .iter()
    .position(|data| matches!(data, NodeData::BinaryExpression { .. }))
    .unwrap();
  let unary_id = ast
    .node_data()
    .iter()
    .position(|data| matches!(data, NodeData::UnaryExpression { .. }))
    .unwrap();
  let declaration_id = ast
    .node_data()
    .iter()
    .position(|data| matches!(data, NodeData::VariableDeclaration { .. }))
    .unwrap();
  (
    ast.to_wire_bytes().unwrap(),
    36 + binary_id * 36,
    36 + unary_id * 36,
    36 + declaration_id * 36,
  )
}

#[test]
fn javascript_reads_arithmetic_tree_from_rust_wire() {
  let (bytes, _, _, _) = fixture();
  let directory = TempDir::new();
  let output = directory.run_reader(&bytes);
  assert!(
    output.status.success(),
    "JavaScript reader failed:\n{}",
    String::from_utf8_lossy(&output.stderr)
  );

  let expected = concat!(
    "Program\n",
    "  VariableDeclaration(var, false)\n",
    "    VariableDeclarator\n",
    "      Identifier(\"x\")\n",
    "      BinaryExpression(+)\n",
    "        UnaryExpression(+)\n",
    "          NumberLiteral(2)\n",
    "        BinaryExpression(/)\n",
    "          BinaryExpression(*)\n",
    "            ParenthesizedExpression\n",
    "              UnaryExpression(-)\n",
    "                NumberLiteral(3)\n",
    "            NumberLiteral(8)\n",
    "          BinaryExpression(**)\n",
    "            NumberLiteral(2)\n",
    "            BinaryExpression(**)\n",
    "              NumberLiteral(3)\n",
    "              NumberLiteral(2)\n",
  );
  assert_eq!(String::from_utf8(output.stdout).unwrap(), expected);
}

#[test]
fn javascript_reads_prefix_and_postfix_updates_from_rust_wire() {
  let source = "var b = ++a; var c = a++; var d = --a; var e = a--;";
  let arena = Bump::new();
  let ast = parse(source, &arena).unwrap();
  let directory = TempDir::new();
  let output = directory.run_reader_with_source(&ast.to_wire_bytes().unwrap(), source);

  assert!(
    output.status.success(),
    "JavaScript reader failed:\n{}",
    String::from_utf8_lossy(&output.stderr)
  );
  assert_eq!(
    String::from_utf8(output.stdout).unwrap(),
    concat!(
      "Program\n",
      "  VariableDeclaration(var, false)\n",
      "    VariableDeclarator\n",
      "      Identifier(\"b\")\n",
      "      UpdateExpression(prefix ++)\n",
      "        Identifier(\"a\")\n",
      "  VariableDeclaration(var, false)\n",
      "    VariableDeclarator\n",
      "      Identifier(\"c\")\n",
      "      UpdateExpression(postfix ++)\n",
      "        Identifier(\"a\")\n",
      "  VariableDeclaration(var, false)\n",
      "    VariableDeclarator\n",
      "      Identifier(\"d\")\n",
      "      UpdateExpression(prefix --)\n",
      "        Identifier(\"a\")\n",
      "  VariableDeclaration(var, false)\n",
      "    VariableDeclarator\n",
      "      Identifier(\"e\")\n",
      "      UpdateExpression(postfix --)\n",
      "        Identifier(\"a\")\n",
    )
  );
}

#[test]
fn javascript_reads_every_variable_declaration_kind() {
  let source = "var a; let b = 1; const c = b; using d = c;";
  let arena = Bump::new();
  let ast = parse(source, &arena).unwrap();
  let directory = TempDir::new();
  let output = directory.run_reader_with_source(&ast.to_wire_bytes().unwrap(), source);

  assert!(
    output.status.success(),
    "JavaScript reader failed:\n{}",
    String::from_utf8_lossy(&output.stderr)
  );
  assert_eq!(
    String::from_utf8(output.stdout).unwrap(),
    concat!(
      "Program\n",
      "  VariableDeclaration(var, false)\n",
      "    VariableDeclarator\n",
      "      Identifier(\"a\")\n",
      "  VariableDeclaration(let, false)\n",
      "    VariableDeclarator\n",
      "      Identifier(\"b\")\n",
      "      NumberLiteral(1)\n",
      "  VariableDeclaration(const, false)\n",
      "    VariableDeclarator\n",
      "      Identifier(\"c\")\n",
      "      Identifier(\"b\")\n",
      "  VariableDeclaration(using, false)\n",
      "    VariableDeclarator\n",
      "      Identifier(\"d\")\n",
      "      Identifier(\"c\")\n",
    )
  );
}

#[test]
fn javascript_reads_every_unary_operator_from_rust_wire() {
  let source = "var a = !~typeof void delete b.c;";
  let arena = Bump::new();
  let ast = parse(source, &arena).unwrap();
  let directory = TempDir::new();
  let output = directory.run_reader_with_source(&ast.to_wire_bytes().unwrap(), source);

  assert!(
    output.status.success(),
    "JavaScript reader failed:\n{}",
    String::from_utf8_lossy(&output.stderr)
  );
  assert_eq!(
    String::from_utf8(output.stdout).unwrap(),
    concat!(
      "Program\n",
      "  VariableDeclaration(var, false)\n",
      "    VariableDeclarator\n",
      "      Identifier(\"a\")\n",
      "      UnaryExpression(!)\n",
      "        UnaryExpression(~)\n",
      "          UnaryExpression(typeof)\n",
      "            UnaryExpression(void)\n",
      "              UnaryExpression(delete)\n",
      "                StaticMemberExpression(false)\n",
      "                  Identifier(\"b\")\n",
      "                  Identifier(\"c\")\n",
    )
  );
}

#[test]
fn javascript_rejects_unknown_update_operator_codes() {
  let source = "var b = ++a;";
  let arena = Bump::new();
  let ast = parse(source, &arena).unwrap();
  let update_id = ast
    .node_data()
    .iter()
    .position(|data| matches!(data, NodeData::UpdateExpression { .. }))
    .unwrap();
  let mut bytes = ast.to_wire_bytes().unwrap();
  let operator_offset = 36 + update_id * 36 + 16;
  bytes[operator_offset..operator_offset + 4].copy_from_slice(&99_u32.to_le_bytes());

  let directory = TempDir::new();
  let output = directory.run_reader_with_source(&bytes, source);
  assert!(!output.status.success());
  let stderr = String::from_utf8_lossy(&output.stderr);
  assert!(stderr.contains("unknown UpdateOp code 99"), "{stderr}");
}

#[test]
fn javascript_rejects_unknown_versions_and_invalid_records() {
  let (bytes, binary_record, unary_record, declaration_record) = fixture();
  let directory = TempDir::new();
  let cases = [
    (4, 0_u32, "unknown AST wire format"),
    (4, 2, "unknown AST wire format"),
    // 头部的最后两个字是注释数与诊断数。
    (24, 1, "invalid AST length/root"),
    (28, 1, "invalid AST length/root"),
    (binary_record + 20, 0, "unknown BinaryOp code"),
    (binary_record + 20, 99, "unknown BinaryOp code"),
    (unary_record + 16, 0, "unknown UnaryOp code"),
    (unary_record + 16, 8, "unknown UnaryOp code"),
    (unary_record + 16, 99, "unknown UnaryOp code"),
    (binary_record, 9999, "unknown tag 9999"),
    (declaration_record + 12, 99, "unknown VariableKind code 99"),
    (declaration_record + 16, u32::MAX, "invalid node list"),
    (declaration_record + 20, u32::MAX, "invalid node list"),
  ];
  for (offset, value, expected_error) in cases {
    let mut corrupted = bytes.clone();
    corrupted[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    let output = directory.run_reader(&corrupted);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
      !output.status.success(),
      "corrupted wire unexpectedly succeeded"
    );
    assert!(
      stderr.contains(expected_error),
      "expected {expected_error:?}, got:\n{stderr}"
    );
  }
}

#[test]
fn javascript_rejects_out_of_range_initializer_ids() {
  let source = "var x = 1;";
  let arena = Bump::new();
  let ast = parse(source, &arena).unwrap();
  let declarator_id = ast
    .node_data()
    .iter()
    .position(|data| matches!(data, NodeData::VariableDeclarator { .. }))
    .unwrap();
  let mut bytes = ast.to_wire_bytes().unwrap();
  // payload[1] is the initializer ID; the node count is the first invalid ID.
  let initializer_offset = 36 + declarator_id * 36 + 16;
  let invalid_id = u32::try_from(ast.node_count()).unwrap();
  bytes[initializer_offset..initializer_offset + 4].copy_from_slice(&invalid_id.to_le_bytes());

  let output = TempDir::new().run_reader_with_source(&bytes, source);
  assert!(!output.status.success());
  let stderr = String::from_utf8_lossy(&output.stderr);
  assert!(stderr.contains("invalid node id"), "{stderr}");
}

#[test]
fn javascript_reads_return_without_argument() {
  let source = "function f() { return; }";
  let arena = Bump::new();
  let ast = parse(source, &arena).unwrap();
  let output = TempDir::new().run_reader_with_source(&ast.to_wire_bytes().unwrap(), source);

  assert!(
    output.status.success(),
    "{}",
    String::from_utf8_lossy(&output.stderr)
  );
  assert_eq!(
    String::from_utf8(output.stdout).unwrap(),
    concat!(
      "Program\n",
      "  FunctionDeclaration(none)\n",
      "    name:\n",
      "      Identifier(\"f\")\n",
      "    parameters:\n",
      "    body:\n",
      "      ReturnStatement\n",
    )
  );
}

#[test]
fn javascript_reads_function_signature_nodes_before_the_parameters() {
  // 签名节点不是布局字段：FunctionFlags 的两位置位时，它们在 extras 中紧挨参数列表之前，
  // 读取端接在布局字段之后打印（见 tests::function_signature）。
  use super::function_signature::{SOURCE as SIGNATURE_SOURCE, build};
  let expected = |signature: &str| {
    format!(
      concat!(
        "Program\n",
        "  FunctionDeclaration({})\n",
        "    name:\n",
        "      Identifier(\"f\")\n",
        "    parameters:\n",
        "      Identifier(\"a\")\n",
        "    body:\n",
        "{}",
      ),
      signature.lines().next().unwrap(),
      signature
        .lines()
        .skip(1)
        .map(|line| format!("{line}\n"))
        .collect::<String>(),
    )
  };
  for (type_parameters, return_type, signature) in [
    (false, false, "async"),
    (
      true,
      false,
      "async | type_parameters\n    type_parameters:\n      KeywordType(number)",
    ),
    (
      false,
      true,
      "async | return_type\n    return_type:\n      KeywordType(string)",
    ),
    (
      true,
      true,
      concat!(
        "async | type_parameters | return_type\n",
        "    type_parameters:\n      KeywordType(number)\n",
        "    return_type:\n      KeywordType(string)",
      ),
    ),
  ] {
    let arena = Bump::new();
    let (ast, _) = build(&arena, type_parameters, return_type);
    let output =
      TempDir::new().run_reader_with_source(&ast.to_wire_bytes().unwrap(), SIGNATURE_SOURCE);
    assert!(
      output.status.success(),
      "{}",
      String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
      String::from_utf8(output.stdout).unwrap(),
      expected(signature)
    );
  }
}

#[test]
fn javascript_reads_multiple_declarators_with_optional_initializers() {
  let source = "var x, y = 1.5e-1;";
  let arena = Bump::new();
  let ast = parse(source, &arena).unwrap();
  let output = TempDir::new().run_reader_with_source(&ast.to_wire_bytes().unwrap(), source);

  assert!(
    output.status.success(),
    "{}",
    String::from_utf8_lossy(&output.stderr)
  );
  assert_eq!(
    String::from_utf8(output.stdout).unwrap(),
    concat!(
      "Program\n",
      "  VariableDeclaration(var, false)\n",
      "    VariableDeclarator\n",
      "      Identifier(\"x\")\n",
      "    VariableDeclarator\n",
      "      Identifier(\"y\")\n",
      "      NumberLiteral(0.15)\n",
    )
  );
}

#[test]
fn javascript_reads_unicode_source_and_pool_names() {
  let source = r"var 变量 = 1; var \u53D8\u91CF = 2; var 𐐀 = \u{10400};";
  let arena = Bump::new();
  let ast = parse(source, &arena).unwrap();
  let directory = TempDir::new();
  let output = directory.run_reader_with_source(&ast.to_wire_bytes().unwrap(), source);

  assert!(
    output.status.success(),
    "{}",
    String::from_utf8_lossy(&output.stderr)
  );
  assert_eq!(
    String::from_utf8(output.stdout).unwrap(),
    concat!(
      "Program\n",
      "  VariableDeclaration(var, false)\n",
      "    VariableDeclarator\n",
      "      Identifier(\"变量\")\n",
      "      NumberLiteral(1)\n",
      "  VariableDeclaration(var, false)\n",
      "    VariableDeclarator\n",
      "      Identifier(\"变量\")\n",
      "      NumberLiteral(2)\n",
      "  VariableDeclaration(var, false)\n",
      "    VariableDeclarator\n",
      "      Identifier(\"𐐀\")\n",
      "      Identifier(\"𐐀\")\n",
    )
  );
}

#[test]
fn javascript_reads_decoded_string_escapes_from_the_pool() {
  // 转义解码后存进 UTF-8 字符串池，读取端按字节切片解码，因此四字节码点、代理对合成的码点、
  // NUL 和续行都必须原样到达 JS。读取器用 JSON.stringify 打印，`\0`、`\b` 显示为 JSON 转义。
  let source = concat!(
    r"var a = '\u{1F600}\uD83D\uDE00\0\x41\b\q';",
    "\nvar b = 'x\\\r\ny';"
  );
  let arena = Bump::new();
  let ast = parse(source, &arena).unwrap();

  let directory = TempDir::new();
  let output = directory.run_reader_with_source(&ast.to_wire_bytes().unwrap(), source);

  assert!(
    output.status.success(),
    "{}",
    String::from_utf8_lossy(&output.stderr)
  );
  assert_eq!(
    String::from_utf8(output.stdout).unwrap(),
    concat!(
      "Program\n",
      "  VariableDeclaration(var, false)\n",
      "    VariableDeclarator\n",
      "      Identifier(\"a\")\n",
      "      StringLiteral(\"😀😀\\u0000A\\bq\")\n",
      "  VariableDeclaration(var, false)\n",
      "    VariableDeclarator\n",
      "      Identifier(\"b\")\n",
      "      StringLiteral(\"xy\")\n",
    )
  );
}

#[test]
fn javascript_keeps_leading_bom_in_source_and_pool_strings() {
  // 依据：ECMAScript 中字符串里的 U+FEFF 是普通字符，Rust 的 `Ast::text` 也会原样保留。
  // WHATWG Encoding Standard 规定，TextDecoder 默认（ignoreBOM: false）每次调用
  // decode() 都会丢掉开头的一个 U+FEFF。读取器按切片逐个解码，必须设置 ignoreBOM: true。
  let source = concat!("var direct = '\u{FEFF}'; ", r"var escaped = '\uFEFF';");
  let arena = Bump::new();
  let ast = parse(source, &arena).unwrap();

  // 先确认两个字面量分别走源码引用和字符串池两条路径。
  let texts: Vec<StringRef> = ast
    .node_data()
    .iter()
    .filter_map(|data| match *data {
      NodeData::StringLiteral { text } => Some(text),
      _ => None,
    })
    .collect();
  assert!(
    matches!(
      texts.as_slice(),
      [StringRef::Source(_), StringRef::Pool { .. }]
    ),
    "{texts:?}"
  );
  for text in texts {
    assert_eq!(ast.string_value(text), "\u{FEFF}");
  }

  let directory = TempDir::new();
  let output = directory.run_reader_with_source(&ast.to_wire_bytes().unwrap(), source);

  assert!(
    output.status.success(),
    "{}",
    String::from_utf8_lossy(&output.stderr)
  );
  assert_eq!(
    String::from_utf8(output.stdout).unwrap(),
    concat!(
      "Program\n",
      "  VariableDeclaration(var, false)\n",
      "    VariableDeclarator\n",
      "      Identifier(\"direct\")\n",
      "      StringLiteral(\"\u{FEFF}\")\n",
      "  VariableDeclaration(var, false)\n",
      "    VariableDeclarator\n",
      "      Identifier(\"escaped\")\n",
      "      StringLiteral(\"\u{FEFF}\")\n",
    )
  );
}

#[test]
fn javascript_reads_boolean_values_from_rust_wire() {
  let source = "var yes = true; var no = false;";
  let arena = Bump::new();
  let ast = parse(source, &arena).unwrap();
  let directory = TempDir::new();
  let output = directory.run_reader_with_source(&ast.to_wire_bytes().unwrap(), source);

  assert!(
    output.status.success(),
    "{}",
    String::from_utf8_lossy(&output.stderr)
  );
  assert_eq!(
    String::from_utf8(output.stdout).unwrap(),
    concat!(
      "Program\n",
      "  VariableDeclaration(var, false)\n",
      "    VariableDeclarator\n",
      "      Identifier(\"yes\")\n",
      "      BooleanLiteral(true)\n",
      "  VariableDeclaration(var, false)\n",
      "    VariableDeclarator\n",
      "      Identifier(\"no\")\n",
      "      BooleanLiteral(false)\n",
    )
  );
}

#[test]
fn javascript_reads_typescript_interface_from_rust_wire() {
  let arena = Bump::new();
  let source = "interface Person { name: string }";
  let options = crate::ParseOptions {
    language: crate::Language::TypeScript,
    ..Default::default()
  };
  let ast = crate::parse_with_options(source, &arena, options).unwrap();
  let output = TempDir::new().run_reader_with_source(&ast.to_wire_bytes().unwrap(), source);
  assert!(
    output.status.success(),
    "{}",
    String::from_utf8_lossy(&output.stderr)
  );
  assert_eq!(
    String::from_utf8(output.stdout).unwrap(),
    concat!(
      "Program\n",
      "  InterfaceDeclaration(false)\n",
      "    Identifier(\"Person\")\n",
      "    members:\n",
      "      PropertySignature(none)\n",
      "        Identifier(\"name\")\n",
      "        KeywordType(string)\n",
    )
  );
}

#[test]
fn javascript_truncates_deep_left_chains_and_prints_the_next_declaration() {
  // 与 `Ast::tree()` 相同，左结合长链的左子树不受解析器嵌套上限约束；
  // `walk` 沿子树递归，修复前 5,000 项就会让 Node.js 报调用栈溢出。
  // 不传 `--max-depth` 时，读取器从第 `limit` 层起，每棵被省略的子树打印一行 `…`。
  // read.mjs 无法引用 Rust 常量，这里用它核对两端的默认值一致。
  let limit = crate::DEFAULT_TREE_DEPTH as usize;
  let directory = TempDir::new();
  // 链根在第 3 层：`limit - 3` 项恰好全部展开，再多一项，最深二元节点的两个子树被省略
  for (terms, markers) in [(limit - 3, 0), (limit - 2, 2), (100_000, 2)] {
    let source = format!("var x = 1{}; var y = 2;", "+1".repeat(terms - 1));
    let arena = Bump::new();
    let ast = parse(&source, &arena).unwrap();
    let output = directory.run_reader_with_source(&ast.to_wire_bytes().unwrap(), &source);
    assert!(
      output.status.success(),
      "terms = {terms}:\n{}",
      String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8(output.stdout).unwrap();
    let shown = (terms - 1).min(limit - 3);
    assert_eq!(stdout.matches("BinaryExpression(+)").count(), shown);
    let marker = format!("{}…", "  ".repeat(limit));
    assert_eq!(
      stdout.lines().filter(|line| *line == marker).count(),
      markers
    );
    assert_eq!(stdout.matches('…').count(), markers);
    assert!(
      stdout.ends_with(concat!(
        "  VariableDeclaration(var, false)\n",
        "    VariableDeclarator\n",
        "      Identifier(\"y\")\n",
        "      NumberLiteral(2)\n",
      )),
      "terms = {terms}"
    );
  }
}

#[test]
fn javascript_max_depth_flag_overrides_the_default() {
  let source = "var x = 1 + 2;";
  let arena = Bump::new();
  let bytes = parse(source, &arena).unwrap().to_wire_bytes().unwrap();
  let directory = TempDir::new();

  // 根节点在第 0 层，从第 N 层起的每棵子树打印一行 `…`；两种写法都接受
  let cases: [(&[&str], &str); 2] = [
    (
      &["--max-depth", "4"],
      concat!(
        "Program\n",
        "  VariableDeclaration(var, false)\n",
        "    VariableDeclarator\n",
        "      Identifier(\"x\")\n",
        "      BinaryExpression(+)\n",
        "        …\n",
        "        …\n",
      ),
    ),
    (&["--max-depth=0"], "…\n"),
  ];
  for (args, expected) in cases {
    let output = directory.run_reader_with_args(&bytes, source, args);
    assert!(
      output.status.success(),
      "{args:?}:\n{}",
      String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
      String::from_utf8(output.stdout).unwrap(),
      expected,
      "{args:?}"
    );
  }

  // 只接受非负十进制整数
  for value in ["-1", "1.5", "abc", ""] {
    let flag = format!("--max-depth={value}");
    let output = directory.run_reader_with_args(&bytes, source, &[&flag]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{flag} unexpectedly succeeded");
    assert!(
      stderr.contains(&format!("invalid --max-depth {value:?}")),
      "{flag}:\n{stderr}"
    );
  }
  // 分开写的负数由 parseArgs 当作缺少参数值拒绝，同样不会打印
  let output = directory.run_reader_with_args(&bytes, source, &["--max-depth", "-1"]);
  assert!(!output.status.success());
  assert!(output.stdout.is_empty());
}

#[test]
fn javascript_reads_every_binary_operator() {
  let operators = [
    "+",
    "*",
    "/",
    "**",
    "-",
    "%",
    "==",
    "!=",
    "===",
    "!==",
    "&",
    "^",
    "|",
    "&&",
    "||",
    "??",
    "in",
    "instanceof",
    "<",
    ">",
    "<=",
    ">=",
    "<<",
    ">>",
    ">>>",
  ];
  for (code, operator) in (1_u32..).zip(operators) {
    let source = format!("var x = a {operator} b;");
    let arena = Bump::new();
    let ast = parse(&source, &arena).unwrap();
    let bytes = ast.to_wire_bytes().unwrap();
    let nodes = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
    let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    let record = (0..nodes)
      .map(|id| 36 + id * 36)
      .find(|&record| word(record) == WireTag::BinaryExpression as u32)
      .unwrap();
    assert_eq!(word(record + 20), code, "{operator}");
    let output = TempDir::new().run_reader_with_source(&bytes, &source);
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(
      stdout.contains(&format!("BinaryExpression({operator})\n")),
      "{stdout}"
    );
  }
}

#[test]
fn javascript_reads_every_assignment_operator() {
  let operators = [
    "=", "+=", "-=", "*=", "/=", "%=", "**=", "&=", "|=", "^=", "&&=", "||=", "??=", "<<=", ">>=",
    ">>>=",
  ];
  for (code, operator) in (1_u32..).zip(operators) {
    let source = format!("a {operator} b;");
    let arena = Bump::new();
    let ast = parse(&source, &arena).unwrap();
    let bytes = ast.to_wire_bytes().unwrap();
    let nodes = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
    let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    let record = (0..nodes)
      .map(|id| 36 + id * 36)
      .find(|&record| word(record) == WireTag::AssignmentExpression as u32)
      .unwrap();
    assert_eq!(word(record + 20), code, "{operator}");
    let output = TempDir::new().run_reader_with_source(&bytes, &source);
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(
      stdout.contains(&format!("AssignmentExpression({operator})\n")),
      "{stdout}"
    );
  }
}

/// Every node kind and every operator, keyword type and text origin in one AST, so a new
/// WireTag cannot be added without extending this fixture and the JavaScript reader.
pub(super) const EVERY_TAG_TYPESCRIPT: &str = concat!(
  "interface Shape { name: string; sides: number; filled: boolean }\n",
  "interface Types { t: | A.B<this>[] & (-1) | [a: A, b?: B] | [A?] | [...A] }\n",
  r"var empty, nothing = null, yes = true, no = false, text = 'plain', escaped = '\u0041',",
  r" lone = 'a\uD800b\uDE00\uD83D', cooked = `\uDC00`;",
  "\nfunction area(width, height) {\n",
  "  var scaled = +width * -height / 2 ** 3 + (width);\n",
  "  var call = width!.max(height[0], 1);\n",
  "  { call(); ; }\n",
  "  scaled = width ? height : 0, call += 1;\n",
  "  if (width) debugger; else throw height;\n",
  "  loop: while (width) { if (height) break loop; continue; }\n",
  "  do call(); while (width)\n",
  "  switch (width) { case 1: case 2: break; default: call(); }\n",
  "  try { call(); } catch (error) {} finally { try {} catch {} }\n",
  "  for (;;) for (var i = 0; i; i++) for (width in height) for (height of width) break;\n",
  "  return ++width + width++ + --height + height--;\n",
  "}\n",
  "import.meta;\n",
  "import d, * as ns from 'm' with { type: 'json' };\n",
  "import { a as b, c, 'd' as e } from 'n';\n",
  "import source wasm from 'm'; import defer * as lazy from 'n';\n",
  "import.source('m'); import.defer('n', b); import.defer?.('o');\n",
  "export * as all from 'm' with { type: 'json' };\n",
  "export * from 'n';\n",
  "export { b as alias, c } from 'n';\n",
  "export { e };\n",
  "export var exported = 1;\n",
  "export default function () {}\n",
  "function typed<const T>(a?, b: A = 1): void { let x!: B; }\n",
  "@d @(d) class Decorated { @d.x() static accessor y = 1; @d m() {} }\n",
  "type Alias<in out T extends A = B> = intrinsic;\n",
  "const enum Kind { A, 'b' = 1 }\n",
  "declare namespace Space { function f(): void; }\n",
  "declare module '*.css' with { type: 'css' };\n",
  "import type * as types from 'm'; import { type T as U } from 'n';\n",
  "import req = require('m'); export import member = Space.f;\n",
  "export type { U }; export = req;\n",
  "interface Members extends Shape, Space.T<A> { readonly [k: string]: A; m?<T>(a): T;\n",
  "  (): void; new (a: A): B; get g(): A; set s(v); }\n",
  "let literal: { a?: { b: A }; [c]: B };\n",
  "type F = (a: A) => a is B; type N = abstract new <T>() => T;\n",
  "type M = { -readonly [K in keyof A as `x${K}`]+?: A[K] };\n",
  "type P = { readonly [K in A]?: (readonly B[]) };\n",
  "type X = A extends (infer U extends B)[] ? typeof a.b<U> : import('m', { with: {} }).C<D>;\n",
  "declare const unique: unique symbol;\n",
  "abstract class Full<T> extends Decorated<T> implements Shape { constructor(@d private readonly a) {}\n",
  "  static [k: string]: A; protected abstract m?(): B; declare x; }\n",
  "var asserted = shape as const satisfies Shape;\n",
  "var cast = <Shape>shape;\n",
  "interface Derived extends Space.f(cast), Shape { private static get g(); }\n",
);

/// `with` is a syntax error in strict code, so it lives in a separate sloppy JavaScript Script,
/// together with function expressions and arrow functions (both bodies and both flag values),
/// object and array literals, assignment patterns, `this`, `new` and `new.target`, and an
/// async function declaration with `for await` and `await`, a generator with `yield`, and class
/// declarations and expressions with methods and fields, plus tagged templates (cooked from the
/// pool, the same as raw, and absent), a regular expression literal, an optional chain, and
/// `import()` with and without options. `import.meta` is in the TypeScript fixture, which
/// accepts it in a Script.
pub(super) const EVERY_TAG_JAVASCRIPT: &str = concat!(
  "with (shape) area();\n",
  "var f = function named(a) { return async x => x; }, g = async function () {}, h = () => {};\n",
  "var o = { a: 1, b, [c]: 2, m() {}, get p() { return 1; }, set p(v) {}, ...o }, l = [1, , ...l];\n",
  "[o.a, ...o.b] = l; ({ a = 1, ...o.c } = o);\n",
  "function C() { this.c = new.target; new new C(this); }\n",
  "async function A(x) { for await (x of l) await x; }\n",
  "function* G() { yield; yield* G(); }\n",
  "class K extends C { constructor(a) { super(a); } static *m() {} get [p]() { return super.p; } x = 1; static y; static { this; } #p; m() { return #p in this.#p; } }\n",
  "var k = class {};\nvar oc = o?.a.b?.[0]?.(1);\n",
  r"tag`a${b}\u{41}`; new tag`x`; var r = /[/]x/gu, t = tag`\unicode`, i = 0x1_Fn;",
  "\nimport('m', o); import('n');",
);

/// `export as namespace` is only valid in a declaration file.
pub(super) const EVERY_TAG_DECLARATION: &str = "export {}; export as namespace Lib;";

/// JSX 节点只在 JSX 与 TSX 中出现。文本与属性字符串中的字符引用解码后在池中，`&#xD800;` 是孤立代理项。
pub(super) const EVERY_TAG_TSX: &str =
  "<C.D x y=\"1&lt;\" n:s={a} {...b}>t&#xD800;{c}{...d}{}<p-q /><></></C.D>;";

#[test]
fn javascript_reads_every_wire_tag() {
  let source = EVERY_TAG_TYPESCRIPT;
  let sloppy_source = EVERY_TAG_JAVASCRIPT;
  let declaration_source = EVERY_TAG_DECLARATION;
  let jsx_source = EVERY_TAG_TSX;
  let arena = Bump::new();
  let ast = parse(source, &arena).unwrap();
  let bytes = ast.to_wire_bytes().unwrap();
  let javascript = ParseOptions {
    language: Language::JavaScript,
    ..ParseOptions::default()
  };
  let sloppy_bytes = parse_with_options(sloppy_source, &arena, javascript)
    .unwrap()
    .to_wire_bytes()
    .unwrap();

  let declaration_file = ParseOptions::default().with_language(Language::TypeScriptDeclaration);
  let declaration_bytes = parse_with_options(declaration_source, &arena, declaration_file)
    .unwrap()
    .to_wire_bytes()
    .unwrap();

  let jsx_bytes = parse_with_options(
    jsx_source,
    &arena,
    ParseOptions::default().with_language(Language::Tsx),
  )
  .unwrap()
  .to_wire_bytes()
  .unwrap();

  let tags_of = |bytes: &[u8]| {
    let nodes = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
    (0..nodes)
      .map(|id| {
        let record = 36 + id * 36;
        u32::from_le_bytes(bytes[record..record + 4].try_into().unwrap())
      })
      .collect::<std::collections::BTreeSet<u32>>()
  };
  let mut tags = tags_of(&bytes);
  tags.extend(tags_of(&sloppy_bytes));
  tags.extend(tags_of(&declaration_bytes));
  tags.extend(tags_of(&jsx_bytes));
  let all: std::collections::BTreeSet<u32> = WireTag::ALL.iter().map(|&tag| tag as u32).collect();
  assert_eq!(tags, all, "the fixtures must contain every wire tag");

  let output = TempDir::new().run_reader_with_source(&declaration_bytes, declaration_source);
  assert!(
    output.status.success(),
    "{}",
    String::from_utf8_lossy(&output.stderr)
  );
  assert_eq!(
    String::from_utf8(output.stdout).unwrap(),
    concat!(
      "Program\n",
      "  ExportNamedDeclaration(false)\n",
      "    specifiers:\n",
      "  NamespaceExportDeclaration\n",
      "    Identifier(\"Lib\")\n",
    )
  );

  let output = TempDir::new().run_reader_with_source(&jsx_bytes, jsx_source);
  assert!(
    output.status.success(),
    "{}",
    String::from_utf8_lossy(&output.stderr)
  );
  assert_eq!(
    String::from_utf8(output.stdout).unwrap(),
    concat!(
      "Program\n",
      "  ExpressionStatement\n",
      "    JsxElement\n",
      "      JsxOpeningElement(false)\n",
      "        StaticMemberExpression(false)\n",
      "          Identifier(\"C\")\n",
      "          Identifier(\"D\")\n",
      "        type_arguments:\n",
      "        attributes:\n",
      "          JsxAttribute\n",
      "            JsxIdentifier(\"x\")\n",
      "          JsxAttribute\n",
      "            JsxIdentifier(\"y\")\n",
      "            StringLiteral(\"1<\")\n",
      "          JsxAttribute\n",
      "            JsxNamespacedName\n",
      "              JsxIdentifier(\"n\")\n",
      "              JsxIdentifier(\"s\")\n",
      "            JsxExpressionContainer\n",
      "              Identifier(\"a\")\n",
      "          JsxSpreadAttribute\n",
      "            Identifier(\"b\")\n",
      "      children:\n",
      "        JsxText(\"t\\ud800\")\n",
      "        JsxExpressionContainer\n",
      "          Identifier(\"c\")\n",
      "        JsxSpreadChild\n",
      "          Identifier(\"d\")\n",
      "        JsxExpressionContainer\n",
      "        JsxElement\n",
      "          JsxOpeningElement(true)\n",
      "            JsxIdentifier(\"p-q\")\n",
      "            type_arguments:\n",
      "            attributes:\n",
      "          children:\n",
      "        JsxFragment\n",
      "      closing:\n",
      "        JsxClosingElement\n",
      "          StaticMemberExpression(false)\n",
      "            Identifier(\"C\")\n",
      "            Identifier(\"D\")\n",
    )
  );

  let output = TempDir::new().run_reader_with_source(&sloppy_bytes, sloppy_source);
  assert!(
    output.status.success(),
    "{}",
    String::from_utf8_lossy(&output.stderr)
  );
  assert_eq!(
    String::from_utf8(output.stdout).unwrap(),
    concat!(
      "Program\n",
      "  WithStatement\n",
      "    Identifier(\"shape\")\n",
      "    ExpressionStatement\n",
      "      CallExpression(false)\n",
      "        Identifier(\"area\")\n",
      "  VariableDeclaration(var, false)\n",
      "    VariableDeclarator\n",
      "      Identifier(\"f\")\n",
      "      FunctionExpression(none)\n",
      "        name:\n",
      "          Identifier(\"named\")\n",
      "        parameters:\n",
      "          Identifier(\"a\")\n",
      "        body:\n",
      "          ReturnStatement\n",
      "            ArrowFunctionExpression(async)\n",
      "              Identifier(\"x\")\n",
      "              Identifier(\"x\")\n",
      "    VariableDeclarator\n",
      "      Identifier(\"g\")\n",
      "      FunctionExpression(async)\n",
      "        parameters:\n",
      "        body:\n",
      "    VariableDeclarator\n",
      "      Identifier(\"h\")\n",
      "      ArrowFunctionExpression(none)\n",
      "        BlockStatement\n",
      "  VariableDeclaration(var, false)\n",
      "    VariableDeclarator\n",
      "      Identifier(\"o\")\n",
      "      ObjectExpression\n",
      "        Property(init, false)\n",
      "          Identifier(\"a\")\n",
      "          NumberLiteral(1)\n",
      "        Property(shorthand, false)\n",
      "          Identifier(\"b\")\n",
      "          Identifier(\"b\")\n",
      "        Property(init, true)\n",
      "          Identifier(\"c\")\n",
      "          NumberLiteral(2)\n",
      "        Property(method, false)\n",
      "          Identifier(\"m\")\n",
      "          FunctionExpression(none)\n",
      "            parameters:\n",
      "            body:\n",
      "        Property(get, false)\n",
      "          Identifier(\"p\")\n",
      "          FunctionExpression(none)\n",
      "            parameters:\n",
      "            body:\n",
      "              ReturnStatement\n",
      "                NumberLiteral(1)\n",
      "        Property(set, false)\n",
      "          Identifier(\"p\")\n",
      "          FunctionExpression(none)\n",
      "            parameters:\n",
      "              Identifier(\"v\")\n",
      "            body:\n",
      "        SpreadElement\n",
      "          Identifier(\"o\")\n",
      "    VariableDeclarator\n",
      "      Identifier(\"l\")\n",
      "      ArrayExpression\n",
      "        NumberLiteral(1)\n",
      "        Elision\n",
      "        SpreadElement\n",
      "          Identifier(\"l\")\n",
      "  ExpressionStatement\n",
      "    AssignmentExpression(=)\n",
      "      ArrayPattern\n",
      "        StaticMemberExpression(false)\n",
      "          Identifier(\"o\")\n",
      "          Identifier(\"a\")\n",
      "        RestElement\n",
      "          StaticMemberExpression(false)\n",
      "            Identifier(\"o\")\n",
      "            Identifier(\"b\")\n",
      "      Identifier(\"l\")\n",
      "  ExpressionStatement\n",
      "    ParenthesizedExpression\n",
      "      AssignmentExpression(=)\n",
      "        ObjectPattern\n",
      "          Property(shorthand, false)\n",
      "            Identifier(\"a\")\n",
      "            AssignmentPattern\n",
      "              Identifier(\"a\")\n",
      "              NumberLiteral(1)\n",
      "          RestElement\n",
      "            StaticMemberExpression(false)\n",
      "              Identifier(\"o\")\n",
      "              Identifier(\"c\")\n",
      "        Identifier(\"o\")\n",
      "  FunctionDeclaration(none)\n",
      "    name:\n",
      "      Identifier(\"C\")\n",
      "    parameters:\n",
      "    body:\n",
      "      ExpressionStatement\n",
      "        AssignmentExpression(=)\n",
      "          StaticMemberExpression(false)\n",
      "            ThisExpression\n",
      "            Identifier(\"c\")\n",
      "          NewTarget\n",
      "      ExpressionStatement\n",
      "        NewExpression\n",
      "          NewExpression\n",
      "            Identifier(\"C\")\n",
      "            ThisExpression\n",
      "  FunctionDeclaration(async)\n",
      "    name:\n",
      "      Identifier(\"A\")\n",
      "    parameters:\n",
      "      Identifier(\"x\")\n",
      "    body:\n",
      "      ForOfStatement(true)\n",
      "        Identifier(\"x\")\n",
      "        Identifier(\"l\")\n",
      "        ExpressionStatement\n",
      "          AwaitExpression\n",
      "            Identifier(\"x\")\n",
      "  FunctionDeclaration(generator)\n",
      "    name:\n",
      "      Identifier(\"G\")\n",
      "    parameters:\n",
      "    body:\n",
      "      ExpressionStatement\n",
      "        YieldExpression(false)\n",
      "      ExpressionStatement\n",
      "        YieldExpression(true)\n",
      "          CallExpression(false)\n",
      "            Identifier(\"G\")\n",
      "  ClassDeclaration(none)\n",
      "    name:\n",
      "      Identifier(\"K\")\n",
      "    super_class:\n",
      "      Identifier(\"C\")\n",
      "    body:\n",
      "      MethodDefinition(constructor, none)\n",
      "        Identifier(\"constructor\")\n",
      "        FunctionExpression(none)\n",
      "          parameters:\n",
      "            Identifier(\"a\")\n",
      "          body:\n",
      "            ExpressionStatement\n",
      "              CallExpression(false)\n",
      "                Super\n",
      "                Identifier(\"a\")\n",
      "      MethodDefinition(method, static)\n",
      "        Identifier(\"m\")\n",
      "        FunctionExpression(generator)\n",
      "          parameters:\n",
      "          body:\n",
      "      MethodDefinition(get, computed)\n",
      "        Identifier(\"p\")\n",
      "        FunctionExpression(none)\n",
      "          parameters:\n",
      "          body:\n",
      "            ReturnStatement\n",
      "              StaticMemberExpression(false)\n",
      "                Super\n",
      "                Identifier(\"p\")\n",
      "      PropertyDefinition(none)\n",
      "        Identifier(\"x\")\n",
      "        value:\n",
      "          NumberLiteral(1)\n",
      "      PropertyDefinition(static)\n",
      "        Identifier(\"y\")\n",
      "      StaticBlock\n",
      "        ExpressionStatement\n",
      "          ThisExpression\n",
      "      PropertyDefinition(none)\n",
      "        PrivateIdentifier(\"p\")\n",
      "      MethodDefinition(method, none)\n",
      "        Identifier(\"m\")\n",
      "        FunctionExpression(none)\n",
      "          parameters:\n",
      "          body:\n",
      "            ReturnStatement\n",
      "              BinaryExpression(in)\n",
      "                PrivateIdentifier(\"p\")\n",
      "                StaticMemberExpression(false)\n",
      "                  ThisExpression\n",
      "                  PrivateIdentifier(\"p\")\n",
      "  VariableDeclaration(var, false)\n",
      "    VariableDeclarator\n",
      "      Identifier(\"k\")\n",
      "      ClassExpression(none)\n",
      "        body:\n",
      "  VariableDeclaration(var, false)\n",
      "    VariableDeclarator\n",
      "      Identifier(\"oc\")\n",
      "      ChainExpression\n",
      "        CallExpression(true)\n",
      "          ComputedMemberExpression(true)\n",
      "            StaticMemberExpression(false)\n",
      "              StaticMemberExpression(true)\n",
      "                Identifier(\"o\")\n",
      "                Identifier(\"a\")\n",
      "              Identifier(\"b\")\n",
      "            NumberLiteral(0)\n",
      "          NumberLiteral(1)\n",
      "  ExpressionStatement\n",
      "    TaggedTemplateExpression\n",
      "      Identifier(\"tag\")\n",
      "      TemplateLiteral\n",
      "        quasis:\n",
      "          TemplateElement(\"a\", \"a\")\n",
      "          TemplateElement(\"\\\\u{41}\", \"A\")\n",
      "        expressions:\n",
      "          Identifier(\"b\")\n",
      "  ExpressionStatement\n",
      "    NewExpression\n",
      "      TaggedTemplateExpression\n",
      "        Identifier(\"tag\")\n",
      "        TemplateLiteral\n",
      "          quasis:\n",
      "            TemplateElement(\"x\", \"x\")\n",
      "          expressions:\n",
      "  VariableDeclaration(var, false)\n",
      "    VariableDeclarator\n",
      "      Identifier(\"r\")\n",
      "      RegExpLiteral(\"[/]x\", g | u)\n",
      "    VariableDeclarator\n",
      "      Identifier(\"t\")\n",
      "      TaggedTemplateExpression\n",
      "        Identifier(\"tag\")\n",
      "        TemplateLiteral\n",
      "          quasis:\n",
      "            TemplateElement(\"\\\\unicode\", absent)\n",
      "          expressions:\n",
      "    VariableDeclarator\n",
      "      Identifier(\"i\")\n",
      "      BigIntLiteral(\"0x1F\")\n",
      "  ExpressionStatement\n",
      "    ImportExpression(evaluation, false)\n",
      "      StringLiteral(\"m\")\n",
      "      Identifier(\"o\")\n",
      "  ExpressionStatement\n",
      "    ImportExpression(evaluation, false)\n",
      "      StringLiteral(\"n\")\n",
    )
  );

  let output = TempDir::new().run_reader_with_source(&bytes, source);
  assert!(
    output.status.success(),
    "{}",
    String::from_utf8_lossy(&output.stderr)
  );
  assert_eq!(
    String::from_utf8(output.stdout).unwrap(),
    concat!(
      "Program\n",
      "  InterfaceDeclaration(false)\n",
      "    Identifier(\"Shape\")\n",
      "    members:\n",
      "      PropertySignature(none)\n",
      "        Identifier(\"name\")\n",
      "        KeywordType(string)\n",
      "      PropertySignature(none)\n",
      "        Identifier(\"sides\")\n",
      "        KeywordType(number)\n",
      "      PropertySignature(none)\n",
      "        Identifier(\"filled\")\n",
      "        KeywordType(boolean)\n",
      "  InterfaceDeclaration(false)\n",
      "    Identifier(\"Types\")\n",
      "    members:\n",
      "      PropertySignature(none)\n",
      "        Identifier(\"t\")\n",
      "        UnionType\n",
      "          IntersectionType\n",
      "            ArrayType\n",
      "              TypeReference\n",
      "                QualifiedName\n",
      "                  Identifier(\"A\")\n",
      "                  Identifier(\"B\")\n",
      "                ThisType\n",
      "            ParenthesizedType\n",
      "              LiteralType\n",
      "                UnaryExpression(-)\n",
      "                  NumberLiteral(1)\n",
      "          TupleType\n",
      "            NamedTupleMember(false, false)\n",
      "              Identifier(\"a\")\n",
      "              TypeReference\n",
      "                Identifier(\"A\")\n",
      "            NamedTupleMember(true, false)\n",
      "              Identifier(\"b\")\n",
      "              TypeReference\n",
      "                Identifier(\"B\")\n",
      "          TupleType\n",
      "            OptionalType\n",
      "              TypeReference\n",
      "                Identifier(\"A\")\n",
      "          TupleType\n",
      "            RestType\n",
      "              TypeReference\n",
      "                Identifier(\"A\")\n",
      "  VariableDeclaration(var, false)\n",
      "    VariableDeclarator\n",
      "      Identifier(\"empty\")\n",
      "    VariableDeclarator\n",
      "      Identifier(\"nothing\")\n",
      "      NullLiteral\n",
      "    VariableDeclarator\n",
      "      Identifier(\"yes\")\n",
      "      BooleanLiteral(true)\n",
      "    VariableDeclarator\n",
      "      Identifier(\"no\")\n",
      "      BooleanLiteral(false)\n",
      "    VariableDeclarator\n",
      "      Identifier(\"text\")\n",
      "      StringLiteral(\"plain\")\n",
      "    VariableDeclarator\n",
      "      Identifier(\"escaped\")\n",
      "      StringLiteral(\"A\")\n",
      "    VariableDeclarator\n",
      "      Identifier(\"lone\")\n",
      "      StringLiteral(\"a\\ud800b\\ude00\\ud83d\")\n",
      "    VariableDeclarator\n",
      "      Identifier(\"cooked\")\n",
      "      TemplateLiteral\n",
      "        quasis:\n",
      "          TemplateElement(\"\\\\uDC00\", \"\\udc00\")\n",
      "        expressions:\n",
      "  FunctionDeclaration(none)\n",
      "    name:\n",
      "      Identifier(\"area\")\n",
      "    parameters:\n",
      "      Identifier(\"width\")\n",
      "      Identifier(\"height\")\n",
      "    body:\n",
      "      VariableDeclaration(var, false)\n",
      "        VariableDeclarator\n",
      "          Identifier(\"scaled\")\n",
      "          BinaryExpression(+)\n",
      "            BinaryExpression(/)\n",
      "              BinaryExpression(*)\n",
      "                UnaryExpression(+)\n",
      "                  Identifier(\"width\")\n",
      "                UnaryExpression(-)\n",
      "                  Identifier(\"height\")\n",
      "              BinaryExpression(**)\n",
      "                NumberLiteral(2)\n",
      "                NumberLiteral(3)\n",
      "            ParenthesizedExpression\n",
      "              Identifier(\"width\")\n",
      "      VariableDeclaration(var, false)\n",
      "        VariableDeclarator\n",
      "          Identifier(\"call\")\n",
      "          CallExpression(false)\n",
      "            StaticMemberExpression(false)\n",
      "              NonNullExpression\n",
      "                Identifier(\"width\")\n",
      "              Identifier(\"max\")\n",
      "            ComputedMemberExpression(false)\n",
      "              Identifier(\"height\")\n",
      "              NumberLiteral(0)\n",
      "            NumberLiteral(1)\n",
      "      BlockStatement\n",
      "        ExpressionStatement\n",
      "          CallExpression(false)\n",
      "            Identifier(\"call\")\n",
      "        EmptyStatement\n",
      "      ExpressionStatement\n",
      "        SequenceExpression\n",
      "          AssignmentExpression(=)\n",
      "            Identifier(\"scaled\")\n",
      "            ConditionalExpression\n",
      "              Identifier(\"width\")\n",
      "              Identifier(\"height\")\n",
      "              NumberLiteral(0)\n",
      "          AssignmentExpression(+=)\n",
      "            Identifier(\"call\")\n",
      "            NumberLiteral(1)\n",
      "      IfStatement\n",
      "        Identifier(\"width\")\n",
      "        DebuggerStatement\n",
      "        ThrowStatement\n",
      "          Identifier(\"height\")\n",
      "      LabeledStatement\n",
      "        Identifier(\"loop\")\n",
      "        WhileStatement\n",
      "          Identifier(\"width\")\n",
      "          BlockStatement\n",
      "            IfStatement\n",
      "              Identifier(\"height\")\n",
      "              BreakStatement\n",
      "                Identifier(\"loop\")\n",
      "            ContinueStatement\n",
      "      DoWhileStatement\n",
      "        ExpressionStatement\n",
      "          CallExpression(false)\n",
      "            Identifier(\"call\")\n",
      "        Identifier(\"width\")\n",
      "      SwitchStatement\n",
      "        Identifier(\"width\")\n",
      "        SwitchCase\n",
      "          test:\n",
      "            NumberLiteral(1)\n",
      "          consequent:\n",
      "        SwitchCase\n",
      "          test:\n",
      "            NumberLiteral(2)\n",
      "          consequent:\n",
      "            BreakStatement\n",
      "        SwitchCase\n",
      "          consequent:\n",
      "            ExpressionStatement\n",
      "              CallExpression(false)\n",
      "                Identifier(\"call\")\n",
      "      TryStatement\n",
      "        BlockStatement\n",
      "          ExpressionStatement\n",
      "            CallExpression(false)\n",
      "              Identifier(\"call\")\n",
      "        handler:\n",
      "          CatchClause\n",
      "            Identifier(\"error\")\n",
      "            BlockStatement\n",
      "        finalizer:\n",
      "          BlockStatement\n",
      "            TryStatement\n",
      "              BlockStatement\n",
      "              handler:\n",
      "                CatchClause\n",
      "                  BlockStatement\n",
      "      ForStatement\n",
      "        ForStatement\n",
      "          init:\n",
      "            VariableDeclaration(var, false)\n",
      "              VariableDeclarator\n",
      "                Identifier(\"i\")\n",
      "                NumberLiteral(0)\n",
      "          test:\n",
      "            Identifier(\"i\")\n",
      "          update:\n",
      "            UpdateExpression(postfix ++)\n",
      "              Identifier(\"i\")\n",
      "          ForInStatement\n",
      "            Identifier(\"width\")\n",
      "            Identifier(\"height\")\n",
      "            ForOfStatement(false)\n",
      "              Identifier(\"height\")\n",
      "              Identifier(\"width\")\n",
      "              BreakStatement\n",
      "      ReturnStatement\n",
      "        BinaryExpression(+)\n",
      "          BinaryExpression(+)\n",
      "            BinaryExpression(+)\n",
      "              UpdateExpression(prefix ++)\n",
      "                Identifier(\"width\")\n",
      "              UpdateExpression(postfix ++)\n",
      "                Identifier(\"width\")\n",
      "            UpdateExpression(prefix --)\n",
      "              Identifier(\"height\")\n",
      "          UpdateExpression(postfix --)\n",
      "            Identifier(\"height\")\n",
      "  ExpressionStatement\n",
      "    ImportMeta\n",
      "  ImportDeclaration(evaluation)\n",
      "    specifiers:\n",
      "      ImportDefaultSpecifier\n",
      "        Identifier(\"d\")\n",
      "      ImportNamespaceSpecifier\n",
      "        Identifier(\"ns\")\n",
      "    StringLiteral(\"m\")\n",
      "    attributes:\n",
      "      WithClause\n",
      "        ImportAttribute\n",
      "          Identifier(\"type\")\n",
      "          StringLiteral(\"json\")\n",
      "  ImportDeclaration(evaluation)\n",
      "    specifiers:\n",
      "      ImportSpecifier(false)\n",
      "        Identifier(\"a\")\n",
      "        Identifier(\"b\")\n",
      "      ImportSpecifier(false)\n",
      "        Identifier(\"c\")\n",
      "        Identifier(\"c\")\n",
      "      ImportSpecifier(false)\n",
      "        StringLiteral(\"d\")\n",
      "        Identifier(\"e\")\n",
      "    StringLiteral(\"n\")\n",
      "  ImportDeclaration(source)\n",
      "    specifiers:\n",
      "      ImportDefaultSpecifier\n",
      "        Identifier(\"wasm\")\n",
      "    StringLiteral(\"m\")\n",
      "  ImportDeclaration(defer)\n",
      "    specifiers:\n",
      "      ImportNamespaceSpecifier\n",
      "        Identifier(\"lazy\")\n",
      "    StringLiteral(\"n\")\n",
      "  ExpressionStatement\n",
      "    ImportExpression(source, false)\n",
      "      StringLiteral(\"m\")\n",
      "  ExpressionStatement\n",
      "    ImportExpression(defer, false)\n",
      "      StringLiteral(\"n\")\n",
      "      Identifier(\"b\")\n",
      "  ExpressionStatement\n",
      "    ChainExpression\n",
      "      ImportExpression(defer, true)\n",
      "        StringLiteral(\"o\")\n",
      "  ExportAllDeclaration(false)\n",
      "    exported:\n",
      "      Identifier(\"all\")\n",
      "    StringLiteral(\"m\")\n",
      "    attributes:\n",
      "      WithClause\n",
      "        ImportAttribute\n",
      "          Identifier(\"type\")\n",
      "          StringLiteral(\"json\")\n",
      "  ExportAllDeclaration(false)\n",
      "    StringLiteral(\"n\")\n",
      "  ExportNamedDeclaration(false)\n",
      "    specifiers:\n",
      "      ExportSpecifier(false)\n",
      "        Identifier(\"b\")\n",
      "        Identifier(\"alias\")\n",
      "      ExportSpecifier(false)\n",
      "        Identifier(\"c\")\n",
      "        Identifier(\"c\")\n",
      "    source:\n",
      "      StringLiteral(\"n\")\n",
      "  ExportNamedDeclaration(false)\n",
      "    specifiers:\n",
      "      ExportSpecifier(false)\n",
      "        Identifier(\"e\")\n",
      "        Identifier(\"e\")\n",
      "  ExportNamedDeclaration(false)\n",
      "    declaration:\n",
      "      VariableDeclaration(var, false)\n",
      "        VariableDeclarator\n",
      "          Identifier(\"exported\")\n",
      "          NumberLiteral(1)\n",
      "    specifiers:\n",
      "  ExportDefaultDeclaration\n",
      "    FunctionDeclaration(none)\n",
      "      parameters:\n",
      "      body:\n",
      "  FunctionDeclaration(type_parameters | return_type)\n",
      "    name:\n",
      "      Identifier(\"typed\")\n",
      "    parameters:\n",
      "      AnnotatedBinding(optional)\n",
      "        Identifier(\"a\")\n",
      "      AssignmentPattern\n",
      "        AnnotatedBinding(none)\n",
      "          Identifier(\"b\")\n",
      "          TypeReference\n",
      "            Identifier(\"A\")\n",
      "        NumberLiteral(1)\n",
      "    body:\n",
      "      VariableDeclaration(let, false)\n",
      "        VariableDeclarator\n",
      "          AnnotatedBinding(definite)\n",
      "            Identifier(\"x\")\n",
      "            TypeReference\n",
      "              Identifier(\"B\")\n",
      "    type_parameters:\n",
      "      TypeParameterList\n",
      "        TypeParameter(const)\n",
      "          Identifier(\"T\")\n",
      "    return_type:\n",
      "      KeywordType(void)\n",
      "  ClassDeclaration(none)\n",
      "    decorators:\n",
      "      DecoratorList\n",
      "        Decorator\n",
      "          Identifier(\"d\")\n",
      "        Decorator\n",
      "          ParenthesizedExpression\n",
      "            Identifier(\"d\")\n",
      "    name:\n",
      "      Identifier(\"Decorated\")\n",
      "    body:\n",
      "      PropertyDefinition(static | accessor)\n",
      "        decorators:\n",
      "          DecoratorList\n",
      "            Decorator\n",
      "              CallExpression(false)\n",
      "                StaticMemberExpression(false)\n",
      "                  Identifier(\"d\")\n",
      "                  Identifier(\"x\")\n",
      "        Identifier(\"y\")\n",
      "        value:\n",
      "          NumberLiteral(1)\n",
      "      MethodDefinition(method, none)\n",
      "        DecoratorList\n",
      "          Decorator\n",
      "            Identifier(\"d\")\n",
      "        Identifier(\"m\")\n",
      "        FunctionExpression(none)\n",
      "          parameters:\n",
      "          body:\n",
      "  TypeAliasDeclaration(false)\n",
      "    Identifier(\"Alias\")\n",
      "    TypeParameterList\n",
      "      TypeParameter(in | out)\n",
      "        Identifier(\"T\")\n",
      "        constraint:\n",
      "          TypeReference\n",
      "            Identifier(\"A\")\n",
      "        default:\n",
      "          TypeReference\n",
      "            Identifier(\"B\")\n",
      "    KeywordType(intrinsic)\n",
      "  EnumDeclaration(true, false)\n",
      "    Identifier(\"Kind\")\n",
      "    EnumMember(false)\n",
      "      Identifier(\"A\")\n",
      "    EnumMember(false)\n",
      "      StringLiteral(\"b\")\n",
      "      NumberLiteral(1)\n",
      "  ModuleDeclaration(namespace, true)\n",
      "    Identifier(\"Space\")\n",
      "    body:\n",
      "      ModuleBlock\n",
      "        FunctionDeclaration(return_type | no_body)\n",
      "          name:\n",
      "            Identifier(\"f\")\n",
      "          parameters:\n",
      "          body:\n",
      "          return_type:\n",
      "            KeywordType(void)\n",
      "  ModuleDeclaration(module, true)\n",
      "    StringLiteral(\"*.css\")\n",
      "    attributes:\n",
      "      TypeLiteral\n",
      "        PropertySignature(none)\n",
      "          Identifier(\"type\")\n",
      "          LiteralType\n",
      "            StringLiteral(\"css\")\n",
      "  ImportDeclaration(type)\n",
      "    specifiers:\n",
      "      ImportNamespaceSpecifier\n",
      "        Identifier(\"types\")\n",
      "    StringLiteral(\"m\")\n",
      "  ImportDeclaration(evaluation)\n",
      "    specifiers:\n",
      "      ImportSpecifier(true)\n",
      "        Identifier(\"T\")\n",
      "        Identifier(\"U\")\n",
      "    StringLiteral(\"n\")\n",
      "  ImportEqualsDeclaration(false)\n",
      "    Identifier(\"req\")\n",
      "    ExternalModuleReference\n",
      "      StringLiteral(\"m\")\n",
      "  ExportNamedDeclaration(false)\n",
      "    declaration:\n",
      "      ImportEqualsDeclaration(false)\n",
      "        Identifier(\"member\")\n",
      "        QualifiedName\n",
      "          Identifier(\"Space\")\n",
      "          Identifier(\"f\")\n",
      "    specifiers:\n",
      "  ExportNamedDeclaration(true)\n",
      "    specifiers:\n",
      "      ExportSpecifier(false)\n",
      "        Identifier(\"U\")\n",
      "        Identifier(\"U\")\n",
      "  ExportAssignment\n",
      "    Identifier(\"req\")\n",
      "  InterfaceDeclaration(false)\n",
      "    Identifier(\"Members\")\n",
      "    extends:\n",
      "      HeritageClause\n",
      "        TypeReference\n",
      "          Identifier(\"Shape\")\n",
      "        TypeReference\n",
      "          QualifiedName\n",
      "            Identifier(\"Space\")\n",
      "            Identifier(\"T\")\n",
      "          TypeReference\n",
      "            Identifier(\"A\")\n",
      "    members:\n",
      "      IndexSignature(readonly)\n",
      "        AnnotatedBinding(none)\n",
      "          Identifier(\"k\")\n",
      "          KeywordType(string)\n",
      "        TypeReference\n",
      "          Identifier(\"A\")\n",
      "      MethodSignature(method, optional, type_parameters | return_type)\n",
      "        Identifier(\"m\")\n",
      "        parameters:\n",
      "          Identifier(\"a\")\n",
      "        type_parameters:\n",
      "          TypeParameterList\n",
      "            TypeParameter(none)\n",
      "              Identifier(\"T\")\n",
      "        return_type:\n",
      "          TypeReference\n",
      "            Identifier(\"T\")\n",
      "      CallSignature(return_type)\n",
      "        parameters:\n",
      "        return_type:\n",
      "          KeywordType(void)\n",
      "      ConstructSignature(return_type)\n",
      "        parameters:\n",
      "          AnnotatedBinding(none)\n",
      "            Identifier(\"a\")\n",
      "            TypeReference\n",
      "              Identifier(\"A\")\n",
      "        return_type:\n",
      "          TypeReference\n",
      "            Identifier(\"B\")\n",
      "      MethodSignature(get, none, return_type)\n",
      "        Identifier(\"g\")\n",
      "        parameters:\n",
      "        return_type:\n",
      "          TypeReference\n",
      "            Identifier(\"A\")\n",
      "      MethodSignature(set, none, none)\n",
      "        Identifier(\"s\")\n",
      "        Identifier(\"v\")\n",
      "  VariableDeclaration(let, false)\n",
      "    VariableDeclarator\n",
      "      AnnotatedBinding(none)\n",
      "        Identifier(\"literal\")\n",
      "        TypeLiteral\n",
      "          PropertySignature(optional)\n",
      "            Identifier(\"a\")\n",
      "            TypeLiteral\n",
      "              PropertySignature(none)\n",
      "                Identifier(\"b\")\n",
      "                TypeReference\n",
      "                  Identifier(\"A\")\n",
      "          PropertySignature(computed)\n",
      "            Identifier(\"c\")\n",
      "            TypeReference\n",
      "              Identifier(\"B\")\n",
      "  TypeAliasDeclaration(false)\n",
      "    Identifier(\"F\")\n",
      "    FunctionType(return_type)\n",
      "      parameters:\n",
      "        AnnotatedBinding(none)\n",
      "          Identifier(\"a\")\n",
      "          TypeReference\n",
      "            Identifier(\"A\")\n",
      "      return_type:\n",
      "        TypePredicate(false)\n",
      "          Identifier(\"a\")\n",
      "          TypeReference\n",
      "            Identifier(\"B\")\n",
      "  TypeAliasDeclaration(false)\n",
      "    Identifier(\"N\")\n",
      "    ConstructorType(type_parameters | return_type, true)\n",
      "      parameters:\n",
      "      type_parameters:\n",
      "        TypeParameterList\n",
      "          TypeParameter(none)\n",
      "            Identifier(\"T\")\n",
      "      return_type:\n",
      "        TypeReference\n",
      "          Identifier(\"T\")\n",
      "  TypeAliasDeclaration(false)\n",
      "    Identifier(\"M\")\n",
      "    MappedType(-, +)\n",
      "      TypeParameter(none)\n",
      "        Identifier(\"K\")\n",
      "        constraint:\n",
      "          TypeOperator(keyof)\n",
      "            TypeReference\n",
      "              Identifier(\"A\")\n",
      "      name_type:\n",
      "        TemplateLiteralType\n",
      "          quasis:\n",
      "            TemplateElement(\"x\", \"x\")\n",
      "            TemplateElement(\"\", \"\")\n",
      "          types:\n",
      "            TypeReference\n",
      "              Identifier(\"K\")\n",
      "      ty:\n",
      "        IndexedAccessType\n",
      "          TypeReference\n",
      "            Identifier(\"A\")\n",
      "          TypeReference\n",
      "            Identifier(\"K\")\n",
      "  TypeAliasDeclaration(false)\n",
      "    Identifier(\"P\")\n",
      "    MappedType(present, present)\n",
      "      TypeParameter(none)\n",
      "        Identifier(\"K\")\n",
      "        constraint:\n",
      "          TypeReference\n",
      "            Identifier(\"A\")\n",
      "      ty:\n",
      "        ParenthesizedType\n",
      "          TypeOperator(readonly)\n",
      "            ArrayType\n",
      "              TypeReference\n",
      "                Identifier(\"B\")\n",
      "  TypeAliasDeclaration(false)\n",
      "    Identifier(\"X\")\n",
      "    ConditionalType\n",
      "      TypeReference\n",
      "        Identifier(\"A\")\n",
      "      ArrayType\n",
      "        ParenthesizedType\n",
      "          InferType\n",
      "            TypeParameter(none)\n",
      "              Identifier(\"U\")\n",
      "              constraint:\n",
      "                TypeReference\n",
      "                  Identifier(\"B\")\n",
      "      TypeQuery\n",
      "        QualifiedName\n",
      "          Identifier(\"a\")\n",
      "          Identifier(\"b\")\n",
      "        TypeReference\n",
      "          Identifier(\"U\")\n",
      "      ImportType(false)\n",
      "        LiteralType\n",
      "          StringLiteral(\"m\")\n",
      "        attributes:\n",
      "          WithClause\n",
      "        qualifier:\n",
      "          Identifier(\"C\")\n",
      "        type_arguments:\n",
      "          TypeReference\n",
      "            Identifier(\"D\")\n",
      "  VariableDeclaration(const, true)\n",
      "    VariableDeclarator\n",
      "      AnnotatedBinding(none)\n",
      "        Identifier(\"unique\")\n",
      "        TypeOperator(unique)\n",
      "          KeywordType(symbol)\n",
      "  ClassDeclaration(type_parameters | implements | abstract)\n",
      "    name:\n",
      "      Identifier(\"Full\")\n",
      "    super_class:\n",
      "      ExpressionWithTypeArguments\n",
      "        Identifier(\"Decorated\")\n",
      "        TypeReference\n",
      "          Identifier(\"T\")\n",
      "    body:\n",
      "      MethodDefinition(constructor, none)\n",
      "        Identifier(\"constructor\")\n",
      "        FunctionExpression(none)\n",
      "          parameters:\n",
      "            ModifiedParameter(private | readonly)\n",
      "              DecoratorList\n",
      "                Decorator\n",
      "                  Identifier(\"d\")\n",
      "              Identifier(\"a\")\n",
      "          body:\n",
      "      IndexSignature(static)\n",
      "        AnnotatedBinding(none)\n",
      "          Identifier(\"k\")\n",
      "          KeywordType(string)\n",
      "        TypeReference\n",
      "          Identifier(\"A\")\n",
      "      MethodDefinition(method, protected | abstract | optional)\n",
      "        Identifier(\"m\")\n",
      "        FunctionExpression(return_type | no_body)\n",
      "          parameters:\n",
      "          body:\n",
      "          return_type:\n",
      "            TypeReference\n",
      "              Identifier(\"B\")\n",
      "      PropertyDefinition(declare)\n",
      "        Identifier(\"x\")\n",
      "    type_parameters:\n",
      "      TypeParameterList\n",
      "        TypeParameter(none)\n",
      "          Identifier(\"T\")\n",
      "    implements:\n",
      "      HeritageClause\n",
      "        TypeReference\n",
      "          Identifier(\"Shape\")\n",
      "  VariableDeclaration(var, false)\n",
      "    VariableDeclarator\n",
      "      Identifier(\"asserted\")\n",
      "      SatisfiesExpression\n",
      "        AsExpression\n",
      "          Identifier(\"shape\")\n",
      "          TypeReference\n",
      "            Identifier(\"const\")\n",
      "        TypeReference\n",
      "          Identifier(\"Shape\")\n",
      "  VariableDeclaration(var, false)\n",
      "    VariableDeclarator\n",
      "      Identifier(\"cast\")\n",
      "      TypeAssertion\n",
      "        TypeReference\n",
      "          Identifier(\"Shape\")\n",
      "        Identifier(\"shape\")\n",
      "  InterfaceDeclaration(false)\n",
      "    Identifier(\"Derived\")\n",
      "    extends:\n",
      "      HeritageClause\n",
      "        CallExpression(false)\n",
      "          StaticMemberExpression(false)\n",
      "            Identifier(\"Space\")\n",
      "            Identifier(\"f\")\n",
      "          Identifier(\"cast\")\n",
      "        TypeReference\n",
      "          Identifier(\"Shape\")\n",
      "    members:\n",
      "      MethodSignature(get, static | private, none)\n",
      "        Identifier(\"g\")\n",
    )
  );
}

#[test]
fn javascript_positions_are_utf16_offsets() {
  // `js/wire.mjs` 把 UTF-8 字节偏移换算成 UTF-16 偏移：2、3、4 字节字符各占 1、1、2 个单元。
  // 读取器按字符宽度分段，记住上一次查到的段，所以另测纯 ASCII、从第一个字符起就不是 ASCII、各种宽度
  // 反复交替，以及一长段 ASCII 之后才出现的字符。缓冲区起点没有对齐时结果应相同。
  const SCRIPT: &str = "
    import { readFileSync } from 'node:fs';
    import { pathToFileURL } from 'node:url';
    const { WireReader } = await import(pathToFileURL(process.argv[1]));
    const wire = readFileSync('out/ast.bin'), source = readFileSync('out/source.js', 'utf8');
    const shifted = new Uint8Array(wire.length + 4);
    const positions = [0, 1].map((at) => {
      shifted.set(wire, at);
      const ast = new WireReader(shifted.subarray(at, at + wire.length), source);
      const lines = [];
      for (let id = 0; id < ast.nodeCount; id++) lines.push(`${ast.start(id)} ${ast.end(id)}`);
      return lines.join('\\n');
    });
    if (positions[0] !== positions[1]) throw new Error('unaligned input differs');
    console.log(positions[0]);
  ";
  let directory = TempDir::new();
  let module = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../js/wire.mjs");
  for source in [
    "a; var é = '中文' + b, 𠮷 = '😀x'; c".to_owned(),
    "var x = 1; y".to_owned(),
    "'😀'; é".to_owned(),
    "f('é中😀中é', 名é, 'x'); 𠮷; a; ".repeat(40),
    format!("{}é; b; '中'; c", "a; ".repeat(100)),
  ] {
    let source = source.as_str();
    let arena = Bump::new();
    let ast = parse(source, &arena).unwrap();
    fs::write(
      directory.0.join("out/ast.bin"),
      ast.to_wire_bytes().unwrap(),
    )
    .unwrap();
    fs::write(directory.0.join("out/source.js"), source).unwrap();
    let output = Command::new("node")
      .args(["--input-type=module", "-e", SCRIPT])
      .arg(&module)
      .current_dir(&directory.0)
      .output()
      .expect("Node.js must be installed and available as 'node'");
    assert!(
      output.status.success(),
      "{}",
      String::from_utf8_lossy(&output.stderr)
    );
    let units = |byte: u32| source[..byte as usize].encode_utf16().count();
    let expected: String = ast
      .node_spans()
      .iter()
      .map(|span| format!("{} {}\n", units(span.start), units(span.end)))
      .collect();
    assert_eq!(
      String::from_utf8(output.stdout).unwrap(),
      expected,
      "{source}"
    );
  }
}

#[test]
fn generated_javascript_tables_match_the_node_list() {
  // `js/wire.mjs` 的 ENUMS 和 LAYOUT 表由 `crate::nodes` 的清单生成。
  assert_generated("wire.mjs", &crate::wire::schema::javascript_tables());
}

#[test]
fn generated_javascript_builders_match_the_table() {
  // `js/estree.mjs` 的构造函数由 `crate::estree` 的映射表生成。
  assert_generated("estree.mjs", &crate::estree::javascript::builders());
}

#[test]
fn generated_javascript_node_types_match_the_table() {
  // `walk` 用的节点表与 TypeScript 类型也由映射表生成。
  assert_generated("nodes.mjs", &crate::estree::node_types::javascript());
  assert_generated("nodes.d.ts", &crate::estree::node_types::typescript());
}

#[test]
fn generated_javascript_token_kinds_match_the_table() {
  assert_generated("tokens.mjs", &crate::wire::token::javascript());
  assert_generated("tokens.d.ts", &crate::wire::token::typescript());
}

/// `js/<file>` 的生成段须与 `generated` 一致。设置 UNOS_BLESS=1 运行测试时把生成结果写回文件。
fn assert_generated(file: &str, generated: &str) {
  const BEGIN: &str = "// BEGIN GENERATED\n";
  const END: &str = "// END GENERATED\n";
  let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
    .join("../../js")
    .join(file);
  // Windows 检出时 Git 可能把换行转成 CRLF；统一成 LF 再比较，写回时也用 LF。
  let text = fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
  let start = text
    .find(BEGIN)
    .expect("the file must contain the BEGIN GENERATED marker")
    + BEGIN.len();
  let end = start
    + text[start..]
      .find(END)
      .expect("the file must contain the END GENERATED marker");
  if std::env::var_os("UNOS_BLESS").is_some() {
    let updated = format!("{}{generated}{}", &text[..start], &text[end..]);
    if updated != text {
      fs::write(&path, updated).unwrap();
    }
    return;
  }
  assert!(
    text[start..end] == *generated,
    "js/{file} is out of date; rerun the tests with UNOS_BLESS=1"
  );
}

/// `js/estree.mjs` 的 `toDiagnostics`：文案带名称，位置是 UTF-16 偏移。
#[test]
fn javascript_reads_diagnostics() {
  let cases = [
    ("let a;", r#"[]"#),
    // 汉字占一个 UTF-16 码元，表情占两个
    (
      "'汉字😀'; let 名; let 名;",
      r#"[{"message":"identifier '名' has already been declared","start":19,"end":20}]"#,
    ),
    // 源码末尾是空范围，BOM 计入位置
    (
      "\u{FEFF}'😀' +",
      r#"[{"message":"expected expression","start":7,"end":7}]"#,
    ),
    // 文案按位置依次取自池段，它之前是解码后的字符串
    (
      "'\\x41\\ud800'; let a = ;\nlet bb; let bb;",
      r#"[{"message":"expected expression","start":22,"end":23},{"message":"identifier 'bb' has already been declared","start":36,"end":38}]"#,
    ),
  ];
  let directory = TempDir::new();
  for (index, (source, _)) in cases.iter().enumerate() {
    let arena = Bump::new();
    let options = ParseOptions::default().with_language(Language::JavaScript);
    let wire = parse_recovering(source, &arena, options)
      .to_wire_bytes()
      .unwrap();
    fs::write(directory.path().join(format!("{index}.bin")), wire).unwrap();
    fs::write(directory.path().join(format!("{index}.js")), source).unwrap();
  }
  let script = r#"
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
const { toDiagnostics } = await import(pathToFileURL(process.argv[1]));
const utf8 = new TextDecoder("utf-8", { ignoreBOM: true });
for (let i = 0; i < Number(process.argv[2]); i++) {
    const source = utf8.decode(readFileSync(`${i}.js`));
    console.log(JSON.stringify(toDiagnostics(readFileSync(`${i}.bin`), source)));
}
"#;
  let output = Command::new("node")
    .args(["--input-type=module", "--eval", script, "--"])
    .arg(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../js/estree.mjs"))
    .arg(cases.len().to_string())
    .current_dir(directory.path())
    .output()
    .expect("Node.js must be installed and available as 'node'");
  assert!(
    output.status.success(),
    "{}",
    String::from_utf8_lossy(&output.stderr)
  );
  let actual = String::from_utf8(output.stdout).unwrap();
  let expected = cases.map(|(_, diagnostics)| diagnostics);
  assert_eq!(actual.lines().collect::<Vec<_>>(), expected);
}
