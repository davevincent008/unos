import { readFileSync } from "node:fs";
import { parseArgs } from "node:util";

// Usage: node js/read.mjs [--max-depth N]
//
// The parser's nesting limit does not cover left-associative chains such as
// `1 + 1 + ...`: the Pratt loop attaches each operator at the same recursion
// level, so the left subtree grows as deep as the chain is long. Each walk()
// call indents its children further, so the printer caps the indentation depth
// at --max-depth and prints "…" in place of every subtree that would start at
// the cap (the root is depth 0). Larger values need a larger stack.
//
// Mirrors unos_parser::DEFAULT_TREE_DEPTH; a Rust test checks that they match.
const DEFAULT_TREE_DEPTH = 256;

function parseMaxDepth(text) {
    if (text === undefined) return DEFAULT_TREE_DEPTH;
    if (!/^\d+$/.test(text) || !Number.isSafeInteger(Number(text))) {
        throw new Error(
            `invalid --max-depth ${JSON.stringify(text)}: expected a non-negative integer`,
        );
    }
    return Number(text);
}

const { values } = parseArgs({ options: { "max-depth": { type: "string" } } });
const maxDepth = parseMaxDepth(values["max-depth"]);

// No per-node JS AST objects are created: all traversal uses DataView / typed arrays.
const bytes = readFileSync("out/ast.bin");
const source = readFileSync("out/source.js");
const v = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
// Mirrors `MAGIC` and `VERSION` in crates/unos-parser/src/wire. The tables between the GENERATED
// markers come from the node list in crates/unos-parser/src/nodes.rs; the Rust test
// `generated_javascript_tables_match_the_node_list` checks them, and running the tests with
// UNOS_BLESS=1 rewrites them. Do not edit that block by hand.
const MAGIC = "RYA1";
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
const NO_NODE = 0xffff_ffff;
// ignoreBOM: true keeps a leading U+FEFF; by default every decode() call strips it as a BOM.
const utf8 = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });
const u32 = (offset) => v.getUint32(offset, true);
if (bytes.subarray(0, 4).toString() !== MAGIC || u32(4) !== VERSION) {
    throw new Error("unknown AST wire format");
}
const nodes = u32(8),
    extraCount = u32(12),
    poolBytes = u32(16),
    root = u32(20);
const records = 24,
    recordSize = 36;
const extraStart = records + nodes * recordSize;
const poolStart = extraStart + extraCount * 4;
if (poolStart + poolBytes !== bytes.length || root >= nodes)
    throw new Error("invalid AST length/root");

const rec = (id) => {
    if (id >= nodes) throw new RangeError("invalid node id");
    return records + id * recordSize;
};

const field = (id, i) => u32(rec(id) + 12 + i * 4);

function walkList(id, at, depth) {
    const offset = field(id, at),
        end = offset + field(id, at + 1);
    if (end > extraCount) throw new RangeError("invalid node list");
    for (let i = offset; i < end; i++) {
        walk(u32(extraStart + i * 4), depth);
    }
}
// `text?` fields use origin 2 for an absent value.
const ABSENT_TEXT = 2;
// Origin 3: a string value with lone surrogates, as WTF-8 in the pool. A surrogate code unit is
// the three bytes `ED A0..BF 80..BF`; everything between them is UTF-8.
const WTF8_TEXT = 3;
function wtf8(at, end) {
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
function text(id, at) {
    const from = field(id, at),
        start = field(id, at + 1),
        len = field(id, at + 2);
    if (from === 0) {
        if (start + len > source.length)
            throw new RangeError("source reference out of bounds");
        return utf8.decode(source.subarray(start, start + len));
    }
    if (from === 1) {
        if (start + len > poolBytes)
            throw new RangeError("pool reference out of bounds");
        return utf8.decode(
            bytes.subarray(poolStart + start, poolStart + start + len),
        );
    }
    if (from === WTF8_TEXT) {
        if (start + len > poolBytes)
            throw new RangeError("pool reference out of bounds");
        return wtf8(poolStart + start, poolStart + start + len);
    }
    throw new Error("unknown string origin");
}
function enumName(kind, code) {
    const name = ENUMS[kind][code];
    if (name === undefined) throw new Error(`unknown ${kind} code ${code}`);
    return name;
}

// Names of the set bits joined with ` | `, or `none`; unknown bits are an error.
function flagNames(kind, mask) {
    const names = [];
    let known = 0;
    for (const [bit, name] of FLAGS[kind]) {
        known |= bit;
        if (mask & bit) names.push(name);
    }
    if ((mask & ~known) !== 0) throw new Error(`unknown ${kind} bits ${mask}`);
    return names.length === 0 ? "none" : names.join(" | ");
}

// A function's TypeScript signature nodes are not layout fields: when these FunctionFlags bits are
// set, their IDs sit in extras just before the parameter list, type parameters first.
const flagBit = (kind, name) => FLAGS[kind].find(([, bitName]) => bitName === name)[0];
const SIGNATURE = Object.freeze([
    ["type_parameters", flagBit("FunctionFlags", "type_parameters")],
    ["return_type", flagBit("FunctionFlags", "return_type")],
]);

// Likewise for a class: the ClassFlags bits mark nodes just before the class body.
const CLASS_SIGNATURE = Object.freeze([
    ["type_parameters", flagBit("ClassFlags", "type_parameters")],
    ["implements", flagBit("ClassFlags", "implements")],
]);

// [[name, id], ...] for the signature nodes stored before a list field, in source order.
function signatureNodes(id, listAt, flags, layout) {
    const present = layout.filter(([, bit]) => flags & bit);
    let at = field(id, listAt) - present.length;
    if (at < 0) throw new RangeError("invalid signature");
    return present.map(([name]) => [name, u32(extraStart + 4 * at++)]);
}

// Words each field kind occupies; enum kinds take one word.
const WORDS = { node: 1, "node?": 1, list: 2, text: 3, "text?": 3, f64: 2, bool: 1 };
const CHILD_KINDS = new Set(["node", "node?", "list"]);

const FLUSH_CHARS = 1 << 16;
let pending = [],
    pendingChars = 0;

function emit(line) {
    pending.push(line);
    pendingChars += line.length + 1;
    if (pendingChars >= FLUSH_CHARS) flush();
}

function flush() {
    if (pending.length === 0) return;
    console.log(pending.join("\n"));
    pending = [];
    pendingChars = 0;
}

// Prints one line per node: its name, then its scalar fields in parentheses, for example
// `BinaryExpression(+)` or `Identifier("x")`. Children follow one level deeper in field order.
// Required child fields always print exactly one subtree. List and optional fields print a
// variable number, so when a node has more than one of them, each gets a `name:` label line and
// its children go one level deeper still. Absent optional children print nothing.
function walk(id, depth = 0) {
    const pad = "  ".repeat(depth);
    if (depth >= maxDepth) {
        emit(pad + "…");
        return;
    }
    const tag = u32(rec(id));
    const layout = LAYOUT[tag];
    if (layout === undefined) throw new Error(`unknown tag ${tag}`);
    const [name, ...fields] = layout;

    const scalars = [];
    const children = [];
    let word = 0,
        signatureAt = -1,
        signatureFlags = 0,
        signatureLayout = SIGNATURE;
    for (const [fieldName, kind] of fields) {
        const at = word;
        word += WORDS[kind] ?? 1;
        if (fieldName === "parameters" && kind === "list") signatureAt = at;
        if (kind === "FunctionFlags") signatureFlags = field(id, at);
        if (kind === "ClassFlags") {
            signatureLayout = CLASS_SIGNATURE;
            signatureFlags = field(id, at);
            // The body is the two-word list just before the flags.
            signatureAt = at - 2;
        }
        if (CHILD_KINDS.has(kind)) {
            children.push([fieldName, kind, at]);
        } else if (kind === "text") {
            scalars.push(JSON.stringify(text(id, at)));
        } else if (kind === "text?") {
            scalars.push(
                field(id, at) === ABSENT_TEXT ? "absent" : JSON.stringify(text(id, at)),
            );
        } else if (kind === "f64") {
            scalars.push(String(v.getFloat64(rec(id) + 12 + at * 4, true)));
        } else if (kind === "bool") {
            const value = field(id, at);
            if (value > 1) throw new Error(`invalid boolean ${value}`);
            scalars.push(String(value === 1));
        } else if (Object.hasOwn(FLAGS, kind)) {
            scalars.push(flagNames(kind, field(id, at)));
        } else {
            scalars.push(enumName(kind, field(id, at)));
        }
    }
    emit(pad + (scalars.length === 0 ? name : `${name}(${scalars.join(", ")})`));

    // Printed after the layout fields, like the Rust debug tree.
    const signature = 
        signatureAt < 0 ? [] : signatureNodes(id, signatureAt, signatureFlags, signatureLayout);
    const labelled =
        children.filter(([, kind]) => kind !== "node").length + signature.length > 1;
    for (const [fieldName, kind, at] of children) {
        if (kind === "node") {
            walk(field(id, at), depth + 1);
            continue;
        }
        if (kind === "node?" && field(id, at) === NO_NODE) continue;
        const childDepth = labelled ? depth + 2 : depth + 1;
        if (labelled) emit(pad + `  ${fieldName}:`);
        if (kind === "node?") walk(field(id, at), childDepth);
        else walkList(id, at, childDepth);
    }
    for (const [fieldName, child] of signature) {
        if (labelled) emit(pad + `  ${fieldName}:`);
        walk(child, labelled ? depth + 2 : depth + 1);
    }
}
try {
    walk(root);
} finally {
    flush();
}
