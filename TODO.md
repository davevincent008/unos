# TODO

本文件只做导航与排序，不是规范清单。当前支持的语法以 README 为准，待支持的具体输入以 pending 测试为准，规则出处写在测试注释里（见 `AGENTS.md`）。每完成一项就打勾（`[ ]` 改为 `[x]`），并把对应 pending 用例迁为正例；一个阶段全部完成后，把它压缩为“里程碑”中的摘要，细节留给 git 历史和测试注释。阶段编号就是推进顺序。

## 里程碑

### 阶段一：JavaScript ES2026（2026-12-08 完成）

- **Test262 `2e58f87d`：42697/42697 全部通过**（正例 38330，反例 4367；Script 非严格、Script 严格、Module 均为 100%）。另有 6100 例的 feature 不在 ES2026，跳过不计。运行命令：`cargo run --release --locked -p unos --example test262 -- [--filter <目录>] [--list-failures] [--staged]`。
- **范围**：ES2026 的全部词法、语法与早期错误，以及 Annex B（B.1.1 HTML 风格注释、B.1.2 正则、B.3.1–B.3.5）。支持子集以 README 为准，规则出处见 `crates/unos-parser/src/tests/` 下按语法功能拆分的各模块。
- **基础设施**：cover grammar 一遍解析并原地改写为模式；parser 驱动的重扫描（`>`、正则、模板续段）；`Context` 位标志；声明名表、标签集与私有名称表（`parser/scope.rs`、`Parser::labels`、`parser/private_names.rs`）；`nodes!` 节点清单生成 `NodeData`、wire 与调试树。
- **三入口**：`syntax::parse`（只取 AST）、`semantic::check`（作用域早期错误）、`semantic::analyze`（作用域、声明、引用模型）已落地，根入口 `parse` 保留一遍检查与原有首错顺序。在 24 个 JS 场景上，纯语法比原基线少 3.50% Ir，语法加独立检查比一遍检查多 4.80% Ir。
- **已有的 TypeScript**：顶层 `interface`（必填、带类型注解的属性）、非空断言 `a!`。“合法输入被报成语法错误”的 P0 缺陷表当时已清零，之后由官方用例发现的见阶段四。

## 阶段二：基础设施与性能（当前）

### 2.1 守住阶段一成果（先做）

- [x] Test262 接入 CI：缓存固定提交的检出，跑运行器；通过率不足 100%、出现 panic 或超时都使 CI 失败
- [x] Arena：补测试验证外部 `Bump::reset()` 后的多文件批处理复用（其余纪律见 `AGENTS.md`）
- [x] JS 规则覆盖统计（验收第一项：ECMA-262 每个产生式和每条早期错误带出处测试的比例），找出 Test262 覆盖不到、需要本地用例补齐的规则；顺带核对解构与赋值目标的早期错误是否都有带出处的本地用例（`rule_coverage` 示例。§13.4.1、§13.15.1、§13.15.5.1、§14.7.5.1 逐条已有本地用例并补上精确标签）
- [x] 补齐规则覆盖：605 个单元节级与规则级均为 100%（§11 至 §16、§22 与 §B 逐条精确标签；§13.2.8.1 EE#2 要求 2³² 个模板串、§22.2.1.1 EE#1 要求 2³²−1 个捕获分组，源码先超出 `u32::MAX`，以推导测试覆盖）。节号范围（`§13.6–§13.13`）不计入统计，引用时逐节写出

### 2.2 解析核心（也是 TypeScript 的前置）

- [x] 回溯检查点：`parser/checkpoint.rs` 的 `Checkpoint`（lexer 游标、`State` 整份复制、`Ast` 各数组与 `Scratch` 各栈的长度及栈外标量）与 `Parser::try_parse`，O(1) 回滚，失败路径不分配；试探可以嵌套，由调用方记下失败的位置。测试钩子在每个语句列表项前试探并回退或保留，与不试探的解析逐字节一致（含 Test262 `language`、`annexB` 的 50402 次解析，`--ignored speculation_over_test262`）；深层嵌套下试探次数与层数成正比。第一个调用方是阶段四的泛型箭头
- [x] `ParseError` 体积：由 40 字节降到 16 字节且为 `Copy`（`offset` 改为 `u32`，13 种带名称的诊断不再保存 `String`，名称由 `ParseError::name(source)` 按偏移重新扫描惰性取回），`Result<NodeId, ParseError>` 也是 16 字节；失败路径不再堆分配，解析 Ir −0.39%
- [x] AST 布局：`FunctionDeclaration`/`FunctionExpression` 的载荷已用满 24 字节，TypeScript 类型参数与返回类型不另占字段：`FunctionFlags` 的 `TYPE_PARAMETERS`（4）、`RETURN_TYPE`（8）置位时，节点 ID 依次存放在 extras 中紧挨参数列表之前（`Ast::add_function_parameters` 写入，`Ast::function_signature` 读取，三种函数节点相同）；JavaScript 不多占节点、字或 extras，wire 只多两个位名。调试树与 `js/read.mjs` 在布局字段之后打印签名节点。判断“普通函数”改用 `FunctionFlags::is_plain`，不再与 `NONE` 比较。TS 的布尔修饰符随各自语法追加到 `FunctionFlags`/`ClassElementFlags`，放不下的可选部分照此放在 extras 前缀或子节点；保持 `size_of::<NodeData>() <= 24` 与 wire 6 个 payload 字限制
- [x] 由 `nodes!` 节点清单生成子节点遍历：`ast_children.rs` 生成 `NodeData::children_rev`（按字段声明顺序的逆序交给 `ChildSink`，字段类型经 `ChildField` 分派），`semantic/walk.rs` 只为作用域与名称角色手写分支，其余 23 种节点与数组/对象（含模式）走生成遍历；debug 构建断言字段顺序即源码顺序。`visit` 仍是穷尽 `match`，新节点须决定归属
- [x] 嵌套深度覆盖函数与箭头函数：每个函数边界（声明、表达式、方法、访问器、箭头函数的 `{ … }` 体）在 `Parser::function_context` 计一层，嵌套函数声明不再耗尽线程栈（块、语句、数组、对象、绑定模式、类与模板替换已计入，JSX 元素与 Fragment 也各计一层；类型随后续阶段计入）
- [x] 惰性诊断位置换算：非热路径按需将 UTF-8 字节偏移换算为行列号与 UTF-16 偏移（`position` 模块：单次换算用 `ParseError::location`，多次换算用 `LineIndex`；`Location` 的行号从 1 起，列号从 0 起，列号与偏移按 UTF-16 码元计）
- [x] API：`ParseOptions` 字段公开且未标 `#[non_exhaustive]`，增加选项会破坏 crate 外的结构体字面量；与 `semantic::AnalyzeOptions` 一样改为 `Default` 加 `with_*`（阶段三的提案开关依赖它）。另外，从 `parse_with_options` 取得 `Ast` 的调用方无法建立模型，提供返回 `syntax::Parsed` 的一遍检查入口

### 2.3 性能

- [x] Lexer 字节快路径收尾：`scan_string` 改用 `position` 加 `BYTE_CLASS` 查表整段跳过（逐场景 Ir：新增的 `long-literals-js` −23.1%、`strings-js` −4.7%、`surrogates-js` +0.5%；按 16 字节 `as_chunks` 的三种写法都让短字符串或多转义字符串回退，未采用）；数字主体按块跳过使 `numbers-js` +12.8%，保持逐字节循环；转义解码中只有 `decode_identifier_into` 仍逐字符 `push`，已改为整段拷贝。`bench_parse --workload <名称>` 可逐场景比较 Ir
- [x] `Lexer::next_into` 热点：`scan_string` 不再内联，每个 token 少几次栈上存取（解析全部场景 Ir −1.53%、数据访问 −3.27%；真实代码 `three-webgl-renderer-mjs` −1.4%、−3.1%）。未采用：标识符尾部按 16 字节自动向量化（真实代码 Ir 再降 2.2%，但短名称场景回退 6% 左右，全部场景总 Ir 比改动前高 1.55%）与 8 字节 SWAR；空白改用局部游标循环的三种写法（真实代码 Ir +1.9%～+3.9%）；停止字节的慢路径判断并入 `BYTE_CLASS`（总 Ir −0.23%，真实代码 +0.7%）。stable 上 `core::arch` 须 `unsafe`，`std::simd` 只在 nightly，所以只能靠自动向量化或 SWAR
- [x] wire 编码逐块补零并写入（每块不到 2 KiB），不再先把整个缓冲清零：每行内存只载入一次，全部场景末级缓存未命中 30.39M → 20.65M（−32%），数据访问 +0.5%；编码 Ir +4.15%，来自每块的 `memset` 调用，本地耗时没有场景变差（`classes-js`、`members-js` 约 −6%，`params-mjs` 约 −14%，`three-webgl-renderer-mjs` 在噪声内）。几百 KB 的输出整块清零走 `rep stosb`，Callgrind 按字节计数，CodSpeed 上这类场景的降幅大于实际耗时。未采用：用 `TrustedLen` 迭代器追加记录再 `into_flattened`（每条记录多一次复制，编码 Ir +36%，耗时更长）
- [x] `identifier`、`binary_expression` 热点：解析全部场景 Ir −8.69%、数据访问 −9.68%，真实代码 `three-webgl-renderer-mjs` −12.8%、−13.2%（本地耗时约 −10%），57 个场景没有回退。做法：严格模式限制的名称全部进 lexer 的上下文词表，没有分类的名称不再校验；`Lexer::next_into` 的错误装箱，成功时经寄存器返回；操作数之后先查 `continues_below`，多数情况不进运算符循环；`a.b` 的属性名走专用路径；块注释换行之后按 16 字节块找 `*`；`add_children` 换一种写法后能内联。未采用：单行注释按块跳过（三个停止字节，该函数 Ir 翻倍）、`add_children` 用 `extend_from_slice_copy`（每次多一次 `memcpy` 调用，总 Ir +0.2%）
- [x] 语法函数的返回值走寄存器：诊断存进 `Parser` 的槽，`Err` 只带零大小的 `Failed`（`parser/failure.rs`），`Result<NodeId, Failed>` 为 4 字节。解析全部场景 Ir −3.78%、数据访问 −6.92%、L1 指令缓存未命中 −34%，真实代码 `three-webgl-renderer-mjs` Ir −3.6%、数据访问 −6.8%；`exports-ts` Ir +1.3%、`exports-mjs` +0.3%（`module_export_name`、`expect_keyword` 不再内联）。未采用：强制内联 `left_hand_side`（Ir 只再降 0.02%，递归栈帧变大）
- [x] 大型真实代码热点：解析 Ir react-dom −11.0%、pdf.js −10.6%、`d3.min.js` −5.1%、`three-webgl-renderer-mjs` −1.5%。做法：换行后的空格或 tab 缩进按 8 字节跳过；私有名称的 ASCII 部分不走逐 `char` 的慢路径；15 位以内的十进制整数直接累加，`scan_number` 对普通整数提前返回；像压缩代码的源码多预留节点（`d3-min-js` 末级缓存未命中 −43%、Arena −25%）。没有缩进的合成场景因换行后多一次首字节判断，Ir 最多 +0.75%（`interface-ts`）。未采用：只跳过空格（真实代码 `three-webgl-renderer-mjs` 用 tab，Ir +0.6%）、逐字节跳过（react-dom 少降约 2.5 个百分点）
- [ ] 语义阶段提速：`analyze` 约为纯语法耗时的 50%～165%。剖析结果：`Builder::name` 每次出现的 SipHash 查表占 `analyze` 约四成，已改为用 `name_hash` 预算的键（`bench_parse --stages` 全部场景 `analyze` Ir −24.9%）；`finish` 约占 18%，其中 `name_by_node` 的逐个 `u32::try_from` 已去掉（−1.1%）；两遍查链本身试过两种改法都更慢，不再改：计数排序成连续数组（+0.84%，分散写入比省下的链表跳转更贵），声明单独成链（+1.1%，`finish` −0.51G，但 `name()` 多压一条链 +0.72G）。`name()` 每次出现约 226 条指令，其中散列、探测与原文比较约 75 条；把标识符编号挪到 parser 的原型（每个 Identifier 节点查一次编号表）使解析 Ir +12.70%，每次解析多付约 0.87G，而每次 `analyze` 只能省约 0.47G，连“解析后紧接着建模”也是净亏，不做；`name()` 中拼写编号的 `u32::try_from` 改为带说明的 `as`（`analyze` −1.79%）。Vec 增长的 realloc 已去掉：`names`、`occurrences`、`scopes`、`states` 按节点数预留，`symbols` 按名称数预留，`finish` 收缩到实际长度（`analyze` Ir −5.7%，`analyze` 加检查 −4.1%，模型保留内存 −20.6%）。数据结构瘦身：`name_hash` 每次混合 8 字节；名称链用 u32 下标，`Occurrence` 24 → 12 字节、`ScopeState` 40 → 24 字节；工作栈事件 24 → 12 字节；最先访问的子节点不再入栈。全部场景 `analyze` Ir −5.7%、数据访问 −6.2%、末级缓存未命中 −19.8%，检查 Ir −7.6%；真实代码 `three-webgl-renderer-mjs` 的 `analyze` Ir −10.3%、数据访问 −9.3%。未采用：`name_by_node` 以 0 表示没有名称、取清零内存（未命中不变，Ir +0.3%）；自制开放寻址名称表（Ir 只再降 1.2%，真实代码 2.6%，数据访问 +4%，不值得多维护一张表）
- [x] 扩充 `bench_parse` workload（`crates/unos/examples/bench_parse/workloads.rs`）：大文件与真实代码，在 CodSpeed 持续跟踪 `Ir` 与 Arena 内存。已加入 three.js 的 `WebGLRenderer.js`（`three-webgl-renderer-mjs`，与 Yuku 在 CodSpeed 上的语料相同）、react-dom 开发版（1.2 MB）、pdf.js（0.9 MB）与压缩代码 `d3.min.js`。真实的 TypeScript 与 TSX 有 `typescript/checker.ts`（3.2 MB）、`zod/schemas.ts` 与 `excalidraw/App.tsx`，提交与 Yuku 的 `test/projects/manifest.ts` 相同，可以直接对比。三者解析 Ir 分别为 81.18M、6.54M、12.34M，热点一致：`Lexer::next_into` 占 44%～49%，其次是 `identifier`、`binary_expression`、`left_hand_side`、`static_member`（各 3%～7%），`skip_line_comment` 占 2%～3%；类型语法的函数单个都不到 2%，后续优化仍以 lexer 为先
- [ ] 与 Yuku 等工作量对标：固定双方提交、语言模式和诊断范围，同一输入分别跑到 AST、完成检查、取得模型；原生解析、wire 编码与 JS 读取分项独立计量

### 2.4 语义模型与开放问题

- [x] 符号表：`BindingResolution` 统一为 `Symbol(SymbolId)`，来源与代表节点在 `Symbol` 中；`Name::access` 区分读写；反向索引 `SymbolIndex` 按需建立；`Semantic::unresolved()` 列出未绑定的引用。块级函数对 var 绑定、catch 块中同名 var 对 catch 参数的写入另由 `implicit_writes()` 给出。声明种类（`let`、`const`、import 等）尚未记录
- [x] `var arguments`：对照 ES2026 §10.2.11 FunctionDeclarationInstantiation，没有形参表达式、也没有同名形参或函数声明时，它与隐式 `arguments` 是同一绑定，声明与引用都解析为 `ImplicitArguments`；有形参表达式时函数体另建绑定（仅初值相同），仍为 `Declaration`
- [x] Annex B.3.2 块级函数的 var 绑定（ES2026 已并入 §10.2.11、§16.1.7；含 B.3.3 `if` 子句中的函数）：不冲突时函数或全局作用域另有 var 绑定，块外的引用解析为 `HoistedFunction`，已有同名 var 或函数声明时共用其绑定。按条文，同一块中重名的函数都不提升（V8 会提升）；“directly contained” 没有定义，带标签的函数按提升处理（同 V8）。块级函数声明求值时对 var 绑定的写入见 `Semantic::implicit_writes`
- [ ] 待核对：class 字段初始值是 `Initializer[+In, ?Yield, ?Await]`，§15.7.1 没有限制其中 AwaitExpression、YieldExpression 的条文，Test262 `2e58f87d` 也没有相应用例；tsc 的 `parsePropertyDeclaration` 则在 `[~Yield, ~Await]` 中解析初始值。JavaScript 目前报 `Unsupported(AwaitOrYieldInClassField)`，待确认规范意图；TypeScript 已按 tsc 处理（`await` 表达式报 TS1308，外层是 static 块时报 TS18037，`yield` 按严格模式保留字报错），`ts_cases` 中的 4 个文件通过

常设规则：声明类语法（`using`、TS 声明等）落地时，在 `Parser::scope_rules` 置位并同步 `semantic::scan_scope_rules`；debug 构建中两者不一致会断言失败。

## 阶段三：ES2026 之后的提案（JS 可选特性，与 TS 共用）

解析实现由 JS 与 TS 共用。JS 模式默认仍以 ES2026 为准，按语法错误拒绝提案语法；打开提案开关后才接受。Test262 中带这些 feature 的用例单独统计、单独报告，不计入 ES2026 通过率。

- [x] 提案开关：`ParseOptions::proposals`（`Proposals` 位集，名称同 Test262 feature）。JavaScript 关闭时只按 ES2026 判定，`using x`、`@`、`accessor x`、`import defer`、`import.source(…)` 等报语法错误（此前 `using x` 与 `@` 误报 `Unsupported`）；开启后与 TypeScript 一样接受。TypeScript 不看开关（tsc main `5b5c3cf2` 无条件解析）。用例见 `tests/proposals.rs`。Test262 运行器 `--proposals <feature 列表|all>` 只计用到所选提案的用例，单独报告；当前全部提案 956/956
- [x] `using` / `await using`（explicit-resource-management，430/430）：语句列表与 `for` 头部，沿用 `VariableDeclaration`，`VariableKind` 增加 `Using`、`AwaitUsing`；用例见 `tests/using_declarations.rs`。`case`/`default` 子句中的限制以 Test262 与 tsc 为准，提案仓库的 spec.emu 没有这一条。类型注解随阶段四
- [x] decorators（24/24）：`@` 与 `accessor` 字段。依据是 tc39/ecma262 的 PR #2417（提案仓库的说明已过时）。新增 `DecoratorList`、`Decorator` 节点，class 与类元素的 `decorators` 指向前者；`ClassElementFlags` 增加 `ACCESSOR`。Test262 只有正例，早期错误的用例见 `tests/decorators.rs`。TypeScript 的参数装饰器见阶段四的 `class` 扩展
- [x] phase imports（source-phase-imports 251/251，import-defer 251/251）：`import source x from …`、`import defer * as ns from …` 声明，以及 `import.source(…)`、`import.defer(…)`。依据是 tc39/ecma262 的 PR #3492（提案仓库的 spec.emu 已过时，缺少第二个实参与 `with`）与 proposal-defer-import-eval。`ImportDeclaration`、`ImportExpression` 增加 `phase` 字段；用例见 `tests/phase_imports.rs`。TypeScript 的 `import.defer?.(…)` 提案文法不允许而 tsc 没有诊断，报 `Unsupported(OptionalImportDefer)`

## 阶段四：TypeScript

- [x] TS 官方用例运行器（`ts_cases` 示例，与 `test262` 共用 `examples/conformance/`）：按 `@filename` 拆成源文件、按扩展名选模式，与 `.errors.txt` 中的语法类诊断比较；诊断码的分类直接扫描检出中的 tsc 源码，不维护对照表。基线（以源文件计）：TypeScript 13560/13593（`main` `89f33179`，99.76%；正例 11998/12010，反例 1562/1583），表达式形式的模块说明符与枚举的私有名称之前为 13557/13593，类型实参中的 JSDoc 类型与非法字符之前为 13554/13593，给私有方法赋值之前为 13551/13593，class 字段初始值中的 `await`、`yield` 之前为 13547/13593（有意不检查的诊断单独归类后计入 13593 个），await 上下文中名为 `await` 的函数表达式之前为 13544/13606，heritage 表达式之前为 13540/13606，语句开头的修饰符组合之前为 13524/13606（同一提交；`b7dbe4cb` 上为 13521/13604），箭头函数参数的修饰符之前为 13517/13604，子句中的声明之前为 13513/13604（同一提交；`fa381208` 上为 13515/13606），`export default` 的 TS 形式之前为 13498/13606，语句列表中的接口之前为 13489/13606，尖括号断言与泛型箭头之前为 13119/13606，表达式中的类型实参之前为 12757/13606，`as`/`satisfies` 之前为 12352/13606（同一提交；`b7dbe4cb` 上为 12350/13604），Script 顶层的 `await x` 与 `for await` 之前为 12344/13604，class 扩展之前为 10347/13604，复合类型之前为 9040/13604（同一提交；`fa381208` 上为 9041/13606），`[~Await]` 的 `await using` 之前为 9036/13606，接口成员与对象类型之前为 7755/13606，TS 模块语法之前为 7060/13606，类型参数之前为 6824/13604（`b7dbe4cb`），TS 声明之前为 5545/13604，JavaScript 1351/1366（`.js` 按 tsc 的 JSX 变体解析之前为 1348/1366），JSX/TSX 489/489（`fa381208`；语言选项加入之前为 0/489），声明文件 1134/1138（语句开头的修饰符组合之前为 1133/1138，语言选项加入之前为 0/1138）；类型注解之前为 4247/13631；无 panic、无超时。运行命令：`cargo run --release --locked -p unos --example ts_cases -- [--filter <目录>] [--list-failures] [--staged]`
- [x] 运行器发现的 P0（合法 TypeScript 报成语法错误，最初 44 个源文件）：带返回类型的箭头函数、`let x!: T` 与 `asyncArrowFunction11_es5.ts` 已支持，`interface` 中的泛型签名与 `readonly [key: string]: T` 改报 `Unsupported`。剩 `functionWithUseStrictAndSimpleParameterList.ts` 取决于 `target`（tsc 从 ES2016 起才报 TS1347），解析器没有这个选项，不处理
- [ ] 运行器发现的误收，逐个核对后处理：class 表达式的装饰器（TS1206，取决于 `experimentalDecorators`）、动态 `import(x,)` 的尾逗号（TS1009，取决于 `module`）、按类型求值的重复计算属性名（TS1117）、`catch (e: Error)`（TS1196，取决于类型信息）、`experimentalDecorators` 下私有成员的装饰器（TS1206，`privateNamesAndDecorators.ts`）与同名 get/set 都带装饰器（TS1207，`decoratorOnClassAccessor7.ts`）、参数装饰器（TS1206，取决于 `experimentalDecorators`）、没有开启它时 `abstract`/`declare` 字段的装饰器（TS1206）。setter 参数的初始值（TS1052）与 `await using [a] = null`（TS1005，`await` 表达式作赋值左侧）与 await 上下文中名为 `await` 的函数表达式（TS1359）已处理（`b7dbe4cb` 上 TypeScript 13542/13604 → 13545/13604）；给私有方法赋值（TS2803）按词法作用域判定，已处理（`parser/private_names.rs`，13551/13593 → 13554/13593）
- [x] 有意不检查的误收：模块增强体中的 import 与 export（checker.go `checkModuleAugmentationElement` 的 TS2667、TS2666）一律接受，同 Yuku，共 4 个用例。`declare module "m"` 有 3 个：`moduleAugmentationDisallowedExtensions.ts`、`moduleAugmentationImportsAndExports2.ts`、`moduleAugmentationImportsAndExports3.ts`。`checkModuleDeclaration` 只在 `m` 能够解析、增强已并入目标模块时才检查体（`checkBody`）；解析不到时至多报普通诊断 TS2664，例如 `importDeclRefereingExternalModuleWithNoResolve.ts` 必须接受。两种情况的源码写法相同，差别只在其他文件是否存在，单文件解析器无法判定，而模块解析不在验收范围内。`declare global` 有 1 个（`importAliasInModuleAugmentation.ts`）：不需要解析目标，单文件可以判定，不检查是为了与前者一致。`ts_cases` 把只有这两个诊断的文件列为“有意不检查的诊断”，不计入通过率（`ts_cases/codes.rs` 的 `UNCHECKED`；`b7dbe4cb` 上 TypeScript 13545/13604 → 13545/13600，通过数不变）
- [x] 有意不检查的误收：`.mts`/`.cts` 中的尖括号断言（checker.go `checkAssertion` 的 TS7059）与只有一个类型参数、没有约束和尾逗号的泛型箭头（grammarchecks.go `checkGrammarArrowFunction` 的 TS7060）一律接受，同 Yuku，共 9 个源文件：`genericArrowFunctionInEsmExtensionFile.ts` 1 个，`nodeModulesForbidenSyntax.ts` 8 个。单文件可以判定，但写法能正常解析，tsc 只因扩展名而禁止，不为此增加语言选项；同样列入 `UNCHECKED`（`b7dbe4cb` 上 TypeScript 13545/13600 → 13545/13591，通过数不变）
- [x] 类型注解（`parser/annotations.rs`，用例见 `tests/annotations.rs`）：变量（含 `using`）、函数与方法的参数（含 `?`、`this`）和返回类型、类字段（含 `?`、`!`）、catch 参数。带标注的绑定包成 `AnnotatedBinding`，没有时 AST 不变；返回类型在 extras 中参数列表之前
- [x] 箭头函数的参数注解、可选参数与返回类型：带标注的项在 cover 中直接解析为参数；`a ? (b): T => c : d` 与 `case (a): …` 先读类型看是否有 `=>`，`?` 分支中再用 `try_parse` 试探函数体。试探不嵌套，无法确定时报 `Unsupported`
- [x] 语句开头的修饰符组合：按 parser.go `scanStartOfDeclaration` 重新扫描，tsc 按声明解析时报 `checkGrammarModifiers` 的诊断（`declare declare`、`abstract declare class`、`export` 在 `declare` 之后、`abstract interface`、`declare import`、语句上的可访问性修饰符等报 `InvalidModifier`，export 声明带修饰符报 `ExportWithModifiers`），按表达式语句解析时照 `parseErrorForMissingSemicolonAfter` 报错（`module {}`、`type void = I` 报 `InvalidDeclarationName`），单独的 `declare` 不报错、语句就此结束（`declare foo;`）；`ts_cases` 中报 `Unsupported(TopLevelStatement)` 的 15 个文件因此全部通过
- [x] 嵌套的 `a ? (b): T => c ? (d): U => e : f : g`，以及 `?` 分支中带返回类型的泛型箭头 `a ? <T>(b): T => c : d`（用例见 `tests/annotations.rs`、`tests/angle_brackets.rs`）：两类箭头共用 `Scratch::failed_arrows` 记住已判定为否的位置（tsc 的 `notParenthesizedArrow`），取消一层的试探上限，嵌套试探保持多项式
- [x] 声明的类型参数（`parser/type_parameters.rs`，用例见 `tests/type_parameters.rs`）：函数声明与表达式、对象与 class 的方法、接口、类型别名；`const`、`in`、`out` 修饰符、`extends` 约束与 `=` 默认值，允许尾逗号。新节点 TypeParameterList(105)、TypeParameter(106)，函数的列表在 `Ast::function_signature` 中，接口与类型别名增加 `type_parameters` 字段。按 tsc 报 TS1098（空列表）、TS1273/TS1274/TS1277/TS1030/TS1029（修饰符）、TS1092/TS1094（constructor 与访问器）
- [x] class 的类型参数：ClassDeclaration/ClassExpression 增加 `ClassFlags`（`abstract`、`declare` 与签名是否存在），类型参数和 `implements` 子句放在 extras 中类体之前（`Ast::class_signature`），同函数签名
- [x] 参数属性修饰符、可选方法 `m?()`、函数/方法/构造重载签名
- [x] 箭头函数参数的修饰符 `(public a) => a`（用例见 `tests/class_members_ts.rs`）：cover 中带修饰符的项直接按参数解析，TS2369 是普通诊断，接受
- [x] 基础类型（`parser/types.rs`，用例见 `tests/types.rs`）：全部关键字类型（`null` 是 `LiteralType`；`intrinsic` 只在类型别名中有意义，随 `type` 声明处理）、`this`、字面量（含负数与 BigInt、无替换的模板）、类型引用与限定名（保留字可作类型名，与 tsc 一致）、类型位置的类型实参、数组、元组（命名、可选、剩余元素及顺序检查 TS1257/TS1265/TS1266/TS5085）、联合与交叉、括号
- [x] 复合类型（`parser/type_operators.rs`，用例见 `tests/composite_types.rs`）：函数与构造类型（含泛型与 `abstract new`）、`keyof`、`unique symbol`、`readonly`、`typeof`（含 `typeof import(…)` 与类型实参）、索引访问、条件类型与 `infer X extends Y`、映射类型、模板字面量类型、`import()`（含 import attributes）、类型谓词与 `asserts`，JSDoc 类型在 `.ts` 中拒绝。新节点 116–126；`Context` 扩为 `u32`。`infer X extends Y` 之后是 `?` 时 tsc 回退重读 `Y`，这里直接把 `Y` 交给外层条件类型，不试探；条件类型 `:` 分支的长链在循环中解析，不计嵌套深度；`([`、`({` 用配对括号之后的 token 区分括号类型与函数类型。诊断 TS1330–TS1335、TS1338、TS1354、TS1385–TS1388、TS1453、TS7061、TS8020、TS17020。`static readonly` 字段的 `unique symbol` 随 class 修饰符完成
- [x] parser 驱动的重扫描：类型实参开头的 `<<` 由 `Rescan::LessThan` 拆分（`<<=` 在 tsc 的 `ReScanLessThanToken` 中同样不拆）；`??`、`*=` 开头的 JSDoc 类型总是被拒绝，不需要拆分
- [x] `interface` 成员与对象类型（`parser/type_members.rs`，用例见 `tests/type_members.rs`）：`extends` 名称加类型实参、可选与 `readonly` 属性、无类型注解属性、方法/调用/构造/索引签名、访问器（`get`/`set`）、字符串/数字/私有/计算属性名及成员分隔规则，接口与类型位置的 `{ … }` 共用；新节点 MethodSignature(110)、CallSignature(111)、ConstructSignature(112)、IndexSignature(113)、TypeLiteral(114)、HeritageClause(115)，`PropertySignature` 改用 `TypeMemberFlags`
- [x] 接口的剩余部分（用例见 `tests/type_members.rs`）：`extends`、`implements` 中名称之外的左值表达式（TS2499、TS2500 是普通诊断，接受）；访问器签名的修饰符；`export`、`default` 按 `nextTokenCanFollowModifier` 区分修饰符与成员名，与 class 成员共用
- [ ] 取决于类型信息的索引签名键类型（`Unsupported(IndexSignatureParameterType)`）
- [x] `as` / `as const` / `satisfies`（用例见 `tests/type_assertions.rs`）：新节点 AsExpression(129)、SatisfiesExpression(130)，在二元运算链中按关系运算符的优先级接上，之前换行时 ASI；按 parser.go `parseBinaryExpressionRest` 实现断言之后的提前结束（microsoft/TypeScript#63527）与一元运算经断言作 `**` 左操作数的报错。断言不是 LeftHandSideExpression，加括号后可作各类赋值目标
- [x] 表达式中的类型实参（用例见 `tests/relational_and_shift.rs` 等）：有界前瞻过滤后从检查点试探解析，按 `canFollowTypeArgumentsInExpression` 决定是否保留；调用、`new`、带标签模板、可选链 `a?.<T>()`、装饰器与 `extends f<T>()` 的类型实参挂在被调用者的 ExpressionWithTypeArguments(127) 上，单独出现时是实例化表达式。TS1477（实例化表达式后接属性访问）、TS2754（`super<T>`）。试探因缺少 token 失败时，类型中仍未闭合的类型实参列表记为必然失败，长链上的试探保持线性
- [x] 尖括号断言与泛型箭头（用例见 `tests/angle_brackets.rs`）：新节点 TypeAssertion(131)，操作数按一元表达式解析，TS17007；赋值层的 `<名称`、`<const`、`async <` 按 `parseParenthesizedArrowFunctionExpression(allowAmbiguity=false)` 试探到 `=>`，失败位置记入 `Scratch::failed_arrows`（tsc 的 `notParenthesizedArrow`），嵌套试探保持多项式
- [x] 类型实参内计算属性名中再出现的类型实参（用例见 `tests/relational_and_shift.rs`）：试探可以嵌套，失败的位置都记入 `Scratch::failed_type_arguments`，回溯总量保持多项式；属性名的 TS1169/TS1170 推迟到最外层类型实参成立后才报，不成立时按比较解析
- [x] TS 声明（`parser/declarations.rs`，用例见 `tests/ts_declarations.rs`）：`type`、`enum`（含 `const enum`）、`namespace`/`module`（含点分命名、字符串名称与简写模块 `declare module "m";`）、`global`、`declare`（var/let/const/function/enum/type/interface/模块）；`Context::AMBIENT` 跨函数边界保留，按 tsc 的 `checkGrammarStatementInAmbientContext`、`checkAmbientInitializer`、`checkGrammarModifiers`、`checkGrammarModuleElementContext` 报 TS1036/TS1183/TS1040/TS1221/TS1038/TS1039/TS1254/TS1255/TS1184/TS1234/TS1235/TS1035/TS2668，ambient 中跳过严格模式保留词的名称检查。语义模型新增 `ScopeKind::Namespace`（var 作用域）
- [x] 模块声明的 import attributes `declare module "*.css" with { type: "css" }`（ModuleDeclaration 的 `attributes`，用例见 `tests/ts_declarations.rs`）：按对象类型解析后以 `checkGrammarImportAttributesType` 逐成员检查（TS1552–TS1558）；名称不含 `*` 的 TS1550 与含多个 `*` 的 TS5061（与有没有 attributes 无关）取决于是否为模块增强，在文件结束时判定
- [ ] TS 声明的剩余部分：ambient `const` 初始值中的枚举成员引用（`isInitializerSimpleLiteralEnumReference` 需要类型）、`.ts` 的 ambient 中作名称的 `await`（取决于 `reparseTopLevelAwait`）。已处理：模块说明符可以是任意表达式（`import`、`export … from` 与 `require(…)`，checker 只报普通诊断 TS1141），枚举成员可以是私有名称（TS18024）
- [x] `class` 扩展（`parser/class_modifiers.rs`，用例见 `tests/class_members_ts.rs`）：`public`/`private`/`protected`/`readonly`/`override`/`declare`/`abstract` 修饰符、`abstract class` 与 `declare class`（含 `export`、`export default` 与装饰器）、`extends A<B>`、`implements`、（`static`）索引签名、可选方法、重载签名、参数属性与参数装饰器、`static readonly x: unique symbol`。新节点 ExpressionWithTypeArguments(127)、ModifiedParameter(128)。与 tsc 一样先读全部修饰符，知道成员种类后按 `checkGrammarModifiers` 检查，顺序与组合的错误统一为 `InvalidModifier`；其他诊断 TS1433、TS1187、TS1317、TS1172–TS1175、TS1318、TS1222，以及 ambient 类体的 TS1183、TS1039、TS1254 等。参数装饰器只接受 class 声明中有函数体的 constructor、方法与 setter
- [x] TS 模块语法（用例见 `tests/module_declarations.rs`）：`import type`（`ImportPhase::Type`）与 `export type { … }`、`export type * …`，内联 `type` 说明符（各节点的 `type_only`），`import a = require('m')` / `import a = N.b` / `export import`（`ImportEqualsDeclaration`、`ExternalModuleReference`），`export =`（`ExportAssignment`）；诊断 TS1363、TS2206、TS2207、TS1392、TS1191。`export as namespace` 在 `.ts` 中报 TS1314–TS1316，声明文件中的节点见阶段五；`require(<非字符串>)` 报 `Unsupported`；`export default interface` 与模块体中的 `export default`（命名空间中带 `default` 的声明报 TS1319，ambient 模块中非名称的表达式报 TS2714；命名空间中的 `export default 表达式` 是 checker 的普通诊断，接受）
- [x] TS Script 顶层的 `await x` 与 `for await`（用例见 `tests/await_expression.rs`）：与 `await using` 一样按 tsc 解析（`isAwaitExpression` 的前瞻、任何上下文都接受 `for await`），函数与枚举中报 TS1308、TS1103，顶层的在文件结束时按 `isFileProbablyExternalModule` 判定，不是模块报 TS1375、TS1431、TS2853 中最早的一处；模块中的 TS1378、TS1432、TS2854 取决于选项，接受。文件是模块而顶层有作名称的 `await` 时报尚未支持（`TopLevelAwaitReparse`，tsc 的 `reparseTopLevelAwait`）。命名空间与模块声明的体 tsc 看作非顶层，也不在 await 上下文中，不论文件是否为模块都报 TS1308、TS1103、TS2852（`Context::NAMESPACE`）；文件是模块而这条顶层语句中有作名称的 `await` 时同样报 `TopLevelAwaitReparse`
- [x] 诊断与模式隔离（main `89f33179`）：scanner/parser、binder 语法类与 checker `checkGrammar*`/`grammarError*` 的诊断码中，此前源码、测试与文档都没有提到的逐个核对，最小用例与不适用的诊断码及理由见 `tests/ts_diagnostics.rs`；其余由已有测试与 `ts_cases` 的官方基线覆盖，没有再逐个复核；取决于编译选项或类型信息的仍见上面各项。核对中发现并补上 `resolution-mode` 属性的 TS1454（不是 type-only 的 import、export 声明）与 TS1453（`import type`、`export type` 声明）。JS 模式下拒绝 TS 专有语法，清单按 parser.go `checkJSSyntax`（TS8002–TS8017、TS8037）与 program.go `getAdditionalJSSyntacticDiagnostics`（只剩参数装饰器）核对，用例见 `tests/mode_isolation.rs`

已核对：TS `function f(public a) {}` 的 TS2369 由 checker 的 `checkParameter` 报告，不是语法诊断，接受；箭头函数的参数相同。

## 阶段五：JSX/TSX 与声明文件

- [x] 语言选项：声明文件（`Language::TypeScriptDeclaration`，`.d.ts` / `.d.mts` / `.d.cts` / `.d.*.ts`，由调用方按扩展名选择；用例见 `tests/declaration_files.rs`）
- [x] 语言选项：`Language::Jsx`（JavaScript 加 JSX）、`Language::Tsx`（TypeScript 加 JSX）；`ts_cases` 按 `.jsx`、`.tsx` 选择，`.js` 也按 JSX 解析（tsc `getLanguageVariant`）
- [x] JSX 词法模式：`JsxText`、含连字符的 JSX 标识符、允许换行且不解析 `\` 转义的 JSX 属性字符串；parser 驱动的 JSX 文本与属性重扫描（`Lexer::scan_jsx_child`、`extend_jsx_identifier`、`scan_jsx_attribute_string`），文本中的 `>`、`}` 报错（TS1382、TS1381）
- [x] JSX 中的 HTML 字符引用（`parser/jsx_entities.rs`，用例见 `tests/jsx.rs`）：AST 给出解码值（JSX 草案 §1.5.3.1 的 SV），原文由 Span 取得，与 StringLiteral 一致；没有合法引用时仍零拷贝引用源码。名称表与 tsc 的 `entities` 相同，不合法的引用保持原样。首尾空白与换行的裁剪属于转换阶段（tsc `fixupWhitespaceAndDecodeEntities`），不做
- [x] JSX 元素与 Fragment：自闭合/配对元素、开闭标签名匹配校验、`<>...</>`、属性、spread 属性与子节点、命名空间名 `ns:tag`、成员名 `A.B`、表达式容器与空注释 `{/* ... */}`、`JsxText`；嵌套深度计入 JSX；语法检查 TS17000、TS17001、TS18007，并列元素 TS2657
- [x] TSX 歧义消解：带类型实参的 JSX 元素 `<Comp<T> />`、禁用 `<T>x` 尖括号断言、泛型箭头 `<T,>(x) => x` / `<T extends U>(x) => x` 与 JSX 的区分
- [x] 声明文件的 ambient 上下文与顶层规则：整个文件置 `Context::AMBIENT`，顶层逐条按 ambient 模块的体检查，另有 TS1046（`MissingDeclareModifier`）；`export as namespace N;` 为 NamespaceExportDeclaration(132)；`await` 总可以作名称。是否为模块只看语法，`SourceType` 不起作用
- [ ] 声明文件的剩余用例（`ts_cases` 中 2 个）：取决于类型的枚举成员引用与索引签名键类型各 1 个（`declare` 与 `abstract` 顺序颠倒的 TS1029 已处理）。`duplicatePackage.ts`、`duplicatePackage_withErrors.ts` 中内容为 `content not parsed` 的文件因包去重不被 tsc 解析，运行器按没有参与编译排除（声明文件 1134/1138 → 1134/1136）

## 阶段六：全量验收

- [x] 四条线各自的规则覆盖率与上游通过率统计：规则覆盖为 `rule_coverage`（JavaScript）与 `ts_rule_coverage`（其余三条线），上游通过率为 `test262` 与 `ts_cases`。TS `main` `89f33179` 的规则级覆盖：TypeScript 487/487、JSX/TSX 25/25、声明文件 18/18，补齐前为 359/488、11/25、17/18（TS1207 改记为不适用）。不计入的诊断码：取决于选项的（`OPTION_DEPENDENT`）、有意不检查的（`UNCHECKED`）、不适用的（`NOT_APPLICABLE`）
- [ ] 清空全部 pending 测试
- [ ] 性能对标结论：在 CodSpeed 持续跟踪，给出与 Yuku 等工作量对比的结果

上游 fixture 可在各阶段能处理原始输入时逐批引入。不在范围内：类型检查、类型推断、模块解析、代码生成；诊断后继续解析的错误恢复也不是当前验收要求。
