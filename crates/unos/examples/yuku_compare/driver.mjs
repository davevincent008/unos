// `yuku_compare` 示例测量“生成 ESTree 对象”的入口。只跑到终点并输出测量值，其余逻辑都在 Rust 中。
//
// 参数：<unos|yuku> <模块> <语言> <源类型> <编码结果> <源码> <次数|预热次数+次数|check>
//   模块：unos 是 `js/estree.mjs`；yuku 是检出中的 `npm/yuku/core/decode.js`。
//
// 给出次数时，每次由编码结果和源码字符串生成整棵树，不遍历，输出耗时中位数（纳秒）；次数为 0 时只加载模块与
// 输入。给出预热次数时，预热之后再逐次生成并计时，供 Callgrind 分开采集每一次。`check` 生成一次，输出
// <节点数>\t<校验值>，用来确认两边的产物相同。
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
import { Script } from "node:vm";

const [side, module, language, sourceType, wirePath, sourcePath, rounds] = process.argv.slice(2);
const { toEstree, decode } = await import(pathToFileURL(module));

const builders = {
    unos: (wire, source) => toEstree(new Uint8Array(wire), source, { language, sourceType }),
    // 参数同 Yuku 的 `SourceFile`；语言记在编码结果中。
    yuku: (wire, source) => decode(wire, source, null, undefined, null).program(),
};

// FNV-1a，按 UTF-16 码元。
function hash(text) {
    let value = 0x811c9dc5;
    for (let i = 0; i < text.length; i++) value = Math.imul(value ^ text.charCodeAt(i), 0x01000193);
    return value;
}

// 全部节点的全部字段的校验值，与字段的次序无关；子节点以类型与位置代表。用显式栈，长的左结合链不会耗尽调用栈。
function summarize(root) {
    const isObject = (value) =>
        typeof value === "object" && value !== null && !(value instanceof RegExp);
    const describe = (value) =>
        Array.isArray(value)
            ? `[${value.map(describe)}]`
            : isObject(value)
              ? `${value.type} ${value.start} ${value.end}`
              : `${typeof value} ${String(value)}`;
    const stack = [root];
    let nodes = 0,
        checksum = 0;
    while (stack.length > 0) {
        const object = stack.pop();
        if (typeof object.type === "string") nodes++;
        let fields = 0;
        for (const [key, value] of Object.entries(object)) {
            fields = (fields + hash(`${key}: ${describe(value)}`)) | 0;
            for (const child of Array.isArray(value) ? value : [value])
                if (isObject(child)) stack.push(child);
        }
        checksum = (checksum + hash(String(fields))) | 0;
    }
    return [nodes, checksum];
}

const file = readFileSync(wirePath);
// Yuku 的 `decode` 只接受从 0 开始的 `ArrayBuffer`。
const wire = file.buffer.slice(file.byteOffset, file.byteOffset + file.byteLength);
const source = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(readFileSync(sourcePath));
const build = builders[side];

if (rounds === "check") {
    console.log(summarize(build(wire, source)).join("\t"));
} else {
    const [samples, warmups] = rounds.split("+").map(Number).reverse();
    const times = [];
    const sample = () => {
        const begin = process.hrtime.bigint();
        // 存到全局对象，生成的树不会被优化掉。
        globalThis.tree = build(wire, source);
        times.push(process.hrtime.bigint() - begin);
    };
    if (warmups === undefined) {
        for (let i = 0; i < samples; i++) sample();
    } else {
        for (let i = 0; i < warmups; i++) globalThis.tree = build(wire, source);
        // 经由 `vm` 调用：Callgrind 只在它的 C++ 入口之内采集，预热不计入；每次离开时输出一段。
        globalThis.sample = sample;
        const script = new Script("sample()");
        for (let i = 0; i < samples; i++) script.runInThisContext();
    }
    times.sort((a, b) => Number(a - b));
    console.log(String(times[times.length >> 1] ?? 0n));
}
