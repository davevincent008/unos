//! 变异：把源码粗切成词，再删除、替换、拼接或大量重复其中几段。

use std::iter::repeat_n;
use std::sync::LazyLock;

/// 变异结果的字节数上限。
///
/// 要足够大，让每次重复只占几字节的长链也能耗尽线程栈；也要足够小，不让单例的用时与内存过高。
pub const MAX_LEN: usize = 256 * 1024;

/// 长链的重复次数。小的用来产生语法错误，大的用来暴露随长度递归的代码。
const CHAIN_TIMES: &[usize] = &[2, 8, 300, 4_000, 100_000];
/// 嵌套的层数：在默认上限 256 两侧，以及远超上限。
const NEST_TIMES: &[usize] = &[2, 40, 250, 256, 260, 2_000, 20_000];

/// 用来替换和插入的词，以空白分隔：关键字、标点，以及字面量、名称、转义中各有专门处理的写法。
const WORDS: &str = r##"
  abstract accessor any as asserts async await break case catch class const constructor continue
  debugger declare default defer delete do else enum export extends false finally for from function
  get global if implements import in infer instanceof interface intrinsic is keyof let module
  namespace never new null of out override package private protected public readonly require return
  satisfies set source static super switch symbol target this throw true try type typeof undefined
  unique using var void while with yield eval arguments meta

  ( ) [ ] { } < > , ; : . ? ! = + - * / % & | ^ ~ @ # ` ' " \ => ... ?. ?? ??= ** **= && || &&= ||=
  == === != !== <= >= << >> >>> >>= >>>= ++ -- += /= </ /> <> </> ${ -? +? // /* */ <!-- --> #!

  a _ $ é 𠮷 \u0061 \u{61} \u{110000} \uD800 l\u0065t \u0061wait #x #constructor &amp; &#x110000;
  0 1 0x 0b2 08 010 1n 1_0 1__0 1e 1e999 .5 '\uD800' "\u{D83D}\uDE00" '\8' `${0}` `\u`
  /a/ /[/]/v /(?<a>.)\k<a>/u /(?i:a)/ /[\p{L}--[a]]/v
"##;

/// 含空白的词，以及空白与不可见字符。
const PHRASES: &[&str] = &[
  "\"use strict\"",
  " ",
  "\n",
  "\r\n",
  "\r",
  "\t",
  "\0",
  "\u{a0}",
  "\u{200d}",
  "\u{2028}",
  "\u{2029}",
  "\u{feff}",
];

static DICTIONARY: LazyLock<Vec<&str>> = LazyLock::new(|| {
  let words = WORDS.split_ascii_whitespace();
  words.chain(PHRASES.iter().copied()).collect()
});

/// splitmix64。同一个种子在任何平台上得到同一串数。
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
  /// 一次运行中第 `case` 个用例的随机数，只取决于两个参数。
  pub fn for_case(seed: u64, case: u64) -> Self {
    let mut rng = Self(seed);
    Self(rng.next() ^ case)
  }

  fn next(&mut self) -> u64 {
    self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = self.0;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
  }

  /// `0..limit` 中的一个数；`limit` 为 0 时返回 0。
  pub fn below(&mut self, limit: usize) -> usize {
    let limit = limit.max(1) as u64;
    usize::try_from(self.next() % limit).expect("a value below a usize fits usize")
  }

  /// 以 `1 / n` 的概率返回真。
  pub fn one_in(&mut self, n: usize) -> bool {
    self.below(n) == 0
  }

  /// `items` 中的一项；`items` 不能为空。
  pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
    &items[self.below(items.len())]
  }
}

/// 不大于 `at` 的最近一个字符边界。
pub fn floor_boundary(text: &str, at: usize) -> usize {
  (0..=at.min(text.len()))
    .rev()
    .find(|&at| text.is_char_boundary(at))
    .unwrap_or(0)
}

fn is_word(c: char) -> bool {
  c.is_alphanumeric() || c == '_' || c == '$'
}

/// 粗切词：连续的标识符字符、连续的空白各为一个词，其余每个字符一个词。连起来就是原文。
pub fn tokenize(text: &str) -> Vec<&str> {
  #[derive(PartialEq, Eq)]
  enum Class {
    Word,
    Space,
    Other,
  }
  let class = |c: char| {
    if is_word(c) {
      Class::Word
    } else if c.is_whitespace() {
      Class::Space
    } else {
      Class::Other
    }
  };
  let mut tokens = Vec::new();
  let mut start = 0;
  let mut previous = None;
  for (at, c) in text.char_indices() {
    let current = class(c);
    if at > start && (current == Class::Other || previous.as_ref() != Some(&current)) {
      tokens.push(&text[start..at]);
      start = at;
    }
    previous = Some(current);
  }
  if start < text.len() {
    tokens.push(&text[start..]);
  }
  tokens
}

/// 变异 `source`；`donor` 是另一个文件，提供拼入的片段。结果不超过 [`MAX_LEN`] 字节。
pub fn mutate(rng: &mut Rng, source: &str, donor: &str) -> String {
  let mut tokens = tokenize(source);
  let donor = tokenize(donor);
  // 改动越少越可能仍是合法源码，接受之后的各个步骤才走得到
  let edits = if rng.one_in(2) { 1 } else { 1 + rng.below(4) };
  match rng.below(8) {
    0 => repeat_chain(rng, &mut tokens),
    1 => repeat_nesting(rng, &mut tokens),
    2 => {
      edit(rng, &mut tokens, &donor);
      repeat_chain(rng, &mut tokens);
    }
    3 => {
      edit(rng, &mut tokens, &donor);
      repeat_nesting(rng, &mut tokens);
    }
    _ => (0..edits).for_each(|_| edit(rng, &mut tokens, &donor)),
  }
  let mut out = tokens.concat();
  let end = if rng.one_in(16) {
    rng.below(out.len())
  } else {
    MAX_LEN
  };
  out.truncate(floor_boundary(&out, end));
  out
}

/// 一段连续的词，长度多为几个，偶尔较长。
fn range(rng: &mut Rng, len: usize) -> std::ops::Range<usize> {
  let start = rng.below(len);
  let longest = if rng.one_in(4) { 64 } else { 4 };
  let end = (start + 1 + rng.below(longest)).min(len);
  start.min(end)..end
}

/// 一处小改动。
fn edit<'a>(rng: &mut Rng, tokens: &mut Vec<&'a str>, donor: &[&'a str]) {
  let at = range(rng, tokens.len());
  match rng.below(6) {
    0 => {
      tokens.drain(at);
    }
    1 => {
      let copy = tokens[at.clone()].to_vec();
      tokens.splice(at.start..at.start, copy);
    }
    2 => {
      let moved: Vec<&str> = tokens.drain(at).collect();
      let to = rng.below(tokens.len() + 1);
      tokens.splice(to..to, moved);
    }
    3 => {
      tokens.splice(at, [*rng.pick(&DICTIONARY)]);
    }
    4 => {
      tokens.insert(at.start, rng.pick(&DICTIONARY));
    }
    _ => {
      let from = range(rng, donor.len());
      tokens.splice(at.start..at.start, donor[from].iter().copied());
    }
  }
}

/// 在长度上限内最多能重复的次数。
fn affordable(tokens: &[&str], unit: usize, times: usize) -> usize {
  let used: usize = tokens.iter().map(|token| token.len()).sum();
  times.min(MAX_LEN.saturating_sub(used) / unit.max(1))
}

/// 把一小段重复成长链，例如 `a.b.b.b…`。一半的情况下对它的每一处出现都这样做，使首尾标签这类成对的
/// 写法保持一致。
fn repeat_chain(rng: &mut Rng, tokens: &mut Vec<&str>) {
  if tokens.is_empty() {
    return;
  }
  // 能接连重复的写法多从标点开始，例如 `.b`、`, a`、`| T`
  let from = rng.below(tokens.len());
  let is_punctuation = |token: &str| !token.starts_with(|c: char| is_word(c) || c.is_whitespace());
  let start = (from..tokens.len())
    .find(|&at| is_punctuation(tokens[at]))
    .filter(|_| !rng.one_in(4))
    .unwrap_or(from);
  let end = (start + 1 + rng.below(6)).min(tokens.len());
  let unit = tokens[start..end].to_vec();
  let everywhere = rng.one_in(2);
  let mut places = Vec::new();
  let mut at = 0;
  while at + unit.len() <= tokens.len() {
    if at == start || (everywhere && tokens[at..].starts_with(&unit)) {
      places.push(at);
      at += unit.len();
    } else {
      at += 1;
    }
  }
  let bytes: usize = unit.iter().map(|token| token.len()).sum();
  let times = affordable(tokens, bytes * places.len(), *rng.pick(CHAIN_TIMES));
  let mut out = Vec::with_capacity(tokens.len() + unit.len() * places.len() * times);
  let mut copied = 0;
  for place in places {
    out.extend_from_slice(&tokens[copied..place]);
    out.extend(repeat_n(&unit, times).flatten());
    copied = place;
  }
  out.extend_from_slice(&tokens[copied..]);
  *tokens = out;
}

/// `open` 处的括号所配对的位置。
fn matching(tokens: &[&str], open: usize) -> Option<usize> {
  let close = match tokens[open] {
    "(" => ")",
    "[" => "]",
    "{" => "}",
    "<" => ">",
    "`" => return (open + 1..tokens.len()).find(|&at| tokens[at] == "`"),
    _ => return None,
  };
  let mut depth = 0_usize;
  (open..tokens.len()).find(|&at| {
    if tokens[at] == tokens[open] {
      depth += 1;
    } else if tokens[at] == close {
      depth -= 1;
    }
    depth == 0
  })
}

/// 选一对括号，连同前后几个词各自重复，得到深层嵌套，例如 `f(g(g(g(x))))`。
fn repeat_nesting(rng: &mut Rng, tokens: &mut Vec<&str>) {
  let from = rng.below(tokens.len());
  let Some((open, close)) =
    (from..tokens.len()).find_map(|open| Some((open, matching(tokens, open)?)))
  else {
    return;
  };
  let start = open - rng.below(8).min(open);
  let end = (close + 1 + rng.below(4)).min(tokens.len());
  let bytes: usize = tokens[start..=open]
    .iter()
    .chain(&tokens[close..end])
    .map(|token| token.len())
    .sum();
  let times = affordable(tokens, bytes, *rng.pick(NEST_TIMES));
  let mut out = Vec::with_capacity(tokens.len() + (open + 1 - start + end - close) * times);
  out.extend_from_slice(&tokens[..start]);
  out.extend(repeat_n(&tokens[start..=open], times).flatten());
  out.extend_from_slice(&tokens[start..end]);
  out.extend(repeat_n(&tokens[close..end], times).flatten());
  out.extend_from_slice(&tokens[end..]);
  *tokens = out;
}
