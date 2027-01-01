import assert from "node:assert/strict";
import { test } from "node:test";
import { CHILD_KEYS, walk } from "../walk.mjs";
import { parse } from "./bindings.mjs";

const program = (source, lang = "ts") => {
    const file = parse(source, { lang });
    assert.deepStrictEqual(file.diagnostics, []);
    return file.program;
};

const node = (type, fields) => ({ type, start: 0, end: 0, ...fields });
const id = (name) => node("Identifier", { name });
const statement = (name) => node("ExpressionStatement", { expression: id(name) });

/** 各标识符的名称，按访问次序。 */
function names(root) {
    const found = [];
    walk(root, { Identifier: ({ name }) => void found.push(name) });
    return found;
}

/** 用 `visitors` 修改 `source` 的树，返回剩下的标识符。 */
function edit(source, visitors) {
    const root = program(source);
    walk(root, visitors);
    return names(root);
}

test("enters and leaves every node, with typed handlers inside", () => {
    const trace = [];
    const log = (name) => (node) => void trace.push(`${name} ${node.type}`);
    walk(program("f(x);"), {
        CallExpression: { enter: log("typed enter"), leave: log("typed leave") },
        enter: log("enter"),
        leave: log("leave"),
    });
    assert.deepStrictEqual(trace, [
        "enter Program",
        "enter ExpressionStatement",
        "enter CallExpression",
        "typed enter CallExpression",
        "enter Identifier",
        "leave Identifier",
        "enter Identifier",
        "leave Identifier",
        "typed leave CallExpression",
        "leave CallExpression",
        "leave ExpressionStatement",
        "leave Program",
    ]);
});

test("visits children in source order", () => {
    const cases = [
        ["a + b * c;", "a b c"],
        // Yuku 先访问全部文本，再访问全部表达式
        ["`1${a}2${b}3`;", "a b"],
        ["f<A>(b); new C<D>(e); g<H>`${i}`;", "f A b C D e g H i"],
        ["function f<A>(b: C): D { e; }", "f A b C D e"],
        ["@a class B<C> extends D<E> implements F { @g h: I = j; }", "a B C D E F g h I j"],
        ["type A = `1${B}2${C}3`; <D>e;", "A B C D e"],
        ["do a; while (b); for (c of d) e;", "a b c d e"],
    ];
    for (const [source, expected] of cases)
        assert.equal(names(program(source)).join(" "), expected, source);

    const parts = [];
    const visit = ({ type }, { key, index }) => void parts.push(`${type} ${key} ${index}`);
    walk(program("`1${a}2`;").body[0].expression, { TemplateElement: visit, Identifier: visit });
    assert.deepStrictEqual(parts, [
        "TemplateElement quasis 0",
        "Identifier expressions 0",
        "TemplateElement quasis 1",
    ]);
});

test("reports the position", () => {
    const positions = [];
    const root = program("f(a, b);");
    walk(root, {
        enter: (node, { parent, key, index, ancestors }) =>
            void positions.push([node.type, parent?.type, key, index, typeof ancestors]),
        Identifier(node, ctx) {
            assert.equal(ctx.ancestors()[0], root);
            assert.equal(ctx.ancestors().at(-1), ctx.parent);
            assert.equal(ctx.ancestors().length, 3);
        },
    });
    assert.deepStrictEqual(positions, [
        ["Program", undefined, null, null, "function"],
        ["ExpressionStatement", "Program", "body", 0, "function"],
        ["CallExpression", "ExpressionStatement", "expression", null, "function"],
        ["Identifier", "CallExpression", "callee", null, "function"],
        ["Identifier", "CallExpression", "arguments", 0, "function"],
        ["Identifier", "CallExpression", "arguments", 1, "function"],
    ]);
});

test("runs several visitors in one pass", () => {
    const trace = [];
    const visitor = (name) => ({
        Identifier: {
            enter: () => void trace.push(`enter ${name}`),
            leave: () => void trace.push(`leave ${name}`),
        },
    });
    walk(program("a;"), [visitor(1), visitor(2)]);
    assert.deepStrictEqual(trace, ["enter 1", "enter 2", "leave 2", "leave 1"]);
    walk(program("a;"), []);
});

test("aliases stand for several types and run outside typed handlers", () => {
    const types = [];
    const log = ({ type }) => void types.push(type);
    walk(program("function f() {} (() => a); class B {} let c: string | [d?: E, ...F[]];"), {
        Function: log,
        Class: log,
        TSType: log,
    });
    assert.deepStrictEqual(types, [
        "FunctionDeclaration",
        "ArrowFunctionExpression",
        "ClassDeclaration",
        "TSUnionType",
        "TSStringKeyword",
        "TSTupleType",
        "TSNamedTupleMember",
        "TSTypeReference",
        "TSRestType",
        "TSArrayType",
        "TSTypeReference",
    ]);

    const trace = [];
    const hooks = (name) => ({
        enter: () => void trace.push(`enter ${name}`),
        leave: () => void trace.push(`leave ${name}`),
    });
    walk(program("function f() {}"), {
        FunctionDeclaration: hooks("type"),
        Function: hooks("alias"),
    });
    assert.deepStrictEqual(trace, ["enter alias", "enter type", "leave type", "leave alias"]);
});

test("skip leaves out the children, stop ends the walk", () => {
    const seen = [];
    walk(program("f(a); b; c;"), {
        CallExpression: { enter: (_, ctx) => ctx.skip(), leave: () => void seen.push("leave") },
        Identifier({ name }, ctx) {
            seen.push(name);
            if (name === "b") ctx.stop();
        },
        leave: ({ type }) => void seen.push(type),
    });
    assert.deepStrictEqual(seen, ["leave", "CallExpression", "ExpressionStatement", "b"]);
    // 在 `leave` 中调用 `skip` 没有作用。Yuku 会跳过下一个节点的子节点
    const all = [];
    walk(program("a; b;"), {
        ExpressionStatement: { leave: (_, ctx) => ctx.skip() },
        Identifier: ({ name }) => void all.push(name),
    });
    assert.deepStrictEqual(all, ["a", "b"]);
});

test("replace visits the new node", () => {
    const seen = [];
    const rename = ({ name }, ctx) => {
        seen.push(name);
        if (name === "a") ctx.replace(id("b"));
    };
    assert.deepStrictEqual(edit("a; c;", { Identifier: rename }), ["b", "c"]);
    assert.deepStrictEqual(seen, ["a", "b", "c"]);
    // 换上的节点对全部访问者从头开始
    const trace = [];
    edit("a;", [
        {
            Identifier(node, ctx) {
                trace.push(`1 ${node.name}`);
                if (node.name === "a") ctx.replace(id("b"));
            },
        },
        { Identifier: ({ name }) => void trace.push(`2 ${name}`) },
    ]);
    assert.deepStrictEqual(trace, ["1 a", "1 b", "2 b"]);
    // 换成多个节点，各访问一次
    const statements = [];
    const split = ({ expression: { name } }, ctx) => {
        statements.push(name);
        if (name === "a") ctx.replace([statement("b"), statement("c")]);
    };
    assert.deepStrictEqual(edit("a; d;", { ExpressionStatement: split }), ["b", "c", "d"]);
    assert.deepStrictEqual(statements, ["a", "b", "c", "d"]);
    // 换上的节点都跳过时，接着访问下一个兄弟节点
    statements.length = 0;
    const splitOnce = (node, ctx) => {
        split(node, ctx);
        ctx.skip();
    };
    assert.deepStrictEqual(edit("a; d;", { ExpressionStatement: splitOnce }), ["b", "c", "d"]);
    assert.deepStrictEqual(statements, ["a", "d"]);
    // 在 `leave` 中替换
    const leave = ({ name }, ctx) => name === "a" && ctx.replace(id("b"));
    assert.deepStrictEqual(edit("f(a);", { Identifier: { leave } }), ["f", "b"]);
});

test("replace with skip wraps a node", () => {
    const wrap = (inner, ctx) => {
        ctx.replace(node("CallExpression", { callee: id("w"), arguments: [inner], optional: false }));
        ctx.skip();
    };
    assert.deepStrictEqual(edit("a; f(b);", { Identifier: wrap }), ["w", "a", "w", "f", "w", "b"]);
    assert.throws(
        () => edit("a;", { Identifier: ({ name }, ctx) => ctx.replace(id(`${name}_`)) }),
        /replaced 64 times in one place/,
    );
});

test("remove takes the node out of its field", () => {
    const remove = (_, ctx) => ctx.remove();
    assert.deepStrictEqual(edit("a; debugger; b;", { DebuggerStatement: remove }), ["a", "b"]);
    const root = program("if (a) b; else c;");
    walk(root, { ExpressionStatement: (_, ctx) => ctx.key === "alternate" && ctx.remove() });
    assert.equal(root.body[0].alternate, null);
    // 删除之后不访问子节点，也不调用 `leave`；下一个节点不会漏掉
    const seen = [];
    const enter = ({ expression: { name } }, ctx) => {
        seen.push(name);
        if (name !== "c") ctx.remove();
    };
    const leave = () => void seen.push("leave");
    assert.deepStrictEqual(edit("a; b; c;", { ExpressionStatement: { enter, leave } }), ["c"]);
    assert.deepStrictEqual(seen, ["a", "b", "c", "leave"]);
});

test("insertBefore is passed over, insertAfter is visited", () => {
    const seen = [];
    const insert = ({ expression: { name } }, ctx) => {
        seen.push([name, ctx.index]);
        if (name !== "a") return;
        ctx.insertBefore(statement("before"));
        ctx.insertAfter(statement("after"));
        assert.equal(ctx.index, 1);
    };
    assert.deepStrictEqual(edit("a; b;", { ExpressionStatement: insert }), ["before", "a", "after", "b"]);
    assert.deepStrictEqual(seen, [
        ["a", 0],
        ["after", 2],
        ["b", 3],
    ]);
    // 与删除合用
    const swap = ({ expression: { name } }, ctx) => {
        if (name !== "a") return;
        ctx.insertAfter(statement("c"));
        ctx.remove();
    };
    assert.deepStrictEqual(edit("a; b;", { ExpressionStatement: swap }), ["c", "b"]);
});

test("follows direct changes to the array being visited", () => {
    // 常见的写法：遇到某个节点时在文件开头加一条语句
    const seen = [];
    const root = program("a; b; c;");
    walk(root, {
        ExpressionStatement({ expression: { name } }, ctx) {
            seen.push([name, ctx.index]);
            if (name !== "b") return;
            root.body.unshift(statement("first"));
            assert.equal(ctx.index, 2);
            ctx.replace(statement("d"));
        },
    });
    assert.deepStrictEqual(names(root), ["first", "a", "d", "c"]);
    assert.deepStrictEqual(seen, [
        ["a", 0],
        ["b", 1],
        ["d", 2],
        ["c", 3],
    ]);
});

test("edits without a place throw and leave the tree alone", () => {
    const two = [id("x"), id("y")];
    const cases = [
        ["a;", { Program: (_, ctx) => ctx.remove() }, /remove: the walk root cannot be changed/],
        ["a;", { Program: (_, ctx) => ctx.replace(id("b")) }, /replace: the walk root cannot be changed/],
        ["a;", { Program: (_, ctx) => ctx.insertAfter(id("b")) }, /insertAfter: the node is not in an array/],
        // Yuku 把 `test` 写成 null
        ["if (a) b;", { Identifier: (_, ctx) => ctx.remove() }, /'test' of IfStatement cannot be omitted/],
        ["a.b;", { Identifier: (_, ctx) => ctx.insertBefore(id("b")) }, /the node is not in an array field/],
        ["a.b;", { Identifier: (_, ctx) => ctx.replace(two) }, /several nodes need an array field/],
        ["f(a);", { Identifier: (_, ctx) => ctx.replace([]) }, /expected a node, or call remove/],
        ["f(a);", { Identifier: (_, ctx) => ctx.replace({}) }, /replace: expected an AST node/],
        ["f(a);", { Identifier: (_, ctx) => ctx.insertAfter(null) }, /insertAfter: expected an AST node/],
        // 文本总比表达式多一个，不能单独增删
        ["`1${a}2`;", { Identifier: (_, ctx) => ctx.remove() }, /the parts of a template/],
        ["`1${a}2`;", { Identifier: (_, ctx) => ctx.replace(two) }, /the parts of a template/],
        ["`1${a}2`;", { Identifier: (_, ctx) => ctx.insertBefore(id("b")) }, /the parts of a template/],
        ["type A = `1${B}2`;", { TemplateElement: (_, ctx) => ctx.remove() }, /the parts of a template/],
    ];
    for (const [source, visitors, message] of cases) {
        const root = program(source);
        const before = structuredClone(root);
        assert.throws(() => walk(root, visitors), { message }, source);
        assert.deepStrictEqual(root, before);
    }
    // 访问函数自己把节点移出了数组
    const moved = (_, ctx) => {
        ctx.parent.body.pop();
        ctx.replace(statement("b"));
    };
    assert.throws(() => edit("a;", { ExpressionStatement: moved }), /replace: the node is no longer in its array/);
    const one = { Identifier: ({ name }, ctx) => name === "a" && ctx.replace(id("b")) };
    assert.deepStrictEqual(edit("`1${a}2${c}3`;", one), ["b", "c"]);
});

test("rejects invalid arguments", () => {
    const root = program("a;");
    const cases = [
        [[{}, {}], /walk: expected an AST node/],
        [[null, {}], /walk: expected an AST node/],
        [[root, null], /visitors must be an object/],
        [[root, [undefined]], /visitors must be an object/],
        [[root, { enter: {} }], /the 'enter' visitor must be a function/],
        [[root, { Identifier: 1 }], /the 'Identifier' visitor must be a function or \{ enter, leave \}/],
        [[root, { Identifier: { enter: 1 } }], /the 'Identifier' visitor must be a function or/],
        [[root, { Identifer() {} }], /'Identifer' is not a node type or alias/],
        [[root, { constructor() {} }], /'constructor' is not a node type or alias/],
    ];
    for (const [args, message] of cases)
        assert.throws(() => walk(...args), { name: "TypeError", message });
    walk(root, { Identifier: undefined, Function: null, enter: undefined });
});

test("a walk can start inside another", () => {
    const seen = [];
    walk(program("f(a); g(b);"), {
        CallExpression(node, ctx) {
            walk(node, { Identifier: (inner) => void seen.push(inner.name) });
            assert.equal(ctx.parent.type, "ExpressionStatement");
        },
    });
    assert.deepStrictEqual(seen, ["f", "a", "g", "b"]);
});

// 深度超过上限后改用显式栈，行为必须不变：同样的修改分别放在浅处与深处。
test("edits apply the same below the recursion limit", () => {
    const source =
        "f(a, `1${b}2${c}3`, [d, , e], () => { g; debugger; h; if (i) j; else k; }, (l, m), a?.n<O>(p));";
    const trace = [];
    const visitors = {
        enter: ({ type, name }, { key, index }) => void trace.push(`enter ${type} ${name} ${key} ${index}`),
        leave: ({ type }, ctx) => {
            trace.push(`leave ${type} ${ctx.key} ${ctx.index}`);
            ctx.skip();
        },
        DebuggerStatement: (_, ctx) => ctx.remove(),
        ExpressionStatement({ expression: { name } }, ctx) {
            if (ctx.key === "alternate") ctx.remove();
            if (name === "g") ctx.replace([statement("x"), statement("y")]);
            if (name === "h") {
                ctx.insertBefore(statement("before"));
                ctx.insertAfter(statement("after"));
            }
        },
        Identifier: {
            enter({ name }, ctx) {
                if (name === "b" || name === "d") ctx.replace(id("z"));
                if (name !== "e") return;
                ctx.replace(node("SpreadElement", { argument: id("skipped") }));
                ctx.skip();
            },
            leave: ({ name }, ctx) => name === "l" && ctx.replace(id("m")),
        },
        TSTypeParameterInstantiation: (_, ctx) => ctx.skip(),
    };
    const shallow = program(source).body[0].expression;
    const deep = structuredClone(shallow);
    walk(node("ParenthesizedExpression", { expression: shallow }), visitors);
    const expected = trace.splice(0);

    let root = node("ParenthesizedExpression", { expression: deep });
    for (let i = 0; i < 1000; i++) root = node("TSNonNullExpression", { expression: root });
    walk(root, visitors);
    const from = trace.findIndex((line) => line.startsWith("enter Parenthesized"));
    const to = trace.findLastIndex((line) => line.startsWith("leave Parenthesized"));
    const strip = (line) => line.replace(/(Parenthesized\w+ ).*/, "$1");
    assert.deepStrictEqual(trace.slice(from, to + 1).map(strip), expected.map(strip));
    assert.deepStrictEqual(deep, shallow);
    assert.ok(expected.length > 60);

    // 在深处停止
    let count = 0;
    walk(root, { Identifier: (_, ctx) => (count++, ctx.stop()), leave: () => void count++ });
    assert.equal(count, 1);
});

test("long chains do not exhaust the call stack", () => {
    const length = 100_000;
    const root = program(`x${" + a".repeat(length)};`);
    let count = 0;
    walk(root, {
        enter: () => void count++,
        Identifier: ({ name }, ctx) => name === "a" && ctx.replace(id("b")),
    });
    // Program、语句、各次运算、`x`，以及各个 `a` 与换上的 `b`
    assert.equal(count, 2 + length + 1 + 2 * length);
    assert.equal(names(root).filter((name) => name === "b").length, length);
});

test("lists the child fields of every type", () => {
    assert.deepStrictEqual(CHILD_KEYS.CallExpression, ["callee", "typeArguments", "arguments"]);
    assert.deepStrictEqual(CHILD_KEYS.Literal, []);
    assert.equal(CHILD_KEYS.constructor, undefined);
});
