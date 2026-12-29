//! 对一份源码运行全部语言模式，核对各个入口的结果。只在子进程中运行。

use bumpalo::Bump;
use std::cell::RefCell;
use std::fmt::{self, Write as _};
use std::panic::{self, AssertUnwindSafe};
use unos_parser::semantic::{self, AnalyzeOptions};
use unos_parser::{
  Language, ParseError, ParseOptions, Proposals, SourceType, estree, parse_with_options, syntax,
};

const LANGUAGES: [Language; 5] = [
  Language::JavaScript,
  Language::Jsx,
  Language::TypeScript,
  Language::Tsx,
  Language::TypeScriptDeclaration,
];

/// 语言之外的解析选项，由种子决定。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Setup {
  pub module: bool,
  /// 开启全部提案；只影响 JavaScript。
  pub proposals: bool,
}

impl Setup {
  pub fn from_bits(bits: u8) -> Self {
    Self {
      module: bits & 1 != 0,
      proposals: bits & 2 != 0,
    }
  }

  pub fn bits(self) -> u8 {
    u8::from(self.module) | u8::from(self.proposals) << 1
  }

  fn options(self, language: Language) -> ParseOptions {
    ParseOptions::default()
      .with_language(language)
      .with_source_type(if self.module {
        SourceType::Module
      } else {
        SourceType::Script
      })
      .with_proposals(if self.proposals {
        Proposals::ALL
      } else {
        Proposals::NONE
      })
  }
}

/// 一次失败。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
  /// 失败种类。去重与缩减都以它判断是不是同一个问题。
  pub kind: String,
  /// 只供阅读的细节。
  pub detail: String,
}

impl Failure {
  fn new(kind: impl Into<String>, detail: impl Into<String>) -> Self {
    Self {
      kind: kind.into(),
      detail: detail.into(),
    }
  }
}

thread_local! {
  /// 最近一次 panic 的位置，由 [`record_panics`] 的 hook 写入。
  static PANIC_LOCATION: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// 让 panic 只留下位置，不打印。
pub fn record_panics() {
  panic::set_hook(Box::new(|info| {
    let location = info
      .location()
      .map(|at| format!("{}:{}", at.file(), at.line()));
    PANIC_LOCATION.set(location);
  }));
}

/// 检查 `source`，返回接受它的语言数。
///
/// 每一步之前以步骤名调用 `enter`：栈溢出会中止进程，只能靠它知道停在哪一步。
///
/// # Errors
///
/// 首个不符合预期的结果。
pub fn check(
  source: &str,
  setup: Setup,
  arena: &mut Bump,
  mut enter: impl FnMut(&str),
) -> Result<usize, Failure> {
  let mut accepted = 0;
  for language in LANGUAGES {
    let mut step = |name: &str| enter(&format!("{language:?} {name}"));
    let run =
      AssertUnwindSafe(|| check_language(source, setup.options(language), arena, &mut step));
    match panic::catch_unwind(run) {
      Ok(result) => accepted += usize::from(result?),
      Err(payload) => {
        let message = payload
          .downcast_ref::<&str>()
          .map(|text| (*text).to_owned())
          .or_else(|| payload.downcast_ref::<String>().cloned())
          .unwrap_or_default();
        let location = PANIC_LOCATION.take().unwrap_or_default();
        return Err(Failure::new(
          format!("panic {location}"),
          format!("{language:?}：{message}"),
        ));
      }
    }
  }
  Ok(accepted)
}

/// 在一种语言中检查，返回是否接受。
fn check_language(
  source: &str,
  options: ParseOptions,
  arena: &mut Bump,
  enter: &mut impl FnMut(&str),
) -> Result<bool, Failure> {
  let language = options.language;
  arena.reset();
  enter("解析");
  let checked = parse_with_options(source, arena, options).map(|_| ());
  if let Err(error) = &checked {
    check_error(source, error, language)?;
  }

  arena.reset();
  enter("只解析语法");
  let parsed = match syntax::parse(source, arena, options) {
    Ok(parsed) => parsed,
    Err(error) => {
      check_error(source, &error, language)?;
      return same_verdict(&checked, &Err(error), language);
    }
  };
  enter("检查作用域");
  let staged = semantic::check(&parsed);
  if let Err(error) = &staged {
    check_error(source, error, language)?;
  }
  let accepted = same_verdict(&checked, &staged, language)?;

  // 有作用域冲突的语法树照样要能建模和输出
  enter("建立语义模型");
  if let Err(error) = semantic::analyze(&parsed, AnalyzeOptions::default()) {
    return Err(Failure::new(
      "不检查时建模失败",
      format!("{language:?}：{}", error.display_with(source)),
    ));
  }
  enter("检查并建模");
  let analyzed = semantic::analyze(&parsed, AnalyzeOptions::default().with_check(true));
  if analyzed.as_ref().err() != staged.as_ref().err() {
    return Err(Failure::new(
      "检查并建模与只检查的诊断不同",
      format!("{language:?}：{:?}，{staged:?}", analyzed.err()),
    ));
  }
  enter("编码 wire");
  let wire = parsed
    .ast()
    .to_wire_bytes()
    .map_err(|error| Failure::new("编码 wire 失败", format!("{language:?}：{error}")))?;
  check_spans(source, &wire)
    .map_err(|detail| Failure::new("Span 错误", format!("{language:?}：{detail}")))?;
  drop(wire);
  enter("输出 ESTree");
  estree::to_json(&parsed)
    .map_err(|error| Failure::new("输出 ESTree 失败", format!("{language:?}：{error}")))?;
  enter("输出调试树");
  write!(Discard, "{:?}", parsed.ast().tree())
    .map_err(|_| Failure::new("输出调试树失败", format!("{language:?}")))?;
  Ok(accepted)
}

/// 一遍检查与分步检查的结论必须相同，首错可以不同。返回是否接受。
fn same_verdict(
  checked: &Result<(), ParseError>,
  staged: &Result<(), ParseError>,
  language: Language,
) -> Result<bool, Failure> {
  if checked.is_ok() == staged.is_ok() {
    return Ok(checked.is_ok());
  }
  Err(Failure::new(
    "一遍检查与分步检查的结论不同",
    format!("{language:?}：一遍 {checked:?}，分步 {staged:?}"),
  ))
}

/// 诊断必须落在源码的字符边界上，并且能输出文案与行列号。
fn check_error(source: &str, error: &ParseError, language: Language) -> Result<(), Failure> {
  if !source.is_char_boundary(error.offset as usize) {
    return Err(Failure::new(
      "诊断位置错误",
      format!("{language:?}：{error:?}，源码长 {}", source.len()),
    ));
  }
  write!(
    Discard,
    "{error} {} {:?}",
    error.display_with(source),
    error.location(source)
  )
  .map_err(|_| Failure::new("输出诊断失败", format!("{language:?}：{error:?}")))
}

/// 核对 wire 数据中每个节点的位置。布局见 README 的“Wire 格式”：24 字节的头部，第 2 个字是节点数；之后
/// 每条记录 9 个字，第 1、2 个字是 `start`、`end`。
pub fn check_spans(source: &str, wire: &[u8]) -> Result<(), String> {
  const HEADER_WORDS: usize = 6;
  const RECORD_WORDS: usize = 9;
  let word = |bytes: &[u8; 4]| u32::from_le_bytes(*bytes) as usize;
  let (words, _) = wire.as_chunks::<4>();
  let (header, body) = words
    .split_at_checked(HEADER_WORDS)
    .ok_or("wire 数据短于头部")?;
  let (records, _) = body.as_chunks::<RECORD_WORDS>();
  let nodes = word(&header[2]);
  let records = records.get(..nodes).ok_or("wire 数据短于节点数")?;
  for (index, [tag, start, end, ..]) in records.iter().enumerate() {
    // `get` 同时检查顺序、越界与字符边界
    if source.get(word(start)..word(end)).is_none() {
      return Err(format!(
        "节点 {index}（tag {}）的位置是 {}..{}，源码长 {}",
        word(tag),
        word(start),
        word(end),
        source.len()
      ));
    }
  }
  Ok(())
}

/// 丢弃输出，只执行格式化。
struct Discard;

impl fmt::Write for Discard {
  fn write_str(&mut self, _: &str) -> fmt::Result {
    Ok(())
  }
}
