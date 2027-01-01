// `file.tokens`：源码中的全部 token。token 以序号表示，不为每个 token 创建对象，用法同 Yuku。
//
// 两个 GENERATED 标记之间由 crates/unos-parser/src/wire/token.rs 生成：TokenKind，种类的各个分类与 token 的各种标记，
// 以及按种类索引的 TRAITS（分类与优先级）。设置 UNOS_BLESS=1 运行 unos-parser 的测试来重写，不要手改。
import { TOKEN_WORDS, WireReader } from "./wire.mjs";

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
const NUMERIC = 1;
const BINARY = 2;
const LOGICAL = 4;
const UNARY = 8;
const ASSIGNMENT = 16;
const IDENTIFIER_LIKE = 32;
const ALWAYS_RESERVED = 64;
const STRICT_RESERVED = 128;
const KEYWORD = 256;
const PRECEDENCE_SHIFT = 9;
const NEWLINE_BEFORE = 1;
const ESCAPED = 2;
const INVALID_ESCAPE = 4;
const LONE_SURROGATE = 8;
const TRAITS = Uint16Array.of(
    0,
    1, // NumericLiteral
    1, // HexLiteral
    1, // OctalLiteral
    1, // BinaryLiteral
    1, // BigintLiteral
    0, // StringLiteral
    0, // RegexLiteral
    8704, // NoSubstitutionTemplate
    8704, // TemplateHead
    0, // TemplateMiddle
    0, // TemplateTail
    352, // True
    352, // False
    352, // NullLiteral
    5642, // Plus
    5642, // Minus
    6146, // Star
    6146, // Slash
    6146, // Percent
    6658, // Exponent
    1040, // Assign
    1040, // PlusAssign
    1040, // MinusAssign
    1040, // StarAssign
    1040, // SlashAssign
    1040, // PercentAssign
    1040, // ExponentAssign
    7680, // Increment
    7680, // Decrement
    4098, // Equal
    4098, // NotEqual
    4098, // StrictEqual
    4098, // StrictNotEqual
    4610, // LessThan
    4610, // GreaterThan
    4610, // LessThanEqual
    4610, // GreaterThanEqual
    2052, // LogicalAnd
    1540, // LogicalOr
    7176, // LogicalNot
    3586, // BitwiseAnd
    2562, // BitwiseOr
    3074, // BitwiseXor
    8, // BitwiseNot
    5122, // LeftShift
    5122, // RightShift
    5122, // UnsignedRightShift
    1040, // BitwiseAndAssign
    1040, // BitwiseOrAssign
    1040, // BitwiseXorAssign
    1040, // LeftShiftAssign
    1040, // RightShiftAssign
    1040, // UnsignedRightShiftAssign
    1540, // NullishCoalescing
    1040, // NullishAssign
    1040, // LogicalAndAssign
    1040, // LogicalOrAssign
    8704, // OptionalChaining
    8704, // LeftParen
    0, // RightParen
    0, // LeftBrace
    0, // RightBrace
    8704, // LeftBracket
    0, // RightBracket
    0, // Semicolon
    512, // Comma
    8704, // Dot
    0, // Spread
    1024, // Arrow
    1024, // Question
    0, // Colon
    0, // At
    352, // If
    352, // Else
    352, // Switch
    352, // Case
    352, // Default
    352, // For
    352, // While
    352, // Do
    352, // Break
    352, // Continue
    352, // Function
    352, // Return
    288, // Async
    288, // Await
    416, // Yield
    352, // Var
    416, // Let
    352, // Const
    288, // Using
    352, // Class
    352, // Extends
    352, // Super
    416, // Static
    352, // Enum
    416, // Public
    416, // Private
    416, // Protected
    416, // Interface
    416, // Implements
    416, // Package
    352, // Import
    352, // Export
    288, // From
    4896, // As
    288, // Namespace
    288, // Assert
    288, // Source
    288, // Defer
    352, // Try
    352, // Catch
    352, // Finally
    352, // Throw
    352, // New
    352, // This
    360, // Typeof
    4962, // Instanceof
    4962, // In
    288, // Of
    360, // Delete
    360, // Void
    352, // With
    352, // Debugger
    32, // Identifier
    0, // PrivateIdentifier
    288, // Get
    288, // Set
    32, // Accessor
    32, // Constructor
    288, // Declare
    288, // Type
    288, // Abstract
    288, // Override
    288, // Readonly
    288, // Keyof
    288, // Unique
    288, // Infer
    288, // Out
    288, // Asserts
    4896, // Satisfies
    288, // Intrinsic
    288, // Is
    288, // Global
    288, // Module
    288, // Require
    288, // Any
    288, // Bigint
    288, // Boolean
    288, // Never
    288, // Number
    288, // Object
    288, // String
    288, // Symbol
    288, // Undefined
    288, // Unknown
    0, // JSXIdentifier
    0, // JSXText
    0, // LessThanSlash
    0, // EOF
);
// END GENERATED

class TokenList {
    // 见 `WireReader.tokens`。位置已是 UTF-16 偏移，所以按位置查找就是普通的二分。
    #words;
    #base;
    #source;

    constructor({ words, base }, length, source) {
        this.#words = words;
        this.#base = base;
        this.#source = source;
        this.length = length;
    }

    #at(index) {
        if (index !== (index | 0) || index < 0 || index >= this.length)
            throw new RangeError(`no token ${index}: the list has ${this.length}`);
        return this.#base + index * TOKEN_WORDS;
    }

    kind(index) {
        return this.#words[this.#at(index)] & 0xff;
    }
    text(index) {
        const at = this.#at(index);
        return this.#source.slice(this.#words[at + 1], this.#words[at + 2]);
    }
    start(index) {
        return this.#words[this.#at(index) + 1];
    }
    end(index) {
        return this.#words[this.#at(index) + 2];
    }

    #is(index, traits) {
        return (TRAITS[this.kind(index)] & traits) !== 0;
    }
    isKeyword(index) {
        return this.#is(index, KEYWORD);
    }
    isReserved(index) {
        return this.#is(index, ALWAYS_RESERVED | STRICT_RESERVED);
    }
    isUnconditionallyReserved(index) {
        return this.#is(index, ALWAYS_RESERVED);
    }
    isStrictModeReserved(index) {
        return this.#is(index, STRICT_RESERVED);
    }
    isIdentifierLike(index) {
        return this.#is(index, IDENTIFIER_LIKE);
    }
    isNumericLiteral(index) {
        return this.#is(index, NUMERIC);
    }
    isBinaryOperator(index) {
        return this.#is(index, BINARY);
    }
    isLogicalOperator(index) {
        return this.#is(index, LOGICAL);
    }
    isUnaryOperator(index) {
        return this.#is(index, UNARY);
    }
    isAssignmentOperator(index) {
        return this.#is(index, ASSIGNMENT);
    }
    precedence(index) {
        return TRAITS[this.kind(index)] >> PRECEDENCE_SHIFT;
    }

    #has(index, flag) {
        return ((this.#words[this.#at(index)] >> 8) & flag) !== 0;
    }
    newlineBefore(index) {
        return this.#has(index, NEWLINE_BEFORE);
    }
    escaped(index) {
        return this.#has(index, ESCAPED);
    }
    invalidEscape(index) {
        return this.#has(index, INVALID_ESCAPE);
    }
    loneSurrogate(index) {
        return this.#has(index, LONE_SURROGATE);
    }

    // 起点（`field` 为 1）或终点（为 2）不大于 `offset` 的 token 数。token 互不重叠，两者都递增。
    #countUpTo(field, offset) {
        const words = this.#words,
            first = this.#base + field;
        let low = 0,
            high = this.length;
        while (low < high) {
            const middle = (low + high) >>> 1;
            if (words[first + middle * TOKEN_WORDS] <= offset) low = middle + 1;
            else high = middle;
        }
        return low;
    }
    range(node) {
        const from = this.#countUpTo(1, node.start - 1);
        return [from, Math.max(from, this.#countUpTo(2, node.end))];
    }
    before(offset) {
        return this.#countUpTo(2, offset) - 1;
    }
    after(offset) {
        const index = this.#countUpTo(1, offset - 1);
        return index < this.length ? index : -1;
    }
    at(offset) {
        const index = this.#countUpTo(1, offset) - 1;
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
    return new TokenList(reader.tokens(), reader.tokenCount - 1, source);
}
