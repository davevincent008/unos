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
        Err(ParseErrorKind::RestrictedBindingIdentifier {
          name: name.to_owned(),
        })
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

/// `validate_unescaped_ident` 省去关键字查表，对 lexer 会产出 `Ident` 的名称（不在关键字表中）
/// 必须与 `validate_name` 给出完全相同的结果。
#[test]
fn unescaped_ident_validation_matches_validate_name() {
  let sloppy = Context::default();
  let contexts = [
    sloppy,
    sloppy.with(Context::STRICT),
    Context::STRICT.with(Context::AWAIT).with(Context::MODULE),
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
  let names = [
    "a",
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
    "as",
    "async",
    "of",
    "get",
    "set",
    "type",
    "awaitx",
    "yields",
    "lets",
    "evals",
  ];
  for name in names {
    assert_eq!(
      keyword_kind(name.as_bytes()),
      None,
      "{name} is a keyword token"
    );
    for context in contexts {
      for role in roles {
        // `arguments` 引用的放行由调用方在出错路径上做（见 `validate_unescaped_ident`）。
        assert_eq!(
          validate_unescaped_ident(|| name, role, context)
            .or_else(|kind| super::arguments_allowed(kind, context)),
          validate_name(name, role, context),
          "{name} {role:?} {context:?}"
        );
      }
    }
  }
}
