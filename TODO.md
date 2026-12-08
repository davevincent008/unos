# TODO：AST / lexer / parser 缺口

本文件只做导航与排序，不是规范清单。当前支持的语法以 README 为准，待支持的具体输入以 pending 测试为准，规则出处写在测试注释里（见 `AGENTS.md`）。每完成一项就打勾（`[ ]` 改为 `[x]`），不删除该项，并把对应 pending 用例迁为正例。

现状：能解析顶层 `var`、`function`、TS `interface`，函数体内的 `var`、`return`，语句列表中的 `let`、`const`（含 JS 模式下的重复声明早期错误），顶层 async 函数与 generator 声明、`await` 表达式（async 函数体与 Module 顶层，含 `for await`）与 `yield` 表达式，任意位置的表达式语句、空语句和块语句，`if`/`else`、`while`、`do`–`while`、`for`/`for-in`/`for-of`、`switch`、`try`（标识符或省略的 catch 绑定）、非严格 Script 中的 `with`、`throw`、`debugger` 和不带标签的 `break`/`continue`，以及字面量（数字含小数、指数、进制前缀、分隔符、BigInt 与遗留前导零形式；字符串含遗留八进制转义，严格代码中拒绝；模板字面量含带标签模板；正则字面量含 pattern 语法与早期错误）、标识符、括号、成员访问 `a.b`、`a[b]`、调用、可选链 `a?.b`、除私有名称 `#x in o` 外的二元运算（TS 中可能是类型实参的 `<` 报 `Unsupported`）、前缀一元运算 `+ - ! ~ typeof void delete`（含严格模式 `delete` 标识符的早期错误）和 `++ --`，以及赋值（含复合与逻辑赋值）、条件和逗号表达式，函数表达式（普通与 `async`）和箭头函数（含 async 箭头），以及 `this`、`new`、`new.target`、`import()`、`import.meta` 和序言指令中的严格模式指令，以及 class 声明与 class 表达式（方法、访问器、字段、`static {}` 块、私有成员、`super` 与 `#x in o`；TS 专有成员语法除外），以及任何语句列表中的嵌套与块级函数声明（含 Annex B.3.1 标签内与 B.3.3 `if` 子句中的函数声明），以及 Module 顶层的 import 与 export 声明（含 import attributes 与导出的早期错误）。标签语句与带标签的 `break`/`continue`（含标签集早期错误）也已支持。 Annex B.3 的语法放宽（catch 参数同名 `var`、for-in 头部的 `var` 初始值）已支持。TS 的非空断言 `a!` 已支持。

## P0 缺陷：合法输入被报成语法错误

以下均已实测，`is_syntax_error()` 为 `true`，违反“合法但未实现须报 `Unsupported`”的约定。先改报 `Unsupported` 并补 pending 用例，功能实现后迁为正例。

| | 输入 | 模式 | 当前诊断 |
|---|---|---|---|
| [x] | `var a = async function () {};`、`var a = async x => x;` | 全部 | `UnexpectedToken`，`async` 被当作标识符 |
| [x] | `var f = (a): number => a;` | TS | `UnexpectedToken`，`)` 后的 `:` 未处理 |
| [x] | `var a = ++eval(1).x;`、`var a = ++arguments(0).x;` | TS、JS Module | `RestrictedUpdateIdentifier`，操作数未解析完就校验 |
| [x] | `var a = ++"x"(0).y;`、`var a = ++(1)(0).x;` | JS | `InvalidUpdateTarget`，原因同上 |
| [x] | `function f(` 换行 `--> c` 换行 `){}` | JS Script（Annex B） | `UnexpectedToken`，HTML 注释未识别 |
| [x] | `var f = (public a) => 1;`、`(readonly a) => 1` | TS | `ReservedWordAsIdentifier` 或 `UnexpectedToken`，修饰符被当作表达式 |
| [x] | `if (async x => x) {}`（全部）；`if (a as boolean) {}`、`while (a satisfies T) {}`、`do {} while (a as boolean)`、`if ((a): T => a) {}`（TS） | 全部 / TS | `UnexpectedToken { expected: RParen }`，`parenthesized_condition` 调用 `expect(RParen)` 而非 `expect_after_expression(RParen)`；`f(a as T)`、`(a as T)` 等其他位置已正确报 `Unsupported` |
| [x] | `var f = (a, public b) => 1;`、`(a, readonly b) => 1`、`(a, override b) => 1` | TS | `ReservedWordAsIdentifier` 或 `UnexpectedToken`，`at_modifier_arrow_parameter` 只检查 `(` 后首项，未覆盖逗号后的后续参数 |
| [x] | `interface await {}` | TS Script | `ReservedWordAsIdentifier { name: "interface" }`：`at_interface_declaration` 只认 `TokenKind::Ident`，漏掉 `TokenKind::Await`，于是 `interface` 被当作标识符引用，按严格模式保留字拒绝 |

已核对：`var f = (await) => 1;` 在 TS/JS Module 中报 `Unsupported(ExpressionStart(Await))`，不属于本表；其合法性待 `await` 上下文实现时对照 ES2026 与 tsc 再定。

已核对：TS `function f(public a) {}` 的 TS2369 由 checker 的 `checkParameter` 报告，不是语法诊断；现报 `Unsupported`，待参数属性实现后接受。

## P1 基础设施

各项随首个使用方落地，不提前空建。

- [ ] AST 布局：`FunctionDeclaration` 载荷已用满 `NodeData` 的 24 字节（async、generator 已打包进 `FunctionFlags`）；类型参数、返回类型需改用子节点或 extras，布尔修饰符（`async`、`generator`、`readonly`、`declare`、`static`、`abstract`、`override` 等）打包为位标志，保持 `size_of::<NodeData>() <= 24` 与 wire 6 个 payload 字限制；class 成员的 `static`、计算属性名先落为 `ClassElementFlags`，TS 修饰符以后追加到同一位标志（见“class 语法”第 A 步）
- [ ] 子节点列表支持空位（数组 elision，如 `NO_NODE` 哨兵），更多节点支持可选子节点（`Option<NodeId>` 已借 `NonZeroU32` 压缩为 4 字节）；空位已用零载荷的 `Elision` 节点表示，可选子节点待做
- [ ] Arena：补测试验证外部 `Bump::reset()` 后的多文件批处理复用（其余纪律见 `AGENTS.md`）
- [x] 顶层与函数体共用 `statement_list` 解析语句列表
- [ ] 名称与语法上下文：`in`、`yield`、`await`、`return`、`default`、strict、类、`super`、`new.target`、`static {}`、ambient；严格模式（含严格模式指令的切换）、`[Await]`（Module 顶层）、`[Yield]`、`new.target` 已是 `Context` 位，`Context::YIELD` 在 generator 的参数与函数体中设置；类与 `static {}` 已新增 `CLASS_FIELD`、`NO_ARGUMENTS` 两位（“class 语法”第 A 步），`super` 已新增 `SUPER_PROPERTY`、`SUPER_CALL`（第 B 步），`static {}` 已新增 `STATIC_BLOCK`（第 C 步）
- [x] cover grammar：对象/数组字面量与模式、括号表达式与箭头参数、`async (...)` 调用与 async 箭头头（见 `parser/expression/arrow.rs`、`parser/expression/literal.rs` 与 `parser/pattern.rs`；字面量原地改写为模式，延迟早期错误以 `CoverError` 标量记录）
- [ ] 回溯检查点：以纯标量水位线 O(1) 回滚 lexer、当前 token、`node_data`、`node_spans`、extras、字符串池、`Scratch` 中的各栈、上下文、深度；限定回溯范围并禁止失败路径堆分配
- [ ] `ParseError` 体积：现为 40 字节（`ParseErrorKind` 含 `String`），每层 `Result<NodeId, ParseError>` 都经内存返回。原型把 `kind` 改为 `Box` 后解析 Ir -0.42%，但每个错误都要堆分配，与上一条“失败路径禁止堆分配”冲突；随回溯检查点一起改为不含 `String` 的小型 `Copy` 诊断（名称按 offset 惰性取回）
- [x] parser 驱动的重扫描：运算符位置的 `>`（合并成 `>=`、`>>` 等）
- [x] parser 驱动的重扫描：正则（`/`、`/=`）、模板续段（`}`），共用 `Lexer::rescan` 与 `Parser::rescan_current`
- [ ] parser 驱动的重扫描：类型中 `<<` / `<<=` 与 `??`（JSDoc `?`）的拆分、JSX 文本与属性
- [x] 嵌套深度覆盖块语句（与表达式共用计数）
- [x] 嵌套深度覆盖 `if`、`while`、`do`
- [ ] 嵌套深度覆盖其余嵌套语句（标签、`switch`、`try`、`with` 与 `for` 已计入）、复合表达式（数组、对象、函数、类、箭头、模板插值）、类型、模式和 JSX（数组、对象字面量、绑定模式、类与模板替换已计入）
- [x] JS 声明名表（`parser/scope.rs`）：在顶层、函数体和块检查 `LexicallyDeclaredNames` 查重及与 `VarDeclaredNames` 的冲突
- [x] 早期错误所需的标签集和私有名称表（标签集：`Parser::labels`；私有名称表：`parser/private_names.rs`）
- [ ] 惰性诊断位置换算：非热路径按需将 UTF-8 字节偏移换算为行列号与 UTF-16 偏移
- [ ] 语言选项扩展：支持 JSX、TSX 和声明文件（`.d.ts` / `.d.mts` / `.d.cts`）

## P2 Lexer

- [ ] 字节级快路径：ASCII 空白、注释、标识符、数字与字符串主体改为字节循环或按块跳过，转义按无转义区间整段拷贝（要求见 `AGENTS.md`“性能与体验规则”，以确定性基准验收）
- [x] 标点：`%` `&` `|` `^` `??`，以及相等、逻辑和对应的赋值组合
- [x] 标点：`.` `[` `]`
- [x] 标点：`?` `?.`
- [x] 标点：`<` `>`，以及关系、移位和移位赋值
- [x] 标点：`!` `~`
- [ ] 标点：`...` `@`（`...` 已完成）
- [x] 数字：小数、指数、`0x`/`0o`/`0b`、数字分隔符 `_` 的位置限制
- [x] 数字：BigInt（含进制前缀与禁止小数/指数/十进制前导零；值为去掉 `n` 与分隔符、保留进制前缀的文本，见 `BigIntLiteral`）
- [x] 字符串：`\b` `\f` `\v` `\0` `\xHH`、`NonEscapeCharacter`、`\u{…}`、续行（含 `\r\n`）与代理对
- [x] 字符串：孤立代理项（以 WTF-8 存入单独的池，wire origin 3；见 `StringRef`）
- [x] 模板字面量（`${` / `}` 切分、cooked/raw，及带标签模板允许无效转义使 `cooked` 为空而不报语法错误）
- [x] 正则字面量的词法与 flags（`[...]` 字符类内 `/` 不闭合、flags 去重与 `u`/`v` 互斥）
- [x] 正则 pattern 语法与早期错误（ES2026 §22.2.1，含 u/v 模式、命名分组、修饰符与 Annex B.1.2；见 `parser/regexp.rs`、`tests/regexp_pattern.rs`）
- [x] PrivateIdentifier（`#IdentifierName`，含转义与保留字属性名，及 `#constructor` 限制；见“class 语法”第 D 步）
- [x] 遗留八进制形式（ES2026 正文，非 Annex B）：§12.9.3 `LegacyOctalIntegerLiteral`、`NonOctalDecimalIntegerLiteral`（`00`/`0123`/`08`），§12.9.4 `LegacyOctalEscapeSequence`、`NonOctalDecimalEscapeSequence`（`\1`、`\00`、`\8`/`\9`）；严格模式按 §12.9.3.1、§12.9.4.1 早期错误拒绝，模板中一律不是合法转义
- [x] Annex B.1.1 HTML 风格注释：Script 中的 `<!--` 与行首 `-->`，含源码起点的 `-->`（见 `tests/comments.rs`）
- [ ] JSX 词法模式：`JsxText`、含连字符的 JSX 标识符、允许换行且不解析 `\` 转义的 JSX 属性字符串、HTML/XML 实体

## P3 JavaScript 表达式

- [x] 二元：减法、取模、相等、`in`、`instanceof`、位、逻辑、`??`，以及 `??` 的混用限制
- [x] 二元：关系 `<` `>` `<=` `>=`、移位与移位赋值（TS 中 `<` 用有界前瞻排除类型实参）
- [x] 二元：`#x in o`（仅限 `RelationalExpression` 左侧，不可加括号或独立出现，需外围类私有名称校验；见“class 语法”第 D 步）
- [x] 一元：`!` `~` `typeof` `void` `delete`，以及严格模式下 `delete` 标识符的早期错误
- [x] 一元：`await`（`async` 函数体与 Module 顶层；非 `async` 函数/非顶层中仍为标识符）；参数中的 `await` 早期错误已完成（`Parser::record_await`）；TS Script 顶层的 `await x` 随模块检测待定
- [x] 条件、逗号、赋值、复合赋值、逻辑赋值
- [x] 成员访问 `a.b`、`a[b]` 与调用 `f(a)`
- [x] 可选链（`?.b`、`?.[b]`、`?.(c)`、`?.#b` 及链式组合；早期错误：禁止 `new a?.b()`、赋值/更新目标、后接标签模板；见 `tests/optional_chaining.rs`）
- [x] `new`（已完成）、展开实参 `...`（已完成）、带标签模板（已完成）、`super`（`super()` / `super.prop` 上下文约束已完成，见“class 语法”第 B 步）、`import()`（含第 2 参 `options` 与尾逗号，已完成）、`import.meta`（JS 限 Module，已完成；TS 的 phase import `import.defer` / `import.source` 报 `Unsupported`）、`new.target`（已完成）；`import.defer` / `import.source` 未进入 ES2026，不在 JS 验收范围
- [x] `this`、数组字面量（elision 空位、spread、尾逗号）、对象字面量（简写、计算属性、方法/async/generator/getter/setter、spread、`__proto__` 重复属性早期错误）、模板字面量、正则字面量；`this`、数组与对象字面量（含 generator 方法）、模板字面量与正则字面量（含 pattern 语法）已完成
- [x] 函数表达式（普通、async 与 generator 已完成）、class 表达式（见“class 语法”第 A 步）、解构赋值（`AssignmentPattern` 与赋值目标早期错误）；解构赋值已完成
- [x] 箭头函数、async 箭头函数、async 函数、generator、`async function*`、`yield` / `yield*`（含 `[no LineTerminator here]` 与默认参数禁止 `yield`）；箭头函数、async 箭头、`async function` 表达式、顶层 async 函数声明、`await` 表达式、generator（含 `async function*` 与 generator 方法）与 `yield` / `yield*`（含参数中的 `YieldInParameters`）已完成

## P4 JavaScript 语句、声明与 Module

- [x] 表达式语句、空语句、块语句
- [x] 序言指令：严格模式指令 `"use strict"` 切换严格模式，对函数名和参数追溯校验，并拒绝非简单参数函数体内的 `"use strict"`
- [x] 语句列表中以标识符为绑定名的 `let`、`const`（`const` 必须初始化，词法绑定名禁止 `let`）
- [x] 解构绑定、参数默认值、rest 参数、参数尾逗号
- [x] `if`、`while`、`do`、`throw`、`debugger`，以及循环内不带标签的 `break`、`continue`；子句位置的声明按两种模式分别拒绝
- [x] 全部 `for` 形式（普通 `for` 含 `[In]` 上下文与 `let [` 前瞻、`for-in`、`for-of`、`for (async of ...)` 歧义）；解构头部与 `for-await-of` 已完成（TS Script 顶层的 `for await` 随模块检测待定），TS 头部的 `using` 随显式资源管理待支持
- [x] `switch`（跨 `case` 共享词法作用域查重、至多一个 `default`、`break` 合法而 `continue` 不合法）；子句中的函数与 class 声明随块级函数待支持
- [x] `try`（含可选 `catch` 绑定与 `catch` 作用域规则）；解构 catch 参数已完成，带类型注解的 catch 参数随类型注解待支持
- [x] `with`（严格模式禁止）
- [x] 标签语句与带标签的 `break`/`continue`（函数边界清空标签集、禁止嵌套同名标签、`continue label` 目标限制、严格/非严格 `LabelledItem`）
- [x] 嵌套与块级函数声明、async 与 generator 函数声明：任何语句列表中都可以出现，Script 顶层、函数体与 `static {}` 块中是 var 名，Module 顶层、块与 `case` 子句中是词法名，非严格块内普通函数声明重名按 Annex B.3.2.4、B.3.2.5 放宽
- [x] `class`：继承（`extends LeftHandSideExpression`）、方法、访问器、字段、私有成员、`static {}` 静态块，及 `constructor` / `static prototype` / 私有名称 / `delete this.#x` 等早期错误；分步计划见下文“class 语法”
- [x] `import` / `export`（default、命名、命名空间、字符串导出名、re-export）、import attributes（`with { ... }`）、top-level await，及 `ExportedNames` / `ExportedBindings` 早期错误（已完成，见 `tests/module_declarations.rs`；TS 专有的模块语法见 P5）
- [x] JS 重复声明早期错误：覆盖 `let`、`const` 与同一作用域中的词法声明、`var`、函数参数及 Module 顶层函数的名称冲突
- [ ] 其余早期错误：随 `class` 和块级函数补齐声明查重，并覆盖 `super`、解构与赋值目标；`class`、块级函数的声明查重与 `super` 已完成
- [x] Annex B.3（仅 JS；除 B.3.4 外只用于非严格代码）：B.3.1 标签内的函数声明（见 `tests/labels.rs`）、B.3.2 块级函数声明的重名放宽（B.3.2.4、B.3.2.5，见 `tests/nested_functions.rs`）、B.3.3 `if` 子句中的函数声明（见 `tests/control_flow.rs`）、B.3.4 catch 块中与参数同名的 `var`（不限严格性，见 `tests/try_statement.rs`）、B.3.5 `for (var x = … in …)` 初始值（见 `tests/for_statement.rs`）；B.3.2.1–B.3.2.3 的 var 提升属运行时语义，移到下文 semantic 小节

## P5 TypeScript

- [ ] 类型注解：变量（含 `using`/`await using`）、参数、返回值、类字段、确定赋值断言 `prop!: T`；可选参数、`this` 参数、参数属性修饰符、函数/方法/构造重载签名
- [ ] 基础类型：其余关键字（`any`、`unknown`、`never`、`void`、`undefined`、`null`、`symbol`、`bigint`、`object`、`intrinsic`）、`this` 类型、字面量（含负数 `-1` 与 BigInt `-1n`）、类型引用、限定名、数组、元组（含命名元素、可选元素 `?`、`...` rest）、联合与交叉（含前导 `|`/`&`）、括号
- [ ] 复合类型：函数/构造（含泛型与 `abstract new`）、对象类型、`keyof`、`typeof`（含 `typeof import(...)` 与带类型实参的 `typeof a<T>`）、`unique`、`readonly`、索引访问、条件与 `infer`（含 `infer X extends Y`）、映射类型（`+`/`-` 修饰符与 `as` 键重映射）、模板字面量类型、`import()`（含 import attributes）、类型谓词与 `asserts`、JSDoc 兼容类型文法及 `.ts` 中的拒绝诊断（如 TS8020）
- [ ] `interface`：类型参数、`extends`、可选与 `readonly` 属性、无类型注解属性、方法/调用/构造/索引签名、访问器（`get`/`set`）、字符串/数字/计算属性名及成员分隔规则；函数体与块内的接口
- [ ] 泛型与表达式：类型参数（含 `const` 类型参数、`in`/`out` 变型、约束与默认值）、类型实参（完整解析替代前瞻）、`as` / `as const`、`satisfies`、非空断言 `a!`、尖括号断言 `<T>x`、实例化表达式 `f<T>`、泛型箭头 `<T>(x: T) => x`（含回溯检查点与反退化测试）；非空断言 `a!` 已完成（`NonNullExpression`，见 `tests/non_null_assertion.rs`）
- [ ] TS 声明：`type`、`enum`（含 `const enum`）、`namespace`/`module`（含点分命名与简写模块）、`declare`、`global`、`abstract`；`using`、`await using`（tsc 支持，ES2026 未收录，JS 模式维持现状）
- [ ] `class` 扩展：`public`/`private`/`protected`/`readonly`/`override`/`declare`/`abstract` 修饰符、`implements`、索引签名、`accessor`、装饰器 `@dec`；JS class 落地后这些写法先在成员位置报 `Unsupported(ClassMember(..))`（见“class 语法”第 A 步）
- [ ] TS 模块语法：`import type` / `export type`（含内联 `type` 修饰符）、`import =`、`export =`、`export as namespace`
- [ ] 诊断与模式隔离：`tsc/internal` 中 scanner/parser、binder 语法类与 checker `checkGrammar*`/`grammarError*` 诊断；JS 模式下拒绝 TS 专有语法（`getAdditionalJSSyntacticDiagnostics`）

## P6 JSX/TSX 与声明文件

- [ ] JSX 元素与 Fragment：自闭合/配对元素、开闭标签名匹配校验、`<>...</>`、属性、spread 属性与子节点、命名空间名 `ns:tag`、成员名 `A.B`、表达式容器与空注释 `{/* ... */}`、`JsxText` 与实体
- [ ] TSX 歧义消解：带类型实参的 JSX 元素 `<Comp<T> />`、禁用 `<T>x` 尖括号断言、泛型箭头 `<T,>(x) => x` / `<T extends U>(x) => x` 与 JSX 的区分
- [ ] 声明文件（`.d.ts` / `.d.mts` / `.d.cts`）：ambient 上下文与放宽规则、禁止非声明语句/函数体/非常量初始值等语法类诊断

## P7 验收与性能基线

- [x] Test262 运行器（`crates/unos/examples/test262.rs`）：解析 frontmatter（`flags`、`negative.phase: parse`、`features` 过滤），按 ES2026 与 `is_syntax_error()` 严格统计通过率，按目录、feature、模式与失败原因汇总；panic 或超时以非零状态退出
- [x] 修复 Test262 暴露的误判：async 箭头参数中嵌套箭头的 `await`（`language/expressions/async-arrow-function/await-as-param-*-nested-arrow-parameter-position.js`、`early-errors-arrow-await-in-formals-default.js` 被误收；已修复），首行 `-->` HTML 风格注释（`annexB/language/comments/single-line-html-close-first-line-*.js` 被误拒；已修复）
- [ ] Test262 接入 CI：缓存固定提交的检出，跑运行器守住健壮性底线并记录通过率
- [ ] TS 官方用例运行器（用 Rust，沿用现有 Cargo 工作流）：按 `@filename` 扩展名与 `@` 选项选模式，解析 `.errors.txt` 过滤语法类诊断并统计通过率
- [ ] JavaScript、TypeScript、JSX/TSX、声明文件四条线各自的规则覆盖率与上游通过率统计，并清空全部 pending 测试
- [ ] 性能基线与对标：随新语法扩充 `bench_parse` workload（含大文件与复杂语法），在 GitHub CI（Callgrind `Ir`、交替采样耗时、Arena 内存）持续跟踪，并独立计量原生解析、wire 编码与 JS 读取，与 Yuku 进行等工作量对比

### 按调用方需要拆分 parse、semantic.check 和 semantic.analyze

三个入口已实现。只取 AST 的调用方可使用 `syntax::parse`，需要原有首错顺序的调用方继续使用一遍检查的根入口。

**性能基线。** 在 `5607ddf` 上，同机 Linux ARM64、Rust 1.100.0 release、Callgrind 3.24.0，24 个固定 JS 场景共 20,831,696 字节。临时关闭 JS 声明名记录与查重后，总解析 Ir 从 2,492,796,652 降到 2,405,465,131（−3.50%）。`functions-mjs`（2 万个不同名函数）降 15.38%，`lexical-js` 降 10.03%，`literals-js` 降 6.19%。严格形参查重仍执行，24 份合法输入的 wire 逐字节相同。这组数据只估计移走声明名工作的收益。补回独立检查后的总成本要另测。

| 入口 | 输入、产物和诊断 | 调用示例 |
|---|---|---|
| `syntax::parse` | 源码、arena、解析选项 → AST 及其语言模式和 Script/Module 信息。保留词法、文法、依赖解析现场的早期错误及实现上限诊断。成功取得 AST 后可继续运行任一语义阶段。 | 格式化、语法树遍历 |
| `semantic::check` | 接收已解析的树，只运行迁出的作用域规则，返回首个结构化诊断及 UTF-8 字节位置。作用域暂存可复用，检查完成后释放。 | 需要判定源码语法合法性的调用方、Test262 |
| `semantic::analyze` | 接收同一棵树，按需产出单文件作用域、声明、引用及其绑定关系，通过 `NodeId` 查询。显式启用检查时，在建模的同一次遍历中报告与 `check` 相同的诊断。 | 查找引用、识别变量遮蔽 |

沿用现有根入口 `parse` 和 `parse_with_options` 的完整诊断语义。新调用方通过 `syntax::parse` 明确选择只生成语法树。独立分析使用解析时的语言和上下文，避免调用方把 JS 树按 TS 规则检查。模型首期只处理已支持语法的文件内名称绑定。接口分工参照 [Yuku 的语义分析入口](https://github.com/yuku-toolchain/yuku/blob/00bd7660b4dd231303f367c20245cbb96917ce73/src/parser/semantic/root.zig)。

1. [x] **先固定比较口径。** 复用 `build_workloads`、`bench_parse`、`bench_ci` 和 CodSpeed。把现有带诊断的入口标成完整解析基线，保留历史数据的含义。新增阶段时同步测量两种成本。在预先生成的 AST 上单测 `check`、`analyze`。从同一份源码实测纯解析、解析加检查、解析加建模（检查开／关）的端到端成本。每项都消费结果，文件读取、wire 和 JS 遍历各自独立。
2. [x] **建立纯解析入口。** 第一批仅移出 JS 声明表处理的规则，覆盖块内词法声明、跨块提升的 `var`、函数参数与函数体声明冲突、`catch` 绑定冲突。严格形参查重、`"use strict"` 指令、标签及控制流上下文先留在 parser。沿用 TS 现有诊断边界。只在入口选择一次执行方式，纯解析不建名表、不收集语义事件。对比 24 个 JS、11 个 TS 场景的 Ir、Arena、节点数和 wire。
3. [x] **实现独立检查并验证等价性。** 从 AST 按源码顺序进入和退出作用域，按需枚举解构绑定名并处理 `var` 提升，复用现有短表查重和长表排序规则。使用显式遍历栈处理长链。用 `let x; { var x; }`、合法的块内遮蔽、解构参数和 `catch` 检查模式、诊断种类和字节位置。混合多处错误时分别验证现有入口的首错顺序与新接口的分阶段行为。Test262 始终走完整诊断路径，区分语法错误、`Unsupported` 和实现上限。
4. [x] **让建模与检查共享一次遍历。** 为已有语法实现作用域、声明和引用的紧凑索引。在绑定可见性确定后解析前向引用，单列文件内未绑定的引用。用嵌套遮蔽、先引用后声明、解构以及 `obj.key` 对照 `obj[key]` 验证绑定。仅检查时不保留引用模型，纯解析不分配模型数据。建模开启检查时与独立检查逐例对齐。
5. [x] **依据性能决定完整入口的实现。** 相同输入和编译选项下，按场景比较纯解析与原入口、解析加检查与原入口。纯解析以 24 个 JS 场景总 Ir 低于原入口为目标，同时审查单项回退。建模另报 Ir 和 Arena 字节，作用域暂存用的普通 `Vec` 单记峰值容量。A/B 的 3.50% 只作参照。本次在 24 个 JS 场景上实测，纯语法比原基线少 3.50% Ir，语法加独立检查比同版本一遍检查多 4.80% Ir。根入口沿用解析时检查，两条路径共享冲突判定逻辑。实现 PR 随附 `bench_ci --base HEAD --format commit` 对照和 CodSpeed 分场景结果。与 Yuku 横评时固定双方提交、语言模式和诊断范围，同一输入分别跑到 AST、完成检查、取得模型。

后续（PR #9 review 提出，尚未开始）：

- [ ] 绑定阶段提速：`analyze` 约为纯语法耗时的 50%～165%。先剖析 `semantic::model::Builder` 中每次出现都做的 SipHash 查表和 `finish` 的两遍查链；可在 lexer 中把标识符 intern 为 atom 编号，同时省掉 `Declarations` 的名称散列。
- [ ] 由 `nodes!` 节点清单生成子节点遍历，`semantic/walk.rs` 只保留角色与作用域逻辑，避免每加一种语法都要同时修改 parser、walk 和 model。
- [ ] 符号表：`SymbolId`、引用的读写区分、声明到引用的反向索引、文件内未绑定名称列表。在 `semantic` API 稳定前定下形态。
- [ ] `var arguments`（无同名形参）的初值仍是 arguments 对象，当前模型解析为 `Declaration`，需对照 ES2026 §10.2.11 FunctionDeclarationInstantiation 再定。
- [ ] Annex B.3.2.1–B.3.2.3：非严格代码中块级函数（含 B.3.3 `if` 子句中的函数）在不与词法声明冲突时另有函数作用域或全局的 var 绑定；当前模型只在块作用域中绑定，块外的同名引用解析为外层声明或 `Unresolved`。
- [ ] 从 `parse_with_options` 取得 `Ast` 的调用方无法建立模型，考虑提供返回 `syntax::Parsed` 的一遍检查入口。
- [ ] `ParseOptions` 字段公开且未标 `#[non_exhaustive]`，增加选项会破坏 crate 外的结构体字面量；与 `semantic::AnalyzeOptions` 一样改为 `Default` 加 `with_*`。
- [ ] 声明类语法（class、import、`using`、块级函数）落地时，在 `Parser::scope_rules` 置位并同步 `semantic::scan_scope_rules`；debug 构建中两者不一致会断言失败。class 声明与 static 块已处理（“class 语法”第 A、C 步），块级函数与 import、export 声明已处理。

### class 语法

按 ES2026 §15.7 分四步支持 class，每步单独提交，走完 `AGENTS.md` 的 SOP（新节点只改 `nodes.rs`，同步 wire 表、`js/read.mjs`、`js_wire.rs` fixture、中英文 README），并迁移对应的 pending 用例。规则逐字核对 §15.7.1：class 的所有部分都是严格模式代码，类名也按严格规则校验（Script 中 `class let {}`、`class yield {}` 非法）。TS 专有成员语法报 `Unsupported`，留给 P5；每条 JS 早期错误都要核对 tsc 的报告位置，只跟随语法类诊断，测试注释同时引用 ES2026 章节与 tsc 函数名。Test262 在每步前后各跑一次 `--filter`，并用 `--staged` 核对两条管线一致。

1. [x] **A. class 骨架。** `ClassDeclaration`（59）、`ClassExpression`（60）、`MethodDefinition`（61，`kind: MethodKind` 取 Constructor/Method/Get/Set）、`PropertyDefinition`（62），成员标志 `ClassElementFlags`（`STATIC`、`COMPUTED`）。元素列表直接存为 `body: NodeRange`，不设 ClassBody 节点，`;` 元素不进 AST。新文件 `parser/class.rs`：`extends` 后接 `left_hand_side()`；方法（含 static、get/set、async、generator）复用从 `method_property` 抽出的 `method_function`；字段与 `static` 修饰符的前瞻沿用 `property_definition`，字段 ASI 按 Test262 `fields-asi-*` 逐例确认。早期错误：重复 constructor、constructor 为 SpecialMethod、static 方法名为 `prototype`、字段名为 `constructor`、static 字段名为 `prototype`，以及字段初始值中的 `arguments`（`NO_ARGUMENTS` 位提前到这一步，箭头函数沿用；标签 `arguments:` 用 `NameRole::Label` 区分）。字段初始值中的 `await`、`yield` 表达式报 `Unsupported(AwaitOrYieldInClassField)`（`CLASS_FIELD` 位）。类名是词法声明（`declare`、`scope_rules`、`semantic/walk.rs` 的类作用域），所有语句列表都接受 class 声明。class 计一层嵌套深度。TS 的修饰符、`?`/`!`/`:`、类型参数、索引签名、重载、`implements` 报 `Unsupported`。此步 `super` 仍报 `Unsupported`。新增 `classes-js`、`classes-ts` bench workload。Test262：`language/statements/class`、`language/expressions/class`。
2. [x] **B. `super`。** `Super`（63）作为成员访问的 object 和调用的 callee。`Context` 新增 `SUPER_PROPERTY`（对象与 class 的方法、字段初始值、static 块）、`SUPER_CALL`（仅派生类 constructor）；这两位与 `NEW_TARGET`、`NO_ARGUMENTS` 一起由箭头函数继承（`Context::ARROW_INHERITED`），普通函数边界清除，由新的 `in_method` 设置。对象方法中的 `super.x` 一并支持。早期错误：HasDirectSuper（§15.7.1、§13.2.5.1）、顶层与普通函数中的 `super`（§15.2.1、§16.1.1），以及 `new super()`。TypeScript 只报告 parser 的 TS17011（`super` 之后不是 `(`、`.`、`[`），出现位置与 `new super()` 由 checker 报普通诊断，接受。Test262：`language/expressions/super`、`language/statements/class/elements/syntax`、`language/expressions/object/method-definition`。
3. [x] **C. static 块。** `StaticBlock`（64）和 `STATIC_BLOCK` 位。语句列表为 `[~Yield, +Await, ~Return]`，块内有自己的 var/词法作用域和标签、break、continue 边界，禁止 `arguments`、`super()` 和 ContainsAwait；箭头函数体内的 `await` 恢复为标识符（`static-init-await-binding-valid.js`）。`await` 表达式与 `for await` 报 `AwaitInStaticBlock`（两种模式，tsc 的 TS18037、TS18038）；嵌套 class 的计算属性名属于块体，字段初始值与方法不属于。Test262：`language/statements/class/static-init-*`。
4. [x] **D. 私有成员。** lexer 新增 `TokenKind::PrivateName`（含转义，`#!` hashbang 不变，`Token` ≤ 16 字节），新增 `PrivateIdentifier`（65，文本不含 `#`）。支持私有字段、方法和访问器（含 static），`a.#x` 与 `#x in o`（仅在 `[+In]` 中作关系运算的直接左项）。私有名称表放在 `Scratch` 的声明栈与引用栈里：class 退出时用 `names.rs` 原语查重（同为 static 或同为非 static 的 get/set 可配对），解析本层引用，未解析的交给外层 class，最外层仍有未解析引用即报错（AllPrivateIdentifiersValid）。早期错误：`#constructor`、严格代码中的 `delete a.#x`、`super.#x`、对象字面量中的 `#x`。`?.#x` 已随可选链实现。TypeScript 只报告类体之外的 `#x in o`（TS18016）与 `#constructor`（TS18012），类体之外的 `o.#x` 取决于类型，报尚未支持。Test262：`language/statements/class/elements`、`language/expressions/in`。

待核对：字段初始值是 `Initializer[+In, ?Yield, ?Await]`，§15.7.1 没有限制其中 AwaitExpression、YieldExpression 的条文，Test262 `2e58f87d` 也没有相应用例；tsc 的 `parsePropertyDeclaration` 则在 `[~Yield, ~Await]` 中解析初始值。目前报 `Unsupported(AwaitOrYieldInClassField)`，待确认规范意图。

## 建议顺序

后续语法扩展沿用上述三阶段边界和分场景基准。

0. **（已完成）箭头函数与 async 的 cover grammar**：在赋值层直接解析 CoverParenthesizedExpressionAndArrowParameterList 与 CoverCallExpressionAndAsyncArrowHead（ES2026 §15.3、§15.9），一并支持箭头函数、async 箭头和函数表达式（普通与 `async function`），并已删除 `parser/expression/unsupported.rs`：以后不再用事后读 AST 猜语法的冷路径诊断，新语法在自己的语法位置报 `Unsupported`。async 函数声明、`await` 表达式、`for await`、generator 与 `yield` 已随后完成；默认/解构/rest 参数已随对象/数组字面量与解构完成。
1. **P0 与基础设施收尾**：修复 P0 误报；推进 Lexer ASCII 字节快路径与批量解码，完善 `NodeData` 位标志/可选子节点与列表空位布局。
2. **（已完成）补齐 JS 基础语法与词法**：BigInt、孤立代理项、遗留八进制、模板、正则、PrivateIdentifier；推进其余控制流（`for`）。
3. **完成完整 JS 与早期错误**：（cover grammar、数组/对象、箭头函数、解构已完成）`class`（已按“class 语法”A–D 四步完成）、Module，以及 class 与块级函数的声明查重、私有成员与 Annex B（严格模式指令已完成）。
4. **推进 TypeScript**：类型注解与基础/复合类型、类型实参/断言/泛型箭头（含回溯检查点），再到 TS 声明、模块扩展与语法类诊断。
5. **完成 JSX/TSX 与声明文件**：JSX 词法/语法、TSX 歧义消解、`.d.ts` ambient 规则。
6. **全量验收与性能对标**：Test262 与 TS 官方 fixture 运行器、四条线 100% 覆盖与通过、pending 清零、Yuku 等工作量性能对标。

上游 fixture 可在各阶段能处理原始输入时逐批引入。不在范围内：类型检查、类型推断、模块解析、代码生成；诊断后继续解析的错误恢复也不是当前验收要求。
