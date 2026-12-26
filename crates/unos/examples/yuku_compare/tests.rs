//! 不依赖 Zig、Valgrind 与 Yuku 检出的部分。

use super::js::{JS_ROUNDS, JsOutput, check_identifiers, js_sample, parse_js_output};
use super::report::JsSample;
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
fn encoding_is_measured_from_the_parsed_tree() {
  let options = ParseOptions::default().with_language(Language::JavaScript);
  let job = job(Endpoint::Encode, options);
  let (encoded, _) = measure_encode(&job, "let x; x;").unwrap();
  let arena = Bump::new();
  let parsed = syntax::parse("let x; x;", &arena, options).unwrap();
  assert_eq!(encoded, parsed.ast().to_wire_bytes().unwrap());
  assert!(measure_encode(&job, "(").is_err());
  assert_eq!(
    encoded_path(Path::new("dir/a.min"), "unos"),
    Path::new("dir/a.min.unos")
  );
}

#[test]
fn js_driver_output() {
  let output = JsOutput {
    nodes: 12,
    checksum: -3,
    nanos: 45,
  };
  assert_eq!(parse_js_output("12\t-3\t45\n"), Ok(output));
  for text in ["", "12\t-3", "12\t-3\tx", "12\t-3\t45\t6"] {
    assert!(parse_js_output(text).is_err(), "{text:?}");
  }
}

#[test]
fn js_readings_are_differences_between_round_counts() {
  let steps = JS_ROUNDS[3] - JS_ROUNDS[2];
  let sample = js_sample([100, 350, 1000, 1000 + 20 * steps], 7);
  let expected = JsSample {
    nodes: 7,
    first: 250,
    steady: 20,
  };
  assert_eq!(sample, Ok(expected));
  assert!(js_sample([100, 100, 1000, 2000], 7).is_err());
  assert!(js_sample([100, 200, 1000, 900], 7).is_err());
}

#[test]
fn different_identifiers_are_rejected() {
  let output = |nodes, checksum| JsOutput {
    nodes,
    checksum,
    nanos: 1,
  };
  let pair = |unos, yuku| Pair { unos, yuku };
  // 节点划分不同，数量可以不等；标识符必须一致。
  assert_eq!(
    check_identifiers("a", pair(output(1, 5), output(2, 5))),
    Ok(())
  );
  assert!(check_identifiers("a", pair(output(1, 5), output(1, 6))).is_err());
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
    node: "v26.0.0".into(),
    names: vec!["a", "b"],
    rows: (0..5)
      .flat_map(|_| [row(100, 400), row(400, 100)])
      .collect(),
    times: None,
    js: vec![
      Pair {
        unos: JsSample {
          nodes: 3,
          first: 100,
          steady: 10,
        },
        yuku: JsSample {
          nodes: 4,
          first: 300,
          steady: 40,
        },
      };
      2
    ],
    js_times: None,
  };
  let text = report.render();
  assert!(
    text.contains("- unos `abc1234`，rustc 1\n- Yuku `22cd8216`，Zig 0.17.0\n- Node.js v26.0.0\n")
  );
  assert_eq!(
    text
      .matches("| `a` | 100 | 400 | 0.25 | 2 | 1 | 2.00 |\n")
      .count(),
    5
  );
  assert_eq!(
    text.matches("| 几何平均 | | | 1.00 | | | 2.00 |\n").count(),
    5
  );
  assert!(text.contains("### 编码\n\n| 场景 | unos Ir | Yuku Ir | 比值 | unos 输出（KiB）"));
  for row in [
    "| `a` | 3 | 4 | 100 | 300 | 0.33 |\n",
    "| `b` | 3 | 4 | 10 | 40 | 0.25 |\n",
    // 编码与首次读取之和。
    "| `a` | 3 | 4 | 200 | 700 | 0.29 |\n",
    "| `b` | 3 | 4 | 500 | 400 | 1.25 |\n",
  ] {
    assert!(text.contains(row), "{row}");
  }
  assert!(!text.contains("### 耗时"));
  assert!(text.ends_with(report::CAVEATS));

  report.times = Some(vec![
    Pair {
      unos: 1_500_000,
      yuku: 3_000_000,
    };
    10
  ]);
  let time = |unos, yuku| Pair { unos, yuku };
  report.js_times = Some(vec![
    JsTime {
      first: time(4_000_000, 2_000_000),
      steady: time(1_000_000, 4_000_000),
    };
    2
  ]);
  let text = report.render();
  assert!(text.contains("| 检查 + 模型 | `b` | 1.500 | 3.000 | 0.50 |\n"));
  assert!(text.contains("| JS 首次读取 | `a` | 4.000 | 2.000 | 2.00 |\n"));
  assert!(text.contains("| JS 稳定后每次 | `b` | 1.000 | 4.000 | 0.25 |\n"));
}
