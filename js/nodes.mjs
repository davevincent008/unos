// 遍历语法树用的节点表，由 crates/unos-parser/src/estree 的映射表生成。设置 UNOS_BLESS=1 运行
// unos-parser 的测试来重写，不要手改。
//
// - CHILD_KEYS：存放子节点的字段，按源码顺序。
// - CHILD_VISITORS：依次以 `visit(ctx, 值, 字段名)` 访问这些字段，`visit` 返回 false 时停止。没有子节点的种类
//   与模板不在其中。
// - OPTIONAL_KEYS：可以为 null 的子节点字段。
// - ALIASES：`walk` 中代表多种节点的名称。

// BEGIN GENERATED
export const CHILD_KEYS = {
    __proto__: null,
    AccessorProperty: ["decorators", "key", "typeAnnotation", "value"],
    ArrayExpression: ["elements"],
    ArrayPattern: ["decorators", "elements", "typeAnnotation"],
    ArrowFunctionExpression: ["typeParameters", "params", "returnType", "body"],
    AssignmentExpression: ["left", "right"],
    AssignmentPattern: ["decorators", "left", "typeAnnotation", "right"],
    AwaitExpression: ["argument"],
    BinaryExpression: ["left", "right"],
    BlockStatement: ["body"],
    BreakStatement: ["label"],
    CallExpression: ["callee", "typeArguments", "arguments"],
    CatchClause: ["param", "body"],
    ChainExpression: ["expression"],
    ClassBody: ["body"],
    ClassDeclaration: ["decorators", "id", "typeParameters", "superClass", "superTypeArguments", "implements", "body"],
    ClassExpression: ["decorators", "id", "typeParameters", "superClass", "superTypeArguments", "implements", "body"],
    ConditionalExpression: ["test", "consequent", "alternate"],
    ContinueStatement: ["label"],
    DebuggerStatement: [],
    Decorator: ["expression"],
    DoWhileStatement: ["body", "test"],
    EmptyStatement: [],
    ExportAllDeclaration: ["exported", "source", "attributes"],
    ExportDefaultDeclaration: ["declaration"],
    ExportNamedDeclaration: ["declaration", "specifiers", "source", "attributes"],
    ExportSpecifier: ["local", "exported"],
    ExpressionStatement: ["expression"],
    ForInStatement: ["left", "right", "body"],
    ForOfStatement: ["left", "right", "body"],
    ForStatement: ["init", "test", "update", "body"],
    FunctionDeclaration: ["id", "typeParameters", "params", "returnType", "body"],
    FunctionExpression: ["id", "typeParameters", "params", "returnType", "body"],
    Hashbang: [],
    Identifier: ["decorators", "typeAnnotation"],
    IfStatement: ["test", "consequent", "alternate"],
    ImportAttribute: ["key", "value"],
    ImportDeclaration: ["specifiers", "source", "attributes"],
    ImportDefaultSpecifier: ["local"],
    ImportExpression: ["source", "options"],
    ImportNamespaceSpecifier: ["local"],
    ImportSpecifier: ["imported", "local"],
    JSXAttribute: ["name", "value"],
    JSXClosingElement: ["name"],
    JSXClosingFragment: [],
    JSXElement: ["openingElement", "children", "closingElement"],
    JSXEmptyExpression: [],
    JSXExpressionContainer: ["expression"],
    JSXFragment: ["openingFragment", "children", "closingFragment"],
    JSXIdentifier: [],
    JSXMemberExpression: ["object", "property"],
    JSXNamespacedName: ["namespace", "name"],
    JSXOpeningElement: ["name", "typeArguments", "attributes"],
    JSXOpeningFragment: [],
    JSXSpreadAttribute: ["argument"],
    JSXSpreadChild: ["expression"],
    JSXText: [],
    LabeledStatement: ["label", "body"],
    Literal: [],
    LogicalExpression: ["left", "right"],
    MemberExpression: ["object", "property"],
    MetaProperty: ["meta", "property"],
    MethodDefinition: ["decorators", "key", "value"],
    NewExpression: ["callee", "typeArguments", "arguments"],
    ObjectExpression: ["properties"],
    ObjectPattern: ["decorators", "properties", "typeAnnotation"],
    ParenthesizedExpression: ["expression"],
    PrivateIdentifier: [],
    Program: ["hashbang", "body"],
    Property: ["key", "value"],
    PropertyDefinition: ["decorators", "key", "typeAnnotation", "value"],
    RestElement: ["decorators", "argument", "typeAnnotation"],
    ReturnStatement: ["argument"],
    SequenceExpression: ["expressions"],
    SpreadElement: ["argument"],
    StaticBlock: ["body"],
    Super: [],
    SwitchCase: ["test", "consequent"],
    SwitchStatement: ["discriminant", "cases"],
    TSAbstractAccessorProperty: ["decorators", "key", "typeAnnotation", "value"],
    TSAbstractMethodDefinition: ["decorators", "key", "value"],
    TSAbstractPropertyDefinition: ["decorators", "key", "typeAnnotation", "value"],
    TSAnyKeyword: [],
    TSArrayType: ["elementType"],
    TSAsExpression: ["expression", "typeAnnotation"],
    TSBigIntKeyword: [],
    TSBooleanKeyword: [],
    TSCallSignatureDeclaration: ["typeParameters", "params", "returnType"],
    TSClassImplements: ["expression", "typeArguments"],
    TSConditionalType: ["checkType", "extendsType", "trueType", "falseType"],
    TSConstructSignatureDeclaration: ["typeParameters", "params", "returnType"],
    TSConstructorType: ["typeParameters", "params", "returnType"],
    TSDeclareFunction: ["id", "typeParameters", "params", "returnType"],
    TSEmptyBodyFunctionExpression: ["id", "typeParameters", "params", "returnType"],
    TSEnumBody: ["members"],
    TSEnumDeclaration: ["id", "body"],
    TSEnumMember: ["id", "initializer"],
    TSExportAssignment: ["expression"],
    TSExternalModuleReference: ["expression"],
    TSFunctionType: ["typeParameters", "params", "returnType"],
    TSImportEqualsDeclaration: ["id", "moduleReference"],
    TSImportType: ["source", "options", "qualifier", "typeArguments"],
    TSIndexSignature: ["parameters", "typeAnnotation"],
    TSIndexedAccessType: ["objectType", "indexType"],
    TSInferType: ["typeParameter"],
    TSInstantiationExpression: ["expression", "typeArguments"],
    TSInterfaceBody: ["body"],
    TSInterfaceDeclaration: ["id", "typeParameters", "extends", "body"],
    TSInterfaceHeritage: ["expression", "typeArguments"],
    TSIntersectionType: ["types"],
    TSIntrinsicKeyword: [],
    TSLiteralType: ["literal"],
    TSMappedType: ["key", "constraint", "nameType", "typeAnnotation"],
    TSMethodSignature: ["key", "typeParameters", "params", "returnType"],
    TSModuleBlock: ["body"],
    TSModuleDeclaration: ["id", "attributes", "body"],
    TSNamedTupleMember: ["label", "elementType"],
    TSNamespaceExportDeclaration: ["id"],
    TSNeverKeyword: [],
    TSNonNullExpression: ["expression"],
    TSNullKeyword: [],
    TSNumberKeyword: [],
    TSObjectKeyword: [],
    TSOptionalType: ["typeAnnotation"],
    TSParameterProperty: ["decorators", "parameter"],
    TSParenthesizedType: ["typeAnnotation"],
    TSPropertySignature: ["key", "typeAnnotation"],
    TSQualifiedName: ["left", "right"],
    TSRestType: ["typeAnnotation"],
    TSSatisfiesExpression: ["expression", "typeAnnotation"],
    TSStringKeyword: [],
    TSSymbolKeyword: [],
    TSTemplateLiteralType: ["quasis", "types"],
    TSThisType: [],
    TSTupleType: ["elementTypes"],
    TSTypeAliasDeclaration: ["id", "typeParameters", "typeAnnotation"],
    TSTypeAnnotation: ["typeAnnotation"],
    TSTypeAssertion: ["typeAnnotation", "expression"],
    TSTypeLiteral: ["members"],
    TSTypeOperator: ["typeAnnotation"],
    TSTypeParameter: ["name", "constraint", "default"],
    TSTypeParameterDeclaration: ["params"],
    TSTypeParameterInstantiation: ["params"],
    TSTypePredicate: ["parameterName", "typeAnnotation"],
    TSTypeQuery: ["exprName", "typeArguments"],
    TSTypeReference: ["typeName", "typeArguments"],
    TSUndefinedKeyword: [],
    TSUnionType: ["types"],
    TSUnknownKeyword: [],
    TSVoidKeyword: [],
    TaggedTemplateExpression: ["tag", "typeArguments", "quasi"],
    TemplateElement: [],
    TemplateLiteral: ["quasis", "expressions"],
    ThisExpression: [],
    ThrowStatement: ["argument"],
    TryStatement: ["block", "handler", "finalizer"],
    UnaryExpression: ["argument"],
    UpdateExpression: ["argument"],
    VariableDeclaration: ["declarations"],
    VariableDeclarator: ["id", "init"],
    WhileStatement: ["test", "body"],
    WithStatement: ["object", "body"],
    YieldExpression: ["argument"],
};
export const CHILD_VISITORS = {
    __proto__: null,
    AccessorProperty: (node, visit, ctx) =>
        visit(ctx, node.decorators, "decorators") &&
        visit(ctx, node.key, "key") &&
        visit(ctx, node.typeAnnotation, "typeAnnotation") &&
        visit(ctx, node.value, "value"),
    ArrayExpression: (node, visit, ctx) =>
        visit(ctx, node.elements, "elements"),
    ArrayPattern: (node, visit, ctx) =>
        visit(ctx, node.decorators, "decorators") &&
        visit(ctx, node.elements, "elements") &&
        visit(ctx, node.typeAnnotation, "typeAnnotation"),
    ArrowFunctionExpression: (node, visit, ctx) =>
        visit(ctx, node.typeParameters, "typeParameters") &&
        visit(ctx, node.params, "params") &&
        visit(ctx, node.returnType, "returnType") &&
        visit(ctx, node.body, "body"),
    AssignmentExpression: (node, visit, ctx) =>
        visit(ctx, node.left, "left") &&
        visit(ctx, node.right, "right"),
    AssignmentPattern: (node, visit, ctx) =>
        visit(ctx, node.decorators, "decorators") &&
        visit(ctx, node.left, "left") &&
        visit(ctx, node.typeAnnotation, "typeAnnotation") &&
        visit(ctx, node.right, "right"),
    AwaitExpression: (node, visit, ctx) =>
        visit(ctx, node.argument, "argument"),
    BinaryExpression: (node, visit, ctx) =>
        visit(ctx, node.left, "left") &&
        visit(ctx, node.right, "right"),
    BlockStatement: (node, visit, ctx) =>
        visit(ctx, node.body, "body"),
    BreakStatement: (node, visit, ctx) =>
        visit(ctx, node.label, "label"),
    CallExpression: (node, visit, ctx) =>
        visit(ctx, node.callee, "callee") &&
        visit(ctx, node.typeArguments, "typeArguments") &&
        visit(ctx, node.arguments, "arguments"),
    CatchClause: (node, visit, ctx) =>
        visit(ctx, node.param, "param") &&
        visit(ctx, node.body, "body"),
    ChainExpression: (node, visit, ctx) =>
        visit(ctx, node.expression, "expression"),
    ClassBody: (node, visit, ctx) =>
        visit(ctx, node.body, "body"),
    ClassDeclaration: (node, visit, ctx) =>
        visit(ctx, node.decorators, "decorators") &&
        visit(ctx, node.id, "id") &&
        visit(ctx, node.typeParameters, "typeParameters") &&
        visit(ctx, node.superClass, "superClass") &&
        visit(ctx, node.superTypeArguments, "superTypeArguments") &&
        visit(ctx, node.implements, "implements") &&
        visit(ctx, node.body, "body"),
    ClassExpression: (node, visit, ctx) =>
        visit(ctx, node.decorators, "decorators") &&
        visit(ctx, node.id, "id") &&
        visit(ctx, node.typeParameters, "typeParameters") &&
        visit(ctx, node.superClass, "superClass") &&
        visit(ctx, node.superTypeArguments, "superTypeArguments") &&
        visit(ctx, node.implements, "implements") &&
        visit(ctx, node.body, "body"),
    ConditionalExpression: (node, visit, ctx) =>
        visit(ctx, node.test, "test") &&
        visit(ctx, node.consequent, "consequent") &&
        visit(ctx, node.alternate, "alternate"),
    ContinueStatement: (node, visit, ctx) =>
        visit(ctx, node.label, "label"),
    Decorator: (node, visit, ctx) =>
        visit(ctx, node.expression, "expression"),
    DoWhileStatement: (node, visit, ctx) =>
        visit(ctx, node.body, "body") &&
        visit(ctx, node.test, "test"),
    ExportAllDeclaration: (node, visit, ctx) =>
        visit(ctx, node.exported, "exported") &&
        visit(ctx, node.source, "source") &&
        visit(ctx, node.attributes, "attributes"),
    ExportDefaultDeclaration: (node, visit, ctx) =>
        visit(ctx, node.declaration, "declaration"),
    ExportNamedDeclaration: (node, visit, ctx) =>
        visit(ctx, node.declaration, "declaration") &&
        visit(ctx, node.specifiers, "specifiers") &&
        visit(ctx, node.source, "source") &&
        visit(ctx, node.attributes, "attributes"),
    ExportSpecifier: (node, visit, ctx) =>
        visit(ctx, node.local, "local") &&
        visit(ctx, node.exported, "exported"),
    ExpressionStatement: (node, visit, ctx) =>
        visit(ctx, node.expression, "expression"),
    ForInStatement: (node, visit, ctx) =>
        visit(ctx, node.left, "left") &&
        visit(ctx, node.right, "right") &&
        visit(ctx, node.body, "body"),
    ForOfStatement: (node, visit, ctx) =>
        visit(ctx, node.left, "left") &&
        visit(ctx, node.right, "right") &&
        visit(ctx, node.body, "body"),
    ForStatement: (node, visit, ctx) =>
        visit(ctx, node.init, "init") &&
        visit(ctx, node.test, "test") &&
        visit(ctx, node.update, "update") &&
        visit(ctx, node.body, "body"),
    FunctionDeclaration: (node, visit, ctx) =>
        visit(ctx, node.id, "id") &&
        visit(ctx, node.typeParameters, "typeParameters") &&
        visit(ctx, node.params, "params") &&
        visit(ctx, node.returnType, "returnType") &&
        visit(ctx, node.body, "body"),
    FunctionExpression: (node, visit, ctx) =>
        visit(ctx, node.id, "id") &&
        visit(ctx, node.typeParameters, "typeParameters") &&
        visit(ctx, node.params, "params") &&
        visit(ctx, node.returnType, "returnType") &&
        visit(ctx, node.body, "body"),
    Identifier: (node, visit, ctx) =>
        visit(ctx, node.decorators, "decorators") &&
        visit(ctx, node.typeAnnotation, "typeAnnotation"),
    IfStatement: (node, visit, ctx) =>
        visit(ctx, node.test, "test") &&
        visit(ctx, node.consequent, "consequent") &&
        visit(ctx, node.alternate, "alternate"),
    ImportAttribute: (node, visit, ctx) =>
        visit(ctx, node.key, "key") &&
        visit(ctx, node.value, "value"),
    ImportDeclaration: (node, visit, ctx) =>
        visit(ctx, node.specifiers, "specifiers") &&
        visit(ctx, node.source, "source") &&
        visit(ctx, node.attributes, "attributes"),
    ImportDefaultSpecifier: (node, visit, ctx) =>
        visit(ctx, node.local, "local"),
    ImportExpression: (node, visit, ctx) =>
        visit(ctx, node.source, "source") &&
        visit(ctx, node.options, "options"),
    ImportNamespaceSpecifier: (node, visit, ctx) =>
        visit(ctx, node.local, "local"),
    ImportSpecifier: (node, visit, ctx) =>
        visit(ctx, node.imported, "imported") &&
        visit(ctx, node.local, "local"),
    JSXAttribute: (node, visit, ctx) =>
        visit(ctx, node.name, "name") &&
        visit(ctx, node.value, "value"),
    JSXClosingElement: (node, visit, ctx) =>
        visit(ctx, node.name, "name"),
    JSXElement: (node, visit, ctx) =>
        visit(ctx, node.openingElement, "openingElement") &&
        visit(ctx, node.children, "children") &&
        visit(ctx, node.closingElement, "closingElement"),
    JSXExpressionContainer: (node, visit, ctx) =>
        visit(ctx, node.expression, "expression"),
    JSXFragment: (node, visit, ctx) =>
        visit(ctx, node.openingFragment, "openingFragment") &&
        visit(ctx, node.children, "children") &&
        visit(ctx, node.closingFragment, "closingFragment"),
    JSXMemberExpression: (node, visit, ctx) =>
        visit(ctx, node.object, "object") &&
        visit(ctx, node.property, "property"),
    JSXNamespacedName: (node, visit, ctx) =>
        visit(ctx, node.namespace, "namespace") &&
        visit(ctx, node.name, "name"),
    JSXOpeningElement: (node, visit, ctx) =>
        visit(ctx, node.name, "name") &&
        visit(ctx, node.typeArguments, "typeArguments") &&
        visit(ctx, node.attributes, "attributes"),
    JSXSpreadAttribute: (node, visit, ctx) =>
        visit(ctx, node.argument, "argument"),
    JSXSpreadChild: (node, visit, ctx) =>
        visit(ctx, node.expression, "expression"),
    LabeledStatement: (node, visit, ctx) =>
        visit(ctx, node.label, "label") &&
        visit(ctx, node.body, "body"),
    LogicalExpression: (node, visit, ctx) =>
        visit(ctx, node.left, "left") &&
        visit(ctx, node.right, "right"),
    MemberExpression: (node, visit, ctx) =>
        visit(ctx, node.object, "object") &&
        visit(ctx, node.property, "property"),
    MetaProperty: (node, visit, ctx) =>
        visit(ctx, node.meta, "meta") &&
        visit(ctx, node.property, "property"),
    MethodDefinition: (node, visit, ctx) =>
        visit(ctx, node.decorators, "decorators") &&
        visit(ctx, node.key, "key") &&
        visit(ctx, node.value, "value"),
    NewExpression: (node, visit, ctx) =>
        visit(ctx, node.callee, "callee") &&
        visit(ctx, node.typeArguments, "typeArguments") &&
        visit(ctx, node.arguments, "arguments"),
    ObjectExpression: (node, visit, ctx) =>
        visit(ctx, node.properties, "properties"),
    ObjectPattern: (node, visit, ctx) =>
        visit(ctx, node.decorators, "decorators") &&
        visit(ctx, node.properties, "properties") &&
        visit(ctx, node.typeAnnotation, "typeAnnotation"),
    ParenthesizedExpression: (node, visit, ctx) =>
        visit(ctx, node.expression, "expression"),
    Program: (node, visit, ctx) =>
        visit(ctx, node.hashbang, "hashbang") &&
        visit(ctx, node.body, "body"),
    Property: (node, visit, ctx) =>
        visit(ctx, node.key, "key") &&
        visit(ctx, node.value, "value"),
    PropertyDefinition: (node, visit, ctx) =>
        visit(ctx, node.decorators, "decorators") &&
        visit(ctx, node.key, "key") &&
        visit(ctx, node.typeAnnotation, "typeAnnotation") &&
        visit(ctx, node.value, "value"),
    RestElement: (node, visit, ctx) =>
        visit(ctx, node.decorators, "decorators") &&
        visit(ctx, node.argument, "argument") &&
        visit(ctx, node.typeAnnotation, "typeAnnotation"),
    ReturnStatement: (node, visit, ctx) =>
        visit(ctx, node.argument, "argument"),
    SequenceExpression: (node, visit, ctx) =>
        visit(ctx, node.expressions, "expressions"),
    SpreadElement: (node, visit, ctx) =>
        visit(ctx, node.argument, "argument"),
    StaticBlock: (node, visit, ctx) =>
        visit(ctx, node.body, "body"),
    SwitchCase: (node, visit, ctx) =>
        visit(ctx, node.test, "test") &&
        visit(ctx, node.consequent, "consequent"),
    SwitchStatement: (node, visit, ctx) =>
        visit(ctx, node.discriminant, "discriminant") &&
        visit(ctx, node.cases, "cases"),
    TSAbstractAccessorProperty: (node, visit, ctx) =>
        visit(ctx, node.decorators, "decorators") &&
        visit(ctx, node.key, "key") &&
        visit(ctx, node.typeAnnotation, "typeAnnotation") &&
        visit(ctx, node.value, "value"),
    TSAbstractMethodDefinition: (node, visit, ctx) =>
        visit(ctx, node.decorators, "decorators") &&
        visit(ctx, node.key, "key") &&
        visit(ctx, node.value, "value"),
    TSAbstractPropertyDefinition: (node, visit, ctx) =>
        visit(ctx, node.decorators, "decorators") &&
        visit(ctx, node.key, "key") &&
        visit(ctx, node.typeAnnotation, "typeAnnotation") &&
        visit(ctx, node.value, "value"),
    TSArrayType: (node, visit, ctx) =>
        visit(ctx, node.elementType, "elementType"),
    TSAsExpression: (node, visit, ctx) =>
        visit(ctx, node.expression, "expression") &&
        visit(ctx, node.typeAnnotation, "typeAnnotation"),
    TSCallSignatureDeclaration: (node, visit, ctx) =>
        visit(ctx, node.typeParameters, "typeParameters") &&
        visit(ctx, node.params, "params") &&
        visit(ctx, node.returnType, "returnType"),
    TSClassImplements: (node, visit, ctx) =>
        visit(ctx, node.expression, "expression") &&
        visit(ctx, node.typeArguments, "typeArguments"),
    TSConditionalType: (node, visit, ctx) =>
        visit(ctx, node.checkType, "checkType") &&
        visit(ctx, node.extendsType, "extendsType") &&
        visit(ctx, node.trueType, "trueType") &&
        visit(ctx, node.falseType, "falseType"),
    TSConstructSignatureDeclaration: (node, visit, ctx) =>
        visit(ctx, node.typeParameters, "typeParameters") &&
        visit(ctx, node.params, "params") &&
        visit(ctx, node.returnType, "returnType"),
    TSConstructorType: (node, visit, ctx) =>
        visit(ctx, node.typeParameters, "typeParameters") &&
        visit(ctx, node.params, "params") &&
        visit(ctx, node.returnType, "returnType"),
    TSDeclareFunction: (node, visit, ctx) =>
        visit(ctx, node.id, "id") &&
        visit(ctx, node.typeParameters, "typeParameters") &&
        visit(ctx, node.params, "params") &&
        visit(ctx, node.returnType, "returnType"),
    TSEmptyBodyFunctionExpression: (node, visit, ctx) =>
        visit(ctx, node.id, "id") &&
        visit(ctx, node.typeParameters, "typeParameters") &&
        visit(ctx, node.params, "params") &&
        visit(ctx, node.returnType, "returnType"),
    TSEnumBody: (node, visit, ctx) =>
        visit(ctx, node.members, "members"),
    TSEnumDeclaration: (node, visit, ctx) =>
        visit(ctx, node.id, "id") &&
        visit(ctx, node.body, "body"),
    TSEnumMember: (node, visit, ctx) =>
        visit(ctx, node.id, "id") &&
        visit(ctx, node.initializer, "initializer"),
    TSExportAssignment: (node, visit, ctx) =>
        visit(ctx, node.expression, "expression"),
    TSExternalModuleReference: (node, visit, ctx) =>
        visit(ctx, node.expression, "expression"),
    TSFunctionType: (node, visit, ctx) =>
        visit(ctx, node.typeParameters, "typeParameters") &&
        visit(ctx, node.params, "params") &&
        visit(ctx, node.returnType, "returnType"),
    TSImportEqualsDeclaration: (node, visit, ctx) =>
        visit(ctx, node.id, "id") &&
        visit(ctx, node.moduleReference, "moduleReference"),
    TSImportType: (node, visit, ctx) =>
        visit(ctx, node.source, "source") &&
        visit(ctx, node.options, "options") &&
        visit(ctx, node.qualifier, "qualifier") &&
        visit(ctx, node.typeArguments, "typeArguments"),
    TSIndexSignature: (node, visit, ctx) =>
        visit(ctx, node.parameters, "parameters") &&
        visit(ctx, node.typeAnnotation, "typeAnnotation"),
    TSIndexedAccessType: (node, visit, ctx) =>
        visit(ctx, node.objectType, "objectType") &&
        visit(ctx, node.indexType, "indexType"),
    TSInferType: (node, visit, ctx) =>
        visit(ctx, node.typeParameter, "typeParameter"),
    TSInstantiationExpression: (node, visit, ctx) =>
        visit(ctx, node.expression, "expression") &&
        visit(ctx, node.typeArguments, "typeArguments"),
    TSInterfaceBody: (node, visit, ctx) =>
        visit(ctx, node.body, "body"),
    TSInterfaceDeclaration: (node, visit, ctx) =>
        visit(ctx, node.id, "id") &&
        visit(ctx, node.typeParameters, "typeParameters") &&
        visit(ctx, node.extends, "extends") &&
        visit(ctx, node.body, "body"),
    TSInterfaceHeritage: (node, visit, ctx) =>
        visit(ctx, node.expression, "expression") &&
        visit(ctx, node.typeArguments, "typeArguments"),
    TSIntersectionType: (node, visit, ctx) =>
        visit(ctx, node.types, "types"),
    TSLiteralType: (node, visit, ctx) =>
        visit(ctx, node.literal, "literal"),
    TSMappedType: (node, visit, ctx) =>
        visit(ctx, node.key, "key") &&
        visit(ctx, node.constraint, "constraint") &&
        visit(ctx, node.nameType, "nameType") &&
        visit(ctx, node.typeAnnotation, "typeAnnotation"),
    TSMethodSignature: (node, visit, ctx) =>
        visit(ctx, node.key, "key") &&
        visit(ctx, node.typeParameters, "typeParameters") &&
        visit(ctx, node.params, "params") &&
        visit(ctx, node.returnType, "returnType"),
    TSModuleBlock: (node, visit, ctx) =>
        visit(ctx, node.body, "body"),
    TSModuleDeclaration: (node, visit, ctx) =>
        visit(ctx, node.id, "id") &&
        visit(ctx, node.attributes, "attributes") &&
        visit(ctx, node.body, "body"),
    TSNamedTupleMember: (node, visit, ctx) =>
        visit(ctx, node.label, "label") &&
        visit(ctx, node.elementType, "elementType"),
    TSNamespaceExportDeclaration: (node, visit, ctx) =>
        visit(ctx, node.id, "id"),
    TSNonNullExpression: (node, visit, ctx) =>
        visit(ctx, node.expression, "expression"),
    TSOptionalType: (node, visit, ctx) =>
        visit(ctx, node.typeAnnotation, "typeAnnotation"),
    TSParameterProperty: (node, visit, ctx) =>
        visit(ctx, node.decorators, "decorators") &&
        visit(ctx, node.parameter, "parameter"),
    TSParenthesizedType: (node, visit, ctx) =>
        visit(ctx, node.typeAnnotation, "typeAnnotation"),
    TSPropertySignature: (node, visit, ctx) =>
        visit(ctx, node.key, "key") &&
        visit(ctx, node.typeAnnotation, "typeAnnotation"),
    TSQualifiedName: (node, visit, ctx) =>
        visit(ctx, node.left, "left") &&
        visit(ctx, node.right, "right"),
    TSRestType: (node, visit, ctx) =>
        visit(ctx, node.typeAnnotation, "typeAnnotation"),
    TSSatisfiesExpression: (node, visit, ctx) =>
        visit(ctx, node.expression, "expression") &&
        visit(ctx, node.typeAnnotation, "typeAnnotation"),
    TSTupleType: (node, visit, ctx) =>
        visit(ctx, node.elementTypes, "elementTypes"),
    TSTypeAliasDeclaration: (node, visit, ctx) =>
        visit(ctx, node.id, "id") &&
        visit(ctx, node.typeParameters, "typeParameters") &&
        visit(ctx, node.typeAnnotation, "typeAnnotation"),
    TSTypeAnnotation: (node, visit, ctx) =>
        visit(ctx, node.typeAnnotation, "typeAnnotation"),
    TSTypeAssertion: (node, visit, ctx) =>
        visit(ctx, node.typeAnnotation, "typeAnnotation") &&
        visit(ctx, node.expression, "expression"),
    TSTypeLiteral: (node, visit, ctx) =>
        visit(ctx, node.members, "members"),
    TSTypeOperator: (node, visit, ctx) =>
        visit(ctx, node.typeAnnotation, "typeAnnotation"),
    TSTypeParameter: (node, visit, ctx) =>
        visit(ctx, node.name, "name") &&
        visit(ctx, node.constraint, "constraint") &&
        visit(ctx, node.default, "default"),
    TSTypeParameterDeclaration: (node, visit, ctx) =>
        visit(ctx, node.params, "params"),
    TSTypeParameterInstantiation: (node, visit, ctx) =>
        visit(ctx, node.params, "params"),
    TSTypePredicate: (node, visit, ctx) =>
        visit(ctx, node.parameterName, "parameterName") &&
        visit(ctx, node.typeAnnotation, "typeAnnotation"),
    TSTypeQuery: (node, visit, ctx) =>
        visit(ctx, node.exprName, "exprName") &&
        visit(ctx, node.typeArguments, "typeArguments"),
    TSTypeReference: (node, visit, ctx) =>
        visit(ctx, node.typeName, "typeName") &&
        visit(ctx, node.typeArguments, "typeArguments"),
    TSUnionType: (node, visit, ctx) =>
        visit(ctx, node.types, "types"),
    TaggedTemplateExpression: (node, visit, ctx) =>
        visit(ctx, node.tag, "tag") &&
        visit(ctx, node.typeArguments, "typeArguments") &&
        visit(ctx, node.quasi, "quasi"),
    ThrowStatement: (node, visit, ctx) =>
        visit(ctx, node.argument, "argument"),
    TryStatement: (node, visit, ctx) =>
        visit(ctx, node.block, "block") &&
        visit(ctx, node.handler, "handler") &&
        visit(ctx, node.finalizer, "finalizer"),
    UnaryExpression: (node, visit, ctx) =>
        visit(ctx, node.argument, "argument"),
    UpdateExpression: (node, visit, ctx) =>
        visit(ctx, node.argument, "argument"),
    VariableDeclaration: (node, visit, ctx) =>
        visit(ctx, node.declarations, "declarations"),
    VariableDeclarator: (node, visit, ctx) =>
        visit(ctx, node.id, "id") &&
        visit(ctx, node.init, "init"),
    WhileStatement: (node, visit, ctx) =>
        visit(ctx, node.test, "test") &&
        visit(ctx, node.body, "body"),
    WithStatement: (node, visit, ctx) =>
        visit(ctx, node.object, "object") &&
        visit(ctx, node.body, "body"),
    YieldExpression: (node, visit, ctx) =>
        visit(ctx, node.argument, "argument"),
};
export const OPTIONAL_KEYS = {
    __proto__: null,
    AccessorProperty: ["typeAnnotation", "value"],
    ArrayPattern: ["typeAnnotation"],
    ArrowFunctionExpression: ["typeParameters", "returnType"],
    AssignmentPattern: ["typeAnnotation"],
    BreakStatement: ["label"],
    CallExpression: ["typeArguments"],
    CatchClause: ["param"],
    ClassDeclaration: ["id", "typeParameters", "superClass", "superTypeArguments"],
    ClassExpression: ["id", "typeParameters", "superClass", "superTypeArguments"],
    ContinueStatement: ["label"],
    ExportAllDeclaration: ["exported"],
    ExportNamedDeclaration: ["declaration", "source"],
    ForStatement: ["init", "test", "update"],
    FunctionDeclaration: ["id", "typeParameters", "returnType"],
    FunctionExpression: ["id", "typeParameters", "returnType"],
    Identifier: ["typeAnnotation"],
    IfStatement: ["alternate"],
    ImportExpression: ["options"],
    JSXAttribute: ["value"],
    JSXElement: ["closingElement"],
    JSXOpeningElement: ["typeArguments"],
    NewExpression: ["typeArguments"],
    ObjectPattern: ["typeAnnotation"],
    Program: ["hashbang"],
    PropertyDefinition: ["typeAnnotation", "value"],
    RestElement: ["typeAnnotation"],
    ReturnStatement: ["argument"],
    SwitchCase: ["test"],
    TSAbstractAccessorProperty: ["typeAnnotation", "value"],
    TSAbstractPropertyDefinition: ["typeAnnotation", "value"],
    TSCallSignatureDeclaration: ["typeParameters", "returnType"],
    TSClassImplements: ["typeArguments"],
    TSConstructSignatureDeclaration: ["typeParameters", "returnType"],
    TSConstructorType: ["typeParameters", "returnType"],
    TSDeclareFunction: ["id", "typeParameters", "returnType"],
    TSEmptyBodyFunctionExpression: ["id", "typeParameters", "returnType"],
    TSEnumMember: ["initializer"],
    TSFunctionType: ["typeParameters", "returnType"],
    TSImportType: ["options", "qualifier", "typeArguments"],
    TSIndexSignature: ["typeAnnotation"],
    TSInterfaceDeclaration: ["typeParameters"],
    TSInterfaceHeritage: ["typeArguments"],
    TSMappedType: ["nameType", "typeAnnotation"],
    TSMethodSignature: ["typeParameters", "returnType"],
    TSPropertySignature: ["typeAnnotation"],
    TSTypeAliasDeclaration: ["typeParameters"],
    TSTypeParameter: ["constraint", "default"],
    TSTypePredicate: ["typeAnnotation"],
    TSTypeQuery: ["typeArguments"],
    TSTypeReference: ["typeArguments"],
    TaggedTemplateExpression: ["typeArguments"],
    TryStatement: ["handler", "finalizer"],
    VariableDeclarator: ["init"],
    YieldExpression: ["argument"],
};
export const ALIASES = {
    Expression: [
        "ArrayExpression",
        "ArrowFunctionExpression",
        "AssignmentExpression",
        "AwaitExpression",
        "BinaryExpression",
        "CallExpression",
        "ChainExpression",
        "ClassExpression",
        "ConditionalExpression",
        "FunctionExpression",
        "Identifier",
        "ImportExpression",
        "JSXElement",
        "JSXFragment",
        "Literal",
        "LogicalExpression",
        "MemberExpression",
        "MetaProperty",
        "NewExpression",
        "ObjectExpression",
        "ParenthesizedExpression",
        "SequenceExpression",
        "Super",
        "TSAsExpression",
        "TSInstantiationExpression",
        "TSNonNullExpression",
        "TSSatisfiesExpression",
        "TSTypeAssertion",
        "TaggedTemplateExpression",
        "TemplateLiteral",
        "ThisExpression",
        "UnaryExpression",
        "UpdateExpression",
        "YieldExpression",
    ],
    Statement: [
        "BlockStatement",
        "BreakStatement",
        "ClassDeclaration",
        "ContinueStatement",
        "DebuggerStatement",
        "DoWhileStatement",
        "EmptyStatement",
        "ExpressionStatement",
        "ForInStatement",
        "ForOfStatement",
        "ForStatement",
        "FunctionDeclaration",
        "IfStatement",
        "LabeledStatement",
        "ReturnStatement",
        "SwitchStatement",
        "TSDeclareFunction",
        "TSEnumDeclaration",
        "TSImportEqualsDeclaration",
        "TSInterfaceDeclaration",
        "TSModuleDeclaration",
        "TSTypeAliasDeclaration",
        "ThrowStatement",
        "TryStatement",
        "VariableDeclaration",
        "WhileStatement",
        "WithStatement",
    ],
    Declaration: [
        "ClassDeclaration",
        "FunctionDeclaration",
        "TSDeclareFunction",
        "TSEnumDeclaration",
        "TSImportEqualsDeclaration",
        "TSInterfaceDeclaration",
        "TSModuleDeclaration",
        "TSTypeAliasDeclaration",
        "VariableDeclaration",
    ],
    ModuleDeclaration: [
        "ExportAllDeclaration",
        "ExportDefaultDeclaration",
        "ExportNamedDeclaration",
        "ImportDeclaration",
        "TSExportAssignment",
        "TSNamespaceExportDeclaration",
    ],
    Function: [
        "ArrowFunctionExpression",
        "FunctionDeclaration",
        "FunctionExpression",
        "TSDeclareFunction",
        "TSEmptyBodyFunctionExpression",
    ],
    Class: [
        "ClassDeclaration",
        "ClassExpression",
    ],
    Method: [
        "MethodDefinition",
        "TSAbstractMethodDefinition",
    ],
    Loop: [
        "DoWhileStatement",
        "ForInStatement",
        "ForOfStatement",
        "ForStatement",
        "WhileStatement",
    ],
    Pattern: [
        "ArrayPattern",
        "AssignmentPattern",
        "ObjectPattern",
        "RestElement",
    ],
    TSType: [
        "TSAnyKeyword",
        "TSArrayType",
        "TSBigIntKeyword",
        "TSBooleanKeyword",
        "TSConditionalType",
        "TSConstructorType",
        "TSFunctionType",
        "TSImportType",
        "TSIndexedAccessType",
        "TSInferType",
        "TSIntersectionType",
        "TSIntrinsicKeyword",
        "TSLiteralType",
        "TSMappedType",
        "TSNamedTupleMember",
        "TSNeverKeyword",
        "TSNullKeyword",
        "TSNumberKeyword",
        "TSObjectKeyword",
        "TSOptionalType",
        "TSParenthesizedType",
        "TSRestType",
        "TSStringKeyword",
        "TSSymbolKeyword",
        "TSTemplateLiteralType",
        "TSThisType",
        "TSTupleType",
        "TSTypeLiteral",
        "TSTypeOperator",
        "TSTypePredicate",
        "TSTypeQuery",
        "TSTypeReference",
        "TSUndefinedKeyword",
        "TSUnionType",
        "TSUnknownKeyword",
        "TSVoidKeyword",
    ],
    JSX: [
        "JSXAttribute",
        "JSXClosingElement",
        "JSXClosingFragment",
        "JSXElement",
        "JSXEmptyExpression",
        "JSXExpressionContainer",
        "JSXFragment",
        "JSXIdentifier",
        "JSXMemberExpression",
        "JSXNamespacedName",
        "JSXOpeningElement",
        "JSXOpeningFragment",
        "JSXSpreadAttribute",
        "JSXSpreadChild",
        "JSXText",
    ],
};
// END GENERATED
