// 测试共用：两个绑定。先运行 build_npm 示例构建二进制文件。
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { createParse } from "../parse.mjs";
import { bindWasm } from "../wasm.mjs";

export const wasmBytes = readFileSync(new URL("../unos.wasm", import.meta.url));
const native = createRequire(import.meta.url)("../native/unos.node").parse;
const wasmBinding = bindWasm(new WebAssembly.Module(wasmBytes));
export const wasm = createParse(wasmBinding);

/**
 * 用两个绑定解析，断言返回的字节相同。语法树、注释与诊断都由这些字节生成，不必再逐个比较；Node.js 22 的
 * `deepStrictEqual` 比较嵌套很深的树时也会耗尽调用栈。
 */
export const parse = createParse((source, options) => {
    const wire = native(source, options);
    const other = wasmBinding(source, options);
    assert.ok(Buffer.compare(wire, other) === 0, `bindings differ for ${source.slice(0, 80)}`);
    return wire;
});

/** 诊断写成 `[文案, 所在的源码]`。 */
export const errors = (file) =>
    file.diagnostics.map(({ message, start, end }) => [message, file.source.slice(start, end)]);
