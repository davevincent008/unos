//! 用例与基线的格式：把测试文件拆成各个源文件，读取 `.errors.txt` 与 `.types`。
//!
//! 拆分规则照 `tsc/internal/testrunner/test_case_parser.go` 的
//! `ParseTestFilesAndSymlinksWithOptions`，基线格式照
//! `tsc/internal/testutil/tsbaseline/error_baseline.go` 的 `iterateErrorBaseline`。

use std::collections::BTreeMap;

/// 验收线，由源文件的扩展名决定。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Line {
  TypeScript,
  Jsx,
  Declaration,
  JavaScript,
}

impl Line {
  pub const ALL: [Self; 4] = [
    Self::TypeScript,
    Self::Jsx,
    Self::Declaration,
    Self::JavaScript,
  ];

  pub fn of(name: &str) -> Option<Self> {
    let name = name.to_ascii_lowercase();
    let ends = |suffixes: &[&str]| suffixes.iter().any(|s| name.ends_with(s));
    // `a.d.css.ts` 也是声明文件（tspath/extension.go `getDeclarationFileExtensionFromNormalized`）。
    let base = name.rsplit('/').next().unwrap_or(&name);
    if ends(&[".d.ts", ".d.mts", ".d.cts"]) || (base.ends_with(".ts") && base.contains(".d.")) {
      Some(Self::Declaration)
    } else if ends(&[".ts", ".mts", ".cts"]) {
      Some(Self::TypeScript)
    } else if ends(&[".tsx", ".jsx"]) {
      Some(Self::Jsx)
    } else if ends(&[".js", ".mjs", ".cjs"]) {
      Some(Self::JavaScript)
    } else {
      None
    }
  }

  pub fn label(self) -> &'static str {
    match self {
      Self::TypeScript => "TypeScript",
      Self::Jsx => "JSX/TSX",
      Self::Declaration => "声明文件",
      Self::JavaScript => "JavaScript",
    }
  }
}

/// 测试文件中的一个源文件。
#[derive(Debug, PartialEq, Eq)]
pub struct Unit {
  pub name: String,
  pub text: String,
}

/// 拆开的测试文件；`options` 的键为小写。
#[derive(Debug, Default)]
pub struct Case {
  pub units: Vec<Unit>,
  pub options: BTreeMap<String, String>,
}

impl Case {
  pub fn has_option(&self, key: &str, value: &str) -> bool {
    self
      .options
      .get(key)
      .is_some_and(|found| found.eq_ignore_ascii_case(value))
  }
}

/// 按 `// @filename:` 拆分；选项行不属于任何源文件。
pub fn split(source: &str, base_name: &str) -> Case {
  let mut case = Case::default();
  let mut name = String::new();
  let mut text = String::new();
  for line in source.split('\n') {
    let line = line.strip_suffix('\r').unwrap_or(line);
    match directive(line) {
      Some((key, value)) if key == "filename" => {
        if !name.is_empty() {
          case.units.push(Unit {
            name: std::mem::take(&mut name),
            text: std::mem::take(&mut text),
          });
        }
        text.clear();
        value.clone_into(&mut name);
      }
      Some((key, value)) => {
        let value = value.trim_end_matches(';').to_owned();
        case.options.insert(key, value);
      }
      None => {
        if !text.is_empty() {
          text.push('\n');
        }
        text.push_str(line);
      }
    }
  }
  if name.is_empty() {
    base_name.clone_into(&mut name);
  }
  case.units.push(Unit { name, text });
  case
}

/// `// @key: value`（上游的 `optionRegex`，`@link` 也是这个形状）；键转为小写。
fn directive(line: &str) -> Option<(String, &str)> {
  let rest = line.strip_prefix("//")?.trim_start().strip_prefix('@')?;
  let end = rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '_')?;
  let value = rest[end..].trim_start().strip_prefix(':')?;
  (end > 0).then(|| (rest[..end].to_ascii_lowercase(), value.trim()))
}

/// 测试源码的编码：带 BOM 的 UTF-16 或 UTF-8；其余按 UTF-8，非法字节替换为 U+FFFD。
pub fn decode(bytes: &[u8]) -> String {
  let utf16 = |bytes: &[u8], read: fn([u8; 2]) -> u16| {
    let (units, _) = bytes.as_chunks::<2>();
    let units: Vec<u16> = units.iter().map(|unit| read(*unit)).collect();
    String::from_utf16_lossy(&units)
  };
  match bytes {
    [0xFF, 0xFE, rest @ ..] => utf16(rest, u16::from_le_bytes),
    [0xFE, 0xFF, rest @ ..] => utf16(rest, u16::from_be_bytes),
    [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
    _ => String::from_utf8_lossy(bytes).into_owned(),
  }
}

/// `.errors.txt` 中的一条诊断；行列号从 1 起，列按 UTF-16 码元计。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
  pub file: String,
  pub line: usize,
  pub column: usize,
  pub code: u32,
}

/// 读取 `.errors.txt` 开头的汇总：`名称(行,列): error TS1005: …`，`@pretty` 用例为带颜色的
/// `名称:行:列 - error TS1005: …`。没有文件的全局诊断不计。
pub fn parse_errors(text: &str) -> Vec<Diagnostic> {
  text
    .lines()
    .take_while(|line| !line.starts_with("==== "))
    .filter_map(|line| parse_diagnostic(&strip_colors(line)))
    .collect()
}

fn parse_diagnostic(line: &str) -> Option<Diagnostic> {
  let (place, rest) = line.split_once("error TS")?;
  let code = rest.split_once(':')?.0.parse().ok()?;
  let (file, line, column) = if let Some(place) = place.strip_suffix("): ") {
    let (file, position) = place.rsplit_once('(')?;
    let (line, column) = position.split_once(',')?;
    (file, line, column)
  } else {
    let (place, column) = place.strip_suffix(" - ")?.rsplit_once(':')?;
    let (file, line) = place.rsplit_once(':')?;
    (file, line, column)
  };
  Some(Diagnostic {
    file: file.to_owned(),
    line: line.parse().ok()?,
    column: column.parse().ok()?,
    code,
  })
}

/// 去掉 `ESC [ … m` 颜色序列。
fn strip_colors(line: &str) -> String {
  let mut parts = line.split('\x1b');
  let mut out = parts.next().unwrap_or_default().to_owned();
  for part in parts {
    out.push_str(part.split_once('m').map_or("", |(_, rest)| rest));
  }
  out
}

/// `.types` 基线列出的源文件，即实际参与编译的文件。
pub fn parse_types(text: &str) -> Vec<&str> {
  text
    .lines()
    .filter_map(|line| line.strip_prefix("=== ")?.strip_suffix(" ==="))
    .collect()
}

/// 基线中的名称是否指用例中的 `unit`。基线名称可能带上 `@currentDirectory`。
pub fn same_file(baseline: &str, unit: &str) -> bool {
  let baseline = normalize(baseline);
  let unit = normalize(unit);
  baseline == unit
    || baseline
      .strip_suffix(&unit)
      .is_some_and(|prefix| prefix.ends_with('/'))
}

fn normalize(name: &str) -> String {
  let name = name.replace('\\', "/").to_lowercase();
  let mut parts: Vec<&str> = Vec::new();
  for part in name.split('/') {
    match part {
      "" | "." | ".src" => {}
      ".." => {
        parts.pop();
      }
      part => parts.push(part),
    }
  }
  parts.join("/")
}

/// 用例的每种选项组合各有一份基线，文件名为 `名称.errors.txt` 或 `名称(target=es5).errors.txt`。
/// 返回 `sorted` 中属于 `stem` 的全部组合（去掉后缀的文件名）。
pub fn baseline_names<'a>(sorted: &'a [String], stem: &str) -> Vec<&'a str> {
  const SUFFIXES: &[&str] = &[".errors.txt", ".types", ".symbols", ".js"];
  let start = sorted.partition_point(|name| name.as_str() < stem);
  let mut names: Vec<&str> = sorted[start..]
    .iter()
    .take_while(|name| name.starts_with(stem))
    .filter_map(|name| SUFFIXES.iter().find_map(|s| name.strip_suffix(s)))
    .filter(|name| {
      // 去掉后缀后可能比 `stem` 还短，例如用例 `a.js.ts` 遇到 `a.js`
      name
        .strip_prefix(stem)
        .is_some_and(|rest| rest.is_empty() || (rest.starts_with('(') && rest.ends_with(')')))
    })
    .collect();
  names.sort_unstable();
  names.dedup();
  names
}

/// [`mask`] 中注释的字节；UTF-8 文本里不会出现。
const COMMENT: u8 = 0xFF;

/// 把注释的字节换成 [`COMMENT`]，字符串与模板的内容换成空格，其余字节不变，长度不变。
///
/// 不识别正则字面量与模板中的替换部分。结果只用于模块检测和判断诊断是否在注释中，不影响解析。
pub fn mask(text: &str) -> Vec<u8> {
  let mut out = text.as_bytes().to_vec();
  let mut i = 0;
  while i < out.len() {
    let rest = &out[i..];
    let (len, fill) = match rest[0] {
      b'/' if rest.starts_with(b"//") => (
        rest.iter().position(|b| *b == b'\n').unwrap_or(rest.len()),
        COMMENT,
      ),
      b'/' if rest.starts_with(b"/*") => {
        let end = rest[2..].windows(2).position(|w| w == b"*/");
        (end.map_or(rest.len(), |end| end + 4), COMMENT)
      }
      quote @ (b'"' | b'\'' | b'`') => {
        let mut end = 1;
        while end < rest.len() && rest[end] != quote && (quote == b'`' || rest[end] != b'\n') {
          end += if rest[end] == b'\\' { 2 } else { 1 };
        }
        // 引号本身保留，行首的字符串因此不会被当成空白
        i += 1;
        (end.min(rest.len()) - 1, b' ')
      }
      _ => {
        i += 1;
        continue;
      }
    };
    out[i..i + len].fill(fill);
    i += len + usize::from(fill == b' ');
  }
  out
}

/// 诊断是否落在注释里，例如 JSDoc 类型中的错误、`/// <reference>` 的格式错误。
pub fn in_comment(text: &str, masked: &[u8], diagnostic: &Diagnostic) -> bool {
  let mut start = 0;
  for (index, line) in text.split_inclusive('\n').enumerate() {
    if index + 1 == diagnostic.line {
      let mut units = 1;
      for (at, c) in line.char_indices() {
        if units >= diagnostic.column {
          return masked[start + at] == COMMENT;
        }
        units += c.len_utf16();
      }
      return false;
    }
    start += line.len();
  }
  false
}

/// 跳过空白与注释后，`rest` 是否以单词 `word` 开始（之后不是标识符字符）。
fn starts_with_word(rest: &[u8], word: &[u8]) -> bool {
  let start = rest
    .iter()
    .position(|b| !b.is_ascii_whitespace() && *b != COMMENT)
    .unwrap_or(rest.len());
  let rest = &rest[start..];
  rest.starts_with(word)
    && !rest
      .get(word.len())
      .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'$')
}

/// `import` 之后是否为 `x = N.a`：命名空间别名不使文件成为模块，`x = require("m")` 才使它成为模块
/// （`isAnExternalModuleIndicatorNode`）。
fn is_import_alias(rest: &[u8]) -> bool {
  let skip = |rest: &[u8]| {
    rest
      .iter()
      .position(|b| !b.is_ascii_whitespace() && *b != COMMENT)
      .unwrap_or(rest.len())
  };
  let rest = &rest[skip(rest)..];
  let name = rest
    .iter()
    .position(|b| b.is_ascii() && !b.is_ascii_alphanumeric() && *b != b'_' && *b != b'$')
    .unwrap_or(rest.len());
  let rest = &rest[name..];
  let rest = &rest[skip(rest)..];
  name > 0 && rest.first() == Some(&b'=') && !starts_with_word(&rest[1..], b"require")
}

/// 源文件顶层是否有 import、export 声明或 `import.meta`，即 tsc 的模块检测会不会把它当作模块
/// （`tsc/internal/parser/parser.go` 的 `isFileProbablyExternalModule`）。
///
/// 只看 [`mask`] 之后花括号外的关键字；判断错只影响顶层 `await` 的含义。
pub fn looks_like_module(masked: &[u8]) -> bool {
  let mut depth = 0_usize;
  let mut statement_start = true;
  let mut i = 0;
  while i < masked.len() {
    let rest = &masked[i..];
    match rest[0] {
      b'\n' | b';' => statement_start = true,
      b' ' | b'\t' | b'\r' | COMMENT => {}
      b'{' => {
        depth += 1;
        statement_start = false;
      }
      b'}' => {
        depth = depth.saturating_sub(1);
        statement_start = true;
      }
      b if b.is_ascii_alphabetic() => {
        let end = rest
          .iter()
          .position(|b| !b.is_ascii_alphanumeric() && *b != b'_' && *b != b'$')
          .unwrap_or(rest.len());
        let next = rest[end..]
          .iter()
          .find(|b| !b.is_ascii_whitespace() && **b != COMMENT);
        let top_level = depth == 0 && statement_start;
        let found = match &rest[..end] {
          b"import" if rest[end..].starts_with(b".meta") => true,
          b"import" => {
            top_level && !matches!(next, Some(b'(' | b'.')) && !is_import_alias(&rest[end..])
          }
          // `export` 是保留字，可以跟在装饰器之后，不要求在语句开头。声明文件的
          // `export as namespace N` 不使文件成为模块（`isAnExternalModuleIndicatorNode` 不含
          // NamespaceExportDeclaration）。
          b"export" => {
            depth == 0
              && (i == 0 || masked[i - 1] != b'.')
              && !starts_with_word(&rest[end..], b"as")
          }
          _ => false,
        };
        if found {
          return true;
        }
        statement_start = false;
        i += end;
        continue;
      }
      _ => statement_start = false,
    }
    i += 1;
  }
  false
}

/// 源文件是否用注释抑制诊断。被抑制的只有 binder 与 checker 的诊断，基线里看不出来。
pub fn suppresses_diagnostics(text: &str) -> bool {
  ["@ts-ignore", "@ts-expect-error", "@ts-nocheck"]
    .iter()
    .any(|directive| text.contains(directive))
}
