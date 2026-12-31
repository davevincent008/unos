//! 固定提交的开源项目，以及其中有意写错的源文件。更换提交时，重新运行示例并核对 [`REJECTED`]。

use unos_parser::{Language, SourceType};

/// 一个项目的稀疏检出。其中的源文件全部计入。
#[derive(Debug)]
pub struct Project {
  /// 检出的目录名，也用作报告中的名称。
  pub name: &'static str,
  /// GitHub 上的 `所有者/仓库`。
  pub repository: &'static str,
  pub commit: &'static str,
  /// 检出的路径，写法同 `git sparse-checkout set --no-cone`。
  pub paths: &'static [&'static str],
  /// `.js` 文件的语言与源类型：扩展名看不出它是否含 JSX、是不是 ES 模块。
  pub javascript: (Language, SourceType),
}

const MODULE: (Language, SourceType) = (Language::JavaScript, SourceType::Module);

pub const PROJECTS: &[Project] = &[
  // 1.151.1。`src/` 全部有 210 MB，只取三个目录。
  Project {
    name: "vscode",
    repository: "microsoft/vscode",
    commit: "5333c1dd678257d8b3d71cbd683e0923ad2d3d0d",
    paths: &["/src/vs/base/", "/src/vs/editor/", "/src/vs/platform/"],
    javascript: MODULE,
  },
  // v22.3.4
  Project {
    name: "angular",
    repository: "angular/angular",
    commit: "ce8c867e9b6cc0edc16e22a9a36ee1a05442973b",
    paths: &["/packages/core/src/", "/packages/compiler/src/"],
    javascript: MODULE,
  },
  // v4.6.7
  Project {
    name: "zod",
    repository: "colinhacks/zod",
    commit: "b500a2ee95134f81d74da7911d7378dd2853d042",
    paths: &["/packages/zod/src/"],
    javascript: MODULE,
  },
  // v6.0.3，全部是声明文件
  Project {
    name: "type-fest",
    repository: "sindresorhus/type-fest",
    commit: "fb6bf5f00ee658e1dacc91cb9cd12d5abbbc499f",
    paths: &["/source/"],
    javascript: MODULE,
  },
  // 2026-12-29 的 master
  Project {
    name: "definitely-typed",
    repository: "DefinitelyTyped/DefinitelyTyped",
    commit: "45c7e93ab10e8d8b4df0fa7fc3753867472ce402",
    paths: &["/types/node/", "/types/react/"],
    javascript: MODULE,
  },
  // v0.18.1
  Project {
    name: "excalidraw",
    repository: "excalidraw/excalidraw",
    commit: "a2ec2889babf7d2295469c6d90ebe77fae57df84",
    paths: &["/packages/"],
    javascript: MODULE,
  },
  // v9.6.0，`.js` 文件中也有 JSX
  Project {
    name: "material-ui",
    repository: "mui/material-ui",
    commit: "595a6eb64f2c629d0bfaaad43aca86862e963d7c",
    paths: &["/packages/mui-material/src/"],
    javascript: (Language::Jsx, SourceType::Module),
  },
  // r188
  Project {
    name: "three.js",
    repository: "mrdoob/three.js",
    commit: "ef8cc6431ec0caea30aa9326dcf5d55d83f77391",
    paths: &["/src/"],
    javascript: MODULE,
  },
  // v26.15.1（LTS）。内置模块由 Node.js 放进与 CommonJS 相同形状的包装函数中执行；
  // `lib/internal/deps` 是打包好的第三方代码，其中有 ES 模块。
  Project {
    name: "node",
    repository: "nodejs/node",
    commit: "941629326e97614302fbb7094fc4881da338ca26",
    paths: &["/lib/", "!/lib/internal/deps/"],
    javascript: (Language::JavaScript, SourceType::CommonJs),
  },
];

/// 其中确实有语法错误、应当拒绝的源文件，按理由分组；文件写作 `项目名/路径`。
///
/// 只免除语法错误。加入之前先确认 ECMA-262 或 tsc 同样拒绝；文件已不存在或已被接受时示例失败。
pub const REJECTED: &[(&str, &[&str])] = &[
  // vscode 的文件搜索测试只按名称查找这些文件，从不执行。
  (
    "严格模式的函数有重复形参（ES2026 §15.2.1、§15.1.1）",
    &[
      "vscode/src/vs/platform/files/test/node/fixtures/resolver/examples/conway.js",
      "vscode/src/vs/platform/files/test/node/fixtures/resolver/other/deep/conway.js",
      "vscode/src/vs/platform/files/test/node/fixtures/service/deep/conway.js",
    ],
  ),
  (
    "严格模式中以 `implements` 作标识符（ES2026 §13.1.1）",
    &[
      "vscode/src/vs/platform/files/test/node/fixtures/resolver/examples/employee.js",
      "vscode/src/vs/platform/files/test/node/fixtures/resolver/other/deep/employee.js",
      "vscode/src/vs/platform/files/test/node/fixtures/service/deep/employee.js",
    ],
  ),
];
