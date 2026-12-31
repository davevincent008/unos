//! TypeScript 声明文件（[`Language::TypeScriptDeclaration`]）：整个文件是 ambient 上下文，另有只用于文件
//! 顶层的规则。规则依据 TypeScript main（核对时为 `b7dbe4cb744bcc727f304952257b598c750c3970`）的
//! `tsc/internal/parser/parser.go`（`parseSourceFileWorker`、`parseNamespaceExportDeclaration`）、
//! `tsc/internal/binder/binder.go`（`bindNamespaceExportDeclaration`、`checkContextualIdentifier`）、
//! `tsc/internal/ast/parseoptions.go` 与 `tsc/internal/checker/grammarchecks.go`
//! （`checkGrammarTopLevelElementForRequiredDeclareModifier`、`checkGrammarModifiers`、
//! `checkGrammarStatementInAmbientContext`、`checkAmbientInitializer`）。ambient 上下文自身的规则另见
//! `ts_declarations.rs`。

use super::assert_early_errors_with;
use crate::ast::NodeData;
use crate::semantic::{self, AnalyzeOptions};
use crate::{Language, ParseErrorKind, ParseOptions, SourceType, parse_with_options, syntax};
use bumpalo::Bump;

fn declaration_file() -> ParseOptions {
  ParseOptions::default().with_language(Language::TypeScriptDeclaration)
}

fn error_kind(source: &str, options: ParseOptions) -> Option<ParseErrorKind> {
  let arena = Bump::new();
  parse_with_options(source, &arena, options)
    .err()
    .map(|error| error.kind)
}

#[test]
fn top_level_declarations_need_a_modifier() {
  // `checkGrammarTopLevelElementForRequiredDeclareModifier`（TS1046）：变量、函数、class、枚举与模块声明
  // 须有 `declare` 或 `export`；接口、类型别名、import、export 与 `import a = …` 不必有。
  use ParseErrorKind::MissingDeclareModifier;
  let cases = [
    ("var a: A;", "var", MissingDeclareModifier),
    ("let a: A;", "let", MissingDeclareModifier),
    ("const a = 1;", "const", MissingDeclareModifier),
    ("function f(): void;", "function", MissingDeclareModifier),
    ("class C {}", "class", MissingDeclareModifier),
    ("abstract class C {}", "abstract", MissingDeclareModifier),
    ("enum E {}", "enum", MissingDeclareModifier),
    ("const enum E {}", "const", MissingDeclareModifier),
    ("namespace N {}", "namespace", MissingDeclareModifier),
    ("interface I {}\nvar a: A;", "var", MissingDeclareModifier),
  ];
  let accepted = [
    "",
    "declare var a: A, b;",
    "declare let a: A;",
    "declare const a = 1, b: B;",
    "declare function f(): void;",
    "declare class C { m(): void; readonly x = 1; get g(): A; }",
    "declare abstract class C {}",
    "declare enum E { A = 1 }",
    "declare const enum E {}",
    "declare namespace N.M { var a: A; function f(): void; }",
    "declare module 'm' { export default a; }",
    "declare module 'm';",
    "declare global { interface I {} }",
    "interface I {}",
    "type T = A;",
    "declare interface I {}",
    "import 'm';",
    "import a = N.b;",
    "import a = require('m');",
    "export {};",
    "export * from 'm';",
    "export var a: A;",
    "export function f(): void;",
    "export class C {}",
    "export enum E {}",
    "export namespace N {}",
    "export declare const a: A;",
    "export default function f(): void;",
    "export default class {}",
    "export default interface I {}",
    "export default a;",
    "export = a.b;",
  ];
  assert_early_errors_with(declaration_file(), &cases, &accepted);
  // `.ts` 中没有这条规则。
  for (source, ..) in cases {
    assert_ne!(
      error_kind(source, ParseOptions::default()),
      Some(MissingDeclareModifier),
      "{source:?}"
    );
  }
}

#[test]
fn whole_file_is_ambient() {
  // `parseSourceFileWorker` 给整个文件置 `NodeFlagsAmbient`，所以与 `declare` 的声明规则相同，顶层语句
  // 与 `declare module "m"` 的体相同。
  use ParseErrorKind::{
    AmbientConstInitializer, AmbientExportExpression, AmbientInitializer, AsyncInAmbientContext,
    ImplementationInAmbientContext, StatementInAmbientContext, UsingInAmbientContext,
  };
  let cases = [
    // `checkGrammarStatementInAmbientContext`（TS1036），空语句与指令也是
    ("a;", "a", StatementInAmbientContext),
    (";", ";", StatementInAmbientContext),
    ("{}", "{", StatementInAmbientContext),
    ("'use strict';", "'use", StatementInAmbientContext),
    ("if (a) b;", "if", StatementInAmbientContext),
    ("export {}; for (;;);", "for", StatementInAmbientContext),
    // TS1183、TS1040
    (
      "export function f() {}",
      "{",
      ImplementationInAmbientContext,
    ),
    (
      "export class C { m() {} }",
      "{}",
      ImplementationInAmbientContext,
    ),
    (
      "export async function f(): A;",
      "async",
      AsyncInAmbientContext,
    ),
    // `checkAmbientInitializer`（TS1039、TS1254）
    ("export var a = 1;", "1", AmbientInitializer),
    ("export const a: A = 1;", "1", AmbientInitializer),
    ("export const a = f();", "f()", AmbientConstInitializer),
    // `checkGrammarVariableDeclarationList`（TS1545）
    ("using a = b;", "using", UsingInAmbientContext),
    // checker.go `checkExportAssignment`（TS2714）
    ("export default 1;", "1", AmbientExportExpression),
    ("export = {};", "{", AmbientExportExpression),
  ];
  assert_early_errors_with(
    declaration_file(),
    &cases,
    &[
      "export const a = 1, b = -1, c = 'c', d = true, e = 1n, f = -1n;",
      // binder.go `checkContextualIdentifier` 跳过 ambient 节点
      "declare var yield: A, static: B; export var package: C;",
      "export function f(a, b?: A): void; export function f(...a: A[]): void;",
    ],
  );
}

#[test]
fn declare_inside_module_bodies() {
  // `checkGrammarModifiers`：TS1038 只在父节点是 ambient 的 ModuleBlock 时报告，文件顶层的 `declare` 合法；
  // 块中的 `declare` 报 TS1184。
  use ParseErrorKind::{DeclareInAmbientContext, ModifierNotAllowedHere};
  assert_early_errors_with(
    declaration_file(),
    &[
      (
        "declare namespace N { declare var a: A; }",
        "declare var",
        DeclareInAmbientContext,
      ),
      (
        "export namespace N { export declare var a: A; }",
        "declare",
        DeclareInAmbientContext,
      ),
      ("{ declare var a: A; }", "declare", ModifierNotAllowedHere),
    ],
    &["declare var a: A; export declare var b: B; declare namespace N { var c: C; }"],
  );
}

#[test]
fn global_module_export() {
  // `bindNamespaceExportDeclaration`：须在顶层（TS1316 一类）、文件须是模块。它自己不是模块标志
  // （ast/parseoptions.go `isAnExternalModuleIndicatorNode`），顺序不限。
  let kind = ParseErrorKind::GlobalModuleExportOutsideDeclarationFile;
  assert_early_errors_with(
    declaration_file(),
    &[
      ("export as namespace N;", "export", kind),
      ("interface I {}\nexport as namespace N;", "export", kind),
      // `import a = N.b` 不使文件成为模块
      ("import a = M.b; export as namespace N;", "export", kind),
      (
        "export {}; declare module 'm' { export as namespace N; }",
        "export as",
        kind,
      ),
    ],
    &[
      "export {}; export as namespace N;",
      "export as namespace N\nexport = N;",
      "import a = require('m'); export as namespace N;",
      "export var a: A; export as namespace N; export as namespace M;",
      "export {}; export as namespace await;",
    ],
  );
  // `GetExternalModuleIndicatorOptions`：`moduleDetection` 与扩展名不使声明文件成为模块，`SourceType`
  // 因此不起作用。
  let module = declaration_file().with_source_type(SourceType::Module);
  assert_eq!(error_kind("export as namespace N;", module), Some(kind));
  // `.ts` 中总是错误。
  assert_eq!(
    error_kind("export {}; export as namespace N;", ParseOptions::default()),
    Some(kind)
  );

  let source = "export {}; export as namespace Lib;";
  let arena = Bump::new();
  let ast = parse_with_options(source, &arena, declaration_file()).unwrap();
  let NodeData::Program { statements } = ast.data(ast.root()) else {
    panic!("expected a program");
  };
  let statement = ast.children(statements)[1];
  let NodeData::NamespaceExportDeclaration { name } = ast.data(statement) else {
    panic!("expected a namespace export");
  };
  assert_eq!(ast.identifier_name(name), "Lib");
  let span = ast.span(statement);
  assert_eq!((span.start, span.end), (11, 35));
}

#[test]
fn malformed_global_module_export() {
  for source in [
    "export {}; export as N;",
    "export {}; export as namespace;",
    "export {}; export as namespace 'N';",
    "export {}; export as namespace A.B;",
  ] {
    let kind = error_kind(source, declaration_file()).unwrap();
    assert!(kind.is_syntax_error(), "{source:?}: {kind:?}");
  }
}

#[test]
fn await_is_always_a_name() {
  // `parseSourceFileWorker` 不对声明文件执行 `reparseTopLevelAwait`，binder 也不检查 ambient 中的
  // `await`，所以在模块中它仍可作名称。
  for source_type in [SourceType::Script, SourceType::Module] {
    let options = declaration_file().with_source_type(source_type);
    for source in [
      "export declare var await: A;",
      "export function await(await: A): void;",
      "export {}; declare class await {} declare var a: await;",
      "declare namespace N { var await: A; } export {};",
      "import await = foo.await; export {};",
      "import a = await.b; export {};",
      "import await from 'm';",
    ] {
      assert_eq!(error_kind(source, options), None, "{source:?}");
    }
    // parser.go `parseExportAssignment` 总在 await 上下文中解析表达式：`await` 缺少操作数，`await a`
    // 不是合法的 ambient 导出表达式。
    for source in ["export default await;", "export = await;"] {
      let kind = error_kind(source, options).unwrap();
      assert!(kind.is_syntax_error(), "{source:?}: {kind:?}");
    }
    assert_eq!(
      error_kind("export default await a;", options),
      Some(ParseErrorKind::AmbientExportExpression)
    );
    // `parseClassDeclarationOrExpression` 同样总在 await 上下文中解析 `export class` 的类体。
    for source in [
      "export class A { [await]: any; }",
      "export default class { [await]: any; }",
      "export class A implements await {}",
    ] {
      let kind = error_kind(source, options).unwrap();
      assert!(kind.is_syntax_error(), "{source:?}: {kind:?}");
    }
  }
  // 对照：`.ts` 模块中接口名按 `parseIdentifier` 解析，重新解析时 `await` 不是标识符。
  let source = "declare interface await {}";
  let module = SourceType::Module;
  assert_eq!(
    error_kind(source, ParseOptions::default().with_source_type(module)),
    Some(ParseErrorKind::ReservedWordAsIdentifier)
  );
  assert_eq!(
    error_kind(source, declaration_file().with_source_type(module)),
    None
  );
}

#[test]
fn staged_entry_points_agree() {
  // 语法入口与语义模型同样适用；`export as namespace N` 的名称属于全局作用域，不是文件中的绑定或引用。
  let source = "export as namespace Lib; export declare function f(a: A): void; export { f as g };";
  let arena = Bump::new();
  let parsed = syntax::parse(source, &arena, declaration_file()).unwrap();
  semantic::check(&parsed).unwrap();
  let model = semantic::analyze(&parsed, AnalyzeOptions::default()).unwrap();
  let ast = parsed.ast();
  assert!(
    model
      .names()
      .iter()
      .all(|name| ast.identifier_name(name.node) != "Lib")
  );
}

#[test]
fn accepted_files_pass_every_entry_point() {
  // 完整的声明文件经一遍检查、纯语法加语义检查与建模都接受。
  for source in [
    "declare function f(): void;\ndeclare function f(a: string): void;",
    "declare var a: number;\ndeclare let b: string, c;\ndeclare const d = 1;",
    "declare class C { m(): void; get x(): number; }\ndeclare abstract class D {}",
    "declare enum E { A }\ndeclare const enum F { B }",
    "declare namespace N { function f(): void; var a; class C {} }\ndeclare global {}",
    "declare module 'm' { export default io; }\ndeclare module 'n';",
    "interface I { a: string }\ntype T = I | 1;",
    "export declare function f(): void;\nexport interface I {}\nexport {};",
    "import a = require('a');\nexport = a;",
    "export default interface I {}\nexport default class C {}",
    "export as namespace Lib;\nexport declare const v: number;",
    "export declare const v: number;\nexport as namespace Lib;",
    "declare var await: any;",
  ] {
    let arena = Bump::new();
    parse_with_options(source, &arena, declaration_file())
      .unwrap_or_else(|error| panic!("{source:?}: {error}"));
    let parsed = syntax::parse(source, &arena, declaration_file())
      .unwrap_or_else(|error| panic!("{source:?}: {error}"));
    semantic::analyze(&parsed, AnalyzeOptions { check: true })
      .unwrap_or_else(|error| panic!("{source:?}: {error}"));
  }
}

#[test]
fn upstream_declaration_file_errors() {
  use ParseErrorKind::{
    AmbientExportExpression, GlobalModuleExportOutsideDeclarationFile,
    ImplementationInAmbientContext, StatementInAmbientContext,
  };
  assert_early_errors_with(
    declaration_file(),
    &[
      ("f();", "f()", StatementInAmbientContext),
      (
        "declare function f() {}",
        "{",
        ImplementationInAmbientContext,
      ),
      // compiler/ambientExportDefaultErrors.ts 的 foo.d.ts、foo2.d.ts（TS2714）
      ("export default 2 + 2;", "2 + 2", AmbientExportExpression),
      ("export = 2 + 2;", "2 + 2", AmbientExportExpression),
      // conformance/externalModules/umd-errors.ts 的 err2.d.ts（TS1316），文件不是模块
      (
        "declare module 'Foo' { export as namespace Bar; }",
        "export",
        GlobalModuleExportOutsideDeclarationFile,
      ),
    ],
    &[],
  );
}
