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

/** A node of the syntax tree: ESTree for JavaScript and JSX, TypeScript-ESTree for TypeScript. */
export interface Node {
    type: string;
    /** UTF-16 offset. */
    start: number;
    /** UTF-16 offset. */
    end: number;
    [field: string]: unknown;
}

export interface Program extends Node {
    type: "Program";
    /** `"script"` for CommonJS, which ESTree does not have. */
    sourceType: "script" | "module";
    hashbang: Node | null;
    body: Node[];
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
    /** The syntax tree. When there are errors, statements that could not be parsed are missing from it. */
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
