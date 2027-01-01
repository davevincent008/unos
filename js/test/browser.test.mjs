// 在真实的浏览器中加载 `browser.mjs`，结果须与 Node.js 相同。浏览器的程序由环境变量 UNOS_BROWSER 给出，须接受
// Chrome 的命令行选项；没有设置时跳过。
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { extname, join } from "node:path";
import { text } from "node:stream/consumers";
import { test } from "node:test";
import { b } from "../build.mjs";
import { walk } from "../walk.mjs";
import { parse } from "./bindings.mjs";
import { runCases } from "./cases.mjs";

const browser = process.env.UNOS_BROWSER;
const TIMEOUT = 60_000;

const PAGE = `<!doctype html>
<meta charset="utf-8">
<script type="module">
    const post = (path, body) => fetch(path, { method: "POST", body });
    try {
        const { b, parse, walk } = await import("/browser.mjs");
        const { runCases } = await import("/test/cases.mjs");
        await post("/results", JSON.stringify(runCases(parse, walk, b)));
    } catch (error) {
        await post("/failure", String(error?.stack ?? error));
    }
</script>`;

// 只提供会发布的文件，加上测试的输入：`browser.mjs` 依赖了没有发布的文件时，页面加载失败。
const root = new URL("../", import.meta.url);
const { files } = JSON.parse(readFileSync(new URL("package.json", root), "utf8"));
const served = new Set([...files, "test/cases.mjs"].map((file) => `/${file}`));
const TYPES = { ".mjs": "text/javascript", ".wasm": "application/wasm" };

/** 启动服务，`report(路径, 正文)` 收到页面发回的内容。 */
async function serve(report) {
    const server = createServer(async (request, response) => {
        const { method, url } = request;
        if (method === "POST") {
            const body = await text(request);
            response.end();
            report(url, body);
        } else if (url === "/") {
            response.setHeader("content-type", "text/html").end(PAGE);
        } else if (served.has(url)) {
            const type = TYPES[extname(url)] ?? "application/octet-stream";
            response.setHeader("content-type", type).end(readFileSync(new URL(`.${url}`, root)));
        } else {
            response.writeHead(404).end();
        }
    });
    server.listen(0, "127.0.0.1");
    await once(server, "listening");
    return server;
}

/** 用浏览器打开测试页，返回它的 `runCases` 的结果。 */
async function runInBrowser() {
    const { promise, resolve, reject } = Promise.withResolvers();
    const server = await serve((path, body) =>
        path === "/results" ? resolve(JSON.parse(body)) : reject(new Error(`the page failed: ${body}`)),
    );
    const profile = mkdtempSync(join(tmpdir(), "unos-browser-"));
    const child = spawn(
        browser,
        [
            "--headless",
            "--no-first-run",
            "--no-default-browser-check",
            `--user-data-dir=${profile}`,
            `http://127.0.0.1:${server.address().port}/`,
        ],
        { stdio: ["ignore", "ignore", "pipe"] },
    );
    let log = "";
    child.stderr.setEncoding("utf8").on("data", (chunk) => (log += chunk));
    const closed = new Promise((done) => child.once("close", done));
    child.once("error", reject);
    closed.then((code) => reject(new Error(`the browser exited with ${code}:\n${log}`)));
    const timer = setTimeout(() => reject(new Error(`no results after ${TIMEOUT} ms:\n${log}`)), TIMEOUT);
    try {
        return await promise;
    } finally {
        clearTimeout(timer);
        child.kill();
        await closed;
        server.closeAllConnections();
        server.close();
        // 浏览器的子进程可能还在写入
        rmSync(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
    }
}

test("browser.mjs agrees with Node.js in a real browser", { skip: !browser && "UNOS_BROWSER is not set" }, async (t) => {
    const actual = await runInBrowser();
    const expected = runCases(parse, walk, b);
    assert.deepStrictEqual(
        actual.map(([name]) => name),
        expected.map(([name]) => name),
    );
    for (const [index, [name, result]] of expected.entries())
        await t.test(name, () => {
            const other = actual[index][1];
            if (other === result) return;
            // 结果可以很长，只显示首个不同之处
            let at = 0;
            while (other[at] === result[at]) at++;
            const near = (text) => JSON.stringify(text.slice(Math.max(0, at - 60), at + 60));
            assert.fail(`differs at ${at}:\n  browser: ${near(other)}\n  Node.js: ${near(result)}`);
        });
});
