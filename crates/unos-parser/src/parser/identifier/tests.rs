use super::*;

// ES2026 §13.1.1：名称用途和上下文限制。

#[test]
fn contextual_name_rules() {
  let sloppy = Context::default();
  let strict = sloppy.with(Context::STRICT);
  // JavaScript Module 的顶层：严格模式、`[Await]`，且 `await` 全文保留。
  let module = Context::STRICT.with(Context::AWAIT).with(Context::MODULE);
  let await_context = sloppy.with(Context::AWAIT);
  let yield_context = sloppy.with(Context::YIELD);

  for role in [NameRole::Binding, NameRole::Reference] {
    for (name, context, allowed) in [
      ("await", sloppy, true),
      ("await", strict, true),
      ("await", module, false),
      ("await", await_context, false),
      ("await", yield_context, true),
      ("yield", sloppy, true),
      ("yield", strict, false),
      ("yield", module, false),
      ("yield", yield_context, false),
      ("yield", await_context, true),
    ] {
      assert_eq!(
        validate_name(name, role, context).is_ok(),
        allowed,
        "{name} {context:?}"
      );
    }

    for name in [
      "implements",
      "interface",
      "let",
      "package",
      "private",
      "protected",
      "public",
      "static",
    ] {
      assert!(validate_name(name, role, sloppy).is_ok());
      assert!(validate_name(name, role, strict).is_err());
      assert!(validate_name(name, role, module).is_err());
    }

    for name in ["as", "async", "from", "get", "meta", "of", "set", "target"] {
      assert!(validate_name(name, role, module).is_ok());
    }
  }

  for name in ["eval", "arguments"] {
    assert!(validate_name(name, NameRole::Binding, sloppy).is_ok());

    for context in [strict, module] {
      assert_eq!(
        validate_name(name, NameRole::Binding, context),
        Err(ParseErrorKind::RestrictedBindingIdentifier)
      );

      assert!(validate_name(name, NameRole::Reference, context).is_ok());
    }
  }
}

#[test]
fn identifier_name_allows_reserved_property_names() {
  let context = Context::STRICT.with(Context::AWAIT).with(Context::YIELD);

  for raw in [
    "if",
    r"\u0069f",
    "null",
    r"aw\u0061it",
    "yield",
    "let",
    "eval",
  ] {
    let mut lexer = crate::parser::lexer::Lexer::new(raw);
    assert!(is_name_token(lexer.next().unwrap().kind));

    let arena = bumpalo::Bump::new();
    let mut name = ArenaString::new_in(&arena);
    decode_identifier_into(raw, &mut name);
    assert!(validate_name(&name, NameRole::IdentifierName, context).is_ok());
  }
}

// 词与 TokenKind 的对应由 lexer 测试 reserved_word_tokens_match_exact_spellings 独立校验。
#[test]
fn keyword_kind_rejects_near_misses() {
  for name in [
    "",
    "i",
    "inst",
    "instanceofx",
    "awai",
    "yields",
    "Await",
    "NULL",
    "let",
    "static",
    "变量",
  ] {
    assert_eq!(keyword_kind(name.as_bytes()), None, "{name:?}");
  }
}

#[test]
fn only_identifiers_and_keywords_are_name_tokens() {
  for kind in [
    TokenKind::Ident,
    TokenKind::Await,
    TokenKind::If,
    TokenKind::Null,
    TokenKind::Yield,
  ] {
    assert!(is_name_token(kind), "{kind:?}");
  }

  for kind in [
    TokenKind::String,
    TokenKind::Number,
    TokenKind::LParen,
    TokenKind::Semi,
    TokenKind::Plus,
    TokenKind::Eof,
  ] {
    assert!(!is_name_token(kind), "{kind:?}");
  }
}

/// `Parser::identifier` 不校验 lexer 没有分类的 `Ident`：它们在任何上下文、任何用途下都必须合法，
/// 有限制的名称都必须带分类。
#[test]
fn only_classified_names_have_restrictions() {
  let sloppy = Context::default();
  let contexts = [
    sloppy,
    sloppy.with(Context::STRICT),
    Context::STRICT.with(Context::AWAIT).with(Context::MODULE),
    Context::STRICT.with(Context::NO_ARGUMENTS),
    sloppy.with(Context::AWAIT),
    sloppy.with(Context::YIELD),
    sloppy.with(Context::STRICT).with(Context::YIELD),
  ];
  let roles = [
    NameRole::IdentifierName,
    NameRole::Binding,
    NameRole::TypeBinding,
    NameRole::Reference,
  ];
  let restricted = |name: &str| {
    contexts.iter().any(|&context| {
      roles
        .iter()
        .any(|&role| validate_name(name, role, context).is_err())
    })
  };
  for name in [
    "implements",
    "interface",
    "let",
    "package",
    "private",
    "protected",
    "public",
    "static",
    "eval",
    "arguments",
  ] {
    assert!(restricted(name), "{name}");
    let (kind, contextual) = classify_word(name.as_bytes());
    assert_eq!(kind, TokenKind::Ident, "{name}");
    assert_ne!(contextual, Contextual::None, "{name}");
  }
  for name in ["a", "type", "awaitx", "yields", "lets", "evals", "statics"] {
    assert!(!restricted(name), "{name}");
    assert_eq!(
      classify_word(name.as_bytes()),
      (TokenKind::Ident, Contextual::None),
      "{name}"
    );
  }
}

/// 完美哈希表与 [`classify_word`] 的 `match` 由同一份词表生成，对任何名称都须给出相同的结果。
#[test]
fn short_words_classify_like_the_full_match() {
  let check = |name: &[u8]| {
    // 名称之后的字节不能影响结果
    for after in [0, b' ', b'a', 0xFF] {
      let mut head = [after; SHORT_WORD_LEN];
      head[..name.len()].copy_from_slice(name);
      assert_eq!(
        classify_short_word(head, name.len()),
        classify_word(name),
        "{:?}",
        str::from_utf8(name)
      );
    }
  };
  let words = RESERVED_WORDS.iter().map(|(word, _)| *word);
  for word in words.chain(CONTEXTUAL_WORDS.iter().map(|(word, _)| *word)) {
    assert!(word.len() <= MAX_KEYWORD_LEN);
    for len in 1..=word.len().min(SHORT_WORD_LEN) {
      // 关键字本身、它的各个前缀，以及改动一个字节的拼写
      check(&word[..len]);
      for i in 0..len {
        let mut name = word[..len].to_vec();
        name[i] ^= 0x20;
        check(&name);
      }
    }
  }
}
