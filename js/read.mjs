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
// Mirrors `MAGIC`, `VERSION` and `WireTag` in crates/unos-parser/src/wire. The Rust test
// `javascript_reads_every_wire_tag` encodes every tag and checks this reader's exact output.
const MAGIC = "RYA1";
const VERSION = 1;
const TAG = Object.freeze({
    Program: 1,
    FunctionDeclaration: 2,
    Identifier: 3,
    StringLiteral: 4,
    VariableDeclaration: 5,
    BinaryExpression: 6,
    ReturnStatement: 7,
    NumberLiteral: 8,
    NullLiteral: 9,
    BooleanLiteral: 10,
    ParenthesizedExpression: 11,
    UnaryExpression: 12,
    InterfaceDeclaration: 13,
    PropertySignature: 14,
    KeywordType: 15,
    UpdateExpression: 16,
    VariableDeclarator: 17,
    StaticMemberExpression: 18,
    ComputedMemberExpression: 19,
    CallExpression: 20,
    ExpressionStatement: 21,
    EmptyStatement: 22,
    BlockStatement: 23,
    AssignmentExpression: 24,
    ConditionalExpression: 25,
    SequenceExpression: 26,
    IfStatement: 27,
    WhileStatement: 28,
    DoWhileStatement: 29,
    ThrowStatement: 30,
    DebuggerStatement: 31,
    BreakStatement: 32,
    ContinueStatement: 33,
    LabeledStatement: 34,
    SwitchStatement: 35,
    SwitchCase: 36,
    TryStatement: 37,
    CatchClause: 38,
    WithStatement: 39,
    ForStatement: 40,
    ForInStatement: 41,
    ForOfStatement: 42,
});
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

function walkList(id, offsetIndex, countIndex, depth) {
    const offset = field(id, offsetIndex),
        end = offset + field(id, countIndex);
    if (end > extraCount) throw new RangeError("invalid node list");
    for (let i = offset; i < end; i++) {
        walk(u32(extraStart + i * 4), depth);
    }
}
function text(id) {
    const from = field(id, 0),
        start = field(id, 1),
        len = field(id, 2);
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
    throw new Error("unknown string origin");
}
const BINARY_OPERATORS = {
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
};
const ASSIGNMENT_OPERATORS = {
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
};
const UNARY_OPERATORS = {
    1: "+",
    2: "-",
    3: "!",
    4: "~",
    5: "typeof",
    6: "void",
    7: "delete",
};
const UPDATE_OPERATORS = {
    1: "prefix ++",
    2: "postfix ++",
    3: "prefix --",
    4: "postfix --",
};
const KEYWORD_TYPES = { 1: "string", 2: "number", 3: "boolean" };
const VARIABLE_KINDS = { 1: "var", 2: "let", 3: "const" };

function operatorName(table, code, kind) {
    const name = table[code];
    if (name === undefined) throw new Error(`unknown ${kind} operator ${code}`);
    return name;
}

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

function walk(id, depth = 0) {
    const pad = "  ".repeat(depth);
    if (depth >= maxDepth) {
        emit(pad + "…");
        return;
    }
    const tag = u32(rec(id));
    switch (tag) {
        case TAG.Program:
            emit(pad + "Program");
            walkList(id, 0, 1, depth + 1);
            break;
        case TAG.FunctionDeclaration:
            emit(pad + "FunctionDeclaration");
            walk(field(id, 0), depth + 1);
            emit(pad + "  Parameters:");
            walkList(id, 1, 2, depth + 2);
            emit(pad + "  Body:");
            walkList(id, 3, 4, depth + 2);
            break;
        case TAG.Identifier:
            emit(pad + `Identifier(${JSON.stringify(text(id))})`);
            break;
        case TAG.StringLiteral:
            emit(pad + `StringLiteral(${JSON.stringify(text(id))})`);
            break;
        case TAG.VariableDeclaration: {
            const kind = VARIABLE_KINDS[field(id, 0)];
            if (kind === undefined) {
                throw new Error(`unknown variable declaration kind ${field(id, 0)}`);
            }
            emit(pad + `VariableDeclaration(${kind})`);
            walkList(id, 1, 2, depth + 1);
            break;
        }
        case TAG.BinaryExpression: {
            const op = operatorName(BINARY_OPERATORS, field(id, 2), "binary");
            emit(pad + `BinaryExpression(${op})`);
            walk(field(id, 0), depth + 1);
            walk(field(id, 1), depth + 1);
            break;
        }
        case TAG.ReturnStatement: {
            emit(pad + "ReturnStatement");
            const argument = field(id, 0);
            if (argument !== NO_NODE) walk(argument, depth + 1);
            break;
        }
        case TAG.NumberLiteral: {
            const value = v.getFloat64(rec(id) + 12, true);
            emit(pad + `NumberLiteral(${value})`);
            break;
        }
        case TAG.NullLiteral: {
            emit(pad + "NullLiteral");
            break;
        }
        case TAG.BooleanLiteral: {
            const value = field(id, 0) === 1;
            emit(pad + `BooleanLiteral(${value})`);
            break;
        }
        case TAG.ParenthesizedExpression:
            emit(pad + "ParenthesizedExpression");
            walk(field(id, 0), depth + 1);
            break;
        case TAG.UnaryExpression: {
            const op = operatorName(UNARY_OPERATORS, field(id, 1), "unary");
            emit(pad + `UnaryExpression(${op})`);
            walk(field(id, 0), depth + 1);
            break;
        }
        case TAG.InterfaceDeclaration:
            emit(pad + "InterfaceDeclaration");
            walk(field(id, 0), depth + 1);
            walkList(id, 1, 2, depth + 1);
            break;
        case TAG.PropertySignature:
            emit(pad + "PropertySignature");
            walk(field(id, 0), depth + 1);
            walk(field(id, 1), depth + 1);
            break;
        case TAG.KeywordType: {
            const code = field(id, 0);
            const type = KEYWORD_TYPES[code];
            if (type === undefined) throw new Error(`unknown keyword type ${code}`);
            emit(pad + `KeywordType(${type})`);
            break;
        }
        case TAG.UpdateExpression: {
            const op = operatorName(UPDATE_OPERATORS, field(id, 1), "update");
            emit(pad + `UpdateExpression(${op})`);
            walk(field(id, 0), depth + 1);
            break;
        }
        case TAG.VariableDeclarator: {
            emit(pad + "VariableDeclarator");
            walk(field(id, 0), depth + 1);
            const initializer = field(id, 1);
            if (initializer !== NO_NODE) walk(initializer, depth + 1);
            break;
        }
        case TAG.StaticMemberExpression:
            emit(pad + "StaticMemberExpression");
            walk(field(id, 0), depth + 1);
            walk(field(id, 1), depth + 1);
            break;
        case TAG.ComputedMemberExpression:
            emit(pad + "ComputedMemberExpression");
            walk(field(id, 0), depth + 1);
            walk(field(id, 1), depth + 1);
            break;
        case TAG.CallExpression:
            emit(pad + "CallExpression");
            walk(field(id, 0), depth + 1);
            emit(pad + "  Arguments:");
            walkList(id, 1, 2, depth + 2);
            break;
        case TAG.ExpressionStatement:
            emit(pad + "ExpressionStatement");
            walk(field(id, 0), depth + 1);
            break;
        case TAG.EmptyStatement:
            emit(pad + "EmptyStatement");
            break;
        case TAG.BlockStatement:
            emit(pad + "BlockStatement");
            walkList(id, 0, 1, depth + 1);
            break;
        case TAG.AssignmentExpression: {
            const op = operatorName(ASSIGNMENT_OPERATORS, field(id, 2), "assignment");
            emit(pad + `AssignmentExpression(${op})`);
            walk(field(id, 0), depth + 1);
            walk(field(id, 1), depth + 1);
            break;
        }
        case TAG.ConditionalExpression:
            emit(pad + "ConditionalExpression");
            walk(field(id, 0), depth + 1);
            walk(field(id, 1), depth + 1);
            walk(field(id, 2), depth + 1);
            break;
        case TAG.SequenceExpression:
            emit(pad + "SequenceExpression");
            walkList(id, 0, 1, depth + 1);
            break;
        case TAG.IfStatement: {
            emit(pad + "IfStatement");
            walk(field(id, 0), depth + 1);
            walk(field(id, 1), depth + 1);
            const alternate = field(id, 2);
            if (alternate !== NO_NODE) {
                emit(pad + "  Else:");
                walk(alternate, depth + 2);
            }
            break;
        }
        case TAG.WhileStatement:
            emit(pad + "WhileStatement");
            walk(field(id, 0), depth + 1);
            walk(field(id, 1), depth + 1);
            break;
        case TAG.DoWhileStatement:
            emit(pad + "DoWhileStatement");
            walk(field(id, 0), depth + 1);
            walk(field(id, 1), depth + 1);
            break;
        case TAG.ThrowStatement:
            emit(pad + "ThrowStatement");
            walk(field(id, 0), depth + 1);
            break;
        case TAG.DebuggerStatement:
            emit(pad + "DebuggerStatement");
            break;
        case TAG.BreakStatement:
        case TAG.ContinueStatement: {
            emit(pad + (tag === TAG.BreakStatement ? "BreakStatement" : "ContinueStatement"));
            const label = field(id, 0);
            if (label !== NO_NODE) walk(label, depth + 1);
            break;
        }
        case TAG.LabeledStatement:
            emit(pad + "LabeledStatement");
            walk(field(id, 0), depth + 1);
            walk(field(id, 1), depth + 1);
            break;
        case TAG.SwitchStatement:
            emit(pad + "SwitchStatement");
            walk(field(id, 0), depth + 1);
            walkList(id, 1, 2, depth + 1);
            break;
        case TAG.SwitchCase: {
            const test = field(id, 0);
            if (test === NO_NODE) {
                emit(pad + "SwitchCase(default)");
            } else {
                emit(pad + "SwitchCase");
                walk(test, depth + 1);
            }
            emit(pad + "  Consequent:");
            walkList(id, 1, 2, depth + 2);
            break;
        }
        case TAG.TryStatement: {
            emit(pad + "TryStatement");
            walk(field(id, 0), depth + 1);
            const handler = field(id, 1);
            if (handler !== NO_NODE) walk(handler, depth + 1);
            const finalizer = field(id, 2);
            if (finalizer !== NO_NODE) {
                emit(pad + "  Finally:");
                walk(finalizer, depth + 2);
            }
            break;
        }
        case TAG.CatchClause: {
            const param = field(id, 0);
            emit(pad + "CatchClause");
            if (param !== NO_NODE) walk(param, depth + 1);
            walk(field(id, 1), depth + 1);
            break;
        }
        case TAG.WithStatement:
            emit(pad + "WithStatement");
            walk(field(id, 0), depth + 1);
            walk(field(id, 1), depth + 1);
            break;
        case TAG.ForStatement: {
            emit(pad + "ForStatement");
            const labels = ["Init:", "Test:", "Update:"];
            for (let slot = 0; slot < 3; slot++) {
                const part = field(id, slot);
                if (part !== NO_NODE) {
                    emit(pad + "  " + labels[slot]);
                    walk(part, depth + 2);
                }
            }
            walk(field(id, 3), depth + 1);
            break;
        }
        case TAG.ForInStatement:
        case TAG.ForOfStatement:
            emit(pad + (tag === TAG.ForInStatement ? "ForInStatement" : "ForOfStatement"));
            walk(field(id, 0), depth + 1);
            walk(field(id, 1), depth + 1);
            walk(field(id, 2), depth + 1);
            break;
        default:
            throw new Error(`unknown tag ${tag}`);
    }
}
try {
    walk(root);
} finally {
    flush();
}
