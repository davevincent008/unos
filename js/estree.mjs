// 由 `Ast::to_wire_bytes()` 的输出创建 ESTree 对象。
//
// 生成段来自 crates/unos-parser/src/estree/table.rs 的映射表，每种节点一个构造函数；同一张表在 Rust 端
// 用于输出 JSON。Rust 测试 `generated_javascript_builders_match_the_table` 检查它是否过期，用
// UNOS_BLESS=1 运行测试会重写。不要手工修改该段。
import { ABSENT_TEXT, ENUMS, FLAGS, NO_NODE, WireReader } from "./wire.mjs";

// BEGIN GENERATED
const BUILD = [];
// Program
BUILD[1] = (b, id) => ({
    type: "Program",
    start: b.start(id),
    end: b.end(id),
    sourceType: b.sourceType,
    hashbang: b.hashbang(),
    body: b.statements(id, 0),
});
// FunctionDeclaration
BUILD[2] = (b, id) => ({
    type: "FunctionDeclaration",
    start: b.start(id),
    end: b.end(id),
    id: b.optional(id, 0),
    generator: (b.field(id, 5) & 2) !== 0,
    async: (b.field(id, 5) & 1) !== 0,
    params: b.list(id, 1),
    body: {
        type: "BlockStatement",
        start: b.find((b.endOfList(id, 1) ?? b.endOfChild(id, 0) ?? b.start(id)), "{"),
        end: b.end(id),
        body: b.statements(id, 3),
    },
    expression: false,
});
// Identifier
BUILD[3] = (b, id) => ({
    type: "Identifier",
    start: b.start(id),
    end: b.end(id),
    name: b.text(id, 0),
});
// StringLiteral
BUILD[4] = (b, id) => ({
    type: "Literal",
    start: b.start(id),
    end: b.end(id),
    value: b.text(id, 0),
    raw: b.raw(id),
});
// VariableDeclaration
BUILD[5] = (b, id) => ({
    type: "VariableDeclaration",
    start: b.start(id),
    end: b.end(id),
    kind: ENUMS.VariableKind[b.field(id, 0)],
    declarations: b.list(id, 1),
});
// BinaryExpression
BUILD[6] = (b, id) => ((b.field(id, 2) === 14 || b.field(id, 2) === 15 || b.field(id, 2) === 16) ? {
    type: "LogicalExpression",
    start: b.start(id),
    end: b.end(id),
    left: b.child(id, 0),
    operator: ENUMS.BinaryOp[b.field(id, 2)],
    right: b.child(id, 1),
} : {
    type: "BinaryExpression",
    start: b.start(id),
    end: b.end(id),
    left: b.child(id, 0),
    operator: ENUMS.BinaryOp[b.field(id, 2)],
    right: b.child(id, 1),
});
// ReturnStatement
BUILD[7] = (b, id) => ({
    type: "ReturnStatement",
    start: b.start(id),
    end: b.end(id),
    argument: b.optional(id, 0),
});
// NumberLiteral
BUILD[8] = (b, id) => ({
    type: "Literal",
    start: b.start(id),
    end: b.end(id),
    value: b.f64(id, 0),
    raw: b.raw(id),
});
// NullLiteral
BUILD[9] = (b, id) => ({
    type: "Literal",
    start: b.start(id),
    end: b.end(id),
    value: null,
    raw: b.raw(id),
});
// BooleanLiteral
BUILD[10] = (b, id) => ({
    type: "Literal",
    start: b.start(id),
    end: b.end(id),
    value: b.field(id, 0) === 1,
    raw: b.raw(id),
});
// ParenthesizedExpression
BUILD[11] = (b, id) => ({
    type: "ParenthesizedExpression",
    start: b.start(id),
    end: b.end(id),
    expression: b.child(id, 0),
});
// UnaryExpression
BUILD[12] = (b, id) => ({
    type: "UnaryExpression",
    start: b.start(id),
    end: b.end(id),
    operator: ENUMS.UnaryOp[b.field(id, 1)],
    prefix: true,
    argument: b.child(id, 0),
});
// UpdateExpression
BUILD[16] = (b, id) => ({
    type: "UpdateExpression",
    start: b.start(id),
    end: b.end(id),
    operator: ((b.field(id, 1) === 1 || b.field(id, 1) === 2) ? "++" : "--"),
    prefix: (b.field(id, 1) === 1 || b.field(id, 1) === 3),
    argument: target(b.child(id, 0)),
});
// VariableDeclarator
BUILD[17] = (b, id) => ({
    type: "VariableDeclarator",
    start: b.start(id),
    end: b.end(id),
    id: b.child(id, 0),
    init: b.optional(id, 1),
});
// StaticMemberExpression
BUILD[18] = (b, id) => ({
    type: "MemberExpression",
    start: b.start(id),
    end: b.end(id),
    object: b.child(id, 0),
    property: b.child(id, 1),
    computed: false,
    optional: b.field(id, 2) === 1,
});
// ComputedMemberExpression
BUILD[19] = (b, id) => ({
    type: "MemberExpression",
    start: b.start(id),
    end: b.end(id),
    object: b.child(id, 0),
    property: b.child(id, 1),
    computed: true,
    optional: b.field(id, 2) === 1,
});
// CallExpression
BUILD[20] = (b, id) => ({
    type: "CallExpression",
    start: b.start(id),
    end: b.end(id),
    callee: b.child(id, 0),
    arguments: b.list(id, 1),
    optional: b.field(id, 3) === 1,
});
// ExpressionStatement
BUILD[21] = (b, id) => ({
    type: "ExpressionStatement",
    start: b.start(id),
    end: b.end(id),
    expression: b.child(id, 0),
});
// EmptyStatement
BUILD[22] = (b, id) => ({
    type: "EmptyStatement",
    start: b.start(id),
    end: b.end(id),
});
// BlockStatement
BUILD[23] = (b, id) => ({
    type: "BlockStatement",
    start: b.start(id),
    end: b.end(id),
    body: b.list(id, 0),
});
// AssignmentExpression
BUILD[24] = (b, id) => ({
    type: "AssignmentExpression",
    start: b.start(id),
    end: b.end(id),
    left: target(b.child(id, 0)),
    operator: ENUMS.AssignmentOp[b.field(id, 2)],
    right: b.child(id, 1),
});
// ConditionalExpression
BUILD[25] = (b, id) => ({
    type: "ConditionalExpression",
    start: b.start(id),
    end: b.end(id),
    test: b.child(id, 0),
    consequent: b.child(id, 1),
    alternate: b.child(id, 2),
});
// SequenceExpression
BUILD[26] = (b, id) => ({
    type: "SequenceExpression",
    start: b.start(id),
    end: b.end(id),
    expressions: b.list(id, 0),
});
// IfStatement
BUILD[27] = (b, id) => ({
    type: "IfStatement",
    start: b.start(id),
    end: b.end(id),
    test: b.child(id, 0),
    consequent: b.child(id, 1),
    alternate: b.optional(id, 2),
});
// WhileStatement
BUILD[28] = (b, id) => ({
    type: "WhileStatement",
    start: b.start(id),
    end: b.end(id),
    test: b.child(id, 0),
    body: b.child(id, 1),
});
// DoWhileStatement
BUILD[29] = (b, id) => ({
    type: "DoWhileStatement",
    start: b.start(id),
    end: b.end(id),
    body: b.child(id, 0),
    test: b.child(id, 1),
});
// ThrowStatement
BUILD[30] = (b, id) => ({
    type: "ThrowStatement",
    start: b.start(id),
    end: b.end(id),
    argument: b.child(id, 0),
});
// DebuggerStatement
BUILD[31] = (b, id) => ({
    type: "DebuggerStatement",
    start: b.start(id),
    end: b.end(id),
});
// BreakStatement
BUILD[32] = (b, id) => ({
    type: "BreakStatement",
    start: b.start(id),
    end: b.end(id),
    label: b.optional(id, 0),
});
// ContinueStatement
BUILD[33] = (b, id) => ({
    type: "ContinueStatement",
    start: b.start(id),
    end: b.end(id),
    label: b.optional(id, 0),
});
// LabeledStatement
BUILD[34] = (b, id) => ({
    type: "LabeledStatement",
    start: b.start(id),
    end: b.end(id),
    label: b.child(id, 0),
    body: b.child(id, 1),
});
// SwitchStatement
BUILD[35] = (b, id) => ({
    type: "SwitchStatement",
    start: b.start(id),
    end: b.end(id),
    discriminant: b.child(id, 0),
    cases: b.list(id, 1),
});
// SwitchCase
BUILD[36] = (b, id) => ({
    type: "SwitchCase",
    start: b.start(id),
    end: b.end(id),
    test: b.optional(id, 0),
    consequent: b.list(id, 1),
});
// TryStatement
BUILD[37] = (b, id) => ({
    type: "TryStatement",
    start: b.start(id),
    end: b.end(id),
    block: b.child(id, 0),
    handler: b.optional(id, 1),
    finalizer: b.optional(id, 2),
});
// CatchClause
BUILD[38] = (b, id) => ({
    type: "CatchClause",
    start: b.start(id),
    end: b.end(id),
    param: b.optional(id, 0),
    body: b.child(id, 1),
});
// WithStatement
BUILD[39] = (b, id) => ({
    type: "WithStatement",
    start: b.start(id),
    end: b.end(id),
    object: b.child(id, 0),
    body: b.child(id, 1),
});
// ForStatement
BUILD[40] = (b, id) => ({
    type: "ForStatement",
    start: b.start(id),
    end: b.end(id),
    init: b.optional(id, 0),
    test: b.optional(id, 1),
    update: b.optional(id, 2),
    body: b.child(id, 3),
});
// ForInStatement
BUILD[41] = (b, id) => ({
    type: "ForInStatement",
    start: b.start(id),
    end: b.end(id),
    left: target(b.child(id, 0)),
    right: b.child(id, 1),
    body: b.child(id, 2),
});
// ForOfStatement
BUILD[42] = (b, id) => ({
    type: "ForOfStatement",
    start: b.start(id),
    end: b.end(id),
    await: b.field(id, 3) === 1,
    left: target(b.child(id, 0)),
    right: b.child(id, 1),
    body: b.child(id, 2),
});
// FunctionExpression
BUILD[43] = (b, id) => ({
    type: "FunctionExpression",
    start: b.start(id),
    end: b.end(id),
    id: b.optional(id, 0),
    generator: (b.field(id, 5) & 2) !== 0,
    async: (b.field(id, 5) & 1) !== 0,
    params: b.list(id, 1),
    body: {
        type: "BlockStatement",
        start: b.find((b.endOfList(id, 1) ?? b.endOfChild(id, 0) ?? b.start(id)), "{"),
        end: b.end(id),
        body: b.statements(id, 3),
    },
    expression: false,
});
// ArrowFunctionExpression
BUILD[44] = (b, id) => {
    const bodyId = b.field(id, 2);
    return {
        type: "ArrowFunctionExpression",
        start: b.start(id),
        end: b.end(id),
        id: null,
        generator: false,
        async: (b.field(id, 3) & 1) !== 0,
        params: b.list(id, 0),
        body: (b.tag(bodyId) === 23 /* BlockStatement */ ? {
            type: "BlockStatement",
            start: b.start(bodyId),
            end: b.end(bodyId),
            body: b.statements(bodyId, 0),
        } : b.child(id, 2)),
        expression: (b.tag(bodyId) === 23 /* BlockStatement */ ? false : true),
    };
};
// ArrayExpression
BUILD[45] = (b, id) => ({
    type: "ArrayExpression",
    start: b.start(id),
    end: b.end(id),
    elements: b.list(id, 0),
});
// ObjectExpression
BUILD[46] = (b, id) => ({
    type: "ObjectExpression",
    start: b.start(id),
    end: b.end(id),
    properties: b.list(id, 0),
});
// Property
BUILD[47] = (b, id) => ({
    type: "Property",
    start: b.start(id),
    end: b.end(id),
    kind: ((b.field(id, 2) === 4 || b.field(id, 2) === 5) ? ENUMS.PropertyKind[b.field(id, 2)] : "init"),
    key: (b.field(id, 2) === 2 ? { ...b.child(id, 0) } : b.child(id, 0)),
    value: b.child(id, 1),
    method: b.field(id, 2) === 3,
    shorthand: b.field(id, 2) === 2,
    computed: b.field(id, 3) === 1,
});
// SpreadElement
BUILD[48] = (b, id) => ({
    type: "SpreadElement",
    start: b.start(id),
    end: b.end(id),
    argument: b.child(id, 0),
});
// Elision
BUILD[49] = (b, id) => null;
// ArrayPattern
BUILD[50] = (b, id) => ({
    type: "ArrayPattern",
    start: b.start(id),
    end: b.end(id),
    elements: targets(b.list(id, 0)),
});
// ObjectPattern
BUILD[51] = (b, id) => ({
    type: "ObjectPattern",
    start: b.start(id),
    end: b.end(id),
    properties: targets(b.list(id, 0)),
});
// AssignmentPattern
BUILD[52] = (b, id) => ({
    type: "AssignmentPattern",
    start: b.start(id),
    end: b.end(id),
    left: target(b.child(id, 0)),
    right: b.child(id, 1),
});
// RestElement
BUILD[53] = (b, id) => ({
    type: "RestElement",
    start: b.start(id),
    end: b.end(id),
    argument: target(b.child(id, 0)),
});
// ThisExpression
BUILD[54] = (b, id) => ({
    type: "ThisExpression",
    start: b.start(id),
    end: b.end(id),
});
// NewExpression
BUILD[55] = (b, id) => ({
    type: "NewExpression",
    start: b.start(id),
    end: b.end(id),
    callee: b.child(id, 0),
    arguments: b.list(id, 1),
});
// NewTarget
BUILD[56] = (b, id) => ({
    type: "MetaProperty",
    start: b.start(id),
    end: b.end(id),
    meta: {
        type: "Identifier",
        start: b.start(id),
        end: b.start(id) + 3,
        name: "new",
    },
    property: {
        type: "Identifier",
        start: b.end(id) - 6,
        end: b.end(id),
        name: "target",
    },
});
// AwaitExpression
BUILD[57] = (b, id) => ({
    type: "AwaitExpression",
    start: b.start(id),
    end: b.end(id),
    argument: b.child(id, 0),
});
// YieldExpression
BUILD[58] = (b, id) => ({
    type: "YieldExpression",
    start: b.start(id),
    end: b.end(id),
    delegate: b.field(id, 1) === 1,
    argument: b.optional(id, 0),
});
// ClassDeclaration
BUILD[59] = (b, id) => ({
    type: "ClassDeclaration",
    start: (b.field(id, 0) !== NO_NODE ? (b.source.startsWith("export", b.skip((b.endOfChild(id, 0) ?? b.start(id)))) ? b.skipWord(b.skipWord(b.skip((b.endOfChild(id, 0) ?? b.start(id))), "export"), "default") : b.start(id)) : b.start(id)),
    end: b.end(id),
    decorators: (b.field(id, 0) !== NO_NODE ? b.optional(id, 0) : []),
    id: b.optional(id, 1),
    superClass: b.optional(id, 2),
    body: {
        type: "ClassBody",
        start: b.find((b.endOfChild(id, 2) ?? b.endOfChild(id, 1) ?? b.endOfChild(id, 0) ?? b.start(id)), "{"),
        end: b.end(id),
        body: b.list(id, 3),
    },
});
// ClassExpression
BUILD[60] = (b, id) => ({
    type: "ClassExpression",
    start: b.start(id),
    end: b.end(id),
    decorators: (b.field(id, 0) !== NO_NODE ? b.optional(id, 0) : []),
    id: b.optional(id, 1),
    superClass: b.optional(id, 2),
    body: {
        type: "ClassBody",
        start: b.find((b.endOfChild(id, 2) ?? b.endOfChild(id, 1) ?? b.endOfChild(id, 0) ?? b.start(id)), "{"),
        end: b.end(id),
        body: b.list(id, 3),
    },
});
// MethodDefinition
BUILD[61] = (b, id) => ({
    type: "MethodDefinition",
    start: b.start(id),
    end: b.end(id),
    decorators: (b.field(id, 0) !== NO_NODE ? b.optional(id, 0) : []),
    key: b.child(id, 1),
    value: b.child(id, 2),
    kind: ENUMS.MethodKind[b.field(id, 3)],
    computed: (b.field(id, 4) & 2) !== 0,
    static: (b.field(id, 4) & 1) !== 0,
});
// PropertyDefinition
BUILD[62] = (b, id) => ((b.field(id, 3) & 4) !== 0 ? {
    type: "AccessorProperty",
    start: b.start(id),
    end: b.end(id),
    decorators: (b.field(id, 0) !== NO_NODE ? b.optional(id, 0) : []),
    key: b.child(id, 1),
    value: b.optional(id, 2),
    computed: (b.field(id, 3) & 2) !== 0,
    static: (b.field(id, 3) & 1) !== 0,
} : {
    type: "PropertyDefinition",
    start: b.start(id),
    end: b.end(id),
    decorators: (b.field(id, 0) !== NO_NODE ? b.optional(id, 0) : []),
    key: b.child(id, 1),
    value: b.optional(id, 2),
    computed: (b.field(id, 3) & 2) !== 0,
    static: (b.field(id, 3) & 1) !== 0,
});
// Super
BUILD[63] = (b, id) => ({
    type: "Super",
    start: b.start(id),
    end: b.end(id),
});
// StaticBlock
BUILD[64] = (b, id) => ({
    type: "StaticBlock",
    start: b.start(id),
    end: b.end(id),
    body: b.list(id, 0),
});
// PrivateIdentifier
BUILD[65] = (b, id) => ({
    type: "PrivateIdentifier",
    start: b.start(id),
    end: b.end(id),
    name: b.text(id, 0),
});
// TemplateLiteral
BUILD[66] = (b, id) => ({
    type: "TemplateLiteral",
    start: b.start(id),
    end: b.end(id),
    quasis: b.list(id, 0),
    expressions: b.list(id, 2),
});
// TemplateElement
BUILD[67] = (b, id) => ({
    type: "TemplateElement",
    start: b.start(id),
    end: b.end(id),
    value: {
        raw: b.text(id, 0),
        cooked: b.optionalText(id, 3),
    },
    tail: b.source.startsWith("`", b.end(id)),
});
// TaggedTemplateExpression
BUILD[68] = (b, id) => ({
    type: "TaggedTemplateExpression",
    start: b.start(id),
    end: b.end(id),
    tag: b.child(id, 0),
    quasi: b.child(id, 1),
});
// RegExpLiteral
BUILD[69] = (b, id) => ({
    type: "Literal",
    start: b.start(id),
    end: b.end(id),
    value: regExp(b.text(id, 0), letters(FLAGS.RegExpFlags, b.field(id, 3))),
    raw: b.raw(id),
    regex: {
        pattern: b.text(id, 0),
        flags: letters(FLAGS.RegExpFlags, b.field(id, 3)),
    },
});
// BigIntLiteral
BUILD[70] = (b, id) => ({
    type: "Literal",
    start: b.start(id),
    end: b.end(id),
    value: BigInt(b.text(id, 0)),
    raw: b.raw(id),
    bigint: BigInt(b.text(id, 0)).toString(),
});
// ChainExpression
BUILD[71] = (b, id) => ({
    type: "ChainExpression",
    start: b.start(id),
    end: b.end(id),
    expression: b.child(id, 0),
});
// ImportExpression
BUILD[72] = (b, id) => ({
    type: "ImportExpression",
    start: b.start(id),
    end: b.end(id),
    source: b.child(id, 1),
    options: b.optional(id, 2),
    phase: ((b.field(id, 0) === 1 || b.field(id, 0) === 4) ? null : ENUMS.ImportPhase[b.field(id, 0)]),
});
// ImportMeta
BUILD[73] = (b, id) => ({
    type: "MetaProperty",
    start: b.start(id),
    end: b.end(id),
    meta: {
        type: "Identifier",
        start: b.start(id),
        end: b.start(id) + 6,
        name: "import",
    },
    property: {
        type: "Identifier",
        start: b.end(id) - 4,
        end: b.end(id),
        name: "meta",
    },
});
// ImportDeclaration
BUILD[74] = (b, id) => ({
    type: "ImportDeclaration",
    start: b.start(id),
    end: b.end(id),
    specifiers: b.list(id, 1),
    source: b.child(id, 3),
    attributes: (b.field(id, 4) !== NO_NODE ? b.optional(id, 4) : []),
    phase: ((b.field(id, 0) === 1 || b.field(id, 0) === 4) ? null : ENUMS.ImportPhase[b.field(id, 0)]),
});
// ImportSpecifier
BUILD[75] = (b, id) => ({
    type: "ImportSpecifier",
    start: b.start(id),
    end: b.end(id),
    imported: (b.field(id, 0) === b.field(id, 1) ? { ...b.child(id, 0) } : b.child(id, 0)),
    local: b.child(id, 1),
});
// ImportDefaultSpecifier
BUILD[76] = (b, id) => ({
    type: "ImportDefaultSpecifier",
    start: b.start(id),
    end: b.end(id),
    local: b.child(id, 0),
});
// ImportNamespaceSpecifier
BUILD[77] = (b, id) => ({
    type: "ImportNamespaceSpecifier",
    start: b.start(id),
    end: b.end(id),
    local: b.child(id, 0),
});
// WithClause
BUILD[78] = (b, id) => b.list(id, 0);
// ImportAttribute
BUILD[79] = (b, id) => ({
    type: "ImportAttribute",
    start: b.start(id),
    end: b.end(id),
    key: b.child(id, 0),
    value: b.child(id, 1),
});
// ExportNamedDeclaration
BUILD[80] = (b, id) => {
    const declarationId = b.field(id, 0);
    return {
        type: "ExportNamedDeclaration",
        start: (b.source.startsWith("@", b.start(id)) ? b.skip((b.endOfChild(declarationId, 0) ?? b.start(declarationId))) : b.start(id)),
        end: b.end(id),
        declaration: b.optional(id, 0),
        specifiers: b.list(id, 1),
        source: b.optional(id, 3),
        attributes: (b.field(id, 4) !== NO_NODE ? b.optional(id, 4) : []),
    };
};
// ExportDefaultDeclaration
BUILD[81] = (b, id) => {
    const declarationId = b.field(id, 0);
    return {
        type: "ExportDefaultDeclaration",
        start: (b.source.startsWith("@", b.start(id)) ? b.skip((b.endOfChild(declarationId, 0) ?? b.start(declarationId))) : b.start(id)),
        end: b.end(id),
        declaration: b.child(id, 0),
    };
};
// ExportAllDeclaration
BUILD[82] = (b, id) => ({
    type: "ExportAllDeclaration",
    start: b.start(id),
    end: b.end(id),
    exported: b.optional(id, 0),
    source: b.child(id, 1),
    attributes: (b.field(id, 2) !== NO_NODE ? b.optional(id, 2) : []),
});
// ExportSpecifier
BUILD[83] = (b, id) => ({
    type: "ExportSpecifier",
    start: b.start(id),
    end: b.end(id),
    local: b.child(id, 0),
    exported: (b.field(id, 0) === b.field(id, 1) ? { ...b.child(id, 1) } : b.child(id, 1)),
});
// DecoratorList
BUILD[85] = (b, id) => b.list(id, 0);
// Decorator
BUILD[86] = (b, id) => ({
    type: "Decorator",
    start: b.start(id),
    end: b.end(id),
    expression: b.child(id, 0),
});
// JsxElement
BUILD[133] = (b, id) => ({
    type: "JSXElement",
    start: b.start(id),
    end: b.end(id),
    openingElement: b.child(id, 0),
    children: b.list(id, 1),
    closingElement: b.optional(id, 3),
});
// JsxOpeningElement
BUILD[134] = (b, id) => ({
    type: "JSXOpeningElement",
    start: b.start(id),
    end: b.end(id),
    name: b.as(JSX_NAME, b.field(id, 0)),
    attributes: b.list(id, 3),
    selfClosing: b.field(id, 5) === 1,
});
// JsxClosingElement
BUILD[135] = (b, id) => ({
    type: "JSXClosingElement",
    start: b.start(id),
    end: b.end(id),
    name: b.as(JSX_NAME, b.field(id, 0)),
});
// JsxFragment
BUILD[136] = (b, id) => ({
    type: "JSXFragment",
    start: b.start(id),
    end: b.end(id),
    openingFragment: {
        type: "JSXOpeningFragment",
        start: b.start(id),
        end: b.find(b.start(id), ">") + 1,
    },
    children: b.list(id, 0),
    closingFragment: {
        type: "JSXClosingFragment",
        start: (b.field(id, 1) !== 0 ? (b.endOfList(id, 0) ?? b.start(id)) : b.find(b.start(id), ">") + 1),
        end: b.end(id),
    },
});
// JsxAttribute
BUILD[137] = (b, id) => ({
    type: "JSXAttribute",
    start: b.start(id),
    end: b.end(id),
    name: b.child(id, 0),
    value: b.optional(id, 1),
});
// JsxSpreadAttribute
BUILD[138] = (b, id) => ({
    type: "JSXSpreadAttribute",
    start: b.start(id),
    end: b.end(id),
    argument: b.child(id, 0),
});
// JsxExpressionContainer
BUILD[139] = (b, id) => ({
    type: "JSXExpressionContainer",
    start: b.start(id),
    end: b.end(id),
    expression: (b.field(id, 0) !== NO_NODE ? b.optional(id, 0) : {
        type: "JSXEmptyExpression",
        start: b.start(id) + 1,
        end: b.end(id) - 1,
    }),
});
// JsxSpreadChild
BUILD[140] = (b, id) => ({
    type: "JSXSpreadChild",
    start: b.start(id),
    end: b.end(id),
    expression: b.child(id, 0),
});
// JsxText
BUILD[141] = (b, id) => ({
    type: "JSXText",
    start: b.start(id),
    end: b.end(id),
    value: b.text(id, 0),
    raw: b.raw(id),
});
// JsxIdentifier
BUILD[142] = (b, id) => ({
    type: "JSXIdentifier",
    start: b.start(id),
    end: b.end(id),
    name: b.text(id, 0),
});
// JsxNamespacedName
BUILD[143] = (b, id) => ({
    type: "JSXNamespacedName",
    start: b.start(id),
    end: b.end(id),
    namespace: b.child(id, 0),
    name: b.child(id, 1),
});
const BUILD_TS = BUILD.slice();
// FunctionDeclaration
BUILD_TS[2] = (b, id) => {
    const returnTypeId = b.signature(id, 5, 8, 0, 1);
    const typeParametersId = b.signature(id, 5, 4, 8, 1);
    return ((b.field(id, 5) & 32) !== 0 ? {
        type: "TSDeclareFunction",
        start: b.start(id),
        end: b.end(id),
        id: b.optional(id, 0),
        generator: (b.field(id, 5) & 2) !== 0,
        async: (b.field(id, 5) & 1) !== 0,
        params: b.bindings(id, 1),
        body: null,
        expression: false,
        declare: (b.field(id, 5) & 16) !== 0,
        typeParameters: b.nodeOrNull(typeParametersId),
        returnType: (returnTypeId !== NO_NODE ? {
            type: "TSTypeAnnotation",
            start: b.find((b.endOfList(id, 1) ?? b.endOfNode(typeParametersId) ?? b.endOfChild(id, 0) ?? b.start(id)), ":"),
            end: (b.endOfNode(returnTypeId) ?? b.start(id)),
            typeAnnotation: b.nodeOrNull(returnTypeId),
        } : null),
    } : {
        type: "FunctionDeclaration",
        start: b.start(id),
        end: b.end(id),
        id: b.optional(id, 0),
        generator: (b.field(id, 5) & 2) !== 0,
        async: (b.field(id, 5) & 1) !== 0,
        params: b.bindings(id, 1),
        body: {
            type: "BlockStatement",
            start: b.find((b.endOfNode(returnTypeId) ?? b.endOfList(id, 1) ?? b.endOfNode(typeParametersId) ?? b.endOfChild(id, 0) ?? b.start(id)), "{"),
            end: b.end(id),
            body: b.statements(id, 3),
        },
        expression: false,
        declare: (b.field(id, 5) & 16) !== 0,
        typeParameters: b.nodeOrNull(typeParametersId),
        returnType: (returnTypeId !== NO_NODE ? {
            type: "TSTypeAnnotation",
            start: b.find((b.endOfList(id, 1) ?? b.endOfNode(typeParametersId) ?? b.endOfChild(id, 0) ?? b.start(id)), ":"),
            end: (b.endOfNode(returnTypeId) ?? b.start(id)),
            typeAnnotation: b.nodeOrNull(returnTypeId),
        } : null),
    });
};
// Identifier
BUILD_TS[3] = (b, id) => ({
    type: "Identifier",
    start: b.start(id),
    end: b.end(id),
    name: b.text(id, 0),
    decorators: [],
    optional: false,
    typeAnnotation: null,
});
// VariableDeclaration
BUILD_TS[5] = (b, id) => ({
    type: "VariableDeclaration",
    start: b.start(id),
    end: b.end(id),
    kind: ENUMS.VariableKind[b.field(id, 0)],
    declarations: b.list(id, 1),
    declare: b.field(id, 3) === 1,
});
// VariableDeclarator
BUILD_TS[17] = (b, id) => {
    const bindingId = b.field(id, 0);
    return {
        type: "VariableDeclarator",
        start: b.start(id),
        end: b.end(id),
        id: b.binding(b.field(id, 0)),
        init: b.optional(id, 1),
        definite: (b.tag(bindingId) === 99 /* AnnotatedBinding */ && (b.field(bindingId, 2) & 2) !== 0),
    };
};
// CallExpression
BUILD_TS[20] = (b, id) => {
    const calleeId = b.field(id, 0);
    return {
        type: "CallExpression",
        start: b.start(id),
        end: b.end(id),
        callee: ((b.field(id, 3) === 1 && (b.tag(calleeId) === 127 /* ExpressionWithTypeArguments */ && b.source.startsWith("<", b.skip(b.end(b.field(calleeId, 0)))))) ? b.child(id, 0) : (b.tag(calleeId) === 127 /* ExpressionWithTypeArguments */ ? b.child(calleeId, 0) : b.child(id, 0))),
        arguments: b.list(id, 1),
        optional: b.field(id, 3) === 1,
        typeArguments: ((b.field(id, 3) === 1 && (b.tag(calleeId) === 127 /* ExpressionWithTypeArguments */ && b.source.startsWith("<", b.skip(b.end(b.field(calleeId, 0)))))) ? null : (b.tag(calleeId) === 127 /* ExpressionWithTypeArguments */ ? (b.field(calleeId, 2) !== 0 ? {
            type: "TSTypeParameterInstantiation",
            start: b.find(b.end(b.field(calleeId, 0)), "<"),
            end: b.end(calleeId),
            params: b.list(calleeId, 1),
        } : null) : null)),
    };
};
// ExpressionStatement
BUILD_TS[21] = (b, id) => ({
    type: "ExpressionStatement",
    start: b.start(id),
    end: b.end(id),
    expression: b.child(id, 0),
    directive: null,
});
// CatchClause
BUILD_TS[38] = (b, id) => {
    const paramId = b.field(id, 0);
    return {
        type: "CatchClause",
        start: b.start(id),
        end: b.end(id),
        param: (paramId === NO_NODE ? null : b.binding(paramId)),
        body: b.child(id, 1),
    };
};
// FunctionExpression
BUILD_TS[43] = (b, id) => {
    const returnTypeId = b.signature(id, 5, 8, 0, 1);
    const typeParametersId = b.signature(id, 5, 4, 8, 1);
    return ((b.field(id, 5) & 32) !== 0 ? {
        type: "TSEmptyBodyFunctionExpression",
        start: b.start(id),
        end: b.end(id),
        id: b.optional(id, 0),
        generator: (b.field(id, 5) & 2) !== 0,
        async: (b.field(id, 5) & 1) !== 0,
        params: b.bindings(id, 1),
        body: null,
        expression: false,
        declare: (b.field(id, 5) & 16) !== 0,
        typeParameters: b.nodeOrNull(typeParametersId),
        returnType: (returnTypeId !== NO_NODE ? {
            type: "TSTypeAnnotation",
            start: b.find((b.endOfList(id, 1) ?? b.endOfNode(typeParametersId) ?? b.endOfChild(id, 0) ?? b.start(id)), ":"),
            end: (b.endOfNode(returnTypeId) ?? b.start(id)),
            typeAnnotation: b.nodeOrNull(returnTypeId),
        } : null),
    } : {
        type: "FunctionExpression",
        start: b.start(id),
        end: b.end(id),
        id: b.optional(id, 0),
        generator: (b.field(id, 5) & 2) !== 0,
        async: (b.field(id, 5) & 1) !== 0,
        params: b.bindings(id, 1),
        body: {
            type: "BlockStatement",
            start: b.find((b.endOfNode(returnTypeId) ?? b.endOfList(id, 1) ?? b.endOfNode(typeParametersId) ?? b.endOfChild(id, 0) ?? b.start(id)), "{"),
            end: b.end(id),
            body: b.statements(id, 3),
        },
        expression: false,
        declare: (b.field(id, 5) & 16) !== 0,
        typeParameters: b.nodeOrNull(typeParametersId),
        returnType: (returnTypeId !== NO_NODE ? {
            type: "TSTypeAnnotation",
            start: b.find((b.endOfList(id, 1) ?? b.endOfNode(typeParametersId) ?? b.endOfChild(id, 0) ?? b.start(id)), ":"),
            end: (b.endOfNode(returnTypeId) ?? b.start(id)),
            typeAnnotation: b.nodeOrNull(returnTypeId),
        } : null),
    });
};
// ArrowFunctionExpression
BUILD_TS[44] = (b, id) => {
    const bodyId = b.field(id, 2);
    const returnTypeId = b.signature(id, 3, 8, 0, 0);
    const typeParametersId = b.signature(id, 3, 4, 8, 0);
    return {
        type: "ArrowFunctionExpression",
        start: b.start(id),
        end: b.end(id),
        id: null,
        generator: false,
        async: (b.field(id, 3) & 1) !== 0,
        params: b.bindings(id, 0),
        body: (b.tag(bodyId) === 23 /* BlockStatement */ ? {
            type: "BlockStatement",
            start: b.start(bodyId),
            end: b.end(bodyId),
            body: b.statements(bodyId, 0),
        } : b.child(id, 2)),
        expression: (b.tag(bodyId) === 23 /* BlockStatement */ ? false : true),
        typeParameters: b.nodeOrNull(typeParametersId),
        returnType: (returnTypeId !== NO_NODE ? {
            type: "TSTypeAnnotation",
            start: b.find((b.endOfList(id, 0) ?? b.endOfNode(typeParametersId) ?? b.start(id)), ":"),
            end: (b.endOfNode(returnTypeId) ?? b.start(id)),
            typeAnnotation: b.nodeOrNull(returnTypeId),
        } : null),
    };
};
// Property
BUILD_TS[47] = (b, id) => ({
    type: "Property",
    start: b.start(id),
    end: b.end(id),
    kind: ((b.field(id, 2) === 4 || b.field(id, 2) === 5) ? ENUMS.PropertyKind[b.field(id, 2)] : "init"),
    key: (b.field(id, 2) === 2 ? b.copy(b.field(id, 0)) : b.child(id, 0)),
    value: b.child(id, 1),
    method: b.field(id, 2) === 3,
    shorthand: b.field(id, 2) === 2,
    computed: b.field(id, 3) === 1,
    optional: false,
});
// ArrayPattern
BUILD_TS[50] = (b, id) => ({
    type: "ArrayPattern",
    start: b.start(id),
    end: b.end(id),
    elements: targets(b.list(id, 0)),
    decorators: [],
    optional: false,
    typeAnnotation: null,
});
// ObjectPattern
BUILD_TS[51] = (b, id) => ({
    type: "ObjectPattern",
    start: b.start(id),
    end: b.end(id),
    properties: targets(b.list(id, 0)),
    decorators: [],
    optional: false,
    typeAnnotation: null,
});
// AssignmentPattern
BUILD_TS[52] = (b, id) => ({
    type: "AssignmentPattern",
    start: b.start(id),
    end: b.end(id),
    left: b.binding(b.field(id, 0)),
    right: b.child(id, 1),
    decorators: [],
    optional: false,
    typeAnnotation: null,
});
// RestElement
BUILD_TS[53] = (b, id) => {
    const argumentId = b.field(id, 0);
    return {
        type: "RestElement",
        start: b.start(id),
        end: b.end(id),
        argument: (b.tag(argumentId) === 99 /* AnnotatedBinding */ ? b.child(argumentId, 0) : target(b.child(id, 0))),
        decorators: [],
        optional: false,
        typeAnnotation: (b.tag(argumentId) === 99 /* AnnotatedBinding */ ? (b.field(argumentId, 1) !== NO_NODE ? {
            type: "TSTypeAnnotation",
            start: b.find(b.end(b.field(argumentId, 0)), ":"),
            end: (b.endOfChild(argumentId, 1) ?? b.start(argumentId)),
            typeAnnotation: b.optional(argumentId, 1),
        } : null) : null),
        value: null,
    };
};
// NewExpression
BUILD_TS[55] = (b, id) => {
    const calleeId = b.field(id, 0);
    return {
        type: "NewExpression",
        start: b.start(id),
        end: b.end(id),
        callee: (b.tag(calleeId) === 127 /* ExpressionWithTypeArguments */ ? b.child(calleeId, 0) : b.child(id, 0)),
        arguments: b.list(id, 1),
        typeArguments: (b.tag(calleeId) === 127 /* ExpressionWithTypeArguments */ ? (b.field(calleeId, 2) !== 0 ? {
            type: "TSTypeParameterInstantiation",
            start: b.find(b.end(b.field(calleeId, 0)), "<"),
            end: b.end(calleeId),
            params: b.list(calleeId, 1),
        } : null) : null),
    };
};
// NewTarget
BUILD_TS[56] = (b, id) => ({
    type: "MetaProperty",
    start: b.start(id),
    end: b.end(id),
    meta: {
        type: "Identifier",
        start: b.start(id),
        end: b.start(id) + 3,
        name: "new",
        decorators: [],
        optional: false,
        typeAnnotation: null,
    },
    property: {
        type: "Identifier",
        start: b.end(id) - 6,
        end: b.end(id),
        name: "target",
        decorators: [],
        optional: false,
        typeAnnotation: null,
    },
});
// ClassDeclaration
BUILD_TS[59] = (b, id) => {
    const implementsId = b.signature(id, 5, 2, 0, 3);
    const superClassId = b.field(id, 2);
    const typeParametersId = b.signature(id, 5, 1, 2, 3);
    return {
        type: "ClassDeclaration",
        start: (b.field(id, 0) !== NO_NODE ? (b.source.startsWith("export", b.skip((b.endOfChild(id, 0) ?? b.start(id)))) ? b.skipWord(b.skipWord(b.skip((b.endOfChild(id, 0) ?? b.start(id))), "export"), "default") : b.start(id)) : b.start(id)),
        end: b.end(id),
        decorators: (b.field(id, 0) !== NO_NODE ? b.optional(id, 0) : []),
        id: b.optional(id, 1),
        superClass: ((superClassId !== NO_NODE && b.tag(superClassId) === 127 /* ExpressionWithTypeArguments */) ? b.child(superClassId, 0) : b.optional(id, 2)),
        body: {
            type: "ClassBody",
            start: b.find((b.endOfNode(implementsId) ?? b.endOfChild(id, 2) ?? b.endOfNode(typeParametersId) ?? b.endOfChild(id, 1) ?? b.endOfChild(id, 0) ?? b.start(id)), "{"),
            end: b.end(id),
            body: b.list(id, 3),
        },
        typeParameters: b.nodeOrNull(typeParametersId),
        superTypeArguments: ((superClassId !== NO_NODE && b.tag(superClassId) === 127 /* ExpressionWithTypeArguments */) ? (b.field(superClassId, 2) !== 0 ? {
            type: "TSTypeParameterInstantiation",
            start: b.find(b.end(b.field(superClassId, 0)), "<"),
            end: b.end(superClassId),
            params: b.list(superClassId, 1),
        } : null) : null),
        implements: (implementsId !== NO_NODE ? b.listAs(IMPLEMENTS, implementsId, 0) : []),
        abstract: (b.field(id, 5) & 4) !== 0,
        declare: (b.field(id, 5) & 8) !== 0,
    };
};
// ClassExpression
BUILD_TS[60] = (b, id) => {
    const implementsId = b.signature(id, 5, 2, 0, 3);
    const superClassId = b.field(id, 2);
    const typeParametersId = b.signature(id, 5, 1, 2, 3);
    return {
        type: "ClassExpression",
        start: b.start(id),
        end: b.end(id),
        decorators: (b.field(id, 0) !== NO_NODE ? b.optional(id, 0) : []),
        id: b.optional(id, 1),
        superClass: ((superClassId !== NO_NODE && b.tag(superClassId) === 127 /* ExpressionWithTypeArguments */) ? b.child(superClassId, 0) : b.optional(id, 2)),
        body: {
            type: "ClassBody",
            start: b.find((b.endOfNode(implementsId) ?? b.endOfChild(id, 2) ?? b.endOfNode(typeParametersId) ?? b.endOfChild(id, 1) ?? b.endOfChild(id, 0) ?? b.start(id)), "{"),
            end: b.end(id),
            body: b.list(id, 3),
        },
        typeParameters: b.nodeOrNull(typeParametersId),
        superTypeArguments: ((superClassId !== NO_NODE && b.tag(superClassId) === 127 /* ExpressionWithTypeArguments */) ? (b.field(superClassId, 2) !== 0 ? {
            type: "TSTypeParameterInstantiation",
            start: b.find(b.end(b.field(superClassId, 0)), "<"),
            end: b.end(superClassId),
            params: b.list(superClassId, 1),
        } : null) : null),
        implements: (implementsId !== NO_NODE ? b.listAs(IMPLEMENTS, implementsId, 0) : []),
        abstract: (b.field(id, 5) & 4) !== 0,
        declare: (b.field(id, 5) & 8) !== 0,
    };
};
// MethodDefinition
BUILD_TS[61] = (b, id) => ((b.field(id, 4) & 256) !== 0 ? {
    type: "TSAbstractMethodDefinition",
    start: b.start(id),
    end: b.end(id),
    decorators: (b.field(id, 0) !== NO_NODE ? b.optional(id, 0) : []),
    key: b.child(id, 1),
    value: b.child(id, 2),
    kind: ENUMS.MethodKind[b.field(id, 3)],
    computed: (b.field(id, 4) & 2) !== 0,
    static: (b.field(id, 4) & 1) !== 0,
    override: (b.field(id, 4) & 128) !== 0,
    optional: (b.field(id, 4) & 1024) !== 0,
    accessibility: ((b.field(id, 4) & 8) !== 0 ? "public" : ((b.field(id, 4) & 16) !== 0 ? "protected" : ((b.field(id, 4) & 32) !== 0 ? "private" : null))),
} : {
    type: "MethodDefinition",
    start: b.start(id),
    end: b.end(id),
    decorators: (b.field(id, 0) !== NO_NODE ? b.optional(id, 0) : []),
    key: b.child(id, 1),
    value: b.child(id, 2),
    kind: ENUMS.MethodKind[b.field(id, 3)],
    computed: (b.field(id, 4) & 2) !== 0,
    static: (b.field(id, 4) & 1) !== 0,
    override: (b.field(id, 4) & 128) !== 0,
    optional: (b.field(id, 4) & 1024) !== 0,
    accessibility: ((b.field(id, 4) & 8) !== 0 ? "public" : ((b.field(id, 4) & 16) !== 0 ? "protected" : ((b.field(id, 4) & 32) !== 0 ? "private" : null))),
});
// PropertyDefinition
BUILD_TS[62] = (b, id) => {
    const keyId = b.field(id, 1);
    return ((b.field(id, 3) & 4) !== 0 ? ((b.field(id, 3) & 256) !== 0 ? {
        type: "TSAbstractAccessorProperty",
        start: b.start(id),
        end: b.end(id),
        decorators: (b.field(id, 0) !== NO_NODE ? b.optional(id, 0) : []),
        key: (b.tag(keyId) === 99 /* AnnotatedBinding */ ? b.child(keyId, 0) : b.child(id, 1)),
        value: b.optional(id, 2),
        computed: (b.field(id, 3) & 2) !== 0,
        static: (b.field(id, 3) & 1) !== 0,
        typeAnnotation: (b.tag(keyId) === 99 /* AnnotatedBinding */ ? (b.field(keyId, 1) !== NO_NODE ? {
            type: "TSTypeAnnotation",
            start: b.find(b.end(b.field(keyId, 0)), ":"),
            end: (b.endOfChild(keyId, 1) ?? b.start(keyId)),
            typeAnnotation: b.optional(keyId, 1),
        } : null) : null),
        optional: (b.tag(keyId) === 99 /* AnnotatedBinding */ && (b.field(keyId, 2) & 1) !== 0),
        definite: (b.tag(keyId) === 99 /* AnnotatedBinding */ && (b.field(keyId, 2) & 2) !== 0),
        declare: (b.field(id, 3) & 512) !== 0,
        override: (b.field(id, 3) & 128) !== 0,
        readonly: (b.field(id, 3) & 64) !== 0,
        accessibility: ((b.field(id, 3) & 8) !== 0 ? "public" : ((b.field(id, 3) & 16) !== 0 ? "protected" : ((b.field(id, 3) & 32) !== 0 ? "private" : null))),
    } : {
        type: "AccessorProperty",
        start: b.start(id),
        end: b.end(id),
        decorators: (b.field(id, 0) !== NO_NODE ? b.optional(id, 0) : []),
        key: (b.tag(keyId) === 99 /* AnnotatedBinding */ ? b.child(keyId, 0) : b.child(id, 1)),
        value: b.optional(id, 2),
        computed: (b.field(id, 3) & 2) !== 0,
        static: (b.field(id, 3) & 1) !== 0,
        typeAnnotation: (b.tag(keyId) === 99 /* AnnotatedBinding */ ? (b.field(keyId, 1) !== NO_NODE ? {
            type: "TSTypeAnnotation",
            start: b.find(b.end(b.field(keyId, 0)), ":"),
            end: (b.endOfChild(keyId, 1) ?? b.start(keyId)),
            typeAnnotation: b.optional(keyId, 1),
        } : null) : null),
        optional: (b.tag(keyId) === 99 /* AnnotatedBinding */ && (b.field(keyId, 2) & 1) !== 0),
        definite: (b.tag(keyId) === 99 /* AnnotatedBinding */ && (b.field(keyId, 2) & 2) !== 0),
        declare: (b.field(id, 3) & 512) !== 0,
        override: (b.field(id, 3) & 128) !== 0,
        readonly: (b.field(id, 3) & 64) !== 0,
        accessibility: ((b.field(id, 3) & 8) !== 0 ? "public" : ((b.field(id, 3) & 16) !== 0 ? "protected" : ((b.field(id, 3) & 32) !== 0 ? "private" : null))),
    }) : ((b.field(id, 3) & 256) !== 0 ? {
        type: "TSAbstractPropertyDefinition",
        start: b.start(id),
        end: b.end(id),
        decorators: (b.field(id, 0) !== NO_NODE ? b.optional(id, 0) : []),
        key: (b.tag(keyId) === 99 /* AnnotatedBinding */ ? b.child(keyId, 0) : b.child(id, 1)),
        value: b.optional(id, 2),
        computed: (b.field(id, 3) & 2) !== 0,
        static: (b.field(id, 3) & 1) !== 0,
        typeAnnotation: (b.tag(keyId) === 99 /* AnnotatedBinding */ ? (b.field(keyId, 1) !== NO_NODE ? {
            type: "TSTypeAnnotation",
            start: b.find(b.end(b.field(keyId, 0)), ":"),
            end: (b.endOfChild(keyId, 1) ?? b.start(keyId)),
            typeAnnotation: b.optional(keyId, 1),
        } : null) : null),
        optional: (b.tag(keyId) === 99 /* AnnotatedBinding */ && (b.field(keyId, 2) & 1) !== 0),
        definite: (b.tag(keyId) === 99 /* AnnotatedBinding */ && (b.field(keyId, 2) & 2) !== 0),
        declare: (b.field(id, 3) & 512) !== 0,
        override: (b.field(id, 3) & 128) !== 0,
        readonly: (b.field(id, 3) & 64) !== 0,
        accessibility: ((b.field(id, 3) & 8) !== 0 ? "public" : ((b.field(id, 3) & 16) !== 0 ? "protected" : ((b.field(id, 3) & 32) !== 0 ? "private" : null))),
    } : {
        type: "PropertyDefinition",
        start: b.start(id),
        end: b.end(id),
        decorators: (b.field(id, 0) !== NO_NODE ? b.optional(id, 0) : []),
        key: (b.tag(keyId) === 99 /* AnnotatedBinding */ ? b.child(keyId, 0) : b.child(id, 1)),
        value: b.optional(id, 2),
        computed: (b.field(id, 3) & 2) !== 0,
        static: (b.field(id, 3) & 1) !== 0,
        typeAnnotation: (b.tag(keyId) === 99 /* AnnotatedBinding */ ? (b.field(keyId, 1) !== NO_NODE ? {
            type: "TSTypeAnnotation",
            start: b.find(b.end(b.field(keyId, 0)), ":"),
            end: (b.endOfChild(keyId, 1) ?? b.start(keyId)),
            typeAnnotation: b.optional(keyId, 1),
        } : null) : null),
        optional: (b.tag(keyId) === 99 /* AnnotatedBinding */ && (b.field(keyId, 2) & 1) !== 0),
        definite: (b.tag(keyId) === 99 /* AnnotatedBinding */ && (b.field(keyId, 2) & 2) !== 0),
        declare: (b.field(id, 3) & 512) !== 0,
        override: (b.field(id, 3) & 128) !== 0,
        readonly: (b.field(id, 3) & 64) !== 0,
        accessibility: ((b.field(id, 3) & 8) !== 0 ? "public" : ((b.field(id, 3) & 16) !== 0 ? "protected" : ((b.field(id, 3) & 32) !== 0 ? "private" : null))),
    }));
};
// TemplateElement
BUILD_TS[67] = (b, id) => ({
    type: "TemplateElement",
    start: b.start(id) - 1,
    end: (b.source.startsWith("`", b.end(id)) ? b.end(id) + 1 : b.end(id) + 2),
    value: {
        raw: b.text(id, 0),
        cooked: b.optionalText(id, 3),
    },
    tail: b.source.startsWith("`", b.end(id)),
});
// TaggedTemplateExpression
BUILD_TS[68] = (b, id) => {
    const tagId = b.field(id, 0);
    return {
        type: "TaggedTemplateExpression",
        start: b.start(id),
        end: b.end(id),
        tag: (b.tag(tagId) === 127 /* ExpressionWithTypeArguments */ ? b.child(tagId, 0) : b.child(id, 0)),
        quasi: b.child(id, 1),
        typeArguments: (b.tag(tagId) === 127 /* ExpressionWithTypeArguments */ ? (b.field(tagId, 2) !== 0 ? {
            type: "TSTypeParameterInstantiation",
            start: b.find(b.end(b.field(tagId, 0)), "<"),
            end: b.end(tagId),
            params: b.list(tagId, 1),
        } : null) : null),
    };
};
// ChainExpression
BUILD_TS[71] = (b, id) => {
    const expressionId = b.field(id, 0);
    return (b.tag(expressionId) === 127 /* ExpressionWithTypeArguments */ ? {
        type: "TSInstantiationExpression",
        start: b.start(expressionId),
        end: b.end(expressionId),
        expression: {
            type: "ChainExpression",
            start: b.start(expressionId),
            end: b.end(b.field(expressionId, 0)),
            expression: b.child(expressionId, 0),
        },
        typeArguments: (b.field(expressionId, 2) !== 0 ? {
            type: "TSTypeParameterInstantiation",
            start: b.find(b.end(b.field(expressionId, 0)), "<"),
            end: b.end(expressionId),
            params: b.list(expressionId, 1),
        } : null),
    } : {
        type: "ChainExpression",
        start: b.start(id),
        end: b.end(id),
        expression: b.child(id, 0),
    });
};
// ImportMeta
BUILD_TS[73] = (b, id) => ({
    type: "MetaProperty",
    start: b.start(id),
    end: b.end(id),
    meta: {
        type: "Identifier",
        start: b.start(id),
        end: b.start(id) + 6,
        name: "import",
        decorators: [],
        optional: false,
        typeAnnotation: null,
    },
    property: {
        type: "Identifier",
        start: b.end(id) - 4,
        end: b.end(id),
        name: "meta",
        decorators: [],
        optional: false,
        typeAnnotation: null,
    },
});
// ImportDeclaration
BUILD_TS[74] = (b, id) => ({
    type: "ImportDeclaration",
    start: b.start(id),
    end: b.end(id),
    specifiers: b.list(id, 1),
    source: b.child(id, 3),
    attributes: (b.field(id, 4) !== NO_NODE ? b.optional(id, 4) : []),
    phase: ((b.field(id, 0) === 1 || b.field(id, 0) === 4) ? null : ENUMS.ImportPhase[b.field(id, 0)]),
    importKind: (b.field(id, 0) === 4 ? "type" : "value"),
});
// ImportSpecifier
BUILD_TS[75] = (b, id) => ({
    type: "ImportSpecifier",
    start: b.start(id),
    end: b.end(id),
    imported: (b.field(id, 0) === b.field(id, 1) ? b.copy(b.field(id, 0)) : b.child(id, 0)),
    local: b.child(id, 1),
    importKind: (b.field(id, 2) === 1 ? "type" : "value"),
});
// ExportNamedDeclaration
BUILD_TS[80] = (b, id) => {
    const declarationId = b.field(id, 0);
    return {
        type: "ExportNamedDeclaration",
        start: (b.source.startsWith("@", b.start(id)) ? b.skip((b.endOfChild(declarationId, 0) ?? b.start(declarationId))) : b.start(id)),
        end: b.end(id),
        declaration: b.optional(id, 0),
        specifiers: b.list(id, 1),
        source: b.optional(id, 3),
        attributes: (b.field(id, 4) !== NO_NODE ? b.optional(id, 4) : []),
        exportKind: ((b.field(id, 5) === 1 || (declarationId !== NO_NODE && b.tag(declarationId) === 13 /* InterfaceDeclaration */) || (declarationId !== NO_NODE && b.tag(declarationId) === 100 /* TypeAliasDeclaration */) || ((declarationId !== NO_NODE && b.tag(declarationId) === 5 /* VariableDeclaration */) && b.field(declarationId, 3) === 1) || ((declarationId !== NO_NODE && b.tag(declarationId) === 2 /* FunctionDeclaration */) && (b.field(declarationId, 5) & 16) !== 0) || ((declarationId !== NO_NODE && b.tag(declarationId) === 59 /* ClassDeclaration */) && (b.field(declarationId, 5) & 8) !== 0) || ((declarationId !== NO_NODE && b.tag(declarationId) === 101 /* EnumDeclaration */) && b.field(declarationId, 4) === 1) || ((declarationId !== NO_NODE && b.tag(declarationId) === 103 /* ModuleDeclaration */) && b.field(declarationId, 4) === 1)) ? "type" : "value"),
    };
};
// ExportDefaultDeclaration
BUILD_TS[81] = (b, id) => {
    const declarationId = b.field(id, 0);
    return {
        type: "ExportDefaultDeclaration",
        start: (b.source.startsWith("@", b.start(id)) ? b.skip((b.endOfChild(declarationId, 0) ?? b.start(declarationId))) : b.start(id)),
        end: b.end(id),
        declaration: b.child(id, 0),
        exportKind: "value",
    };
};
// ExportAllDeclaration
BUILD_TS[82] = (b, id) => ({
    type: "ExportAllDeclaration",
    start: b.start(id),
    end: b.end(id),
    exported: b.optional(id, 0),
    source: b.child(id, 1),
    attributes: (b.field(id, 2) !== NO_NODE ? b.optional(id, 2) : []),
    exportKind: (b.field(id, 3) === 1 ? "type" : "value"),
});
// ExportSpecifier
BUILD_TS[83] = (b, id) => ({
    type: "ExportSpecifier",
    start: b.start(id),
    end: b.end(id),
    local: b.child(id, 0),
    exported: (b.field(id, 0) === b.field(id, 1) ? b.copy(b.field(id, 1)) : b.child(id, 1)),
    exportKind: (b.field(id, 2) === 1 ? "type" : "value"),
});
// JsxOpeningElement
BUILD_TS[134] = (b, id) => ({
    type: "JSXOpeningElement",
    start: b.start(id),
    end: b.end(id),
    name: b.as(JSX_NAME, b.field(id, 0)),
    attributes: b.list(id, 3),
    selfClosing: b.field(id, 5) === 1,
    typeArguments: (b.field(id, 2) !== 0 ? {
        type: "TSTypeParameterInstantiation",
        start: b.find(b.end(b.field(id, 0)), "<"),
        end: b.find((b.endOfList(id, 1) ?? b.start(id)), ">") + 1,
        params: b.list(id, 1),
    } : null),
});
// InterfaceDeclaration
BUILD_TS[13] = (b, id) => {
    const extendsId = b.field(id, 2);
    return {
        type: "TSInterfaceDeclaration",
        start: b.start(id),
        end: b.end(id),
        id: b.child(id, 0),
        typeParameters: b.optional(id, 1),
        extends: (b.field(id, 2) !== NO_NODE ? b.listAs(INTERFACE_EXTENDS, extendsId, 0) : []),
        body: {
            type: "TSInterfaceBody",
            start: b.find((b.endOfChild(id, 2) ?? b.endOfChild(id, 1) ?? b.end(b.field(id, 0))), "{"),
            end: b.end(id),
            body: b.list(id, 3),
        },
        declare: b.field(id, 5) === 1,
    };
};
// PropertySignature
BUILD_TS[14] = (b, id) => ({
    type: "TSPropertySignature",
    start: b.start(id),
    end: b.end(id),
    computed: (b.field(id, 2) & 4) !== 0,
    optional: (b.field(id, 2) & 1) !== 0,
    readonly: (b.field(id, 2) & 2) !== 0,
    key: b.child(id, 0),
    typeAnnotation: (b.field(id, 1) !== NO_NODE ? {
        type: "TSTypeAnnotation",
        start: b.find(b.end(b.field(id, 0)), ":"),
        end: (b.endOfChild(id, 1) ?? b.start(id)),
        typeAnnotation: b.optional(id, 1),
    } : null),
    accessibility: null,
    static: false,
});
// KeywordType
BUILD_TS[15] = (b, id) => ({ type: KEYWORD_TYPE[b.field(id, 0)], start: b.start(id), end: b.end(id) });
// NonNullExpression
BUILD_TS[84] = (b, id) => ({
    type: "TSNonNullExpression",
    start: b.start(id),
    end: b.end(id),
    expression: b.child(id, 0),
});
// TypeReference
BUILD_TS[87] = (b, id) => ({
    type: "TSTypeReference",
    start: b.start(id),
    end: b.end(id),
    typeName: b.child(id, 0),
    typeArguments: (b.field(id, 2) !== 0 ? {
        type: "TSTypeParameterInstantiation",
        start: b.find(b.end(b.field(id, 0)), "<"),
        end: b.end(id),
        params: b.list(id, 1),
    } : null),
});
// QualifiedName
BUILD_TS[88] = (b, id) => ({
    type: "TSQualifiedName",
    start: b.start(id),
    end: b.end(id),
    left: b.child(id, 0),
    right: b.child(id, 1),
});
// ThisType
BUILD_TS[89] = (b, id) => ({
    type: "TSThisType",
    start: b.start(id),
    end: b.end(id),
});
// LiteralType
BUILD_TS[90] = (b, id) => {
    const literalId = b.field(id, 0);
    return (b.tag(literalId) === 9 /* NullLiteral */ ? {
        type: "TSNullKeyword",
        start: b.start(id),
        end: b.end(id),
    } : {
        type: "TSLiteralType",
        start: b.start(id),
        end: b.end(id),
        literal: b.child(id, 0),
    });
};
// ArrayType
BUILD_TS[91] = (b, id) => ({
    type: "TSArrayType",
    start: b.start(id),
    end: b.end(id),
    elementType: b.child(id, 0),
});
// TupleType
BUILD_TS[92] = (b, id) => ({
    type: "TSTupleType",
    start: b.start(id),
    end: b.end(id),
    elementTypes: b.list(id, 0),
});
// NamedTupleMember
BUILD_TS[93] = (b, id) => (b.field(id, 3) === 1 ? {
    type: "TSRestType",
    start: b.start(id),
    end: b.end(id),
    typeAnnotation: {
        type: "TSNamedTupleMember",
        start: b.start(b.field(id, 0)),
        end: b.end(id),
        label: b.child(id, 0),
        elementType: b.child(id, 1),
        optional: b.field(id, 2) === 1,
    },
} : {
    type: "TSNamedTupleMember",
    start: b.start(id),
    end: b.end(id),
    label: b.child(id, 0),
    elementType: b.child(id, 1),
    optional: b.field(id, 2) === 1,
});
// OptionalType
BUILD_TS[94] = (b, id) => ({
    type: "TSOptionalType",
    start: b.start(id),
    end: b.end(id),
    typeAnnotation: b.child(id, 0),
});
// RestType
BUILD_TS[95] = (b, id) => ({
    type: "TSRestType",
    start: b.start(id),
    end: b.end(id),
    typeAnnotation: b.child(id, 0),
});
// UnionType
BUILD_TS[96] = (b, id) => ({
    type: "TSUnionType",
    start: b.start(id),
    end: b.end(id),
    types: b.list(id, 0),
});
// IntersectionType
BUILD_TS[97] = (b, id) => ({
    type: "TSIntersectionType",
    start: b.start(id),
    end: b.end(id),
    types: b.list(id, 0),
});
// ParenthesizedType
BUILD_TS[98] = (b, id) => ({
    type: "TSParenthesizedType",
    start: b.start(id),
    end: b.end(id),
    typeAnnotation: b.child(id, 0),
});
// AnnotatedBinding
BUILD_TS[99] = (b, id) => null;
// TypeAliasDeclaration
BUILD_TS[100] = (b, id) => ({
    type: "TSTypeAliasDeclaration",
    start: b.start(id),
    end: b.end(id),
    id: b.child(id, 0),
    typeParameters: b.optional(id, 1),
    typeAnnotation: b.child(id, 2),
    declare: b.field(id, 3) === 1,
});
// EnumDeclaration
BUILD_TS[101] = (b, id) => ({
    type: "TSEnumDeclaration",
    start: b.start(id),
    end: b.end(id),
    id: b.child(id, 0),
    body: {
        type: "TSEnumBody",
        start: b.find(b.end(b.field(id, 0)), "{"),
        end: b.end(id),
        members: b.list(id, 1),
    },
    const: b.field(id, 3) === 1,
    declare: b.field(id, 4) === 1,
});
// EnumMember
BUILD_TS[102] = (b, id) => ({
    type: "TSEnumMember",
    start: b.start(id),
    end: b.end(id),
    id: b.child(id, 0),
    initializer: b.optional(id, 1),
    computed: b.field(id, 2) === 1,
});
// ModuleDeclaration
BUILD_TS[103] = (b, id) => {
    const attributesId = b.field(id, 1);
    const nameId = b.field(id, 0);
    return (b.tag(nameId) === 4 /* StringLiteral */ ? (b.field(id, 2) !== NO_NODE ? {
        type: "TSModuleDeclaration",
        start: b.start(id),
        end: b.end(id),
        id: b.child(id, 0),
        body: b.optional(id, 2),
        kind: ENUMS.ModuleKeyword[b.field(id, 3)],
        declare: b.field(id, 4) === 1,
        global: false,
        attributes: (b.field(id, 1) !== NO_NODE ? b.listAs(MODULE_ATTRIBUTE, attributesId, 0) : []),
    } : {
        type: "TSModuleDeclaration",
        start: b.start(id),
        end: b.end(id),
        id: b.child(id, 0),
        kind: ENUMS.ModuleKeyword[b.field(id, 3)],
        declare: b.field(id, 4) === 1,
        global: false,
        attributes: (b.field(id, 1) !== NO_NODE ? b.listAs(MODULE_ATTRIBUTE, attributesId, 0) : []),
    }) : {
        type: "TSModuleDeclaration",
        start: b.start(id),
        end: b.end(id),
        id: b.moduleName(id, 0, 2, b.field(id, 3) === 3),
        body: b.moduleBody(id, 0, 2, b.field(id, 3) === 3),
        kind: ENUMS.ModuleKeyword[b.field(id, 3)],
        declare: b.field(id, 4) === 1,
        global: b.field(id, 3) === 3,
    });
};
// ModuleBlock
BUILD_TS[104] = (b, id) => ({
    type: "TSModuleBlock",
    start: b.start(id),
    end: b.end(id),
    body: b.statements(id, 0),
});
// TypeParameterList
BUILD_TS[105] = (b, id) => ({
    type: "TSTypeParameterDeclaration",
    start: b.start(id),
    end: b.end(id),
    params: b.list(id, 0),
});
// TypeParameter
BUILD_TS[106] = (b, id) => ({
    type: "TSTypeParameter",
    start: b.start(id),
    end: b.end(id),
    name: b.child(id, 0),
    constraint: b.optional(id, 1),
    default: b.optional(id, 2),
    in: (b.field(id, 3) & 2) !== 0,
    out: (b.field(id, 3) & 4) !== 0,
    const: (b.field(id, 3) & 1) !== 0,
});
// ImportEqualsDeclaration
BUILD_TS[107] = (b, id) => ({
    type: "TSImportEqualsDeclaration",
    start: b.start(id),
    end: b.end(id),
    id: b.child(id, 0),
    moduleReference: b.child(id, 1),
    importKind: (b.field(id, 2) === 1 ? "type" : "value"),
});
// ExternalModuleReference
BUILD_TS[108] = (b, id) => ({
    type: "TSExternalModuleReference",
    start: b.start(id),
    end: b.end(id),
    expression: b.child(id, 0),
});
// ExportAssignment
BUILD_TS[109] = (b, id) => ({
    type: "TSExportAssignment",
    start: b.start(id),
    end: b.end(id),
    expression: b.child(id, 0),
});
// MethodSignature
BUILD_TS[110] = (b, id) => {
    const returnTypeId = b.signature(id, 5, 8, 0, 1);
    const typeParametersId = b.signature(id, 5, 4, 8, 1);
    return {
        type: "TSMethodSignature",
        start: b.start(id),
        end: b.end(id),
        typeParameters: b.nodeOrNull(typeParametersId),
        params: b.bindings(id, 1),
        returnType: (returnTypeId !== NO_NODE ? {
            type: "TSTypeAnnotation",
            start: b.find((b.endOfList(id, 1) ?? b.endOfNode(typeParametersId) ?? b.end(b.field(id, 0))), ":"),
            end: (b.endOfNode(returnTypeId) ?? b.start(id)),
            typeAnnotation: b.nodeOrNull(returnTypeId),
        } : null),
        key: b.child(id, 0),
        computed: (b.field(id, 4) & 4) !== 0,
        optional: (b.field(id, 4) & 1) !== 0,
        kind: ENUMS.MethodKind[b.field(id, 3)],
        readonly: false,
        accessibility: null,
        static: false,
    };
};
// CallSignature
BUILD_TS[111] = (b, id) => {
    const returnTypeId = b.signature(id, 2, 8, 0, 0);
    const typeParametersId = b.signature(id, 2, 4, 8, 0);
    return {
        type: "TSCallSignatureDeclaration",
        start: b.start(id),
        end: b.end(id),
        typeParameters: b.nodeOrNull(typeParametersId),
        params: b.bindings(id, 0),
        returnType: (returnTypeId !== NO_NODE ? {
            type: "TSTypeAnnotation",
            start: b.find((b.endOfList(id, 0) ?? b.endOfNode(typeParametersId) ?? b.start(id)), ":"),
            end: (b.endOfNode(returnTypeId) ?? b.start(id)),
            typeAnnotation: b.nodeOrNull(returnTypeId),
        } : null),
    };
};
// ConstructSignature
BUILD_TS[112] = (b, id) => {
    const returnTypeId = b.signature(id, 2, 8, 0, 0);
    const typeParametersId = b.signature(id, 2, 4, 8, 0);
    return {
        type: "TSConstructSignatureDeclaration",
        start: b.start(id),
        end: b.end(id),
        typeParameters: b.nodeOrNull(typeParametersId),
        params: b.bindings(id, 0),
        returnType: (returnTypeId !== NO_NODE ? {
            type: "TSTypeAnnotation",
            start: b.find((b.endOfList(id, 0) ?? b.endOfNode(typeParametersId) ?? b.start(id)), ":"),
            end: (b.endOfNode(returnTypeId) ?? b.start(id)),
            typeAnnotation: b.nodeOrNull(returnTypeId),
        } : null),
    };
};
// IndexSignature
BUILD_TS[113] = (b, id) => ({
    type: "TSIndexSignature",
    start: b.start(id),
    end: b.end(id),
    parameters: [b.binding(b.field(id, 0))],
    typeAnnotation: (b.field(id, 1) !== NO_NODE ? {
        type: "TSTypeAnnotation",
        start: b.find(b.end(b.field(id, 0)), ":"),
        end: (b.endOfChild(id, 1) ?? b.start(id)),
        typeAnnotation: b.optional(id, 1),
    } : null),
    readonly: (b.field(id, 2) & 2) !== 0,
    static: (b.field(id, 2) & 8) !== 0,
    accessibility: ((b.field(id, 2) & 16) !== 0 ? "public" : ((b.field(id, 2) & 32) !== 0 ? "protected" : ((b.field(id, 2) & 64) !== 0 ? "private" : null))),
});
// TypeLiteral
BUILD_TS[114] = (b, id) => ({
    type: "TSTypeLiteral",
    start: b.start(id),
    end: b.end(id),
    members: b.list(id, 0),
});
// HeritageClause
BUILD_TS[115] = (b, id) => null;
// FunctionType
BUILD_TS[116] = (b, id) => {
    const returnTypeId = b.signature(id, 2, 8, 0, 0);
    const typeParametersId = b.signature(id, 2, 4, 8, 0);
    return {
        type: "TSFunctionType",
        start: b.start(id),
        end: b.end(id),
        typeParameters: b.nodeOrNull(typeParametersId),
        params: b.bindings(id, 0),
        returnType: (returnTypeId !== NO_NODE ? {
            type: "TSTypeAnnotation",
            start: b.find((b.endOfList(id, 0) ?? b.endOfNode(typeParametersId) ?? b.start(id)), "="),
            end: (b.endOfNode(returnTypeId) ?? b.start(id)),
            typeAnnotation: b.nodeOrNull(returnTypeId),
        } : null),
    };
};
// ConstructorType
BUILD_TS[117] = (b, id) => {
    const returnTypeId = b.signature(id, 2, 8, 0, 0);
    const typeParametersId = b.signature(id, 2, 4, 8, 0);
    return {
        type: "TSConstructorType",
        start: b.start(id),
        end: b.end(id),
        typeParameters: b.nodeOrNull(typeParametersId),
        params: b.bindings(id, 0),
        returnType: (returnTypeId !== NO_NODE ? {
            type: "TSTypeAnnotation",
            start: b.find((b.endOfList(id, 0) ?? b.endOfNode(typeParametersId) ?? b.start(id)), "="),
            end: (b.endOfNode(returnTypeId) ?? b.start(id)),
            typeAnnotation: b.nodeOrNull(returnTypeId),
        } : null),
        abstract: b.field(id, 3) === 1,
    };
};
// TypeOperator
BUILD_TS[118] = (b, id) => ({
    type: "TSTypeOperator",
    start: b.start(id),
    end: b.end(id),
    operator: ENUMS.TypeOperatorKind[b.field(id, 0)],
    typeAnnotation: b.child(id, 1),
});
// InferType
BUILD_TS[119] = (b, id) => ({
    type: "TSInferType",
    start: b.start(id),
    end: b.end(id),
    typeParameter: b.child(id, 0),
});
// IndexedAccessType
BUILD_TS[120] = (b, id) => ({
    type: "TSIndexedAccessType",
    start: b.start(id),
    end: b.end(id),
    objectType: b.child(id, 0),
    indexType: b.child(id, 1),
});
// ConditionalType
BUILD_TS[121] = (b, id) => ({
    type: "TSConditionalType",
    start: b.start(id),
    end: b.end(id),
    checkType: b.child(id, 0),
    extendsType: b.child(id, 1),
    trueType: b.child(id, 2),
    falseType: b.child(id, 3),
});
// MappedType
BUILD_TS[122] = (b, id) => {
    const typeParameterId = b.field(id, 0);
    return {
        type: "TSMappedType",
        start: b.start(id),
        end: b.end(id),
        key: b.child(typeParameterId, 0),
        constraint: b.optional(typeParameterId, 1),
        nameType: b.optional(id, 1),
        typeAnnotation: b.optional(id, 2),
        optional: (b.field(id, 4) === 0 ? false : (b.field(id, 4) === 1 ? true : ENUMS.MappedTypeModifier[b.field(id, 4)])),
        readonly: (b.field(id, 3) === 0 ? null : (b.field(id, 3) === 1 ? true : ENUMS.MappedTypeModifier[b.field(id, 3)])),
    };
};
// TypeQuery
BUILD_TS[123] = (b, id) => ({
    type: "TSTypeQuery",
    start: b.start(id),
    end: b.end(id),
    exprName: b.as(QUERY_NAME, b.field(id, 0)),
    typeArguments: (b.field(id, 2) !== 0 ? {
        type: "TSTypeParameterInstantiation",
        start: b.find(b.end(b.field(id, 0)), "<"),
        end: b.end(id),
        params: b.list(id, 1),
    } : null),
});
// ImportType
BUILD_TS[124] = (b, id) => {
    const argumentId = b.field(id, 0);
    const attributesId = b.field(id, 1);
    return (b.field(id, 5) === 1 ? {
        type: "TSTypeQuery",
        start: b.start(id),
        end: b.end(id),
        exprName: {
            type: "TSImportType",
            start: b.skip(b.start(id) + 6),
            end: b.end(id),
            source: (b.tag(argumentId) === 90 /* LiteralType */ ? b.child(argumentId, 0) : b.child(id, 0)),
            options: (b.field(id, 1) !== NO_NODE ? {
                type: "ObjectExpression",
                start: b.find(b.end(b.field(id, 0)), "{"),
                end: b.find((b.endOfChild(id, 1) ?? b.start(id)), "}") + 1,
                properties: [{
                    type: "Property",
                    start: b.start(attributesId),
                    end: b.end(attributesId),
                    kind: "init",
                    key: {
                        type: "Identifier",
                        start: b.start(attributesId),
                        end: b.start(attributesId) + 4,
                        name: "with",
                        decorators: [],
                        optional: false,
                        typeAnnotation: null,
                    },
                    value: {
                        type: "ObjectExpression",
                        start: b.find(b.start(attributesId), "{"),
                        end: b.end(attributesId),
                        properties: b.listAs(IMPORT_TYPE_ATTRIBUTE, attributesId, 0),
                    },
                    method: false,
                    shorthand: false,
                    computed: false,
                    optional: false,
                }],
            } : null),
            qualifier: b.optional(id, 2),
            typeArguments: (b.field(id, 4) !== 0 ? {
                type: "TSTypeParameterInstantiation",
                start: b.find((b.endOfChild(id, 2) ?? b.endOfChild(id, 1) ?? b.end(b.field(id, 0))), "<"),
                end: b.end(id),
                params: b.list(id, 3),
            } : null),
        },
        typeArguments: null,
    } : {
        type: "TSImportType",
        start: b.start(id),
        end: b.end(id),
        source: (b.tag(argumentId) === 90 /* LiteralType */ ? b.child(argumentId, 0) : b.child(id, 0)),
        options: (b.field(id, 1) !== NO_NODE ? {
            type: "ObjectExpression",
            start: b.find(b.end(b.field(id, 0)), "{"),
            end: b.find((b.endOfChild(id, 1) ?? b.start(id)), "}") + 1,
            properties: [{
                type: "Property",
                start: b.start(attributesId),
                end: b.end(attributesId),
                kind: "init",
                key: {
                    type: "Identifier",
                    start: b.start(attributesId),
                    end: b.start(attributesId) + 4,
                    name: "with",
                    decorators: [],
                    optional: false,
                    typeAnnotation: null,
                },
                value: {
                    type: "ObjectExpression",
                    start: b.find(b.start(attributesId), "{"),
                    end: b.end(attributesId),
                    properties: b.listAs(IMPORT_TYPE_ATTRIBUTE, attributesId, 0),
                },
                method: false,
                shorthand: false,
                computed: false,
                optional: false,
            }],
        } : null),
        qualifier: b.optional(id, 2),
        typeArguments: (b.field(id, 4) !== 0 ? {
            type: "TSTypeParameterInstantiation",
            start: b.find((b.endOfChild(id, 2) ?? b.endOfChild(id, 1) ?? b.end(b.field(id, 0))), "<"),
            end: b.end(id),
            params: b.list(id, 3),
        } : null),
    });
};
// TemplateLiteralType
BUILD_TS[125] = (b, id) => ({
    type: "TSTemplateLiteralType",
    start: b.start(id),
    end: b.end(id),
    quasis: b.list(id, 0),
    types: b.list(id, 2),
});
// TypePredicate
BUILD_TS[126] = (b, id) => ({
    type: "TSTypePredicate",
    start: b.start(id),
    end: b.end(id),
    parameterName: b.child(id, 0),
    asserts: b.field(id, 2) === 1,
    typeAnnotation: (b.field(id, 1) !== NO_NODE ? {
        type: "TSTypeAnnotation",
        start: b.start(b.field(id, 1)),
        end: (b.endOfChild(id, 1) ?? b.start(id)),
        typeAnnotation: b.optional(id, 1),
    } : null),
});
// ExpressionWithTypeArguments
BUILD_TS[127] = (b, id) => ({
    type: "TSInstantiationExpression",
    start: b.start(id),
    end: b.end(id),
    expression: b.child(id, 0),
    typeArguments: (b.field(id, 2) !== 0 ? {
        type: "TSTypeParameterInstantiation",
        start: b.find(b.end(b.field(id, 0)), "<"),
        end: b.end(id),
        params: b.list(id, 1),
    } : null),
});
// ModifiedParameter
BUILD_TS[128] = (b, id) => null;
// AsExpression
BUILD_TS[129] = (b, id) => ({
    type: "TSAsExpression",
    start: b.start(id),
    end: b.end(id),
    expression: b.child(id, 0),
    typeAnnotation: b.child(id, 1),
});
// SatisfiesExpression
BUILD_TS[130] = (b, id) => ({
    type: "TSSatisfiesExpression",
    start: b.start(id),
    end: b.end(id),
    expression: b.child(id, 0),
    typeAnnotation: b.child(id, 1),
});
// TypeAssertion
BUILD_TS[131] = (b, id) => ({
    type: "TSTypeAssertion",
    start: b.start(id),
    end: b.end(id),
    expression: b.child(id, 1),
    typeAnnotation: b.child(id, 0),
});
// NamespaceExportDeclaration
BUILD_TS[132] = (b, id) => ({
    type: "TSNamespaceExportDeclaration",
    start: b.start(id),
    end: b.end(id),
    id: b.child(id, 0),
});
const BINDING = [];
// ThisExpression
BINDING[54] = (b, id) => ({
    type: "Identifier",
    start: b.start(id),
    end: b.end(id),
    name: "this",
    decorators: [],
    optional: false,
    typeAnnotation: null,
});
// AnnotatedBinding
BINDING[99] = (b, id) => Object.assign(b.binding(b.field(id, 0)), {
    start: b.start(id),
    end: b.end(id),
    optional: (b.field(id, 2) & 1) !== 0,
    typeAnnotation: (b.field(id, 1) !== NO_NODE ? {
        type: "TSTypeAnnotation",
        start: b.find(b.end(b.field(id, 0)), ":"),
        end: (b.endOfChild(id, 1) ?? b.start(id)),
        typeAnnotation: b.optional(id, 1),
    } : null),
});
// ModifiedParameter
BINDING[128] = (b, id) => {
    const parameterId = b.field(id, 1);
    return (((b.field(id, 2) & 8) !== 0 || (b.field(id, 2) & 16) !== 0 || (b.field(id, 2) & 32) !== 0 || (b.field(id, 2) & 64) !== 0 || (b.field(id, 2) & 128) !== 0) ? {
        type: "TSParameterProperty",
        start: b.start(id),
        end: b.end(id),
        accessibility: ((b.field(id, 2) & 8) !== 0 ? "public" : ((b.field(id, 2) & 16) !== 0 ? "protected" : ((b.field(id, 2) & 32) !== 0 ? "private" : null))),
        decorators: (b.field(id, 0) !== NO_NODE ? b.optional(id, 0) : []),
        override: (b.field(id, 2) & 128) !== 0,
        parameter: b.binding(b.field(id, 1)),
        readonly: (b.field(id, 2) & 64) !== 0,
        static: false,
    } : Object.assign(b.binding(b.field(id, 1)), {
        start: (b.tag(parameterId) === 53 /* RestElement */ ? b.start(id) : b.start(b.field(id, 1))),
        end: b.end(id),
        decorators: (b.field(id, 0) !== NO_NODE ? b.optional(id, 0) : []),
    }));
};
const JSX_NAME = [];
// Identifier
JSX_NAME[3] = (b, id) => ({
    type: "JSXIdentifier",
    start: b.start(id),
    end: b.end(id),
    name: b.text(id, 0),
});
// StaticMemberExpression
JSX_NAME[18] = (b, id) => ({
    type: "JSXMemberExpression",
    start: b.start(id),
    end: b.end(id),
    object: b.as(JSX_NAME, b.field(id, 0)),
    property: b.as(JSX_NAME, b.field(id, 1)),
});
// ThisExpression
JSX_NAME[54] = (b, id) => ({
    type: "JSXIdentifier",
    start: b.start(id),
    end: b.end(id),
    name: "this",
});
const QUERY_NAME = [];
// QualifiedName
QUERY_NAME[88] = (b, id) => ({
    type: "TSQualifiedName",
    start: b.start(id),
    end: b.end(id),
    left: b.as(QUERY_NAME, b.field(id, 0)),
    right: b.child(id, 1),
});
// Identifier
QUERY_NAME[3] = (b, id) => (b.text(id, 0) === "this" ? {
    type: "ThisExpression",
    start: b.start(id),
    end: b.end(id),
} : {
    type: "Identifier",
    start: b.start(id),
    end: b.end(id),
    name: b.text(id, 0),
    decorators: [],
    optional: false,
    typeAnnotation: null,
});
const IMPLEMENTS = [];
// TypeReference
IMPLEMENTS[87] = (b, id) => ({
    type: "TSClassImplements",
    start: b.start(id),
    end: b.end(id),
    expression: b.as(HERITAGE_NAME, b.field(id, 0)),
    typeArguments: (b.field(id, 2) !== 0 ? {
        type: "TSTypeParameterInstantiation",
        start: b.find(b.end(b.field(id, 0)), "<"),
        end: b.end(id),
        params: b.list(id, 1),
    } : null),
});
// ExpressionWithTypeArguments
IMPLEMENTS[127] = (b, id) => ({
    type: "TSClassImplements",
    start: b.start(id),
    end: b.end(id),
    expression: b.child(id, 0),
    typeArguments: (b.field(id, 2) !== 0 ? {
        type: "TSTypeParameterInstantiation",
        start: b.find(b.end(b.field(id, 0)), "<"),
        end: b.end(id),
        params: b.list(id, 1),
    } : null),
});
IMPLEMENTS[0] = (b, id) => ({
    type: "TSClassImplements",
    start: b.start(id),
    end: b.end(id),
    expression: b.node(id),
    typeArguments: null,
});
const INTERFACE_EXTENDS = [];
// TypeReference
INTERFACE_EXTENDS[87] = (b, id) => ({
    type: "TSInterfaceHeritage",
    start: b.start(id),
    end: b.end(id),
    expression: b.as(HERITAGE_NAME, b.field(id, 0)),
    typeArguments: (b.field(id, 2) !== 0 ? {
        type: "TSTypeParameterInstantiation",
        start: b.find(b.end(b.field(id, 0)), "<"),
        end: b.end(id),
        params: b.list(id, 1),
    } : null),
});
// ExpressionWithTypeArguments
INTERFACE_EXTENDS[127] = (b, id) => ({
    type: "TSInterfaceHeritage",
    start: b.start(id),
    end: b.end(id),
    expression: b.child(id, 0),
    typeArguments: (b.field(id, 2) !== 0 ? {
        type: "TSTypeParameterInstantiation",
        start: b.find(b.end(b.field(id, 0)), "<"),
        end: b.end(id),
        params: b.list(id, 1),
    } : null),
});
INTERFACE_EXTENDS[0] = (b, id) => ({
    type: "TSInterfaceHeritage",
    start: b.start(id),
    end: b.end(id),
    expression: b.node(id),
    typeArguments: null,
});
const HERITAGE_NAME = [];
// QualifiedName
HERITAGE_NAME[88] = (b, id) => ({
    type: "MemberExpression",
    start: b.start(id),
    end: b.end(id),
    object: b.as(HERITAGE_NAME, b.field(id, 0)),
    property: b.child(id, 1),
    computed: false,
    optional: false,
});
const IMPORT_TYPE_ATTRIBUTE = [];
// ImportAttribute
IMPORT_TYPE_ATTRIBUTE[79] = (b, id) => ({
    type: "Property",
    start: b.start(id),
    end: b.end(id),
    kind: "init",
    key: b.child(id, 0),
    value: b.child(id, 1),
    method: false,
    shorthand: false,
    computed: false,
    optional: false,
});
const MODULE_ATTRIBUTE = [];
// PropertySignature
MODULE_ATTRIBUTE[14] = (b, id) => {
    const tyId = b.field(id, 1);
    return {
        type: "ImportAttribute",
        start: b.start(id),
        end: (b.endOfChild(id, 1) ?? b.start(id)),
        key: b.child(id, 0),
        value: b.child(tyId, 0),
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
// END GENERATED

// 赋值目标外层的括号在 ESTree 中没有对应的节点；对象模式的各项是 Property，目标在其 `value` 中。
function target(node) {
    while (node !== null && node.type === "ParenthesizedExpression") node = node.expression;
    if (node !== null && node.type === "Property") node.value = target(node.value);
    return node;
}

// 可以很长的名称：表达式中的成员链与类型中的限定名。
function isDotted(node) {
    return node.type === "MemberExpression" || node.type === "TSQualifiedName";
}

function targets(list) {
    for (let i = 0; i < list.length; i++) list[i] = target(list[i]);
    return list;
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
class Builder extends WireReader {
    #nodes = [];
    #build;
    // `as` 正在由内向外重建的长名称中，刚建好的一段。
    #renamed = NO_NODE;

    constructor(bytes, source, build, sourceType) {
        super(bytes, source);
        this.source = source;
        this.sourceType = sourceType;
        this.#build = build;
    }

    build() {
        for (let id = 0; id < this.nodeCount; id++) {
            const build = this.#build[this.tag(id)];
            if (build === undefined)
                throw new Error(`ESTree output does not support ${this.shape(id).name} nodes yet`);
            this.#nodes.push(build(this, id));
        }
        return this.#nodes[this.root];
    }

    node(id) {
        return this.#nodes[id];
    }

    // 另建一个相同的对象，只用于没有子节点的名称。
    copy(id) {
        return this.#build[this.tag(id)](this, id);
    }

    nodeOrNull(id) {
        return id === NO_NODE ? null : this.#nodes[id];
    }

    child(id, at) {
        return this.#nodes[this.field(id, at)];
    }

    optional(id, at) {
        const child = this.field(id, at);
        return child === NO_NODE ? null : this.#nodes[child];
    }

    list(id, at) {
        const out = [];
        this.forEachInList(id, at, (child) => out.push(this.#nodes[child]));
        return out;
    }

    // TypeScript 的签名节点，没有时为 NO_NODE。它们紧挨在 `listAt` 处的列表之前：`bit` 标出该节点，`later`
    // 标出排在它与列表之间的那个节点。
    signature(id, flagsAt, bit, later, listAt) {
        const flags = this.field(id, flagsAt);
        if ((flags & bit) === 0) return NO_NODE;
        return this.extra(this.field(id, listAt) - ((flags & later) === 0 ? 1 : 2));
    }

    // 变量、参数等绑定，以及赋值目标。
    binding(id) {
        const build = BINDING[this.tag(id)];
        return build === undefined ? target(this.#nodes[id]) : build(this, id);
    }

    bindings(id, at) {
        const out = [];
        this.forEachInList(id, at, (child) => out.push(this.binding(child)));
        return out;
    }

    // 节点在特定位置上的形状，`shapes` 是生成段中的数组。`A.B.C` 可以很长，所以先沿 payload 字 0（成员访问的
    // `object`、限定名的 `left`）走到最左的名称，再由内向外重建：轮到外层时它的左侧已经建好，不会逐层递归。
    as(shapes, id) {
        const build = shapes[this.tag(id)] ?? shapes[0];
        if (build === undefined || id === this.#renamed) return this.#nodes[id];
        const outer = [];
        let part = id;
        while (shapes[this.tag(part)] !== undefined && isDotted(this.#nodes[part])) {
            outer.push(part);
            part = this.field(part, 0);
        }
        if (outer.length === 0) return build(this, id);
        this.#nodes[part] = this.as(shapes, part);
        while (outer.length > 0) {
            this.#renamed = part;
            part = outer.pop();
            this.#nodes[part] = shapes[this.tag(part)](this, part);
        }
        this.#renamed = NO_NODE;
        return this.#nodes[id];
    }

    listAs(shapes, id, at) {
        const out = [];
        this.forEachInList(id, at, (child) => out.push(this.as(shapes, child)));
        return out;
    }

    // `namespace A.B.C {}` 在 unos 中从外到内是 `A`、`B`、`C` 的声明，只有最外层输出。内层从自己的名称开始，
    // 最外层从关键字开始；`global {}` 的名称就是关键字，它没有内层。
    #isInnerModule(id, nameAt, isGlobal) {
        return !isGlobal && this.start(id) === this.start(this.field(id, nameAt));
    }

    #innerModule(id, bodyAt) {
        const body = this.field(id, bodyAt);
        return body !== NO_NODE && this.tag(body) === this.tag(id) ? body : NO_NODE;
    }

    moduleName(id, nameAt, bodyAt, isGlobal) {
        if (this.#isInnerModule(id, nameAt, isGlobal)) return null;
        let name = this.child(id, nameAt);
        while ((id = this.#innerModule(id, bodyAt)) !== NO_NODE) {
            const right = this.child(id, nameAt);
            name = { type: "TSQualifiedName", start: name.start, end: right.end, left: name, right };
        }
        return name;
    }

    moduleBody(id, nameAt, bodyAt, isGlobal) {
        if (this.#isInnerModule(id, nameAt, isGlobal)) return null;
        for (let inner = id; inner !== NO_NODE; inner = this.#innerModule(inner, bodyAt)) id = inner;
        return this.optional(id, bodyAt);
    }

    // 语句列表。开头连续的字符串字面量语句是指令（ES2026 §11.2.1），带括号的不是；`directive` 是引号内的
    // 原文。
    statements(id, at) {
        const list = this.list(id, at);
        for (const statement of list) {
            const { type, expression } = statement;
            if (type !== "ExpressionStatement" || typeof expression.value !== "string") break;
            statement.directive = this.source.slice(expression.start + 1, expression.end - 1);
        }
        return list;
    }

    optionalText(id, at) {
        return this.field(id, at) === ABSENT_TEXT ? null : this.text(id, at);
    }

    raw(id) {
        return this.source.slice(this.start(id), this.end(id));
    }

    hashbang() {
        const match = /^#!(.*)/.exec(this.source);
        if (match === null) return null;
        return { type: "Hashbang", start: 0, end: match[0].length, value: match[1] };
    }

    // 以下位置都是 UTF-16 偏移。

    endOfChild(id, at) {
        const child = this.field(id, at);
        return child === NO_NODE ? null : this.end(child);
    }

    endOfNode(id) {
        return id === NO_NODE ? null : this.end(id);
    }

    endOfList(id, at) {
        let last = null;
        this.forEachInList(id, at, (child) => (last = child));
        return last === null ? null : this.end(last);
    }

    // `at` 之后第一个 token 的起点。
    skip(at) {
        TRIVIA.lastIndex = at;
        // 匹配失败时 `lastIndex` 归零，所以要先记下位置。
        while (TRIVIA.test(this.source)) at = TRIVIA.lastIndex;
        return at;
    }

    skipWord(at, word) {
        return this.source.startsWith(word, at) ? this.skip(at + word.length) : at;
    }

    // `at` 之后第一个 `char`，不看注释；中间只有标点与关键字，可以逐字符查找。
    find(at, char) {
        while (this.source[(at = this.skip(at))] !== char) {
            if (at >= this.source.length) throw new Error(`missing ${char}`);
            at++;
        }
        return at;
    }
}

const LANGUAGES = { js: BUILD, jsx: BUILD, ts: BUILD_TS, tsx: BUILD_TS, dts: BUILD_TS };

/**
 * 创建 ESTree 的 `Program`。
 *
 * `start` 与 `end` 是 UTF-16 偏移；括号输出为 `ParenthesizedExpression` 与 `TSParenthesizedType`，赋值目标
 * 外层的除外；不含注释，见 `toComments`。TypeScript 的共用节点比 JavaScript 多一些字段，缺省的值为 `null`。
 *
 * @param {Uint8Array} bytes `Ast::to_wire_bytes()` 的输出
 * @param {string} source 解析时的源码
 * @param {{
 *   language: "js" | "jsx" | "ts" | "tsx" | "dts",
 *   sourceType: "script" | "module" | "commonjs",
 * }} options 解析时的选项，`"dts"` 是声明文件；ESTree 没有 CommonJS，`"commonjs"` 输出为 `"script"`
 */
export function toEstree(bytes, source, { language, sourceType }) {
    const build = Object.hasOwn(LANGUAGES, language) ? LANGUAGES[language] : undefined;
    if (build === undefined) throw new Error(`unknown language ${language}`);
    if (sourceType !== "script" && sourceType !== "module" && sourceType !== "commonjs")
        throw new Error(`unknown source type ${sourceType}`);
    const programType = sourceType === "module" ? "module" : "script";
    return new Builder(bytes, source, build, programType).build();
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
