use super::{RegExpError, TokenKind, UnsupportedSyntax};
use std::fmt;

/// [`ParseErrorKind::ExpectedKeyword`] 中缺少的上下文关键字。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextualKeyword {
  /// `from`
  From,
  /// `as`
  As,
  /// `namespace`
  Namespace,
}

impl ContextualKeyword {
  /// 关键字的拼写。
  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::From => "from",
      Self::As => "as",
      Self::Namespace => "namespace",
    }
  }
}

/// 解析诊断的种类。
///
/// 变体分三类：
/// - 实现上限：[`Self::SourceTooLarge`]、[`Self::NestingTooDeep`]。
/// - 语法错误：输入确实违反 ECMAScript 规范或 TypeScript 的语法规则，包括早期错误。
/// - 无法判定：[`Self::Unsupported`]，解析器不能确定输入是否合法。
///
/// 只有第二类的 [`Self::is_syntax_error`] 返回 `true`。统计一致性测试时，其余两类的拒绝
/// 不能算作“正确拒绝”。
///
/// 涉及名称的变体（[`Self::has_name`]）不保存名称：诊断位置就是名称所在的 token，
/// 由 [`ParseError::name`](super::ParseError::name) 从源码中惰性取回，失败路径因此不做堆分配。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParseErrorKind {
  /// 源码超过 `u32::MAX` 字节。
  SourceTooLarge,
  /// 表达式嵌套超过 [`ParseOptions::max_nesting_depth`](crate::ParseOptions::max_nesting_depth)；`limit` 是本次解析使用的上限。
  NestingTooDeep { limit: u32 },
  /// 块注释没有闭合。
  UnterminatedBlockComment,
  /// 不能开始任何 token 的字符，例如控制字符、不属于标识符或空白的 Unicode 字符，
  /// 以及后面不是标识符的 `#`。
  InvalidCharacter { character: char },
  /// 标识符中的反斜杠后面不是 `u`。
  ExpectedUnicodeEscape,
  /// 标识符中的 `\u` 后面不是恰好四个十六进制数字。
  InvalidFourDigitUnicodeEscape,
  /// 标识符中的 `\u{...}` 格式错误。
  InvalidBracedUnicodeEscape,
  /// 标识符转义表示的码点超出范围或是代理码点。
  InvalidIdentifierCodePoint,
  /// 转义得到的字符不能作为标识符的首字符。
  InvalidIdentifierStart { character: char },
  /// 转义得到的字符不能出现在标识符中。
  InvalidIdentifierPart { character: char },
  /// 数字字面量后紧跟 IdentifierStart 或十进制数字，例如 `123abc`、`0b12`（ES2026 §12.9.3）。
  IdentifierStartAfterNumericLiteral,
  /// 数字分隔符 `_` 不在两位数字之间，例如 `1_`、`1__0`、`0_1`、`1_.5`、`0x_1`（ES2026 §12.9.3
  /// NumericLiteralSeparator；tsc 的 TS6188、TS6189）；位置是这个 `_`。
  InvalidNumericSeparator,
  /// 数字字面量的进制前缀、指数标记后缺少数字，例如 `0x`、`0b2`、`1e`、`1e+`（ES2026 §12.9.3；
  /// tsc 的 TS1124、TS1125、TS1177、TS1178）；位置是应出现数字的地方。
  ExpectedDigit,
  /// 字符串中的 `\uXXXX` 不足四位、或 `\u{...}` 缺少 `}` 就遇到了引号、换行或源码末尾
  /// （tsc 的 TS1125、TS1199）。
  ShortUnicodeEscape,
  /// 字符串中的 `\u` 转义出现了非十六进制字符，或 `\u{}` 中没有数字（ES2026 §12.9.4）。
  InvalidUnicodeEscape,
  /// 字符串中的 `\u{...}` 超过 0x10FFFF（ES2026 §12.9.4.1；tsc 的 TS1198）。
  UnicodeEscapeOutOfRange,
  /// 字符串中的 `\x` 后面不是恰好两个十六进制数字（ES2026 §12.9.4 HexEscapeSequence；
  /// tsc 的 TS1125）。
  InvalidHexEscape,
  /// 反斜杠位于源码末尾。
  UnterminatedEscape,
  /// 字符串中出现了 LF 或 CR。
  NewlineInStringLiteral,
  /// 字符串没有闭合。
  UnterminatedString,
  /// 模板没有闭合（tsc 的 TS1160）；位置是开始这一段的 `` ` `` 或 `}`。
  UnterminatedTemplate,
  /// 不带标签的模板中出现 `\0` 后接十进制数字或 `\1`～`\9`（ES2026 §12.9.6 NotEscapeSequence，
  /// §13.2.8.1 早期错误；tsc 的 TS1487、TS1488）；位置是反斜杠。带标签的模板中合法，cooked 缺省。
  /// 模板中其余格式错误的 `\x`、`\u` 转义沿用字符串的诊断种类。
  DigitEscapeInTemplate { character: char },
  /// 严格模式代码中的 LegacyOctalIntegerLiteral 或 NonOctalDecimalIntegerLiteral，例如 `0123`、
  /// `08`（ES2026 §12.9.3.1；tsc `scanNumber` 的 TS1121、TS1489，TypeScript 恒为严格）；
  /// 位置是字面量起点。
  LegacyNumericLiteral,
  /// 严格模式代码中的 LegacyOctalEscapeSequence 或 NonOctalDecimalEscapeSequence，例如 `\1`、
  /// `\00`、`\8`（ES2026 §12.9.4.1；tsc `scanEscapeSequence` 的 TS1487、TS1488）；位置是反斜杠，
  /// `character` 是反斜杠后的数字。也包括后接 `"use strict"` 的序言指令中的这类转义。
  LegacyEscapeInStrictMode { character: char },
  /// 正则字面量在行终止符或源码末尾之前没有闭合（ES2026 §12.9.5；tsc 的 TS1161）；位置是开头的 `/`。
  UnterminatedRegExp,
  /// 正则 flags 中有 `dgimsuvy` 以外的字符（ES2026 §13.2.7.1 早期错误、§13.2.7.2 IsValidRegularExpressionLiteral；
  /// tsc 的 TS1499）；位置是这个字符。
  InvalidRegExpFlag { flag: char },
  /// 正则 flags 中的字符重复（同上；tsc 的 TS1500）；位置是第二次出现的字符。
  DuplicateRegExpFlag { flag: char },
  /// 正则同时带 `u` 和 `v` flag（同上；tsc 的 TS1502）；位置是后出现的那个。
  ConflictingRegExpFlags,
  /// 正则 pattern 违反 ES2026 §22.2.1 的文法或早期错误（非 Unicode 模式按 Annex B.1.2）；位置在
  /// pattern 中出错的地方，种类见 [`RegExpError`]。
  InvalidRegExp(RegExpError),
  /// 当前位置只能是 `expected`，实际遇到了 `found`。
  UnexpectedToken {
    expected: TokenKind,
    found: TokenKind,
  },
  /// 当前位置只能是不含转义的上下文关键字 `keyword`（`from`、`as`），实际遇到了 `found`。这些词在
  /// lexer 中是 `Ident`，没有自己的 [`TokenKind`]。
  ExpectedKeyword {
    keyword: ContextualKeyword,
    found: TokenKind,
  },
  /// 当前位置缺少表达式。
  ExpectedExpression,
  /// 成员访问的 `.` 之后缺少属性名。
  ExpectedPropertyName,
  /// 当前位置缺少类型。
  ExpectedType,
  /// TypeScript：剩余参数或元组的命名元素同时带 `...` 与 `?`（tsc `checkGrammarParameterList` 的 TS1047、
  /// `checkNamedTupleMember` 的 TS5085）；位置是 `?`。
  OptionalRestElement,
  /// TypeScript：必选的参数或元组元素在可选的之后（tsc `checkGrammarParameterList` 的 TS1016、
  /// `checkTupleType` 的 TS1257）；位置是该参数或元素。带默认值的参数不算必选。
  RequiredElementAfterOptional,
  /// TypeScript：元组的剩余元素 `...T[]` 之后还有剩余元素或可选元素（同一函数的 TS1265、TS1266）；
  /// 位置是后一个元素。`...T` 中的 `T` 不是数组类型时取决于类型信息，不报告。
  TupleElementAfterRest,
  /// TypeScript：可选参数带默认值，如 `(a?: T = 1)`（tsc `checkGrammarParameterList` 的 TS1015）；位置是
  /// 参数名。
  OptionalParameterInitializer,
  /// TypeScript：确定赋值断言 `!` 没有类型注解、带初始值，或用于 static 字段（tsc
  /// `checkGrammarVariableDeclaration`、`checkGrammarProperty` 的 TS1264、TS1263、TS1255）；位置是 `!`。
  InvalidDefiniteAssignment,
  /// TypeScript：for-in/of 头部的声明带类型注解（tsc `checkGrammarForInOrForOfStatement` 的 TS2404、
  /// TS2483）；位置是声明符。
  ForInOfTypeAnnotation,
  /// TypeScript：类字段、重载签名或 ambient 方法的计算属性名既不是字符串、数字字面量，也不是 `a`、`a.b` 形式的名称（tsc
  /// `checkGrammarProperty` 的 TS1166、`checkGrammarMethod` 的 TS1165 与 TS1168）；位置是 `[`。
  DynamicClassFieldName,
  /// TypeScript：catch 参数的类型注解不是 `any` 或 `unknown`（tsc checker.go `checkCatchClause` 的
  /// TS1196）；位置是类型。只报告从语法上就能确定的类型，类型引用、联合等取决于类型信息，接受。
  CatchTypeAnnotation,
  /// TypeScript：constructor 或 setter 带返回类型注解（tsc `checkGrammarConstructorTypeAnnotation` 的
  /// TS1093、`checkGrammarAccessor` 的 TS1095）；位置是类型。
  ReturnTypeNotAllowed,
  /// TypeScript：空的类型参数列表 `<>`（tsc `checkGrammarTypeParameterList`，TS1098）；位置是 `<`。
  EmptyTypeParameterList,
  /// TypeScript：类型参数的修饰符不能用在这里（tsc `checkGrammarModifiers`：其他修饰符 TS1273，
  /// 函数的 `in`/`out` TS1274，接口与类型别名的 `const` TS1277，重复 TS1030，`out in` TS1029）；
  /// 位置是修饰符。
  InvalidTypeParameterModifier,
  /// TypeScript：constructor 或访问器带类型参数（tsc `checkGrammarConstructorTypeParameters` 的
  /// TS1092、`checkGrammarAccessor` 的 TS1094）；位置是类型参数列表。
  TypeParametersNotAllowed,
  /// 接口或对象类型的成员后缺少分隔符（tsc parser.go `parseTypeMemberSemicolon` 的 TS1005）。
  ExpectedMemberSeparator,
  /// TypeScript：接口或对象类型成员的修饰符不合法（tsc grammarchecks.go `checkGrammarModifiers`：
  /// 属性与方法签名上 `readonly` 之外的修饰符 TS1070，索引签名上 TS1071，方法签名上的 `readonly`
  /// TS1024，重复的 `readonly` TS1030；访问器签名上的 `readonly`、`abstract`、`async` 等以及顺序
  /// 错误）；位置是修饰符。
  InvalidTypeMemberModifier,
  /// TypeScript：索引签名的参数不合法（tsc `checkGrammarIndexSignatureParameters`：参数不是恰好一个
  /// TS1096，尾逗号 TS1025，剩余参数 TS1017，修饰符 TS1018，`?` TS1019，初始值 TS1020，缺少类型
  /// 注解 TS1022）。
  InvalidIndexSignatureParameter,
  /// TypeScript：索引签名参数的类型含字面量类型（TS1337），或不是 `string`、`number`、`symbol`
  /// （TS1268）；只报告从语法上就能确定的类型（tsc `checkGrammarIndexSignatureParameters`）。位置是
  /// 参数名。
  InvalidIndexSignatureParameterType,
  /// TypeScript：接口或对象类型的属性带初始值（tsc `checkGrammarProperty` 的 TS1246、TS1247）；
  /// 位置是初始值。
  PropertySignatureInitializer,
  /// TypeScript：接口或对象类型成员的计算属性名既不是字面量，也不是 `a`、`a.b` 形式的名称（tsc
  /// `checkGrammarForInvalidDynamicName`：接口 TS1169，对象类型 TS1170）；位置是 `[`。
  DynamicTypeMemberName,
  /// TypeScript：接口或对象类型中形如映射类型的成员 `[k in K]: T`（tsc `checkGrammarProperty` 的
  /// TS7061）；位置是首个成员。
  MappedTypeMember,
  /// TypeScript：条件类型的 `extends` 类型之外的 `infer`（tsc `checkInferType` 的 TS1338）；位置是
  /// `infer`。
  InferOutsideConditionalExtends,
  /// TypeScript：联合或交叉类型中没有加括号的函数类型、构造类型（tsc
  /// `parseFunctionOrConstructorTypeToError` 的 TS1385–TS1388）；位置是该类型。
  UnparenthesizedFunctionType,
  /// TypeScript：类型运算符 `readonly` 之后不是数组或元组类型（tsc `checkGrammarTypeOperatorNode` 的
  /// TS1354）；位置是 `readonly`。
  InvalidReadonlyType,
  /// TypeScript：类型运算符 `unique` 之后不是 `symbol`（tsc `checkGrammarTypeOperatorNode` 的
  /// TS1005）；位置是之后的类型。
  UniqueWithoutSymbol,
  /// TypeScript：`unique symbol` 只能作 `const` 变量语句中标识符的类型，或 `readonly` 属性签名、
  /// `static readonly` 字段的类型（tsc `checkGrammarTypeOperatorNode` 的 TS1330–TS1335）；位置是
  /// `unique`。tsc 的 checker 在没有解析错误时才报告，这里同样在文件结束时报告最早的一处。
  MisplacedUniqueSymbol,
  /// TypeScript：只能用在 JSDoc 注释中的类型 `*`、`?T`、`!T`（tsc `checkJSDocTypeIsInJsFile` 的
  /// TS8020、TS17020）。
  JsDocType,
  /// TypeScript：import 类型、`import type` 与 `export type` 声明的 `resolution-mode` 属性不是
  /// `"import"` 或 `"require"`（tsc `GetResolutionModeOverride` 的 TS1453）；位置是属性值。
  InvalidResolutionMode,
  /// TypeScript：不是 type-only 的 import 或 export 声明带 `resolution-mode` 属性（tsc
  /// `checkImportAttributes` 的 TS1454）；位置是 `with`。
  ResolutionModeOnValueImport,
  /// TypeScript：接口的第二个 `extends` 子句（tsc `checkGrammarInterfaceDeclaration`，TS1172）；
  /// 位置是 `extends`。
  DuplicateHeritageClause,
  /// TypeScript：接口的 `implements` 子句（tsc `checkGrammarInterfaceDeclaration`，TS1176）；位置是
  /// `implements`。
  InterfaceImplements,
  /// TypeScript：空的 `extends` 列表（tsc `checkGrammarHeritageClause` 的 TS1097，位置是列表之后的
  /// token）或列表的尾逗号（TS1009，位置是逗号）。
  InvalidHeritageList,
  /// 枚举成员之后不是 `,`、`=` 或 `}`（tsc parser.go `parseDelimitedList` 对 `PCEnumMembers` 报的
  /// TS1357）。
  EnumMemberSeparator,
  /// 这里不能换行：`declare type` 之后的名称（tsc parser.go `parseTypeAliasDeclaration`，TS1142）。
  LineBreakNotPermitted,
  /// 模块声明不在顶层或模块声明的体中（tsc checker.go `checkModuleDeclaration` 调用
  /// `checkGrammarModuleElementContext`：命名空间 TS1235，字符串名称的模块 TS1234）。
  NamespaceNotAtTopLevel,
  /// ambient 上下文之外以字符串命名的模块 `module "m" {}`（tsc `checkModuleDeclaration`，TS1035）。
  QuotedModuleName,
  /// `module "m" with { … }` 的名称不含 `*`，又不是模块增强（tsc binder.go
  /// `bindModuleDeclaration`，TS1550）；位置是名称。
  ModuleAttributesWithoutPattern,
  /// ambient 模块 `module "a*b*c"` 的名称含多个 `*`，又不是模块增强（tsc binder.go
  /// `bindModuleDeclaration`，TS5061）；位置是名称。
  MultipleModuleWildcards,
  /// 模块声明的 import attributes 类型中属性签名以外的成员（tsc grammarchecks.go
  /// `checkGrammarImportAttributesType`，TS1552）。
  ModuleAttributesMember,
  /// 模块声明的 import attribute 带 `readonly` 修饰符（同上，TS1558）。
  ReadonlyModuleAttribute,
  /// 模块声明的 import attribute 没有类型注解（同上，TS1553）；位置是整个成员。
  MissingModuleAttributeType,
  /// 模块声明的 import attribute 是可选的（同上，TS1556）；位置是整个成员。
  OptionalModuleAttribute,
  /// 模块声明的 import attribute 的名称不是标识符或字符串（同上，TS1554）。
  InvalidModuleAttributeName,
  /// 模块声明的 import attribute 以 `resolution-mode` 为键（同上，TS1557）。
  ResolutionModeModuleAttribute,
  /// 模块声明的 import attribute 的类型不是字符串字面量（同上，TS1555）；位置是类型。
  ModuleAttributeTypeNotString,
  /// `export` 修饰以字符串命名的模块或 `global`（tsc binder.go `bindModuleDeclaration`，
  /// TS2668）。
  ExportOnAmbientModule,
  /// 命名空间的体中带 `default` 修饰符的声明，例如 `namespace N { export default class C {} }`
  /// （tsc grammarchecks.go `checkGrammarModifiers`，TS1319）；位置是 `default`。以字符串命名的模块与
  /// `global` 的体中允许。
  DefaultExportInNamespace,
  /// ambient 模块中 `export =` 或 `export default` 的表达式不是标识符或限定名，例如
  /// `declare module "m" { export default 1; }`（tsc checker.go `checkExportAssignment` 的
  /// `grammarErrorOnNode`，TS2714）；位置是表达式。
  AmbientExportExpression,
  /// `import type` 同时有默认导入与具名绑定，例如 `import type a, { b } from "m"`（tsc grammarchecks.go
  /// `checkGrammarImportClause`，TS1363）；位置是 `type`。
  TypeOnlyImportWithDefaultAndNamed,
  /// `import type { … }` 或 `export type { … }` 中的说明符又带 `type` 修饰符（tsc grammarchecks.go
  /// `checkGrammarTypeOnlyNamedImportsOrExports`，TS2206、TS2207）；位置是该说明符的 `type`。
  TypeModifierInTypeOnlyList,
  /// JSX 文本中的 `>` 或 `}`（tsc scanner.go `ScanJsxTokenEx` 的 TS1382、TS1381），应写成
  /// `{'>'}`、`&gt;` 或 `{'}'}`、`&rbrace;`；位置是该字符。
  UnexpectedJsxTextCharacter { character: char },
  /// JSX 元素在源码末尾仍没有结束标签（tsc parser.go `parseJsxChild` 的 TS17008）；位置是开始标签的
  /// 名称。
  UnclosedJsxElement,
  /// JSX Fragment 在源码末尾仍没有 `</>`（同上 TS17014）；位置是 `<>`。
  UnclosedJsxFragment,
  /// JSX 结束标签的名称与开始标签不同，例如 `<a></b>`（tsc parser.go
  /// `parseJsxElementOrSelfClosingElementOrFragment` 的 TS17002、TS17008）；位置是结束标签的名称。
  JsxClosingTagMismatch,
  /// JSX Fragment 的结束标签带有名称，例如 `<></a>`（tsc parser.go `parseJsxClosingFragment` 的
  /// TS17015）；位置是名称。
  JsxFragmentClosingTagName,
  /// JSX 标签名或属性名中的 Unicode 转义（tsc parser.go `parseIdentifierNameErrorOnUnicodeEscapeSequence`
  /// 的 TS17021）；位置是名称。
  EscapeInJsxName,
  /// 表达式中并列的 JSX 元素，例如 `<a /><b />`、`<a /> < b`（tsc parser.go
  /// `parseJsxElementOrSelfClosingElementOrFragment` 的 TS2657）：JSX 元素之后的 `<` 总是开始另一个
  /// 元素，元素不能作 `<` 的左操作数；位置是第二个 `<`。
  AdjacentJsxElements,
  /// JSX 属性 `=` 之后不是字符串、`{` 或 JSX 元素（tsc parser.go `parseJsxAttributeValue` 的
  /// TS1145）；位置是该 token。
  ExpectedJsxAttributeValue,
  /// 同一个 JSX 元素的两个属性同名（tsc grammarchecks.go `checkGrammarJsxElement` 的 TS17001）；位置是
  /// 第二个属性名。展开属性不参与比较。
  DuplicateJsxAttribute,
  /// JSX 属性值是空的表达式容器 `{}`（同上 TS17000）；位置是 `{`。
  EmptyJsxAttributeExpression,
  /// JSX 表达式容器中的逗号表达式，例如 `{a, b}`（tsc grammarchecks.go `checkGrammarJsxExpression` 的
  /// TS18007）；位置是表达式。
  CommaInJsxExpression,
  /// `import type a = N.b`：import 别名不能是 type-only（tsc checker.go `checkImportEqualsDeclaration`
  /// 的 `grammarErrorOnNode`，TS1392）；位置是 `import`。`require(…)` 不受限制。
  TypeOnlyImportAlias,
  /// `export as namespace N;` 只能出现在作为模块的声明文件的顶层（tsc binder.go
  /// `bindNamespaceExportDeclaration` 的 TS1314、TS1315、TS1316，不区分是哪一条）；位置是
  /// `export`。
  GlobalModuleExportOutsideDeclarationFile,
  /// import 声明带 `export` 修饰符，例如 `export import a from "m"`（tsc checker.go
  /// `checkImportDeclaration`，TS1191）；位置是 `export`。`export import a = b` 是合法的。
  ImportDeclarationWithModifiers,
  /// 修饰符不能用在这里：顶层与模块声明的体之外的 `declare`（tsc grammarchecks.go
  /// `findFirstIllegalModifier`，TS1184）。
  ModifierNotAllowedHere,
  /// ambient 模块声明的体中的 `declare`（tsc `checkGrammarModifiers`，TS1038）。
  DeclareInAmbientContext,
  /// 声明文件顶层的变量、函数、class、枚举或模块声明没有 `declare` 或 `export` 修饰符（tsc
  /// grammarchecks.go `checkGrammarTopLevelElementForRequiredDeclareModifier`，TS1046）；位置是声明
  /// 的开头。
  MissingDeclareModifier,
  /// ambient 上下文中的非声明语句（tsc `checkGrammarStatementInAmbientContext`，TS1036）。
  StatementInAmbientContext,
  /// ambient 上下文中的函数体（tsc `checkGrammarStatementInAmbientContext`，TS1183）。
  ImplementationInAmbientContext,
  /// ambient 上下文中的 `async` 函数（tsc `checkGrammarModifiers`，TS1040）。
  AsyncInAmbientContext,
  /// ambient 上下文中的 generator（tsc `checkGrammarForGenerator`，TS1221）。
  GeneratorInAmbientContext,
  /// ambient 上下文中的 `using`、`await using` 声明，包括 `declare using`（tsc
  /// `checkGrammarVariableDeclarationList` 的 TS1545、TS1546 与 `checkGrammarModifiers`）。
  UsingInAmbientContext,
  /// ambient 上下文中 `var`、`let` 或带类型注解的变量的初始值（tsc `checkAmbientInitializer`，
  /// TS1039）。
  AmbientInitializer,
  /// ambient 上下文中没有类型注解的 `const` 的初始值不是字符串、数字、BigInt 或布尔字面量（tsc
  /// `checkAmbientInitializer`，TS1254）。
  AmbientConstInitializer,
  /// 函数体在源码末尾仍未闭合。
  UnterminatedFunctionBody,
  /// `return` 出现在函数体之外；[`SourceType::CommonJs`](crate::SourceType::CommonJs) 的 JavaScript 顶层
  /// 算作函数体。
  ReturnOutsideFunction,
  /// 未加括号的一元表达式作为 `**` 的左操作数。
  UnaryBeforeExponentiation,
  /// `??` 与 `||` 或 `&&` 混用而没有加括号；位置是冲突的操作数。
  MixedNullishCoalescing,
  /// `++`、`--` 的操作数不是可以赋值的目标。
  InvalidUpdateTarget,
  /// 赋值运算符的左侧不是可以赋值的目标，或根本不是 LeftHandSideExpression
  /// （如 `1 = 2`、`a + b = c`）；位置是左侧的起点。
  InvalidAssignmentTarget,
  /// 保留字用作名称。
  ReservedWordAsIdentifier,
  /// 参数重名：严格模式代码中的函数，以及任何箭头函数（ES2026 §15.2.1、§15.3.1 的
  /// UniqueFormalParameters）。
  DuplicateParameter,
  /// 严格模式下用 `eval` 或 `arguments` 作绑定名。
  RestrictedBindingIdentifier,
  /// 严格模式下更新 `eval` 或 `arguments`。
  RestrictedUpdateIdentifier,
  /// 严格模式下给 `eval` 或 `arguments` 赋值。
  RestrictedAssignmentIdentifier,
  /// 严格模式下 `delete` 的操作数是标识符引用（ES2026 §13.5.1.1；tsc 的 TS1102）。
  DeleteOfIdentifier,
  /// 不带标签的 `break` 不在循环内（ES2026 §14.9.1；tsc 的 TS1105）。
  BreakOutsideIteration,
  /// 不带标签的 `continue` 不在循环内（ES2026 §14.8.1；tsc 的 TS1104）。
  ContinueOutsideIteration,
  /// 外层已有同名的标签（ES2026 §14.13.1 ContainsDuplicateLabels；tsc 的 TS1114）；位置是
  /// 内层的标签。按解码后的名称比较，不跨越函数边界。
  DuplicateLabel,
  /// `break label` 的标签不在外层（ES2026 §14.9.1 ContainsUndefinedBreakTarget；tsc 的 TS1116、
  /// TS1107）；位置是 `break`。
  UndefinedBreakTarget,
  /// `continue label` 的标签不在外层，或不是循环的标签（ES2026 §14.8.1
  /// ContainsUndefinedContinueTarget；tsc 的 TS1115、TS1107）；位置是 `continue`。
  UndefinedContinueTarget,
  /// TypeScript 中标签语句的体是声明或 `var` 语句（tsc binder 的
  /// `checkStrictModeLabeledStatement` 报 TS1344）；位置是直接标记该声明的标签。
  LabelNotAllowedHere,
  /// `switch` 中出现第二个 `default` 子句（ES2026 §14.12 CaseBlock 至多一个 DefaultClause；tsc
  /// checker 的 `checkSwitchStatement` 报 TS1113）；位置是第二个 `default`。
  DuplicateDefaultClause,
  /// `try` 块之后既没有 `catch` 也没有 `finally`（ES2026 §14.15；tsc `parseTryStatement` 的
  /// TS1472）；位置是 `try` 块之后的 token。
  MissingCatchOrFinally,
  /// `throw` 与表达式之间换行（ES2026 §14.14 `[no LineTerminator here]`；tsc 的 TS1142）；
  /// 位置是 `throw` 的结束处。
  LineBreakAfterThrow,
  /// 严格模式代码中的 `with` 语句（ES2026 §14.11.1）；TypeScript 中总是报告（tsc binder 的
  /// `checkStrictModeWithStatement` 报 TS1101）。位置是 `with`。
  WithInStrictMode,
  /// 声明出现在只允许 Statement 的位置，例如 `if (a) const x = 1;`、`while (a) class C {}`
  /// （ES2026 §14 Statement 不含声明；tsc 的 TS1156）。
  DeclarationInStatementPosition,
  /// 同一作用域中的名称重复声明，且至少一处是 `let`、`const` 或 Module 顶层函数这类词法声明
  /// （ES2026 §14.2.1、§15.2.1、§16.1.1、§16.2.1.1）；位置是冲突中靠后的绑定名。
  /// 一般只在 JavaScript 模式下报告：tsc 的 TS2451、TS2300 来自 binder 的符号表，不是语法诊断。
  /// 例外是 catch 块直接声明的 `let`、`const` 与 catch 参数同名（ES2026 §14.15.1），tsc 的
  /// `checkCatchClause` 用 `grammarErrorOnNode` 报 TS2492，两种模式都报告。
  Redeclaration,
  /// `let`、`const`、`using` 或 `await using` 声明的绑定名是 `let`（ES2026 §14.3.1.1；tsc 的
  /// TS2480）。
  LetInLexicalBinding,
  /// `const` 声明缺少初始化（ES2026 §14.3.1.1；tsc 的 TS1155）；位置是绑定名。
  MissingConstInitializer,
  /// `using`、`await using` 声明缺少初始化（提案 explicit-resource-management；tsc 的 TS1155）；
  /// 位置是绑定名。
  MissingUsingInitializer,
  /// `using`、`await using` 声明的绑定是模式（提案的 `BindingList[~Pattern]`；tsc 的 TS1492）；
  /// 位置是模式的开头。
  UsingBindingPattern,
  /// `case`、`default` 子句的语句列表中直接出现 `using`、`await using` 声明（Test262
  /// `using-invalid-switchstatement-caseclause.js` 所引的早期错误；tsc 的 TS1547、
  /// TS1548）；位置是声明的开头。
  UsingInCaseClause,
  /// JavaScript Script 顶层的 `using` 声明（提案 §14.3.1.1 的早期错误）；位置是声明的开头。
  UsingAtScriptTopLevel,
  /// TypeScript：非 async 函数（含普通箭头函数）中的 `await using` 声明（tsc 总按声明解析，
  /// checker `checkGrammarAwaitOrAwaitUsing` 报 TS2852）；位置是 `await`。
  AwaitUsingOutsideAsyncFunction,
  /// TypeScript：不是模块的文件的顶层 `await using` 声明（tsc `checkGrammarAwaitOrAwaitUsing` 的
  /// TS2853；是否为模块见 `ast/parseoptions.go` 的 `isFileProbablyExternalModule`）；位置是 `await`。
  AwaitUsingAtScriptTopLevel,
  /// TypeScript：非 async 函数（含普通箭头函数）中的 AwaitExpression（tsc 在 `[~Await]` 中按前瞻
  /// 解析，checker `checkGrammarAwaitOrAwaitUsing` 报 TS1308）；位置是 `await`。
  AwaitExpressionOutsideAsyncFunction,
  /// TypeScript：不是模块的文件顶层的 AwaitExpression（tsc `checkGrammarAwaitOrAwaitUsing` 的
  /// TS1375）；位置是 `await`。
  AwaitExpressionAtScriptTopLevel,
  /// TypeScript：非 async 函数中的 `for await`（tsc `checkGrammarForInOrForOfStatement` 的 TS1103）；
  /// 位置是 `await`。
  ForAwaitOutsideAsyncFunction,
  /// TypeScript：不是模块的文件顶层的 `for await`（tsc `checkGrammarForInOrForOfStatement` 的
  /// TS1431）；位置是 `await`。
  ForAwaitAtScriptTopLevel,
  /// for-in 头部的 `using`、`await using` 声明（提案的 ForDeclaration 只在 for-of 中带
  /// `[+Using]`；tsc 的 TS1493、TS1494）；位置是声明的开头。
  UsingInForIn,
  /// for-in/of 的头部声明了多个变量（ES2026 §14.7.5 只允许一个 ForBinding；tsc 的 TS1091、
  /// TS1188）；位置是第二个声明符。
  ForInOfMultipleDeclarations,
  /// for-in/of 的头部声明带初始化（ES2026 §14.7.5；tsc 的 TS1189、TS1190）；位置是绑定名。
  /// 非严格 JavaScript 中的 `for (var x = a in b)` 按 Annex B.3.5 接受。
  ForInOfInitializer,
  /// for-of 的左侧表达式以 `let` 开头（ES2026 §14.7.5 `[lookahead ∉ { let, async of }]`）；
  /// 位置是左侧的起点。
  ForOfLeftStartsWithLet,
  /// for-of 的左侧是标识符 `async`（ES2026 §14.7.5 的同一前瞻限制；tsc checker
  /// `checkGrammarForInOrForOfStatement` 的 TS1106）；位置是 `async`。
  ForOfLeftIsAsync,
  /// `for await` 的头部不是 for-of 形式，例如 `for await (x in y)`、`for await (;;)`（ES2026
  /// §14.7.5 只有 ForInOfStatement 的 of 形式带 `await`）；位置是 `in` 或 `;`。
  ForAwaitWithoutOf,
  /// 参数中含 AwaitExpression，或 async 箭头函数的参数含 `await`（ES2026 §15.8.1、§15.3.1、
  /// §15.9.1；async 箭头头在 `[+Await]` 中重新解析，`await` 不能作名称）；位置是这个 `await`。
  AwaitInParameters,
  /// 参数中含 YieldExpression：generator 的参数（ES2026 §15.5.1、§15.6.1、§15.4.1），或
  /// `[+Yield]` 中箭头函数的参数（§15.3.1、§15.9.1）；位置是这个 `yield`。
  YieldInParameters,
  /// 箭头函数的 `=>` 之前换行（ES2026 §15.3、§15.9 的 `[no LineTerminator here]`；tsc checker
  /// `checkGrammarArrowFunction` 的 TS1200）；位置是 `=>`。
  LineTerminatorBeforeArrow,
  /// `=>` 之前的括号内容或 `async (…)` 的实参不能作箭头函数的参数，例如 `((a)) => 1`、
  /// `(a.b) => 1`（ES2026 §15.3.1、§15.9.1：cover 必须覆盖 ArrowFormalParameters）；
  /// 位置是那一项的起点。
  InvalidArrowParameter,
  /// 对象字面量中的 CoverInitializedName `{ a = 1 }` 没有成为解构模式（ES2026 §13.2.5.1；
  /// tsc checker `checkGrammarObjectLiteralExpression` 的 TS1312）；位置是 `=`。
  CoverInitializedName,
  /// 对象字面量中有两个 `__proto__: value` 形式的属性（ES2026 §13.2.5.1）；位置是第二个属性名。
  /// 对象字面量成为解构模式时不适用。
  DuplicateProto,
  /// TypeScript：对象字面量中两个同名的属性赋值（tsc `checkGrammarObjectLiteralExpression` 的
  /// TS1117）；位置是后一个属性名。
  DuplicateObjectProperty,
  /// TypeScript：对象字面量中两个同名的方法（同一函数的 TS2300）；位置是后一个方法名。
  DuplicateObjectMethod,
  /// TypeScript：对象字面量中同名的两个 getter 或两个 setter（同一函数的 TS1118）；位置是后一个名称。
  DuplicateObjectAccessor,
  /// TypeScript：对象字面量中同名的访问器与属性或方法（同一函数的 TS1119）；位置是后一个名称。
  ObjectPropertyAndAccessor,
  /// TypeScript：对象字面量中 `key: value` 属性的名称是 BigInt 字面量，例如 `({ 1n: a })`，
  /// 对象字面量成为解构赋值模式时同样适用（tsc `checkGrammarObjectLiteralExpression` 的 TS1539）；
  /// 位置是属性名。方法、访问器与 class 成员的 BigInt 名称合法。
  BigIntPropertyName,
  /// 解构赋值模式中的目标不能被赋值，例如 `[a + b] = c`、`[f()] = c`、`({ a() {} } = b)`
  /// （ES2026 §13.15.5.1 要求 AssignmentTargetType 为 simple）；位置是该目标的起点。
  InvalidDestructuringTarget,
  /// 剩余元素后面还有元素，例如 `[...a, b] = c`、`function f(...a, b) {}`（ES2026 §13.15.5、
  /// §14.3.3、§15.1 的文法；tsc 的 TS2462、TS1014）；位置是剩余元素的起点。
  RestElementNotLast,
  /// 剩余元素之后有尾逗号，例如 `[...a,] = b`、`(...a,) => 1`（ES2026 的同一文法；tsc 的
  /// TS1013）；位置是这个逗号。
  RestElementTrailingComma,
  /// 剩余元素带默认值，例如 `[...a = 1] = b`、`function f(...a = 1) {}`（ES2026 的同一文法；
  /// tsc 的 TS1186、TS1048）；位置是 `=` 或剩余元素的起点。
  RestElementInitializer,
  /// 对象模式的剩余元素是嵌套模式，例如 `({ ...{ a } } = b)`（ES2026 §13.15.5.1；tsc 的
  /// TS2501）；位置是嵌套模式的起点。
  ObjectRestPattern,
  /// 解构声明缺少初始化，例如 `var [a];`（ES2026 §14.3.1、§14.3.2 的文法；tsc 的 TS1182）；
  /// 位置是模式的起点。
  MissingDestructuringInitializer,
  /// 参数列表不是简单参数列表（含默认值、解构或剩余参数），函数体却有 `"use strict"` 指令
  /// （ES2026 §15.2.1、§15.3.1 等；tsc 的 TS1347）；位置是该指令。
  UseStrictWithNonSimpleParameters,
  /// getter 带参数，或 setter 不是恰好一个非剩余参数（ES2026 §15.4 的文法；tsc 的 TS1054、
  /// TS1049、TS1053）；位置是参数列表的 `(`。TypeScript 中 `this` 参数不计入个数，setter 的参数也
  /// 不能可选或带默认值（TS1051、TS1052）。
  InvalidAccessorParameters,
  /// `new.` 之后不是未转义的 `target`，例如 `new.foo`（ES2026 §13.3 NewTarget 的文法；tsc 的
  /// TS17012）；位置是 `.` 之后的名称。TypeScript 按解码后的名称比较，接受 `new.t\u0061rget`。
  InvalidMetaProperty,
  /// 普通函数之外的 `new.target`，包括顶层箭头函数中的（ES2026 §16.1.1、§16.2.1）；位置是
  /// `new`。[`SourceType::CommonJs`](crate::SourceType::CommonJs) 的顶层算作函数体。只有 JavaScript
  /// 报告：tsc 由 checker 的 `checkNewTargetMetaProperty` 以普通诊断报告 TS17013，不是语法诊断。
  NewTargetOutsideFunction,
  /// `import.` 之后不是未转义的 `meta`，例如 `import.foo`（ES2026 §13.3 ImportMeta 的文法；tsc 的
  /// TS17012）；位置是 `.` 之后的名称。TypeScript 按解码后的名称比较，接受 `import.m\u0065ta`。
  InvalidImportMeta,
  /// JavaScript Script 中的 `import.meta`（ES2026 §13.3.1：语法目标不是 Module）；位置是 `import`。
  /// TypeScript 不报告：tsc 的模块检测把含 `import.meta` 的文件当作模块，checker 的
  /// `checkImportMetaProperty` 按 `module` 选项报普通诊断。
  ImportMetaOutsideModule,
  /// JavaScript Script 或 CommonJS 中的 import 或 export 声明（ES2026 §16.1 ScriptBody 只含
  /// StatementList，ImportDeclaration 与 ExportDeclaration 只出现在 §16.2 的 ModuleItem 中）；位置是 `import` 或
  /// `export`。TypeScript 不报告：tsc 的模块检测把含 import、export 声明的文件当作模块。
  ModuleDeclarationOutsideModule,
  /// 顶层之外的 import 或 export 声明：函数体、块、子句或标签语句中（ES2026 §16.2 ModuleItem 只在
  /// ModuleItemList 中；tsc checker.go `checkImportDeclaration`、`checkExportDeclaration` 等经
  /// grammarchecks.go `checkGrammarModuleElementContext` 报 TS1232、TS1233，`export` 修饰的
  /// 声明由 `checkGrammarModifiers` 报 TS1184）；位置是 `import` 或 `export`。
  ModuleDeclarationNotAtTopLevel,
  /// JavaScript：同一个 `with { … }` 中重复的键（ES2026 §16.2.2.1 WithClauseToAttributes，按
  /// StringValue 比较，`type` 与 `"type"` 相同）；位置是后出现的键。tsc 没有相应的语法诊断
  /// （checker.go `checkImportAttributesExpression` 只建立对象类型），TypeScript 模式接受。
  DuplicateImportAttribute,
  /// JavaScript：ModuleExportName 是含孤立代理项的 StringLiteral，例如 `export { a as '\uD800' }`
  /// （ES2026 §16.2.1.1：IsStringWellFormedUnicode(SV) 为假是语法错误）；位置是该字符串。tsc 没有
  /// 相应的诊断（checker.go `checkModuleExportName` 只检查是否允许 StringLiteral 与 `--module`
  /// 设置），TypeScript 模式接受。
  IllFormedModuleExportName,
  /// 没有 `from` 的 `export { … }` 中，本地名是 StringLiteral，例如 `export { 'a' };`（ES2026
  /// §16.2.3.1：ReferencedBindings 不能含 StringLiteral；tsc checker.go `checkExportSpecifier` 经
  /// `checkModuleExportName` 以语法类诊断报 TS1003）；位置是该字符串。
  StringLocalExport,
  /// JavaScript：Module 的 ExportedNames 有重复，例如两个 `export default`，或
  /// `export { a, b as a }`（ES2026 §16.2.1.1，按 StringValue 比较）；位置是后出现的导出名，
  /// `export default` 的位置是 `export`。tsc 由 binder 的 `declareSymbol` 报 TS2300、TS2528，
  /// TypeScript 模式接受。
  DuplicateExport,
  /// JavaScript：没有 `from` 的 `export { name }` 导出了模块顶层没有声明的名称（ES2026 §16.2.1.1
  /// ExportedBindings）；位置是该名称。tsc 由 checker 报普通诊断（TS2304、TS2661），TypeScript
  /// 模式接受。
  UndeclaredExport,
  /// `new` 的 callee 之后紧跟 `?.`，例如 `new a?.b()`（ES2026 §13.3 的文法：OptionalChain 不能
  /// 位于 `new` 的 MemberExpression 中；tsc 的 TS1209）；位置是 `?.`。
  OptionalChainInNewCallee,
  /// 可选链中的带标签模板，例如 ``a?.`x` ``、``a?.b`x` ``（ES2026 §13.3.1.1 的 OptionalChain 早期
  /// 错误，模板前有换行也不插入分号；tsc grammarchecks.go `checkGrammarTaggedTemplateChain` 的
  /// TS1358）；位置是模板开头。
  OptionalChainTemplate,
  /// TypeScript：可选链中的私有名称，例如 `a?.b.#x`（parser.go `parsePropertyAccessExpressionRest`
  /// 的 TS18030）；位置是私有名称。ES2026 §13.3 允许 `?. PrivateIdentifier`，JavaScript 模式接受。
  PrivateNameInOptionalChain,
  /// TypeScript：实例化表达式之后的属性访问，例如 `f<T>.x`、`f<T>?.x`（parser.go
  /// `parsePropertyAccessExpressionRest` 的 TS1477）；位置是 `.` 或 `?.`。
  InstantiationExpressionPropertyAccess,
  /// class 体中有多个 constructor（ES2026 §15.7.1 PrototypePropertyNameList 中的
  /// `"constructor"` 不能多于一个）。tsc 的 TS2392 来自 checker 的普通诊断，TypeScript 模式接受。
  DuplicateConstructor,
  /// TypeScript：class 成员、参数或语句的修饰符不能用在这里、重复、顺序不对或不能组合（tsc grammarchecks.go
  /// `checkGrammarModifiers` 的 TS1024、TS1028–TS1031、TS1042、TS1044、TS1071、TS1079、TS1090、
  /// TS1146、TS1242–TS1244、TS1248、TS1253、TS1274、TS1275、TS18010、TS18019），例如 `declare declare var x`、
  /// `abstract declare class C {}`、`abstract interface I {}`、`declare import a = b`；位置是修饰符。
  /// 语句列表中的 `readonly in x`、`accessor as T` 等也报这个错误（parser.go `isStartOfStatement`，
  /// TS1128）。
  InvalidModifier,
  /// TypeScript：开始声明的上下文关键字含 Unicode 转义，例如 `ty\u0070e T = 1`（tsc parser.go
  /// `nextToken`，TS1260）；位置是该关键字。`global` 作为模块声明的名称解析，可以含转义。
  EscapedKeyword,
  /// TypeScript：`export =`、`export default` 或 `export { … }` 之类的 export 声明前有修饰符，例如
  /// `declare export = x`（tsc checker.go `checkExportAssignment` 的 TS1120、`checkExportDeclaration` 的
  /// TS1193，`export as namespace` 为 grammarchecks.go `findFirstIllegalModifier` 的 TS1184）；位置是
  /// 第一个修饰符。
  ExportWithModifiers,
  /// TypeScript：`namespace`、`module` 或 `type` 之后不是合法的名称，tsc 因此按表达式语句解析，在不能
  /// 插入分号处报错，例如 `module { }`、`type void = I`（parser.go `parseErrorForMissingSemicolonAfter`
  /// 的 TS1437、TS1439、TS2819、TS2457）；位置是名称处的 token。
  InvalidDeclarationName,
  /// TypeScript：`this` 参数带装饰器或修饰符（tsc parser.go `parseParameterEx` 的 TS1433），或参数属性
  /// 是绑定模式（`checkGrammarModifiers` 的 TS1187）、剩余参数（TS1317）；位置是参数的开头。
  InvalidParameterModifier,
  /// TypeScript：class 重复的 `extends`、`implements` 子句，`implements` 之后的 `extends`，或多于一个
  /// 基类（tsc `checkGrammarClassDeclarationHeritageClauses` 的 TS1172–TS1175）；位置是多余的子句或逗号。
  InvalidClassHeritage,
  /// TypeScript：`abstract` 访问器有函数体（tsc `checkGrammarAccessor`，TS1318）；位置是访问器的名称。
  AbstractAccessorImplementation,
  /// TypeScript：重载签名是 generator（tsc `checkGrammarForGenerator`，TS1222）；位置是函数声明的
  /// 开头或方法的名称。
  GeneratorOverload,
  /// constructor 是 getter、setter、generator 或 async 方法（ES2026 §15.7.1 的 SpecialMethod），
  /// 或者 TypeScript 中带 `async`、`static`、`override` 修饰符的 constructor（grammarchecks.go 的
  /// `checkGrammarModifiers`，TS1089）。
  InvalidConstructor,
  /// 字段名为 `constructor`，或 static 字段名为 `constructor`（ES2026 §15.7.1；tsc 的 TS18006）。
  ClassFieldNamedConstructor,
  /// 装饰器出现在不能装饰的位置（提案 decorators，<https://github.com/tc39/ecma262/pull/2417>；
  /// tsc grammarchecks.go `checkGrammarModifiers` 的 TS1206）：其后不是 class 声明，装饰
  /// constructor 或 static 块，以及 `export @d default class`；位置是首个装饰器。
  DecoratorNotAllowed,
  /// 装饰器表达式不是标识符、`.` 成员链、末尾至多一次调用，也没有用括号包住，例如 `@a().b`、
  /// `@'a'`（提案的 Decorator 产生式；tsc `checkGrammarDecorator` 的 TS1497）；位置是首个不能
  /// 出现的 token。
  InvalidDecoratorExpression,
  /// `export` 前后都有装饰器（提案 ExportDeclaration 的早期错误；tsc 的 TS8038）；位置是
  /// `export` 之后的首个装饰器。
  DecoratorsAroundExport,
  /// `accessor` 不在字段上，例如 `accessor m() {}`（提案的 FieldDefinition；tsc 的 TS1275）；
  /// TypeScript 中还有写在 `static` 之前（TS1029）、与 `?` 连用（TS1276）和用于索引签名
  /// （TS1071）；位置是成员的开头，有装饰器时是首个装饰器。
  InvalidAccessorModifier,
  /// static 方法或字段名为 `prototype`（ES2026 §15.7.1）。tsc 的 TS2699 来自 checker 的普通诊断，
  /// TypeScript 模式接受。
  StaticPrototype,
  /// class 字段初始值或 static 块中引用了 `arguments`（ES2026 §15.7.1 ContainsArguments，含其中的
  /// 箭头函数）。tsc 的 TS2815 来自 checker 的普通诊断，TypeScript 模式接受。
  ArgumentsInClassInitializer,
  /// `super` 之后不是实参或成员访问，例如 `super;`、`super?.x`，以及 JavaScript 的 `new super()`
  /// （ES2026 §13.3.7；tsc 的 TS17011）。
  UnexpectedSuper,
  /// TypeScript：`super<T>` 带类型实参（parser.go `parseSuperExpression` 的 TS2754）；位置是 `<`。
  SuperTypeArguments,
  /// JavaScript：方法、class 字段初始值与 static 块之外的 `super.x`、`super[x]`（ES2026 §15.2.1、
  /// §16.1.1、§16.2.1 的 Contains SuperProperty）。tsc 由 checker 报普通诊断，TypeScript 模式接受。
  SuperPropertyNotAllowed,
  /// JavaScript：派生类 constructor 之外的 `super(…)`（ES2026 §15.7.1、§13.2.5.1 的 HasDirectSuper，
  /// §15.2.1、§16.1.1 的 Contains SuperCall）。tsc 由 checker 报普通诊断，TypeScript 模式接受。
  SuperCallNotAllowed,
  /// class 的 static 块中的 AwaitExpression 或 `for await`（ES2026 §15.7.1 ContainsAwait；tsc 的
  /// TS18037、TS18038）。
  AwaitInStaticBlock,
  /// 类体之外的私有名称：两种模式下的 `#x in o`（tsc grammarchecks.go 的
  /// `checkGrammarPrivateIdentifierExpression`，TS18016），以及 JavaScript 的 `o.#x`（ES2026 §16.1.1
  /// 等的 AllPrivateIdentifiersValid）。
  PrivateNameOutsideClass,
  /// JavaScript：外层 class 都没有声明的私有名称（ES2026 §15.7.1、§16.1.1 的
  /// AllPrivateIdentifiersValid）。tsc 由 checker 报普通诊断，TypeScript 模式接受。
  UndeclaredPrivateName,
  /// JavaScript：同一个类体中重复的私有名称，同为 static 或同为非 static 的一对 getter、setter
  /// 除外（ES2026 §15.7.1）。tsc 由 binder 的符号表报告，TypeScript 模式接受。
  DuplicatePrivateName,
  /// `#constructor`（ES2026 §15.7.1；tsc binder 的 `checkPrivateIdentifier`，TS18012）。
  PrivateConstructorName,
  /// JavaScript：严格代码中 `delete` 的操作数是 `object.#name`（ES2026 §13.5.1.1）。tsc 的 TS18011
  /// 来自 checker，TypeScript 模式接受。
  DeletePrivateName,
  /// TypeScript：给私有方法赋值，即赋值、复合赋值、`++`/`--`、解构与 `for-in`/`for-of` 的目标是
  /// `object.#name`，而按词法作用域找到的 `#name` 声明是方法（tsc checker.go
  /// `checkPropertyAccessExpressionOrQualifiedName` 的 `grammarErrorOnNode`，TS2803）。JavaScript 中
  /// 这在运行时抛 TypeError，不是早期错误。
  PrivateMethodAssignment,
  /// 私有名称只能出现在 `.` 之后、成员名位置，或直接作关系运算 `#x in o` 的左项（ES2026
  /// §13.10）；例如 `#x;`、`(#x) in o`、`1 + #x in o`。
  UnexpectedPrivateName,
  /// 解析器无法判断输入是否合法，见 [`UnsupportedSyntax`]。
  Unsupported(UnsupportedSyntax),
}

impl ParseErrorKind {
  /// 是否确定输入违反了语法规则。
  ///
  /// 对实现上限和 [`Self::Unsupported`] 返回 `false`：这些拒绝不说明输入非法。
  ///
  /// ```
  /// use bumpalo::Bump;
  /// use unos_parser::parse;
  ///
  /// let arena = Bump::new();
  /// // 超出深度上限，是否合法未知
  /// assert!(!parse(&"(".repeat(300), &arena).unwrap_err().kind.is_syntax_error());
  /// // 确定非法的输入
  /// assert!(parse("var a = ;", &arena).unwrap_err().kind.is_syntax_error());
  /// ```
  #[must_use]
  pub fn is_syntax_error(&self) -> bool {
    !matches!(
      self,
      Self::SourceTooLarge | Self::NestingTooDeep { .. } | Self::Unsupported(_)
    )
  }

  /// 诊断文案是否带名称：位置是名称所在的 token（重复的 `export default` 是 `export`），
  /// 名称由 [`ParseError::name`](super::ParseError::name) 取回。
  #[must_use]
  pub const fn has_name(&self) -> bool {
    matches!(
      self,
      Self::ReservedWordAsIdentifier
        | Self::DuplicateParameter
        | Self::RestrictedBindingIdentifier
        | Self::RestrictedUpdateIdentifier
        | Self::RestrictedAssignmentIdentifier
        | Self::DeleteOfIdentifier
        | Self::DuplicateLabel
        | Self::Redeclaration
        | Self::DuplicateImportAttribute
        | Self::DuplicateExport
        | Self::UndeclaredExport
        | Self::UndeclaredPrivateName
        | Self::DuplicatePrivateName
        | Self::PrivateMethodAssignment
    )
  }

  /// 写出文案；`name` 是从源码取回的名称，`None` 时省略。不带名称的变体忽略 `name`。
  #[cold]
  pub(super) fn fmt_name(self, f: &mut fmt::Formatter<'_>, name: Option<&str>) -> fmt::Result {
    let Some(name) = name else {
      return f.write_str(match self {
        Self::ReservedWordAsIdentifier => "reserved word cannot be used as an identifier",
        Self::DuplicateParameter => "duplicate parameter name",
        Self::RestrictedBindingIdentifier => {
          "'eval' or 'arguments' cannot be a binding name in strict code"
        }
        Self::RestrictedUpdateIdentifier => {
          "'eval' or 'arguments' cannot be updated in strict code"
        }
        Self::RestrictedAssignmentIdentifier => {
          "'eval' or 'arguments' cannot be assigned in strict code"
        }
        Self::DeleteOfIdentifier => "'delete' cannot be applied to an identifier in strict code",
        Self::DuplicateLabel => "label has already been declared",
        Self::Redeclaration => "identifier has already been declared",
        Self::DuplicateImportAttribute => "import attribute is specified more than once",
        Self::DuplicateExport => "duplicate export name",
        Self::UndeclaredExport => "export is not defined in module",
        Self::UndeclaredPrivateName => "private name must be declared in an enclosing class",
        Self::DuplicatePrivateName => "private name has already been declared",
        Self::PrivateMethodAssignment => "cannot assign to a private method",
        other => return fmt::Display::fmt(&other, f),
      });
    };
    match self {
      Self::ReservedWordAsIdentifier => {
        write!(f, "reserved word '{name}' cannot be used as an identifier")
      }
      Self::DuplicateParameter => write!(f, "duplicate parameter name '{name}'"),
      Self::RestrictedBindingIdentifier => {
        write!(f, "'{name}' cannot be a binding name in strict code")
      }
      Self::RestrictedUpdateIdentifier => write!(f, "'{name}' cannot be updated in strict code"),
      Self::RestrictedAssignmentIdentifier => {
        write!(f, "'{name}' cannot be assigned in strict code")
      }
      Self::DeleteOfIdentifier => write!(
        f,
        "'delete' cannot be applied to identifier '{name}' in strict code"
      ),
      Self::DuplicateLabel => write!(f, "label '{name}' has already been declared"),
      Self::Redeclaration => write!(f, "identifier '{name}' has already been declared"),
      Self::DuplicateImportAttribute => {
        write!(f, "import attribute '{name}' is specified more than once")
      }
      Self::DuplicateExport => write!(f, "duplicate export of '{name}'"),
      Self::UndeclaredExport => write!(f, "export '{name}' is not defined in module"),
      Self::UndeclaredPrivateName => {
        write!(
          f,
          "private name '#{name}' must be declared in an enclosing class"
        )
      }
      Self::DuplicatePrivateName => write!(f, "private name '#{name}' has already been declared"),
      Self::PrivateMethodAssignment => {
        write!(f, "cannot assign to private method '#{name}'")
      }
      other => fmt::Display::fmt(&other, f),
    }
  }
}

impl fmt::Display for ParseErrorKind {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Self::SourceTooLarge => f.write_str("source exceeds 4 GiB"),
      Self::NestingTooDeep { limit } => {
        write!(f, "nesting depth exceeds the parser limit of {limit}")
      }
      Self::UnterminatedBlockComment => f.write_str("unterminated block comment"),
      Self::InvalidCharacter { character } => write!(f, "invalid character {character:?}"),
      Self::ExpectedUnicodeEscape => f.write_str("expected a Unicode escape"),
      Self::InvalidFourDigitUnicodeEscape => f.write_str("invalid 4-digit unicode escape"),
      Self::InvalidBracedUnicodeEscape => f.write_str("invalid braced unicode escape"),
      Self::InvalidIdentifierCodePoint => f.write_str("invalid identifier Unicode code point"),
      Self::InvalidIdentifierStart { character } => {
        write!(f, "{character:?} cannot start an identifier")
      }
      Self::InvalidIdentifierPart { character } => {
        write!(f, "{character:?} cannot continue an identifier")
      }
      Self::IdentifierStartAfterNumericLiteral => {
        f.write_str("a numeric literal cannot be immediately followed by an identifier")
      }
      Self::InvalidNumericSeparator => {
        f.write_str("numeric separators are only allowed between digits")
      }
      Self::ExpectedDigit => f.write_str("expected a digit in numeric literal"),
      Self::ShortUnicodeEscape => f.write_str("short unicode escape"),
      Self::InvalidUnicodeEscape => f.write_str("invalid unicode escape"),
      Self::UnicodeEscapeOutOfRange => f.write_str("unicode escape exceeds 0x10FFFF"),
      Self::InvalidHexEscape => f.write_str("invalid hexadecimal escape"),
      Self::UnterminatedEscape => f.write_str("unterminated escape"),
      Self::NewlineInStringLiteral => f.write_str("newline in string literal"),
      Self::UnterminatedString => f.write_str("unterminated string"),
      Self::UnterminatedTemplate => f.write_str("unterminated template literal"),
      Self::DigitEscapeInTemplate { character } => {
        write!(f, "escape sequence `\\{character}` is not allowed in a template literal")
      }
      Self::LegacyNumericLiteral => {
        f.write_str("legacy octal and leading-zero decimal literals are not allowed in strict mode code")
      }
      Self::LegacyEscapeInStrictMode { character } => {
        write!(f, "legacy escape sequence `\\{character}` is not allowed in strict mode code")
      }
      Self::UnterminatedRegExp => f.write_str("unterminated regular expression literal"),
      Self::InvalidRegExpFlag { flag } => write!(f, "unknown regular expression flag {flag:?}"),
      Self::DuplicateRegExpFlag { flag } => {
        write!(f, "duplicate regular expression flag {flag:?}")
      }
      Self::ConflictingRegExpFlags => {
        f.write_str("the `u` and `v` regular expression flags cannot be set together")
      }
      Self::InvalidRegExp(error) => write!(f, "invalid regular expression: {error}"),
      Self::UnexpectedToken { expected, found } => {
        write!(f, "expected {expected}, found {found}")
      }
      Self::ExpectedKeyword { keyword, found } => write!(f, "expected '{}', found {found}", keyword.as_str()),
      Self::ExpectedExpression => f.write_str("expected expression"),
      Self::ExpectedPropertyName => f.write_str("expected a property name after `.`"),
      Self::ExpectedType => f.write_str("expected a type"),
      Self::OptionalRestElement => f.write_str("a rest element cannot be optional"),
      Self::RequiredElementAfterOptional => {
        f.write_str("a required parameter or tuple element cannot follow an optional one")
      }
      Self::TupleElementAfterRest => {
        f.write_str("a rest or optional tuple element cannot follow a rest element")
      }
      Self::OptionalParameterInitializer => {
        f.write_str("a parameter cannot have a question mark and an initializer")
      }
      Self::InvalidDefiniteAssignment => f.write_str(
        "a definite assignment assertion requires a type annotation and no initializer",
      ),
      Self::ForInOfTypeAnnotation => f.write_str(
        "the variable declaration of a 'for...in' or 'for...of' statement cannot have a type annotation",
      ),
      Self::DynamicClassFieldName => f.write_str(
        "a computed class field name must be a literal or a reference to a name",
      ),
      Self::CatchTypeAnnotation => {
        f.write_str("a catch clause variable type annotation must be 'any' or 'unknown'")
      }
      Self::ReturnTypeNotAllowed => {
        f.write_str("a constructor or a setter cannot have a return type annotation")
      }
      Self::EmptyTypeParameterList => f.write_str("type parameter list cannot be empty"),
      Self::InvalidTypeParameterModifier => {
        f.write_str("this modifier cannot appear on this type parameter")
      }
      Self::TypeParametersNotAllowed => {
        f.write_str("a constructor or an accessor cannot have type parameters")
      }
      Self::ExpectedMemberSeparator => {
        f.write_str("expected a semicolon, comma, line break, or closing brace after member")
      }
      Self::InvalidTypeMemberModifier => {
        f.write_str("this modifier cannot appear on this type member")
      }
      Self::InvalidIndexSignatureParameter => f.write_str(
        "an index signature must have exactly one parameter with a type annotation and no modifier, '?', '...', initializer, or trailing comma",
      ),
      Self::InvalidIndexSignatureParameterType => f.write_str(
        "an index signature parameter type must be 'string', 'number', 'symbol', or a template literal type",
      ),
      Self::PropertySignatureInitializer => {
        f.write_str("an interface or type literal property cannot have an initializer")
      }
      Self::DynamicTypeMemberName => f.write_str(
        "a computed property name in an interface or type literal must be a literal or a reference to a name",
      ),
      Self::MappedTypeMember => {
        f.write_str("a mapped type may not declare properties or methods")
      }
      Self::InferOutsideConditionalExtends => f.write_str(
        "'infer' declarations are only permitted in the 'extends' clause of a conditional type",
      ),
      Self::UnparenthesizedFunctionType => f.write_str(
        "a function or constructor type must be parenthesized when used in a union or intersection type",
      ),
      Self::InvalidReadonlyType => f.write_str(
        "'readonly' type modifier is only permitted on array and tuple literal types",
      ),
      Self::UniqueWithoutSymbol => f.write_str("expected 'symbol' after 'unique'"),
      Self::MisplacedUniqueSymbol => f.write_str(
        "'unique symbol' is only allowed on const variables, readonly property signatures, and static readonly fields",
      ),
      Self::JsDocType => {
        f.write_str("JSDoc types can only be used inside documentation comments")
      }
      Self::InvalidResolutionMode => {
        f.write_str("'resolution-mode' should be either 'require' or 'import'")
      }
      Self::ResolutionModeOnValueImport => {
        f.write_str("'resolution-mode' can only be set for type-only imports")
      }
      Self::DuplicateHeritageClause => f.write_str("'extends' clause already seen"),
      Self::InterfaceImplements => {
        f.write_str("interface declaration cannot have 'implements' clause")
      }
      Self::InvalidHeritageList => {
        f.write_str("'extends' list cannot be empty or have a trailing comma")
      }
      Self::EnumMemberSeparator => {
        f.write_str("an enum member name must be followed by ',', '=', or '}'")
      }
      Self::LineBreakNotPermitted => f.write_str("line break not permitted here"),
      Self::NamespaceNotAtTopLevel => f.write_str(
        "a namespace or module declaration is only allowed at the top level of a file, namespace, or module",
      ),
      Self::QuotedModuleName => f.write_str("only ambient modules can use quoted names"),
      Self::ModuleAttributesWithoutPattern => f.write_str(
        "an ambient module declaration with import attributes must use a pattern name with an '*' character",
      ),
      Self::MultipleModuleWildcards => {
        f.write_str("an ambient module name can have at most one '*' character")
      }
      Self::ModuleAttributesMember => {
        f.write_str("an import attributes type may only contain property signatures")
      }
      Self::ReadonlyModuleAttribute => {
        f.write_str("an import attributes property cannot have a 'readonly' modifier")
      }
      Self::MissingModuleAttributeType => {
        f.write_str("an import attributes property must have a type annotation")
      }
      Self::OptionalModuleAttribute => {
        f.write_str("an import attributes property cannot be optional")
      }
      Self::InvalidModuleAttributeName => f.write_str(
        "an import attributes property must have a string literal or identifier name",
      ),
      Self::ResolutionModeModuleAttribute => {
        f.write_str("'resolution-mode' is not a valid key for an import attributes type")
      }
      Self::ModuleAttributeTypeNotString => f.write_str(
        "an import attributes property must have a string literal type annotation",
      ),
      Self::ExportOnAmbientModule => f.write_str(
        "'export' modifier cannot be applied to ambient modules and module augmentations",
      ),
      Self::DefaultExportInNamespace => {
        f.write_str("a default export can only be used in an ECMAScript-style module")
      }
      Self::AmbientExportExpression => f.write_str(
        "the expression of an export assignment must be an identifier or qualified name in an ambient context",
      ),
      Self::UnexpectedJsxTextCharacter { character } => {
        write!(f, "`{character}` cannot appear in JSX text; use an expression container or an HTML entity")
      }
      Self::UnclosedJsxElement => f.write_str("JSX element has no corresponding closing tag"),
      Self::UnclosedJsxFragment => f.write_str("JSX fragment has no corresponding closing tag"),
      Self::JsxClosingTagMismatch => f.write_str("expected corresponding JSX closing tag"),
      Self::JsxFragmentClosingTagName => {
        f.write_str("expected corresponding closing tag for JSX fragment")
      }
      Self::EscapeInJsxName => f.write_str("Unicode escape sequence cannot appear in a JSX name"),
      Self::AdjacentJsxElements => f.write_str("JSX expressions must have one parent element"),
      Self::ExpectedJsxAttributeValue => f.write_str("expected `{` or JSX element"),
      Self::DuplicateJsxAttribute => {
        f.write_str("JSX elements cannot have multiple attributes with the same name")
      }
      Self::EmptyJsxAttributeExpression => {
        f.write_str("JSX attributes must only be assigned a non-empty expression")
      }
      Self::CommaInJsxExpression => f.write_str("JSX expressions may not use the comma operator"),
      Self::TypeOnlyImportWithDefaultAndNamed => f.write_str(
        "a type-only import can specify a default import or named bindings, but not both",
      ),
      Self::TypeModifierInTypeOnlyList => f.write_str(
        "the 'type' modifier cannot be used on a named import or export when 'import type' or 'export type' is used on its statement",
      ),
      Self::TypeOnlyImportAlias => f.write_str("an import alias cannot use 'import type'"),
      Self::GlobalModuleExportOutsideDeclarationFile => f.write_str(
        "global module exports may only appear at the top level of declaration files that are modules",
      ),
      Self::ImportDeclarationWithModifiers => {
        f.write_str("an import declaration cannot have modifiers")
      }
      Self::ModifierNotAllowedHere => f.write_str("modifiers cannot appear here"),
      Self::DeclareInAmbientContext => {
        f.write_str("a 'declare' modifier cannot be used in an already ambient context")
      }
      Self::MissingDeclareModifier => f.write_str(
        "top-level declarations in declaration files must start with either a 'declare' or 'export' modifier",
      ),
      Self::StatementInAmbientContext => {
        f.write_str("statements are not allowed in ambient contexts")
      }
      Self::ImplementationInAmbientContext => {
        f.write_str("an implementation cannot be declared in ambient contexts")
      }
      Self::AsyncInAmbientContext => {
        f.write_str("the 'async' modifier cannot be used in an ambient context")
      }
      Self::GeneratorInAmbientContext => {
        f.write_str("generators are not allowed in an ambient context")
      }
      Self::UsingInAmbientContext => {
        f.write_str("'using' and 'await using' declarations are not allowed in ambient contexts")
      }
      Self::AmbientInitializer => f.write_str("initializers are not allowed in ambient contexts"),
      Self::AmbientConstInitializer => f.write_str(
        "a 'const' initializer in an ambient context must be a string or numeric literal or literal enum reference",
      ),
      Self::UnterminatedFunctionBody => f.write_str("unterminated function body"),
      Self::ReturnOutsideFunction => f.write_str("return is only valid inside a function"),
      Self::UnaryBeforeExponentiation => {
        f.write_str("unparenthesized unary expression cannot be the left operand of **")
      }
      Self::MixedNullishCoalescing => {
        f.write_str("`??` cannot be mixed with `||` or `&&` without parentheses")
      }
      Self::InvalidUpdateTarget => f.write_str("invalid operand for update operator"),
      Self::InvalidAssignmentTarget => f.write_str("invalid left-hand side in assignment"),
      Self::ReservedWordAsIdentifier
      | Self::DuplicateParameter
      | Self::RestrictedBindingIdentifier
      | Self::RestrictedUpdateIdentifier
      | Self::RestrictedAssignmentIdentifier
      | Self::DeleteOfIdentifier
      | Self::DuplicateLabel
      | Self::Redeclaration
      | Self::DuplicateImportAttribute
      | Self::DuplicateExport
      | Self::UndeclaredExport
      | Self::UndeclaredPrivateName
      | Self::DuplicatePrivateName
      | Self::PrivateMethodAssignment => self.fmt_name(f, None),
      Self::BreakOutsideIteration => f.write_str("'break' is only valid inside a loop"),
      Self::ContinueOutsideIteration => f.write_str("'continue' is only valid inside a loop"),
      Self::UndefinedBreakTarget => f.write_str("'break' must target an enclosing label"),
      Self::UndefinedContinueTarget => {
        f.write_str("'continue' must target the label of an enclosing loop")
      }
      Self::LabelNotAllowedHere => f.write_str("a label is not allowed here"),
      Self::DuplicateDefaultClause => {
        f.write_str("a 'default' clause cannot appear more than once in a 'switch' statement")
      }
      Self::MissingCatchOrFinally => f.write_str("'catch' or 'finally' expected"),
      Self::LineBreakAfterThrow => f.write_str("line break is not permitted after 'throw'"),
      Self::WithInStrictMode => f.write_str("'with' statements are not allowed in strict code"),
      Self::DeclarationInStatementPosition => {
        f.write_str("a declaration cannot be the body of a statement")
      }
      Self::LetInLexicalBinding => {
        f.write_str("'let' cannot be a name in lexical declarations")
      }
      Self::MissingConstInitializer => f.write_str("'const' declarations must be initialized"),
      Self::MissingUsingInitializer => {
        f.write_str("'using' and 'await using' declarations must be initialized")
      }
      Self::UsingBindingPattern => {
        f.write_str("'using' and 'await using' declarations may not have binding patterns")
      }
      Self::UsingInCaseClause => f.write_str(
        "'using' and 'await using' declarations are not allowed directly in 'case' or 'default' clauses",
      ),
      Self::UsingAtScriptTopLevel => {
        f.write_str("'using' declarations are not allowed at the top level of a script")
      }
      Self::AwaitUsingOutsideAsyncFunction => f.write_str(
        "'await using' statements are only allowed within async functions and at the top levels of modules",
      ),
      Self::AwaitUsingAtScriptTopLevel => f.write_str(
        "'await using' statements are only allowed at the top level of a file when that file is a module",
      ),
      Self::AwaitExpressionOutsideAsyncFunction => f.write_str(
        "'await' expressions are only allowed within async functions and at the top levels of modules",
      ),
      Self::AwaitExpressionAtScriptTopLevel => f.write_str(
        "'await' expressions are only allowed at the top level of a file when that file is a module",
      ),
      Self::ForAwaitOutsideAsyncFunction => f.write_str(
        "'for await' loops are only allowed within async functions and at the top levels of modules",
      ),
      Self::ForAwaitAtScriptTopLevel => f.write_str(
        "'for await' loops are only allowed at the top level of a file when that file is a module",
      ),
      Self::UsingInForIn => f.write_str(
        "the left side of a 'for...in' statement cannot be a 'using' or 'await using' declaration",
      ),
      Self::ForInOfMultipleDeclarations => {
        f.write_str("only a single variable declaration is allowed in a 'for...in' or 'for...of' statement")
      }
      Self::ForInOfInitializer => f.write_str(
        "the variable declaration of a 'for...in' or 'for...of' statement cannot have an initializer",
      ),
      Self::ForOfLeftStartsWithLet => {
        f.write_str("the left-hand side of a 'for...of' statement cannot start with 'let'")
      }
      Self::ForAwaitWithoutOf => f.write_str("'for await' is only valid with a 'for...of' head"),
      Self::AwaitInParameters => {
        f.write_str("'await' is not allowed in the parameters of an async function or arrow")
      }
      Self::YieldInParameters => {
        f.write_str("'yield' expressions are not allowed in parameters")
      }
      Self::LineTerminatorBeforeArrow => f.write_str("line terminator not permitted before arrow"),
      Self::InvalidArrowParameter => f.write_str("invalid arrow function parameter"),
      Self::ForOfLeftIsAsync => {
        f.write_str("the left-hand side of a 'for...of' statement may not be 'async'")
      }
      Self::CoverInitializedName => f.write_str(
        "'=' can only follow a property name when the object literal is a destructuring pattern",
      ),
      Self::DuplicateProto => {
        f.write_str("duplicate '__proto__' fields are not allowed in object literals")
      }
      Self::DuplicateObjectProperty => {
        f.write_str("an object literal cannot have multiple properties with the same name")
      }
      Self::DuplicateObjectMethod => {
        f.write_str("an object literal cannot have multiple methods with the same name")
      }
      Self::DuplicateObjectAccessor => f.write_str(
        "an object literal cannot have multiple get/set accessors with the same name",
      ),
      Self::ObjectPropertyAndAccessor => {
        f.write_str("an object literal cannot have property and accessor with the same name")
      }
      Self::BigIntPropertyName => f.write_str("a bigint literal cannot be used as a property name"),
      Self::InvalidDestructuringTarget => f.write_str("invalid destructuring assignment target"),
      Self::RestElementNotLast => f.write_str("a rest element must be last"),
      Self::RestElementTrailingComma => {
        f.write_str("a rest element may not have a trailing comma")
      }
      Self::RestElementInitializer => f.write_str("a rest element cannot have an initializer"),
      Self::ObjectRestPattern => {
        f.write_str("the rest element of an object pattern cannot be a pattern")
      }
      Self::MissingDestructuringInitializer => {
        f.write_str("a destructuring declaration must have an initializer")
      }
      Self::UseStrictWithNonSimpleParameters => f.write_str(
        "'use strict' directive cannot be used with a non-simple parameter list",
      ),
      Self::InvalidAccessorParameters => f.write_str(
        "a getter cannot have parameters and a setter must have exactly one parameter",
      ),
      Self::InvalidMetaProperty => f.write_str("the only valid meta property for new is new.target"),
      Self::NewTargetOutsideFunction => {
        f.write_str("new.target is only allowed in the body of a function")
      }
      Self::InvalidImportMeta => f.write_str("the only valid meta property for import is import.meta"),
      Self::ImportMetaOutsideModule => f.write_str("import.meta is only allowed in a module"),
      Self::ModuleDeclarationOutsideModule => {
        f.write_str("import and export declarations are only allowed in a module")
      }
      Self::ModuleDeclarationNotAtTopLevel => {
        f.write_str("import and export declarations can only be used at the top level of a module")
      }
      Self::IllFormedModuleExportName => {
        f.write_str("a module export name cannot contain a lone surrogate")
      }
      Self::StringLocalExport => f.write_str(
        "a string literal cannot be used as an exported binding without 'from'",
      ),
      Self::OptionalChainInNewCallee => {
        f.write_str("an optional chain cannot follow the callee of a new expression")
      }
      Self::OptionalChainTemplate => {
        f.write_str("tagged template expressions are not permitted in an optional chain")
      }
      Self::PrivateNameInOptionalChain => {
        f.write_str("an optional chain cannot contain private identifiers")
      }
      Self::InstantiationExpressionPropertyAccess => {
        f.write_str("an instantiation expression cannot be followed by a property access")
      }
      Self::DuplicateConstructor => f.write_str("a class may only have one constructor"),
      Self::ExportWithModifiers => f.write_str("an export assignment or declaration cannot have modifiers"),
      Self::InvalidDeclarationName => {
        f.write_str("a namespace or type alias must be given a valid name")
      }
      Self::InvalidModifier => {
        f.write_str("this modifier cannot be used here or in this order with the other modifiers")
      }
      Self::EscapedKeyword => f.write_str("keywords cannot contain escape characters"),
      Self::InvalidParameterModifier => f.write_str(
        "modifiers cannot be applied to 'this' parameters, binding patterns, or rest parameters",
      ),
      Self::InvalidClassHeritage => f.write_str(
        "a class may have one 'extends' clause with a single class, followed by one 'implements' clause",
      ),
      Self::AbstractAccessorImplementation => {
        f.write_str("an abstract accessor cannot have an implementation")
      }
      Self::GeneratorOverload => {
        f.write_str("an overload signature cannot be declared as a generator")
      }
      Self::InvalidConstructor => f.write_str(
        "a class constructor cannot be a getter, setter, generator, async or static method",
      ),
      Self::ClassFieldNamedConstructor => {
        f.write_str("classes may not have a field named 'constructor'")
      }
      Self::DecoratorNotAllowed => f.write_str("decorators are not valid here"),
      Self::InvalidDecoratorExpression => {
        f.write_str("this decorator expression must be enclosed in parentheses")
      }
      Self::DecoratorsAroundExport => f.write_str(
        "decorators may not appear after 'export' if they also appear before 'export'",
      ),
      Self::InvalidAccessorModifier => {
        f.write_str("the 'accessor' modifier can only appear directly before a class field name")
      }
      Self::StaticPrototype => {
        f.write_str("classes may not have a static member named 'prototype'")
      }
      Self::ArgumentsInClassInitializer => f.write_str(
        "'arguments' is not allowed in class field initializers or static initialization blocks",
      ),
      Self::UnexpectedSuper => {
        f.write_str("'super' must be followed by an argument list or member access")
      }
      Self::SuperTypeArguments => f.write_str("'super' may not use type arguments"),
      Self::SuperPropertyNotAllowed => {
        f.write_str("'super' property access is only valid inside methods")
      }
      Self::SuperCallNotAllowed => f.write_str(
        "'super' calls are only valid in the constructor of a class with an 'extends' clause",
      ),
      Self::AwaitInStaticBlock => {
        f.write_str("'await' is not allowed in class static initialization blocks")
      }
      Self::PrivateNameOutsideClass => {
        f.write_str("private names are only valid inside class bodies")
      }
      Self::PrivateConstructorName => f.write_str("'#constructor' is a reserved word"),
      Self::DeletePrivateName => {
        f.write_str("private fields cannot be deleted")
      }
      Self::UnexpectedPrivateName => f.write_str(
        "a private name can only follow '.' or be the left operand of 'in'",
      ),
      Self::Unsupported(syntax) => syntax.fmt(f),
    }
  }
}
