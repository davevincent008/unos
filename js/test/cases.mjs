// Node.js 与浏览器共用的输入。浏览器直接加载这个文件，不能使用 Node.js 的模块。

// [语言, 前缀, 每层的开头, 核心, 每层的结尾, 后缀]。各种写法每层计 1 至 3 级。
export const SHAPES = [
    ["js", "", "(", "a", ")", ""],
    ["js", "", "[", "a", "]", ""],
    ["js", "a = ", "{ a: ", "a", " }", ""],
    ["js", "", "f(", "a", ")", ""],
    ["js", "", "!", "a", "", ""],
    ["js", "", "a ? ", "a", " : a", ""],
    ["js", "", "`${", "a", "}`", ""],
    ["js", "", "a => ", "a", "", ""],
    ["js", "", "(a = ", "a", ") => a", ""],
    ["js", "", "async (a = ", "a", ") => a", ""],
    ["js", "a = ", "function () { return ", "a", " }", ""],
    ["js", "a = ", "class { a() { return ", "a", " } }", ""],
    ["js", "a = ", "class extends (", "a", ") {}", ""],
    ["js", "", "class A { static { ", "a", " } }", ""],
    ["js", "", "{ ", "a", " }", ""],
    ["js", "", "if (a) ", "a", "", ""],
    ["js", "", "for (a of a) { ", "a", " }", ""],
    ["js", "", "try { ", "a", " } finally {}", ""],
    ["js", "", "switch (a) { case a: ", "a", " }", ""],
    ["js", "let ", "[a = ", "a", "]", " = a"],
    ["js", "", "[", "a", "]", " = a"],
    ["jsx", "", "<a>", "a", "</a>", ""],
    ["jsx", "", "<a a={", "a", "} />", ""],
    ["ts", "", "<T>(a: T): T => { return ", "a", " }", ""],
    ["ts", "", "f<T>(", "a", ")", ""],
    ["ts", "", "<T>", "a", "", ""],
    ["ts", "type A = ", "(", "a", ")[]", ""],
    ["ts", "type A = ", "{ a(b: ", "a", "): c }", ""],
    ["ts", "type A = ", "(a: ", "a", ") => a", ""],
    ["ts", "type A = ", "a extends a ? ", "a", " : a", ""],
    ["ts", "type A = ", "<T extends ", "a", ">() => a", ""],
    ["ts", "type A = ", "`${", "a", "}`", ""],
    ["ts", "", "namespace A { ", "a", " }", ""],
    ["ts", "a = ", "@(", "a", ") class {}", ""],
    ["tsx", "", "<T,>(a: T) => ", "a", "", ""],
    ["tsx", "", "<A<T> a={", "a", "} />", ""],
];

/** 把写法 `shape` 嵌套 `depth` 层后解析。 */
export const parseNested = (parse, [lang, prefix, open, core, close, suffix], depth) =>
    parse(prefix + open.repeat(depth) + core + close.repeat(depth) + suffix, { lang });

export const isTooDeep = (file) =>
    file.diagnostics.some(({ message }) => message === "nesting depth exceeds the parser limit of 256");

/** 从深到浅找到能接受的最大层数。 */
export function deepest(parse, shape) {
    let depth = 256;
    let file;
    while (isTooDeep((file = parseNested(parse, shape, depth)))) depth--;
    return { depth, file };
}

// [源码, 选项]：每种 ESTree 节点，各种语言、源类型与提案，多处错误，非 ASCII，以及 JSON 之外的值。
const SOURCES = [
    ["", {}],
    ["#!/usr/bin/env node\n// a\nlet b = c; /* d */", {}],
    ["with (a) b; <!-- c", { sourceType: "script" }],
    ["return new.target;", { path: "a.cjs" }],
    ["a = [0xFFn, 1e999, 0.1, /b+/giu, 'c\\n', `d${e}\\u{1F600}`];", {}],
    ["class A extends B { static #a = 1; get b() { return this.#a; } static { c?.d ?? e; } }", {}],
    ["a: while (b[c]) { do { continue a; } while (d++, e); break; } debugger;", {}],
    ["for (;;) throw a; for (a in b); try {} catch (c) { new d(...e); f`g`; }", {}],
    ["import a, { b as c } from 'd' with { e: 'f' }; export * as g from 'h'; export { c }; await import('i');", {}],
    ["export default async function* () { for await (const { a, ...b } of c) yield* a; }", {}],
    ["<a.b c={d} {...e}>f &amp; <></></a.b>;", { lang: "jsx" }],
    ["<a:b>{...c}{/* d */}</a:b>;", { lang: "jsx" }],
    ["enum A { B = 1 } abstract class C<T> implements D { constructor(private a?: T) { super(); } }", { lang: "ts" }],
    ["type A<B> = B extends (infer C)[] ? { readonly [K in keyof C]?: C[K] } : never;", { path: "a.ts" }],
    ["interface A extends B.C { a: null; (): this; new (): 1; [b: string]: [c?: D, ...E[]] | [F?] & G; }", { lang: "ts" }],
    ["abstract class A { abstract a: B; abstract accessor b: C; accessor c; abstract d(); e(); }", { lang: "ts" }],
    ["import a = require('b'); a<C>; a! satisfies D; declare function e(f): f is G; export = a;", { path: "a.cts" }],
    ["type A = new () => typeof a.b | import('c').D;", { lang: "ts" }],
    ["export as namespace A; export const b: C;", { lang: "dts" }],
    ["const a = <T,>(b: T) => <A<T> c={b as any} />;", { path: "a.tsx" }],
    ["declare module 'a' { export const b: unique symbol; }", { path: "a.d.ts" }],
    ["@a class B {} using c = d; import defer * as e from 'f';", {
        proposals: ["decorators", "explicit-resource-management", "import-defer"],
    }],
    ["let a = ;\nlet 名 = '😀';\nlet 名;\nthis = 1;\nf(", { path: "src/a.js" }],
    ["let a: = 1; interface { b } class C { d( }", { lang: "ts" }],
    ["'\ud800' + '𠮷' + é; // \udc00", {}],
    // 远大于输入缓冲的初始大小，非 ASCII 使它在写入途中扩大
    ["f(a, '汉字');\n".repeat(3000), {}],
];

const describe = ({ path, source, lang, sourceType, program, comments, diagnostics }) =>
    JSON.stringify({ path, source, lang, sourceType, program, comments, diagnostics }, (_, value) =>
        typeof value === "bigint" ? `${value}n` : value,
    );

// 每个 token 的种类、位置与标记。
const describeTokens = ({ tokens }) =>
    Array.from({ length: tokens.length }, (_, i) => [
        tokens.kind(i),
        tokens.start(i),
        tokens.end(i),
        tokens.newlineBefore(i) + 2 * tokens.escaped(i) + 4 * tokens.invalidEscape(i) + 8 * tokens.loneSurrogate(i),
    ]).join(" ");

// 遍历并修改：换掉、删除与插入节点，返回访问次序与修改后的树。
function editTree(parse, walk, b) {
    const { program } = parse("debugger; a(`1${b}2${c}3`, ...d); function f() {}");
    const trace = [];
    walk(program, {
        enter: ({ type }, { key, index }) => void trace.push([type, key, index]),
        DebuggerStatement: (_, ctx) => ctx.remove(),
        Identifier: (node, ctx) => node.name === "b" && ctx.replace(b.Literal({ value: 1 })),
        Function: (node, ctx) => ctx.insertAfter(b.EmptyStatement()),
    });
    return JSON.stringify([trace, program]);
}

/** 解析全部输入，返回 `[名称, 结果]` 的列表；结果是文本，抛出异常时是异常的文案。 */
export function runCases(parse, walk, b) {
    const results = [];
    const run = (name, result) => {
        try {
            results.push([name, result()]);
        } catch (error) {
            results.push([name, `threw ${error}`]);
        }
    };
    for (const [source, options] of SOURCES)
        run(`${JSON.stringify(options)} ${JSON.stringify(source.slice(0, 40))}`, () => {
            const file = parse(source, { ...options, tokens: true });
            return `${describe(file)} ${describeTokens(file)}`;
        });
    for (const shape of SHAPES) {
        const [lang, prefix, open, , close, suffix] = shape;
        run(`${lang}: ${prefix}${open}…${close}${suffix}`, () => {
            const { depth, file } = deepest(parse, shape);
            const tooDeep = parseNested(parse, shape, 1000).diagnostics;
            return `${depth} ${describe(file)} ${JSON.stringify(tooDeep)}`;
        });
    }
    run("walk", () => editTree(parse, walk, b));
    return results;
}
