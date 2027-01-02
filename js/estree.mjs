// 由 `Ast::to_wire_bytes()` 的输出创建 ESTree 对象。
//
// 生成段来自 crates/unos-parser/src/estree/table.rs 的映射表，每种节点一个构造函数；同一张表在 Rust 端
// 用于输出 JSON。Rust 测试 `generated_javascript_builders_match_the_table` 检查它是否过期，用
// UNOS_BLESS=1 运行测试会重写。不要手工修改该段。
import * as wire from "./wire.mjs";

// 复制成本模块的常量，V8 才会把它们编译成立即数；直接使用导入的名称，每次都要重新读取并检查类型。
const { ABSENT_TEXT, ENUMS, FLAGS, HEADER_WORDS, PAYLOAD, RECORD_WORDS, WireReader } = wire;

// 缺省的子节点编号，在有符号视图中是 -1。
const NO_NODE = -1;

// BEGIN GENERATED
const BUILD = [];
// Program
BUILD[1] = (id, at, start, end) => ({
    type: "Program",
    start,
    end,
    sourceType,
    hashbang: hashbang(),
    body: statements(at),
});
// FunctionDeclaration
BUILD[2] = (id, at, start, end) => ({
    type: "FunctionDeclaration",
    start,
    end,
    id: optional(at),
    generator: (words[at + 5] & 2) !== 0,
    async: (words[at + 5] & 1) !== 0,
    params: list(at + 1),
    body: {
        type: "BlockStatement",
        start: find((endOfList(at + 1) ?? endOfChild(at) ?? start), "{"),
        end,
        body: statements(at + 3),
    },
    expression: false,
});
// Identifier
BUILD[3] = (id, at, start, end) => ({
    type: "Identifier",
    start,
    end,
    name: ownText(at, start, end),
});
// StringLiteral
BUILD[4] = (id, at, start, end) => ({
    type: "Literal",
    start,
    end,
    value: text(at),
    raw: source.slice(start, end),
});
// VariableDeclaration
BUILD[5] = (id, at, start, end) => ({
    type: "VariableDeclaration",
    start,
    end,
    kind: ENUMS.VariableKind[words[at]],
    declarations: list(at + 1),
});
// BinaryExpression
BUILD[6] = (id, at, start, end) => ((words[at + 2] === 14 || words[at + 2] === 15 || words[at + 2] === 16) ? {
    type: "LogicalExpression",
    start,
    end,
    left: nodes[words[at]],
    operator: ENUMS.BinaryOp[words[at + 2]],
    right: nodes[words[at + 1]],
} : {
    type: "BinaryExpression",
    start,
    end,
    left: nodes[words[at]],
    operator: ENUMS.BinaryOp[words[at + 2]],
    right: nodes[words[at + 1]],
});
// ReturnStatement
BUILD[7] = (id, at, start, end) => ({
    type: "ReturnStatement",
    start,
    end,
    argument: optional(at),
});
// NumberLiteral
BUILD[8] = (id, at, start, end) => ({
    type: "Literal",
    start,
    end,
    value: reader.f64At(at),
    raw: source.slice(start, end),
});
// NullLiteral
BUILD[9] = (id, at, start, end) => ({
    type: "Literal",
    start,
    end,
    value: null,
    raw: source.slice(start, end),
});
// BooleanLiteral
BUILD[10] = (id, at, start, end) => ({
    type: "Literal",
    start,
    end,
    value: words[at] === 1,
    raw: source.slice(start, end),
});
// ParenthesizedExpression
BUILD[11] = (id, at, start, end) => ({
    type: "ParenthesizedExpression",
    start,
    end,
    expression: nodes[words[at]],
});
// UnaryExpression
BUILD[12] = (id, at, start, end) => ({
    type: "UnaryExpression",
    start,
    end,
    operator: ENUMS.UnaryOp[words[at + 1]],
    prefix: true,
    argument: nodes[words[at]],
});
// UpdateExpression
BUILD[16] = (id, at, start, end) => ({
    type: "UpdateExpression",
    start,
    end,
    operator: ((words[at + 1] === 1 || words[at + 1] === 2) ? "++" : "--"),
    prefix: (words[at + 1] === 1 || words[at + 1] === 3),
    argument: target(words[at]),
});
// VariableDeclarator
BUILD[17] = (id, at, start, end) => ({
    type: "VariableDeclarator",
    start,
    end,
    id: nodes[words[at]],
    init: optional(at + 1),
});
// StaticMemberExpression
BUILD[18] = (id, at, start, end) => ({
    type: "MemberExpression",
    start,
    end,
    object: nodes[words[at]],
    property: nodes[words[at + 1]],
    computed: false,
    optional: words[at + 2] === 1,
});
// ComputedMemberExpression
BUILD[19] = (id, at, start, end) => ({
    type: "MemberExpression",
    start,
    end,
    object: nodes[words[at]],
    property: nodes[words[at + 1]],
    computed: true,
    optional: words[at + 2] === 1,
});
// CallExpression
BUILD[20] = (id, at, start, end) => ({
    type: "CallExpression",
    start,
    end,
    callee: nodes[words[at]],
    arguments: list(at + 1),
    optional: words[at + 3] === 1,
});
// ExpressionStatement
BUILD[21] = (id, at, start, end) => ({
    type: "ExpressionStatement",
    start,
    end,
    expression: nodes[words[at]],
});
// EmptyStatement
BUILD[22] = (id, at, start, end) => ({
    type: "EmptyStatement",
    start,
    end,
});
// BlockStatement
BUILD[23] = (id, at, start, end) => ({
    type: "BlockStatement",
    start,
    end,
    body: list(at),
});
// AssignmentExpression
BUILD[24] = (id, at, start, end) => ({
    type: "AssignmentExpression",
    start,
    end,
    left: target(words[at]),
    operator: ENUMS.AssignmentOp[words[at + 2]],
    right: nodes[words[at + 1]],
});
// ConditionalExpression
BUILD[25] = (id, at, start, end) => ({
    type: "ConditionalExpression",
    start,
    end,
    test: nodes[words[at]],
    consequent: nodes[words[at + 1]],
    alternate: nodes[words[at + 2]],
});
// SequenceExpression
BUILD[26] = (id, at, start, end) => ({
    type: "SequenceExpression",
    start,
    end,
    expressions: list(at),
});
// IfStatement
BUILD[27] = (id, at, start, end) => ({
    type: "IfStatement",
    start,
    end,
    test: nodes[words[at]],
    consequent: nodes[words[at + 1]],
    alternate: optional(at + 2),
});
// WhileStatement
BUILD[28] = (id, at, start, end) => ({
    type: "WhileStatement",
    start,
    end,
    test: nodes[words[at]],
    body: nodes[words[at + 1]],
});
// DoWhileStatement
BUILD[29] = (id, at, start, end) => ({
    type: "DoWhileStatement",
    start,
    end,
    body: nodes[words[at]],
    test: nodes[words[at + 1]],
});
// ThrowStatement
BUILD[30] = (id, at, start, end) => ({
    type: "ThrowStatement",
    start,
    end,
    argument: nodes[words[at]],
});
// DebuggerStatement
BUILD[31] = (id, at, start, end) => ({
    type: "DebuggerStatement",
    start,
    end,
});
// BreakStatement
BUILD[32] = (id, at, start, end) => ({
    type: "BreakStatement",
    start,
    end,
    label: optional(at),
});
// ContinueStatement
BUILD[33] = (id, at, start, end) => ({
    type: "ContinueStatement",
    start,
    end,
    label: optional(at),
});
// LabeledStatement
BUILD[34] = (id, at, start, end) => ({
    type: "LabeledStatement",
    start,
    end,
    label: nodes[words[at]],
    body: nodes[words[at + 1]],
});
// SwitchStatement
BUILD[35] = (id, at, start, end) => ({
    type: "SwitchStatement",
    start,
    end,
    discriminant: nodes[words[at]],
    cases: list(at + 1),
});
// SwitchCase
BUILD[36] = (id, at, start, end) => ({
    type: "SwitchCase",
    start,
    end,
    test: optional(at),
    consequent: list(at + 1),
});
// TryStatement
BUILD[37] = (id, at, start, end) => ({
    type: "TryStatement",
    start,
    end,
    block: nodes[words[at]],
    handler: optional(at + 1),
    finalizer: optional(at + 2),
});
// CatchClause
BUILD[38] = (id, at, start, end) => ({
    type: "CatchClause",
    start,
    end,
    param: optional(at),
    body: nodes[words[at + 1]],
});
// WithStatement
BUILD[39] = (id, at, start, end) => ({
    type: "WithStatement",
    start,
    end,
    object: nodes[words[at]],
    body: nodes[words[at + 1]],
});
// ForStatement
BUILD[40] = (id, at, start, end) => ({
    type: "ForStatement",
    start,
    end,
    init: optional(at),
    test: optional(at + 1),
    update: optional(at + 2),
    body: nodes[words[at + 3]],
});
// ForInStatement
BUILD[41] = (id, at, start, end) => ({
    type: "ForInStatement",
    start,
    end,
    left: target(words[at]),
    right: nodes[words[at + 1]],
    body: nodes[words[at + 2]],
});
// ForOfStatement
BUILD[42] = (id, at, start, end) => ({
    type: "ForOfStatement",
    start,
    end,
    await: words[at + 3] === 1,
    left: target(words[at]),
    right: nodes[words[at + 1]],
    body: nodes[words[at + 2]],
});
// FunctionExpression
BUILD[43] = (id, at, start, end) => ({
    type: "FunctionExpression",
    start,
    end,
    id: optional(at),
    generator: (words[at + 5] & 2) !== 0,
    async: (words[at + 5] & 1) !== 0,
    params: list(at + 1),
    body: {
        type: "BlockStatement",
        start: find((endOfList(at + 1) ?? endOfChild(at) ?? start), "{"),
        end,
        body: statements(at + 3),
    },
    expression: false,
});
// ArrowFunctionExpression
BUILD[44] = (id, at, start, end) => {
    const bodyId = words[at + 2];
    return {
        type: "ArrowFunctionExpression",
        start,
        end,
        id: null,
        generator: false,
        async: (words[at + 3] & 1) !== 0,
        params: list(at),
        body: (tagOf(bodyId) === 23 /* BlockStatement */ ? {
            type: "BlockStatement",
            start: startOf(bodyId),
            end: endOf(bodyId),
            body: statements(payload(bodyId)),
        } : nodes[words[at + 2]]),
        expression: (tagOf(bodyId) === 23 /* BlockStatement */ ? false : true),
    };
};
// ArrayExpression
BUILD[45] = (id, at, start, end) => ({
    type: "ArrayExpression",
    start,
    end,
    elements: list(at),
});
// ObjectExpression
BUILD[46] = (id, at, start, end) => ({
    type: "ObjectExpression",
    start,
    end,
    properties: list(at),
});
// Property
BUILD[47] = (id, at, start, end) => ({
    type: "Property",
    start,
    end,
    kind: ((words[at + 2] === 4 || words[at + 2] === 5) ? ENUMS.PropertyKind[words[at + 2]] : "init"),
    key: (words[at + 2] === 2 ? { ...nodes[words[at]] } : nodes[words[at]]),
    value: nodes[words[at + 1]],
    method: words[at + 2] === 3,
    shorthand: words[at + 2] === 2,
    computed: words[at + 3] === 1,
});
// SpreadElement
BUILD[48] = (id, at, start, end) => ({
    type: "SpreadElement",
    start,
    end,
    argument: nodes[words[at]],
});
// Elision
BUILD[49] = (id, at, start, end) => null;
// ArrayPattern
BUILD[50] = (id, at, start, end) => ({
    type: "ArrayPattern",
    start,
    end,
    elements: targets(at),
});
// ObjectPattern
BUILD[51] = (id, at, start, end) => ({
    type: "ObjectPattern",
    start,
    end,
    properties: targets(at),
});
// AssignmentPattern
BUILD[52] = (id, at, start, end) => ({
    type: "AssignmentPattern",
    start,
    end,
    left: target(words[at]),
    right: nodes[words[at + 1]],
});
// RestElement
BUILD[53] = (id, at, start, end) => ({
    type: "RestElement",
    start,
    end,
    argument: target(words[at]),
});
// ThisExpression
BUILD[54] = (id, at, start, end) => ({
    type: "ThisExpression",
    start,
    end,
});
// NewExpression
BUILD[55] = (id, at, start, end) => ({
    type: "NewExpression",
    start,
    end,
    callee: nodes[words[at]],
    arguments: list(at + 1),
});
// NewTarget
BUILD[56] = (id, at, start, end) => ({
    type: "MetaProperty",
    start,
    end,
    meta: {
        type: "Identifier",
        start,
        end: start + 3,
        name: "new",
    },
    property: {
        type: "Identifier",
        start: end - 6,
        end,
        name: "target",
    },
});
// AwaitExpression
BUILD[57] = (id, at, start, end) => ({
    type: "AwaitExpression",
    start,
    end,
    argument: nodes[words[at]],
});
// YieldExpression
BUILD[58] = (id, at, start, end) => ({
    type: "YieldExpression",
    start,
    end,
    delegate: words[at + 1] === 1,
    argument: optional(at),
});
// ClassDeclaration
BUILD[59] = (id, at, start, end) => ({
    type: "ClassDeclaration",
    start: (words[at] !== NO_NODE ? (source.startsWith("export", skip((endOfChild(at) ?? start))) ? skipWord(skipWord(skip((endOfChild(at) ?? start)), "export"), "default") : start) : start),
    end,
    decorators: (words[at] !== NO_NODE ? optional(at) : []),
    id: optional(at + 1),
    superClass: optional(at + 2),
    body: {
        type: "ClassBody",
        start: find((endOfChild(at + 2) ?? endOfChild(at + 1) ?? endOfChild(at) ?? start), "{"),
        end,
        body: list(at + 3),
    },
});
// ClassExpression
BUILD[60] = (id, at, start, end) => ({
    type: "ClassExpression",
    start,
    end,
    decorators: (words[at] !== NO_NODE ? optional(at) : []),
    id: optional(at + 1),
    superClass: optional(at + 2),
    body: {
        type: "ClassBody",
        start: find((endOfChild(at + 2) ?? endOfChild(at + 1) ?? endOfChild(at) ?? start), "{"),
        end,
        body: list(at + 3),
    },
});
// MethodDefinition
BUILD[61] = (id, at, start, end) => ({
    type: "MethodDefinition",
    start,
    end,
    decorators: (words[at] !== NO_NODE ? optional(at) : []),
    key: nodes[words[at + 1]],
    value: nodes[words[at + 2]],
    kind: ENUMS.MethodKind[words[at + 3]],
    computed: (words[at + 4] & 2) !== 0,
    static: (words[at + 4] & 1) !== 0,
});
// PropertyDefinition
BUILD[62] = (id, at, start, end) => ((words[at + 3] & 4) !== 0 ? {
    type: "AccessorProperty",
    start,
    end,
    decorators: (words[at] !== NO_NODE ? optional(at) : []),
    key: nodes[words[at + 1]],
    value: optional(at + 2),
    computed: (words[at + 3] & 2) !== 0,
    static: (words[at + 3] & 1) !== 0,
} : {
    type: "PropertyDefinition",
    start,
    end,
    decorators: (words[at] !== NO_NODE ? optional(at) : []),
    key: nodes[words[at + 1]],
    value: optional(at + 2),
    computed: (words[at + 3] & 2) !== 0,
    static: (words[at + 3] & 1) !== 0,
});
// Super
BUILD[63] = (id, at, start, end) => ({
    type: "Super",
    start,
    end,
});
// StaticBlock
BUILD[64] = (id, at, start, end) => ({
    type: "StaticBlock",
    start,
    end,
    body: list(at),
});
// PrivateIdentifier
BUILD[65] = (id, at, start, end) => ({
    type: "PrivateIdentifier",
    start,
    end,
    name: text(at),
});
// TemplateLiteral
BUILD[66] = (id, at, start, end) => ({
    type: "TemplateLiteral",
    start,
    end,
    quasis: list(at),
    expressions: list(at + 2),
});
// TemplateElement
BUILD[67] = (id, at, start, end) => ({
    type: "TemplateElement",
    start,
    end,
    value: {
        raw: text(at),
        cooked: optionalText(at + 3),
    },
    tail: source.startsWith("`", end),
});
// TaggedTemplateExpression
BUILD[68] = (id, at, start, end) => ({
    type: "TaggedTemplateExpression",
    start,
    end,
    tag: nodes[words[at]],
    quasi: nodes[words[at + 1]],
});
// RegExpLiteral
BUILD[69] = (id, at, start, end) => ({
    type: "Literal",
    start,
    end,
    value: regExp(text(at), letters(FLAGS.RegExpFlags, words[at + 3])),
    raw: source.slice(start, end),
    regex: {
        pattern: text(at),
        flags: letters(FLAGS.RegExpFlags, words[at + 3]),
    },
});
// BigIntLiteral
BUILD[70] = (id, at, start, end) => ({
    type: "Literal",
    start,
    end,
    value: BigInt(text(at)),
    raw: source.slice(start, end),
    bigint: BigInt(text(at)).toString(),
});
// ChainExpression
BUILD[71] = (id, at, start, end) => ({
    type: "ChainExpression",
    start,
    end,
    expression: nodes[words[at]],
});
// ImportExpression
BUILD[72] = (id, at, start, end) => ({
    type: "ImportExpression",
    start,
    end,
    source: nodes[words[at + 1]],
    options: optional(at + 2),
    phase: ((words[at] === 1 || words[at] === 4) ? null : ENUMS.ImportPhase[words[at]]),
});
// ImportMeta
BUILD[73] = (id, at, start, end) => ({
    type: "MetaProperty",
    start,
    end,
    meta: {
        type: "Identifier",
        start,
        end: start + 6,
        name: "import",
    },
    property: {
        type: "Identifier",
        start: end - 4,
        end,
        name: "meta",
    },
});
// ImportDeclaration
BUILD[74] = (id, at, start, end) => ({
    type: "ImportDeclaration",
    start,
    end,
    specifiers: list(at + 1),
    source: nodes[words[at + 3]],
    attributes: (words[at + 4] !== NO_NODE ? optional(at + 4) : []),
    phase: ((words[at] === 1 || words[at] === 4) ? null : ENUMS.ImportPhase[words[at]]),
});
// ImportSpecifier
BUILD[75] = (id, at, start, end) => ({
    type: "ImportSpecifier",
    start,
    end,
    imported: (words[at] === words[at + 1] ? { ...nodes[words[at]] } : nodes[words[at]]),
    local: nodes[words[at + 1]],
});
// ImportDefaultSpecifier
BUILD[76] = (id, at, start, end) => ({
    type: "ImportDefaultSpecifier",
    start,
    end,
    local: nodes[words[at]],
});
// ImportNamespaceSpecifier
BUILD[77] = (id, at, start, end) => ({
    type: "ImportNamespaceSpecifier",
    start,
    end,
    local: nodes[words[at]],
});
// WithClause
BUILD[78] = (id, at, start, end) => list(at);
// ImportAttribute
BUILD[79] = (id, at, start, end) => ({
    type: "ImportAttribute",
    start,
    end,
    key: nodes[words[at]],
    value: nodes[words[at + 1]],
});
// ExportNamedDeclaration
BUILD[80] = (id, at, start, end) => {
    const declarationId = words[at];
    return {
        type: "ExportNamedDeclaration",
        start: (source.startsWith("@", start) ? skip((endOfChild(payload(declarationId)) ?? startOf(declarationId))) : start),
        end,
        declaration: optional(at),
        specifiers: list(at + 1),
        source: optional(at + 3),
        attributes: (words[at + 4] !== NO_NODE ? optional(at + 4) : []),
    };
};
// ExportDefaultDeclaration
BUILD[81] = (id, at, start, end) => {
    const declarationId = words[at];
    return {
        type: "ExportDefaultDeclaration",
        start: (source.startsWith("@", start) ? skip((endOfChild(payload(declarationId)) ?? startOf(declarationId))) : start),
        end,
        declaration: nodes[words[at]],
    };
};
// ExportAllDeclaration
BUILD[82] = (id, at, start, end) => ({
    type: "ExportAllDeclaration",
    start,
    end,
    exported: optional(at),
    source: nodes[words[at + 1]],
    attributes: (words[at + 2] !== NO_NODE ? optional(at + 2) : []),
});
// ExportSpecifier
BUILD[83] = (id, at, start, end) => ({
    type: "ExportSpecifier",
    start,
    end,
    local: nodes[words[at]],
    exported: (words[at] === words[at + 1] ? { ...nodes[words[at + 1]] } : nodes[words[at + 1]]),
});
// DecoratorList
BUILD[85] = (id, at, start, end) => list(at);
// Decorator
BUILD[86] = (id, at, start, end) => ({
    type: "Decorator",
    start,
    end,
    expression: nodes[words[at]],
});
// JsxElement
BUILD[133] = (id, at, start, end) => ({
    type: "JSXElement",
    start,
    end,
    openingElement: nodes[words[at]],
    children: list(at + 1),
    closingElement: optional(at + 3),
});
// JsxOpeningElement
BUILD[134] = (id, at, start, end) => ({
    type: "JSXOpeningElement",
    start,
    end,
    name: as(JSX_NAME, words[at]),
    attributes: list(at + 3),
    selfClosing: words[at + 5] === 1,
});
// JsxClosingElement
BUILD[135] = (id, at, start, end) => ({
    type: "JSXClosingElement",
    start,
    end,
    name: as(JSX_NAME, words[at]),
});
// JsxFragment
BUILD[136] = (id, at, start, end) => ({
    type: "JSXFragment",
    start,
    end,
    openingFragment: {
        type: "JSXOpeningFragment",
        start,
        end: find(start, ">") + 1,
    },
    children: list(at),
    closingFragment: {
        type: "JSXClosingFragment",
        start: (words[at + 1] !== 0 ? (endOfList(at) ?? start) : find(start, ">") + 1),
        end,
    },
});
// JsxAttribute
BUILD[137] = (id, at, start, end) => ({
    type: "JSXAttribute",
    start,
    end,
    name: nodes[words[at]],
    value: optional(at + 1),
});
// JsxSpreadAttribute
BUILD[138] = (id, at, start, end) => ({
    type: "JSXSpreadAttribute",
    start,
    end,
    argument: nodes[words[at]],
});
// JsxExpressionContainer
BUILD[139] = (id, at, start, end) => ({
    type: "JSXExpressionContainer",
    start,
    end,
    expression: (words[at] !== NO_NODE ? optional(at) : {
        type: "JSXEmptyExpression",
        start: start + 1,
        end: end - 1,
    }),
});
// JsxSpreadChild
BUILD[140] = (id, at, start, end) => ({
    type: "JSXSpreadChild",
    start,
    end,
    expression: nodes[words[at]],
});
// JsxText
BUILD[141] = (id, at, start, end) => ({
    type: "JSXText",
    start,
    end,
    value: text(at),
    raw: source.slice(start, end),
});
// JsxIdentifier
BUILD[142] = (id, at, start, end) => ({
    type: "JSXIdentifier",
    start,
    end,
    name: ownText(at, start, end),
});
// JsxNamespacedName
BUILD[143] = (id, at, start, end) => ({
    type: "JSXNamespacedName",
    start,
    end,
    namespace: nodes[words[at]],
    name: nodes[words[at + 1]],
});
const BUILD_TS = BUILD.slice();
// FunctionDeclaration
BUILD_TS[2] = (id, at, start, end) => {
    const returnTypeId = signature(words[at + 5], 8, 0, at + 1);
    const typeParametersId = signature(words[at + 5], 4, 8, at + 1);
    return ((words[at + 5] & 32) !== 0 ? {
        type: "TSDeclareFunction",
        start,
        end,
        id: optional(at),
        generator: (words[at + 5] & 2) !== 0,
        async: (words[at + 5] & 1) !== 0,
        params: bindings(at + 1),
        body: null,
        expression: false,
        declare: (words[at + 5] & 16) !== 0,
        typeParameters: nodeOrNull(typeParametersId),
        returnType: (returnTypeId !== NO_NODE ? {
            type: "TSTypeAnnotation",
            start: find((endOfList(at + 1) ?? endOfNode(typeParametersId) ?? endOfChild(at) ?? start), ":"),
            end: (endOfNode(returnTypeId) ?? start),
            typeAnnotation: nodeOrNull(returnTypeId),
        } : null),
    } : {
        type: "FunctionDeclaration",
        start,
        end,
        id: optional(at),
        generator: (words[at + 5] & 2) !== 0,
        async: (words[at + 5] & 1) !== 0,
        params: bindings(at + 1),
        body: {
            type: "BlockStatement",
            start: find((endOfNode(returnTypeId) ?? endOfList(at + 1) ?? endOfNode(typeParametersId) ?? endOfChild(at) ?? start), "{"),
            end,
            body: statements(at + 3),
        },
        expression: false,
        declare: (words[at + 5] & 16) !== 0,
        typeParameters: nodeOrNull(typeParametersId),
        returnType: (returnTypeId !== NO_NODE ? {
            type: "TSTypeAnnotation",
            start: find((endOfList(at + 1) ?? endOfNode(typeParametersId) ?? endOfChild(at) ?? start), ":"),
            end: (endOfNode(returnTypeId) ?? start),
            typeAnnotation: nodeOrNull(returnTypeId),
        } : null),
    });
};
// Identifier
BUILD_TS[3] = (id, at, start, end) => ({
    type: "Identifier",
    start,
    end,
    name: ownText(at, start, end),
    decorators: [],
    optional: false,
    typeAnnotation: null,
});
// VariableDeclaration
BUILD_TS[5] = (id, at, start, end) => ({
    type: "VariableDeclaration",
    start,
    end,
    kind: ENUMS.VariableKind[words[at]],
    declarations: list(at + 1),
    declare: words[at + 3] === 1,
});
// VariableDeclarator
BUILD_TS[17] = (id, at, start, end) => {
    const bindingId = words[at];
    return {
        type: "VariableDeclarator",
        start,
        end,
        id: binding(words[at]),
        init: optional(at + 1),
        definite: (tagOf(bindingId) === 99 /* AnnotatedBinding */ && (words[payload(bindingId) + 2] & 2) !== 0),
    };
};
// CallExpression
BUILD_TS[20] = (id, at, start, end) => {
    const calleeId = words[at];
    return {
        type: "CallExpression",
        start,
        end,
        callee: ((words[at + 3] === 1 && (tagOf(calleeId) === 127 /* ExpressionWithTypeArguments */ && source.startsWith("<", skip(endOf(words[payload(calleeId)]))))) ? nodes[words[at]] : (tagOf(calleeId) === 127 /* ExpressionWithTypeArguments */ ? nodes[words[payload(calleeId)]] : nodes[words[at]])),
        arguments: list(at + 1),
        optional: words[at + 3] === 1,
        typeArguments: ((words[at + 3] === 1 && (tagOf(calleeId) === 127 /* ExpressionWithTypeArguments */ && source.startsWith("<", skip(endOf(words[payload(calleeId)]))))) ? null : (tagOf(calleeId) === 127 /* ExpressionWithTypeArguments */ ? (words[payload(calleeId) + 2] !== 0 ? {
            type: "TSTypeParameterInstantiation",
            start: find(endOf(words[payload(calleeId)]), "<"),
            end: endOf(calleeId),
            params: list(payload(calleeId) + 1),
        } : null) : null)),
    };
};
// ExpressionStatement
BUILD_TS[21] = (id, at, start, end) => ({
    type: "ExpressionStatement",
    start,
    end,
    expression: nodes[words[at]],
    directive: null,
});
// CatchClause
BUILD_TS[38] = (id, at, start, end) => {
    const paramId = words[at];
    return {
        type: "CatchClause",
        start,
        end,
        param: (paramId === NO_NODE ? null : binding(paramId)),
        body: nodes[words[at + 1]],
    };
};
// FunctionExpression
BUILD_TS[43] = (id, at, start, end) => {
    const returnTypeId = signature(words[at + 5], 8, 0, at + 1);
    const typeParametersId = signature(words[at + 5], 4, 8, at + 1);
    return ((words[at + 5] & 32) !== 0 ? {
        type: "TSEmptyBodyFunctionExpression",
        start,
        end,
        id: optional(at),
        generator: (words[at + 5] & 2) !== 0,
        async: (words[at + 5] & 1) !== 0,
        params: bindings(at + 1),
        body: null,
        expression: false,
        declare: (words[at + 5] & 16) !== 0,
        typeParameters: nodeOrNull(typeParametersId),
        returnType: (returnTypeId !== NO_NODE ? {
            type: "TSTypeAnnotation",
            start: find((endOfList(at + 1) ?? endOfNode(typeParametersId) ?? endOfChild(at) ?? start), ":"),
            end: (endOfNode(returnTypeId) ?? start),
            typeAnnotation: nodeOrNull(returnTypeId),
        } : null),
    } : {
        type: "FunctionExpression",
        start,
        end,
        id: optional(at),
        generator: (words[at + 5] & 2) !== 0,
        async: (words[at + 5] & 1) !== 0,
        params: bindings(at + 1),
        body: {
            type: "BlockStatement",
            start: find((endOfNode(returnTypeId) ?? endOfList(at + 1) ?? endOfNode(typeParametersId) ?? endOfChild(at) ?? start), "{"),
            end,
            body: statements(at + 3),
        },
        expression: false,
        declare: (words[at + 5] & 16) !== 0,
        typeParameters: nodeOrNull(typeParametersId),
        returnType: (returnTypeId !== NO_NODE ? {
            type: "TSTypeAnnotation",
            start: find((endOfList(at + 1) ?? endOfNode(typeParametersId) ?? endOfChild(at) ?? start), ":"),
            end: (endOfNode(returnTypeId) ?? start),
            typeAnnotation: nodeOrNull(returnTypeId),
        } : null),
    });
};
// ArrowFunctionExpression
BUILD_TS[44] = (id, at, start, end) => {
    const bodyId = words[at + 2];
    const returnTypeId = signature(words[at + 3], 8, 0, at);
    const typeParametersId = signature(words[at + 3], 4, 8, at);
    return {
        type: "ArrowFunctionExpression",
        start,
        end,
        id: null,
        generator: false,
        async: (words[at + 3] & 1) !== 0,
        params: bindings(at),
        body: (tagOf(bodyId) === 23 /* BlockStatement */ ? {
            type: "BlockStatement",
            start: startOf(bodyId),
            end: endOf(bodyId),
            body: statements(payload(bodyId)),
        } : nodes[words[at + 2]]),
        expression: (tagOf(bodyId) === 23 /* BlockStatement */ ? false : true),
        typeParameters: nodeOrNull(typeParametersId),
        returnType: (returnTypeId !== NO_NODE ? {
            type: "TSTypeAnnotation",
            start: find((endOfList(at) ?? endOfNode(typeParametersId) ?? start), ":"),
            end: (endOfNode(returnTypeId) ?? start),
            typeAnnotation: nodeOrNull(returnTypeId),
        } : null),
    };
};
// Property
BUILD_TS[47] = (id, at, start, end) => ({
    type: "Property",
    start,
    end,
    kind: ((words[at + 2] === 4 || words[at + 2] === 5) ? ENUMS.PropertyKind[words[at + 2]] : "init"),
    key: (words[at + 2] === 2 ? copy(words[at]) : nodes[words[at]]),
    value: nodes[words[at + 1]],
    method: words[at + 2] === 3,
    shorthand: words[at + 2] === 2,
    computed: words[at + 3] === 1,
    optional: false,
});
// ArrayPattern
BUILD_TS[50] = (id, at, start, end) => ({
    type: "ArrayPattern",
    start,
    end,
    elements: targets(at),
    decorators: [],
    optional: false,
    typeAnnotation: null,
});
// ObjectPattern
BUILD_TS[51] = (id, at, start, end) => ({
    type: "ObjectPattern",
    start,
    end,
    properties: targets(at),
    decorators: [],
    optional: false,
    typeAnnotation: null,
});
// AssignmentPattern
BUILD_TS[52] = (id, at, start, end) => ({
    type: "AssignmentPattern",
    start,
    end,
    left: binding(words[at]),
    right: nodes[words[at + 1]],
    decorators: [],
    optional: false,
    typeAnnotation: null,
});
// RestElement
BUILD_TS[53] = (id, at, start, end) => {
    const argumentId = words[at];
    return {
        type: "RestElement",
        start,
        end,
        argument: (tagOf(argumentId) === 99 /* AnnotatedBinding */ ? nodes[words[payload(argumentId)]] : target(words[at])),
        decorators: [],
        optional: false,
        typeAnnotation: (tagOf(argumentId) === 99 /* AnnotatedBinding */ ? (words[payload(argumentId) + 1] !== NO_NODE ? {
            type: "TSTypeAnnotation",
            start: find(endOf(words[payload(argumentId)]), ":"),
            end: (endOfChild(payload(argumentId) + 1) ?? startOf(argumentId)),
            typeAnnotation: optional(payload(argumentId) + 1),
        } : null) : null),
        value: null,
    };
};
// NewExpression
BUILD_TS[55] = (id, at, start, end) => {
    const calleeId = words[at];
    return {
        type: "NewExpression",
        start,
        end,
        callee: (tagOf(calleeId) === 127 /* ExpressionWithTypeArguments */ ? nodes[words[payload(calleeId)]] : nodes[words[at]]),
        arguments: list(at + 1),
        typeArguments: (tagOf(calleeId) === 127 /* ExpressionWithTypeArguments */ ? (words[payload(calleeId) + 2] !== 0 ? {
            type: "TSTypeParameterInstantiation",
            start: find(endOf(words[payload(calleeId)]), "<"),
            end: endOf(calleeId),
            params: list(payload(calleeId) + 1),
        } : null) : null),
    };
};
// NewTarget
BUILD_TS[56] = (id, at, start, end) => ({
    type: "MetaProperty",
    start,
    end,
    meta: {
        type: "Identifier",
        start,
        end: start + 3,
        name: "new",
        decorators: [],
        optional: false,
        typeAnnotation: null,
    },
    property: {
        type: "Identifier",
        start: end - 6,
        end,
        name: "target",
        decorators: [],
        optional: false,
        typeAnnotation: null,
    },
});
// ClassDeclaration
BUILD_TS[59] = (id, at, start, end) => {
    const implementsId = signature(words[at + 5], 2, 0, at + 3);
    const superClassId = words[at + 2];
    const typeParametersId = signature(words[at + 5], 1, 2, at + 3);
    return {
        type: "ClassDeclaration",
        start: (words[at] !== NO_NODE ? (source.startsWith("export", skip((endOfChild(at) ?? start))) ? skipWord(skipWord(skip((endOfChild(at) ?? start)), "export"), "default") : start) : start),
        end,
        decorators: (words[at] !== NO_NODE ? optional(at) : []),
        id: optional(at + 1),
        superClass: ((superClassId !== NO_NODE && tagOf(superClassId) === 127 /* ExpressionWithTypeArguments */) ? nodes[words[payload(superClassId)]] : optional(at + 2)),
        body: {
            type: "ClassBody",
            start: find((endOfNode(implementsId) ?? endOfChild(at + 2) ?? endOfNode(typeParametersId) ?? endOfChild(at + 1) ?? endOfChild(at) ?? start), "{"),
            end,
            body: list(at + 3),
        },
        typeParameters: nodeOrNull(typeParametersId),
        superTypeArguments: ((superClassId !== NO_NODE && tagOf(superClassId) === 127 /* ExpressionWithTypeArguments */) ? (words[payload(superClassId) + 2] !== 0 ? {
            type: "TSTypeParameterInstantiation",
            start: find(endOf(words[payload(superClassId)]), "<"),
            end: endOf(superClassId),
            params: list(payload(superClassId) + 1),
        } : null) : null),
        implements: (implementsId !== NO_NODE ? listAs(IMPLEMENTS, payload(implementsId)) : []),
        abstract: (words[at + 5] & 4) !== 0,
        declare: (words[at + 5] & 8) !== 0,
    };
};
// ClassExpression
BUILD_TS[60] = (id, at, start, end) => {
    const implementsId = signature(words[at + 5], 2, 0, at + 3);
    const superClassId = words[at + 2];
    const typeParametersId = signature(words[at + 5], 1, 2, at + 3);
    return {
        type: "ClassExpression",
        start,
        end,
        decorators: (words[at] !== NO_NODE ? optional(at) : []),
        id: optional(at + 1),
        superClass: ((superClassId !== NO_NODE && tagOf(superClassId) === 127 /* ExpressionWithTypeArguments */) ? nodes[words[payload(superClassId)]] : optional(at + 2)),
        body: {
            type: "ClassBody",
            start: find((endOfNode(implementsId) ?? endOfChild(at + 2) ?? endOfNode(typeParametersId) ?? endOfChild(at + 1) ?? endOfChild(at) ?? start), "{"),
            end,
            body: list(at + 3),
        },
        typeParameters: nodeOrNull(typeParametersId),
        superTypeArguments: ((superClassId !== NO_NODE && tagOf(superClassId) === 127 /* ExpressionWithTypeArguments */) ? (words[payload(superClassId) + 2] !== 0 ? {
            type: "TSTypeParameterInstantiation",
            start: find(endOf(words[payload(superClassId)]), "<"),
            end: endOf(superClassId),
            params: list(payload(superClassId) + 1),
        } : null) : null),
        implements: (implementsId !== NO_NODE ? listAs(IMPLEMENTS, payload(implementsId)) : []),
        abstract: (words[at + 5] & 4) !== 0,
        declare: (words[at + 5] & 8) !== 0,
    };
};
// MethodDefinition
BUILD_TS[61] = (id, at, start, end) => ((words[at + 4] & 256) !== 0 ? {
    type: "TSAbstractMethodDefinition",
    start,
    end,
    decorators: (words[at] !== NO_NODE ? optional(at) : []),
    key: nodes[words[at + 1]],
    value: nodes[words[at + 2]],
    kind: ENUMS.MethodKind[words[at + 3]],
    computed: (words[at + 4] & 2) !== 0,
    static: (words[at + 4] & 1) !== 0,
    override: (words[at + 4] & 128) !== 0,
    optional: (words[at + 4] & 1024) !== 0,
    accessibility: ((words[at + 4] & 8) !== 0 ? "public" : ((words[at + 4] & 16) !== 0 ? "protected" : ((words[at + 4] & 32) !== 0 ? "private" : null))),
} : {
    type: "MethodDefinition",
    start,
    end,
    decorators: (words[at] !== NO_NODE ? optional(at) : []),
    key: nodes[words[at + 1]],
    value: nodes[words[at + 2]],
    kind: ENUMS.MethodKind[words[at + 3]],
    computed: (words[at + 4] & 2) !== 0,
    static: (words[at + 4] & 1) !== 0,
    override: (words[at + 4] & 128) !== 0,
    optional: (words[at + 4] & 1024) !== 0,
    accessibility: ((words[at + 4] & 8) !== 0 ? "public" : ((words[at + 4] & 16) !== 0 ? "protected" : ((words[at + 4] & 32) !== 0 ? "private" : null))),
});
// PropertyDefinition
BUILD_TS[62] = (id, at, start, end) => {
    const keyId = words[at + 1];
    return ((words[at + 3] & 4) !== 0 ? ((words[at + 3] & 256) !== 0 ? {
        type: "TSAbstractAccessorProperty",
        start,
        end,
        decorators: (words[at] !== NO_NODE ? optional(at) : []),
        key: (tagOf(keyId) === 99 /* AnnotatedBinding */ ? nodes[words[payload(keyId)]] : nodes[words[at + 1]]),
        value: optional(at + 2),
        computed: (words[at + 3] & 2) !== 0,
        static: (words[at + 3] & 1) !== 0,
        typeAnnotation: (tagOf(keyId) === 99 /* AnnotatedBinding */ ? (words[payload(keyId) + 1] !== NO_NODE ? {
            type: "TSTypeAnnotation",
            start: find(endOf(words[payload(keyId)]), ":"),
            end: (endOfChild(payload(keyId) + 1) ?? startOf(keyId)),
            typeAnnotation: optional(payload(keyId) + 1),
        } : null) : null),
        optional: (tagOf(keyId) === 99 /* AnnotatedBinding */ && (words[payload(keyId) + 2] & 1) !== 0),
        definite: (tagOf(keyId) === 99 /* AnnotatedBinding */ && (words[payload(keyId) + 2] & 2) !== 0),
        declare: (words[at + 3] & 512) !== 0,
        override: (words[at + 3] & 128) !== 0,
        readonly: (words[at + 3] & 64) !== 0,
        accessibility: ((words[at + 3] & 8) !== 0 ? "public" : ((words[at + 3] & 16) !== 0 ? "protected" : ((words[at + 3] & 32) !== 0 ? "private" : null))),
    } : {
        type: "AccessorProperty",
        start,
        end,
        decorators: (words[at] !== NO_NODE ? optional(at) : []),
        key: (tagOf(keyId) === 99 /* AnnotatedBinding */ ? nodes[words[payload(keyId)]] : nodes[words[at + 1]]),
        value: optional(at + 2),
        computed: (words[at + 3] & 2) !== 0,
        static: (words[at + 3] & 1) !== 0,
        typeAnnotation: (tagOf(keyId) === 99 /* AnnotatedBinding */ ? (words[payload(keyId) + 1] !== NO_NODE ? {
            type: "TSTypeAnnotation",
            start: find(endOf(words[payload(keyId)]), ":"),
            end: (endOfChild(payload(keyId) + 1) ?? startOf(keyId)),
            typeAnnotation: optional(payload(keyId) + 1),
        } : null) : null),
        optional: (tagOf(keyId) === 99 /* AnnotatedBinding */ && (words[payload(keyId) + 2] & 1) !== 0),
        definite: (tagOf(keyId) === 99 /* AnnotatedBinding */ && (words[payload(keyId) + 2] & 2) !== 0),
        declare: (words[at + 3] & 512) !== 0,
        override: (words[at + 3] & 128) !== 0,
        readonly: (words[at + 3] & 64) !== 0,
        accessibility: ((words[at + 3] & 8) !== 0 ? "public" : ((words[at + 3] & 16) !== 0 ? "protected" : ((words[at + 3] & 32) !== 0 ? "private" : null))),
    }) : ((words[at + 3] & 256) !== 0 ? {
        type: "TSAbstractPropertyDefinition",
        start,
        end,
        decorators: (words[at] !== NO_NODE ? optional(at) : []),
        key: (tagOf(keyId) === 99 /* AnnotatedBinding */ ? nodes[words[payload(keyId)]] : nodes[words[at + 1]]),
        value: optional(at + 2),
        computed: (words[at + 3] & 2) !== 0,
        static: (words[at + 3] & 1) !== 0,
        typeAnnotation: (tagOf(keyId) === 99 /* AnnotatedBinding */ ? (words[payload(keyId) + 1] !== NO_NODE ? {
            type: "TSTypeAnnotation",
            start: find(endOf(words[payload(keyId)]), ":"),
            end: (endOfChild(payload(keyId) + 1) ?? startOf(keyId)),
            typeAnnotation: optional(payload(keyId) + 1),
        } : null) : null),
        optional: (tagOf(keyId) === 99 /* AnnotatedBinding */ && (words[payload(keyId) + 2] & 1) !== 0),
        definite: (tagOf(keyId) === 99 /* AnnotatedBinding */ && (words[payload(keyId) + 2] & 2) !== 0),
        declare: (words[at + 3] & 512) !== 0,
        override: (words[at + 3] & 128) !== 0,
        readonly: (words[at + 3] & 64) !== 0,
        accessibility: ((words[at + 3] & 8) !== 0 ? "public" : ((words[at + 3] & 16) !== 0 ? "protected" : ((words[at + 3] & 32) !== 0 ? "private" : null))),
    } : {
        type: "PropertyDefinition",
        start,
        end,
        decorators: (words[at] !== NO_NODE ? optional(at) : []),
        key: (tagOf(keyId) === 99 /* AnnotatedBinding */ ? nodes[words[payload(keyId)]] : nodes[words[at + 1]]),
        value: optional(at + 2),
        computed: (words[at + 3] & 2) !== 0,
        static: (words[at + 3] & 1) !== 0,
        typeAnnotation: (tagOf(keyId) === 99 /* AnnotatedBinding */ ? (words[payload(keyId) + 1] !== NO_NODE ? {
            type: "TSTypeAnnotation",
            start: find(endOf(words[payload(keyId)]), ":"),
            end: (endOfChild(payload(keyId) + 1) ?? startOf(keyId)),
            typeAnnotation: optional(payload(keyId) + 1),
        } : null) : null),
        optional: (tagOf(keyId) === 99 /* AnnotatedBinding */ && (words[payload(keyId) + 2] & 1) !== 0),
        definite: (tagOf(keyId) === 99 /* AnnotatedBinding */ && (words[payload(keyId) + 2] & 2) !== 0),
        declare: (words[at + 3] & 512) !== 0,
        override: (words[at + 3] & 128) !== 0,
        readonly: (words[at + 3] & 64) !== 0,
        accessibility: ((words[at + 3] & 8) !== 0 ? "public" : ((words[at + 3] & 16) !== 0 ? "protected" : ((words[at + 3] & 32) !== 0 ? "private" : null))),
    }));
};
// TemplateElement
BUILD_TS[67] = (id, at, start, end) => ({
    type: "TemplateElement",
    start: start - 1,
    end: (source.startsWith("`", end) ? end + 1 : end + 2),
    value: {
        raw: text(at),
        cooked: optionalText(at + 3),
    },
    tail: source.startsWith("`", end),
});
// TaggedTemplateExpression
BUILD_TS[68] = (id, at, start, end) => {
    const tagId = words[at];
    return {
        type: "TaggedTemplateExpression",
        start,
        end,
        tag: (tagOf(tagId) === 127 /* ExpressionWithTypeArguments */ ? nodes[words[payload(tagId)]] : nodes[words[at]]),
        quasi: nodes[words[at + 1]],
        typeArguments: (tagOf(tagId) === 127 /* ExpressionWithTypeArguments */ ? (words[payload(tagId) + 2] !== 0 ? {
            type: "TSTypeParameterInstantiation",
            start: find(endOf(words[payload(tagId)]), "<"),
            end: endOf(tagId),
            params: list(payload(tagId) + 1),
        } : null) : null),
    };
};
// ChainExpression
BUILD_TS[71] = (id, at, start, end) => {
    const expressionId = words[at];
    return (tagOf(expressionId) === 127 /* ExpressionWithTypeArguments */ ? {
        type: "TSInstantiationExpression",
        start: startOf(expressionId),
        end: endOf(expressionId),
        expression: {
            type: "ChainExpression",
            start: startOf(expressionId),
            end: endOf(words[payload(expressionId)]),
            expression: nodes[words[payload(expressionId)]],
        },
        typeArguments: (words[payload(expressionId) + 2] !== 0 ? {
            type: "TSTypeParameterInstantiation",
            start: find(endOf(words[payload(expressionId)]), "<"),
            end: endOf(expressionId),
            params: list(payload(expressionId) + 1),
        } : null),
    } : {
        type: "ChainExpression",
        start,
        end,
        expression: nodes[words[at]],
    });
};
// ImportMeta
BUILD_TS[73] = (id, at, start, end) => ({
    type: "MetaProperty",
    start,
    end,
    meta: {
        type: "Identifier",
        start,
        end: start + 6,
        name: "import",
        decorators: [],
        optional: false,
        typeAnnotation: null,
    },
    property: {
        type: "Identifier",
        start: end - 4,
        end,
        name: "meta",
        decorators: [],
        optional: false,
        typeAnnotation: null,
    },
});
// ImportDeclaration
BUILD_TS[74] = (id, at, start, end) => ({
    type: "ImportDeclaration",
    start,
    end,
    specifiers: list(at + 1),
    source: nodes[words[at + 3]],
    attributes: (words[at + 4] !== NO_NODE ? optional(at + 4) : []),
    phase: ((words[at] === 1 || words[at] === 4) ? null : ENUMS.ImportPhase[words[at]]),
    importKind: (words[at] === 4 ? "type" : "value"),
});
// ImportSpecifier
BUILD_TS[75] = (id, at, start, end) => ({
    type: "ImportSpecifier",
    start,
    end,
    imported: (words[at] === words[at + 1] ? copy(words[at]) : nodes[words[at]]),
    local: nodes[words[at + 1]],
    importKind: (words[at + 2] === 1 ? "type" : "value"),
});
// ExportNamedDeclaration
BUILD_TS[80] = (id, at, start, end) => {
    const declarationId = words[at];
    return {
        type: "ExportNamedDeclaration",
        start: (source.startsWith("@", start) ? skip((endOfChild(payload(declarationId)) ?? startOf(declarationId))) : start),
        end,
        declaration: optional(at),
        specifiers: list(at + 1),
        source: optional(at + 3),
        attributes: (words[at + 4] !== NO_NODE ? optional(at + 4) : []),
        exportKind: ((words[at + 5] === 1 || (declarationId !== NO_NODE && tagOf(declarationId) === 13 /* InterfaceDeclaration */) || (declarationId !== NO_NODE && tagOf(declarationId) === 100 /* TypeAliasDeclaration */) || ((declarationId !== NO_NODE && tagOf(declarationId) === 5 /* VariableDeclaration */) && words[payload(declarationId) + 3] === 1) || ((declarationId !== NO_NODE && tagOf(declarationId) === 2 /* FunctionDeclaration */) && (words[payload(declarationId) + 5] & 16) !== 0) || ((declarationId !== NO_NODE && tagOf(declarationId) === 59 /* ClassDeclaration */) && (words[payload(declarationId) + 5] & 8) !== 0) || ((declarationId !== NO_NODE && tagOf(declarationId) === 101 /* EnumDeclaration */) && words[payload(declarationId) + 4] === 1) || ((declarationId !== NO_NODE && tagOf(declarationId) === 103 /* ModuleDeclaration */) && words[payload(declarationId) + 4] === 1)) ? "type" : "value"),
    };
};
// ExportDefaultDeclaration
BUILD_TS[81] = (id, at, start, end) => {
    const declarationId = words[at];
    return {
        type: "ExportDefaultDeclaration",
        start: (source.startsWith("@", start) ? skip((endOfChild(payload(declarationId)) ?? startOf(declarationId))) : start),
        end,
        declaration: nodes[words[at]],
        exportKind: "value",
    };
};
// ExportAllDeclaration
BUILD_TS[82] = (id, at, start, end) => ({
    type: "ExportAllDeclaration",
    start,
    end,
    exported: optional(at),
    source: nodes[words[at + 1]],
    attributes: (words[at + 2] !== NO_NODE ? optional(at + 2) : []),
    exportKind: (words[at + 3] === 1 ? "type" : "value"),
});
// ExportSpecifier
BUILD_TS[83] = (id, at, start, end) => ({
    type: "ExportSpecifier",
    start,
    end,
    local: nodes[words[at]],
    exported: (words[at] === words[at + 1] ? copy(words[at + 1]) : nodes[words[at + 1]]),
    exportKind: (words[at + 2] === 1 ? "type" : "value"),
});
// JsxOpeningElement
BUILD_TS[134] = (id, at, start, end) => ({
    type: "JSXOpeningElement",
    start,
    end,
    name: as(JSX_NAME, words[at]),
    attributes: list(at + 3),
    selfClosing: words[at + 5] === 1,
    typeArguments: (words[at + 2] !== 0 ? {
        type: "TSTypeParameterInstantiation",
        start: find(endOf(words[at]), "<"),
        end: find((endOfList(at + 1) ?? start), ">") + 1,
        params: list(at + 1),
    } : null),
});
// InterfaceDeclaration
BUILD_TS[13] = (id, at, start, end) => {
    const extendsId = words[at + 2];
    return {
        type: "TSInterfaceDeclaration",
        start,
        end,
        id: nodes[words[at]],
        typeParameters: optional(at + 1),
        extends: (words[at + 2] !== NO_NODE ? listAs(INTERFACE_EXTENDS, payload(extendsId)) : []),
        body: {
            type: "TSInterfaceBody",
            start: find((endOfChild(at + 2) ?? endOfChild(at + 1) ?? endOf(words[at])), "{"),
            end,
            body: list(at + 3),
        },
        declare: words[at + 5] === 1,
    };
};
// PropertySignature
BUILD_TS[14] = (id, at, start, end) => ({
    type: "TSPropertySignature",
    start,
    end,
    computed: (words[at + 2] & 4) !== 0,
    optional: (words[at + 2] & 1) !== 0,
    readonly: (words[at + 2] & 2) !== 0,
    key: nodes[words[at]],
    typeAnnotation: (words[at + 1] !== NO_NODE ? {
        type: "TSTypeAnnotation",
        start: find(endOf(words[at]), ":"),
        end: (endOfChild(at + 1) ?? start),
        typeAnnotation: optional(at + 1),
    } : null),
    accessibility: null,
    static: false,
});
// KeywordType
BUILD_TS[15] = (id, at, start, end) => ({ type: KEYWORD_TYPE[words[at]], start, end });
// NonNullExpression
BUILD_TS[84] = (id, at, start, end) => ({
    type: "TSNonNullExpression",
    start,
    end,
    expression: nodes[words[at]],
});
// TypeReference
BUILD_TS[87] = (id, at, start, end) => ({
    type: "TSTypeReference",
    start,
    end,
    typeName: nodes[words[at]],
    typeArguments: (words[at + 2] !== 0 ? {
        type: "TSTypeParameterInstantiation",
        start: find(endOf(words[at]), "<"),
        end,
        params: list(at + 1),
    } : null),
});
// QualifiedName
BUILD_TS[88] = (id, at, start, end) => ({
    type: "TSQualifiedName",
    start,
    end,
    left: nodes[words[at]],
    right: nodes[words[at + 1]],
});
// ThisType
BUILD_TS[89] = (id, at, start, end) => ({
    type: "TSThisType",
    start,
    end,
});
// LiteralType
BUILD_TS[90] = (id, at, start, end) => {
    const literalId = words[at];
    return (tagOf(literalId) === 9 /* NullLiteral */ ? {
        type: "TSNullKeyword",
        start,
        end,
    } : {
        type: "TSLiteralType",
        start,
        end,
        literal: nodes[words[at]],
    });
};
// ArrayType
BUILD_TS[91] = (id, at, start, end) => ({
    type: "TSArrayType",
    start,
    end,
    elementType: nodes[words[at]],
});
// TupleType
BUILD_TS[92] = (id, at, start, end) => ({
    type: "TSTupleType",
    start,
    end,
    elementTypes: list(at),
});
// NamedTupleMember
BUILD_TS[93] = (id, at, start, end) => (words[at + 3] === 1 ? {
    type: "TSRestType",
    start,
    end,
    typeAnnotation: {
        type: "TSNamedTupleMember",
        start: startOf(words[at]),
        end,
        label: nodes[words[at]],
        elementType: nodes[words[at + 1]],
        optional: words[at + 2] === 1,
    },
} : {
    type: "TSNamedTupleMember",
    start,
    end,
    label: nodes[words[at]],
    elementType: nodes[words[at + 1]],
    optional: words[at + 2] === 1,
});
// OptionalType
BUILD_TS[94] = (id, at, start, end) => ({
    type: "TSOptionalType",
    start,
    end,
    typeAnnotation: nodes[words[at]],
});
// RestType
BUILD_TS[95] = (id, at, start, end) => ({
    type: "TSRestType",
    start,
    end,
    typeAnnotation: nodes[words[at]],
});
// UnionType
BUILD_TS[96] = (id, at, start, end) => ({
    type: "TSUnionType",
    start,
    end,
    types: list(at),
});
// IntersectionType
BUILD_TS[97] = (id, at, start, end) => ({
    type: "TSIntersectionType",
    start,
    end,
    types: list(at),
});
// ParenthesizedType
BUILD_TS[98] = (id, at, start, end) => ({
    type: "TSParenthesizedType",
    start,
    end,
    typeAnnotation: nodes[words[at]],
});
// AnnotatedBinding
BUILD_TS[99] = (id, at, start, end) => null;
// TypeAliasDeclaration
BUILD_TS[100] = (id, at, start, end) => ({
    type: "TSTypeAliasDeclaration",
    start,
    end,
    id: nodes[words[at]],
    typeParameters: optional(at + 1),
    typeAnnotation: nodes[words[at + 2]],
    declare: words[at + 3] === 1,
});
// EnumDeclaration
BUILD_TS[101] = (id, at, start, end) => ({
    type: "TSEnumDeclaration",
    start,
    end,
    id: nodes[words[at]],
    body: {
        type: "TSEnumBody",
        start: find(endOf(words[at]), "{"),
        end,
        members: list(at + 1),
    },
    const: words[at + 3] === 1,
    declare: words[at + 4] === 1,
});
// EnumMember
BUILD_TS[102] = (id, at, start, end) => ({
    type: "TSEnumMember",
    start,
    end,
    id: nodes[words[at]],
    initializer: optional(at + 1),
    computed: words[at + 2] === 1,
});
// ModuleDeclaration
BUILD_TS[103] = (id, at, start, end) => {
    const attributesId = words[at + 1];
    const nameId = words[at];
    return (tagOf(nameId) === 4 /* StringLiteral */ ? (words[at + 2] !== NO_NODE ? {
        type: "TSModuleDeclaration",
        start,
        end,
        id: nodes[words[at]],
        body: optional(at + 2),
        kind: ENUMS.ModuleKeyword[words[at + 3]],
        declare: words[at + 4] === 1,
        global: false,
        attributes: (words[at + 1] !== NO_NODE ? listAs(MODULE_ATTRIBUTE, payload(attributesId)) : []),
    } : {
        type: "TSModuleDeclaration",
        start,
        end,
        id: nodes[words[at]],
        kind: ENUMS.ModuleKeyword[words[at + 3]],
        declare: words[at + 4] === 1,
        global: false,
        attributes: (words[at + 1] !== NO_NODE ? listAs(MODULE_ATTRIBUTE, payload(attributesId)) : []),
    }) : {
        type: "TSModuleDeclaration",
        start,
        end,
        id: moduleName(id, 0, 2, words[at + 3] === 3),
        body: moduleBody(id, 0, 2, words[at + 3] === 3),
        kind: ENUMS.ModuleKeyword[words[at + 3]],
        declare: words[at + 4] === 1,
        global: words[at + 3] === 3,
    });
};
// ModuleBlock
BUILD_TS[104] = (id, at, start, end) => ({
    type: "TSModuleBlock",
    start,
    end,
    body: statements(at),
});
// TypeParameterList
BUILD_TS[105] = (id, at, start, end) => ({
    type: "TSTypeParameterDeclaration",
    start,
    end,
    params: list(at),
});
// TypeParameter
BUILD_TS[106] = (id, at, start, end) => ({
    type: "TSTypeParameter",
    start,
    end,
    name: nodes[words[at]],
    constraint: optional(at + 1),
    default: optional(at + 2),
    in: (words[at + 3] & 2) !== 0,
    out: (words[at + 3] & 4) !== 0,
    const: (words[at + 3] & 1) !== 0,
});
// ImportEqualsDeclaration
BUILD_TS[107] = (id, at, start, end) => ({
    type: "TSImportEqualsDeclaration",
    start,
    end,
    id: nodes[words[at]],
    moduleReference: nodes[words[at + 1]],
    importKind: (words[at + 2] === 1 ? "type" : "value"),
});
// ExternalModuleReference
BUILD_TS[108] = (id, at, start, end) => ({
    type: "TSExternalModuleReference",
    start,
    end,
    expression: nodes[words[at]],
});
// ExportAssignment
BUILD_TS[109] = (id, at, start, end) => ({
    type: "TSExportAssignment",
    start,
    end,
    expression: nodes[words[at]],
});
// MethodSignature
BUILD_TS[110] = (id, at, start, end) => {
    const returnTypeId = signature(words[at + 5], 8, 0, at + 1);
    const typeParametersId = signature(words[at + 5], 4, 8, at + 1);
    return {
        type: "TSMethodSignature",
        start,
        end,
        typeParameters: nodeOrNull(typeParametersId),
        params: bindings(at + 1),
        returnType: (returnTypeId !== NO_NODE ? {
            type: "TSTypeAnnotation",
            start: find((endOfList(at + 1) ?? endOfNode(typeParametersId) ?? endOf(words[at])), ":"),
            end: (endOfNode(returnTypeId) ?? start),
            typeAnnotation: nodeOrNull(returnTypeId),
        } : null),
        key: nodes[words[at]],
        computed: (words[at + 4] & 4) !== 0,
        optional: (words[at + 4] & 1) !== 0,
        kind: ENUMS.MethodKind[words[at + 3]],
        readonly: false,
        accessibility: null,
        static: false,
    };
};
// CallSignature
BUILD_TS[111] = (id, at, start, end) => {
    const returnTypeId = signature(words[at + 2], 8, 0, at);
    const typeParametersId = signature(words[at + 2], 4, 8, at);
    return {
        type: "TSCallSignatureDeclaration",
        start,
        end,
        typeParameters: nodeOrNull(typeParametersId),
        params: bindings(at),
        returnType: (returnTypeId !== NO_NODE ? {
            type: "TSTypeAnnotation",
            start: find((endOfList(at) ?? endOfNode(typeParametersId) ?? start), ":"),
            end: (endOfNode(returnTypeId) ?? start),
            typeAnnotation: nodeOrNull(returnTypeId),
        } : null),
    };
};
// ConstructSignature
BUILD_TS[112] = (id, at, start, end) => {
    const returnTypeId = signature(words[at + 2], 8, 0, at);
    const typeParametersId = signature(words[at + 2], 4, 8, at);
    return {
        type: "TSConstructSignatureDeclaration",
        start,
        end,
        typeParameters: nodeOrNull(typeParametersId),
        params: bindings(at),
        returnType: (returnTypeId !== NO_NODE ? {
            type: "TSTypeAnnotation",
            start: find((endOfList(at) ?? endOfNode(typeParametersId) ?? start), ":"),
            end: (endOfNode(returnTypeId) ?? start),
            typeAnnotation: nodeOrNull(returnTypeId),
        } : null),
    };
};
// IndexSignature
BUILD_TS[113] = (id, at, start, end) => ({
    type: "TSIndexSignature",
    start,
    end,
    parameters: [binding(words[at])],
    typeAnnotation: (words[at + 1] !== NO_NODE ? {
        type: "TSTypeAnnotation",
        start: find(endOf(words[at]), ":"),
        end: (endOfChild(at + 1) ?? start),
        typeAnnotation: optional(at + 1),
    } : null),
    readonly: (words[at + 2] & 2) !== 0,
    static: (words[at + 2] & 8) !== 0,
    accessibility: ((words[at + 2] & 16) !== 0 ? "public" : ((words[at + 2] & 32) !== 0 ? "protected" : ((words[at + 2] & 64) !== 0 ? "private" : null))),
});
// TypeLiteral
BUILD_TS[114] = (id, at, start, end) => ({
    type: "TSTypeLiteral",
    start,
    end,
    members: list(at),
});
// HeritageClause
BUILD_TS[115] = (id, at, start, end) => null;
// FunctionType
BUILD_TS[116] = (id, at, start, end) => {
    const returnTypeId = signature(words[at + 2], 8, 0, at);
    const typeParametersId = signature(words[at + 2], 4, 8, at);
    return {
        type: "TSFunctionType",
        start,
        end,
        typeParameters: nodeOrNull(typeParametersId),
        params: bindings(at),
        returnType: (returnTypeId !== NO_NODE ? {
            type: "TSTypeAnnotation",
            start: find((endOfList(at) ?? endOfNode(typeParametersId) ?? start), "="),
            end: (endOfNode(returnTypeId) ?? start),
            typeAnnotation: nodeOrNull(returnTypeId),
        } : null),
    };
};
// ConstructorType
BUILD_TS[117] = (id, at, start, end) => {
    const returnTypeId = signature(words[at + 2], 8, 0, at);
    const typeParametersId = signature(words[at + 2], 4, 8, at);
    return {
        type: "TSConstructorType",
        start,
        end,
        typeParameters: nodeOrNull(typeParametersId),
        params: bindings(at),
        returnType: (returnTypeId !== NO_NODE ? {
            type: "TSTypeAnnotation",
            start: find((endOfList(at) ?? endOfNode(typeParametersId) ?? start), "="),
            end: (endOfNode(returnTypeId) ?? start),
            typeAnnotation: nodeOrNull(returnTypeId),
        } : null),
        abstract: words[at + 3] === 1,
    };
};
// TypeOperator
BUILD_TS[118] = (id, at, start, end) => ({
    type: "TSTypeOperator",
    start,
    end,
    operator: ENUMS.TypeOperatorKind[words[at]],
    typeAnnotation: nodes[words[at + 1]],
});
// InferType
BUILD_TS[119] = (id, at, start, end) => ({
    type: "TSInferType",
    start,
    end,
    typeParameter: nodes[words[at]],
});
// IndexedAccessType
BUILD_TS[120] = (id, at, start, end) => ({
    type: "TSIndexedAccessType",
    start,
    end,
    objectType: nodes[words[at]],
    indexType: nodes[words[at + 1]],
});
// ConditionalType
BUILD_TS[121] = (id, at, start, end) => ({
    type: "TSConditionalType",
    start,
    end,
    checkType: nodes[words[at]],
    extendsType: nodes[words[at + 1]],
    trueType: nodes[words[at + 2]],
    falseType: nodes[words[at + 3]],
});
// MappedType
BUILD_TS[122] = (id, at, start, end) => {
    const typeParameterId = words[at];
    return {
        type: "TSMappedType",
        start,
        end,
        key: nodes[words[payload(typeParameterId)]],
        constraint: optional(payload(typeParameterId) + 1),
        nameType: optional(at + 1),
        typeAnnotation: optional(at + 2),
        optional: (words[at + 4] === 0 ? false : (words[at + 4] === 1 ? true : ENUMS.MappedTypeModifier[words[at + 4]])),
        readonly: (words[at + 3] === 0 ? null : (words[at + 3] === 1 ? true : ENUMS.MappedTypeModifier[words[at + 3]])),
    };
};
// TypeQuery
BUILD_TS[123] = (id, at, start, end) => ({
    type: "TSTypeQuery",
    start,
    end,
    exprName: as(QUERY_NAME, words[at]),
    typeArguments: (words[at + 2] !== 0 ? {
        type: "TSTypeParameterInstantiation",
        start: find(endOf(words[at]), "<"),
        end,
        params: list(at + 1),
    } : null),
});
// ImportType
BUILD_TS[124] = (id, at, start, end) => {
    const argumentId = words[at];
    const attributesId = words[at + 1];
    return (words[at + 5] === 1 ? {
        type: "TSTypeQuery",
        start,
        end,
        exprName: {
            type: "TSImportType",
            start: skip(start + 6),
            end,
            source: (tagOf(argumentId) === 90 /* LiteralType */ ? nodes[words[payload(argumentId)]] : nodes[words[at]]),
            options: (words[at + 1] !== NO_NODE ? {
                type: "ObjectExpression",
                start: find(endOf(words[at]), "{"),
                end: find((endOfChild(at + 1) ?? start), "}") + 1,
                properties: [{
                    type: "Property",
                    start: startOf(attributesId),
                    end: endOf(attributesId),
                    kind: "init",
                    key: {
                        type: "Identifier",
                        start: startOf(attributesId),
                        end: startOf(attributesId) + 4,
                        name: "with",
                        decorators: [],
                        optional: false,
                        typeAnnotation: null,
                    },
                    value: {
                        type: "ObjectExpression",
                        start: find(startOf(attributesId), "{"),
                        end: endOf(attributesId),
                        properties: listAs(IMPORT_TYPE_ATTRIBUTE, payload(attributesId)),
                    },
                    method: false,
                    shorthand: false,
                    computed: false,
                    optional: false,
                }],
            } : null),
            qualifier: optional(at + 2),
            typeArguments: (words[at + 4] !== 0 ? {
                type: "TSTypeParameterInstantiation",
                start: find((endOfChild(at + 2) ?? endOfChild(at + 1) ?? endOf(words[at])), "<"),
                end,
                params: list(at + 3),
            } : null),
        },
        typeArguments: null,
    } : {
        type: "TSImportType",
        start,
        end,
        source: (tagOf(argumentId) === 90 /* LiteralType */ ? nodes[words[payload(argumentId)]] : nodes[words[at]]),
        options: (words[at + 1] !== NO_NODE ? {
            type: "ObjectExpression",
            start: find(endOf(words[at]), "{"),
            end: find((endOfChild(at + 1) ?? start), "}") + 1,
            properties: [{
                type: "Property",
                start: startOf(attributesId),
                end: endOf(attributesId),
                kind: "init",
                key: {
                    type: "Identifier",
                    start: startOf(attributesId),
                    end: startOf(attributesId) + 4,
                    name: "with",
                    decorators: [],
                    optional: false,
                    typeAnnotation: null,
                },
                value: {
                    type: "ObjectExpression",
                    start: find(startOf(attributesId), "{"),
                    end: endOf(attributesId),
                    properties: listAs(IMPORT_TYPE_ATTRIBUTE, payload(attributesId)),
                },
                method: false,
                shorthand: false,
                computed: false,
                optional: false,
            }],
        } : null),
        qualifier: optional(at + 2),
        typeArguments: (words[at + 4] !== 0 ? {
            type: "TSTypeParameterInstantiation",
            start: find((endOfChild(at + 2) ?? endOfChild(at + 1) ?? endOf(words[at])), "<"),
            end,
            params: list(at + 3),
        } : null),
    });
};
// TemplateLiteralType
BUILD_TS[125] = (id, at, start, end) => ({
    type: "TSTemplateLiteralType",
    start,
    end,
    quasis: list(at),
    types: list(at + 2),
});
// TypePredicate
BUILD_TS[126] = (id, at, start, end) => ({
    type: "TSTypePredicate",
    start,
    end,
    parameterName: nodes[words[at]],
    asserts: words[at + 2] === 1,
    typeAnnotation: (words[at + 1] !== NO_NODE ? {
        type: "TSTypeAnnotation",
        start: startOf(words[at + 1]),
        end: (endOfChild(at + 1) ?? start),
        typeAnnotation: optional(at + 1),
    } : null),
});
// ExpressionWithTypeArguments
BUILD_TS[127] = (id, at, start, end) => ({
    type: "TSInstantiationExpression",
    start,
    end,
    expression: nodes[words[at]],
    typeArguments: (words[at + 2] !== 0 ? {
        type: "TSTypeParameterInstantiation",
        start: find(endOf(words[at]), "<"),
        end,
        params: list(at + 1),
    } : null),
});
// ModifiedParameter
BUILD_TS[128] = (id, at, start, end) => null;
// AsExpression
BUILD_TS[129] = (id, at, start, end) => ({
    type: "TSAsExpression",
    start,
    end,
    expression: nodes[words[at]],
    typeAnnotation: nodes[words[at + 1]],
});
// SatisfiesExpression
BUILD_TS[130] = (id, at, start, end) => ({
    type: "TSSatisfiesExpression",
    start,
    end,
    expression: nodes[words[at]],
    typeAnnotation: nodes[words[at + 1]],
});
// TypeAssertion
BUILD_TS[131] = (id, at, start, end) => ({
    type: "TSTypeAssertion",
    start,
    end,
    expression: nodes[words[at + 1]],
    typeAnnotation: nodes[words[at]],
});
// NamespaceExportDeclaration
BUILD_TS[132] = (id, at, start, end) => ({
    type: "TSNamespaceExportDeclaration",
    start,
    end,
    id: nodes[words[at]],
});
const LATE = BUILD.slice();
// Identifier
LATE[3] = (id, at, start, end) => ({
    type: "Identifier",
    start,
    end,
    name: ownText(at, start, end),
});
// StaticMemberExpression
LATE[18] = (id, at, start, end) => ({
    type: "MemberExpression",
    start,
    end,
    object: nodes[words[at]],
    property: nodes[words[at + 1]],
    computed: false,
    optional: words[at + 2] === 1,
});
// CallExpression
LATE[20] = (id, at, start, end) => ({
    type: "CallExpression",
    start,
    end,
    callee: nodes[words[at]],
    arguments: list(at + 1),
    optional: words[at + 3] === 1,
});
const LATE_TS = BUILD_TS.slice();
// Identifier
LATE_TS[3] = (id, at, start, end) => ({
    type: "Identifier",
    start,
    end,
    name: ownText(at, start, end),
    decorators: [],
    optional: false,
    typeAnnotation: null,
});
// StaticMemberExpression
LATE_TS[18] = (id, at, start, end) => ({
    type: "MemberExpression",
    start,
    end,
    object: nodes[words[at]],
    property: nodes[words[at + 1]],
    computed: false,
    optional: words[at + 2] === 1,
});
// CallExpression
LATE_TS[20] = (id, at, start, end) => {
    const calleeId = words[at];
    return {
        type: "CallExpression",
        start,
        end,
        callee: ((words[at + 3] === 1 && (tagOf(calleeId) === 127 /* ExpressionWithTypeArguments */ && source.startsWith("<", skip(endOf(words[payload(calleeId)]))))) ? nodes[words[at]] : (tagOf(calleeId) === 127 /* ExpressionWithTypeArguments */ ? nodes[words[payload(calleeId)]] : nodes[words[at]])),
        arguments: list(at + 1),
        optional: words[at + 3] === 1,
        typeArguments: ((words[at + 3] === 1 && (tagOf(calleeId) === 127 /* ExpressionWithTypeArguments */ && source.startsWith("<", skip(endOf(words[payload(calleeId)]))))) ? null : (tagOf(calleeId) === 127 /* ExpressionWithTypeArguments */ ? (words[payload(calleeId) + 2] !== 0 ? {
            type: "TSTypeParameterInstantiation",
            start: find(endOf(words[payload(calleeId)]), "<"),
            end: endOf(calleeId),
            params: list(payload(calleeId) + 1),
        } : null) : null)),
    };
};
const BINDING = [];
// ThisExpression
BINDING[54] = (id, at, start, end) => ({
    type: "Identifier",
    start,
    end,
    name: "this",
    decorators: [],
    optional: false,
    typeAnnotation: null,
});
// AnnotatedBinding
BINDING[99] = (id, at, start, end) => Object.assign(binding(words[at]), {
    start,
    end,
    optional: (words[at + 2] & 1) !== 0,
    typeAnnotation: (words[at + 1] !== NO_NODE ? {
        type: "TSTypeAnnotation",
        start: find(endOf(words[at]), ":"),
        end: (endOfChild(at + 1) ?? start),
        typeAnnotation: optional(at + 1),
    } : null),
});
// ModifiedParameter
BINDING[128] = (id, at, start, end) => {
    const parameterId = words[at + 1];
    return (((words[at + 2] & 8) !== 0 || (words[at + 2] & 16) !== 0 || (words[at + 2] & 32) !== 0 || (words[at + 2] & 64) !== 0 || (words[at + 2] & 128) !== 0) ? {
        type: "TSParameterProperty",
        start,
        end,
        accessibility: ((words[at + 2] & 8) !== 0 ? "public" : ((words[at + 2] & 16) !== 0 ? "protected" : ((words[at + 2] & 32) !== 0 ? "private" : null))),
        decorators: (words[at] !== NO_NODE ? optional(at) : []),
        override: (words[at + 2] & 128) !== 0,
        parameter: binding(words[at + 1]),
        readonly: (words[at + 2] & 64) !== 0,
        static: false,
    } : Object.assign(binding(words[at + 1]), {
        start: (tagOf(parameterId) === 53 /* RestElement */ ? start : startOf(words[at + 1])),
        end,
        decorators: (words[at] !== NO_NODE ? optional(at) : []),
    }));
};
const JSX_NAME = [];
// Identifier
JSX_NAME[3] = (id, at, start, end) => ({
    type: "JSXIdentifier",
    start,
    end,
    name: ownText(at, start, end),
});
// StaticMemberExpression
JSX_NAME[18] = (id, at, start, end) => ({
    type: "JSXMemberExpression",
    start,
    end,
    object: as(JSX_NAME, words[at]),
    property: as(JSX_NAME, words[at + 1]),
});
// ThisExpression
JSX_NAME[54] = (id, at, start, end) => ({
    type: "JSXIdentifier",
    start,
    end,
    name: "this",
});
const QUERY_NAME = [];
// QualifiedName
QUERY_NAME[88] = (id, at, start, end) => ({
    type: "TSQualifiedName",
    start,
    end,
    left: as(QUERY_NAME, words[at]),
    right: nodes[words[at + 1]],
});
// Identifier
QUERY_NAME[3] = (id, at, start, end) => (text(at) === "this" ? {
    type: "ThisExpression",
    start,
    end,
} : {
    type: "Identifier",
    start,
    end,
    name: ownText(at, start, end),
    decorators: [],
    optional: false,
    typeAnnotation: null,
});
const IMPLEMENTS = [];
// TypeReference
IMPLEMENTS[87] = (id, at, start, end) => ({
    type: "TSClassImplements",
    start,
    end,
    expression: as(HERITAGE_NAME, words[at]),
    typeArguments: (words[at + 2] !== 0 ? {
        type: "TSTypeParameterInstantiation",
        start: find(endOf(words[at]), "<"),
        end,
        params: list(at + 1),
    } : null),
});
// ExpressionWithTypeArguments
IMPLEMENTS[127] = (id, at, start, end) => ({
    type: "TSClassImplements",
    start,
    end,
    expression: nodes[words[at]],
    typeArguments: (words[at + 2] !== 0 ? {
        type: "TSTypeParameterInstantiation",
        start: find(endOf(words[at]), "<"),
        end,
        params: list(at + 1),
    } : null),
});
IMPLEMENTS[0] = (id, at, start, end) => ({
    type: "TSClassImplements",
    start,
    end,
    expression: nodes[id],
    typeArguments: null,
});
const INTERFACE_EXTENDS = [];
// TypeReference
INTERFACE_EXTENDS[87] = (id, at, start, end) => ({
    type: "TSInterfaceHeritage",
    start,
    end,
    expression: as(HERITAGE_NAME, words[at]),
    typeArguments: (words[at + 2] !== 0 ? {
        type: "TSTypeParameterInstantiation",
        start: find(endOf(words[at]), "<"),
        end,
        params: list(at + 1),
    } : null),
});
// ExpressionWithTypeArguments
INTERFACE_EXTENDS[127] = (id, at, start, end) => ({
    type: "TSInterfaceHeritage",
    start,
    end,
    expression: nodes[words[at]],
    typeArguments: (words[at + 2] !== 0 ? {
        type: "TSTypeParameterInstantiation",
        start: find(endOf(words[at]), "<"),
        end,
        params: list(at + 1),
    } : null),
});
INTERFACE_EXTENDS[0] = (id, at, start, end) => ({
    type: "TSInterfaceHeritage",
    start,
    end,
    expression: nodes[id],
    typeArguments: null,
});
const HERITAGE_NAME = [];
// QualifiedName
HERITAGE_NAME[88] = (id, at, start, end) => ({
    type: "MemberExpression",
    start,
    end,
    object: as(HERITAGE_NAME, words[at]),
    property: nodes[words[at + 1]],
    computed: false,
    optional: false,
});
const IMPORT_TYPE_ATTRIBUTE = [];
// ImportAttribute
IMPORT_TYPE_ATTRIBUTE[79] = (id, at, start, end) => ({
    type: "Property",
    start,
    end,
    kind: "init",
    key: nodes[words[at]],
    value: nodes[words[at + 1]],
    method: false,
    shorthand: false,
    computed: false,
    optional: false,
});
const MODULE_ATTRIBUTE = [];
// PropertySignature
MODULE_ATTRIBUTE[14] = (id, at, start, end) => {
    const tyId = words[at + 1];
    return {
        type: "ImportAttribute",
        start,
        end: (endOfChild(at + 1) ?? start),
        key: nodes[words[at]],
        value: nodes[words[payload(tyId)]],
    };
};
const KEYWORD_TYPE = [];
KEYWORD_TYPE[1] = "TSStringKeyword";
KEYWORD_TYPE[2] = "TSNumberKeyword";
KEYWORD_TYPE[3] = "TSBooleanKeyword";
KEYWORD_TYPE[4] = "TSAnyKeyword";
KEYWORD_TYPE[5] = "TSUnknownKeyword";
KEYWORD_TYPE[6] = "TSBigIntKeyword";
KEYWORD_TYPE[7] = "TSSymbolKeyword";
KEYWORD_TYPE[8] = "TSUndefinedKeyword";
KEYWORD_TYPE[9] = "TSNeverKeyword";
KEYWORD_TYPE[10] = "TSObjectKeyword";
KEYWORD_TYPE[11] = "TSVoidKeyword";
KEYWORD_TYPE[12] = "TSIntrinsicKeyword";
const IDENTIFIER = 3;
const PARENTHESIZED_EXPRESSION = 11;
const PROPERTY = 47;
// END GENERATED

// 生成一棵树时的状态，生成段中的构造函数也直接使用。放在模块变量中而不放在对象上，V8 优化之前的代码读取
// 更快，首次生成的指令更少。一次只生成一棵树，其间不会执行调用方的代码；`toEstree` 返回前清空。
//
// 用 `var` 而不用 `let`：在别的函数中读取模块的 `let` 变量，V8 每次都要检查它是否已经初始化。
//
// `words` 都直接按下标读，不检查范围：输入只来自编码器。
var reader = null,
    // 全部字；缺省的子节点编号是 `NO_NODE`。
    words = null,
    // 已创建的对象，按节点编号存放。
    nodes = null,
    // extras 段在 `words` 中的起点。
    extras = 0,
    // UTF-8 字节偏移到 UTF-16 偏移的换算。
    offsets = null,
    // 上一次用到的 ASCII 段：字节范围 [low, high]，两种偏移相差 `delta`。
    low = 0,
    high = -1,
    delta = 0,
    source = "",
    sourceType = "",
    builders = null,
    // 含第二份构造函数的表，以及换用它的位置：`words` 中的下标。见 `toEstree`。
    later = null,
    lateAt = 0,
    // 还要生成多少个节点才换用第二份；各次生成累计，不清空。
    early = 90_000,
    // `as` 正在由内向外重建的长名称中，刚建好的一段。
    renamed = NO_NODE;

// 赋值目标外层的括号在 ESTree 中没有对应的节点；对象模式的各项是 Property，目标在其 `value` 中。
function unwrap(node) {
    while (node !== null && node.type === "ParenthesizedExpression") node = node.expression;
    if (node !== null && node.type === "Property") node.value = unwrap(node.value);
    return node;
}

// 可以很长的名称：表达式中的成员链与类型中的限定名。
function isDotted(node) {
    return node.type === "MemberExpression" || node.type === "TSQualifiedName";
}

// 引擎不支持其中的语法或 flags 时为 null，与 ESTree 的约定相同。
function regExp(pattern, flags) {
    try {
        return new RegExp(pattern, flags);
    } catch {
        return null;
    }
}

// 已设置的各位的名称，正则 flags 的名称就是字母。
function letters(bits, mask) {
    let out = "";
    for (const [bit, name] of bits) if (mask & bit) out += name;
    return out;
}

// 空白（`\s` 恰好是 WhiteSpace 与 LineTerminator）或一段注释。只用在标点与关键字之间，那里的 `<!--` 与
// `-->` 只能是 Annex B 的 HTML 风格注释，不必判断 Script 与 Module。
const TRIVIA = /\s+|\/\/.*|\/\*[^]*?\*\/|<!--.*|-->.*/y;

// 按编号从小到大创建对象：子节点的编号总是小于父节点，创建父节点时子节点已经就绪，不需要递归。
//
// `Identifier` 约占四成，编号从 `late` 起的直接调用 `identifier`，可以内联；为什么不从头开始，见 `toEstree`。
//
// - 循环之后不读任何属性，由调用方取出根节点：V8 在循环中途换上优化后的代码时，还没有执行过循环之后的部分，
//   走到那里就会去优化，每次生成都重复一遍。
// - 循环之外的工作都留给调用方：V8 按函数的长度决定何时优化，函数越长，首次生成时越晚换上优化后的代码。
function build(nodeCount, late, identifier) {
    for (let id = 0, at = HEADER_WORDS; id < nodeCount; id++, at += RECORD_WORDS) {
        const tag = words[at],
            builder = builders[tag];
        if (builder === undefined) throw unsupported(id);
        // 同 `unit`。每个节点都要换算两次，就地判断可以少两次调用。
        let start = words[at + 1],
            end = words[at + 2];
        start = start >= low && start <= high ? start - delta : unit(start);
        end = end >= low && end <= high ? end - delta : unit(end);
        nodes[id] =
            tag === IDENTIFIER && id >= late
                ? identifier(id, at + PAYLOAD, start, end)
                : builder(id, at + PAYLOAD, start, end);
    }
}

function unsupported(id) {
    return new Error(`ESTree output does not support ${reader.shape(id).name} nodes yet`);
}

// UTF-8 字节偏移换算成 UTF-16 偏移。
function unit(byte) {
    if (byte >= low && byte <= high) return byte - delta;
    const result = offsets.at(byte);
    if (offsets.width === 1) {
        ({ low, high } = offsets);
        delta = low - offsets.unit;
    }
    return result;
}

function tagOf(id) {
    return words[id * RECORD_WORDS + HEADER_WORDS];
}

function startOf(id) {
    return unit(words[id * RECORD_WORDS + HEADER_WORDS + 1]);
}

function endOf(id) {
    return unit(words[id * RECORD_WORDS + HEADER_WORDS + 2]);
}

// 节点的 payload 在 `words` 中的起点。
function payload(id) {
    return id * RECORD_WORDS + HEADER_WORDS + PAYLOAD;
}

// 在 `build` 的循环之外调用构造函数。
function make(builder, id) {
    return builder(id, payload(id), startOf(id), endOf(id));
}

// 以下函数的参数 `at` 是字段在 `words` 中的下标。

// 另建一个相同的对象，只用于没有子节点的名称。
function copy(id) {
    return make(builders[tagOf(id)], id);
}

function nodeOrNull(id) {
    return id === NO_NODE ? null : nodes[id];
}

function optional(at) {
    const id = words[at];
    return id === NO_NODE ? null : nodes[id];
}

// 以下各列表都先定好长度：逐个 `push` 会反复扩容，旧数组都要由垃圾回收处理。

function list(at) {
    const from = extras + words[at],
        length = words[at + 1],
        out = new Array(length);
    for (let i = 0; i < length; i++) out[i] = nodes[words[from + i]];
    return out;
}

// TypeScript 的签名节点，没有时为 NO_NODE。它们紧挨在 `listAt` 处的列表之前：`bit` 标出该节点，`later`
// 标出排在它与列表之间的那个节点。
function signature(flags, bit, later, listAt) {
    if ((flags & bit) === 0) return NO_NODE;
    return words[extras + words[listAt] - ((flags & later) === 0 ? 1 : 2)];
}

// 赋值目标。多数不需要改写，先按 tag 判断。
function target(id) {
    const tag = tagOf(id),
        node = nodes[id];
    return tag === PARENTHESIZED_EXPRESSION || tag === PROPERTY ? unwrap(node) : node;
}

function targets(at) {
    const from = extras + words[at],
        length = words[at + 1],
        out = new Array(length);
    for (let i = 0; i < length; i++) out[i] = target(words[from + i]);
    return out;
}

// 变量、参数等绑定，以及赋值目标。
function binding(id) {
    const builder = BINDING[tagOf(id)];
    return builder === undefined ? target(id) : make(builder, id);
}

function bindings(at) {
    const from = extras + words[at],
        length = words[at + 1],
        out = new Array(length);
    for (let i = 0; i < length; i++) out[i] = binding(words[from + i]);
    return out;
}

// 节点在特定位置上的形状，`shapes` 是生成段中的数组。`A.B.C` 可以很长，所以先沿 payload 字 0（成员访问的
// `object`、限定名的 `left`）走到最左的名称，再由内向外重建：轮到外层时它的左侧已经建好，不会逐层递归。
function as(shapes, id) {
    const builder = shapes[tagOf(id)] ?? shapes[0];
    if (builder === undefined || id === renamed) return nodes[id];
    const outer = [];
    let part = id;
    while (shapes[tagOf(part)] !== undefined && isDotted(nodes[part])) {
        outer.push(part);
        part = words[payload(part)];
    }
    if (outer.length === 0) return make(builder, id);
    nodes[part] = as(shapes, part);
    while (outer.length > 0) {
        renamed = part;
        part = outer.pop();
        nodes[part] = make(shapes[tagOf(part)], part);
    }
    renamed = NO_NODE;
    return nodes[id];
}

function listAs(shapes, at) {
    const from = extras + words[at],
        length = words[at + 1],
        out = new Array(length);
    for (let i = 0; i < length; i++) out[i] = as(shapes, words[from + i]);
    return out;
}

// `namespace A.B.C {}` 在 unos 中从外到内是 `A`、`B`、`C` 的声明，只有最外层输出。内层从自己的名称开始，
// 最外层从关键字开始；`global {}` 的名称就是关键字，它没有内层。`nameAt` 与 `bodyAt` 是字段在 payload 中的
// 次序。
function isInnerModule(id, nameAt, isGlobal) {
    return !isGlobal && startOf(id) === startOf(words[payload(id) + nameAt]);
}

function innerModule(id, bodyAt) {
    const body = words[payload(id) + bodyAt];
    return body !== NO_NODE && tagOf(body) === tagOf(id) ? body : NO_NODE;
}

function moduleName(id, nameAt, bodyAt, isGlobal) {
    if (isInnerModule(id, nameAt, isGlobal)) return null;
    let name = nodes[words[payload(id) + nameAt]];
    while ((id = innerModule(id, bodyAt)) !== NO_NODE) {
        const right = nodes[words[payload(id) + nameAt]];
        name = { type: "TSQualifiedName", start: name.start, end: right.end, left: name, right };
    }
    return name;
}

function moduleBody(id, nameAt, bodyAt, isGlobal) {
    if (isInnerModule(id, nameAt, isGlobal)) return null;
    for (let inner = id; inner !== NO_NODE; inner = innerModule(inner, bodyAt)) id = inner;
    return optional(payload(id) + bodyAt);
}

// 语句列表。开头连续的字符串字面量语句是指令（ES2026 §11.2.1），带括号的不是；`directive` 是引号内的
// 原文。
function statements(at) {
    // 在这里换表：函数体够多，很快就会遇到；又比要换的节点少得多，几乎不增加指令。
    if (builders !== later && at >= lateAt) builders = later;
    const body = list(at);
    for (let i = 0; i < body.length; i++) {
        const statement = body[i];
        if (statement.type !== "ExpressionStatement") break;
        const { expression } = statement;
        if (typeof expression.value !== "string") break;
        statement.directive = source.slice(expression.start + 1, expression.end - 1);
    }
    return body;
}

function text(at) {
    if (words[at] !== 0) return reader.textAt(at);
    const start = words[at + 1];
    return source.slice(unit(start), unit(start + words[at + 2]));
}

// 节点自身的名称。不含转义时它就是节点的原文，位置已经换算好。
function ownText(at, start, end) {
    return words[at] === 0 ? source.slice(start, end) : reader.textAt(at);
}

function optionalText(at) {
    return words[at] === ABSENT_TEXT ? null : text(at);
}

function hashbang() {
    const match = /^#!(.*)/.exec(source);
    if (match === null) return null;
    return { type: "Hashbang", start: 0, end: match[0].length, value: match[1] };
}

// 以下返回的位置都是 UTF-16 偏移。

function endOfNode(id) {
    return id === NO_NODE ? null : endOf(id);
}

function endOfChild(at) {
    return endOfNode(words[at]);
}

function endOfList(at) {
    const length = words[at + 1];
    return length === 0 ? null : endOf(words[extras + words[at] + length - 1]);
}

// 以下的 `at` 是 UTF-16 偏移。

// `at` 之后第一个 token 的起点。
function skip(at) {
    // 多数情况是零或一个空格，不必用正则。`/`、`<`、`-` 可能是注释的开头。
    let code = source.charCodeAt(at);
    while (code === 0x20 || code === 0x0a) code = source.charCodeAt(++at);
    if (code > 0x20 && code < 0x7f && code !== 0x2f && code !== 0x3c && code !== 0x2d) return at;
    TRIVIA.lastIndex = at;
    // 匹配失败时 `lastIndex` 归零，所以要先记下位置。
    while (TRIVIA.test(source)) at = TRIVIA.lastIndex;
    return at;
}

function skipWord(at, word) {
    return source.startsWith(word, at) ? skip(at + word.length) : at;
}

// `at` 之后第一个 `char`，不看注释；中间只有标点与关键字，可以逐字符查找。
function find(at, char) {
    // 多数情况紧挨着；`char` 是 `<` 时也不必用正则判断是不是注释。
    if (source[at] === char) return at;
    while (source[(at = skip(at))] !== char) {
        if (at >= source.length) throw new Error(`missing ${char}`);
        at++;
    }
    return at;
}

const LANGUAGES = { js: BUILD, jsx: BUILD, ts: BUILD_TS, tsx: BUILD_TS, dts: BUILD_TS };

/**
 * 创建 ESTree 的 `Program`。
 *
 * `start` 与 `end` 是 UTF-16 偏移；括号输出为 `ParenthesizedExpression` 与 `TSParenthesizedType`，赋值目标
 * 外层的除外；不含注释，见 `toComments`。TypeScript 的共用节点比 JavaScript 多一些字段，缺省的值为 `null`。
 *
 * @param {Uint8Array} bytes `Ast::to_wire_bytes()` 的输出
 * @param {string} text 解析时的源码
 * @param {{
 *   language: "js" | "jsx" | "ts" | "tsx" | "dts",
 *   sourceType: "script" | "module" | "commonjs",
 * }} options 解析时的选项，`"dts"` 是声明文件；ESTree 没有 CommonJS，`"commonjs"` 输出为 `"script"`
 */
export function toEstree(bytes, text, { language, sourceType: type }) {
    const table = Object.hasOwn(LANGUAGES, language) ? LANGUAGES[language] : undefined;
    if (table === undefined) throw new Error(`unknown language ${language}`);
    if (type !== "script" && type !== "module" && type !== "commonjs")
        throw new Error(`unknown source type ${type}`);
    try {
        reader = new WireReader(bytes, text);
        words = reader.signedWords();
        nodes = new Array(reader.nodeCount);
        extras = reader.extrasStart;
        offsets = reader.offsets;
        source = text;
        sourceType = type === "module" ? "module" : "script";
        // 累计生成 `early` 个节点之后，数量最多的几种节点换用内容相同的第二份构造函数。
        //
        // V8 只在未优化的代码中统计对象是否长期存活，是则改为直接分配到老生代。新生代第一次涨到上限时，它让
        // 优化过的函数退回去重新统计，但最常用的函数很快又会优化，来不及统计；它们的对象从此留在新生代，每次
        // 回收都要复制。第二份在这一步之后才开始运行，来得及统计。9 万到 12 万个节点之间换用都可以（按
        // `checker.ts` 测出），早些更好：错过紧接着的那次回收，就要多复制一遍。
        //
        // 第二份自己也要先运行一阵才会优化，所以不到 12 万就结束的树不在中途换，留到下一棵。
        const { nodeCount, root } = reader,
            late = early > 0 && nodeCount - early < 30_000 ? nodeCount : early;
        early = Math.max(0, early - nodeCount);
        later = table === BUILD_TS ? LATE_TS : LATE;
        builders = late === 0 ? later : table;
        lateAt = HEADER_WORDS + late * RECORD_WORDS;
        build(nodeCount, late, later[IDENTIFIER]);
        return nodes[root];
    } finally {
        reader = words = nodes = offsets = builders = later = null;
        source = sourceType = "";
        renamed = NO_NODE;
        low = delta = 0;
        high = -1;
    }
}

/**
 * 解析时收集的注释，按源码顺序。解析时没有收集就是空数组。
 *
 * `value` 不含起始符与 `*\/`；HTML 风格的注释（`<!--`、`-->`）也是 `"Line"`。
 *
 * @param {Uint8Array} bytes `Ast::to_wire_bytes()` 的输出
 * @param {string} source 解析时的源码
 * @returns {{ type: "Line" | "Block", value: string, start: number, end: number }[]}
 */
export function toComments(bytes, source) {
    const reader = new WireReader(bytes, source);
    return Array.from({ length: reader.commentCount }, (_, index) => {
        const { opening, start, end } = reader.comment(index);
        const isBlock = opening === "/*";
        return {
            type: isBlock ? "Block" : "Line",
            value: source.slice(start + opening.length, isBlock ? end - 2 : end),
            start,
            end,
        };
    });
}

/**
 * 解析时的全部诊断，按位置排序；为空就表示源码合法。
 *
 * 位置是 UTF-16 偏移。范围是诊断所在的 token，在源码末尾时为空。
 *
 * @param {Uint8Array} bytes `Recovered::to_wire_bytes()` 的输出；`Ast::to_wire_bytes()` 不含诊断
 * @param {string} source 解析时的源码
 * @returns {{ message: string, start: number, end: number }[]}
 */
export function toDiagnostics(bytes, source) {
    const reader = new WireReader(bytes, source);
    return Array.from({ length: reader.diagnosticCount }, (_, index) => reader.diagnostic(index));
}
