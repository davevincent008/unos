//! 语言模式隔离：只能按 TypeScript 语法成立的写法，JavaScript 模式报语法错误，TypeScript 模式接受。
//!
//! 清单依据 TypeScript main（核对时为 `89f33179`）对 JavaScript 文件的检查：parser.go `checkJSSyntax`
//! 的 TS8002–TS8017、TS8037，以及 program.go `getAdditionalJSSyntacticDiagnostics` 的参数装饰器。
//! JavaScript 模式的依据是 ES2026：这些写法都推导不出 Script 或 Module，因此只检查拒绝，具体种类由各语法
//! 自己的测试固定。

use crate::{Language, ParseOptions, Proposals, SourceType, parse_with_options};
use bumpalo::Bump;

/// `checkJSSyntax` 每个分支的写法，按诊断码分组。
const TYPESCRIPT_ONLY: &[(u32, &[&str])] = &[
  // ImportEqualsDeclaration。
  (8002, &["import a = require('m');", "import a = b.c;"]),
  // `export =`。
  (8003, &["export = a;"]),
  // 类型参数。
  (
    8004,
    &[
      "function f<T>() {}",
      "(function <T>() {});",
      "class C<T> {}",
      "(class<T> {});",
      "class C { m<T>() {} }",
      "(<T,>(a) => a);",
      "async <T>(a) => a;",
    ],
  ),
  (
    8005,
    &[
      "class C implements A {}",
      "class C extends B implements A {}",
    ],
  ),
  // interface、module、namespace、enum 与 type-only 的导入导出。
  (
    8006,
    &[
      "interface A {}",
      "module M {}",
      "namespace A.B {}",
      "declare module 'm';",
      "declare global {}",
      "enum E {}",
      "const enum E { a }",
      "import type a from 'm';",
      "import type { a } from 'm';",
      "import type * as a from 'm';",
      "import { type a } from 'm';",
      "import { type a as b } from 'm';",
      "export type { a } from 'm';",
      "export type * from 'm';",
      "var a; export { type a };",
    ],
  ),
  (8008, &["type A = B;"]),
  // `?` 与 JavaScript 没有的修饰符。
  (
    8009,
    &[
      "function f(a?) {}",
      "class C { a?; }",
      "class C { m?() {} }",
      "class C { public a; }",
      "class C { private m() {} }",
      "class C { protected get a() { return 1; } }",
      "class C { public constructor() {} }",
      "class C { readonly a; }",
      "class C { static readonly a; }",
      "class C { declare a; }",
      "class B extends A { override m() {} }",
      "abstract class C { abstract a; abstract m(); }",
      "declare var a;",
      "declare class C {}",
      "declare function f();",
    ],
  ),
  // 类型注解，包括返回类型、类型谓词与索引签名。
  (
    8010,
    &[
      "var a: T;",
      "var a!: T;",
      "function f(a: T) {}",
      "function f(this: T) {}",
      "function f(): T {}",
      "function f(a): a is T {}",
      "(a: T) => a;",
      "(a): T => a;",
      "try {} catch (e: any) {}",
      "class C { a: T; }",
      "class C { m(): T {} }",
      "class C { get a(): T { return 1; } }",
      "class C { set a(b: T) {} }",
      "class C { [a: string]: T }",
    ],
  ),
  // 类型实参。
  (
    8011,
    &[
      "f<T>();",
      "f<T>;",
      "a?.<T>();",
      "new C<T>();",
      "class A extends B<T> {}",
    ],
  ),
  (
    8012,
    &[
      "class C { constructor(public a) {} }",
      "class C { constructor(readonly a) {} }",
    ],
  ),
  (8013, &["a!;", "a!.b;"]),
  (8016, &["a as T;", "a as const;", "<T>a;"]),
  (8037, &["a satisfies T;"]),
  // 没有函数体的签名。
  (
    8017,
    &[
      "function f(); function f() {}",
      "class C { m(); m() {} }",
      "class C { constructor(); constructor() {} }",
    ],
  ),
];

fn options(language: Language, proposals: Proposals) -> ParseOptions {
  ParseOptions {
    language,
    source_type: SourceType::Module,
    proposals,
    ..ParseOptions::default()
  }
}

fn assert_accepted(source: &str, options: ParseOptions) {
  let arena = Bump::new();
  if let Err(error) = parse_with_options(source, &arena, options) {
    panic!("{source:?} ({options:?}): {error}");
  }
}

/// 与提案开关无关：开启全部提案也不接受 TypeScript 语法。
#[test]
fn javascript_rejects_typescript_only_syntax() {
  for (code, sources) in TYPESCRIPT_ONLY {
    for source in *sources {
      for proposals in [Proposals::NONE, Proposals::ALL] {
        let arena = Bump::new();
        let Err(error) =
          parse_with_options(source, &arena, options(Language::JavaScript, proposals))
        else {
          panic!("TS{code}: expected an error for {source:?} ({proposals:?})");
        };
        assert!(
          error.kind.is_syntax_error(),
          "TS{code}: {source:?}: {error}"
        );
      }
      assert_accepted(source, options(Language::TypeScript, Proposals::NONE));
    }
  }
}

/// 参数装饰器：`getAdditionalJSSyntacticDiagnostics` 在 JavaScript 文件中报 TS1206。装饰器提案也没有
/// 参数装饰器，开启后同样拒绝。
#[test]
fn javascript_rejects_parameter_decorators() {
  for source in ["class C { m(@d a) {} }", "class C { constructor(@d a) {} }"] {
    for proposals in [Proposals::NONE, Proposals::ALL] {
      let arena = Bump::new();
      let error =
        parse_with_options(source, &arena, options(Language::JavaScript, proposals)).unwrap_err();
      assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
    }
    assert_accepted(source, options(Language::TypeScript, Proposals::NONE));
  }
}

/// TypeScript 的上下文关键字在 ES2026 中是普通标识符，`<`、`>`、`!` 是普通运算符：这些写法两种模式都接受，
/// 其中 `f<T>(x)` 的 AST 不同，见 `relational_and_shift.rs`。
#[test]
fn shared_spellings_stay_valid_in_both_modes() {
  for source in [
    "var type = 1; type = 1; type\nA = b; type: a;",
    "var declare, abstract, module, namespace, global, readonly, override, is, infer, keyof, \
     unique, asserts, satisfies, as, any, string;",
    "declare\nvar a;",
    "abstract\nclass C {}",
    "namespace\nN\n{}",
    "a\nas\nT;",
    "a\nsatisfies\nT;",
    "a\n!b;",
    "f<T>(x);",
    "new C<T>(x);",
    "f<T>`a`;",
    "f<T>\ny;",
    "a ? (b) : c => d;",
    "a ? (b, c) : d => e;",
    "function f(type, of, as) {}",
    "class C { public; private; protected; static; readonly; override; declare; abstract; }",
    "class C { public() {} readonly() {} declare() {} static abstract() {} }",
    "class C { public\na; readonly\nb }",
    "var type, o = { public: 1, type, declare() {}, as: 2 };",
    "import type from 'm';",
    "import type, { a } from 'm';",
    "import { type } from 'm';",
    "import { type as as } from 'm';",
    "import { type as type } from 'm';",
    "import { as as as } from 'm';",
    "var type; export { type };",
    "var type; export { type as as };",
  ] {
    for language in [Language::JavaScript, Language::TypeScript] {
      assert_accepted(source, options(language, Proposals::NONE));
    }
  }
}
