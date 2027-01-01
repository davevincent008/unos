# 项目协作方式

- 默认由 Agent 直接实现完整功能；只有用户主动提出“Rust 教程”模式时，才读取并遵循 [rust-tutor](.agents/skills/rust-tutor/SKILL.md)。
- 默认用中文讲解；图解使用 `text` 代码块里的文本图，除非用户明确指定其他形式。

- 只做用户要求的事；发现其他值得做的工作，在结尾列出，不顺手修改。

## 目标

复刻 [Yuku](https://github.com/yuku-toolchain/yuku) 的能力：解析、ESTree 输出、遍历与修改、打印与 source map、含跨文件的语义分析，以及 npm 与 WASM 入口。推进顺序见 [TODO.md](TODO.md)；当前已实现的子集以中英文 README 为准，不要把目标当成已有实现。

复刻的是能力，不是行为。Yuku 也有缺陷和没有覆盖的地方，与下表冲突时不照搬，并在测试注释中写明差异：

| 问题 | 以谁为准 |
|---|---|
| 接受与拒绝 | ECMA-262 与 tsc，见下文“基准” |
| 树的形状 | [ESTree](https://github.com/estree/estree) 与 [TypeScript-ESTree](https://typescript-eslint.io/packages/typescript-estree/)，用 Oxc 的输出对照 |
| 功能范围与 API | Yuku |
| 性能 | Yuku，两边产物相同时才比较 |

不在范围内：类型检查、类型推断、把 TypeScript 转成 JavaScript、自定义语法扩展（Yuku 的 dialect），以及选择 ES 版本的选项（类似 acorn 的 `ecmaVersion`）。解析始终以“基准”中的 ECMA-262 版本为准，之后的提案由 `ParseOptions::proposals` 控制：旧代码按新版几乎都能解析，而旧版本的拒绝规则没有上游用例可核对。跨文件分析只解析相对路径，其他模块由调用方提供解析函数。

### 差异的优先级

发现与基准不一致时，先分级，再决定做不做：

| 级别 | 情形 | 处理 |
|---|---|---|
| 必修 | panic、耗尽线程栈；AST 或 Span 错误；拒绝合法代码 | 优先于新功能；写法罕见的可以排后，但不能只记录 |
| 必修 | Test262 或 `ts_cases` 的计入用例不符 | 保持 100% |
| 只记录 | 上述用例之外、实际代码中几乎不出现的误收 | 在 TODO 记一行，可以加测试固定现状；不单独开 PR，改到相应代码时再修 |

判断“几乎不出现”时看写法本身，例如名叫 `await` 的变量、含转义的关键字；拿不准就按必修处理。

## 辅助工具与规范说明

- 优先复用现有 Rust 测试和 Cargo 工作流；确实需要新增辅助工具时，统一用 Rust 编写，不新增 JavaScript 或 Python 辅助脚本。例外有两类。一是随 npm 包发布的 JavaScript/TypeScript 源码及其测试；二是 `crates/unos/examples/yuku_compare/` 下的两个入口：`driver.zig`（调用 Yuku 只能用 Zig）与 `driver.mjs`（JS 读取只能在 JavaScript 中测量）。它们只跑到指定终点并输出测量值，其余逻辑留在 Rust 中。
- 控制Review和maintenance成本，避免巨型自动生成 JSON、重复的规范清单，以及为规范跟踪批量引入暂未使用的第三方资料
- 规范说明优先写在相关功能的测试注释中；确实需要补充说明时，保持简短、可人工审阅，并随对应功能一起维护。
- README 只说明核心目的、支持子集和 wire 契约，不写示例输入的节点数、wire 字节数等随实现变化的细节；演示程序的输入可以随时调整，不必同步 README。
- 代码注释优先中文，关键字，核心概念允许保留英文

## 规范基准与扩展 SOP

扩展 lexer、parser、AST 或 wire 时遵循本节，教程中的代码也一样。规范正确性是验收底线；在符合规范的方案中，性能是第一取舍标准，核心性能与使用体验对标 Yuku。解析部分要完整覆盖 JavaScript、TypeScript、JSX/TSX 和 TypeScript 声明文件的词法、语法、类型语法的 AST 与 Span，以及解析阶段诊断。

### 基准

| 范围 | 判定预期 | 补充用例 |
|---|---|---|
| JavaScript | [ECMA-262 ES2026](https://tc39.es/ecma262/2026/)；标识符字符采用 Unicode 18.0.0 | [Test262 `2e58f87d`](https://github.com/tc39/test262/tree/2e58f87d8350ad51224617a041c6e041d52f8444) |
| TypeScript、`.d.ts` | [microsoft/TypeScript `main`](https://github.com/microsoft/TypeScript/tree/main/tsc) 上 Go 实现的 `tsc/internal` 源码（scanner、parser、binder、checker）与 `tsc/testdata/baselines/reference` 基线 | `main` 的 `tsc/testdata/tests/cases` |
| JSX/TSX | 语法形状参考 [JSX 草案 `d614ce76`](https://github.com/react/jsx/tree/d614ce76e6ea996ea6dfa122f2a7be71ed96e6eb)；接受与拒绝以 TypeScript `main` 的行为为准 | 同上 |
| 树的形状 | [ESTree](https://github.com/estree/estree)；TS 与 JSX 节点按 [TypeScript-ESTree](https://typescript-eslint.io/packages/typescript-estree/) | [parser-test-suite `6be67a6d`](https://github.com/yuku-toolchain/parser-test-suite/tree/6be67a6d6ca54e98b7e97ce574713ea8f0b8816a) 中由 Oxc 生成的快照 |

- TypeScript 没有仍在维护的语言规范（1.8 版已归档，并在 [#51791](https://github.com/microsoft/TypeScript/pull/51791) 中删除）。TypeScript 7 起编译器改为 Go 实现，`main` 上的源码和基线就是它的规范；6.x 的 JS 实现不再作为依据。
- ECMA-262、Test262、JSX 草案和 parser-test-suite 使用固定版本或提交的永久链接；更换这些基准须单独提交，并同步更新 README 和测试中的链接。TypeScript 跟随 `main`：引用写 `main` 上的文件路径和函数名，不写行号；核对 TS 行为时，在提交说明里记下当时 `main` 的提交号。`main` 变化导致测试预期不符时，重新核对并同步更新测试和注释。
- 统计 TypeScript 官方用例与规则覆盖时，本地与 CI 都用固定提交，唯一来源是 `ts_cases/codes.rs` 的 `TYPESCRIPT_COMMIT`。每月更新一次，单独开 PR：改这个常量，更新 `target/typescript` 的检出，重跑 `ts_cases`、`ts_rule_coverage`（都带 `--require-all`），处理新出现的不符，并更新 `TODO.md` 中的提交号与通过数。
- 树的形状只约束 ESTree 输出。内部 AST 按性能设计，不必与 ESTree 同形，但 ESTree 需要的信息都要能从 AST 与源码得到。快照不是规范：Oxc 也有缺陷，与 ESTree 或 TypeScript-ESTree 不符时以后者为准，差异逐条列出并写明理由。该仓库没有声明许可证，只检出到 `target/` 下使用，不收入本仓库。

### TypeScript 与 JavaScript 的分工

- **共享语法与模式差异。** 在相同上下文中，JS 和 TS 规则一致的语法共用解析实现和同一组 JS 用例。TS 模式还支持 TS 专有语法，也可能对合法的 JS 源码报告语法错误，或将其解析为不同的 AST。例如，`f<T>(x)` 在 JS 中是两次比较，在 TS 中是带类型实参的函数调用。JS 模式拒绝只能按 TS 语法成立的写法，对应 tsc 在 JS 文件中通过 `getAdditionalJSSyntacticDiagnostics`（`tsc/internal/compiler/program.go`）报告的诊断。
- **冲突时，如何取舍。** JS 模式只以 ECMA-262 为准。TS 模式默认与 JS 模式相同；只有 TS `main` 的源码或基线证明 tsc 行为不同时才跟随 tsc，并在测试注释中同时引用 ECMA-262 章节和 TS 证据。
- **怎样算语法错误。** tsc 总会恢复并生成 AST，因此按诊断判断，不按有无 AST。以下诊断都属于 parser 职责，对应 ECMA-262 的语法和早期错误：scanner/parser 的诊断（`Program.GetSyntacticDiagnostics`）、binder 的语法类诊断（如 `checkContextualIdentifier` 报告的 TS1212）、checker 的 `checkGrammar*`（`tsc/internal/checker/grammarchecks.go`），以及 checker 其他位置用 `grammarErrorOnNode` 等 `grammarError*` 函数报告的诊断（如 `checkNullishCoalesceOperands` 的 TS5076）。类型和控制流诊断（如 TS2454）不属于。按诊断在源码中的产生位置分类，错误码区间只作线索。
- **上下文。** JS 模式按 ECMA-262 分别验证 Script/Module 和严格/非严格；Annex B 单独跟踪。TS 模式始终严格：TS 7 已移除 `alwaysStrict: false`（`program.go` 中的 `createRemovedOptionDiagnostic`），binder 的 `checkContextualIdentifier` 不区分严格性，只跳过 ambient 上下文（`declare`、`.d.ts`）和 JSDoc。带 `@alwaysStrict: false` 的 fixture 不适用。
- **词法分工。** TS 上下文关键字在 lexer 中保持 `Ident`，由 parser 按位置识别：lexer 查保留字时顺带给不含转义的拼写分类（`Token::contextual`，词表见 `identifier.rs` 的 `reserved_words!`），parser 匹配 `Contextual`，不再比较源码原文。类型参数中 `>`、`>>` 的拆分，以及正则、模板、JSX 文本的重新扫描，都由 parser 驱动 lexer 完成（对应 scanner 的 `ReScanGreaterThanToken`、`ReScanSlashToken`、`ReScanTemplateToken`、`ReScanJsxToken` 等），不预先收集 token 数组。

### 每条规则的步骤

1. **查现状。** 阅读相关实现、测试和 README 中的当前子集。
2. **定规则和出处。** 写明规则所在层（lexer、parser 或早期错误）、适用的语言模式和上下文，并给出证据：ECMA-262 章节号，或 TS `main` 上的文件路径、函数名加 fixture/基线路径。找不到证据时不猜测预期，先问用户。
   - 早期错误的措辞逐字核对，不凭记忆：例如 §14.7.5.1 要求 for-in/of 左侧的 AssignmentTargetType 不是 *invalid*（非严格代码中的调用属于 web-compat，可以接受），与“必须是 simple”不同。tc39.es 的规范页过大，网页抓取工具只能读到目录；用 `curl` 把 `https://tc39.es/ecma262/2026/multipage/<页面>.html` 下载到临时目录，再按 `<emu-clause id="sec-…">` 截取章节正文。
   - TS 的诊断要确认产生位置（parser、binder，还是 checker 的 `checkGrammar*`/`grammarError*`）。例如 TS2406 是 checker 的普通诊断，TS 模式因此接受 `for (a + b in c)`。
3. **定性能方案。** 按下文“性能与体验规则”审视扫描方式、复杂度、内存分配、数据布局与热路径影响。
4. **实现并同步共享结构。** 新增或修改 AST 节点只改 `crates/unos-parser/src/nodes.rs` 的节点清单：`NodeData`、`WireTag`、wire 编码、调试树和布局表都由它生成，payload 超过 6 个字在编译期报错（放不下的字段改用子节点或 extras）。同一提交中还要：用 `UNOS_BLESS=1 cargo test -p unos-parser generated_javascript` 重新生成 `js/wire.mjs` 的布局表、`js/estree.mjs` 的构造函数，以及 `js/nodes.mjs`、`js/nodes.d.ts` 的节点表与类型；在 `tests/js_wire.rs` 的 `javascript_reads_every_wire_tag` fixture 里补一段含新节点的源码；在中英文 README 的 wire 表补一行，开头的 payload 字名以 `readme_wire_tables_list_every_tag` 报出的为准。新的运算符或种类枚举用 `ast.rs` 的 `wire_enum!` 声明，并加进 `wire/mod.rs` 的 `enum_wire_fields!` 与 `ast_tree.rs` 的 `scalar_tree_fields!`；新的字段类型要实现 `WireField` 与 `TreeField`，并在 `tests/wire.rs` 补逐字节用例。新增 token 或诊断时，同样检查全部使用方。ESTree 的形状只写在 `crates/unos-parser/src/estree/table.rs`，TypeScript 专有的在 `table/typescript.rs`：新增节点时在表中加一项，尚不输出的列入 `PENDING`，并运行 `estree_snapshots` 示例（带与不带 `--js` 各一次）；子节点的源码顺序与 ESTree 的字段次序不同时，在 `estree/node_types.rs` 的 `SOURCE_ORDER` 中列出。遍历与打印落地后，新增节点还要在同一提交中同步它们。发布到 crates.io 或 npm 之前，wire 布局可以直接做不兼容修改，`VERSION` 保持 1，不递增，也不保留旧版本兼容。
5. **补测试。** lexer、parser 和早期错误的测试分层存放，层内按语法功能拆分。
   - 最小正例检查 token、AST、值或 Span；边界和反例检查诊断种类和字节偏移是否命中目标规则。
   - 需要区分语言模式时，JS 和 TS 两种模式各验证一次，例如类型注解在 JS 模式被拒绝、在 TS 模式生成 AST；TSX 中 JSX 与泛型、类型断言的歧义要有专门用例。修复问题时保留最小复现。
   - 规范允许但未实现的输入放进 pending 测试，实现后迁为正例。这类输入必须报 `ParseErrorKind::Unsupported(..)`；只有能确定输入非法时才报语法错误种类，`is_syntax_error()` 据此区分两者。
   - 出处写在测试注释里，沿用现有的 `ES2026 §x` 和固定提交链接格式。用例针对单条规则时写精确标签：`§14.2 Block`（该节定义的产生式）、`§13.15.1 EE#2`（早期错误条款内从 1 连续编号的第 2 条）；引用 JSX 草案等其他文档的节号时，在同一行的节号之前写明“草案”；`rule_coverage` 示例据此统计规则级覆盖，并校验节号与条目序号。TS 用例写诊断码 `TS1005` 或 `tsc/internal/ast` 的节点种类 `KindEnumMember`，由 `ts_rule_coverage` 示例统计；它只看引用，注释提到诊断码时须确有断言。
6. **更新文档并验证。** 同步中英文 README 的支持子集。开发中只跑与改动相关的测试；提交前完整运行一次 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` 和 `cargo test --workspace --locked`，通过后没有新改动就不重复运行。难以复现的缺陷和高风险改动（如 AST 布局、回溯）可按需多查。涉及热路径、AST 布局或 wire 时，同步维护 `bench_parse` 对应 workload（`crates/unos/examples/bench_parse/workloads.rs`），提交前运行 `cargo run --release --locked -p unos --example bench_ci -- --base HEAD --format commit`，把输出写进本次提交说明；推送后查看 CodSpeed 报告。

### 性能与体验规则

性能目标是追平并超越 Yuku 的原生解析与跨语言读取吞吐，同时保证诊断精确、接口清晰且零热路径体验税。

- **安全红线与精简依赖。** workspace 设有 `unsafe_code = "forbid"`，不引入 `unsafe`，也不为优化引入臃肿的第三方运行时依赖。例外只有今后的 Node.js 原生插件与 WASM 绑定 crate：导出函数要用 `no_mangle` 之类的属性，同样受该 lint 限制，所以它们可以单独设置 lint；其中只放绑定，不放解析逻辑，也不手写 `unsafe` 块。在 100% Safe Rust 下榨取性能：用 `as_bytes()` 配合前置范围检查消除循环内冗余边界断言，用 256 项字节查表、位掩码和 `as_chunks` 按块处理引导编译器自动向量化。
- **字节级词法快路径。** Lexer 热路径按字节流（`&[u8]`）而非逐 `char` 解码扫描：ASCII 标识符、数字、空白、注释与字符串主体必须走紧凑字节循环或按块跳过，只在遇到 `\`、行终止符或非 ASCII 字节（`>= 0x80`）时落入 UTF-8 / 转义慢路径。解码含转义文本时按无转义连续区间整段拷贝（`push_str`），禁止逐字符 `push`。关键字识别与词法分类优先采用编译期展开 `match`、完美哈希或位掩码（参照 `identifier.rs` 的 `reserved_words!`），禁止运行时线性遍历表或 `memcmp` 二分查找。
- **全链路线性复杂度与栈安全。** 词法、解析与早期错误校验均须保持线性复杂度（绑定、参数、标签、私有名、导出等查重：统一用 `parser/names.rs` 的原语，短列表走栈上线性快路径，长列表按名称散列排序，上限 $O(n \log n)$，参照 `SHORT_NAME_LIST`；严禁无界 $O(n^2)$ 嵌套扫描）。递归解析统一受 `ParseOptions::max_nesting_depth`（默认 256）约束，确保 Native、WASM 与 JS 跨宿主接受边界一致且绝不耗尽调用栈；该选项只在 Rust API 公开，今后的 WASM、JS 或 Node 入口不得暴露它，固定使用 `DEFAULT_MAX_NESTING_DEPTH`（同 Yuku：Zig API 公开 `max_depth`，npm API 隐藏）；不受该上限限制的左结合长链、成员链或括号链，在校验、遍历和 wire 编码时必须用循环或显式栈，禁止无界递归。
- **Cover Grammar 优先与零成本回溯。** 对象/数组解构与箭头参数等歧义优先采用 Cover Grammar 一遍解析并原地改写节点，避免回退重扫。短前瞻用克隆 `Lexer`（如 `peek_token`）零分配完成；TS/TSX 确需试探回溯的歧义（泛型箭头、泛型调用、类型断言与 JSX）必须限定回溯范围、用纯标量水位线快照 O(1) 截断回滚全部状态（lexer 游标、`Parser::state` 整份复制、`node_data`、`node_spans`、`extras`、`string_pool` 与 `Parser::scratch` 各栈的长度；实现为 `parser/checkpoint.rs` 的 `Checkpoint` 与 `Parser::try_parse`，新增暂存栈或栈外标量时同步加入快照），试探失败路径严禁构造含堆分配的诊断，并必须配套深层嵌套反退化测试。
- **Arena 纪律与零隐式分配。** 禁止新增按 token、按节点或按次试探的堆分配；解析期暂存缓冲应复用同一块内存，外部传入的 `Bump` 须保持可 `reset()` 以支持多文件批处理复用物理内存。仅含转义的文本解码入 `string_pool`，其余一律零拷贝借用源码。同一 `Bump` 中多个 `ArenaVec` 交错扩容无法原地扩展（见 `Ast::new`）：新增并行数组必须按源码长度合理预留容量；未来的注释、token 流等可选产物在未开启时必须保持零分配、零收集开销。
- **紧凑布局与缓存局部性。** 严守编译期大小断言：`size_of::<NodeData>() <= 24`（加 8 字节 `Span` 恰好每条 64B 缓存行容纳 2 个节点）与 `size_of::<Token>() <= 16`（保持 `Copy`，禁止往 `Token` 塞解码值或堆类型）。大载荷或低频可选字段放入 `extras` 或子节点；子枚举保持 1 字节紧凑表示，多个布尔修饰符（如 `async`、`generator`、`readonly`、`declare`）打包为位标志，禁止堆砌 `bool` 字段。
- **冷热分离与内联纪律。** 跨模块高频短函数（如 `Ast::add_node`、`Ast::text`、`Ast::data`、`is_identifier_start`、`is_identifier_part`）显式标注 `#[inline]`，防止新增枚举变体改变 codegen unit 划分导致意外失联。把热路径代码拆成新函数，或让已有函数多一处调用方（如 `validate_assignment_target`）之后，它往往不再内联；这类改动必须逐函数核对 Ir（方法见下文“定位回退”）。`#[inline]` 只在实测有效时保留，注释里写的数字必须是实测值：拆出的 `declaration_list` 标注 `#[inline]` 后 Ir 毫无变化，真正起作用的是推迟读取 Span。递归下降路径上的强制内联写成 `#[cfg_attr(not(debug_assertions), inline(always))]`：debug 构建同样执行 `inline(always)`，会把非递归分支的临时变量并入递归路径的栈帧，使默认深度上限在 debug 下耗尽 2 MiB 线程栈（Windows 的栈帧比 Linux 约大 8%）。确定的报错与 `Unsupported` 构造路径标注 `#[cold]`，将错误格式化和 `String` 分配隔离在热循环与指令缓存之外；严禁给常规语法必经的校验路径误标 `#[cold]`。
- **模式隔离与跨端协议契约。** TS、JSX 与 Annex B 的额外分支不得给纯 JS 热路径加税：先判断语言模式或轻量前件，再做额外扫描或前瞻（参照 `at_interface_declaration`）。Wire 协议保持 4 字节对齐的定长记录与 `try_reserve_exact` 单次预留写入；底层的 JS 读取端基于二进制视图（`DataView` / `TypedArray`）按需访问，不为遍历创建逐节点包装对象，纯 ASCII 源码免除额外偏移换算表开销；ESTree 对象由单独的入口在调用方需要时生成。原生解析、wire 编码、二进制读取与生成 ESTree 对象须分项独立计量，不得混算；与 Yuku 的 ESTree 解码比较时，只能用同样生成 ESTree 的入口。
- **体验零热路径税与确定性实测准绳。** 优秀体验不能向热路径收税：AST 统一用左闭右开 UTF-8 字节 `Span` 精确定位，行列号与 UTF-16 偏移仅在诊断展示或调用方查询时惰性换算；任意畸形或超深输入均须返回结构化 `ParseError`（严格区分语法错误、`Unsupported` 与实现上限），绝不 panic。**性能结论只依据确定性指标**：Valgrind Callgrind 退休指令数 `Ir` 与 `Bump::allocated_bytes()` 内存用量；耗时受调频与调度噪声影响，只作参考。修改热路径、AST 布局或 wire 时，用 `bench_ci --base <基线> --format commit` 在本地对比，把输出写进同一个提交的说明，不另做 `docs(bench)` 提交，也不在 workload 注释里写 CI run 号（只比较同机两侧的差值：不同 CPU 与 glibc 的绝对 `Ir` 不同，本地与 CI 相差约 0.1%～0.5%）。CI 侧由 CodSpeed（`.github/workflows/codspeed.yml`，simulation 模式）记录每次推送的分场景 `Ir`，历史与回归以 CodSpeed 报告为准。与 Yuku 的差距用 `yuku_compare` 示例测量（双方提交固定、从源码累计到同一终点），不直接比较两边 CodSpeed 上的场景：Yuku 的 `native parse` 还包含收集注释与序列化。无确定性实测数据不得声称提速，接受指令数或 Arena 内存回退须说明理由。
- **定位回退。** `bench_ci` 只给出总量，新增 workload 时总量里包含新场景。判断已有场景有没有回退，要临时去掉新场景，再与基线对比一次。确有回退时逐函数比较：用 `git worktree` 检出基线，两侧都带 `RUSTFLAGS=--remap-path-prefix=<源码根>=/unos` 构建 `bench_parse`，各自运行 `valgrind --tool=callgrind --collect-atstart=no --toggle-collect='unos_parser::parser::parse_with_options' … --once=parse --workload <名称>`（不加这两个 collect 选项时，构造基准输入的指令也会计入，把单场景的回退稀释；`--once=wire` 改用 `--toggle-collect='*unos_ci_bench_gate_wire*'`），再用 `callgrind_annotate --inclusive=no` 按函数名对齐求差；用 `--tree=caller` 查是哪个调用方让某个函数的开销变多。需要精确到源码行时，两侧都加 `CARGO_PROFILE_RELEASE_DEBUG=line-tables-only` 构建，并把输出文件中的 `/unos/` 替换回各自的源码路径，再用 `--auto=yes` 注释源码。逻辑未变、只在单个循环里多出约每节点一条指令（例如 `to_wire_bytes` 的 `match` 多了分支）是代码生成变化，写明后可以接受，不靠反复调整代码布局去碰运气。
- **解析上下文用位标志。** 函数、循环、`switch`、严格模式、JS Module 与 `[~In]`、`[Await]`、`[Yield]` 文法参数都放在 `Parser::context`（`Context` 位标志），用 `with_context` 整体保存与恢复，名称校验 `validate_name` 直接读它；不再给 `Parser` 加 `bool` 字段或另建上下文结构体。函数边界用 `in_function` 只保留跨函数的位（`STRICT`、`MODULE`）。以后的 `[Return]`、类体等同样加一位；`[~In]` 这类参数还要在所有 `[+In]` 的子位置（括号、实参、计算成员、条件表达式的 `?` 分支等）恢复，并补嵌套用例。前瞻时注意 `is_name_token` 对保留字也返回真：`let in` 中的 `in` 不能作绑定名。

### 验收

每项能力落地时按下表验收，之后不得回退。尚未落地的能力不影响其他项的验收。

| 能力 | 验收标准 |
|---|---|
| 解析与诊断 | 见下文的规则覆盖与上游通过率 |
| ESTree 输出 | 快照语料的 `pass` 用例逐字段一致，含位置；收集注释落地后也比较注释；列明理由的差异除外 |
| 遍历与修改 | 每个节点恰好访问一次，且按源码顺序；打印落地后，修改过的树打印出来能重新解析 |
| 打印 | 输出能重新解析成相同的 AST，再次打印结果不变，不丢失也不重复注释；source map 中每个标识符都映射回原来的名称与位置 |
| 语义分析 | 声明与引用的对应关系同 tsc 的 `.symbols` 基线一致，只比较不依赖类型信息的名称；跨文件部分另测导入、再导出与循环依赖 |
| npm 与 WASM | 同一输入在 Rust、Node.js 原生插件与 WASM 中的语法树和诊断一致 |
| 稳健性 | 变异输入不 panic、不耗尽线程栈；固定提交的真实项目中，tsc 接受的源文件全部接受 |

解析与诊断按 JavaScript、TypeScript、JSX/TSX、声明文件分别统计，每条线跟踪两项：

- **规则覆盖：** 适用规则中带出处测试的比例。计数单位：JavaScript 为 ECMA-262 的每个产生式和每条早期错误；其余三条线为 TS `main` 中的每种语法节点和每条语法类诊断消息。
- **上游通过率：** Test262 与 TS 官方用例分开统计，不能互相代表；TS 结果注明统计时 `main` 的提交号。两项指标都由 CI 用 `--require-all` 把关，低于 100% 即失败。
  - Test262 只计 `features` 都已进入 ES2026 的用例：`negative.phase: parse` 必须拒绝，其余必须接受；由 `flags` 决定 Script/Module 和严格性。
  - 拒绝只有在 `ParseErrorKind::is_syntax_error()` 为 `true` 时才算正确拒绝；`Unsupported(..)` 和实现上限（`SourceTooLarge`、`NestingTooDeep`）的拒绝，正例和反例都计为未通过。
  - TS 用例取自 `tsc/testdata/tests/cases`，按 `@filename` 扩展名选语言、按 `@` 选项选上下文；预期取 `tsc/testdata/baselines/reference` 中 `.errors.txt` 的语法类诊断（无该文件即无诊断）。只有类型诊断的用例必须接受。binder 和 checker 的语法诊断只在文件没有解析错误时出现，所以含解析错误的用例只要求拒绝。
  - 同一诊断码既由语法类位置、又由普通诊断报告时，对照诊断所在的源码与 tsc 的产生位置判定，逐个文件列入 `ts_cases/verdicts.rs`；有未判定的文件时 `--require-all` 失败。
  - 结论取决于类型信息或编译选项、单文件解析器无法判定的 TS 用例，逐个核对 tsc 的产生位置后列入 `ts_cases/differences.rs`，不计入通过率；语法上能确定的照常判定，不确定的一律接受。JavaScript 用例中 tsc 与 ECMA-262 结论不同的，以 ECMA-262 为准，核实后列入同一名单。两份名单过时时 `ts_cases` 都以失败退出。

pending 测试就是待支持清单。解析与诊断的最终验收要求两项指标都达到 100%，并且 pending 清空；上游用例覆盖不到的规则用本地用例补齐。上游用例由 `test262` 与 `ts_cases` 示例直接从 `target/` 下的检出运行；确需把上游用例收入仓库时，保留上游路径、原文和许可，并记录来源提交号。

### 分支管理

在功能分支上修改和测试，验收通过后提交、推送并开 PR，由用户合并；不直接向 main 提交或推送。
