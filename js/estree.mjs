// 由 `Ast::to_wire_bytes()` 的输出创建 ESTree 对象。目前支持 JavaScript 与 JSX。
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
    const body = b.field(id, 2);
    return {
        type: "ArrowFunctionExpression",
        start: b.start(id),
        end: b.end(id),
        id: null,
        generator: false,
        async: (b.field(id, 3) & 1) !== 0,
        params: b.list(id, 0),
        body: (b.tag(b.field(id, 2)) === 23 /* BlockStatement */ ? {
            type: "BlockStatement",
            start: b.start(body),
            end: b.end(body),
            body: b.statements(body, 0),
        } : b.child(id, 2)),
        expression: (b.tag(b.field(id, 2)) === 23 /* BlockStatement */ ? false : true),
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
    phase: (b.field(id, 0) === 1 ? null : ENUMS.ImportPhase[b.field(id, 0)]),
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
    phase: (b.field(id, 0) === 1 ? null : ENUMS.ImportPhase[b.field(id, 0)]),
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
    const declaration = b.field(id, 0);
    return {
        type: "ExportNamedDeclaration",
        start: (b.source.startsWith("@", b.start(id)) ? b.skip((b.endOfChild(declaration, 0) ?? b.start(declaration))) : b.start(id)),
        end: b.end(id),
        declaration: b.optional(id, 0),
        specifiers: b.list(id, 1),
        source: b.optional(id, 3),
        attributes: (b.field(id, 4) !== NO_NODE ? b.optional(id, 4) : []),
    };
};
// ExportDefaultDeclaration
BUILD[81] = (b, id) => {
    const declaration = b.field(id, 0);
    return {
        type: "ExportDefaultDeclaration",
        start: (b.source.startsWith("@", b.start(id)) ? b.skip((b.endOfChild(declaration, 0) ?? b.start(declaration))) : b.start(id)),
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
    name: b.jsxName(id, 0),
    attributes: b.list(id, 3),
    selfClosing: b.field(id, 5) === 1,
});
// JsxClosingElement
BUILD[135] = (b, id) => ({
    type: "JSXClosingElement",
    start: b.start(id),
    end: b.end(id),
    name: b.jsxName(id, 0),
});
// JsxFragment
BUILD[136] = (b, id) => ({
    type: "JSXFragment",
    start: b.start(id),
    end: b.end(id),
    openingFragment: {
        type: "JSXOpeningFragment",
        start: b.start(id),
        end: b.find((b.start(id)), ">") + 1,
    },
    children: b.list(id, 0),
    closingFragment: {
        type: "JSXClosingFragment",
        start: (b.field(id, 1) !== 0 ? (b.endOfList(id, 0) ?? b.start(id)) : b.find((b.start(id)), ">") + 1),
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
    object: b.jsxName(id, 0),
    property: b.jsxName(id, 1),
});
// ThisExpression
JSX_NAME[54] = (b, id) => ({
    type: "JSXIdentifier",
    start: b.start(id),
    end: b.end(id),
    name: "this",
});
// END GENERATED

// 赋值目标外层的括号在 ESTree 中没有对应的节点；对象模式的各项是 Property，目标在其 `value` 中。
function target(node) {
    while (node !== null && node.type === "ParenthesizedExpression") node = node.expression;
    if (node !== null && node.type === "Property") node.value = target(node.value);
    return node;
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

    constructor(bytes, source, sourceType) {
        super(bytes, source);
        this.source = source;
        this.sourceType = sourceType;
    }

    build() {
        for (let id = 0; id < this.nodeCount; id++) {
            const build = BUILD[this.tag(id)];
            if (build === undefined)
                throw new Error(`ESTree output does not support ${this.shape(id).name} nodes yet`);
            this.#nodes.push(build(this, id));
        }
        return this.#nodes[this.root];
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

    // JSX 标签名。表达式的节点改按 JSX_NAME 重建；`A.B.C` 可以很长，所以沿 `object`（payload 字 0）走到
    // 最左的名称，再按编号从小到大重建，轮到外层时它的各部分已经是 JSX 节点，不会逐层递归。
    jsxName(id, at) {
        const name = this.field(id, at);
        let part = name;
        while (this.#nodes[part].type === "MemberExpression") part = this.field(part, 0);
        for (; part <= name; part++) {
            const build = JSX_NAME[this.tag(part)];
            if (build !== undefined && !this.#nodes[part].type.startsWith("JSX"))
                this.#nodes[part] = build(this, part);
        }
        return this.#nodes[name];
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

/**
 * 创建 ESTree 的 `Program`。
 *
 * `start` 与 `end` 是 UTF-16 偏移；括号输出为 `ParenthesizedExpression`，赋值目标外层的除外；不含注释。
 *
 * @param {Uint8Array} bytes `Ast::to_wire_bytes()` 的输出
 * @param {string} source 解析时的源码
 * @param {{ language: "js" | "jsx", sourceType: "script" | "module" }} options 解析时的选项
 */
export function toEstree(bytes, source, { language, sourceType }) {
    if (language !== "js" && language !== "jsx")
        throw new Error(`ESTree output does not support ${language} yet`);
    if (sourceType !== "script" && sourceType !== "module")
        throw new Error(`unknown source type ${sourceType}`);
    return new Builder(bytes, source, sourceType).build();
}
