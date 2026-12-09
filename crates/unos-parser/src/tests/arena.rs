//! 外部传入的 `Bump` 在文件之间 `reset()` 后复用（AGENTS.md “Arena 纪律”）。
//!
//! bumpalo 的 `Bump::reset` 释放除当前块（最近分配、也是最大的块）以外的所有块，并把游标退回块首；
//! `allocated_bytes()` 是现存各块容量之和。因此只要后续文件放得进保留下来的块，批处理就不再向分配器
//! 要内存。这里验证：reset 后的解析结果与全新 arena 上的完全一致，且 arena 容量不再增长。

use crate::{
  Language, ParseError, ParseOptions, parse_with_options,
  semantic::{self, AnalyzeOptions},
  syntax,
};
use bumpalo::Bump;

fn js() -> ParseOptions {
  ParseOptions {
    language: Language::JavaScript,
    ..ParseOptions::default()
  }
}

/// 一批文件：覆盖 arena 中的每个数组。`string_pool` 由转义解码触发，`wtf8_pool` 由孤立代理项触发；
/// 最后一个输入报语法错误，验证失败路径之后照样可以 reset 复用。
const BATCH: [(&str, Language); 6] = [
  (
    "var a = b + c * d; function f(x, y) { return [x, y]; }",
    Language::JavaScript,
  ),
  (
    r#"var \u0061bc = "\x41\u{42}C"; label: for (;;) break label;"#,
    Language::JavaScript,
  ),
  (r#"let s = "\uD800" + 'ok';"#, Language::JavaScript),
  ("interface Person { name: string }", Language::TypeScript),
  (
    "class A { #x = 1; static { this.#x; } } export default A;",
    Language::TypeScript,
  ),
  ("var x = (1;", Language::JavaScript),
];

/// 一个文件的完整产物：调试树与 wire 字节都由 arena 中的数据生成，任何残留或错位都会反映在这里。
fn snapshot(
  source: &str,
  language: Language,
  arena: &Bump,
) -> Result<(String, Vec<u8>), ParseError> {
  let options = ParseOptions {
    language,
    ..ParseOptions::default()
  };
  let ast = parse_with_options(source, arena, options)?;
  let wire = ast.to_wire_bytes().expect("wire encoding");
  Ok((format!("{:?}", ast.tree()), wire))
}

#[test]
fn reset_between_files_reuses_one_chunk() {
  let mut arena = Bump::with_capacity(1 << 20);
  let capacity = arena.allocated_bytes();
  // 跑两轮：第二轮的每个文件都落在上一轮用过的同一块内存上。
  for _ in 0..2 {
    for (source, language) in BATCH {
      let reused = snapshot(source, language, &arena);
      let fresh = snapshot(source, language, &Bump::new());
      assert_eq!(reused, fresh, "{source}");
      assert_eq!(
        arena.allocated_bytes(),
        capacity,
        "{source}: arena grew a new chunk"
      );
      arena.reset();
      assert_eq!(arena.allocated_bytes(), capacity);
    }
  }
  assert!(
    BATCH
      .iter()
      .any(|&(source, language)| snapshot(source, language, &arena).is_err())
  );
}

#[test]
fn reset_after_large_file_settles_on_one_chunk() {
  let mut arena = Bump::new();
  let large = "{ var a = b + c * d; let s = \"\\x41\"; function f(x) { return { x, y: [x] }; } }\n"
    .repeat(2000);
  let (tree, _) = snapshot(&large, Language::JavaScript, &arena).unwrap();
  assert!(tree.starts_with("Program"));
  // 首次解析大文件时 arena 扩出多个块，reset 只保留最大的一块，它未必装得下整份产物；
  // 再解析时 bumpalo 按至少翻倍的大小申请新块，几轮之内保留块就能装下全部，此后容量不再变化。
  arena.reset();
  let mut retained = arena.allocated_bytes();
  let mut rounds = 0;
  loop {
    let again = snapshot(&large, Language::JavaScript, &arena).unwrap();
    assert_eq!(again.0, tree);
    let grown = arena.allocated_bytes() != retained;
    arena.reset();
    if !grown {
      break;
    }
    retained = arena.allocated_bytes();
    rounds += 1;
    assert!(
      rounds <= 3,
      "arena still growing after {rounds} warm-up rounds"
    );
  }
  // 稳定后，更小的文件都落在保留块里。
  for _ in 0..3 {
    for (source, language) in BATCH {
      let _ = snapshot(source, language, &arena);
      assert_eq!(
        arena.allocated_bytes(),
        retained,
        "{source}: arena grew after reset"
      );
      arena.reset();
    }
  }
  // 小文件之后再处理大文件，也不再向分配器要内存。
  let again = snapshot(&large, Language::JavaScript, &arena).unwrap();
  assert_eq!(again.0, tree);
  assert_eq!(arena.allocated_bytes(), retained);
}

#[test]
fn semantic_model_outlives_arena_reset() {
  let mut arena = Bump::with_capacity(1 << 16);
  let first = "function f(a) { let b = a; return b + c; }";
  let model = {
    let parsed = syntax::parse(first, &arena, js()).unwrap();
    semantic::analyze(&parsed, AnalyzeOptions::default().with_check(true)).unwrap()
  };
  arena.reset();

  // 作用域冲突不在 `syntax::parse` 中报告，由独立检查发现；失败之后 arena 照样复用。
  // ES2026 §14.2.1：块内 LexicallyDeclaredNames 不得重复。
  let source = "{ let x; let x; }";
  let error = {
    let parsed = syntax::parse(source, &arena, js()).unwrap();
    semantic::check(&parsed).unwrap_err()
  };
  let fresh_error =
    semantic::check(&syntax::parse(source, &Bump::new(), js()).unwrap()).unwrap_err();
  assert_eq!(error, fresh_error);
  arena.reset();

  let second = "var x = 1; x;";
  let reused = {
    let parsed = syntax::parse(second, &arena, js()).unwrap();
    semantic::analyze(&parsed, AnalyzeOptions::default()).unwrap()
  };
  arena.reset();

  // reset 之前得到的模型不借用 arena，仍与全新 arena 上建立的模型一致。
  let fresh = |source| {
    let arena = Bump::new();
    let parsed = syntax::parse(source, &arena, js()).unwrap();
    format!(
      "{:?}",
      semantic::analyze(&parsed, AnalyzeOptions::default()).unwrap()
    )
  };
  assert_eq!(format!("{model:?}"), fresh(first));
  assert_eq!(format!("{reused:?}"), fresh(second));
  assert!(!model.scopes().is_empty());
}
