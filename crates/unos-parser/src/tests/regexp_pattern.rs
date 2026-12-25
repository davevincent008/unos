//! 正则 pattern 的语法与早期错误（ES2026 §22.2.1、§22.2.1.1；非 Unicode 模式按 Annex B.1.2）。
//!
//! 用例都是以正则字面量开头的表达式语句，诊断位置是字面量内的字节偏移。JS 模式只依据 ECMA-262；
//! TS 模式的 pattern 诊断来自 checker 的 `checkGrammarRegularExpressionLiteral`（TypeScript main
//! `23091b54` 的 `tsc/internal/checker/grammarchecks.go`），它运行 `tsc/internal/scanner/regexp.go`
//! 的 `regExpParser`（`annexB: true`）。两者在非 Unicode 模式下的差异集中在
//! [`typescript_rejects_annex_b_escapes`]，其余用例两种模式相同。

use crate::{Language, ParseErrorKind, ParseOptions, RegExpError, parse_with_options};
use bumpalo::Bump;

fn parse(language: Language, literal: &str) -> Result<(), crate::ParseError> {
  let arena = Bump::new();
  let source = format!("{literal};");
  let options = ParseOptions {
    language,
    ..ParseOptions::default()
  };
  parse_with_options(&source, &arena, options).map(drop)
}

/// 两种模式都接受。
fn accepts(literals: &[&str]) {
  for literal in literals {
    for language in [Language::JavaScript, Language::TypeScript] {
      if let Err(error) = parse(language, literal) {
        panic!(
          "{language:?} rejects {literal}: {:?} @{}",
          error.kind, error.offset as usize
        );
      }
    }
  }
}

/// 只在 `language` 中按 `(偏移, 种类)` 拒绝。
fn rejects_in(language: Language, cases: &[(&str, usize, RegExpError)]) {
  for &(literal, offset, error) in cases {
    let result = parse(language, literal);
    let Err(actual) = result else {
      panic!("{language:?} accepts {literal}");
    };
    assert_eq!(
      (actual.offset as usize, &actual.kind),
      (offset, &ParseErrorKind::InvalidRegExp(error)),
      "{language:?} {literal}"
    );
    assert!(actual.kind.is_syntax_error());
  }
}

/// 两种模式都按 `(偏移, 种类)` 拒绝。
fn rejects(cases: &[(&str, usize, RegExpError)]) {
  rejects_in(Language::JavaScript, cases);
  rejects_in(Language::TypeScript, cases);
}

#[test]
fn terms_and_quantifiers() {
  // §22.2.1 Term；量词的数值按任意精度比较。§22.2.1 Pattern 是 §22.2.1 Disjunction，由 `|` 分隔的
  // §22.2.1 Alternative 组成（可以为空）；§22.2.1 Assertion 是 `^`、`$`、`\b`、`\B` 与四种环视；
  // §22.2.1 Quantifier 是 §22.2.1 QuantifierPrefix 加可选的 `?`。Unicode 模式的用例按 §22.2.1 Atom
  // 解析（非 Unicode 模式由 Annex B.1.2 ExtendedAtom 替换）：§22.2.1 PatternCharacter 是除
  // §22.2.1 SyntaxCharacter 以外的字符，`.`、分组与字符类也是 Atom。
  accepts(&[
    "/a*b+c?d*?e+?f??/",
    "/a{2}b{2,}c{2,3}d{2,3}?/u",
    "/a{1,1}/",
    "/a{0099999999999999999999,99999999999999999999999}/u",
    "/^a$|\\bb\\B/",
    "/(?:a|b)*(c)+/",
    "/(?<=a)b(?<!c)d/u",
    "/(?=a)b(?!c)d/v",
    "/[]|[^]/",
    "/./su",
    "/a|/",
    "/|/",
  ]);
  // tsc：TS1506、TS1507、TS1508。
  use RegExpError as E;
  rejects(&[
    ("/?/", 1, E::NothingToRepeat),
    ("/a|*/", 3, E::NothingToRepeat),
    ("/a**/", 3, E::NothingToRepeat),
    ("/a*??/", 4, E::NothingToRepeat),
    ("/^*/", 2, E::NothingToRepeat),
    ("/\\b+/", 3, E::NothingToRepeat),
    ("/(?<=a)?/", 7, E::NothingToRepeat),
    ("/(?=a)+/u", 6, E::NothingToRepeat),
    // §22.2.1.1 EE#3：`{m,n}` 中 m 大于 n。
    ("/a{2,1}/", 3, E::QuantifierOutOfOrder),
    (
      "/a{100000000000000000001,100000000000000000000}/u",
      3,
      E::QuantifierOutOfOrder,
    ),
    ("/(a/", 3, E::ExpectedCharacter { character: ')' }),
    ("/a)/", 2, E::UnexpectedCharacter { character: ')' }),
  ]);
}

#[test]
fn annex_b_extended_atoms() {
  // Annex B.1.2：非 Unicode 模式的 ExtendedAtom、ExtendedPatternCharacter、QuantifiableAssertion，
  // 以及不成为量词的 `{`。Unicode 模式按 §22.2.1 拒绝同样的输入。非 Unicode 模式的 §B.1.2 Term 是
  // §B.1.2 Assertion（`^`、`$`、`\b`、`\B`、后行断言）、可加量词的 §B.1.2 QuantifiableAssertion
  // （先行断言）或 §B.1.2 ExtendedAtom；ExtendedAtom 包括 §B.1.2 ExtendedPatternCharacter
  // （`]`、`{`、`}`）、`\` [lookahead = c] 与 `\` §B.1.2 AtomEscape。AtomEscape 的
  // §B.1.2 CharacterEscape 中，§B.1.2 IdentityEscape 是 §B.1.2 SourceCharacterIdentityEscape
  // （除 `c` 外的任意字符，含名称分组时再除去 `k`）。
  accepts(&[
    "/^a$\\b\\B(?<=a)(?<!b)/",
    "/]/",
    "/}/",
    "/{/",
    "/a{/",
    "/a{1/",
    "/a{1,/",
    "/a{,5}/",
    "/x{a}/",
    "/(?=a)*/",
    "/(?!a){2}/",
    "/\\c/",
    "/\\c1/",
    "/\\a\\e\\-/",
  ]);
  // 超出分组数的 `\8`、`\9` 是 IdentityEscape；tsc 当作反向引用拒绝（见
  // typescript_rejects_annex_b_escapes）。
  accepts_in_javascript("/\\8\\9/");
  use RegExpError as E;
  // §B.1.2.1 EE#1：§B.1.2 InvalidBracedQuantifier 作为 ExtendedAtom 是早期错误。
  rejects(&[
    ("/{1}/", 1, E::NothingToRepeat),
    ("/a|{1,}/", 3, E::NothingToRepeat),
    ("/^{1,2}/", 2, E::NothingToRepeat),
    ("/]/u", 1, E::UnexpectedCharacter { character: ']' }),
    ("/}/u", 1, E::UnexpectedCharacter { character: '}' }),
    ("/a{/u", 2, E::UnexpectedCharacter { character: '{' }),
    ("/\\c/u", 1, E::InvalidControlEscape),
    ("/\\-/u", 1, E::InvalidEscape),
    ("/\\a/v", 1, E::InvalidEscape),
    ("/\\8/u", 2, E::BackreferenceOutOfRange),
  ]);
}

#[test]
fn character_escapes() {
  // §22.2.1 CharacterEscape；Unicode 模式只接受 SyntaxCharacter 与 `/` 的 §22.2.1 IdentityEscape。
  // `\` 之后是 §22.2.1 AtomEscape：§22.2.1 ControlEscape（`\f\n\r\t\v`）、`\c` 控制字母、`\0`、`\x`、
  // §22.2.1 RegExpUnicodeEscapeSequence（`\u{…}`、§22.2.1 HexLeadSurrogate 加 §22.2.1 HexTrailSurrogate
  // 的代理对、§22.2.1 HexNonSurrogate 如 `\u0041`）与 §22.2.1 CharacterClassEscape（`\d\D\s\S\w\W`）。
  accepts(&[
    "/\\d\\D\\s\\S\\w\\W/u",
    "/\\f\\n\\r\\t\\v\\cA\\cz\\0\\x41\\u0041/",
    "/\\^\\$\\\\\\.\\*\\+\\?\\(\\)\\[\\]\\{\\}\\|\\//u",
    "/\\u{1F600}\\u{0}\\u{10FFFF}/u",
    "/\\uD83D\\uDE00/u",
    "/\\uD83D/u",
  ]);
  // Annex B.1.2：不完整的 `\x`、`\u` 是 IdentityEscape（TS 拒绝，见 typescript_rejects_annex_b_escapes）。
  accepts_in_javascript("/\\x4/");
  accepts_in_javascript("/\\u12/");
  // tsc：TS1125、TS1198、TS1199、TS1487、TS1510、TS1535。
  use RegExpError as E;
  rejects(&[
    ("/\\x4/u", 3, E::HexDigitExpected),
    ("/\\u12/u", 3, E::HexDigitExpected),
    ("/\\u{110000}/u", 4, E::UnicodeEscapeOutOfRange),
    ("/\\u{}/u", 4, E::HexDigitExpected),
    ("/\\u{41/u", 6, E::UnterminatedUnicodeEscape),
    ("/\\00/u", 1, E::OctalEscape),
    ("/\\k/u", 1, E::InvalidNamedReference),
    ("/\\q/v", 1, E::InvalidEscape),
  ]);
}

#[test]
fn backreferences() {
  // §22.2.1 DecimalEscape；§22.2.1.1 EE#10：Unicode 模式的 DecimalEscape 不能超过捕获分组数，
  // 分组可以在引用之后。
  accepts(&[
    "/(a)\\1/u",
    "/\\1(a)/u",
    "/(?<n>a)(b)\\2/u",
    "/(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)\\10/u",
  ]);
  // tsc：TS1533，没有任何分组时 TS1534。
  use RegExpError as E;
  rejects(&[
    ("/(a)\\2/u", 5, E::BackreferenceOutOfRange),
    ("/(?:a)\\1/u", 7, E::BackreferenceOutOfRange),
    ("/(a)\\99999999999999/u", 5, E::BackreferenceOutOfRange),
  ]);
}

#[test]
fn named_groups_and_references() {
  // §22.2.1 GroupSpecifier、`\k` GroupName；§22.2.3.4 ParsePattern：非 Unicode 模式只有 pattern 含
  // GroupName 时才按 [+NamedCaptureGroups] 解析，否则 `\k` 是 IdentityEscape。
  // §22.2.1 GroupName 是 `<` §22.2.1 RegExpIdentifierName `>`，由 §22.2.1 RegExpIdentifierStart 与
  // §22.2.1 RegExpIdentifierPart 组成：字符本身、`\` RegExpUnicodeEscapeSequence，或非 Unicode 模式中
  // 字面星芒字符的 §22.2.1 UnicodeLeadSurrogate 加 §22.2.1 UnicodeTrailSurrogate。
  accepts(&[
    "/(?<𝓑>x)\\k<𝓑>/",
    "/(?<a>x)\\k<a>/",
    "/\\k<a>(?<a>x)/",
    "/(?<$>x)(?<_1>y)(?<π>z)/u",
    "/(?<\\u0061>x)\\k<a>/",
    "/(?<\\u{1d4d1}>x)\\k<𝓑>/u",
    "/(?<\\ud835\\udcd1>x)\\k<𝓑>/",
    "/(?<a\\u200c>x)/",
    "/\\k/",
    "/[\\k]/",
  ]);
  accepts_in_javascript("/\\k<a/");
  // tsc：TS1510、TS1514、TS1532。
  use RegExpError as E;
  rejects(&[
    ("/(?<>x)/", 4, E::GroupNameExpected),
    ("/(?<1>x)/", 4, E::GroupNameExpected),
    ("/(?<a-b>x)/", 5, E::ExpectedCharacter { character: '>' }),
    ("/(?<a/", 5, E::ExpectedCharacter { character: '>' }),
    // §22.2.1.1 EE#15、§22.2.1.1 EE#17：转义值不是 IdentifierStartChar / IdentifierPartChar；
    // §22.2.1.1 EE#16、§22.2.1.1 EE#18：非 Unicode 模式的字面代理对不是 ID_Start / ID_Continue。
    ("/(?<\\u0030>x)/", 4, E::GroupNameExpected),
    (
      "/(?<a\\u002D>x)/",
      5,
      E::ExpectedCharacter { character: '>' },
    ),
    ("/(?<😀>x)/", 4, E::GroupNameExpected),
    ("/(?<a😀>x)/", 5, E::ExpectedCharacter { character: '>' }),
    ("/(?<\\ud835>x)/u", 4, E::GroupNameExpected),
    // §22.2.1.1 EE#9：`\k<…>` 没有同名分组。
    ("/(?<a>x)\\k<b>/", 11, E::UnknownGroupName),
    ("/(?<a>x)\\k/", 8, E::InvalidNamedReference),
    ("/(?<a>x)[\\k]/", 9, E::InvalidNamedReference),
    (
      "/(?<a>x)\\k<a/",
      12,
      E::ExpectedCharacter { character: '>' },
    ),
    ("/\\k<a>/u", 4, E::UnknownGroupName),
  ]);
}

#[test]
fn duplicate_named_groups() {
  // §22.2.1.1 EE#2 与 MightBothParticipate（ES2025 duplicate named groups）：同名分组必须位于同一个
  // Disjunction 的不同 Alternative 中。名称按解码后的值比较。
  accepts(&[
    "/(?<a>x)|(?<a>y)/",
    "/(?:(?<a>x)|(?<a>y))\\k<a>/",
    "/(?:(?<a>x)|(?<a>y))|(?<a>z)/u",
    "/((?<a>x)|(?<b>y))|(?<a>z)(?<b>w)/",
    "/(?<a>x)|(?<\\u0061>y)/",
  ]);
  // tsc：TS1515。
  use RegExpError as E;
  rejects(&[
    ("/(?<a>x)(?<a>y)/", 11, E::DuplicateGroupName),
    ("/(?<a>x)(?:(?<a>y)|z)/", 14, E::DuplicateGroupName),
    ("/(?:(?<a>x)|y)(?<a>z)/", 17, E::DuplicateGroupName),
    ("/(?<a>(?<a>x))/", 9, E::DuplicateGroupName),
    ("/(?<a>x)(?<\\u0061>y)/u", 11, E::DuplicateGroupName),
    ("/(?:(?<a>x)|(?<a>y))(?<a>z)/", 23, E::DuplicateGroupName),
  ]);
}

#[test]
fn modifiers() {
  // §22.2.1 `(?` RegularExpressionModifiers (`-` RegularExpressionModifiers)? `:`（ES2025）：
  // §22.2.1 RegularExpressionModifiers 是零个或多个 §22.2.1 RegularExpressionModifier（`i`、`m`、`s`）。
  // 早期错误：§22.2.1.1 EE#4 单段重复；§22.2.1.1 EE#5 两段皆空；§22.2.1.1 EE#6 第一段重复；
  // §22.2.1.1 EE#7 第二段重复；§22.2.1.1 EE#8 两段相交。
  accepts(&["/(?i:a)(?ms:b)(?-i:c)(?i-ms:d)(?:e)/", "/(?ims-:a)/u"]);
  // tsc：TS1500、TS1504，以及 `g` 这样不能在分组中切换的标志 TS1509。
  use RegExpError as E;
  rejects(&[
    ("/(?ii:a)/", 4, E::DuplicateModifier),
    ("/(?i-i:a)/", 5, E::DuplicateModifier),
    ("/(?ii-m:a)/", 4, E::DuplicateModifier),
    ("/(?i-mm:a)/", 6, E::DuplicateModifier),
    ("/(?-:a)/", 3, E::EmptyModifiers),
    ("/(?g:a)/", 3, E::InvalidModifier),
    ("/(?i)/", 4, E::ExpectedCharacter { character: ':' }),
    ("/(?)/", 3, E::ExpectedCharacter { character: ':' }),
  ]);
}

#[test]
fn class_ranges() {
  // §22.2.1 ClassRanges 与 §22.2.1.1 的范围早期错误；非 Unicode 模式按 UTF-16 码元比较，
  // Annex B.1.2.1 允许类转义作端点、§B.1.2 ClassControlLetter（`\c1`、`\c_` 是 §B.1.2 ClassEscape，
  // `[\c]` 中的 `\` [lookahead = c] 是 §B.1.2 ClassAtomNoDash）。第一个范围
  // （NonemptyClassRanges）对应 §B.1.2.1 EE#2 与 §B.1.2.1 EE#3，其后的范围
  // （NonemptyClassRangesNoDash）对应 §B.1.2.1 EE#4 与 §B.1.2.1 EE#5：类转义作端点只在
  // UnicodeMode 中是错误，乱序范围在两种模式中都是错误。Unicode 模式即 §22.2.1.1 EE#11、
  // §22.2.1.1 EE#12、§22.2.1.1 EE#13 与 §22.2.1.1 EE#14。§22.2.1 CharacterClass 包含 §22.2.1 ClassContents，其中
  // §22.2.1 NonemptyClassRanges 与 §22.2.1 NonemptyClassRangesNoDash 由 §22.2.1 ClassAtom、
  // §22.2.1 ClassAtomNoDash 组成；`\b`、`\-` 是 Unicode 模式的 §22.2.1 ClassEscape。
  accepts(&[
    "/[a-z0-9_-]/",
    "/[-a]/",
    "/[a-]/",
    "/[--a]/",
    "/[\\d-a]/",
    "/[a-\\w]/",
    "/[x\\d-a]/",
    "/[xa-\\w]/",
    "/[\\c1\\c_]/",
    "/[\\c]/",
    "/[\\b\\-]/u",
    "/[😀-😂]/u",
    "/[\\u{1F600}-\\u{1F602}]/u",
    "/[\\uD83D\\uDE00-\\uD83D\\uDE02]/u",
    "/[a-😀]/",
  ]);
  // LegacyOctalEscapeSequence（TS 拒绝，见 typescript_rejects_annex_b_escapes）。
  accepts_in_javascript("/[\\1-\\7]/");
  // tsc：TS1512、TS1516、TS1517、TS1536。
  use RegExpError as E;
  rejects(&[
    ("/[b-a]/", 2, E::ClassRangeOutOfOrder),
    ("/[\\x62-\\x61]/u", 2, E::ClassRangeOutOfOrder),
    // 非 Unicode 模式中星芒字符是两个码元：后尾代理 0xDE00 到前导代理 0xD83D 是乱序范围。
    ("/[😀-😂]/", 2, E::ClassRangeOutOfOrder),
    // `\` [lookahead = c] 是字符 `\`，`c-a` 构成乱序范围。
    ("/[\\c-a]/", 3, E::ClassRangeOutOfOrder),
    ("/[\\d-a]/u", 2, E::ClassRangeBoundedByClass),
    ("/[a-\\s]/u", 2, E::ClassRangeBoundedByClass),
    ("/[x\\d-a]/u", 3, E::ClassRangeBoundedByClass),
    ("/[xa-\\s]/u", 3, E::ClassRangeBoundedByClass),
    ("/[xb-a]/", 3, E::ClassRangeOutOfOrder),
    ("/[\\1]/u", 2, E::ClassDecimalEscape),
    ("/[\\c1]/u", 2, E::InvalidControlEscape),
  ]);
}

#[test]
fn unicode_sets_mode() {
  // §22.2.1 ClassSetExpression（v 模式）：并集、交集、差集与嵌套类，`\q{…}`，保留双标点，
  // MayContainStrings 早期错误。§22.2.1 ClassUnion、§22.2.1 ClassIntersection、§22.2.1 ClassSubtraction
  // 的项是 §22.2.1 ClassSetRange 或 §22.2.1 ClassSetOperand（§22.2.1 NestedClass、
  // §22.2.1 ClassStringDisjunction、§22.2.1 ClassSetCharacter）；`\q{…}` 是
  // §22.2.1 ClassStringDisjunctionContents，由 `|` 分隔的 §22.2.1 ClassString 组成，非空时是
  // §22.2.1 NonEmptyClassString。§22.2.1 ClassSetReservedDoublePunctuator 与
  // §22.2.1 ClassSetSyntaxCharacter 不能直接出现，§22.2.1 ClassSetReservedPunctuator 可以转义。
  // 早期错误：§22.2.1.1 EE#24 `[^…]`、§22.2.1.1 EE#25 嵌套的 `[^…]`、§22.2.1.1 EE#26 乱序范围。
  accepts(&[
    "/[[a-z]&&[aeiou]]/v",
    "/[\\w--\\d]/v",
    "/[[a-z]--[aeiou]--x]/v",
    "/[\\p{L}&&\\p{Script=Greek}&&[^\\d]]/v",
    "/[\\q{abc|d|}]/v",
    "/[^\\q{a|b}]/v",
    "/[\\p{RGI_Emoji}--\\q{x}]/v",
    "/[^[\\p{RGI_Emoji}&&a]]/v",
    "/[^\\w--\\p{RGI_Emoji}--\\q{ab}]/v",
    "/[\\&\\-\\!\\#\\%\\,\\:\\;\\<\\=\\>\\@\\`\\~\\b]/v",
    "/[&a!b]/v",
    "/[[]]/v",
    "/\\p{RGI_Emoji}/v",
  ]);
  // tsc：TS1508、TS1516～TS1518、TS1519（混用运算符）、TS1520（缺少操作数）、TS1521（`\q`）、
  // TS1522（保留双标点）。
  use RegExpError as E;
  rejects(&[
    ("/[a&&b--c]/v", 6, E::MixedClassSetOperators),
    ("/[a--b&&c]/v", 6, E::MixedClassSetOperators),
    ("/[ab&&c]/v", 4, E::MixedClassSetOperators),
    ("/[a&&bc]/v", 6, E::MixedClassSetOperators),
    ("/[a&&b-c]/v", 6, E::MixedClassSetOperators),
    // ClassSetRange 不是 ClassSetOperand，不能直接参与交集或差集。
    ("/[a-z&&b]/v", 5, E::MixedClassSetOperators),
    ("/[&&a]/v", 2, E::ClassSetOperandExpected),
    ("/[a&&]/v", 5, E::ClassSetOperandExpected),
    ("/[a&&&b]/v", 5, E::UnexpectedCharacter { character: '&' }),
    ("/[a!!b]/v", 3, E::ReservedDoublePunctuator),
    ("/[$$]/v", 2, E::ReservedDoublePunctuator),
    ("/[(]/v", 2, E::UnexpectedCharacter { character: '(' }),
    ("/[a-]/v", 3, E::UnexpectedCharacter { character: '-' }),
    ("/[\\d-a]/v", 2, E::ClassRangeBoundedByClass),
    ("/[a-[b]]/v", 4, E::ClassRangeBoundedByClass),
    ("/[z-a]/v", 2, E::ClassRangeOutOfOrder),
    ("/[\\q]/v", 2, E::InvalidClassStringDisjunction),
    (
      "/[\\q{a-b}]/v",
      6,
      E::UnexpectedCharacter { character: '-' },
    ),
    ("/[\\q{\\d}]/v", 5, E::InvalidEscape),
    ("/[[a]/v", 5, E::ExpectedCharacter { character: ']' }),
    ("/[^\\q{ab}]/v", 1, E::NegatedClassMayContainStrings),
    ("/[^\\q{}]/v", 1, E::NegatedClassMayContainStrings),
    ("/[^\\p{RGI_Emoji}]/v", 1, E::NegatedClassMayContainStrings),
    (
      "/[^[\\p{RGI_Emoji}]]/v",
      1,
      E::NegatedClassMayContainStrings,
    ),
    ("/[[^\\q{ab}]]/v", 2, E::NegatedClassMayContainStrings),
    (
      "/[^\\p{RGI_Emoji}&&\\q{ab}]/v",
      1,
      E::NegatedClassMayContainStrings,
    ),
    // 差集的 MayContainStrings 只看第一项。
    (
      "/[^\\p{RGI_Emoji}--\\q{a}]/v",
      1,
      E::NegatedClassMayContainStrings,
    ),
  ]);
}

#[test]
fn property_escapes() {
  // §22.2.2.9 表 64～66 与 Unicode 18.0.0 PropertyValueAliases.txt；名称逐字匹配。
  // §22.2.1 UnicodePropertyValueExpression 是 §22.2.1 UnicodePropertyName `=` §22.2.1 UnicodePropertyValue
  // 或 §22.2.1 LoneUnicodePropertyNameOrValue；名称由 §22.2.1 UnicodePropertyNameCharacters
  // （§22.2.1 UnicodePropertyNameCharacter）组成，值由 §22.2.1 UnicodePropertyValueCharacters
  // （§22.2.1 UnicodePropertyValueCharacter）组成。早期错误：§22.2.1.1 EE#19 未知属性名、
  // §22.2.1.1 EE#20 未知属性值、§22.2.1.1 EE#21 未知单独名称、§22.2.1.1 EE#22 非 v 模式的字符串属性、
  // §22.2.1.1 EE#23 `\P{…}` 含字符串。
  accepts(&[
    "/\\p{L}\\p{Letter}\\p{Lu}\\p{digit}\\p{punct}\\P{Cn}/u",
    "/\\p{gc=Lu}\\p{General_Category=Uppercase_Letter}/u",
    "/\\p{sc=Grek}\\p{Script=Greek}\\p{scx=Latn}\\p{Script_Extensions=Latin}/u",
    "/\\p{Script=Qaai}\\p{sc=Zyyy}\\p{sc=Unknown}\\p{sc=Katakana_Or_Hiragana}/u",
    "/\\p{ASCII}\\p{Any}\\p{Assigned}\\p{Emoji}\\p{ID_Start}\\p{space}\\P{XIDC}/u",
    "/[\\p{Lu}-]/u",
    "/\\p{RGI_Emoji}\\p{Basic_Emoji}/v",
    // 非 Unicode 模式中 `\p` 是 IdentityEscape（Annex B.1.2）。
    "/\\p/",
  ]);
  accepts_in_javascript("/\\P{Unknown}/");
  // tsc：TS1523 与 TS1524（属性名）、TS1525 与 TS1526（属性值）、TS1527 与 TS1529（单独名称）、TS1528
  // （字符串属性）、TS1531（缺少 `{`）。
  use RegExpError as E;
  rejects(&[
    ("/\\p/u", 1, E::InvalidPropertyEscape),
    ("/\\p{lu}/u", 4, E::UnknownPropertyNameOrValue),
    ("/\\p{Script}/u", 4, E::UnknownPropertyNameOrValue),
    ("/\\p{}/u", 4, E::UnknownPropertyNameOrValue),
    ("/\\p{Block=Basic_Latin}/u", 4, E::UnknownPropertyName),
    ("/\\p{ASCII=Y}/u", 4, E::UnknownPropertyName),
    ("/\\p{=Lu}/u", 4, E::UnknownPropertyName),
    ("/\\p{sc=Greek_Extended}/u", 7, E::UnknownPropertyValue),
    ("/\\p{gc=Greek}/u", 7, E::UnknownPropertyValue),
    ("/\\p{gc=}/u", 7, E::UnknownPropertyValue),
    ("/\\p{L/u", 5, E::ExpectedCharacter { character: '}' }),
    ("/\\p{ L}/u", 4, E::UnknownPropertyNameOrValue),
    (
      "/\\p{RGI_Emoji}/u",
      4,
      E::PropertyOfStringsRequiresUnicodeSets,
    ),
    ("/\\P{RGI_Emoji}/v", 4, E::NegatedClassMayContainStrings),
  ]);
}

#[test]
fn typescript_rejects_annex_b_escapes() {
  // tsc 的 regExpParser 在非 Unicode 模式下比 Annex B 更严格（`scanEscapeSequence` 与 `run` 的
  // 反向引用检查）：JS 模式接受、TS 模式拒绝。
  // tsc：TS1530（`\p`）、TS1534、TS1536（`[\1]`）、TS1537（`[\8]`）、TS1538（`\u{…}`）。
  use RegExpError as E;
  let cases: &[(&str, usize, RegExpError)] = &[
    ("/\\01/", 1, E::OctalEscape),
    ("/[\\01]/", 2, E::OctalEscape),
    ("/[\\1]/", 2, E::ClassDecimalEscape),
    ("/[\\8]/", 2, E::ClassDecimalEscape),
    ("/\\x4/", 3, E::HexDigitExpected),
    ("/\\u12/", 3, E::HexDigitExpected),
    ("/\\u{41}/", 1, E::UnicodeEscapeRequiresUnicodeMode),
    ("/\\p{L}/", 1, E::PropertyEscapeRequiresUnicodeMode),
    ("/\\1/", 2, E::BackreferenceOutOfRange),
    ("/(a)\\2/", 5, E::BackreferenceOutOfRange),
    ("/\\k<a>/", 4, E::UnknownGroupName),
    ("/\\k<1>/", 4, E::GroupNameExpected),
    ("/\\k<a/", 5, E::ExpectedCharacter { character: '>' }),
    ("/\\8\\9/", 2, E::BackreferenceOutOfRange),
    ("/[\\1-\\7]/", 2, E::ClassDecimalEscape),
    ("/\\P{Unknown}/", 1, E::PropertyEscapeRequiresUnicodeMode),
  ];
  for &(literal, ..) in cases {
    accepts_in_javascript(literal);
  }
  rejects_in(Language::TypeScript, cases);
  // 不完整的 `\c`、`\k`、`\p` 与其他 IdentityEscape，tsc 同样接受。
  accepts(&["/\\c/", "/\\k/", "/\\p/", "/\\a\\-/", "/(a)\\1/"]);
}

#[test]
fn capturing_group_count_limit_is_unreachable() {
  // ES2026 §22.2.1.1 EE#1：CountLeftCapturingParensWithin(Pattern) ≥ 2^32 − 1 是语法错误。每个捕获
  // 分组至少 `()` 2 个字节，再加两端的 `/`；这样的源码超过 `u32::MAX` 字节，`parse_source` 在扫描
  // 任何 token 之前就报 SourceTooLarge，因此这条规则无法单独触发。
  const MIN_GROUP: u64 = "()".len() as u64;
  const GROUPS: u64 = (1 << 32) - 1;
  let shortest_source = GROUPS * MIN_GROUP + "//".len() as u64;
  assert!(shortest_source > u64::from(u32::MAX));
}

fn accepts_in_javascript(literal: &str) {
  if let Err(error) = parse(Language::JavaScript, literal) {
    panic!(
      "JavaScript rejects {literal}: {:?} @{}",
      error.kind, error.offset as usize
    );
  }
}

#[test]
fn offsets_are_source_offsets() {
  // 诊断位置按整个源码计，不是 pattern 内的偏移。
  let arena = Bump::new();
  let error = crate::parse("var re = /a{2,1}/;", &arena).unwrap_err();
  assert_eq!(
    (error.offset as usize, error.kind),
    (
      12,
      ParseErrorKind::InvalidRegExp(RegExpError::QuantifierOutOfOrder)
    )
  );
}

#[test]
fn deep_nesting_uses_no_call_stack() {
  // 分组与 v 模式嵌套字符类用显式栈，不受 max_nesting_depth 限制，也不会耗尽调用栈。
  let depth = 100_000;
  let groups = format!("/{}a{}/", "(".repeat(depth), ")".repeat(depth));
  let classes = format!("/{}a{}/v", "[".repeat(depth), "]".repeat(depth));
  accepts(&[&groups, &classes]);
  let mut names = String::from("/");
  for i in 0..10_000 {
    names.push_str(&format!("(?<n{i}>a)|"));
  }
  names.push_str("(?<n0>b)/");
  accepts(&[&names]);
}
