use super::callgrind::{gated_callgrind, parse_gated_ir};
use super::{CallgrindTotals, Comparison, Matched, Single, Timing, render_commit, render_markdown};

fn ir(parse_ir: u64, wire_ir: u64) -> CallgrindTotals {
  CallgrindTotals { parse_ir, wire_ir }
}

fn matched(name: &str, base_arena: usize, head_arena: usize) -> Matched {
  Matched {
    name: name.into(),
    base_arena,
    head_arena,
    timing: None,
  }
}

fn comparison(matched: Vec<Matched>, head_only: Vec<Single>, base_only: Vec<Single>) -> Comparison {
  Comparison {
    base_label: "abc1234".into(),
    head_label: "def5678+工作区".into(),
    rounds: None,
    base_ir: ir(200, 500),
    head_ir: ir(180, 600),
    matched,
    head_only,
    base_only,
  }
}

#[test]
fn commit_summary_reports_unchanged_arena() {
  let c = comparison(
    vec![matched("a-js", 128, 128), matched("b-js", 64, 64)],
    vec![],
    vec![],
  );
  let text = render_commit(&c);

  assert!(text.starts_with("bench（本地 Callgrind，abc1234 → def5678+工作区）：\n"));
  assert!(text.contains("- Ir：解析 200 → 180（-10.00%），编码 500 → 600（+20.00%）\n"));
  assert!(text.contains("- Arena：2 个共有场景全部与基线相同\n"));
  assert!(!text.contains("含场景增减"));
}

#[test]
fn commit_summary_lists_changed_arena() {
  let c = comparison(
    vec![matched("a-js", 200, 100), matched("b-js", 64, 64)],
    vec![],
    vec![],
  );
  let text = render_commit(&c);

  assert!(text.contains("- Arena：2 个共有场景中 1 个变化：a-js 200 → 100（-50.00%）\n"));
  assert!(!text.contains("b-js"));
}

#[test]
fn commit_summary_lists_added_and_removed_workloads() {
  let added = Single {
    name: "new-js".into(),
    arena: 5000,
    timing: None,
  };
  let removed = Single {
    name: "old-js".into(),
    arena: 10,
    timing: None,
  };
  let c = comparison(vec![matched("a-js", 1, 1)], vec![added], vec![removed]);
  let text = render_commit(&c);

  assert!(text.contains("（+20.00%），含场景增减\n"));
  assert!(text.contains("- 新增场景：new-js（Arena 5000 B）\n"));
  assert!(text.contains("- 移除场景：old-js（Arena 10 B）\n"));
}

#[test]
fn markdown_report_shows_timing_only_when_sampled() {
  let mut c = comparison(vec![matched("a-js", 128, 128)], vec![], vec![]);
  let plain = render_markdown(&c);
  assert!(plain.contains("| 解析 | 200 | 180 | -10.00% |"));
  assert!(plain.contains("| `a-js` | 128 | 128 | 0.00% |\n"));
  assert!(!plain.contains("几何平均"));

  c.rounds = Some(3);
  c.matched[0].timing = Some((
    Timing {
      parse_ns: 2_000_000,
      wire_ns: 1_000_000,
    },
    Timing {
      parse_ns: 1_000_000,
      wire_ns: 1_440_000,
    },
  ));
  let timed = render_markdown(&c);
  assert!(timed.contains("交替采样 3 轮"));
  assert!(timed.contains("解析下降 50.00%，Wire 编码上升 44.00%"));
  assert!(timed.contains("| `a-js` | 128 | 128 | 0.00% | -50.00% | +44.00% |\n"));
}

/// `--instr-atstart=no` 时门控函数永远采集不到；为 0 的结果须报错，不能当作有效值。
#[test]
fn gated_collection_requires_a_nonzero_count() {
  let out = std::env::temp_dir().join(format!("unos-gated-ir-{}.out", std::process::id()));
  let command = gated_callgrind("*gate*", &out);
  let args: Vec<_> = command.get_args().collect();
  assert!(args.contains(&"--collect-atstart=no".as_ref()));
  assert!(args.contains(&"--toggle-collect=*gate*".as_ref()));

  std::fs::write(&out, "events: Ir\nsummary: 0\n").unwrap();
  let empty = parse_gated_ir("*gate*", &out);
  std::fs::write(&out, "events: Ir\nsummary: 12\n").unwrap();
  let collected = parse_gated_ir("*gate*", &out);
  std::fs::remove_file(&out).unwrap();
  assert!(empty.unwrap_err().contains("*gate*"));
  assert_eq!(collected, Ok(12));
}
