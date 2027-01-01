// 遍历与新建语法树用的节点表，由 crates/unos-parser/src/estree 的映射表生成。设置 UNOS_BLESS=1 运行
// unos-parser 的测试来重写，不要手改。
//
// - CHILD_KEYS：存放子节点的字段，按源码顺序。
// - CHILD_VISITORS：依次以 `visit(ctx, 值, 字段名)` 访问这些字段，`visit` 返回 false 时停止。没有子节点的种类
//   与模板不在其中。
// - OPTIONAL_KEYS：可以为 null 的子节点字段。
// - BUILDERS：由给出的字段 `f` 新建节点，没写的用默认值；不能省略的以 `missing(种类, 字段名)` 抛出错误。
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
export const BUILDERS = {
    __proto__: null,
    AccessorProperty: (f, missing) => ({
        type: "AccessorProperty",
        start: f.start ?? 0,
        end: f.end ?? 0,
        decorators: f.decorators ?? [],
        key: f.key ?? missing("AccessorProperty", "key"),
        value: f.value ?? null,
        computed: f.computed ?? false,
        static: f.static ?? false,
    }),
    ArrayExpression: (f, missing) => ({
        type: "ArrayExpression",
        start: f.start ?? 0,
        end: f.end ?? 0,
        elements: f.elements ?? [],
    }),
    ArrayPattern: (f, missing) => ({
        type: "ArrayPattern",
        start: f.start ?? 0,
        end: f.end ?? 0,
        elements: f.elements ?? [],
    }),
    ArrowFunctionExpression: (f, missing) => ({
        type: "ArrowFunctionExpression",
        start: f.start ?? 0,
        end: f.end ?? 0,
        id: f.id ?? null,
        generator: f.generator ?? false,
        async: f.async ?? false,
        params: f.params ?? [],
        body: f.body ?? missing("ArrowFunctionExpression", "body"),
        expression: f.expression ?? f.body.type !== "BlockStatement",
    }),
    AssignmentExpression: (f, missing) => ({
        type: "AssignmentExpression",
        start: f.start ?? 0,
        end: f.end ?? 0,
        left: f.left ?? missing("AssignmentExpression", "left"),
        operator: f.operator ?? missing("AssignmentExpression", "operator"),
        right: f.right ?? missing("AssignmentExpression", "right"),
    }),
    AssignmentPattern: (f, missing) => ({
        type: "AssignmentPattern",
        start: f.start ?? 0,
        end: f.end ?? 0,
        left: f.left ?? missing("AssignmentPattern", "left"),
        right: f.right ?? missing("AssignmentPattern", "right"),
    }),
    AwaitExpression: (f, missing) => ({
        type: "AwaitExpression",
        start: f.start ?? 0,
        end: f.end ?? 0,
        argument: f.argument ?? missing("AwaitExpression", "argument"),
    }),
    BinaryExpression: (f, missing) => ({
        type: "BinaryExpression",
        start: f.start ?? 0,
        end: f.end ?? 0,
        left: f.left ?? missing("BinaryExpression", "left"),
        operator: f.operator ?? missing("BinaryExpression", "operator"),
        right: f.right ?? missing("BinaryExpression", "right"),
    }),
    BlockStatement: (f, missing) => ({
        type: "BlockStatement",
        start: f.start ?? 0,
        end: f.end ?? 0,
        body: f.body ?? [],
    }),
    BreakStatement: (f, missing) => ({
        type: "BreakStatement",
        start: f.start ?? 0,
        end: f.end ?? 0,
        label: f.label ?? null,
    }),
    CallExpression: (f, missing) => ({
        type: "CallExpression",
        start: f.start ?? 0,
        end: f.end ?? 0,
        callee: f.callee ?? missing("CallExpression", "callee"),
        arguments: f.arguments ?? [],
        optional: f.optional ?? false,
    }),
    CatchClause: (f, missing) => ({
        type: "CatchClause",
        start: f.start ?? 0,
        end: f.end ?? 0,
        param: f.param ?? null,
        body: f.body ?? missing("CatchClause", "body"),
    }),
    ChainExpression: (f, missing) => ({
        type: "ChainExpression",
        start: f.start ?? 0,
        end: f.end ?? 0,
        expression: f.expression ?? missing("ChainExpression", "expression"),
    }),
    ClassBody: (f, missing) => ({
        type: "ClassBody",
        start: f.start ?? 0,
        end: f.end ?? 0,
        body: f.body ?? [],
    }),
    ClassDeclaration: (f, missing) => ({
        type: "ClassDeclaration",
        start: f.start ?? 0,
        end: f.end ?? 0,
        decorators: f.decorators ?? [],
        id: f.id ?? null,
        superClass: f.superClass ?? null,
        body: f.body ?? missing("ClassDeclaration", "body"),
    }),
    ClassExpression: (f, missing) => ({
        type: "ClassExpression",
        start: f.start ?? 0,
        end: f.end ?? 0,
        decorators: f.decorators ?? [],
        id: f.id ?? null,
        superClass: f.superClass ?? null,
        body: f.body ?? missing("ClassExpression", "body"),
    }),
    ConditionalExpression: (f, missing) => ({
        type: "ConditionalExpression",
        start: f.start ?? 0,
        end: f.end ?? 0,
        test: f.test ?? missing("ConditionalExpression", "test"),
        consequent: f.consequent ?? missing("ConditionalExpression", "consequent"),
        alternate: f.alternate ?? missing("ConditionalExpression", "alternate"),
    }),
    ContinueStatement: (f, missing) => ({
        type: "ContinueStatement",
        start: f.start ?? 0,
        end: f.end ?? 0,
        label: f.label ?? null,
    }),
    DebuggerStatement: (f, missing) => ({
        type: "DebuggerStatement",
        start: f.start ?? 0,
        end: f.end ?? 0,
    }),
    Decorator: (f, missing) => ({
        type: "Decorator",
        start: f.start ?? 0,
        end: f.end ?? 0,
        expression: f.expression ?? missing("Decorator", "expression"),
    }),
    DoWhileStatement: (f, missing) => ({
        type: "DoWhileStatement",
        start: f.start ?? 0,
        end: f.end ?? 0,
        body: f.body ?? missing("DoWhileStatement", "body"),
        test: f.test ?? missing("DoWhileStatement", "test"),
    }),
    EmptyStatement: (f, missing) => ({
        type: "EmptyStatement",
        start: f.start ?? 0,
        end: f.end ?? 0,
    }),
    ExportAllDeclaration: (f, missing) => ({
        type: "ExportAllDeclaration",
        start: f.start ?? 0,
        end: f.end ?? 0,
        exported: f.exported ?? null,
        source: f.source ?? missing("ExportAllDeclaration", "source"),
        attributes: f.attributes ?? [],
    }),
    ExportDefaultDeclaration: (f, missing) => ({
        type: "ExportDefaultDeclaration",
        start: f.start ?? 0,
        end: f.end ?? 0,
        declaration: f.declaration ?? missing("ExportDefaultDeclaration", "declaration"),
    }),
    ExportNamedDeclaration: (f, missing) => ({
        type: "ExportNamedDeclaration",
        start: f.start ?? 0,
        end: f.end ?? 0,
        declaration: f.declaration ?? null,
        specifiers: f.specifiers ?? [],
        source: f.source ?? null,
        attributes: f.attributes ?? [],
    }),
    ExportSpecifier: (f, missing) => ({
        type: "ExportSpecifier",
        start: f.start ?? 0,
        end: f.end ?? 0,
        local: f.local ?? missing("ExportSpecifier", "local"),
        exported: f.exported ?? missing("ExportSpecifier", "exported"),
    }),
    ExpressionStatement: (f, missing) => ({
        type: "ExpressionStatement",
        start: f.start ?? 0,
        end: f.end ?? 0,
        expression: f.expression ?? missing("ExpressionStatement", "expression"),
    }),
    ForInStatement: (f, missing) => ({
        type: "ForInStatement",
        start: f.start ?? 0,
        end: f.end ?? 0,
        left: f.left ?? missing("ForInStatement", "left"),
        right: f.right ?? missing("ForInStatement", "right"),
        body: f.body ?? missing("ForInStatement", "body"),
    }),
    ForOfStatement: (f, missing) => ({
        type: "ForOfStatement",
        start: f.start ?? 0,
        end: f.end ?? 0,
        await: f.await ?? false,
        left: f.left ?? missing("ForOfStatement", "left"),
        right: f.right ?? missing("ForOfStatement", "right"),
        body: f.body ?? missing("ForOfStatement", "body"),
    }),
    ForStatement: (f, missing) => ({
        type: "ForStatement",
        start: f.start ?? 0,
        end: f.end ?? 0,
        init: f.init ?? null,
        test: f.test ?? null,
        update: f.update ?? null,
        body: f.body ?? missing("ForStatement", "body"),
    }),
    FunctionDeclaration: (f, missing) => ({
        type: "FunctionDeclaration",
        start: f.start ?? 0,
        end: f.end ?? 0,
        id: f.id ?? null,
        generator: f.generator ?? false,
        async: f.async ?? false,
        params: f.params ?? [],
        body: f.body ?? missing("FunctionDeclaration", "body"),
        expression: f.expression ?? false,
    }),
    FunctionExpression: (f, missing) => ({
        type: "FunctionExpression",
        start: f.start ?? 0,
        end: f.end ?? 0,
        id: f.id ?? null,
        generator: f.generator ?? false,
        async: f.async ?? false,
        params: f.params ?? [],
        body: f.body ?? missing("FunctionExpression", "body"),
        expression: f.expression ?? false,
    }),
    Hashbang: (f, missing) => ({
        type: "Hashbang",
        start: f.start ?? 0,
        end: f.end ?? 0,
        value: f.value ?? missing("Hashbang", "value"),
    }),
    Identifier: (f, missing) => ({
        type: "Identifier",
        start: f.start ?? 0,
        end: f.end ?? 0,
        name: f.name ?? missing("Identifier", "name"),
    }),
    IfStatement: (f, missing) => ({
        type: "IfStatement",
        start: f.start ?? 0,
        end: f.end ?? 0,
        test: f.test ?? missing("IfStatement", "test"),
        consequent: f.consequent ?? missing("IfStatement", "consequent"),
        alternate: f.alternate ?? null,
    }),
    ImportAttribute: (f, missing) => ({
        type: "ImportAttribute",
        start: f.start ?? 0,
        end: f.end ?? 0,
        key: f.key ?? missing("ImportAttribute", "key"),
        value: f.value ?? missing("ImportAttribute", "value"),
    }),
    ImportDeclaration: (f, missing) => ({
        type: "ImportDeclaration",
        start: f.start ?? 0,
        end: f.end ?? 0,
        specifiers: f.specifiers ?? [],
        source: f.source ?? missing("ImportDeclaration", "source"),
        attributes: f.attributes ?? [],
        phase: f.phase ?? null,
    }),
    ImportDefaultSpecifier: (f, missing) => ({
        type: "ImportDefaultSpecifier",
        start: f.start ?? 0,
        end: f.end ?? 0,
        local: f.local ?? missing("ImportDefaultSpecifier", "local"),
    }),
    ImportExpression: (f, missing) => ({
        type: "ImportExpression",
        start: f.start ?? 0,
        end: f.end ?? 0,
        source: f.source ?? missing("ImportExpression", "source"),
        options: f.options ?? null,
        phase: f.phase ?? null,
    }),
    ImportNamespaceSpecifier: (f, missing) => ({
        type: "ImportNamespaceSpecifier",
        start: f.start ?? 0,
        end: f.end ?? 0,
        local: f.local ?? missing("ImportNamespaceSpecifier", "local"),
    }),
    ImportSpecifier: (f, missing) => ({
        type: "ImportSpecifier",
        start: f.start ?? 0,
        end: f.end ?? 0,
        imported: f.imported ?? missing("ImportSpecifier", "imported"),
        local: f.local ?? missing("ImportSpecifier", "local"),
    }),
    JSXAttribute: (f, missing) => ({
        type: "JSXAttribute",
        start: f.start ?? 0,
        end: f.end ?? 0,
        name: f.name ?? missing("JSXAttribute", "name"),
        value: f.value ?? null,
    }),
    JSXClosingElement: (f, missing) => ({
        type: "JSXClosingElement",
        start: f.start ?? 0,
        end: f.end ?? 0,
        name: f.name ?? missing("JSXClosingElement", "name"),
    }),
    JSXClosingFragment: (f, missing) => ({
        type: "JSXClosingFragment",
        start: f.start ?? 0,
        end: f.end ?? 0,
    }),
    JSXElement: (f, missing) => ({
        type: "JSXElement",
        start: f.start ?? 0,
        end: f.end ?? 0,
        openingElement: f.openingElement ?? missing("JSXElement", "openingElement"),
        children: f.children ?? [],
        closingElement: f.closingElement ?? null,
    }),
    JSXEmptyExpression: (f, missing) => ({
        type: "JSXEmptyExpression",
        start: f.start ?? 0,
        end: f.end ?? 0,
    }),
    JSXExpressionContainer: (f, missing) => ({
        type: "JSXExpressionContainer",
        start: f.start ?? 0,
        end: f.end ?? 0,
        expression: f.expression ?? missing("JSXExpressionContainer", "expression"),
    }),
    JSXFragment: (f, missing) => ({
        type: "JSXFragment",
        start: f.start ?? 0,
        end: f.end ?? 0,
        openingFragment: f.openingFragment ?? missing("JSXFragment", "openingFragment"),
        children: f.children ?? [],
        closingFragment: f.closingFragment ?? missing("JSXFragment", "closingFragment"),
    }),
    JSXIdentifier: (f, missing) => ({
        type: "JSXIdentifier",
        start: f.start ?? 0,
        end: f.end ?? 0,
        name: f.name ?? missing("JSXIdentifier", "name"),
    }),
    JSXMemberExpression: (f, missing) => ({
        type: "JSXMemberExpression",
        start: f.start ?? 0,
        end: f.end ?? 0,
        object: f.object ?? missing("JSXMemberExpression", "object"),
        property: f.property ?? missing("JSXMemberExpression", "property"),
    }),
    JSXNamespacedName: (f, missing) => ({
        type: "JSXNamespacedName",
        start: f.start ?? 0,
        end: f.end ?? 0,
        namespace: f.namespace ?? missing("JSXNamespacedName", "namespace"),
        name: f.name ?? missing("JSXNamespacedName", "name"),
    }),
    JSXOpeningElement: (f, missing) => ({
        type: "JSXOpeningElement",
        start: f.start ?? 0,
        end: f.end ?? 0,
        name: f.name ?? missing("JSXOpeningElement", "name"),
        attributes: f.attributes ?? [],
        selfClosing: f.selfClosing ?? false,
    }),
    JSXOpeningFragment: (f, missing) => ({
        type: "JSXOpeningFragment",
        start: f.start ?? 0,
        end: f.end ?? 0,
    }),
    JSXSpreadAttribute: (f, missing) => ({
        type: "JSXSpreadAttribute",
        start: f.start ?? 0,
        end: f.end ?? 0,
        argument: f.argument ?? missing("JSXSpreadAttribute", "argument"),
    }),
    JSXSpreadChild: (f, missing) => ({
        type: "JSXSpreadChild",
        start: f.start ?? 0,
        end: f.end ?? 0,
        expression: f.expression ?? missing("JSXSpreadChild", "expression"),
    }),
    JSXText: (f, missing) => ({
        type: "JSXText",
        start: f.start ?? 0,
        end: f.end ?? 0,
        value: f.value ?? missing("JSXText", "value"),
        raw: f.raw ?? missing("JSXText", "raw"),
    }),
    LabeledStatement: (f, missing) => ({
        type: "LabeledStatement",
        start: f.start ?? 0,
        end: f.end ?? 0,
        label: f.label ?? missing("LabeledStatement", "label"),
        body: f.body ?? missing("LabeledStatement", "body"),
    }),
    Literal: (f, missing) => ({
        type: "Literal",
        start: f.start ?? 0,
        end: f.end ?? 0,
        value: f.value === undefined ? missing("Literal", "value") : f.value,
        raw: f.raw ?? missing("Literal", "raw"),
    }),
    LogicalExpression: (f, missing) => ({
        type: "LogicalExpression",
        start: f.start ?? 0,
        end: f.end ?? 0,
        left: f.left ?? missing("LogicalExpression", "left"),
        operator: f.operator ?? missing("LogicalExpression", "operator"),
        right: f.right ?? missing("LogicalExpression", "right"),
    }),
    MemberExpression: (f, missing) => ({
        type: "MemberExpression",
        start: f.start ?? 0,
        end: f.end ?? 0,
        object: f.object ?? missing("MemberExpression", "object"),
        property: f.property ?? missing("MemberExpression", "property"),
        computed: f.computed ?? missing("MemberExpression", "computed"),
        optional: f.optional ?? false,
    }),
    MetaProperty: (f, missing) => ({
        type: "MetaProperty",
        start: f.start ?? 0,
        end: f.end ?? 0,
        meta: f.meta ?? missing("MetaProperty", "meta"),
        property: f.property ?? missing("MetaProperty", "property"),
    }),
    MethodDefinition: (f, missing) => ({
        type: "MethodDefinition",
        start: f.start ?? 0,
        end: f.end ?? 0,
        decorators: f.decorators ?? [],
        key: f.key ?? missing("MethodDefinition", "key"),
        value: f.value ?? missing("MethodDefinition", "value"),
        kind: f.kind ?? missing("MethodDefinition", "kind"),
        computed: f.computed ?? false,
        static: f.static ?? false,
    }),
    NewExpression: (f, missing) => ({
        type: "NewExpression",
        start: f.start ?? 0,
        end: f.end ?? 0,
        callee: f.callee ?? missing("NewExpression", "callee"),
        arguments: f.arguments ?? [],
    }),
    ObjectExpression: (f, missing) => ({
        type: "ObjectExpression",
        start: f.start ?? 0,
        end: f.end ?? 0,
        properties: f.properties ?? [],
    }),
    ObjectPattern: (f, missing) => ({
        type: "ObjectPattern",
        start: f.start ?? 0,
        end: f.end ?? 0,
        properties: f.properties ?? [],
    }),
    ParenthesizedExpression: (f, missing) => ({
        type: "ParenthesizedExpression",
        start: f.start ?? 0,
        end: f.end ?? 0,
        expression: f.expression ?? missing("ParenthesizedExpression", "expression"),
    }),
    PrivateIdentifier: (f, missing) => ({
        type: "PrivateIdentifier",
        start: f.start ?? 0,
        end: f.end ?? 0,
        name: f.name ?? missing("PrivateIdentifier", "name"),
    }),
    Program: (f, missing) => ({
        type: "Program",
        start: f.start ?? 0,
        end: f.end ?? 0,
        sourceType: f.sourceType ?? missing("Program", "sourceType"),
        hashbang: f.hashbang ?? null,
        body: f.body ?? [],
    }),
    Property: (f, missing) => ({
        type: "Property",
        start: f.start ?? 0,
        end: f.end ?? 0,
        kind: f.kind ?? missing("Property", "kind"),
        key: f.key ?? missing("Property", "key"),
        value: f.value ?? missing("Property", "value"),
        method: f.method ?? false,
        shorthand: f.shorthand ?? false,
        computed: f.computed ?? false,
    }),
    PropertyDefinition: (f, missing) => ({
        type: "PropertyDefinition",
        start: f.start ?? 0,
        end: f.end ?? 0,
        decorators: f.decorators ?? [],
        key: f.key ?? missing("PropertyDefinition", "key"),
        value: f.value ?? null,
        computed: f.computed ?? false,
        static: f.static ?? false,
    }),
    RestElement: (f, missing) => ({
        type: "RestElement",
        start: f.start ?? 0,
        end: f.end ?? 0,
        argument: f.argument ?? missing("RestElement", "argument"),
    }),
    ReturnStatement: (f, missing) => ({
        type: "ReturnStatement",
        start: f.start ?? 0,
        end: f.end ?? 0,
        argument: f.argument ?? null,
    }),
    SequenceExpression: (f, missing) => ({
        type: "SequenceExpression",
        start: f.start ?? 0,
        end: f.end ?? 0,
        expressions: f.expressions ?? [],
    }),
    SpreadElement: (f, missing) => ({
        type: "SpreadElement",
        start: f.start ?? 0,
        end: f.end ?? 0,
        argument: f.argument ?? missing("SpreadElement", "argument"),
    }),
    StaticBlock: (f, missing) => ({
        type: "StaticBlock",
        start: f.start ?? 0,
        end: f.end ?? 0,
        body: f.body ?? [],
    }),
    Super: (f, missing) => ({
        type: "Super",
        start: f.start ?? 0,
        end: f.end ?? 0,
    }),
    SwitchCase: (f, missing) => ({
        type: "SwitchCase",
        start: f.start ?? 0,
        end: f.end ?? 0,
        test: f.test ?? null,
        consequent: f.consequent ?? [],
    }),
    SwitchStatement: (f, missing) => ({
        type: "SwitchStatement",
        start: f.start ?? 0,
        end: f.end ?? 0,
        discriminant: f.discriminant ?? missing("SwitchStatement", "discriminant"),
        cases: f.cases ?? [],
    }),
    TSAbstractAccessorProperty: (f, missing) => ({
        type: "TSAbstractAccessorProperty",
        start: f.start ?? 0,
        end: f.end ?? 0,
        decorators: f.decorators ?? [],
        key: f.key ?? missing("TSAbstractAccessorProperty", "key"),
        value: f.value ?? null,
        computed: f.computed ?? false,
        static: f.static ?? false,
        typeAnnotation: f.typeAnnotation ?? null,
        optional: f.optional ?? false,
        definite: f.definite ?? false,
        declare: f.declare ?? false,
        override: f.override ?? false,
        readonly: f.readonly ?? false,
        accessibility: f.accessibility ?? null,
    }),
    TSAbstractMethodDefinition: (f, missing) => ({
        type: "TSAbstractMethodDefinition",
        start: f.start ?? 0,
        end: f.end ?? 0,
        decorators: f.decorators ?? [],
        key: f.key ?? missing("TSAbstractMethodDefinition", "key"),
        value: f.value ?? missing("TSAbstractMethodDefinition", "value"),
        kind: f.kind ?? missing("TSAbstractMethodDefinition", "kind"),
        computed: f.computed ?? false,
        static: f.static ?? false,
        override: f.override ?? false,
        optional: f.optional ?? false,
        accessibility: f.accessibility ?? null,
    }),
    TSAbstractPropertyDefinition: (f, missing) => ({
        type: "TSAbstractPropertyDefinition",
        start: f.start ?? 0,
        end: f.end ?? 0,
        decorators: f.decorators ?? [],
        key: f.key ?? missing("TSAbstractPropertyDefinition", "key"),
        value: f.value ?? null,
        computed: f.computed ?? false,
        static: f.static ?? false,
        typeAnnotation: f.typeAnnotation ?? null,
        optional: f.optional ?? false,
        definite: f.definite ?? false,
        declare: f.declare ?? false,
        override: f.override ?? false,
        readonly: f.readonly ?? false,
        accessibility: f.accessibility ?? null,
    }),
    TSAnyKeyword: (f, missing) => ({
        type: "TSAnyKeyword",
        start: f.start ?? 0,
        end: f.end ?? 0,
    }),
    TSArrayType: (f, missing) => ({
        type: "TSArrayType",
        start: f.start ?? 0,
        end: f.end ?? 0,
        elementType: f.elementType ?? missing("TSArrayType", "elementType"),
    }),
    TSAsExpression: (f, missing) => ({
        type: "TSAsExpression",
        start: f.start ?? 0,
        end: f.end ?? 0,
        expression: f.expression ?? missing("TSAsExpression", "expression"),
        typeAnnotation: f.typeAnnotation ?? missing("TSAsExpression", "typeAnnotation"),
    }),
    TSBigIntKeyword: (f, missing) => ({
        type: "TSBigIntKeyword",
        start: f.start ?? 0,
        end: f.end ?? 0,
    }),
    TSBooleanKeyword: (f, missing) => ({
        type: "TSBooleanKeyword",
        start: f.start ?? 0,
        end: f.end ?? 0,
    }),
    TSCallSignatureDeclaration: (f, missing) => ({
        type: "TSCallSignatureDeclaration",
        start: f.start ?? 0,
        end: f.end ?? 0,
        typeParameters: f.typeParameters ?? null,
        params: f.params ?? [],
        returnType: f.returnType ?? null,
    }),
    TSClassImplements: (f, missing) => ({
        type: "TSClassImplements",
        start: f.start ?? 0,
        end: f.end ?? 0,
        expression: f.expression ?? missing("TSClassImplements", "expression"),
        typeArguments: f.typeArguments ?? null,
    }),
    TSConditionalType: (f, missing) => ({
        type: "TSConditionalType",
        start: f.start ?? 0,
        end: f.end ?? 0,
        checkType: f.checkType ?? missing("TSConditionalType", "checkType"),
        extendsType: f.extendsType ?? missing("TSConditionalType", "extendsType"),
        trueType: f.trueType ?? missing("TSConditionalType", "trueType"),
        falseType: f.falseType ?? missing("TSConditionalType", "falseType"),
    }),
    TSConstructSignatureDeclaration: (f, missing) => ({
        type: "TSConstructSignatureDeclaration",
        start: f.start ?? 0,
        end: f.end ?? 0,
        typeParameters: f.typeParameters ?? null,
        params: f.params ?? [],
        returnType: f.returnType ?? null,
    }),
    TSConstructorType: (f, missing) => ({
        type: "TSConstructorType",
        start: f.start ?? 0,
        end: f.end ?? 0,
        typeParameters: f.typeParameters ?? null,
        params: f.params ?? [],
        returnType: f.returnType ?? null,
        abstract: f.abstract ?? false,
    }),
    TSDeclareFunction: (f, missing) => ({
        type: "TSDeclareFunction",
        start: f.start ?? 0,
        end: f.end ?? 0,
        id: f.id ?? null,
        generator: f.generator ?? false,
        async: f.async ?? false,
        params: f.params ?? [],
        body: f.body ?? null,
        expression: f.expression ?? false,
        declare: f.declare ?? false,
        typeParameters: f.typeParameters ?? null,
        returnType: f.returnType ?? null,
    }),
    TSEmptyBodyFunctionExpression: (f, missing) => ({
        type: "TSEmptyBodyFunctionExpression",
        start: f.start ?? 0,
        end: f.end ?? 0,
        id: f.id ?? null,
        generator: f.generator ?? false,
        async: f.async ?? false,
        params: f.params ?? [],
        body: f.body ?? null,
        expression: f.expression ?? false,
        declare: f.declare ?? false,
        typeParameters: f.typeParameters ?? null,
        returnType: f.returnType ?? null,
    }),
    TSEnumBody: (f, missing) => ({
        type: "TSEnumBody",
        start: f.start ?? 0,
        end: f.end ?? 0,
        members: f.members ?? [],
    }),
    TSEnumDeclaration: (f, missing) => ({
        type: "TSEnumDeclaration",
        start: f.start ?? 0,
        end: f.end ?? 0,
        id: f.id ?? missing("TSEnumDeclaration", "id"),
        body: f.body ?? missing("TSEnumDeclaration", "body"),
        const: f.const ?? false,
        declare: f.declare ?? false,
    }),
    TSEnumMember: (f, missing) => ({
        type: "TSEnumMember",
        start: f.start ?? 0,
        end: f.end ?? 0,
        id: f.id ?? missing("TSEnumMember", "id"),
        initializer: f.initializer ?? null,
        computed: f.computed ?? false,
    }),
    TSExportAssignment: (f, missing) => ({
        type: "TSExportAssignment",
        start: f.start ?? 0,
        end: f.end ?? 0,
        expression: f.expression ?? missing("TSExportAssignment", "expression"),
    }),
    TSExternalModuleReference: (f, missing) => ({
        type: "TSExternalModuleReference",
        start: f.start ?? 0,
        end: f.end ?? 0,
        expression: f.expression ?? missing("TSExternalModuleReference", "expression"),
    }),
    TSFunctionType: (f, missing) => ({
        type: "TSFunctionType",
        start: f.start ?? 0,
        end: f.end ?? 0,
        typeParameters: f.typeParameters ?? null,
        params: f.params ?? [],
        returnType: f.returnType ?? null,
    }),
    TSImportEqualsDeclaration: (f, missing) => ({
        type: "TSImportEqualsDeclaration",
        start: f.start ?? 0,
        end: f.end ?? 0,
        id: f.id ?? missing("TSImportEqualsDeclaration", "id"),
        moduleReference: f.moduleReference ?? missing("TSImportEqualsDeclaration", "moduleReference"),
        importKind: f.importKind ?? missing("TSImportEqualsDeclaration", "importKind"),
    }),
    TSImportType: (f, missing) => ({
        type: "TSImportType",
        start: f.start ?? 0,
        end: f.end ?? 0,
        source: f.source ?? missing("TSImportType", "source"),
        options: f.options ?? null,
        qualifier: f.qualifier ?? null,
        typeArguments: f.typeArguments ?? null,
    }),
    TSIndexSignature: (f, missing) => ({
        type: "TSIndexSignature",
        start: f.start ?? 0,
        end: f.end ?? 0,
        parameters: f.parameters ?? [],
        typeAnnotation: f.typeAnnotation ?? null,
        readonly: f.readonly ?? false,
        static: f.static ?? false,
        accessibility: f.accessibility ?? null,
    }),
    TSIndexedAccessType: (f, missing) => ({
        type: "TSIndexedAccessType",
        start: f.start ?? 0,
        end: f.end ?? 0,
        objectType: f.objectType ?? missing("TSIndexedAccessType", "objectType"),
        indexType: f.indexType ?? missing("TSIndexedAccessType", "indexType"),
    }),
    TSInferType: (f, missing) => ({
        type: "TSInferType",
        start: f.start ?? 0,
        end: f.end ?? 0,
        typeParameter: f.typeParameter ?? missing("TSInferType", "typeParameter"),
    }),
    TSInstantiationExpression: (f, missing) => ({
        type: "TSInstantiationExpression",
        start: f.start ?? 0,
        end: f.end ?? 0,
        expression: f.expression ?? missing("TSInstantiationExpression", "expression"),
        typeArguments: f.typeArguments ?? missing("TSInstantiationExpression", "typeArguments"),
    }),
    TSInterfaceBody: (f, missing) => ({
        type: "TSInterfaceBody",
        start: f.start ?? 0,
        end: f.end ?? 0,
        body: f.body ?? [],
    }),
    TSInterfaceDeclaration: (f, missing) => ({
        type: "TSInterfaceDeclaration",
        start: f.start ?? 0,
        end: f.end ?? 0,
        id: f.id ?? missing("TSInterfaceDeclaration", "id"),
        typeParameters: f.typeParameters ?? null,
        extends: f.extends ?? [],
        body: f.body ?? missing("TSInterfaceDeclaration", "body"),
        declare: f.declare ?? false,
    }),
    TSInterfaceHeritage: (f, missing) => ({
        type: "TSInterfaceHeritage",
        start: f.start ?? 0,
        end: f.end ?? 0,
        expression: f.expression ?? missing("TSInterfaceHeritage", "expression"),
        typeArguments: f.typeArguments ?? null,
    }),
    TSIntersectionType: (f, missing) => ({
        type: "TSIntersectionType",
        start: f.start ?? 0,
        end: f.end ?? 0,
        types: f.types ?? [],
    }),
    TSIntrinsicKeyword: (f, missing) => ({
        type: "TSIntrinsicKeyword",
        start: f.start ?? 0,
        end: f.end ?? 0,
    }),
    TSLiteralType: (f, missing) => ({
        type: "TSLiteralType",
        start: f.start ?? 0,
        end: f.end ?? 0,
        literal: f.literal ?? missing("TSLiteralType", "literal"),
    }),
    TSMappedType: (f, missing) => ({
        type: "TSMappedType",
        start: f.start ?? 0,
        end: f.end ?? 0,
        key: f.key ?? missing("TSMappedType", "key"),
        constraint: f.constraint ?? missing("TSMappedType", "constraint"),
        nameType: f.nameType ?? null,
        typeAnnotation: f.typeAnnotation ?? null,
        optional: f.optional ?? false,
        readonly: f.readonly ?? null,
    }),
    TSMethodSignature: (f, missing) => ({
        type: "TSMethodSignature",
        start: f.start ?? 0,
        end: f.end ?? 0,
        typeParameters: f.typeParameters ?? null,
        params: f.params ?? [],
        returnType: f.returnType ?? null,
        key: f.key ?? missing("TSMethodSignature", "key"),
        computed: f.computed ?? false,
        optional: f.optional ?? false,
        kind: f.kind ?? missing("TSMethodSignature", "kind"),
        readonly: f.readonly ?? false,
        accessibility: f.accessibility ?? null,
        static: f.static ?? false,
    }),
    TSModuleBlock: (f, missing) => ({
        type: "TSModuleBlock",
        start: f.start ?? 0,
        end: f.end ?? 0,
        body: f.body ?? [],
    }),
    TSModuleDeclaration: (f, missing) => ({
        type: "TSModuleDeclaration",
        start: f.start ?? 0,
        end: f.end ?? 0,
        id: f.id ?? missing("TSModuleDeclaration", "id"),
        kind: f.kind ?? missing("TSModuleDeclaration", "kind"),
        declare: f.declare ?? false,
        global: f.global ?? f.kind === "global",
    }),
    TSNamedTupleMember: (f, missing) => ({
        type: "TSNamedTupleMember",
        start: f.start ?? 0,
        end: f.end ?? 0,
        label: f.label ?? missing("TSNamedTupleMember", "label"),
        elementType: f.elementType ?? missing("TSNamedTupleMember", "elementType"),
        optional: f.optional ?? false,
    }),
    TSNamespaceExportDeclaration: (f, missing) => ({
        type: "TSNamespaceExportDeclaration",
        start: f.start ?? 0,
        end: f.end ?? 0,
        id: f.id ?? missing("TSNamespaceExportDeclaration", "id"),
    }),
    TSNeverKeyword: (f, missing) => ({
        type: "TSNeverKeyword",
        start: f.start ?? 0,
        end: f.end ?? 0,
    }),
    TSNonNullExpression: (f, missing) => ({
        type: "TSNonNullExpression",
        start: f.start ?? 0,
        end: f.end ?? 0,
        expression: f.expression ?? missing("TSNonNullExpression", "expression"),
    }),
    TSNullKeyword: (f, missing) => ({
        type: "TSNullKeyword",
        start: f.start ?? 0,
        end: f.end ?? 0,
    }),
    TSNumberKeyword: (f, missing) => ({
        type: "TSNumberKeyword",
        start: f.start ?? 0,
        end: f.end ?? 0,
    }),
    TSObjectKeyword: (f, missing) => ({
        type: "TSObjectKeyword",
        start: f.start ?? 0,
        end: f.end ?? 0,
    }),
    TSOptionalType: (f, missing) => ({
        type: "TSOptionalType",
        start: f.start ?? 0,
        end: f.end ?? 0,
        typeAnnotation: f.typeAnnotation ?? missing("TSOptionalType", "typeAnnotation"),
    }),
    TSParameterProperty: (f, missing) => ({
        type: "TSParameterProperty",
        start: f.start ?? 0,
        end: f.end ?? 0,
        accessibility: f.accessibility ?? null,
        decorators: f.decorators ?? [],
        override: f.override ?? false,
        parameter: f.parameter ?? missing("TSParameterProperty", "parameter"),
        readonly: f.readonly ?? false,
        static: f.static ?? false,
    }),
    TSParenthesizedType: (f, missing) => ({
        type: "TSParenthesizedType",
        start: f.start ?? 0,
        end: f.end ?? 0,
        typeAnnotation: f.typeAnnotation ?? missing("TSParenthesizedType", "typeAnnotation"),
    }),
    TSPropertySignature: (f, missing) => ({
        type: "TSPropertySignature",
        start: f.start ?? 0,
        end: f.end ?? 0,
        computed: f.computed ?? false,
        optional: f.optional ?? false,
        readonly: f.readonly ?? false,
        key: f.key ?? missing("TSPropertySignature", "key"),
        typeAnnotation: f.typeAnnotation ?? null,
        accessibility: f.accessibility ?? null,
        static: f.static ?? false,
    }),
    TSQualifiedName: (f, missing) => ({
        type: "TSQualifiedName",
        start: f.start ?? 0,
        end: f.end ?? 0,
        left: f.left ?? missing("TSQualifiedName", "left"),
        right: f.right ?? missing("TSQualifiedName", "right"),
    }),
    TSRestType: (f, missing) => ({
        type: "TSRestType",
        start: f.start ?? 0,
        end: f.end ?? 0,
        typeAnnotation: f.typeAnnotation ?? missing("TSRestType", "typeAnnotation"),
    }),
    TSSatisfiesExpression: (f, missing) => ({
        type: "TSSatisfiesExpression",
        start: f.start ?? 0,
        end: f.end ?? 0,
        expression: f.expression ?? missing("TSSatisfiesExpression", "expression"),
        typeAnnotation: f.typeAnnotation ?? missing("TSSatisfiesExpression", "typeAnnotation"),
    }),
    TSStringKeyword: (f, missing) => ({
        type: "TSStringKeyword",
        start: f.start ?? 0,
        end: f.end ?? 0,
    }),
    TSSymbolKeyword: (f, missing) => ({
        type: "TSSymbolKeyword",
        start: f.start ?? 0,
        end: f.end ?? 0,
    }),
    TSTemplateLiteralType: (f, missing) => ({
        type: "TSTemplateLiteralType",
        start: f.start ?? 0,
        end: f.end ?? 0,
        quasis: f.quasis ?? [],
        types: f.types ?? [],
    }),
    TSThisType: (f, missing) => ({
        type: "TSThisType",
        start: f.start ?? 0,
        end: f.end ?? 0,
    }),
    TSTupleType: (f, missing) => ({
        type: "TSTupleType",
        start: f.start ?? 0,
        end: f.end ?? 0,
        elementTypes: f.elementTypes ?? [],
    }),
    TSTypeAliasDeclaration: (f, missing) => ({
        type: "TSTypeAliasDeclaration",
        start: f.start ?? 0,
        end: f.end ?? 0,
        id: f.id ?? missing("TSTypeAliasDeclaration", "id"),
        typeParameters: f.typeParameters ?? null,
        typeAnnotation: f.typeAnnotation ?? missing("TSTypeAliasDeclaration", "typeAnnotation"),
        declare: f.declare ?? false,
    }),
    TSTypeAnnotation: (f, missing) => ({
        type: "TSTypeAnnotation",
        start: f.start ?? 0,
        end: f.end ?? 0,
        typeAnnotation: f.typeAnnotation ?? missing("TSTypeAnnotation", "typeAnnotation"),
    }),
    TSTypeAssertion: (f, missing) => ({
        type: "TSTypeAssertion",
        start: f.start ?? 0,
        end: f.end ?? 0,
        expression: f.expression ?? missing("TSTypeAssertion", "expression"),
        typeAnnotation: f.typeAnnotation ?? missing("TSTypeAssertion", "typeAnnotation"),
    }),
    TSTypeLiteral: (f, missing) => ({
        type: "TSTypeLiteral",
        start: f.start ?? 0,
        end: f.end ?? 0,
        members: f.members ?? [],
    }),
    TSTypeOperator: (f, missing) => ({
        type: "TSTypeOperator",
        start: f.start ?? 0,
        end: f.end ?? 0,
        operator: f.operator ?? missing("TSTypeOperator", "operator"),
        typeAnnotation: f.typeAnnotation ?? missing("TSTypeOperator", "typeAnnotation"),
    }),
    TSTypeParameter: (f, missing) => ({
        type: "TSTypeParameter",
        start: f.start ?? 0,
        end: f.end ?? 0,
        name: f.name ?? missing("TSTypeParameter", "name"),
        constraint: f.constraint ?? null,
        default: f.default ?? null,
        in: f.in ?? false,
        out: f.out ?? false,
        const: f.const ?? false,
    }),
    TSTypeParameterDeclaration: (f, missing) => ({
        type: "TSTypeParameterDeclaration",
        start: f.start ?? 0,
        end: f.end ?? 0,
        params: f.params ?? [],
    }),
    TSTypeParameterInstantiation: (f, missing) => ({
        type: "TSTypeParameterInstantiation",
        start: f.start ?? 0,
        end: f.end ?? 0,
        params: f.params ?? [],
    }),
    TSTypePredicate: (f, missing) => ({
        type: "TSTypePredicate",
        start: f.start ?? 0,
        end: f.end ?? 0,
        parameterName: f.parameterName ?? missing("TSTypePredicate", "parameterName"),
        asserts: f.asserts ?? false,
        typeAnnotation: f.typeAnnotation ?? null,
    }),
    TSTypeQuery: (f, missing) => ({
        type: "TSTypeQuery",
        start: f.start ?? 0,
        end: f.end ?? 0,
        exprName: f.exprName ?? missing("TSTypeQuery", "exprName"),
        typeArguments: f.typeArguments ?? null,
    }),
    TSTypeReference: (f, missing) => ({
        type: "TSTypeReference",
        start: f.start ?? 0,
        end: f.end ?? 0,
        typeName: f.typeName ?? missing("TSTypeReference", "typeName"),
        typeArguments: f.typeArguments ?? null,
    }),
    TSUndefinedKeyword: (f, missing) => ({
        type: "TSUndefinedKeyword",
        start: f.start ?? 0,
        end: f.end ?? 0,
    }),
    TSUnionType: (f, missing) => ({
        type: "TSUnionType",
        start: f.start ?? 0,
        end: f.end ?? 0,
        types: f.types ?? [],
    }),
    TSUnknownKeyword: (f, missing) => ({
        type: "TSUnknownKeyword",
        start: f.start ?? 0,
        end: f.end ?? 0,
    }),
    TSVoidKeyword: (f, missing) => ({
        type: "TSVoidKeyword",
        start: f.start ?? 0,
        end: f.end ?? 0,
    }),
    TaggedTemplateExpression: (f, missing) => ({
        type: "TaggedTemplateExpression",
        start: f.start ?? 0,
        end: f.end ?? 0,
        tag: f.tag ?? missing("TaggedTemplateExpression", "tag"),
        quasi: f.quasi ?? missing("TaggedTemplateExpression", "quasi"),
    }),
    TemplateElement: (f, missing) => ({
        type: "TemplateElement",
        start: f.start ?? 0,
        end: f.end ?? 0,
        value: f.value ?? missing("TemplateElement", "value"),
        tail: f.tail ?? false,
    }),
    TemplateLiteral: (f, missing) => ({
        type: "TemplateLiteral",
        start: f.start ?? 0,
        end: f.end ?? 0,
        quasis: f.quasis ?? [],
        expressions: f.expressions ?? [],
    }),
    ThisExpression: (f, missing) => ({
        type: "ThisExpression",
        start: f.start ?? 0,
        end: f.end ?? 0,
    }),
    ThrowStatement: (f, missing) => ({
        type: "ThrowStatement",
        start: f.start ?? 0,
        end: f.end ?? 0,
        argument: f.argument ?? missing("ThrowStatement", "argument"),
    }),
    TryStatement: (f, missing) => ({
        type: "TryStatement",
        start: f.start ?? 0,
        end: f.end ?? 0,
        block: f.block ?? missing("TryStatement", "block"),
        handler: f.handler ?? null,
        finalizer: f.finalizer ?? null,
    }),
    UnaryExpression: (f, missing) => ({
        type: "UnaryExpression",
        start: f.start ?? 0,
        end: f.end ?? 0,
        operator: f.operator ?? missing("UnaryExpression", "operator"),
        prefix: f.prefix ?? true,
        argument: f.argument ?? missing("UnaryExpression", "argument"),
    }),
    UpdateExpression: (f, missing) => ({
        type: "UpdateExpression",
        start: f.start ?? 0,
        end: f.end ?? 0,
        operator: f.operator ?? missing("UpdateExpression", "operator"),
        prefix: f.prefix ?? false,
        argument: f.argument ?? missing("UpdateExpression", "argument"),
    }),
    VariableDeclaration: (f, missing) => ({
        type: "VariableDeclaration",
        start: f.start ?? 0,
        end: f.end ?? 0,
        kind: f.kind ?? missing("VariableDeclaration", "kind"),
        declarations: f.declarations ?? [],
    }),
    VariableDeclarator: (f, missing) => ({
        type: "VariableDeclarator",
        start: f.start ?? 0,
        end: f.end ?? 0,
        id: f.id ?? missing("VariableDeclarator", "id"),
        init: f.init ?? null,
    }),
    WhileStatement: (f, missing) => ({
        type: "WhileStatement",
        start: f.start ?? 0,
        end: f.end ?? 0,
        test: f.test ?? missing("WhileStatement", "test"),
        body: f.body ?? missing("WhileStatement", "body"),
    }),
    WithStatement: (f, missing) => ({
        type: "WithStatement",
        start: f.start ?? 0,
        end: f.end ?? 0,
        object: f.object ?? missing("WithStatement", "object"),
        body: f.body ?? missing("WithStatement", "body"),
    }),
    YieldExpression: (f, missing) => ({
        type: "YieldExpression",
        start: f.start ?? 0,
        end: f.end ?? 0,
        delegate: f.delegate ?? false,
        argument: f.argument ?? null,
    }),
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
