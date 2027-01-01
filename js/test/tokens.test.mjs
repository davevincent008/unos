// `file.tokens`。切分由 Rust 测试 `tests/tokens.rs` 核对，种类与标记由 `tests/wire.rs` 核对，这里检查读取。
import assert from "node:assert/strict";
import { test } from "node:test";
import { TokenKind } from "../tokens.mjs";
import { parse } from "./bindings.mjs";

const NAMES = new Map(Object.entries(TokenKind).map(([name, kind]) => [kind, name]));

const list = (source, options) => parse(source, { ...options, tokens: true }).tokens;
const map = (tokens, read) => Array.from({ length: tokens.length }, (_, index) => read(index));
const texts = (tokens) => map(tokens, (i) => tokens.text(i));
const kinds = (tokens) => map(tokens, (i) => NAMES.get(tokens.kind(i)));
const spans = (tokens) => map(tokens, (i) => [tokens.start(i), tokens.end(i)]);

test("lists the tokens when asked to", () => {
    const tokens = list("let x = 1 + y; // a");
    assert.equal(tokens.length, 7);
    assert.deepEqual(texts(tokens), ["let", "x", "=", "1", "+", "y", ";"]);
    assert.deepEqual(kinds(tokens), [
        "Let",
        "Identifier",
        "Assign",
        "NumericLiteral",
        "Plus",
        "Identifier",
        "Semicolon",
    ]);

    const file = parse("a;", { tokens: true });
    assert.equal(file.tokens, file.tokens);
    // 没有 token 的源码得到空列表，与没有要求保留不同
    for (const source of ["", "#!a\n// b"]) assert.equal(list(source).length, 0);
    for (const options of [{}, { tokens: false }, { tokens: undefined }])
        assert.throws(() => parse("a;", options).tokens, {
            name: "Error",
            message: "parse with `tokens: true` to read the tokens",
        });
    assert.throws(() => parse("a;", { tokens: 1 }), /^TypeError: tokens must be a boolean$/);
});

test("classifies tokens", () => {
    const METHODS = [
        "isKeyword",
        "isReserved",
        "isUnconditionallyReserved",
        "isStrictModeReserved",
        "isIdentifierLike",
        "isNumericLiteral",
        "isBinaryOperator",
        "isLogicalOperator",
        "isUnaryOperator",
        "isAssignmentOperator",
    ];
    // [源码, 第几个 token, 为真的方法, 优先级]
    const cases = [
        ["let a", 0, ["isKeyword", "isReserved", "isStrictModeReserved", "isIdentifierLike"], 0],
        ["if (a);", 0, ["isKeyword", "isReserved", "isUnconditionallyReserved", "isIdentifierLike"], 0],
        ["async", 0, ["isKeyword", "isIdentifierLike"], 0],
        ["a", 0, ["isIdentifierLike"], 0],
        ["class A { #a }", 3, [], 0],
        ["0xfn", 0, ["isNumericLiteral"], 0],
        ["'1'", 0, [], 0],
        ["a + b", 1, ["isBinaryOperator", "isUnaryOperator"], 11],
        ["a ** b", 1, ["isBinaryOperator"], 13],
        ["a && b", 1, ["isLogicalOperator"], 4],
        ["a ?? b", 1, ["isLogicalOperator"], 3],
        ["a >>>= b", 1, ["isAssignmentOperator"], 2],
        ["~a", 0, ["isUnaryOperator"], 0],
        ["a, b", 1, [], 1],
        ["a.b", 1, [], 17],
        [
            "a in b",
            1,
            ["isKeyword", "isReserved", "isUnconditionallyReserved", "isIdentifierLike", "isBinaryOperator"],
            9,
        ],
    ];
    for (const [source, index, expected, precedence] of cases) {
        const tokens = list(source);
        const actual = METHODS.filter((method) => tokens[method](index));
        assert.deepEqual([actual, tokens.precedence(index)], [expected, precedence], source);
    }
});

test("gives each token the kind the grammar decides", () => {
    // 正则与除号、模板的各段、类型实参末尾的 `>`
    assert.deepEqual(kinds(list("a = /b/g / c")), ["Identifier", "Assign", "RegexLiteral", "Slash", "Identifier"]);
    assert.deepEqual(texts(list("`a${b}c${d}e`")), ["`a${", "b", "}c${", "d", "}e`"]);
    const types = list("let a: A<B<C>> = b >> c;", { lang: "ts" });
    assert.deepEqual(texts(types).join(" "), "let a : A < B < C > > = b >> c ;");

    const jsx = list("<a.b class='c'>if {d}</a.b>", { lang: "jsx" });
    assert.deepEqual(texts(jsx), [
        "<",
        "a",
        ".",
        "b",
        "class",
        "=",
        "'c'",
        ">",
        "if ",
        "{",
        "d",
        "}",
        "</",
        "a",
        ".",
        "b",
        ">",
    ]);
    // 与关键字同形的 JSX 名称不是关键字；`</` 是一个 token
    assert.equal(jsx.kind(4), TokenKind.JSXIdentifier);
    assert.ok(!jsx.isKeyword(4) && !jsx.isIdentifierLike(4));
    assert.equal(jsx.kind(8), TokenKind.JSXText);
    assert.equal(jsx.kind(12), TokenKind.LessThanSlash);
    // 含转义的写法不是关键字
    assert.deepEqual(kinds(list("async; \\u0061sync")), ["Async", "Semicolon", "Identifier"]);
});

test("reads the flags", () => {
    const tokens = list("a\n`\\u`+ '\\ud800' + 1_0 + '\\n'", {});
    const flags = (tokens, index) =>
        ["newlineBefore", "escaped", "invalidEscape", "loneSurrogate"].filter((flag) => tokens[flag](index));
    assert.deepEqual(
        map(tokens, (index) => flags(tokens, index)),
        [
            [],
            ["newlineBefore", "escaped", "invalidEscape"],
            [],
            ["escaped", "loneSurrogate"],
            [],
            ["escaped"],
            [],
            ["escaped"],
        ],
    );
    const jsx = list("<a b='&amp;' c='\\u'>&amp;</a>", { lang: "jsx" });
    assert.deepEqual(
        map(jsx, (index) => flags(jsx, index)).flatMap((names, index) =>
            names.length > 0 ? [[jsx.text(index), ...names]] : [],
        ),
        [
            ["'&amp;'", "escaped"],
            ["&amp;", "escaped"],
        ],
    );
});

test("gives UTF-16 offsets", () => {
    const source = "const 名 = '😀'; /* é */ f(名, `𠮷${1}`);";
    for (const text of [source, source.replace(/[^\0-\x7f]/g, "x")]) {
        const { program, tokens } = parse(text, { tokens: true });
        assert.equal(
            map(tokens, (i) => text.slice(tokens.start(i), tokens.end(i))).join(" "),
            texts(tokens).join(" "),
        );
        const [declaration, call] = program.body;
        assert.deepEqual(tokens.range(declaration), [0, 5]);
        assert.deepEqual(tokens.range(call), [5, tokens.length]);
        assert.equal(tokens.start(5), call.start);
        assert.equal(tokens.end(tokens.length - 1), call.end);
        // 读取 token 不影响之后的读取
        assert.deepEqual(parse(text).program, program);
    }
    // 孤立代理项换成 U+FFFD，仍占一个码元
    assert.deepEqual(spans(list("'\ud800\ud800'; a")), [
        [0, 4],
        [4, 5],
        [6, 7],
    ]);
});

test("finds tokens by position", () => {
    const source = "  a  +\n bc";
    for (const text of [source, `${source}/*é*/`]) {
        const tokens = list(text);
        const at = (offset) => [tokens.before(offset), tokens.at(offset), tokens.after(offset)];
        // [前一个, 所在的, 后一个]
        assert.deepEqual(at(0), [-1, -1, 0]);
        assert.deepEqual(at(2), [-1, 0, 0]);
        assert.deepEqual(at(3), [0, -1, 1]);
        assert.deepEqual(at(5), [0, 1, 1]);
        assert.deepEqual(at(6), [1, -1, 2]);
        assert.deepEqual(at(8), [1, 2, 2]);
        assert.deepEqual(at(9), [1, 2, -1]);
        assert.deepEqual(at(10), [2, -1, -1]);
        assert.deepEqual(at(100), [2, -1, -1]);

        // 只取整个都在范围之内的 token
        assert.deepEqual(tokens.range({ start: 0, end: 10 }), [0, 3]);
        assert.deepEqual(tokens.range({ start: 2, end: 9 }), [0, 2]);
        assert.deepEqual(tokens.range({ start: 3, end: 5 }), [1, 1]);
        assert.deepEqual(tokens.range({ start: 9, end: 9 }), [3, 3]);
    }
    const empty = list("");
    assert.deepEqual([empty.before(0), empty.at(0), empty.after(0)], [-1, -1, -1]);
    assert.deepEqual(empty.range(parse("").program), [0, 0]);
});

test("every node starts and ends at a token", () => {
    const { program, tokens } = parse("class A { a = (b) => `c${d.e}`; } for (let f of g) h?.(i);", { tokens: true });
    let nodes = 0;
    JSON.stringify(program, (_, value) => {
        if (value?.type === undefined || ["Program", "TemplateElement"].includes(value.type)) return value;
        const [from, to] = tokens.range(value);
        assert.ok(to > from, value.type);
        assert.deepEqual([tokens.start(from), tokens.end(to - 1)], [value.start, value.end], value.type);
        nodes++;
        return value;
    });
    assert.ok(nodes > 15);
});

test("keeps the tokens of a source with errors", () => {
    const file = parse("let a = ) ;\nb(1);", { tokens: true });
    assert.ok(file.diagnostics.length > 0);
    assert.deepEqual(texts(file.tokens), ["let", "a", "=", ")", ";", "b", "(", "1", ")", ";"]);
    // 嵌套过深时不再解析，也没有 token
    assert.equal(list("(".repeat(300)).length, 0);
});

test("rejects an index that is not in the list", () => {
    const tokens = list("a;");
    for (const method of ["kind", "text", "start", "end", "isKeyword", "precedence", "escaped"])
        for (const index of [-1, 2, 0.5, NaN, undefined, "0"])
            assert.throws(() => tokens[method](index), RangeError, `${method}(${index})`);
});
