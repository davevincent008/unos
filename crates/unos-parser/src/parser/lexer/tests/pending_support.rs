use super::super::{Lexer, ParseErrorKind, UnsupportedSyntax};

#[test]
fn legacy_leading_zero_literals() {
  // ES2026 §12.9.3 LegacyOctalIntegerLiteral / NonOctalDecimalIntegerLiteral: valid only in
  // non-strict code (§12.9.3.1).
  // The lexer has no mode option yet; retain its current rejection explicitly.
  for (source, expected_offset) in [("00", 1), ("0123", 1), ("08", 1), (" 0123", 2)] {
    let error = Lexer::new(source).next().unwrap_err();
    assert_eq!(error.offset, expected_offset, "{source:?}");
    assert_eq!(
      error.kind,
      ParseErrorKind::Unsupported(UnsupportedSyntax::LeadingZeroLiteral),
      "{source:?}"
    );
  }
}
