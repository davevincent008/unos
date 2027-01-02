use super::{Context, ParseError, ParseErrorKind, TokenKind};
use crate::ast::source_offset;
use bumpalo::collections::String as ArenaString;

/// 由同一份词表生成 [`keyword_kind`]、[`is_keyword_kind`] 和 lexer 用的 [`classify_word`]，几者不会不同步。
/// `contextual` 一节是上下文关键字（[`Contextual`]），lexer 查保留字的同一次 `match` 里顺带分类。
///
/// 为了性能：未转义标识符在 lexer 中查一次关键字，名称校验时再查一次，查表是标识符解析
/// 的热点。展开后的 `match` 让编译器先按长度分支，再把字节当整数与常量比较。本地 release
/// 基准中，单次查找从遍历表的约 27 ns 降到约 3 ns；解析 2 万条 `var a = b + c * d;` 时，
/// 普通名称和 Unicode 名称约快 40%，转义名称约快 26%。二分查找每步要调用一次 `memcmp`，
/// 分支也难预测，实测与线性遍历持平。`is_keyword_kind` 展开成 `matches!`，不再遍历表。
///
/// 词表按字节写：lexer 直接用已扫描的字节范围查表，不必先构造 `&str`。宏同时生成
/// [`MIN_KEYWORD_LEN`]，lexer 据此跳过过短名称的查表。
///
/// 注意事项：
/// - 增删关键字只改下面的 `reserved_words!` 调用（保留字放 `reserved`，上下文关键字放 `contextual`）；`TokenKind` 必须有同名变体，否则编译失败。
/// - 只放 ES2026 的 ReservedWord（§12.7.2）。`validate_name` 的兜底分支把表中的词都当作保留字，
///   只有 `await`、`yield` 由前面的分支按上下文处理。`async`、`of`、`get` 等可以当名字的词放进来
///   会被误判为保留字；`let`、`static` 等仅在严格模式下保留的词靠分支顺序才不出错，也不要放进来。
/// - 含转义的原文（如 `\u0069f`）须先解码再查，lexer 遇到转义直接产出 `Ident`。
/// - 词与 kind 的对应由 lexer 测试 `reserved_word_tokens_match_exact_spellings` 独立校验。
/// - 不要改回遍历表(迭代器)或者改用二分查找，性能不会比match好
macro_rules! reserved_words {
  (
    reserved { $($word:literal => $kind:ident),* $(,)? }
    contextual { $($context_word:literal => $context_kind:ident),* $(,)? }
  ) => {
    /// 查找关键字，`name` 须是不含转义的名称。
    pub(super) fn keyword_kind(name: &[u8]) -> Option<TokenKind> {
      Some(match name {
        $($word => TokenKind::$kind,)*
        _ => return None,
      })
    }

    /// `kind` 是否为关键字 token。
    fn is_keyword_kind(kind: TokenKind) -> bool {
      matches!(kind, $(TokenKind::$kind)|*)
    }

    /// 最短保留字的字节数。更短的名称一定不是保留字，也不是上下文关键字。
    pub(super) const MIN_KEYWORD_LEN: usize = {
      let lens = [$($word.len()),*];
      let mut min = usize::MAX;
      let mut i = 0;
      while i < lens.len() {
        if lens[i] < min {
          min = lens[i];
        }
        i += 1;
      }
      min
    };

    // lexer 对短于 `MIN_KEYWORD_LEN` 的名称跳过查表，上下文关键字不能更短。
    const _: () = {
      let lens = [$($context_word.len()),*];
      let mut i = 0;
      while i < lens.len() {
        assert!(lens[i] >= MIN_KEYWORD_LEN, "contextual keyword shorter than MIN_KEYWORD_LEN");
        i += 1;
      }
    };

    /// 上下文关键字：在 lexer 中仍是 [`TokenKind::Ident`]，只在特定语法位置有特殊含义
    /// （如 `async`、`of`、TypeScript 的 `interface`、`readonly`）。
    ///
    /// lexer 只给不含转义的拼写分类（`Token::contextual`），含转义的拼写（如 `\u0061sync`）
    /// 总是 [`Contextual::None`]，parser 因此不必逐处检查转义。是否按关键字处理仍由 parser 按位置决定。
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    #[repr(u8)]
    pub(super) enum Contextual {
      /// 不是上下文关键字，或者不是标识符 token。
      None,
      $($context_kind,)*
    }

    /// 不含转义的名称的 token 种类与上下文关键字分类，一次 `match` 同时查两张词表。
    ///
    /// lexer 的快路径用结果相同的 [`classify_short_word`]。
    pub(super) fn classify_word(name: &[u8]) -> (TokenKind, Contextual) {
      match name {
        $($word => (TokenKind::$kind, Contextual::None),)*
        $($context_word => (TokenKind::Ident, Contextual::$context_kind),)*
        _ => (TokenKind::Ident, Contextual::None),
      }
    }

    /// 全部保留字的拼写与种类。
    const RESERVED_WORDS: &[(&[u8], TokenKind)] = &[$(($word, TokenKind::$kind)),*];

    /// 全部上下文关键字的拼写与分类。
    pub(super) const CONTEXTUAL_WORDS: &[(&[u8], Contextual)] =
      &[$(($context_word, Contextual::$context_kind)),*];
  };
}

reserved_words! {
  reserved {
    b"await" => Await,
    b"break" => Break,
    b"case" => Case,
    b"catch" => Catch,
    b"class" => Class,
    b"const" => Const,
    b"continue" => Continue,
    b"debugger" => Debugger,
    b"default" => Default,
    b"delete" => Delete,
    b"do" => Do,
    b"else" => Else,
    b"enum" => Enum,
    b"export" => Export,
    b"extends" => Extends,
    b"false" => False,
    b"finally" => Finally,
    b"for" => For,
    b"function" => Function,
    b"if" => If,
    b"import" => Import,
    b"in" => In,
    b"instanceof" => Instanceof,
    b"new" => New,
    b"null" => Null,
    b"return" => Return,
    b"super" => Super,
    b"switch" => Switch,
    b"this" => This,
    b"throw" => Throw,
    b"true" => True,
    b"try" => Try,
    b"typeof" => Typeof,
    b"var" => Var,
    b"void" => Void,
    b"while" => While,
    b"with" => With,
    b"yield" => Yield,
  }
  // 只放 parser 实际按位置识别的词，以及 `validate_strict_name` 限制的全部词（后者使不在表中的
  // 名称不必校验）；新增时在这里加一行，再在使用处匹配 `Contextual`。
  contextual {
    b"abstract" => Abstract,
    b"arguments" => Arguments,
    b"as" => As,
    b"asserts" => Asserts,
    b"async" => Async,
    b"eval" => Eval,
    b"get" => Get,
    b"implements" => Implements,
    b"infer" => Infer,
    b"interface" => Interface,
    b"keyof" => Keyof,
    b"let" => Let,
    b"of" => Of,
    b"override" => Override,
    b"package" => Package,
    b"private" => Private,
    b"protected" => Protected,
    b"public" => Public,
    b"readonly" => Readonly,
    b"satisfies" => Satisfies,
    b"set" => Set,
    b"static" => Static,
    b"unique" => Unique,
    b"using" => Using,
  }
}

/// 最长的保留字或上下文关键字的字节数，更长的名称不必查表。
pub(super) const MAX_KEYWORD_LEN: usize = {
  let mut max = 0;
  let mut i = 0;
  while i < RESERVED_WORDS.len() {
    if RESERVED_WORDS[i].0.len() > max {
      max = RESERVED_WORDS[i].0.len();
    }
    i += 1;
  }
  let mut i = 0;
  while i < CONTEXTUAL_WORDS.len() {
    if CONTEXTUAL_WORDS[i].0.len() > max {
      max = CONTEXTUAL_WORDS[i].0.len();
    }
    i += 1;
  }
  max
};

/// [`SHORT_WORDS`] 收录的最长名称：能放进一个 `u64`。
pub(super) const SHORT_WORD_LEN: usize = 8;

/// [`SHORT_WORDS`] 的一项，空位的 `packed` 为 0。
#[derive(Clone, Copy)]
struct ShortWord {
  /// [`pack_short_word`] 的结果。
  packed: u64,
  kind: TokenKind,
  contextual: Contextual,
}

/// 把 `head` 的前 `len` 个字节（1 到 [`SHORT_WORD_LEN`]）左对齐放进 `u64`，低位补 0。名称中没有 NUL，
/// 所以不同的名称得到不同的值。
#[inline(always)]
const fn pack_short_word(head: [u8; SHORT_WORD_LEN], len: usize) -> u64 {
  // 移位量只取低 6 位：`-8 * len` 与 `64 - 8 * len` 相同，少一次减法
  u64::from_le_bytes(head) << (len.wrapping_mul(8).wrapping_neg() & 63)
}

/// [`SHORT_WORDS`] 的下标：乘积的高 7 位。
///
/// 乘数由随机搜索得到，词表中的词两两不冲突；增删词后如有冲突，[`SHORT_WORDS`] 在编译期报错，须另找
/// 一个奇数。
#[inline(always)]
const fn short_word_slot(packed: u64) -> usize {
  (packed.wrapping_mul(0x2dbc_1c91_7d87_0267) >> 57) as usize
}

/// 不超过 [`SHORT_WORD_LEN`] 个字节的保留字与上下文关键字的完美哈希表。
static SHORT_WORDS: [ShortWord; 128] = {
  const fn insert(table: &mut [ShortWord; 128], word: &[u8], kind: TokenKind, context: Contextual) {
    if word.len() > SHORT_WORD_LEN {
      return;
    }
    let mut head = [0; SHORT_WORD_LEN];
    let mut i = 0;
    while i < word.len() {
      head[i] = word[i];
      i += 1;
    }
    let packed = pack_short_word(head, word.len());
    let entry = &mut table[short_word_slot(packed)];
    assert!(entry.packed == 0, "hash collision: pick another multiplier");
    *entry = ShortWord {
      packed,
      kind,
      contextual: context,
    };
  }
  let mut table = [ShortWord {
    packed: 0,
    kind: TokenKind::Ident,
    contextual: Contextual::None,
  }; 128];
  let mut i = 0;
  while i < RESERVED_WORDS.len() {
    let (word, kind) = RESERVED_WORDS[i];
    insert(&mut table, word, kind, Contextual::None);
    i += 1;
  }
  let mut i = 0;
  while i < CONTEXTUAL_WORDS.len() {
    let (word, contextual) = CONTEXTUAL_WORDS[i];
    insert(&mut table, word, TokenKind::Ident, contextual);
    i += 1;
  }
  table
};

/// 与 [`classify_word`] 相同，名称是 `head` 的前 `len` 个字节（1 到 [`SHORT_WORD_LEN`]）。
///
/// `classify_word` 展开成按长度、按首字节的两级跳转再逐段比较；这里只做一次乘法、一次查表和一次
/// 比较，其中多数名称不是关键字，比较失败就结束。
#[inline(always)]
pub(super) fn classify_short_word(
  head: [u8; SHORT_WORD_LEN],
  len: usize,
) -> (TokenKind, Contextual) {
  let packed = pack_short_word(head, len);
  let entry = &SHORT_WORDS[short_word_slot(packed)];
  if entry.packed == packed {
    (entry.kind, entry.contextual)
  } else {
    (TokenKind::Ident, Contextual::None)
  }
}

pub(super) fn is_name_token(kind: TokenKind) -> bool {
  kind == TokenKind::Ident || is_keyword_kind(kind)
}

/// 当前字符是否可能是一个标识符的开头
///
/// 标识符支持 `\u0061` 这种  Unicode 转义序列
pub(super) fn can_start_identifier(ch: char) -> bool {
  // 比如："var \u0061 = 123;" 也是合法的，相当于 "var a = 123;"
  // 比如："var \u0030 = 123;" Uncaught SyntaxError: Invalid or unexpected token
  ch == '\\'
    // 首字符可以作为标识符开头,尝试识别成标识符
    || is_identifier_start(ch)
}

/// 能不能成为标识符的首字符
// lexer 逐字符调用；不加 inline 时是否内联取决于 codegen unit 的划分。
#[inline]
pub(super) fn is_identifier_start(ch: char) -> bool {
  // 美元符号 $ 或 _ 或 ASCII字符表
  if ch.is_ascii() {
    ch.is_ascii_alphabetic() || matches!(ch, '$' | '_')
  } else {
    // 某些unicode字符表，其实也包含了ascii，但是放在else中效率更高
    unicode_id_start::is_id_start(ch)
  }
}

/// 能不能成为标识符的一部分
// lexer 逐字符调用；不加 inline 时是否内联取决于 codegen unit 的划分。
#[inline]
pub(super) fn is_identifier_part(ch: char) -> bool {
  if ch.is_ascii() {
    ch.is_ascii_alphanumeric() || matches!(ch, '$' | '_')
  } else {
    // `U+200C` 零宽非连接符
    // `U+200D` 零宽连接符
    matches!(ch, '\u{200C}' | '\u{200D}') || unicode_id_start::is_id_continue(ch)
  }
}

/// cursor 指向反斜杠；成功后指向整个转义之后。
pub(super) fn read_unicode_escape(source: &str, cursor: &mut usize) -> Result<char, ParseError> {
  let start = *cursor;

  let bytes = source.as_bytes();

  debug_assert_eq!(bytes.get(start), Some(&b'\\'));

  let mut i = start + 1;
  if bytes.get(i) != Some(&b'u') {
    return Err(ParseError {
      offset: source_offset(i),
      kind: ParseErrorKind::ExpectedUnicodeEscape,
    });
  }

  i += 1;
  let mut value = 0_u32;

  // 读取 Unicode 转义中的十六进制数字，算出对应的码点数值，并把 i 移到转义结束的位置
  // \u{41}  → 0x41 → 65 → 'A'
  // \u0041  → 0x41 → 65 → 'A'
  // 已读过 \u
  //     │
  //     ├─ 下一个字节是 {
  //     │     跳过 {
  //     │     持续读取十六进制数字
  //     │     遇到 } 结束，要求至少有一个数字
  //     │
  //     └─ 下一个字节不是 {
  //           恰好读取四个十六进制数字
  if bytes.get(i) == Some(&b'{') {
    i += 1;
    let digits_start = i;

    loop {
      match bytes.get(i).copied() {
        // \u{41}  → i > digits_start，允许结束
        // \u{}    → i == digits_start，不允许结束
        Some(b'}') if i > digits_start => {
          i += 1;
          break;
        }
        // 遇到十六进制数字(0～9、a～f、A～F)
        Some(byte) if byte.is_ascii_hexdigit() => {
          // b'F' -> 15u32
          let digit = char::from(byte).to_digit(16).unwrap();

          // 数值超过 0x10FFFF（Unicode 码点的最大值）就报错。错误只在失败分支构造：成功路径上
          // 构造再丢弃的 `ParseError` 要调用 `ParseErrorKind` 的析构（变体含 `String`）。
          value = value * 16 + digit;
          if value > 0x10FFFF {
            return Err(ParseError {
              offset: source_offset(start),
              kind: ParseErrorKind::InvalidIdentifierCodePoint,
            });
          }

          i += 1;
        }
        _ => {
          // 兜底错误
          // \u{}     没有数字，结束符分支的守卫不成立
          // \u{4G}   G 不是十六进制数字
          // \u{41    到达输入末尾，get(i) 返回 None
          return Err(ParseError {
            offset: source_offset(start),
            kind: ParseErrorKind::InvalidBracedUnicodeEscape,
          });
        }
      }
    }
  } else {
    // 规则变成固定读取四位
    // 取从 i 开始的四个字节（不足四个就得到 None），要求全部是十六进制数字
    let Some(digits) = bytes
      .get(i..i + 4)
      .filter(|digits| digits.iter().all(u8::is_ascii_hexdigit))
    else {
      return Err(ParseError {
        offset: source_offset(i),
        kind: ParseErrorKind::InvalidFourDigitUnicodeEscape,
      });
    };

    for &byte in digits {
      value = value * 16 + char::from(byte).to_digit(16).unwrap();
    }

    i += 4;
  }

  // 把数值转换成 Rust 的 char，这里会拒绝 0xD800..=0xDFFF 这样的代理码点
  let Some(ch) = char::from_u32(value) else {
    return Err(ParseError {
      offset: source_offset(start),
      kind: ParseErrorKind::InvalidIdentifierCodePoint,
    });
  };

  *cursor = i;
  Ok(ch)
}

/// 含转义的标识符原文 `raw` 解码后是否等于 `word`，用于按解码值比较的少见位置
/// （如 TypeScript 的 `new.t\u0061rget`）。解码用临时 arena，只在冷路径调用。
#[cold]
pub(super) fn decoded_name_is(raw: &str, word: &str) -> bool {
  let arena = bumpalo::Bump::new();
  let mut out = ArenaString::new_in(&arena);
  decode_identifier_into(raw, &mut out);
  out == word
}

/// 把含转义的 IdentifierName 原文解码后追加到 `out`。
///
/// 只接收 lexer 已验证过的原文：转义在扫描 token 时已经校验，这里不会再失败。两个转义之间的
/// 原文按整段拷贝。
#[inline(never)]
pub(super) fn decode_identifier_into(raw: &str, out: &mut ArenaString<'_>) {
  let bytes = raw.as_bytes();
  let mut cursor = 0;
  while let Some(relative) = bytes[cursor..].iter().position(|&byte| byte == b'\\') {
    if relative > 0 {
      out.push_str(&raw[cursor..cursor + relative]);
    }
    cursor += relative;
    out
      .push(read_unicode_escape(raw, &mut cursor).expect("the lexer validated identifier escapes"));
  }
  if cursor < raw.len() {
    out.push_str(&raw[cursor..]);
  }
}

/// 标识符用途
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NameRole {
  /// 作为属性名(不需要检查保留字)
  IdentifierName,
  /// 声明运行时绑定，例如变量、函数名或参数。
  Binding,
  /// 声明只引入类型的名称，例如接口名。允许使用 `eval` 或 `arguments`。
  TypeBinding,
  /// 类型引用的名称。保留字也可以（tsc parser.go `parseEntityNameOfTypeReference` 的
  /// `allowReservedWords`），只有严格模式的保留词与模块顶层的 `await` 由 binder.go
  /// `checkContextualIdentifier` 拒绝。
  TypeReference,
  /// 引用一个变量(需要检查保留字)
  Reference,
}

/// 按当前位置的 [`Context`] 校验名称：严格模式、`[Await]`/Module 与 `[Yield]` 决定哪些词是保留字。
pub(super) fn validate_name(
  name: &str,
  role: NameRole,
  context: Context,
) -> Result<(), ParseErrorKind> {
  if role == NameRole::IdentifierName {
    return Ok(());
  }

  // TypeScript 的 ambient 上下文中，binder.go 的 `checkContextualIdentifier` 不检查严格模式的保留词与
  // `yield`，`checkStrictModeFunctionName`、参数的检查也跳过 `eval`、`arguments`；变量名的检查在
  // `variable_declarator` 中。
  let strict = context.only(Context::STRICT.with(Context::AMBIENT)) == Context::STRICT;
  let reserved = match name {
    // 类型不在 `[Await]` 中解析，`await` 只在模块顶层是保留字，见 [`Context::await_reserved_in_type`]。
    // ambient 上下文中 binder 也不检查 `await`；绑定名与类型引用又不会使 tsc 重新解析所在的语句
    // （见 `script_await` 模块），所以总是合法。其余用途的 `await` 在重新解析时不是标识符。
    "await"
      if context.contains(Context::AMBIENT)
        && matches!(role, NameRole::Binding | NameRole::TypeReference) =>
    {
      false
    }
    "await" if role == NameRole::TypeReference => context.await_reserved_in_type(),
    "await" => context.await_reserved(),
    "yield" => strict || context.contains(Context::YIELD),
    _ => role != NameRole::TypeReference && keyword_kind(name.as_bytes()).is_some(),
  };

  if reserved {
    return Err(ParseErrorKind::ReservedWordAsIdentifier);
  }

  if strict {
    return validate_strict_name(name, role).or_else(|kind| arguments_allowed(kind, context));
  }
  Ok(())
}

/// 按严格规则重新校验已在非严格规则下通过 [`validate_name`] 的绑定名：只需补上严格模式才有的限制，
/// 即 `yield`（§13.1.1）与 [`validate_strict_name`] 的各项。用于严格模式指令对函数名与参数的追溯校验。
pub(super) fn validate_strict_binding(name: &str) -> Result<(), ParseErrorKind> {
  if name == "yield" {
    return Err(ParseErrorKind::ReservedWordAsIdentifier);
  }
  validate_strict_name(name, NameRole::Binding)
}

/// 严格模式额外保留的词（ES2026 §13.1.1），以及绑定名不能是 `eval`、`arguments`。
///
/// 作 IdentifierReference 的 `arguments` 总是先报 [`ParseErrorKind::ArgumentsInClassInitializer`]，
/// 再由 [`arguments_allowed`] 在出错路径上按上下文放行：class 字段初始值与 static 块（ES2026
/// §15.7.1 ContainsArguments，class 代码总是严格）之外它是合法的引用。
///
/// 这里列出的词都必须在 `reserved_words!` 的 `contextual` 一节中：`Parser::identifier` 不校验
/// lexer 没有分类的名称。
fn validate_strict_name(name: &str, role: NameRole) -> Result<(), ParseErrorKind> {
  match name {
    "implements" | "interface" | "let" | "package" | "private" | "protected" | "public"
    | "static" => Err(ParseErrorKind::ReservedWordAsIdentifier),
    "eval" | "arguments" if role == NameRole::Binding => {
      Err(ParseErrorKind::RestrictedBindingIdentifier)
    }
    "arguments" if role == NameRole::Reference => Err(ParseErrorKind::ArgumentsInClassInitializer),
    _ => Ok(()),
  }
}

/// [`validate_strict_name`] 出错时调用：`arguments` 引用只在 [`Context::NO_ARGUMENTS`] 中是错误。
#[cold]
pub(super) fn arguments_allowed(
  kind: ParseErrorKind,
  context: Context,
) -> Result<(), ParseErrorKind> {
  if kind == ParseErrorKind::ArgumentsInClassInitializer && !context.contains(Context::NO_ARGUMENTS)
  {
    return Ok(());
  }
  Err(kind)
}

#[cfg(test)]
mod tests;
