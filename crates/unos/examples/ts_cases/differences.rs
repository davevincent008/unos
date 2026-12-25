//! 与 tsc 结论不同、已核实无法由单文件解析器判定的源文件，按原因分组；不计入通过率。
//!
//! 做法同 Yuku 的差异名单：逐个文件列出，过时即报错（见 [`super::stale_differences`]），以后的改动不会
//! 悄悄落进名单。加入新的一项之前，须在 tsc 源码中确认诊断的产生位置确实取决于该原因。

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
];

/// 名单中的一项拆成用例路径与源文件名。
fn split(entry: &'static str) -> (&'static str, &'static str) {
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
