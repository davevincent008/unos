use super::*;

// ES2026 §13.1.1：名称用途和上下文限制。

#[test]
fn contextual_name_rules() {
  let sloppy = NameContext::default();
  let strict = NameContext {
    strict: true,
    ..sloppy
  };
  // The parser computes a Module context as strict code with `await` reserved.
  let module = NameContext {
    strict: true,
    await_reserved: true,
    ..sloppy
  };
  let await_context = NameContext {
    await_reserved: true,
    ..sloppy
  };
  let yield_context = NameContext {
    yield_reserved: true,
    ..sloppy
  };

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
  let context = NameContext {
    strict: true,
    await_reserved: true,
    yield_reserved: true,
  };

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
    assert_eq!(keyword_kind(name), None, "{name:?}");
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
