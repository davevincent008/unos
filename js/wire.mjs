// `Ast::to_wire_bytes()` 输出的读取器。只在二进制视图上按需取字段，不为节点创建对象。
//
// Mirrors `MAGIC` and `VERSION` in crates/unos-parser/src/wire. The tables between the GENERATED
// markers come from the node list in crates/unos-parser/src/nodes.rs; the Rust test
// `generated_javascript_tables_match_the_node_list` checks them, and running the tests with
// UNOS_BLESS=1 rewrites them. Do not edit that block by hand.
const MAGIC = [..."RYA1"].map((c) => c.charCodeAt(0));
const VERSION = 1;
// BEGIN GENERATED
// Display names by wire code for each operator or kind enum.
const ENUMS = Object.freeze({
    VariableKind: Object.freeze({
        1: "var",
        2: "let",
        3: "const",
        4: "using",
        5: "await using",
    }),
    BinaryOp: Object.freeze({
        1: "+",
        2: "*",
        3: "/",
        4: "**",
        5: "-",
        6: "%",
        7: "==",
        8: "!=",
        9: "===",
        10: "!==",
        11: "&",
        12: "^",
        13: "|",
        14: "&&",
        15: "||",
        16: "??",
        17: "in",
        18: "instanceof",
        19: "<",
        20: ">",
        21: "<=",
        22: ">=",
        23: "<<",
        24: ">>",
        25: ">>>",
    }),
    UnaryOp: Object.freeze({
        1: "+",
        2: "-",
        3: "!",
        4: "~",
        5: "typeof",
        6: "void",
        7: "delete",
    }),
    KeywordTypeKind: Object.freeze({
        1: "string",
        2: "number",
        3: "boolean",
        4: "any",
        5: "unknown",
        6: "bigint",
        7: "symbol",
        8: "undefined",
        9: "never",
        10: "object",
        11: "void",
        12: "intrinsic",
    }),
    UpdateOp: Object.freeze({
        1: "prefix ++",
        2: "postfix ++",
        3: "prefix --",
        4: "postfix --",
    }),
    AssignmentOp: Object.freeze({
        1: "=",
        2: "+=",
        3: "-=",
        4: "*=",
        5: "/=",
        6: "%=",
        7: "**=",
        8: "&=",
        9: "|=",
        10: "^=",
        11: "&&=",
        12: "||=",
        13: "??=",
        14: "<<=",
        15: ">>=",
        16: ">>>=",
    }),
    PropertyKind: Object.freeze({
        1: "init",
        2: "shorthand",
        3: "method",
        4: "get",
        5: "set",
    }),
    MethodKind: Object.freeze({
        1: "constructor",
        2: "method",
        3: "get",
        4: "set",
    }),
    ImportPhase: Object.freeze({
        1: "evaluation",
        2: "source",
        3: "defer",
        4: "type",
    }),
    ModuleKeyword: Object.freeze({
        1: "namespace",
        2: "module",
        3: "global",
    }),
    TypeOperatorKind: Object.freeze({
        1: "keyof",
        2: "unique",
        3: "readonly",
    }),
    MappedTypeModifier: Object.freeze({
        0: "none",
        1: "present",
        2: "+",
        3: "-",
    }),
});
// Bit names by mask for each flags field kind.
const FLAGS = Object.freeze({
    FunctionFlags: Object.freeze([
        [1, "async"],
        [2, "generator"],
        [4, "type_parameters"],
        [8, "return_type"],
        [16, "declare"],
        [32, "no_body"],
    ]),
    TypeMemberFlags: Object.freeze([
        [1, "optional"],
        [2, "readonly"],
        [4, "computed"],
        [8, "static"],
        [16, "public"],
        [32, "protected"],
        [64, "private"],
        [128, "override"],
    ]),
    ClassFlags: Object.freeze([
        [1, "type_parameters"],
        [2, "implements"],
        [4, "abstract"],
        [8, "declare"],
    ]),
    ClassElementFlags: Object.freeze([
        [1, "static"],
        [2, "computed"],
        [4, "accessor"],
        [8, "public"],
        [16, "protected"],
        [32, "private"],
        [64, "readonly"],
        [128, "override"],
        [256, "abstract"],
        [512, "declare"],
        [1024, "optional"],
    ]),
    RegExpFlags: Object.freeze([
        [1, "d"],
        [2, "g"],
        [4, "i"],
        [8, "m"],
        [16, "s"],
        [32, "u"],
        [64, "v"],
        [128, "y"],
    ]),
    BindingFlags: Object.freeze([
        [1, "optional"],
        [2, "definite"],
    ]),
    TypeParameterFlags: Object.freeze([
        [1, "const"],
        [2, "in"],
        [4, "out"],
    ]),
});
// LAYOUT[tag] = [name, ...fields]; each field is [name, kind] where kind is "node",
// "node?" (0xFFFFFFFF when absent), "list" ([start, count] in extras), "text"
// ([origin, start, byte_length]; origin 3 is WTF-8 pool text), "text?" (the same,
// origin 2 when absent), "f64" (two words, low first), "bool", a FLAGS key
// (one bit-mask word), or an ENUMS key.
const LAYOUT = Object.freeze({
    1: ["Program", ["statements", "list"]],
    2: ["FunctionDeclaration", ["name", "node?"], ["parameters", "list"], ["body", "list"], ["flags", "FunctionFlags"]],
    3: ["Identifier", ["text", "text"]],
    4: ["StringLiteral", ["text", "text"]],
    5: ["VariableDeclaration", ["kind", "VariableKind"], ["declarations", "list"], ["declare", "bool"]],
    6: ["BinaryExpression", ["left", "node"], ["right", "node"], ["operator", "BinaryOp"]],
    7: ["ReturnStatement", ["argument", "node?"]],
    8: ["NumberLiteral", ["value", "f64"]],
    9: ["NullLiteral"],
    10: ["BooleanLiteral", ["value", "bool"]],
    11: ["ParenthesizedExpression", ["expression", "node"]],
    12: ["UnaryExpression", ["argument", "node"], ["operator", "UnaryOp"]],
    13: ["InterfaceDeclaration", ["name", "node"], ["type_parameters", "node?"], ["extends", "node?"], ["members", "list"], ["declare", "bool"]],
    14: ["PropertySignature", ["key", "node"], ["ty", "node?"], ["modifiers", "TypeMemberFlags"]],
    15: ["KeywordType", ["kind", "KeywordTypeKind"]],
    16: ["UpdateExpression", ["argument", "node"], ["operator", "UpdateOp"]],
    17: ["VariableDeclarator", ["binding", "node"], ["initializer", "node?"]],
    18: ["StaticMemberExpression", ["object", "node"], ["property", "node"], ["optional", "bool"]],
    19: ["ComputedMemberExpression", ["object", "node"], ["property", "node"], ["optional", "bool"]],
    20: ["CallExpression", ["callee", "node"], ["arguments", "list"], ["optional", "bool"]],
    21: ["ExpressionStatement", ["expression", "node"]],
    22: ["EmptyStatement"],
    23: ["BlockStatement", ["body", "list"]],
    24: ["AssignmentExpression", ["left", "node"], ["right", "node"], ["operator", "AssignmentOp"]],
    25: ["ConditionalExpression", ["test", "node"], ["consequent", "node"], ["alternate", "node"]],
    26: ["SequenceExpression", ["expressions", "list"]],
    27: ["IfStatement", ["test", "node"], ["consequent", "node"], ["alternate", "node?"]],
    28: ["WhileStatement", ["test", "node"], ["body", "node"]],
    29: ["DoWhileStatement", ["body", "node"], ["test", "node"]],
    30: ["ThrowStatement", ["argument", "node"]],
    31: ["DebuggerStatement"],
    32: ["BreakStatement", ["label", "node?"]],
    33: ["ContinueStatement", ["label", "node?"]],
    34: ["LabeledStatement", ["label", "node"], ["body", "node"]],
    35: ["SwitchStatement", ["discriminant", "node"], ["cases", "list"]],
    36: ["SwitchCase", ["test", "node?"], ["consequent", "list"]],
    37: ["TryStatement", ["block", "node"], ["handler", "node?"], ["finalizer", "node?"]],
    38: ["CatchClause", ["param", "node?"], ["body", "node"]],
    39: ["WithStatement", ["object", "node"], ["body", "node"]],
    40: ["ForStatement", ["init", "node?"], ["test", "node?"], ["update", "node?"], ["body", "node"]],
    41: ["ForInStatement", ["left", "node"], ["right", "node"], ["body", "node"]],
    42: ["ForOfStatement", ["left", "node"], ["right", "node"], ["body", "node"], ["is_await", "bool"]],
    43: ["FunctionExpression", ["name", "node?"], ["parameters", "list"], ["body", "list"], ["flags", "FunctionFlags"]],
    44: ["ArrowFunctionExpression", ["parameters", "list"], ["body", "node"], ["flags", "FunctionFlags"]],
    45: ["ArrayExpression", ["elements", "list"]],
    46: ["ObjectExpression", ["properties", "list"]],
    47: ["Property", ["key", "node"], ["value", "node"], ["kind", "PropertyKind"], ["computed", "bool"]],
    48: ["SpreadElement", ["argument", "node"]],
    49: ["Elision"],
    50: ["ArrayPattern", ["elements", "list"]],
    51: ["ObjectPattern", ["properties", "list"]],
    52: ["AssignmentPattern", ["left", "node"], ["right", "node"]],
    53: ["RestElement", ["argument", "node"]],
    54: ["ThisExpression"],
    55: ["NewExpression", ["callee", "node"], ["arguments", "list"]],
    56: ["NewTarget"],
    57: ["AwaitExpression", ["argument", "node"]],
    58: ["YieldExpression", ["argument", "node?"], ["delegate", "bool"]],
    59: ["ClassDeclaration", ["decorators", "node?"], ["name", "node?"], ["super_class", "node?"], ["body", "list"], ["flags", "ClassFlags"]],
    60: ["ClassExpression", ["decorators", "node?"], ["name", "node?"], ["super_class", "node?"], ["body", "list"], ["flags", "ClassFlags"]],
    61: ["MethodDefinition", ["decorators", "node?"], ["key", "node"], ["value", "node"], ["kind", "MethodKind"], ["flags", "ClassElementFlags"]],
    62: ["PropertyDefinition", ["decorators", "node?"], ["key", "node"], ["value", "node?"], ["flags", "ClassElementFlags"]],
    63: ["Super"],
    64: ["StaticBlock", ["body", "list"]],
    65: ["PrivateIdentifier", ["text", "text"]],
    66: ["TemplateLiteral", ["quasis", "list"], ["expressions", "list"]],
    67: ["TemplateElement", ["raw", "text"], ["cooked", "text?"]],
    68: ["TaggedTemplateExpression", ["tag", "node"], ["quasi", "node"]],
    69: ["RegExpLiteral", ["pattern", "text"], ["flags", "RegExpFlags"]],
    70: ["BigIntLiteral", ["text", "text"]],
    71: ["ChainExpression", ["expression", "node"]],
    72: ["ImportExpression", ["phase", "ImportPhase"], ["source", "node"], ["options", "node?"]],
    73: ["ImportMeta"],
    74: ["ImportDeclaration", ["phase", "ImportPhase"], ["specifiers", "list"], ["source", "node"], ["attributes", "node?"]],
    75: ["ImportSpecifier", ["imported", "node"], ["local", "node"], ["type_only", "bool"]],
    76: ["ImportDefaultSpecifier", ["local", "node"]],
    77: ["ImportNamespaceSpecifier", ["local", "node"]],
    78: ["WithClause", ["attributes", "list"]],
    79: ["ImportAttribute", ["key", "node"], ["value", "node"]],
    80: ["ExportNamedDeclaration", ["declaration", "node?"], ["specifiers", "list"], ["source", "node?"], ["attributes", "node?"], ["type_only", "bool"]],
    81: ["ExportDefaultDeclaration", ["declaration", "node"]],
    82: ["ExportAllDeclaration", ["exported", "node?"], ["source", "node"], ["attributes", "node?"], ["type_only", "bool"]],
    83: ["ExportSpecifier", ["local", "node"], ["exported", "node"], ["type_only", "bool"]],
    84: ["NonNullExpression", ["expression", "node"]],
    85: ["DecoratorList", ["decorators", "list"]],
    86: ["Decorator", ["expression", "node"]],
    87: ["TypeReference", ["name", "node"], ["type_arguments", "list"]],
    88: ["QualifiedName", ["left", "node"], ["right", "node"]],
    89: ["ThisType"],
    90: ["LiteralType", ["literal", "node"]],
    91: ["ArrayType", ["element", "node"]],
    92: ["TupleType", ["elements", "list"]],
    93: ["NamedTupleMember", ["name", "node"], ["ty", "node"], ["optional", "bool"], ["rest", "bool"]],
    94: ["OptionalType", ["ty", "node"]],
    95: ["RestType", ["ty", "node"]],
    96: ["UnionType", ["types", "list"]],
    97: ["IntersectionType", ["types", "list"]],
    98: ["ParenthesizedType", ["ty", "node"]],
    99: ["AnnotatedBinding", ["binding", "node"], ["ty", "node?"], ["flags", "BindingFlags"]],
    100: ["TypeAliasDeclaration", ["name", "node"], ["type_parameters", "node?"], ["ty", "node"], ["declare", "bool"]],
    101: ["EnumDeclaration", ["name", "node"], ["members", "list"], ["is_const", "bool"], ["declare", "bool"]],
    102: ["EnumMember", ["name", "node"], ["initializer", "node?"], ["computed", "bool"]],
    103: ["ModuleDeclaration", ["name", "node"], ["attributes", "node?"], ["body", "node?"], ["keyword", "ModuleKeyword"], ["declare", "bool"]],
    104: ["ModuleBlock", ["body", "list"]],
    105: ["TypeParameterList", ["parameters", "list"]],
    106: ["TypeParameter", ["name", "node"], ["constraint", "node?"], ["default", "node?"], ["flags", "TypeParameterFlags"]],
    107: ["ImportEqualsDeclaration", ["name", "node"], ["reference", "node"], ["type_only", "bool"]],
    108: ["ExternalModuleReference", ["source", "node"]],
    109: ["ExportAssignment", ["expression", "node"]],
    110: ["MethodSignature", ["key", "node"], ["parameters", "list"], ["kind", "MethodKind"], ["modifiers", "TypeMemberFlags"], ["flags", "FunctionFlags"]],
    111: ["CallSignature", ["parameters", "list"], ["flags", "FunctionFlags"]],
    112: ["ConstructSignature", ["parameters", "list"], ["flags", "FunctionFlags"]],
    113: ["IndexSignature", ["parameter", "node"], ["ty", "node?"], ["modifiers", "TypeMemberFlags"]],
    114: ["TypeLiteral", ["members", "list"]],
    115: ["HeritageClause", ["types", "list"]],
    116: ["FunctionType", ["parameters", "list"], ["flags", "FunctionFlags"]],
    117: ["ConstructorType", ["parameters", "list"], ["flags", "FunctionFlags"], ["is_abstract", "bool"]],
    118: ["TypeOperator", ["operator", "TypeOperatorKind"], ["ty", "node"]],
    119: ["InferType", ["type_parameter", "node"]],
    120: ["IndexedAccessType", ["object", "node"], ["index", "node"]],
    121: ["ConditionalType", ["check", "node"], ["extends", "node"], ["true_type", "node"], ["false_type", "node"]],
    122: ["MappedType", ["type_parameter", "node"], ["name_type", "node?"], ["ty", "node?"], ["readonly", "MappedTypeModifier"], ["optional", "MappedTypeModifier"]],
    123: ["TypeQuery", ["name", "node"], ["type_arguments", "list"]],
    124: ["ImportType", ["argument", "node"], ["attributes", "node?"], ["qualifier", "node?"], ["type_arguments", "list"], ["is_typeof", "bool"]],
    125: ["TemplateLiteralType", ["quasis", "list"], ["types", "list"]],
    126: ["TypePredicate", ["name", "node"], ["ty", "node?"], ["asserts", "bool"]],
    127: ["ExpressionWithTypeArguments", ["expression", "node"], ["type_arguments", "list"]],
    128: ["ModifiedParameter", ["decorators", "node?"], ["parameter", "node"], ["modifiers", "ClassElementFlags"]],
    129: ["AsExpression", ["expression", "node"], ["ty", "node"]],
    130: ["SatisfiesExpression", ["expression", "node"], ["ty", "node"]],
    131: ["TypeAssertion", ["ty", "node"], ["expression", "node"]],
    132: ["NamespaceExportDeclaration", ["name", "node"]],
    133: ["JsxElement", ["opening", "node"], ["children", "list"], ["closing", "node?"]],
    134: ["JsxOpeningElement", ["name", "node"], ["type_arguments", "list"], ["attributes", "list"], ["self_closing", "bool"]],
    135: ["JsxClosingElement", ["name", "node"]],
    136: ["JsxFragment", ["children", "list"]],
    137: ["JsxAttribute", ["name", "node"], ["value", "node?"]],
    138: ["JsxSpreadAttribute", ["argument", "node"]],
    139: ["JsxExpressionContainer", ["expression", "node?"]],
    140: ["JsxSpreadChild", ["expression", "node"]],
    141: ["JsxText", ["text", "text"]],
    142: ["JsxIdentifier", ["text", "text"]],
    143: ["JsxNamespacedName", ["namespace", "node"], ["name", "node"]],
});
// END GENERATED
export { ENUMS, FLAGS };

export const NO_NODE = 0xffff_ffff;
// `text?` fields use origin 2 for an absent value.
export const ABSENT_TEXT = 2;
// Origin 3: a string value with lone surrogates, as WTF-8 in the pool. A surrogate code unit is
// the three bytes `ED A0..BF 80..BF`; everything between them is UTF-8.
const WTF8_TEXT = 3;

const HEADER_SIZE = 24;
const RECORD_SIZE = 36;
// 记录中 payload 之前是 tag、start、end 三个字。
const PAYLOAD = 12;

// Words each field kind occupies; enum kinds take one word.
const WORDS = { node: 1, "node?": 1, list: 2, text: 3, "text?": 3, f64: 2, bool: 1 };
const CHILD_KINDS = new Set(["node", "node?", "list"]);

const flagBit = (kind, name) => FLAGS[kind].find(([, bitName]) => bitName === name)[0];
// A function's TypeScript signature nodes are not layout fields: when these FunctionFlags bits are
// set, their IDs sit in extras just before the parameter list, type parameters first.
// Likewise for a class: the ClassFlags bits mark nodes just before the class body.
const SIGNATURES = Object.freeze({
    FunctionFlags: ["type_parameters", "return_type"].map((name) => [
        name,
        flagBit("FunctionFlags", name),
    ]),
    ClassFlags: ["type_parameters", "implements"].map((name) => [name, flagBit("ClassFlags", name)]),
});
// 签名节点排在哪个 list 字段之前。
const SIGNATURE_LISTS = Object.freeze({ FunctionFlags: "parameters", ClassFlags: "body" });

// LAYOUT 按 tag 预先算好的形状：`children` 与 `scalars` 的每项是 [名称, 种类, 起始字]，
// `signature` 是签名节点的位置，没有时为 null。
const SHAPES = [];
for (const [tag, [name, ...fields]] of Object.entries(LAYOUT)) {
    const placed = [];
    let word = 0;
    for (const [fieldName, kind] of fields) {
        placed.push([fieldName, kind, word]);
        word += WORDS[kind] ?? 1;
    }
    const flags = placed.find(([, kind]) => Object.hasOwn(SIGNATURES, kind));
    const signature = flags && {
        listAt: placed.find(([fieldName]) => fieldName === SIGNATURE_LISTS[flags[1]])[2],
        flagsAt: flags[2],
        nodes: SIGNATURES[flags[1]],
    };
    SHAPES[tag] = Object.freeze({
        name,
        children: placed.filter(([, kind]) => CHILD_KINDS.has(kind)),
        scalars: placed.filter(([, kind]) => !CHILD_KINDS.has(kind)),
        signature: signature ?? null,
    });
}

// ignoreBOM: true keeps a leading U+FEFF; by default every decode() call strips it as a BOM.
const utf8 = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });

export function enumName(kind, code) {
    const name = ENUMS[kind][code];
    if (name === undefined) throw new Error(`unknown ${kind} code ${code}`);
    return name;
}

// Names of the set bits joined with ` | `, or `none`; unknown bits are an error.
export function flagNames(kind, mask) {
    const names = [];
    let known = 0;
    for (const [bit, name] of FLAGS[kind]) {
        known |= bit;
        if (mask & bit) names.push(name);
    }
    if ((mask & ~known) !== 0) throw new Error(`unknown ${kind} bits ${mask}`);
    return names.length === 0 ? "none" : names.join(" | ");
}

// UTF-8 字节偏移到 UTF-16 偏移的换算。纯 ASCII 源码两者相同，不建表；否则从第一个非 ASCII 字节起，
// `units[i]` 是字节 `ascii + i` 处的 UTF-16 偏移。
class Offsets {
    constructor(source) {
        const encoded = new TextEncoder().encode(source);
        this.byteLength = encoded.length;
        this.ascii = encoded.length;
        this.units = null;
        if (encoded.length === source.length) return;
        const ascii = encoded.findIndex((byte) => byte >= 0x80);
        const units = new Uint32Array(encoded.length - ascii + 1);
        let unit = ascii;
        for (let i = ascii; i < encoded.length; i++) {
            const byte = encoded[i];
            units[i - ascii] = unit;
            // 每个字符在首字节计数，四字节字符是一对代理项；后续字节不计。
            if (byte < 0x80 || byte >= 0xc0) unit += byte >= 0xf0 ? 2 : 1;
        }
        units[encoded.length - ascii] = unit;
        this.ascii = ascii;
        this.units = units;
    }

    at(byte) {
        return byte <= this.ascii ? byte : this.units[byte - this.ascii];
    }
}

/** 一份 wire 数据的读取器。节点用编号表示，`root` 是根节点；字段位置见 `shape(id)`。 */
export class WireReader {
    #bytes;
    #view;
    #source;
    #offsets = null;
    #extraCount;
    #extraStart;
    #poolBytes;
    #poolStart;

    /**
     * @param {Uint8Array} bytes `Ast::to_wire_bytes()` 的输出
     * @param {string} source 解析时的源码
     */
    constructor(bytes, source) {
        this.#bytes = bytes;
        this.#view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
        this.#source = source;
        if (MAGIC.some((byte, i) => bytes[i] !== byte) || this.#u32(4) !== VERSION) {
            throw new Error("unknown AST wire format");
        }
        this.nodeCount = this.#u32(8);
        this.#extraCount = this.#u32(12);
        this.#poolBytes = this.#u32(16);
        this.root = this.#u32(20);
        this.#extraStart = HEADER_SIZE + this.nodeCount * RECORD_SIZE;
        this.#poolStart = this.#extraStart + this.#extraCount * 4;
        if (
            this.#poolStart + this.#poolBytes !== bytes.length ||
            this.root >= this.nodeCount
        )
            throw new Error("invalid AST length/root");
    }

    #u32(offset) {
        return this.#view.getUint32(offset, true);
    }

    #record(id) {
        if (id >= this.nodeCount) throw new RangeError("invalid node id");
        return HEADER_SIZE + id * RECORD_SIZE;
    }

    // 第一次读位置或源码文本时才扫描源码。
    get #units() {
        return (this.#offsets ??= new Offsets(this.#source));
    }

    /** 节点的名称、子节点字段与标量字段。 */
    shape(id) {
        const tag = this.#u32(this.#record(id));
        const shape = SHAPES[tag];
        if (shape === undefined) throw new Error(`unknown tag ${tag}`);
        return shape;
    }

    /** 节点的起点，UTF-16 偏移。 */
    start(id) {
        return this.#units.at(this.#u32(this.#record(id) + 4));
    }

    /** 节点的终点（不含），UTF-16 偏移。 */
    end(id) {
        return this.#units.at(this.#u32(this.#record(id) + 8));
    }

    /** payload 的第 `at` 个字。 */
    field(id, at) {
        return this.#u32(this.#record(id) + PAYLOAD + at * 4);
    }

    f64(id, at) {
        return this.#view.getFloat64(this.#record(id) + PAYLOAD + at * 4, true);
    }

    /** `text` 字段的值；`text?` 须先用 `ABSENT_TEXT` 判断是否存在。 */
    text(id, at) {
        const from = this.field(id, at),
            start = this.field(id, at + 1),
            len = this.field(id, at + 2);
        if (from === 0) {
            const units = this.#units;
            if (start + len > units.byteLength)
                throw new RangeError("source reference out of bounds");
            return this.#source.slice(units.at(start), units.at(start + len));
        }
        if (from !== 1 && from !== WTF8_TEXT) throw new Error("unknown string origin");
        if (start + len > this.#poolBytes)
            throw new RangeError("pool reference out of bounds");
        const poolAt = this.#poolStart + start;
        return from === 1
            ? utf8.decode(this.#bytes.subarray(poolAt, poolAt + len))
            : this.#wtf8(poolAt, poolAt + len);
    }

    #wtf8(at, end) {
        const bytes = this.#bytes;
        let out = "",
            run = at;
        for (let i = at; i < end; i++) {
            if (bytes[i] !== 0xed || i + 2 >= end || bytes[i + 1] < 0xa0) continue;
            const [second, third] = [bytes[i + 1], bytes[i + 2]];
            if (second > 0xbf || third < 0x80 || third > 0xbf)
                throw new Error("invalid WTF-8 text");
            out += utf8.decode(bytes.subarray(run, i));
            out += String.fromCharCode(0xd000 | ((second & 0x3f) << 6) | (third & 0x3f));
            i += 2;
            run = i + 1;
        }
        return out + utf8.decode(bytes.subarray(run, end));
    }

    /** 依次用 `list` 字段中的节点编号调用 `visit`。 */
    forEachInList(id, at, visit) {
        const offset = this.field(id, at),
            end = offset + this.field(id, at + 1);
        if (end > this.#extraCount) throw new RangeError("invalid node list");
        for (let i = offset; i < end; i++) visit(this.#u32(this.#extraStart + i * 4));
    }

    /** 函数与 class 的 TypeScript 签名节点，按源码顺序的 `[名称, 编号]`。 */
    signatureNodes(id) {
        const { signature } = this.shape(id);
        if (signature === null) return [];
        const flags = this.field(id, signature.flagsAt);
        const present = signature.nodes.filter(([, bit]) => flags & bit);
        let at = this.field(id, signature.listAt) - present.length;
        if (at < 0) throw new RangeError("invalid signature");
        return present.map(([name]) => [name, this.#u32(this.#extraStart + 4 * at++)]);
    }

    /** 依次用每个子节点的编号调用 `visit`，跳过缺省的子节点；签名节点在最后。 */
    forEachChild(id, visit) {
        for (const [, kind, at] of this.shape(id).children) {
            if (kind === "list") {
                this.forEachInList(id, at, visit);
                continue;
            }
            const child = this.field(id, at);
            if (kind === "node" || child !== NO_NODE) visit(child);
        }
        for (const [, child] of this.signatureNodes(id)) visit(child);
    }
}
