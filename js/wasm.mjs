// 把 WebAssembly 模块包装成与原生插件相同的函数。导出函数的约定见 crates/unos-js/src/wasm.rs。
const encoder = new TextEncoder();

// 地址是 u32，超过 2 GiB 时在 JavaScript 中为负数。
const address = (pointer) => pointer >>> 0;

// 把源码写入输入缓冲，返回 UTF-8 字节数。先按 ASCII 估计长度，放不下时再为剩余部分按每个码元 3 字节扩大。
function writeSource({ input, memory }, source) {
    // 缓冲中 `from` 至 `len` 的部分。`input` 可能使内存增长，须在它之后读取 `memory.buffer`。
    const view = (from, len) => {
        const at = address(input(len));
        return new Uint8Array(memory.buffer, at + from, len - from);
    };
    const { read, written } = encoder.encodeInto(source, view(0, source.length));
    if (read === source.length) return written;
    const rest = source.slice(read);
    return written + encoder.encodeInto(rest, view(written, written + rest.length * 3)).written;
}

/**
 * @param {WebAssembly.Module} module
 * @returns {(source: string, options: number) => Uint8Array}
 */
export function bindWasm(module) {
    let exports = null;
    return (source, options) => {
        try {
            exports ??= new WebAssembly.Instance(module).exports;
            const len = writeSource(exports, source);
            const output = address(exports.parse(len, options));
            if (output === 0) throw new Error("the syntax tree could not be encoded");
            // 复制出来：下一次解析会覆盖它。
            return new Uint8Array(exports.memory.buffer.slice(output, output + exports.output_len()));
        } catch (error) {
            // 内存不足等情况会中止执行，实例的状态不再可靠，下次重建。
            exports = null;
            throw error;
        }
    };
}
