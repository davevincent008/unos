# TODO

本文件只做导航与排序，不是规范清单。当前支持的语法以 README 为准，待支持的具体输入以 pending 测试为准，规则出处写在测试注释里（见 `AGENTS.md`）。每完成一项就打勾（`[ ]` 改为 `[x]`），并把对应 pending 用例迁为正例；一个阶段全部完成后，把它压缩为“里程碑”中的摘要，细节留给 git 历史和测试注释。阶段编号就是推进顺序。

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
- **性能**：`yuku_compare` 在 7 份真实代码上的 Ir 几何平均（unos ÷ Yuku `22cd8216`，小于 1 表示 unos 更少）如下。语义阶段的剩余思路都已实测为更慢，不再单列待办。

  | 语法树 | 检查 | 模型 | 检查加模型 | wire 编码 | JS 首次读取 | JS 稳定后读取 | 编码加首次读取 |
  |---:|---:|---:|---:|---:|---:|---:|---:|
  | 1.08 | 0.70 | 0.99 | 0.93 | 0.31 | 0.61 | 0.49 | 0.60 |

### 阶段三：ES2026 之后的提案（2026-12-17 完成）

- **范围**：`ParseOptions::proposals` 控制 `using`/`await using`、decorators（含 `accessor`）、`import source` 与 `import defer`。JavaScript 默认按语法错误拒绝；TypeScript 不看开关，总是解析。
- **Test262**：带这些 feature 的用例 956/956，单独统计，不计入 ES2026 通过率。运行时加 `--proposals <feature 列表|all>`。
- **依据**：decorators 以 tc39/ecma262 的 PR #2417 为准，phase import 以 PR #3492 与 proposal-defer-import-eval 为准；对应的提案仓库说明已过时。

### 阶段四：TypeScript（2026-12-28 完成）

- **范围**：类型注解与全部类型语法、类型参数与类型实参、三种断言、接口、class 扩展、类型别名、枚举、命名空间、`declare`、TS 模块语法，以及模块顶层 `await` 的重新解析。支持子集以 README 为准，规则出处见 `crates/unos-parser/src/tests/` 的各模块。
- **官方用例**（`main` `b7dbe4cb`）：13571/13571。运行命令：`cargo run --release --locked -p unos --example ts_cases -- [--filter <目录>] [--list-failures] [--staged]`。
- **规则覆盖**（`ts_rule_coverage`）：487/487。
- **核对工具**：`tsc_compare` 用本机的 tsc 逐段比较接受与拒绝，只列出不一致的输入。

### 阶段五：JSX/TSX 与声明文件（2026-12-25 完成）

- **范围**：`Language::Jsx`、`Language::Tsx`、`Language::TypeScriptDeclaration`；JSX 词法、元素与 Fragment、HTML 字符引用解码、TSX 中 JSX 与泛型的歧义，以及声明文件的 ambient 与顶层规则。JSX 文本首尾空白的裁剪属于转换阶段，不做。
- **官方用例**（同一提交）：JSX/TSX 489/489，声明文件 1134/1134。
- **规则覆盖**：JSX/TSX 25/25，声明文件 18/18。

## 长期有效的约定

- **作用域标记**：声明类语法落地时，在 `Parser` 的 `scope_rules` 置位，并同步 `semantic::scan_scope_rules`；两者不一致时 debug 构建断言失败。
- **取决于类型信息或编译选项的写法**：语法上能确定非法的照常报错，其余一律接受，逐个文件列在 `ts_cases/differences.rs`。

### 有意不检查的诊断

以下诊断对应的源码一律接受，同 Yuku。只有这些诊断的文件不计入 `ts_cases` 通过率（`ts_cases/codes.rs` 的 `UNCHECKED`）。

- **模块增强体中的 import 与 export**（TS2667、TS2666，checker.go `checkModuleAugmentationElement`）：
  - `declare module "m"` 只在 `m` 能够解析时才检查；解析不到时源码写法完全相同，却必须接受。单文件解析器无法区分，模块解析也不在验收范围内。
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

## 阶段六：全量验收（当前）

### 6.1 与 tsc 的差异

- [ ] **转义的上下文关键字（TS1260）。** 语句开头与 `for` 头部已处理，其余位置仍与 tsc 不同。下表由 `tsc_compare` 与 tsc 7.1.2 核对，TypeScript 与 TSX 结论相同；声明文件中适用的写法也相同。

  | 位置 | 输入（`⏎` 表示换行） | tsc | 现状 |
  |---|---|---|---|
  | 关键字类型、单独的类型运算符 | `let x: str\u0069ng`、`let x: k\u0065yof` | 拒绝 | 误收 |
  | 成员的 `static`、`get`、`set` 之后换行 | `class C { st\u0061tic⏎x }`、`interface I { g\u0065t⏎x(): T }` | 拒绝 | 误收 |
  | import、export 的 `type` | `import typ\u0065 T from 'm'`、`export { typ\u0065 T }` | 接受 | 误拒 |

  - 依据：parser.go 的 `nextToken` 越过转义的关键字时报错；`createIdentifierWithDiagnostic` 把它当名称读取，不报错。
  - `typescript_type_only_imports` 中“含转义的 `type` 不是修饰符”的断言与 tsc 相反，要一起改正。
- [ ] **清空 pending。** 只剩 `UnsupportedSyntax::TypeArguments` 与用例 `undecided_type_arguments_are_pending`。
  - 触发条件：类型实参中的类型有错误，而前瞻遇到正则字面量或超出 `ERROR_LOOKAHEAD`，例如 `a < { [b in c]: d, e: /f/ }`。
  - 做法：把仍会走到这次前瞻的错误种类，逐个归为“推迟报错”（`Parser::defer_type_error`）或“必然找不到 `>`”。
  - 完成标准：删除 `UnsupportedSyntax::TypeArguments`，用例迁为正例。
- [ ] **已知的 `await` 差异。** `typescript_known_await_differences` 固定了 6 种：5 种误收，1 种误拒，都要求名称就叫 `await`。逐个修复，或在“长期有效的约定”中写明保留的理由。

### 6.2 验收统计

- [ ] **恢复 JavaScript 规则覆盖。** 现为 604/605，而且 `rule_coverage` 以失败退出。
  - `aaf4e83` 删掉了 `§15.9 CoverCallExpressionAndAsyncArrowHead` 的唯一一处精确标签。
  - `tests/jsx.rs` 引用 JSX 草案的 4 处 `§1.5.x` 被当成 ES2026 的节号，`rule_coverage` 应能区分。
- [ ] **归类 `ts_cases` 的 JavaScript 线。** 现为 1351/1366。15 个文件已逐个核对，都是 tsc 与 ECMA-262 的分歧；JavaScript 模式只以 ECMA-262 为准，应列入 `ts_cases/differences.rs`。
  - 10 个误拒：重复声明、未声明的私有名称或导出、`f(this)`、`declare var v` 等，ECMA-262 不允许，tsc 对 JS 文件不报语法类诊断。
  - 5 个误收：TS1100、TS1344 来自 TS 的严格性，TS1016（2 个）、TS1331 来自 JSDoc。
- [ ] **核对产生位置不明的文件。** 195 个源文件（TypeScript 174、声明文件 6、JavaScript 15）的诊断既可能是语法类，也可能不是，目前不计入，多数是 TS2300。用 tsc 逐个判定，之后要么计入，要么写明不计入的原因。
- [ ] **其余统计接入 CI。** CI 目前只守 Test262，上面的覆盖回退因此没有被发现。
  - 接入 `ts_cases`、`rule_coverage` 与 `ts_rule_coverage`，依赖前面各项先达到 100%。
  - `ts_cases` 的通过率目前不设门槛，要像 `test262` 那样提供 `--require-all`。
  - 待定：TypeScript 跟随 `main`，CI 用哪个提交、何时更新。

### 6.3 性能对标结论

- [ ] **更新 Yuku 基准。** 固定的 `22cd8216` 早于 0.31.0，后者改了解析与传输（`f70d8cc1`）。更新提交，核对 `driver.zig` 后重测全部项目。
- [ ] **语法树阶段追平 Yuku。** 唯一仍落后的一项，1.08 要降到 1.00 以下。上次提速前，TS 与 TSX 语料的首要热点是 `Lexer::next_into`，占解析 Ir 的 44%～49%；动手前重新剖析。
- [ ] **写出结论。** 在 README 给出与 Yuku 等工作量对比的结果，并在 CodSpeed 持续跟踪。

### 6.4 文档与发布

- [ ] **清理过时说明。**
  - README“规范验证和待支持项”一节仍写着后续要支持更多 TypeScript 语法与声明文件的剩余部分；开头的过时说明由 PR #41 修改。
  - 注释仍称已实现的语法“尚未支持”：`parser/statement/mod.rs`、`ast.rs` 的 `UnaryOp`、`ts_cases.rs` 的模块说明，以及 `tests/` 下的 `switch.rs`、`for_statement.rs`、`assignments.rs`、`unary.rs`。
- [ ] **发布 0.1.0。** PR #41 已备好许可证、包信息与更新日志。合并前更新其中的通过率；何时发布由仓库所有者决定。

## 阶段七：与 Yuku 对等的能力

不计入阶段六的验收。JS 入口放在最后，避免前三项改动 API 与 wire 时反复修改已发布的包。

- [ ] **CommonJS 源类型。** Yuku 的 `source_type` 有 `.commonjs`，顶层按函数体解析，允许 `return`；unos 只有 Script 与 Module。ECMA-262 没有定义 CommonJS，动手前先定依据，例如 Node.js 的函数包装。
- [ ] **注释与 token 流。** Yuku 可以收集注释、把注释附到节点上，也可以保留全部 token。这里做成可选产物，关闭时零分配、零收集开销。
- [ ] **错误恢复与多条诊断。** 现在遇到首个错误就停止，不返回 AST；Yuku 出错后仍返回语法树与全部诊断。先定 API，再实现，正常输入的解析 Ir 不能上升。
- [ ] **JS 入口。** 目前只有仓库内的 `js/wire.mjs`。提供 npm 包、Node.js 原生插件与 WASM，三者的接受边界一致，不暴露 `max_nesting_depth`（见 `AGENTS.md`）。

上游 fixture 可在各阶段能处理原始输入时逐批引入。不在范围内：类型检查、类型推断、模块解析、代码生成。
