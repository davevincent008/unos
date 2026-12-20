use super::identifier::{decode_identifier_into, is_name_token};
use super::lexer::Lexer;
use super::string_literal::{CodeUnitSink, LoneSurrogate, decode_string_into};
use super::{ParseErrorKind, TokenKind};
use crate::position::{self, Location};
use bumpalo::collections::String as ArenaString;
use std::borrow::Cow;
use std::fmt;

/// 解析器尚未实现、因而无法判断合法性的语法。
///
/// 支持对应语法后，相应变体会被移除：输入改为生成 AST，或报告确定的语法错误。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnsupportedSyntax {
  /// 函数之外尚未支持的语句或声明，例如 TypeScript 的 `declare class`、`abstract class`，以及子句
  /// 位置的 `type`、`enum` 声明。块内的语句按所在位置归类。
  TopLevelStatement,
  /// 函数体内尚未支持的语句或声明，包括嵌套的函数声明。
  Statement,
  /// TypeScript Script 中函数之外作名称的 `await`，而文件按 tsc 的模块检测是模块：tsc 会在 await
  /// 上下文中重新解析所在的顶层语句（`reparseTopLevelAwait`），一遍解析做不到。按
  /// [`crate::SourceType::Module`] 解析同一文件即可。
  TopLevelAwaitReparse,
  /// 参数列表中的其他形式，例如 TypeScript 的 `this` 参数、参数属性，以及参数装饰器（`@`，tsc 只在
  /// 选项 `experimentalDecorators` 下接受）；字段是遇到的 token。
  Parameter(TokenKind),

  /// 尚未实现的运算符。
  Operator(TokenKind),
  /// 以该 token 开头的表达式，例如 `this`、`new`、对象字面量、正则字面量、模块顶层的 `await`。
  ExpressionStart(TokenKind),
  /// 箭头函数，包括 async 箭头函数。
  ArrowFunction,
  /// TypeScript 的 `as` 或 `satisfies` 表达式。
  TypeAssertion,

  /// TypeScript 的类型注解。
  TypeAnnotation,
  /// TypeScript 的函数重载签名。
  FunctionOverload,
  /// 尚未支持的类型：函数与构造类型、对象与映射类型、`keyof` 等类型运算符、`typeof`、索引访问、
  /// 带替换的模板字面量类型、`import()`、类型谓词，以及 JSDoc 类型。
  Type,
  /// 接口 `extends` 子句中名称与类型实参之外的表达式，例如 `extends f()`、`extends a?.b`。
  InterfaceHeritage,
  /// 接口与对象类型中尚未核对的成员形式：访问器签名前的修饰符，以及作修饰符的 `export`、
  /// `default`；字段是遇到的 token。
  TypeMember(TokenKind),
  /// 索引签名参数的类型是否合法取决于类型信息，例如类型引用（grammarchecks.go
  /// `checkGrammarIndexSignatureParameters` 的 TS1337、TS1268）。
  IndexSignatureParameterType,
  /// 条件类型 `A extends B ? C : D`。
  ConditionalType,
  /// TypeScript 表达式中的类型实参，如 `f<T>(x)`、`a<T>`；包括有界前瞻无法排除类型实参的 `<`。
  TypeArguments,
  /// TypeScript 的类型参数列表，如 `interface I<T>`、`function f<T>()`。
  TypeParameters,

  /// TypeScript 的 class 成员形式：`public`、`readonly`、`declare` 等修饰符，名称后的
  /// `?`、`!`，以及索引签名；字段是遇到的 token。
  ClassMember(TokenKind),
  /// TypeScript class 的 `implements` 子句。
  Implements,
  /// TypeScript：类体之外的 `object.#name`。tsc 只在 `object` 是 any 类型时报语法类诊断
  /// （checker.go 的 `checkPropertyAccessExpressionOrQualifiedName`），取决于类型。
  PrivateMemberOutsideClass,
  /// class 字段初始值中的 AwaitExpression 或 YieldExpression。ES2026 §15.7 的
  /// `Initializer[+In, ?Yield, ?Await]` 沿用外层的文法参数，§15.7.1 也没有相应的早期错误；
  /// tsc 的 `parsePropertyDeclaration` 则在 `[~Yield, ~Await]` 中解析初始值。规范意图待核对。
  AwaitOrYieldInClassField,
  /// TypeScript 的 `import.defer?.(…)`。提案文法不允许可选调用；tsc 对 `import.source?.(…)` 报语法类
  /// 诊断，对 `import.defer?.(…)` 没有（grammarchecks.go 的 `checkGrammarImportCallExpression`），
  /// 意图待核对。
  OptionalImportDefer,
  /// TypeScript 专有的模块语法：`import type`、内联 `type` 修饰符、`import x = …`，
  /// 以及 `export type`、`export =`、`export as namespace`、
  /// `export import`、`export declare` 等（tsc parser.go 的
  /// `parseImportDeclarationOrImportEqualsDeclaration`、`parseImportOrExportSpecifier`）。
  TypeScriptModuleSyntax,
  /// TypeScript ambient 上下文中 `const` 的初始值 `a.b` 或 `a['b']`：是否为字面量枚举成员的引用
  /// 取决于类型（checker.go `isInitializerSimpleLiteralEnumReference`）。
  AmbientEnumReference,
  /// TypeScript ambient 上下文中作名称的 `await`，见 [`AmbientEnumReference`](Self::AmbientEnumReference)
  /// 所在的 ambient 规则；模块顶层是否保留取决于 tsc 对顶层 await 的重新解析。
  AmbientAwait,
  /// TypeScript 枚举成员的其他名称形式：私有名称 `#a`（tsc 由 checker 报普通诊断 TS18024）。
  EnumMember(TokenKind),
}

/// 解析诊断：种类加字节偏移。
///
/// 体积固定且是 `Copy`，构造时不做堆分配。涉及名称的诊断（[`ParseErrorKind::has_name`]）
/// 不保存名称，用 [`Self::name`] 或 [`Self::display_with`] 从源码中取回。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParseError {
  pub kind: ParseErrorKind,
  /// 诊断位置在原始源码中的 UTF-8 字节偏移量，从 0 开始。与 [`Span`](crate::ast::Span) 一样
  /// 是 `u32`：超过 `u32::MAX` 字节的源码在入口处报 [`ParseErrorKind::SourceTooLarge`]。
  pub offset: u32,
}

// 语法函数只返回零大小的标记，见 `parser::failure`；lexer 的子扫描函数、查重与正则校验仍按值返回它。
const _: () = assert!(size_of::<ParseError>() <= 16);

impl ParseError {
  /// 诊断涉及的名称，按 StringValue 解码（`\u0061` 取回 `a`；私有名称不含 `#`）。
  ///
  /// `source` 必须是产生该诊断的源码。只有 [`ParseErrorKind::has_name`] 的种类有名称，
  /// 其余返回 `None`。名称不含转义时借用源码，否则解码为新字符串；只在展示诊断时调用。
  ///
  /// ```
  /// use bumpalo::Bump;
  /// use unos_parser::{Language, ParseOptions, parse_with_options};
  ///
  /// let arena = Bump::new();
  /// let source = "let a; let \\u0061;";
  /// let options = ParseOptions::default().with_language(Language::JavaScript);
  /// let error = parse_with_options(source, &arena, options).unwrap_err();
  /// assert_eq!(error.name(source).as_deref(), Some("a"));
  /// assert_eq!(
  ///   error.display_with(source).to_string(),
  ///   "at byte 11: identifier 'a' has already been declared"
  /// );
  /// assert_eq!(error.to_string(), "at byte 11: identifier has already been declared");
  /// ```
  #[cold]
  #[must_use]
  pub fn name<'s>(&self, source: &'s str) -> Option<Cow<'s, str>> {
    let offset = self.offset as usize;
    if !self.kind.has_name() || !source.is_char_boundary(offset) {
      return None;
    }
    let token = Lexer::new(source)
      .with_decorators(true)
      .at_offset(offset)
      .next()
      .ok()?;
    let raw = source.get(token.span.start as usize..token.span.end as usize)?;
    let escaped = token.contains_escape;
    match token.kind {
      TokenKind::PrivateName => Some(decode_name(&raw[1..], escaped)),
      TokenKind::String => Some(decode_string(&raw[1..raw.len() - 1], escaped)),
      // 重复的 `export default` 位于 `export`，或它前面的装饰器
      TokenKind::Export | TokenKind::At if self.kind == ParseErrorKind::DuplicateExport => {
        Some(Cow::Borrowed("default"))
      }
      kind if is_name_token(kind) => Some(decode_name(raw, escaped)),
      _ => None,
    }
  }

  /// 诊断位置的行号、列号与 UTF-16 偏移，按需从 [`Self::offset`] 换算。
  ///
  /// `source` 必须是产生该诊断的源码。只扫描到偏移处为止，不建表；同一份源码要换算多个位置时
  /// 改用 [`LineIndex`](crate::position::LineIndex)。约定见 [`Location`]。
  ///
  /// ```
  /// use bumpalo::Bump;
  /// use unos_parser::{Language, Location, ParseOptions, parse_with_options};
  ///
  /// let arena = Bump::new();
  /// let source = "let s = '😀';\r\nlet s;";
  /// let options = ParseOptions::default().with_language(Language::JavaScript);
  /// let error = parse_with_options(source, &arena, options).unwrap_err();
  /// assert_eq!(error.offset, 21);
  /// assert_eq!(
  ///   error.location(source),
  ///   Location { line: 2, column: 4, utf16_offset: 19 }
  /// );
  /// ```
  #[cold]
  #[must_use]
  pub fn location(&self, source: &str) -> Location {
    position::locate(source, self.offset)
  }

  /// 带名称的完整文案，例如 `at byte 4: reserved word 'null' cannot be used as an identifier`。
  /// `source` 必须是产生该诊断的源码；[`Display`](fmt::Display) 本身不读源码，省略名称。
  /// 需要行列号时用 [`Self::location`]。
  #[must_use]
  pub fn display_with<'a>(&'a self, source: &'a str) -> impl fmt::Display + 'a {
    struct WithSource<'a> {
      error: &'a ParseError,
      source: &'a str,
    }
    impl fmt::Display for WithSource<'_> {
      fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "at byte {}: ", self.error.offset)?;
        let name = self.error.name(self.source);
        self.error.kind.fmt_name(f, name.as_deref())
      }
    }
    WithSource {
      error: self,
      source,
    }
  }
}

fn decode_name(raw: &str, escaped: bool) -> Cow<'_, str> {
  if !escaped {
    return Cow::Borrowed(raw);
  }
  let arena = bumpalo::Bump::new();
  let mut out = ArenaString::new_in(&arena);
  decode_identifier_into(raw, &mut out);
  Cow::Owned(out.as_str().to_owned())
}

/// 字符串的 StringValue；孤立代理项显示为 U+FFFD。
fn decode_string(raw: &str, escaped: bool) -> Cow<'_, str> {
  struct Lossy(String);
  impl CodeUnitSink for Lossy {
    fn push_str(&mut self, text: &str) {
      self.0.push_str(text);
    }
    fn push_char(&mut self, ch: char) {
      self.0.push(ch);
    }
    fn push_surrogate(&mut self, _unit: u16) -> Result<(), LoneSurrogate> {
      self.0.push(char::REPLACEMENT_CHARACTER);
      Ok(())
    }
  }
  if !escaped {
    return Cow::Borrowed(raw);
  }
  let mut out = Lossy(String::new());
  // 转义已在扫描时校验；这里不会失败
  let _ = decode_string_into(raw, &mut out);
  Cow::Owned(out.0)
}

impl fmt::Display for UnsupportedSyntax {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Self::TopLevelStatement => f.write_str("this top-level statement is not supported yet"),
      Self::Statement => f.write_str("this statement is not supported inside functions yet"),
      Self::TopLevelAwaitReparse => f.write_str(
        "'await' as a top-level name in a file detected as a module is not supported yet; parse it as a module",
      ),
      Self::Parameter(found) => write!(f, "parameters with {found} are not supported yet"),
      Self::Operator(operator) => write!(f, "operator {operator} is not supported yet"),
      Self::ExpressionStart(found) => {
        write!(f, "expressions starting with {found} are not supported yet")
      }
      Self::ArrowFunction => f.write_str("arrow functions are not supported yet"),
      Self::TypeAssertion => f.write_str("`as` and `satisfies` expressions are not supported yet"),
      Self::TypeAnnotation => f.write_str("type annotations are not supported yet"),
      Self::FunctionOverload => f.write_str("function overload signatures are not supported yet"),
      Self::Type => f.write_str("type is not supported yet (only string, number, and boolean)"),
      Self::InterfaceHeritage => f.write_str("interface extends clauses are not supported yet"),
      Self::TypeMember(found) => {
        write!(f, "type members with {found} are not supported yet")
      }
      Self::IndexSignatureParameterType => f.write_str(
        "index signature parameter types that depend on type information are not supported yet",
      ),
      Self::ConditionalType => f.write_str("conditional types are not supported yet"),
      Self::TypeArguments => f.write_str("type arguments are not supported yet"),
      Self::TypeParameters => f.write_str("type parameters are not supported yet"),
      Self::ClassMember(found) => {
        write!(f, "class members with {found} are not supported yet")
      }
      Self::Implements => f.write_str("'implements' clauses are not supported yet"),
      Self::PrivateMemberOutsideClass => {
        f.write_str("private member access outside class bodies is not supported yet")
      }
      Self::AwaitOrYieldInClassField => f.write_str(
        "'await' and 'yield' expressions in class field initializers are not supported yet",
      ),
      Self::OptionalImportDefer => {
        f.write_str("optional 'import.defer' calls are not supported yet")
      }
      Self::TypeScriptModuleSyntax => {
        f.write_str("TypeScript-specific import and export syntax is not supported yet")
      }
      Self::AmbientAwait => {
        f.write_str("'await' as a name in ambient contexts is not supported yet")
      }
      Self::AmbientEnumReference => {
        f.write_str("enum member references as ambient initializers are not supported yet")
      }
      Self::EnumMember(found) => write!(f, "enum members named by {found} are not supported yet"),
    }
  }
}

impl fmt::Display for ParseError {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    write!(f, "at byte {}: {}", self.offset, self.kind)
  }
}

impl std::error::Error for ParseError {}

#[cfg(test)]
mod tests {
  use super::{ParseError, ParseErrorKind, TokenKind, UnsupportedSyntax};
  use crate::{Language, ParseOptions, SourceType, parse_with_options};

  #[test]
  fn names_are_recovered_from_the_source() {
    // 每种带名称的诊断各一例；名称按解码后的值取回，私有名称不含 `#`，字符串取 StringValue。
    let script = ParseOptions::default();
    let module = script.with_source_type(SourceType::Module);
    let cases = [
      (
        r"var \u0069f;",
        script,
        ParseErrorKind::ReservedWordAsIdentifier,
        "if",
      ),
      (
        "function f(a, a) {}",
        module,
        ParseErrorKind::DuplicateParameter,
        "a",
      ),
      (
        "let eval;",
        module,
        ParseErrorKind::RestrictedBindingIdentifier,
        "eval",
      ),
      (
        "arguments++;",
        module,
        ParseErrorKind::RestrictedUpdateIdentifier,
        "arguments",
      ),
      (
        "(ev\\u0061l) = 1;",
        module,
        ParseErrorKind::RestrictedAssignmentIdentifier,
        "eval",
      ),
      ("delete x;", module, ParseErrorKind::DeleteOfIdentifier, "x"),
      ("a: { a: ; }", script, ParseErrorKind::DuplicateLabel, "a"),
      (
        r"let a; let \u0061;",
        script,
        ParseErrorKind::Redeclaration,
        "a",
      ),
      (
        r"import x from 'm' with { type: 'json', 'ty\u0070e': 'json' };",
        module,
        ParseErrorKind::DuplicateImportAttribute,
        "type",
      ),
      (
        "export default 1; export default 2;",
        module,
        ParseErrorKind::DuplicateExport,
        "default",
      ),
      (
        "var x; export { x as 'y z' }; export { x as 'y z' };",
        module,
        ParseErrorKind::DuplicateExport,
        "y z",
      ),
      (
        "export { a };",
        module,
        ParseErrorKind::UndeclaredExport,
        "a",
      ),
      (
        "class C { m() { this.#x; } }",
        script,
        ParseErrorKind::UndeclaredPrivateName,
        "x",
      ),
      (
        r"class C { #\u0078; #x; }",
        script,
        ParseErrorKind::DuplicatePrivateName,
        "x",
      ),
    ];
    for (source, options, kind, name) in cases {
      let arena = bumpalo::Bump::new();
      let Err(error) =
        parse_with_options(source, &arena, options.with_language(Language::JavaScript))
      else {
        panic!("expected an error for {source:?}");
      };
      assert_eq!(error.kind, kind, "{source:?}");
      assert!(kind.has_name(), "{kind:?}");
      assert_eq!(error.name(source).as_deref(), Some(name), "{source:?}");
      let full = error.display_with(source).to_string();
      assert!(
        full.contains(&format!("'{name}'")) || full.contains(&format!("'#{name}'")),
        "{full}"
      );
    }
    // 不带名称的种类、越界或不在字符边界的偏移都返回 `None`
    let error = ParseError {
      offset: 0,
      kind: ParseErrorKind::ExpectedExpression,
    };
    assert_eq!(error.name("x"), None);
    let error = ParseError {
      offset: 99,
      kind: ParseErrorKind::Redeclaration,
    };
    assert_eq!(error.name("x"), None);
    let error = ParseError {
      offset: 1,
      kind: ParseErrorKind::Redeclaration,
    };
    assert_eq!(error.name("α"), None);
  }

  #[test]
  fn display_omits_names_and_display_with_restores_them() {
    let source = "let a; let a;";
    let error = ParseError {
      offset: 11,
      kind: ParseErrorKind::Redeclaration,
    };
    assert_eq!(
      error.to_string(),
      "at byte 11: identifier has already been declared"
    );
    assert_eq!(
      error.display_with(source).to_string(),
      "at byte 11: identifier 'a' has already been declared"
    );
    // 不带名称的种类两者相同
    let error = ParseError {
      offset: 4,
      kind: ParseErrorKind::ExpectedExpression,
    };
    assert_eq!(
      error.display_with("var = 1;").to_string(),
      error.to_string()
    );
  }

  #[test]
  fn formats_fixed_error_with_offset() {
    let error = ParseError {
      offset: 7,
      kind: ParseErrorKind::ExpectedExpression,
    };
    assert_eq!(error.to_string(), "at byte 7: expected expression");
  }

  #[test]
  fn formats_expected_and_found_tokens() {
    let error = ParseError {
      offset: 23,
      kind: ParseErrorKind::UnexpectedToken {
        expected: TokenKind::Semi,
        found: TokenKind::RBrace,
      },
    };

    assert_eq!(error.to_string(), "at byte 23: expected `;`, found `}`");
  }

  #[test]
  fn formats_dynamic_details() {
    let cases = [
      (
        ParseErrorKind::ReservedWordAsIdentifier,
        "at byte 7: reserved word cannot be used as an identifier",
      ),
      (
        ParseErrorKind::LegacyEscapeInStrictMode { character: '1' },
        r"at byte 7: legacy escape sequence `\1` is not allowed in strict mode code",
      ),
      (
        ParseErrorKind::Unsupported(UnsupportedSyntax::Operator(TokenKind::EqualEqual)),
        "at byte 7: operator `==` is not supported yet",
      ),
      (
        ParseErrorKind::InvalidCharacter { character: '\u{1}' },
        r"at byte 7: invalid character '\u{1}'",
      ),
      (
        ParseErrorKind::NestingTooDeep { limit: 3 },
        "at byte 7: nesting depth exceeds the parser limit of 3",
      ),
    ];

    for (kind, expected) in cases {
      let error = ParseError { offset: 7, kind };
      assert_eq!(error.to_string(), expected);
    }
  }

  #[test]
  fn only_definite_rule_violations_are_syntax_errors() {
    for kind in [
      ParseErrorKind::SourceTooLarge,
      ParseErrorKind::NestingTooDeep { limit: 1 },
      ParseErrorKind::Unsupported(UnsupportedSyntax::Statement),
      ParseErrorKind::Unsupported(UnsupportedSyntax::TopLevelAwaitReparse),
    ] {
      assert!(!kind.is_syntax_error(), "{kind:?}");
    }
    for kind in [
      ParseErrorKind::ExpectedExpression,
      ParseErrorKind::InvalidCharacter { character: '\u{1}' },
      ParseErrorKind::IdentifierStartAfterNumericLiteral,
      ParseErrorKind::InvalidNumericSeparator,
      ParseErrorKind::ExpectedDigit,
      ParseErrorKind::UnexpectedToken {
        expected: TokenKind::Semi,
        found: TokenKind::Number,
      },
      ParseErrorKind::ReservedWordAsIdentifier,
      ParseErrorKind::MissingCatchOrFinally,
    ] {
      assert!(kind.is_syntax_error(), "{kind:?}");
    }
  }
}
