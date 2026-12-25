//! 不依赖 Zig、Valgrind 与 Yuku 检出的部分。

use super::*;

fn strings(args: &[&str]) -> Vec<String> {
  args.iter().map(|&arg| arg.to_owned()).collect()
}

fn job(endpoint: Endpoint, options: ParseOptions) -> Job {
  Job {
    endpoint,
    options,
    warmups: 0,
    samples: 1,
    path: PathBuf::from("a"),
  }
}

#[test]
fn job_arguments_round_trip() {
  for endpoint in Endpoint::ALL {
    for (language_name, language) in LANGUAGES {
      for (source_type_name, source_type) in SOURCE_TYPES {
        let options = ParseOptions::default()
          .with_language(language)
          .with_source_type(source_type);
        let job = Job {
          warmups: 2,
          samples: 9,
          ..job(endpoint, options)
        };
        let args = job.to_args().unwrap();
        assert_eq!(
          args,
          [
            endpoint.name(),
            language_name,
            source_type_name,
            "2",
            "9",
            "a"
          ]
        );
        assert_eq!(Job::from_args(&args), Ok(job));
      }
    }
  }
}

#[test]
fn invalid_job_arguments_are_rejected() {
  for args in [
    &["ast", "js", "module", "0", "1"][..],
    &["wire", "js", "module", "0", "1", "a"],
    &["ast", "mjs", "module", "0", "1", "a"],
    &["ast", "js", "commonjs", "0", "1", "a"],
    &["ast", "js", "module", "x", "1", "a"],
    &["ast", "js", "module", "0", "0", "a"],
  ] {
    assert!(Job::from_args(&strings(args)).is_err(), "{args:?}");
  }
}

/// `driver.zig` 的终点名、采集函数名与 Rust 一侧一致。
#[test]
fn driver_declares_every_endpoint() {
  for endpoint in Endpoint::ALL {
    let gate = endpoint.gates().1.strip_prefix("native.").unwrap();
    assert!(DRIVER.contains(&format!("noinline fn {gate}(")), "{gate}");
    let name = endpoint.name();
    assert!(
      DRIVER.contains(&format!(".{name} =>")) || DRIVER.contains(&format!(".@\"{name}\" =>")),
      "{name}"
    );
  }
}

#[test]
fn command_line_arguments() {
  let args = parse_args(strings(&["--workload", "a", "--timing", "--workload", "b"]).into_iter());
  let args = args.unwrap();
  assert_eq!(args.dir, Path::new("target/yuku"));
  assert_eq!(args.zig, Path::new("zig"));
  assert_eq!(args.workloads, ["a", "b"]);
  assert!(args.timing);
  assert!(parse_args(strings(&["--dir"]).into_iter()).is_err());
  assert!(parse_args(strings(&["--wire"]).into_iter()).is_err());
}

#[test]
fn default_workloads_exist() {
  let workloads = select_workloads(&REAL_WORKLOADS).unwrap();
  let names: Vec<_> = workloads.iter().map(|w| w.name).collect();
  assert_eq!(names, REAL_WORKLOADS);
  assert!(select_workloads(&["missing"]).is_err());
}

#[test]
fn measurement_output() {
  assert_eq!(parse_measurement("12\t345\n"), Ok((12, 345)));
  for output in ["", "12", "12\t", "a\t1", "1\t2\t3"] {
    assert!(parse_measurement(output).is_err(), "{output:?}");
  }
}

/// 终点的检查范围：重复声明只在带检查的终点报错；模型计入内存。
#[test]
fn endpoints_do_the_stated_work() {
  let options = ParseOptions::default().with_language(Language::JavaScript);
  for (endpoint, checks) in [
    (Endpoint::Ast, false),
    (Endpoint::Check, true),
    (Endpoint::Model, false),
    (Endpoint::CheckModel, true),
  ] {
    let result = measure(&job(endpoint, options), "let x; let x;");
    assert_eq!(result.is_err(), checks, "{endpoint:?}");
  }
  let bytes = |endpoint| measure(&job(endpoint, options), "let x; x;").unwrap().0;
  assert!(bytes(Endpoint::Model) > bytes(Endpoint::Ast));
}

#[test]
fn report_lists_ratios_per_endpoint() {
  let row = |unos, yuku| Row {
    unos: Sample {
      ir: unos,
      bytes: 2048,
    },
    yuku: Sample {
      ir: yuku,
      bytes: 1024,
    },
  };
  let mut report = Report {
    unos: "abc1234".into(),
    rustc: "rustc 1".into(),
    zig: "0.17.0".into(),
    names: vec!["a", "b"],
    rows: (0..4)
      .flat_map(|_| [row(100, 400), row(400, 100)])
      .collect(),
    times: None,
  };
  let text = report.render();
  assert!(text.contains("- unos `abc1234`，rustc 1\n- Yuku `22cd8216`，Zig 0.17.0\n"));
  assert_eq!(
    text
      .matches("| `a` | 100 | 400 | 0.25 | 2 | 1 | 2.00 |\n")
      .count(),
    4
  );
  assert_eq!(
    text.matches("| 几何平均 | | | 1.00 | | | 2.00 |\n").count(),
    4
  );
  assert!(!text.contains("### 耗时"));
  assert!(text.ends_with(report::CAVEATS));

  report.times = Some(vec![
    Pair {
      unos: 1_500_000,
      yuku: 3_000_000,
    };
    8
  ]);
  let text = report.render();
  assert!(text.contains("| 检查 + 模型 | `b` | 1.500 | 3.000 | 0.50 |\n"));
}
