use super::super::{Lexer, ParseErrorKind, UnsupportedSyntax};

#[test]
fn annex_b_leading_zero_literals() {
  // Stage 19: these are valid only in the applicable non-strict Annex B mode.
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
