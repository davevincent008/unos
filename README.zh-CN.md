# unos

[English](README.md)

[![CI](https://github.com/davevincent008/unos/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/davevincent008/unos/actions/workflows/ci.yml)

用 Rust 实现的 JavaScript 与 TypeScript 工具链。总目标是复刻 [Yuku](https://github.com/yuku-toolchain/yuku) 的能力：解析、ESTree 输出、遍历与修改、打印与 source map、含跨文件的语义分析，以及 npm 与 WASM 入口；性能同样以 Yuku 为标杆。复刻的是能力，不是行为：接受与拒绝以 ECMA-262 和 tsc 为准，树的形状以 ESTree 与 TypeScript-ESTree 为准。推进顺序见 [TODO.md](TODO.md)。

目前已实现解析、语法树的遍历与修改、单文件的作用域与名称绑定分析、供 JavaScript 读取语法树的二进制 wire 格式、ESTree 输出，以及提供 `parse`、`walk` 与节点构造函数 `b` 的 npm 包（尚未发布）。其余能力尚未实现，AST 与 wire 布局仍可能调整。

- **JavaScript：** 覆盖 ES2026 的全部词法、语法与早期错误（含 Annex B），通过固定提交的 Test262 中全部适用用例。
- **TypeScript、JSX/TSX 与声明文件：** 支持下文列出的语法，接受与拒绝以 tsc 的语法类诊断为准，TypeScript 官方用例中计入统计的源文件全部通过。JSX 用 `Language::Jsx`、`Language::Tsx` 解析，声明文件（`.d.ts`）用 `Language::TypeScriptDeclaration` 解析。少数已知差异见 [TODO.md](TODO.md)。

## Workspace 和解析库

Cargo workspace 包含四个包，共享依赖和根目录的锁文件：

```text
crates/
  unos-parser/  # 解析库：AST、lexer、parser、诊断、wire 编码和测试
  unos/         # 演示程序、AST 打印器和共用的基准测试输入
  unos-bench/   # CodSpeed 基准（只有 bench 目标）
  unos-js/      # npm 包的 Node.js 原生插件与 WebAssembly 绑定
js/             # npm 包
  wire.mjs      # JavaScript wire 读取器
  estree.mjs    # 由 wire 数据创建 ESTree 对象
  read.mjs      # 打印 wire.mjs 读出的树，不在包中
```

`unos-parser` 公开 `ast`、`estree`、`position`、`semantic`、`syntax` 与 `traverse` 模块，并在 crate 根部导出 `parse`、`parse_with_options`、`Language`、`ParseOptions`、`Proposals`、`SourceType`、`ParseError`、`ParseErrorKind`、`UnsupportedSyntax`、`TokenKind`、`LineIndex`、`Location`、`DEFAULT_MAX_NESTING_DEPTH` 和 `DEFAULT_TREE_DEPTH`。例如，`unos` 包可以这样使用解析库：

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

源码和 arena 必须在 AST 使用期间保持有效。`Ast::node_count()` 返回节点总数；即使源码为空，解析结果也包含一个 `Program` 根节点。只有 `unos-parser` 可以发布到 crates.io，另外两个包禁止发布。

`parse` 和 `ParseOptions::default()` 默认选择 TypeScript 模式和 Script 目标符号。`ParseOptions` 以后会增加字段，请从 `Default` 开始用 `with_*` 方法设置：向 `parse_with_options` 传入 `ParseOptions::default().with_language(Language::JavaScript)` 使用 JavaScript 模式（`Language::Jsx`、`Language::Tsx` 在 JavaScript、TypeScript 之上解析 JSX），再加 `.with_source_type(SourceType::Module)` 按 Module 代码解析，或用 `SourceType::CommonJs` 按 CommonJS 模块解析。`.with_proposals(Proposals::DECORATORS)`（或 `EXPLICIT_RESOURCE_MANAGEMENT`、`DECORATORS`、`SOURCE_PHASE_IMPORTS`、`IMPORT_DEFER` 的任意并集，或 `Proposals::ALL`）在 JavaScript 模式开启 ES2026 之后的提案；TypeScript 模式不看开关，因为 tsc 总是解析这些语法。`.with_comments(CommentMode::Collect)` 收集注释，默认不收集，见“收集注释”。`.with_tokens(true)` 保留全部 token，见“保留 token”。

没有选择 ES 版本的选项：JavaScript 模式始终按 ES2026 加上已开启的提案判定，不能用来检查代码是否只用了某个旧版本的语法。

`SourceType::CommonJs` 由调用方选择，解析器不看文件名。ECMA-262 没有定义 CommonJS，这里以 Node.js 的[模块包装函数](https://nodejs.org/api/modules.html#the-module-wrapper)为准：整个文件是一个普通函数的函数体。所以下文对 Script 的说明都适用于它，只有以下不同：

- 顶层可以有 `return`、`new.target` 与 `using` 声明；
- 顶层的 `let`、`const`、`class` 不能与包装函数的形参 `exports`、`require`、`module`、`__filename`、`__dirname` 同名（`Redeclaration`），`var` 与函数声明可以；
- 语义模型中，顶层的 `arguments` 是包装函数的隐式绑定，代表节点是 `Program`；对五个形参的引用没有声明节点，列为未绑定。

TypeScript 模式下它与 Script 完全相同：不论模块格式，tsc 都拒绝顶层的 `return`（TS1108）。

### 解析与语义分析

只需要 AST 时调用 `syntax::parse(source, &arena, options)`。返回的 `Parsed` 保留语言和源类型（Script、Module 或 CommonJS），通过 `.ast()` 可以遍历语法树或编码 wire。语法入口仍检查文法、严格形参及控制流上下文。JS 中 `let x; let x;` 这类声明冲突由后续阶段检查。

| 入口 | 结果 |
|---|---|
| `parse`、`parse_with_options` | 在解析过程中完成现有检查，包括 JS 声明冲突，返回 AST 或首个诊断 |
| `syntax::parse_checked` | 诊断与一遍检查相同，但返回 `Parsed`，可直接交给 `semantic::analyze` 建模而无须再次检查 |
| `syntax::parse_recovering` | 源码有错误时也返回语法树，并给出全部诊断，见“错误恢复” |
| `semantic::check(&parsed)` | 返回首个延后的作用域诊断及其 UTF-8 字节偏移 |
| `semantic::analyze(&parsed, AnalyzeOptions::default().with_check(check))` | 生成文件内作用域和名称绑定模型。启用检查后，同一次 AST 遍历也会报告延后的诊断 |

用 `Semantic::name(node)` 查询名称，结果是绑定的编号 `SymbolId`、未绑定，或受 `with` 影响的动态查找；编号相同就是同一个绑定。`Semantic::symbol(id)` 给出绑定的作用域、代表节点和来源：显式声明、函数隐式的 `arguments`，或 Annex B 另建的 var 绑定。`Name::access` 区分读取、写入和又读又写，`Semantic::unresolved()` 列出文件内没有绑定的引用。需要从绑定查询全部声明与引用时，用 `SymbolIndex::new(&model)` 建立索引，`analyze` 本身不建立它。函数中的 `var arguments` 就是隐式绑定本身，除非有同名的形参或函数声明，或者形参中含表达式。非严格 JavaScript 中，块外对块级函数声明的引用解析为 Annex B 另建的 var 绑定（`SymbolKind::HoistedFunction`）；块级函数求值时对它的写入，以及 catch 块中同名 `var` 对 catch 参数的写入，由 `Semantic::implicit_writes()` 列出。类型名与值名分开。静态属性名和标签不计作变量引用。运行 `cargo run --release --locked -p unos --example bench_parse -- --stages` 可分别测量预建树上的各阶段和从源码开始的各条路径，并查看 AST arena 和模型的保留容量。CodSpeed 单独跟踪各阶段指令数。

### 错误恢复

`syntax::parse_recovering(source, &arena, options)` 出错后继续解析。它与 `syntax::parse_checked` 做同样的检查，总是返回 `Parsed` 和全部诊断；没有诊断就表示源码合法。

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

- 无法解析的一项整个丢弃，从下一项继续。一项指语句、`switch` 子句，或 class、接口、类型字面量与枚举的成员。没有占位节点，树中的内容都来自源码，可以照常遍历、编码、输出 ESTree 与建立语义模型。
- 不影响结构的错误只报告，不丢弃语句，例如缺少分号、重复声明、函数外的 `return`、无效的赋值目标、位置不对的修饰符。因此树中可能出现合法源码没有的组合，例如既没有 `catch` 也没有 `finally` 的 `try`。树中没有位置存放的部分（例如第二个 `extends` 子句）不在树中。
- 到源码末尾仍缺少 `}` 时，块、函数体与上述成员列表就在末尾结束，包住它们的 `)`、`]`、`}` 也一样，只报告一次。没有闭合的节点结束于最后一个 token。
- class 声明、接口或枚举缺少 `}`、后面紧跟另一个声明（例如 `export class D`、`interface D`、`import`）时，在它之前结束，两个声明都留在树中，只报告一次。`function`、`var`、`let`、`const` 与 `type` 声明可能只是误写在成员之前的关键字，所以没有 `export` 时只有顶格才算。
- 诊断按位置排序，同一位置只留最先发现的一条。取决于整个文件的错误（例如 Script 顶层的 `await`）每种只报告最早的一处。
- 只在丢弃的部分中声明的名称，在语义模型中是未绑定的。声明可能不全时，解析器自己不报告未声明的导出与私有名称：前者是丢弃过函数之外的语句，后者是丢弃过同一个最外层 class 的成员，或者其中有 class 在下一个声明之前结束；到源码末尾仍缺少 `}` 时两者都不报告。
- 超出实现上限（`NestingTooDeep`、`SourceTooLarge`）时，语法树是空的 `Program`；此前的诊断保留，并加上这一条。
- 源码合法时，用时与 `syntax::parse_checked` 相同；有错误时从头再解析一遍。

### 遍历语法树

`traverse::traverse(&ast, start, &mut visitor)` 从节点 `start`（整棵树传 `ast.root()`）开始，按源码顺序深度优先访问。`Visitor` 的 `enter` 与 `exit` 在进入和离开每个节点时调用，都可以省略：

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

- `enter` 返回 `Action::Proceed` 时访问子节点，`Skip` 跳过子节点，`Stop` 结束遍历。不论返回哪一种，进入过的节点都会离开。
- `Context` 给出语法树、父节点（`parent`）、全部祖先（`ancestors`、`ancestor(n)`）与深度（`depth`）。
- 每个节点恰好访问一次。`{ a }`、`import { a }`、`export { a }` 中的名称在语法树中是一个节点，所以只访问一次，不像 ESTree 那样有两个对象。
- 遍历不递归，很深的语法树不会耗尽线程栈。

### 修改语法树

`traverse::traverse_mut(&mut ast, start, &mut visitor)` 的访问顺序与 `traverse` 相同，`VisitorMut` 的回调还可以修改语法树：

```rust
use bumpalo::Bump;
use unos_parser::ast::{NodeData, NodeId};
use unos_parser::parse;
use unos_parser::traverse::{Action, ContextMut, VisitorMut, traverse_mut};

struct RemoveDebugger;

impl VisitorMut for RemoveDebugger {
  fn enter(&mut self, id: NodeId, data: NodeData, ctx: &mut ContextMut<'_, '_, '_>) -> Action {
    if data == NodeData::DebuggerStatement && ctx.remove().is_err() {
      // `if (a) debugger;` 中的语句不能省略，改为空语句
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

| `ContextMut` 的方法 | 作用 |
|---|---|
| `replace(id)` | 在当前节点的位置换上另一个节点。在 `enter` 中替换后，接着访问新节点的子节点，不再为新节点调用 `enter` |
| `remove()` | 从列表中去掉当前节点，或省略父节点的可选字段 |
| `insert_before(id)`、`insert_after(id)` | 在列表中当前节点的前后插入，多次插入时按调用的顺序排列；不访问插入的节点 |
| `ast_mut()` | 取得 `&mut Ast`，用来新建节点 |

- 这些方法在当前位置不适用时返回 `EditError`，语法树不变：当前节点是遍历的起点、不能省略、不在列表中，或已被删除。
- 给节点包一层时，在 `exit` 中做，或在 `enter` 中返回 `Action::Skip`，否则会反复遇到原来的节点。
- `{ a }`、`import { a }`、`export { a }` 中的名称只换绑定一侧，对外的名称不变：把 `a` 换成 `b` 后分别是 `{ a: b }`、`import { a as b }`、`export { b as a }`。
- 不遍历也可以修改：`Ast` 的 `create_node`、`create_list`、`create_text`、`create_cooked` 新建节点、列表与文本，`create_parameters`、`create_class_body` 新建带 TypeScript 签名部分的参数列表与类体，`replace_data`、`replace_span` 原地改写节点。
- 新节点的 `Span` 用它所取代的源码范围，没有对应的源码时用 `0..0`。
- 不检查改后的树是否合乎语法，例如删去 `var` 声明中唯一的一项。
- 注释不随节点的替换与删除移动，见“把注释附到节点上”。
- 改过的树可以继续遍历与修改，但不能编码 wire，也不能输出 ESTree 或建立语义模型。

### 收集注释

以 `CommentMode::Collect` 解析后，`Ast::comments()` 按源码顺序给出全部注释，`Ast::comments_in(span)` 给出整条都在 `span` 之内的注释。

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

- `kind` 区分四种写法：`Line`（`//`）、`Block`（`/* … */`），以及 JavaScript Script 中的 `HtmlOpen`（`<!--`）与 `HtmlClose`（`-->`）。
- `text` 是注释的内容，不含起始符与 `*/`；`span` 是整条注释的范围。两者都不含行尾的换行。
- 源码开头的 `#!` 行是 hashbang，不算注释。
- 不收集时，注释不占用内存。

### 把注释附到节点上

`CommentMode::Attach` 在收集之外，把每条注释附到一个节点上，由 `Ast::comments_of(id)` 取得，`Ast::has_comments(id)` 只判断有没有。注释的 `position` 是它在节点的之前（`Before`）、之后（`After`）还是之内（`Inside`），`same_line` 表示两者之间没有换行。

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

一条注释在某个节点之内、在它的两个相邻子节点之间时，按以下顺序选择：

1. 与后一个子节点在同一行，附在它之前；
2. 与前一个子节点在同一行，附在它之后；
3. 有后一个子节点，附在它之前；
4. 有前一个子节点，附在它之后；
5. 两边都没有，附在所在的节点之内，例如空文件与空函数体。

- 注释不越过花括号：`function f(a) { /* b */ }` 中的在函数之内，不在 `a` 之后。`)` 之前的注释，前面有子节点时附在它之后：`function f(a /* b */): T {}` 中的在 `a` 之后。
- 附着的对象是 `Ast` 的节点，不是 ESTree 的节点，例如带类型注解的参数是 `AnnotatedBinding`。数组的空位、模板的文本与 JSX 文本没有注释；Fragment 标签中的注释在 Fragment 之内。
- 修改语法树时，注释留在原来的节点上。换掉或删除节点时，用 `Ast::move_comments(from, to)` 移走要保留的注释；`Ast::add_comment(id, comment)` 加入新的注释，由 `Comment::new` 创建；`Ast::remove_comments(id)` 去掉一个节点的全部注释。`Ast::comments()` 始终是源码中的注释，不受影响。
- wire 与 ESTree 输出中没有注释属于哪个节点的信息。

### 保留 token

以 `ParseOptions::with_tokens(true)` 解析后，`Ast::tokens()` 按源码顺序给出全部 token，`Ast::tokens_in(span)` 给出整个都在 `span` 之内的 token；传入节点的 Span，得到的就是这个节点的 token。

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

- 切分由文法决定：`y >> 1` 中的 `>>` 是一个 token，`A<B<C>>` 末尾的是两个。正则、模板的每一段、JSX 文本与带连字符的 JSX 名称也各是一个。
- 最后一个 token 是空的 `TokenKind::Eof`。自动插入的分号没有 token。
- token、注释、空白与 hashbang 合起来恰好铺满源码。错误恢复之后，有词法错误的文本不属于其中任何一种。
- `flags` 表示 token 之前有没有换行（`LINE_BREAK_BEFORE`），以及原文是否需要解码（`CONTAINS_ESCAPE`）：含转义、数字分隔符，或 JSX 中的 `&`。
- `interface`、`type` 等上下文关键字是 `TokenKind::Ident`。JSX 的标签名与属性名是 `TokenKind::JsxIdentifier`，与关键字同形的也是。
- 修改语法树不影响这个列表。[wire](#wire-格式版本-1) 含保留下来的 token，ESTree 输出不含。
- 不保留时，token 不占用内存。

### ESTree 输出

`estree::to_json(&parsed)` 把 `syntax::parse` 或 `syntax::parse_checked` 的结果写成 [ESTree](https://github.com/estree/estree) 的 JSON，根是 `Program`。在 JavaScript 中，`js/estree.mjs` 的 `toEstree(bytes, source, { language, sourceType })` 由 wire 数据直接创建相同形状的对象，其中 `language` 是 `"js"`、`"jsx"`、`"ts"`、`"tsx"` 或 `"dts"`（声明文件），`sourceType` 是 `"script"`、`"module"` 或 `"commonjs"`。ESTree 没有 CommonJS，`Program` 的 `sourceType` 此时为 `"script"`。

支持上述全部语言与提案。JSX 与 TypeScript 节点的形状按 [TypeScript-ESTree](https://typescript-eslint.io/packages/typescript-estree/)。输出遵循以下约定：

- `start`、`end` 是源码字符串中的 UTF-16 偏移；不输出 `loc` 与 `range`。
- 括号输出为 `ParenthesizedExpression`。赋值目标外层的括号除外：ESTree 的 Pattern 不含该节点，`(a) = 1` 的 `left` 是 `Identifier`。类型外层的括号输出为 `TSParenthesizedType`。
- TypeScript 中的共用节点另有 TypeScript-ESTree 的字段，例如 `Identifier` 的 `optional` 与 `typeAnnotation`；JavaScript 与 JSX 没有这些字段。TypeScript-ESTree 中为 `undefined` 的字段写成 `null`，已弃用的别名字段不输出。
- `Program` 不含注释。以 `CommentMode::Collect` 或 `CommentMode::Attach` 解析后，注释由 `estree::comments_to_json(ast)` 或 `js/estree.mjs` 的 `toComments(bytes, source)` 单独输出为 `{ type, value, start, end }` 的列表，`type` 为 `"Line"` 或 `"Block"`，HTML 风格的注释也是 `"Line"`。
- `Program` 也不含诊断。`js/estree.mjs` 的 `toDiagnostics(bytes, source)` 把 `Recovered::to_wire_bytes()` 中的诊断输出为 `{ message, start, end }` 的列表。诊断的范围是所在位置的 token，在源码末尾时为空。
- JSON 表示不了的值：正则与 BigInt 的 `value` 为 `null`，内容见 `regex` 与 `bigint`；超出双精度范围的数写成 `1e400`；孤立代理项写成 `\ud800` 形式的转义。`toEstree` 直接给出 `RegExp`（引擎不支持时为 `null`）、`bigint` 与 `Infinity`。

### npm 包

`js/` 是 npm 包 `unos`。它尚未发布，需要在仓库中构建，原生插件只适用于当前平台：

```sh
rustup target add wasm32-unknown-unknown
cargo run --release --locked -p unos --example build_npm
```

在 Node.js 22.12 及以上版本中使用原生插件，加载不了时改用 WebAssembly；在浏览器等环境中，导入时下载 `unos.wasm`。两者的结果相同。

```js
import { parse } from "unos";

const file = parse("const a: number = ;", { path: "src/a.ts" });
file.program; // ESTree 的 Program，不含无法解析的语句
file.comments; // 全部注释，按源码顺序
file.diagnostics;
// [{ severity: "error", message: "expected expression", path: "src/a.ts", start: 18, end: 19 }]
```

`parse(source, options)` 只在调用方式错误或内存不足时抛出异常，源码中的错误都列在 `diagnostics` 中。位置是 UTF-16 偏移。类型见 `js/index.d.ts` 与 `js/nodes.d.ts`：每种节点有自己的类型，子节点的类型统一是 `Node`，判断 `type` 之后收窄。选项如下：

| 选项 | 默认值 | 取值 |
|---|---|---|
| `path` | 无 | 写入诊断，并由扩展名决定 `lang` 与 `sourceType` |
| `lang` | 由 `path` 决定，否则 `"js"` | `"js"`、`"jsx"`、`"ts"`、`"tsx"` 或 `"dts"` |
| `sourceType` | `.cjs` 与 `.cts` 为 `"commonjs"`，否则 `"module"` | `"script"`、`"module"` 或 `"commonjs"` |
| `proposals` | `[]` | JavaScript 中接受的提案，名称同 Test262：`"decorators"`、`"explicit-resource-management"`、`"source-phase-imports"`、`"import-defer"` |
| `tokens` | `false` | 是否保留 token，供 `file.tokens` 读取 |

API 是 Yuku 的子集，除下文各节所列之外有两处不同：需要作用域的错误（如重复声明）总是报告，所以没有 `semanticErrors` 选项；多了 `proposals`，因为 JavaScript 默认以 ES2026 为准。嵌套上限不能调整。

`walk(node, visitors)` 按源码顺序访问一个节点及其下的全部节点，可以边访问边修改：

```js
import { parse, walk } from "unos";

const { program } = parse("debugger; old(a);");
walk(program, {
  // 按节点种类；函数在访问子节点之前调用，`{ enter, leave }` 可以分别指定
  DebuggerStatement: (node, ctx) => ctx.remove(),
  Identifier(node) {
    if (node.name === "old") node.name = "fresh";
  },
  Function: { leave(node, ctx) {} }, // 别名，代表多种节点
  enter(node, ctx) {}, // 每个节点
});
```

- 第二个参数可以是列表，各个访问者在一遍中完成：按次序进入，按相反的次序离开。
- 别名有 `Expression`、`Statement`、`Declaration`、`ModuleDeclaration`、`Function`、`Class`、`Method`、`Loop`、`Pattern`、`JSX` 与 `TSType`。
- `ctx.parent`、`ctx.key`、`ctx.index` 与 `ctx.ancestors()` 给出位置。
- `ctx.skip()` 不访问子节点，`ctx.stop()` 结束遍历。
- `ctx.replace(node)` 换掉当前节点，在列表中可以换成多个；`ctx.remove()` 删除它；`ctx.insertBefore(node)` 与 `ctx.insertAfter(node)` 在列表中插入。插在后面的与换上的节点接着访问，所以把节点包一层时要同时调用 `ctx.skip()`，否则会一直包下去。
- `CHILD_KEYS` 列出每种节点中存放子节点的字段。

`walk` 的用法同 Yuku，以下几处不同：模板的文本与表达式按源码顺序交替访问；删除不能为 `null` 的字段，或单独增删模板的一部分时，抛出 `TypeError` 而不是留下不合法的树；在 `leave` 中调用 `skip` 没有作用，不影响下一个节点；访问函数直接在所在的列表中增删其他节点时，不会漏掉节点，也不会重复访问。

`b` 新建节点，每种节点一个函数，可以与 `walk` 的修改配合使用：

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

- 没写的字段是 `null`、`false` 或新的空列表，位置是 0。不能这样省略的字段必须写出，包括区分两种形状的字段，例如 `MemberExpression` 的 `computed`；漏写时抛出 `TypeError`。
- 只在 TypeScript 中输出的字段不自动加上，可以自己写。
- `Literal` 只需要写 `value`，`raw`、`bigint` 与 `regex` 由它得出。负数、`NaN` 与 `Infinity` 不是字面量，会抛出 `TypeError`。

`b` 的用法同 Yuku，以下几处不同：箭头函数的 `expression` 按 `body` 得出，`TSModuleDeclaration` 的 `global` 按 `kind` 得出；函数的 `body` 必须写出；`Literal` 总有 `raw`；漏写必填的字段时，运行时也会报错；值为 `undefined` 的字段视为没写；用 `{ ...node }` 换成另一种节点时，`type` 总是所调用的种类。

`tokens: true` 保留全部 token，不含注释与自动插入的分号。`file.tokens` 以序号表示 token，不为每个 token 创建对象：

```js
import { parse, TokenKind } from "unos";

const { program, tokens } = parse("let f = (a) => a;", { tokens: true });
for (let i = 0; i < tokens.length; i++) {
  if (tokens.kind(i) === TokenKind.Arrow) tokens.text(i); // "=>"
}
tokens.range(program.body[0]); // [0, 9]：这个节点的 token 从第 0 个到第 9 个之前
```

- `kind`、`text`、`start` 与 `end` 给出种类、原文与位置。
- `isKeyword`、`isReserved`、`isIdentifierLike`、`isBinaryOperator` 等给出种类的分类，`precedence` 给出作为运算符的优先级。分类只看 token 本身，不看它在文法中的作用：用作变量名的 `async` 也是关键字。
- `newlineBefore` 表示之前有换行，`escaped` 表示原文需要解码才能得到值，`invalidEscape` 与 `loneSurrogate` 表示值中有无效的转义或孤立的代理项。
- `range(node)` 给出节点的 token；`before`、`after` 与 `at` 按位置查找，没有时为 `-1`。
- 没有用 `tokens: true` 解析时，读取 `file.tokens` 会抛出异常。修改语法树不影响这个列表。

token 的用法同 Yuku，以下几处不同：JSX 结束标签的 `</` 是一个 `LessThanSlash`，与 tsc 一致，Yuku 是 `<` 与 `/` 两个；含转义的关键字（如 `\u0061sync`）是 `Identifier`，因为 ECMA-262 规定关键字不能含转义；含数字分隔符的数字与含 `&` 的 JSX 文本和属性值也算 `escaped`；没有 `TokenKind.Invalid`，列表中不会出现这种 token。

## 运行示例和测试

需要通过 rustup 安装 Rust，并安装 Node.js 26，确保 `PATH` 中存在 `node`。`rust-toolchain.toml` 将 Rust 固定为 1.100.0，并包含 rustfmt、Clippy、rust-src 和 rust-analyzer，用于格式化、静态检查和编辑器支持。JavaScript 读取器以及调用该读取器的 Rust 测试都依赖 Node.js。在仓库根目录运行：

```sh
cargo run --locked -p unos
node js/read.mjs
```

运行 `cargo run --locked -p unos --example ts_interface` 可查看 `interface Person { name: string }` 的 AST。TypeScript 模式可解析带属性、方法、调用、构造、索引与访问器签名的接口。成员用分号、逗号或换行分隔。与 TypeScript 一致，`interface` 只有在同一行紧跟标识符时才开始声明。缺少类型时报告 `ExpectedType`。

`crates/unos/src/main.rs` 中的示例解析一小段源码，打印 Rust AST，并写入 `out/ast.bin` 和 `out/source.js`。`node js/read.mjs` 读取这两个文件，打印相同的树结构。

用 `cargo test --workspace --locked` 运行整个 workspace 的测试，包括文档测试。也可以在 macOS 上用 `brew install cargo-nextest` 安装 nextest，然后运行：

```sh
cargo nextest run --workspace --locked --no-tests fail
cargo nextest run --workspace --locked --no-tests fail -E 'test(tests::expressions::)'
cargo nextest run --workspace --locked --no-tests fail -E 'test(tests::strings::)'
cargo nextest run --workspace --locked --no-tests fail -E 'test(parser::lexer::tests::)'
```

Nextest 不运行文档测试，需另行执行 `cargo test --workspace --doc --locked`。安装 Bacon 后，`bacon run` 运行演示程序，`bacon test` 调用仓库配置的 nextest 任务，在编辑时自动重跑 workspace 测试。修改热路径前后运行 `cargo run --release --locked -p unos --example bench_parse`，它在固定输入上报告解析耗时、wire 编码耗时和 arena 用量。`cargo run --release --locked -p unos --example bench_ci -- --base HEAD --format commit` 只用确定性指标（Callgrind 指令数和 arena 字节数）对比工作区与基线提交，需要 Valgrind，输出可直接写进提交说明。`cargo run --release --locked -p unos --example yuku_compare` 与固定提交的 Yuku 对比：同一份真实代码，两边从源码分别跑到语法树、检查、模型，比较指令数与保留的内存；wire 编码，以及在 JavaScript 中由编码结果生成 ESTree 对象，分别另计；测量前先核对两边生成的树完全相同。需要 Valgrind、Zig 0.17.0、Node.js 22.12 或更高版本，以及 `target/yuku` 检出（不存在时打印获取命令），`--zig` 指定 Zig 路径，`--timing` 另给出仅供参考的耗时。`cargo run --release --locked -p unos --example test262` 用 JavaScript 模式跑 `target/test262` 下固定提交的 Test262（不存在时打印获取命令），按目录、feature、模式和失败原因汇总通过率；`--filter <目录前缀>` 缩小范围，`--list-failures` 列出未通过用例。`--proposals <feature 列表>`（逗号分隔的 Test262 feature 名，或 `all`）开启这些提案，只计用到它们的用例，与 ES2026 通过率分开报告。解析 panic 或超时时以非零状态退出；加 `--require-all` 后，计入的用例未全部通过或检出不是固定提交时也以非零状态退出，CI 的 `test262` job 用它对一遍检查和 `--staged` 两条管线守住 100%。`cargo run --release --locked -p unos --example rule_coverage` 统计 ECMA-262 每个产生式和每条早期错误有没有带出处的本地测试，并与 Test262 用例的 `esid` 交叉对照；规范页面用 `curl` 下载到 `target/ecma262-2026` 缓存，不进入仓库。`--filter <节号>` 缩小范围，`--list-uncovered` 列出缺少精确标签的单元；测试注释引用了不存在的节号或越界的条目时以非零状态退出。`cargo run --release --locked -p unos --example ts_rule_coverage` 按同样的方式统计 `target/typescript` 检出中的语法类诊断与语法节点，TypeScript、JSX/TSX、声明文件分开报告；`--filter <诊断码、节点种类或函数名>` 缩小范围。`cargo run --release --locked -p unos --example estree_snapshots` 逐字段比较 ESTree 输出与 `target/parser-test-suite` 中固定提交的快照（不存在时打印获取命令），按首个不一致的字段汇总；加 `--js` 改为核对 `js/estree.mjs`，并检查 `walk` 按源码顺序恰好访问每个节点一次，`b` 重建的节点与原来的相同。

## 开发检查和 CI

在仓库根目录执行以下检查：

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
```

GitHub Actions CI 在面向 `main` 的 PR、向 `main` 的推送和手动触发时运行。它使用 Node.js 26，在 Linux 和 Windows 上运行 workspace 测试，包括 Rust/JavaScript wire 验证；另有一项在两个系统上构建 npm 包，核对原生插件与 WebAssembly 的结果一致，并在 Linux 上检查 TypeScript 类型，再用 Chrome 加载浏览器入口，核对结果与 Node.js 相同。`npm_consistency` 示例再用 Test262、TypeScript 官方用例与真实项目的源码把两者与 Rust 比较：wire 数据必须逐字节相同，`parse` 返回的语法树、注释与诊断必须与 Rust 的相同。还会检查格式、将 Clippy 和 rustdoc 警告视为错误，依次运行 demo、JavaScript 读取器和 TypeScript 接口示例，并运行固定提交的 Test262 与 TypeScript 官方用例、统计规则覆盖，再把 Rust 与 JavaScript 两端的 ESTree 输出与固定提交的快照比较；适用用例未全部通过、有规则未覆盖或有快照不一致即失败。另有一项运行 `real_projects` 示例：9 个开源项目固定提交的指定目录中，除名单列出的确有语法错误的文件外，源文件必须全部接受。`fuzz` 示例以固定的种子变异 Test262 与 TypeScript 官方用例，在全部语言模式下解析，有 panic、耗尽线程栈、超时或各入口结果不一致即失败；用法与检查项见该示例的模块注释。工作流缓存 Cargo 构建结果，并取消同一分支上已被新运行取代的任务。目前没有配置自动发布。另有 CodSpeed 工作流，触发条件相同，以 simulation 模式（Valgrind 指令计数）按 workload 分别测量解析与 wire 编码；历史记录和 PR 评论由 CodSpeed 提供。

## 当前支持的语法

| 范围       | 已支持的子集                                                                                            |
|------------|---------------------------------------------------------------------------------------------------------|
| Program    | 空程序、顶层语句和具名 `function` 声明                                                                  |
| TypeScript 接口 | 任何语句列表中的具名接口（顶层、函数体、块、`case` 子句、`static {}` 块与命名空间体），可以有类型参数和`extends` 列表（`extends A.B<C>, D`；名称之外的左值表达式如 `f()`、`a?.b` 只有 tsc 的普通诊断 TS2499，接受）。成员与对象类型共用：属性（标识符、字符串、数字、私有或计算属性名；可带 `?`、`readonly`，类型注解可省略）、方法签名 `m?<T>(a): R`、调用签名 `(a): R`、构造签名 `new (a): R`、索引签名 `[k: string]: T` 与 `get`/`set` 访问器签名（可带 tsc 没有诊断的 `public`、`protected`、`private`、`static`、`override`），用 `;`、`,` 或换行分隔。语法检查依据 tsc 的 `checkGrammar*`：不合法的修饰符（`InvalidTypeMemberModifier`，例如属性上 `readonly` 以外的，TS1070/TS1071/TS1024/TS1030）、索引签名参数（`InvalidIndexSignatureParameter`、`InvalidIndexSignatureParameterType`；`K` 这类取决于类型信息的键类型一律接受）、初始值（TS1246/TS1247）、动态计算属性名（TS1169/TS1170）、`[k in K]` 成员（TS7061）以及 `extends`/`implements` 子句（TS1172/TS1176/TS1097/TS1009）。接口作 `if` 或循环的体时报 `DeclarationInStatementPosition`（TS1156）。 |
| TypeScript 声明 | 类型别名 `type A = T;`（右侧的 `intrinsic` 是关键字类型）；枚举与 `const enum`（成员名可以是标识符、保留字、字符串、数字、计算名称或私有名称，后者只有 tsc 的普通诊断 TS18024，初始值可省略；缺少分隔符报 `EnumMemberSeparator`，tsc TS1357）；模块声明 `namespace A.B {}`、`module M {}`、`module "m" {}` 与 `global {}`，体中可以有 `import`、`export` 与嵌套声明。`declare` 可以修饰 `var`、`let`、`const`、`function`、`class`、`abstract class`、`enum`、`const enum`、`type`、`interface` 与模块声明；这些声明与 ambient 模块的体是 ambient 上下文，按 tsc 的语法检查：其中的函数没有函数体（有函数体报 `ImplementationInAmbientContext`，TS1183），不能是 `async` 或 generator（TS1040、TS1221）；其他语句报 `StatementInAmbientContext`（TS1036）；嵌套的 `declare` 报 `DeclareInAmbientContext`（TS1038）；只有无类型注解的 `const` 可以用字面量或 `E.A`、`E['A']` 形式的枚举成员引用初始化（是否真是枚举取决于类型，不检查；`AmbientInitializer` TS1039、`AmbientConstInitializer` TS1254）；拒绝 `using` 与 `!`；严格模式的保留词可以作声明名；剩余参数之后可以有尾逗号，其他位置报 `RestElementTrailingComma`（TS1013）。class 中的 `declare` 字段同样在 ambient 上下文中。语句开头的其他修饰符组合按 tsc 的 `scanStartOfDeclaration` 与 `checkGrammarModifiers` 处理：重复或顺序不对的修饰符、修饰 class 以外声明的 `abstract`、修饰 import 的 `declare`，以及可访问性修饰符、`static`、`readonly`、`accessor` 报 `InvalidModifier`，`export =`、`export default` 或 export 列表之前的修饰符报 `ExportWithModifiers`（TS1120、TS1193）；tsc 按表达式语句解析时，`module {}`、`namespace {}` 与 `type void = I` 报 `InvalidDeclarationName`（TS1437、TS2457），单独的 `declare` 不报错、语句就此结束，例如 `declare foo;`。顶层与命名空间体之外的 `declare` 报 `ModifierNotAllowedHere`（TS1184），命名空间报 `NamespaceNotAtTopLevel`（TS1234、TS1235）；ambient 上下文之外以字符串命名的模块报 `QuotedModuleName`（TS1035）；`export` 修饰字符串命名的模块或 `global` 报 `ExportOnAmbientModule`（TS2668）。ambient 的 `module "m"` 可以带 import attributes，如 `declare module "*.css" with { type: "css" }`：按对象类型解析，成员只能是必填、不带 `readonly` 的属性，以标识符或 `resolution-mode` 以外的字符串命名，类型是字符串字面量（`ModuleAttributesMember` TS1552、`MissingModuleAttributeType` TS1553、`InvalidModuleAttributeName` TS1554、`ModuleAttributeTypeNotString` TS1555、`OptionalModuleAttribute` TS1556、`ResolutionModeModuleAttribute` TS1557、`ReadonlyModuleAttribute` TS1558）；模块名须含 `*`，模块增强除外（`ModuleAttributesWithoutPattern`，TS1550）；不论有没有 attributes，模块增强以外的模块名最多含一个 `*`（`MultipleModuleWildcards`，TS5061）。语义模型中命名空间的体是 var 作用域（`ScopeKind::Namespace`）。类型别名可以有类型参数。类型别名、枚举、接口与 `abstract class` 可以出现在任何语句列表中；枚举还可以作 `if` 或循环的体，那里的类型别名、接口与 `abstract class` 报 `DeclarationInStatementPosition`（TS1156），`declare` 与命名空间同块中一样拒绝。 |
| TypeScript 声明文件 | `Language::TypeScriptDeclaration` 解析 `.d.ts`、`.d.mts`、`.d.cts`，由调用方按扩展名选择。整个文件是 ambient 上下文，规则同 `declare` 的声明；顶层只能有声明（`StatementInAmbientContext`，TS1036），变量、函数、class、枚举与模块声明须带 `declare` 或 `export`（`MissingDeclareModifier`，TS1046），`export =` 与 `export default` 的表达式须是标识符或限定名（`AmbientExportExpression`，TS2714）。支持 `export as namespace N;`（`NamespaceExportDeclaration`），文件须是模块。文件是否为模块只看其中的 import、export 与 `import.meta`，`SourceType` 不起作用；`await` 总可以作名称。 |
| TypeScript 类型 | 关键字类型（`any`、`unknown`、`string`、`number`、`bigint`、`symbol`、`boolean`、`undefined`、`never`、`object`、`void`）、`this`、字面量（含 `null`、`-1`、`-1n` 和无替换的模板字面量）、带类型实参的类型引用和限定名（`A.B<C>`）、数组、元组（命名、可选和剩余元素，顺序错误报告 `RequiredElementAfterOptional`、`TupleElementAfterRest`）、联合、交叉（可带前导运算符）、括号、成员与接口相同的对象类型 `{ … }`、函数与构造类型、条件类型与 `infer`、`keyof`、`unique symbol`、`readonly`、索引访问 `T[K]`、映射类型、`typeof`、`import()`、带替换的模板字面量类型，以及类型谓词（`x is T`、`asserts x`）。语法检查依据 tsc：联合或交叉中未加括号的函数类型（`UnparenthesizedFunctionType`，TS1385–TS1388）、条件类型 `extends` 之外的 `infer`（`InferOutsideConditionalExtends`，TS1338）、数组与元组之外的 `readonly`（`InvalidReadonlyType`，TS1354）、位置不当的 `unique symbol`（`MisplacedUniqueSymbol`，TS1330–TS1335）、映射类型中的其他成员（`MappedTypeMember`，TS7061），以及 JSDoc 类型 `*`、`?T`、`!T`（`JsDocType`，TS8020、TS17020）都是语法错误。 |
| 函数       | 标识符参数、带默认值的参数（`a = 1`）、解构参数、尾逗号和最后的 rest 参数（`...rest`）；函数体内的语句和 `return` 语句。函数表达式（`function () {}`、`async function f() {}`）与箭头函数（`a => a`、`(a, b) => { … }`、`async x => x`、`async (a) => a`）按 ES2026 的 cover grammar 解析：箭头参数先按括号表达式或 `async (…)` 调用读入，遇到 `=>` 后再改作参数。箭头参数同样可以带默认值、使用模式或以 rest 结尾；cover 按 ArrowFormalParameters 检查，所以 `(a + b) => c` 报告 `InvalidArrowParameter`。JavaScript 中箭头函数、方法和参数列表不简单的函数的参数总是不能重名（`DuplicateParameter`），参数列表不简单的函数体内不能有 `"use strict"` 指令（`UseStrictWithNonSimpleParameters`，tsc 的 TS1347）。箭头参数与 `=>` 之间不能换行（`LineTerminatorBeforeArrow`，tsc 的 TS1200）。函数声明（含 `async function`、`function*`、`async function*`）可以出现在任何语句列表中：顶层、函数体、块、`case` 子句和 `static {}` 块。名称按外层上下文校验，async 函数的参数和函数体在 await 上下文中解析。async 函数与 async 方法的参数，以及 await 上下文中箭头函数的参数，不能含 `await` 表达式；`async (…) =>` 的头部按 await 上下文重新解析，其中任何 `await`（包括嵌套箭头参数中作名称的 `await`）同样报告 `AwaitInParameters`；TypeScript 与 tsc 一致，允许嵌套的非 async 箭头函数以 `await` 作参数名，如 `async (a = (b, await) => 1) => 1`。generator（`function* g() {}`、`async function* g() {}` 及对应的表达式）的参数和函数体在 yield 上下文中解析，其中 `yield`、`yield expression`、`yield* expression` 是赋值表达式：操作数必须在同一行开始，没有操作数时 `yield` 单独成立（`yield)`、`yield;`）。generator 表达式的名称按 yield 上下文校验，声明的名称按外层上下文校验。generator 的参数，以及 generator 内箭头函数的参数，不能含 `yield` 表达式（`YieldInParameters`，tsc 的 TS2523）。TypeScript 模式下，函数、方法和带括号的箭头函数的参数可以带类型注解、`?` 和 `this` 参数，也都可以带返回类型。与 tsc 一致，`a ? (b): T => c : d` 只有在函数体之后还有 `:` 时才按带返回类型的箭头函数解析；这类箭头可以互相嵌套；类型或函数体超出嵌套上限而无法确定时，报 `NestingTooDeep`。可选参数之后的必选参数（`RequiredElementAfterOptional`，tsc TS1016）、带默认值的可选参数（`OptionalParameterInitializer`，tsc TS1015）和可选的剩余参数（`OptionalRestElement`，tsc TS1047）是语法错误。函数声明、函数表达式与方法可以有类型参数 `<const T extends U = V>`，按 tsc 的 `parseTypeParameters` 解析；接口与类型别名的类型参数可以用变型修饰符 `in`、`out`，不能用 `const`。空列表报 `EmptyTypeParameterList`（tsc TS1098）；tsc `checkGrammarModifiers` 拒绝的修饰符（接口、类型别名上的 `const`，函数上的 `in`、`out`，重复的修饰符，`out in`，以及其他修饰符）报 `InvalidTypeParameterModifier`（TS1273、TS1274、TS1277、TS1030、TS1029）；constructor 与访问器的类型参数报 `TypeParametersNotAllowed`（TS1092、TS1094）。函数声明可以有以分号代替函数体的重载签名（generator 报 `GeneratorOverload`，TS1222）；缺少实现是 checker 的普通诊断。任何函数的参数都可以带 `public`、`protected`、`private`、`readonly`、`override` 修饰符，因为 tsc 对 constructor 之外的参数属性报普通诊断（TS2369）；其他修饰符与错误的顺序报 `InvalidModifier`，`this`、绑定模式与剩余参数上的修饰符报 `InvalidParameterModifier`（TS1433、TS1187、TS1317）。泛型箭头函数 `<T>(a: T): T => a`、`async <T>(a) => a` 与 tsc 的 `parseParenthesizedArrowFunctionExpression` 一样试探：`<` 之后是名称或 `const` 时读取类型参数、参数与可选的返回类型，之后是 `=>` 才成立，否则回退为尖括号类型断言；失败的位置会被记下，参数默认值与函数体中嵌套的试探不会指数级回溯。`?` 分支中带返回类型的泛型箭头函数同样要求函数体之后还有 `:`；TSX 中的形式没有歧义，不受此限。箭头函数的参数可以带参数属性修饰符，如 `(public a) => a`：constructor 之外的 TS2369 在 tsc 中是普通诊断。 |
| 语句       | `var`、`let`、`const` 支持一个或多个逗号分隔的标识符或绑定模式，各项的初始值可省略，`const` 除外（`MissingConstInitializer`），`for` 头部之外的模式也除外（`MissingDestructuringInitializer`，tsc 的 TS1182）；`let`、`const` 不能绑定名称 `let`（`LetInLexicalBinding`）。JavaScript 模式下，`let`、`const`、块或 `case` 子句中的函数声明，以及 Module 顶层函数声明的名称不能在同一作用域再次声明，包括从内层块提升上来的 `var` 和函数参数（`Redeclaration`）；Script 顶层、函数体和 `static {}` 块中的函数声明按 `var` 处理。非严格代码中，块内只由普通函数声明绑定的同名声明不报错（Annex B.3.2.4）；TypeScript 模式接受这些输入，因为 tsc 由 binder 的符号表报告它们，不属于语法错误。表达式语句、空语句 `;` 和块语句 `{ … }`，块可以嵌套；`if`/`else`、`while`、`do`–`while`；带 `case`、`default` 子句的 `switch`，全部子句共用一个块作用域，第二个 `default` 报告 `DuplicateDefaultClause`（tsc 的 TS1113）；`try` 后接 `catch`、`finally` 或二者，`catch` 的绑定为标识符、绑定模式或省略（`catch {}`），两者都缺时报告 `MissingCatchOrFinally`（tsc 的 TS1472），catch 块直接声明的 `let`、`const` 与参数同名时两种模式都报告 `Redeclaration`（tsc 的 TS2492），catch 块中（含内层块与 `for` 头部）的 `var` 可以与标识符形式的参数同名（Annex B.3.4，不限严格性）；非严格 JavaScript Script 中的 `with (object) statement`，严格代码（JavaScript Module 和全部 TypeScript）报告 `WithInStrictMode`（tsc 的 TS1101）；各部分均可省略的 `for (init; test; update)`，以及 `for (left in right)`、`for (left of right)`：头部的 `let`、`const` 有自己的块作用域，for-in 与 for-of 的头部只能声明一个 `var`、`let` 或 `const` 绑定（`ForInOfMultipleDeclarations`，tsc 的 TS1091、TS1188），且不能带初始化（`ForInOfInitializer`，tsc 的 TS1189、TS1190；非严格 JavaScript 中 for-in 头部的 `var 标识符 = 初始值` 按 Annex B.3.5 接受），for-of 的左侧不能以 `let` 开头（`ForOfLeftStartsWithLet`），也不能是 `async`（`ForOfLeftIsAsync`，tsc 的 TS1106）；JavaScript 中左侧的表达式必须是赋值目标，TypeScript 接受任意表达式，因为 tsc 的 TS2406 来自 checker；`throw expression;`；`debugger;`；循环或 `switch` 内不带标签的 `break;`，以及循环内不带标签的 `continue;`；标签语句 `label: statement`（可以成串，如 `a: b: while (x) …`）以及带标签的 `break label;`、`continue label;`。函数体支持 `return;` 和 `return expression;`。`if`、`while`、`do`、`for`、`with` 的子句必须是语句：两种模式下子句为 `const`、`class` 或 `let [` 都是语法错误，JavaScript 中的 `function`、`async function` 和 TypeScript 中的 `let` 声明（tsc 的 TS1156）同样如此；例外是非严格 JavaScript 中 `if` 子句里的普通函数声明（Annex B.3.3），它如同独占一个块，名称不与外层声明冲突。循环和 `switch` 之外不带标签的 `break`、循环之外不带标签的 `continue` 分别报告 `BreakOutsideIteration`、`ContinueOutsideIteration`，跨越函数边界时同样如此。同一函数内，标签不能与外层标签同名（`DuplicateLabel`，按解码后的名称比较）；`break label` 的标签必须标记外层语句（`UndefinedBreakTarget`），`continue label` 的标签必须直接或经过一串标签标记外层循环（`UndefinedContinueTarget`）。JavaScript 严格代码中、循环体、`with` 的体和 `if` 子句中的带标签函数声明是语法错误，带标签的 generator、async 函数、class 和词法声明总是语法错误；非严格代码语句列表中的带标签普通函数声明按 Annex B.3.1 接受，名称按所在列表声明，与直接出现的函数声明相同。TypeScript 模式按 binder 的 `checkStrictModeLabeledStatement`，对标记声明或 `var` 语句的标签报告 `LabelNotAllowedHere`（tsc 的 TS1344），JavaScript 接受这类 `var` 语句。语句末尾的分号可按自动分号插入省略。非严格 JavaScript Script 或函数体的序言指令中出现严格模式指令 `"use strict"` 时，其后的代码按严格模式解析；函数体中的指令还会按严格规则追溯校验之前解析的函数名和参数（严格模式保留字、`eval`/`arguments` 绑定、参数重名）。其他指令，以及严格代码中的指令，按普通表达式语句解析。`for await (left of right)` 可以出现在 async 函数体与 Module 顶层，只有 of 形式（`ForAwaitWithoutOf`），左侧可以是 `async`。`using`、`await using` 声明（提案 explicit-resource-management，JavaScript 须开启提案开关）可以出现在语句列表、`for` 与 for-of 头部，作用域规则同 `const`：只能绑定标识符（`UsingBindingPattern`，tsc 的 TS1492），除 for-of 头部外必须有初始值（`MissingUsingInitializer`，tsc 的 TS1155），不能直接出现在 `case`、`default` 子句（`UsingInCaseClause`，tsc 的 TS1547、TS1548）或 for-in 头部（`UsingInForIn`，tsc 的 TS1493、TS1494）；JavaScript Script 的顶层不能有 `using`（`UsingAtScriptTopLevel`），tsc 没有相应诊断，TypeScript 接受；`await using` 只在 async 函数体与 Module 顶层。TypeScript 与 tsc 一致，在任何上下文中都把 `await using` 按声明解析，再做语法检查：非 async 函数或箭头函数中、命名空间与模块声明的体中报 `AwaitUsingOutsideAsyncFunction`（tsc 的 TS2852）；TypeScript Script 顶层只在文件是模块时接受（顶层有 import、export 声明、`import x = require(…)` 或 `export =`，或任意位置有 `import.meta`），否则报 `AwaitUsingAtScriptTopLevel`（tsc 的 TS2853）。`await using [a] = …` 不是声明，而是对 `await` 表达式赋值，两种模式都拒绝。`for await` 与 `await` 表达式在 TypeScript 中同样按 tsc 的规则处理（见“一元表达式”一行）：非 async 函数中、命名空间与模块声明的体中报 `ForAwaitOutsideAsyncFunction`（tsc 的 TS1103），Script 顶层只在文件是模块时接受，否则报 `ForAwaitAtScriptTopLevel`（TS1431）。TypeScript 模式下，函数声明（含 generator 与 async 函数）可以作 `if` 或循环的体，与 tsc 一致，名称属于外层作用域。TypeScript 模式下，变量可以带类型注解和 `let x!: T`（没有注解或带初始值时报 `InvalidDefiniteAssignment`），for-in 与 for-of 头部除外（`ForInOfTypeAnnotation`，tsc TS2404、TS2483）；`catch` 参数的注解明显不是 `any` 或 `unknown` 时报 `CatchTypeAnnotation`（tsc TS1196），`catch (e: Error)` 这样的类型引用取决于类型信息，接受。 |
| 基本表达式 | 标识符、字符串、数字、`null`、`true`、`false`、`this`、括号表达式、数组和对象字面量，以及 class 表达式 |
| 数组与对象字面量 | 数组字面量可含空位和展开元素（`[a, , ...b]`）；对象字面量支持标识符、字符串、数字和计算属性名，简写属性、展开属性、方法、`async` 方法和 `get`/`set` 访问器。访问器没有参数或恰好一个非 rest 参数（`InvalidAccessorParameters`，tsc 的 TS1054、TS1049、TS1053）。第二个 `__proto__: value` 报告 `DuplicateProto`，字面量改作赋值模式时除外。带初始值的简写（`{ a = 1 }`）只能作为模式的一部分，否则报告 `CoverInitializedName`。TypeScript 模式按 tsc 的 `checkGrammarObjectLiteralExpression`：静态名称相同的属性（按数值规范化比较，`1` 与 `1.0` 相同）报告 `DuplicateObjectProperty`（TS1117）、`DuplicateObjectMethod`（TS2300）、`DuplicateObjectAccessor`（TS1118）或 `ObjectPropertyAndAccessor`（TS1119）。支持 generator 方法 `*m() {}` 与 `async *m() {}`；TypeScript 中方法可以有类型参数。 |
| class | class 声明（任何语句列表中，类名是词法声明，JavaScript 模式参与 `Redeclaration` 检查）与 class 表达式，可带 `extends LeftHandSideExpression`；整个 class（含类名与 `extends` 子句）是严格模式代码。类体支持 `;`、方法、`get`/`set` 访问器、`async` 与 generator 方法、`constructor`、`static` 成员、标识符/字符串/数字/计算属性名，以及带或不带初始值的字段；字段以 `;`、`}` 或换行结束。`static`、`get`、`set`、`async` 之后能开始成员名时才是修饰符，否则就是成员名。JavaScript 模式按 ES2026 §15.7.1 报告 `DuplicateConstructor`、`InvalidConstructor`（getter、setter、generator 或 async 形式的 constructor）、`ClassFieldNamedConstructor`、`StaticPrototype`，以及字段初始值中（含其中的箭头函数）引用 `arguments` 的 `ArgumentsInClassInitializer`。TypeScript 模式只报告 tsc 的语法类诊断：带 `async`、`static` 修饰符的 constructor（TS1089）与名为 `constructor` 的字段（TS18006）；重复 constructor、static `prototype` 成员与初始值中的 `arguments` 是 checker 的普通诊断，接受。`super.x`、`super[x]` 可以出现在对象与 class 的方法、字段初始值及其中的箭头函数里，`super(…)` 只能出现在派生类的 constructor 中；JavaScript 模式在其他位置分别报告 `SuperPropertyNotAllowed`、`SuperCallNotAllowed`（ES2026 §15.2.1、§15.7.1、§13.2.5.1、§16.1.1），TypeScript 模式接受（tsc 由 checker 报告）。两种模式下 `super` 之后不是实参或成员访问都报告 `UnexpectedSuper`（tsc 的 TS17011），JavaScript 还拒绝 `new super()`。`static { … }` 块按函数体求值：有自己的 var 与词法作用域，标签、`break`、`continue` 不跨越它，`return` 报告 `ReturnOutsideFunction`，块体在 await 上下文中解析，`await` 不能作名称，`await` 表达式与 `for await` 报告 `AwaitInStaticBlock`（两种模式；tsc 的 TS18037、TS18038、TS18041）；JavaScript 还拒绝其中的 `arguments` 与 `super()`。私有字段、方法和访问器（含 static）以 `#name` 命名，可以用 `object.#name` 访问，也可以在关系运算中写 `#name in object`（只能直接作 `in` 的左项，否则报告 `UnexpectedPrivateName`）。两种模式都拒绝类体之外的 `#name in object`（`PrivateNameOutsideClass`，tsc 的 TS18016）与 `#constructor`（`PrivateConstructorName`，TS18012）。JavaScript 模式还按 ES2026 §15.7.1、§16.1.1 报告外层 class 都没有声明的私有名称（`UndeclaredPrivateName`，引用可以先于声明）、同一类体中的重复私有名称（`DuplicatePrivateName`，同为 static 或同为非 static 的一对 getter、setter 除外）、类体之外的 `object.#name`、`super.#name` 与严格代码中的 `delete object.#name`（`DeletePrivateName`）；TypeScript 模式接受这些写法（tsc 由 binder、checker 报普通诊断），类体之外的 `object.#name` 也接受（tsc 只在 `object` 是 any 类型时报语法类诊断，单文件无法判定）。TypeScript 模式下，`object.#name` 作赋值、复合或逻辑赋值、`++`/`--`、解构或 `for-in`/`for-of` 的目标，而沿外层 class 找到的 `#name` 声明是方法时报告 `PrivateMethodAssignment`（tsc 的 TS2803）；目标外可以有括号或 `!`，声明可以在引用之后。装饰器（提案，JavaScript 由 `Proposals::DECORATORS` 开启）可以写在 class 声明、class 表达式以及除 constructor 与 `static` 块之外的类元素之前；导出的 class 可以写在 `export`（或 `export default`）之前或之后，但不能两处都有（`DecoratorsAroundExport`）；其他位置报告 `DecoratorNotAllowed`。装饰器是标识符、`.` 成员链、这两者的一次调用，或括号表达式，其他写法报告 `InvalidDecoratorExpression` 或别的语法错误；TypeScript 模式还接受其中的 `!`。class 的装饰器按 class 外层的上下文解析，不算严格模式代码。`accessor` 在同一行接成员名时声明自动访问器字段，用于其他成员时报告 `InvalidAccessorModifier`。TypeScript 的参数装饰器可以用于 class 声明中有函数体的 constructor、方法与 setter，其他位置报告 `DecoratorNotAllowed`，class 表达式中 `declare` 字段的装饰器也是（TS1206）；tsc 还要求 `experimentalDecorators`，解析器没有这个选项。TypeScript 字段可以带类型注解、`x?` 和 `x!: T`，计算属性名必须是字面量或 `a.b` 这样的名称（`DynamicClassFieldName`，tsc TS1166）。TypeScript 的 class 还可以有类型参数、`extends` 之后的类型实参（`extends B<T>`、`extends f<T>()`）、`implements`（重复或位置不对的子句与第二个基类报 `InvalidClassHeritage`，TS1172–TS1175）、`abstract class`、`declare class`，成员修饰符 `public`、`protected`、`private`、`readonly`、`override`、`abstract`、`declare`，索引签名（含 `static`）、可选方法 `m?()`、重载签名与参数属性。修饰符的种类、顺序、重复与冲突按 tsc 的 `checkGrammarModifiers` 检查（`InvalidModifier`），ambient 上下文中的类体遵守上述 ambient 规则。JavaScript 模式按 `[~Yield, ~Await]` 解析字段初始值，不照 ES2026 §15.7 的产生式字面处理，依据是尚未关闭的规范缺陷 [#2437](https://github.com/tc39/ecma262/issues/2437) 与 [#3333](https://github.com/tc39/ecma262/issues/3333)：`await`、`yield` 表达式是语法错误，Script 中单独的 `await` 是名称。TypeScript 模式按 tsc 处理，tsc 在两种上下文之外解析字段初始值（`parsePropertyDeclaration`）：`await` 表达式报告 `AwaitExpressionOutsideAsyncFunction`（TS1308，模块中也一样），class 位于 `static` 块中时报告 `AwaitInStaticBlock`（TS18037）；之后没有操作数的 `await` 是名称；`yield` 在 class 代码中是保留字（TS1213、TS1163）。 |
| 模块 | Module 顶层的 import 声明（ES2026 §16.2.2）：`import 'm'`、默认导入、`* as ns` 与 `{ a, b as c, 'd' as e }`（可带尾逗号），按文法组合，其后可接 `with { key: 'value' }`，键是 IdentifierName 或字符串。导入的绑定是模块的词法声明（JavaScript 模式参与 `Redeclaration` 检查，含同一声明中的重名）；JavaScript 中重复的 attribute 键报告 `DuplicateImportAttribute`（tsc 没有相应的语法诊断）。JavaScript 的 Script 中出现 import 声明报告 `ModuleDeclarationOutsideModule`；TypeScript 接受，因为 tsc 把这样的文件当作模块。其他位置的 import 声明报告 `ModuleDeclarationNotAtTopLevel`（tsc 的 TS1232）。phase import 声明 `import source x from 'm'` 与 `import defer * as ns from 'm'`（提案 source-phase-imports、import-defer）在 TypeScript 中接受，JavaScript 开启 `Proposals::SOURCE_PHASE_IMPORTS`、`Proposals::IMPORT_DEFER` 后接受；`source` 之后恰好是一个默认绑定，`defer` 之后恰好是一个命名空间（tsc 的 TS18111、TS18112、TS18058、TS18059、TS18117），`import source from 'm'` 仍是默认导入。TypeScript 还接受带默认导入、`* as ns` 或具名导入的 `import type`（`ImportPhase::Type`；同时有默认导入与具名绑定报 `TypeOnlyImportWithDefaultAndNamed`，tsc 的 TS1363），`{ type a, type b as c }` 这样的内联 `type` 说明符（在 `import type` 或 `export type` 中报 `TypeModifierInTypeOnlyList`，TS2206、TS2207），以及 `import a = require('m')`、`import a = N.b` 与 `import type a = require('m')`（`import type` 后接实体名报 `TypeOnlyImportAlias`，TS1392；`require` 的实参可以是任意表达式，不是字符串时只有 tsc 的普通诊断 TS1141）。Module 顶层的 export 声明（ES2026 §16.2.3）：`export * from 'm'`、`export * as name from 'm'`、带或不带 `from 'm'` 的 `export { a, b as c, d as 'e' }`，带 `from` 的形式之后可接 `with` 子句；`export` 之后接 `var`、`let`、`const`、函数、async 函数、generator 与 class 声明；`export default` 之后接名称可以省略的函数或 class 声明，或者以分号结束的赋值表达式。没有 `from` 时本地名不能是字符串（`StringLocalExport`，tsc 的 TS1003），JavaScript 中也不能是保留字。位置规则与 import 声明相同。JavaScript 的 Module 中，含孤立代理项的字符串 ModuleExportName 报告 `IllFormedModuleExportName`（ES2026 §16.2.1.1；tsc 没有相应的诊断，TypeScript 接受）；导出名不能重复（`DuplicateExport`，按解码后的值比较，`export default` 计为 `default`），没有 `from` 的 `export { … }` 的本地名必须在模块顶层声明（`UndeclaredExport`），见 ES2026 §16.2.1.1；TypeScript 两者都接受，因为 tsc 由 binder 与 checker 报告。`export interface`、`export type A = …`、`export enum`、`export declare …`、`export namespace`/`module`、带或不带 `from` 的 `export type { … }` 与 `export type * …`、`export = expression;` 以及 `export import a = b` 已支持；`export` 修饰其他 import 声明报 `ImportDeclarationWithModifiers`（TS1191），`export as namespace N;` 报 `GlobalModuleExportOutsideDeclarationFile`，因为 tsc 只允许它出现在作为模块的声明文件的顶层（TS1314–TS1316）。`export default interface I {}` 是声明。命名空间与模块声明的体中，`export default` 与顶层相同，但带 `default` 的声明只能在以字符串命名的模块或 `global` 中，其他地方报 `DefaultExportInNamespace`（TS1319）；这类 ambient 模块中 `export =` 与 `export default` 的表达式只能是标识符或限定名（`AmbientExportExpression`，TS2714）。模块增强（`declare global` 与 `declare module "m"`）的体中可以有任何 import 与 export，不报 tsc 的 TS2666、TS2667。TypeScript 中 `from` 之后与 `require(…)` 中的模块说明符可以是任意表达式，因为 tsc 对非字符串只报普通诊断 TS1141。 |
| 解构 | 数组与对象绑定模式，支持默认值、嵌套模式和 rest 元素，可用于 `var`、`let`、`const`、`for` 头部、`catch` 参数、函数与方法参数和箭头参数。`=` 左侧或 for-in/of 头部的数组、对象字面量改作赋值模式（ES2026 §13.15.5），延迟的早期错误在改写之后判定。rest 元素必须在最后（`RestElementNotLast`），后面不能有逗号（`RestElementTrailingComma`，tsc 的 TS1013），也不能带初始值（`RestElementInitializer`）；对象 rest 必须是简单目标（`ObjectRestPattern`，tsc 的 TS2501），赋值模式的每个元素都必须是合法目标（`InvalidDestructuringTarget`）。TypeScript 模式与 tsc 一致，元素目标、rest 的位置与初始值以及赋值模式中的方法交给 checker，只有 TS1013 和 TS2501 仍是语法错误。模式绑定的名称遵循与标识符绑定相同的重复声明和严格模式规则。 |
| 二元表达式 | `+`、`-`、`*`、`/`、`%`、`**`、`<<`、`>>`、`>>>`、`<`、`>`、`<=`、`>=`、`in`、`instanceof`、`==`、`!=`、`===`、`!==`、`&`、`^`、`\|`、`&&`、`\|\|`、`??` |
| 成员访问与调用 | `a.b`（属性名可以是保留字）、`a[b]` 和 `f(a, b)`（可带尾逗号和展开实参 `f(...a)`），可以任意链式组合；同样的链中还可以接带标签模板 ``tag`a${b}` ``（模板之前的换行不插入分号）。`new callee(arguments)` 与省略实参的 `new callee`：callee 是不含调用的成员链，实参属于最内层还没有实参的 `new`（`new new A()()` 即 `new (new A())()`）；callee 之后紧跟可选链报告 `OptionalChainInNewCallee`（tsc 的 TS1209）。`new.target` 必须是未转义的拼写（`InvalidMetaProperty`，tsc 的 TS17012；tsc 按解码后的名称比较，TypeScript 模式因此接受转义）；JavaScript 中只能出现在普通函数内，或其中的箭头函数内（`NewTargetOutsideFunction`），TypeScript 在任何位置都接受，因为 tsc 的 TS17013 来自 checker。可选链 `a?.b`、`a?.[b]`、`a?.(b)`、`a?.#b` 及其后任意的成员访问与调用由 `ChainExpression` 包住，链在括号与运算符处结束。可选链中任何位置的带标签模板（模板前有换行也一样）报告 `OptionalChainTemplate`（ES2026 §13.3.1.1，tsc 的 TS1358）。JavaScript 模式拒绝以可选链作赋值、更新、`for`-`in`/`of` 与解构目标（ES2026 §8.6.4），并在严格代码中拒绝 `delete` 以私有名称结尾的可选链（§13.5.1.1）；TypeScript 模式接受这些目标（tsc 由 checker 报告），但拒绝可选链中的任何私有名称（`PrivateNameInOptionalChain`，tsc 的 TS18030；`a?.#b` 报告 `ExpectedPropertyName`，即 TS1003）。TypeScript 的类型实参见下文。`import(source)` 与 `import(source, options)`（ES2026 §13.3.10，可带尾逗号；空实参、展开、多余实参与 `new import(…)` 是语法错误，tsc 的 TS1450、TS1325）生成 `ImportExpression`。`import.meta` 必须是未转义的拼写（`InvalidImportMeta`，tsc 的 TS17012，按解码后的名称比较）；JavaScript 中只能出现在 Module 里（`ImportMetaOutsideModule`，ES2026 §13.3.1），TypeScript 在 Script 中也接受，因为 tsc 把这样的文件当作模块，并与 tsc 的 `parseNewExpressionOrNewDotTarget` 一样拒绝 `new import.meta`。phase import 调用 `import.source(…)`、`import.defer(…)` 的实参相同，同样生成 `ImportExpression`；TypeScript 接受，JavaScript 开启对应提案后接受，Script 中也可以出现。阶段名之后必须直接是 `(`（tsc 的 TS1005）。TypeScript 的 `import.defer?.(…)` 提案文法不允许而 tsc 没有诊断，因此接受，生成 `optional` 为真的 `ImportExpression`，外面包一层 `ChainExpression`；`import.source?.(…)` 是语法错误（tsc 的 TS18114）。JavaScript 中两者都不是赋值目标。import 声明见“模块”一行。 |
| 一元表达式 | 前缀 `+`、`-`、`!`、`~`、`typeof`、`void` 和 `delete`。async 函数、async 箭头函数、async 方法内以及 Module 顶层的 `await expression`；与其他一元运算一样，未加括号的 `await a` 不能作 `**` 的左操作数。TypeScript 与 tsc 一致，在这些位置之外，`await` 后接同一行的标识符、关键字、私有名称或数字、字符串字面量时也按 `await` 表达式解析（`await (x)`、`await [x]` 中的 `await` 仍是标识符）：非 async 函数（含普通箭头函数的参数）、枚举成员与命名空间、模块声明的体中报 `AwaitExpressionOutsideAsyncFunction`（tsc 的 TS1308），Script 顶层只在文件是模块时接受，否则报 `AwaitExpressionAtScriptTopLevel`（TS1375）。Script 中的文件是模块而顶层又引用名称 `await`（如 `await (x)`）时，与 tsc 一样在 await 上下文中重新解析那些语句，`await (x)` 成为 `await` 表达式。TypeScript 另有后缀非空断言 `a!`（见下文）。 |
| 更新表达式 | 前置 `++a`、`--a` 和后置 `a++`、`a--` |
| 赋值、条件与逗号 | `=`，复合赋值 `+=` `-=` `*=` `/=` `%=` `**=` `<<=` `>>=` `>>>=` `&=` `\|=` `^=`，逻辑赋值 `&&=` `\|\|=` `??=`，`a ? b : c`，逗号表达式 `a, b`，以及解构赋值 `[a, b] = c` 与 `({ a, b } = c)`。 |
| JSX 与 TSX | `Language::Jsx`（`.jsx`；tsc 也这样解析 `.js` 文件）与 `Language::Tsx`（`.tsx`）按 tsc 的 `parseJsxElementOrSelfClosingElementOrFragment` 解析 JSX：元素 `<a …>children</a>` 与 `<a … />`、Fragment `<>…</>`；标签名可以是固有元素名（小写字母开头或含 `-`，`JsxIdentifier`）、引用（`Identifier`）、`this`、成员名 `A.B.C` 与命名空间名 `ns:tag`；属性有 `name`、`name="…"`（不解析 `\` 转义，可以跨行）、`name={expression}`、`name=<element />` 与展开属性 `{...x}`，TSX 中标签还可以带类型实参 `<C<T> />`；子节点是文本（保留全部空白）、`{expression}`、空的 `{}` 或 `{/* 注释 */}`、`{...x}` 与嵌套元素。元素是一元运算的操作数，之后不接成员访问、调用或后缀运算，之后的 `<` 报 `AdjacentJsxElements`（TS2657）。结束标签须重复开始标签的名称（`JsxClosingTagMismatch`，TS17002、TS17008；源码结束时报 `UnclosedJsxElement`、`UnclosedJsxFragment`，TS17008、TS17014）；文本中不能有 `>` 与 `}`（`UnexpectedJsxTextCharacter`，TS1382、TS1381）；名称不能含转义（`EscapeInJsxName`，TS17021）；语法检查报同名属性（`DuplicateJsxAttribute`，TS17001）、空的属性表达式（`EmptyJsxAttributeExpression`，TS17000）与容器中的逗号表达式（`CommaInJsxExpression`，TS18007）。TSX 没有尖括号类型断言：与 tsc 一致，`<T,>(x) => x`、`<T = U>(x) => x` 与 `<T extends U>(x) => x`（可以带 `const`）是泛型箭头函数，其余表达式开头的 `<` 开始 JSX。两种 JSX 模式都不识别 Annex B 的 HTML 风格注释。文本与属性字符串中的 HTML 字符引用在 AST 中已解码：`&#123;`、`&#x7D;`，以及 tsc 支持的 253 个名称（HTML4 的 252 个与 `&apos;`）；其他写法（未知名称、缺少 `;`、超过 `0x10FFFF`）不报错，保持原样。原文由节点的 Span 取得。语义模型中作引用的标签名按读取访问，结束标签名不再访问。 |
| 空白与注释 | ECMAScript 空白和行终止符、`//` 行注释、`/*…*/` 块注释，以及源码起点的 hashbang；JavaScript Script 中还有 Annex B 的 HTML 风格注释（任意位置的 `<!--`，行首或源码起点的 `-->`）；token 保留前方换行信息 |

例如，当前 parser 可以解析：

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

表达式使用基于绑定强度的静态 Pratt parser。除 `**` 外，二元运算符均左结合。`??` 与 `||`、`&&` 混用须加括号，否则报告 `MixedNullishCoalescing`；TypeScript 模式与 tsc 一致，接受 `a && b ?? c ?? d` 等 ES2026 拒绝的少数形式。

TypeScript 模式下，操作数之后的 `<`、`<<` 可能开始类型实参，与 tsc 的 `tryParseTypeArgumentsInExpression` 一致：能解析出类型列表和单个 `>`，且之后的 token 满足 `canFollowTypeArgumentsInExpression`（`(`、模板、换行、二元运算符或不能开始表达式的 token）时是类型实参，否则回退为比较或移位，例如 `i < n`、`a < b > c`、`a < b ? c : d`、`x << 1`。parser 先用有界的 token 前瞻排除不可能的情形，再从检查点试探解析，失败时 O(1) 回退；必然失败的位置会被记下，长链上的试探总量保持线性，类型成员的计算属性名中嵌套类型实参时也不会指数级回溯。得到的类型实参包在 `ExpressionWithTypeArguments` 中：之后是实参或模板时，它是调用（`f<T>(x)`、`a?.<T>()`）、`new C<T>()` 或带标签模板的被调用者或标签，否则是实例化表达式 `f<T>`；装饰器与 class 的 `extends` 中同样可用。实例化表达式之后的属性访问报告 `InstantiationExpressionPropertyAccess`（tsc 的 TS1477），`super<T>` 报告 `SuperTypeArguments`（TS2754）。类型中的结构错误（如元组元素顺序）在源码按表达式解析同样非法，或前瞻已确认 `>` 之后能接续时照常报告；再用更长的前瞻（1024 个 token，遇到正则字面量停下）仍不能确定时，按比较解析。嵌套超出深度上限时报告 `NestingTooDeep`。回退后可能是合法表达式的错误，要等类型实参成立才报告：缺少类型、JSDoc 类型、误用的 `unique`、`readonly`、`infer`，以及既不是字面量也不是 `a.b` 形式名称的计算属性名。因此 `f<?>` 报告 `ExpectedType`，`a < unique * 2` 与 `a < { [f<T>(x)]: 1 }` 则是比较。JavaScript 模式下 `<` 一律是运算符。

赋值和条件运算符的绑定强度低于全部二元运算符，均右结合；逗号表达式存为一个扁平的 `SequenceExpression`。两种模式下赋值的左侧都须是 LeftHandSideExpression，`a + b = c`、`++a = 1` 是语法错误。JavaScript 模式还要求左侧是简单目标（标识符或成员表达式，可以带括号），否则报告 `InvalidAssignmentTarget`；严格代码中给 `eval`、`arguments` 赋值报告 `RestrictedAssignmentIdentifier`。`f() = 1`、`f() += 1` 这样的调用只在非严格的 Script 代码中按 ES2026 §8.6.4 的 web-compat 规则接受，逻辑赋值一律拒绝。TypeScript 模式把 TS2364 等目标诊断留给类型检查器，只拒绝直接以 `eval`、`arguments` 为目标的赋值。TypeScript 模式与 tsc 一致：`??` 直接作赋值或逗号的操作数时不检查混用，例如 `x = a && b ?? c`。

不带括号的一元表达式不能作 `**` 的左操作数：`-2 ** 2`、`!a ** b` 被拒绝，`(-2) ** 2`、`-(2 ** 2)` 和 `2 ** -2` 被接受。

严格的 JavaScript 代码中，`delete x` 报告 `DeleteOfIdentifier`，带括号的标识符如 `delete ((x))` 同样报告（ES2026 §13.5.1.1）。TypeScript 模式按 binder 的 `checkStrictModeDeleteExpression`，拒绝 `delete x`、接受 `delete (x)`。`delete 1` 等非引用操作数在两种模式下都接受。TypeScript 模式下，成员访问或调用之后同一行的 `!` 是非空断言（`NonNullExpression`，parser.go 的 `parseMemberExpressionRest`）：`a!.b`、`f()!`、`new a!()`，也可以出现在可选链中，链在其后继续（`a?.b!.c`）。它可以作赋值、更新、for-in/of 与解构的目标，由 checker 校验。JavaScript 中它是语法错误。

TypeScript 模式下，与操作数同一行的 `as`、`satisfies` 生成 `AsExpression`、`SatisfiesExpression`（parser.go 的 `parseBinaryExpressionRest`），包括 `as const`，其中的 `const` 是 `TypeReference`。它们与关系运算符同级：`a + b as T` 断言整个和，`a == b as T` 断言 `b`。与 tsc 一致（microsoft/TypeScript#63527），断言之后的运算符若比本层最后一个二元运算符结合更紧，运算链就此结束：`a + b as T * c` 是语法错误，`a as T * c` 是 `(a as T) * c`；`!a as T ** b` 报告 `UnaryBeforeExponentiation`。断言不是 LeftHandSideExpression，`a as T = b` 报告 `InvalidAssignmentTarget`；加括号的断言可以作赋值、更新、解构与 for-in/of 的目标，由 checker 校验。JavaScript 中它们是语法错误。尖括号断言 `<T>x` 生成 `TypeAssertion`（parser.go 的 `parseTypeAssertion`），操作数是一元表达式，整体与一元运算同级：`<T>a ** b` 报告 `UnaryBeforeExponentiation`（TS17007），`<T>a = b` 报告 `InvalidAssignmentTarget`，`++<T>a`、`new <T>a` 是语法错误。tsc 在 `.mts`、`.cts` 文件中拒绝尖括号断言与只有一个无约束类型参数的泛型箭头（TS7059、TS7060）；解析器把 `.mts`、`.cts` 当作 `.ts` 解析，有意不检查这两项。

`++` 和 `--` 都生成 `UpdateExpression`，可以作为 `**` 的左操作数，例如 `--a ** 2` 和 `a++ ** 2`。后置更新运算符须与操作数在同一行，注释里的换行也算。前置更新运算符可以与操作数分行。在当前 JavaScript 子集里，操作数须为标识符或成员表达式，可以带括号。`f()++` 这样的调用只在非严格的 Script 代码中按 ES2026 §8.6.4 的 web-compat 规则接受，严格代码拒绝。TypeScript 模式接受 `++1`、`1--` 这样的语法形式，TS2357 等操作数诊断由类型检查器负责。按 binder 的严格模式语法规则，TypeScript 模式拒绝直接以 `eval` 或 `arguments` 为操作数的更新表达式。

Lexer 会将相邻的 `++`、`--` 识别为完整 token。加上空格后，`+ +2` 和 `- -2` 都使用两个一元运算符。Lexer 同样按最长匹配识别其他运算符。`?.` 只在后面不是十进制数字时才是可选链 token，`a?.5:1` 是条件表达式。操作数不能作箭头函数的参数时，其后的 `=>` 是语法错误。Lexer 与 tsc 的 scanner 一样，总是把 `>` 扫描成单个 token；在运算符位置，parser 把它与紧随其后的 `>`、`=` 重新扫描成 `>=`、`>>`、`>>>`、`>>=` 或 `>>>=`，因此 `a > = b` 是语法错误。表达式开头的 `/` 和 `/=` 由 parser 重新扫描成正则字面量（如 `/=/`），模板替换之后的 `}` 重新扫描成模板续段；前瞻从不重新扫描，遇到这些 token 时保守地停下。

表达式和嵌套语句默认最多嵌套 `DEFAULT_MAX_NESTING_DEPTH`（256）层。最外层表达式算一层，每个括号分组、前置一元或更新运算符的操作数、`**` 的右操作数、计算成员的索引、每个调用实参、每个 `new` 的 callee 和每个模板替换再各加一层；每个 JSX 元素或 Fragment、每个块语句、`if`、`while`、`do` 语句以及每个标签也加一层，每个函数（声明、表达式、方法、访问器）与箭头函数的 `{ … }` 体同样加一层，其中的表达式和语句在这一层上继续累计；箭头函数的表达式体按表达式计层。后置更新表达式和成员访问、调用链沿用操作数所在的层数。更深的输入返回 `NestingTooDeep`，不会耗尽调用栈；用 `ParseOptions::with_max_nesting_depth` 设置后传给 `parse_with_options` 可调整上限。左结合运算的长链（如 `1 + 2 + 3 + …`）不累计层数，所以 AST 深度不受这个上限约束：长链会形成同样深的左子树，因此调试打印另设 `DEFAULT_TREE_DEPTH`（256）层上限，更深的子树打印为 `…`；Rust 端用 `ast.tree().max_depth(n)`、JavaScript 端用 `node js/read.mjs --max-depth N` 调整层数。调高任何一项上限都需要相应更大的调用栈。

空白与注释保留原始源码的字节位置。LF、CR、LS、PS 均作为行终止符；CRLF 一次消费，但源码范围仍占两个字节。块注释中的换行会计入下一枚 token 的换行标志，包括 EOF。块注释不嵌套。Hashbang 只允许出现在字节位置 0，前方不能有 BOM 或空白。JavaScript Script 中，`<!--` 在任意位置开始单行注释；`-->` 与前方换行或源码起点之间只隔着空白和不含换行的块注释时也开始单行注释（ES2026 Annex B.1.1），其他位置的 `-->` 是 `--` 后接 `>`。Module 代码、TypeScript 与 JSX（同 tsc）都不识别这两种形式。

`var`、`return`、`throw`、`debugger`、`break`、`continue` 和表达式语句末尾的分号可按 ES2026 §12.10 自动插入：下一个 token 位于换行之后、是 `}` 或源码末尾时，语句在最后一个 token 处结束，节点范围不含插入的分号。换行之后的 `(`、`[`、`.` 作为调用或成员访问延续上一行的表达式，后置更新表达式之后除外，它不能再被延续。换行之后已支持的二元、赋值、条件运算符和 `,` 照常接上一行。TypeScript 模式与 tsc 的 `parseRightSideOfDot` 一致：`.` 之后换行、且下一行的属性名后面在同一行紧跟另一个名称时（如 `a.\nb in c`）报错。`return` 与返回值之间不能换行，注释里的换行也算：`return` 后换行时语句不带返回值，下一行开始新的语句。`break`、`continue` 之后的标签位置同样如此。`throw` 之后换行报告 `LineBreakAfterThrow`，因为表达式不能省略。`do … while (…)` 之后的分号总可省略，同一行也是如此，所以 `do ; while (0) x` 是两条语句。TypeScript 模式与 tsc 一致，换行之后的 `as`、`satisfies` 不作为类型断言。插入分号之后，顶层多出的 `}` 报告语法错误。

ES2026 之后、有开关的提案都已支持：显式资源管理（`using`）、装饰器（`@`、`accessor` 字段）与 phase import（`import source`、`import defer`）。提案开关关闭时，JavaScript 模式只按 ES2026 判定，提案语法（`using x`、`@`、`accessor x`、`import defer`、`import.source(…)` 等）报告语法错误；对应的开关开启时，以及在 TypeScript 模式中，这些语法被接受。语句开头的 TypeScript 的 `type`、`declare`、`namespace`、`module`、`abstract`、`global` 在同一行接名称时开始声明；其余修饰符组合报告 tsc 的第一个语法类诊断。顶层 `return` 作为语法错误报告 `ReturnOutsideFunction`。JavaScript 模式可以用来判定 ES2026 源码是否合法；TypeScript 模式只报告语法类诊断，接受的源码仍可能有类型错误。

## 字面量和标识符

- **数字：**支持十进制整数、小数（`1.5`、`1.`、`.5`）、指数（`1e3`、`1E-3`）、`0x`/`0o`/`0b` 进制前缀（大小写均可）和数字分隔符 `_`。分隔符只能夹在两位数字之间，`0` 后不能接分隔符，否则报告 `InvalidNumericSeparator`；进制前缀或指数标记后缺少数字时报告 `ExpectedDigit`。紧跟十进制整数的 `.` 属于小数，`1..x` 是 `1.` 后接 `.x`。AST 使用 `f64` 保存数值，按 IEEE 754 舍入到最近值（平局取偶），溢出为正无穷；节点 Span 保留原始拼写。BigInt 字面量（`10n`、`0x1Fn`、`1_000n`）是整数形式后接 `n`；`1.5n`、`1e3n`、`01n` 报告 `IdentifierStartAfterNumericLiteral`。`BigIntLiteral` 以文本保存值：去掉 `n` 与分隔符，保留进制前缀（`0x1Fn` 为 `0x1F`），JS 中 `BigInt(text)` 即得其值；只有需要去掉分隔符时文本才进入字符串池，否则引用源码。TypeScript 模式下，对象字面量 `key: value` 属性以 BigInt 作名称时报告 `BigIntPropertyName`（tsc 的 TS1539）。非严格代码接受遗留的前导零形式（ES2026 §12.9.3）：`0123` 是 LegacyOctalIntegerLiteral，按八进制取值为 83，不接小数与指数（`07.x` 是成员访问）；含 `8` 或 `9` 的 `08`、`08.5`、`09e1` 按十进制取值。两者都不能含分隔符或带 `n`。严格代码（含 class 体、Module 与全部 TypeScript）中报告 `LegacyNumericLiteral`，位置是字面量（§12.9.3.1；tsc 的 TS1121、TS1489）。
- **字符串：**支持单引号或双引号和原始 UTF-8 文本，包括未转义的 U+2028、U+2029。ES2026 的转义都会解码：`\n` `\r` `\t` `\b` `\f` `\v`、`\\` `\"` `\'`、后面没有十进制数字的 `\0`、两位 `\xHH`、四位 `\uXXXX`、不超过 `0x10FFFF` 的 `\u{...}`、代理对（任一半都可以用花括号形式）、`\q` 这类 NonEscapeCharacter，以及不产生字符的续行（反斜杠后接 LF、CR、CRLF、LS 或 PS）。旧式八进制和非八进制十进制转义（`\1`、`\101`、`\08`、`\8`）在非严格代码中解码；严格代码中，包括同一序言里位于 `"use strict"` 之前的指令，报告 `LegacyEscapeInStrictMode`，位置是反斜杠（§12.9.4.1；tsc 的 TS1487、TS1488）。孤立代理项转义（`'\uD800'`，或顺序颠倒的两半）合法，因为字符串值是 UTF-16 码元序列（§12.9.4.2）；这样的值以 WTF-8 存入单独的池，经 `Ast::string_value` 读取，结果是 `StringValue::Wtf8`。只隔着续行的高、低代理项仍组成一对。Lexer 在返回字符串 token 前校验全部转义，因此转义诊断指向反斜杠，并先于后续 token 的错误报告。除上述严格模式规则外，JavaScript 和 TypeScript 接受与拒绝的转义相同。
- **模板：**支持没有替换的模板和带 `${…}` 替换的模板，可带标签。每个 `TemplateElement` 带 raw 值（TRV，CR、CRLF 规范化为 LF）和 cooked 值（TV，按上面的字符串转义解码，同样规范化换行）。模板未闭合报告 `UnterminatedTemplate`。不带标签的模板中，NotEscapeSequence 是早期错误（ES2026 §13.2.8.1）：`\0` 后接数字和 `\1`～`\9` 报告 `DigitEscapeInTemplate`，格式错误的 `\x`、`\u` 转义沿用字符串的诊断，位置都是反斜杠；带标签的模板中改为 cooked 缺省。孤立代理项与字符串相同，以 WTF-8 保存；代理对不跨越替换，CR 规范化出的 LF 也会隔开两半。
- **正则：**按 ES2026 §12.9.5 扫描 body 和 flags：字符类 `[…]` 中的 `/` 不结束正则，遇到行终止符或源码末尾报告 `UnterminatedRegExp`。flags 只能是 `dgimsuvy` 中互不相同的字符，`u` 与 `v` 不能同时出现（`InvalidRegExpFlag`、`DuplicateRegExpFlag`、`ConflictingRegExpFlags`，位置是出错的 flag）。随后按 ES2026 §22.2.1 的文法与早期错误校验 pattern（`InvalidRegExp`，位置是出错处）：`u`/`v` 模式按正文文法，含 Unicode 属性转义（名称按 Unicode 18.0.0）与 v 模式的集合运算，其余按 Annex B.1.2 的 Web 兼容文法；支持命名分组（含不同分支中的同名分组）与修饰符分组。TS 模式另按 tsc 报告非 u 模式下更严格的转义诊断，例如遗留八进制转义和不带 `u` 的 `\p{…}`。
- **标识符：**采用 Unicode 18.0.0 的 `ID_Start`/`ID_Continue` 属性及 ECMAScript 补充规则，依赖精确固定为 `unicode-id-start = "=1.5.0"`。支持原始 Unicode 名称、`\uXXXX` 和 `\u{...}` 转义，并分别验证首位和后续位置。合法转义与原始拼写得到相同名称值；不进行 Unicode 规范化，`é` 与 `e\u0301` 仍是不同名称。
- **关键字和字面量名称：**识别 ES2026 的完整保留字表。关键字使用未经转义的源码拼写；名称位置按解码值校验。因此 `var if = 1;` 和 `var \u0069f = 1;` 均被拒绝，`\u0076ar` 不能充当 `var` 关键字。表达式位置的 `null`、`true`、`false` 仍生成字面量节点。
- **名称上下文：**JavaScript 的 Script 代码是非严格代码，严格模式指令 `"use strict"` 可使整个脚本或某个函数体成为严格模式代码；Module 代码（`SourceType::Module`）是严格模式代码，全文保留 `await`，因此其中的严格模式保留字、`eval`/`arguments` 绑定、`eval++` 和重复的参数名都会被拒绝。TypeScript 模式拒绝将严格模式保留字用作运行时绑定、引用或接口名。`eval` 和 `arguments` 可以用作接口名，用作运行时绑定时会报严格模式错误。属性名使用 `IdentifierName`，可以使用保留字，例如 `interface I { package: number }`。TypeScript 的 Module 代码与 tsc 处理 ES 模块文件（例如 `moduleDetection: force` 或 `.mts`）一致，只在顶层保留 `await`；ambient 声明（`declare …`）的绑定名与类型引用可以是 `await`，接口、类型别名的名称不可以；`import await = N.a` 只在文件不是模块或位于命名空间中时合法（TS1262）。枚举、命名空间的名称与命名空间体中的名称也可以是 `await`，函数、方法与接口成员的类型参数在外层的 `[Await]` 中校验，`export default` 与 `export =` 的表达式总在 `[+Await]` 中解析。generator 的参数与函数体保留 `yield`；async 函数与 async 箭头函数的体内和 Module 顶层保留 `await`，并解析 `await` 表达式。函数表达式的名称在 JavaScript 中不受外层 `[Await]` 影响；TypeScript 同 tsc，在 async 函数与 static 块中拒绝 `(function await() {})`（TS1359）；`SourceType::Module` 顶层的，以及块中的 `enum await {}`，只在 tsc 不重新解析所在的语句时合法（同一语句中没有 `await (x)` 之类的引用）。

本地测试覆盖字面量值、源码范围、部分错误输入、转义文本和 wire 编码。阶段 2 额外覆盖空白与注释边界、前方换行标志、Unicode 标识符字符与转义、名称上下文限制，以及 Unicode 名称从 Rust 编码到 JavaScript 读取器的传输。`null` 的测试还区分 `nullable`、`null0`、`Null` 等标识符，以及 `"null"`、`"n\u0075ll"` 等字符串。这些本地检查不代表完整 ECMAScript 规范覆盖或 Test262 通过率。

## Parser 和 AST 布局

Lexer 按字节偏移扫描 UTF-8 源码，按需提供 token。Parser 只保留当前 token，不预先收集完整 token 数组。需要试探回溯的歧义使用标量水位线快照：记下 lexer 游标、整份解析状态与各数组长度，失败时截断回去，取得与恢复都是 O(1)；试探可以嵌套，失败的位置会被记下，不重复试探。解析接口返回 `Result<Ast, ParseError>`，诊断包含结构化错误类型和 `u32` 字节偏移，体积固定为 16 字节且是 `Copy`，构造时不做堆分配。涉及名称的诊断（重复声明、保留字等）不保存名称：`ParseError::name(source)` 从诊断位置重新扫描取回解码后的名称，`display_with(source)` 给出带名称的完整文案，`Display` 本身省略名称。`ParseErrorKind::is_syntax_error()` 区分确定的语法错误与实现上限、`Unsupported(..)`：`Unsupported` 表示解析器无法判断输入是否合法，目前没有输入会报告它，保留给以后新增的语法。统计一致性测试时，这类拒绝不能计为正确拒绝。

扁平 AST 使用 `NodeId` 索引 bump arena 中并行存放的 `node_data` 和 `node_spans` 数组。`NodeData` 是带类型的枚举，并不是把每种节点的所有字段都拆成独立列。可变长度的子节点列表存放在 `extras` 中，通过 `NodeRange` 定位。修改语法树时，新的节点、列表与文本追加到同样的数组中，已有节点的编号不变；被换下的节点留在数组里，仍计入 `Ast::node_count()`，只是从根到达不了。

每个节点都有显式、左闭右开的 UTF-8 字节范围 `Span { start, end }`。不含转义的标识符和字符串引用原始源码，解码后的文本存入 UTF-8 字符串池，含孤立代理项的字符串值存入单独的 WTF-8 池（代理码元写成三字节 `ED A0..BF 80..BF`）。AST 借用源码和 arena，使用期间二者都必须保持有效。这些偏移是字节偏移，不是 JavaScript 的 UTF-16 字符串索引。行列号只在需要时换算：`ParseError::location(source)` 换算一条诊断的偏移，`position::LineIndex::new(source)` 扫描一遍后供多次 `location(offset)`、`span(span)` 查询。`Location` 的 `line` 从 1 开始，`column` 从 0 开始，`column` 与 `utf16_offset` 都按 UTF-16 码元计数，与 ESTree 的 `loc` 相同；行终止符与 lexer 一致，为 LF、CR、CRLF、LS 和 PS。

## Wire 格式（版本 1）

`Ast::to_wire_bytes()` 写入显式的小端协议，使用 magic `RYA1` 和独立的版本字段 **1**。`syntax::parse_recovering` 的结果用 `Recovered::to_wire_bytes()` 编码，格式相同，另含诊断。`js/wire.mjs` 要求版本 1，给出的位置是源码字符串中的 UTF-16 偏移。发布到 crates.io 或 npm 之前，布局做不兼容修改时版本仍保持 1，更新代码后需重新运行 Rust 示例生成 `out/`；发布后，不兼容修改会递增版本。读取端依赖“子节点的编号小于父节点”和与源码一致的 Span，修改过的语法树不保证这些，编码时返回 `WireError::Edited`。

```text
36 字节头部：
  magic[4], version:u32, node_count:u32, extras_count:u32,
  pool_bytes:u32, root_id:u32, comment_count:u32, diagnostic_count:u32,
  token_count:u32

node_count 条记录，每条 36 字节：
  tag:u32, span_start:u32, span_end:u32, payload[6]:u32

extras_count 个 u32 子节点 ID

comment_count 条注释，每条 12 字节：
  kind:u32, span_start:u32, span_end:u32

diagnostic_count 条诊断，每条 16 字节：
  span_start:u32, span_end:u32, message_start:u32, message_length:u32

token_count 个 token，每个 12 字节：
  kind_and_flags:u32, span_start:u32, span_end:u32

字符串池：先是 UTF-8 池字节，再是 WTF-8 池字节，最后是诊断文案
```

原始源码单独提供。文本 payload 使用 `[origin, start, byte_length]`，其中 origin 为 `0` 时引用源码，为 `1` 时引用字符串池中的 UTF-8 文本，为 `3` 时引用字符串池中的 WTF-8 文本（只用于含孤立代理项的字符串值）；`start` 从池的起点算起，`pool_bytes` 包含全部三部分。可选文本缺省时 origin 为 `2`。未使用的 payload 字均为零。

注释按源码顺序排列，解析时没有收集就没有这一段。`kind` 为 `1`（`//`）、`2`（`/* … */`）、`3`（`<!--`）或 `4`（`-->`）；内容不另外写出，由 `kind` 与范围取得。

诊断按位置排序。`message_start` 从池的起点算起，文案是 `message_length` 字节的 UTF-8 文本。

token 按源码顺序排列，以空的 `EOF` 结尾，解析时没有保留就没有这一段。**token 的 `span_start` 与 `span_end` 是 UTF-16 偏移**，其他各段都是 UTF-8 字节偏移。`kind_and_flags` 由低到高分为四部分：

- 第 0–7 位是种类，编号见 `js/tokens.mjs` 的 `TokenKind`。它比 Rust 的 `TokenKind` 细：上下文关键字与各种进制的数字各有编号。
- 第 8–11 位是标记，依次为：之前有换行、原文需要解码、模板中有无效的转义、值中有孤立代理项。
- 第 12–20 位是种类的分类，次序见 `js/tokens.mjs` 中的常量。
- 第 21 位起是作为运算符的优先级，没有时为 0。

| Tag | 节点 | Payload |
|---|---|---|
| 1 | `Program` | `[statements_start, statements_count]` |
| 2 | `FunctionDeclaration` | `[name_id, parameters_start, parameters_count, body_start, body_count, flags]`；`flags` 与 `FunctionExpression` 相同，另有 TypeScript `declare function` 的 `16 = declare`，以及没有函数体时的 `32 = no_body`：ambient 上下文、重载签名与 `abstract` 方法（此时函数体列表为空）；只有 `export default function () {}` 的 `name_id` 为 `0xFFFFFFFF` |
| 3 | `Identifier` | `[origin, start, byte_length]` |
| 4 | `StringLiteral` | `[origin, start, byte_length]`，不含两侧引号 |
| 5 | `VariableDeclaration` | `[kind, declarations_start, declarations_count, declare]`，其中 `1 = var`、`2 = let`、`3 = const`、`4 = using`、`5 = await using`；TypeScript 的 `declare var …` 中 `declare` 为 `1` |
| 6 | `BinaryExpression` | `[left_id, right_id, operator]`；`1 = +`、`2 = *`、`3 = /`、`4 = **`、`5 = -`、`6 = %`、`7 = ==`、`8 = !=`、`9 = ===`、`10 = !==`、`11 = &`、`12 = ^`、`13 = \|`、`14 = &&`、`15 = \|\|`、`16 = ??`、`17 = in`、`18 = instanceof`、`19 = <`、`20 = >`、`21 = <=`、`22 = >=`、`23 = <<`、`24 = >>`、`25 = >>>` |
| 7 | `ReturnStatement` | `[argument_id]`，其中 `0xFFFFFFFF` 表示省略返回值 |
| 8 | `NumberLiteral` | `[value_low, value_high]`，`f64` 位模式的低、高 32 位 |
| 9 | `NullLiteral` | `[]`，六个字均为零 |
| 10 | `BooleanLiteral` | `[value]`，为 `0` 或 `1` |
| 11 | `ParenthesizedExpression` | `[expression_id]` |
| 12 | `UnaryExpression` | `[argument_id, operator]`；`1 = +`、`2 = -`、`3 = !`、`4 = ~`、`5 = typeof`、`6 = void`、`7 = delete` |
| 13 | `InterfaceDeclaration` | `[name_id, type_parameters_id, extends_id, members_start, members_count, declare]`；`type_parameters_id` 是 `TypeParameterList`，`extends_id` 是 `HeritageClause`，没有时都为 `0xFFFFFFFF`；成员是 `PropertySignature`、`MethodSignature`、`CallSignature`、`ConstructSignature` 或 `IndexSignature`；带 `declare` 修饰符时 `declare` 为 `1` |
| 14 | `PropertySignature` | `[key_id, type_id, modifiers]`；`key_id` 是名称 `Identifier`、字符串、数字或 BigInt 字面量、`PrivateIdentifier`，或计算属性名中的表达式；没有类型注解时 `type_id` 为 `0xFFFFFFFF`；`modifiers` 是位掩码，`1 = optional`、`2 = readonly`、`4 = computed` |
| 15 | `KeywordType` | `[kind]`，其中 `1 = string`、`2 = number`、`3 = boolean`、`4 = any`、`5 = unknown`、`6 = bigint`、`7 = symbol`、`8 = undefined`、`9 = never`、`10 = object`、`11 = void`、`12 = intrinsic`（只出现在类型别名的右侧） |
| 16 | `UpdateExpression` | `[argument_id, operator]`，其中 `1 = 前置 ++`、`2 = 后置 ++`、`3 = 前置 --`、`4 = 后置 --` |
| 17 | `VariableDeclarator` | `[binding_id, initializer_id]`，其中 `0xFFFFFFFF` 表示省略初始值；`binding_id` 是 `Identifier`、`ArrayPattern` 或 `ObjectPattern` |
| 18 | `StaticMemberExpression` | `[object_id, property_id, optional]`，属性是 `Identifier` 或 `PrivateIdentifier`；这一环以 `?.` 开头时 `optional` 为 1 |
| 19 | `ComputedMemberExpression` | `[object_id, property_id, optional]`，`optional` 同 `StaticMemberExpression` |
| 20 | `CallExpression` | `[callee_id, arguments_start, arguments_count, optional]`，`optional` 同 `StaticMemberExpression` |
| 21 | `ExpressionStatement` | `[expression_id]`；指令也用这个节点表示 |
| 22 | `EmptyStatement` | `[]`，六个字均为零 |
| 23 | `BlockStatement` | `[body_start, body_count]` |
| 24 | `AssignmentExpression` | `[left_id, right_id, operator]`；`1 = =`、`2 = +=`、`3 = -=`、`4 = *=`、`5 = /=`、`6 = %=`、`7 = **=`、`8 = &=`、`9 = \|=`、`10 = ^=`、`11 = &&=`、`12 = \|\|=`、`13 = ??=`、`14 = <<=`、`15 = >>=`、`16 = >>>=` |
| 25 | `ConditionalExpression` | `[test_id, consequent_id, alternate_id]` |
| 26 | `SequenceExpression` | `[expressions_start, expressions_count]`，至少两项 |
| 27 | `IfStatement` | `[test_id, consequent_id, alternate_id]`，其中 `0xFFFFFFFF` 表示没有 `else` |
| 28 | `WhileStatement` | `[test_id, body_id]` |
| 29 | `DoWhileStatement` | `[body_id, test_id]` |
| 30 | `ThrowStatement` | `[argument_id]` |
| 31 | `DebuggerStatement` | `[]`，六个字均为零 |
| 32 | `BreakStatement` | `[label_id]`，其中 `0xFFFFFFFF` 表示不带标签；`label_id` 是 `Identifier` |
| 33 | `ContinueStatement` | `[label_id]`，其中 `0xFFFFFFFF` 表示不带标签；`label_id` 是 `Identifier` |
| 34 | `LabeledStatement` | `[label_id, body_id]`；`label_id` 是 `Identifier`，`a: b: c;` 是两条嵌套的记录 |
| 35 | `SwitchStatement` | `[discriminant_id, cases_start, cases_count]`；每项是 `SwitchCase`，其中至多一个 `default` |
| 36 | `SwitchCase` | `[test_id, consequent_start, consequent_count]`，其中 `0xFFFFFFFF` 表示 `default` 子句；consequent 可以为空 |
| 37 | `TryStatement` | `[block_id, handler_id, finalizer_id]`，其中 `0xFFFFFFFF` 表示没有 `catch` 或 `finally`；`block_id` 与 `finalizer_id` 是 `BlockStatement`，`handler_id` 是 `CatchClause`，后两者至少有一个 |
| 38 | `CatchClause` | `[param_id, body_id]`，其中 `0xFFFFFFFF` 表示省略绑定（`catch {}`）；`param_id` 是 `Identifier`、`ArrayPattern` 或 `ObjectPattern`，`body_id` 是 `BlockStatement` |
| 39 | `WithStatement` | `[object_id, body_id]` |
| 40 | `ForStatement` | `[init_id, test_id, update_id, body_id]`，其中 `0xFFFFFFFF` 表示省略的部分；`init_id` 是 `VariableDeclaration` 或表达式 |
| 41 | `ForInStatement` | `[left_id, right_id, body_id]`；`left_id` 是只有一个声明符且没有初始化的 `VariableDeclaration`，或赋值目标 |
| 42 | `ForOfStatement` | `[left_id, right_id, body_id, is_await]`；`left_id` 与 `ForInStatement` 相同；`for await` 的 `is_await` 为 `1`，否则为 `0` |
| 43 | `FunctionExpression` | `[name_id, parameters_start, parameters_count, body_start, body_count, flags]`，匿名函数的 `name_id` 为 `0xFFFFFFFF`；`flags` 是位掩码，`1 = async`、`2 = generator`、`4 = type_parameters`、`8 = return_type`；`4` 或 `8` 置位时，TypeScript 类型参数与返回类型的节点 ID 依次（类型参数在前）存放在 extras 中紧挨参数列表之前。只有 TypeScript 会置这两位，JavaScript 函数没有它们；类型参数节点是 `TypeParameterList` |
| 44 | `ArrowFunctionExpression` | `[parameters_start, parameters_count, body_id, flags]`；`{ … }` 体的 `body_id` 是 `BlockStatement`，否则是表达式本身；`flags` 与 `FunctionExpression` 相同 |
| 45 | `ArrayExpression` | `[elements_start, elements_count]`；空位是 `Elision` |
| 46 | `ObjectExpression` | `[properties_start, properties_count]`；每个属性是 `Property` 或 `SpreadElement` |
| 47 | `Property` | `[key_id, value_id, kind, computed]`，其中 `1 = init`、`2 = shorthand`、`3 = method`、`4 = get`、`5 = set`，`computed` 为 `0` 或 `1`；简写属性的 `value_id` 等于 `key_id`，或是左侧为该键的 `AssignmentPattern`；方法与访问器的值是 `FunctionExpression` |
| 48 | `SpreadElement` | `[argument_id]`；用于数组字面量、对象字面量和调用实参 |
| 49 | `Elision` | `[]`，六个字都是零；范围是后一个逗号处的空范围 |
| 50 | `ArrayPattern` | `[elements_start, elements_count]`；元素是目标、`AssignmentPattern`、`Elision` 以及最后的 `RestElement` |
| 51 | `ObjectPattern` | `[properties_start, properties_count]`；每个属性是 `Property`（`init` 或 `shorthand`）或最后的 `RestElement` |
| 52 | `AssignmentPattern` | `[left_id, right_id]`；带默认值的目标 |
| 53 | `RestElement` | `[argument_id]`；用于模式和参数列表 |
| 54 | `ThisExpression` | `[]` |
| 55 | `NewExpression` | `[callee_id, arguments_start, arguments_count]`；省略实参的 `new callee` 列表为空 |
| 56 | `NewTarget` | `[]` |
| 57 | `AwaitExpression` | `[argument_id]` |
| 58 | `YieldExpression` | `[argument_id, delegate]`，没有操作数的 `yield` 的 `argument_id` 为 `0xFFFFFFFF`；`yield*` 的 `delegate` 为 `1`，否则为 `0` |
| 59 | `ClassDeclaration` | `[decorators_id, name_id, super_class_id, body_start, body_count, flags]`，没有装饰器时 `decorators_id`、没有 `extends` 时 `super_class_id` 为 `0xFFFFFFFF`，`export default class {}` 的 `name_id` 也为 `0xFFFFFFFF`；`decorators_id` 是 `DecoratorList`，有它时范围从首个 `@` 开始，`@` 在 `export` 之前时也是；类体的每个元素是 `MethodDefinition`、`PropertyDefinition`、`StaticBlock` 或（TypeScript）`IndexSignature`，`;` 元素不保留。`flags` 是位掩码，`4 = abstract`、`8 = declare`；`1 = type_parameters`、`2 = implements` 标出依次存放在 extras 中类体列表之前的 TypeScript 节点：`TypeParameterList` 与 `implements` 的 `HeritageClause`。`extends B<T>` 的 `super_class_id` 是 `ExpressionWithTypeArguments`；范围从首个装饰器或修饰符开始 |
| 60 | `ClassExpression` | `[decorators_id, name_id, super_class_id, body_start, body_count, flags]`，没有装饰器时的 `decorators_id`、匿名 class 的 `name_id` 与没有 `extends` 时的 `super_class_id` 为 `0xFFFFFFFF`；装饰器、类体与 `flags` 与 `ClassDeclaration` 相同 |
| 61 | `MethodDefinition` | `[decorators_id, key_id, value_id, kind, flags]`，其中 `1 = constructor`、`2 = method`、`3 = get`、`4 = set`；`decorators_id` 与 `ClassDeclaration` 相同；`key_id` 与 `Property` 相同；`value_id` 是匿名 `FunctionExpression`；`flags` 是位掩码，`1 = static`、`2 = computed`，以及 TypeScript 的修饰符 `8 = public`、`16 = protected`、`32 = private`、`128 = override`、`256 = abstract` 与 `1024 = optional`（`m?()`） |
| 62 | `PropertyDefinition` | `[decorators_id, key_id, value_id, flags]`，没有初始值的字段的 `value_id` 为 `0xFFFFFFFF`；`decorators_id`、`key_id` 与 `flags` 与 `MethodDefinition` 相同，`flags` 另有 `4 = accessor`、`64 = readonly`、`512 = declare`；可选字段的 `?` 在它的 `AnnotatedBinding` 中 |
| 63 | `Super` | `[]`；只作成员访问的对象或调用的 callee（TypeScript 中也可以是 `new` 的 callee） |
| 64 | `StaticBlock` | `[body_start, body_count]`；类体中的 `static { … }` 块 |
| 65 | `PrivateIdentifier` | `[origin, start, byte_length]`；`#name` 的名称，不含 `#`（范围包括 `#`），用作私有成员的键、成员访问的属性或 `in` 的左操作数 |
| 66 | `TemplateLiteral` | `[quasis_start, quasis_count, expressions_start, expressions_count]`；quasis 是 `TemplateElement`，比替换多一个，按源码顺序与替换交替 |
| 67 | `TemplateElement` | `[origin, start, byte_length, cooked_origin, cooked_start, cooked_byte_length]`：先是 raw 值，再是 cooked 值，缺省（带标签模板中的 NotEscapeSequence）时 origin 为 `2`；范围不含 `` ` ``、`${`、`}` |
| 68 | `TaggedTemplateExpression` | `[tag_id, quasi_id]`；`quasi_id` 是 `TemplateLiteral` |
| 69 | `RegExpLiteral` | `[origin, start, byte_length, flags]`；两个 `/` 之间的 pattern 源码；`flags` 是位掩码，`1 = d`、`2 = g`、`4 = i`、`8 = m`、`16 = s`、`32 = u`、`64 = v`、`128 = y` |
| 70 | `BigIntLiteral` | `[origin, start, byte_length]`；去掉后缀 `n` 与数字分隔符、保留进制前缀的数字，交给 `BigInt()` 即得其值 |
| 71 | `ChainExpression` | `[expression_id]`，包住整条可选链，`expression` 是链的最后一环；链在括号与运算符处结束 |
| 72 | `ImportExpression` | `[phase, source_id, options_id, optional]`，其中 `1 = evaluation` 是 `import(…)`，`2 = source` 是 `import.source(…)`，`3 = defer` 是 `import.defer(…)`；没有 `options` 的调用中 `options_id` 为 `0xFFFFFFFF`；`optional` 只在 TypeScript 的 `import.defer?.(…)` 中为 `1`，外面总有 `ChainExpression` |
| 73 | `ImportMeta` | `[]` |
| 74 | `ImportDeclaration` | `[phase, specifiers_start, specifiers_count, source_id, attributes_id]`，没有 `with` 的声明中 `attributes_id` 为 `0xFFFFFFFF`；`phase` 为 `1 = evaluation` 是普通导入，`2 = source` 是 `import source x from 'm'`，`3 = defer` 是 `import defer * as ns from 'm'`，`4 = type` 是 TypeScript 的 `import type …`；各项是按源码顺序排列的 `ImportDefaultSpecifier`、`ImportNamespaceSpecifier` 与 `ImportSpecifier`，`import 'm'` 与 `import {} from 'm'` 的都为空；`source_id` 是 `StringLiteral`，TypeScript 中还可以是任意表达式，`attributes_id` 是 `WithClause` |
| 75 | `ImportSpecifier` | `[imported_id, local_id, type_only]`；`imported_id` 是 `Identifier`（任意 IdentifierName）或 `StringLiteral`；省略 `as` 时 `local_id` 等于 `imported_id`；TypeScript 的内联 `type` 修饰符（`{ type a }`）中 `type_only` 为 `1`，Span 从 `type` 开始 |
| 76 | `ImportDefaultSpecifier` | `[local_id]` |
| 77 | `ImportNamespaceSpecifier` | `[local_id]`；Span 从 `*` 开始 |
| 78 | `WithClause` | `[attributes_start, attributes_count]`；`with { … }` 中的 `ImportAttribute` 节点，只要写了 `with` 就有这个节点（可以为空） |
| 79 | `ImportAttribute` | `[key_id, value_id]`；`key_id` 是 `Identifier`（任意 IdentifierName）或 `StringLiteral`，`value_id` 是 `StringLiteral` |
| 80 | `ExportNamedDeclaration` | `[declaration_id, specifiers_start, specifiers_count, source_id, attributes_id, type_only]`；有声明（`VariableDeclaration`、`FunctionDeclaration`、`ClassDeclaration`，TypeScript 中还有 `InterfaceDeclaration`、`TypeAliasDeclaration`、`EnumDeclaration`、`ModuleDeclaration` 与 `export import a = b` 的 `ImportEqualsDeclaration`）时说明符为空，`source_id` 与 `attributes_id` 为 `0xFFFFFFFF`；否则 `declaration_id` 为 `0xFFFFFFFF`，各项是 `ExportSpecifier`，`source_id` 是 `from` 之后的模块说明符，同 `ImportDeclaration`（没有 `from` 时为 `0xFFFFFFFF`），`attributes_id` 是 `WithClause`（只在 `from` 之后）；TypeScript 的 `export type { … }` 中 `type_only` 为 `1` |
| 81 | `ExportDefaultDeclaration` | `[declaration_id]`；`FunctionDeclaration` 或 `ClassDeclaration`（名称可以省略），或者表达式 |
| 82 | `ExportAllDeclaration` | `[exported_id, source_id, attributes_id, type_only]`；`exported_id` 是 `* as name` 中的 `Identifier`（任意 IdentifierName）或 `StringLiteral`，`export *` 时为 `0xFFFFFFFF`；`source_id` 同 `ImportDeclaration`，`attributes_id` 是 `WithClause` 或 `0xFFFFFFFF`；TypeScript 的 `export type * …` 中 `type_only` 为 `1` |
| 83 | `ExportSpecifier` | `[local_id, exported_id, type_only]`；两者都是 `Identifier`（任意 IdentifierName）或 `StringLiteral`；省略 `as` 时 `exported_id` 等于 `local_id`；`type_only` 同 `ImportSpecifier` |
| 84 | `NonNullExpression` | `[expression_id]`，TypeScript 的 `expression!`；在可选链中时位于 `ChainExpression` 之内 |
| 85 | `DecoratorList` | `[decorators_start, decorators_count]`；一个 class 或类元素的 `Decorator` 节点，按源码顺序排列，不为空 |
| 86 | `Decorator` | `[expression_id]`；范围包括 `@` |
| 87 | `TypeReference` | `[name_id, type_arguments_start, type_arguments_count]`；`name_id` 是 `Identifier` 或 `QualifiedName` |
| 88 | `QualifiedName` | `[left_id, right_id]`，类型中的限定名 |
| 89 | `ThisType` | `[]`，`this` 类型 |
| 90 | `LiteralType` | `[literal_id]`；字面量节点，或操作数是数字、BigInt 的 `UnaryExpression` `-` |
| 91 | `ArrayType` | `[element_id]` |
| 92 | `TupleType` | `[elements_start, elements_count]`；各项是类型、`NamedTupleMember`、`OptionalType` 或 `RestType` |
| 93 | `NamedTupleMember` | `[name_id, type_id, optional, rest]`；`name?: T` 的 `optional` 为 1，`...name: T` 的 `rest` 为 1 |
| 94 | `OptionalType` | `[type_id]`，元组的可选元素 `T?` |
| 95 | `RestType` | `[type_id]`，元组的剩余元素 `...T` |
| 96 | `UnionType` | `[types_start, types_count]`；有前导 `\|` 时可以只有一项 |
| 97 | `IntersectionType` | `[types_start, types_count]`；有前导 `&` 时可以只有一项 |
| 98 | `ParenthesizedType` | `[type_id]` |
| 99 | `AnnotatedBinding` | `[binding_id, type_id, flags]`；TypeScript 中带类型注解或 `?`、`!` 标记的绑定，放在原绑定的位置（变量、参数、剩余参数的 argument、`catch` 参数，以及 `PropertyDefinition` 的 `key`）；`binding_id` 是 `Identifier`、模式、`ThisExpression` 或属性名；只有 `?` 时 `type_id` 为 `0xFFFFFFFF`；flags：`1 = optional`，`2 = definite` |
| 100 | `TypeAliasDeclaration` | `[name_id, type_parameters_id, type_id, declare]`；TypeScript 的类型别名 `type name<T> = type;`；`type_parameters_id` 是 `TypeParameterList`，没有时为 `0xFFFFFFFF`；`type A = intrinsic` 中 `type_id` 是种类为 `intrinsic` 的 `KeywordType`；带 `declare` 修饰符时 `declare` 为 `1` |
| 101 | `EnumDeclaration` | `[name_id, members_start, members_count, is_const, declare]`；TypeScript 的枚举；各项是 `EnumMember`；`const enum` 的 `is_const` 为 `1`，带 `declare` 修饰符时 `declare` 为 `1` |
| 102 | `EnumMember` | `[name_id, initializer_id, computed]`；`name_id` 是 `Identifier`（可以是保留字）、`StringLiteral`、`NumberLiteral`、`BigIntLiteral` 或 `PrivateIdentifier`，`computed` 为 `1` 时是 `[ … ]` 中的表达式；没有 `=` 时 `initializer_id` 为 `0xFFFFFFFF` |
| 103 | `ModuleDeclaration` | `[name_id, attributes_id, body_id, keyword, declare]`，其中 `1 = namespace`、`2 = module`、`3 = global`；TypeScript 的 `namespace N {}`、`module N {}`、`module "m" {}` 或 `global {}`；`name_id` 是 `Identifier`（`global` 也是），`module` 之后也可以是 `StringLiteral`；`attributes_id` 是 `module "m" with { type: "css" }` 中的 `TypeLiteral`，没有时为 `0xFFFFFFFF`；`body_id` 是 `ModuleBlock`，点分名称 `A.B` 中是内层的 `ModuleDeclaration`（Span 从 `B` 开始，`declare` 为 `0`），`declare module "m";` 中为 `0xFFFFFFFF`；带 `declare` 修饰符时 `declare` 为 `1` |
| 104 | `ModuleBlock` | `[body_start, body_count]`；`ModuleDeclaration` 的 `{ … }` 体 |
| 105 | `TypeParameterList` | `[parameters_start, parameters_count]`；TypeScript 的类型参数 `<T, U>`，不为空；Span 包括 `<` 与 `>` |
| 106 | `TypeParameter` | `[name_id, constraint_id, default_id, flags]`；`name extends constraint = default`，没有约束或默认值时为 `0xFFFFFFFF`；flags：`1 = const`、`2 = in`、`4 = out` |
| 107 | `ImportEqualsDeclaration` | `[name_id, reference_id, type_only]`；TypeScript 的 `import name = reference;`；`name_id` 是 `Identifier`；`reference_id` 是 `require("m")` 的 `ExternalModuleReference`，或 `Identifier`、`QualifiedName`；`import type name = …` 中 `type_only` 为 `1` |
| 108 | `ExternalModuleReference` | `[source_id]`；`ImportEqualsDeclaration` 中的 `require(source)`，`source_id` 同 `ImportDeclaration` |
| 109 | `ExportAssignment` | `[expression_id]`；TypeScript 的 `export = expression;` |
| 110 | `MethodSignature` | `[key_id, parameters_start, parameters_count, kind, modifiers, flags]`；接口或对象类型中的方法或访问器签名；`key_id`、`modifiers` 与 `PropertySignature` 相同，访问器签名的 `modifiers` 另有 `8 = static`、`16 = public`、`32 = protected`、`64 = private`、`128 = override`；`kind` 为 `2 = method`、`3 = get` 或 `4 = set`；`flags` 带 `FunctionExpression` 的 `type_parameters`、`return_type` 位，对应节点存放在 extras 中参数之前 |
| 111 | `CallSignature` | `[parameters_start, parameters_count, flags]`；调用签名 `(…): T`，签名布局同 `MethodSignature` |
| 112 | `ConstructSignature` | `[parameters_start, parameters_count, flags]`；构造签名 `new (…): T`，同 `CallSignature` |
| 113 | `IndexSignature` | `[parameter_id, type_id, modifiers]`；`parameter_id` 是带类型注解的 `AnnotatedBinding`；没有类型注解时 `type_id` 为 `0xFFFFFFFF`；`modifiers` 与 `PropertySignature` 相同（只有 `readonly`），class 中另有 `8 = static` |
| 114 | `TypeLiteral` | `[members_start, members_count]`；对象类型 `{ … }`，成员与 `InterfaceDeclaration` 相同 |
| 115 | `HeritageClause` | `[types_start, types_count]`；接口的 `extends` 或 class 的 `implements` 列表；名称是 `TypeReference`，其他各项是表达式，如 `CallExpression`、`ExpressionWithTypeArguments` |
| 116 | `FunctionType` | `[parameters_start, parameters_count, flags]`；函数类型 `<T>(…) => R`，签名布局同 `MethodSignature`，总有返回类型 |
| 117 | `ConstructorType` | `[parameters_start, parameters_count, flags, is_abstract]`；构造类型 `new (…) => R`，同 `FunctionType`；`abstract new` 的 `is_abstract` 为 1 |
| 118 | `TypeOperator` | `[operator, type_id]`；`1 = keyof`、`2 = unique`、`3 = readonly` |
| 119 | `InferType` | `[type_parameter_id]`；`infer X extends C`，`TypeParameter` 只有名称与可选的约束 |
| 120 | `IndexedAccessType` | `[object_id, index_id]`；`T[K]` |
| 121 | `ConditionalType` | `[check_id, extends_id, true_type_id, false_type_id]`；`A extends B ? C : D` |
| 122 | `MappedType` | `[type_parameter_id, name_type_id, type_id, readonly, optional]`；`{ readonly [K in C as N]?: T }`；`TypeParameter` 的约束是 `C`；没有 `as` 或类型注解时对应 ID 为 `0xFFFFFFFF`；两个修饰符为 `0 = none`、`1 = present`、`2 = +`、`3 = -` |
| 123 | `TypeQuery` | `[name_id, type_arguments_start, type_arguments_count]`；`typeof a.b<T>`；`name_id` 是 `Identifier` 或 `QualifiedName`，`.` 之后可以是 `PrivateIdentifier` |
| 124 | `ImportType` | `[argument_id, attributes_id, qualifier_id, type_arguments_start, type_arguments_count, is_typeof]`；`typeof import('m', { with: … }).A<T>`；`attributes_id` 是 `WithClause`，它与 `qualifier_id` 没有时为 `0xFFFFFFFF` |
| 125 | `TemplateLiteralType` | `[quasis_start, quasis_count, types_start, types_count]`；带替换的模板字面量类型，`quasis` 是 `TemplateElement`，比类型多一项 |
| 126 | `TypePredicate` | `[name_id, type_id, asserts]`；`x is T`、`asserts x`、`asserts x is T`；`name_id` 是 `Identifier` 或 `ThisType`；`asserts x` 的 `type_id` 为 `0xFFFFFFFF` |
| 127 | `ExpressionWithTypeArguments` | `[expression_id, type_arguments_start, type_arguments_count]`；TypeScript 中 class 的 `extends` 之后的 `B<T>`、实例化表达式 `f<T>`，以及带类型实参的调用、`new` 与带标签模板的被调用者或标签 |
| 128 | `ModifiedParameter` | `[decorators_id, parameter_id, modifiers]`；TypeScript 的参数属性或带装饰器的参数，包住原来的参数节点；没有装饰器时 `decorators_id` 为 `0xFFFFFFFF`；`modifiers` 使用 `MethodDefinition` 与 `PropertyDefinition` 的位（可访问性、`readonly`、`override`） |
| 129 | `AsExpression` | `[expression_id, type_id]`；TypeScript 的 `expression as T`，包括 `as const`，其中的 `const` 是 `TypeReference` |
| 130 | `SatisfiesExpression` | `[expression_id, type_id]`；TypeScript 的 `expression satisfies T` |
| 131 | `TypeAssertion` | `[type_id, expression_id]`；TypeScript 的尖括号类型断言 `<T>expression` |
| 132 | `NamespaceExportDeclaration` | `[name_id]`；TypeScript 声明文件的 `export as namespace N;` |
| 133 | `JsxElement` | `[opening_id, children_start, children_count, closing_id]`；JSX 元素 `<a …>children</a>` 或 `<a … />`（只在 JSX 与 TSX 中）；`opening_id` 是 `JsxOpeningElement`；子节点是 `JsxText`、`JsxExpressionContainer`、`JsxSpreadChild`、`JsxElement` 或 `JsxFragment`；`closing_id` 是 `JsxClosingElement`，自闭合元素为 `0xFFFFFFFF` |
| 134 | `JsxOpeningElement` | `[name_id, type_arguments_start, type_arguments_count, attributes_start, attributes_count, self_closing]`；开始标签；小写字母开头或含 `-` 的标签名是 `JsxIdentifier`，其余名称是作引用的 `Identifier`，此外还可以是 `ThisExpression`、`JsxNamespacedName` 或表示 `A.B` 的 `StaticMemberExpression`；类型实参只在 TSX 中出现；属性是 `JsxAttribute` 或 `JsxSpreadAttribute` |
| 135 | `JsxClosingElement` | `[name_id]`；结束标签 `</name>`，名称的形式同开始标签 |
| 136 | `JsxFragment` | `[children_start, children_count]`；`<>children</>`，子节点同 `JsxElement` |
| 137 | `JsxAttribute` | `[name_id, value_id]`；`name`、`name="…"`、`name={…}` 或 `name=<element />`；`name_id` 是 `JsxIdentifier` 或 `JsxNamespacedName`；`value_id` 是 `StringLiteral`（不解析 `\` 转义，可以跨行，HTML 字符引用已解码）、`JsxExpressionContainer`、`JsxElement` 或 `JsxFragment`，没有值时为 `0xFFFFFFFF` |
| 138 | `JsxSpreadAttribute` | `[argument_id]`；属性中的 `{...argument}` |
| 139 | `JsxExpressionContainer` | `[expression_id]`；子节点或属性值 `{expression}`；空的子节点 `{}`、`{/* 注释 */}` 的 `expression_id` 为 `0xFFFFFFFF` |
| 140 | `JsxSpreadChild` | `[expression_id]`；子节点中的 `{...expression}` |
| 141 | `JsxText` | `[origin, start, byte_length]`；标签之间的文本，含空白与换行，HTML 字符引用已解码；原文是节点的 Span |
| 142 | `JsxIdentifier` | `[origin, start, byte_length]`；JSX 中不作引用的名称：属性名、命名空间名的两部分，以及小写字母开头或含 `-` 的标签名；可以含 `-` |
| 143 | `JsxNamespacedName` | `[namespace_id, name_id]`；`namespace:name`，两部分都是 `JsxIdentifier` |

tag 编号和 payload 布局以 `crates/unos-parser/src/nodes.rs` 中的节点清单为唯一来源。测试会核对本表每行开头的 payload 字名与清单生成的一致，以及 `js/wire.mjs` 中的布局表和编码表与清单一致；设置 `UNOS_BLESS=1` 运行测试可重新生成读取器的表。JavaScript 读取器按这些表通过 `DataView` 遍历记录，遇到未知节点 tag 或枚举编码会报错。`js/estree.mjs` 的构造函数、`js/nodes.mjs` 的节点表与新建节点的函数，以及 `js/nodes.d.ts` 的类型由 `crates/unos-parser/src/estree/table.rs` 的映射表按同样的方式生成与核对。

## 许可证

以 [MIT 许可证](LICENSE) 发布。`crates/unos/examples/bench_parse/corpus/` 下的基准输入来自其他项目，沿用各自的许可证，见各目录中的 `LICENSE`。

## 规范验证和待支持项

JavaScript 的首个固定规范基准是 [ECMA-262 第 17 版（ES2026）](https://tc39.es/ecma262/2026/)，标识符的 Unicode 数据基准独立固定为 Unicode 18.0.0。JavaScript 长期范围包括 parser 职责内的全部适用词法规则、Script 和 Module 语法及早期错误。严格与非严格模式分别验证，Annex B 的浏览器兼容规则单独跟踪。JavaScript 模式支持 Script 代码（非严格，或经严格模式指令成为严格）和严格 Module 代码，包括 import/export 声明与全部早期错误。ES2026 之后的提案（如 `using`、decorators、phase import）不在当前基准内：JavaScript 模式默认按语法错误拒绝，开启 `ParseOptions::proposals` 中对应的开关后接受。

TypeScript parser 跟随 [microsoft/TypeScript `main`](https://github.com/microsoft/TypeScript/tree/main/tsc) 上的 Go 实现（TypeScript 7 起），语法预期参考[官方手册](https://www.typescriptlang.org/docs/handbook/2/everyday-types.html#interfaces)、`tsc/internal` 源码以及 `tsc/testdata` 中的编译器测试和基线。tsc 的结论取决于类型信息或编译选项时，单看语法无法排除的写法一律接受。类型检查、类型推断，以及把 TypeScript 转成 JavaScript，都不在项目范围内；计划中的跨文件分析只解析相对路径，其他模块由调用方提供解析函数。

每实现一条规则，补充最小正例、边界和适用反例。修复解析问题时保留最小复现；合法而项目尚未实现的语法记为待支持。Lexer、parser 和早期错误测试分开组织，每层再按语法功能划分。正例检查相关的 token、AST 节点、字面量值或源码范围，反例检查诊断是否命中目标规则。区分语法错误和纯类型错误，不能仅因类型不匹配而判定解析失败。新增 AST 节点时，同步检查并适配 wire 格式、读取端及相关测试。

语言模式边界与 Script/Module、严格与非严格上下文分别验证。例如，类型注解在 JavaScript 模式下应被拒绝，在 TypeScript 模式下应在 AST 中表达。为 TSX 中 JSX 与泛型等歧义、声明文件规则添加专门用例，分别跟踪 JavaScript、TypeScript、JSX/TSX 和声明文件中的适用规则。

JavaScript 用 ECMA-262 确定预期，用 Test262 补充用例。本地 Rust 用例提取上游用例的测试意图，手写为最小用例（例如从 [test/language/literals/null/null-with-unicode.js](https://github.com/tc39/test262/blob/main/test/language/literals/null/null-with-unicode.js) 提取的 `\uXXXX` 反例）；上游 fixture 本身由下文的 `test262` 示例执行。

TypeScript 与 JSX/TSX 从 `main` 上的官方 [TypeScript 编译器测试](https://github.com/microsoft/TypeScript/tree/main/tsc/testdata/tests/cases)中筛选解析相关用例，包括声明文件用例。初期提取测试意图，手写最小 Rust 用例；不把纯类型检查诊断作为解析失败预期。

Test262 由 `test262` 示例直接读取固定提交的原始 fixture 统计通过率，fixture 不进入仓库；判定规则见该示例的模块注释。ES2026 范围内的用例目前全部通过。JavaScript 的规则覆盖由 `rule_coverage` 示例统计，TypeScript、JSX/TSX 与声明文件的由 `ts_rule_coverage` 统计。TypeScript 官方用例由 `ts_cases` 示例读取 TypeScript `main` 固定提交的检出，与 `.errors.txt` 基线中的语法类诊断比较，按验收线分别统计通过率；结论取决于类型信息或编译选项，以及 JavaScript 用例中 tsc 与 ECMA-262 不同、已逐个核实的用例，列在 `ts_cases/differences.rs`，不计入通过率。判定规则与获取用例的命令见该示例。ESTree 的形状由 `estree_snapshots` 示例与 [parser-test-suite `6be67a6d`](https://github.com/yuku-toolchain/parser-test-suite/tree/6be67a6d6ca54e98b7e97ce574713ea8f0b8816a) 中由 Oxc 生成的快照对照；快照不是规范，经核实不以快照为准的文件列在 `estree_snapshots/differences.rs`。需要在仓库中保留上游用例时，应逐批引入上游 fixture（Test262 按固定提交，TypeScript 记录来源 `main` 的提交号），保留上游路径、原文和许可，并按 fixture 元数据选择语言模式及相关解析上下文。分别跟踪 JavaScript、TypeScript、JSX/TSX 和声明文件的适用规则覆盖、适用用例通过率和待支持项。Test262 与 TypeScript 官方用例的结果分开统计，Test262 通过率不代表 TypeScript 覆盖。各项最终规范验收均要求适用规则有验证、适用用例全部通过、待支持项清零；上游测试的覆盖缺口用本地用例补齐。

与 Yuku 对比性能时，输入与实际工作量须一致，两边产物相同才能比较。原生解析与 AST 构建，应与 wire 序列化、传输及可能的 JavaScript 对象构建分别衡量；一条路径的成绩不能代替另一条路径的速度。
