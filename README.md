# unos

[简体中文](README.zh-CN.md)

[![CI](https://github.com/davevincent008/unos/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/davevincent008/unos/actions/workflows/ci.yml)

A Rust lexer, parser, and AST experiment targeting JavaScript and TypeScript. The long-term goal is a complete JavaScript and TypeScript parser, including JSX/TSX and TypeScript declaration files, with performance comparable to [Yuku](https://yuku.fyi/parser/ast/). The parser supports the JavaScript subset below and top-level TypeScript interfaces with required primitive properties. Performance comparisons use the syntax subset shared by both parsers.

## Workspace and library

The Cargo workspace contains three packages that share dependencies and a root lockfile:

```text
crates/
  unos-parser/  # Library: AST, lexer, parser, diagnostics, wire encoding, tests
  unos/         # Demo binary, AST printer, and shared benchmark workloads
  unos-bench/   # CodSpeed benchmarks (bench target only)
js/read.mjs     # JavaScript wire reader
```

`unos-parser` exposes the `ast` module and re-exports `parse`, `parse_with_options`, `Language`, `ParseOptions`, `SourceType`, `ParseError`, `ParseErrorKind`, `UnsupportedSyntax`, `TokenKind`, `DEFAULT_MAX_NESTING_DEPTH`, and `DEFAULT_TREE_DEPTH` at the crate root. For example, the `unos` package can use the library like this:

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

The source and arena must outlive the AST. `Ast::node_count()` returns the number of AST nodes; even an empty source produces a `Program` root node. Both packages currently disable publishing to crates.io.

`parse` and `ParseOptions::default()` select TypeScript mode and the Script goal. To use JavaScript mode, set `ParseOptions::language` to `Language::JavaScript` and call `parse_with_options`; set `ParseOptions::source_type` to `SourceType::Module` to parse Module code.

### Parsing and semantic analysis

Use `syntax::parse(source, &arena, options)` when you need an AST. The returned `Parsed` retains the language and Script/Module mode. Call `.ast()` to borrow the tree for traversal or wire encoding. Syntax parsing still checks the grammar, strict parameter lists and control-flow context. JavaScript declaration conflicts such as `let x; let x;` are checked separately.

| Entry point | Result |
|---|---|
| `parse`, `parse_with_options` | AST with the existing first-error diagnostics, including JS declaration conflicts, in one parsing pass |
| `semantic::check(&parsed)` | First deferred scope diagnostic, including its UTF-8 byte offset |
| `semantic::analyze(&parsed, AnalyzeOptions::default().with_check(check))` | File-local scopes and name bindings. Enabling `check` also reports the deferred diagnostics during the same AST walk |

`Semantic::name(node)` distinguishes an explicit declaration, implicit function `arguments`, an unresolved name, and a lookup through `with`. Type and value names are separate. Static property names and labels do not create variable references. Run `cargo run --release --locked -p unos --example bench_parse -- --stages` to measure each stage on a prebuilt tree and each path from source. The output includes retained AST arena and model capacities. CodSpeed tracks stage instruction counts independently.

## Run the demo and tests

Install Rust through rustup and Node.js 26, with `node` available on `PATH`. `rust-toolchain.toml` pins Rust 1.100.0 and includes rustfmt, Clippy, rust-src, and rust-analyzer for formatting, linting, and editor support. Node.js is required for both the JavaScript reader and the Rust tests that exercise it. Run commands from the repository root:

```sh
cargo run --locked -p unos
node js/read.mjs
```

Run `cargo run --locked -p unos --example ts_interface` to print the AST of `interface Person { name: string }`. TypeScript mode supports empty interfaces and interfaces with properties annotated with `string`, `number`, or `boolean`. Separate members with a semicolon, comma, or line break. As in TypeScript, `interface` starts a declaration only when an identifier follows on the same line. Other valid types report `Unsupported(UnsupportedSyntax::Type)`, while a missing type reports `ExpectedType`.

The demo in `crates/unos/src/main.rs` parses a small program, prints its Rust AST, and writes `out/ast.bin` and `out/source.js`. `node js/read.mjs` reads those files and prints the same tree.

Run all workspace tests, including documentation tests, with `cargo test --workspace --locked`. Alternatively, install nextest with `brew install cargo-nextest` on macOS, then run:

```sh
cargo nextest run --workspace --locked --no-tests fail
cargo nextest run --workspace --locked --no-tests fail -E 'test(tests::expressions::)'
cargo nextest run --workspace --locked --no-tests fail -E 'test(tests::strings::)'
cargo nextest run --workspace --locked --no-tests fail -E 'test(parser::lexer::tests::)'
```

Nextest does not run documentation tests; run those separately with `cargo test --workspace --doc --locked`. If Bacon is installed, `bacon run` runs the demo and `bacon test` uses the repository's nextest job to rerun workspace tests while editing. Before and after changing a hot path, run `cargo run --release --locked -p unos --example bench_parse`; it reports parse and wire-encoding times and arena usage for fixed inputs. `cargo run --release --locked -p unos --example bench_ci -- --base HEAD --format commit` compares the working tree against a baseline commit using deterministic metrics only: Callgrind instruction counts and arena bytes. It requires Valgrind, and its output can go straight into the commit message. `cargo run --release --locked -p unos --example test262` parses the pinned Test262 checkout in `target/test262` in JavaScript mode (printing fetch commands if it is missing) and summarizes pass rates by directory, feature, mode, and failure reason; `--filter <dir prefix>` narrows the run and `--list-failures` lists failing cases. It exits nonzero if parsing panics or times out.

## Development checks and CI

`.editorconfig` defines shared editor settings. Run these checks from the repository root:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
```

The GitHub Actions CI workflow runs on pull requests targeting `main`, pushes to `main`, and manual dispatch. It runs workspace tests, including the Rust/JavaScript wire checks, on Linux and Windows with Node.js 26. Ubuntu also checks formatting, treats Clippy and rustdoc warnings as errors, runs the demo, the JavaScript reader, and the TypeScript interface example. The workflow caches Cargo builds and cancels superseded runs on the same branch. Automatic releases are not configured. A separate CodSpeed workflow runs on the same triggers and measures parse and wire encoding per workload in simulation mode (Valgrind instruction counts); CodSpeed keeps the history and comments on pull requests.

## Current syntax support

| Area | Supported subset |
|---|---|
| Program | Empty programs, top-level statements, and named `function` declarations |
| TypeScript interfaces | Top-level named interfaces whose properties have identifier names and `string`, `number`, or `boolean` annotations. Optional and `readonly` properties, properties without annotations, string-named properties, method signatures, other types, generics, `extends`, and interfaces inside functions are pending. |
| Functions | Identifier parameters, parameters with default values (`a = 1`), destructuring parameters, a trailing comma, and a final rest parameter (`...rest`); bodies containing statements and `return` statements. Function expressions (`function () {}`, `async function f() {}`) and arrow functions (`a => a`, `(a, b) => { … }`, `async x => x`, `async (a) => a`) are parsed through the ES2026 cover grammars: arrow parameters are first read as a parenthesized expression or an `async (…)` call and reinterpreted when `=>` follows. Arrow parameters may also be defaults, patterns, and a final rest; the cover is checked against ArrowFormalParameters, so `(a + b) => c` reports `InvalidArrowParameter`. Arrow and method parameters are always unique in JavaScript (`DuplicateParameter`), as are the parameters of any function with a non-simple parameter list, and such a function cannot contain a `"use strict"` directive (`UseStrictWithNonSimpleParameters`, tsc TS1347). Arrow parameters and cannot be separated from `=>` by a line break (`LineTerminatorBeforeArrow`, tsc TS1200). Function declarations (including `async function`, `function*`, and `async function*`) may appear in any statement list: the top level, function bodies, blocks, `case` clauses, and `static {}` blocks. The name is checked in the enclosing context; the parameters and body of an async function are parsed in an `await` context. Parameters of async functions and methods, and of arrow functions in an `await` context, cannot contain an `await` expression; an `async (…) =>` head is reparsed in an `await` context, so any `await` in it, including `await` used as a name in a nested arrow's parameters, also reports `AwaitInParameters`. Generators (`function* g() {}`, `async function* g() {}`, and the corresponding expressions) parse their parameters and body in a `yield` context, where `yield`, `yield expression`, and `yield* expression` are assignment expressions: the operand must start on the same line, and without one `yield` stands alone (`yield)`, `yield;`). A generator expression's name is checked in the `yield` context, a declaration's name in the enclosing one. Parameters of generators, and of arrow functions inside a generator, cannot contain a `yield` expression (`YieldInParameters`, tsc TS2523). Function declarations in sloppy-mode `if` clauses and labelled statements (Annex B.3.1, B.3.3) are pending, as are TypeScript parameter and return type annotations. |
| Statements | `var`, `let`, and `const` with one or more comma-separated identifiers or binding patterns, each with an optional initializer (required for `const`, `MissingConstInitializer`, and for patterns outside `for` heads, `MissingDestructuringInitializer`, tsc TS1182); `let` and `const` cannot bind the name `let` (`LetInLexicalBinding`). In JavaScript mode, a name declared by `let`, `const`, a function declaration in a block or `case` clause, or a Module top-level function cannot be declared again in the same scope, including by a `var` hoisted out of a nested block or by a function parameter (`Redeclaration`); function declarations at the Script top level, in function bodies, and in `static {}` blocks count as `var`. In sloppy code, a block may repeat a name bound only by plain function declarations (Annex B.3.2.4); TypeScript mode accepts these, as tsc reports them from its binder symbol table rather than as syntax errors. Also supported: expression statements, the empty statement `;`, nestable block statements `{ … }`; `if`/`else`, `while`, and `do`–`while`; `switch` with `case` and `default` clauses, where all clauses share one block scope and a second `default` reports `DuplicateDefaultClause` (tsc TS1113); `try` followed by `catch`, `finally`, or both, where the `catch` binding is an identifier, a binding pattern, or omitted (`catch {}`), a `try` with neither reports `MissingCatchOrFinally` (tsc TS1472), and a `let` or `const` declared directly in the catch block with the parameter's name reports `Redeclaration` in both modes (tsc TS2492); `with (object) statement` in sloppy JavaScript Scripts, while strict code (JavaScript Modules and all TypeScript) reports `WithInStrictMode` (tsc TS1101); `for (init; test; update)` with each part optional, `for (left in right)`, and `for (left of right)`, where `let` and `const` in the head get their own block scope, a for-in or for-of head declares exactly one `var`, `let`, or `const` binding (`ForInOfMultipleDeclarations`, tsc TS1091 and TS1188) without an initializer (`ForInOfInitializer`, tsc TS1189 and TS1190), a for-of left side cannot start with `let` (`ForOfLeftStartsWithLet`) or be `async` (`ForOfLeftIsAsync`, tsc TS1106), and an expression on the left must be an assignment target in JavaScript, while TypeScript accepts any expression there because tsc reports TS2406 from the checker; `throw expression;`; `debugger;`; unlabeled `break;` inside loops and `switch`, and unlabeled `continue;` inside loops; labelled statements `label: statement`, including chains such as `a: b: while (x) …`, with labelled `break label;` and `continue label;`; and `return;` or `return expression;` inside functions. The body of `if`, `while`, `do`, `for`, and `with` must be a statement: a `const`, `class`, or `let [` body is a syntax error in both modes, as are `function` and `async function` bodies in JavaScript and `let` declarations in TypeScript (tsc TS1156). An unlabeled `break` outside a loop or `switch`, or an unlabeled `continue` outside a loop, reports `BreakOutsideIteration` or `ContinueOutsideIteration`, also across a function boundary. A label cannot repeat an enclosing label of the same function (`DuplicateLabel`, compared by decoded name); `break label` must name an enclosing labelled statement (`UndefinedBreakTarget`), and `continue label` must name a label of an enclosing loop, directly or through a chain of labels (`UndefinedContinueTarget`). A labelled function declaration is a syntax error in strict JavaScript code and in loop bodies, `with` bodies, and `if` clauses, and labelled generators, async functions, classes, and lexical declarations are always syntax errors in JavaScript; Annex B labelled functions in sloppy code are pending. TypeScript mode follows the binder's `checkStrictModeLabeledStatement` and reports `LabelNotAllowedHere` (tsc TS1344) for a label on a declaration or `var` statement, which JavaScript accepts. Statement-ending semicolons may be omitted where automatic semicolon insertion applies. A `"use strict"` directive in the directive prologue of a sloppy JavaScript Script or function body makes the rest of that code strict; for a function body, the function name and parameters parsed before it are rechecked under strict rules (strict-mode reserved words, `eval`/`arguments` bindings, duplicate parameters). Other directives, and directives in strict code, parse as ordinary expression statements. `for await (left of right)` is accepted in async function bodies and at the Module top level; it only has the of form (`ForAwaitWithoutOf`), and its left side may be `async`. TypeScript `const enum`, `for await` at the top level of a TypeScript Script, Annex B initializers in `for (var x = a in b)`, TypeScript `using` in `for` heads, type-annotated catch parameters, Annex B `var` declarations that redeclare a catch parameter, function declarations inside blocks and `switch` clauses, Annex B function declarations in `if` clauses, and TypeScript function declarations in statement position are pending. |
| Primary expressions | Identifiers, strings, numbers, `null`, `true`, `false`, `this`, parenthesized expressions, array and object literals, and class expressions |
| Array and object literals | Array literals with holes and spread elements (`[a, , ...b]`); object literals with identifier, string, numeric, and computed keys, shorthand properties, spread properties, methods, `async` methods, and `get`/`set` accessors. Accessors take no parameter or exactly one non-rest parameter (`InvalidAccessorParameters`, tsc TS1054, TS1049, TS1053). A second `__proto__: value` reports `DuplicateProto` unless the literal becomes an assignment pattern. A shorthand with an initializer (`{ a = 1 }`) is accepted only as part of a pattern and otherwise reports `CoverInitializedName`. TypeScript mode follows tsc's `checkGrammarObjectLiteralExpression`: properties with the same static name (compared after numeric normalization, so `1` and `1.0` collide) report `DuplicateObjectProperty` (TS1117), `DuplicateObjectMethod` (TS2300), `DuplicateObjectAccessor` (TS1118), or `ObjectPropertyAndAccessor` (TS1119). Generator methods `*m() {}` and `async *m() {}` are supported; TypeScript type parameters and type annotations on methods are pending. |
| Classes | Class declarations (in any statement list; the name is a lexical declaration that takes part in `Redeclaration` checks in JavaScript mode) and class expressions, optionally with `extends LeftHandSideExpression`; the whole class, including its name and `extends` clause, is strict mode code. Class bodies support `;`, methods, `get`/`set` accessors, `async` and generator methods, `constructor`, `static` members, identifier, string, numeric, and computed names, and fields with or without initializers; a field ends at `;`, `}`, or a line break. `static`, `get`, `set`, and `async` are modifiers only when a member name follows, and member names otherwise. JavaScript mode reports the ES2026 §15.7.1 early errors `DuplicateConstructor`, `InvalidConstructor` (a getter, setter, generator, or async constructor), `ClassFieldNamedConstructor`, and `StaticPrototype`, and `ArgumentsInClassInitializer` for `arguments` in a field initializer, including inside its arrow functions. TypeScript mode reports only tsc's grammar diagnostics: an `async` or `static` constructor (TS1089) and a field named `constructor` (TS18006); duplicate constructors, static `prototype` members, and `arguments` in initializers are ordinary checker diagnostics and are accepted. `super.x` and `super[x]` may appear in object and class methods, field initializers, and arrow functions inside them, and `super(…)` only in the constructor of a derived class; elsewhere JavaScript mode reports `SuperPropertyNotAllowed` or `SuperCallNotAllowed` (ES2026 §15.2.1, §15.7.1, §13.2.5.1, §16.1.1), while TypeScript mode accepts them (tsc reports them from the checker). In both modes `super` not followed by arguments or a member access reports `UnexpectedSuper` (tsc TS17011), and JavaScript also rejects `new super()`. `static { … }` blocks are evaluated like function bodies: they have their own var and lexical scope, labels, `break`, and `continue` do not cross them, `return` reports `ReturnOutsideFunction`, the body is parsed in an `await` context where `await` cannot be a name, and an `await` expression or `for await` reports `AwaitInStaticBlock` in both modes (tsc TS18037, TS18038, TS18041); JavaScript also rejects `arguments` and `super()` in them. Private fields, methods, and accessors (including static ones) are named `#name`, accessed as `object.#name`, and tested with `#name in object` in relational expressions (only as the direct left operand of `in`, otherwise `UnexpectedPrivateName`). Both modes reject `#name in object` outside class bodies (`PrivateNameOutsideClass`, tsc TS18016) and `#constructor` (`PrivateConstructorName`, TS18012). JavaScript mode also reports, per ES2026 §15.7.1 and §16.1.1, private names not declared by any enclosing class (`UndeclaredPrivateName`; a reference may precede its declaration), duplicate private names in one class body (`DuplicatePrivateName`, except one getter and one setter that are both static or both non-static), `object.#name` outside class bodies, `super.#name`, and `delete object.#name` in strict code (`DeletePrivateName`); TypeScript mode accepts these (tsc reports them from its binder and checker), and `object.#name` outside class bodies depends on types there and is reported as unsupported. `await` and `yield` expressions in field initializers are pending, as are TypeScript member modifiers, optional markers, type annotations, index signatures, overloads, type parameters, and `implements`. |
| Destructuring | Array and object binding patterns with defaults, nested patterns, and rest elements in `var`, `let`, `const`, `for` heads, `catch` parameters, function and method parameters, and arrow parameters. Array and object literals on the left of `=` or of a for-in/of head become assignment patterns (ES2026 §13.15.5), whose deferred early errors are resolved after the rewrite. A rest element must come last (`RestElementNotLast`), cannot be followed by a comma (`RestElementTrailingComma`, tsc TS1013), and cannot have an initializer (`RestElementInitializer`); an object rest must be a simple target (`ObjectRestPattern`, tsc TS2501), and every assignment-pattern element must be a valid target (`InvalidDestructuringTarget`). In TypeScript mode, element targets, rest position and initializers, and methods in assignment patterns are left to the checker, as in tsc, so only TS1013 and TS2501 remain syntax errors. Names bound by patterns follow the same redeclaration and strict-mode rules as identifier bindings. |
| Binary expressions | `+`, `-`, `*`, `/`, `%`, `**`, `<<`, `>>`, `>>>`, `<`, `>`, `<=`, `>=`, `in`, `instanceof`, `==`, `!=`, `===`, `!==`, `&`, `^`, `\|`, `&&`, `\|\|`, `??` |
| Member access and calls | `a.b`, whose property name may be a reserved word, `a[b]`, and `f(a, b)` with an optional trailing comma and spread arguments (`f(...a)`), chained in any order, and tagged templates ``tag`a${b}` `` in the same chains (a line break before the template does not insert a semicolon). `new callee(arguments)` and `new callee` without arguments, where the callee is a member chain without calls and arguments belong to the innermost `new` (`new new A()()` is `new (new A())()`); an optional chain right after the callee reports `OptionalChainInNewCallee` (tsc TS1209). `new.target` must be spelled without escapes (`InvalidMetaProperty`, tsc TS17012, which compares the decoded name and so accepts escapes in TypeScript mode); in JavaScript it is only allowed inside a non-arrow function or an arrow function nested in one (`NewTargetOutsideFunction`), while TypeScript accepts it anywhere because tsc reports TS17013 from the checker. Optional chaining, `super`, and type arguments are pending. |
| Unary expressions | Prefix `+`, `-`, `!`, `~`, `typeof`, `void`, and `delete`. `await expression` inside async functions, async arrow functions, and async methods, and at the top level of Module code; as with the other unary operators, an unparenthesized `await a` cannot be the left operand of `**`. The TypeScript non-null assertion `a!` is pending. |
| Update expressions | Prefix `++a` and `--a`, and postfix `a++` and `a--` |
| Assignment, conditional, and comma | `=`, the compound assignments `+=` `-=` `*=` `/=` `%=` `**=` `<<=` `>>=` `>>>=` `&=` `\|=` `^=`, the logical assignments `&&=` `\|\|=` `??=`, `a ? b : c`, and comma expressions `a, b`, plus destructuring assignment `[a, b] = c` and `({ a, b } = c)`. |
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

In TypeScript mode, `<` and `<<` after an operand may start type arguments, as in `f<T>(x)`. Like tsc's `tryParseTypeArgumentsInExpression`, the parser decides with a bounded token lookahead, without backtracking. Input such as `i < n`, `a < b > c`, `a < b ? c : d`, `a < !b`, and `x << 1` is parsed as a comparison or shift. Input where tsc would read type arguments, or where the lookahead cannot rule them out, is reported as `Unsupported(TypeArguments)`. JavaScript mode always parses `<` as an operator.

Assignment and the conditional operator bind more loosely than every binary operator and associate to the right; comma expressions are stored as one flat `SequenceExpression`. The left side of an assignment must be a left-hand-side expression in both modes, so `a + b = c` and `++a = 1` are syntax errors. JavaScript mode additionally requires a simple target (an identifier or member expression, optionally parenthesized) and reports `InvalidAssignmentTarget` otherwise; in strict code, assigning `eval` or `arguments` reports `RestrictedAssignmentIdentifier`. A call such as `f() = 1` or `f() += 1` is accepted only in non-strict Script code under the web-compat rule of ES2026 §8.6.4, and logical assignment never accepts it. TypeScript mode leaves target checks like TS2364 to the type checker and rejects only bare `eval` and `arguments` targets. Like tsc, TypeScript mode skips the `??` mixing check when the `??` is the direct operand of an assignment or comma, as in `x = a && b ?? c`.

An unparenthesized unary expression cannot be the left operand of `**`: `-2 ** 2` and `!a ** b` are rejected, while `(-2) ** 2`, `-(2 ** 2)`, and `2 ** -2` are accepted. Signs are unary AST nodes, not part of a numeric token.

In strict JavaScript code, `delete x` reports `DeleteOfIdentifier`, including a parenthesized identifier such as `delete ((x))` (ES2026 §13.5.1.1). TypeScript mode follows the binder's `checkStrictModeDeleteExpression`: it rejects `delete x` but accepts `delete (x)`. Non-reference operands such as `delete 1` are accepted in both modes. In TypeScript mode, a `!` that follows an operand on the same line is a non-null assertion and is reported as an unsupported operator; in JavaScript it is a syntax error.

Both `++` and `--` produce `UpdateExpression` nodes. An update expression can serve as the left operand of `**`, as in `--a ** 2` and `a++ ** 2`. Postfix updates must follow their operand on the same line, counting line breaks inside comments. Prefix updates allow a line break before their operand. Within the current JavaScript subset, the operand must be an identifier or a member expression, optionally parenthesized. A call such as `f()++` is accepted only in non-strict Script code, under the web-compat rule of ES2026 §8.6.4; strict code rejects it. TypeScript mode accepts syntactically valid forms such as `++1` and `1--` and leaves operand checks like TS2357 to the type checker. It rejects bare `eval` and `arguments` operands under the binder's strict-mode grammar rule.

The lexer recognizes adjacent `++` and `--` as complete tokens. With a space, `+ +2` and `- -2` use two unary operators. The lexer also uses longest match for the other operators. `?.` is the optional-chaining token only when no decimal digit follows, so `a?.5:1` is a conditional expression. After an expression operand, `=>` and optional chaining `?.` are reported as unsupported operators. Like tsc's scanner, the lexer always scans `>` as a single token; in operator position the parser rescans it together with immediately following `>` and `=` characters into `>=`, `>>`, `>>>`, `>>=`, or `>>>=`, so `a > = b` is a syntax error. At the start of an expression, the parser rescans `/` and `/=` as a regular-expression literal (as in `/=/`), and after a template substitution it rescans `}` as the template continuation; a lookahead never rescans, so it stops conservatively at those tokens.

By default, expressions and nested statements may nest at most `DEFAULT_MAX_NESTING_DEPTH` (256) levels. The outermost expression is one level, and each parenthesized group, operand of a prefix unary or update operator, or right operand of `**` adds another, as does each computed member index, each call argument, each `new` callee, and each template substitution. Each block statement, each `if`, `while`, and `do` statement, and each label also adds a level, and the expressions and statements inside count on top of it. Postfix updates and member or call chains use the operand's level. Deeper input returns `NestingTooDeep` instead of exhausting the call stack; set `ParseOptions::max_nesting_depth` and pass the options to `parse_with_options` to change the limit. Left-associative chains such as `1 + 2 + 3` do not accumulate levels, so AST depth is not bounded by this limit: a long chain builds an equally deep left subtree. The debug printers therefore have a separate `DEFAULT_TREE_DEPTH` (256) limit and print `…` in place of deeper subtrees. Use `ast.tree().max_depth(n)` in Rust or `node js/read.mjs --max-depth N` to change that depth. Raising any of these limits requires a correspondingly larger stack.

Whitespace and comments preserve source byte offsets. LF, CR, LS, and PS count as line terminators; CRLF is consumed as one sequence while retaining its two-byte source span. A line break inside a block comment contributes to the next token's line-break flag, including EOF. Block comments do not nest. Hashbang comments are accepted only at byte offset zero, with no preceding BOM or whitespace. In JavaScript Script code, `<!--` starts a single-line comment anywhere, and `-->` starts one when only whitespace and single-line block comments separate it from a line break or from the start of the source (ES2026 Annex B.1.1); elsewhere `-->` is `--` followed by `>`. Module code and TypeScript, like tsc, do not recognize either form.

Semicolons that end `var`, `return`, `throw`, `debugger`, `break`, `continue`, and expression statements may be omitted under ES2026 §12.10 automatic semicolon insertion: when the next token follows a line break, is `}`, or is the end of input, the statement ends at its last token, and its span excludes the inserted semicolon. A `(`, `[`, or `.` after a line break continues the previous expression as a call or member access, except after a postfix update, which nothing can continue. Supported binary, assignment, and conditional operators and `,` after a line break continue the previous line. TypeScript mode follows tsc's `parseRightSideOfDot` and rejects a `.` followed by a line break when the property name on the next line is followed by another name on the same line, as in `a.\nb in c`. No line break may separate `return` from its argument, including one inside a comment: a line break after `return` ends an argument-less return, and the next line starts a new statement. The same applies to the label position after `break` and `continue`. A line break after `throw` reports `LineBreakAfterThrow`, because the expression cannot be omitted. The semicolon after `do … while (…)` is always optional, even on the same line, so `do ; while (0) x` is two statements. As in tsc, TypeScript mode does not treat `as` or `satisfies` after a line break as a type assertion. After semicolon insertion, an extra top-level `}` is a syntax error.

Other pending syntax includes the remaining operators, the remaining control flow, and Module syntax. At the start of a statement, `using`, `await using`, and TypeScript's `type`, `declare`, `namespace`, `module`, `abstract`, and `global` begin a declaration when a name follows on the same line, and are reported as unsupported. A top-level `return` is rejected as a syntax error with `ReturnOutsideFunction`. This subset must not be treated as a complete JavaScript validator.

## Literals and identifiers

- **Numbers:** decimal integers, fractions (`1.5`, `1.`, `.5`), exponents (`1e3`, `1E-3`), `0x`/`0o`/`0b` radix prefixes (either case), and numeric separators `_`. A separator must sit between two digits and may not follow a lone `0`; otherwise `InvalidNumericSeparator` is reported. A radix prefix or exponent indicator without digits reports `ExpectedDigit`. A `.` directly after a decimal integer belongs to the fraction, so `1..x` is `1.` followed by `.x`. Values are stored as `f64`, rounded to nearest (ties to even) per IEEE 754, with overflow to positive infinity; the node span preserves the original spelling. BigInt literals (`10n`, `0x1Fn`, `1_000n`) are integer forms followed by `n`; `1.5n`, `1e3n`, and `01n` report `IdentifierStartAfterNumericLiteral`. A `BigIntLiteral` keeps its value as text without the `n` and separators but with any radix prefix (`0x1Fn` is `0x1F`), so JavaScript's `BigInt(text)` yields the value; the text references the source unless separators had to be removed. In TypeScript mode a BigInt name on an object literal `key: value` property reports `BigIntPropertyName` (tsc's TS1539). Legacy leading-zero forms (ES2026 §12.9.3) are accepted in non-strict code: `0123` is a LegacyOctalIntegerLiteral with octal value 83 and takes no fraction or exponent (`07.x` is a member access), while a form containing `8` or `9` such as `08`, `08.5`, or `09e1` is decimal. Neither takes separators or `n`. In strict code, which includes class bodies, Modules, and all TypeScript, they report `LegacyNumericLiteral` at the literal (§12.9.3.1; tsc's TS1121 and TS1489).
- **Strings:** single or double quotes and raw UTF-8 text, including unescaped U+2028 and U+2029. All ES2026 escapes are decoded: `\n` `\r` `\t` `\b` `\f` `\v`, `\\` `\"` `\'`, `\0` when no decimal digit follows, two-digit `\xHH`, four-digit `\uXXXX`, `\u{...}` up to `0x10FFFF`, surrogate pairs (either half may use the braced form), NonEscapeCharacter such as `\q`, and line continuations (backslash plus LF, CR, CRLF, LS, or PS), which add no characters. Legacy octal and non-octal decimal escapes (`\1`, `\101`, `\08`, `\8`) are decoded in non-strict code; in strict code, including directives that precede a `"use strict"` directive in the same prologue, they report `LegacyEscapeInStrictMode` at the backslash (§12.9.4.1; tsc's TS1487 and TS1488). Lone surrogate escapes report an unsupported-form diagnostic. The lexer validates every escape before returning the string token, so escape diagnostics point at the backslash and precede errors in later tokens. Apart from the strict-mode rule above, JavaScript and TypeScript accept and reject the same escapes.
- **Templates:** no-substitution templates and templates with `${…}` substitutions, untagged or tagged. Each `TemplateElement` carries the raw value (TRV, with CR and CRLF normalized to LF) and the cooked value (TV), which decodes the string escapes above and also normalizes line endings. An unterminated template reports `UnterminatedTemplate`. In an untagged template a NotEscapeSequence is an early error (ES2026 §13.2.8.1): `\0` before a digit and `\1`–`\9` report `DigitEscapeInTemplate`, and malformed `\x` and `\u` escapes report the string diagnostics, all at the backslash; in a tagged template the cooked value is absent instead. Lone surrogate escapes are reported as unsupported.
- **Regular expressions:** the body and flags are scanned per ES2026 §12.9.5: `/` inside a class `[…]` does not end the literal, and a line terminator or the end of input reports `UnterminatedRegExp`. Flags must be distinct members of `dgimsuvy`, and `u` and `v` cannot appear together (`InvalidRegExpFlag`, `DuplicateRegExpFlag`, `ConflictingRegExpFlags`, at the offending flag). The pattern is then checked against the grammar and early errors of ES2026 §22.2.1 (`InvalidRegExp`, at the offending position): `u`/`v` patterns follow the main grammar, including Unicode property escapes (names as of Unicode 18.0.0) and `v`-mode class set operations; other patterns follow the Annex B.1.2 web-compatibility grammar. Named groups (including duplicates in different alternatives) and pattern modifiers are supported. TypeScript mode additionally reports the stricter Annex B escape diagnostics of tsc, such as legacy octal escapes and `\p{…}` without `u`.
- **Identifiers:** Unicode 18.0.0 `ID_Start`/`ID_Continue` properties with ECMAScript additions, using the exact dependency requirement `unicode-id-start = "=1.5.0"`. Raw Unicode names, `\uXXXX`, and `\u{...}` are supported and validated separately at initial and subsequent positions. Valid escaped spellings have the same identifier value as their raw counterparts. No Unicode normalization is performed; `é` and `e\u0301` remain different names.
- **Keywords and literal names:** the complete ES2026 reserved-word table is recognized. Keyword syntax requires unescaped source spelling; identifier checks use decoded names. Thus `var if = 1;` and `var \u0069f = 1;` are rejected, and `\u0076ar` cannot act as the `var` keyword. `null`, `true`, and `false` still produce literal nodes in expression positions.
- **Name contexts:** JavaScript Script code is non-strict unless a `"use strict"` directive makes the script or a function body strict. Module code (`SourceType::Module`) is strict and reserves `await` throughout, so strict-mode reserved words, `eval`/`arguments` bindings, `eval++`, and duplicate parameter names are rejected there. TypeScript mode rejects strict-mode reserved words in runtime bindings, references, and interface names. `eval` and `arguments` are valid interface names and produce a strict-mode error in runtime bindings. Properties may use reserved words as names, as in `interface I { package: number }`. In TypeScript Module code, as in tsc for files treated as ES modules (for example with `moduleDetection: force` or `.mts`), `await` is reserved only at the top level. Async function and arrow bodies and Module top levels reserve `await` and parse `await` expressions; generator parameters and bodies reserve `yield`; import/export declarations remain pending.

Local tests cover literal values, source spans, selected malformed inputs, escaped text, and wire encoding. Stage 2 tests additionally cover whitespace and comment boundaries, preceding line-break flags, Unicode identifier characters and escapes, contextual name restrictions, and Unicode names passing through Rust encoding to the JavaScript reader. For `null`, tests also distinguish identifiers such as `nullable`, `null0`, and `Null`, and strings such as `"null"` and `"n\u0075ll"`. These local checks do not establish complete ECMAScript conformance or a Test262 pass rate.

## Parser and AST layout

The lexer scans UTF-8 source by byte offset and produces tokens on demand. The parser keeps one current token rather than collecting a complete token vector. Parsing returns `Result<Ast, ParseError>`; diagnostics contain a structured error kind and a byte offset. `ParseErrorKind::is_syntax_error()` separates definite syntax errors from implementation limits and `Unsupported(..)`: valid syntax outside the current subset reports `Unsupported`, which means the parser has not decided whether the input is valid. Conformance statistics must not count those rejections as correct rejections.

The flat AST uses `NodeId` to index parallel `node_data` and `node_spans` arrays allocated in a bump arena. `NodeData` is a typed enum; it is not a separate column for every field of every node kind. Variable-length child lists live in `extras` and are addressed by `NodeRange`.

Every node has an explicit half-open UTF-8 byte `Span { start, end }`. Unescaped identifiers and strings reference the original source; decoded text is stored in a UTF-8 string pool. The AST borrows both the source and the arena, which must remain alive while it is used. These offsets are byte offsets, not JavaScript UTF-16 string indices.

## Wire format, version 1

`Ast::to_wire_bytes()` writes an explicit little-endian protocol with magic `RYA1` and a separate version field of **1**. `js/read.mjs` requires version 1. Until the first crates.io release, the version stays at 1 even when the layout changes incompatibly, so rerun the Rust demo to regenerate `out/` after updating. After the release, incompatible changes will bump the version.

```text
24-byte header:
  magic[4], version:u32, node_count:u32, extras_count:u32,
  pool_bytes:u32, root_id:u32

node_count records, 36 bytes each:
  tag:u32, span_start:u32, span_end:u32, payload[6]:u32

extras_count child IDs as u32
UTF-8 string pool bytes
```

The original source is supplied separately. Text payloads use `[origin, start, byte_length]`, where origin `0` refers to the source and `1` to the string pool; an optional text uses origin `2` when absent. Unused payload words are zero.

| Tag | Node | Payload |
|---|---|---|
| 1 | `Program` | `[statements_start, statements_count]` |
| 2 | `FunctionDeclaration` | `[name_id, parameters_start, parameters_count, body_start, body_count, flags]`; `flags` is as for `FunctionExpression` |
| 3 | `Identifier` | `[origin, start, byte_length]` |
| 4 | `StringLiteral` | `[origin, start, byte_length]`, excluding the quotes |
| 5 | `VariableDeclaration` | `[kind, declarations_start, declarations_count]` with `1 = var`, `2 = let`, `3 = const` |
| 6 | `BinaryExpression` | `[left_id, right_id, operator]`; `1 = +`, `2 = *`, `3 = /`, `4 = **`, `5 = -`, `6 = %`, `7 = ==`, `8 = !=`, `9 = ===`, `10 = !==`, `11 = &`, `12 = ^`, `13 = \|`, `14 = &&`, `15 = \|\|`, `16 = ??`, `17 = in`, `18 = instanceof`, `19 = <`, `20 = >`, `21 = <=`, `22 = >=`, `23 = <<`, `24 = >>`, `25 = >>>` |
| 7 | `ReturnStatement` | `[argument_id]` with `0xFFFFFFFF` for an absent argument |
| 8 | `NumberLiteral` | `[value_low, value_high]`, the two 32-bit halves of the `f64` bits |
| 9 | `NullLiteral` | `[]`; all six words are zero |
| 10 | `BooleanLiteral` | `[value]`, `0` or `1` |
| 11 | `ParenthesizedExpression` | `[expression_id]` |
| 12 | `UnaryExpression` | `[argument_id, operator]`; `1 = +`, `2 = -`, `3 = !`, `4 = ~`, `5 = typeof`, `6 = void`, `7 = delete` |
| 13 | `InterfaceDeclaration` | `[name_id, members_start, members_count]` |
| 14 | `PropertySignature` | `[name_id, type_id]` |
| 15 | `KeywordType` | `[kind]` with `1 = string`, `2 = number`, `3 = boolean` |
| 16 | `UpdateExpression` | `[argument_id, operator]` with `1 = prefix ++`, `2 = postfix ++`, `3 = prefix --`, and `4 = postfix --` |
| 17 | `VariableDeclarator` | `[binding_id, initializer_id]` with `0xFFFFFFFF` for an absent initializer; `binding_id` is an `Identifier`, `ArrayPattern`, or `ObjectPattern` |
| 18 | `StaticMemberExpression` | `[object_id, property_id]`; the property is an `Identifier` |
| 19 | `ComputedMemberExpression` | `[object_id, property_id]` |
| 20 | `CallExpression` | `[callee_id, arguments_start, arguments_count]` |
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
| 43 | `FunctionExpression` | `[name_id, parameters_start, parameters_count, body_start, body_count, flags]` with `0xFFFFFFFF` for an anonymous function; `flags` is a bit mask with `1 = async` and `2 = generator` |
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
| 59 | `ClassDeclaration` | `[name_id, super_class_id, body_start, body_count]` with `0xFFFFFFFF` for a class without `extends`; each body element is a `MethodDefinition` or `PropertyDefinition`, and `;` elements are dropped |
| 60 | `ClassExpression` | `[name_id, super_class_id, body_start, body_count]` with `0xFFFFFFFF` for an anonymous class or a class without `extends`; the body is as for `ClassDeclaration` |
| 61 | `MethodDefinition` | `[key_id, value_id, kind, flags]` with `1 = constructor`, `2 = method`, `3 = get`, `4 = set`; `key_id` is as for `Property`; `value_id` is an anonymous `FunctionExpression`; `flags` is a bit mask with `1 = static` and `2 = computed` |
| 62 | `PropertyDefinition` | `[key_id, value_id, flags]` with `0xFFFFFFFF` for a field without an initializer; `key_id` and `flags` are as for `MethodDefinition` |
| 63 | `Super` | `[]`; only the object of a member access or the callee of a call (in TypeScript also of `new`) |
| 64 | `StaticBlock` | `[body_start, body_count]`; a class `static { … }` block in a class body |
| 65 | `PrivateIdentifier` | `[origin, start, byte_length]`; the name of `#name` without `#` (the span includes it), as a private member key, the property of a member access, or the left operand of `in` |
| 66 | `TemplateLiteral` | `[quasis_start, quasis_count, expressions_start, expressions_count]`; the quasis are `TemplateElement` nodes, one more than the substitutions, alternating with them in source order |
| 67 | `TemplateElement` | `[origin, start, byte_length, cooked_origin, cooked_start, cooked_byte_length]`: the raw value, then the cooked value with origin `2` when absent (a NotEscapeSequence in a tagged template); the span excludes `` ` ``, `${`, and `}` |
| 68 | `TaggedTemplateExpression` | `[tag_id, quasi_id]`; `quasi_id` is a `TemplateLiteral` |
| 69 | `RegExpLiteral` | `[origin, start, byte_length, flags]`; the pattern between the slashes as source text; `flags` is a bit mask with `1 = d`, `2 = g`, `4 = i`, `8 = m`, `16 = s`, `32 = u`, `64 = v`, `128 = y` |
| 70 | `BigIntLiteral` | `[origin, start, byte_length]`; the digits without the `n` suffix and numeric separators, keeping any radix prefix; pass to `BigInt()` for the value |

The node list in `crates/unos-parser/src/nodes.rs` is the single source of tag numbers and payload layouts. The tests check that each row of this table starts with the generated payload words, and that the layout and code tables in `js/read.mjs` match the list; running the tests with `UNOS_BLESS=1` regenerates the reader's tables. The JavaScript reader traverses records with `DataView`, driven by those tables, and rejects unknown tags and enum codes encountered during traversal.

## Conformance and pending work

The first fixed JavaScript specification baseline is [ECMA-262, 17th edition (ES2026)](https://tc39.es/ecma262/2026/); the identifier Unicode data baseline is separately fixed to Unicode 18.0.0. The long-term JavaScript scope includes all applicable lexical rules, Script and Module grammar, and early errors within the parser's responsibility. Strict and non-strict modes must be validated separately; Annex B browser compatibility rules are tracked separately. JavaScript mode currently supports the subset above as Script code, non-strict or made strict by a `"use strict"` directive, and as strict Module code. Import/export declarations, and full early-error validation remain pending.

The TypeScript parser follows the Go implementation (TypeScript 7 and later) on [microsoft/TypeScript `main`](https://github.com/microsoft/TypeScript/tree/main/tsc). Grammar expectations follow the [Handbook](https://www.typescriptlang.org/docs/handbook/2/everyday-types.html#interfaces), the `tsc/internal` sources, and the compiler tests and baselines under `tsc/testdata`. JSX/TSX, declaration files, and additional TypeScript syntax remain future work. Type checking, inference, module resolution, and code generation are outside parser acceptance.

Add minimal positive cases, boundaries, and applicable negative cases as each rule is implemented. Preserve minimal regressions for parser fixes, and classify valid syntax not yet implemented as pending support. Keep lexer, parser, and early-error tests separate, organized by syntax feature. Positive cases check relevant tokens, AST nodes, literal values, or source spans; negative cases check diagnostics for the intended rule. Distinguish syntax errors from type-only errors: a type mismatch alone must not cause parsing to fail. When adding AST nodes, review and adapt the wire format, reader, and related tests together.

Validate language-mode boundaries separately from Script/Module and strict/non-strict contexts. For example, a type annotation must be rejected in JavaScript mode and represented in the AST in TypeScript mode. Add dedicated cases for JSX/generic ambiguities in TSX and for declaration-file rules. Track the applicable rules for JavaScript, TypeScript, JSX/TSX, and declaration files separately.

For JavaScript, use ECMA-262 to determine expectations and Test262 to supplement cases. Current local negative tests extract intent from [test/language/literals/null/null-with-unicode.js](https://github.com/tc39/test262/blob/main/test/language/literals/null/null-with-unicode.js), using the supported `\uXXXX` form in minimal Rust cases. They do not execute the upstream fixture.

For TypeScript and JSX/TSX, select parsing-related cases from the official [TypeScript compiler tests](https://github.com/microsoft/TypeScript/tree/main/tsc/testdata/tests/cases) on `main`, including declaration-file cases. Initially extract test intent into minimal Rust cases. Do not treat type-checking-only diagnostics as expected parse failures.

The `test262` example reads raw fixtures from the pinned Test262 commit to report pass rates; the fixtures are not checked into the repository, and the module docs describe the scoring rules. There is no runner for the TypeScript compiler tests yet. When upstream cases need to be kept in the repository, import upstream fixtures in batches (Test262 pinned to a specific commit, TypeScript recording the source `main` commit), retain upstream paths, source text, and licenses, and select language modes and related parsing contexts from fixture metadata. Track applicable rule coverage, applicable case pass rates, and pending support separately for JavaScript, TypeScript, JSX/TSX, and declaration files. Report Test262 and TypeScript compiler-test results separately; Test262 pass rates do not establish TypeScript coverage. Final conformance for each area requires applicable rules to be verified, applicable cases to pass, and pending items to reach zero; add local cases for upstream coverage gaps.

Future performance comparisons must use equivalent inputs and work. Native parsing and AST construction should be measured separately from wire serialization, transfer, and any JavaScript object construction; a result from one path does not establish the speed of the other.
