//! 映射表的取值写法。
//!
//! 表中的字段名都是节点清单（[`crate::nodes`]）里的字段名，由 [`crate::wire::schema`] 换算成 wire
//! payload 的字；函数与 class 的签名节点（`type_parameters`、`return_type`、`implements`）不占
//! payload，也按名称引用，写法同可选子节点。每种写法有两处实现：Rust 端 `json.rs` 解释执行，
//! JavaScript 端 `javascript.rs` 生成 `js/estree.mjs` 中的表达式。新增节点先用已有写法表达，确实表达
//! 不了再新增。
#![cfg_attr(
  not(test),
  allow(dead_code, reason = "正则与 BigInt 的值只在生成 JavaScript 时用到")
)]

use crate::wire::WireTag;

/// ESTree 中的一个值，在某个 unos 节点上求值。
#[derive(Clone, Copy, Debug)]
pub(super) enum Value {
  /// 字段本身，写法由字段种类决定：子节点、列表、文本、数字、布尔、枚举的 `symbol()`；位标志只用于
  /// 正则，写成各位名称连成的字符串。缺省的子节点与文本是 `null`。
  Field(&'static str),
  /// 同 [`Self::Field`]，但该子节点已由另一个字段引用，JavaScript 端要另建一个对象，使修改其中一个
  /// 不影响另一个。
  Copy(&'static str),
  /// 同 [`Self::Field`]，但子节点或列表各项是赋值目标：ESTree 的 Pattern 不含
  /// `ParenthesizedExpression`，去掉外层的括号；对象模式中的 `Property` 去掉其 `value` 的括号。
  Target(&'static str),
  /// 变量、参数等绑定：TypeScript 中先按 [`BINDINGS`](super::table::BINDINGS) 取形状，其余同
  /// [`Self::Target`]。JavaScript 中同 [`Self::Field`]。
  Binding(&'static str),
  /// 同 [`Self::Field`]，但子节点或列表各项先按所在位置取形状。
  As(Place, &'static str),
  /// 没有自己的形状，由父节点输出。
  Unused,
  /// 当前节点平常的形状，用于在外面包一层。
  Itself,
  Null,
  /// 空列表。
  Empty,
  /// 只有一项的列表。
  Single(&'static Value),
  Str(&'static str),
  Bool(bool),
  Test(Cond),
  If(Cond, &'static Value, &'static Value),
  /// 在该种类的子节点上求值；先用 [`Cond::Kind`] 判断种类。
  In(&'static str, WireTag, &'static Value),
  Node(Node),
  /// 子节点（按 [`Self::Binding`] 取形状），改写其中一部分字段与位置。
  Merge(&'static str, Patch),
  /// 没有 `type` 与位置的普通对象。
  Object(&'static [Field]),
  /// 语句列表，开头的字符串字面量语句是指令（ES2026 §11.2.1），带 `directive`。
  Statements(&'static str),
  /// 关键字类型的节点，类型由枚举字段按 [`KEYWORD_TYPES`](super::table::KEYWORD_TYPES) 决定。
  Keyword(&'static str),
  /// ModuleDeclaration 的名称：点分的 `A.B.C` 在 unos 中是嵌套的声明，这里是左结合的
  /// `TSQualifiedName`。
  ModuleName,
  /// ModuleDeclaration 最内层的体。
  ModuleBody,
  /// 节点的源码原文。
  Raw,
  /// `"script"` 或 `"module"`。
  SourceType,
  /// 源码开头的 `#!` 注释（ES2026 §12.5），没有时为 `null`。
  Hashbang,
  /// 正则字面量的值，参数是模式与 flags 字段。JSON 中为 `null`。
  RegExp(&'static str, &'static str),
  /// BigInt 字面量的值。JSON 中为 `null`。
  BigInt(&'static str),
  /// BigInt 字面量的十进制写法。
  Digits(&'static str),
}

/// 同一种节点在 ESTree 中的形状取决于所在位置时，那些位置的名称。各自的形状见
/// [`Place::shapes`](super::table)。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
  /// JSX 标签名，或标签名 `A.B` 的一部分。
  JsxName,
  /// `typeof` 类型查询的名称，或 `a.b` 的 `a`。
  QueryName,
  /// class 的 `implements` 中的一项。
  Implements,
  /// 接口的 `extends` 中的一项。
  InterfaceExtends,
  /// 以上两种位置中的名称，或 `a.b` 的 `a`。
  HeritageName,
  /// `import("m", { with: { … } })` 类型中的一项属性。
  ImportTypeAttribute,
  /// `module "m" with { … }` 中的一项属性。
  ModuleAttribute,
}

/// 一个 ESTree 节点。
#[derive(Clone, Copy, Debug)]
pub(super) struct Node {
  pub(super) ty: &'static str,
  pub(super) start: Pos,
  pub(super) end: Pos,
  pub(super) fields: &'static [Field],
}

/// 对子节点的改写。位置与各字段都在父节点上求值；字段须是子节点已有的。
#[derive(Clone, Copy, Debug)]
pub(super) struct Patch {
  pub(super) start: Pos,
  pub(super) end: Pos,
  pub(super) fields: &'static [Field],
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Field {
  pub(super) name: &'static str,
  pub(super) value: Value,
  /// 只在 TypeScript 中输出。
  pub(super) ts: bool,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Cond {
  /// 语言是 TypeScript，包括 TSX 与声明文件。
  Ts,
  /// 可选子节点存在，或列表不为空。
  Has(&'static str),
  /// 布尔字段为真。
  True(&'static str),
  /// 枚举字段的 `symbol()` 是其中之一。
  Is(&'static str, &'static [&'static str]),
  /// 位标志中的一位。
  Flag(&'static str, &'static str),
  /// 文本字段等于这段文本。
  Text(&'static str, &'static str),
  /// 子节点存在，且是该种类。
  Kind(&'static str, WireTag),
  /// 子节点存在，是该种类，并满足条件。
  Of(&'static str, WireTag, &'static Cond),
  /// 两个字段是同一个子节点。
  Same(&'static str, &'static str),
  /// 源码在该位置是这段文本。
  At(&'static Pos, &'static str),
  All(&'static [Cond]),
  Any(&'static [Cond]),
}

/// 源码位置。
#[derive(Clone, Copy, Debug)]
pub(super) enum Pos {
  Start,
  End,
  /// 子节点的起点。
  StartOf(&'static str),
  /// 子节点的末尾。
  EndOf(&'static str),
  /// 向后（负数向前）若干个 ASCII 字符。
  Plus(&'static Pos, i32),
  /// 在该种类的子节点上求位置；先用 [`Cond::Kind`] 判断种类。
  Of(&'static str, WireTag, &'static Pos),
  If(Cond, &'static Pos, &'static Pos),
  /// 该位置之后第一个 token 的起点，跳过空白与注释。
  Skip(&'static Pos),
  /// 该位置是这个词时，跳到它之后的 token；否则不动。
  SkipWord(&'static Pos, &'static str),
  /// 从所列字段中第一个存在的末尾（列表取最后一项，都不存在时取节点起点）起，第一个以该字符开头的
  /// token 的位置。中间只能有不含该字符的标点与关键字。
  Find(&'static [&'static str], char),
}
