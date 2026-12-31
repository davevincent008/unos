use super::check::{
  Failure, Setup, check, check_attachment, check_comments, check_encoded_diagnostics, check_spans,
  check_tokens,
};
use super::corpus::Corpus;
use super::minimize::{Budget, minimize};
use super::mutate::{MAX_LEN, Rng, mutate, tokenize};
use super::parse_args;
use bumpalo::Bump;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use unos_parser::ast::{NodeData, NodeId, Span};
use unos_parser::traverse::{ContextMut, VisitorMut, traverse_mut};
use unos_parser::{
  CommentMode, Language, ParseOptions, SourceType, parse, parse_with_options, syntax,
};

const SOURCE: &str = "function f(a, b) { return <A.b>{a[0] + `x${b}`}</A.b>; }\n// 注释 é\n";

fn args(list: &[&str]) -> Result<super::Args, String> {
  parse_args(list.iter().map(|arg| (*arg).to_owned()))
}

#[test]
fn arguments() {
  let defaults = args(&[]).unwrap();
  assert_eq!((defaults.corpora.len(), defaults.seed), (3, 0));
  let given = args(&[
    "--corpus", "a", "--corpus", "b", "--cases", "7", "--seed", "9", "--module",
  ])
  .unwrap();
  assert_eq!(given.corpora, [PathBuf::from("a"), PathBuf::from("b")]);
  assert_eq!((given.cases, given.seed), (7, 9));
  assert_eq!(
    given.setup,
    Setup {
      source_type: SourceType::Module,
      proposals: false
    }
  );
  let commonjs = args(&["--commonjs"]).unwrap();
  assert_eq!(commonjs.setup.source_type, SourceType::CommonJs);
  assert!(args(&["--cases", "x"]).unwrap_err().contains("--cases"));
  assert!(args(&["--cases"]).unwrap_err().contains("--cases"));
  assert!(args(&["--other"]).unwrap_err().contains("--other"));
}

#[test]
fn setup_survives_the_protocol() {
  for bits in 0..Setup::COUNT {
    assert_eq!(Setup::from_bits(bits).bits(), bits);
  }
}

#[test]
fn tokens_concatenate_to_the_source() {
  assert_eq!(
    tokenize("a.b  (é1)\n</"),
    ["a", ".", "b", "  ", "(", "é1", ")", "\n", "<", "/"]
  );
  assert_eq!(tokenize(SOURCE).concat(), SOURCE);
  assert!(tokenize("").is_empty());
}

#[test]
fn mutations_are_reproducible_and_bounded() {
  let mut longest = 0;
  let mut changed = 0;
  for case in 0..200 {
    let run = |source| mutate(&mut Rng::for_case(1, case), source, "x => y");
    let mutated = run(SOURCE);
    assert_eq!(mutated, run(SOURCE), "用例 {case}");
    assert!(mutated.len() <= MAX_LEN, "用例 {case}");
    changed += usize::from(mutated != SOURCE);
    longest = longest.max(mutated.len());
    // 空文件同样可以变异
    run("");
  }
  assert!(changed > 180, "{changed}");
  // 重复类变异能达到很长的输入
  assert!(longest > MAX_LEN / 2, "{longest}");
  assert_ne!(
    mutate(&mut Rng::for_case(1, 0), SOURCE, ""),
    mutate(&mut Rng::for_case(2, 0), SOURCE, "")
  );
}

#[test]
fn corpus_needs_source_files() {
  let sources = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../js");
  let corpus = Corpus::collect(&[sources]).unwrap();
  assert!(corpus.file_count() >= 3);
  let pick = |case| corpus.pick(&mut Rng::for_case(0, case));
  assert_eq!(pick(5), pick(5));
  assert!((0..20).any(|case| !pick(case).is_empty()));

  let rust_only = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/fuzz");
  assert!(Corpus::collect(&[rust_only]).is_err());
  assert!(Corpus::collect(&[PathBuf::from("no-such-directory")]).is_err());
}

#[test]
fn check_counts_accepting_languages() {
  let mut arena = Bump::new();
  let mut run = |source, setup| {
    let mut steps = Vec::new();
    let result = check(source, setup, &mut arena, |step| {
      steps.push(step.to_owned());
    });
    (result, steps)
  };
  // 声明文件的顶层不能有语句，其余四种接受
  let (result, steps) = run("a;", Setup::default());
  assert_eq!(result, Ok(4));
  assert_eq!(steps.first().unwrap(), "JavaScript 解析");
  // 被拒绝的源码也要核对恢复得到的语法树
  assert_eq!(steps.last().unwrap(), "TypeScriptDeclaration 恢复后修改");
  assert!(steps.contains(&"Tsx 输出调试树".to_owned()));
  assert!(!steps.contains(&"Tsx 恢复后输出调试树".to_owned()));
  // 作用域冲突只在 JavaScript 中报告；语法树仍要能建模和输出
  let (result, steps) = run("let x; let x;", Setup::default());
  assert_eq!(result, Ok(2));
  assert!(steps.contains(&"JavaScript 输出 ESTree".to_owned()));
  // 选项：`await` 只在 Script 中可以作名称，装饰器是提案
  let script = Setup::default();
  let module = Setup {
    source_type: SourceType::Module,
    ..script
  };
  assert_ne!(run("await;", script).0, run("await;", module).0);
  // 顶层的 `return` 只在 CommonJS 的两种 JavaScript 中接受
  let commonjs = Setup {
    source_type: SourceType::CommonJs,
    ..script
  };
  assert_eq!(run("return;", script).0, Ok(0));
  assert_eq!(run("return;", commonjs).0, Ok(2));
  let proposals = Setup {
    proposals: true,
    ..script
  };
  assert_eq!(run("@a class A {}", script).0, Ok(2));
  assert_eq!(run("@a class A {}", proposals).0, Ok(4));
}

#[test]
fn spans_must_lie_on_character_boundaries() {
  let source = "'é';";
  let arena = Bump::new();
  let wire = parse(source, &arena).unwrap().to_wire_bytes().unwrap();
  assert_eq!(check_spans(source, &wire), Ok(()));
  // 换成别的源码后，同样的位置越界或落在字符中间
  assert!(check_spans("'", &wire).is_err());
  assert!(check_spans("'''é", &wire).is_err());
  assert!(check_spans(source, &wire[..30]).is_err());
  assert!(check_spans(source, &[]).is_err());
}

#[test]
fn encoded_diagnostics_must_match() {
  let source = "'\\x41'; let a = ; /* é */ let b; let b; let c =";
  let arena = Bump::new();
  let options = ParseOptions::default()
    .with_language(Language::JavaScript)
    .with_comments(CommentMode::Collect);
  let recovered = syntax::parse_recovering(source, &arena, options);
  let diagnostics = &recovered.diagnostics;
  assert_eq!(diagnostics.len(), 3);
  let wire = recovered.to_wire_bytes().unwrap();
  assert_eq!(
    check_encoded_diagnostics(source, diagnostics, &wire),
    Ok(())
  );
  // 少一条、位置不同、源码不同
  assert!(check_encoded_diagnostics(source, &diagnostics[1..], &wire).is_err());
  let swapped = [diagnostics[1], diagnostics[0], diagnostics[2]];
  assert!(check_encoded_diagnostics(source, &swapped, &wire).is_err());
  assert!(check_encoded_diagnostics(&source[1..], diagnostics, &wire).is_err());
}

#[test]
fn comments_must_be_complete() {
  let options = ParseOptions::default().with_language(Language::JavaScript);
  let collect = options.with_comments(CommentMode::Collect);
  // 用 `options` 解析 `source`，再按收集注释的要求核对
  let run = |source: &str, options: ParseOptions| {
    let arena = Bump::new();
    let ast = parse_with_options(source, &arena, options).unwrap();
    check_comments(source, &ast, collect, &format!("{:?}", ast.tree()))
  };
  for source in [
    "",
    "/* é\n */ a; // b\u{2028}<!-- c\n--> d",
    "#! // a\n'//'; `/*${/* b */ c}//`; /[/*]//2;",
  ] {
    assert_eq!(run(source, collect), Ok(()), "{source:?}");
  }
  // 没有收集就是全部漏掉
  for source in ["a; // b", "'//'; /* b */", "#!\n// a", "a <!-- b"] {
    let error = run(source, options).unwrap_err();
    assert!(error.contains("漏掉了"), "{source:?}: {error}");
  }
  // 位置属于另一份源码
  let arena = Bump::new();
  let ast = parse_with_options("a; /* b */", &arena, collect).unwrap();
  let tree = format!("{:?}", ast.tree());
  for source in ["a;", "a; b = 'c';", "a; ééééé"] {
    assert!(
      check_comments(source, &ast, collect, &tree).is_err(),
      "{source:?}"
    );
  }
}

#[test]
fn attached_comments_must_have_one_owner() {
  let options = ParseOptions::default().with_language(Language::Jsx);
  let attach = options.with_comments(CommentMode::Attach);
  let source = "/* a */ f(b, // c\n) /* d\n */; function g() { /* é */ } </* e */><h/></>;";
  let arena = Bump::new();
  let ast = parse_with_options(source, &arena, attach).unwrap();
  assert_eq!(check_attachment(source, &ast), Ok(()));

  // 没有附着就是全都没有节点
  let collect = options.with_comments(CommentMode::Collect);
  let ast = parse_with_options(source, &arena, collect).unwrap();
  let error = check_attachment(source, &ast).unwrap_err();
  assert!(error.contains("节点上有 0 条"), "{error}");

  // 移到另一个节点上，位置就不对了
  let mut ast = parse_with_options("a; /* b */ c;", &arena, attach).unwrap();
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    unreachable!()
  };
  let [first, second] = ast.children(statements)[..] else {
    unreachable!()
  };
  ast.move_comments(second, first);
  let error = check_attachment(ast.source(), &ast).unwrap_err();
  assert!(error.contains("不一致"), "{error}");
}

#[test]
fn tokens_must_cover_the_source() {
  /// 把标识符换成范围是 `0..1` 的副本。
  struct Shrink;
  impl VisitorMut for Shrink {
    fn exit(&mut self, _: NodeId, data: NodeData, ctx: &mut ContextMut<'_, '_, '_>) {
      if matches!(data, NodeData::Identifier { .. }) {
        let copy = ctx.ast_mut().create_node(data, Span { start: 0, end: 1 });
        ctx.replace(copy).unwrap();
      }
    }
  }

  let options = ParseOptions::default()
    .with_language(Language::Jsx)
    .with_comments(CommentMode::Collect);
  let keep = options.with_tokens(true);
  let arena = Bump::new();
  for source in [
    "",
    "#! a\n",
    "\u{FEFF}/* é\n */ a >>= b\u{2028}/* c */ + /d/ // e",
    "<a b = 'c\n'> d {`e${f}g`}</a>",
  ] {
    let ast = parse_with_options(source, &arena, keep).unwrap();
    assert_eq!(check_tokens(source, &ast, true), Ok(()), "{source:?}");
  }

  let mut ast = parse_with_options("ab +\ncd /* e */;", &arena, keep).unwrap();
  // 位置属于另一份源码
  for (source, message) in [
    ("ab +\ncd /* e */;f", "最后一个 token 在 16"),
    ("abc+\ncd /* e */;", "2 处的内容不属于任何 token"),
    ("ab + cd /* e */;", "换行标记不对"),
    ("ab -\ncd /* e */;", "种类与原文不一致"),
    ("ab +", "重叠"),
  ] {
    let error = check_tokens(source, &ast, true).unwrap_err();
    assert!(error.contains(message), "{source:?}: {error}");
  }
  let root = ast.root();
  traverse_mut(&mut ast, root, &mut Shrink);
  let error = check_tokens(ast.source(), &ast, true).unwrap_err();
  assert!(error.contains("边界"), "{error}");

  // 没有保留 token
  let ast = parse_with_options("a", &arena, options).unwrap();
  assert!(check_tokens("a", &ast, true).is_err());

  // 只有恢复得到的语法树可以有不属于任何 token 的内容，但 token 仍不能重叠或漏掉换行标记
  let options = ParseOptions::default().with_tokens(true);
  let source = "a; \u{1}\nb;";
  let ast = syntax::parse_recovering(source, &arena, options)
    .parsed
    .into_ast();
  assert_eq!(check_tokens(source, &ast, false), Ok(()));
  assert!(check_tokens(source, &ast, true).is_err());
  assert!(check_tokens("a; \u{1} b;", &ast, false).is_err());
}

fn budget(attempts: usize) -> Budget {
  Budget {
    attempts,
    deadline: Instant::now() + Duration::from_mins(1),
  }
}

#[test]
fn minimize_keeps_the_failure() {
  let fails = |source: &str| source.contains("a[") && source.contains("é");
  assert_eq!(minimize(SOURCE, budget(10_000), fails), "a[é");
  // 用完次数时，返回的仍是会失败的源码
  let partial = minimize(SOURCE, budget(5), fails);
  assert!(fails(&partial) && partial.len() < SOURCE.len());
  assert_eq!(minimize(SOURCE, budget(0), fails), SOURCE);
}

/// 用 shell 脚本代替子进程，检验父进程对中止、超时与回应的处理。
#[cfg(unix)]
mod checker {
  use super::super::worker::Checker;
  use super::{Duration, Failure, Setup};
  use std::process::Command;

  fn checker(script: &'static str, timeout: Duration) -> Checker<impl Fn() -> Command> {
    let command = move || {
      let mut command = Command::new("sh");
      command.args(["-c", script]);
      command
    };
    Checker::new(command, timeout)
  }

  fn kind(result: Result<usize, Failure>) -> String {
    result.unwrap_err().kind
  }

  #[test]
  fn reads_replies() {
    let mut checker = checker(
      r"echo 'at 解析'; echo 'ok 3'; echo 'at 解析'; printf 'fail panic a.rs:1\t细节\n'; cat >/dev/null",
      Duration::from_secs(10),
    );
    assert_eq!(checker.check("a", Setup::default()).unwrap(), Ok(3));
    assert_eq!(
      checker.check("b", Setup::default()).unwrap(),
      Err(Failure {
        kind: "panic a.rs:1".to_owned(),
        detail: "细节".to_owned()
      })
    );
  }

  #[test]
  fn restarts_after_an_abort() {
    let mut checker = checker("echo 'at 解析'; kill -ABRT $$", Duration::from_secs(10));
    for _ in 0..2 {
      let result = checker.check("a", Setup::default()).unwrap();
      assert_eq!(kind(result), "进程中止：解析");
    }
  }

  #[test]
  fn restarts_after_a_timeout() {
    let mut checker = checker("echo 'at 解析'; exec sleep 60", Duration::from_millis(300));
    for _ in 0..2 {
      let result = checker.check("a", Setup::default()).unwrap();
      assert_eq!(kind(result), "超时：解析");
    }
  }

  #[test]
  fn rejects_unknown_replies() {
    let mut checker = checker("echo hello; cat >/dev/null", Duration::from_secs(10));
    assert!(checker.check("a", Setup::default()).is_err());
  }
}
