//! 诊断码分类：直接扫描检出中的 tsc Go 源码，按诊断的产生位置判断它是否属于 parser 职责。
//!
//! 规则见 `AGENTS.md` 的“怎样算语法错误”。基线只记录诊断码，不记录产生位置，所以同一诊断码既有
//! 语法类产生位置、又有普通诊断产生位置时归为 [`Class::Mixed`]，单凭它不能判定预期。

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::Path;

/// 统计所依据的 TypeScript `main` 提交，CI 也从这里读取。每月更新一次，单独提交，做法见 `AGENTS.md`
/// 的“基准”。
pub const TYPESCRIPT_COMMIT: &str = "89f33179f4362995cc4a9d523e49493f52127b31";

/// 检出提交 `commit` 不是 [`TYPESCRIPT_COMMIT`] 时，返回 `--require-all` 未达成的原因。
pub fn wrong_commit(commit: Option<&str>) -> Option<String> {
  (commit != Some(TYPESCRIPT_COMMIT)).then(|| {
    format!(
      "检出提交是 {}，不是固定提交 {TYPESCRIPT_COMMIT}",
      commit.unwrap_or("未知")
    )
  })
}

/// 一个诊断码的产生位置。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Class {
  /// 只由 scanner、parser、binder 的语法类检查或 checker 的 `checkGrammar*`/`grammarError*` 报告。
  Syntax,
  /// 语法类与普通诊断都会报告；`ts_cases` 按诊断位置的源码逐个文件判定，见 `verdicts.rs`。
  Mixed,
  /// 语法类，但是否报告取决于编译选项（见 [`OPTION_DEPENDENT`]），解析器没有对应的输入。
  Options,
  /// 语法类，但解析器有意不检查（见 [`UNCHECKED`]）。
  Unchecked,
}

/// binder 合并符号时的诊断，属于符号表，不是语法类诊断（`binder.go` 的 `declareSymbolEx`、
/// `bindClassLikeDeclaration`）。
const SYMBOL_MERGE: &[&str] = &[
  "Cannot_redeclare_block_scoped_variable_0",
  "Duplicate_identifier_0",
  "Enum_declarations_can_only_merge_with_namespace_or_other_enum_declarations",
  "A_module_cannot_have_multiple_default_exports",
];

/// 语法类产生位置中，由编译选项决定是否报告的诊断码。
///
/// - `module`：import=、export=（1202、1203、1218），动态 import 及其第二个实参（1323、1324），
///   import attributes（2823、2856），字符串导入导出名（18057），import defer 与 import source
///   （18060、18113、18115），CommonJS 输出中保留的 `__esModule`（1216）。
/// - `module` 与 `target`：顶层的 await、for await、await using（1309、1378、1432、2854）。
/// - `target`：ES5 块级函数（1250、1251、1252），正则标志、命名分组与修饰符（1501、1503、18062、
///   18063），BigInt（2737）。
/// - `verbatimModuleSyntax`（1287）与 `jsx`（2639）。
const OPTION_DEPENDENT: &[u32] = &[
  1202, 1203, 1216, 1218, 1250, 1251, 1252, 1287, 1309, 1323, 1324, 1378, 1432, 1501, 1503, 2639,
  2737, 2823, 2854, 2856, 18057, 18060, 18062, 18063, 18113, 18115,
];

/// 语法类产生位置中，解析器有意不检查的诊断码；加入新的诊断码须同时在 `TODO.md` 写明原因。
///
/// - 模块增强体中的 export 与 import（2666、2667，checker.go `checkModuleAugmentationElement`）：
///   `declare module "m"` 是否检查取决于 `m` 能否解析，单文件解析器无法判定；`declare global` 可以判定，
///   为与前者一致同样不检查。
/// - `.mts`、`.cts` 中的尖括号断言 `<T>x`（7059，checker.go `checkAssertion`）与只有一个类型参数、没有
///   约束和尾逗号的泛型箭头（7060，grammarchecks.go `checkGrammarArrowFunction`）：写法能正常解析，tsc
///   只因扩展名而禁止；`.mts`、`.cts` 按 `.ts` 解析，不为此增加语言选项。
const UNCHECKED: &[u32] = &[2666, 2667, 7059, 7060];

/// 有语法类产生位置、但几乎都由普通诊断报告的诊断码，按普通诊断处理。
///
/// - TS2304：语法类只有 `grammarchecks.go` 的 `checkGrammarPrivateIdentifierExpression` 对
///   `#x in o` 中未声明的私有名称报告，其余都是找不到名称。
const TREAT_AS_OTHER: &[u32] = &[2304];

/// 产生位置全部算语法类的文件。`jsdoc.go` 的诊断在注释里，不计入。
const SYNTAX_FILES: &[&str] = &[
  "scanner/scanner.go",
  "scanner/regexp.go",
  "parser/parser.go",
  "parser/reparser.go",
  "parser/utilities.go",
];

/// `compiler/program.go` 中补充 JavaScript 文件语法诊断的函数。
const JS_SYNTAX_FUNCTION: &str = "func getAdditionalJSSyntacticDiagnostics";

/// 由 checker 传入 `grammarErrorOnNode` 的参数，用它报告的诊断是语法类：`ast/ast.go` 的
/// `GetResolutionModeOverride`（TS1453）。
const GRAMMAR_ERROR_PARAMETER: &str = "grammarErrorOnNode func(";

/// 只检查 `tsconfig.json` 的目录，其中的诊断不会出现在源文件上。
const CONFIG_DIR: &str = "tsoptions/";

/// 诊断码到分类；不在表中的诊断码都是普通诊断。
#[derive(Debug, Default)]
pub struct Codes {
  classes: BTreeMap<u32, Class>,
  /// 全部诊断码的文案名称，即 `diagnostics.名称`；个别诊断码由多条文案共用。
  names: BTreeMap<u32, Vec<String>>,
  /// 诊断码到语法类产生位置所在的函数名；写在函数之外的（例如 `parsingContextErrors` 之类的表）不记。
  sites: BTreeMap<u32, BTreeSet<String>>,
}

impl Codes {
  /// 扫描 `internal`（检出中的 `tsc/internal`）。
  pub fn scan(internal: &Path) -> io::Result<Self> {
    let mut sources = Vec::new();
    collect_go(internal, internal, &mut sources)?;
    Ok(Self::from_sources(&sources))
  }

  /// 从“相对 `tsc/internal` 的路径、源码”列表建立分类。
  pub fn from_sources(sources: &[(String, String)]) -> Self {
    let mut syntax = Sites::default();
    let mut other = BTreeSet::new();
    let mut codes = BTreeMap::new();
    for (path, text) in sources {
      if path.starts_with("diagnostics/") {
        codes.extend(message_codes(text));
      } else if SYNTAX_FILES.contains(&path.as_str()) {
        for function in functions(text) {
          syntax.extend(function, messages(function).map(|(_, name)| name));
        }
      } else if path == "binder/binder.go" {
        for function in functions(text) {
          for (_, name) in messages(function) {
            if SYMBOL_MERGE.contains(&name) {
              other.insert(name);
            } else {
              syntax.insert(function, name);
            }
          }
        }
      } else if path.starts_with("checker/") {
        for function in functions(text) {
          classify_checker_function(function, &mut syntax, &mut other);
        }
      } else if path != "parser/jsdoc.go" && !path.starts_with(CONFIG_DIR) {
        for function in functions(text) {
          let signature = function.lines().next().unwrap_or_default();
          if signature.contains(GRAMMAR_ERROR_PARAMETER) {
            classify_checker_function(function, &mut syntax, &mut other);
            continue;
          }
          let names = messages(function).map(|(_, name)| name);
          if function.starts_with(JS_SYNTAX_FUNCTION) {
            syntax.extend(function, names);
          } else {
            other.extend(names);
          }
        }
      }
    }
    // 个别诊断码由多条文案共用，按诊断码合并
    let mut flags: BTreeMap<u32, (bool, bool, bool)> = BTreeMap::new();
    let mut names: BTreeMap<u32, Vec<String>> = BTreeMap::new();
    let mut sites: BTreeMap<u32, BTreeSet<String>> = BTreeMap::new();
    for (name, code) in codes {
      names.entry(code).or_default().push(name.to_owned());
      if let Some(functions) = syntax.0.get(name) {
        let functions = functions.iter().filter(|f| !f.is_empty());
        let site = sites.entry(code).or_default();
        site.extend(functions.map(|f| (*f).to_owned()));
      }
      let site = flags.entry(code).or_default();
      site.0 |= syntax.0.contains_key(name);
      site.1 |= other.contains(name);
      site.2 |= OPTION_DEPENDENT.contains(&code);
    }
    let classes = flags
      .into_iter()
      .filter_map(|(code, site)| {
        if TREAT_AS_OTHER.contains(&code) {
          return None;
        }
        let class = match site {
          (true, ..) if UNCHECKED.contains(&code) => Class::Unchecked,
          (_, _, true) => Class::Options,
          (true, false, _) => Class::Syntax,
          (true, true, _) => Class::Mixed,
          (false, ..) => return None,
        };
        Some((code, class))
      })
      .collect();
    Self {
      classes,
      names,
      sites,
    }
  }

  pub fn class(&self, code: u32) -> Option<Class> {
    self.classes.get(&code).copied()
  }

  pub fn count(&self, class: Class) -> usize {
    self.classes.values().filter(|c| **c == class).count()
  }

  /// 有语法类产生位置的诊断码及其分类，升序。
  pub fn iter(&self) -> impl Iterator<Item = (u32, Class)> {
    self.classes.iter().map(|(code, class)| (*code, *class))
  }

  /// 文案名称；诊断码不存在时为空。
  pub fn names(&self, code: u32) -> &[String] {
    self.names.get(&code).map_or(&[], Vec::as_slice)
  }

  /// 语法类产生位置所在的函数名。
  pub fn sites(&self, code: u32) -> impl Iterator<Item = &str> {
    self
      .sites
      .get(&code)
      .into_iter()
      .flatten()
      .map(String::as_str)
  }
}

/// 语法类产生位置：文案名称到所在函数的名称，函数之外的位置记为空串。
#[derive(Default)]
struct Sites<'a>(BTreeMap<&'a str, BTreeSet<&'a str>>);

impl<'a> Sites<'a> {
  fn insert(&mut self, function: &'a str, name: &'a str) {
    let site = function_name(function).unwrap_or_default();
    self.0.entry(name).or_default().insert(site);
  }

  fn extend(&mut self, function: &'a str, names: impl Iterator<Item = &'a str>) {
    for name in names {
      self.insert(function, name);
    }
  }
}

fn collect_go(root: &Path, dir: &Path, out: &mut Vec<(String, String)>) -> io::Result<()> {
  for entry in fs::read_dir(dir)? {
    let path = entry?.path();
    if path.is_dir() {
      collect_go(root, &path, out)?;
      continue;
    }
    let rel = path.strip_prefix(root).unwrap_or(&path);
    let rel = rel.to_string_lossy().replace('\\', "/");
    if rel.ends_with(".go") && !rel.ends_with("_test.go") {
      out.push((rel, fs::read_to_string(&path)?));
    }
  }
  Ok(())
}

/// `diagnostics_generated.go` 中的 `var 名称 = &Message{code: 1005, …}`。
fn message_codes(text: &str) -> impl Iterator<Item = (&str, u32)> {
  text.lines().filter_map(|line| {
    let (name, rest) = line
      .strip_prefix("var ")?
      .split_once(" = &Message{code: ")?;
    Some((name, rest.split_once(',')?.0.parse().ok()?))
  })
}

/// 源码中引用的 `diagnostics.名称` 与其字节位置，跳过行注释，以及只取诊断码的
/// `diagnostics.名称.Code()`（例如 `program.go` 的 `plainJSErrors`），后者不产生诊断。
fn messages(text: &str) -> impl Iterator<Item = (usize, &str)> {
  const PREFIX: &str = "diagnostics.";
  text.match_indices(PREFIX).filter_map(move |(at, _)| {
    let before = text[..at].bytes().next_back();
    if before.is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.') {
      return None;
    }
    let line = text[..at].rfind('\n').map_or(0, |i| i + 1);
    if text[line..at].contains("//") {
      return None;
    }
    let rest = &text[at + PREFIX.len()..];
    let end = rest
      .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
      .unwrap_or(rest.len());
    (!rest[end..].starts_with(".Code()")).then(|| (at, &rest[..end]))
  })
}

/// 按顶层 `func` 切开；gofmt 保证顶层声明从行首开始。
pub fn functions(text: &str) -> Vec<&str> {
  let mut starts = vec![0];
  starts.extend(text.match_indices("\nfunc ").map(|(i, _)| i + 1));
  starts.push(text.len());
  starts.windows(2).map(|w| &text[w[0]..w[1]]).collect()
}

/// [`functions`] 切出的函数的名称：`func 名称(` 或 `func (接收者) 名称(`。
pub fn function_name(function: &str) -> Option<&str> {
  let rest = function.strip_prefix("func ")?;
  let rest = match rest.strip_prefix('(') {
    Some(receiver) => receiver.split_once(") ")?.1,
    None => rest,
  };
  let end = rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '_')?;
  Some(&rest[..end])
}

fn classify_checker_function<'a>(
  function: &'a str,
  syntax: &mut Sites<'a>,
  other: &mut BTreeSet<&'a str>,
) {
  let signature = function.lines().next().unwrap_or_default();
  if signature.contains(") checkGrammar") || signature.starts_with("func checkGrammar") {
    syntax.extend(function, messages(function).map(|(_, name)| name));
    return;
  }
  // `grammarError*(…)` 与 `checkGrammar*(…)` 的实参范围。诊断可以先存进变量再传入；前者的实参里
  // 没有写明诊断，又找不到对应变量时，函数里的其他诊断来源不明
  let mut spans = Vec::new();
  let mut indirect = false;
  let calls = function
    .match_indices("grammarError")
    .map(|(at, _)| (at, true))
    .chain(
      function
        .match_indices("checkGrammar")
        .map(|(at, _)| (at, false)),
    );
  for (at, reports) in calls {
    let Some(open) = function[at..].find('(').map(|i| at + i) else {
      continue;
    };
    let end = matching_paren(function, open);
    indirect |= reports && !function[open..end].contains("diagnostics.");
    spans.push(open..end);
  }
  for (at, name) in messages(function) {
    let passed_on = assigned_variable(function, at).is_some_and(|variable| {
      let mut arguments = spans.iter().map(|span| &function[span.clone()]);
      arguments.any(|text| contains_word(text, variable))
    });
    if passed_on || spans.iter().any(|span| span.contains(&at)) {
      syntax.insert(function, name);
    } else {
      other.insert(name);
      if indirect {
        syntax.insert(function, name);
      }
    }
  }
}

/// `at` 所在语句是 `变量 = …` 或 `变量 := …` 时的变量名；语句可以在 `,`、`(` 之后换行。
fn assigned_variable(text: &str, at: usize) -> Option<&str> {
  let mut line = text[..at].rfind('\n').map_or(0, |i| i + 1);
  while text[..line].trim_end().ends_with([',', '(']) {
    line = text[..line - 1].rfind('\n').map_or(0, |i| i + 1);
  }
  let (variable, _) = text[line..at].split_once('=')?;
  let variable = variable.trim_end_matches(':').trim();
  let is_name = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
  (!variable.is_empty() && variable.bytes().all(is_name)).then_some(variable)
}

fn contains_word(text: &str, word: &str) -> bool {
  text
    .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
    .any(|part| part == word)
}

/// 与 `open` 处 `(` 配对的 `)` 的位置，跳过字符串。
fn matching_paren(text: &str, open: usize) -> usize {
  let mut depth = 0_usize;
  let mut quote = None;
  let mut escaped = false;
  for (i, b) in text.bytes().enumerate().skip(open) {
    if let Some(q) = quote {
      if escaped {
        escaped = false;
      } else if b == b'\\' {
        escaped = true;
      } else if b == q {
        quote = None;
      }
      continue;
    }
    match b {
      b'"' | b'\'' => quote = Some(b),
      b'(' => depth += 1,
      b')' => {
        depth -= 1;
        if depth == 0 {
          return i;
        }
      }
      _ => {}
    }
  }
  text.len()
}
