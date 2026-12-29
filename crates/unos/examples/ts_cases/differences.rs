//! 与 tsc 结论不同、已逐个核实的源文件，按原因分组；不计入通过率。原因有两类：单文件解析器无法判定；
//! JavaScript 模式只以 ECMA-262 为准，而 tsc 与它不同。
//!
//! 做法同 Yuku 的差异名单：逐个文件列出，过时即报错（见 [`super::stale_differences`]），以后的改动不会
//! 悄悄落进名单。加入新的一项之前，须在 tsc 源码中确认诊断的产生位置确实取决于该原因，或确认 ECMA-262 的结论。

/// 原因与它的源文件。源文件写用例路径；用例含多个 `@filename` 时再写 ` [文件名]`，与 `--list-failures`
/// 的写法相同。
const DIFFERENCES: &[(&str, &[&str])] = &[
  // grammarchecks.go `checkGrammarIndexSignatureParameters` 对键类型求值（TS1268、TS1337），
  // `checkAmbientInitializer` 看属性访问的类型是不是枚举（TS1254）。解析器接受形状合法的写法。
  (
    "取决于类型：索引签名的键与 ambient 初始值",
    &[
      "compiler/ambientConstInitializerNonEnumReference.ts [a.d.ts]",
      "compiler/declarationEmitIndexTypeNotFound.ts",
      "compiler/genericIndexTypeHasSensibleErrorMessage.ts",
      "conformance/types/specifyingTypes/typeReferences/genericTypeReferenceWithoutTypeArgument.d.ts",
      "conformance/types/specifyingTypes/typeReferences/genericTypeReferenceWithoutTypeArgument.ts",
      "conformance/types/specifyingTypes/typeReferences/genericTypeReferenceWithoutTypeArgument2.ts",
      "conformance/types/specifyingTypes/typeReferences/genericTypeReferenceWithoutTypeArgument3.ts",
    ],
  ),
  // grammarchecks.go `checkGrammarObjectLiteralExpression` 由类型得到计算属性名的值（TS1117）；
  // checker.go `checkCatchClause` 要求注解的类型是 any 或 unknown（TS1196），`Error` 可能是别名。
  (
    "取决于类型：重复的计算属性名与 catch 参数",
    &[
      "compiler/duplicateObjectLiteralProperty_computedName2.ts",
      "compiler/duplicateObjectLiteralProperty_computedName3.ts [b.ts]",
      "conformance/es6/Symbols/symbolProperty36.ts",
      "conformance/parser/ecmascript5/CatchClauses/parserCatchClauseWithTypeAnnotation1.ts",
    ],
  ),
  // checker.go `checkPropertyAccessExpressionOrQualifiedName` 只在 `a` 的类型是 any 时把 class 之外的
  // `a.#b` 报为语法类诊断（TS18016），其他类型报普通诊断。
  (
    "取决于类型：class 之外访问私有名称",
    &[
      "conformance/classes/members/privateNames/privateNameBadAssignment.ts",
      "conformance/esDecorators/esDecorators-privateFieldAccess.ts",
    ],
  ),
  // grammarchecks.go `checkGrammarModifiers` 按 `legacyDecorators` 判定（ast/utilities.go
  // `NodeCanBeDecorated`，TS1206、TS1207）。两种设置各自允许的位置，解析器都接受。
  (
    "取决于 experimentalDecorators",
    &[
      "compiler/classExpressionWithDecorator1.ts",
      "compiler/parameterDecoratorsEmitCrash.ts",
      "compiler/useBeforeDeclaration_classDecorators.2.ts",
      "conformance/classes/members/privateNames/privateNamesAndDecorators.ts",
      "conformance/classes/propertyMemberDeclarations/autoAccessorExperimentalDecorators.ts",
      "conformance/decorators/class/accessor/decoratorOnClassAccessor7.ts",
      "conformance/esDecorators/classDeclaration/fields/esDecorators-classDeclaration-fields-nonStaticAbstract.ts",
      "conformance/esDecorators/classDeclaration/fields/esDecorators-classDeclaration-fields-nonStaticAbstractAccessor.ts",
      "conformance/esDecorators/classDeclaration/fields/esDecorators-classDeclaration-fields-nonStaticAmbient.ts",
    ],
  ),
  // grammarchecks.go `checkGrammarImportCallExpression` 只在部分 `module` 下禁止 `import(x,)` 的尾逗号
  // （TS1009）；`checkGrammarForUseStrictSimpleParameterList` 从 `target` ES2016 起才报 TS1347，解析器
  // 按 ECMA-262 总是报错。
  (
    "取决于 module 或 target",
    &[
      "compiler/dynamicImportTrailingComma.ts",
      "conformance/functions/functionWithUseStrictAndSimpleParameterList.ts",
    ],
  ),
  // 重复声明、未声明的导出与私有名称、class 之外的私有名称、没有 `extends` 的 `super()`、名为 `this`
  // 的参数与 `declare var`，ECMA-262 都不允许；基线中没有对应的语法类诊断。
  (
    "JavaScript：ECMA-262 拒绝，tsc 不报语法类诊断",
    &[
      "compiler/checkSuperCallBeforeThisAccessing9.ts [noSuperInJSDocExtends.js]",
      "compiler/jsFileCompilationBindDuplicateIdentifier.ts [a.js]",
      "compiler/jsFileCompilationWithoutJsExtensions.ts [a.js]",
      "compiler/jsdocThisTagWithThisParameter.ts [bug.js]",
      "compiler/usedImportNotElidedInJs.ts [test.js]",
      "conformance/classes/members/privateNames/privateNameImplicitDeclaration.ts [privateNameImplicitDeclaration.js]",
      "conformance/salsa/importingExportingTypes.ts [/index.js]",
      "conformance/salsa/plainJSRedeclare.ts [plainJSRedeclare.js]",
      "conformance/salsa/plainJSRedeclare2.ts [plainJSRedeclare.js]",
      "conformance/salsa/plainJSRedeclare3.ts [plainJSRedeclare.js]",
      "conformance/salsa/privateIdentifierExpando.ts [privateIdentifierExpando.js]",
    ],
  ),
  // tsc 对 JavaScript 也按严格模式检查（binder.go `checkStrictModeEvalOrArguments` 的 TS1100、
  // `checkStrictModeLabeledStatement` 的 TS1344），并检查 JSDoc 中的类型（TS1016、TS1331）；
  // 按 ECMA-262，这些源码都合法。
  (
    "JavaScript：ECMA-262 接受，tsc 按严格模式或 JSDoc 报错",
    &[
      "compiler/argumentsReferenceInObjectLiteral_Js.ts [/a.js]",
      "compiler/jsFileCompilationBindReachabilityErrors.ts [a.js]",
      "conformance/jsdoc/checkJsdocOptionalParamOrder.ts [0.js]",
      "conformance/jsdoc/jsdocParseBackquotedParamName.ts [a.js]",
      "conformance/types/uniqueSymbol/uniqueSymbolsDeclarationsInJsErrors.ts [uniqueSymbolsDeclarationsInJsErrors.js]",
    ],
  ),
];

/// 名单中的一项拆成用例路径与源文件名。
pub fn split(entry: &'static str) -> (&'static str, &'static str) {
  match entry.split_once(" [") {
    Some((case, unit)) => (case, unit.trim_end_matches(']')),
    None => (entry, entry.rsplit('/').next().unwrap_or(entry)),
  }
}

/// 全部名单项：原因、用例路径、源文件名。
pub fn all() -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
  DIFFERENCES.iter().flat_map(|(reason, entries)| {
    entries.iter().map(|entry| {
      let (case, unit) = split(entry);
      (*reason, case, unit)
    })
  })
}

/// 用例 `case` 中的源文件 `unit` 在名单中时返回原因。
pub fn reason(case: &str, unit: &str) -> Option<&'static str> {
  all()
    .find(|&(_, listed, name)| listed == case && name == unit)
    .map(|(reason, ..)| reason)
}
