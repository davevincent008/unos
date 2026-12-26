# Changelog

## 0.1.0 (unreleased)

First public release of `unos-parser`. Conformance figures are from `main` on 2026-12-26.

### Parsing

- ECMAScript 2026 syntax and early errors, including Annex B. Every applicable Test262 case of the pinned commit passes. Class field initializers are parsed without `[Yield]` and `[Await]`, as tc39/ecma262#2437 proposes, so `await` and `yield` expressions there are syntax errors.
- Proposal switches in `ParseOptions::proposals`: decorators and `accessor` fields, `using` and `await using`, source phase imports and import defer.
- TypeScript (experimental): type annotations and composite types, type aliases, enums, namespaces and `declare`, interfaces, class extensions and modifier checks, generics and type assertions, `import type`, `export type`, `import =` and `export =`, import attributes (with `resolution-mode` checks), module specifiers written as expressions, and modifier combinations at the start of statements. 13572/13573 (99.99%) of the counted source files in the TypeScript compiler's conformance cases are accepted or rejected as tsc's syntax diagnostics do. Where tsc's verdict depends on type information or compiler options, forms that cannot be ruled out from the syntax alone are accepted; the files concerned are listed in the `ts_cases` example and not counted.
- Declaration files with `Language::TypeScriptDeclaration`: 1134/1134.
- JSX and TSX with `Language::Jsx` and `Language::Tsx`: 489/489. HTML character references in JSX text and attribute strings are decoded, and node spans keep the raw text.

### AST and output

- Arena-backed flat AST and a binary wire format, with the JavaScript reader `js/wire.mjs` (`WireReader`) in the repository.

### Semantics

- Scopes and a symbol table (`SymbolId`, read and write references, reverse index), and the var bindings of Annex B block-level functions.

### Known limitations

- The AST and wire format may still change in minor releases while TypeScript support is experimental.
