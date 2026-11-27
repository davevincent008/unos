# 项目协作方式

- 用户如果主动提出“Rust教程”模式，请读取并遵循 [rust-tutor](.agents/skills/rust-tutor/SKILL.md)，默认情况由于Agent自己实现完整的功能
- 默认用中文讲解；追问中的图解使用 `text` 代码块里的文本图，除非用户明确指定其他形式。

纯状态查询、Git 操作或教学配置维护不需要套用完整教程；按实际请求处理，不能借此扩大源码修改范围。

## 辅助工具与规范说明

- 优先复用现有 Rust 测试和 Cargo 工作流；确实需要新增辅助工具时，统一用 Rust 编写，不新增 JavaScript 或 Python 辅助脚本。
- 控制Review和maintenance成本，避免巨型自动生成 JSON、重复的规范清单，以及为规范跟踪批量引入暂未使用的第三方资料
- 规范说明优先写在相关功能的测试注释中；确实需要补充说明时，保持简短、可人工审阅，并随对应功能一起维护。
- README 只说明核心目的、支持子集和 wire 契约，不写示例输入的节点数、wire 字节数等随实现变化的细节；演示程序的输入可以随时调整，不必同步 README。
- 代码注释优先中文，关键字，核心概念允许保留英文

## 规范基准与扩展 SOP

扩展 lexer、parser、AST 或 wire 时，教程代码和获授权的直接修改都遵循本节。规范正确性是验收底线；在符合规范的方案中，性能是第一取舍标准。长期目标是完整解析 JavaScript、TypeScript、JSX/TSX 和 TypeScript 声明文件：覆盖词法、语法、类型语法的 AST 与 Span，以及解析阶段诊断；类型检查、类型推断、模块解析和代码生成不在验收范围内。当前已实现的子集以中英文 README 为准，不要把长期目标当成已有实现。

### 基准

| 范围 | 判定预期 | 补充用例 |
|---|---|---|
| JavaScript | [ECMA-262 ES2026](https://tc39.es/ecma262/2026/)；标识符字符采用 Unicode 18.0.0 | [Test262 `2e58f87d`](https://github.com/tc39/test262/tree/2e58f87d8350ad51224617a041c6e041d52f8444) |
| TypeScript、`.d.ts` | [microsoft/TypeScript `main`](https://github.com/microsoft/TypeScript/tree/main/tsc) 上 Go 实现的 `tsc/internal` 源码（scanner、parser、binder、checker）与 `tsc/testdata/baselines/reference` 基线 | `main` 的 `tsc/testdata/tests/cases` |
| JSX/TSX | 语法形状参考 [JSX 草案 `d614ce76`](https://github.com/react/jsx/tree/d614ce76e6ea996ea6dfa122f2a7be71ed96e6eb)；接受与拒绝以 TypeScript `main` 的行为为准 | 同上 |

- TypeScript 没有仍在维护的语言规范（1.8 版已归档，并在 [#51791](https://github.com/microsoft/TypeScript/pull/51791) 中删除）。TypeScript 7 起编译器改为 Go 实现，`main` 上的源码和基线就是它的规范；6.x 的 JS 实现不再作为依据。
- ECMA-262、Test262 和 JSX 草案使用固定版本或提交的永久链接；更换这些基准须单独提交，并同步更新 README 和测试中的链接。TypeScript 跟随 `main`：引用写 `main` 上的文件路径和函数名，不写行号；核对 TS 行为时，在提交说明里记下当时 `main` 的提交号。`main` 变化导致测试预期不符时，重新核对并同步更新测试和注释。

### TypeScript 与 JavaScript 的分工

- **共享语法与模式差异。** 在相同上下文中，JS 和 TS 规则一致的语法共用解析实现和同一组 JS 用例。TS 模式还支持 TS 专有语法，也可能对合法的 JS 源码报告语法错误，或将其解析为不同的 AST。例如，`f<T>(x)` 在 JS 中是两次比较，在 TS 中是带类型实参的函数调用。JS 模式拒绝只能按 TS 语法成立的写法，对应 tsc 在 JS 文件中通过 `getAdditionalJSSyntacticDiagnostics`（`tsc/internal/compiler/program.go`）报告的诊断。
- **冲突时，如何取舍。** JS 模式只以 ECMA-262 为准。TS 模式默认与 JS 模式相同；只有 TS `main` 的源码或基线证明 tsc 行为不同时才跟随 tsc，并在测试注释中同时引用 ECMA-262 章节和 TS 证据。
- **怎样算语法错误。** tsc 总会恢复并生成 AST，因此按诊断判断，不按有无 AST。以下诊断都属于 parser 职责，对应 ECMA-262 的语法和早期错误：scanner/parser 的诊断（`Program.GetSyntacticDiagnostics`）、binder 的语法类诊断（如 `checkContextualIdentifier` 报告的 TS1212）、checker 的 `checkGrammar*`（`tsc/internal/checker/grammarchecks.go`），以及 checker 其他位置用 `grammarErrorOnNode` 等 `grammarError*` 函数报告的诊断（如 `checkNullishCoalesceOperands` 的 TS5076）。类型和控制流诊断（如 TS2454）不属于。按诊断在源码中的产生位置分类，错误码区间只作线索。
- **上下文。** JS 模式按 ECMA-262 分别验证 Script/Module 和严格/非严格；Annex B 单独跟踪。TS 模式始终严格：TS 7 已移除 `alwaysStrict: false`（`program.go` 中的 `createRemovedOptionDiagnostic`），binder 的 `checkContextualIdentifier` 不区分严格性，只跳过 ambient 上下文（`declare`、`.d.ts`）和 JSDoc。带 `@alwaysStrict: false` 的 fixture 不适用。
- **词法分工。** TS 上下文关键字在 lexer 中保持 `Ident`，由 parser 按位置和未转义原文识别。类型参数中 `>`、`>>` 的拆分，以及正则、模板、JSX 文本的重新扫描，都由 parser 驱动 lexer 完成（对应 scanner 的 `ReScanGreaterThanToken`、`ReScanSlashToken`、`ReScanTemplateToken`、`ReScanJsxToken` 等），不预先收集 token 数组。

### 每条规则的步骤

1. **查现状。** 阅读相关实现、测试和 README 中的当前子集。
2. **定规则和出处。** 写明规则所在层（lexer、parser 或早期错误）、适用的语言模式和上下文，并给出证据：ECMA-262 章节号，或 TS `main` 上的文件路径、函数名加 fixture/基线路径。找不到证据时不猜测预期，先问用户。
3. **定性能方案。** 按下文“性能规则”说明对热路径的影响。
4. **实现并同步共享结构。** 新增或修改 AST 节点时，在同一提交中更新 `ast.rs`、`ast_tree.rs`、`wire/wire_tag.rs`、`wire/mod.rs`、`js/read.mjs`、`tests/wire.rs`、`tests/js_wire.rs`，以及中英文 README 的 wire 表。新增 token 或诊断时，同样检查全部使用方。发布到 crates.io 之前，wire 布局可以直接做不兼容修改，`VERSION` 保持 1，不递增，也不保留旧版本兼容。
5. **补测试。** lexer、parser 和早期错误的测试分层存放，层内按语法功能拆分。
   - 最小正例检查 token、AST、值或 Span；边界和反例检查诊断种类和字节偏移是否命中目标规则。
   - 需要区分语言模式时，JS 和 TS 两种模式各验证一次，例如类型注解在 JS 模式被拒绝、在 TS 模式生成 AST；TSX 中 JSX 与泛型、类型断言的歧义要有专门用例。修复问题时保留最小复现。
   - 规范允许但未实现的输入放进 pending 测试，实现后迁为正例。这类输入必须报 `ParseErrorKind::Unsupported(..)`；只有能确定输入非法时才报语法错误种类，`is_syntax_error()` 据此区分两者。
   - 出处写在测试注释里，沿用现有的 `ES2026 §x` 和固定提交链接格式。
6. **更新文档并验证。** 同步中英文 README 的支持子集，然后运行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings` 和 `cargo test --workspace --locked`。涉及热路径时附上性能对比。

### 性能规则

- **线性复杂度。** 前瞻有界，优先用 `peek_token` 这类克隆 lexer、不分配堆内存的方式。TS/TSX 中需要试探回溯的歧义（箭头函数、泛型调用、类型断言）必须限定回溯范围，并加入深层嵌套用例，防止退化成二次复杂度。
- **控制分配。** 不新增按 token 或按节点的堆分配；只有含转义时才解码字符串并入池；新增分配须说明原因。
- **固定布局。** 不放宽 `NodeData` 不超过 24 字节的断言；大载荷放入 extras 或子节点；wire 记录保持定长。
- **模式隔离。** TS/JSX 的检查不能增加 JS 模式热路径的成本：先判断语言模式，再做额外工作（参照 `at_interface_declaration`）。
- **实测取证。** 修改 lexer/parser 热路径、AST 布局或 wire 时，在 release 构建下用固定输入对比前后耗时，把输入、命令和结果写进提交说明或相关注释（参照 `identifier.rs` 中 `reserved_words!` 的注释）。没有实测数据不能声称提速；接受性能回退须说明理由。

### 验收

JavaScript、TypeScript、JSX/TSX、声明文件分别统计，每条线只跟踪两项：

- **规则覆盖：** 适用规则中带出处测试的比例。计数单位：JavaScript 为 ECMA-262 的每个产生式和每条早期错误；其余三条线为 TS `main` 中的每种语法节点和每条语法类诊断消息。
- **上游通过率：** Test262 与 TS 官方用例分开统计，不能互相代表；TS 结果注明统计时 `main` 的提交号。
  - Test262 只计 `features` 都已进入 ES2026 的用例：`negative.phase: parse` 必须拒绝，其余必须接受；由 `flags` 决定 Script/Module 和严格性。
  - 拒绝只有在 `ParseErrorKind::is_syntax_error()` 为 `true` 时才算正确拒绝；`Unsupported(..)` 和实现上限（`SourceTooLarge`、`NestingTooDeep`）的拒绝，正例和反例都计为未通过。
  - TS 用例取自 `tsc/testdata/tests/cases`，按 `@filename` 扩展名选语言、按 `@` 选项选上下文；预期取 `tsc/testdata/baselines/reference` 中 `.errors.txt` 的语法类诊断（无该文件即无诊断）。只有类型诊断的用例必须接受。binder 和 checker 的语法诊断只在文件没有解析错误时出现，所以含解析错误的用例只要求拒绝。

pending 测试就是待支持清单。最终验收要求两项指标都达到 100%，并且 pending 清空；上游用例覆盖不到的规则用本地用例补齐。初期提取上游测试的意图，手写最小 Rust 用例；能处理原始 fixture 后再逐批引入：Test262 按固定提交，TS 记录来源 `main` 的提交号，都保留上游路径、原文和许可。

### 分支管理

所有修改直接在main分支修改测试，验收通过后，直接在main分支中提交，和origin 没有冲突的话，git push同步到origin。
