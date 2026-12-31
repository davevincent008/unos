// 单独一个文件：`node --test` 为每个文件启动一个进程，占用的内存不受其他测试影响。
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { test } from "node:test";
import { bindWasm } from "../wasm.mjs";

const bindings = {
    "native addon": () => createRequire(import.meta.url)("../native/unos.node").parse,
    WebAssembly: () =>
        bindWasm(new WebAssembly.Module(readFileSync(new URL("../unos.wasm", import.meta.url)))),
};

// 工具常在同步循环中解析许多文件，期间不回到事件循环。不再使用的结果必须能在循环中回收：原生插件如果返回
// 由 Rust 分配的外部内存，它要等回到事件循环才释放，占用会涨到全部结果之和。
for (const [name, load] of Object.entries(bindings)) {
    test(`${name}: a synchronous loop does not retain unused results`, () => {
        const parse = load();
        const source = "f(a, b);\n".repeat(5000);
        parse(source, 0);
        const before = process.memoryUsage().rss;
        let total = 0;
        let peak = 0;
        while (total < 600e6) {
            total += parse(source, 0).length;
            peak = Math.max(peak, process.memoryUsage().rss - before);
        }
        const mb = (bytes) => Math.round(bytes / 1e6);
        assert.ok(peak < total / 2, `grew by ${mb(peak)} MB while parsing ${mb(total)} MB of results`);
    });
}
