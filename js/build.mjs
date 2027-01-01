// 新建 ESTree 节点。用法同 Yuku 的 `b`，不同之处见 README。
import { BUILDERS } from "./nodes.mjs";

/** @type {import("./index.d.ts").b} */
export const b = Object.fromEntries(
    Object.entries(BUILDERS).map(([type, build]) => [type, type === "Literal" ? literal : builder(build)]),
);

function builder(build) {
    // `build` 总会写出的字段，第一次调用时得出。
    let known = null;
    return (fields = {}) => {
        const node = build(fields, missing);
        known ??= new Set(Object.keys(node));
        // 只在 TypeScript 中输出的字段。`type` 已经写好，不会被 `{ ...node }` 中的覆盖。
        const keys = Object.keys(fields);
        for (let i = 0; i < keys.length; i++) {
            const key = keys[i];
            if (!known.has(key) && fields[key] !== undefined) node[key] = fields[key];
        }
        return node;
    };
}

function missing(type, key) {
    throw new TypeError(`b.${type}: '${key}' is required`);
}

const buildLiteral = builder(BUILDERS.Literal);

function literal(fields = {}) {
    const node = buildLiteral(fields.raw == null ? { ...fields, raw: sourceOf(fields) } : fields);
    const { value } = node;
    if (typeof value === "bigint") node.bigint ??= String(value);
    else if (value instanceof RegExp) node.regex ??= { pattern: value.source, flags: value.flags };
    return node;
}

// 字面量在 JavaScript 源码中的写法。
function sourceOf({ value, regex }) {
    // 运行环境不支持的正则，`value` 是 null。
    if (regex != null) return `/${regex.pattern}/${regex.flags}`;
    if (value === undefined) missing("Literal", "value");
    if (value === null || typeof value === "boolean" || value instanceof RegExp) return String(value);
    if (typeof value === "string") return JSON.stringify(value);
    if (typeof value !== "number" && typeof value !== "bigint")
        throw new TypeError("b.Literal: 'value' must be a primitive value, a RegExp, or null");
    if (!(value >= 0) || value === Infinity || Object.is(value, -0))
        throw new TypeError(
            "b.Literal: negative numbers, NaN, and Infinity are not literals; use b.UnaryExpression or b.Identifier",
        );
    return typeof value === "bigint" ? `${value}n` : String(value);
}
