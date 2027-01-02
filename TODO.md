# TODO

本文件只做导航与排序，不是规范清单。当前支持的语法以 README 为准，待支持的具体输入以 pending 测试为准，规则出处写在测试注释里（见 `AGENTS.md`）。每完成一项就打勾（`[ ]` 改为 `[x]`），并把对应 pending 用例迁为正例；一个阶段全部完成后，把它压缩为“里程碑”中的摘要，细节留给 git 历史和测试注释。阶段编号就是推进顺序。

总目标是复刻 Yuku 的能力，范围、判定依据与各项能力的验收标准见 `AGENTS.md`。JavaScript、TypeScript、JSX/TSX 与声明文件的解析已基本完成，接下来依次是：

```text
阶段六  ESTree 输出，与 Oxc 快照逐字段对照   ← 当前
阶段八  npm 包与 WASM
阶段九  打印与 source map
阶段十  跨文件语义分析
持续    统计与 CI、模糊测试、真实项目回归、性能
```

## 里程碑

### 阶段一：JavaScript ES2026（2026-12-08 完成）

- **Test262 `2e58f87d`：42697/42697 全部通过**（正例 38330，反例 4367；Script 非严格、Script 严格、Module 均为 100%）。另有 6100 例的 feature 不在 ES2026，跳过不计。运行命令：`cargo run --release --locked -p unos --example test262 -- [--filter <目录>] [--list-failures] [--staged]`。
- **范围**：ES2026 的全部词法、语法与早期错误，以及 Annex B（B.1.1 HTML 风格注释、B.1.2 正则、B.3.1–B.3.5）。支持子集以 README 为准，规则出处见 `crates/unos-parser/src/tests/` 下按语法功能拆分的各模块。
- **基础设施**：cover grammar 一遍解析并原地改写为模式；parser 驱动的重扫描（`>`、正则、模板续段）；`Context` 位标志；声明名表、标签集与私有名称表（`parser/scope.rs`、`Parser::labels`、`parser/private_names.rs`）；`nodes!` 节点清单生成 `NodeData`、wire 与调试树。
- **三入口**：`syntax::parse`（只取 AST）、`semantic::check`（作用域早期错误）、`semantic::analyze`（作用域、声明、引用模型）已落地，根入口 `parse` 保留一遍检查与原有首错顺序。在 24 个 JS 场景上，纯语法比原基线少 3.50% Ir，语法加独立检查比一遍检查多 4.80% Ir。
- **已有的 TypeScript**：顶层 `interface`（必填、带类型注解的属性）、非空断言 `a!`。“合法输入被报成语法错误”的 P0 缺陷表当时已清零，之后由官方用例发现的见阶段四。

### 阶段二：基础设施与性能（2026-12-29 完成）

- **CI 与规则覆盖**：Test262 接入 CI，未全部通过即失败；`rule_coverage` 统计 ECMA-262 每个产生式和每条早期错误的带出处测试，共 605 个单元。
- **解析核心**：`Checkpoint` 与 `Parser::try_parse` 的 O(1) 回滚；16 字节且为 `Copy` 的 `ParseError`，行列号按需换算（`position` 模块）；函数签名放在 extras 中参数列表之前；子节点遍历由 `nodes!` 清单生成；每个函数边界计一层嵌套深度；`ParseOptions` 用 `Default` 加 `with_*` 设置。
- **语义模型**：`Symbol`、`Name::access`、`SymbolIndex`、`implicit_writes`，含 `var arguments` 与 Annex B 块级函数的 var 绑定。声明种类（`let`、`const`、import 等）尚未记录。
- **class 字段初始值中的 `await`、`yield`**：JavaScript 按 `[~Yield, ~Await]` 解析并报语法错误，TypeScript 按 tsc 处理。规范缺陷 tc39/ecma262 #2437、#3333 尚未修正，规范若作出不同的修正再同步。
- **性能**：`yuku_compare` 在 7 份真实代码上的 Ir 几何平均（unos `72fc9ef` ÷ Yuku `22cd8216`，小于 1 表示 unos 更少）如下，2027-01-02 重测。语义阶段的剩余思路都已实测为更慢，不再单列待办。生成 ESTree 是在 JavaScript 中由 wire 数据建出整棵树，两边的树完全相同。三项口径：首次；预热期（第 10～30 次，含 V8 的编译与 GC）；机器码（预热之后，不含编译与 GC 的影响）。

  | 语法树 | 检查 | 模型 | 检查加模型 | wire 编码 | 首次生成 ESTree | 预热期每次生成 | 机器码每次生成 | 编码加首次生成 |
  |---:|---:|---:|---:|---:|---:|---:|---:|---:|
  | 1.07 | 0.70 | 1.01 | 0.95 | 0.31 | 0.82 | 0.97 | 0.99 | 0.81 |

### 阶段三：ES2026 之后的提案（2026-12-17 完成）

- **范围**：`ParseOptions::proposals` 控制 `using`/`await using`、decorators（含 `accessor`）、`import source` 与 `import defer`。JavaScript 默认按语法错误拒绝；TypeScript 不看开关，总是解析。
- **Test262**：带这些 feature 的用例 956/956，单独统计，不计入 ES2026 通过率。运行时加 `--proposals <feature 列表|all>`。
- **依据**：decorators 以 tc39/ecma262 的 PR #2417 为准，phase import 以 PR #3492 与 proposal-defer-import-eval 为准；对应的提案仓库说明已过时。

### 阶段四：TypeScript（2026-12-28 完成）

- **范围**：类型注解与全部类型语法、类型参数与类型实参、三种断言、接口、class 扩展、类型别名、枚举、命名空间、`declare`、TS 模块语法，以及模块顶层 `await` 的重新解析。支持子集以 README 为准，规则出处见 `crates/unos-parser/src/tests/` 的各模块。
- **官方用例**（`main` `89f33179`）：13745/13745。运行命令：`cargo run --release --locked -p unos --example ts_cases -- [--filter <目录>] [--list-failures] [--staged]`。
- **规则覆盖**（`ts_rule_coverage`）：487/487。
- **核对工具**：`tsc_compare` 用本机的 tsc 逐段比较接受与拒绝，只列出不一致的输入。

### 阶段五：JSX/TSX 与声明文件（2026-12-25 完成）

- **范围**：`Language::Jsx`、`Language::Tsx`、`Language::TypeScriptDeclaration`；JSX 词法、元素与 Fragment、HTML 字符引用解码、TSX 中 JSX 与泛型的歧义，以及声明文件的 ambient 与顶层规则。JSX 文本首尾空白的裁剪属于转换阶段，不做。
- **官方用例**（同一提交）：JSX/TSX 489/489，声明文件 1140/1140。
- **规则覆盖**：JSX/TSX 25/25，声明文件 18/18。

### 阶段七：遍历、注释与错误恢复（2026-12-30 完成）

- **遍历与修改**：`traverse` 模块按源码顺序进入与离开节点；`traverse_mut` 与 `Ast` 的 `create_*`、`replace_*` 修改语法树。改过的树尚不能重新建立语义模型（阶段十）。
- **注释与 token**：收集注释、把注释附到节点上、保留全部 token，都是可选产物，关闭时零分配、零收集开销。
- **错误恢复**：`syntax::parse_recovering` 出错后仍返回语法树与全部诊断，做法见 `parser/recovery.rs`。照常解析失败后才再走一遍带恢复的解析，正常输入的解析 Ir 不变。
- **CommonJS**：`SourceType::CommonJs` 以 Node.js 的模块包装函数为准，用例见 `tests/commonjs.rs`。

## 长期有效的约定

- **作用域标记**：声明类语法落地时，在 `Parser` 的 `scope_rules` 置位，并同步 `semantic::scan_scope_rules`；两者不一致时 debug 构建断言失败。
- **取决于类型信息或编译选项的写法**：语法上能确定非法的照常报错，其余一律接受，逐个文件列在 `ts_cases/differences.rs`。

### 有意不检查的诊断

以下诊断对应的源码一律接受，同 Yuku。只有这些诊断的文件不计入 `ts_cases` 通过率（`ts_cases/codes.rs` 的 `UNCHECKED`）。

- **模块增强体中的 import 与 export**（TS2667、TS2666，checker.go `checkModuleAugmentationElement`）：
  - `declare module "m"` 只在 `m` 能够解析时才检查；解析不到时源码写法完全相同，却必须接受。单文件解析器无法区分；阶段十的跨文件分析也不解析包名。
  - `declare global` 可以由单文件判定，不检查是为了与前者一致。
- **`.mts`、`.cts` 中的尖括号断言与泛型箭头**（TS7059，checker.go `checkAssertion`；TS7060，grammarchecks.go `checkGrammarArrowFunction`）：写法能正常解析，tsc 只因扩展名而禁止，不为此增加语言选项。

### 试过且更慢的性能方案

再次尝试前先确认前提已经改变。百分比是当时的 Ir 变化，正数表示变慢。stable 上只能靠自动向量化或 SWAR：`core::arch` 须 `unsafe`，`std::simd` 只在 nightly。

- **Lexer**
  - 字符串主体按 16 字节 `as_chunks` 查找：短字符串或多转义字符串回退。
  - 数字主体按块跳过：`numbers-js` +12.8%。
  - 空白改用局部游标循环：真实代码 +1.9%～+3.9%。
  - 停止字节的慢路径判断并入 `BYTE_CLASS`：全部场景 −0.23%，但真实代码 +0.7%。
  - 单行注释按块跳过：该函数的 Ir 翻倍。
  - 换行后的缩进只跳过空格：用 tab 缩进的真实代码 +0.6%。
  - `next_into` 内联进 `advance`：真实代码 +3.2%～+3.6%。
  - 64 字节标识符位图供多个名称共用：真实代码 −1.5%，但全部场景 +0.57%。
  - 一次取首 4 字节分派：更慢。
- **语法树与 wire**
  - `Ast::add_node` 的扩容整体移到冷函数：+1.1%。
  - `add_children` 用 `extend_from_slice_copy`：+0.2%。
  - 强制内联 `left_hand_side`：只再降 0.02%，递归栈帧却变大。
  - wire 用 `TrustedLen` 迭代器追加记录再 `into_flattened`：编码 +36%。
- **语义阶段**
  - 名称出现记录用计数排序排成连续数组：+0.84%。
  - 声明单独成链：+1.1%。
  - 标识符编号挪到 parser：解析 +12.70%，连“解析后紧接着建模”也是净亏。
  - `name_by_node` 以 0 表示没有名称：+0.3%。
  - 自制开放寻址名称表：只再降 1.2%，数据访问却 +4%。
- **JS 读取**
  - 逐个记录非 ASCII 字符再二分：中文密集的源码慢一倍。
  - 冻结字段数组：`for…of` 变慢。

## 阶段六：ESTree 输出（当前）

其余能力都建立在语法树的形状上，所以先做这一项，把 AST 缺少的信息一次找全。快照取自 parser-test-suite `6be67a6d`（见 `AGENTS.md`“基准”），检出到 `target/`；`pass` 用例约为 JavaScript 39000、JSX 88、TypeScript 与声明文件 8700。

- [x] **定方案。** 形状映射只写一份，在 `crates/unos-parser/src/estree/table.rs` 与 `table/typescript.rs`：Rust 端解释它输出 JSON，`js/estree.mjs` 由它生成。约定见 README 的“ESTree 输出”与 `estree` 模块注释。
- [x] **对照工具。** `cargo run --release --locked -p unos --example estree_snapshots -- [--js] [--filter <前缀>] [--list-failures]`，按首个不一致的字段汇总；差异名单在 `estree_snapshots/differences.rs`。语法树与注释都比较。
- [x] **补齐缺少的信息。** 都能在输出时得到，没有改动 AST：缺少的位置从相邻节点的末尾重新扫描，`AnnotatedBinding`、`ModifiedParameter` 并回绑定自身。
- [x] **逐条线对齐。** Rust 与 JS 两端都达到 100%（差异名单除外）。
  - [x] JavaScript：38450/38450。
  - [x] JSX：86/86。
  - [x] TypeScript：8305/8305，TSX：111/111，声明文件：10/10。另有 210 个文件被 unos 拒绝，列入差异名单：tsc 也报语法类诊断，只是 Oxc 的解析器不报。
- [ ] **发布 0.1.0。** 形状对齐之后 wire 布局才算稳定，所以排在本阶段最后。包信息与更新日志已备好；发布时先重新核对 `CHANGELOG.md` 中的数字，把 unreleased 改为发布日期，并运行 `cargo publish -p unos-parser --dry-run`。何时发布由仓库所有者决定。

## 阶段八：npm 与 WASM

- [x] **最小入口。** `js/` 是 npm 包，只提供 `parse`，返回 ESTree、注释与诊断；绑定在 `crates/unos-js`，Node.js 用原生插件，其他环境用 WASM。构建：`cargo run --release --locked -p unos --example build_npm`；测试：在 `js/` 中运行 `npm test`。
- [ ] **发布到 npm。** 各平台的预编译插件包，随包附上 README、LICENSE 与依赖的许可；`package.json` 的 `private` 防止误发布，届时去掉。何时发布由仓库所有者决定。
- [x] **一致性。** 同一批输入在 Rust、原生插件与 WASM 中的语法树、注释和诊断一致，已接入 CI。运行命令：先运行 `build_npm`，再运行 `cargo run --release --locked -p unos --example npm_consistency`。
- [x] **真实浏览器。** 在 CI 中用 Chrome 加载 `js/browser.mjs`，结果与 Node.js 一致，含嵌套到上限的写法。在本机运行：`UNOS_BROWSER=<Chrome 的路径> npm test`。
- [x] **JS 端的遍历与修改。**
  - [x] `walk`：按源码顺序遍历，可以边访问边修改，同 Yuku 的用法；与 Yuku 不同之处见 README。节点的 TypeScript 类型由映射表生成。
  - [x] 节点构造函数 `b`：默认值由映射表得出，同 Yuku 的用法；与 Yuku 不同之处见 README。
- [x] **JS 端的 token 列表。** `parse` 的 `tokens` 选项，同 Yuku 的用法；与 Yuku 不同之处见 README。wire 为此在头部加了一个字，不保留 token 时只多这 4 字节。
- [x] **重新对比 JS 读取。** 两边都生成 ESTree 对象后再比较，当时 unos 的 Ir 首次是 Yuku 的 1.50 倍，第 10～30 次是 2.27 倍；现在的数字见阶段二的性能表。
- [x] **加快生成 ESTree。** 目标是首次与稳定后都不慢于 Yuku。“稳定后”原先取第 10～30 次，其中混有大量 V8 编译，现在改看机器码。首次（Ir 1.50 → 0.82 倍）与机器码（1.29 → 0.99 倍）都已达到，预热期也从 1.12 降到 0.97 倍。仍慢于 Yuku 的输入：
  - 机器码：`excalidraw` 1.15、`checker.ts` 1.14、`zod` 1.02。`excalidraw` 多在查找非 ASCII 字符，Yuku 把它放在编码中；加上编码，unos 更少（21.8M 与 24.0M）。`checker.ts` 加上编码仍多 3%，原因还没有查。此前报告的 0.93 倍把 GC 的一部分开销算进了 Yuku，已经更正。
  - 首次：`checker.ts` 1.35，两边分配的内存相近，但 unos 多触发一次完整的垃圾回收；`zod` 1.01。
  - 预热期：`zod` 1.50、`excalidraw` 1.15、`checker.ts` 1.10。`zod` 主要是 V8 的编译。
  - V8 有时没有把节点直接分配到老生代，新生代要反复回收。数量最多的 `Identifier`、`MemberExpression`、`CallExpression` 中途换用第二份构造函数（见 `js/estree.mjs` 的 `toEstree`），`checker.ts` 在默认设置下运行 48 次，没有再出现；回收 5 次以上的运行从 8 次降到 2 次，剩下的由许多数量较少的节点叠加而成。
  - 试过、没有采用：把各种节点合并成一个大 `switch`，或把 `Identifier` 的对象直接写在主循环中，前者首次明显变慢，后者没有减少反复回收；`wire.mjs` 的布局表按需构建，只对 `checker.ts` 有利，其他输入首次略增；每次生成时把模块变量复制到局部变量，机器码只再少 0.8%；在主循环中按编号选择构造函数表，或分两段调用主循环，机器码多 1.5%～2.8%（取样更正之前测的）；换用其他正则或逐字符循环查找非 ASCII 字符，都不更快。

## 阶段九：打印与 source map

- [ ] **打印器。** 先做美化与紧凑两种格式，按优先级补括号，打印附着的注释；再做压缩（改写为更短的等价语法）。
- [ ] **source map。**
- [ ] **JS 端的 `print`。** 能打印修改过的语法树。

## 阶段十：跨文件语义分析

- [ ] **补全单文件模型。** 记录声明种类（`let`、`const`、import、类型等），以及 import 与 export 的模块记录。
- [ ] **独立对照。** 用 `target/typescript` 检出中的 `.symbols` 基线核对每个引用指向的声明，只比较不依赖类型信息的名称。
- [ ] **改名与重新分析。** 改名会改变含义时拒绝并说明原因；修改语法树后能重建模型。
- [ ] **跨文件。** 连接多个文件的导入与导出，处理再导出与循环依赖。只解析相对路径，其他模块由调用方提供解析函数。

## 持续进行

不属于某个阶段，穿插完成；模糊测试应尽早做。

- [x] **模糊测试。** `cargo run --release --locked -p unos --example fuzz -- [--corpus <目录>] [--seed <N>] [--cases <N>]` 变异官方用例，各语言模式都不能 panic、耗尽线程栈或超时，失败时输出缩减后的输入。CI 每次用固定的种子；改动解析器较多时，另换几个种子、用 dev 与 release 两种构建在本机多跑一些。
- [x] **真实项目回归。** `cargo run --release --locked -p unos --example real_projects -- [--fetch] [--require-all]` 解析 9 个固定提交的开源项目，CI 以 `--require-all` 作门禁。没有发现误拒，接受的源文件：TypeScript 7202、JSX/TSX 402、声明文件 974、JavaScript 1669；另有 6 个 fixture 确有语法错误，列在 `real_projects/projects.rs`。
- [x] **统计接入 CI。** `ts_cases`、`rule_coverage` 与 `ts_rule_coverage` 都以 `--require-all` 作门禁。TypeScript 固定在 `ts_cases/codes.rs` 的 `TYPESCRIPT_COMMIT`，每月更新一次，做法见 `AGENTS.md`“基准”。
- [x] **核对产生位置不明的文件。** 195 个源文件都已判定：192 个计入，全部通过；3 个列入 `ts_cases/differences.rs`。以后更新 TypeScript 时新出现的，判定后列入 `ts_cases/verdicts.rs`。
- [ ] **语法树阶段的性能追平 Yuku。** 先把固定的 `22cd8216` 更新到 0.31.0 之后（`f70d8cc1` 改了解析与传输），核对 `driver.zig` 并重测，再由 1.08 降到 1.00 以下。上次提速前，TS 与 TSX 语料的首要热点是 `Lexer::next_into`，占解析 Ir 的 44%～49%；动手前重新剖析。

## 已知的边角差异

按 `AGENTS.md`“差异的优先级”分级。下列写法在实际代码中都几乎不出现，不占用阶段进度。

**拒绝合法代码，要修，可以排后：** 目前没有已知的写法。

**误收，只记录，改到相应代码时再修：**

- 含转义的关键字类型与类型运算符：`let x: str\u0069ng`、`let x: k\u0065yof`（TS1260）。
- 成员的 `static`、`get`、`set` 含转义且之后换行：`class C { st\u0061tic⏎x }`、`interface I { g\u0065t⏎x(): T }`（TS1260，`⏎` 表示换行）。
- 名称就叫 `await` 的 5 种写法，见 `typescript_known_await_differences`。
- async 箭头函数的参数中，嵌套箭头函数的第一个参数是带一个修饰符的 `await`：`async (a = (public await) => 1) => 1`（TS1005；修饰符本身另由 tsc 报 TS2369）。
- `declare` 字段上的装饰器：`class A { @d declare b: any }`（TS1206）。
- ambient class 的 `extends` 与 `declare` 字段初始值的表达式中，带函数体的函数（class 的方法除外）与 async 箭头函数：`declare class A extends f(async () => 1) {}`、`class A { declare readonly b = f(() => {}).c }`（TS1183、TS1040）。
- 以 `SourceType::Module` 解析时，不带 `export` 的 class 或对象字面量的计算属性名中的 `await(1)`：`class A { [await(1)]() {} }`（TS1262）；由语法判定为模块的文件照常拒绝。
- `export` 之后有装饰器的 `declare class` 中的 `[await]`：`export @d declare class A { [await]: any }`（TS1109）。
