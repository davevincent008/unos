use super::{AggregatedWorkload, CallgrindTotals, SampleRow, render_report};

#[test]
fn compares_shared_workloads_and_lists_new_workloads_separately() {
  let first = AggregatedWorkload {
    base_parse_ns: 2_000_000,
    head_parse_ns: 1_000_000,
    base_wire_ns: 1_000_000,
    head_wire_ns: 1_000_000,
    base_arena: 200,
    head_arena: 100,
  };
  let second = AggregatedWorkload {
    base_parse_ns: 4_000_000,
    head_parse_ns: 4_000_000,
    base_wire_ns: 1_000_000,
    head_wire_ns: 1_440_000,
    base_arena: 200,
    head_arena: 300,
  };
  let added = SampleRow {
    name: "new-js".into(),
    parse_ns: 80_000_000,
    wire_ns: 50_000_000,
    arena_bytes: 5000,
  };
  let report = render_report(
    "abc1234",
    "def5678",
    3,
    Ok((
      CallgrindTotals {
        parse_ir: 200,
        wire_ir: 500,
      },
      CallgrindTotals {
        parse_ir: 180,
        wire_ir: 600,
      },
    )),
    &[("first-js".into(), first), ("second-js".into(), second)],
    &[added],
  );

  // 两个共有场景等权，几何平均分别为 sqrt(0.5 × 1) 和 sqrt(1 × 1.44)。
  assert!(report.contains("解析耗时整体下降 29.29%，Wire 编码耗时整体上升 20.00%"));
  assert!(report.contains("Arena 分配量增加 1 个场景，减少 1 个，持平 0 个"));
  assert!(report.contains("| 解析 | 200 | 180 | -10.00% |"));
  assert!(report.contains("| Wire 编码 | 500 | 600 | +20.00% |"));
  let (comparison, additions) = report.split_once("### 当前版本新增的场景").unwrap();
  assert!(!comparison.contains("`new-js`"));
  assert!(additions.contains("| `new-js` | 80.000 | 50.000 | 5000 |"));
}

#[test]
fn reports_identical_arena_bytes_and_explains_missing_instructions() {
  let workload = AggregatedWorkload {
    base_parse_ns: 1_000_000,
    head_parse_ns: 1_000_000,
    base_wire_ns: 1_000_000,
    head_wire_ns: 1_000_000,
    base_arena: 128,
    head_arena: 128,
  };
  let reason = "基线版本缺少 `--once`";
  let report = render_report(
    "old",
    "new",
    3,
    Err(reason),
    &[("same-js".into(), workload)],
    &[],
  );

  assert!(report.contains(reason));
  assert!(!report.contains("### CPU 指令数"));
  assert!(report.contains("全部 1 个场景的 Arena 分配量均与基线相同"));
  assert!(report.contains("128 | 128 | 0.00%"));
}

#[test]
fn avoids_claiming_a_change_without_any_shared_workloads() {
  let added = SampleRow {
    name: "only-js".into(),
    parse_ns: 10_000,
    wire_ns: 2_000,
    arena_bytes: 64,
  };
  let report = render_report("old", "new", 3, Err("缺少 Valgrind"), &[], &[added]);

  assert!(report.contains("| `only-js` | 0.010 | 0.002 | 64 |"));
  assert!(report.contains("两个版本没有共有场景"));
  assert!(!report.contains("### 各场景耗时与内存"));
}
