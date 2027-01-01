use super::{WireError, WireLayout, allocate_output, wire_byte_len};
use std::error::Error;

#[test]
fn checks_wire_count_limits_without_allocating_ast_storage() {
  let empty = WireLayout::new(0, 0, 0, 0, 0, 0).unwrap();
  assert_eq!(
    (
      empty.nodes,
      empty.extras,
      empty.comments,
      empty.diagnostics,
      empty.tokens,
      empty.pool_bytes
    ),
    (0, 0, 0, 0, 0, 0)
  );
  assert_eq!(empty.byte_len, 36);

  let max = u32::MAX as usize;
  let maximum_counts = WireLayout::new(max, max, max, max, max, max);
  if usize::BITS > 32 {
    let layout = maximum_counts.unwrap();
    assert_eq!(
      (
        layout.nodes,
        layout.extras,
        layout.comments,
        layout.diagnostics,
        layout.tokens,
        layout.pool_bytes
      ),
      (u32::MAX, u32::MAX, u32::MAX, u32::MAX, u32::MAX, u32::MAX)
    );
    // 每个节点 36 字节、子节点编号 4 字节、注释 12 字节、诊断 16 字节、token 12 字节、池 1 字节，加 36 字节的
    // 头部。
    assert_eq!(layout.byte_len as u64, u64::from(u32::MAX) * 81 + 36);
  } else {
    assert!(matches!(
      maximum_counts,
      Err(WireError::SizeOverflow {
        field: "output byte length"
      })
    ));
  }

  // On 32-bit targets usize cannot represent a count outside the wire range.
  if let Some(too_many) = max.checked_add(1) {
    for (nodes, extras, comments, diagnostics, tokens, pool_bytes, expected_field) in [
      (too_many, 0, 0, 0, 0, 0, "node count"),
      (0, too_many, 0, 0, 0, 0, "extras count"),
      (0, 0, too_many, 0, 0, 0, "comment count"),
      (0, 0, 0, too_many, 0, 0, "diagnostic count"),
      (0, 0, 0, 0, too_many, 0, "token count"),
      (0, 0, 0, 0, 0, too_many, "pool byte count"),
    ] {
      assert!(matches!(
        WireLayout::new(nodes, extras, comments, diagnostics, tokens, pool_bytes),
        Err(WireError::SizeOverflow { field }) if field == expected_field
      ));
    }
  }
}

#[test]
fn checks_wire_length_multiplication_and_addition() {
  assert_eq!(
    wire_byte_len(1, 2, 3, 4, 5, 6).unwrap(),
    36 + 36 + 8 + 36 + 64 + 60 + 6
  );

  for (nodes, extras, comments, diagnostics, tokens, pool_bytes) in [
    (usize::MAX, 0, 0, 0, 0, 0),
    (0, usize::MAX, 0, 0, 0, 0),
    (0, 0, usize::MAX, 0, 0, 0),
    (0, 0, 0, usize::MAX, 0, 0),
    (0, 0, 0, 0, usize::MAX, 0),
    (0, 0, 0, 0, 0, usize::MAX),
    (1, 0, 0, 0, 0, usize::MAX - 36),
    (0, 1, 0, 0, 0, usize::MAX - 36),
    (0, 0, 1, 0, 0, usize::MAX - 36),
    (0, 0, 0, 1, 0, usize::MAX - 36),
    (0, 0, 0, 0, 1, usize::MAX - 36),
  ] {
    assert!(matches!(
      wire_byte_len(nodes, extras, comments, diagnostics, tokens, pool_bytes),
      Err(WireError::SizeOverflow {
        field: "output byte length"
      })
    ));
  }
}

#[test]
fn reports_output_reservation_failure() {
  // This exceeds Vec's maximum capacity on every target; it does not rely on
  // exhausting the machine's memory or allocating a huge AST.
  let error = allocate_output(usize::MAX).unwrap_err();
  assert!(matches!(&error, WireError::AllocationFailed(_)));
  assert!(error.source().is_some());
  assert!(
    error
      .to_string()
      .starts_with("could not allocate wire output:")
  );
}
