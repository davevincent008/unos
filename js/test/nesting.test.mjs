// 嵌套到解析器的上限时，两个绑定都不能耗尽调用栈：WebAssembly 与 JavaScript 共用一个比原生线程小的栈。
import assert from "node:assert/strict";
import { test } from "node:test";
import { errors, parse } from "./bindings.mjs";

// [语言, 前缀, 每层的开头, 核心, 每层的结尾, 后缀]。各种写法每层计 1 至 3 级。
const SHAPES = [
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

for (const [lang, prefix, open, core, close, suffix] of SHAPES) {
    test(`${lang}: ${prefix}${open}…${close}${suffix}`, () => {
        const nested = (depth) =>
            parse(prefix + open.repeat(depth) + core + close.repeat(depth) + suffix, { lang });
        const isTooDeep = (file) =>
            errors(file).some(([message]) => message === "nesting depth exceeds the parser limit of 256");
        assert.ok(isTooDeep(nested(1000)));
        // 从深到浅找到能接受的最大层数，至少是上限的三分之一。
        let depth = 256;
        while (isTooDeep(nested(depth))) depth--;
        const file = nested(depth);
        assert.deepStrictEqual(errors(file), []);
        // 建树也不能耗尽调用栈
        assert.equal(file.program.body.length, 1);
        assert.ok(depth >= 84, `accepts only ${depth} levels`);
    });
}
