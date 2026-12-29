//! ESTree 的形状：每种 unos 节点一项。
//!
//! 依据是 [ESTree](https://github.com/estree/estree)，JSX 节点按
//! [TypeScript-ESTree](https://typescript-eslint.io/packages/typescript-estree/)，用 parser-test-suite 中
//! Oxc 的快照逐字段对照（`estree_snapshots` 示例）。两者都没有定义的部分按快照：
//! `ParenthesizedExpression`、`AccessorProperty`、`hashbang`、`phase`。

use super::shape::{
  Cond::{At, Flag, Has, Is, Kind, Same},
  Field, Node, Pos,
  Value::{self, *},
};
use crate::wire::WireTag as T;

/// 一个 ESTree 节点。字段写成 `name: 取值`；与 unos 的字段同名且直接取用时只写名称。位置与 unos 的
/// 节点不同时，在类型之后写 `[起点, 终点]`。
macro_rules! node {
  ($ty:ident { $($fields:tt)* }) => {
    node!($ty [Pos::Start, Pos::End] { $($fields)* })
  };
  ($ty:ident [$start:expr, $end:expr] { $($fields:tt)* }) => {
    Value::Node(Node {
      ty: stringify!($ty),
      start: $start,
      end: $end,
      fields: fields! { $($fields)* },
    })
  };
}

macro_rules! fields {
  ($($name:ident $(: $value:expr)?),* $(,)?) => {
    &[$(Field { name: stringify!($name), value: value!($name $($value)?) }),*]
  };
}

macro_rules! value {
  ($name:ident) => {
    Value::Field(stringify!($name))
  };
  ($name:ident $value:expr) => {
    $value
  };
}

macro_rules! property {
  ($value:expr) => {
    node! {
      Property {
        kind: If(Is("kind", &["get", "set"]), &Field("kind"), &Str("init")),
        key: If(Is("kind", &["shorthand"]), &Copy("key"), &Field("key")),
        value: $value,
        method: Test(Is("kind", &["method"])),
        shorthand: Test(Is("kind", &["shorthand"])),
        computed,
      }
    }
  };
}

/// 对象模式中的 Property。
pub(super) static TARGET_PROPERTY: Value = property!(Target("value"));

/// `{ … }` 函数体：unos 只存语句列表，`{` 在参数列表之后。
const FUNCTION_BODY: Value = node! {
  BlockStatement [Pos::Find(&["parameters", "name"], '{'), Pos::End] { body: Statements("body") }
};

const CLASS_BODY: Value = node! {
  ClassBody [Pos::Find(&["super_class", "name", "decorators"], '{'), Pos::End] { body }
};

const AFTER_DECORATORS: Pos = Pos::Skip(&Pos::EndOf("decorators"));

/// `@d export class C {}` 中 class 从 `class` 开始，不含 `export` 之前的装饰器；其余写法都从首个装饰器
/// 开始，与 unos 相同。
const CLASS_START: Pos = Pos::If(
  Has("decorators"),
  &Pos::If(
    At(&AFTER_DECORATORS, "export"),
    &Pos::SkipWord(&Pos::SkipWord(&AFTER_DECORATORS, "export"), "default"),
    &Pos::Start,
  ),
  &Pos::Start,
);

/// 同上，export 声明从 `export` 开始。
const EXPORT_START: Pos = Pos::If(
  At(&Pos::Start, "@"),
  &Pos::Of("declaration", &AFTER_DECORATORS),
  &Pos::Start,
);

/// `<>` 的末尾，两个字符之间可以有空白与注释。
const OPENING_FRAGMENT_END: Pos = Pos::Plus(&Pos::Find(&[], '>'), 1);

/// `</>` 的起点：紧接最后一个子节点或 `<>`，JSX 文本含全部空白。
const CLOSING_FRAGMENT_START: Pos = Pos::If(
  Has("children"),
  &Pos::EndOf("children"),
  &OPENING_FRAGMENT_END,
);

/// unos 中没有装饰器时不产生 DecoratorList。
const DECORATORS: Value = If(Has("decorators"), &Field("decorators"), &Empty);
/// unos 中没有 `with` 时不产生 WithClause。
const ATTRIBUTES: Value = If(Has("attributes"), &Field("attributes"), &Empty);
const PHASE: Value = If(Is("phase", &["evaluation"]), &Null, &Field("phase"));
const ASYNC: Value = Test(Flag("flags", "async"));
const GENERATOR: Value = Test(Flag("flags", "generator"));
const STATIC: Value = Test(Flag("flags", "static"));
const COMPUTED: Value = Test(Flag("flags", "computed"));

/// 标签名中的节点。unos 沿用表达式的节点，ESTree 用 JSX 自己的；未列出的种类同 [`SHAPES`]。
pub(super) static JSX_NAMES: &[(T, Value)] = &[
  (
    T::Identifier,
    node! { JSXIdentifier { name: Field("text") } },
  ),
  (
    T::StaticMemberExpression,
    node! {
      JSXMemberExpression { object: JsxName("object"), property: JsxName("property") }
    },
  ),
  (
    T::ThisExpression,
    node! { JSXIdentifier { name: Str("this") } },
  ),
];

pub(super) static SHAPES: &[(T, Value)] = &[
  (
    T::Program,
    node! {
      Program { sourceType: SourceType, hashbang: Hashbang, body: Statements("statements") }
    },
  ),
  (
    T::FunctionDeclaration,
    node! {
      FunctionDeclaration {
        id: Field("name"), generator: GENERATOR, async: ASYNC, params: Field("parameters"),
        body: FUNCTION_BODY, expression: Bool(false),
      }
    },
  ),
  (T::Identifier, node! { Identifier { name: Field("text") } }),
  (
    T::StringLiteral,
    node! { Literal { value: Field("text"), raw: Raw } },
  ),
  (
    T::VariableDeclaration,
    node! { VariableDeclaration { kind, declarations } },
  ),
  (
    T::BinaryExpression,
    If(
      Is("operator", &["&&", "||", "??"]),
      &node! { LogicalExpression { left, operator, right } },
      &node! { BinaryExpression { left, operator, right } },
    ),
  ),
  (T::ReturnStatement, node! { ReturnStatement { argument } }),
  (T::NumberLiteral, node! { Literal { value, raw: Raw } }),
  (T::NullLiteral, node! { Literal { value: Null, raw: Raw } }),
  (T::BooleanLiteral, node! { Literal { value, raw: Raw } }),
  (
    T::ParenthesizedExpression,
    node! { ParenthesizedExpression { expression } },
  ),
  (
    T::UnaryExpression,
    node! { UnaryExpression { operator, prefix: Bool(true), argument } },
  ),
  (
    T::UpdateExpression,
    node! {
      UpdateExpression {
        operator: If(Is("operator", &["prefix ++", "postfix ++"]), &Str("++"), &Str("--")),
        prefix: Test(Is("operator", &["prefix ++", "prefix --"])),
        argument: Target("argument"),
      }
    },
  ),
  (
    T::VariableDeclarator,
    node! {
      VariableDeclarator { id: Field("binding"), init: Field("initializer") }
    },
  ),
  (
    T::StaticMemberExpression,
    node! {
      MemberExpression { object, property, computed: Bool(false), optional }
    },
  ),
  (
    T::ComputedMemberExpression,
    node! {
      MemberExpression { object, property, computed: Bool(true), optional }
    },
  ),
  (
    T::CallExpression,
    node! { CallExpression { callee, arguments, optional } },
  ),
  (
    T::ExpressionStatement,
    node! { ExpressionStatement { expression } },
  ),
  (T::EmptyStatement, node! { EmptyStatement {} }),
  (T::BlockStatement, node! { BlockStatement { body } }),
  (
    T::AssignmentExpression,
    node! { AssignmentExpression { left: Target("left"), operator, right } },
  ),
  (
    T::ConditionalExpression,
    node! { ConditionalExpression { test, consequent, alternate } },
  ),
  (
    T::SequenceExpression,
    node! { SequenceExpression { expressions } },
  ),
  (
    T::IfStatement,
    node! { IfStatement { test, consequent, alternate } },
  ),
  (T::WhileStatement, node! { WhileStatement { test, body } }),
  (
    T::DoWhileStatement,
    node! { DoWhileStatement { body, test } },
  ),
  (T::ThrowStatement, node! { ThrowStatement { argument } }),
  (T::DebuggerStatement, node! { DebuggerStatement {} }),
  (T::BreakStatement, node! { BreakStatement { label } }),
  (T::ContinueStatement, node! { ContinueStatement { label } }),
  (
    T::LabeledStatement,
    node! { LabeledStatement { label, body } },
  ),
  (
    T::SwitchStatement,
    node! { SwitchStatement { discriminant, cases } },
  ),
  (T::SwitchCase, node! { SwitchCase { test, consequent } }),
  (
    T::TryStatement,
    node! { TryStatement { block, handler, finalizer } },
  ),
  (T::CatchClause, node! { CatchClause { param, body } }),
  (T::WithStatement, node! { WithStatement { object, body } }),
  (
    T::ForStatement,
    node! { ForStatement { init, test, update, body } },
  ),
  (
    T::ForInStatement,
    node! { ForInStatement { left: Target("left"), right, body } },
  ),
  (
    T::ForOfStatement,
    node! {
      ForOfStatement { await: Field("is_await"), left: Target("left"), right, body }
    },
  ),
  (
    T::FunctionExpression,
    node! {
      FunctionExpression {
        id: Field("name"), generator: GENERATOR, async: ASYNC, params: Field("parameters"),
        body: FUNCTION_BODY, expression: Bool(false),
      }
    },
  ),
  (
    T::ArrowFunctionExpression,
    node! {
      ArrowFunctionExpression {
        id: Null, generator: Bool(false), async: ASYNC, params: Field("parameters"),
        // 函数体才有指令，普通语句块没有。
        body: If(
          Kind("body", T::BlockStatement),
          &In("body", &node! { BlockStatement { body: Statements("body") } }),
          &Field("body"),
        ),
        expression: If(Kind("body", T::BlockStatement), &Bool(false), &Bool(true)),
      }
    },
  ),
  (T::ArrayExpression, node! { ArrayExpression { elements } }),
  (
    T::ObjectExpression,
    node! { ObjectExpression { properties } },
  ),
  (T::Property, property!(Field("value"))),
  (T::SpreadElement, node! { SpreadElement { argument } }),
  (T::Elision, Null),
  (
    T::ArrayPattern,
    node! { ArrayPattern { elements: Target("elements") } },
  ),
  (
    T::ObjectPattern,
    node! { ObjectPattern { properties: Target("properties") } },
  ),
  (
    T::AssignmentPattern,
    node! { AssignmentPattern { left: Target("left"), right } },
  ),
  (
    T::RestElement,
    node! { RestElement { argument: Target("argument") } },
  ),
  (T::ThisExpression, node! { ThisExpression {} }),
  (
    T::NewExpression,
    node! { NewExpression { callee, arguments } },
  ),
  (
    T::NewTarget,
    node! {
      MetaProperty {
        meta: node! { Identifier [Pos::Start, Pos::Plus(&Pos::Start, 3)] { name: Str("new") } },
        property: node! { Identifier [Pos::Plus(&Pos::End, -6), Pos::End] { name: Str("target") } },
      }
    },
  ),
  (T::AwaitExpression, node! { AwaitExpression { argument } }),
  (
    T::YieldExpression,
    node! { YieldExpression { delegate, argument } },
  ),
  (
    T::ClassDeclaration,
    node! {
      ClassDeclaration [CLASS_START, Pos::End] {
        decorators: DECORATORS, id: Field("name"), superClass: Field("super_class"), body: CLASS_BODY,
      }
    },
  ),
  (
    T::ClassExpression,
    node! {
      ClassExpression {
        decorators: DECORATORS, id: Field("name"), superClass: Field("super_class"), body: CLASS_BODY,
      }
    },
  ),
  (
    T::MethodDefinition,
    node! {
      MethodDefinition { decorators: DECORATORS, key, value, kind, computed: COMPUTED, static: STATIC }
    },
  ),
  (
    T::PropertyDefinition,
    If(
      Flag("flags", "accessor"),
      &node! {
        AccessorProperty { decorators: DECORATORS, key, value, computed: COMPUTED, static: STATIC }
      },
      &node! {
        PropertyDefinition { decorators: DECORATORS, key, value, computed: COMPUTED, static: STATIC }
      },
    ),
  ),
  (T::Super, node! { Super {} }),
  (T::StaticBlock, node! { StaticBlock { body } }),
  (
    T::PrivateIdentifier,
    node! { PrivateIdentifier { name: Field("text") } },
  ),
  (
    T::TemplateLiteral,
    node! { TemplateLiteral { quasis, expressions } },
  ),
  (
    T::TemplateElement,
    node! {
      TemplateElement { value: Object(fields! { raw, cooked }), tail: Test(At(&Pos::End, "`")) }
    },
  ),
  (
    T::TaggedTemplateExpression,
    node! { TaggedTemplateExpression { tag, quasi } },
  ),
  (
    T::RegExpLiteral,
    node! {
      Literal { value: RegExp("pattern", "flags"), raw: Raw, regex: Object(fields! { pattern, flags }) }
    },
  ),
  (
    T::BigIntLiteral,
    node! {
      Literal { value: BigInt("text"), raw: Raw, bigint: Digits("text") }
    },
  ),
  (T::ChainExpression, node! { ChainExpression { expression } }),
  (
    T::ImportExpression,
    node! { ImportExpression { source, options, phase: PHASE } },
  ),
  (
    T::ImportMeta,
    node! {
      MetaProperty {
        meta: node! { Identifier [Pos::Start, Pos::Plus(&Pos::Start, 6)] { name: Str("import") } },
        property: node! { Identifier [Pos::Plus(&Pos::End, -4), Pos::End] { name: Str("meta") } },
      }
    },
  ),
  (
    T::ImportDeclaration,
    node! {
      ImportDeclaration { specifiers, source, attributes: ATTRIBUTES, phase: PHASE }
    },
  ),
  (
    T::ImportSpecifier,
    node! {
      ImportSpecifier {
        imported: If(Same("imported", "local"), &Copy("imported"), &Field("imported")),
        local,
      }
    },
  ),
  (
    T::ImportDefaultSpecifier,
    node! { ImportDefaultSpecifier { local } },
  ),
  (
    T::ImportNamespaceSpecifier,
    node! { ImportNamespaceSpecifier { local } },
  ),
  (T::WithClause, Field("attributes")),
  (T::ImportAttribute, node! { ImportAttribute { key, value } }),
  (
    T::ExportNamedDeclaration,
    node! {
      ExportNamedDeclaration [EXPORT_START, Pos::End] {
        declaration, specifiers, source, attributes: ATTRIBUTES,
      }
    },
  ),
  (
    T::ExportDefaultDeclaration,
    node! {
      ExportDefaultDeclaration [EXPORT_START, Pos::End] { declaration }
    },
  ),
  (
    T::ExportAllDeclaration,
    node! {
      ExportAllDeclaration { exported, source, attributes: ATTRIBUTES }
    },
  ),
  (
    T::ExportSpecifier,
    node! {
      ExportSpecifier {
        local,
        exported: If(Same("local", "exported"), &Copy("exported"), &Field("exported")),
      }
    },
  ),
  (T::DecoratorList, Field("decorators")),
  (T::Decorator, node! { Decorator { expression } }),
  (
    T::JsxElement,
    node! {
      JSXElement { openingElement: Field("opening"), children, closingElement: Field("closing") }
    },
  ),
  // `type_arguments` 只在 TSX 中出现，随 TypeScript 映射。
  (
    T::JsxOpeningElement,
    node! {
      JSXOpeningElement { name: JsxName("name"), attributes, selfClosing: Field("self_closing") }
    },
  ),
  (
    T::JsxClosingElement,
    node! { JSXClosingElement { name: JsxName("name") } },
  ),
  (
    T::JsxFragment,
    node! {
      JSXFragment {
        openingFragment: node! { JSXOpeningFragment [Pos::Start, OPENING_FRAGMENT_END] {} },
        children,
        closingFragment: node! { JSXClosingFragment [CLOSING_FRAGMENT_START, Pos::End] {} },
      }
    },
  ),
  (T::JsxAttribute, node! { JSXAttribute { name, value } }),
  (
    T::JsxSpreadAttribute,
    node! { JSXSpreadAttribute { argument } },
  ),
  (
    T::JsxExpressionContainer,
    node! {
      JSXExpressionContainer {
        // `{}` 与 `{/* 注释 */}`：范围在两个括号之间。
        expression: If(
          Has("expression"),
          &Field("expression"),
          &node! {
            JSXEmptyExpression [Pos::Plus(&Pos::Start, 1), Pos::Plus(&Pos::End, -1)] {}
          },
        ),
      }
    },
  ),
  (T::JsxSpreadChild, node! { JSXSpreadChild { expression } }),
  (
    T::JsxText,
    node! { JSXText { value: Field("text"), raw: Raw } },
  ),
  (
    T::JsxIdentifier,
    node! { JSXIdentifier { name: Field("text") } },
  ),
  (
    T::JsxNamespacedName,
    node! { JSXNamespacedName { namespace, name } },
  ),
];

/// 尚未映射的节点：只在 TypeScript 中出现。
#[cfg(test)]
pub(super) const PENDING: &[T] = &[
  T::InterfaceDeclaration,
  T::PropertySignature,
  T::KeywordType,
  T::NonNullExpression,
  T::TypeReference,
  T::QualifiedName,
  T::ThisType,
  T::LiteralType,
  T::ArrayType,
  T::TupleType,
  T::NamedTupleMember,
  T::OptionalType,
  T::RestType,
  T::UnionType,
  T::IntersectionType,
  T::ParenthesizedType,
  T::AnnotatedBinding,
  T::TypeAliasDeclaration,
  T::EnumDeclaration,
  T::EnumMember,
  T::ModuleDeclaration,
  T::ModuleBlock,
  T::TypeParameterList,
  T::TypeParameter,
  T::ImportEqualsDeclaration,
  T::ExternalModuleReference,
  T::ExportAssignment,
  T::MethodSignature,
  T::CallSignature,
  T::ConstructSignature,
  T::IndexSignature,
  T::TypeLiteral,
  T::HeritageClause,
  T::FunctionType,
  T::ConstructorType,
  T::TypeOperator,
  T::InferType,
  T::IndexedAccessType,
  T::ConditionalType,
  T::MappedType,
  T::TypeQuery,
  T::ImportType,
  T::TemplateLiteralType,
  T::TypePredicate,
  T::ExpressionWithTypeArguments,
  T::ModifiedParameter,
  T::AsExpression,
  T::SatisfiesExpression,
  T::TypeAssertion,
  T::NamespaceExportDeclaration,
];

/// 每种节点恰好在映射表或 [`PENDING`] 中出现一次：新增节点时必须二选一。
#[cfg(test)]
#[test]
fn every_node_is_mapped_or_pending() {
  let mapped = SHAPES.iter().map(|&(tag, _)| tag);
  let mut listed: Vec<u32> = mapped
    .chain(PENDING.iter().copied())
    .map(|tag| tag as u32)
    .collect();
  listed.sort_unstable();
  let all: Vec<u32> = T::ALL.iter().map(|&tag| tag as u32).collect();
  assert_eq!(listed, all);
}
