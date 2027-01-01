// npm 包的公开 API，与绑定无关：`node.mjs`、`browser.mjs` 各自加载绑定，再由 `createParse` 得到 `parse`。
// 选项与默认值同 Yuku，类型见 `index.d.ts`。
import { toComments, toDiagnostics, toEstree } from "./estree.mjs";
import { toTokens } from "./tokens.mjs";

// 各项的序号就是传给绑定的编码，与 crates/unos-js/src/lib.rs 的 `decode_options` 一致。
const LANGUAGES = ["js", "jsx", "ts", "tsx", "dts"];
const SOURCE_TYPES = ["script", "module", "commonjs"];
const PROPOSALS = [
    "explicit-resource-management",
    "decorators",
    "source-phase-imports",
    "import-defer",
];

function indexIn(names, name, option) {
    const index = names.indexOf(name);
    if (index === -1)
        throw new TypeError(`unknown ${option} ${JSON.stringify(name)}: expected ${names.join(", ")}`);
    return index;
}

function encodeOptions(lang, sourceType, proposals, tokens) {
    let bits = indexIn(LANGUAGES, lang, "lang") | (indexIn(SOURCE_TYPES, sourceType, "sourceType") << 3);
    for (const proposal of proposals) bits |= 1 << (5 + indexIn(PROPOSALS, proposal, "proposal"));
    if (tokens) bits |= 1 << 9;
    return bits;
}

// `a.d.css.ts` 也是声明文件（tsc 的 `getDeclarationFileExtensionFromNormalized`）。
const EXTENSIONS = [
    [/\.d\.(?:[cm]?ts|[^/\\]+\.ts)$/i, "dts"],
    [/\.[cm]?ts$/i, "ts"],
    [/\.tsx$/i, "tsx"],
    [/\.jsx$/i, "jsx"],
];

const langOf = (path) => EXTENSIONS.find(([pattern]) => pattern.test(path))?.[1] ?? "js";

class SourceFile {
    #wire;
    #program;
    #comments;
    #tokens;
    #diagnostics;

    constructor(path, source, lang, sourceType, wire) {
        this.path = path;
        this.source = source;
        this.lang = lang;
        this.sourceType = sourceType;
        this.#wire = wire;
    }

    get program() {
        return (this.#program ??= toEstree(this.#wire, this.source, {
            language: this.lang,
            sourceType: this.sourceType,
        }));
    }

    get comments() {
        return (this.#comments ??= toComments(this.#wire, this.source));
    }

    get tokens() {
        this.#tokens ??= toTokens(this.#wire, this.source);
        if (this.#tokens === null) throw new Error("parse with `tokens: true` to read the tokens");
        return this.#tokens;
    }

    get diagnostics() {
        return (this.#diagnostics ??= toDiagnostics(this.#wire, this.source).map(
            ({ message, start, end }) => ({
                severity: "error",
                message,
                path: this.path,
                start,
                end,
            }),
        ));
    }
}

/**
 * @param {(source: string, options: number) => Uint8Array} binding 解析源码并返回 wire 数据
 */
export function createParse(binding) {
    return function parse(source, options = {}) {
        if (typeof source !== "string") throw new TypeError("source must be a string");
        const { path = null, proposals = [], tokens = false } = options;
        if (path !== null && typeof path !== "string") throw new TypeError("path must be a string");
        if (typeof tokens !== "boolean") throw new TypeError("tokens must be a boolean");
        const lang = options.lang ?? (path === null ? "js" : langOf(path));
        const sourceType =
            options.sourceType ?? (path !== null && /\.c[jt]s$/i.test(path) ? "commonjs" : "module");
        const bits = encodeOptions(lang, sourceType, proposals, tokens);
        // 孤立代理项没有 UTF-8 编码。先换成 U+FFFD，两边看到的源码才相同；两者都占一个 UTF-16 码元。
        const text = source.toWellFormed();
        return new SourceFile(path, text, lang, sourceType, binding(text, bits));
    };
}
