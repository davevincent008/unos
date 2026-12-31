// 嵌套到解析器的上限时，两个绑定都不能耗尽调用栈：WebAssembly 与 JavaScript 共用一个比原生线程小的栈。
import assert from "node:assert/strict";
import { test } from "node:test";
import { errors, parse } from "./bindings.mjs";
import { SHAPES, deepest, isTooDeep, parseNested } from "./cases.mjs";

for (const shape of SHAPES) {
    const [lang, prefix, open, , close, suffix] = shape;
    test(`${lang}: ${prefix}${open}…${close}${suffix}`, () => {
        assert.ok(isTooDeep(parseNested(parse, shape, 1000)));
        // 至少是上限的三分之一
        const { depth, file } = deepest(parse, shape);
        assert.deepStrictEqual(errors(file), []);
        // 建树也不能耗尽调用栈
        assert.equal(file.program.body.length, 1);
        assert.ok(depth >= 84, `accepts only ${depth} levels`);
    });
}
