//! AST 节点的唯一清单。
//!
//! 每种节点在这里写一行：wire tag 编号、文档和字段。字段的声明顺序就是 wire payload 的顺序，
//! 也是调试树打印字段的顺序。无字段的节点写成 `Name = N,`，生成单元变体。
//!
//! 各使用方在自己的模块里定义一个生成宏，再调用 `for_each_node!(生成宏)`，由同一份清单生成：
//!
//! - `ast.rs`：[`NodeData`](crate::ast::NodeData)
//! - `wire/wire_tag.rs`：`WireTag`
//! - `wire/mod.rs`：每种节点的 payload 编码，并在编译期检查 payload 不超过 6 个字
//! - `ast_tree.rs`：调试树视图
//! - `ast_children.rs`：按字段顺序列出直接子节点（`semantic/walk.rs` 用它访问无角色语义的节点，`traverse.rs`
//!   用它访问字段顺序就是源码顺序的节点）
//! - `wire/schema.rs`（仅测试）：README wire 表与 `js/wire.mjs` 生成段的布局表
//!
//! 字段类型按 trait 分派编码、调试视图和子节点遍历（`wire::WireField`、`ast_tree::TreeField`、`ast_children::ChildField`），
//! 可用的类型有 `NodeId`、`Option<NodeId>`、`NodeRange`、`TextRef`、`StringRef`、`CookedText`、`f64`、`bool`、位标志 `FunctionFlags`、
//! `ClassElementFlags`、`TypeMemberFlags` 和
//! `ClassFlags`，以及 `ast.rs` 里用 `wire_enum!` 声明的运算符与种类枚举。
//!
//! tag 编号是对外契约：已有编号不能修改或复用，新节点取下一个未用的编号。

/// 用节点清单调用 `$callback!`。清单的语法见模块文档。
macro_rules! for_each_node {
  ($callback:ident) => {
    $callback! {
      Program = 1 {
        statements: NodeRange,
      },
      /// `function name (parameters) { body }`（ES2026 §15.2 FunctionDeclaration，§15.5、§15.6
      /// generator 声明，§15.8 AsyncFunctionDeclaration）。`body` 是函数体的语句列表。`name` 只在
      /// `export default function () {}` 中省略（§16.2.3 `HoistableDeclaration[+Default]`）。
      /// 载荷已用满 6 个字：TypeScript 的类型参数与返回类型由 `flags` 标出、存放在 extras 中参数
      /// 列表之前（`Ast::function_signature`），三种函数节点相同。
      FunctionDeclaration = 2 {
        name: Option<NodeId>,
        parameters: NodeRange,
        body: NodeRange,
        flags: FunctionFlags,
      },
      Identifier = 3 {
        text: TextRef,
      },
      /// 不含引号的字符串内容。
      StringLiteral = 4 {
        text: StringRef,
      },
      /// `var`、`let`、`const`、`using` 或 `await using` 声明（ES2026 §14.3）。`declare` 表示
      /// TypeScript 的 `declare` 修饰符。
      VariableDeclaration = 5 {
        kind: VariableKind,
        declarations: NodeRange,
        declare: bool,
      },
      BinaryExpression = 6 {
        left: NodeId,
        right: NodeId,
        operator: BinaryOp,
      },
      ReturnStatement = 7 {
        argument: Option<NodeId>,
      },
      NumberLiteral = 8 {
        value: f64,
      },
      NullLiteral = 9,
      BooleanLiteral = 10 {
        value: bool,
      },
      ParenthesizedExpression = 11 {
        expression: NodeId,
      },
      UnaryExpression = 12 {
        argument: NodeId,
        operator: UnaryOp,
      },
      /// TypeScript 的接口声明 `interface name<…> extends … { members }`（TypeScript main
      /// `tsc/internal/parser/parser.go` `parseInterfaceDeclaration`）。`type_parameters` 是
      /// TypeParameterList，`extends` 是 HeritageClause；`members` 是 PropertySignature、
      /// MethodSignature、CallSignature、ConstructSignature 或 IndexSignature。`declare` 表示带
      /// `declare` 修饰符。
      InterfaceDeclaration = 13 {
        name: NodeId,
        type_parameters: Option<NodeId>,
        extends: Option<NodeId>,
        members: NodeRange,
        declare: bool,
      },
      /// 接口或对象类型的属性 `key?: ty`（同上 `parsePropertyOrMethodSignature`）。`key` 是按
      /// IdentifierName 解析的 Identifier、StringLiteral、NumberLiteral、BigIntLiteral 或
      /// PrivateIdentifier，`modifiers` 含 `computed` 时是 `[ … ]` 中的表达式；`ty` 在没有类型注解时
      /// 省略。
      PropertySignature = 14 {
        key: NodeId,
        ty: Option<NodeId>,
        modifiers: TypeMemberFlags,
      },
      KeywordType = 15 {
        kind: KeywordTypeKind,
      },
      UpdateExpression = 16 {
        argument: NodeId,
        operator: UpdateOp,
      },
      VariableDeclarator = 17 {
        binding: NodeId,
        initializer: Option<NodeId>,
      },
      /// `object.property` 或 `object?.property`；`property` 是按 IdentifierName 解析的
      /// `Identifier`（可以是保留字），或 PrivateIdentifier。`optional` 表示这一环以 `?.` 开头，
      /// 此时节点位于 ChainExpression 之内。
      StaticMemberExpression = 18 {
        object: NodeId,
        property: NodeId,
        optional: bool,
      },
      /// `object[property]` 或 `object?.[property]`，`optional` 同 StaticMemberExpression。
      ComputedMemberExpression = 19 {
        object: NodeId,
        property: NodeId,
        optional: bool,
      },
      /// `callee(arguments)` 或 `callee?.(arguments)`，`optional` 同 StaticMemberExpression。
      CallExpression = 20 {
        callee: NodeId,
        arguments: NodeRange,
        optional: bool,
      },
      /// `expression;`，也表示序言指令中的指令（ES2026 §11.2.1、§14.5）。
      ExpressionStatement = 21 {
        expression: NodeId,
      },
      /// `;`（ES2026 §14.4）
      EmptyStatement = 22,
      /// `{ body }`（ES2026 §14.2）
      BlockStatement = 23 {
        body: NodeRange,
      },
      /// `left operator right`（ES2026 §13.15）。`left` 是简单赋值目标：标识符、成员访问，
      /// 或非严格代码中 `=`、复合赋值左侧的调用；可以带括号。
      AssignmentExpression = 24 {
        left: NodeId,
        right: NodeId,
        operator: AssignmentOp,
      },
      /// `test ? consequent : alternate`（ES2026 §13.14）
      ConditionalExpression = 25 {
        test: NodeId,
        consequent: NodeId,
        alternate: NodeId,
      },
      /// `a, b, …`（ES2026 §13.16），至少两项，按源码顺序扁平存放。
      SequenceExpression = 26 {
        expressions: NodeRange,
      },
      /// `if (test) consequent else alternate`（ES2026 §14.6），`else` 子句可省略。
      IfStatement = 27 {
        test: NodeId,
        consequent: NodeId,
        alternate: Option<NodeId>,
      },
      /// `while (test) body`（ES2026 §14.7.3）
      WhileStatement = 28 {
        test: NodeId,
        body: NodeId,
      },
      /// `do body while (test);`（ES2026 §14.7.2）
      DoWhileStatement = 29 {
        body: NodeId,
        test: NodeId,
      },
      /// `throw argument;`（ES2026 §14.14）
      ThrowStatement = 30 {
        argument: NodeId,
      },
      /// `debugger;`（ES2026 §14.16）
      DebuggerStatement = 31,
      /// `break;` 或 `break label;`（ES2026 §14.9）。`label` 是 Identifier 节点。
      BreakStatement = 32 {
        label: Option<NodeId>,
      },
      /// `continue;` 或 `continue label;`（ES2026 §14.8）。`label` 是 Identifier 节点。
      ContinueStatement = 33 {
        label: Option<NodeId>,
      },
      /// `label: body`（ES2026 §14.13）。`label` 是 Identifier 节点；`a: b: c;` 是两层嵌套。
      LabeledStatement = 34 {
        label: NodeId,
        body: NodeId,
      },
      /// `switch (discriminant) { cases }`（ES2026 §14.12）。`cases` 是按源码顺序排列的
      /// SwitchCase 节点，其中至多一个 `default`。
      SwitchStatement = 35 {
        discriminant: NodeId,
        cases: NodeRange,
      },
      /// `case test: consequent` 或 `default: consequent`（ES2026 §14.12），`test` 为 `None` 表示
      /// `default`。`consequent` 可以为空，空子句贯穿到下一个子句。
      SwitchCase = 36 {
        test: Option<NodeId>,
        consequent: NodeRange,
      },
      /// `try block handler finalizer`（ES2026 §14.15）。`block` 与 `finalizer` 是 BlockStatement
      /// 节点，`handler` 是 CatchClause 节点；二者至少有一个。
      TryStatement = 37 {
        block: NodeId,
        handler: Option<NodeId>,
        finalizer: Option<NodeId>,
      },
      /// `catch (param) body` 或省略绑定的 `catch body`（ES2026 §14.15）。`param` 是 Identifier
      /// 节点，`body` 是 BlockStatement 节点。
      CatchClause = 38 {
        param: Option<NodeId>,
        body: NodeId,
      },
      /// `with (object) body`（ES2026 §14.11），只出现在非严格代码中。
      WithStatement = 39 {
        object: NodeId,
        body: NodeId,
      },
      /// `for (init; test; update) body`（ES2026 §14.7.4）。`init` 是 VariableDeclaration 节点或
      /// 表达式；三项都可以省略。
      ForStatement = 40 {
        init: Option<NodeId>,
        test: Option<NodeId>,
        update: Option<NodeId>,
        body: NodeId,
      },
      /// `for (left in right) body`（ES2026 §14.7.5）。`left` 是只有一个声明符且没有初始值的
      /// VariableDeclaration 节点，或者赋值目标表达式。
      ForInStatement = 41 {
        left: NodeId,
        right: NodeId,
        body: NodeId,
      },
      /// `for (left of right) body` 与 `for await (left of right) body`（ES2026 §14.7.5），
      /// `left` 与 ForInStatement 相同。`is_await` 区分两者。
      ForOfStatement = 42 {
        left: NodeId,
        right: NodeId,
        body: NodeId,
        is_await: bool,
      },
      /// `function name? (parameters) { body }`（ES2026 §15.2 FunctionExpression，§15.5、§15.6
      /// generator 表达式，§15.8 AsyncFunctionExpression）。`body` 是函数体的语句列表。
      FunctionExpression = 43 {
        name: Option<NodeId>,
        parameters: NodeRange,
        body: NodeRange,
        flags: FunctionFlags,
      },
      /// `parameters => body`（ES2026 §15.3 ArrowFunction，§15.9 AsyncArrowFunction）。
      /// `body` 是 `{ … }` 函数体对应的 BlockStatement，或表达式体本身。
      ArrowFunctionExpression = 44 {
        parameters: NodeRange,
        body: NodeId,
        flags: FunctionFlags,
      },
      /// `[ elements ]`（ES2026 §13.2.4 ArrayLiteral）。`elements` 按源码顺序排列，每项是表达式、
      /// SpreadElement，或表示空位的 Elision。尾逗号不产生空位：`[a,]` 只有一项，`[a,,]` 有两项。
      ArrayExpression = 45 {
        elements: NodeRange,
      },
      /// `{ properties }`（ES2026 §13.2.5 ObjectLiteral）。`properties` 是 Property 或
      /// SpreadElement 节点。
      ObjectExpression = 46 {
        properties: NodeRange,
      },
      /// 对象字面量或对象解构模式中的一项（ES2026 §13.2.5 PropertyDefinition、§13.15.5
      /// AssignmentProperty、§14.3.3 BindingProperty）。
      ///
      /// - `key`：非计算属性名是 Identifier（按 IdentifierName 解析，可以是保留字）、
      ///   StringLiteral 或 NumberLiteral；`computed` 为真时是 `[ … ]` 中的表达式。
      /// - `value`：`init` 是冒号后的值或模式；`method`、`get`、`set` 是 FunctionExpression；
      ///   `shorthand` 时与 `key` 是同一个 Identifier 节点，带默认值时（`{ a = 1 }`）是以它为左侧的
      ///   AssignmentPattern。
      Property = 47 {
        key: NodeId,
        value: NodeId,
        kind: PropertyKind,
        computed: bool,
      },
      /// `...argument`：数组字面量、对象字面量或实参中的展开（ES2026 §13.2.4 SpreadElement、
      /// §13.2.5 PropertyDefinition、§13.3 ArgumentList）。
      SpreadElement = 48 {
        argument: NodeId,
      },
      /// 数组字面量或数组模式中的空位（ES2026 §13.2.4 Elision）。Span 为空，位于结束空位的 `,`。
      Elision = 49,
      /// `[ elements ]` 解构模式（ES2026 §13.15.5 ArrayAssignmentPattern、§14.3.3
      /// ArrayBindingPattern）。`elements` 是目标、AssignmentPattern、RestElement 或 Elision。
      ArrayPattern = 50 {
        elements: NodeRange,
      },
      /// `{ properties }` 解构模式（ES2026 §13.15.5 ObjectAssignmentPattern、§14.3.3
      /// ObjectBindingPattern）。`properties` 是 Property 或 RestElement 节点。
      ObjectPattern = 51 {
        properties: NodeRange,
      },
      /// 带默认值的解构目标或参数 `left = right`（ES2026 §13.15.5 AssignmentElement、§14.3.3
      /// SingleNameBinding 与 BindingElement）。
      AssignmentPattern = 52 {
        left: NodeId,
        right: NodeId,
      },
      /// `...argument`：解构模式或参数列表的剩余元素（ES2026 §13.15.5 AssignmentRestElement、
      /// §14.3.3 BindingRestElement、§15.1 FunctionRestParameter）。
      RestElement = 53 {
        argument: NodeId,
      },
      /// `this`（ES2026 §13.2.1）。
      ThisExpression = 54,
      /// `new callee(arguments)` 或省略实参的 `new callee`（ES2026 §13.3 NewExpression 与
      /// `new MemberExpression Arguments`）。两者的 `arguments` 都可以为空，按 Span 区分。
      NewExpression = 55 {
        callee: NodeId,
        arguments: NodeRange,
      },
      /// `new.target`（ES2026 §13.3.12 NewTarget）。
      NewTarget = 56,
      /// `await argument`（ES2026 §15.8 AwaitExpression），只出现在 `[Await]` 上下文中：async
      /// 函数与 async 箭头函数的参数和函数体，以及 Module 顶层。
      AwaitExpression = 57 {
        argument: NodeId,
      },
      /// `yield`、`yield argument` 与 `yield* argument`（ES2026 §15.5 YieldExpression），只出现在
      /// generator 的参数与函数体中。`delegate` 表示 `yield*`，此时总有 `argument`。
      YieldExpression = 58 {
        argument: Option<NodeId>,
        delegate: bool,
      },
      /// `class name extends super_class { body }`（ES2026 §15.7 ClassDeclaration）。`body` 是按
      /// 源码顺序排列的 MethodDefinition 与 PropertyDefinition 节点，`;` 元素不进入 AST。`name` 只在
      /// `export default class {}` 中省略（§16.2.3 `ClassDeclaration[+Default]`）。
      ///
      /// TypeScript：类体中还可以有 IndexSignature；`super_class` 带类型实参时是
      /// ExpressionWithTypeArguments；类型参数与 `implements` 子句由 `flags` 标出、存放在 extras 中
      /// 类体之前（`Ast::class_signature`）。`abstract`、`declare` 修饰的声明从修饰符开始。
      ClassDeclaration = 59 {
        decorators: Option<NodeId>,
        name: Option<NodeId>,
        super_class: Option<NodeId>,
        body: NodeRange,
        flags: ClassFlags,
      },
      /// `class name? extends super_class { body }`（ES2026 §15.7 ClassExpression），`body` 与
      /// ClassDeclaration 相同。
      ClassExpression = 60 {
        decorators: Option<NodeId>,
        name: Option<NodeId>,
        super_class: Option<NodeId>,
        body: NodeRange,
        flags: ClassFlags,
      },
      /// class 中的方法、getter、setter 或 constructor（ES2026 §15.7 ClassElement :
      /// MethodDefinition 与 `static MethodDefinition`）。`key` 与 Property 的相同，计算属性名由
      /// `flags` 标出；`value` 是没有名称的 FunctionExpression，Span 从 `(` 开始（TypeScript 中有类型参数时从 `<`）。
      MethodDefinition = 61 {
        decorators: Option<NodeId>,
        key: NodeId,
        value: NodeId,
        kind: MethodKind,
        flags: ClassElementFlags,
      },
      /// class 字段 `key = value`（ES2026 §15.7 FieldDefinition），`value` 是可省略的初始值。
      /// `key` 与 MethodDefinition 的相同。
      PropertyDefinition = 62 {
        decorators: Option<NodeId>,
        key: NodeId,
        value: Option<NodeId>,
        flags: ClassElementFlags,
      },
      /// `super`（ES2026 §13.3.7 SuperProperty 与 SuperCall）：只作 StaticMemberExpression、
      /// ComputedMemberExpression 的 `object` 或 CallExpression 的 `callee`；TypeScript 中也可以是
      /// NewExpression 的 `callee`。
      Super = 63,
      /// `static { body }`（ES2026 §15.7 ClassStaticBlock）：class 体中的 static 初始化块，`body` 是
      /// 块体的语句列表。
      StaticBlock = 64 {
        body: NodeRange,
      },
      /// `#name`（ES2026 §12.7 PrivateIdentifier）：私有成员的 `key`、StaticMemberExpression 的
      /// `property`（`object.#name`），或 `#name in object` 中 BinaryExpression 的 `left`。`text`
      /// 不含 `#`，Span 包括 `#`。
      PrivateIdentifier = 65 {
        text: TextRef,
      },
      /// 模板字面量（ES2026 §13.2.8 TemplateLiteral）。`quasis` 是 TemplateElement，比 `expressions`
      /// 多一个，两者交替：`quasis[0] expressions[0] quasis[1] …`。
      TemplateLiteral = 66 {
        quasis: NodeRange,
        expressions: NodeRange,
      },
      /// 模板中两次替换之间的字符（ES2026 §12.9.6）。span 不含 `` ` ``、`${`、`}`。`raw` 是 TRV，
      /// CR、CRLF 已规范化为 LF；`cooked` 是 TV，见 [`CookedText`](crate::ast::CookedText)。
      TemplateElement = 67 {
        raw: TextRef,
        cooked: CookedText,
      },
      /// `` tag`…` ``（ES2026 §13.3.11 TaggedTemplate）。`quasi` 是 TemplateLiteral。
      TaggedTemplateExpression = 68 {
        tag: NodeId,
        quasi: NodeId,
      },
      /// `/pattern/flags`（ES2026 §13.2.7）。`pattern` 是两个 `/` 之间的源码原文。
      RegExpLiteral = 69 {
        pattern: TextRef,
        flags: RegExpFlags,
      },
      /// `123n`、`0x1Fn`（ES2026 §12.9.3 NumericLiteral :: … BigIntLiteralSuffix）。`text` 是去掉
      /// 后缀 `n` 与数字分隔符 `_` 的原文，保留进制前缀（`1_000n` 为 `1000`，`0x1Fn` 为 `0x1F`），
      /// 可直接交给 JS 的 `BigInt()` 取值；含分隔符时位于字符串池，否则引用源码。Span 包括 `n`。
      BigIntLiteral = 70 {
        text: TextRef,
      },
      /// 一条完整的可选链（ES2026 §13.3 OptionalExpression）。`expression` 是链中最后一环：
      /// StaticMemberExpression、ComputedMemberExpression、CallExpression 或 TypeScript 的
      /// NonNullExpression，其中至少一环 `optional` 为真（`import.defer?.(…)` 中是 ImportExpression）。链在括号或运算符处结束：`(a?.b).c` 中
      /// ChainExpression 只包住 `a?.b`。
      ChainExpression = 71 {
        expression: NodeId,
      },
      /// `import(source)` 或 `import(source, options)`（ES2026 §13.3.10 ImportCall），允许尾逗号。
      /// 它是 CallExpression，不能作 `new` 的 callee。提案的 `import.source(…)`、`import.defer(…)`
      /// 形状相同，由 `phase` 区分。`optional` 只在 TypeScript 的 `import.defer?.(…)` 中为真，外面
      /// 总有 ChainExpression。
      ImportExpression = 72 {
        phase: ImportPhase,
        source: NodeId,
        options: Option<NodeId>,
        optional: bool,
      },
      /// `import.meta`（ES2026 §13.3.12 ImportMeta），JavaScript 中只出现在 Module 里。
      ImportMeta = 73,
      /// `import specifiers from source with attributes;` 或 `import source with attributes;`
      /// （ES2026 §16.2.2 ImportDeclaration）。`specifiers` 是按源码顺序排列的
      /// ImportDefaultSpecifier、ImportNamespaceSpecifier 与 ImportSpecifier，`import 'm'` 与
      /// `import {} from 'm'` 的都为空，按 Span 区分。`source` 是 StringLiteral，TypeScript 中还可以是任意
      /// 表达式（TypeScript main `tsc/internal/parser/parser.go` `parseModuleSpecifier`，由 checker 报普通
      /// 诊断 TS1141）；`attributes` 是 WithClause。提案的 `import source x from …` 恰有一个 ImportDefaultSpecifier，
      /// `import defer * as ns from …` 恰有一个 ImportNamespaceSpecifier，由 `phase` 区分。TypeScript 的
      /// `import type …` 的 `phase` 是 `Type`（TypeScript main `tsc/internal/parser/parser.go`
      /// `parseImportDeclarationOrImportEqualsDeclaration`）。
      ImportDeclaration = 74 {
        phase: ImportPhase,
        specifiers: NodeRange,
        source: NodeId,
        attributes: Option<NodeId>,
      },
      /// `{ imported as local }` 中的一项（ES2026 §16.2.2 ImportSpecifier）。`imported` 是按
      /// IdentifierName 解析的 Identifier 或 StringLiteral（ModuleExportName）；省略 `as` 时
      /// `local` 与 `imported` 是同一个 Identifier 节点。`type_only` 表示 TypeScript 的内联 `type` 修饰符
      /// `{ type a }`（同上 `parseImportOrExportSpecifier`），Span 从 `type` 开始。
      ImportSpecifier = 75 {
        imported: NodeId,
        local: NodeId,
        type_only: bool,
      },
      /// `import local from …` 中的默认导入（ES2026 §16.2.2 ImportedDefaultBinding）。
      ImportDefaultSpecifier = 76 {
        local: NodeId,
      },
      /// `import * as local from …`（ES2026 §16.2.2 NameSpaceImport），Span 从 `*` 开始。
      ImportNamespaceSpecifier = 77 {
        local: NodeId,
      },
      /// `with { attributes }`（ES2026 §16.2.2 WithClause），`attributes` 是 ImportAttribute 节点。
      /// `with {}` 也生成这个节点，没有 `with` 时所在声明的 `attributes` 为空。
      WithClause = 78 {
        attributes: NodeRange,
      },
      /// `key: value`（ES2026 §16.2.2 WithEntries 中的一项）。`key` 是按 IdentifierName 解析的
      /// Identifier 或 StringLiteral（AttributeKey），`value` 是 StringLiteral。
      ImportAttribute = 79 {
        key: NodeId,
        value: NodeId,
      },
      /// `export declaration`、`export { specifiers };` 或 `export { specifiers } from source with
      /// attributes;`（ES2026 §16.2.3 ExportDeclaration）。有 `declaration`（VariableDeclaration、
      /// FunctionDeclaration、ClassDeclaration，TypeScript 中还有 InterfaceDeclaration）时
      /// `specifiers` 为空、没有 `source`；否则 `specifiers` 是 ExportSpecifier 节点，`source` 是
      /// 同 ImportDeclaration，`attributes` 是 WithClause，只在有 `source` 时出现。TypeScript 中 `declaration`
      /// 还可以是 TypeAliasDeclaration、EnumDeclaration、ModuleDeclaration 与 ImportEqualsDeclaration
      /// （`export import a = b`）；`type_only` 表示 `export type { … }`（TypeScript main
      /// `tsc/internal/parser/parser.go` `parseExportDeclaration`）。
      ExportNamedDeclaration = 80 {
        declaration: Option<NodeId>,
        specifiers: NodeRange,
        source: Option<NodeId>,
        attributes: Option<NodeId>,
        type_only: bool,
      },
      /// `export default declaration`（ES2026 §16.2.3）：`declaration` 是 FunctionDeclaration、
      /// ClassDeclaration（两者的名称可以省略），或 AssignmentExpression。
      ExportDefaultDeclaration = 81 {
        declaration: NodeId,
      },
      /// `export * from source` 或 `export * as exported from source`，后接可选的 WithClause
      /// （ES2026 §16.2.3 ExportFromClause）。`exported` 是按 IdentifierName 解析的 Identifier 或
      /// StringLiteral，`source` 同 ImportDeclaration。`type_only` 表示 TypeScript 的 `export type * …`（同上
      /// `parseExportDeclaration`）。
      ExportAllDeclaration = 82 {
        exported: Option<NodeId>,
        source: NodeId,
        attributes: Option<NodeId>,
        type_only: bool,
      },
      /// `{ local as exported }` 中的一项（ES2026 §16.2.3 ExportSpecifier）。两者都是按
      /// IdentifierName 解析的 Identifier 或 StringLiteral（ModuleExportName）；省略 `as` 时是同一个
      /// 节点。没有 `from` 时 `local` 引用模块中的绑定，只能是 Identifier。`type_only` 同 ImportSpecifier。
      ExportSpecifier = 83 {
        local: NodeId,
        exported: NodeId,
        type_only: bool,
      },
      /// TypeScript 的非空断言 `expression!`（TypeScript main `tsc/internal/parser/parser.go`
      /// `parseMemberExpressionRest`），`!` 与 `expression` 之间不能换行。在可选链中时位于
      /// ChainExpression 之内，链在 `!` 之后继续：`a?.b!.c` 是一条链。
      NonNullExpression = 84 {
        expression: NodeId,
      },
      /// class 或 class 成员的全部装饰器，按源码顺序，至少一个，各项是 Decorator（提案 decorators 的
      /// DecoratorList，<https://github.com/tc39/ecma262/pull/2417>）。ClassDeclaration、
      /// ClassExpression、MethodDefinition、PropertyDefinition 的 `decorators` 指向它，被装饰节点的
      /// Span 从首个装饰器开始。`@d export class C {}` 中 ExportNamedDeclaration（或
      /// ExportDefaultDeclaration）与 ClassDeclaration 的 Span 都从 `@` 开始；`export @d class C {}`
      /// 生成相同的结构，`export` 在装饰器之前。
      DecoratorList = 85 {
        decorators: NodeRange,
      },
      /// `@expression`（提案 decorators 的 Decorator）：`expression` 是 Identifier、以它开头的 `.` 成员链、
      /// 这两者的一次调用，或括号表达式；TypeScript 中还可以带非空断言。Span 包括 `@`。
      Decorator = 86 {
        expression: NodeId,
      },
      /// TypeScript 的类型引用 `name<type_arguments>`（TypeScript main
      /// `tsc/internal/parser/parser.go` `parseTypeReference`）。`name` 是 Identifier 或
      /// QualifiedName；保留字也能作名称（tsc 只报普通诊断 TS2304）。没有类型实参时列表为空，
      /// `<>` 是语法错误（TS1099）。
      TypeReference = 87 {
        name: NodeId,
        type_arguments: NodeRange,
      },
      /// 类型中的限定名 `left.right`（同上 `parseEntityName`）。`left` 是 Identifier 或
      /// QualifiedName，`right` 是按 IdentifierName 解析的 Identifier。
      QualifiedName = 88 {
        left: NodeId,
        right: NodeId,
      },
      /// `this` 类型（同上 `parseThisTypeNode`）。
      ThisType = 89,
      /// 字面量类型（同上 `parseLiteralTypeNode`）。`literal` 是 StringLiteral、NumberLiteral、
      /// BigIntLiteral、BooleanLiteral、NullLiteral、没有替换的 TemplateLiteral，或操作数是数字、
      /// BigInt 字面量的 UnaryExpression `-`。
      LiteralType = 90 {
        literal: NodeId,
      },
      /// 数组类型 `element[]`（同上 `parsePostfixTypeOrHigher`），`[` 之前不能换行。
      ArrayType = 91 {
        element: NodeId,
      },
      /// 元组类型 `[elements]`（同上 `parseTupleType`）。`elements` 是类型、OptionalType、RestType 或
      /// NamedTupleMember。
      TupleType = 92 {
        elements: NodeRange,
      },
      /// 元组的命名元素 `name: T`、`name?: T` 或 `...name: T`（同上
      /// `parseTupleElementNameOrTupleElementType`）。`name` 是按 IdentifierName 解析的
      /// Identifier；`optional` 与 `rest` 不会同时为真（TS5085）。
      NamedTupleMember = 93 {
        name: NodeId,
        ty: NodeId,
        optional: bool,
        rest: bool,
      },
      /// 元组的可选元素 `T?`（同上 `parseTupleElementType`）。
      OptionalType = 94 {
        ty: NodeId,
      },
      /// 元组的剩余元素 `...T`（同上 `parseTupleElementType`）。
      RestType = 95 {
        ty: NodeId,
      },
      /// 联合类型 `A | B`（同上 `parseUnionOrIntersectionType`）。有前导 `|` 时 Span 从它开始，
      /// 可以只有一项。
      UnionType = 96 {
        types: NodeRange,
      },
      /// 交叉类型 `A & B`，前导 `&` 的处理同 UnionType。
      IntersectionType = 97 {
        types: NodeRange,
      },
      /// 括号类型 `(T)`（同上 `parseParenthesizedType`）。
      ParenthesizedType = 98 {
        ty: NodeId,
      },
      /// TypeScript 中带类型注解或 `?`、`!` 标记的绑定，放在绑定原来的位置；没有标注时不产生，
      /// JavaScript 的 AST 因此不变（TypeScript main `tsc/internal/parser/parser.go`
      /// `parseVariableDeclarationWorker`、`parseParameterEx`、`parsePropertyDeclaration`）。
      ///
      /// - VariableDeclarator、CatchClause 与 AssignmentPattern（带默认值的参数）的绑定、参数列表中的
      ///   一项、RestElement 的 `argument`：`binding` 是 Identifier、绑定模式，或 `this` 参数的
      ///   ThisExpression。
      /// - PropertyDefinition 的 `key`：`binding` 是字段名，Span 包括计算属性名的 `[`。
      ///
      /// `ty` 只在有 `?` 而没有注解时省略。Span 不含默认值与初始值。
      AnnotatedBinding = 99 {
        binding: NodeId,
        ty: Option<NodeId>,
        flags: BindingFlags,
      },
      /// TypeScript 的类型别名 `type name = ty;`（TypeScript main `tsc/internal/parser/parser.go`
      /// `parseTypeAliasDeclaration`）。`name` 是 Identifier；`ty` 是类型，`type A = intrinsic` 中是
      /// `intrinsic` 关键字类型。`type_parameters` 是 TypeParameterList。`declare` 表示带 `declare`
      /// 修饰符。
      TypeAliasDeclaration = 100 {
        name: NodeId,
        type_parameters: Option<NodeId>,
        ty: NodeId,
        declare: bool,
      },
      /// TypeScript 的枚举 `enum name { members }`（同上 `parseEnumDeclaration`）。`members` 是
      /// EnumMember；`is_const` 表示 `const enum`，`declare` 表示带 `declare` 修饰符。
      EnumDeclaration = 101 {
        name: NodeId,
        members: NodeRange,
        is_const: bool,
        declare: bool,
      },
      /// 枚举成员 `name = initializer`（同上 `parseEnumMember`），初始值可以省略。`name` 是按
      /// IdentifierName 解析的 Identifier、StringLiteral、NumberLiteral、BigIntLiteral 或
      /// PrivateIdentifier；`computed` 为真时是 `[ … ]` 中的表达式。数字名称、非字面量的计算名称与私有
      /// 名称由 checker 报普通诊断（TS2452、TS1164、TS18024），不是语法错误。
      EnumMember = 102 {
        name: NodeId,
        initializer: Option<NodeId>,
        computed: bool,
      },
      /// TypeScript 的模块声明（同上 `parseModuleDeclaration`）：`namespace N {}`、`module N {}`、
      /// `module "m" {}` 与 `global {}`，由 `keyword` 区分。
      ///
      /// - `name` 是 Identifier（`global` 也是），`module` 之后还可以是 StringLiteral。
      /// - `body` 是 ModuleBlock；点分的 `namespace A.B {}` 中外层的 `body` 是内层的
      ///   ModuleDeclaration（名称为 `B`，按 IdentifierName 解析，Span 从 `B` 开始）；没有体的
      ///   `declare module "m";` 与 `declare global;` 中省略。
      /// - `attributes` 是 `module "m" with { type: "css" }` 中 `with` 之后的 TypeLiteral，成员都是
      ///   类型为字符串字面量的 PropertySignature；只在 `name` 是 StringLiteral 时出现。
      /// - `declare` 表示带 `declare` 修饰符，内层的点分声明总是 `false`。
      ModuleDeclaration = 103 {
        name: NodeId,
        attributes: Option<NodeId>,
        body: Option<NodeId>,
        keyword: ModuleKeyword,
        declare: bool,
      },
      /// 模块声明的体 `{ body }`（同上 `parseModuleBlock`），`body` 是语句列表。
      ModuleBlock = 104 {
        body: NodeRange,
      },
      /// 类型参数列表 `<parameters>`（同上 `parseTypeParameters`），`parameters` 是 TypeParameter，
      /// 不为空（空列表是 TS1098）。Span 包括 `<` 与 `>`。函数的类型参数列表在
      /// `Ast::function_signature` 中，类型别名、接口的在各自的 `type_parameters` 字段。
      TypeParameterList = 105 {
        parameters: NodeRange,
      },
      /// 类型参数 `const in out name extends constraint = default`（同上 `parseTypeParameter`）。
      /// `name` 是 Identifier；`flags` 是修饰符，各自能出现的位置见 `TypeParameterFlags`。
      TypeParameter = 106 {
        name: NodeId,
        constraint: Option<NodeId>,
        default: Option<NodeId>,
        flags: TypeParameterFlags,
      },
      /// TypeScript 的 `import name = reference;`（TypeScript main `tsc/internal/parser/parser.go`
      /// `parseImportEqualsDeclaration`）。`name` 是 Identifier；`reference` 是 ExternalModuleReference
      /// （`require("m")`），或 Identifier、QualifiedName 组成的实体名（`parseEntityName`，首个名称不能是
      /// 保留字）。`type_only` 表示 `import type name = …`。`export import a = b` 是以它为 `declaration` 的
      /// ExportNamedDeclaration。
      ImportEqualsDeclaration = 107 {
        name: NodeId,
        reference: NodeId,
        type_only: bool,
      },
      /// `require(source)`（同上 `parseExternalModuleReference`），只作 ImportEqualsDeclaration 的
      /// `reference`。`source` 同 ImportDeclaration。
      ExternalModuleReference = 108 {
        source: NodeId,
      },
      /// TypeScript 的 `export = expression;`（同上 `parseExportAssignment`），`expression` 是
      /// AssignmentExpression，与 `export default` 的表达式形式相同。
      ExportAssignment = 109 {
        expression: NodeId,
      },
      /// 接口或对象类型的方法签名 `key?<T>(parameters): R`，以及访问器签名 `get key(): R`、
      /// `set key(value)`（TypeScript main `tsc/internal/parser/parser.go`
      /// `parsePropertyOrMethodSignature`、`parseAccessorDeclaration`）。`key` 同
      /// PropertySignature；`kind` 是 `method`、`get` 或 `set`。类型参数与返回类型由 `flags` 标出，
      /// 存放在 extras 中参数列表之前（`Ast::function_signature`），`flags` 不含 `async` 与
      /// `generator`。
      MethodSignature = 110 {
        key: NodeId,
        parameters: NodeRange,
        kind: MethodKind,
        modifiers: TypeMemberFlags,
        flags: FunctionFlags,
      },
      /// 调用签名 `<T>(parameters): R`（同上 `parseSignatureMember`），签名部分同 MethodSignature。
      CallSignature = 111 {
        parameters: NodeRange,
        flags: FunctionFlags,
      },
      /// 构造签名 `new <T>(parameters): R`，同 CallSignature。
      ConstructSignature = 112 {
        parameters: NodeRange,
        flags: FunctionFlags,
      },
      /// 索引签名 `readonly [parameter]: ty`（同上 `parseIndexSignatureDeclaration`）。`parameter`
      /// 是唯一的参数，带类型注解的 AnnotatedBinding（其余形式由 grammarchecks.go
      /// `checkGrammarIndexSignatureParameters` 拒绝）；`ty` 在没有类型注解时省略。
      IndexSignature = 113 {
        parameter: NodeId,
        ty: Option<NodeId>,
        modifiers: TypeMemberFlags,
      },
      /// 对象类型 `{ members }`（同上 `parseTypeLiteral`），`members` 同 InterfaceDeclaration。
      TypeLiteral = 114 {
        members: NodeRange,
      },
      /// 接口的 `extends types` 或 class 的 `implements types`（同上 `parseHeritageClause`），不为空。
      /// 名称是 TypeReference，其他各项是表达式（`parseTypeHeritageClauseElement`）。
      HeritageClause = 115 {
        types: NodeRange,
      },
      /// 函数类型 `<T>(parameters) => R`（TypeScript main `tsc/internal/parser/parser.go`
      /// `parseFunctionOrConstructorType`），签名部分同 MethodSignature，总有返回类型。
      FunctionType = 116 {
        parameters: NodeRange,
        flags: FunctionFlags,
      },
      /// 构造类型 `new <T>(parameters) => R`，同 FunctionType。`is_abstract` 表示 `abstract new`。
      ConstructorType = 117 {
        parameters: NodeRange,
        flags: FunctionFlags,
        is_abstract: bool,
      },
      /// 类型运算符 `keyof T`、`unique symbol`、`readonly T[]`（同上 `parseTypeOperator`）。
      TypeOperator = 118 {
        operator: TypeOperatorKind,
        ty: NodeId,
      },
      /// `infer X extends C`（同上 `parseInferType`）。`type_parameter` 是只有名称与可选约束的
      /// TypeParameter。
      InferType = 119 {
        type_parameter: NodeId,
      },
      /// 索引访问类型 `object[index]`（同上 `parsePostfixTypeOrHigher`）。
      IndexedAccessType = 120 {
        object: NodeId,
        index: NodeId,
      },
      /// 条件类型 `check extends extends ? true_type : false_type`（同上 `parseType`）。
      ConditionalType = 121 {
        check: NodeId,
        extends: NodeId,
        true_type: NodeId,
        false_type: NodeId,
      },
      /// 映射类型 `{ readonly [K in C as N]?: ty }`（同上 `parseMappedType`）。`type_parameter` 是
      /// TypeParameter，`constraint` 为 `in` 之后的类型；`name_type` 是 `as` 之后的类型；`ty` 在没有
      /// 类型注解时省略。
      MappedType = 122 {
        type_parameter: NodeId,
        name_type: Option<NodeId>,
        ty: Option<NodeId>,
        readonly: MappedTypeModifier,
        optional: MappedTypeModifier,
      },
      /// `typeof name<type_arguments>`（同上 `parseTypeQuery`）。`name` 是按 IdentifierName 解析的
      /// Identifier（可以是 `this`），或 QualifiedName，其 `right` 还可以是 PrivateIdentifier。
      TypeQuery = 123 {
        name: NodeId,
        type_arguments: NodeRange,
      },
      /// `typeof import(argument, { attributes }).qualifier<type_arguments>`（同上 `parseImportType`）。
      /// `argument` 是类型，不是字符串字面量时由 checker 报普通诊断；`attributes` 是 WithClause，Span 从
      /// 大括号中的 `with` 开始；`qualifier` 是 Identifier 或 QualifiedName；`is_typeof` 表示有
      /// `typeof`。
      ImportType = 124 {
        argument: NodeId,
        attributes: Option<NodeId>,
        qualifier: Option<NodeId>,
        type_arguments: NodeRange,
        is_typeof: bool,
      },
      /// 带替换的模板字面量类型（同上 `parseTemplateType`）。`quasis` 是 TemplateElement，比 `types`
      /// 多一项；没有替换的模板是 LiteralType。
      TemplateLiteralType = 125 {
        quasis: NodeRange,
        types: NodeRange,
      },
      /// 类型谓词 `name is ty`、`asserts name`、`asserts name is ty`（同上
      /// `parseTypeOrTypePredicate`、`parseThisTypePredicate`、`parseAssertsTypePredicate`）。`name`
      /// 是 Identifier 或 ThisType；`ty` 只在 `asserts` 时可以省略。
      TypePredicate = 126 {
        name: NodeId,
        ty: Option<NodeId>,
        asserts: bool,
      },
      /// TypeScript 中带类型实参的表达式 `expression<type_arguments>`（TypeScript main
      /// `tsc/internal/parser/parser.go` `parseExpressionWithTypeArguments`）：class 的 `super_class`、
      /// 实例化表达式 `f<T>`（`parseMemberExpressionRest`），以及带类型实参的调用、`new` 与带标签模板
      /// 的被调用者或标签（`f<T>(x)` 的 `callee` 是 `f<T>`）。Span 到类型实参的 `>` 为止。
      ExpressionWithTypeArguments = 127 {
        expression: NodeId,
        type_arguments: NodeRange,
      },
      /// TypeScript 中带装饰器或修饰符的参数，包在参数的最外层（同上 `parseParameterEx`）：参数属性
      /// `private readonly a: T`，或 `experimentalDecorators` 的参数装饰器 `@d a`。`parameter` 是参数
      /// 原来的节点；`modifiers` 只含可访问性、`readonly` 与 `override`。
      ModifiedParameter = 128 {
        decorators: Option<NodeId>,
        parameter: NodeId,
        modifiers: ClassElementFlags,
      },
      /// TypeScript 的类型断言 `expression as ty`，`as const` 中的 `const` 是名为 `const` 的
      /// TypeReference（TypeScript main `tsc/internal/parser/parser.go` `parseBinaryExpressionRest`、
      /// `makeAsExpression`）。优先级同关系运算符，`as` 之前不能换行。
      AsExpression = 129 {
        expression: NodeId,
        ty: NodeId,
      },
      /// TypeScript 的 `expression satisfies ty`（同上 `makeSatisfiesExpression`），规则同 AsExpression。
      SatisfiesExpression = 130 {
        expression: NodeId,
        ty: NodeId,
      },
      /// TypeScript 的尖括号类型断言 `<ty>expression`（同上 `parseTypeAssertion`）。操作数是一元
      /// 表达式（`parseSimpleUnaryExpression`），整体与一元运算同级，不能作 `**` 的左操作数（TS17007）。
      TypeAssertion = 131 {
        ty: NodeId,
        expression: NodeId,
      },
      /// TypeScript 声明文件的 `export as namespace name;`（同上 `parseNamespaceExportDeclaration`）：
      /// 模块的导出另以全局名称 `name`（Identifier）可见。
      NamespaceExportDeclaration = 132 {
        name: NodeId,
      },
      /// JSX 元素 `<a …>children</a>` 或自闭合元素 `<a … />`（TypeScript main
      /// `tsc/internal/parser/parser.go` `parseJsxElementOrSelfClosingElementOrFragment`），只在
      /// [`Language::Jsx`](crate::Language::Jsx) 与 [`Language::Tsx`](crate::Language::Tsx) 中出现。
      /// `opening` 是 JsxOpeningElement；`children` 是 JsxText、JsxExpressionContainer、JsxSpreadChild、
      /// JsxElement 或 JsxFragment；`closing` 是 JsxClosingElement，自闭合元素省略。
      JsxElement = 133 {
        opening: NodeId,
        children: NodeRange,
        closing: Option<NodeId>,
      },
      /// JSX 开始标签 `<name<type_arguments> attributes>` 或 `<name … />`（同上
      /// `parseJsxOpeningOrSelfClosingElementOrOpeningFragment`）。`name` 是标签名：小写字母开头或含
      /// `-` 的名称（tsc `IsIntrinsicJsxName`）是 JsxIdentifier，其余名称是作引用的 Identifier，`this`
      /// 是 ThisExpression，`ns:tag` 是 JsxNamespacedName，`A.B` 是 StaticMemberExpression；
      /// `type_arguments` 只在 TSX 中出现；`attributes` 是 JsxAttribute 或 JsxSpreadAttribute；
      /// `self_closing` 表示以 `/>` 结束。
      JsxOpeningElement = 134 {
        name: NodeId,
        type_arguments: NodeRange,
        attributes: NodeRange,
        self_closing: bool,
      },
      /// JSX 结束标签 `</name>`（同上 `parseJsxClosingElement`），`name` 的形式同 JsxOpeningElement，
      /// 与开始标签的名称相同。
      JsxClosingElement = 135 {
        name: NodeId,
      },
      /// JSX Fragment `<>children</>`（同上），`children` 同 JsxElement。
      JsxFragment = 136 {
        children: NodeRange,
      },
      /// JSX 属性 `name="value"`、`name={expression}`、`name=<element />` 或只有名称的 `name`（同上
      /// `parseJsxAttribute`）。`name` 是 JsxIdentifier 或 JsxNamespacedName；`value` 是 StringLiteral
      /// （不解析 `\` 转义，可以跨行，字符引用的解码同 JsxText）、JsxExpressionContainer、JsxElement 或
      /// JsxFragment。
      JsxAttribute = 137 {
        name: NodeId,
        value: Option<NodeId>,
      },
      /// JSX 展开属性 `{...argument}`（同上 `parseJsxSpreadAttribute`）。
      JsxSpreadAttribute = 138 {
        argument: NodeId,
      },
      /// JSX 表达式容器 `{expression}`（同上 `parseJsxExpression`）：子节点或属性值。子节点可以是空的
      /// `{}`、`{/* 注释 */}`，此时省略 `expression`。
      JsxExpressionContainer = 139 {
        expression: Option<NodeId>,
      },
      /// JSX 子节点中的展开 `{...expression}`（同上 `parseJsxExpression` 的 `dotDotDotToken`）。
      JsxSpreadChild = 140 {
        expression: NodeId,
      },
      /// JSX 子节点中的文本（tsc scanner.go `ScanJsxTokenEx` 的 `JsxText`），含首尾空白与换行。
      /// `text` 是 SV（JSX 草案 §1.5.3.1）：`&amp;`、`&#123;`、`&#x7D;` 之类的 HTML 字符引用已解码，
      /// 不合法的引用保持原样；原文是节点的 Span。
      JsxText = 141 {
        text: StringRef,
      },
      /// JSX 中不作引用的名称：属性名、命名空间名的两部分，以及小写字母开头或含 `-` 的标签名（同上
      /// `ScanJsxIdentifier`，名称可以含 `-`，不能含转义）。
      JsxIdentifier = 142 {
        text: TextRef,
      },
      /// JSX 命名空间名 `namespace:name`（同上 `parseJsxTagName`、`parseJsxAttributeName`），两部分都是
      /// JsxIdentifier。
      JsxNamespacedName = 143 {
        namespace: NodeId,
        name: NodeId,
      },
    }
  };
}

pub(crate) use for_each_node;
