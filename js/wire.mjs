// `Ast::to_wire_bytes()` 与 `Recovered::to_wire_bytes()` 输出的读取器。只在二进制视图上按需取字段，不为节点
// 创建对象。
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
    CommentKind: Object.freeze({
        1: "//",
        2: "/*",
        3: "<!--",
        4: "-->",
    }),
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
    72: ["ImportExpression", ["phase", "ImportPhase"], ["source", "node"], ["options", "node?"], ["optional", "bool"]],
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

// 以下长度都以 4 字节的字为单位：整个协议按 4 字节对齐。
export const HEADER_WORDS = 9;
export const RECORD_WORDS = 9;
// 一条注释是 kind、start、end 三个字。
const COMMENT_WORDS = 3;
// 一条诊断是 start、end，以及文案在池段中的起点与字节数四个字。
const DIAGNOSTIC_WORDS = 4;
// 一个 token 是种类与标记（`kind | flags << 8`）、start、end 三个字，种类与标记见 `tokens.mjs`。
export const TOKEN_WORDS = 3;
// 记录中 payload 之前是 tag、start、end 三个字。
export const PAYLOAD = 3;

// Words each field kind occupies; enum kinds take one word.
const WORDS = { node: 1, "node?": 1, list: 2, text: 3, "text?": 3, f64: 2, bool: 1 };

const flagBit = (kind, name) => FLAGS[kind].find(([, bitName]) => bitName === name)[0];
// A function's TypeScript signature nodes are not layout fields: when these FunctionFlags bits are
// set, their IDs sit in extras just before the parameter list, type parameters first.
// Likewise for a class: the ClassFlags bits mark nodes just before the class body.
const signatureNodes = (kind, names) =>
    names.map((name) => Object.freeze({ name, bit: flagBit(kind, name) }));
const SIGNATURES = Object.freeze({
    FunctionFlags: signatureNodes("FunctionFlags", ["type_parameters", "return_type"]),
    ClassFlags: signatureNodes("ClassFlags", ["type_parameters", "implements"]),
});
// 签名节点排在哪个 list 字段之前。
const SIGNATURE_LISTS = Object.freeze({ FunctionFlags: "parameters", ClassFlags: "body" });

// LAYOUT 按 tag 预先算好的形状。`children` 与 `scalars` 的每项是 { name, kind, at }，`at` 是起始字；
// `signature` 是签名节点的位置，没有时为 null。字段用对象而不用数组：解构数组要走迭代器，V8 编译
// 遍历代码的开销会大几倍，而首次读取的大部分开销就是编译。
const SHAPES = [];
// 按 tag 索引的子节点字段：payload 的第 `at` 个字占第 `2 * at` 位起的两位，不是子节点时为 0，全部字段读完
// 后剩下的位都是 0。`forEachChild` 查它而不遍历 `children`：各 tag 的数组形状不一，会使编译结果反复作废。
const REQUIRED = 1,
    OPTIONAL = 2,
    LIST = 3;
const CHILD_CODES = { node: REQUIRED, "node?": OPTIONAL, list: LIST };
const CHILD_FIELDS = new Uint16Array(Object.keys(LAYOUT).length + 1);
for (const [tag, [name, ...fields]] of Object.entries(LAYOUT)) {
    const placed = [];
    let word = 0;
    for (const [fieldName, kind] of fields) {
        placed.push(Object.freeze({ name: fieldName, kind, at: word }));
        CHILD_FIELDS[tag] |= (CHILD_CODES[kind] ?? 0) << (2 * word);
        word += WORDS[kind] ?? 1;
    }
    const flags = placed.find(({ kind }) => Object.hasOwn(SIGNATURES, kind));
    const signature = flags && {
        listAt: placed.find((field) => field.name === SIGNATURE_LISTS[flags.kind]).at,
        flagsAt: flags.at,
        nodes: SIGNATURES[flags.kind],
    };
    SHAPES[tag] = Object.freeze({
        name,
        children: placed.filter(({ kind }) => Object.hasOwn(CHILD_CODES, kind)),
        scalars: placed.filter(({ kind }) => !Object.hasOwn(CHILD_CODES, kind)),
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

// 哨兵：最后一段没有终点。JS 字符串的长度上限远小于 2^30，字节偏移不会到这里。
const NO_END = 0x7fff_ffff;

// UTF-8 字节偏移到 UTF-16 偏移的换算。源码按“每个 UTF-16 单元占几个字节”分段：第 i 段从 `starts[i]`
// 字节、`units[i]` 单元开始，每单元占 `widths[i]` 字节（ASCII 为 1，代理项各算 2）。纯 ASCII 源码只有一段，
// 两种偏移相同。相邻的查询大多落在同一段，所以记住上一次的段，不在其中时才二分查找。
class Offsets {
    #starts = [0];
    #units = [0];
    #widths = [1];
    // 当前段：字节范围 [low, high]，起点的 UTF-16 偏移与每单元的字节数。
    low = 0;
    high = NO_END;
    unit = 0;
    width = 1;

    // `end` 是根节点的终点，解析后就是源码的字节数；它与 UTF-16 长度相同时源码是纯 ASCII，不必扫描。
    constructor(source, end) {
        this.byteLength = source.length;
        if (end === source.length) return;
        const starts = this.#starts,
            units = this.#units,
            widths = this.#widths;
        // 用正则跳过 ASCII：它由 V8 编译成机器码，不必等 JS 循环预热。
        const nonAscii = /[^\0-\x7f]/g;
        let byte = 0,
            unit = 0;
        while (nonAscii.test(source)) {
            const from = nonAscii.lastIndex - 1;
            byte += from - unit;
            unit = from;
            let width = 1;
            for (let code; (code = source.charCodeAt(unit)) >= 0x80; unit++) {
                const next = code < 0x800 || (code >= 0xd800 && code < 0xe000) ? 2 : 3;
                if (next !== width) {
                    starts.push(byte);
                    units.push(unit);
                    widths.push((width = next));
                }
                byte += width;
            }
            starts.push(byte);
            units.push(unit);
            widths.push(1);
            nonAscii.lastIndex = unit;
        }
        this.byteLength += byte - unit;
        if (starts.length > 1) this.high = starts[1];
    }

    at(byte) {
        if (byte < this.low || byte > this.high) this.#seek(byte);
        return (this.unit + (byte - this.low) / this.width) | 0;
    }

    /**
     * 原地换算 `words` 中从 `from` 开始、每隔 `step` 个字的字节偏移，它们须是递增的。按段推进，不必逐个查找所在的段。
     */
    convertAscending(words, from, step) {
        const starts = this.#starts,
            { length } = words;
        for (let segment = 0, at = from; at < length; ) {
            const high = segment + 1 < starts.length ? starts[segment + 1] : NO_END,
                limit = Math.min(at + CONVERT_BLOCK * step, length);
            at = convertRun(
                words,
                at,
                limit,
                step,
                starts[segment],
                high,
                this.#units[segment],
                this.#widths[segment],
            );
            if (at < limit) segment++;
        }
    }

    #seek(byte) {
        const starts = this.#starts;
        let segment = 0,
            end = starts.length;
        while (end - segment > 1) {
            const middle = (segment + end) >>> 1;
            if (starts[middle] <= byte) segment = middle;
            else end = middle;
        }
        this.low = starts[segment];
        this.high = end < starts.length ? starts[end] : NO_END;
        this.unit = this.#units[segment];
        this.width = this.#widths[segment];
    }
}

// 每次调用 `convertRun` 最多换算的个数。整个列表在一次调用中换算时，V8 迟迟换不到编译后的代码，首次运行要慢几倍。
const CONVERT_BLOCK = 256;

// 换算 `words[at]` 到 `words[limit]` 之前、不超过 `high` 的字节偏移，返回停下的位置。它们同在一段中，这段从字节
// `low`、单元 `unit` 开始，每个单元 `width` 字节。
function convertRun(words, at, limit, step, low, high, unit, width) {
    if (width === 1) {
        const shift = low - unit;
        for (; at < limit && words[at] <= high; at += step) words[at] -= shift;
    } else {
        for (; at < limit && words[at] <= high; at += step)
            words[at] = unit + (words[at] - low) / width;
    }
    return at;
}

// 读 `f64` 用的缓冲区，不为每个数字另建 `ArrayBuffer`。
const F64 = new DataView(new ArrayBuffer(8));

// 按小端读出的全部字。协议是小端，绝大多数机器也是，此时直接建视图；起点没有对齐时先整块复制。
function littleEndianWords(bytes) {
    const count = bytes.byteLength >>> 2;
    if (new Uint8Array(Uint32Array.of(1).buffer)[0] === 1) {
        const aligned = bytes.byteOffset % 4 === 0 ? bytes : new Uint8Array(bytes);
        return new Uint32Array(aligned.buffer, aligned.byteOffset, count);
    }
    const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    return Uint32Array.from({ length: count }, (_, i) => view.getUint32(i * 4, true));
}

/** 一份 wire 数据的读取器。节点用编号表示，`root` 是根节点；字段位置见 `shape(id)`。 */
export class WireReader {
    #bytes;
    #words;
    #source;
    #offsets = null;
    #extraCount;
    #extraStart;
    #commentStart;
    #diagnosticStart;
    #tokenStart;
    #poolBytes;
    #poolStart;

    /**
     * @param {Uint8Array} bytes `Ast::to_wire_bytes()` 或 `Recovered::to_wire_bytes()` 的输出
     * @param {string} source 解析时的源码
     */
    constructor(bytes, source) {
        const words = littleEndianWords(bytes);
        this.#bytes = bytes;
        this.#words = words;
        this.#source = source;
        if (MAGIC.some((byte, i) => bytes[i] !== byte) || words[1] !== VERSION) {
            throw new Error("unknown AST wire format");
        }
        this.nodeCount = words[2];
        this.#extraCount = words[3];
        this.#poolBytes = words[4];
        this.root = words[5];
        this.#extraStart = HEADER_WORDS + this.nodeCount * RECORD_WORDS;
        this.commentCount = words[6];
        this.diagnosticCount = words[7];
        this.tokenCount = words[8];
        this.#commentStart = this.#extraStart + this.#extraCount;
        this.#diagnosticStart = this.#commentStart + this.commentCount * COMMENT_WORDS;
        this.#tokenStart = this.#diagnosticStart + this.diagnosticCount * DIAGNOSTIC_WORDS;
        this.#poolStart = (this.#tokenStart + this.tokenCount * TOKEN_WORDS) * 4;
        if (
            this.#poolStart + this.#poolBytes !== bytes.length ||
            this.root >= this.nodeCount
        )
            throw new Error("invalid AST length/root");
    }

    /** 全部字的有符号视图。缺省的子节点编号读作 -1，是 V8 的小整数，`0xffffffff` 不是。 */
    signedWords() {
        const { buffer, byteOffset, length } = this.#words;
        return new Int32Array(buffer, byteOffset, length);
    }

    /** extras 段从第几个字开始。 */
    get extrasStart() {
        return this.#extraStart;
    }

    #record(id) {
        if (id >= this.nodeCount) throw new RangeError("invalid node id");
        return HEADER_WORDS + id * RECORD_WORDS;
    }

    // 第一次读位置或源码文本时才扫描源码。
    get offsets() {
        return (this.#offsets ??= new Offsets(
            this.#source,
            this.#words[this.#record(this.root) + 2],
        ));
    }

    /** 节点的 tag 编号。 */
    tag(id) {
        return this.#words[this.#record(id)];
    }

    /** 节点的名称、子节点字段与标量字段。 */
    shape(id) {
        const tag = this.tag(id);
        const shape = SHAPES[tag];
        if (shape === undefined) throw new Error(`unknown tag ${tag}`);
        return shape;
    }

    /** 节点的起点，UTF-16 偏移。 */
    start(id) {
        return this.offsets.at(this.#words[this.#record(id) + 1]);
    }

    /** 节点的终点（不含），UTF-16 偏移。 */
    end(id) {
        return this.offsets.at(this.#words[this.#record(id) + 2]);
    }

    /** payload 的第 `at` 个字。 */
    field(id, at) {
        return this.#words[this.#record(id) + PAYLOAD + at];
    }

    f64(id, at) {
        return this.f64At(this.#record(id) + PAYLOAD + at);
    }

    /** 同 `f64`，字段从全部字中的第 `at` 个开始。 */
    f64At(at) {
        F64.setUint32(0, this.#words[at], true);
        F64.setUint32(4, this.#words[at + 1], true);
        return F64.getFloat64(0, true);
    }

    /** `text` 字段的值；`text?` 须先用 `ABSENT_TEXT` 判断是否存在。 */
    text(id, at) {
        return this.textAt(this.#record(id) + PAYLOAD + at);
    }

    /** 同 `text`，字段从全部字中的第 `at` 个开始。 */
    textAt(at) {
        const from = this.#words[at],
            start = this.#words[at + 1],
            len = this.#words[at + 2];
        if (from === 0) {
            const { offsets } = this;
            if (start + len > offsets.byteLength)
                throw new RangeError("source reference out of bounds");
            return this.#source.slice(offsets.at(start), offsets.at(start + len));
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

    /**
     * 第 `index` 条注释，按源码顺序。`opening` 是起始符：`//`、`/*`、`<!--` 或 `-->`；位置是 UTF-16 偏移。
     */
    comment(index) {
        if (index < 0 || index >= this.commentCount) throw new RangeError("invalid comment index");
        const at = this.#commentStart + index * COMMENT_WORDS;
        return {
            opening: enumName("CommentKind", this.#words[at]),
            start: this.offsets.at(this.#words[at + 1]),
            end: this.offsets.at(this.#words[at + 2]),
        };
    }

    /** 第 `index` 条诊断，按位置排序；位置是 UTF-16 偏移。 */
    diagnostic(index) {
        if (index < 0 || index >= this.diagnosticCount)
            throw new RangeError("invalid diagnostic index");
        const at = this.#diagnosticStart + index * DIAGNOSTIC_WORDS;
        const from = this.#words[at + 2],
            len = this.#words[at + 3];
        if (from + len > this.#poolBytes) throw new RangeError("pool reference out of bounds");
        const messageAt = this.#poolStart + from;
        return {
            message: utf8.decode(this.#bytes.subarray(messageAt, messageAt + len)),
            start: this.offsets.at(this.#words[at]),
            end: this.offsets.at(this.#words[at + 1]),
        };
    }

    /**
     * 全部 token：从 `words` 的第 `base` 个字开始，每个 `TOKEN_WORDS` 个字，以 `EOF` 结尾；位置是 UTF-16 偏移。没有
     * 保留时 `tokenCount` 为 0。纯 ASCII 源码直接用 wire 中的字，否则复制后换算。
     */
    tokens() {
        const { offsets } = this;
        const words = this.signedWords();
        if (offsets.byteLength === this.#source.length) return { words, base: this.#tokenStart };
        const copy = words.slice(
            this.#tokenStart,
            this.#tokenStart + this.tokenCount * TOKEN_WORDS,
        );
        offsets.convertAscending(copy, 1, TOKEN_WORDS);
        offsets.convertAscending(copy, 2, TOKEN_WORDS);
        return { words: copy, base: 0 };
    }

    /** extras 段的第 `at` 个字。 */
    extra(at) {
        if (at < 0 || at >= this.#extraCount) throw new RangeError("invalid extra index");
        return this.#words[this.#extraStart + at];
    }

    /** 依次用 `list` 字段中的节点编号调用 `visit`。 */
    forEachInList(id, at, visit) {
        const offset = this.field(id, at),
            end = offset + this.field(id, at + 1);
        if (end > this.#extraCount) throw new RangeError("invalid node list");
        for (let i = offset; i < end; i++) visit(this.#words[this.#extraStart + i]);
    }

    /** 函数与 class 的 TypeScript 签名节点，按源码顺序用 `(编号, 名称)` 调用 `visit`。 */
    forEachSignatureNode(id, visit) {
        const { signature } = this.shape(id);
        if (signature === null) return;
        const { nodes } = signature;
        const flags = this.field(id, signature.flagsAt);
        // 节点紧挨在 list 之前，从最后一个往前数出起点。
        let at = this.field(id, signature.listAt);
        for (let i = 0; i < nodes.length; i++) if (flags & nodes[i].bit) at--;
        if (at < 0) throw new RangeError("invalid signature");
        for (let i = 0; i < nodes.length; i++) {
            if (flags & nodes[i].bit) visit(this.#words[this.#extraStart + at++], nodes[i].name);
        }
    }

    /** 依次用每个子节点的编号调用 `visit`，跳过缺省的子节点；签名节点在最后。 */
    forEachChild(id, visit) {
        const tag = this.#words[this.#record(id)];
        const { signature } = this.shape(id);
        for (let at = 0, fields = CHILD_FIELDS[tag]; fields !== 0; at++, fields >>= 2) {
            const kind = fields & 3;
            if (kind === 0) continue;
            if (kind === LIST) {
                this.forEachInList(id, at, visit);
                continue;
            }
            const child = this.field(id, at);
            if (kind === REQUIRED || child !== NO_NODE) visit(child);
        }
        if (signature !== null) this.forEachSignatureNode(id, visit);
    }
}
