use super::{ParseErrorKind, TokenKind};
use std::fmt;

/// 解析器尚未实现、因而无法判断合法性的语法。
///
/// 支持对应语法后，相应变体会被移除：输入改为生成 AST，或报告确定的语法错误。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnsupportedSyntax {
  /// 以该字符开头的 token 还不能扫描，例如 `...`、`@`、私有名称的 `#`。
  Character(char),
  /// 字符串中表示代理码元的 `\uD800`–`\uDFFF` 转义。
  SurrogateEscape,

  /// 函数之外尚未支持的语句或声明，例如 `if`、`for`、`class`，以及 TypeScript 的 `type`、
  /// `declare`。块内的语句按所在位置归类。
  TopLevelStatement,
  /// 函数体内尚未支持的语句或声明，包括嵌套的函数声明。
  Statement,
  /// catch 块中与 catch 参数同名的 `var` 声明：只有支持 Annex B.3.4 VariableStatements in
  /// Catch Blocks 的宿主接受（ES2026 §14.15.1 的 normative-optional 条款，不限严格性）。
  CatchParameterVar,
  /// TypeScript Script 顶层的 `for await`：tsc 是否接受取决于文件是否为模块（TS1431、TS1432），
  /// 尚未区分。async 函数体与 Module 顶层的 `for await` 已经支持。
  ForAwait,
  /// Annex B.3.5 Initializers in ForIn Statement Heads：非严格代码中的 `for (var x = a in b)`。
  ForInInitializer,
  /// 参数列表中的其他形式，例如尾逗号、默认值、TypeScript 的 `this` 参数；字段是遇到的 token。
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
  /// `string`、`number`、`boolean` 以外的类型。
  Type,
  /// 接口的 `extends` 子句。
  InterfaceHeritage,
  /// 接口中的其他成员形式，例如无类型注解的属性、方法签名、修饰符、字符串属性名；字段是遇到的 token。
  TypeMember(TokenKind),
  /// 条件类型 `A extends B ? C : D`。
  ConditionalType,
  /// TypeScript 表达式中的类型实参，如 `f<T>(x)`、`a<T>`；包括有界前瞻无法排除类型实参的 `<`。
  TypeArguments,
  /// TypeScript 的类型参数列表，如 `interface I<T>`、`function f<T>()`。
  TypeParameters,

  /// TypeScript 的 class 成员形式：`public`、`readonly`、`declare`、`accessor` 等修饰符，名称后的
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
  /// TypeScript 的 phase import `import.defer(…)`、`import.source(…)`：tsc 在 `module` 为
  /// esnext 或 preserve 时接受（grammarchecks.go 的 `checkGrammarImportCallExpression`），未进入
  /// ES2026，JavaScript 模式报语法错误。
  ImportPhase,
  /// TypeScript 专有的模块语法：`import type`、内联 `type` 修饰符、`import x = …`、phase import
  /// 声明 `import defer`、`import source`，以及 `export type`、`export =`、`export as namespace`、
  /// `export import`、`export declare` 等（tsc parser.go 的
  /// `parseImportDeclarationOrImportEqualsDeclaration`、`parseImportOrExportSpecifier`）。
  TypeScriptModuleSyntax,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ParseError {
  pub kind: ParseErrorKind,
  /// 诊断位置在原始源码中的 UTF-8 字节偏移量，从 0 开始。
  pub offset: usize,
}

impl fmt::Display for UnsupportedSyntax {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Self::Character(character) => {
        write!(
          f,
          "tokens starting with {character:?} are not supported yet"
        )
      }
      Self::SurrogateEscape => f.write_str("surrogate escapes are not supported yet"),
      Self::TopLevelStatement => f.write_str("this top-level statement is not supported yet"),
      Self::Statement => f.write_str("this statement is not supported inside functions yet"),
      Self::CatchParameterVar => {
        f.write_str("`var` declarations that redeclare a catch parameter are not supported yet")
      }
      Self::ForAwait => f.write_str("'for await' loops are not supported yet"),
      Self::ForInInitializer => {
        f.write_str("initializers in 'for...in' heads (Annex B) are not supported yet")
      }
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
        write!(f, "interface members with {found} are not supported yet")
      }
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
      Self::ImportPhase => f.write_str("'import.defer' and 'import.source' are not supported yet"),
      Self::TypeScriptModuleSyntax => {
        f.write_str("TypeScript-specific import and export syntax is not supported yet")
      }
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
        ParseErrorKind::ReservedWordAsIdentifier {
          name: "null".to_owned(),
        },
        "at byte 7: reserved word 'null' cannot be used as an identifier",
      ),
      (
        ParseErrorKind::LegacyEscapeInStrictMode { character: '1' },
        r"at byte 7: legacy escape sequence `\1` is not allowed in strict mode code",
      ),
      (
        ParseErrorKind::Unsupported(UnsupportedSyntax::Character('@')),
        "at byte 7: tokens starting with '@' are not supported yet",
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
      ParseErrorKind::Unsupported(UnsupportedSyntax::Character('@')),
      ParseErrorKind::Unsupported(UnsupportedSyntax::CatchParameterVar),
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
      ParseErrorKind::ReservedWordAsIdentifier {
        name: "if".to_owned(),
      },
      ParseErrorKind::MissingCatchOrFinally,
    ] {
      assert!(kind.is_syntax_error(), "{kind:?}");
    }
  }
}
