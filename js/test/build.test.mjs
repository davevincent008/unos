import assert from "node:assert/strict";
import { test } from "node:test";
import { b } from "../build.mjs";
import { CHILD_KEYS, walk } from "../walk.mjs";
import { parse } from "./bindings.mjs";

const program = (source, lang = "js") => {
    const file = parse(source, { lang });
    assert.deepStrictEqual(file.diagnostics, []);
    return file.program;
};
const expression = (source) => program(`(${source});`).body[0].expression.expression;

/** 去掉位置，只比较形状。 */
const shape = (root) => {
    const copy = structuredClone(root);
    walk(copy, { enter: (node) => void Object.assign(node, { start: 0, end: 0 }) });
    return copy;
};

const a = b.Identifier({ name: "a" });

test("has a function for every node type", () => {
    assert.deepStrictEqual(Object.keys(b), Object.keys(CHILD_KEYS));
});

test("fills in the fields that are left out", () => {
    assert.deepStrictEqual(b.CallExpression({ callee: a }), {
        type: "CallExpression",
        start: 0,
        end: 0,
        callee: a,
        arguments: [],
        optional: false,
    });
    assert.deepStrictEqual(b.ReturnStatement(), { type: "ReturnStatement", start: 0, end: 0, argument: null });
    // 只有一种取值的字段
    assert.equal(b.UnaryExpression({ operator: "!", argument: a }).prefix, true);
    assert.equal(b.UpdateExpression({ operator: "++", argument: a }).prefix, false);
    // 每次新建数组
    b.ArrayExpression().elements.push(a);
    assert.deepStrictEqual(b.ArrayExpression().elements, []);
});

test("keeps the fields that are given", () => {
    const call = b.CallExpression({ callee: a, optional: true, start: 1, end: 4 });
    assert.deepStrictEqual([call.optional, call.start, call.end], [true, 1, 4]);
    // 只在 TypeScript 中输出的字段不自动加上
    assert.deepStrictEqual(Object.keys(a), ["type", "start", "end", "name"]);
    assert.equal(b.Identifier({ name: "a", optional: true }).optional, true);
    // 值为 undefined 视为没写，null 不是。Yuku 会用 undefined 盖掉默认值
    const literal = b.Literal({ value: null, raw: undefined, regex: undefined });
    assert.deepStrictEqual(literal, { type: "Literal", start: 0, end: 0, value: null, raw: "null" });
    assert.deepStrictEqual(b.CallExpression({ callee: a, arguments: undefined }).arguments, []);
    assert.deepStrictEqual(Object.keys(b.Identifier({ name: "a", optional: undefined })), Object.keys(a));
    // 种类总是所调用的那种。Yuku 会留下旧节点的种类
    const converted = b.NewExpression({ ...b.CallExpression({ callee: a, arguments: [a] }) });
    assert.equal(converted.type, "NewExpression");
    assert.deepStrictEqual(converted.arguments, [a]);
    // 不修改传入的对象
    const fields = Object.freeze({ value: 1 });
    assert.equal(b.Literal(fields).raw, "1");
});

test("requires the fields that have no default", () => {
    const cases = [
        [() => b.Identifier(), /b\.Identifier: 'name' is required/],
        // 区分两种成员访问
        [() => b.MemberExpression({ object: a, property: a }), /b\.MemberExpression: 'computed' is required/],
        // Yuku 补上 null，得到没有体的函数
        [() => b.FunctionDeclaration({ id: a }), /b\.FunctionDeclaration: 'body' is required/],
        [() => b.ArrowFunctionExpression({}), /b\.ArrowFunctionExpression: 'body' is required/],
        [() => b.TSModuleDeclaration({ id: a }), /b\.TSModuleDeclaration: 'kind' is required/],
        [() => b.TSMappedType({ key: a }), /b\.TSMappedType: 'constraint' is required/],
        [() => b.Literal({}), /b\.Literal: 'value' is required/],
        // 不能是 null 的字段写成 null，同样视为没写
        [() => b.IfStatement({ test: null, consequent: a }), /b\.IfStatement: 'test' is required/],
        [() => b.TSMappedType({ key: a, constraint: null }), /b\.TSMappedType: 'constraint' is required/],
    ];
    for (const [build, message] of cases) assert.throws(build, { name: "TypeError", message });
});

test("derives fields from others", () => {
    // Yuku 总是 false
    assert.equal(b.ArrowFunctionExpression({ body: a }).expression, true);
    assert.equal(b.ArrowFunctionExpression({ body: b.BlockStatement() }).expression, false);
    const id = b.Identifier({ name: "global" });
    assert.equal(b.TSModuleDeclaration({ id, kind: "global" }).global, true);
    assert.equal(b.TSModuleDeclaration({ id, kind: "namespace" }).global, false);
    // 写明的优先
    assert.equal(b.ArrowFunctionExpression({ body: a, expression: false }).expression, false);
});

test("literals get the source text of their value", () => {
    const strings = ["", "a", "it's", '"', "\\", "\n\r\t\0", "\u2028\u2029", "中文😀", "\ud800", "</script>"];
    const numbers = [0, 1, 0.2, 1e21, 1e-7, 5e-324, Number.MAX_VALUE, 2 ** 53];
    const values = [...strings, ...numbers, 0n, 123n, 2n ** 80n, true, false, null];
    const patterns = [/a/, /a\/b/gimsuy, /[\/]\n/v, new RegExp("/"), new RegExp("")];
    for (const value of [...values, ...patterns]) {
        const literal = b.Literal({ value });
        const parsed = expression(literal.raw);
        // 正则的标志在源码中可以是任意次序，这里总按 `flags` 的次序
        assert.deepStrictEqual(shape(literal), shape(parsed), literal.raw);
        assert.deepStrictEqual(Object.keys(literal), Object.keys(parsed));
    }
    const raws = [0.2, "a", 1n, /a/g].map((value) => b.Literal({ value }).raw);
    assert.deepStrictEqual(raws, ["0.2", '"a"', "1n", "/a/g"]);
    // 写明的优先
    assert.equal(b.Literal({ value: 16, raw: "0x10" }).raw, "0x10");
    assert.deepStrictEqual(b.Literal({ value: 16n, raw: "0x10n" }).bigint, "16");
    // 运行环境不支持的正则
    assert.equal(b.Literal({ value: null, regex: { pattern: "(?a)", flags: "g" } }).raw, "/(?a)/g");
});

test("values that are not literals throw", () => {
    for (const value of [-1, -0, NaN, Infinity, -Infinity, -1n])
        assert.throws(() => b.Literal({ value }), { name: "TypeError", message: /are not literals/ });
    for (const value of [{}, [], Symbol(), () => {}])
        assert.throws(() => b.Literal({ value }), { name: "TypeError", message: /must be a primitive value/ });
    // 数值字面量可以溢出，这时要写明 `raw`
    assert.deepStrictEqual(shape(expression("1e999")), b.Literal({ value: Infinity, raw: "1e999" }));
});

test("built nodes have the shape the parser gives", () => {
    const x = b.Identifier({ name: "x" });
    const pow = b.MemberExpression({
        object: b.Identifier({ name: "Math" }),
        property: b.Identifier({ name: "pow" }),
        computed: false,
    });
    const body = b.CallExpression({ callee: pow, arguments: [x, b.Literal({ value: 2 })] });
    const square = b.VariableDeclaration({
        kind: "const",
        declarations: [
            b.VariableDeclarator({
                id: b.Identifier({ name: "square" }),
                init: b.ArrowFunctionExpression({ params: [x], body }),
            }),
        ],
    });
    const parsed = program("const square = (x) => Math.pow(x, 2);");
    assert.deepStrictEqual(shape(parsed), b.Program({ sourceType: "module", body: [square] }));
});

test("works with the edits of walk", () => {
    const root = program("total * RATE; done();");
    walk(root, {
        Identifier(node, ctx) {
            if (node.name === "RATE") ctx.replace(b.Literal({ value: 0.2 }));
        },
        ExpressionStatement(node, ctx) {
            if (ctx.index === 0) ctx.insertBefore(b.DebuggerStatement());
        },
    });
    assert.deepStrictEqual(shape(root), shape(program("debugger; total * 0.2; done();")));
});
