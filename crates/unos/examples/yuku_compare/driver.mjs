// `yuku_compare` 示例测量 JS 读取的入口。只跑到终点并输出测量值，其余逻辑都在 Rust 中。
//
// 参数：<unos|yuku> <模块> <编码结果> <源码> <次数>
//   模块：unos 是 `js/wire.mjs`；yuku 是检出中的 `npm/yuku` 目录。
// 输出：<节点数>\t<标识符校验值>\t<耗时中位数（纳秒）>；次数为 0 时只加载模块与输入。
//
// 每次从编码结果和源码字符串开始，访问每个节点，读出类型、起止位置和文本。unos 直接遍历二进制视图；
// Yuku 先解码成 ESTree 对象，再用它自己的 `walk` 所用的 `CHILD_VISITORS` 遍历。遍历用显式栈，
// 长的左结合链不会耗尽调用栈。
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const [side, module, wirePath, sourcePath, rounds] = process.argv.slice(2);
const load = (path) => import(pathToFileURL(path));

// 每个标识符的起点与名称混合后求和，与遍历顺序无关，两边可以直接比较。不含终点：ESTree 中带类型注解的
// 参数，终点在注解之后。`this`（参数与 `typeof this`）两边的节点种类不同，不计。
const mix = (start, name) =>
    name === "this"
        ? 0
        : Math.imul(start + 1, 0x9e3779b1) ^
          Math.imul(
              name.length * 65537 + name.charCodeAt(0) * 257 + name.charCodeAt(name.length - 1),
              0x85ebca6b,
          );

const readers = {
    async unos() {
        const { ABSENT_TEXT, WireReader } = await load(module);
        return (wire, source) => {
            const ast = new WireReader(new Uint8Array(wire), source);
            const stack = [ast.root];
            const push = (id) => stack.push(id);
            let nodes = 0,
                checksum = 0,
                chars = 0;
            while (stack.length > 0) {
                const id = stack.pop();
                const { name, scalars } = ast.shape(id);
                const start = ast.start(id),
                    end = ast.end(id);
                nodes++;
                chars += end - start;
                for (const { kind, at } of scalars) {
                    if (kind !== "text" && (kind !== "text?" || ast.field(id, at) === ABSENT_TEXT))
                        continue;
                    const text = ast.text(id, at);
                    chars += text.length;
                    if (name === "Identifier" || name === "JsxIdentifier") {
                        checksum = (checksum + mix(start, text)) | 0;
                    }
                }
                ast.forEachChild(id, push);
            }
            return { nodes, checksum, chars };
        };
    },
    async yuku() {
        const { decode } = await load(join(module, "core/decode.js"));
        const { CHILD_VISITORS } = await load(join(module, "ast/generated.ts"));
        return (wire, source) => {
            const stack = [decode(wire, source, null, undefined, null).program()];
            const push = (stack, value) => {
                if (Array.isArray(value)) {
                    for (const child of value) if (child !== null) stack.push(child);
                } else if (value !== null && value !== undefined) stack.push(value);
                return true;
            };
            let nodes = 0,
                checksum = 0,
                chars = 0;
            while (stack.length > 0) {
                const node = stack.pop();
                const { type, start, end } = node;
                nodes++;
                chars += end - start;
                if (type === "Identifier" || type === "JSXIdentifier") {
                    chars += node.name.length;
                    checksum = (checksum + mix(start, node.name)) | 0;
                } else if (type === "Literal") {
                    chars += node.raw.length;
                } else if (type === "MetaProperty") {
                    // `import`、`meta` 等在 unos 中不是标识符节点，抵消它们。
                    for (const { start, name } of [node.meta, node.property])
                        checksum = (checksum - mix(start, name)) | 0;
                }
                CHILD_VISITORS[type]?.(node, push, stack);
            }
            return { nodes, checksum, chars };
        };
    },
};

const read = await readers[side]();
const file = readFileSync(wirePath);
// Yuku 的 `decode` 只接受从 0 开始的 `ArrayBuffer`。
const wire = file.buffer.slice(file.byteOffset, file.byteOffset + file.byteLength);
const source = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(readFileSync(sourcePath));

const times = [];
let result = { nodes: 0, checksum: 0, chars: 0 };
for (let i = 0; i < Number(rounds); i++) {
    const begin = process.hrtime.bigint();
    result = read(wire, source);
    times.push(process.hrtime.bigint() - begin);
    // 文本长度须被用到，否则读取可能被优化掉。
    if (result.chars < 0) throw new Error("unreachable");
}
times.sort((a, b) => Number(a - b));
const median = times[times.length >> 1] ?? 0n;
console.log([result.nodes, result.checksum, median].join("\t"));
