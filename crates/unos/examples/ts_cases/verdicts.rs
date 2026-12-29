//! 产生位置不明的诊断（[`super::codes::Class::Mixed`]）的判定。
//!
//! 这些诊断码既由语法类位置报告，又由普通诊断报告；基线不记录产生位置，但诊断所在的源码能说明是哪
//! 一种。绝大多数 TS2300 是普通诊断，见 [`ORDINARY`]；其余逐个文件对照诊断位置与 tsc 源码判定，列入
//! [`ACCEPT`] 或 [`REJECT`]。源文件的写法同 `differences.rs`；判定对结论不起作用时即为过时，运行器报错。
//! 语法类诊断取决于类型信息的（例如 class 之外的 `a.#b`），列入 [`REJECT`]，再列入 `differences.rs`。

use super::differences::split;

/// 默认按普通诊断处理的诊断码，个别文件是语法类时列入 [`REJECT`]。
///
/// - TS2300：语法类只有 grammarchecks.go `checkGrammarObjectLiteralExpression` 对对象字面量中重复的方法
///   报告，其余是 binder 与 checker 的重复声明、重复成员。
pub const ORDINARY: &[u32] = &[2300];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
  /// 都是普通诊断。
  Accept,
  /// 至少一处是语法类诊断。
  Reject,
}

/// 产生位置不明的诊断都是普通诊断。
const ACCEPT: &[&str] = &[
  // TS2427、TS2457：名称能解析，由 checker.go `checkInterfaceDeclaration`、`checkTypeAliasDeclaration`
  // 报告。parser 只在 `interface`、`type` 之后缺少合法名称时报告。
  "compiler/InterfaceDeclaration8.ts",
  "compiler/primitiveTypeAsInterfaceName.ts",
  "compiler/primitiveTypeAsInterfaceNameGeneric.ts",
  "compiler/typeNamedUndefined1.ts",
  "compiler/typeNamedUndefined2.ts",
  "compiler/undefinedTypeAssignment1.ts",
  "compiler/undefinedTypeAssignment4.ts",
  "conformance/es6/Symbols/symbolType20.ts",
  "conformance/parser/ecmascript5/InterfaceDeclarations/parserInterfaceDeclaration8.ts",
  // TS1136、TS1186：解构赋值的目标由 checker.go `checkObjectLiteralDestructuringPropertyAssignment`、
  // `checkArrayLiteralDestructuringElementAssignment` 检查。
  "compiler/malformedObjectDestructuringAssignmentESDecorators.ts",
  "conformance/es6/destructuring/restElementWithInitializer2.ts",
  // TS18016：类型成员的私有名称由 checker.go `checkPropertySignature`、`checkMethodDeclaration` 报告。
  "conformance/classes/members/privateNames/privateNameAndPropertySignature.ts",
  // TS1228：位置不当的类型谓词由 checker.go `checkTypePredicate` 报告。
  "conformance/controlFlow/assertionTypePredicates1.ts",
  "conformance/expressions/typeGuards/typeGuardOfFormThisMember.ts",
  "conformance/expressions/typeGuards/typeGuardOfFormThisMemberErrors.ts",
  "conformance/expressions/typeGuards/typePredicateOnVariableDeclaration01.ts",
  // TS2880：动态导入第二个实参中的 `assert` 由 checker.go `checkImportCallExpression` 报告。
  "conformance/importSource/importSource17.ts [index.ts]",
  // TS1319：命名空间中的 `export default 表达式` 由 checker.go `checkExportAssignment` 报告。
  "conformance/parser/ecmascript5/ExportAssignments/parserExportAssignment9.ts",
];

/// 产生位置不明的诊断中有语法类诊断。
const REJECT: &[&str] = &[
  // TS1539：grammarchecks.go `checkGrammarObjectLiteralExpression`，对象字面量的 BigInt 属性名。
  "compiler/bigintPropertyName.ts [a.ts]",
  // TS1319：grammarchecks.go `checkGrammarModifiers`，命名空间中带 `default` 修饰符的声明。
  "compiler/exportDefaultClassInNamespace.ts",
  "compiler/exportDefaultFunctionInNamespace.ts",
  "conformance/classes/propertyMemberDeclarations/staticPropertyNameConflicts.ts",
  // TS2880：parser.go `tryParseImportAttributes`、`parseExportDeclaration` 与 `parseImportType`。
  "compiler/importAssertionsDeprecated.ts [/a.ts]",
  "compiler/importAssertionsDeprecated.ts [/b.ts]",
  "compiler/importAssertionsDeprecated.ts [/c.ts]",
  "compiler/importAssertionsDeprecatedIgnored.ts [/a.ts]",
  "compiler/importAssertionsDeprecatedIgnored.ts [/b.ts]",
  "compiler/importAssertionsDeprecatedIgnored.ts [/c.ts]",
  "compiler/importTypeAssertionDeprecation.ts [/main.ts]",
  "compiler/importTypeAssertionDeprecationIgnored.ts [/main.ts]",
  "conformance/node/nodeModulesImportTypeModeDeclarationEmitErrors1.ts [/other2.ts]",
  "conformance/node/nodeModulesImportTypeModeDeclarationEmitErrors1.ts [/other5.ts]",
  // TS1136：parser.go `parsingContextErrors`，对象字面量中连续的逗号。
  "compiler/parseErrorDoubleCommaInCall.ts",
  // TS5061：binder.go `bindModuleDeclaration`；另一处针对 tsconfig 的 `paths`。
  "conformance/ambient/ambientDeclarationsPatterns_tooManyAsterisks.ts",
  // TS18016：对象字面量的私有名称由 grammarchecks.go `checkGrammarObjectLiteralExpression` 报告；
  // class 之外的 `a.#b` 由 checker.go `checkPropertyAccessExpressionOrQualifiedName` 在 `a` 的类型是 any
  // 时用 `grammarErrorOnNode` 报告。
  "conformance/classes/members/privateNames/privateNameBadDeclaration.ts",
  "conformance/classes/members/privateNames/privateNameInObjectLiteral-1.ts",
  "conformance/classes/members/privateNames/privateNameInObjectLiteral-2.ts",
  "conformance/classes/members/privateNames/privateNameInObjectLiteral-3.ts",
  "conformance/classes/members/privateNames/privateNameJsBadDeclaration.ts [privateNameJsPrototype.js]",
  "conformance/classes/members/privateNames/privateNameBadAssignment.ts",
  "conformance/classes/members/privateNames/privateNameJsBadAssignment.ts [privateNameJsBadAssignment.js]",
  "conformance/esDecorators/esDecorators-privateFieldAccess.ts",
  // TS2427：parser.go `parseErrorForMissingSemicolonAfter`，`interface void {}` 中 `void` 不是名称。
  "conformance/interfaces/interfaceDeclarations/interfacesWithPredefinedTypesAsNames.ts",
  // TS1186、TS2462：绑定模式由 grammarchecks.go `checkGrammarBindingElement` 报告。
  "conformance/es6/destructuring/restElementWithInitializer1.ts",
  "conformance/types/rest/objectRestNegative.ts",
  "conformance/types/rest/objectRestPropertyMustBeLast.ts",
  "conformance/types/rest/restElementMustBeLast.ts",
  // TS2300：对象字面量中重复的方法，见 [`ORDINARY`]。
  "conformance/types/objectTypeLiteral/callSignatures/stringLiteralTypesInImplementationSignatures2.ts",
];

/// 全部名单项：判定、用例路径、源文件名。
pub fn all() -> impl Iterator<Item = (Verdict, &'static str, &'static str)> {
  let entries = |verdict, list: &'static [&'static str]| {
    list.iter().map(move |entry| {
      let (case, unit) = split(entry);
      (verdict, case, unit)
    })
  };
  entries(Verdict::Accept, ACCEPT).chain(entries(Verdict::Reject, REJECT))
}

/// 用例 `case` 中的源文件 `unit` 在名单中时返回判定。
pub fn verdict(case: &str, unit: &str) -> Option<Verdict> {
  all()
    .find(|&(_, listed, name)| listed == case && name == unit)
    .map(|(verdict, ..)| verdict)
}
