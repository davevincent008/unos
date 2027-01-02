# unos

[简体中文](README.zh-CN.md)

[![CI](https://github.com/davevincent008/unos/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/davevincent008/unos/actions/workflows/ci.yml)

A JavaScript and TypeScript toolchain written in Rust. The goal is to match the capabilities of [Yuku](https://github.com/yuku-toolchain/yuku): parsing, ESTree output, traversal and editing, printing with source maps, semantic analysis within and across files, and npm and WASM entry points, with Yuku as the performance target too. It matches capabilities, not behavior: ECMA-262 and tsc decide what is accepted or rejected, and ESTree and TypeScript-ESTree decide the shape of the tree. See [TODO.md](TODO.md) (in Chinese) for the order of work.

Implemented so far are parsing, tree traversal and editing, single-file scope and name-binding analysis, a binary wire format that lets JavaScript read the tree, ESTree output, and an npm package, not yet published, that offers `parse`, `walk`, and the node builders `b`. The other capabilities are not implemented yet, and the AST and wire layout may still change.

- **JavaScript:** covers all ES2026 lexical rules, grammar, and early errors, including Annex B, and passes every applicable case of the pinned Test262 commit.
- **TypeScript, JSX/TSX, and declaration files:** supports the syntax listed below. tsc's syntax diagnostics decide what is accepted or rejected, and every counted source file in the official TypeScript cases passes. Parse JSX with `Language::Jsx` or `Language::Tsx`, and declaration files (`.d.ts`) with `Language::TypeScriptDeclaration`. The few known differences are listed in [TODO.md](TODO.md).

## Workspace and library

The Cargo workspace contains four packages that share dependencies and a root lockfile:

```text
crates/
  unos-parser/  # Library: AST, lexer, parser, diagnostics, wire encoding, tests
  unos/         # Demo binary, AST printer, and shared benchmark workloads
  unos-bench/   # CodSpeed benchmarks (bench target only)
  unos-js/      # Node.js addon and WebAssembly bindings of the npm package
js/             # The npm package
  wire.mjs      # JavaScript wire reader
  estree.mjs    # Builds ESTree objects from wire data
  read.mjs      # Prints the tree read by wire.mjs; not part of the package
```

`unos-parser` exposes the `ast`, `estree`, `position`, `semantic`, `syntax`, and `traverse` modules and re-exports `parse`, `parse_with_options`, `Language`, `ParseOptions`, `Proposals`, `SourceType`, `ParseError`, `ParseErrorKind`, `UnsupportedSyntax`, `TokenKind`, `LineIndex`, `Location`, `DEFAULT_MAX_NESTING_DEPTH`, and `DEFAULT_TREE_DEPTH` at the crate root. For example, the `unos` package can use the library like this:

```rust
use bumpalo::Bump;
use unos_parser::{ast::NodeData, parse};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let source = "var answer = 2 + 3;";
    let arena = Bump::new();
    let ast = parse(source, &arena)?;

    assert!(matches!(ast.data(ast.root()), NodeData::Program { .. }));
    println!("{} nodes, {} wire bytes", ast.node_count(), ast.to_wire_bytes()?.len());
    Ok(())
}
```

The source and arena must outlive the AST. `Ast::node_count()` returns the number of AST nodes; even an empty source produces a `Program` root node. Only `unos-parser` can be published to crates.io; the other two packages disable publishing.

`parse` and `ParseOptions::default()` select TypeScript mode and the Script goal. `ParseOptions` gains fields over time, so build it from `Default` with the `with_*` methods: pass `ParseOptions::default().with_language(Language::JavaScript)` to `parse_with_options` to use JavaScript mode (`Language::Jsx` and `Language::Tsx` add JSX to JavaScript and TypeScript), and add `.with_source_type(SourceType::Module)` to parse Module code, or `SourceType::CommonJs` to parse a CommonJS module. `.with_proposals(Proposals::DECORATORS)` (or any union of `EXPLICIT_RESOURCE_MANAGEMENT`, `DECORATORS`, `SOURCE_PHASE_IMPORTS`, and `IMPORT_DEFER`, or `Proposals::ALL`) enables proposals after ES2026 in JavaScript mode; TypeScript mode ignores the switch, because tsc always parses that syntax. `.with_comments(CommentMode::Collect)` collects comments, which is off by default; see [Collecting comments](#collecting-comments). `.with_tokens(true)` keeps every token; see [Keeping tokens](#keeping-tokens).

There is no option to select an ECMAScript version: JavaScript mode always judges by ES2026 plus the enabled proposals, so it cannot check whether code stays within an older edition.

The caller selects `SourceType::CommonJs`; the parser does not look at file names. ECMA-262 does not define CommonJS, so the parser follows the [module wrapper](https://nodejs.org/api/modules.html#the-module-wrapper) of Node.js: the whole file is the body of an ordinary function. Everything said about Script below therefore applies to it, except that:

- the top level may contain `return`, `new.target`, and `using` declarations;
- a top-level `let`, `const`, or `class` cannot reuse the name of a wrapper parameter, that is `exports`, `require`, `module`, `__filename`, or `__dirname` (`Redeclaration`); `var` and function declarations can;
- in the semantic model, a top-level `arguments` is the implicit binding of the wrapper, represented by the `Program` node. References to the five parameters have no declaration node and are listed as unresolved.

In TypeScript mode it is identical to Script: tsc rejects a top-level `return` whatever the module format is (TS1108).

### Parsing and semantic analysis

Use `syntax::parse(source, &arena, options)` when you need an AST. The returned `Parsed` retains the language and the source type (Script, Module, or CommonJS). Call `.ast()` to borrow the tree for traversal or wire encoding. Syntax parsing still checks the grammar, strict parameter lists and control-flow context. JavaScript declaration conflicts such as `let x; let x;` are checked separately.

| Entry point | Result |
|---|---|
| `parse`, `parse_with_options` | AST with the existing first-error diagnostics, including JS declaration conflicts, in one parsing pass |
| `syntax::parse_checked` | The same one-pass diagnostics, returned as `Parsed` so the result can go on to `semantic::analyze` without a second check |
| `syntax::parse_recovering` | A tree and every diagnostic, even when the source has errors; see [Recovering from errors](#recovering-from-errors) |
| `semantic::check(&parsed)` | First deferred scope diagnostic, including its UTF-8 byte offset |
| `semantic::analyze(&parsed, AnalyzeOptions::default().with_check(check))` | File-local scopes and name bindings. Enabling `check` also reports the deferred diagnostics during the same AST walk |

`Semantic::name(node)` resolves a name to the `SymbolId` of its binding, to no binding in the file, or to a dynamic lookup through `with`. Equal ids mean the same binding. `Semantic::symbol(id)` gives the binding's scope, representative node and origin: an explicit declaration, implicit function `arguments`, or a separate Annex B `var` binding. `Name::access` tells reads, writes and read-writes apart, and `Semantic::unresolved()` lists references with no binding in the file. To go from a binding to all its declarations and references, build an index with `SymbolIndex::new(&model)`; `analyze` does not build it. `var arguments` in a function is the implicit binding itself, unless a parameter or function declaration has the same name or the parameters contain expressions. In non-strict JavaScript, a reference outside the block to a function declared in a block resolves to its separate Annex B `var` binding (`SymbolKind::HoistedFunction`). `Semantic::implicit_writes()` lists the writes to that binding when the block function is evaluated, and the writes to a catch parameter by a `var` of the same name in the catch block. Type and value names are separate. Static property names and labels do not create variable references. Run `cargo run --release --locked -p unos --example bench_parse -- --stages` to measure each stage on a prebuilt tree and each path from source. The output includes retained AST arena and model capacities. CodSpeed tracks stage instruction counts independently.

### Recovering from errors

`syntax::parse_recovering(source, &arena, options)` continues after an error. It runs the checks of `syntax::parse_checked` and always returns a `Parsed`, together with every diagnostic; the source is valid when there are none.

```rust
use bumpalo::Bump;
use unos_parser::{ParseOptions, syntax};

fn main() {
    let source = "let a = ;\nlet b = 1;\nfoo(b;\nreturn b;";
    let arena = Bump::new();
    let recovered = syntax::parse_recovering(source, &arena, ParseOptions::default());
    for error in &recovered.diagnostics {
        println!("{}", error.display_with(source));
    }
    println!("{} nodes", recovered.parsed.ast().node_count());
}
```

- An item that cannot be parsed is dropped as a whole, and parsing continues with the next one. An item is a statement, a `switch` clause, or a member of a class, interface, type literal, or enum. There are no placeholder nodes, so everything in the tree comes from the source, and the tree can be traversed, encoded, written as ESTree, and analyzed like any other.
- Errors that leave the structure clear are reported without dropping the statement: a missing semicolon, a duplicate declaration, `return` outside a function, an invalid assignment target, a misplaced modifier. The tree can therefore hold combinations that valid sources never have, such as a `try` with neither `catch` nor `finally`. Parts that the tree has no place for, such as a second `extends` clause, are left out.
- When a `}` is still missing at the end of the source, the block, function body, or member list ends there, and so do the `)`, `]`, and `}` around it. This is reported once. An unclosed node ends at the last token.
- When a class declaration, interface, or enum has no `}` and another declaration follows, such as `export class D`, `interface D`, or `import`, it ends before that declaration. Both stay in the tree, and this is reported once. A `function`, `var`, `let`, `const`, or `type` declaration may just be a keyword written before a member by mistake, so without `export` it counts only at the very start of a line.
- Diagnostics are sorted by position, and each position keeps only the first one found. Errors that depend on the whole file, such as top-level `await` in a script, are reported once per kind, at the earliest place.
- A name that is declared only in a dropped part is unresolved in the semantic model. The parser itself does not report undeclared exports or private names when declarations may be missing: for exports, when it has dropped a statement outside functions; for private names, when it has dropped a member of the same outermost class, or a class in it ended before the next declaration; and for both, when a `}` is still missing at the end.
- When the source exceeds an implementation limit (`NestingTooDeep` or `SourceTooLarge`), the tree is an empty `Program`; the diagnostics found so far are kept, and the limit is added.
- Valid sources take the same time as `syntax::parse_checked`. Sources with errors are parsed again from the start.

### Traversing the tree

`traverse::traverse(&ast, start, &mut visitor)` visits the node `start` (pass `ast.root()` for the whole tree) and everything under it, depth-first in source order. It calls the `enter` and `exit` methods of a `Visitor` around each node; both are optional:

```rust
use bumpalo::Bump;
use unos_parser::ast::{NodeData, NodeId};
use unos_parser::parse;
use unos_parser::traverse::{Action, Context, Visitor, traverse};

#[derive(Default)]
struct Calls(usize);

impl Visitor for Calls {
  fn enter(&mut self, _: NodeId, data: NodeData, _: &Context<'_, '_, '_>) -> Action {
    self.0 += usize::from(matches!(data, NodeData::CallExpression { .. }));
    Action::Proceed
  }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arena = Bump::new();
    let ast = parse("f(g(1));", &arena)?;
    let mut calls = Calls::default();
    traverse(&ast, ast.root(), &mut calls);
    assert_eq!(calls.0, 2);
    Ok(())
}
```

- When `enter` returns `Action::Proceed`, the children are visited; `Skip` passes over them, and `Stop` ends the traversal. Every node that was entered is also exited, whichever is returned.
- `Context` provides the tree, the parent (`parent`), all ancestors (`ancestors`, `ancestor(n)`), and the depth (`depth`).
- Every node is visited exactly once. The name in `{ a }`, `import { a }`, or `export { a }` is a single node in the tree, so it is visited once, whereas ESTree has two objects.
- The traversal does not recurse, so a very deep tree cannot exhaust the thread stack.

### Editing the tree

`traverse::traverse_mut(&mut ast, start, &mut visitor)` visits the nodes in the same order as `traverse`, and the methods of a `VisitorMut` can also edit the tree:

```rust
use bumpalo::Bump;
use unos_parser::ast::{NodeData, NodeId};
use unos_parser::parse;
use unos_parser::traverse::{Action, ContextMut, VisitorMut, traverse_mut};

struct RemoveDebugger;

impl VisitorMut for RemoveDebugger {
  fn enter(&mut self, id: NodeId, data: NodeData, ctx: &mut ContextMut<'_, '_, '_>) -> Action {
    if data == NodeData::DebuggerStatement && ctx.remove().is_err() {
      // The statement in `if (a) debugger;` cannot be omitted: use an empty one
      let span = ctx.ast().span(id);
      let empty = ctx.ast_mut().create_node(NodeData::EmptyStatement, span);
      ctx.replace(empty).expect("a statement has a parent");
    }
    Action::Proceed
  }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arena = Bump::new();
    let mut ast = parse("debugger; if (a) debugger;", &arena)?;
    let root = ast.root();
    traverse_mut(&mut ast, root, &mut RemoveDebugger);
    println!("{:#?}", ast.tree());
    Ok(())
}
```

| `ContextMut` method | Effect |
|---|---|
| `replace(id)` | Puts another node in the place of the current one. After a replacement in `enter`, the children of the new node are visited, but `enter` is not called for the new node itself |
| `remove()` | Takes the current node out of its list, or omits an optional field of its parent |
| `insert_before(id)`, `insert_after(id)` | Inserts a node next to the current one in its list, in call order. Inserted nodes are not visited |
| `ast_mut()` | Returns the `&mut Ast`, for creating nodes |

- A method that does not apply to the current position returns an `EditError` and leaves the tree unchanged: the node is the start of the traversal, cannot be omitted, is not in a list, or has already been removed.
- Wrap a node in `exit`, or return `Action::Skip` from `enter`; otherwise the traversal keeps finding the original node inside the new one.
- For the name in `{ a }`, `import { a }`, or `export { a }`, only the binding side is replaced and the outer name is kept. Replacing `a` with `b` gives `{ a: b }`, `import { a as b }`, and `export { b as a }`.
- The tree can also be edited without a traversal. On `Ast`, `create_node`, `create_list`, `create_text`, and `create_cooked` create nodes, lists, and text; `create_parameters` and `create_class_body` create a parameter list or class body along with its TypeScript signature; `replace_data` and `replace_span` rewrite a node in place.
- Give a new node the `Span` of the source it replaces, or `0..0` if there is none.
- The edited tree is not checked against the grammar, for example when the only declarator of a `var` declaration is removed.
- Comments do not follow a node that is replaced or removed; see “Attaching comments to nodes”.
- An edited tree can be traversed and edited again, but it cannot be encoded in the wire format, written as ESTree, or analyzed.

### Collecting comments

After parsing with `CommentMode::Collect`, `Ast::comments()` returns every comment in source order, and `Ast::comments_in(span)` returns the comments that lie entirely within `span`.

```rust
use bumpalo::Bump;
use unos_parser::{CommentMode, ParseOptions, parse_with_options};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arena = Bump::new();
    let options = ParseOptions::default().with_comments(CommentMode::Collect);
    let ast = parse_with_options("/* a */ f(); // b", &arena, options)?;
    for comment in ast.comments() {
        println!("{:?} {:?}", comment.kind, ast.text(comment.text));
    }
    Ok(())
}
```

- `kind` is one of four forms: `Line` (`//`), `Block` (`/* … */`), and, in JavaScript Script code, `HtmlOpen` (`<!--`) and `HtmlClose` (`-->`).
- `text` is the content without the opening characters or `*/`, and `span` covers the whole comment. Neither includes the line break that ends the line.
- A `#!` line at the start of the source is a hashbang, not a comment.
- Comments take no memory when they are not collected.

### Attaching comments to nodes

`CommentMode::Attach` collects the comments and also gives each one to a node. `Ast::comments_of(id)` returns the comments of a node, and `Ast::has_comments(id)` only tells whether there are any. The `position` of a comment is `Before`, `After`, or `Inside` its node, and `same_line` means that no line break separates the two.

```rust
use bumpalo::Bump;
use unos_parser::ast::NodeData;
use unos_parser::{CommentMode, ParseOptions, parse_with_options};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arena = Bump::new();
    let options = ParseOptions::default().with_comments(CommentMode::Attach);
    let ast = parse_with_options("// a\nf(); // b\ng();", &arena, options)?;
    let NodeData::Program { statements } = ast.data(ast.root()) else {
        unreachable!("the root is a Program")
    };
    for &statement in ast.children(statements) {
        for comment in ast.comments_of(statement) {
            println!("{:?} {:?}", comment.position, ast.text(comment.text));
        }
    }
    Ok(())
}
```

For a comment inside a node, between two adjacent children of that node, the first rule that applies decides:

1. It is on the same line as the next child: before that child.
2. It is on the same line as the previous child: after that child.
3. There is a next child: before it.
4. There is a previous child: after it.
5. There is neither, as in an empty file or function body: inside the enclosing node.

- A comment is never attached across a brace: the one in `function f(a) { /* b */ }` is inside the function, not after `a`. A comment in front of a `)` goes after the previous child if there is one: the one in `function f(a /* b */): T {}` is after `a`.
- Comments belong to nodes of the `Ast`, not of ESTree; a parameter with a type annotation, for example, is an `AnnotatedBinding`. Array holes, template text, and JSX text have no comments, and a comment in a fragment tag is inside the fragment.
- When the tree is edited, comments stay with their original node. Before replacing or removing a node, move the comments you want to keep with `Ast::move_comments(from, to)`. `Ast::add_comment(id, comment)` adds a comment created with `Comment::new`, and `Ast::remove_comments(id)` drops all comments of a node. `Ast::comments()` always lists the comments of the source and is not affected.
- Neither the wire format nor the ESTree output says which node a comment belongs to.

### Keeping tokens

After parsing with `ParseOptions::with_tokens(true)`, `Ast::tokens()` returns every token in source order, and `Ast::tokens_in(span)` returns the tokens that lie entirely within `span`; the span of a node gives the tokens of that node.

```rust
use bumpalo::Bump;
use unos_parser::{ParseOptions, parse_with_options};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arena = Bump::new();
    let options = ParseOptions::default().with_tokens(true);
    let ast = parse_with_options("let x: A<B<C>> = y >> 1;", &arena, options)?;
    for token in ast.tokens() {
        println!("{:?} {:?}", token.kind, ast.source_text(token.span));
    }
    Ok(())
}
```

- The grammar decides where tokens end: the `>>` in `y >> 1` is one token, and the `>>` that closes `A<B<C>>` is two. A regular expression, each part of a template, JSX text, and a JSX name with hyphens are one token each.
- The last token is `TokenKind::Eof`, which is empty. Semicolons inserted automatically have no token.
- Tokens, comments, whitespace, and the hashbang together cover the source exactly. After [recovering from errors](#recovering-from-errors), text with lexical errors belongs to none of them.
- `flags` tells whether a line break comes before the token (`LINE_BREAK_BEFORE`) and whether its text needs decoding (`CONTAINS_ESCAPE`): it contains an escape, a numeric separator, or, in JSX, an `&`.
- Contextual keywords such as `interface` and `type` are `TokenKind::Ident`. Tag and attribute names in JSX are `TokenKind::JsxIdentifier`, including those spelled like keywords.
- Editing the tree does not change the list. The [wire format](#wire-format-version-1) includes tokens that were kept, and the ESTree output does not.
- Tokens take no memory when they are not kept.

### ESTree output

`estree::to_json(&parsed)` writes the result of `syntax::parse` or `syntax::parse_checked` as [ESTree](https://github.com/estree/estree) JSON with a `Program` root. In JavaScript, `toEstree(bytes, source, { language, sourceType })` from `js/estree.mjs` builds objects of the same shape directly from wire data; `language` is `"js"`, `"jsx"`, `"ts"`, `"tsx"`, or `"dts"` (declaration files), and `sourceType` is `"script"`, `"module"`, or `"commonjs"`. ESTree has no CommonJS, so `Program` then has the `sourceType` `"script"`.

All the languages and proposals above are supported. JSX and TypeScript nodes have the shapes defined by [TypeScript-ESTree](https://typescript-eslint.io/packages/typescript-estree/). The output follows these conventions:

- `start` and `end` are UTF-16 offsets into the source string; there is no `loc` or `range`.
- Parentheses become `ParenthesizedExpression`, except around an assignment target: an ESTree Pattern has no such node, so the `left` of `(a) = 1` is an `Identifier`. Parentheses around a type become `TSParenthesizedType`.
- In TypeScript, shared nodes also have the fields TypeScript-ESTree adds, such as `optional` and `typeAnnotation` on `Identifier`; JavaScript and JSX output does not have them. Fields that are `undefined` in TypeScript-ESTree are `null`, and its deprecated aliases are omitted.
- `Program` does not include comments. After parsing with `CommentMode::Collect` or `CommentMode::Attach`, `estree::comments_to_json(ast)`, or `toComments(bytes, source)` from `js/estree.mjs`, returns them separately as a list of `{ type, value, start, end }`. `type` is `"Line"` or `"Block"`; HTML-like comments are also `"Line"`.
- `Program` does not include diagnostics either. `toDiagnostics(bytes, source)` from `js/estree.mjs` lists those of `Recovered::to_wire_bytes()` as `{ message, start, end }`. A diagnostic covers the token at its position, or nothing at the end of the source.
- For values JSON cannot represent, the `value` of a regular expression or BigInt is `null`, with its content in `regex` or `bigint`; a number beyond the double range is written as `1e400`; and a lone surrogate is written as an escape such as `\ud800`. `toEstree` returns an actual `RegExp` (`null` if the engine does not support it), `bigint`, or `Infinity`.

### npm package

`js/` is the npm package `unos`. It is not published yet; build it from the repository, for the current platform only:

```sh
rustup target add wasm32-unknown-unknown
cargo run --release --locked -p unos --example build_npm
```

In Node.js 22.12 or later it uses a native addon, or WebAssembly if the addon does not load. Elsewhere, such as in browsers, it downloads `unos.wasm` when imported. Both give the same results.

```js
import { parse } from "unos";

const file = parse("const a: number = ;", { path: "src/a.ts" });
file.program; // the ESTree Program, without the statements that could not be parsed
file.comments; // every comment, in source order
file.diagnostics;
// [{ severity: "error", message: "expected expression", path: "src/a.ts", start: 18, end: 19 }]
```

`parse(source, options)` only throws when called wrongly or when out of memory; errors in the source are listed in `diagnostics`. Positions are UTF-16 offsets. The types are in `js/index.d.ts` and `js/nodes.d.ts`: each kind of node has its own type, and child nodes are typed as `Node`, which testing their `type` narrows. The options are:

| Option | Default | Values |
|---|---|---|
| `path` | none | Names the file in diagnostics, and determines `lang` and `sourceType` by its extension |
| `lang` | from `path`, else `"js"` | `"js"`, `"jsx"`, `"ts"`, `"tsx"`, or `"dts"` |
| `sourceType` | `"commonjs"` for `.cjs` and `.cts`, else `"module"` | `"script"`, `"module"`, or `"commonjs"` |
| `proposals` | `[]` | Proposals to accept in JavaScript, named as in Test262: `"decorators"`, `"explicit-resource-management"`, `"source-phase-imports"`, `"import-defer"` |
| `tokens` | `false` | Whether to keep the tokens, to read them from `file.tokens` |

The API is a subset of Yuku's, with two differences besides those listed in the sections below. Errors that need scopes, such as redeclarations, are always reported, so there is no `semanticErrors` option. `proposals` is an addition, because JavaScript follows ES2026 by default. The nesting limit cannot be changed.

`walk(node, visitors)` visits a node and everything below it in source order, and can edit the tree on the way:

```js
import { parse, walk } from "unos";

const { program } = parse("debugger; old(a);");
walk(program, {
  // By node type. A function runs before the children are visited; `{ enter, leave }` sets either.
  DebuggerStatement: (node, ctx) => ctx.remove(),
  Identifier(node) {
    if (node.name === "old") node.name = "fresh";
  },
  Function: { leave(node, ctx) {} }, // an alias, which stands for several types
  enter(node, ctx) {}, // every node
});
```

- The second argument can also be a list. All its visitors run in one pass, entering in order and leaving in reverse.
- The aliases are `Expression`, `Statement`, `Declaration`, `ModuleDeclaration`, `Function`, `Class`, `Method`, `Loop`, `Pattern`, `JSX`, and `TSType`.
- `ctx.parent`, `ctx.key`, `ctx.index`, and `ctx.ancestors()` give the position.
- `ctx.skip()` leaves out the children, and `ctx.stop()` ends the walk.
- `ctx.replace(node)` puts another node in place of the current one, or several nodes in an array field. `ctx.remove()` removes it, and `ctx.insertBefore(node)` and `ctx.insertAfter(node)` insert into an array field. Nodes inserted after it and replacements are visited next, so a handler that wraps a node has to call `ctx.skip()` as well, or it would wrap the node again and again.
- `CHILD_KEYS` lists the fields of each node type that hold child nodes.

`walk` works as in Yuku, except for the following. The strings and expressions of a template are visited alternately, in source order. Removing a field that cannot be `null`, or adding or removing single parts of a template, throws a `TypeError` instead of leaving an invalid tree. Calling `skip` in `leave` has no effect, so it does not affect the next node. When a handler adds or removes other nodes in the current array directly, no node is missed or visited twice.

`b` creates nodes, with one function for each node type, and goes well with the edits of `walk`:

```js
import { b, parse, walk } from "unos";

b.CallExpression({ callee: b.Identifier({ name: "f" }) });
// { type: "CallExpression", start: 0, end: 0, callee: { … }, arguments: [], optional: false }

const { program } = parse("total * RATE;");
walk(program, {
  Identifier(node, ctx) {
    if (node.name === "RATE") ctx.replace(b.Literal({ value: 0.2 }));
  },
});
```

- Fields left out are `null`, `false`, or a new empty array, and the position is 0. Fields that cannot be left out this way are required, including those that tell apart two forms of a node, such as `computed` of a `MemberExpression`. Leaving one out throws a `TypeError`.
- Fields that the parser only returns for TypeScript are not added, but can be given.
- A `Literal` only needs its `value`, which determines `raw`, `bigint`, and `regex`. Negative numbers, `NaN`, and `Infinity` are not literals and throw a `TypeError`.

`b` works as in Yuku, except for the following. `expression` of an arrow function follows from its `body`, and `global` of a `TSModuleDeclaration` from its `kind`. The `body` of a function is required. A `Literal` always has `raw`. Leaving out a required field is also an error at run time. A field that is `undefined` counts as left out. When `{ ...node }` is used to create another type of node, `type` is always that of the function called.

`tokens: true` keeps every token, without comments and automatically inserted semicolons. `file.tokens` refers to tokens by index and creates no object for each of them:

```js
import { parse, TokenKind } from "unos";

const { program, tokens } = parse("let f = (a) => a;", { tokens: true });
for (let i = 0; i < tokens.length; i++) {
  if (tokens.kind(i) === TokenKind.Arrow) tokens.text(i); // "=>"
}
tokens.range(program.body[0]); // [0, 9]: the tokens of this node are from 0 up to, but not including, 9
```

- `kind`, `text`, `start`, and `end` give the kind, the source text, and the position.
- `isKeyword`, `isReserved`, `isIdentifierLike`, `isBinaryOperator`, and so on classify the kind, and `precedence` gives its precedence as an operator. They look at the token alone, not at its role in the grammar: an `async` used as a variable name is a keyword too.
- `newlineBefore` tells whether a line break comes before it, and `escaped` whether its text has to be decoded to get the value. `invalidEscape` and `loneSurrogate` tell whether the value has an invalid escape or an unpaired surrogate.
- `range(node)` gives the tokens of a node. `before`, `after`, and `at` search by position and return `-1` when there is none.
- Reading `file.tokens` throws an error unless the source was parsed with `tokens: true`. Editing the tree does not change the list.

Tokens work as in Yuku, except for the following. The `</` of a JSX closing tag is one `LessThanSlash`, as in tsc, where Yuku has `<` and `/`. A keyword written with an escape, such as `\u0061sync`, is an `Identifier`, because ECMA-262 does not allow escapes in keywords. Numbers with separators, and JSX text and attribute values with an `&`, also count as `escaped`. There is no `TokenKind.Invalid`, since the list never contains such a token.

## Run the demo and tests

Install Rust through rustup and Node.js 26, with `node` available on `PATH`. `rust-toolchain.toml` pins Rust 1.100.0 and includes rustfmt, Clippy, rust-src, and rust-analyzer for formatting, linting, and editor support. Node.js is required for both the JavaScript reader and the Rust tests that exercise it. Run commands from the repository root:

```sh
cargo run --locked -p unos
node js/read.mjs
```

Run `cargo run --locked -p unos --example ts_interface` to print the AST of `interface Person { name: string }`. TypeScript mode supports interfaces with property, method, call, construct, index, and accessor signatures. Separate members with a semicolon, comma, or line break. As in TypeScript, `interface` starts a declaration only when an identifier follows on the same line. A missing type reports `ExpectedType`.

The demo in `crates/unos/src/main.rs` parses a small program, prints its Rust AST, and writes `out/ast.bin` and `out/source.js`. `node js/read.mjs` reads those files and prints the same tree.

Run all workspace tests, including documentation tests, with `cargo test --workspace --locked`. Alternatively, install nextest with `brew install cargo-nextest` on macOS, then run:

```sh
cargo nextest run --workspace --locked --no-tests fail
cargo nextest run --workspace --locked --no-tests fail -E 'test(tests::expressions::)'
cargo nextest run --workspace --locked --no-tests fail -E 'test(tests::strings::)'
cargo nextest run --workspace --locked --no-tests fail -E 'test(parser::lexer::tests::)'
```

Nextest does not run documentation tests; run those separately with `cargo test --workspace --doc --locked`. If Bacon is installed, `bacon run` runs the demo and `bacon test` uses the repository's nextest job to rerun workspace tests while editing. Before and after changing a hot path, run `cargo run --release --locked -p unos --example bench_parse`; it reports parse and wire-encoding times and arena usage for fixed inputs. `cargo run --release --locked -p unos --example bench_ci -- --base HEAD --format commit` compares the working tree against a baseline commit using deterministic metrics only: Callgrind instruction counts and arena bytes. It requires Valgrind, and its output can go straight into the commit message. `cargo run --release --locked -p unos --example yuku_compare` compares against a pinned Yuku commit: both sides take the same real-world source to the syntax tree, the checks, and the model, and the report lists instruction counts and retained memory. Wire encoding and building ESTree objects from the encoded tree in JavaScript are reported separately, after checking that both sides build identical trees. It requires Valgrind, Zig 0.17.0, Node.js 22.12 or later, and a checkout in `target/yuku` (it prints the commands to fetch one if missing); `--zig` sets the Zig path, and `--timing` adds wall time for reference only. `cargo run --release --locked -p unos --example test262` parses the pinned Test262 checkout in `target/test262` in JavaScript mode (printing fetch commands if it is missing) and summarizes pass rates by directory, feature, mode, and failure reason; `--filter <dir prefix>` narrows the run and `--list-failures` lists failing cases. `--proposals <features>` (comma-separated Test262 feature names, or `all`) enables those proposals and counts only cases that use them, reported separately from the ES2026 pass rate. It exits nonzero if parsing panics or times out; with `--require-all` it also exits nonzero unless every counted case passes on the pinned commit, which the CI `test262` job uses to hold the pass rate at 100% for both the one-pass and `--staged` pipelines. `cargo run --release --locked -p unos --example rule_coverage` counts whether each ECMA-262 production and early error has a cited local test, cross-checked against Test262 `esid` metadata; the specification pages are cached under `target/ecma262-2026` via `curl`. `--filter <section>` narrows the scope, `--list-uncovered` lists units without a precise tag, and citations of nonexistent sections or out-of-range items make it exit nonzero. `cargo run --release --locked -p unos --example ts_rule_coverage` does the same for the syntax diagnostics and syntax nodes in the `target/typescript` checkout, reporting TypeScript, JSX/TSX, and declaration files separately; `--filter <diagnostic code, node kind, or function name>` narrows the scope. `cargo run --release --locked -p unos --example estree_snapshots` compares the ESTree output field by field with the pinned snapshots in `target/parser-test-suite` (printing fetch commands if they are missing) and groups differences by the first field that differs; `--js` checks `js/estree.mjs` instead, that `walk` visits every node exactly once and in source order, and that `b` rebuilds every node as it was.

## Development checks and CI

`.editorconfig` defines shared editor settings. Run these checks from the repository root:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
```

The GitHub Actions CI workflow runs on pull requests targeting `main`, pushes to `main`, and manual dispatch. It runs workspace tests, including the Rust/JavaScript wire checks, on Linux and Windows with Node.js 26. Ubuntu also checks formatting, treats Clippy and rustdoc warnings as errors, runs the demo, the JavaScript reader, and the TypeScript interface example. Another job builds the npm package on both systems and tests that its native addon and WebAssembly agree; on Linux it also checks the TypeScript types, loads the browser entry in Chrome, and compares the results with Node.js. The `npm_consistency` example then compares both with Rust on the Test262 cases, the TypeScript cases, and the real projects: the wire data must be identical byte for byte, and the tree, comments, and diagnostics returned by `parse` must match those from Rust. Separate jobs run the pinned Test262 and TypeScript commits, measure rule coverage, and compare the ESTree output from both Rust and JavaScript with pinned snapshots; they fail unless every applicable case passes, every rule is covered, and every snapshot matches. Another job runs the `real_projects` example, which must accept every source file in selected directories of nine open-source projects at pinned commits, except the listed files that contain real syntax errors. The `fuzz` example mutates the Test262 and TypeScript cases from a fixed seed and parses them in every language mode; it fails on a panic, a stack overflow, a timeout, or entry points that disagree. Its module docs list the options and checks. The workflow caches Cargo builds and cancels superseded runs on the same branch. Automatic releases are not configured. A separate CodSpeed workflow runs on the same triggers and measures parse and wire encoding per workload in simulation mode (Valgrind instruction counts); CodSpeed keeps the history and comments on pull requests.

## Current syntax support

| Area | Supported subset |
|---|---|
| Program | Empty programs, top-level statements, and named `function` declarations |
| TypeScript interfaces | Named interfaces in any statement list (the top level, function bodies, blocks, `case` clauses, `static {}` blocks, and namespace bodies), with type parameters and an `extends` list (`extends A.B<C>, D`; other left-hand-side expressions such as `f()` and `a?.b` are accepted, since tsc only reports the ordinary diagnostic TS2499). Members, shared with object types: properties (identifier, string, numeric, private, or computed names; optional `?`, `readonly`, with or without a type annotation), method signatures `m?<T>(a): R`, call signatures `(a): R`, construct signatures `new (a): R`, index signatures `[k: string]: T`, and `get`/`set` accessor signatures (optionally with `public`, `protected`, `private`, `static`, or `override`, which tsc does not diagnose), separated by `;`, `,`, or a line break. Grammar checks follow tsc's `checkGrammar*`: invalid modifiers (`InvalidTypeMemberModifier`, such as any but `readonly` on a property, TS1070/TS1071/TS1024/TS1030), index signature parameters (`InvalidIndexSignatureParameter`, `InvalidIndexSignatureParameterType`; key types that depend on type information, such as `K`, are accepted), initializers (TS1246/TS1247), dynamic computed names (TS1169/TS1170), `[k in K]` members (TS7061), and `extends`/`implements` clauses (TS1172/TS1176/TS1097/TS1009). An interface as the body of `if` or a loop reports `DeclarationInStatementPosition` (TS1156). |
| TypeScript declarations | Type aliases `type A = T;` (`intrinsic` on the right is a keyword type), enums and `const enum` (members named by identifiers, reserved words, strings, numbers, computed names, or private names, which tsc reports only as the ordinary diagnostic TS18024, with optional initializers; a missing separator reports `EnumMemberSeparator`, tsc TS1357), and module declarations `namespace A.B {}`, `module M {}`, `module "m" {}`, and `global {}` with `import`, `export`, and nested declarations in the body. `declare` may precede `var`, `let`, `const`, `function`, `class`, `abstract class`, `enum`, `const enum`, `type`, `interface`, and module declarations; the declaration and the body of an ambient module are an ambient context, following tsc's grammar checks: a function there has no body (`ImplementationInAmbientContext` for one, TS1183) and cannot be `async` or a generator (TS1040, TS1221); other statements report `StatementInAmbientContext` (TS1036); a nested `declare` reports `DeclareInAmbientContext` (TS1038); initializers are limited to literals and enum member references such as `E.A` and `E['A']` on an unannotated `const` (whether the reference is really an enum depends on types and is not checked; `AmbientInitializer` TS1039, `AmbientConstInitializer` TS1254); `using` and `!` are rejected; strict-mode reserved words may name declarations; a trailing comma may follow a rest parameter, which elsewhere reports `RestElementTrailingComma` (TS1013). A `declare` class field is in an ambient context too. Other modifier combinations at the start of a statement follow tsc's `scanStartOfDeclaration` and `checkGrammarModifiers`: duplicate or misordered modifiers, `abstract` on anything but a class, `declare` on an import, and accessibility, `static`, `readonly`, or `accessor` modifiers report `InvalidModifier`, and modifiers before `export =`, `export default`, or an export list report `ExportWithModifiers` (TS1120, TS1193). When tsc parses such a statement as an expression, `module {}`, `namespace {}`, and `type void = I` report `InvalidDeclarationName` (TS1437, TS2457), while a lone `declare` ends the statement without a diagnostic, as in `declare foo;`. `declare` outside the top level or a namespace body reports `ModifierNotAllowedHere` (TS1184), a namespace there `NamespaceNotAtTopLevel` (TS1234, TS1235), a quoted module name outside an ambient context `QuotedModuleName` (TS1035), and `export` on a quoted module or `global` `ExportOnAmbientModule` (TS2668). An ambient `module "m"` may have import attributes, `declare module "*.css" with { type: "css" }`: they are parsed as an object type whose members must be required, non-`readonly` properties named by an identifier or string other than `resolution-mode`, each with a string literal type (`ModuleAttributesMember` TS1552, `MissingModuleAttributeType` TS1553, `InvalidModuleAttributeName` TS1554, `ModuleAttributeTypeNotString` TS1555, `OptionalModuleAttribute` TS1556, `ResolutionModeModuleAttribute` TS1557, `ReadonlyModuleAttribute` TS1558); the module name must contain `*` unless the declaration is a module augmentation (`ModuleAttributesWithoutPattern`, TS1550). With or without attributes, a name with more than one `*` is only allowed on a module augmentation (`MultipleModuleWildcards`, TS5061). Namespace bodies are var scopes in the semantic model (`ScopeKind::Namespace`). Type aliases accept type parameters. Type aliases, enums, interfaces, and `abstract class` may appear in any statement list; enums may also be the body of `if` or a loop, where type aliases, interfaces, and `abstract class` report `DeclarationInStatementPosition` (TS1156) and `declare` and namespaces are rejected as in a block. |
| TypeScript declaration files | `Language::TypeScriptDeclaration` parses `.d.ts`, `.d.mts`, and `.d.cts` files; the caller selects it by extension. The whole file is an ambient context with the same rules as `declare` declarations. Only declarations are allowed at the top level (`StatementInAmbientContext`, TS1036); variables, functions, classes, enums, and module declarations need `declare` or `export` (`MissingDeclareModifier`, TS1046); and the expression of `export =` or `export default` must be an identifier or qualified name (`AmbientExportExpression`, TS2714). `export as namespace N;` (`NamespaceExportDeclaration`) is supported when the file is a module. Only imports, exports, and `import.meta` make the file a module; `SourceType` has no effect on that. `await` is always usable as a name. |
| TypeScript types | Keyword types (`any`, `unknown`, `string`, `number`, `bigint`, `symbol`, `boolean`, `undefined`, `never`, `object`, `void`), `this`, literals (including `null`, `-1`, `-1n`, and templates without substitutions), type references and qualified names with type arguments (`A.B<C>`), arrays, tuples (named, optional, and rest elements; misplaced ones report `RequiredElementAfterOptional` or `TupleElementAfterRest`), unions, intersections (with an optional leading operator), parentheses, object types `{ … }` with the interface members, function and constructor types, conditional types with `infer`, `keyof`, `unique symbol`, `readonly`, indexed access `T[K]`, mapped types, `typeof`, `import()`, template literal types with substitutions, and type predicates (`x is T`, `asserts x`). Following tsc's grammar checks, these are syntax errors: an unparenthesized function type in a union or intersection (`UnparenthesizedFunctionType`, TS1385–TS1388), `infer` outside the `extends` clause of a conditional type (`InferOutsideConditionalExtends`, TS1338), `readonly` on anything but an array or tuple type (`InvalidReadonlyType`, TS1354), a misplaced `unique symbol` (`MisplacedUniqueSymbol`, TS1330–TS1335), other members in a mapped type (`MappedTypeMember`, TS7061), and the JSDoc types `*`, `?T`, and `!T` (`JsDocType`, TS8020, TS17020). |
| Functions | Identifier parameters, parameters with default values (`a = 1`), destructuring parameters, a trailing comma, and a final rest parameter (`...rest`); bodies containing statements and `return` statements. Function expressions (`function () {}`, `async function f() {}`) and arrow functions (`a => a`, `(a, b) => { … }`, `async x => x`, `async (a) => a`) are parsed through the ES2026 cover grammars: arrow parameters are first read as a parenthesized expression or an `async (…)` call and reinterpreted when `=>` follows. Arrow parameters may also be defaults, patterns, and a final rest; the cover is checked against ArrowFormalParameters, so `(a + b) => c` reports `InvalidArrowParameter`. Arrow and method parameters are always unique in JavaScript (`DuplicateParameter`), as are the parameters of any function with a non-simple parameter list, and such a function cannot contain a `"use strict"` directive (`UseStrictWithNonSimpleParameters`, tsc TS1347). Arrow parameters and cannot be separated from `=>` by a line break (`LineTerminatorBeforeArrow`, tsc TS1200). Function declarations (including `async function`, `function*`, and `async function*`) may appear in any statement list: the top level, function bodies, blocks, `case` clauses, and `static {}` blocks. The name is checked in the enclosing context; the parameters and body of an async function are parsed in an `await` context. Parameters of async functions and methods, and of arrow functions in an `await` context, cannot contain an `await` expression; an `async (…) =>` head is reparsed in an `await` context, so any `await` in it, including `await` used as a name in a nested arrow's parameters, also reports `AwaitInParameters`; TypeScript, like tsc, lets a nested non-async arrow function name a parameter `await`, as in `async (a = (b, await) => 1) => 1`. Generators (`function* g() {}`, `async function* g() {}`, and the corresponding expressions) parse their parameters and body in a `yield` context, where `yield`, `yield expression`, and `yield* expression` are assignment expressions: the operand must start on the same line, and without one `yield` stands alone (`yield)`, `yield;`). A generator expression's name is checked in the `yield` context, a declaration's name in the enclosing one. Parameters of generators, and of arrow functions inside a generator, cannot contain a `yield` expression (`YieldInParameters`, tsc TS2523). In TypeScript mode, the parameters of functions, methods, and parenthesized arrow functions accept type annotations, `?`, and a `this` parameter, and all of them accept a return type. As in tsc, `a ? (b): T => c : d` is read as an arrow function with a return type only when another `:` follows the body; such arrows may be nested. When that cannot be decided because the type or the body exceeds the nesting limit, the parser reports `NestingTooDeep`. A required parameter after an optional one (`RequiredElementAfterOptional`, tsc TS1016), an optional parameter with a default value (`OptionalParameterInitializer`, tsc TS1015), and an optional rest parameter (`OptionalRestElement`, tsc TS1047) are syntax errors. Function declarations, function expressions, and methods accept type parameters `<const T extends U = V>`, following tsc's `parseTypeParameters`; interfaces and type aliases accept the variance modifiers `in` and `out` instead of `const`. An empty list reports `EmptyTypeParameterList` (tsc TS1098); a modifier where tsc's `checkGrammarModifiers` rejects it (`const` on an interface or type alias, `in` or `out` on a function, a repeated modifier, `out in`, or any other modifier) reports `InvalidTypeParameterModifier` (TS1273, TS1274, TS1277, TS1030, TS1029); type parameters on a constructor or an accessor report `TypeParametersNotAllowed` (TS1092, TS1094). Overload signatures, which end with a semicolon instead of a body, are accepted for function declarations (a generator reports `GeneratorOverload`, TS1222); a missing implementation is an ordinary checker diagnostic. Parameters may carry the modifiers `public`, `protected`, `private`, `readonly`, and `override` in any function, because tsc reports parameter properties outside constructors as an ordinary diagnostic (TS2369); other modifiers and wrong orders report `InvalidModifier`, and modifiers on `this`, a pattern, or a rest parameter `InvalidParameterModifier` (TS1433, TS1187, TS1317). Generic arrow functions `<T>(a: T): T => a` and `async <T>(a) => a` are speculated like tsc's `parseParenthesizedArrowFunctionExpression`: when a name or `const` follows `<`, the parser reads type parameters, parameters, and an optional return type, and keeps the arrow only if `=>` follows, otherwise it falls back to an angle-bracket assertion; failed positions are remembered, so nested speculation in parameter defaults and bodies does not backtrack exponentially. A generic arrow with a return type in a `?` branch likewise requires another `:` after the body, except in TSX, where the accepted forms are unambiguous. Arrow function parameters may carry parameter property modifiers, as in `(public a) => a`, because tsc reports TS2369 outside constructors as an ordinary diagnostic. |
| Statements | `var`, `let`, and `const` with one or more comma-separated identifiers or binding patterns, each with an optional initializer (required for `const`, `MissingConstInitializer`, and for patterns outside `for` heads, `MissingDestructuringInitializer`, tsc TS1182); `let` and `const` cannot bind the name `let` (`LetInLexicalBinding`). In JavaScript mode, a name declared by `let`, `const`, a function declaration in a block or `case` clause, or a Module top-level function cannot be declared again in the same scope, including by a `var` hoisted out of a nested block or by a function parameter (`Redeclaration`); function declarations at the Script top level, in function bodies, and in `static {}` blocks count as `var`. In sloppy code, a block may repeat a name bound only by plain function declarations (Annex B.3.2.4); TypeScript mode accepts these, as tsc reports them from its binder symbol table rather than as syntax errors. Also supported: expression statements, the empty statement `;`, nestable block statements `{ … }`; `if`/`else`, `while`, and `do`–`while`; `switch` with `case` and `default` clauses, where all clauses share one block scope and a second `default` reports `DuplicateDefaultClause` (tsc TS1113); `try` followed by `catch`, `finally`, or both, where the `catch` binding is an identifier, a binding pattern, or omitted (`catch {}`), a `try` with neither reports `MissingCatchOrFinally` (tsc TS1472), and a `let` or `const` declared directly in the catch block with the parameter's name reports `Redeclaration` in both modes (tsc TS2492), while a `var` in the catch block (including nested blocks and `for` heads) may share the name of an identifier parameter (Annex B.3.4, in strict code too); `with (object) statement` in sloppy JavaScript Scripts, while strict code (JavaScript Modules and all TypeScript) reports `WithInStrictMode` (tsc TS1101); `for (init; test; update)` with each part optional, `for (left in right)`, and `for (left of right)`, where `let` and `const` in the head get their own block scope, a for-in or for-of head declares exactly one `var`, `let`, or `const` binding (`ForInOfMultipleDeclarations`, tsc TS1091 and TS1188) without an initializer (`ForInOfInitializer`, tsc TS1189 and TS1190; sloppy JavaScript accepts `var identifier = initializer` in a for-in head per Annex B.3.5), a for-of left side cannot start with `let` (`ForOfLeftStartsWithLet`) or be `async` (`ForOfLeftIsAsync`, tsc TS1106), and an expression on the left must be an assignment target in JavaScript, while TypeScript accepts any expression there because tsc reports TS2406 from the checker; `throw expression;`; `debugger;`; unlabeled `break;` inside loops and `switch`, and unlabeled `continue;` inside loops; labelled statements `label: statement`, including chains such as `a: b: while (x) …`, with labelled `break label;` and `continue label;`; and `return;` or `return expression;` inside functions. The body of `if`, `while`, `do`, `for`, and `with` must be a statement: a `const`, `class`, or `let [` body is a syntax error in both modes, as are `function` and `async function` bodies in JavaScript and `let` declarations in TypeScript (tsc TS1156), except that a plain function declaration may be an `if` clause in sloppy JavaScript (Annex B.3.3); it behaves as the sole item of its own block, so its name never clashes with outer declarations. An unlabeled `break` outside a loop or `switch`, or an unlabeled `continue` outside a loop, reports `BreakOutsideIteration` or `ContinueOutsideIteration`, also across a function boundary. A label cannot repeat an enclosing label of the same function (`DuplicateLabel`, compared by decoded name); `break label` must name an enclosing labelled statement (`UndefinedBreakTarget`), and `continue label` must name a label of an enclosing loop, directly or through a chain of labels (`UndefinedContinueTarget`). A labelled function declaration is a syntax error in strict JavaScript code and in loop bodies, `with` bodies, and `if` clauses, and labelled generators, async functions, classes, and lexical declarations are always syntax errors in JavaScript; in sloppy code, a labelled plain function declaration in a statement list is accepted (Annex B.3.1) and declares its name in that list like an unlabelled one. TypeScript mode follows the binder's `checkStrictModeLabeledStatement` and reports `LabelNotAllowedHere` (tsc TS1344) for a label on a declaration or `var` statement; JavaScript accepts a label on `var`. Statement-ending semicolons may be omitted where automatic semicolon insertion applies. A `"use strict"` directive in the directive prologue of a sloppy JavaScript Script or function body makes the rest of that code strict; for a function body, the function name and parameters parsed before it are rechecked under strict rules (strict-mode reserved words, `eval`/`arguments` bindings, duplicate parameters). Other directives, and directives in strict code, parse as ordinary expression statements. `for await (left of right)` is accepted in async function bodies and at the Module top level; it only has the of form (`ForAwaitWithoutOf`), and its left side may be `async`. `using` and `await using` declarations (the explicit resource management proposal, behind its switch in JavaScript) are accepted in statement lists and in `for` and for-of heads, with the scoping of `const`: they bind identifiers only (`UsingBindingPattern`, tsc TS1492), need an initializer except in for-of heads (`MissingUsingInitializer`, tsc TS1155), and cannot appear directly in a `case` or `default` clause (`UsingInCaseClause`, tsc TS1547 and TS1548) or in a for-in head (`UsingInForIn`, tsc TS1493 and TS1494); `using` at the top level of a JavaScript Script reports `UsingAtScriptTopLevel`, which TypeScript accepts because tsc has no such diagnostic; `await using` is limited to async function bodies and the Module top level. TypeScript, like tsc, parses `await using` as a declaration in any context and then applies its grammar checks: inside a non-async function or arrow function, or in the body of a namespace or module declaration, it reports `AwaitUsingOutsideAsyncFunction` (tsc TS2852); at the top level of a TypeScript Script it is accepted only when the file turns out to be a module (a top-level import or export declaration, `import x = require(…)`, `export =`, or `import.meta` anywhere), and otherwise reports `AwaitUsingAtScriptTopLevel` (tsc TS2853). `await using [a] = …` is not a declaration but an assignment to an `await` expression, rejected in both modes. TypeScript treats `for await` like `await` expressions, following tsc (see the unary expressions row): a non-async function or the body of a namespace or module declaration reports `ForAwaitOutsideAsyncFunction` (tsc TS1103), and the top level of a Script accepts it only when the file is a module, otherwise reporting `ForAwaitAtScriptTopLevel` (TS1431). In TypeScript mode, function declarations, including generators and async functions, may be the body of `if` or a loop, as in tsc; their names belong to the enclosing scope. In TypeScript mode, variables accept type annotations and `let x!: T` (`InvalidDefiniteAssignment` without an annotation or with an initializer), except in for-in and for-of heads (`ForInOfTypeAnnotation`, tsc TS2404 and TS2483); a `catch` parameter annotation that is visibly neither `any` nor `unknown` reports `CatchTypeAnnotation` (tsc TS1196), while type references such as `catch (e: Error)` are accepted because the answer depends on type information. |
| Primary expressions | Identifiers, strings, numbers, `null`, `true`, `false`, `this`, parenthesized expressions, array and object literals, and class expressions |
| Array and object literals | Array literals with holes and spread elements (`[a, , ...b]`); object literals with identifier, string, numeric, and computed keys, shorthand properties, spread properties, methods, `async` methods, and `get`/`set` accessors. Accessors take no parameter or exactly one non-rest parameter (`InvalidAccessorParameters`, tsc TS1054, TS1049, TS1053). A second `__proto__: value` reports `DuplicateProto` unless the literal becomes an assignment pattern. A shorthand with an initializer (`{ a = 1 }`) is accepted only as part of a pattern and otherwise reports `CoverInitializedName`. TypeScript mode follows tsc's `checkGrammarObjectLiteralExpression`: properties with the same static name (compared after numeric normalization, so `1` and `1.0` collide) report `DuplicateObjectProperty` (TS1117), `DuplicateObjectMethod` (TS2300), `DuplicateObjectAccessor` (TS1118), or `ObjectPropertyAndAccessor` (TS1119). Generator methods `*m() {}` and `async *m() {}` are supported; In TypeScript mode, methods accept type parameters. |
| Classes | Class declarations (in any statement list; the name is a lexical declaration that takes part in `Redeclaration` checks in JavaScript mode) and class expressions, optionally with `extends LeftHandSideExpression`; the whole class, including its name and `extends` clause, is strict mode code. Class bodies support `;`, methods, `get`/`set` accessors, `async` and generator methods, `constructor`, `static` members, identifier, string, numeric, and computed names, and fields with or without initializers; a field ends at `;`, `}`, or a line break. `static`, `get`, `set`, and `async` are modifiers only when a member name follows, and member names otherwise. JavaScript mode reports the ES2026 §15.7.1 early errors `DuplicateConstructor`, `InvalidConstructor` (a getter, setter, generator, or async constructor), `ClassFieldNamedConstructor`, and `StaticPrototype`, and `ArgumentsInClassInitializer` for `arguments` in a field initializer, including inside its arrow functions. TypeScript mode reports only tsc's grammar diagnostics: an `async` or `static` constructor (TS1089) and a field named `constructor` (TS18006); duplicate constructors, static `prototype` members, and `arguments` in initializers are ordinary checker diagnostics and are accepted. `super.x` and `super[x]` may appear in object and class methods, field initializers, and arrow functions inside them, and `super(…)` only in the constructor of a derived class; elsewhere JavaScript mode reports `SuperPropertyNotAllowed` or `SuperCallNotAllowed` (ES2026 §15.2.1, §15.7.1, §13.2.5.1, §16.1.1), while TypeScript mode accepts them (tsc reports them from the checker). In both modes `super` not followed by arguments or a member access reports `UnexpectedSuper` (tsc TS17011), and JavaScript also rejects `new super()`. `static { … }` blocks are evaluated like function bodies: they have their own var and lexical scope, labels, `break`, and `continue` do not cross them, `return` reports `ReturnOutsideFunction`, the body is parsed in an `await` context where `await` cannot be a name, and an `await` expression or `for await` reports `AwaitInStaticBlock` in both modes (tsc TS18037, TS18038, TS18041); JavaScript also rejects `arguments` and `super()` in them. Private fields, methods, and accessors (including static ones) are named `#name`, accessed as `object.#name`, and tested with `#name in object` in relational expressions (only as the direct left operand of `in`, otherwise `UnexpectedPrivateName`). Both modes reject `#name in object` outside class bodies (`PrivateNameOutsideClass`, tsc TS18016) and `#constructor` (`PrivateConstructorName`, TS18012). JavaScript mode also reports, per ES2026 §15.7.1 and §16.1.1, private names not declared by any enclosing class (`UndeclaredPrivateName`; a reference may precede its declaration), duplicate private names in one class body (`DuplicatePrivateName`, except one getter and one setter that are both static or both non-static), `object.#name` outside class bodies, `super.#name`, and `delete object.#name` in strict code (`DeletePrivateName`); TypeScript mode accepts these (tsc reports them from its binder and checker), and also accepts `object.#name` outside class bodies (tsc reports a syntax diagnostic only when `object` has type any, which a single-file parser cannot decide). TypeScript mode reports `PrivateMethodAssignment` (tsc TS2803) when `object.#name` is the target of an assignment, compound or logical assignment, `++`/`--`, destructuring, or `for-in`/`for-of`, and the declaration of `#name` found through the enclosing classes is a method; the target may be wrapped in parentheses or `!`, and the declaration may follow the reference. Decorators (proposal, JavaScript switch `Proposals::DECORATORS`) may precede a class declaration, a class expression, and every class element except a constructor or `static` block, and may be written before or after `export` or `export default` but not both (`DecoratorsAroundExport`); elsewhere they report `DecoratorNotAllowed`. A decorator is an identifier, a `.` member chain, one call of either, or a parenthesized expression, and anything else reports `InvalidDecoratorExpression` or another syntax error; TypeScript mode also accepts `!` in it. Class decorators are parsed in the context around the class, not as strict mode code. `accessor` followed by a member name on the same line declares an auto-accessor field (`InvalidAccessorModifier` on other members). TypeScript parameter decorators are accepted on constructors, methods, and setters with a body in a class declaration and report `DecoratorNotAllowed` elsewhere, as do decorators on a `declare` field of a class expression (TS1206); tsc also requires `experimentalDecorators`, which the parser has no option for. TypeScript fields accept type annotations, `x?`, and `x!: T`, and a computed field name must be a literal or a name such as `a.b` (`DynamicClassFieldName`, tsc TS1166). TypeScript classes also accept type parameters, type arguments after `extends` (`extends B<T>`, `extends f<T>()`), `implements` (repeated or misplaced clauses and a second base class report `InvalidClassHeritage`, TS1172–TS1175), `abstract class`, `declare class`, the member modifiers `public`, `protected`, `private`, `readonly`, `override`, `abstract`, and `declare`, index signatures (also `static`), optional methods `m?()`, overload signatures, and parameter properties. Modifiers are checked for kind, order, duplicates, and conflicts as in tsc's `checkGrammarModifiers` (`InvalidModifier`), and a class body in an ambient context follows the ambient rules above. JavaScript mode parses field initializers as `[~Yield, ~Await]` rather than following the ES2026 §15.7 grammar literally, as proposed in the open specification issues [#2437](https://github.com/tc39/ecma262/issues/2437) and [#3333](https://github.com/tc39/ecma262/issues/3333): `await` and `yield` expressions are syntax errors, and `await` alone is a name in Script code. TypeScript mode follows tsc, which parses field initializers outside both contexts (`parsePropertyDeclaration`): an `await` expression reports `AwaitExpressionOutsideAsyncFunction` (TS1308, also in modules), or `AwaitInStaticBlock` (TS18037) when the class is inside a `static` block, `await` not followed by an operand is a name, and `yield` is a reserved word in class code (TS1213, TS1163). |
| Modules | Import declarations at the top level of a Module (ES2026 §16.2.2): `import 'm'`, a default import, `* as ns`, and `{ a, b as c, 'd' as e }` (with a trailing comma), combined as the grammar allows, followed by an optional `with { key: 'value' }` clause whose keys are IdentifierNames or strings. Imported bindings are lexical declarations of the module (`Redeclaration` in JavaScript mode, including duplicates within one declaration); a repeated attribute key reports `DuplicateImportAttribute` in JavaScript (tsc has no syntax diagnostic). JavaScript reports `ModuleDeclarationOutsideModule` for import declarations in a Script; TypeScript accepts them there because tsc treats such a file as a module. Import declarations anywhere else report `ModuleDeclarationNotAtTopLevel` (tsc TS1232). The phase imports `import source x from 'm'` and `import defer * as ns from 'm'` (the source-phase-imports and import-defer proposals) are accepted in TypeScript and, with `Proposals::SOURCE_PHASE_IMPORTS` or `Proposals::IMPORT_DEFER`, in JavaScript; `source` takes exactly one default binding and `defer` exactly one namespace (tsc TS18111, TS18112, TS18058, TS18059, TS18117), and `import source from 'm'` is still a default import. TypeScript also accepts `import type` with a default import, `* as ns`, or named imports (`ImportPhase::Type`; both a default import and named bindings report `TypeOnlyImportWithDefaultAndNamed`, tsc TS1363), inline `type` specifiers such as `{ type a, type b as c }` (inside `import type` or `export type` they report `TypeModifierInTypeOnlyList`, TS2206, TS2207), and `import a = require('m')`, `import a = N.b`, and `import type a = require('m')` (`import type` with an entity name reports `TypeOnlyImportAlias`, TS1392; the `require` argument may be any expression, since a non-string one is only the ordinary diagnostic TS1141 in tsc). Export declarations at the top level of a Module (ES2026 §16.2.3): `export * from 'm'`, `export * as name from 'm'`, `export { a, b as c, d as 'e' }` with or without `from 'm'`, each `from` form followed by an optional `with` clause; `export` before `var`, `let`, `const`, function, async function, generator, and class declarations; and `export default` followed by a function or class declaration whose name may be omitted, or by an assignment expression ended by a semicolon. Without `from`, a local name cannot be a string (`StringLocalExport`, tsc TS1003); in JavaScript it also cannot be a reserved word. The same position rules as for imports apply. In a JavaScript Module, a string ModuleExportName with a lone surrogate reports `IllFormedModuleExportName` (ES2026 §16.2.1.1; tsc has no diagnostic, so TypeScript accepts it), and the exported names must be unique (`DuplicateExport`, compared by decoded value, `export default` counting as `default`) and every local name of `export { … }` without `from` must be declared at the module top level (`UndeclaredExport`), ES2026 §16.2.1.1; TypeScript accepts both because tsc reports them from its binder and checker. `export interface`, `export type A = …`, `export enum`, `export declare …`, `export namespace`/`module`, `export type { … }` and `export type * …` (with or without `from`), `export = expression;`, and `export import a = b` are supported; `export` before any other import declaration reports `ImportDeclarationWithModifiers` (TS1191), and `export as namespace N;` reports `GlobalModuleExportOutsideDeclarationFile` because tsc allows it only at the top level of declaration files that are modules (TS1314–TS1316). `export default interface I {}` is a declaration. In the body of a namespace or module declaration, `export default` works as at the top level, except that a default-exported declaration is allowed only in a module named by a string or in `global`, and elsewhere reports `DefaultExportInNamespace` (TS1319); in such an ambient module, the expression of `export =` or `export default` must be an identifier or a qualified name (`AmbientExportExpression`, TS2714). The body of a module augmentation (`declare global` or `declare module "m"`) may contain any import or export; tsc's TS2666 and TS2667 are not reported. In TypeScript, the module specifier after `from` or in `require(…)` may be any expression, since tsc reports a specifier that is not a string only as the ordinary diagnostic TS1141. |
| Destructuring | Array and object binding patterns with defaults, nested patterns, and rest elements in `var`, `let`, `const`, `for` heads, `catch` parameters, function and method parameters, and arrow parameters. Array and object literals on the left of `=` or of a for-in/of head become assignment patterns (ES2026 §13.15.5), whose deferred early errors are resolved after the rewrite. A rest element must come last (`RestElementNotLast`), cannot be followed by a comma (`RestElementTrailingComma`, tsc TS1013), and cannot have an initializer (`RestElementInitializer`); an object rest must be a simple target (`ObjectRestPattern`, tsc TS2501), and every assignment-pattern element must be a valid target (`InvalidDestructuringTarget`). In TypeScript mode, element targets, rest position and initializers, and methods in assignment patterns are left to the checker, as in tsc, so only TS1013 and TS2501 remain syntax errors. Names bound by patterns follow the same redeclaration and strict-mode rules as identifier bindings. |
| Binary expressions | `+`, `-`, `*`, `/`, `%`, `**`, `<<`, `>>`, `>>>`, `<`, `>`, `<=`, `>=`, `in`, `instanceof`, `==`, `!=`, `===`, `!==`, `&`, `^`, `\|`, `&&`, `\|\|`, `??` |
| Member access and calls | `a.b`, whose property name may be a reserved word, `a[b]`, and `f(a, b)` with an optional trailing comma and spread arguments (`f(...a)`), chained in any order, and tagged templates ``tag`a${b}` `` in the same chains (a line break before the template does not insert a semicolon). `new callee(arguments)` and `new callee` without arguments, where the callee is a member chain without calls and arguments belong to the innermost `new` (`new new A()()` is `new (new A())()`); an optional chain right after the callee reports `OptionalChainInNewCallee` (tsc TS1209). `new.target` must be spelled without escapes (`InvalidMetaProperty`, tsc TS17012, which compares the decoded name and so accepts escapes in TypeScript mode); in JavaScript it is only allowed inside a non-arrow function or an arrow function nested in one (`NewTargetOutsideFunction`), while TypeScript accepts it anywhere because tsc reports TS17013 from the checker. Optional chains `a?.b`, `a?.[b]`, `a?.(b)`, and `a?.#b`, followed by any member accesses and calls, are wrapped in a `ChainExpression` that ends at parentheses and operators. A tagged template anywhere in an optional chain, even after a line break, reports `OptionalChainTemplate` (ES2026 §13.3.1.1, tsc TS1358). JavaScript mode rejects optional chains as assignment, update, `for`-`in`/`of`, and destructuring targets (ES2026 §8.6.4) and, in strict code, `delete` of a chain ending in a private name (§13.5.1.1); TypeScript mode accepts those targets (tsc reports them from the checker) but rejects any private name in an optional chain (`PrivateNameInOptionalChain`, tsc TS18030; `a?.#b` reports `ExpectedPropertyName`, tsc TS1003). TypeScript type arguments are described below. `import(source)` and `import(source, options)` (ES2026 §13.3.10, with an optional trailing comma; empty, spread, or extra arguments and `new import(…)` are syntax errors, tsc TS1450/TS1325) produce `ImportExpression`. `import.meta` must be spelled without escapes (`InvalidImportMeta`, tsc TS17012, which compares the decoded name) and, in JavaScript, appear in a Module (`ImportMetaOutsideModule`, ES2026 §13.3.1); TypeScript accepts it in a Script because tsc treats such a file as a module, and rejects `new import.meta` like tsc's `parseNewExpressionOrNewDotTarget`. The phase imports `import.source(…)` and `import.defer(…)` take the same arguments and also produce `ImportExpression`, in TypeScript and, with the matching proposal switch, in JavaScript, Scripts included; the name must be followed directly by `(` (tsc TS1005). TypeScript's `import.defer?.(…)`, which the proposal does not allow but tsc does not diagnose, is accepted as an `ImportExpression` with `optional` set, wrapped in a `ChainExpression`; `import.source?.(…)` is a syntax error (tsc TS18114). Neither form is an assignment target in JavaScript. Import declarations are described under Modules. |
| Unary expressions | Prefix `+`, `-`, `!`, `~`, `typeof`, `void`, and `delete`. `await expression` inside async functions, async arrow functions, and async methods, and at the top level of Module code; as with the other unary operators, an unparenthesized `await a` cannot be the left operand of `**`. Following tsc, TypeScript also parses `await` as an `await` expression elsewhere when an identifier, keyword, private name, or numeric or string literal follows on the same line (in `await (x)` and `await [x]`, `await` stays an identifier): non-async functions (including the parameters of plain arrow functions), enum members, and the bodies of namespace and module declarations report `AwaitExpressionOutsideAsyncFunction` (tsc TS1308), and the top level of a Script accepts it only when the file is a module, otherwise reporting `AwaitExpressionAtScriptTopLevel` (TS1375). When a Script file is a module and also references the name `await` at the top level (as in `await (x)`), tsc reparses those statements in an `await` context; this parser does the same, so `await (x)` becomes an `await` expression. TypeScript also has the postfix non-null assertion `a!` (see below). |
| Update expressions | Prefix `++a` and `--a`, and postfix `a++` and `a--` |
| Assignment, conditional, and comma | `=`, the compound assignments `+=` `-=` `*=` `/=` `%=` `**=` `<<=` `>>=` `>>>=` `&=` `\|=` `^=`, the logical assignments `&&=` `\|\|=` `??=`, `a ? b : c`, and comma expressions `a, b`, plus destructuring assignment `[a, b] = c` and `({ a, b } = c)`. |
| JSX and TSX | `Language::Jsx` (`.jsx`; tsc also parses `.js` files this way) and `Language::Tsx` (`.tsx`) parse JSX as in tsc's `parseJsxElementOrSelfClosingElementOrFragment`: elements `<a …>children</a>` and `<a … />`, fragments `<>…</>`, tag names that are intrinsic (starting with a lowercase letter or containing `-`, `JsxIdentifier`), references (`Identifier`), `this`, member names `A.B.C`, and namespaced names `ns:tag`; attributes `name`, `name="…"` (no `\` escapes, may span lines), `name={expression}`, and `name=<element />`, spread attributes `{...x}`, and, in TSX, type arguments `<C<T> />`; children are text (all whitespace is kept), `{expression}`, empty `{}` or `{/* comment */}`, `{...x}`, and nested elements. An element is a unary operand: it takes no member access, call, or postfix operator, and a following `<` reports `AdjacentJsxElements` (TS2657). A closing tag must repeat the opening name (`JsxClosingTagMismatch`, TS17002/TS17008; `UnclosedJsxElement` and `UnclosedJsxFragment` at the end of input, TS17008/TS17014); `>` and `}` cannot appear in text (`UnexpectedJsxTextCharacter`, TS1382/TS1381); names cannot contain escapes (`EscapeInJsxName`, TS17021); and the grammar checks report duplicate attributes (`DuplicateJsxAttribute`, TS17001), an empty attribute expression (`EmptyJsxAttributeExpression`, TS17000), and a comma expression in a container (`CommaInJsxExpression`, TS18007). TSX has no angle-bracket assertions: as in tsc, `<T,>(x) => x`, `<T = U>(x) => x`, and `<T extends U>(x) => x` (optionally with `const`) are generic arrow functions, and any other expression-initial `<` starts JSX. Neither JSX mode recognizes Annex B HTML-like comments. HTML character references in text and attribute strings are decoded in the AST: `&#123;`, `&#x7D;`, and the 253 names tsc supports (the 252 of HTML4 plus `&apos;`); anything else (an unknown name, a missing `;`, a value above `0x10FFFF`) is not an error and stays as written. The node span gives the raw text. In the semantic model, reference tag names are read; closing tag names are not visited again. |
| Trivia | ECMAScript whitespace and line terminators, `//` line comments, `/*…*/` block comments, and a hashbang at the start of source; in JavaScript Script code, Annex B HTML-like comments (`<!--` anywhere, `-->` at the start of a line or of the source); tokens retain preceding line-break information |

For example, the parser accepts:

```js
var a = 1, b = ++a;
var result;
function scale(value) {
  var factor = -(2 + 3);
  { log(factor); }
  return value * factor / Math.max(value, list[0]);
}
result = a ? scale(a++) : 0, a += 1;
```

Expressions use a static Pratt parser with binding powers. Binary operators other than `**` associate to the left. Mixing `??` with `||` or `&&` requires parentheses and otherwise reports `MixedNullishCoalescing`; like tsc, TypeScript mode accepts a few forms that ES2026 rejects, such as `a && b ?? c ?? d`. Exponentiation associates to the right: `2 ** 3 ** 2` means `2 ** (3 ** 2)`. Parentheses remain explicit `ParenthesizedExpression` nodes.

In TypeScript mode, `<` and `<<` after an operand may start type arguments, as in tsc's `tryParseTypeArgumentsInExpression`: they are type arguments when a type list and a single `>` follow and the next token satisfies `canFollowTypeArgumentsInExpression` (`(`, a template, a line break, a binary operator, or a token that cannot start an expression); otherwise the parser falls back to a comparison or shift, as in `i < n`, `a < b > c`, `a < b ? c : d`, and `x << 1`. A bounded token lookahead first rules out impossible cases, then the parser speculates from a checkpoint and rewinds in O(1) on failure; positions known to fail are remembered, so speculation stays linear on long chains and polynomial when type arguments nest inside computed names of type members. The type arguments are wrapped in an `ExpressionWithTypeArguments`: before arguments or a template it is the callee or tag of a call (`f<T>(x)`, `a?.<T>()`), `new C<T>()`, or a tagged template, and otherwise an instantiation expression `f<T>`; decorators and class `extends` accept the same forms. A property access after an instantiation expression reports `InstantiationExpressionPropertyAccess` (tsc TS1477), and `super<T>` reports `SuperTypeArguments` (TS2754). A structural error in the types, such as tuple element order, is reported when the source is invalid as an expression too, or when the lookahead has confirmed that a continuable `>` follows; when a second, longer lookahead (1024 tokens, stopping at a regular-expression literal) cannot decide either, the source is parsed as a comparison. Nesting past the depth limit reports `NestingTooDeep`. Errors that may turn out to be valid expressions are reported only once the type arguments are accepted: a missing type, JSDoc types, misused `unique`, `readonly`, and `infer`, and computed member names that are neither literals nor names such as `a.b`. So `f<?>` reports `ExpectedType`, while `a < unique * 2` and `a < { [f<T>(x)]: 1 }` are comparisons. JavaScript mode always parses `<` as an operator.

Assignment and the conditional operator bind more loosely than every binary operator and associate to the right; comma expressions are stored as one flat `SequenceExpression`. The left side of an assignment must be a left-hand-side expression in both modes, so `a + b = c` and `++a = 1` are syntax errors. JavaScript mode additionally requires a simple target (an identifier or member expression, optionally parenthesized) and reports `InvalidAssignmentTarget` otherwise; in strict code, assigning `eval` or `arguments` reports `RestrictedAssignmentIdentifier`. A call such as `f() = 1` or `f() += 1` is accepted only in non-strict Script code under the web-compat rule of ES2026 §8.6.4, and logical assignment never accepts it. TypeScript mode leaves target checks like TS2364 to the type checker and rejects only bare `eval` and `arguments` targets. Like tsc, TypeScript mode skips the `??` mixing check when the `??` is the direct operand of an assignment or comma, as in `x = a && b ?? c`.

An unparenthesized unary expression cannot be the left operand of `**`: `-2 ** 2` and `!a ** b` are rejected, while `(-2) ** 2`, `-(2 ** 2)`, and `2 ** -2` are accepted. Signs are unary AST nodes, not part of a numeric token.

In strict JavaScript code, `delete x` reports `DeleteOfIdentifier`, including a parenthesized identifier such as `delete ((x))` (ES2026 §13.5.1.1). TypeScript mode follows the binder's `checkStrictModeDeleteExpression`: it rejects `delete x` but accepts `delete (x)`. Non-reference operands such as `delete 1` are accepted in both modes. In TypeScript mode, a `!` that follows a member or call expression on the same line is a non-null assertion (`NonNullExpression`, parser.go's `parseMemberExpressionRest`): `a!.b`, `f()!`, `new a!()`, and inside optional chains, where the chain continues past it (`a?.b!.c`). Its operand may be an assignment, update, for-in/of, or destructuring target, which the checker validates. In JavaScript it is a syntax error.

In TypeScript mode, `as` and `satisfies` on the same line as their operand produce `AsExpression` and `SatisfiesExpression` (parser.go's `parseBinaryExpressionRest`), including `as const`, whose `const` is a `TypeReference`. They bind like relational operators: `a + b as T` asserts the sum and `a == b as T` asserts `b`. As in tsc (microsoft/TypeScript#63527), the chain stops after an assertion when the next operator would bind tighter than the last binary operator, so `a + b as T * c` is a syntax error while `a as T * c` is `(a as T) * c`; `!a as T ** b` reports `UnaryBeforeExponentiation`. An assertion is not a LeftHandSideExpression, so `a as T = b` reports `InvalidAssignmentTarget`, while a parenthesized assertion may be an assignment, update, destructuring, or for-in/of target, which the checker validates. In JavaScript they are syntax errors. Angle-bracket assertions `<T>x` produce `TypeAssertion` (parser.go's `parseTypeAssertion`); the operand is a unary expression and the whole binds like a unary operator, so `<T>a ** b` reports `UnaryBeforeExponentiation` (TS17007), `<T>a = b` reports `InvalidAssignmentTarget`, and `++<T>a` and `new <T>a` are syntax errors. tsc rejects angle-bracket assertions and generic arrows with a single unconstrained type parameter in `.mts` and `.cts` files (TS7059, TS7060); the parser treats `.mts` and `.cts` as `.ts` and intentionally does not check for them.

Both `++` and `--` produce `UpdateExpression` nodes. An update expression can serve as the left operand of `**`, as in `--a ** 2` and `a++ ** 2`. Postfix updates must follow their operand on the same line, counting line breaks inside comments. Prefix updates allow a line break before their operand. Within the current JavaScript subset, the operand must be an identifier or a member expression, optionally parenthesized. A call such as `f()++` is accepted only in non-strict Script code, under the web-compat rule of ES2026 §8.6.4; strict code rejects it. TypeScript mode accepts syntactically valid forms such as `++1` and `1--` and leaves operand checks like TS2357 to the type checker. It rejects bare `eval` and `arguments` operands under the binder's strict-mode grammar rule.

The lexer recognizes adjacent `++` and `--` as complete tokens. With a space, `+ +2` and `- -2` use two unary operators. The lexer also uses longest match for the other operators. `?.` is the optional-chaining token only when no decimal digit follows, so `a?.5:1` is a conditional expression. After an operand that cannot be arrow parameters, `=>` is a syntax error. Like tsc's scanner, the lexer always scans `>` as a single token; in operator position the parser rescans it together with immediately following `>` and `=` characters into `>=`, `>>`, `>>>`, `>>=`, or `>>>=`, so `a > = b` is a syntax error. At the start of an expression, the parser rescans `/` and `/=` as a regular-expression literal (as in `/=/`), and after a template substitution it rescans `}` as the template continuation; a lookahead never rescans, so it stops conservatively at those tokens.

By default, expressions and nested statements may nest at most `DEFAULT_MAX_NESTING_DEPTH` (256) levels. The outermost expression is one level, and each parenthesized group, operand of a prefix unary or update operator, or right operand of `**` adds another, as does each computed member index, each call argument, each `new` callee, and each template substitution. Each JSX element or fragment, each block statement, each `if`, `while`, and `do` statement, each label, and each function (declaration, expression, method, or accessor) or arrow function `{ … }` body also adds a level, and the expressions and statements inside count on top of it; an arrow function expression body counts as an expression. Postfix updates and member or call chains use the operand's level. Deeper input returns `NestingTooDeep` instead of exhausting the call stack; set it with `ParseOptions::with_max_nesting_depth` and pass the options to `parse_with_options` to change the limit. Left-associative chains such as `1 + 2 + 3` do not accumulate levels, so AST depth is not bounded by this limit: a long chain builds an equally deep left subtree. The debug printers therefore have a separate `DEFAULT_TREE_DEPTH` (256) limit and print `…` in place of deeper subtrees. Use `ast.tree().max_depth(n)` in Rust or `node js/read.mjs --max-depth N` to change that depth. Raising any of these limits requires a correspondingly larger stack.

Whitespace and comments preserve source byte offsets. LF, CR, LS, and PS count as line terminators; CRLF is consumed as one sequence while retaining its two-byte source span. A line break inside a block comment contributes to the next token's line-break flag, including EOF. Block comments do not nest. Hashbang comments are accepted only at byte offset zero, with no preceding BOM or whitespace. In JavaScript Script code, `<!--` starts a single-line comment anywhere, and `-->` starts one when only whitespace and single-line block comments separate it from a line break or from the start of the source (ES2026 Annex B.1.1); elsewhere `-->` is `--` followed by `>`. Module code, TypeScript, and JSX, like tsc, do not recognize either form.

Semicolons that end `var`, `return`, `throw`, `debugger`, `break`, `continue`, and expression statements may be omitted under ES2026 §12.10 automatic semicolon insertion: when the next token follows a line break, is `}`, or is the end of input, the statement ends at its last token, and its span excludes the inserted semicolon. A `(`, `[`, or `.` after a line break continues the previous expression as a call or member access, except after a postfix update, which nothing can continue. Supported binary, assignment, and conditional operators and `,` after a line break continue the previous line. TypeScript mode follows tsc's `parseRightSideOfDot` and rejects a `.` followed by a line break when the property name on the next line is followed by another name on the same line, as in `a.\nb in c`. No line break may separate `return` from its argument, including one inside a comment: a line break after `return` ends an argument-less return, and the next line starts a new statement. The same applies to the label position after `break` and `continue`. A line break after `throw` reports `LineBreakAfterThrow`, because the expression cannot be omitted. The semicolon after `do … while (…)` is always optional, even on the same line, so `do ; while (0) x` is two statements. As in tsc, TypeScript mode does not treat `as` or `satisfies` after a line break as a type assertion. After semicolon insertion, an extra top-level `}` is a syntax error.

The proposals after ES2026 that have a switch are all supported: explicit resource management (`using`), decorators (`@`, `accessor` fields), and phase imports (`import source`, `import defer`). With the proposal switches off, JavaScript mode judges by ES2026 alone and reports proposal syntax (`using x`, `@`, `accessor x`, `import defer`, `import.source(…)`, and so on) as a syntax error; with the matching switch on, and always in TypeScript mode, that syntax is accepted. At the start of a statement, TypeScript's `type`, `declare`, `namespace`, `module`, `abstract`, and `global` begin a declaration when a name follows on the same line; other modifier combinations report tsc's first grammar diagnostic. A top-level `return` is rejected as a syntax error with `ReturnOutsideFunction`. JavaScript mode can be used to decide whether ES2026 source is valid; TypeScript mode reports only syntax diagnostics, so accepted source may still have type errors.

## Literals and identifiers

- **Numbers:** decimal integers, fractions (`1.5`, `1.`, `.5`), exponents (`1e3`, `1E-3`), `0x`/`0o`/`0b` radix prefixes (either case), and numeric separators `_`. A separator must sit between two digits and may not follow a lone `0`; otherwise `InvalidNumericSeparator` is reported. A radix prefix or exponent indicator without digits reports `ExpectedDigit`. A `.` directly after a decimal integer belongs to the fraction, so `1..x` is `1.` followed by `.x`. Values are stored as `f64`, rounded to nearest (ties to even) per IEEE 754, with overflow to positive infinity; the node span preserves the original spelling. BigInt literals (`10n`, `0x1Fn`, `1_000n`) are integer forms followed by `n`; `1.5n`, `1e3n`, and `01n` report `IdentifierStartAfterNumericLiteral`. A `BigIntLiteral` keeps its value as text without the `n` and separators but with any radix prefix (`0x1Fn` is `0x1F`), so JavaScript's `BigInt(text)` yields the value; the text references the source unless separators had to be removed. In TypeScript mode a BigInt name on an object literal `key: value` property reports `BigIntPropertyName` (tsc's TS1539). Legacy leading-zero forms (ES2026 §12.9.3) are accepted in non-strict code: `0123` is a LegacyOctalIntegerLiteral with octal value 83 and takes no fraction or exponent (`07.x` is a member access), while a form containing `8` or `9` such as `08`, `08.5`, or `09e1` is decimal. Neither takes separators or `n`. In strict code, which includes class bodies, Modules, and all TypeScript, they report `LegacyNumericLiteral` at the literal (§12.9.3.1; tsc's TS1121 and TS1489).
- **Strings:** single or double quotes and raw UTF-8 text, including unescaped U+2028 and U+2029. All ES2026 escapes are decoded: `\n` `\r` `\t` `\b` `\f` `\v`, `\\` `\"` `\'`, `\0` when no decimal digit follows, two-digit `\xHH`, four-digit `\uXXXX`, `\u{...}` up to `0x10FFFF`, surrogate pairs (either half may use the braced form), NonEscapeCharacter such as `\q`, and line continuations (backslash plus LF, CR, CRLF, LS, or PS), which add no characters. Legacy octal and non-octal decimal escapes (`\1`, `\101`, `\08`, `\8`) are decoded in non-strict code; in strict code, including directives that precede a `"use strict"` directive in the same prologue, they report `LegacyEscapeInStrictMode` at the backslash (§12.9.4.1; tsc's TS1487 and TS1488). Lone surrogate escapes (`'\uD800'`, or two halves in the wrong order) are valid, because a string value is a sequence of UTF-16 code units (§12.9.4.2); such values are stored as WTF-8 in a separate pool and read through `Ast::string_value`, which returns `StringValue::Wtf8`. A high and a low surrogate separated only by a line continuation still form a pair. The lexer validates every escape before returning the string token, so escape diagnostics point at the backslash and precede errors in later tokens. Apart from the strict-mode rule above, JavaScript and TypeScript accept and reject the same escapes.
- **Templates:** no-substitution templates and templates with `${…}` substitutions, untagged or tagged. Each `TemplateElement` carries the raw value (TRV, with CR and CRLF normalized to LF) and the cooked value (TV), which decodes the string escapes above and also normalizes line endings. An unterminated template reports `UnterminatedTemplate`. In an untagged template a NotEscapeSequence is an early error (ES2026 §13.2.8.1): `\0` before a digit and `\1`–`\9` report `DigitEscapeInTemplate`, and malformed `\x` and `\u` escapes report the string diagnostics, all at the backslash; in a tagged template the cooked value is absent instead. Lone surrogate escapes are kept as WTF-8, as in strings; a pair does not span a substitution, and an LF from a normalized CR separates its halves.
- **Regular expressions:** the body and flags are scanned per ES2026 §12.9.5: `/` inside a class `[…]` does not end the literal, and a line terminator or the end of input reports `UnterminatedRegExp`. Flags must be distinct members of `dgimsuvy`, and `u` and `v` cannot appear together (`InvalidRegExpFlag`, `DuplicateRegExpFlag`, `ConflictingRegExpFlags`, at the offending flag). The pattern is then checked against the grammar and early errors of ES2026 §22.2.1 (`InvalidRegExp`, at the offending position): `u`/`v` patterns follow the main grammar, including Unicode property escapes (names as of Unicode 18.0.0) and `v`-mode class set operations; other patterns follow the Annex B.1.2 web-compatibility grammar. Named groups (including duplicates in different alternatives) and pattern modifiers are supported. TypeScript mode additionally reports the stricter Annex B escape diagnostics of tsc, such as legacy octal escapes and `\p{…}` without `u`.
- **Identifiers:** Unicode 18.0.0 `ID_Start`/`ID_Continue` properties with ECMAScript additions, using the exact dependency requirement `unicode-id-start = "=1.5.0"`. Raw Unicode names, `\uXXXX`, and `\u{...}` are supported and validated separately at initial and subsequent positions. Valid escaped spellings have the same identifier value as their raw counterparts. No Unicode normalization is performed; `é` and `e\u0301` remain different names.
- **Keywords and literal names:** the complete ES2026 reserved-word table is recognized. Keyword syntax requires unescaped source spelling; identifier checks use decoded names. Thus `var if = 1;` and `var \u0069f = 1;` are rejected, and `\u0076ar` cannot act as the `var` keyword. `null`, `true`, and `false` still produce literal nodes in expression positions.
- **Name contexts:** JavaScript Script code is non-strict unless a `"use strict"` directive makes the script or a function body strict. Module code (`SourceType::Module`) is strict and reserves `await` throughout, so strict-mode reserved words, `eval`/`arguments` bindings, `eval++`, and duplicate parameter names are rejected there. TypeScript mode rejects strict-mode reserved words in runtime bindings, references, and interface names. `eval` and `arguments` are valid interface names and produce a strict-mode error in runtime bindings. Properties may use reserved words as names, as in `interface I { package: number }`. In TypeScript Module code, as in tsc for files treated as ES modules (for example with `moduleDetection: force` or `.mts`), `await` is reserved only at the top level; bindings and type references in ambient declarations (`declare …`) may be named `await`, but interfaces and type aliases may not, and `import await = N.a` is valid only inside a namespace or when the file is not a module (TS1262). Enums, namespaces, and names inside namespace bodies may also be named `await`; type parameters of functions, methods, and interface members are checked in the enclosing `[Await]` context, and the expression of `export default` or `export =` is always parsed in `[+Await]`. Async function and arrow bodies and Module top levels reserve `await` and parse `await` expressions; generator parameters and bodies reserve `yield`. In JavaScript, the name of a function expression is not affected by an enclosing `[Await]`; TypeScript, like tsc, rejects `(function await() {})` in async functions and static blocks (TS1359); at the top level under `SourceType::Module`, it is valid, like `enum await {}` inside a block, only when tsc does not reparse the statement (that is, when the statement has no reference such as `await (x)`).

Local tests cover literal values, source spans, selected malformed inputs, escaped text, and wire encoding. Stage 2 tests additionally cover whitespace and comment boundaries, preceding line-break flags, Unicode identifier characters and escapes, contextual name restrictions, and Unicode names passing through Rust encoding to the JavaScript reader. For `null`, tests also distinguish identifiers such as `nullable`, `null0`, and `Null`, and strings such as `"null"` and `"n\u0075ll"`. These local checks do not establish complete ECMAScript conformance or a Test262 pass rate.

## Parser and AST layout

The lexer scans UTF-8 source by byte offset and produces tokens on demand. The parser keeps one current token rather than collecting a complete token vector. Ambiguities that need speculative parsing use a scalar watermark snapshot: the lexer cursor, a copy of the parse state, and array lengths are recorded and truncated back on failure, both in O(1); speculation may nest, and failed positions are remembered so they are not tried again. Parsing returns `Result<Ast, ParseError>`; diagnostics contain a structured error kind and a `u32` byte offset, are a fixed 16 bytes, are `Copy`, and never allocate. Diagnostics about a name (redeclarations, reserved words, and so on) do not store it: `ParseError::name(source)` rescans the source at the diagnostic offset to recover the decoded name, `display_with(source)` renders the full message with the name, and `Display` alone omits it. `ParseErrorKind::is_syntax_error()` separates definite syntax errors from implementation limits and `Unsupported(..)`: `Unsupported` means the parser could not decide whether the input is valid; no input reports it at present, and it is kept for syntax added later. Conformance statistics must not count those rejections as correct rejections.

The flat AST uses `NodeId` to index parallel `node_data` and `node_spans` arrays allocated in a bump arena. `NodeData` is a typed enum; it is not a separate column for every field of every node kind. Variable-length child lists live in `extras` and are addressed by `NodeRange`. Editing appends new nodes, lists, and text to the same arrays, so existing nodes keep their IDs. Replaced nodes stay in the arrays and still count towards `Ast::node_count()`; they are just unreachable from the root.

Every node has an explicit half-open UTF-8 byte `Span { start, end }`. Unescaped identifiers and strings reference the original source; decoded text is stored in a UTF-8 string pool, and string values with lone surrogates in a separate WTF-8 pool (a surrogate code unit is the three bytes `ED A0..BF 80..BF`). The AST borrows both the source and the arena, which must remain alive while it is used. These offsets are byte offsets, not JavaScript UTF-16 string indices. Line and column numbers are computed only on request: `ParseError::location(source)` converts one diagnostic offset, and `position::LineIndex::new(source)` scans once for repeated `location(offset)` and `span(span)` lookups. A `Location` has a 1-based `line`, a 0-based `column`, and a `utf16_offset`, both counted in UTF-16 code units as in ESTree `loc`; LF, CR, CRLF, LS, and PS end a line, as in the lexer.

## Wire format, version 1

`Ast::to_wire_bytes()` writes an explicit little-endian protocol with magic `RYA1` and a separate version field of **1**. `Recovered::to_wire_bytes()`, for the result of `syntax::parse_recovering`, writes the same with the diagnostics included. `js/wire.mjs` requires version 1 and reports positions as UTF-16 offsets into the source string. Until the first crates.io or npm release, the version stays at 1 even when the layout changes incompatibly, so rerun the Rust demo to regenerate `out/` after updating. After the release, incompatible changes will bump the version. Readers rely on children being numbered before their parents and on spans that match the source; an edited tree guarantees neither, so encoding it returns `WireError::Edited`.

```text
36-byte header:
  magic[4], version:u32, node_count:u32, extras_count:u32,
  pool_bytes:u32, root_id:u32, comment_count:u32, diagnostic_count:u32,
  token_count:u32

node_count records, 36 bytes each:
  tag:u32, span_start:u32, span_end:u32, payload[6]:u32

extras_count child IDs as u32

comment_count comments, 12 bytes each:
  kind:u32, span_start:u32, span_end:u32

diagnostic_count diagnostics, 16 bytes each:
  span_start:u32, span_end:u32, message_start:u32, message_length:u32

token_count tokens, 12 bytes each:
  kind_and_flags:u32, span_start:u32, span_end:u32

string pool: UTF-8 pool bytes, then WTF-8 pool bytes, then diagnostic messages
```

The original source is supplied separately. Text payloads use `[origin, start, byte_length]`, where origin `0` refers to the source, `1` to UTF-8 text in the string pool, and `3` to WTF-8 text in the string pool (only string values with lone surrogates); `start` counts from the start of the pool, and `pool_bytes` covers all three parts. An optional text uses origin `2` when absent. Unused payload words are zero.

Comments are in source order; the section is empty unless they were collected. `kind` is `1` (`//`), `2` (`/* … */`), `3` (`<!--`), or `4` (`-->`). Their content is not written separately: it follows from `kind` and the span.

Diagnostics are sorted by position. `message_start` counts from the start of the pool, and messages are UTF-8 text of `message_length` bytes.

Tokens are in source order and end with an empty `EOF`; the section is empty unless they were kept. **The `span_start` and `span_end` of a token are UTF-16 offsets**, while all other sections use UTF-8 byte offsets. `kind_and_flags` has four parts, from the lowest bit:

- Bits 0–7 are the kind, numbered as `TokenKind` in `js/tokens.mjs`. It is finer than `TokenKind` in Rust: contextual keywords and numbers of each radix have their own.
- Bits 8–11 are flags, in this order: after a line break, text needs decoding, invalid escape in a template, and unpaired surrogate in the value.
- Bits 12–20 are the classes of the kind, in the order of the constants in `js/tokens.mjs`.
- Bit 21 and up are its precedence as an operator, or 0 when there is none.

| Tag | Node | Payload |
|---|---|---|
| 1 | `Program` | `[statements_start, statements_count]` |
| 2 | `FunctionDeclaration` | `[name_id, parameters_start, parameters_count, body_start, body_count, flags]`; `flags` is as for `FunctionExpression`, plus `16 = declare` for a TypeScript `declare function` and `32 = no_body` for a function without a body: in an ambient context, an overload signature, or an `abstract` method (the body list is then empty); `name_id` is `0xFFFFFFFF` only for `export default function () {}` |
| 3 | `Identifier` | `[origin, start, byte_length]` |
| 4 | `StringLiteral` | `[origin, start, byte_length]`, excluding the quotes |
| 5 | `VariableDeclaration` | `[kind, declarations_start, declarations_count, declare]` with `1 = var`, `2 = let`, `3 = const`, `4 = using`, `5 = await using`; `declare` is `1` for a TypeScript `declare var …` |
| 6 | `BinaryExpression` | `[left_id, right_id, operator]`; `1 = +`, `2 = *`, `3 = /`, `4 = **`, `5 = -`, `6 = %`, `7 = ==`, `8 = !=`, `9 = ===`, `10 = !==`, `11 = &`, `12 = ^`, `13 = \|`, `14 = &&`, `15 = \|\|`, `16 = ??`, `17 = in`, `18 = instanceof`, `19 = <`, `20 = >`, `21 = <=`, `22 = >=`, `23 = <<`, `24 = >>`, `25 = >>>` |
| 7 | `ReturnStatement` | `[argument_id]` with `0xFFFFFFFF` for an absent argument |
| 8 | `NumberLiteral` | `[value_low, value_high]`, the two 32-bit halves of the `f64` bits |
| 9 | `NullLiteral` | `[]`; all six words are zero |
| 10 | `BooleanLiteral` | `[value]`, `0` or `1` |
| 11 | `ParenthesizedExpression` | `[expression_id]` |
| 12 | `UnaryExpression` | `[argument_id, operator]`; `1 = +`, `2 = -`, `3 = !`, `4 = ~`, `5 = typeof`, `6 = void`, `7 = delete` |
| 13 | `InterfaceDeclaration` | `[name_id, type_parameters_id, extends_id, members_start, members_count, declare]`; `type_parameters_id` is a `TypeParameterList` and `extends_id` a `HeritageClause`, each `0xFFFFFFFF` without one; members are `PropertySignature`, `MethodSignature`, `CallSignature`, `ConstructSignature`, or `IndexSignature`; `declare` is `1` with a `declare` modifier |
| 14 | `PropertySignature` | `[key_id, type_id, modifiers]`; `key_id` is an `Identifier` name, a string, number, or BigInt literal, a `PrivateIdentifier`, or the expression of a computed name; `type_id` is `0xFFFFFFFF` without an annotation; `modifiers` is a bit mask with `1 = optional`, `2 = readonly`, and `4 = computed` |
| 15 | `KeywordType` | `[kind]` with `1 = string`, `2 = number`, `3 = boolean`, `4 = any`, `5 = unknown`, `6 = bigint`, `7 = symbol`, `8 = undefined`, `9 = never`, `10 = object`, `11 = void`, `12 = intrinsic` (only on the right of a type alias) |
| 16 | `UpdateExpression` | `[argument_id, operator]` with `1 = prefix ++`, `2 = postfix ++`, `3 = prefix --`, and `4 = postfix --` |
| 17 | `VariableDeclarator` | `[binding_id, initializer_id]` with `0xFFFFFFFF` for an absent initializer; `binding_id` is an `Identifier`, `ArrayPattern`, or `ObjectPattern` |
| 18 | `StaticMemberExpression` | `[object_id, property_id, optional]`; the property is an `Identifier` or `PrivateIdentifier`; `optional` is 1 when this link starts with `?.` |
| 19 | `ComputedMemberExpression` | `[object_id, property_id, optional]`; `optional` as in `StaticMemberExpression` |
| 20 | `CallExpression` | `[callee_id, arguments_start, arguments_count, optional]`; `optional` as in `StaticMemberExpression` |
| 21 | `ExpressionStatement` | `[expression_id]`; directives use this node too |
| 22 | `EmptyStatement` | `[]`; all six words are zero |
| 23 | `BlockStatement` | `[body_start, body_count]` |
| 24 | `AssignmentExpression` | `[left_id, right_id, operator]`; `1 = =`, `2 = +=`, `3 = -=`, `4 = *=`, `5 = /=`, `6 = %=`, `7 = **=`, `8 = &=`, `9 = \|=`, `10 = ^=`, `11 = &&=`, `12 = \|\|=`, `13 = ??=`, `14 = <<=`, `15 = >>=`, `16 = >>>=` |
| 25 | `ConditionalExpression` | `[test_id, consequent_id, alternate_id]` |
| 26 | `SequenceExpression` | `[expressions_start, expressions_count]`, at least two expressions |
| 27 | `IfStatement` | `[test_id, consequent_id, alternate_id]` with `0xFFFFFFFF` for an absent `else` |
| 28 | `WhileStatement` | `[test_id, body_id]` |
| 29 | `DoWhileStatement` | `[body_id, test_id]` |
| 30 | `ThrowStatement` | `[argument_id]` |
| 31 | `DebuggerStatement` | `[]`; all six words are zero |
| 32 | `BreakStatement` | `[label_id]` with `0xFFFFFFFF` for an absent label; `label_id` is an `Identifier` |
| 33 | `ContinueStatement` | `[label_id]` with `0xFFFFFFFF` for an absent label; `label_id` is an `Identifier` |
| 34 | `LabeledStatement` | `[label_id, body_id]`; `label_id` is an `Identifier`, and `a: b: c;` nests two records |
| 35 | `SwitchStatement` | `[discriminant_id, cases_start, cases_count]`; each case is a `SwitchCase`, at most one of them `default` |
| 36 | `SwitchCase` | `[test_id, consequent_start, consequent_count]` with `0xFFFFFFFF` for the `default` clause; the consequent may be empty |
| 37 | `TryStatement` | `[block_id, handler_id, finalizer_id]` with `0xFFFFFFFF` for an absent `catch` or `finally`; `block_id` and `finalizer_id` are `BlockStatement`s, `handler_id` is a `CatchClause`, and at least one of the last two is present |
| 38 | `CatchClause` | `[param_id, body_id]` with `0xFFFFFFFF` for an omitted binding (`catch {}`); `param_id` is an `Identifier`, `ArrayPattern`, or `ObjectPattern`, `body_id` a `BlockStatement` |
| 39 | `WithStatement` | `[object_id, body_id]` |
| 40 | `ForStatement` | `[init_id, test_id, update_id, body_id]` with `0xFFFFFFFF` for an absent part; `init_id` is a `VariableDeclaration` or an expression |
| 41 | `ForInStatement` | `[left_id, right_id, body_id]`; `left_id` is a `VariableDeclaration` with one declarator and no initializer, or an assignment target |
| 42 | `ForOfStatement` | `[left_id, right_id, body_id, is_await]`; `left_id` is as for `ForInStatement`; `is_await` is `1` for `for await` and `0` otherwise |
| 43 | `FunctionExpression` | `[name_id, parameters_start, parameters_count, body_start, body_count, flags]` with `0xFFFFFFFF` for an anonymous function; `flags` is a bit mask with `1 = async`, `2 = generator`, `4 = type_parameters`, and `8 = return_type`; when `4` or `8` is set, the TypeScript type-parameter and return-type node IDs sit in extras just before the parameters (type parameters first). Only TypeScript sets these two bits, so JavaScript functions never have them; the type-parameter node is a `TypeParameterList` |
| 44 | `ArrowFunctionExpression` | `[parameters_start, parameters_count, body_id, flags]`; `body_id` is a `BlockStatement` for a `{ … }` body and the expression otherwise; `flags` is as for `FunctionExpression` |
| 45 | `ArrayExpression` | `[elements_start, elements_count]`; a hole is an `Elision` |
| 46 | `ObjectExpression` | `[properties_start, properties_count]`; each property is a `Property` or `SpreadElement` |
| 47 | `Property` | `[key_id, value_id, kind, computed]` with `1 = init`, `2 = shorthand`, `3 = method`, `4 = get`, `5 = set`, and `computed` `0` or `1`; a shorthand property's `value_id` equals `key_id`, or is an `AssignmentPattern` whose left side is the key; a method or accessor value is a `FunctionExpression` |
| 48 | `SpreadElement` | `[argument_id]`; in array literals, object literals, and call arguments |
| 49 | `Elision` | `[]`; all six words are zero, and the span is empty at the following comma |
| 50 | `ArrayPattern` | `[elements_start, elements_count]`; elements are targets, `AssignmentPattern`s, `Elision`s, and a final `RestElement` |
| 51 | `ObjectPattern` | `[properties_start, properties_count]`; each property is a `Property` (`init` or `shorthand`) or a final `RestElement` |
| 52 | `AssignmentPattern` | `[left_id, right_id]`; a target with a default value |
| 53 | `RestElement` | `[argument_id]`; in patterns and parameter lists |
| 54 | `ThisExpression` | `[]` |
| 55 | `NewExpression` | `[callee_id, arguments_start, arguments_count]`; `new callee` without arguments has an empty list |
| 56 | `NewTarget` | `[]` |
| 57 | `AwaitExpression` | `[argument_id]` |
| 58 | `YieldExpression` | `[argument_id, delegate]` with `0xFFFFFFFF` for a `yield` without an argument; `delegate` is `1` for `yield*` and `0` otherwise |
| 59 | `ClassDeclaration` | `[decorators_id, name_id, super_class_id, body_start, body_count, flags]` with `0xFFFFFFFF` for a class without decorators or `extends` and for the name of `export default class {}`; `decorators_id` is a `DecoratorList`, and the span then starts at its first `@`, even when that is before `export`; each body element is a `MethodDefinition`, `PropertyDefinition`, `StaticBlock`, or (TypeScript) `IndexSignature`, and `;` elements are dropped. `flags` is a bit mask with `4 = abstract` and `8 = declare`, plus `1 = type_parameters` and `2 = implements`, which mark TypeScript nodes stored in extras just before the body list, in that order: a `TypeParameterList` and the `implements` `HeritageClause`. `super_class_id` is an `ExpressionWithTypeArguments` for `extends B<T>`; the span starts at the first decorator or modifier |
| 60 | `ClassExpression` | `[decorators_id, name_id, super_class_id, body_start, body_count, flags]` with `0xFFFFFFFF` for an anonymous class or a class without decorators or `extends`; the decorators, body, and `flags` are as for `ClassDeclaration` |
| 61 | `MethodDefinition` | `[decorators_id, key_id, value_id, kind, flags]` with `1 = constructor`, `2 = method`, `3 = get`, `4 = set`; `decorators_id` is as for `ClassDeclaration`; `key_id` is as for `Property`; `value_id` is an anonymous `FunctionExpression`; `flags` is a bit mask with `1 = static` and `2 = computed`, plus the TypeScript modifiers `8 = public`, `16 = protected`, `32 = private`, `128 = override`, `256 = abstract`, and `1024 = optional` (`m?()`) |
| 62 | `PropertyDefinition` | `[decorators_id, key_id, value_id, flags]` with `0xFFFFFFFF` for a field without an initializer; `decorators_id`, `key_id`, and `flags` are as for `MethodDefinition`, plus `4 = accessor`, `64 = readonly`, and `512 = declare` in `flags`; the `?` of an optional field is in its `AnnotatedBinding` |
| 63 | `Super` | `[]`; only the object of a member access or the callee of a call (in TypeScript also of `new`) |
| 64 | `StaticBlock` | `[body_start, body_count]`; a class `static { … }` block in a class body |
| 65 | `PrivateIdentifier` | `[origin, start, byte_length]`; the name of `#name` without `#` (the span includes it), as a private member key, the property of a member access, or the left operand of `in` |
| 66 | `TemplateLiteral` | `[quasis_start, quasis_count, expressions_start, expressions_count]`; the quasis are `TemplateElement` nodes, one more than the substitutions, alternating with them in source order |
| 67 | `TemplateElement` | `[origin, start, byte_length, cooked_origin, cooked_start, cooked_byte_length]`: the raw value, then the cooked value with origin `2` when absent (a NotEscapeSequence in a tagged template); the span excludes `` ` ``, `${`, and `}` |
| 68 | `TaggedTemplateExpression` | `[tag_id, quasi_id]`; `quasi_id` is a `TemplateLiteral` |
| 69 | `RegExpLiteral` | `[origin, start, byte_length, flags]`; the pattern between the slashes as source text; `flags` is a bit mask with `1 = d`, `2 = g`, `4 = i`, `8 = m`, `16 = s`, `32 = u`, `64 = v`, `128 = y` |
| 70 | `BigIntLiteral` | `[origin, start, byte_length]`; the digits without the `n` suffix and numeric separators, keeping any radix prefix; pass to `BigInt()` for the value |
| 71 | `ChainExpression` | `[expression_id]`; wraps a whole optional chain, `expression` is its last link; the chain ends at parentheses and operators |
| 72 | `ImportExpression` | `[phase, source_id, options_id, optional]` with `1 = evaluation` for `import(…)`, `2 = source` for `import.source(…)`, `3 = defer` for `import.defer(…)`, and `0xFFFFFFFF` for a call without options; `optional` is `1` only for TypeScript `import.defer?.(…)`, which is always inside a `ChainExpression` |
| 73 | `ImportMeta` | `[]` |
| 74 | `ImportDeclaration` | `[phase, specifiers_start, specifiers_count, source_id, attributes_id]` with `0xFFFFFFFF` for a declaration without `with`; `phase` is `1 = evaluation` for a plain import, `2 = source` for `import source x from 'm'`, `3 = defer` for `import defer * as ns from 'm'`, or `4 = type` for TypeScript `import type …`; the specifiers are `ImportDefaultSpecifier`, `ImportNamespaceSpecifier`, and `ImportSpecifier` nodes in source order, empty for both `import 'm'` and `import {} from 'm'`; `source_id` is a `StringLiteral`, or in TypeScript any expression, and `attributes_id` a `WithClause` |
| 75 | `ImportSpecifier` | `[imported_id, local_id, type_only]`; `imported_id` is an `Identifier` (any IdentifierName) or a `StringLiteral`; without `as`, `local_id` equals `imported_id`; `type_only` is `1` for a TypeScript inline `type` modifier (`{ type a }`), and the span then starts at `type` |
| 76 | `ImportDefaultSpecifier` | `[local_id]` |
| 77 | `ImportNamespaceSpecifier` | `[local_id]`; the span starts at `*` |
| 78 | `WithClause` | `[attributes_start, attributes_count]`; the `ImportAttribute` nodes of `with { … }`, present (possibly empty) whenever `with` is written |
| 79 | `ImportAttribute` | `[key_id, value_id]`; `key_id` is an `Identifier` (any IdentifierName) or a `StringLiteral`, `value_id` a `StringLiteral` |
| 80 | `ExportNamedDeclaration` | `[declaration_id, specifiers_start, specifiers_count, source_id, attributes_id, type_only]`; with a declaration (`VariableDeclaration`, `FunctionDeclaration`, `ClassDeclaration`, or in TypeScript also `InterfaceDeclaration`, `TypeAliasDeclaration`, `EnumDeclaration`, `ModuleDeclaration`, and `ImportEqualsDeclaration` for `export import a = b`) the specifiers are empty and `source_id` and `attributes_id` are `0xFFFFFFFF`; otherwise `declaration_id` is `0xFFFFFFFF`, the specifiers are `ExportSpecifier` nodes, `source_id` is the module specifier after `from`, as in `ImportDeclaration` (`0xFFFFFFFF` without `from`), and `attributes_id` a `WithClause` (only after `from`); `type_only` is `1` for TypeScript `export type { … }` |
| 81 | `ExportDefaultDeclaration` | `[declaration_id]`; a `FunctionDeclaration` or `ClassDeclaration` (whose name may be absent) or an expression |
| 82 | `ExportAllDeclaration` | `[exported_id, source_id, attributes_id, type_only]`; `exported_id` is the `Identifier` (any IdentifierName) or `StringLiteral` of `* as name`, `0xFFFFFFFF` for `export *`; `source_id` is as in `ImportDeclaration`, `attributes_id` a `WithClause` or `0xFFFFFFFF`; `type_only` is `1` for TypeScript `export type * …` |
| 83 | `ExportSpecifier` | `[local_id, exported_id, type_only]`; both are an `Identifier` (any IdentifierName) or a `StringLiteral`; without `as`, `exported_id` equals `local_id`; `type_only` as in `ImportSpecifier` |
| 84 | `NonNullExpression` | `[expression_id]`; TypeScript `expression!`; inside an optional chain it sits within the `ChainExpression` |
| 85 | `DecoratorList` | `[decorators_start, decorators_count]`; the `Decorator` nodes of one class or class element in source order, never empty |
| 86 | `Decorator` | `[expression_id]`; the span includes `@` |
| 87 | `TypeReference` | `[name_id, type_arguments_start, type_arguments_count]`; `name_id` is an `Identifier` or a `QualifiedName` |
| 88 | `QualifiedName` | `[left_id, right_id]`; a qualified name in a type |
| 89 | `ThisType` | `[]`; the `this` type |
| 90 | `LiteralType` | `[literal_id]`; a literal node, or a `UnaryExpression` `-` whose operand is a number or BigInt |
| 91 | `ArrayType` | `[element_id]` |
| 92 | `TupleType` | `[elements_start, elements_count]`; each item is a type, `NamedTupleMember`, `OptionalType`, or `RestType` |
| 93 | `NamedTupleMember` | `[name_id, type_id, optional, rest]`; `optional` is 1 for `name?: T`, and `rest` is 1 for `...name: T` |
| 94 | `OptionalType` | `[type_id]`; the optional tuple element `T?` |
| 95 | `RestType` | `[type_id]`; the rest tuple element `...T` |
| 96 | `UnionType` | `[types_start, types_count]`; may have a single item after a leading `\|` |
| 97 | `IntersectionType` | `[types_start, types_count]`; may have a single item after a leading `&` |
| 98 | `ParenthesizedType` | `[type_id]` |
| 99 | `AnnotatedBinding` | `[binding_id, type_id, flags]`; a TypeScript binding with a type annotation or a `?` or `!` mark, in the position of the plain binding (variables, parameters, the argument of a rest parameter, `catch` parameters, and the `key` of a `PropertyDefinition`); `binding_id` is an `Identifier`, a pattern, a `ThisExpression`, or a property name; `type_id` is `0xFFFFFFFF` when only `?` is present; flags: `1 = optional`, `2 = definite` |
| 100 | `TypeAliasDeclaration` | `[name_id, type_parameters_id, type_id, declare]`; a TypeScript type alias `type name<T> = type;`; `type_parameters_id` is a `TypeParameterList`, or `0xFFFFFFFF` without one; `type_id` is a `KeywordType` with kind `intrinsic` for `type A = intrinsic`; `declare` is `1` with a `declare` modifier |
| 101 | `EnumDeclaration` | `[name_id, members_start, members_count, is_const, declare]`; a TypeScript enum; the members are `EnumMember` nodes; `is_const` is `1` for `const enum`, `declare` is `1` with a `declare` modifier |
| 102 | `EnumMember` | `[name_id, initializer_id, computed]`; `name_id` is an `Identifier` (reserved words allowed), `StringLiteral`, `NumberLiteral`, `BigIntLiteral`, or `PrivateIdentifier`, or with `computed` the expression inside `[ … ]`; `initializer_id` is `0xFFFFFFFF` without `=` |
| 103 | `ModuleDeclaration` | `[name_id, attributes_id, body_id, keyword, declare]` with `1 = namespace`, `2 = module`, `3 = global`; a TypeScript `namespace N {}`, `module N {}`, `module "m" {}`, or `global {}`; `name_id` is an `Identifier` (also for `global`) or, after `module`, a `StringLiteral`; `attributes_id` is the `TypeLiteral` in `module "m" with { type: "css" }`, or `0xFFFFFFFF`; `body_id` is a `ModuleBlock`, for a dotted name `A.B` the inner `ModuleDeclaration` (its span starts at `B` and its `declare` is `0`), or `0xFFFFFFFF` for `declare module "m";`; `declare` is `1` with a `declare` modifier |
| 104 | `ModuleBlock` | `[body_start, body_count]`; the `{ … }` body of a `ModuleDeclaration` |
| 105 | `TypeParameterList` | `[parameters_start, parameters_count]`; TypeScript type parameters `<T, U>`, never empty; the span includes `<` and `>` |
| 106 | `TypeParameter` | `[name_id, constraint_id, default_id, flags]`; `name extends constraint = default`, with `0xFFFFFFFF` for a missing constraint or default; flags: `1 = const`, `2 = in`, `4 = out` |
| 107 | `ImportEqualsDeclaration` | `[name_id, reference_id, type_only]`; a TypeScript `import name = reference;`; `name_id` is an `Identifier`; `reference_id` is an `ExternalModuleReference` for `require("m")`, or an `Identifier` or `QualifiedName`; `type_only` is `1` for `import type name = …` |
| 108 | `ExternalModuleReference` | `[source_id]`; `require(source)` in an `ImportEqualsDeclaration`; `source_id` is as in `ImportDeclaration` |
| 109 | `ExportAssignment` | `[expression_id]`; a TypeScript `export = expression;` |
| 110 | `MethodSignature` | `[key_id, parameters_start, parameters_count, kind, modifiers, flags]`; a method or accessor signature in an interface or object type; `key_id` and `modifiers` are as for `PropertySignature`, and `modifiers` of an accessor signature adds `8 = static`, `16 = public`, `32 = protected`, `64 = private`, and `128 = override`; `kind` is `2 = method`, `3 = get`, or `4 = set`; `flags` carries the `type_parameters` and `return_type` bits of `FunctionExpression`, whose nodes sit in extras before the parameters |
| 111 | `CallSignature` | `[parameters_start, parameters_count, flags]`; a call signature `(…): T`, with the signature layout of `MethodSignature` |
| 112 | `ConstructSignature` | `[parameters_start, parameters_count, flags]`; a construct signature `new (…): T`, as `CallSignature` |
| 113 | `IndexSignature` | `[parameter_id, type_id, modifiers]`; `parameter_id` is an annotated `AnnotatedBinding`; `type_id` is `0xFFFFFFFF` without an annotation; `modifiers` is as for `PropertySignature` (only `readonly`), plus `8 = static` in a class |
| 114 | `TypeLiteral` | `[members_start, members_count]`; an object type `{ … }` whose members are as for `InterfaceDeclaration` |
| 115 | `HeritageClause` | `[types_start, types_count]`; the `extends` list of an interface or the `implements` list of a class; names are `TypeReference` nodes, and other elements are expressions such as `CallExpression` or `ExpressionWithTypeArguments` |
| 116 | `FunctionType` | `[parameters_start, parameters_count, flags]`; a function type `<T>(…) => R`, with the signature layout of `MethodSignature` and always a return type |
| 117 | `ConstructorType` | `[parameters_start, parameters_count, flags, is_abstract]`; a constructor type `new (…) => R`, as `FunctionType`; `is_abstract` is 1 for `abstract new` |
| 118 | `TypeOperator` | `[operator, type_id]`; `1 = keyof`, `2 = unique`, `3 = readonly` |
| 119 | `InferType` | `[type_parameter_id]`; `infer X extends C`; the `TypeParameter` has only a name and an optional constraint |
| 120 | `IndexedAccessType` | `[object_id, index_id]`; `T[K]` |
| 121 | `ConditionalType` | `[check_id, extends_id, true_type_id, false_type_id]`; `A extends B ? C : D` |
| 122 | `MappedType` | `[type_parameter_id, name_type_id, type_id, readonly, optional]`; `{ readonly [K in C as N]?: T }`; the constraint of the `TypeParameter` is `C`; the IDs are `0xFFFFFFFF` without `as` or an annotation; both modifiers are `0 = none`, `1 = present`, `2 = +`, or `3 = -` |
| 123 | `TypeQuery` | `[name_id, type_arguments_start, type_arguments_count]`; `typeof a.b<T>`; `name_id` is an `Identifier` or a `QualifiedName`, which may end in a `PrivateIdentifier` |
| 124 | `ImportType` | `[argument_id, attributes_id, qualifier_id, type_arguments_start, type_arguments_count, is_typeof]`; `typeof import('m', { with: … }).A<T>`; `attributes_id` is a `WithClause`; it and `qualifier_id` are `0xFFFFFFFF` when absent |
| 125 | `TemplateLiteralType` | `[quasis_start, quasis_count, types_start, types_count]`; a template literal type with substitutions; the quasis are `TemplateElement` nodes, one more than the types |
| 126 | `TypePredicate` | `[name_id, type_id, asserts]`; `x is T`, `asserts x`, or `asserts x is T`; `name_id` is an `Identifier` or `ThisType`; `type_id` is `0xFFFFFFFF` for `asserts x` |
| 127 | `ExpressionWithTypeArguments` | `[expression_id, type_arguments_start, type_arguments_count]`; TypeScript `B<T>` after `extends` in a class, the instantiation expression `f<T>`, and the callee or tag of a call, `new`, or tagged template with type arguments |
| 128 | `ModifiedParameter` | `[decorators_id, parameter_id, modifiers]`; a TypeScript parameter property or decorated parameter, wrapping the parameter node; `decorators_id` is `0xFFFFFFFF` without decorators; `modifiers` uses the bits of `MethodDefinition` and `PropertyDefinition` (accessibility, `readonly`, `override`) |
| 129 | `AsExpression` | `[expression_id, type_id]`; TypeScript `expression as T`, including `as const`, where `const` is a `TypeReference` |
| 130 | `SatisfiesExpression` | `[expression_id, type_id]`; TypeScript `expression satisfies T` |
| 131 | `TypeAssertion` | `[type_id, expression_id]`; TypeScript angle-bracket assertion `<T>expression` |
| 132 | `NamespaceExportDeclaration` | `[name_id]`; `export as namespace N;` in a TypeScript declaration file |
| 133 | `JsxElement` | `[opening_id, children_start, children_count, closing_id]`; a JSX element `<a …>children</a>` or `<a … />` (JSX and TSX only); `opening_id` is a `JsxOpeningElement`; the children are `JsxText`, `JsxExpressionContainer`, `JsxSpreadChild`, `JsxElement`, or `JsxFragment`; `closing_id` is a `JsxClosingElement`, or `0xFFFFFFFF` for a self-closing element |
| 134 | `JsxOpeningElement` | `[name_id, type_arguments_start, type_arguments_count, attributes_start, attributes_count, self_closing]`; the opening tag; `name_id` is a `JsxIdentifier` for a name that starts with a lowercase letter or contains `-`, an `Identifier` reference for other names, `ThisExpression`, `JsxNamespacedName`, or a `StaticMemberExpression` for `A.B`; type arguments appear only in TSX; the attributes are `JsxAttribute` or `JsxSpreadAttribute` |
| 135 | `JsxClosingElement` | `[name_id]`; the closing tag `</name>`, whose name has the same form as the opening tag's |
| 136 | `JsxFragment` | `[children_start, children_count]`; `<>children</>`, with children as for `JsxElement` |
| 137 | `JsxAttribute` | `[name_id, value_id]`; `name`, `name="…"`, `name={…}`, or `name=<element />`; `name_id` is a `JsxIdentifier` or `JsxNamespacedName`; `value_id` is a `StringLiteral` (no `\` escapes, may span lines, HTML character references decoded), `JsxExpressionContainer`, `JsxElement`, or `JsxFragment`, and `0xFFFFFFFF` without a value |
| 138 | `JsxSpreadAttribute` | `[argument_id]`; `{...argument}` among the attributes |
| 139 | `JsxExpressionContainer` | `[expression_id]`; `{expression}` as a child or attribute value; `expression_id` is `0xFFFFFFFF` for an empty child `{}` or `{/* comment */}` |
| 140 | `JsxSpreadChild` | `[expression_id]`; `{...expression}` as a child |
| 141 | `JsxText` | `[origin, start, byte_length]`; text between tags, including whitespace and line breaks, with HTML character references decoded; the node span gives the raw text |
| 142 | `JsxIdentifier` | `[origin, start, byte_length]`; a JSX name that is not a reference: an attribute name, either part of a namespaced name, or a lowercase or dashed tag name; it may contain `-` |
| 143 | `JsxNamespacedName` | `[namespace_id, name_id]`; `namespace:name`, both parts `JsxIdentifier` |

The node list in `crates/unos-parser/src/nodes.rs` is the single source of tag numbers and payload layouts. The tests check that each row of this table starts with the generated payload words, and that the layout and code tables in `js/wire.mjs` match the list; running the tests with `UNOS_BLESS=1` regenerates the reader's tables. The JavaScript reader traverses records with `DataView`, driven by those tables, and rejects unknown tags and enum codes encountered during traversal. The builders in `js/estree.mjs`, the node tables and builders in `js/nodes.mjs`, and the types in `js/nodes.d.ts` are generated and checked the same way, from the mapping table in `crates/unos-parser/src/estree/table.rs`.

## License

Licensed under the [MIT License](LICENSE). The benchmark inputs under `crates/unos/examples/bench_parse/corpus/` come from other projects and keep their own licenses, given in the `LICENSE` file of each directory.

## Conformance and pending work

The first fixed JavaScript specification baseline is [ECMA-262, 17th edition (ES2026)](https://tc39.es/ecma262/2026/); the identifier Unicode data baseline is separately fixed to Unicode 18.0.0. The long-term JavaScript scope includes all applicable lexical rules, Script and Module grammar, and early errors within the parser's responsibility. Strict and non-strict modes must be validated separately; Annex B browser compatibility rules are tracked separately. JavaScript mode supports Script code, non-strict or made strict by a `"use strict"` directive, and strict Module code, including import/export declarations and all early errors. Proposals after ES2026, such as `using`, decorators, and phase imports, are outside the current baseline: JavaScript mode rejects them as syntax errors unless the matching `ParseOptions::proposals` switch is on, in which case they are accepted.

The TypeScript parser follows the Go implementation (TypeScript 7 and later) on [microsoft/TypeScript `main`](https://github.com/microsoft/TypeScript/tree/main/tsc). Grammar expectations follow the [Handbook](https://www.typescriptlang.org/docs/handbook/2/everyday-types.html#interfaces), the `tsc/internal` sources, and the compiler tests and baselines under `tsc/testdata`. Where tsc's verdict depends on type information or compiler options, forms that cannot be ruled out from the syntax alone are accepted. Type checking, type inference, and converting TypeScript to JavaScript are out of scope for the project; the planned cross-file analysis resolves relative paths only and leaves other modules to a resolver supplied by the caller.

Add minimal positive cases, boundaries, and applicable negative cases as each rule is implemented. Preserve minimal regressions for parser fixes, and classify valid syntax not yet implemented as pending support. Keep lexer, parser, and early-error tests separate, organized by syntax feature. Positive cases check relevant tokens, AST nodes, literal values, or source spans; negative cases check diagnostics for the intended rule. Distinguish syntax errors from type-only errors: a type mismatch alone must not cause parsing to fail. When adding AST nodes, review and adapt the wire format, reader, and related tests together.

Validate language-mode boundaries separately from Script/Module and strict/non-strict contexts. For example, a type annotation must be rejected in JavaScript mode and represented in the AST in TypeScript mode. Add dedicated cases for JSX/generic ambiguities in TSX and for declaration-file rules. Track the applicable rules for JavaScript, TypeScript, JSX/TSX, and declaration files separately.

For JavaScript, use ECMA-262 to determine expectations and Test262 to supplement cases. Local Rust tests extract the intent of upstream cases into minimal hand-written cases, such as the `\uXXXX` negative case taken from [test/language/literals/null/null-with-unicode.js](https://github.com/tc39/test262/blob/main/test/language/literals/null/null-with-unicode.js); the upstream fixtures themselves are run by the `test262` example described below.

For TypeScript and JSX/TSX, select parsing-related cases from the official [TypeScript compiler tests](https://github.com/microsoft/TypeScript/tree/main/tsc/testdata/tests/cases) on `main`, including declaration-file cases. Initially extract test intent into minimal Rust cases. Do not treat type-checking-only diagnostics as expected parse failures.

The `test262` example reads raw fixtures from the pinned Test262 commit to report pass rates; the fixtures are not checked into the repository, and the module docs describe the scoring rules. All cases in the ES2026 scope currently pass. Rule coverage is reported by the `rule_coverage` example for JavaScript and by `ts_rule_coverage` for TypeScript, JSX/TSX, and declaration files. The `ts_cases` example reads a checkout of a pinned TypeScript `main` commit, compares results with the syntax diagnostics in the `.errors.txt` baselines, and reports pass rates separately for each conformance area; cases whose outcome depends on type information or compiler options, and JavaScript cases where tsc and ECMA-262 disagree, are verified one by one, listed in `ts_cases/differences.rs`, and excluded from the pass rates. The example documents the scoring rules and how to fetch the cases. The ESTree shape is checked by the `estree_snapshots` example against snapshots generated by Oxc in [parser-test-suite `6be67a6d`](https://github.com/yuku-toolchain/parser-test-suite/tree/6be67a6d6ca54e98b7e97ce574713ea8f0b8816a); the snapshots are not a specification, and files where they are verified to be wrong are listed in `estree_snapshots/differences.rs`. When upstream cases need to be kept in the repository, import upstream fixtures in batches (Test262 pinned to a specific commit, TypeScript recording the source `main` commit), retain upstream paths, source text, and licenses, and select language modes and related parsing contexts from fixture metadata. Track applicable rule coverage, applicable case pass rates, and pending support separately for JavaScript, TypeScript, JSX/TSX, and declaration files. Report Test262 and TypeScript compiler-test results separately; Test262 pass rates do not establish TypeScript coverage. Final conformance for each area requires applicable rules to be verified, applicable cases to pass, and pending items to reach zero; add local cases for upstream coverage gaps.

Performance comparisons with Yuku must use the same inputs and equivalent work, and are only valid when both sides produce the same output. Native parsing and AST construction should be measured separately from wire serialization, transfer, and any JavaScript object construction; a result from one path does not establish the speed of the other.
