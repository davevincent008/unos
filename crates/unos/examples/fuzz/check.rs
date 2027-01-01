//! 对一份源码运行全部语言模式，核对各个入口的结果。只在子进程中运行。

use bumpalo::Bump;
use std::cell::RefCell;
use std::collections::HashSet;
use std::fmt::{self, Write as _};
use std::panic::{self, AssertUnwindSafe};
use unos_parser::ast::{Ast, Comment, CommentPosition, NodeData, NodeId, Span, TokenFlags};
use unos_parser::semantic::{self, AnalyzeOptions};
use unos_parser::traverse::{
  Action, Context, ContextMut, Visitor, VisitorMut, traverse, traverse_mut,
};
use unos_parser::{
  CommentMode, Language, ParseError, ParseOptions, Proposals, SourceType, TokenKind, estree,
  parse_with_options,
  syntax::{self, Parsed},
};

const LANGUAGES: [Language; 5] = [
  Language::JavaScript,
  Language::Jsx,
  Language::TypeScript,
  Language::Tsx,
  Language::TypeScriptDeclaration,
];

const SOURCE_TYPES: [SourceType; 3] =
  [SourceType::Script, SourceType::Module, SourceType::CommonJs];

/// 行终止符（ES2026 §12.3）。
const LINE_BREAKS: [char; 4] = ['\n', '\r', '\u{2028}', '\u{2029}'];

/// 语言之外的解析选项，由种子决定。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Setup {
  pub source_type: SourceType,
  /// 开启全部提案；只影响 JavaScript。
  pub proposals: bool,
}

impl Setup {
  /// 不同选项的个数，[`Self::bits`] 小于它。
  pub const COUNT: u8 = 6;

  pub fn from_bits(bits: u8) -> Self {
    Self {
      source_type: SOURCE_TYPES[usize::from(bits >> 1)],
      proposals: bits & 1 != 0,
    }
  }

  pub fn bits(self) -> u8 {
    let source_type = match self.source_type {
      SourceType::Script => 0,
      SourceType::Module => 1,
      SourceType::CommonJs => 2,
    };
    source_type << 1 | u8::from(self.proposals)
  }

  fn options(self, language: Language) -> ParseOptions {
    ParseOptions::default()
      .with_language(language)
      .with_source_type(self.source_type)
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
  // 只在这里和恢复解析时附着注释并保留 token，上面不做：结论相同说明它们不影响解析。
  let options = options.with_comments(CommentMode::Attach).with_tokens(true);
  let mut accepted_tree = None;
  let staged = match syntax::parse(source, arena, options) {
    Ok(parsed) => {
      enter("检查作用域");
      let staged = semantic::check(&parsed);
      // 有作用域冲突的语法树照样要能建模和输出
      let tree = check_tree(source, parsed, options, true, enter)?;
      if staged.is_ok() {
        accepted_tree = Some(tree);
      }
      staged
    }
    Err(error) => Err(error),
  };
  if let Err(error) = &staged {
    check_error(source, error, language)?;
  }
  let accepted = same_verdict(&checked, &staged, language)?;

  arena.reset();
  enter("恢复解析");
  let recovered = syntax::parse_recovering(source, arena, options);
  check_diagnostics(source, &recovered.diagnostics, checked.err(), language)?;
  if !recovered.diagnostics.is_empty() {
    enter("编码诊断");
    let wire = recovered
      .to_wire_bytes()
      .map_err(|error| Failure::new("编码诊断失败", format!("{language:?}：{error}")))?;
    check_encoded_diagnostics(source, &recovered.diagnostics, &wire)
      .map_err(|detail| Failure::new("诊断段错误", format!("{language:?}：{detail}")))?;
  }
  if let Some(expected) = accepted_tree {
    if format!("{:?}", recovered.parsed.ast().tree()) != expected {
      return Err(Failure::new(
        "恢复解析合法源码的语法树不同",
        format!("{language:?}"),
      ));
    }
  } else {
    check_tree(source, recovered.parsed, options, false, &mut |step| {
      enter(&format!("恢复后{step}"));
    })?;
  }
  Ok(accepted)
}

/// 核对恢复解析的诊断，`first` 是照常解析的首个错误：
///
/// - 源码合法时没有诊断，否则含有 `first`。TypeScript 中有 `await` 的源码可能重新解析，那时只要求有诊断。
/// - 按位置排序，每个位置只有一条；超出实现上限的一条可以与别的在同一处。
fn check_diagnostics(
  source: &str,
  diagnostics: &[ParseError],
  first: Option<ParseError>,
  language: Language,
) -> Result<(), Failure> {
  let failed = |kind: &str| {
    Err(Failure::new(
      kind,
      format!("{language:?}：首个错误 {first:?}，全部诊断 {diagnostics:?}"),
    ))
  };
  // 输出行列号要从头数换行，只查一部分，总量才是线性的
  for error in diagnostics.iter().take(20) {
    check_error(source, error, language)?;
  }
  if !diagnostics
    .iter()
    .all(|error| source.is_char_boundary(error.offset as usize))
  {
    return failed("诊断位置错误");
  }
  if first.is_none() != diagnostics.is_empty() {
    return failed("恢复解析与照常解析的结论不同");
  }
  let reparsed = language.is_typescript() && (source.contains("await") || source.contains('\\'));
  if let Some(first) = first
    && !reparsed
    && !diagnostics.contains(&first)
  {
    return failed("恢复解析没有报告首个错误");
  }
  let sorted = diagnostics.array_windows().all(|[earlier, later]| {
    let limit = !earlier.kind.is_syntax_error() || !later.kind.is_syntax_error();
    earlier.offset < later.offset || (limit && earlier.offset == later.offset)
  });
  if !sorted {
    return failed("恢复解析的诊断顺序不对");
  }
  Ok(())
}

/// 核对一棵语法树能照常使用，返回它的调试树。`complete` 表示源码没有语法错误；为假时有的语句不在树中，
/// 树仍须满足同样的约定，只是源码中有的内容不属于任何 token 或节点。
fn check_tree(
  source: &str,
  parsed: Parsed<'_, '_>,
  options: ParseOptions,
  complete: bool,
  enter: &mut impl FnMut(&str),
) -> Result<String, Failure> {
  let language = options.language;
  enter("建立语义模型");
  if let Err(error) = semantic::analyze(&parsed, AnalyzeOptions::default()) {
    return Err(Failure::new(
      "不检查时建模失败",
      format!("{language:?}：{}", error.display_with(source)),
    ));
  }
  enter("检查并建模");
  let checked = semantic::check(&parsed);
  let analyzed = semantic::analyze(&parsed, AnalyzeOptions::default().with_check(true));
  if analyzed.as_ref().err() != checked.as_ref().err() {
    return Err(Failure::new(
      "检查并建模与只检查的诊断不同",
      format!("{language:?}：{:?}，{checked:?}", analyzed.err()),
    ));
  }
  enter("遍历");
  check_traversal(parsed.ast())
    .map_err(|detail| Failure::new("遍历错误", format!("{language:?}：{detail}")))?;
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
  let mut tree = String::new();
  write!(tree, "{:?}", parsed.ast().tree())
    .map_err(|_| Failure::new("输出调试树失败", format!("{language:?}")))?;
  if complete {
    enter("核对注释");
    check_comments(source, parsed.ast(), options, &tree)
      .map_err(|detail| Failure::new("注释错误", format!("{language:?}：{detail}")))?;
  }
  enter("核对附着的注释");
  check_attachment(source, parsed.ast())
    .map_err(|detail| Failure::new("注释附着错误", format!("{language:?}：{detail}")))?;
  enter("核对 token");
  check_tokens(source, parsed.ast(), complete)
    .map_err(|detail| Failure::new("token 错误", format!("{language:?}：{detail}")))?;
  enter("修改");
  check_editing(&mut parsed.into_ast(), &tree)
    .map_err(|detail| Failure::new("修改错误", format!("{language:?}：{detail}")))?;
  Ok(tree)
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

/// 核对 wire 数据中每个节点的位置。布局见 README 的“Wire 格式”：36 字节的头部，第 2 个字是节点数；之后
/// 每条记录 9 个字，第 1、2 个字是 `start`、`end`。
pub fn check_spans(source: &str, wire: &[u8]) -> Result<(), String> {
  const HEADER_WORDS: usize = 9;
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

/// 核对 wire 数据中的诊断段：每条的范围从诊断的位置开始，落在字符边界上，只在源码末尾为空；文案是池段中
/// 依次相接的 UTF-8 文本，直到末尾。
pub fn check_encoded_diagnostics(
  source: &str,
  diagnostics: &[ParseError],
  wire: &[u8],
) -> Result<(), String> {
  let (words, _) = wire.as_chunks::<4>();
  let word = |at: usize| u32::from_le_bytes(words[at]) as usize;
  let records = 9 + word(2) * 9 + word(3) + word(6) * 3;
  let pool = &wire[(records + word(7) * 4 + word(8) * 3) * 4..];
  if word(7) != diagnostics.len() || word(4) != pool.len() {
    return Err(format!("诊断数 {}，池段长 {}", word(7), word(4)));
  }
  let mut message_end = None;
  for (index, error) in diagnostics.iter().enumerate() {
    let [start, end, from, len] = [0, 1, 2, 3].map(|field| word(records + index * 4 + field));
    let is_valid = start == error.offset as usize
      && source
        .get(start..end)
        .is_some_and(|text| text.is_empty() == (start == source.len()))
      && message_end.is_none_or(|end| end == from)
      && pool
        .get(from..from + len)
        .is_some_and(|text| !text.is_empty() && std::str::from_utf8(text).is_ok());
    if !is_valid {
      return Err(format!(
        "{error:?} 编码为 {start}..{end}，文案 {from}+{len}"
      ));
    }
    message_end = Some(from + len);
  }
  if message_end != Some(pool.len()) {
    return Err(format!("文案止于 {message_end:?}，池段长 {}", pool.len()));
  }
  Ok(())
}

/// 核对收集到的注释，`tree` 是 `ast` 的调试树。
///
/// - 按源码顺序排列，互不重叠。
/// - 每条换成等长的空白、保留其中的换行后，语法树不变，也不再有注释：没有把别的内容当成注释。
/// - 换成空白后剩下的 `//`、`/*` 与 `<!--` 只在字面量、JSX 文本与 hashbang 中：没有漏掉注释。
pub fn check_comments(
  source: &str,
  ast: &Ast<'_, '_>,
  options: ParseOptions,
  tree: &str,
) -> Result<(), String> {
  let blank = blank_comments(source, ast)?;
  if !ast.comments().is_empty() {
    let arena = Bump::new();
    let parsed = syntax::parse(&blank, &arena, options)
      .map_err(|error| format!("去掉注释后被拒绝：{}", error.display_with(&blank)))?;
    if let Some(comment) = parsed.ast().comments().first() {
      return Err(format!("去掉注释后仍有 {comment:?}"));
    }
    if format!("{:?}", parsed.ast().tree()) != tree {
      return Err("去掉注释后语法树变了".to_owned());
    }
  }

  let html = options.language == Language::JavaScript && options.source_type != SourceType::Module;
  let openings: &[&str] = if html {
    &["//", "/*", "<!--"]
  } else {
    &["//", "/*"]
  };
  let mut found: Vec<usize> = openings
    .iter()
    .flat_map(|opening| blank.match_indices(opening).map(|(at, _)| at))
    .collect();
  if found.is_empty() {
    return Ok(());
  }
  let mut literals = Literals::default();
  traverse(ast, ast.root(), &mut literals);
  literals.0.push((0, hashbang_end(&blank)));
  literals.0.sort_unstable();
  found.retain(|&at| {
    let after = literals.0.partition_point(|&(start, _)| start <= at);
    after == 0 || literals.0[after - 1].1 <= at
  });
  match found.first() {
    Some(at) => Err(format!("漏掉了 {at} 处的注释")),
    None => Ok(()),
  }
}

/// 把每条注释换成等长的空白，保留其中的换行。
fn blank_comments(source: &str, ast: &Ast<'_, '_>) -> Result<String, String> {
  let mut blank = String::with_capacity(source.len());
  for comment in ast.comments() {
    let Span { start, end } = comment.span;
    let between = source.get(blank.len()..start as usize);
    let text = source.get(start as usize..end as usize);
    let (Some(between), Some(text)) = (between, text) else {
      return Err(format!("{comment:?} 的位置或顺序不对"));
    };
    blank.push_str(between);
    for ch in text.chars() {
      match ch {
        _ if LINE_BREAKS.contains(&ch) => blank.push(ch),
        _ => blank.extend(std::iter::repeat_n(' ', ch.len_utf8())),
      }
    }
  }
  blank.push_str(&source[blank.len()..]);
  Ok(blank)
}

/// 内容可以像注释的节点的范围，它们互不嵌套。
#[derive(Default)]
struct Literals(Vec<(usize, usize)>);

impl Visitor for Literals {
  fn enter(&mut self, id: NodeId, data: NodeData, ctx: &Context<'_, '_, '_>) -> Action {
    if matches!(
      data,
      NodeData::StringLiteral { .. }
        | NodeData::TemplateElement { .. }
        | NodeData::RegExpLiteral { .. }
        | NodeData::JsxText { .. }
    ) {
      let span = ctx.ast().span(id);
      self.0.push((span.start as usize, span.end as usize));
    }
    Action::Proceed
  }
}

/// 核对附着的注释：
///
/// - 每条恰好属于一个节点。
/// - 在节点之前、之后或之内，与 `position` 一致；前两种情况下还在父节点之内。
/// - `same_line` 与两者之间有没有换行一致。
/// - 注释与节点之间没有花括号。
/// - 模板的文本、数组的空位没有注释；JSX 的子节点旁边是文本，也没有。
pub fn check_attachment(source: &str, ast: &Ast<'_, '_>) -> Result<(), String> {
  let blank = blank_comments(source, ast)?;
  let positions = |chars: &[char]| blank.match_indices(chars).map(|(at, _)| at).collect();
  let mut owners = Owners {
    line_breaks: positions(&LINE_BREAKS),
    braces: positions(&['{', '}']),
    found: Vec::new(),
    error: None,
  };
  traverse(ast, ast.root(), &mut owners);
  if let Some(error) = owners.error {
    return Err(error);
  }
  owners
    .found
    .sort_unstable_by_key(|comment| comment.span.start);
  if owners.found != ast.comments() {
    return Err(format!(
      "节点上有 {} 条注释，源码中有 {} 条",
      owners.found.len(),
      ast.comments().len()
    ));
  }
  Ok(())
}

/// 收集各节点的注释，遇到首个错误就结束。
struct Owners {
  /// 换行与花括号的位置，注释中只算换行。节点与注释之间可以有几万条注释，逐条扫描会超时。
  line_breaks: Vec<usize>,
  braces: Vec<usize>,
  found: Vec<Comment>,
  error: Option<String>,
}

impl Owners {
  fn check(
    &self,
    comment: Comment,
    id: NodeId,
    data: NodeData,
    ctx: &Context<'_, '_, '_>,
  ) -> Result<(), &'static str> {
    let ast = ctx.ast();
    let (node, span) = (ast.span(id), comment.span);
    let within = |outer: NodeId| {
      let Span { start, end } = ast.span(outer);
      outer == ast.root() || (start <= span.start && span.end <= end)
    };
    let between = match comment.position {
      CommentPosition::Before => span.end..node.start,
      CommentPosition::After => node.end..span.start,
      CommentPosition::Inside if comment.same_line => return Err("之内的注释不应有同行标志"),
      CommentPosition::Inside if !within(id) => return Err("不在节点之内"),
      CommentPosition::Inside => return Ok(()),
    };
    if between.start > between.end {
      return Err("位置与 position 不一致");
    }
    let any = |positions: &[usize]| {
      let first = positions.partition_point(|&at| at < between.start as usize);
      positions
        .get(first)
        .is_some_and(|&at| at < between.end as usize)
    };
    if comment.same_line == any(&self.line_breaks) {
      return Err("同行标志不对");
    }
    if any(&self.braces) {
      return Err("越过了花括号");
    }
    if matches!(
      data,
      NodeData::TemplateElement { .. } | NodeData::Elision | NodeData::JsxText { .. }
    ) {
      return Err("节点不能承载注释");
    }
    match ctx.parent() {
      None => Err("根节点旁边不应有注释"),
      Some(parent) if !within(parent) => Err("不在父节点之内"),
      Some(parent) => match ast.data(parent) {
        NodeData::JsxElement { .. } | NodeData::JsxFragment { .. } => Err("在 JSX 的子节点旁边"),
        _ => Ok(()),
      },
    }
  }
}

impl Visitor for Owners {
  fn enter(&mut self, id: NodeId, data: NodeData, ctx: &Context<'_, '_, '_>) -> Action {
    for &comment in ctx.ast().comments_of(id) {
      if let Err(message) = self.check(comment, id, data, ctx) {
        self.error = Some(format!("{message}：{comment:?} 附在 {data:?} 上"));
        return Action::Stop;
      }
      self.found.push(comment);
    }
    Action::Proceed
  }
}

/// 核对保留的 token：
///
/// - 以唯一的 `Eof` 结尾，只有它是空的。
/// - 与注释、空白、开头的 hashbang 恰好铺满源码，互不重叠：没有漏记，也没有重复。`complete` 为假时
///   可以没有铺满，有词法错误的部分不属于任何 token。
/// - 换行标记与它和前一个 token（或源码开头）之间有没有换行一致。
/// - 关键字与标点的原文就是种类的拼写。
/// - 节点从某个 token 的起点开始，到某个 token 的终点结束；根节点、模板的文本与空节点除外。
pub fn check_tokens(source: &str, ast: &Ast<'_, '_>, complete: bool) -> Result<(), String> {
  let mut trivia = ast.comments().iter().map(|comment| comment.span).peekable();
  let mut end = hashbang_end(source);
  let mut name = String::new();
  for (index, token) in ast.tokens().iter().enumerate() {
    let is_last = index + 1 == ast.tokens().len();
    let Span { start, .. } = token.span;
    if (token.kind == TokenKind::Eof) != is_last || (token.span.end == start) != is_last {
      return Err(format!("第 {index} 个 token 为空或种类不对：{token:?}"));
    }
    let mut line_break = false;
    while let Some(span) = trivia.next_if(|span| span.start < start) {
      line_break |= blank_between(source, end, span.start, complete)?;
      line_break |= has_line_break(text_of(source, span)?);
      end = span.end as usize;
    }
    line_break |= blank_between(source, end, start, complete)?;
    end = token.span.end as usize;
    if line_break != token.flags.contains(TokenFlags::LINE_BREAK_BEFORE) {
      return Err(format!("换行标记不对：{token:?}"));
    }
    name.clear();
    write!(name, "{}", token.kind).map_err(|error| error.to_string())?;
    if let Some(spelling) = name
      .strip_prefix('`')
      .and_then(|name| name.strip_suffix('`'))
      && !token.flags.contains(TokenFlags::CONTAINS_ESCAPE)
      && spelling != text_of(source, token.span)?
    {
      return Err(format!("种类与原文不一致：{token:?}"));
    }
  }
  if end != source.len() {
    return Err(format!("最后一个 token 在 {end}，源码长 {}", source.len()));
  }

  let mut boundaries = Boundaries::default();
  traverse(ast, ast.root(), &mut boundaries);
  match boundaries.error {
    Some(error) => Err(error),
    None => Ok(()),
  }
}

/// 开头的 `#!` 行的终点，不含换行；没有时为 0。
fn hashbang_end(source: &str) -> usize {
  if !source.starts_with("#!") {
    return 0;
  }
  source.find(LINE_BREAKS).unwrap_or(source.len())
}

fn has_line_break(text: &str) -> bool {
  text.contains(LINE_BREAKS)
}

fn text_of(source: &str, span: Span) -> Result<&str, String> {
  source
    .get(span.start as usize..span.end as usize)
    .ok_or_else(|| format!("{span:?} 不是源码中的范围"))
}

/// `complete` 为真时 `start..end` 只能是空白（ES2026 §12.2、§12.3），返回其中有没有换行。
fn blank_between(source: &str, start: usize, end: u32, complete: bool) -> Result<bool, String> {
  let text = source
    .get(start..end as usize)
    .ok_or_else(|| format!("{end} 处的 token 或注释与前一个重叠"))?;
  // `char::is_whitespace` 比 ECMAScript 多一个 U+0085，少一个 U+FEFF
  match text.find(|ch: char| ch != '\u{FEFF}' && (ch == '\u{85}' || !ch.is_whitespace())) {
    Some(at) if complete => Err(format!("{} 处的内容不属于任何 token", start + at)),
    _ => Ok(has_line_break(text)),
  }
}

/// 核对各节点的起止都在 token 的边界上。
#[derive(Default)]
struct Boundaries {
  error: Option<String>,
}

impl Visitor for Boundaries {
  fn enter(&mut self, id: NodeId, data: NodeData, ctx: &Context<'_, '_, '_>) -> Action {
    let ast = ctx.ast();
    let span = ast.span(id);
    if id == ast.root()
      || span.start == span.end
      || matches!(data, NodeData::TemplateElement { .. })
    {
      return Action::Proceed;
    }
    let tokens = ast.tokens();
    let starts = tokens.binary_search_by_key(&span.start, |token| token.span.start);
    let ends = tokens.binary_search_by_key(&span.end, |token| token.span.end);
    if starts.is_ok() && ends.is_ok() {
      return Action::Proceed;
    }
    self.error = Some(format!("{data:?} 的 {span:?} 不在 token 的边界上"));
    Action::Stop
  }
}

/// 核对 [`traverse`]：每个节点恰好访问一次，同级节点按源码顺序，进入与离开配对，父节点正确。
fn check_traversal(ast: &Ast<'_, '_>) -> Result<(), String> {
  let mut order = Order::default();
  traverse(ast, ast.root(), &mut order);
  match order.error {
    Some(error) => Err(error),
    None if !order.open.is_empty() => Err(format!("{} 个节点没有离开", order.open.len())),
    None if order.seen.len() != ast.node_count() => Err(format!(
      "访问了 {} 个节点，语法树有 {} 个",
      order.seen.len(),
      ast.node_count()
    )),
    None => Ok(()),
  }
}

/// 自行维护一份路径，与 [`Context`] 给出的对照。
#[derive(Default)]
struct Order {
  seen: HashSet<NodeId>,
  /// 尚未离开的节点，以及它最近访问的子节点的起点。
  open: Vec<(NodeId, u32)>,
  error: Option<String>,
}

impl Visitor for Order {
  fn enter(&mut self, id: NodeId, data: NodeData, ctx: &Context<'_, '_, '_>) -> Action {
    let start = ctx.ast().span(id).start;
    let parent = self.open.last().map(|&(parent, _)| parent);
    let error = if !self.seen.insert(id) {
      Some("访问了两次")
    } else if ctx.parent() != parent || ctx.depth() != self.open.len() + 1 {
      Some("父节点或深度不对")
    } else if self.open.last().is_some_and(|&(_, last)| start < last) {
      Some("在它之后的同级节点已经访问过")
    } else {
      None
    };
    if let Some((_, last)) = self.open.last_mut() {
      *last = start;
    }
    self.open.push((id, 0));
    match error {
      Some(error) => {
        self.error = Some(format!("{error}：{data:?}，起点 {start}"));
        Action::Stop
      }
      None => Action::Proceed,
    }
  }

  fn exit(&mut self, id: NodeId, data: NodeData, _: &Context<'_, '_, '_>) {
    if self.open.pop().map(|(open, _)| open) != Some(id) && self.error.is_none() {
      self.error = Some(format!("离开的不是最后进入的节点：{data:?}"));
    }
  }
}

/// 核对 [`traverse_mut`]：做两种互相抵消的修改，语法树都应与原来的 `tree` 相同。
fn check_editing(ast: &mut Ast<'_, '_>, tree: &str) -> Result<(), String> {
  let count = ast.node_count();
  let root = ast.root();
  let same = |ast: &Ast<'_, '_>, edit: &str| {
    if format!("{:?}", ast.tree()) != tree {
      return Err(format!("{edit}后语法树变了"));
    }
    let mut reachable = Reachable(0);
    traverse(ast, root, &mut reachable);
    if reachable.0 != count {
      return Err(format!(
        "{edit}后能到达 {} 个节点，原有 {count} 个",
        reachable.0
      ));
    }
    Ok(())
  };
  traverse_mut(ast, root, &mut Copy { root });
  same(ast, "每个节点换成副本")?;
  let mut markers = Markers::default();
  traverse_mut(ast, root, &mut markers);
  markers.remove = true;
  traverse_mut(ast, root, &mut markers);
  same(ast, "每个列表增加又删除各项")
}

/// 每个节点换成副本，列表的各项用插入加删除。
struct Copy {
  root: NodeId,
}

impl VisitorMut for Copy {
  fn exit(&mut self, id: NodeId, data: NodeData, ctx: &mut ContextMut<'_, '_, '_>) {
    if id == self.root || is_shared(ctx, id) {
      return;
    }
    let span = ctx.ast().span(id);
    let copy = ctx.ast_mut().create_node(data, span);
    let edited = if ctx.insert_before(copy).is_ok() {
      ctx.remove()
    } else {
      ctx.replace(copy)
    };
    edited.expect("every node but the root can be replaced");
  }
}

/// `id` 是否由省略写法（`{ a }`、`{ a = 1 }`、`import { a }`、`export { a }`）中的两个字段共用。换掉它会
/// 展开成完整的写法。
fn is_shared(ctx: &ContextMut<'_, '_, '_>, id: NodeId) -> bool {
  let shares = |level| match ctx.ancestor(level).map(|parent| ctx.ast().data(parent)) {
    Some(NodeData::Property { key, .. }) => key == id,
    Some(NodeData::ImportSpecifier { imported, .. }) => imported == id,
    Some(NodeData::ExportSpecifier { exported, .. }) => exported == id,
    _ => false,
  };
  let is_default_target = matches!(
    ctx.parent().map(|parent| ctx.ast().data(parent)),
    Some(NodeData::AssignmentPattern { left, .. }) if left == id
  );
  shares(1) || is_default_target && shares(2)
}

/// 先在列表的每一项之后加一个标记，`remove` 为真时再删除全部标记。
#[derive(Default)]
struct Markers {
  added: HashSet<NodeId>,
  remove: bool,
}

impl VisitorMut for Markers {
  fn enter(&mut self, id: NodeId, _: NodeData, ctx: &mut ContextMut<'_, '_, '_>) -> Action {
    if self.remove {
      if self.added.contains(&id) {
        ctx.remove().expect("a marker is in a list");
      }
      return Action::Proceed;
    }
    let marker = ctx
      .ast_mut()
      .create_node(NodeData::Elision, Span { start: 0, end: 0 });
    if ctx.insert_after(marker).is_ok() {
      self.added.insert(marker);
    }
    Action::Proceed
  }
}

/// 能到达的节点数。
struct Reachable(usize);

impl Visitor for Reachable {
  fn enter(&mut self, _: NodeId, _: NodeData, _: &Context<'_, '_, '_>) -> Action {
    self.0 += 1;
    Action::Proceed
  }
}

/// 丢弃输出，只执行格式化。
struct Discard;

impl fmt::Write for Discard {
  fn write_str(&mut self, _: &str) -> fmt::Result {
    Ok(())
  }
}
