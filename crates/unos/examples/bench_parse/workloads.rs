//! `bench_parse` 与 CodSpeed 基准（`crates/unos-bench/benches/parse.rs`）共用的固定输入。

pub mod stages;

use unos_parser::{Language, ParseOptions, SourceType};

pub struct Workload {
  pub name: &'static str,
  pub source: String,
  pub options: ParseOptions,
}

pub fn build_workloads() -> Vec<Workload> {
  let javascript = ParseOptions::default().with_language(Language::JavaScript);
  let typescript = ParseOptions::default().with_language(Language::TypeScript);
  let module = javascript.with_source_type(SourceType::Module);
  let typescript_module = typescript.with_source_type(SourceType::Module);
  let arithmetic = "var a = b + c * d;\n".repeat(20_000);
  // 不写分号，每条语句靠换行或 `}` 前的自动分号插入结束；与对应的有分号输入对照。
  let arithmetic_asi = "var a = b + c * d\n".repeat(20_000);
  // 短注释走频繁切换 token 的路径；长块分别覆盖找到首个换行前、后的扫描。
  let short_comments = "var a = b /*注*/; // tail\n".repeat(64);
  let long_comment_body = "abcdefgh".repeat(512);
  let comments = format!(
    "{short_comments}//{long_comment_body}\n/*{long_comment_body}*/\n/*\n{long_comment_body}*/\n"
  )
  .repeat(64);
  let long_ascii = "The quick brown fox jumps over the lazy dog; ".repeat(6);
  let long_cjk = "长字符串主体按块跳过，非 ASCII 字节不必解码。".repeat(6);
  let long_digits = "1234567890".repeat(4);
  let long_name = "abcdefghij".repeat(6);
  let long_literals = format!(
    "var a = '{long_ascii}', b = \"{long_ascii}\", c = '{long_cjk}';\n\
     var d = '{long_ascii}\\n{long_ascii}', \\u0061{long_name} = {long_digits} + 0x{long_digits};\n\
     var e = {long_digits}.{long_digits} + 1_{long_digits};\n"
  )
  .repeat(1_000);
  let functions_asi = "function f(a, b, c) { return a }\n".repeat(20_000);
  // Module 是严格模式代码，会对每个函数检查参数重名；Script 不检查，用作对照。函数名各不相同：
  // Module 顶层的函数声明是词法声明，同名会报 `Redeclaration`（ES2026 §16.2.1.1）。
  let functions: String = (0..20_000)
    .map(|i| format!("function f{i}(a, b, c) {{ return a; }}\n"))
    .collect();
  let parameters: Vec<String> = (0..20_000).map(|i| format!("p{i}")).collect();
  let many_parameters = format!("function f({}) {{ return p0; }}\n", parameters.join(", "));
  // TypeScript 中每个 `<`、`<<` 都要经类型实参前瞻；与同一输入的 JavaScript 对照。
  let relational = "a = i < n ? x << 2 : y >>> 1, b >= c;\n".repeat(20_000);
  // TypeScript 的非空断言：成员链、调用、可选链与赋值目标中的后缀 `!`，各自生成 NonNullExpression。
  let non_null = "a!.b = c.d!(e!)!, f?.g!.h, i![0]!++;\n".repeat(20_000);
  // TypeScript 的类型断言：`as`、`as const`、`satisfies` 与关系运算同级，断言之后还要检查下一个
  // 运算符是否结合更紧（microsoft/TypeScript#63527）。
  let assertions =
    "a = b as T, c = [d] as const, e = f + g as U satisfies V, h = (i as W) * j;\n".repeat(20_000);
  // TypeScript 表达式中的类型实参：调用、`new`、实例化表达式与带标签模板保留类型实参；`i < n`、
  // `a < b > c` 先过有界前瞻，`a < b, c > d` 试探解析后回退为比较。
  let type_arguments = concat!(
    "a = f<T>(b), c = new C<D, E[]>(), g = h.i<J | K>, l = m<N>`o`, p = q?.r<S>(t);\n",
    "for (i = 0; i < n; i++) u = v < w > x, y = (z < a, b > c);\n",
  )
  .repeat(10_000);
  // TypeScript 表达式开头的 `<`：尖括号类型断言与泛型箭头函数。`<T>(a)` 先试探泛型箭头，`)` 之后
  // 不是 `=>` 时回退为断言。
  let angle_brackets = concat!(
    "a = <T>b, c = <U[]>d.e, f = <T>(g) + 1, h = <V>-i;\n",
    "j = <T>(k: T): T => k, l = async <T, U>(m, n?: U) => m, o = <const T extends P>(q) => q;\n",
  )
  .repeat(10_000);
  let lexical =
    "function f(a) { let b = a, c; { const d = b; var e = d; } const g = e; }\n".repeat(10_000);
  // 类型注解的各个位置：变量、函数与方法的参数和返回类型、类字段、catch 参数与箭头函数。最后一行
  // 的前两个条件表达式在 `?` 分支中试探返回类型，分别回退和成立。
  let annotations = concat!(
    "let a: string = b, c!: D<E>, f: G.H[] | null = g;\n",
    "function i(this: J, k: number, l?: M, n: [o: P, q?: R] = s, ...t: U[]): V<W> { return k; }\n",
    "class X { y: Z = a; static b?: C; d!: 'e' | 1; f(g: H, { i }: J): void {} }\n",
    "try { a(); } catch (e: unknown) { b((c: D, d?: E): F => c, async (g): Promise<H> => g); }\n",
    "i = j ? (k) : l => m; n = o ? (p): Q => p : r; s = t ? (u) : v;\n",
  )
  .repeat(1_500);
  // 每个标签都要在外层标签中查重，`break`、`continue` 的标签从内向外查找；`a: b: c:` 是一条
  // 标签链，`continue a` 经过整条链确认它标记循环。TypeScript 还要检查标签之后是否为声明
  // （TS1344），用同一输入对照。
  //
  // 引入时的 CI 基准（`1baf814` 对比 `9a01488`，run 46011162888）：labels-js 解析 12.81 ms、
  // labels-ts 12.80 ms，编码均 1.03–1.04 ms，Arena 均 28630912 B；TS 的声明检查在噪声内。
  // 基线不含这两个场景，总 Ir 解析 +22.65%、编码 +17.86% 全部来自新增输入；其余 22 个场景
  // 的耗时整体变化在 ±1% 内，Arena 不变。
  let labels = concat!(
    "outer: while (a) { inner: do { if (b) continue outer; if (c) break inner; d(); } while (e) }\n",
    "a: b: c: while (f) { block: { if (g) break block; continue a; } }\n",
  )
  .repeat(10_000);
  // 每个 `case` 测试表达式之后按 `:` 结束子句语句列表；CaseBlock 是一个词法作用域，JavaScript
  // 在 `}` 处查重（含跨子句的 `let`），`break` 同时检查循环与 `switch` 上下文。TypeScript
  // 不记录声明名，用同一输入对照。
  //
  // 引入时的 CI 基准（`185e6d0` 对比 `84824fb`，run 46097264325）：switch-js 解析 10.90 ms、
  // switch-ts 10.85 ms，编码均 0.95 ms，Arena 均 28090240 B；JS 的声明名查重在噪声内。
  // 基线不含这两个场景，总 Ir 解析 +16.92%、编码 +15.44% 全部来自新增输入；两个提交间解析器
  // 代码未变，其余 24 个场景解析 -1.95%、编码 +1.41%（几何平均）按采样噪声处理，Arena 不变。
  let switches = concat!(
    "switch (a) { case 1: case 2: f(); break; case b + c: let d = e; g(d); break; default: h(); }\n",
    "while (i) switch (j) { case k: continue; default: { break; } }\n",
  )
  .repeat(10_000);
  // `try` 的三个块各走一次块语句；带参数的 catch 块结束时，JavaScript 还要在声明名表中查找与
  // 参数同名的 `let` 和 `var`，TypeScript 改为扫描块的直接语句。省略绑定的 catch 走普通块路径。
  let tries = concat!(
    "try { a(); let b = c; } catch (e) { const d = e; f(d); var g; } finally { h(); }\n",
    "while (i) try { if (j) break; } catch { continue; }\n",
  )
  .repeat(10_000);
  // `with` 只在非严格 Script 中合法（ES2026 §14.11.1），严格代码在关键字处即报错，没有 TS 对照。
  // 对象表达式与体各走一次条件与语句路径，循环内的 `with` 保留 `continue` 上下文。
  let withs = concat!(
    "with (a) { b = c; with (d.e) f(); }\n",
    "while (g) with (h) if (i) continue; else j();\n",
  )
  .repeat(10_000);
  // `using`、`await using`（提案 explicit-resource-management）：每条声明要前瞻一到两个 token，
  // 夹杂 `using` 作标识符的语句。只用 TypeScript：它不看提案开关，JavaScript 开启后走同一路径。
  let usings = concat!(
    "async function f(a) { using b = a; await using c = b, d = c; { using e = d; } using[a]; }\n",
    "for (using g of h) for (using i = g;;) break; async () => { for (await using j of k) ; };\n",
  )
  .repeat(10_000);
  // `for` 的三种形式：普通 `for` 的初始化在 `[~In]` 中解析，`let` 头部建立块作用域（JavaScript
  // 在体结束时查重），for-in/of 的左侧走声明或赋值目标检查；括号中的 `in` 恢复 `[+In]`。
  let fors = concat!(
    "for (let i = 0, n = a.length; i < n; i++) { b += a[i]; if (c) continue; }\n",
    "for (var k in o) for (const v of o[k]) f(v, (k in p));\n",
    "for (x.y of z) ; for (;;) break;\n",
  )
  .repeat(10_000);
  // 箭头函数与函数表达式：`(` 与 `async` 在赋值层先按 cover 解析，看到 `=>` 后把各项改作参数；
  // 没有 `=>` 的括号表达式和 `async(…)` 调用走同一入口。JavaScript 对箭头参数总是查重，
  // TypeScript 不查，用同一输入对照。
  let arrows = concat!(
    "var f = (a, b) => a + b, g = x => { return x; }, h = async (y) => y, k = async z => z;\n",
    "var m = function (a) { return (a); }, n = async function named() {}, p = (q, r) * async(s);\n",
  )
  .repeat(10_000);
  // 数组与对象字面量、解构：字面量先按表达式解析，遇到 `=` 或 for-of 再原地改写为模式；
  // 绑定模式（声明、参数、catch）直接解析。TypeScript 额外检查对象字面量的重复属性名，
  // JavaScript 对非简单参数列表查重，用同一输入对照。
  let literals = concat!(
    "var o = { a: 1, 'b': [c, , ...d], [e]: f, g, h() { return h; }, get i() {}, ...j };\n",
    "[a, b.c, ...d] = e; ({ f, g: [h = 1], ...i } = j);\n",
    "var { k, l: { m = 2 }, ...n } = o, [p, , [q], ...r] = s;\n",
    "function t({ u, v = w }, [x, y] = z, ...rest) {} for (const [a, b] of c) try {} catch ({ d }) {}\n",
  )
  .repeat(5_000);
  // 严格模式指令、`this`、`new` 与 `new.target`：JavaScript 的 Script 中每个函数体以严格模式
  // 指令开头，要切换严格模式并追溯校验函数名与参数；TypeScript 始终严格，指令只是表达式语句，
  // 用同一输入对照。`new` 的 callee 是成员链，实参属于最内层的 `new`。
  let constructors = concat!(
    "function C(a, b) { 'use strict'; this.a = new.target ? new D(a).e : new new F()(b); }\n",
    "var o = { m() { return new this.G(...a, this[b]); } }, n = new H;\n",
  )
  .repeat(10_000);
  // import 声明的各种形状：默认、命名（含 `as` 与字符串导入名）、命名空间、只有模块说明符，以及
  // import attributes。绑定名各不相同：它们都是 Module 顶层的词法名，在退出顶层时排序查重。
  // TypeScript 的 Module 用同一输入对照（不记录声明名，也不查 attribute 键）。
  let imports: String = (0..10_000)
    .map(|i| {
      format!(
        "import d{i}, {{ a{i}, b as c{i}, 'e' as e{i} }} from './m{i}.js' with {{ type: 'json' }};\n\
         import * as ns{i} from \"./n{i}.js\";\nimport './side{i}.js';\n"
      )
    })
    .collect();
  // phase import 的声明与调用：`source`、`defer` 要前瞻一到两个 token，夹杂以它们为名的默认导入。
  // 只用 TypeScript：它不看提案开关，JavaScript 开启后走同一路径。
  let phase_imports: String = (0..10_000)
    .map(|i| {
      format!(
        "import source s{i} from './s{i}.wasm';\nimport defer * as d{i} from './d{i}.js';\n\
         import defer, {{ a as a{i} }} from './a{i}.js';\n\
         import.source('./s{i}.wasm').then(f); import.defer('./d{i}.js', o);\n"
      )
    })
    .collect();
  // export 声明的各种形状：带声明的导出、`export { … }`（含 `as` 与字符串导出名）、re-export、
  // `export *`、`export * as` 与 import attributes。导出名与本地名都很多：退出顶层时 ExportedNames
  // 与 ExportedBindings 走散列排序的长名单。最后一条是匿名的 `export default`。TypeScript 的 Module
  // 用同一输入对照（不查导出名与本地名）。
  let mut exports: String = (0..10_000)
    .map(|i| {
      format!(
        "export const a{i} = {i}, {{ b{i}, c: [c{i}] }} = o;\nexport function f{i}() {{}}\n\
         export class C{i} {{}}\nlet d{i};\nexport {{ d{i}, d{i} as 'e{i}', f{i} as g{i} }};\n\
         export {{ x as h{i}, default as i{i} }} from './m{i}.js' with {{ type: 'json' }};\n\
         export * from './n{i}.js';\nexport * as ns{i} from './n{i}.js';\n"
      )
    })
    .collect();
  exports.push_str("export default async function () {}\n");
  // async 函数声明、AwaitExpression 与 `for await`：参数默认值中的 async 箭头经过 cover 括号的
  // `await` 记录段，`await` 记录在函数边界清空；Module 顶层也是 `[+Await]`。函数名各不相同：
  // Module 顶层的函数声明是词法声明。TypeScript 的 Module 用同一输入对照。
  let awaits: String = (0..10_000)
    .map(|i| {
      format!(
        "async function f{i}(a, b = async (c) => await c) {{ for await (const x of a) await x; \
         const d = await (a, b); return (await b)(d) + await a.e; }}\nx = await y;\n"
      )
    })
    .collect();
  // generator 与 YieldExpression：`yield` 在赋值层识别，操作数是否存在取决于下一个 token；
  // 参数默认值中的箭头函数经过 cover 括号的参数记录段，generator 方法走对象字面量的 `*` 分支。
  // TypeScript 用同一输入对照。
  let generators = concat!(
    "function* g(a, b = (c) => c) { yield; yield a; const d = yield* g(a, b); return yield d + 1; }\n",
    "var o = { *m(x) { while (x) x = yield x; }, async *n() { yield await this; } }, h = function* () {};\n",
  )
  .repeat(10_000);
  // class 声明与 class 表达式：类体在严格模式中解析，成员先经 `static`、`get`、`set`、`async`
  // 前瞻；字段初始值是独立的上下文（JavaScript 还检查 `arguments`），constructor 与 static
  // `prototype` 按名称检查，`super` 按方法与派生类 constructor 的上下文检查，static 块是独立的
  // var 作用域；私有名称在类体结束时查重、解析引用（JavaScript）。类名是词法声明，
  // 各不相同。TypeScript 不查这些名称与 `super` 的位置，用同一输入对照。
  let classes: String = (0..10_000)
    .map(|i| {
      format!(
        "class C{i} extends B {{ constructor(a) {{ super(a); this.a = a; }} static s = 1; x = this.a + 1; \
         get y() {{ return super.y; }} set y(v) {{}} *g() {{ yield 1; }} async m(b) {{ await super.m(b); }} \
         static [k] = () => this; static {{ let t = this.s; }} #p = 1; #q() {{ return #p in this && this.#p; }} }}\n\
         var e = class {{ 'n'() {{}} async *h() {{}} }};\n"
      )
    })
    .collect();
  // 装饰器与 `accessor` 字段（提案 decorators）：class 声明、class 表达式与各种成员上的装饰器。只用
  // TypeScript：它不看提案开关，JavaScript 开启后走同一路径。
  let decorators: String = (0..10_000)
    .map(|i| {
      format!(
        "@a @b.c('x', {{ d: 1 }}) class D{i} {{ @e accessor f = 1; @g() static accessor #h; @i @j.k m(n) {{ return n; }} \
         @(o) get p() {{ return this.f; }} @q r; s = 2; }}\n\
         t = @u class {{ @v static w() {{}} }};\n"
      )
    })
    .collect();
  // TypeScript 的 class 扩展：类型参数与 heritage、成员修饰符、参数属性、重载与索引签名。
  let typescript_classes: String = (0..5_000)
    .map(|i| {
      format!(
        "export abstract class S{i}<T, U = T> extends B<T> implements I<T>, N.J {{ private readonly a: T; static b?: U; \
         protected static override c = 1; [k: string]: T; constructor(private readonly d: T, public e?: U) {{ super(d); }} \
         public m(a: T): void; public m(a: U): void; public m(a) {{ this.a = a; }} abstract n?(): T; protected get o(): U {{ return this.e; }} }}\n\
         declare class D{i} {{ private x; m(): void; }}\n"
      )
    })
    .collect();
  // 函数体、块与 `case` 子句中的函数声明：var 名、词法名与 Annex B.3.2.4 的非严格重名。
  let nested_functions: String = (0..10_000)
    .map(|i| {
      format!(
        "function outer{i}(a) {{ function inner(b) {{ return a + b; }}          {{ function block() {{ return 1; }} function block() {{ return 2; }} let x = inner(block()); }}          switch (a) {{ case 1: function c() {{}} }} async function* g() {{ yield await a; }} return inner; }}\n"
      )
    })
    .collect();
  vec![
    Workload {
      name: "arithmetic-js",
      source: arithmetic.clone(),
      options: javascript,
    },
    Workload {
      name: "arithmetic-mjs",
      source: arithmetic.clone(),
      options: module,
    },
    Workload {
      name: "arithmetic-ts",
      source: arithmetic,
      options: typescript,
    },
    Workload {
      name: "asi-js",
      source: arithmetic_asi,
      options: javascript,
    },
    Workload {
      name: "comments-js",
      source: comments,
      options: javascript,
    },
    Workload {
      name: "escaped-js",
      source: concat!(r"var \u0061 = \u0062 + c;", "\n").repeat(20_000),
      options: javascript,
    },
    // 原文字符串走 `scan_string` 的字节循环并零拷贝借用源码；含转义的字符串还要校验
    // 转义并按区间解码进字符串池。
    //
    // 引入时的 CI 基准（`2bdc60c` 对比 `03f6926`，run 45977638148）：本场景解析 10.05 ms、
    // 编码 1.39 ms、Arena 28446592 B；19 个原有场景解析 −2.36%、编码 +0.36%，Arena 不变。
    // 总 Ir 约 +6.2%，基线不含本场景，上涨应主要来自新增场景，CI 未提供分场景 Ir 佐证。
    Workload {
      name: "strings-js",
      source: concat!(
        r"var a = 'plain ascii text', b = '中文字符串', c = 'x\ny\u{41}z\x42 tail';",
        "\n"
      )
      .repeat(20_000),
      options: javascript,
    },
    // 含孤立代理项的字符串与模板：先按 UTF-8 解码，遇到孤立代理项后撤销并改走冷路径写入 WTF-8 池；
    // wire 编码在节点记录写完后另行补上 origin 3 的偏移。
    Workload {
      name: "surrogates-js",
      source: concat!(
        r"var a = 'x\uD800y', b = '\uDC00\uD83D', c = `\uDE00${a}`, d = 'ok\n';",
        "\n"
      )
      .repeat(20_000),
      options: javascript,
    },
    // 模板走 parser 驱动的 `}` 重扫：原文借用源码，含转义的元素解码 cooked 进字符串池，带标签模板
    // 接在成员链之后。
    Workload {
      name: "templates-js",
      source: concat!(
        "var a = `plain text ${b} and ${c + d}`, e = tag`x${f}y`, g = `esc\\n\\u{41} ${h}`;",
        "\n"
      )
      .repeat(20_000),
      options: javascript,
    },
    // 表达式开头的 `/` 重扫为正则字面量（含字符类中的 `/` 与 flags 校验），与除号交替出现；第二行
    // 覆盖 pattern 校验：命名分组与引用、量词、转义、`\p{…}`、v 模式集合运算与修饰符。
    Workload {
      name: "regexp-js",
      source: concat!(
        r"var a = /ab+c/gi, b = /[/\]]+x/u, c = d / e / f, g = h(/=/y);",
        "\n",
        r"var i = /^(?<y>\d{4})-(?<m>\d{2})\k<m>(?:[a-z_$][\w$]*|\x41\u{1F600})+$/u, ",
        r"j = /[\p{L}--[a-z]]\p{Script=Greek}(?i:x)|\1(.)/v;",
        "\n"
      )
      .repeat(10_000),
      options: javascript,
    },
    Workload {
      name: "interface-ts",
      source: "interface I { a: string; b: number; c: boolean }\n".repeat(10_000),
      options: typescript,
    },
    Workload {
      // 接口与对象类型的各种成员：可选、`readonly`、方法、调用、构造、索引与访问器签名，以及 `extends`。
      name: "type-members-ts",
      source: concat!(
        "interface I<T> extends A.B<T>, C { readonly a?: string; 'b': { c: T[]; d?(): void };",
        " m<U>(x: U, y?: T): U; (a: T): void; new (): I<T>; [k: string]: unknown;",
        " get e(): number; set e(v: number) }\n",
      )
      .repeat(4_000),
      options: typescript,
    },
    Workload {
      // 复合类型：函数与构造类型、条件类型与 `infer`、类型运算符、索引访问、映射类型、`typeof`、
      // `import()`、模板字面量类型与类型谓词。
      name: "composite-types-ts",
      source: concat!(
        "type F<T> = (a: T, b?: () => void) => a is T; type N = abstract new <U>(x: U) => U;",
        " type C<T> = T extends (infer U extends string)[] ? U : T extends A<infer V> ? V : never;",
        " type M<T> = { readonly [K in keyof T as `get${K & string}`]?: T[K] };",
        " type Q = typeof a.b | import('m').D<(readonly string[])>;\n",
      )
      .repeat(4_000),
      options: typescript,
    },
    Workload {
      name: "functions-js",
      source: functions.clone(),
      options: javascript,
    },
    Workload {
      name: "asi-return-js",
      source: functions_asi,
      options: javascript,
    },
    Workload {
      name: "functions-mjs",
      source: functions.clone(),
      options: module,
    },
    Workload {
      name: "functions-ts",
      source: functions,
      options: typescript,
    },
    Workload {
      name: "members-js",
      source: "var a = b.c[d](e, f.g);\n".repeat(20_000),
      options: javascript,
    },
    // 可选链的三种开头与链内普通后缀；与 members-js 对照。
    Workload {
      name: "optional-chains-js",
      source: "var a = b?.c.d?.[e]?.(f, g?.h);\n".repeat(20_000),
      options: javascript,
    },
    Workload {
      name: "params-mjs",
      source: many_parameters,
      options: module,
    },
    Workload {
      name: "exprstmt-js",
      source: "a.b(c + d);\n".repeat(20_000),
      options: javascript,
    },
    Workload {
      name: "blocks-js",
      source: "{ f(a); { g(b) } ; }\n".repeat(20_000),
      options: javascript,
    },
    Workload {
      name: "control-js",
      source: "if (a) { while (b) { if (c) break; d(); } } else throw e;\ndo f(); while (g)\n"
        .repeat(10_000),
      options: javascript,
    },
    Workload {
      name: "assign-js",
      source: "a = b ? c : d, e.f += g;\n".repeat(20_000),
      options: javascript,
    },
    Workload {
      // 十进制整数、小数、指数、十六进制与数字分隔符；含分隔符时取值需先去掉 `_`。
      name: "numbers-js",
      source: "var a = 12345 + 3.14159 + 6.02e23 + 0xFF_FF + 1_000_000 + .5;\n".repeat(20_000),
      options: javascript,
    },
    // 长字面量：字符串主体与数字主体的整段跳过，以及含转义的长字符串、长标识符按无转义区间
    // 整段拷贝解码。现有场景的字面量只有十几个字节，看不出按块扫描的收益。
    Workload {
      name: "long-literals-js",
      source: long_literals,
      options: javascript,
    },
    // JavaScript 模式记录声明名，并在含词法声明的块和函数体结束时查重；块内的 var 名上传到
    // 函数体后再查一次。TypeScript 不记录，用同一输入对照。
    //
    // 引入时的 CI 基准（`399950a` 对比 `079780f`，run 45982253288 两次运行，Ir 一致、耗时
    // 相差 1–4 个百分点，下同取重跑）：lexical-js 解析 8.81 ms、lexical-ts 8.66 ms，编码均
    // 1.09 ms，Arena 30678848 B。总 Ir 解析 +16.90%、编码 +13.52%，基线不含这两个场景且
    // functions-* 输入已变，CI 未提供分场景 Ir 佐证。functions-* 改用不同函数名后源码变长，
    // Arena 按源码长度预留而 +13.04%；不记录声明名的 functions-ts 解析 +7.89%，可视为输入
    // 变化的份额，functions-js +17.55%、functions-mjs +26.64%（Module 顶层 2 万个词法名排序
    // 查重）。输入不变的 asi-return-js +10.61%，是 Script 中每个函数名和参数各记一项的开销。
    // 其余场景解析在 ±4% 内。待查：编码逻辑未变，members-js、relational-*、escaped-js 编码
    // 却两次都 +45%～+55%，exprstmt-js、blocks-js、assign-js 约 +21%～+27%，疑为代码布局变化。
    Workload {
      name: "lexical-js",
      source: lexical.clone(),
      options: javascript,
    },
    Workload {
      name: "lexical-ts",
      source: lexical,
      options: typescript,
    },
    Workload {
      name: "using-ts",
      source: usings,
      options: typescript,
    },
    Workload {
      name: "annotations-ts",
      source: annotations,
      options: typescript,
    },
    Workload {
      name: "labels-js",
      source: labels.clone(),
      options: javascript,
    },
    Workload {
      name: "labels-ts",
      source: labels,
      options: typescript,
    },
    Workload {
      name: "switch-js",
      source: switches.clone(),
      options: javascript,
    },
    Workload {
      name: "switch-ts",
      source: switches,
      options: typescript,
    },
    Workload {
      name: "try-js",
      source: tries.clone(),
      options: javascript,
    },
    Workload {
      name: "try-ts",
      source: tries,
      options: typescript,
    },
    Workload {
      name: "with-js",
      source: withs,
      options: javascript,
    },
    Workload {
      name: "for-js",
      source: fors.clone(),
      options: javascript,
    },
    Workload {
      name: "for-ts",
      source: fors,
      options: typescript,
    },
    Workload {
      name: "relational-js",
      source: relational.clone(),
      options: javascript,
    },
    Workload {
      name: "relational-ts",
      source: relational,
      options: typescript,
    },
    Workload {
      name: "non-null-ts",
      source: non_null,
      options: typescript,
    },
    Workload {
      name: "assertions-ts",
      source: assertions,
      options: typescript,
    },
    Workload {
      name: "type-arguments-ts",
      source: type_arguments,
      options: typescript,
    },
    Workload {
      name: "angle-brackets-ts",
      source: angle_brackets,
      options: typescript,
    },
    Workload {
      name: "arrows-js",
      source: arrows.clone(),
      options: javascript,
    },
    Workload {
      name: "arrows-ts",
      source: arrows,
      options: typescript,
    },
    Workload {
      name: "literals-js",
      source: literals.clone(),
      options: javascript,
    },
    Workload {
      name: "literals-ts",
      source: literals,
      options: typescript,
    },
    Workload {
      name: "new-this-js",
      source: constructors.clone(),
      options: javascript,
    },
    Workload {
      name: "new-this-ts",
      source: constructors,
      options: typescript,
    },
    Workload {
      name: "generators-js",
      source: generators.clone(),
      options: javascript,
    },
    Workload {
      name: "generators-ts",
      source: generators,
      options: typescript,
    },
    Workload {
      name: "classes-js",
      source: classes.clone(),
      options: javascript,
    },
    Workload {
      name: "classes-ts",
      source: classes,
      options: typescript,
    },
    Workload {
      name: "decorators-ts",
      source: decorators,
      options: typescript,
    },
    Workload {
      name: "class-members-ts",
      source: typescript_classes,
      options: typescript,
    },
    Workload {
      name: "nested-functions-js",
      source: nested_functions.clone(),
      options: javascript,
    },
    Workload {
      name: "nested-functions-ts",
      source: nested_functions,
      options: typescript,
    },
    Workload {
      name: "await-mjs",
      source: awaits.clone(),
      options: module,
    },
    Workload {
      name: "await-ts",
      source: awaits,
      options: typescript_module,
    },
    Workload {
      name: "imports-mjs",
      source: imports.clone(),
      options: module,
    },
    Workload {
      name: "imports-ts",
      source: imports,
      options: typescript_module,
    },
    Workload {
      name: "phase-imports-ts",
      source: phase_imports,
      options: typescript_module,
    },
    Workload {
      name: "exports-mjs",
      source: exports.clone(),
      options: module,
    },
    Workload {
      name: "exports-ts",
      source: exports,
      options: typescript_module,
    },
    Workload {
      // 声明文件：顶层逐条检查修饰符与 ambient 规则。
      name: "declaration-file-dts",
      source: format!(
        "export as namespace Lib;\n{}",
        concat!(
          "export declare function f<T>(a: T, b?: string): T;\n",
          "export interface I { a: string; m(x: number): void }\n",
          "export declare class C { private x; constructor(a: number); m(): void; readonly k = 1 }\n",
          "declare const v = 1, w: I;\n",
          "declare namespace N { var a: number; function g(): void }\n",
        )
        .repeat(4_000)
      ),
      options: ParseOptions::default().with_language(Language::TypeScriptDeclaration),
    },
    Workload {
      // JSX 的文本与属性字符串，少数含 HTML 字符引用；真实 TSX 场景中文本很少。
      name: "jsx-text-tsx",
      source: concat!(
        "a = <p class=\"note wide\" title='Terms &amp; conditions'>\n",
        "  The quick brown fox jumps over the lazy dog.\n",
        "  <b>Total:</b>&nbsp;{total} items &#123;x&#x7D; &hellip;\n",
        "</p>;\n",
      )
      .repeat(10_000),
      options: ParseOptions::default().with_language(Language::Tsx),
    },
    // 真实代码：长标识符、缩进与注释的比例与合成场景不同，后者多是单字母名称。原样取自 three.js
    // `157f0885b8428b5ffe8f6f7309b2d6f59faa1497` 的 `src/renderers/WebGLRenderer.js`（MIT，许可见
    // 同目录 `LICENSE`）。Yuku 在 CodSpeed 上跟踪同一提交的同一文件（`native parse
    // three/WebGLRenderer.js`），可以直接对比。
    Workload {
      name: "three-webgl-renderer-mjs",
      source: include_str!("corpus/three/WebGLRenderer.js").to_owned(),
      options: module,
    },
    // 以下三个是 npm 发布包中的原文件，许可见各自目录，写法互不相同，避免只针对一个文件调优。
    // react-dom 19.3.1 的 `cjs/react-dom-client.development.js`（MIT）：1.2 MB，严格模式 Script，
    // ES5 风格的函数与长 `switch`。
    Workload {
      name: "react-dom-development-js",
      source: include_str!("corpus/react-dom/react-dom-client.development.js").to_owned(),
      options: javascript,
    },
    // pdfjs-dist 6.5.438 的 `build/pdf.mjs`（Apache-2.0）：0.9 MB，class、私有成员与 async 密集。
    Workload {
      name: "pdfjs-mjs",
      source: include_str!("corpus/pdfjs/pdf.mjs").to_owned(),
      options: module,
    },
    // d3 7.9.2 的 `dist/d3.min.js`（ISC）：压缩代码，几乎没有空白，名称只有一两个字母。
    Workload {
      name: "d3-min-js",
      source: include_str!("corpus/d3/d3.min.js").to_owned(),
      options: javascript,
    },
    // 以下三个是真实的 TypeScript 与 TSX，原样取自上游仓库，许可见各自目录。提交与 Yuku 的
    // `test/projects/manifest.ts` 相同，可以与它在 CodSpeed 上的同名场景直接对比。
    // TypeScript `050880ce59e30b356b686bd3144efe24f875ebc8` 的 `src/compiler/checker.ts`（Apache-2.0）：
    // 3.2 MB，一个函数中嵌套两千多个带类型注解的函数。
    Workload {
      name: "typescript-checker-ts",
      source: include_str!("corpus/typescript/checker.ts").to_owned(),
      options: typescript_module,
    },
    // zod `004d800c9e3cd4c79930f55aa4ad080225b22efd` 的 `packages/zod/src/v4/core/schemas.ts`（MIT）：
    // 176 KB，接口、泛型与类型实参密集。
    Workload {
      name: "zod-schemas-ts",
      source: include_str!("corpus/zod/schemas.ts").to_owned(),
      options: typescript_module,
    },
    // excalidraw `1919728724a1b71af73cb7e6d2d1a418a1415b1c` 的
    // `packages/excalidraw/components/App.tsx`（MIT）：423 KB，一个大型 class 组件，类型注解与 JSX 混用。
    Workload {
      name: "excalidraw-app-tsx",
      source: include_str!("corpus/excalidraw/App.tsx").to_owned(),
      options: ParseOptions::default()
        .with_language(Language::Tsx)
        .with_source_type(SourceType::Module),
    },
  ]
}
