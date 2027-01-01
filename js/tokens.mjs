// `file.tokens`：源码中的全部 token。token 以序号表示，不为每个 token 创建对象，用法同 Yuku。
//
// 两个 GENERATED 标记之间由 crates/unos-parser/src/wire/token.rs 生成：TokenKind，以及 token 第一个字中各个标记与
// 分类的位。设置 UNOS_BLESS=1 运行 unos-parser 的测试来重写，不要手改。
import { WireReader } from "./wire.mjs";

// BEGIN GENERATED
export const TokenKind = Object.freeze({
    NumericLiteral: 1,
    HexLiteral: 2,
    OctalLiteral: 3,
    BinaryLiteral: 4,
    BigintLiteral: 5,
    StringLiteral: 6,
    RegexLiteral: 7,
    NoSubstitutionTemplate: 8,
    TemplateHead: 9,
    TemplateMiddle: 10,
    TemplateTail: 11,
    True: 12,
    False: 13,
    NullLiteral: 14,
    Plus: 15,
    Minus: 16,
    Star: 17,
    Slash: 18,
    Percent: 19,
    Exponent: 20,
    Assign: 21,
    PlusAssign: 22,
    MinusAssign: 23,
    StarAssign: 24,
    SlashAssign: 25,
    PercentAssign: 26,
    ExponentAssign: 27,
    Increment: 28,
    Decrement: 29,
    Equal: 30,
    NotEqual: 31,
    StrictEqual: 32,
    StrictNotEqual: 33,
    LessThan: 34,
    GreaterThan: 35,
    LessThanEqual: 36,
    GreaterThanEqual: 37,
    LogicalAnd: 38,
    LogicalOr: 39,
    LogicalNot: 40,
    BitwiseAnd: 41,
    BitwiseOr: 42,
    BitwiseXor: 43,
    BitwiseNot: 44,
    LeftShift: 45,
    RightShift: 46,
    UnsignedRightShift: 47,
    BitwiseAndAssign: 48,
    BitwiseOrAssign: 49,
    BitwiseXorAssign: 50,
    LeftShiftAssign: 51,
    RightShiftAssign: 52,
    UnsignedRightShiftAssign: 53,
    NullishCoalescing: 54,
    NullishAssign: 55,
    LogicalAndAssign: 56,
    LogicalOrAssign: 57,
    OptionalChaining: 58,
    LeftParen: 59,
    RightParen: 60,
    LeftBrace: 61,
    RightBrace: 62,
    LeftBracket: 63,
    RightBracket: 64,
    Semicolon: 65,
    Comma: 66,
    Dot: 67,
    Spread: 68,
    Arrow: 69,
    Question: 70,
    Colon: 71,
    At: 72,
    If: 73,
    Else: 74,
    Switch: 75,
    Case: 76,
    Default: 77,
    For: 78,
    While: 79,
    Do: 80,
    Break: 81,
    Continue: 82,
    Function: 83,
    Return: 84,
    Async: 85,
    Await: 86,
    Yield: 87,
    Var: 88,
    Let: 89,
    Const: 90,
    Using: 91,
    Class: 92,
    Extends: 93,
    Super: 94,
    Static: 95,
    Enum: 96,
    Public: 97,
    Private: 98,
    Protected: 99,
    Interface: 100,
    Implements: 101,
    Package: 102,
    Import: 103,
    Export: 104,
    From: 105,
    As: 106,
    Namespace: 107,
    Assert: 108,
    Source: 109,
    Defer: 110,
    Try: 111,
    Catch: 112,
    Finally: 113,
    Throw: 114,
    New: 115,
    This: 116,
    Typeof: 117,
    Instanceof: 118,
    In: 119,
    Of: 120,
    Delete: 121,
    Void: 122,
    With: 123,
    Debugger: 124,
    Identifier: 125,
    PrivateIdentifier: 126,
    Get: 127,
    Set: 128,
    Accessor: 129,
    Constructor: 130,
    Declare: 131,
    Type: 132,
    Abstract: 133,
    Override: 134,
    Readonly: 135,
    Keyof: 136,
    Unique: 137,
    Infer: 138,
    Out: 139,
    Asserts: 140,
    Satisfies: 141,
    Intrinsic: 142,
    Is: 143,
    Global: 144,
    Module: 145,
    Require: 146,
    Any: 147,
    Bigint: 148,
    Boolean: 149,
    Never: 150,
    Number: 151,
    Object: 152,
    String: 153,
    Symbol: 154,
    Undefined: 155,
    Unknown: 156,
    JSXIdentifier: 157,
    JSXText: 158,
    LessThanSlash: 159,
    EOF: 160,
});
const NEWLINE_BEFORE = 256;
const ESCAPED = 512;
const INVALID_ESCAPE = 1024;
const LONE_SURROGATE = 2048;
const NUMERIC = 4096;
const BINARY = 8192;
const LOGICAL = 16384;
const UNARY = 32768;
const ASSIGNMENT = 65536;
const IDENTIFIER_LIKE = 131072;
const ALWAYS_RESERVED = 262144;
const STRICT_RESERVED = 524288;
const RESERVED = 786432;
const KEYWORD = 1048576;
const PRECEDENCE_SHIFT = 21;
// END GENERATED

function outOfRange(index, length) {
    throw new RangeError(`no token ${index}: the list has ${length}`);
}

// 几处写法是为了首次运行的速度，改动前后要测 Ir：
// - 内部的字段与方法以 `_` 开头，不用 `#`。私有成员的字节码更长，`kind` 等会超过 V8 内联小函数的上限（27 字节），每次
//   读取都成为真正的函数调用，首次运行慢约两成。
// - 各方法直接写 `this._words[this._at(index)]`，不提取成函数。多一层调用，首次运行慢约一成。
// - `_at` 会内联到每个方法中，V8 每编译一个方法都要再处理一遍它的内容，所以其中只留最少的代码：每个 token 的字数
//   直接写 3，不用导入的 `TOKEN_WORDS`；报错移到 `outOfRange`。否则首次运行慢约半成。
class TokenList {
    constructor(words, base, length, source) {
        // 每个 token 有三个字，从第 `_base` 个字开始：第一个字的低 8 位是种类，其余是上面列出的各个位；后两个是起点与终点。
        this._words = words;
        this._base = base;
        this._source = source;
        this.length = length;
    }

    _at(index) {
        if (index !== (index | 0) || index < 0 || index >= this.length)
            outOfRange(index, this.length);
        return this._base + index * 3;
    }

    kind(index) {
        return this._words[this._at(index)] & 0xff;
    }
    text(index) {
        const at = this._at(index);
        return this._source.slice(this._words[at + 1], this._words[at + 2]);
    }
    start(index) {
        return this._words[this._at(index) + 1];
    }
    end(index) {
        return this._words[this._at(index) + 2];
    }

    isKeyword(index) {
        return (this._words[this._at(index)] & KEYWORD) !== 0;
    }
    isReserved(index) {
        return (this._words[this._at(index)] & RESERVED) !== 0;
    }
    isUnconditionallyReserved(index) {
        return (this._words[this._at(index)] & ALWAYS_RESERVED) !== 0;
    }
    isStrictModeReserved(index) {
        return (this._words[this._at(index)] & STRICT_RESERVED) !== 0;
    }
    isIdentifierLike(index) {
        return (this._words[this._at(index)] & IDENTIFIER_LIKE) !== 0;
    }
    isNumericLiteral(index) {
        return (this._words[this._at(index)] & NUMERIC) !== 0;
    }
    isBinaryOperator(index) {
        return (this._words[this._at(index)] & BINARY) !== 0;
    }
    isLogicalOperator(index) {
        return (this._words[this._at(index)] & LOGICAL) !== 0;
    }
    isUnaryOperator(index) {
        return (this._words[this._at(index)] & UNARY) !== 0;
    }
    isAssignmentOperator(index) {
        return (this._words[this._at(index)] & ASSIGNMENT) !== 0;
    }
    precedence(index) {
        return this._words[this._at(index)] >> PRECEDENCE_SHIFT;
    }

    newlineBefore(index) {
        return (this._words[this._at(index)] & NEWLINE_BEFORE) !== 0;
    }
    escaped(index) {
        return (this._words[this._at(index)] & ESCAPED) !== 0;
    }
    invalidEscape(index) {
        return (this._words[this._at(index)] & INVALID_ESCAPE) !== 0;
    }
    loneSurrogate(index) {
        return (this._words[this._at(index)] & LONE_SURROGATE) !== 0;
    }

    // 起点（`field` 为 1）或终点（为 2）不大于 `offset` 的 token 数。token 互不重叠，两者都递增。
    _countUpTo(field, offset) {
        const words = this._words,
            first = this._base + field;
        let low = 0,
            high = this.length;
        while (low < high) {
            const middle = (low + high) >>> 1;
            if (words[first + middle * 3] <= offset) low = middle + 1;
            else high = middle;
        }
        return low;
    }
    range(node) {
        const from = this._countUpTo(1, node.start - 1);
        return [from, Math.max(from, this._countUpTo(2, node.end))];
    }
    before(offset) {
        return this._countUpTo(2, offset) - 1;
    }
    after(offset) {
        const index = this._countUpTo(1, offset - 1);
        return index < this.length ? index : -1;
    }
    at(offset) {
        const index = this._countUpTo(1, offset) - 1;
        return index >= 0 && offset < this.end(index) ? index : -1;
    }
}

/**
 * 解析时保留的 token，不含末尾的 `EOF`；没有保留时返回 null。
 *
 * @param {Uint8Array} bytes `Ast::to_wire_bytes()` 的输出
 * @param {string} source 解析时的源码
 */
export function toTokens(bytes, source) {
    const reader = new WireReader(bytes, source);
    if (reader.tokenCount === 0) return null;
    return new TokenList(reader.signedWords(), reader.tokensStart, reader.tokenCount - 1, source);
}
