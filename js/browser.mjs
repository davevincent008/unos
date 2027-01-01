// 浏览器等环境的入口：导入时下载并编译 WebAssembly，之后 `parse` 是同步的。
import { createParse } from "./parse.mjs";
import { bindWasm } from "./wasm.mjs";

export { b } from "./build.mjs";
export { TokenKind } from "./tokens.mjs";
export { CHILD_KEYS, walk } from "./walk.mjs";

const response = await fetch(new URL("./unos.wasm", import.meta.url));
if (!response.ok) throw new Error(`unos could not load ${response.url}: HTTP ${response.status}`);
// 流式编译要求 MIME 类型正好是它，不能带参数；有的静态服务器没有设置。
const isWasm = response.headers.get("content-type") === "application/wasm";
const module = isWasm
    ? await WebAssembly.compileStreaming(response)
    : await WebAssembly.compile(await response.arrayBuffer());

export const parse = createParse(bindWasm(module));
