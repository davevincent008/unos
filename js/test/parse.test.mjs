import assert from "node:assert/strict";
import { test } from "node:test";
import { errors, parse } from "./bindings.mjs";

test("returns the tree, comments, and diagnostics", () => {
    const source = "// a\nlet b = c;";
    const file = parse(source);
    assert.equal(file.path, null);
    assert.equal(file.source, source);
    assert.equal(file.lang, "js");
    assert.equal(file.sourceType, "module");
    assert.deepStrictEqual(file.comments, [{ type: "Line", value: " a", start: 0, end: 4 }]);
    assert.deepStrictEqual(file.diagnostics, []);
    assert.deepStrictEqual(file.program, {
        type: "Program",
        start: 0,
        end: 15,
        sourceType: "module",
        hashbang: null,
        body: [
            {
                type: "VariableDeclaration",
                start: 5,
                end: 15,
                kind: "let",
                declarations: [
                    {
                        type: "VariableDeclarator",
                        start: 9,
                        end: 14,
                        id: { type: "Identifier", start: 9, end: 10, name: "b" },
                        init: { type: "Identifier", start: 13, end: 14, name: "c" },
                    },
                ],
            },
        ],
    });
    assert.equal(file.program, file.program, "the tree is built once");
});

test("reports every error and keeps the rest of the tree", () => {
    const file = parse("let a = ;\nlet 名 = '😀';\nlet 名;\nf(", { path: "src/a.js" });
    assert.deepStrictEqual(errors(file), [
        ["expected expression", ";"],
        ["identifier '名' has already been declared", "名"],
        ["expected expression", ""],
    ]);
    assert.deepStrictEqual(file.diagnostics[1], {
        severity: "error",
        message: "identifier '名' has already been declared",
        path: "src/a.js",
        start: 28,
        end: 29,
    });
    assert.deepStrictEqual(
        file.program.body.map(({ start, end }) => file.source.slice(start, end)),
        ["let 名 = '😀';", "let 名;"],
    );
});

test("infers the language and source type from the path", () => {
    const cases = {
        "a.js": ["js", "module"],
        "a.mjs": ["js", "module"],
        "a.cjs": ["js", "commonjs"],
        "a.jsx": ["jsx", "module"],
        "a.ts": ["ts", "module"],
        "a.mts": ["ts", "module"],
        "a.cts": ["ts", "commonjs"],
        "a.tsx": ["tsx", "module"],
        "a.d.ts": ["dts", "module"],
        "a.d.mts": ["dts", "module"],
        "a.d.cts": ["dts", "commonjs"],
        "a.d.css.ts": ["dts", "module"],
        "dir.d.x/a.ts": ["ts", "module"],
        "dir.ts/a": ["js", "module"],
        "C:\\dir\\A.TSX": ["tsx", "module"],
        "a.vue": ["js", "module"],
    };
    for (const [path, [lang, sourceType]] of Object.entries(cases)) {
        const file = parse("", { path });
        assert.deepStrictEqual([file.lang, file.sourceType], [lang, sourceType], path);
    }
    const file = parse("", { path: "a.d.cts", lang: "jsx", sourceType: "script" });
    assert.deepStrictEqual([file.path, file.lang, file.sourceType], ["a.d.cts", "jsx", "script"]);
});

test("passes the language to the parser", () => {
    // 每种写法只有列出的语言接受。
    const cases = [
        ["a = <b />;", ["jsx", "tsx"]],
        ["let a: b;", ["ts", "tsx"]],
        ["a = <b>c;", ["ts"]],
        ["export const a: b;", ["dts"]],
        ["a < b > (c);", ["js", "jsx", "ts", "tsx"]],
    ];
    for (const [source, accepted] of cases) {
        const actual = ["js", "jsx", "ts", "tsx", "dts"].filter(
            (lang) => parse(source, { lang }).diagnostics.length === 0,
        );
        assert.deepStrictEqual(actual, accepted, source);
    }
    assert.equal(parse("f<T>(x);", { lang: "ts" }).program.body[0].expression.type, "CallExpression");
    assert.equal(parse("f<T>(x);", { lang: "js" }).program.body[0].expression.type, "BinaryExpression");
});

test("passes the source type to the parser", () => {
    const cases = [
        ["import a from 'a';", ["module"]],
        ["with (a) b;", ["script", "commonjs"]],
        ["return;", ["commonjs"]],
    ];
    for (const [source, accepted] of cases) {
        const actual = ["script", "module", "commonjs"].filter(
            (sourceType) => parse(source, { sourceType }).diagnostics.length === 0,
        );
        assert.deepStrictEqual(actual, accepted, source);
    }
    assert.equal(parse("", { sourceType: "commonjs" }).program.sourceType, "script");
});

test("enables proposals one by one", () => {
    const cases = {
        "explicit-resource-management": "using a = b;",
        decorators: "@a class B {}",
        "source-phase-imports": "import source a from 'a';",
        "import-defer": "import defer * as a from 'a';",
    };
    const names = Object.keys(cases);
    for (const [name, source] of Object.entries(cases)) {
        assert.notDeepStrictEqual(parse(source).diagnostics, [], name);
        const others = names.filter((other) => other !== name);
        assert.notDeepStrictEqual(parse(source, { proposals: others }).diagnostics, [], name);
        assert.deepStrictEqual(parse(source, { proposals: [name] }).diagnostics, [], name);
        assert.deepStrictEqual(parse(source, { proposals: names }).diagnostics, [], name);
        assert.deepStrictEqual(parse(source, { lang: "ts" }).diagnostics, [], name);
    }
});

test("handles empty, non-ASCII, and ill-formed sources", () => {
    assert.deepStrictEqual(parse("").program.body, []);
    // BOM 计入位置
    const bom = parse("\uFEFF'汉字😀'; a");
    assert.deepStrictEqual(
        bom.program.body.map(({ start, end }) => [start, end]),
        [
            [1, 8],
            [9, 10],
        ],
    );
    // 源码中的孤立代理项换成 U+FFFD，之后的位置不变；转义写出的保留在值中
    const lone = parse("'\uD800'; '\\uD800'; é");
    assert.equal(lone.source, "'\uFFFD'; '\\uD800'; é");
    const [raw, escaped, name] = lone.program.body.map(({ expression }) => expression);
    assert.equal(raw.value, "\uFFFD");
    assert.equal(escaped.value, "\uD800");
    assert.deepStrictEqual([name.start, name.end, name.name], [15, 16, "é"]);
});

test("rejects invalid arguments", () => {
    const cases = [
        [[], /source must be a string/],
        [[new Uint8Array()], /source must be a string/],
        [["", { path: 1 }], /path must be a string/],
        [["", { lang: "flow" }], /unknown lang "flow": expected js, jsx, ts, tsx, dts/],
        [["", { lang: "toString" }], /unknown lang/],
        [["", { sourceType: "cjs" }], /unknown sourceType "cjs"/],
        [["", { proposals: ["pipeline"] }], /unknown proposal "pipeline"/],
    ];
    for (const [args, message] of cases) assert.throws(() => parse(...args), { name: "TypeError", message });
});
