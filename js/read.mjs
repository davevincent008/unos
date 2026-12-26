import { readFileSync } from "node:fs";
import { parseArgs } from "node:util";
import { ABSENT_TEXT, enumName, FLAGS, flagNames, NO_NODE, WireReader } from "./wire.mjs";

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

// ignoreBOM: true keeps a leading U+FEFF, which the parser counts in its offsets.
const utf8 = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });
const ast = new WireReader(
    readFileSync("out/ast.bin"),
    utf8.decode(readFileSync("out/source.js")),
);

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
    const { name, children, scalars } = ast.shape(id);
    const values = scalars.map(({ kind, at }) => scalar(id, kind, at));
    emit(pad + (values.length === 0 ? name : `${name}(${values.join(", ")})`));

    // Printed after the layout fields, like the Rust debug tree.
    const signature = [];
    ast.forEachSignatureNode(id, (child, fieldName) => signature.push([fieldName, child]));
    const labelled =
        children.filter(({ kind }) => kind !== "node").length + signature.length > 1;
    for (const { name: fieldName, kind, at } of children) {
        if (kind === "node") {
            walk(ast.field(id, at), depth + 1);
            continue;
        }
        if (kind === "node?" && ast.field(id, at) === NO_NODE) continue;
        const childDepth = labelled ? depth + 2 : depth + 1;
        if (labelled) emit(pad + `  ${fieldName}:`);
        if (kind === "node?") walk(ast.field(id, at), childDepth);
        else ast.forEachInList(id, at, (child) => walk(child, childDepth));
    }
    for (const [fieldName, child] of signature) {
        if (labelled) emit(pad + `  ${fieldName}:`);
        walk(child, labelled ? depth + 2 : depth + 1);
    }
}

function scalar(id, kind, at) {
    if (kind === "text") return JSON.stringify(ast.text(id, at));
    if (kind === "text?")
        return ast.field(id, at) === ABSENT_TEXT ? "absent" : JSON.stringify(ast.text(id, at));
    if (kind === "f64") return String(ast.f64(id, at));
    const value = ast.field(id, at);
    if (kind === "bool") {
        if (value > 1) throw new Error(`invalid boolean ${value}`);
        return String(value === 1);
    }
    return Object.hasOwn(FLAGS, kind) ? flagNames(kind, value) : enumName(kind, value);
}

try {
    walk(ast.root);
} finally {
    flush();
}
