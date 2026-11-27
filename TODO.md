# TODO：AST / lexer / parser 缺口

本文件只做导航与排序，不是规范清单。当前支持的语法以 README 为准，待支持的具体输入以 pending 测试为准，规则出处写在测试注释里（见 `AGENTS.md`）。每完成一项就打勾（`[ ]` 改为 `[x]`），不删除该项，并把对应 pending 用例迁为正例。

现状：能解析顶层 `var`、`function`、TS `interface`，函数体内的 `var`、`return`，语句列表中的 `let`、`const`（含 JS 模式下的重复声明早期错误），任意位置的表达式语句、空语句和块语句，`if`/`else`、`while`、`do`–`while`、`throw`、`debugger` 和循环内不带标签的 `break`/`continue`，以及字面量（数字含小数、指数、进制前缀和分隔符，BigInt 除外）、标识符、括号、成员访问 `a.b`、`a[b]`、调用、除私有名称 `#x in o` 外的二元运算（TS 中可能是类型实参的 `<` 报 `Unsupported`）、前缀一元运算 `+ - ! ~ typeof void delete`（含严格模式 `delete` 标识符的早期错误）和 `++ --`，以及赋值（含复合与逻辑赋值）、条件和逗号表达式。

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

已核对：TS `function f(public a) {}` 的 TS2369 由 checker 的 `checkParameter` 报告，不是语法诊断；现报 `Unsupported`，待参数属性实现后接受。

## P1 基础设施

各项随首个使用方落地，不提前空建。

- [ ] AST 布局：`FunctionDeclaration` 载荷已用满 `NodeData` 的 24 字节；async、generator、类型参数、返回类型需改用子节点或 extras。wire 的 6 个 payload 字也有限
- [ ] 子节点列表支持空位（数组 elision），更多节点支持可选子节点
- [x] 顶层与函数体共用 StatementList
- [ ] 名称与语法上下文：`in`、`yield`、`await`、`return`、strict、类、ambient；`yield_reserved` 目前恒为 `false`
- [ ] cover grammar：对象/数组字面量与模式、括号表达式与箭头参数
- [ ] 回溯检查点：lexer、当前 token、节点、extras、字符串池、`list_scratch`、上下文、深度；限定回溯范围
- [x] parser 驱动的重扫描：运算符位置的 `>`（合并成 `>=`、`>>` 等）
- [ ] parser 驱动的重扫描：正则、模板续段、类型中 `<<` 的拆分、JSX 文本
- [x] 嵌套深度覆盖块语句（与表达式共用计数）
- [x] 嵌套深度覆盖 `if`、`while`、`do`
- [ ] 嵌套深度覆盖其余嵌套语句（`for`、`switch`、`try`、标签等）、类型、模式和 JSX
- [x] 早期错误所需的作用域：JS 模式的声明名表（`parser/scope.rs`），覆盖顶层、函数体和块
- [ ] 早期错误所需的标签集和私有名称表
- [ ] 语言选项增加 JSX、TSX 和声明文件

## P2 Lexer

- [x] 标点：`%` `&` `|` `^` `??`，以及相等、逻辑和对应的赋值组合
- [x] 标点：`.` `[` `]`
- [x] 标点：`?` `?.`
- [x] 标点：`<` `>`，以及关系、移位和移位赋值
- [x] 标点：`!` `~`
- [ ] 标点：`...` `@`
- [x] 数字：小数、指数、`0x`/`0o`/`0b`、数字分隔符
- [ ] 数字：BigInt（先定值的表示）
- [x] 字符串：`\b` `\f` `\v` `\0` `\xHH`、NonEscapeCharacter、`\u{…}`、续行、代理对
- [ ] 字符串：孤立代理项（UTF-8 池不能存，先定表示）
- [ ] 模板字面量（cooked/raw）、正则字面量（含模式与 flags 的早期错误）、PrivateIdentifier
- [ ] Annex B：前导零数字、八进制转义、HTML 注释

## P3 JavaScript 表达式

- [x] 二元：减法、取模、相等、`in`、`instanceof`、位、逻辑、`??`，以及 `??` 的混用限制
- [x] 二元：关系 `<` `>` `<=` `>=`、移位与移位赋值（TS 中 `<` 用有界前瞻排除类型实参）
- [ ] 二元：`#x in o`
- [x] 一元：`!` `~` `typeof` `void` `delete`，以及严格模式下 `delete` 标识符的早期错误
- [ ] 一元：`await`
- [x] 条件、逗号、赋值、复合赋值、逻辑赋值
- [x] 成员访问 `a.b`、`a[b]` 与调用 `f(a)`
- [ ] 可选链、`new`、spread、带标签模板、`super`、`import()`、`import.meta`、`new.target`
- [ ] `this`、数组、对象、函数、类、模板、正则
- [ ] 箭头函数、async 函数、generator、`yield`

## P4 JavaScript 语句、声明与 Module

- [x] 表达式语句、空语句、块语句
- [ ] 指令序言：`"use strict"` 切换严格模式，并对函数名和参数追溯校验（目前非严格代码中报 `Unsupported`）
- [x] `let`、`const`
- [ ] `using`、`await using`（先核对是否属于 ES2026）
- [ ] 解构绑定、参数默认值、rest、尾逗号
- [x] `if`、`while`、`do`、`throw`、`debugger`，以及循环内不带标签的 `break`、`continue`；子句位置的声明按两种模式分别拒绝
- [ ] 全部 `for` 形式、`switch`、`try`、标签与带标签的 `break`/`continue`、`with`；Annex B.3.4 `if` 子句中的函数声明
- [ ] 嵌套函数、async 与 generator 声明
- [ ] class：继承、方法、访问器、字段、私有成员、静态块
- [ ] import/export、import attributes、top-level await
- [ ] 早期错误：重复声明（`let`/`const`/var/参数/Module 顶层函数已覆盖，class 与块级函数待随功能补齐）、标签与跳转、私有名、`super`、解构与赋值目标、`"use strict"` 与非简单参数
- [ ] Annex B 的语句与函数声明规则

## P5 TypeScript

- [ ] 类型注解：变量、参数、返回值、字段；可选参数、`this` 参数、参数属性、重载签名
- [ ] 基础类型：其余关键字、字面量、类型引用、限定名、数组、元组、联合、交叉、括号
- [ ] 复合类型：函数/构造、对象、`keyof`、`typeof`、`unique`、`readonly`、索引访问、条件与 `infer`、映射、模板、`import()`、谓词与 `asserts`
- [ ] interface：类型参数、`extends`、可选与只读属性、方法/调用/构造/索引签名、访问器、其余属性名；函数体内的接口
- [ ] 类型参数与实参、`as`、`satisfies`、非空断言、尖括号断言、实例化表达式
- [ ] `type`、`enum`、`namespace`/`module`、`declare`、`global`、`abstract`
- [ ] class 修饰符、`implements`、索引签名、`accessor`、装饰器
- [ ] `import type`、`export type`、`import =`、`export =`、`export as namespace`
- [ ] binder 与 checker 产生的语法诊断；TS 专有语法在 JS 模式下拒绝

## P6 JSX/TSX 与声明文件

- [ ] 元素、Fragment、属性、spread、子节点、命名空间名、成员名、文本与实体
- [ ] TSX 中泛型箭头函数、类型断言与 JSX 的歧义
- [ ] `.d.ts` 的 ambient 规则与诊断

## P7 验收

- [ ] Test262 与 TS fixture 运行器（用 Rust，沿用现有 Cargo 工作流）
- [ ] JavaScript、TypeScript、JSX/TSX、声明文件各自的规则覆盖与上游通过率
- [ ] 热路径性能基线与对比

## 建议顺序

1. P0。
2. AST 布局、StatementList，然后是标点、减法、相等、赋值、成员访问、调用。
3. 表达式语句、块、`let`/`const`、控制流；同时补齐数字、字符串和模板。
4. cover grammar、箭头函数、解构、class、Module。
5. TypeScript 类型注解与类型语法，再到 TS 声明。
6. JSX/TSX、声明文件、全量 fixture 验收。

上游 fixture 可在各阶段能处理原始输入时逐批引入。不在范围内：类型检查、类型推断、模块解析、代码生成；诊断后继续解析的错误恢复也不是当前验收要求。
