// Node.js 的入口：优先使用原生插件，加载不了时改用 WebAssembly。
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { createParse } from "./parse.mjs";
import { bindWasm } from "./wasm.mjs";

export { b } from "./build.mjs";
export { TokenKind } from "./tokens.mjs";
export { CHILD_KEYS, walk } from "./walk.mjs";

function load() {
    let cause;
    try {
        return createRequire(import.meta.url)("./native/unos.node").parse;
    } catch (error) {
        cause = error;
    }
    try {
        const bytes = readFileSync(new URL("./unos.wasm", import.meta.url));
        return bindWasm(new WebAssembly.Module(bytes));
    } catch (error) {
        throw new Error(`unos could not load its native addon or unos.wasm: ${error.message}`, { cause });
    }
}

export const parse = createParse(load());
