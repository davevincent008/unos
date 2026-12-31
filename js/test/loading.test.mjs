// 绑定与入口的加载。
import assert from "node:assert/strict";
import { cpSync, mkdtempSync, readdirSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";
import { bindWasm } from "../wasm.mjs";
import { parse, wasm, wasmBytes } from "./bindings.mjs";

const packageRoot = fileURLToPath(new URL("..", import.meta.url));

test("results stay valid while WebAssembly memory grows and is reused", () => {
    const small = wasm("a; // b");
    // 远大于初始内存；非 ASCII 使输入缓冲在写入途中扩大
    const line = "f(a, '汉字');\n";
    const large = wasm(line.repeat(100_000));
    const again = wasm("c");
    assert.equal(small.program.body[0].expression.name, "a");
    assert.equal(small.comments[0].value, " b");
    assert.equal(large.program.body.length, 100_000);
    assert.equal(large.program.end, line.length * 100_000);
    assert.equal(large.program.body.at(-1).expression.arguments[1].value, "汉字");
    assert.equal(again.program.body[0].expression.name, "c");
});

test("agrees on sources of different sizes and widths", () => {
    for (const name of ["a", "é", "汉", "𠮷"])
        for (const count of [1, 7, 1000, 20_000]) {
            const file = parse(`${name};`.repeat(count));
            assert.equal(file.program.body.length, count);
            assert.equal(file.program.body.at(-1).expression.name, name);
        }
});

test("WebAssembly recovers after a trap", () => {
    // 执行中止后，绑定重建实例。用嵌套的解析耗尽调用栈。
    const binding = bindWasm(new WebAssembly.Module(wasmBytes));
    const deep = "(".repeat(255) + "a" + ")".repeat(255);
    let overflowed = false;
    const recurse = () => {
        try {
            recurse();
        } catch (error) {
            if (!(error instanceof RangeError)) throw error;
        }
        if (overflowed) return;
        try {
            binding(deep, 0);
        } catch (error) {
            assert.ok(error instanceof RangeError || error instanceof WebAssembly.RuntimeError, error);
            overflowed = true;
        }
    };
    recurse();
    assert.ok(overflowed);
    assert.ok(binding("a", 0).length > 0);
});

async function withPackageCopy(exclude, run) {
    const directory = mkdtempSync(join(tmpdir(), "unos-npm-"));
    try {
        for (const entry of readdirSync(packageRoot))
            if (entry !== "test" && !exclude.includes(entry))
                cpSync(join(packageRoot, entry), join(directory, entry), { recursive: true });
        await run((file) => import(pathToFileURL(join(directory, file))));
    } finally {
        rmSync(directory, { recursive: true, force: true });
    }
}

test("node.mjs falls back to WebAssembly without the native addon", async () => {
    await withPackageCopy(["native"], async (load) => {
        const { parse } = await load("node.mjs");
        assert.equal(parse("a").program.body.length, 1);
    });
    await withPackageCopy(["native", "unos.wasm"], async (load) => {
        await assert.rejects(load("node.mjs"), (error) => {
            assert.match(error.message, /could not load its native addon or unos\.wasm/);
            assert.equal(error.cause.code, "MODULE_NOT_FOUND");
            return true;
        });
    });
});

test("browser.mjs downloads WebAssembly", async (t) => {
    // Node.js 的 `fetch` 不支持 file: 地址，换成返回本地文件的替身。
    const responses = [
        () => new Response(wasmBytes, { headers: { "content-type": "application/wasm" } }),
        // 流式编译不接受带参数的类型
        () => new Response(wasmBytes, { headers: { "content-type": "application/wasm; charset=utf-8" } }),
        () => new Response(wasmBytes),
        () => new Response(null, { status: 404 }),
    ];
    const urls = [];
    t.mock.method(globalThis, "fetch", async (url) => {
        urls.push(String(url));
        return responses[urls.length - 1]();
    });
    for (const query of ["?typed", "?parameter", "?untyped"]) {
        const { parse } = await import(`../browser.mjs${query}`);
        assert.equal(parse("a").program.body.length, 1);
    }
    await assert.rejects(import("../browser.mjs?missing"), /HTTP 404/);
    assert.equal(new Set(urls).size, 1);
    assert.match(urls[0], /\/unos\.wasm$/);
});
