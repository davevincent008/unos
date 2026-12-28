//! 用本机的 tsc 逐段核对 TypeScript 的接受与拒绝，只列出与 unos 不一致和无法判定的输入。
//!
//! ```text
//! cargo run --release --locked -p unos --example tsc_compare -- --tsc <tsc 路径> <用例文件>
//! ```
//!
//! 用例文件每行一段源码，`\n` 表示换行。诊断是否属于语法类由 [`Codes`] 按它在 tsc 源码中的产生位置
//! 判断，与 `ts_cases` 相同；不要按诊断码的区间过滤：TS2668、TS7061、TS8038 是语法类，TS1141 是
//! 普通诊断。tsc 须自行准备，版本应与 `--dir` 的检出接近。

use bumpalo::Bump;
use codes::{Class, Codes};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::{env, fs};
use unos_parser::{Language, ParseOptions, parse_with_options};

#[path = "ts_cases/codes.rs"]
#[expect(dead_code, reason = "与 ts_cases、ts_rule_coverage 共用")]
mod codes;

/// 用例序号到 tsc 对它的诊断码。
type Diagnostics = BTreeMap<usize, BTreeSet<u32>>;

struct Args {
  tsc: PathBuf,
  dir: PathBuf,
  language: Language,
  /// 写入 tsc 的扩展名。
  extension: &'static str,
  cases: PathBuf,
}

fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Args, String> {
  let mut tsc = None;
  let mut cases = None;
  let mut dir = PathBuf::from("target/typescript");
  let mut mode = (Language::TypeScript, "ts");
  let mut iter = args.into_iter();
  while let Some(arg) = iter.next() {
    let mut value = |name: &str| iter.next().ok_or(format!("{name} 缺少参数值"));
    match arg.as_str() {
      "--tsc" => tsc = Some(PathBuf::from(value("--tsc")?)),
      "--dir" => dir = PathBuf::from(value("--dir")?),
      "--lang" => {
        mode = match value("--lang")?.as_str() {
          "ts" => (Language::TypeScript, "ts"),
          "tsx" => (Language::Tsx, "tsx"),
          "dts" => (Language::TypeScriptDeclaration, "d.ts"),
          other => return Err(format!("未知语言 {other}")),
        };
      }
      other if other.starts_with("--") => return Err(format!("未知参数 {other}")),
      other => cases = Some(PathBuf::from(other)),
    }
  }
  Ok(Args {
    tsc: tsc.ok_or("缺少 --tsc")?,
    dir,
    language: mode.0,
    extension: mode.1,
    cases: cases.ok_or("缺少用例文件")?,
  })
}

/// tsc 对一段输入的结论。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
  Accept,
  Reject,
  /// 只有产生位置不明、取决于编译选项或 unos 有意不检查的诊断。
  Unsure(Class),
}

fn verdict(found: Option<&BTreeSet<u32>>, codes: &Codes) -> Verdict {
  let has =
    |class| found.is_some_and(|found| found.iter().any(|&code| codes.class(code) == Some(class)));
  if has(Class::Syntax) {
    return Verdict::Reject;
  }
  [Class::Mixed, Class::Options, Class::Unchecked]
    .into_iter()
    .find(|&class| has(class))
    .map_or(Verdict::Accept, Verdict::Unsure)
}

/// `cases/c12.ts(1,5): error TS1005: …` 中的用例序号与诊断码。
fn parse_diagnostic(line: &str) -> Option<(usize, u32)> {
  let (path, rest) = line.split_once(": error TS")?;
  let (path, _) = path.rsplit_once('(')?;
  let name = path.rsplit(['/', '\\']).next()?;
  let index = name.strip_prefix('c')?.split('.').next()?;
  Some((index.parse().ok()?, rest.split_once(':')?.0.parse().ok()?))
}

/// 在一次编译中检查 `selected` 的全部用例。
fn run_tsc(
  args: &Args,
  work: &Path,
  selected: impl Iterator<Item = usize>,
) -> Result<Diagnostics, String> {
  let files: Vec<String> = selected
    .map(|index| format!("\"cases/c{index}.{}\"", args.extension))
    .collect();
  if files.is_empty() {
    return Ok(Diagnostics::new());
  }
  let config = format!(
    r#"{{"compilerOptions":{{"noEmit":true,"target":"esnext","module":"esnext","jsx":"preserve","types":[]}},"files":[{}]}}"#,
    files.join(",")
  );
  let project = work.join("tsconfig.json");
  fs::write(&project, config).map_err(|error| error.to_string())?;
  let output = Command::new(&args.tsc)
    .arg("-p")
    .arg(&project)
    .args(["--pretty", "false"])
    .output()
    .map_err(|error| format!("无法运行 {}：{error}", args.tsc.display()))?;
  let text = String::from_utf8_lossy(&output.stdout);
  let mut found = Diagnostics::new();
  for (index, code) in text.lines().filter_map(parse_diagnostic) {
    found.entry(index).or_default().insert(code);
  }
  // 没有任何用例的诊断却失败，说明 tsc 没有正常检查，不能当作全部接受。
  if found.is_empty() && !output.status.success() {
    return Err(format!(
      "tsc 运行失败：{text}{}",
      String::from_utf8_lossy(&output.stderr)
    ));
  }
  Ok(found)
}

/// 全部用例的诊断。任何文件有解析错误时 tsc 都不报 binder、checker 的诊断，所以每轮去掉已确定拒绝的
/// 用例后重跑。没有新的拒绝时再去掉 [`Class::Mixed`] 的用例：parser 也会报告这类诊断（例如 TS2457），
/// 留下它们会一直挡住后面的阶段；它们也可能只是与其他用例重名，所以最后逐个单独再查。
fn diagnose(
  count: usize,
  codes: &Codes,
  mut run: impl FnMut(&BTreeSet<usize>) -> Result<Diagnostics, String>,
) -> Result<Diagnostics, String> {
  let mut remaining: BTreeSet<usize> = (0..count).collect();
  let mut result = Diagnostics::new();
  let mut mixed = Vec::new();
  loop {
    let found = run(&remaining)?;
    let with = |expected| -> Vec<usize> {
      let matches = |index: &usize| verdict(found.get(index), codes) == expected;
      remaining.iter().copied().filter(matches).collect()
    };
    let mut removed = with(Verdict::Reject);
    if removed.is_empty() {
      removed = with(Verdict::Unsure(Class::Mixed));
      mixed.extend_from_slice(&removed);
    }
    result.extend(found);
    if removed.is_empty() {
      break;
    }
    for index in removed {
      remaining.remove(&index);
    }
  }
  for index in mixed {
    let alone = run(&BTreeSet::from([index]))?.remove(&index);
    result.insert(index, alone.unwrap_or_default());
  }
  Ok(result)
}

/// 首行输出，用于报告版本；失败时为“未知”。
fn first_line(command: &mut Command) -> String {
  command
    .output()
    .ok()
    .and_then(|output| {
      Some(
        String::from_utf8(output.stdout)
          .ok()?
          .lines()
          .next()?
          .to_owned(),
      )
    })
    .unwrap_or_else(|| "未知".to_owned())
}

fn run() -> Result<(), String> {
  let args = parse_args(env::args().skip(1))?;
  let read = |path: &Path| {
    fs::read_to_string(path).map_err(|error| format!("无法读取 {}：{error}", path.display()))
  };
  let sources: Vec<String> = read(&args.cases)?
    .lines()
    .map(|line| line.replace("\\n", "\n"))
    .collect();
  let internal = args.dir.join("tsc/internal");
  let codes =
    Codes::scan(&internal).map_err(|error| format!("无法扫描 {}：{error}", internal.display()))?;
  println!(
    "tsc：{}；分类依据的检出：{}（两者版本不同时，结论可能有出入）",
    first_line(Command::new(&args.tsc).arg("--version")),
    first_line(
      Command::new("git")
        .arg("-C")
        .arg(&args.dir)
        .args(["rev-parse", "HEAD"])
    ),
  );

  // 每次运行用各自的目录，同时运行时互不干扰。
  let work = PathBuf::from(format!("target/tsc_compare/{}", std::process::id()));
  let cases = work.join("cases");
  fs::create_dir_all(&cases).map_err(|error| error.to_string())?;
  for (index, source) in sources.iter().enumerate() {
    let path = cases.join(format!("c{index}.{}", args.extension));
    fs::write(path, source).map_err(|error| error.to_string())?;
  }
  let found = diagnose(sources.len(), &codes, |selected| {
    run_tsc(&args, &work, selected.iter().copied())
  });
  fs::remove_dir_all(&work).map_err(|error| error.to_string())?;
  let found = found?;

  let options = ParseOptions::default().with_language(args.language);
  let mut arena = Bump::new();
  let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
  for (index, source) in sources.iter().enumerate() {
    arena.reset();
    let error = parse_with_options(source, &arena, options).err();
    let syntax_error = error.as_ref().map(|error| error.kind.is_syntax_error());
    let label = match (verdict(found.get(&index), &codes), syntax_error) {
      (_, Some(false)) => "unos 未支持或超出上限",
      (Verdict::Accept, None) | (Verdict::Reject, Some(true)) => {
        *counts.entry("一致").or_default() += 1;
        continue;
      }
      (Verdict::Accept, Some(true)) => "误拒",
      (Verdict::Reject, None) => "误收",
      (Verdict::Unsure(Class::Options), _) => "取决于编译选项",
      (Verdict::Unsure(Class::Unchecked), _) => "有意不检查",
      (Verdict::Unsure(_), _) => "不确定",
    };
    *counts.entry(label).or_default() += 1;
    println!("{label}\t{}", source.replace('\n', "\\n"));
    if let Some(error) = error {
      println!("  unos：{:?} @{}", error.kind, error.offset);
    }
    for &code in found.get(&index).into_iter().flatten() {
      if let Some(class) = codes.class(code) {
        let sites: Vec<&str> = codes.sites(code).collect();
        println!("  tsc：TS{code} {class:?}（{}）", sites.join("、"));
      }
    }
  }
  println!("共 {} 段：{counts:?}", sources.len());
  Ok(())
}

fn main() -> ExitCode {
  match run() {
    Ok(()) => ExitCode::SUCCESS,
    Err(error) => {
      eprintln!("{error}");
      ExitCode::FAILURE
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  /// 与 tsc 源码的产生位置相同的最小片段。
  fn codes() -> Codes {
    let source = |path: &str, text: &str| (path.to_owned(), text.to_owned());
    Codes::from_sources(&[
      source(
        "diagnostics/diagnostics_generated.go",
        "var Expected = &Message{code: 1005, x}\nvar Literal = &Message{code: 1141, x}\nvar Duplicate = &Message{code: 2300, x}\nvar Export = &Message{code: 2668, x}\nvar Mapped = &Message{code: 7061, x}\nvar Decorators = &Message{code: 8038, x}\n",
      ),
      source(
        "parser/parser.go",
        "func (p *Parser) a() {\n\tp.e(diagnostics.Expected)\n}\n",
      ),
      source(
        "binder/binder.go",
        "func (b *Binder) bindModuleDeclaration() {\n\tb.e(diagnostics.Export)\n}\n",
      ),
      source(
        "checker/grammarchecks.go",
        "func (c *Checker) checkGrammarModifiers() {\n\tc.e(diagnostics.Decorators, diagnostics.Mapped, diagnostics.Duplicate)\n}\n",
      ),
      source(
        "checker/checker.go",
        "func (c *Checker) checkImportType() {\n\tc.error(node, diagnostics.Literal)\n\tc.error(node, diagnostics.Duplicate)\n}\n",
      ),
    ])
  }

  #[test]
  fn verdicts_follow_the_reporting_site() {
    let codes = codes();
    let of = |code| verdict(Some(&BTreeSet::from([code])), &codes);
    for code in [1005, 2668, 7061, 8038] {
      assert_eq!(of(code), Verdict::Reject, "TS{code}");
    }
    assert_eq!(of(1141), Verdict::Accept);
    assert_eq!(of(2300), Verdict::Unsure(Class::Mixed));
    assert_eq!(verdict(None, &codes), Verdict::Accept);
  }

  #[test]
  fn diagnostics_name_the_case_and_code() {
    for line in [
      "target/tsc_compare/1/cases/c12.ts(1,5): error TS1005: ';' expected.",
      "cases\\c12.d.ts(3,1): error TS1005: x: error",
    ] {
      assert_eq!(parse_diagnostic(line), Some((12, 1005)), "{line}");
    }
    assert_eq!(parse_diagnostic("error TS5023: Unknown option."), None);
    assert_eq!(parse_diagnostic("  detail line"), None);
  }

  #[test]
  fn later_rounds_drop_reported_cases_and_recheck_collisions() {
    // 用例 0 有解析错误；1 与 2 只在一起时重名；3 的 binder 诊断要等它们都移走才出现。
    let mut rounds = Vec::new();
    let found = diagnose(4, &codes(), |selected| {
      rounds.push(selected.iter().copied().collect::<Vec<_>>());
      Ok(if selected.contains(&0) {
        Diagnostics::from([(0, BTreeSet::from([1005]))])
      } else if selected.contains(&1) && selected.contains(&2) {
        Diagnostics::from([(1, BTreeSet::from([2300])), (2, BTreeSet::from([2300]))])
      } else if selected.contains(&3) {
        Diagnostics::from([(3, BTreeSet::from([2668]))])
      } else {
        Diagnostics::new()
      })
    })
    .unwrap();
    assert_eq!(
      rounds,
      [
        vec![0, 1, 2, 3],
        vec![1, 2, 3],
        vec![3],
        vec![],
        vec![1],
        vec![2]
      ]
    );
    assert_eq!(found[&0], BTreeSet::from([1005]));
    assert_eq!(found[&3], BTreeSet::from([2668]));
    assert!(found[&1].is_empty() && found[&2].is_empty());
  }
}
