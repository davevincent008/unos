//! 一致性：同一份源码在 Rust、Node.js 原生插件与 WebAssembly 中的语法树、注释和诊断相同。
//!
//! 先构建 npm 包的两个二进制文件，改过 Rust 代码后也要重新构建：
//!   `cargo run --release --locked -p unos --example build_npm`
//!
//! 用法：
//!   `cargo run --release --locked -p unos --example npm_consistency -- [选项]`
//!
//! 选项：
//! - `--corpus <目录>`：语料目录，可以重复；递归收集其中的 JavaScript 与 TypeScript 源文件。默认是
//!   `target/` 下 Test262、TypeScript 与真实项目的检出。
//! - `--filter <文本>`：只检查路径含有它的文件。
//! - `--package <目录>`：npm 包所在的目录，默认是本仓库的 `js/`；也可以是安装好的包。
//! - `--timeout <秒>`：单个文件的用时上限，默认 60；超时立即以失败退出。
//!
//! 每份源码核对两件事：
//! - **字节：** `Recovered::to_wire_bytes` 与两个绑定的返回值逐字节相同。5 种语言各比一次：文件自己的语言用
//!   符合其内容的源类型、全部提案，并保留 token；其余语言的源类型、各项提案与是否保留 token 由路径决定。用别的
//!   语言解析会产生大量有错误的输入。
//! - **结果：** 只用文件自己的语言。`js/parse.mjs` 的 `parse` 返回的 `program`、`comments`、`diagnostics`、`tokens`
//!   与 `estree::to_json`、`estree::comments_to_json`、`Recovered::diagnostics`、`Ast::tokens` 相同。诊断比较起点与
//!   文案；终点没有公开的 Rust 接口，由前一条保证。token 比较位置、原文与两种标记，种类也由前一条保证。
//!
//! TypeScript 用例按 `@filename` 拆开，各个源文件分别核对。有任何不一致时以非零状态退出。

use bumpalo::Bump;
use std::collections::BTreeMap;
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};
use unos_parser::ast::{Ast, TokenFlags};
use unos_parser::position::LineIndex;
use unos_parser::{
  CommentMode, Language, ParseError, ParseOptions, Proposals, SourceType, estree, syntax,
};

#[path = "ts_cases/case.rs"]
#[expect(dead_code, reason = "只用到用例的解码与拆分、按扩展名分类与模块检测")]
mod case;
#[path = "conformance/mod.rs"]
#[expect(dead_code, reason = "接受与拒绝的判定只用于 test262 与 ts_cases")]
mod conformance;
#[path = "conformance/files.rs"]
mod files;
#[path = "npm_consistency/node.rs"]
mod node;
#[path = "conformance/node.rs"]
mod process;

#[cfg(test)]
#[path = "npm_consistency/tests.rs"]
mod tests;

use case::Line;
use conformance::{catch_panic, run_all, sorted_desc};
use node::Expected;

/// 默认的语料目录，以及获取该检出的示例。
const DEFAULT_CORPORA: [(&str, &str); 3] = [
  ("target/test262/test", "test262"),
  ("target/typescript/tsc/testdata/tests/cases", "ts_cases"),
  ("target/projects", "real_projects"),
];
const LANGUAGES: [Language; 5] = [
  Language::JavaScript,
  Language::Jsx,
  Language::TypeScript,
  Language::Tsx,
  Language::TypeScriptDeclaration,
];
const SOURCE_TYPES: [SourceType; 3] =
  [SourceType::Script, SourceType::Module, SourceType::CommonJs];
/// 各项提案，次序同 `node.rs` 脚本中的 `PROPOSALS`。
const PROPOSALS: [Proposals; 4] = [
  Proposals::DECORATORS,
  Proposals::EXPLICIT_RESOURCE_MANAGEMENT,
  Proposals::IMPORT_DEFER,
  Proposals::SOURCE_PHASE_IMPORTS,
];
/// 最多逐个列出的不一致之处。
const LISTED: usize = 20;

#[derive(Debug)]
struct Args {
  corpora: Vec<String>,
  filter: String,
  package: PathBuf,
  timeout: Duration,
}

fn parse_args(mut iter: impl Iterator<Item = String>) -> Result<Args, String> {
  let mut args = Args {
    corpora: Vec::new(),
    filter: String::new(),
    package: Path::new(env!("CARGO_MANIFEST_DIR")).join("../../js"),
    timeout: Duration::from_mins(1),
  };
  while let Some(arg) = iter.next() {
    let mut value = |name: &str| iter.next().ok_or(format!("{name} 缺少参数值"));
    match arg.as_str() {
      "--corpus" => args.corpora.push(value("--corpus")?),
      "--filter" => args.filter = value("--filter")?,
      "--package" => args.package = PathBuf::from(value("--package")?),
      "--timeout" => {
        let secs = value("--timeout")?.parse();
        args.timeout = Duration::from_secs(secs.map_err(|_| "--timeout 需要秒数".to_owned())?);
      }
      other => return Err(format!("未知参数 {other}")),
    }
  }
  if args.corpora.is_empty() {
    args.corpora = DEFAULT_CORPORA.map(|(dir, _)| dir.to_owned()).to_vec();
  }
  Ok(args)
}

/// 一次解析的选项。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Setup {
  language: Language,
  source_type: SourceType,
  /// 开启的提案：第 `i` 位对应 [`PROPOSALS`] 的第 `i` 项。只影响 JavaScript。
  proposals: u32,
  tokens: bool,
}

impl Setup {
  /// 符合源文件名称与内容的选项；不是 JavaScript 或 TypeScript 源文件时返回 `None`。
  fn natural(name: &str, text: &str) -> Option<Self> {
    let ends_with = |suffixes: &[&str]| {
      let name = name.to_ascii_lowercase();
      suffixes.iter().any(|suffix| name.ends_with(suffix))
    };
    let language = match Line::of(name)? {
      Line::Declaration => Language::TypeScriptDeclaration,
      Line::TypeScript => Language::TypeScript,
      Line::Jsx if ends_with(&[".jsx"]) => Language::Jsx,
      Line::Jsx => Language::Tsx,
      Line::JavaScript => Language::JavaScript,
    };
    let source_type = if ends_with(&[".cjs", ".cts"]) {
      SourceType::CommonJs
    } else if case::looks_like_module(&case::mask(text)) {
      SourceType::Module
    } else {
      SourceType::Script
    };
    Some(Self {
      language,
      source_type,
      proposals: 0b1111,
      tokens: true,
    })
  }

  /// 5 种语言各一项，第一项是 `natural`；其余的源类型、各项提案与是否保留 token 由 `seed` 决定。
  fn all(natural: Self, seed: u32) -> impl Iterator<Item = Self> {
    let others = LANGUAGES
      .into_iter()
      .filter(move |&language| language != natural.language)
      .zip(0..)
      .map(move |(language, index)| {
        let bits = seed.wrapping_add(index);
        Self {
          language,
          source_type: SOURCE_TYPES[(bits % 3) as usize],
          proposals: bits / 3 % 16,
          tokens: bits / 48 % 2 == 1,
        }
      });
    std::iter::once(natural).chain(others)
  }

  fn options(self) -> ParseOptions {
    let enabled = PROPOSALS
      .into_iter()
      .enumerate()
      .filter(|(index, _)| self.proposals >> index & 1 == 1);
    ParseOptions::default()
      .with_language(self.language)
      .with_source_type(self.source_type)
      .with_proposals(enabled.fold(Proposals::NONE, |all, (_, one)| all.union(one)))
      .with_comments(CommentMode::Collect)
      .with_tokens(self.tokens)
  }
}

/// 由路径得到的固定的数，与文件在语料中的次序无关，使用 `--filter` 时不变。
fn seed(path: &str) -> u32 {
  path.bytes().fold(0, |seed, byte| {
    seed.wrapping_mul(31).wrapping_add(u32::from(byte))
  })
}

/// 一处不一致。
#[derive(Clone, Debug, PartialEq, Eq)]
struct Failure {
  /// 用于汇总的种类。
  kind: String,
  detail: String,
}

/// 一个文件的结果。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Record {
  /// 核对过的“源码与选项”数。
  inputs: usize,
  /// 其中有诊断的。
  with_errors: usize,
  failures: Vec<Failure>,
}

fn main() -> ExitCode {
  let args = match parse_args(env::args().skip(1)) {
    Ok(args) => args,
    Err(message) => {
      eprintln!("{message}");
      return ExitCode::from(2);
    }
  };
  for file in ["native/unos.node", "unos.wasm"] {
    let path = args.package.join(file);
    if !path.exists() {
      eprintln!(
        "找不到 {}。先运行 cargo run --release --locked -p unos --example build_npm",
        path.display()
      );
      return ExitCode::from(2);
    }
  }
  let mut sources = Vec::new();
  for corpus in &args.corpora {
    let before = sources.len();
    if let Err(error) = files::collect(Path::new(corpus), corpus, &mut sources) {
      eprintln!("无法读取 {corpus}：{error}");
      if let Some((_, example)) = DEFAULT_CORPORA.iter().find(|(dir, _)| dir == corpus) {
        eprintln!("获取方法见 {example} 示例");
      }
      return ExitCode::from(2);
    }
    if sources.len() == before {
      eprintln!("{corpus} 中没有源文件");
      return ExitCode::from(2);
    }
  }
  sources.retain(|path| path.contains(&args.filter));
  sources.sort();
  if sources.is_empty() {
    eprintln!("没有匹配的文件");
    return ExitCode::from(2);
  }

  let started = Instant::now();
  let run = |path: &str, arena: &mut Bump| check_file(&args, path, arena);
  let Some(records) = run_all(&sources, args.timeout, run) else {
    return ExitCode::FAILURE;
  };
  let report = Report::build(&args.corpora, &sources, &records);
  print!("{}", report.render());
  eprintln!("用时 {:.1} 秒", started.elapsed().as_secs_f64());
  if report.failures.is_empty() {
    ExitCode::SUCCESS
  } else {
    eprintln!("如果改过 Rust 代码，先重新运行 build_npm");
    ExitCode::FAILURE
  }
}

/// `path` 所在的语料目录的序号。
fn corpus_of(corpora: &[String], path: &str) -> usize {
  corpora
    .iter()
    .position(|corpus| Path::new(path).starts_with(corpus))
    .expect("路径由 collect 以语料目录开头")
}

fn check_file(args: &Args, path: &str, arena: &mut Bump) -> Record {
  let mut record = Record::default();
  let text = match fs::read(path) {
    Ok(bytes) => case::decode(&bytes),
    Err(error) => {
      record.failures.push(Failure {
        kind: "无法读取文件".to_owned(),
        detail: error.to_string(),
      });
      return record;
    }
  };
  let corpus = &args.corpora[corpus_of(&args.corpora, path)];
  let seed = seed(&path[corpus.len()..]);
  for (name, text) in split(path, text) {
    let Some(natural) = Setup::natural(&name, &text) else {
      continue;
    };
    for setup in Setup::all(natural, seed) {
      arena.reset();
      record.inputs += 1;
      let checked = catch_panic(|| check(&args.package, &text, setup, setup == natural, arena));
      let failure = match checked {
        Ok(Ok(has_errors)) => {
          record.with_errors += usize::from(has_errors);
          continue;
        }
        Ok(Err(failure)) => failure,
        Err(message) => Failure {
          kind: "Rust panic".to_owned(),
          detail: message,
        },
      };
      // 拆开的用例还要写明是其中哪个源文件
      let unit = if name == path { "" } else { &name };
      record.failures.push(Failure {
        detail: format!("{unit} {setup:?} {}", failure.detail),
        ..failure
      });
    }
  }
  record
}

/// TypeScript 用例按 `@filename` 拆成各个源文件；其余文件原样返回。
fn split(path: &str, text: String) -> Vec<(String, String)> {
  if !text.to_ascii_lowercase().contains("@filename") {
    return vec![(path.to_owned(), text)];
  }
  let units = case::split(&text, path).units.into_iter();
  units.map(|unit| (unit.name, unit.text)).collect()
}

/// 核对一份源码，返回是否有诊断。`with_result` 表示除了字节，还要核对 `parse` 的结果。
fn check(
  package: &Path,
  source: &str,
  setup: Setup,
  with_result: bool,
  arena: &Bump,
) -> Result<bool, Failure> {
  let failed = |kind: &str| {
    let kind = kind.to_owned();
    move |detail: String| Failure { kind, detail }
  };
  let recovered = syntax::parse_recovering(source, arena, setup.options());
  let wire = recovered.to_wire_bytes();
  let wire = wire.map_err(|error| failed("Rust 无法编码")(error.to_string()))?;
  let result = if with_result {
    let program = estree::to_json(&recovered.parsed);
    Some(Expected {
      program: program.map_err(|error| failed("Rust 无法输出 ESTree")(error.to_string()))?,
      comments: estree::comments_to_json(recovered.parsed.ast()),
      tokens: describe_tokens(recovered.parsed.ast()),
      diagnostics: describe_diagnostics(source, &recovered.diagnostics),
    })
  } else {
    None
  };
  node::compare(package, source, setup, &wire, result.as_ref())?;
  Ok(!recovered.diagnostics.is_empty())
}

/// 每条诊断一行：UTF-16 起点与不带位置的文案。`node.rs` 的脚本把 `diagnostics` 写成同样的形式。
fn describe_diagnostics(source: &str, diagnostics: &[ParseError]) -> String {
  let mut out = String::new();
  if diagnostics.is_empty() {
    return out;
  }
  let index = LineIndex::new(source);
  for error in diagnostics {
    let start = index.location(error.offset).utf16_offset;
    let text = error.display_with(source).to_string();
    let prefix = format!("at byte {}: ", error.offset);
    let message = text.strip_prefix(&prefix).unwrap_or(&text);
    let _ = writeln!(out, "{start} {message}");
  }
  out
}

/// 每个 token 一行：UTF-16 起点与终点、是否在换行之后、是否含转义，以及原文，不含末尾的 `Eof`。`node.rs` 的脚本把
/// `tokens` 写成同样的形式。种类由字节相同保证。
fn describe_tokens(ast: &Ast<'_, '_>) -> String {
  let mut out = String::new();
  let index = LineIndex::new(ast.source());
  let tokens = ast.tokens().split_last().map_or(&[][..], |(_, rest)| rest);
  for token in tokens {
    let [start, end] = [token.span.start, token.span.end].map(|at| index.location(at).utf16_offset);
    let [line, escape] = [TokenFlags::LINE_BREAK_BEFORE, TokenFlags::CONTAINS_ESCAPE]
      .map(|flag| u8::from(token.flags.contains(flag)));
    let text = ast.source_text(token.span);
    let _ = writeln!(out, "{start} {end} {line} {escape} {text}");
  }
  out
}

struct Report<'a> {
  /// 各个语料的名称、文件数与合计，与 `--corpus` 的次序相同。
  rows: Vec<(&'a str, usize, Record)>,
  reasons: BTreeMap<&'a str, usize>,
  failures: Vec<(&'a str, &'a Failure)>,
}

impl<'a> Report<'a> {
  fn build(corpora: &'a [String], sources: &'a [String], records: &'a [Record]) -> Self {
    let row = |corpus: &'a String| (corpus.as_str(), 0, Record::default());
    let mut report = Self {
      rows: corpora.iter().map(row).collect(),
      reasons: BTreeMap::new(),
      failures: Vec::new(),
    };
    for (path, record) in sources.iter().zip(records) {
      let (_, files, total) = &mut report.rows[corpus_of(corpora, path)];
      *files += 1;
      total.inputs += record.inputs;
      total.with_errors += record.with_errors;
      total.failures.extend(record.failures.iter().cloned());
      for failure in &record.failures {
        *report.reasons.entry(&failure.kind).or_default() += 1;
        report.failures.push((path, failure));
      }
    }
    report
  }

  fn render(&self) -> String {
    let mut out = String::from(
      "# Rust、原生插件与 WebAssembly 的一致性\n\n\
       | 语料 | 文件 | 输入 | 其中有错误 | 不一致 |\n|---|---:|---:|---:|---:|\n",
    );
    for (corpus, files, total) in &self.rows {
      let _ = writeln!(
        out,
        "| {corpus} | {files} | {} | {} | {} |",
        total.inputs,
        total.with_errors,
        total.failures.len()
      );
    }
    if !self.failures.is_empty() {
      let _ = writeln!(out, "\n| 不一致之处 | 次数 |\n|---|---:|");
      for (reason, count) in sorted_desc(&self.reasons) {
        let _ = writeln!(out, "| {reason} | {count} |");
      }
      let _ = writeln!(out);
      for (path, failure) in self.failures.iter().take(LISTED) {
        let _ = writeln!(out, "- `{path}` {}：{}", failure.kind, failure.detail);
      }
    }
    out
  }
}
