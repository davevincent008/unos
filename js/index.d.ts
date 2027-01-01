import type { AliasMap, DefaultMap, Node, NodeMap, NodeType, Program } from "./nodes.js";

export type * from "./nodes.js";

/** The language of the source. `"dts"` is a TypeScript declaration file. */
export type SourceLang = "js" | "jsx" | "ts" | "tsx" | "dts";

/** `"commonjs"` is a script whose top level is a function body, as in Node.js. */
export type SourceType = "script" | "module" | "commonjs";

/** A proposal after ES2026, named as in Test262. */
export type Proposal =
    | "explicit-resource-management"
    | "decorators"
    | "source-phase-imports"
    | "import-defer";

export interface ParseOptions {
    /** The file path. `lang` and `sourceType` default from its extension, and diagnostics carry it. */
    path?: string;
    /** @default from `path`, else `"js"` */
    lang?: SourceLang;
    /** @default `"commonjs"` for `.cjs` and `.cts` paths, else `"module"` */
    sourceType?: SourceType;
    /**
     * Proposals to accept in JavaScript, which follows ES2026 otherwise. TypeScript always accepts them.
     * @default []
     */
    proposals?: readonly Proposal[];
}

export interface Comment {
    type: "Line" | "Block";
    /** Text without the delimiters. */
    value: string;
    /** UTF-16 offset, delimiters included. */
    start: number;
    /** UTF-16 offset. */
    end: number;
}

/** A syntax error, or another early error such as a redeclaration. */
export interface Diagnostic {
    severity: "error";
    message: string;
    /** Null when `parse` was called without a path. */
    path: string | null;
    /** UTF-16 offset. */
    start: number;
    /** UTF-16 offset. Equals `start` at the end of the source. */
    end: number;
}

export interface SourceFile {
    readonly path: string | null;
    /** The source, with each lone surrogate replaced by U+FFFD. */
    readonly source: string;
    readonly lang: SourceLang;
    readonly sourceType: SourceType;
    /**
     * The syntax tree. When there are errors, statements that could not be parsed are missing from it. Its
     * `sourceType` is `"script"` for CommonJS, which ESTree does not have.
     */
    readonly program: Program;
    /** Every comment, in source order. */
    readonly comments: readonly Comment[];
    /** Every error, in source order. Empty if and only if the source is valid. */
    readonly diagnostics: readonly Diagnostic[];
}

/**
 * Parses JavaScript or TypeScript. Errors in the source are reported in `diagnostics`; it only throws
 * when called wrongly or when out of memory.
 */
export function parse(source: string, options?: ParseOptions): SourceFile;

export type WalkHandler<T extends Node = Node> = (node: T, ctx: WalkContext) => void;

export interface WalkHooks<T extends Node = Node> {
    /** Called before the children are visited. */
    enter?: WalkHandler<T>;
    /** Called after the children are visited. Not called for a node that `enter` removed or replaced. */
    leave?: WalkHandler<T>;
}

/**
 * Handlers by node type, by alias such as `Function`, or for every node. A plain function is an `enter`
 * handler. On entering, those for every node run first, then aliases, then types; on leaving, the reverse.
 */
export type Visitors = {
    [K in NodeType]?: WalkHandler<NodeMap[K]> | WalkHooks<NodeMap[K]>;
} & {
    [A in keyof AliasMap]?: WalkHandler<AliasMap[A]> | WalkHooks<AliasMap[A]>;
} & WalkHooks;

/**
 * The position of the walk, and edits there. It is only valid while a handler runs.
 *
 * `replace` and `remove` take effect when the handler returns; the remaining handlers for the old node are
 * not called. An edit that is not possible throws a `TypeError` and leaves the tree as it was.
 */
export interface WalkContext {
    /** Null at the root of the walk. */
    readonly parent: Node | null;
    /** The field of the parent that holds the node. Null at the root of the walk. */
    readonly key: string | null;
    /** The index in an array field, or null. */
    readonly index: number | null;
    /** From the root of the walk down to the parent. */
    ancestors(): Node[];
    /** Does not visit the children. `leave` is still called. */
    skip(): void;
    /** Ends the walk. */
    stop(): void;
    /**
     * Puts a node in place of the current one, or several nodes in an array field. They are visited next,
     * starting with `enter`, so a handler that wraps the node in a new one has to call `skip` as well, or it
     * would wrap the node again and again.
     */
    replace(replacement: Node | readonly Node[]): void;
    /** Removes the node. Fields that cannot be null, such as the `test` of an `IfStatement`, throw. */
    remove(): void;
    /** Inserts a node before the current one in an array field. It is not visited. */
    insertBefore(sibling: Node): void;
    /** Inserts a node after the current one in an array field. It is visited next. */
    insertAfter(sibling: Node): void;
}

/**
 * Visits a node and everything below it, depth first and in source order. With several visitors, each node
 * is entered in the order of the list and left in reverse.
 */
export function walk(root: Node, visitors: Visitors | readonly Visitors[]): void;

/** The fields of each node type that hold child nodes, in source order. */
export const CHILD_KEYS: Readonly<Record<NodeType, readonly string[]>>;

/** The fields that `b` takes for a node type. Those in `DefaultMap` can be left out, as can the position. */
export type NodeFields<K extends NodeType> = Omit<NodeMap[K], "type" | "start" | "end" | DefaultMap[K]> &
    Partial<Pick<NodeMap[K], DefaultMap[K] & keyof NodeMap[K]>> & { start?: number; end?: number };

/**
 * Creates nodes, with one function for each node type: `b.Identifier({ name: "a" })`.
 *
 * Fields left out are `null`, `false`, or a new empty array, and the position is 0. Fields that cannot be left
 * out this way are required, including those that tell apart two forms of a node, such as `computed` of a
 * `MemberExpression`. Leaving one out throws a `TypeError`. Fields that the parser only returns for TypeScript
 * are not added, but can be given.
 *
 * These depend on other fields unless given: `expression` of an `ArrowFunctionExpression`, `global` of a
 * `TSModuleDeclaration`, and `raw`, `bigint`, and `regex` of a `Literal`. A negative number, `NaN`, or
 * `Infinity` is not a literal and throws a `TypeError`.
 */
export const b: {
    readonly [K in NodeType]: {} extends NodeFields<K>
        ? (fields?: NodeFields<K>) => NodeMap[K]
        : (fields: NodeFields<K>) => NodeMap[K];
};
