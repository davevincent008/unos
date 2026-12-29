//! 与快照不一致、经核对不以快照为准的文件。

/// 文件不一致的理由；不在名单中时为 `None`。
pub fn reason(case: &str) -> Option<&'static str> {
  DIFFERENCES
    .iter()
    .find(|(_, files)| files.contains(&case))
    .map(|&(reason, _)| reason)
}

/// `(理由, 文件)`。
pub const DIFFERENCES: &[(&str, &[&str])] = &[
  (
    "提案 decorators 的早期错误：constructor 不能有装饰器",
    // `class Foo { @abc constructor(){} }`
    &["js/pass/1e26fc8600a9c963.js"],
  ),
  (
    "提案 decorators 的 Decorator 产生式：不带括号时只能是成员链，末尾至多一次调用",
    &[
      // `@foo()() class Baz {}`
      "js/pass/3dafa942f1e5a80e.js",
      // `@foo().bar class Baz {}`
      "js/pass/c2a2580c522164ea.js",
      // `@(foo)(bar) class Foo {}`
      "js/pass/fe6a5148e30cf688.js",
    ],
  ),
  (
    "JSX 不识别 Annex B 的 HTML 风格注释：tsc 的 scanner（tsc/internal/scanner/scanner.go）没有这种注释",
    // `<!--a`
    &["jsx/pass/2577591d02114569.jsx"],
  ),
];
