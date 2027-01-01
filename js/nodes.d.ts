// The node types of the syntax tree, generated from the shapes in crates/unos-parser/src/estree. Run the
// tests of unos-parser with UNOS_BLESS=1 to rewrite them.
//
// Child nodes are typed as `Node`; testing their `type` narrows them. Fields that only TypeScript sources
// have are optional, and so are fields that only some nodes of a type have.

export interface BaseNode {
    /** UTF-16 offset. */
    start: number;
    /** UTF-16 offset. */
    end: number;
}

/** The `type` of a node. */
export type NodeType = keyof NodeMap;

/** A node of the syntax tree: ESTree for JavaScript and JSX, TypeScript-ESTree for TypeScript. */
export type Node = NodeMap[NodeType];

// BEGIN GENERATED
export interface AccessorProperty extends BaseNode {
    type: "AccessorProperty";
    decorators: Node[];
    key: Node;
    value: Node | null;
    computed: boolean;
    static: boolean;
    typeAnnotation?: Node | null;
    optional?: boolean;
    definite?: boolean;
    declare?: boolean;
    override?: boolean;
    readonly?: boolean;
    accessibility?: "private" | "protected" | "public" | null;
}

export interface ArrayExpression extends BaseNode {
    type: "ArrayExpression";
    elements: (Node | null)[];
}

export interface ArrayPattern extends BaseNode {
    type: "ArrayPattern";
    elements: (Node | null)[];
    decorators?: Node[];
    optional?: boolean;
    typeAnnotation?: Node | null;
}

export interface ArrowFunctionExpression extends BaseNode {
    type: "ArrowFunctionExpression";
    id: null;
    generator: false;
    async: boolean;
    params: Node[];
    body: Node;
    expression: boolean;
    typeParameters?: Node | null;
    returnType?: Node | null;
}

export interface AssignmentExpression extends BaseNode {
    type: "AssignmentExpression";
    left: Node;
    operator:
        | "%="
        | "&&="
        | "&="
        | "**="
        | "*="
        | "+="
        | "-="
        | "/="
        | "<<="
        | "="
        | ">>="
        | ">>>="
        | "??="
        | "^="
        | "|="
        | "||=";
    right: Node;
}

export interface AssignmentPattern extends BaseNode {
    type: "AssignmentPattern";
    left: Node;
    right: Node;
    decorators?: Node[];
    optional?: boolean;
    typeAnnotation?: Node | null;
}

export interface AwaitExpression extends BaseNode {
    type: "AwaitExpression";
    argument: Node;
}

export interface BinaryExpression extends BaseNode {
    type: "BinaryExpression";
    left: Node;
    operator:
        | "!="
        | "!=="
        | "%"
        | "&"
        | "*"
        | "**"
        | "+"
        | "-"
        | "/"
        | "<"
        | "<<"
        | "<="
        | "=="
        | "==="
        | ">"
        | ">="
        | ">>"
        | ">>>"
        | "^"
        | "in"
        | "instanceof"
        | "|";
    right: Node;
}

export interface BlockStatement extends BaseNode {
    type: "BlockStatement";
    body: Node[];
}

export interface BreakStatement extends BaseNode {
    type: "BreakStatement";
    label: Node | null;
}

export interface CallExpression extends BaseNode {
    type: "CallExpression";
    callee: Node;
    arguments: Node[];
    optional: boolean;
    typeArguments?: Node | null;
}

export interface CatchClause extends BaseNode {
    type: "CatchClause";
    param: Node | null;
    body: Node;
}

export interface ChainExpression extends BaseNode {
    type: "ChainExpression";
    expression: Node;
}

export interface ClassBody extends BaseNode {
    type: "ClassBody";
    body: Node[];
}

export interface ClassDeclaration extends BaseNode {
    type: "ClassDeclaration";
    decorators: Node[];
    id: Node | null;
    superClass: Node | null;
    body: Node;
    typeParameters?: Node | null;
    superTypeArguments?: Node | null;
    implements?: Node[];
    abstract?: boolean;
    declare?: boolean;
}

export interface ClassExpression extends BaseNode {
    type: "ClassExpression";
    decorators: Node[];
    id: Node | null;
    superClass: Node | null;
    body: Node;
    typeParameters?: Node | null;
    superTypeArguments?: Node | null;
    implements?: Node[];
    abstract?: boolean;
    declare?: boolean;
}

export interface ConditionalExpression extends BaseNode {
    type: "ConditionalExpression";
    test: Node;
    consequent: Node;
    alternate: Node;
}

export interface ContinueStatement extends BaseNode {
    type: "ContinueStatement";
    label: Node | null;
}

export interface DebuggerStatement extends BaseNode {
    type: "DebuggerStatement";
}

export interface Decorator extends BaseNode {
    type: "Decorator";
    expression: Node;
}

export interface DoWhileStatement extends BaseNode {
    type: "DoWhileStatement";
    body: Node;
    test: Node;
}

export interface EmptyStatement extends BaseNode {
    type: "EmptyStatement";
}

export interface ExportAllDeclaration extends BaseNode {
    type: "ExportAllDeclaration";
    exported: Node | null;
    source: Node;
    attributes: Node[];
    exportKind?: "type" | "value";
}

export interface ExportDefaultDeclaration extends BaseNode {
    type: "ExportDefaultDeclaration";
    declaration: Node;
    exportKind?: "value";
}

export interface ExportNamedDeclaration extends BaseNode {
    type: "ExportNamedDeclaration";
    declaration: Node | null;
    specifiers: Node[];
    source: Node | null;
    attributes: Node[];
    exportKind?: "type" | "value";
}

export interface ExportSpecifier extends BaseNode {
    type: "ExportSpecifier";
    local: Node;
    exported: Node;
    exportKind?: "type" | "value";
}

export interface ExpressionStatement extends BaseNode {
    type: "ExpressionStatement";
    expression: Node;
    directive?: string | null;
}

export interface ForInStatement extends BaseNode {
    type: "ForInStatement";
    left: Node;
    right: Node;
    body: Node;
}

export interface ForOfStatement extends BaseNode {
    type: "ForOfStatement";
    await: boolean;
    left: Node;
    right: Node;
    body: Node;
}

export interface ForStatement extends BaseNode {
    type: "ForStatement";
    init: Node | null;
    test: Node | null;
    update: Node | null;
    body: Node;
}

export interface FunctionDeclaration extends BaseNode {
    type: "FunctionDeclaration";
    id: Node | null;
    generator: boolean;
    async: boolean;
    params: Node[];
    body: Node;
    expression: false;
    declare?: boolean;
    typeParameters?: Node | null;
    returnType?: Node | null;
}

export interface FunctionExpression extends BaseNode {
    type: "FunctionExpression";
    id: Node | null;
    generator: boolean;
    async: boolean;
    params: Node[];
    body: Node;
    expression: false;
    declare?: boolean;
    typeParameters?: Node | null;
    returnType?: Node | null;
}

export interface Hashbang extends BaseNode {
    type: "Hashbang";
    value: string;
}

export interface Identifier extends BaseNode {
    type: "Identifier";
    name: string;
    decorators?: Node[];
    optional?: boolean;
    typeAnnotation?: Node | null;
}

export interface IfStatement extends BaseNode {
    type: "IfStatement";
    test: Node;
    consequent: Node;
    alternate: Node | null;
}

export interface ImportAttribute extends BaseNode {
    type: "ImportAttribute";
    key: Node;
    value: Node;
}

export interface ImportDeclaration extends BaseNode {
    type: "ImportDeclaration";
    specifiers: Node[];
    source: Node;
    attributes: Node[];
    phase: "defer" | "source" | null;
    importKind?: "type" | "value";
}

export interface ImportDefaultSpecifier extends BaseNode {
    type: "ImportDefaultSpecifier";
    local: Node;
}

export interface ImportExpression extends BaseNode {
    type: "ImportExpression";
    source: Node;
    options: Node | null;
    phase: "defer" | "source" | null;
}

export interface ImportNamespaceSpecifier extends BaseNode {
    type: "ImportNamespaceSpecifier";
    local: Node;
}

export interface ImportSpecifier extends BaseNode {
    type: "ImportSpecifier";
    imported: Node;
    local: Node;
    importKind?: "type" | "value";
}

export interface JSXAttribute extends BaseNode {
    type: "JSXAttribute";
    name: Node;
    value: Node | null;
}

export interface JSXClosingElement extends BaseNode {
    type: "JSXClosingElement";
    name: Node;
}

export interface JSXClosingFragment extends BaseNode {
    type: "JSXClosingFragment";
}

export interface JSXElement extends BaseNode {
    type: "JSXElement";
    openingElement: Node;
    children: Node[];
    closingElement: Node | null;
}

export interface JSXEmptyExpression extends BaseNode {
    type: "JSXEmptyExpression";
}

export interface JSXExpressionContainer extends BaseNode {
    type: "JSXExpressionContainer";
    expression: Node;
}

export interface JSXFragment extends BaseNode {
    type: "JSXFragment";
    openingFragment: Node;
    children: Node[];
    closingFragment: Node;
}

export interface JSXIdentifier extends BaseNode {
    type: "JSXIdentifier";
    name: string;
}

export interface JSXMemberExpression extends BaseNode {
    type: "JSXMemberExpression";
    object: Node;
    property: Node;
}

export interface JSXNamespacedName extends BaseNode {
    type: "JSXNamespacedName";
    namespace: Node;
    name: Node;
}

export interface JSXOpeningElement extends BaseNode {
    type: "JSXOpeningElement";
    name: Node;
    attributes: Node[];
    selfClosing: boolean;
    typeArguments?: Node | null;
}

export interface JSXOpeningFragment extends BaseNode {
    type: "JSXOpeningFragment";
}

export interface JSXSpreadAttribute extends BaseNode {
    type: "JSXSpreadAttribute";
    argument: Node;
}

export interface JSXSpreadChild extends BaseNode {
    type: "JSXSpreadChild";
    expression: Node;
}

export interface JSXText extends BaseNode {
    type: "JSXText";
    value: string;
    raw: string;
}

export interface LabeledStatement extends BaseNode {
    type: "LabeledStatement";
    label: Node;
    body: Node;
}

export interface Literal extends BaseNode {
    type: "Literal";
    value: boolean | RegExp | bigint | number | string | null;
    raw: string;
    regex?: { pattern: string; flags: string };
    bigint?: string;
}

export interface LogicalExpression extends BaseNode {
    type: "LogicalExpression";
    left: Node;
    operator: "&&" | "??" | "||";
    right: Node;
}

export interface MemberExpression extends BaseNode {
    type: "MemberExpression";
    object: Node;
    property: Node;
    computed: boolean;
    optional: boolean;
}

export interface MetaProperty extends BaseNode {
    type: "MetaProperty";
    meta: Node;
    property: Node;
}

export interface MethodDefinition extends BaseNode {
    type: "MethodDefinition";
    decorators: Node[];
    key: Node;
    value: Node;
    kind: "constructor" | "get" | "method" | "set";
    computed: boolean;
    static: boolean;
    override?: boolean;
    optional?: boolean;
    accessibility?: "private" | "protected" | "public" | null;
}

export interface NewExpression extends BaseNode {
    type: "NewExpression";
    callee: Node;
    arguments: Node[];
    typeArguments?: Node | null;
}

export interface ObjectExpression extends BaseNode {
    type: "ObjectExpression";
    properties: Node[];
}

export interface ObjectPattern extends BaseNode {
    type: "ObjectPattern";
    properties: Node[];
    decorators?: Node[];
    optional?: boolean;
    typeAnnotation?: Node | null;
}

export interface ParenthesizedExpression extends BaseNode {
    type: "ParenthesizedExpression";
    expression: Node;
}

export interface PrivateIdentifier extends BaseNode {
    type: "PrivateIdentifier";
    name: string;
}

export interface Program extends BaseNode {
    type: "Program";
    sourceType: "module" | "script";
    hashbang: Node | null;
    body: Node[];
}

export interface Property extends BaseNode {
    type: "Property";
    kind: "get" | "init" | "set";
    key: Node;
    value: Node;
    method: boolean;
    shorthand: boolean;
    computed: boolean;
    optional?: false;
}

export interface PropertyDefinition extends BaseNode {
    type: "PropertyDefinition";
    decorators: Node[];
    key: Node;
    value: Node | null;
    computed: boolean;
    static: boolean;
    typeAnnotation?: Node | null;
    optional?: boolean;
    definite?: boolean;
    declare?: boolean;
    override?: boolean;
    readonly?: boolean;
    accessibility?: "private" | "protected" | "public" | null;
}

export interface RestElement extends BaseNode {
    type: "RestElement";
    argument: Node;
    decorators?: Node[];
    optional?: boolean;
    typeAnnotation?: Node | null;
    value?: null;
}

export interface ReturnStatement extends BaseNode {
    type: "ReturnStatement";
    argument: Node | null;
}

export interface SequenceExpression extends BaseNode {
    type: "SequenceExpression";
    expressions: Node[];
}

export interface SpreadElement extends BaseNode {
    type: "SpreadElement";
    argument: Node;
}

export interface StaticBlock extends BaseNode {
    type: "StaticBlock";
    body: Node[];
}

export interface Super extends BaseNode {
    type: "Super";
}

export interface SwitchCase extends BaseNode {
    type: "SwitchCase";
    test: Node | null;
    consequent: Node[];
}

export interface SwitchStatement extends BaseNode {
    type: "SwitchStatement";
    discriminant: Node;
    cases: Node[];
}

export interface TSAbstractAccessorProperty extends BaseNode {
    type: "TSAbstractAccessorProperty";
    decorators: Node[];
    key: Node;
    value: Node | null;
    computed: boolean;
    static: boolean;
    typeAnnotation: Node | null;
    optional: boolean;
    definite: boolean;
    declare: boolean;
    override: boolean;
    readonly: boolean;
    accessibility: "private" | "protected" | "public" | null;
}

export interface TSAbstractMethodDefinition extends BaseNode {
    type: "TSAbstractMethodDefinition";
    decorators: Node[];
    key: Node;
    value: Node;
    kind: "constructor" | "get" | "method" | "set";
    computed: boolean;
    static: boolean;
    override: boolean;
    optional: boolean;
    accessibility: "private" | "protected" | "public" | null;
}

export interface TSAbstractPropertyDefinition extends BaseNode {
    type: "TSAbstractPropertyDefinition";
    decorators: Node[];
    key: Node;
    value: Node | null;
    computed: boolean;
    static: boolean;
    typeAnnotation: Node | null;
    optional: boolean;
    definite: boolean;
    declare: boolean;
    override: boolean;
    readonly: boolean;
    accessibility: "private" | "protected" | "public" | null;
}

export interface TSAnyKeyword extends BaseNode {
    type: "TSAnyKeyword";
}

export interface TSArrayType extends BaseNode {
    type: "TSArrayType";
    elementType: Node;
}

export interface TSAsExpression extends BaseNode {
    type: "TSAsExpression";
    expression: Node;
    typeAnnotation: Node;
}

export interface TSBigIntKeyword extends BaseNode {
    type: "TSBigIntKeyword";
}

export interface TSBooleanKeyword extends BaseNode {
    type: "TSBooleanKeyword";
}

export interface TSCallSignatureDeclaration extends BaseNode {
    type: "TSCallSignatureDeclaration";
    typeParameters: Node | null;
    params: Node[];
    returnType: Node | null;
}

export interface TSClassImplements extends BaseNode {
    type: "TSClassImplements";
    expression: Node;
    typeArguments: Node | null;
}

export interface TSConditionalType extends BaseNode {
    type: "TSConditionalType";
    checkType: Node;
    extendsType: Node;
    trueType: Node;
    falseType: Node;
}

export interface TSConstructSignatureDeclaration extends BaseNode {
    type: "TSConstructSignatureDeclaration";
    typeParameters: Node | null;
    params: Node[];
    returnType: Node | null;
}

export interface TSConstructorType extends BaseNode {
    type: "TSConstructorType";
    typeParameters: Node | null;
    params: Node[];
    returnType: Node | null;
    abstract: boolean;
}

export interface TSDeclareFunction extends BaseNode {
    type: "TSDeclareFunction";
    id: Node | null;
    generator: boolean;
    async: boolean;
    params: Node[];
    body: null;
    expression: false;
    declare: boolean;
    typeParameters: Node | null;
    returnType: Node | null;
}

export interface TSEmptyBodyFunctionExpression extends BaseNode {
    type: "TSEmptyBodyFunctionExpression";
    id: Node | null;
    generator: boolean;
    async: boolean;
    params: Node[];
    body: null;
    expression: false;
    declare: boolean;
    typeParameters: Node | null;
    returnType: Node | null;
}

export interface TSEnumBody extends BaseNode {
    type: "TSEnumBody";
    members: Node[];
}

export interface TSEnumDeclaration extends BaseNode {
    type: "TSEnumDeclaration";
    id: Node;
    body: Node;
    const: boolean;
    declare: boolean;
}

export interface TSEnumMember extends BaseNode {
    type: "TSEnumMember";
    id: Node;
    initializer: Node | null;
    computed: boolean;
}

export interface TSExportAssignment extends BaseNode {
    type: "TSExportAssignment";
    expression: Node;
}

export interface TSExternalModuleReference extends BaseNode {
    type: "TSExternalModuleReference";
    expression: Node;
}

export interface TSFunctionType extends BaseNode {
    type: "TSFunctionType";
    typeParameters: Node | null;
    params: Node[];
    returnType: Node | null;
}

export interface TSImportEqualsDeclaration extends BaseNode {
    type: "TSImportEqualsDeclaration";
    id: Node;
    moduleReference: Node;
    importKind: "type" | "value";
}

export interface TSImportType extends BaseNode {
    type: "TSImportType";
    source: Node;
    options: Node | null;
    qualifier: Node | null;
    typeArguments: Node | null;
}

export interface TSIndexSignature extends BaseNode {
    type: "TSIndexSignature";
    parameters: Node[];
    typeAnnotation: Node | null;
    readonly: boolean;
    static: boolean;
    accessibility: "private" | "protected" | "public" | null;
}

export interface TSIndexedAccessType extends BaseNode {
    type: "TSIndexedAccessType";
    objectType: Node;
    indexType: Node;
}

export interface TSInferType extends BaseNode {
    type: "TSInferType";
    typeParameter: Node;
}

export interface TSInstantiationExpression extends BaseNode {
    type: "TSInstantiationExpression";
    expression: Node;
    typeArguments: Node;
}

export interface TSInterfaceBody extends BaseNode {
    type: "TSInterfaceBody";
    body: Node[];
}

export interface TSInterfaceDeclaration extends BaseNode {
    type: "TSInterfaceDeclaration";
    id: Node;
    typeParameters: Node | null;
    extends: Node[];
    body: Node;
    declare: boolean;
}

export interface TSInterfaceHeritage extends BaseNode {
    type: "TSInterfaceHeritage";
    expression: Node;
    typeArguments: Node | null;
}

export interface TSIntersectionType extends BaseNode {
    type: "TSIntersectionType";
    types: Node[];
}

export interface TSIntrinsicKeyword extends BaseNode {
    type: "TSIntrinsicKeyword";
}

export interface TSLiteralType extends BaseNode {
    type: "TSLiteralType";
    literal: Node;
}

export interface TSMappedType extends BaseNode {
    type: "TSMappedType";
    key: Node;
    constraint: Node;
    nameType: Node | null;
    typeAnnotation: Node | null;
    optional: boolean | "+" | "-";
    readonly: "+" | "-" | true | null;
}

export interface TSMethodSignature extends BaseNode {
    type: "TSMethodSignature";
    typeParameters: Node | null;
    params: Node[];
    returnType: Node | null;
    key: Node;
    computed: boolean;
    optional: boolean;
    kind: "get" | "method" | "set";
    readonly: false;
    accessibility: null;
    static: false;
}

export interface TSModuleBlock extends BaseNode {
    type: "TSModuleBlock";
    body: Node[];
}

export interface TSModuleDeclaration extends BaseNode {
    type: "TSModuleDeclaration";
    id: Node;
    body?: Node;
    kind: "global" | "module" | "namespace";
    declare: boolean;
    global: boolean;
    attributes?: Node[];
}

export interface TSNamedTupleMember extends BaseNode {
    type: "TSNamedTupleMember";
    label: Node;
    elementType: Node;
    optional: boolean;
}

export interface TSNamespaceExportDeclaration extends BaseNode {
    type: "TSNamespaceExportDeclaration";
    id: Node;
}

export interface TSNeverKeyword extends BaseNode {
    type: "TSNeverKeyword";
}

export interface TSNonNullExpression extends BaseNode {
    type: "TSNonNullExpression";
    expression: Node;
}

export interface TSNullKeyword extends BaseNode {
    type: "TSNullKeyword";
}

export interface TSNumberKeyword extends BaseNode {
    type: "TSNumberKeyword";
}

export interface TSObjectKeyword extends BaseNode {
    type: "TSObjectKeyword";
}

export interface TSOptionalType extends BaseNode {
    type: "TSOptionalType";
    typeAnnotation: Node;
}

export interface TSParameterProperty extends BaseNode {
    type: "TSParameterProperty";
    accessibility: "private" | "protected" | "public" | null;
    decorators: Node[];
    override: boolean;
    parameter: Node;
    readonly: boolean;
    static: false;
}

export interface TSParenthesizedType extends BaseNode {
    type: "TSParenthesizedType";
    typeAnnotation: Node;
}

export interface TSPropertySignature extends BaseNode {
    type: "TSPropertySignature";
    computed: boolean;
    optional: boolean;
    readonly: boolean;
    key: Node;
    typeAnnotation: Node | null;
    accessibility: null;
    static: false;
}

export interface TSQualifiedName extends BaseNode {
    type: "TSQualifiedName";
    left: Node;
    right: Node;
}

export interface TSRestType extends BaseNode {
    type: "TSRestType";
    typeAnnotation: Node;
}

export interface TSSatisfiesExpression extends BaseNode {
    type: "TSSatisfiesExpression";
    expression: Node;
    typeAnnotation: Node;
}

export interface TSStringKeyword extends BaseNode {
    type: "TSStringKeyword";
}

export interface TSSymbolKeyword extends BaseNode {
    type: "TSSymbolKeyword";
}

export interface TSTemplateLiteralType extends BaseNode {
    type: "TSTemplateLiteralType";
    quasis: Node[];
    types: Node[];
}

export interface TSThisType extends BaseNode {
    type: "TSThisType";
}

export interface TSTupleType extends BaseNode {
    type: "TSTupleType";
    elementTypes: Node[];
}

export interface TSTypeAliasDeclaration extends BaseNode {
    type: "TSTypeAliasDeclaration";
    id: Node;
    typeParameters: Node | null;
    typeAnnotation: Node;
    declare: boolean;
}

export interface TSTypeAnnotation extends BaseNode {
    type: "TSTypeAnnotation";
    typeAnnotation: Node;
}

export interface TSTypeAssertion extends BaseNode {
    type: "TSTypeAssertion";
    expression: Node;
    typeAnnotation: Node;
}

export interface TSTypeLiteral extends BaseNode {
    type: "TSTypeLiteral";
    members: Node[];
}

export interface TSTypeOperator extends BaseNode {
    type: "TSTypeOperator";
    operator: "keyof" | "readonly" | "unique";
    typeAnnotation: Node;
}

export interface TSTypeParameter extends BaseNode {
    type: "TSTypeParameter";
    name: Node;
    constraint: Node | null;
    default: Node | null;
    in: boolean;
    out: boolean;
    const: boolean;
}

export interface TSTypeParameterDeclaration extends BaseNode {
    type: "TSTypeParameterDeclaration";
    params: Node[];
}

export interface TSTypeParameterInstantiation extends BaseNode {
    type: "TSTypeParameterInstantiation";
    params: Node[];
}

export interface TSTypePredicate extends BaseNode {
    type: "TSTypePredicate";
    parameterName: Node;
    asserts: boolean;
    typeAnnotation: Node | null;
}

export interface TSTypeQuery extends BaseNode {
    type: "TSTypeQuery";
    exprName: Node;
    typeArguments: Node | null;
}

export interface TSTypeReference extends BaseNode {
    type: "TSTypeReference";
    typeName: Node;
    typeArguments: Node | null;
}

export interface TSUndefinedKeyword extends BaseNode {
    type: "TSUndefinedKeyword";
}

export interface TSUnionType extends BaseNode {
    type: "TSUnionType";
    types: Node[];
}

export interface TSUnknownKeyword extends BaseNode {
    type: "TSUnknownKeyword";
}

export interface TSVoidKeyword extends BaseNode {
    type: "TSVoidKeyword";
}

export interface TaggedTemplateExpression extends BaseNode {
    type: "TaggedTemplateExpression";
    tag: Node;
    quasi: Node;
    typeArguments?: Node | null;
}

export interface TemplateElement extends BaseNode {
    type: "TemplateElement";
    value: { raw: string; cooked: string | null };
    tail: boolean;
}

export interface TemplateLiteral extends BaseNode {
    type: "TemplateLiteral";
    quasis: Node[];
    expressions: Node[];
}

export interface ThisExpression extends BaseNode {
    type: "ThisExpression";
}

export interface ThrowStatement extends BaseNode {
    type: "ThrowStatement";
    argument: Node;
}

export interface TryStatement extends BaseNode {
    type: "TryStatement";
    block: Node;
    handler: Node | null;
    finalizer: Node | null;
}

export interface UnaryExpression extends BaseNode {
    type: "UnaryExpression";
    operator: "!" | "+" | "-" | "delete" | "typeof" | "void" | "~";
    prefix: true;
    argument: Node;
}

export interface UpdateExpression extends BaseNode {
    type: "UpdateExpression";
    operator: "++" | "--";
    prefix: boolean;
    argument: Node;
}

export interface VariableDeclaration extends BaseNode {
    type: "VariableDeclaration";
    kind: "await using" | "const" | "let" | "using" | "var";
    declarations: Node[];
    declare?: boolean;
}

export interface VariableDeclarator extends BaseNode {
    type: "VariableDeclarator";
    id: Node;
    init: Node | null;
    definite?: boolean;
}

export interface WhileStatement extends BaseNode {
    type: "WhileStatement";
    test: Node;
    body: Node;
}

export interface WithStatement extends BaseNode {
    type: "WithStatement";
    object: Node;
    body: Node;
}

export interface YieldExpression extends BaseNode {
    type: "YieldExpression";
    delegate: boolean;
    argument: Node | null;
}

/** Each node type by its `type`. */
export interface NodeMap {
    AccessorProperty: AccessorProperty;
    ArrayExpression: ArrayExpression;
    ArrayPattern: ArrayPattern;
    ArrowFunctionExpression: ArrowFunctionExpression;
    AssignmentExpression: AssignmentExpression;
    AssignmentPattern: AssignmentPattern;
    AwaitExpression: AwaitExpression;
    BinaryExpression: BinaryExpression;
    BlockStatement: BlockStatement;
    BreakStatement: BreakStatement;
    CallExpression: CallExpression;
    CatchClause: CatchClause;
    ChainExpression: ChainExpression;
    ClassBody: ClassBody;
    ClassDeclaration: ClassDeclaration;
    ClassExpression: ClassExpression;
    ConditionalExpression: ConditionalExpression;
    ContinueStatement: ContinueStatement;
    DebuggerStatement: DebuggerStatement;
    Decorator: Decorator;
    DoWhileStatement: DoWhileStatement;
    EmptyStatement: EmptyStatement;
    ExportAllDeclaration: ExportAllDeclaration;
    ExportDefaultDeclaration: ExportDefaultDeclaration;
    ExportNamedDeclaration: ExportNamedDeclaration;
    ExportSpecifier: ExportSpecifier;
    ExpressionStatement: ExpressionStatement;
    ForInStatement: ForInStatement;
    ForOfStatement: ForOfStatement;
    ForStatement: ForStatement;
    FunctionDeclaration: FunctionDeclaration;
    FunctionExpression: FunctionExpression;
    Hashbang: Hashbang;
    Identifier: Identifier;
    IfStatement: IfStatement;
    ImportAttribute: ImportAttribute;
    ImportDeclaration: ImportDeclaration;
    ImportDefaultSpecifier: ImportDefaultSpecifier;
    ImportExpression: ImportExpression;
    ImportNamespaceSpecifier: ImportNamespaceSpecifier;
    ImportSpecifier: ImportSpecifier;
    JSXAttribute: JSXAttribute;
    JSXClosingElement: JSXClosingElement;
    JSXClosingFragment: JSXClosingFragment;
    JSXElement: JSXElement;
    JSXEmptyExpression: JSXEmptyExpression;
    JSXExpressionContainer: JSXExpressionContainer;
    JSXFragment: JSXFragment;
    JSXIdentifier: JSXIdentifier;
    JSXMemberExpression: JSXMemberExpression;
    JSXNamespacedName: JSXNamespacedName;
    JSXOpeningElement: JSXOpeningElement;
    JSXOpeningFragment: JSXOpeningFragment;
    JSXSpreadAttribute: JSXSpreadAttribute;
    JSXSpreadChild: JSXSpreadChild;
    JSXText: JSXText;
    LabeledStatement: LabeledStatement;
    Literal: Literal;
    LogicalExpression: LogicalExpression;
    MemberExpression: MemberExpression;
    MetaProperty: MetaProperty;
    MethodDefinition: MethodDefinition;
    NewExpression: NewExpression;
    ObjectExpression: ObjectExpression;
    ObjectPattern: ObjectPattern;
    ParenthesizedExpression: ParenthesizedExpression;
    PrivateIdentifier: PrivateIdentifier;
    Program: Program;
    Property: Property;
    PropertyDefinition: PropertyDefinition;
    RestElement: RestElement;
    ReturnStatement: ReturnStatement;
    SequenceExpression: SequenceExpression;
    SpreadElement: SpreadElement;
    StaticBlock: StaticBlock;
    Super: Super;
    SwitchCase: SwitchCase;
    SwitchStatement: SwitchStatement;
    TSAbstractAccessorProperty: TSAbstractAccessorProperty;
    TSAbstractMethodDefinition: TSAbstractMethodDefinition;
    TSAbstractPropertyDefinition: TSAbstractPropertyDefinition;
    TSAnyKeyword: TSAnyKeyword;
    TSArrayType: TSArrayType;
    TSAsExpression: TSAsExpression;
    TSBigIntKeyword: TSBigIntKeyword;
    TSBooleanKeyword: TSBooleanKeyword;
    TSCallSignatureDeclaration: TSCallSignatureDeclaration;
    TSClassImplements: TSClassImplements;
    TSConditionalType: TSConditionalType;
    TSConstructSignatureDeclaration: TSConstructSignatureDeclaration;
    TSConstructorType: TSConstructorType;
    TSDeclareFunction: TSDeclareFunction;
    TSEmptyBodyFunctionExpression: TSEmptyBodyFunctionExpression;
    TSEnumBody: TSEnumBody;
    TSEnumDeclaration: TSEnumDeclaration;
    TSEnumMember: TSEnumMember;
    TSExportAssignment: TSExportAssignment;
    TSExternalModuleReference: TSExternalModuleReference;
    TSFunctionType: TSFunctionType;
    TSImportEqualsDeclaration: TSImportEqualsDeclaration;
    TSImportType: TSImportType;
    TSIndexSignature: TSIndexSignature;
    TSIndexedAccessType: TSIndexedAccessType;
    TSInferType: TSInferType;
    TSInstantiationExpression: TSInstantiationExpression;
    TSInterfaceBody: TSInterfaceBody;
    TSInterfaceDeclaration: TSInterfaceDeclaration;
    TSInterfaceHeritage: TSInterfaceHeritage;
    TSIntersectionType: TSIntersectionType;
    TSIntrinsicKeyword: TSIntrinsicKeyword;
    TSLiteralType: TSLiteralType;
    TSMappedType: TSMappedType;
    TSMethodSignature: TSMethodSignature;
    TSModuleBlock: TSModuleBlock;
    TSModuleDeclaration: TSModuleDeclaration;
    TSNamedTupleMember: TSNamedTupleMember;
    TSNamespaceExportDeclaration: TSNamespaceExportDeclaration;
    TSNeverKeyword: TSNeverKeyword;
    TSNonNullExpression: TSNonNullExpression;
    TSNullKeyword: TSNullKeyword;
    TSNumberKeyword: TSNumberKeyword;
    TSObjectKeyword: TSObjectKeyword;
    TSOptionalType: TSOptionalType;
    TSParameterProperty: TSParameterProperty;
    TSParenthesizedType: TSParenthesizedType;
    TSPropertySignature: TSPropertySignature;
    TSQualifiedName: TSQualifiedName;
    TSRestType: TSRestType;
    TSSatisfiesExpression: TSSatisfiesExpression;
    TSStringKeyword: TSStringKeyword;
    TSSymbolKeyword: TSSymbolKeyword;
    TSTemplateLiteralType: TSTemplateLiteralType;
    TSThisType: TSThisType;
    TSTupleType: TSTupleType;
    TSTypeAliasDeclaration: TSTypeAliasDeclaration;
    TSTypeAnnotation: TSTypeAnnotation;
    TSTypeAssertion: TSTypeAssertion;
    TSTypeLiteral: TSTypeLiteral;
    TSTypeOperator: TSTypeOperator;
    TSTypeParameter: TSTypeParameter;
    TSTypeParameterDeclaration: TSTypeParameterDeclaration;
    TSTypeParameterInstantiation: TSTypeParameterInstantiation;
    TSTypePredicate: TSTypePredicate;
    TSTypeQuery: TSTypeQuery;
    TSTypeReference: TSTypeReference;
    TSUndefinedKeyword: TSUndefinedKeyword;
    TSUnionType: TSUnionType;
    TSUnknownKeyword: TSUnknownKeyword;
    TSVoidKeyword: TSVoidKeyword;
    TaggedTemplateExpression: TaggedTemplateExpression;
    TemplateElement: TemplateElement;
    TemplateLiteral: TemplateLiteral;
    ThisExpression: ThisExpression;
    ThrowStatement: ThrowStatement;
    TryStatement: TryStatement;
    UnaryExpression: UnaryExpression;
    UpdateExpression: UpdateExpression;
    VariableDeclaration: VariableDeclaration;
    VariableDeclarator: VariableDeclarator;
    WhileStatement: WhileStatement;
    WithStatement: WithStatement;
    YieldExpression: YieldExpression;
}

/** The fields of each node type that `b` fills in when they are left out. */
export interface DefaultMap {
    AccessorProperty: "decorators" | "value" | "computed" | "static";
    ArrayExpression: "elements";
    ArrayPattern: "elements";
    ArrowFunctionExpression: "id" | "generator" | "async" | "params" | "expression";
    AssignmentExpression: never;
    AssignmentPattern: never;
    AwaitExpression: never;
    BinaryExpression: never;
    BlockStatement: "body";
    BreakStatement: "label";
    CallExpression: "arguments" | "optional";
    CatchClause: "param";
    ChainExpression: never;
    ClassBody: "body";
    ClassDeclaration: "decorators" | "id" | "superClass";
    ClassExpression: "decorators" | "id" | "superClass";
    ConditionalExpression: never;
    ContinueStatement: "label";
    DebuggerStatement: never;
    Decorator: never;
    DoWhileStatement: never;
    EmptyStatement: never;
    ExportAllDeclaration: "exported" | "attributes";
    ExportDefaultDeclaration: never;
    ExportNamedDeclaration: "declaration" | "specifiers" | "source" | "attributes";
    ExportSpecifier: never;
    ExpressionStatement: never;
    ForInStatement: never;
    ForOfStatement: "await";
    ForStatement: "init" | "test" | "update";
    FunctionDeclaration: "id" | "generator" | "async" | "params" | "expression";
    FunctionExpression: "id" | "generator" | "async" | "params" | "expression";
    Hashbang: never;
    Identifier: never;
    IfStatement: "alternate";
    ImportAttribute: never;
    ImportDeclaration: "specifiers" | "attributes" | "phase";
    ImportDefaultSpecifier: never;
    ImportExpression: "options" | "phase";
    ImportNamespaceSpecifier: never;
    ImportSpecifier: never;
    JSXAttribute: "value";
    JSXClosingElement: never;
    JSXClosingFragment: never;
    JSXElement: "children" | "closingElement";
    JSXEmptyExpression: never;
    JSXExpressionContainer: never;
    JSXFragment: "children";
    JSXIdentifier: never;
    JSXMemberExpression: never;
    JSXNamespacedName: never;
    JSXOpeningElement: "attributes" | "selfClosing";
    JSXOpeningFragment: never;
    JSXSpreadAttribute: never;
    JSXSpreadChild: never;
    JSXText: never;
    LabeledStatement: never;
    Literal: "raw";
    LogicalExpression: never;
    MemberExpression: "optional";
    MetaProperty: never;
    MethodDefinition: "decorators" | "computed" | "static";
    NewExpression: "arguments";
    ObjectExpression: "properties";
    ObjectPattern: "properties";
    ParenthesizedExpression: never;
    PrivateIdentifier: never;
    Program: "hashbang" | "body";
    Property: "method" | "shorthand" | "computed";
    PropertyDefinition: "decorators" | "value" | "computed" | "static";
    RestElement: never;
    ReturnStatement: "argument";
    SequenceExpression: "expressions";
    SpreadElement: never;
    StaticBlock: "body";
    Super: never;
    SwitchCase: "test" | "consequent";
    SwitchStatement: "cases";
    TSAbstractAccessorProperty:
        | "decorators"
        | "value"
        | "computed"
        | "static"
        | "typeAnnotation"
        | "optional"
        | "definite"
        | "declare"
        | "override"
        | "readonly"
        | "accessibility";
    TSAbstractMethodDefinition:
        | "decorators"
        | "computed"
        | "static"
        | "override"
        | "optional"
        | "accessibility";
    TSAbstractPropertyDefinition:
        | "decorators"
        | "value"
        | "computed"
        | "static"
        | "typeAnnotation"
        | "optional"
        | "definite"
        | "declare"
        | "override"
        | "readonly"
        | "accessibility";
    TSAnyKeyword: never;
    TSArrayType: never;
    TSAsExpression: never;
    TSBigIntKeyword: never;
    TSBooleanKeyword: never;
    TSCallSignatureDeclaration: "typeParameters" | "params" | "returnType";
    TSClassImplements: "typeArguments";
    TSConditionalType: never;
    TSConstructSignatureDeclaration: "typeParameters" | "params" | "returnType";
    TSConstructorType: "typeParameters" | "params" | "returnType" | "abstract";
    TSDeclareFunction:
        | "id"
        | "generator"
        | "async"
        | "params"
        | "body"
        | "expression"
        | "declare"
        | "typeParameters"
        | "returnType";
    TSEmptyBodyFunctionExpression:
        | "id"
        | "generator"
        | "async"
        | "params"
        | "body"
        | "expression"
        | "declare"
        | "typeParameters"
        | "returnType";
    TSEnumBody: "members";
    TSEnumDeclaration: "const" | "declare";
    TSEnumMember: "initializer" | "computed";
    TSExportAssignment: never;
    TSExternalModuleReference: never;
    TSFunctionType: "typeParameters" | "params" | "returnType";
    TSImportEqualsDeclaration: never;
    TSImportType: "options" | "qualifier" | "typeArguments";
    TSIndexSignature: "parameters" | "typeAnnotation" | "readonly" | "static" | "accessibility";
    TSIndexedAccessType: never;
    TSInferType: never;
    TSInstantiationExpression: never;
    TSInterfaceBody: "body";
    TSInterfaceDeclaration: "typeParameters" | "extends" | "declare";
    TSInterfaceHeritage: "typeArguments";
    TSIntersectionType: "types";
    TSIntrinsicKeyword: never;
    TSLiteralType: never;
    TSMappedType: "nameType" | "typeAnnotation" | "optional" | "readonly";
    TSMethodSignature:
        | "typeParameters"
        | "params"
        | "returnType"
        | "computed"
        | "optional"
        | "readonly"
        | "accessibility"
        | "static";
    TSModuleBlock: "body";
    TSModuleDeclaration: "declare" | "global";
    TSNamedTupleMember: "optional";
    TSNamespaceExportDeclaration: never;
    TSNeverKeyword: never;
    TSNonNullExpression: never;
    TSNullKeyword: never;
    TSNumberKeyword: never;
    TSObjectKeyword: never;
    TSOptionalType: never;
    TSParameterProperty: "accessibility" | "decorators" | "override" | "readonly" | "static";
    TSParenthesizedType: never;
    TSPropertySignature:
        | "computed"
        | "optional"
        | "readonly"
        | "typeAnnotation"
        | "accessibility"
        | "static";
    TSQualifiedName: never;
    TSRestType: never;
    TSSatisfiesExpression: never;
    TSStringKeyword: never;
    TSSymbolKeyword: never;
    TSTemplateLiteralType: "quasis" | "types";
    TSThisType: never;
    TSTupleType: "elementTypes";
    TSTypeAliasDeclaration: "typeParameters" | "declare";
    TSTypeAnnotation: never;
    TSTypeAssertion: never;
    TSTypeLiteral: "members";
    TSTypeOperator: never;
    TSTypeParameter: "constraint" | "default" | "in" | "out" | "const";
    TSTypeParameterDeclaration: "params";
    TSTypeParameterInstantiation: "params";
    TSTypePredicate: "asserts" | "typeAnnotation";
    TSTypeQuery: "typeArguments";
    TSTypeReference: "typeArguments";
    TSUndefinedKeyword: never;
    TSUnionType: "types";
    TSUnknownKeyword: never;
    TSVoidKeyword: never;
    TaggedTemplateExpression: never;
    TemplateElement: "tail";
    TemplateLiteral: "quasis" | "expressions";
    ThisExpression: never;
    ThrowStatement: never;
    TryStatement: "handler" | "finalizer";
    UnaryExpression: "prefix";
    UpdateExpression: "prefix";
    VariableDeclaration: "declarations";
    VariableDeclarator: "init";
    WhileStatement: never;
    WithStatement: never;
    YieldExpression: "delegate" | "argument";
}

/** The nodes each alias of `walk` stands for. */
export interface AliasMap {
    Expression:
        | ArrayExpression
        | ArrowFunctionExpression
        | AssignmentExpression
        | AwaitExpression
        | BinaryExpression
        | CallExpression
        | ChainExpression
        | ClassExpression
        | ConditionalExpression
        | FunctionExpression
        | Identifier
        | ImportExpression
        | JSXElement
        | JSXFragment
        | Literal
        | LogicalExpression
        | MemberExpression
        | MetaProperty
        | NewExpression
        | ObjectExpression
        | ParenthesizedExpression
        | SequenceExpression
        | Super
        | TSAsExpression
        | TSInstantiationExpression
        | TSNonNullExpression
        | TSSatisfiesExpression
        | TSTypeAssertion
        | TaggedTemplateExpression
        | TemplateLiteral
        | ThisExpression
        | UnaryExpression
        | UpdateExpression
        | YieldExpression;
    Statement:
        | BlockStatement
        | BreakStatement
        | ClassDeclaration
        | ContinueStatement
        | DebuggerStatement
        | DoWhileStatement
        | EmptyStatement
        | ExpressionStatement
        | ForInStatement
        | ForOfStatement
        | ForStatement
        | FunctionDeclaration
        | IfStatement
        | LabeledStatement
        | ReturnStatement
        | SwitchStatement
        | TSDeclareFunction
        | TSEnumDeclaration
        | TSImportEqualsDeclaration
        | TSInterfaceDeclaration
        | TSModuleDeclaration
        | TSTypeAliasDeclaration
        | ThrowStatement
        | TryStatement
        | VariableDeclaration
        | WhileStatement
        | WithStatement;
    Declaration:
        | ClassDeclaration
        | FunctionDeclaration
        | TSDeclareFunction
        | TSEnumDeclaration
        | TSImportEqualsDeclaration
        | TSInterfaceDeclaration
        | TSModuleDeclaration
        | TSTypeAliasDeclaration
        | VariableDeclaration;
    ModuleDeclaration:
        | ExportAllDeclaration
        | ExportDefaultDeclaration
        | ExportNamedDeclaration
        | ImportDeclaration
        | TSExportAssignment
        | TSNamespaceExportDeclaration;
    Function:
        | ArrowFunctionExpression
        | FunctionDeclaration
        | FunctionExpression
        | TSDeclareFunction
        | TSEmptyBodyFunctionExpression;
    Class: ClassDeclaration | ClassExpression;
    Method: MethodDefinition | TSAbstractMethodDefinition;
    Loop: DoWhileStatement | ForInStatement | ForOfStatement | ForStatement | WhileStatement;
    Pattern: ArrayPattern | AssignmentPattern | ObjectPattern | RestElement;
    TSType:
        | TSAnyKeyword
        | TSArrayType
        | TSBigIntKeyword
        | TSBooleanKeyword
        | TSConditionalType
        | TSConstructorType
        | TSFunctionType
        | TSImportType
        | TSIndexedAccessType
        | TSInferType
        | TSIntersectionType
        | TSIntrinsicKeyword
        | TSLiteralType
        | TSMappedType
        | TSNamedTupleMember
        | TSNeverKeyword
        | TSNullKeyword
        | TSNumberKeyword
        | TSObjectKeyword
        | TSOptionalType
        | TSParenthesizedType
        | TSRestType
        | TSStringKeyword
        | TSSymbolKeyword
        | TSTemplateLiteralType
        | TSThisType
        | TSTupleType
        | TSTypeLiteral
        | TSTypeOperator
        | TSTypePredicate
        | TSTypeQuery
        | TSTypeReference
        | TSUndefinedKeyword
        | TSUnionType
        | TSUnknownKeyword
        | TSVoidKeyword;
    JSX:
        | JSXAttribute
        | JSXClosingElement
        | JSXClosingFragment
        | JSXElement
        | JSXEmptyExpression
        | JSXExpressionContainer
        | JSXFragment
        | JSXIdentifier
        | JSXMemberExpression
        | JSXNamespacedName
        | JSXOpeningElement
        | JSXOpeningFragment
        | JSXSpreadAttribute
        | JSXSpreadChild
        | JSXText;
}
// END GENERATED
