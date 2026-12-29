//! ESTree 的形状：每种 unos 节点一项。
//!
//! 依据是 [ESTree](https://github.com/estree/estree)，JSX 与 TypeScript 的部分按
//! [TypeScript-ESTree](https://typescript-eslint.io/packages/typescript-estree/)（以其 `convert.ts` 为准），
//! 用 parser-test-suite 中 Oxc 的快照逐字段对照（`estree_snapshots` 示例）。两者都没有定义的部分按快照：
//! `ParenthesizedExpression`、`TSParenthesizedType`、`hashbang`。
//!
//! 这里是 JavaScript 与 TypeScript 共用的节点，只在 TypeScript 中出现的节点在 [`typescript`]。

use super::shape::{
  Cond::{self, All, Any, At, Flag, Has, Is, Kind, Of, Same, True, Ts},
  Field, Node, Place, Pos,
  Value::{self, *},
};
use crate::wire::WireTag as T;

/// 一个 ESTree 节点。字段写成 `name: 取值`；与 unos 的字段同名且直接取用时只写名称。`;` 之后的字段只在
/// TypeScript 中输出。位置与 unos 的节点不同时，在类型之后写 `[起点, 终点]`。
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
  (
    $($name:ident $(: $value:expr)?),* $(,)?
    $(; $($ts:ident $(: $ts_value:expr)?),* $(,)?)?
  ) => {
    &[
      $(Field { name: stringify!($name), value: value!($name $($value)?), ts: false },)*
      $($(Field { name: stringify!($ts), value: value!($ts $($ts_value)?), ts: true },)*)?
    ]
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

/// 名称固定的 `Identifier`。
macro_rules! identifier {
  ($name:literal [$start:expr, $end:expr]) => {
    node! {
      Identifier [$start, $end] {
        name: Str($name); decorators: Empty, optional: Bool(false), typeAnnotation: Null,
      }
    }
  };
}

/// 类型注解 `: T`，类型是字段 `$ty`，缺省时为 `null`。范围从 `:` 开始，它在 `$after` 中首个存在的
/// 字段之后；函数类型的返回类型从 `=>` 开始。
macro_rules! annotation {
  ($ty:literal after $after:expr) => {
    annotation!($ty after $after, ':')
  };
  ($ty:literal after $after:expr, $mark:literal) => {
    If(
      Has($ty),
      &node! {
        TSTypeAnnotation [Pos::Find(&$after, $mark), Pos::EndOf($ty)] {
          typeAnnotation: Field($ty)
        }
      },
      &Null,
    )
  };
}

/// 类型实参 `<T>`，没有时为 `null`。`<` 在 `$after` 中首个存在的字段之后；默认到节点末尾为止。
macro_rules! type_arguments {
  (after $after:expr) => {
    type_arguments!(after $after, Pos::End)
  };
  (after $after:expr, $end:expr) => {
    If(
      Has("type_arguments"),
      &node! {
        TSTypeParameterInstantiation [Pos::Find(&$after, '<'), $end] {
          params: Field("type_arguments")
        }
      },
      &Null,
    )
  };
}

/// 位标志字段 `$flags` 中的可访问性修饰符。
macro_rules! accessibility {
  ($flags:literal) => {
    If(
      Flag($flags, "public"),
      &Str("public"),
      &If(
        Flag($flags, "protected"),
        &Str("protected"),
        &If(Flag($flags, "private"), &Str("private"), &Null),
      ),
    )
  };
}

mod typescript;

pub(super) use typescript::{BINDINGS, KEYWORD_TYPES, TYPESCRIPT};

macro_rules! property {
  ($value:expr) => {
    node! {
      Property {
        kind: If(Is("kind", &["get", "set"]), &Field("kind"), &Str("init")),
        key: If(Is("kind", &["shorthand"]), &Copy("key"), &Field("key")),
        value: $value,
        method: Test(Is("kind", &["method"])),
        shorthand: Test(Is("kind", &["shorthand"])),
        computed;
        optional: Bool(false),
      }
    }
  };
}

macro_rules! function {
  ($ty:ident, $body:expr) => {
    node! {
      $ty {
        id: Field("name"), generator: GENERATOR, async: ASYNC, params: Binding("parameters"),
        body: $body, expression: Bool(false);
        declare: Test(Flag("flags", "declare")),
        typeParameters: Field("type_parameters"),
        returnType: annotation!("return_type" after ["parameters", "type_parameters", "name"]),
      }
    }
  };
}

macro_rules! class {
  ($ty:ident [$start:expr]) => {
    node! {
      $ty [$start, Pos::End] {
        decorators: DECORATORS, id: Field("name"),
        superClass: without_type_arguments!("super_class"), body: CLASS_BODY;
        typeParameters: Field("type_parameters"),
        superTypeArguments: type_arguments_of!("super_class"),
        implements: If(
          Has("implements"),
          &In("implements", T::HeritageClause, &As(Place::Implements, "types")),
          &Empty,
        ),
        abstract: Test(Flag("flags", "abstract")),
        declare: Test(Flag("flags", "declare")),
      }
    }
  };
}

macro_rules! method {
  ($ty:ident) => {
    node! {
      $ty {
        decorators: DECORATORS, key, value, kind, computed: COMPUTED, static: STATIC;
        override: OVERRIDE, optional: Test(Flag("flags", "optional")),
        accessibility: accessibility!("flags"),
      }
    }
  };
}

macro_rules! class_field {
  ($ty:ident) => {
    node! {
      $ty {
        decorators: DECORATORS,
        key: If(
          Kind("key", T::AnnotatedBinding),
          &In("key", T::AnnotatedBinding, &Field("binding")),
          &Field("key"),
        ),
        value, computed: COMPUTED, static: STATIC;
        typeAnnotation: If(
          Kind("key", T::AnnotatedBinding),
          &In("key", T::AnnotatedBinding, &BINDING_ANNOTATION),
          &Null,
        ),
        optional: Test(Of("key", T::AnnotatedBinding, &Flag("flags", "optional"))),
        definite: Test(Of("key", T::AnnotatedBinding, &Flag("flags", "definite"))),
        declare: Test(Flag("flags", "declare")),
        override: OVERRIDE, readonly: Test(Flag("flags", "readonly")),
        accessibility: accessibility!("flags"),
      }
    }
  };
}

/// 字段 `$name` 是 ExpressionWithTypeArguments 时，取不带类型实参的表达式：`f<T>(x)` 与 `extends B<T>` 的
/// 类型实参在 ESTree 中属于父节点。
macro_rules! without_type_arguments {
  ($name:literal) => {
    If(
      Kind($name, T::ExpressionWithTypeArguments),
      &In($name, T::ExpressionWithTypeArguments, &Field("expression")),
      &Field($name),
    )
  };
}

/// 同上，取其中的类型实参。
macro_rules! type_arguments_of {
  ($name:literal) => {
    If(
      Kind($name, T::ExpressionWithTypeArguments),
      &In(
        $name,
        T::ExpressionWithTypeArguments,
        &EXPRESSION_TYPE_ARGUMENTS,
      ),
      &Null,
    )
  };
}

/// 对象模式中的 Property。
pub(super) static TARGET_PROPERTY: Value = property!(Target("value"));

/// `{ … }` 函数体：unos 只存语句列表，`{` 在参数列表与返回类型之后。
const FUNCTION_BODY: Value = node! {
  BlockStatement [
    Pos::Find(&["return_type", "parameters", "type_parameters", "name"], '{'),
    Pos::End
  ] { body: Statements("body") }
};

const CLASS_BODY: Value = node! {
  ClassBody [
    Pos::Find(&["implements", "super_class", "type_parameters", "name", "decorators"], '{'),
    Pos::End
  ] { body }
};

/// AnnotatedBinding 中的类型注解；计算属性名的 `]` 与 `?`、`!` 在 `:` 之前。
const BINDING_ANNOTATION: Value = annotation!("ty" after ["binding"]);
/// ExpressionWithTypeArguments 的类型实参。
const EXPRESSION_TYPE_ARGUMENTS: Value = type_arguments!(after["expression"]);
/// 没有函数体的声明、重载与 `abstract` 方法。
const NO_BODY: Cond = All(&[Ts, Flag("flags", "no_body")]);
const ABSTRACT: Cond = All(&[Ts, Flag("flags", "abstract")]);

/// `a<b>?.()`：类型实参在 `?.` 之前，属于被调用者；`a?.<b>()` 的属于调用（tsc
/// `tsc/internal/parser/parser.go` `parseCallExpressionRest`）。
const CALLEE_OWNS_TYPE_ARGUMENTS: Cond = All(&[
  True("optional"),
  Of(
    "callee",
    T::ExpressionWithTypeArguments,
    &At(&Pos::Skip(&Pos::EndOf("expression")), "<"),
  ),
]);

/// 声明带 `declare`，或只声明类型。
const EXPORTS_TYPE: Cond = Any(&[
  True("type_only"),
  Kind("declaration", T::InterfaceDeclaration),
  Kind("declaration", T::TypeAliasDeclaration),
  Of("declaration", T::VariableDeclaration, &True("declare")),
  Of(
    "declaration",
    T::FunctionDeclaration,
    &Flag("flags", "declare"),
  ),
  Of(
    "declaration",
    T::ClassDeclaration,
    &Flag("flags", "declare"),
  ),
  Of("declaration", T::EnumDeclaration, &True("declare")),
  Of("declaration", T::ModuleDeclaration, &True("declare")),
]);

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
  &Pos::Of("declaration", T::ClassDeclaration, &AFTER_DECORATORS),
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
/// `import type` 的 `type` 不是阶段，见 `importKind`。
const PHASE: Value = If(Is("phase", &["evaluation", "type"]), &Null, &Field("phase"));
/// `import { type a }`、`export { type a }` 等的 `importKind` 或 `exportKind`。
const KIND: Value = If(True("type_only"), &Str("type"), &Str("value"));
const ASYNC: Value = Test(Flag("flags", "async"));
const GENERATOR: Value = Test(Flag("flags", "generator"));
const STATIC: Value = Test(Flag("flags", "static"));
const COMPUTED: Value = Test(Flag("flags", "computed"));
const OVERRIDE: Value = Test(Flag("flags", "override"));

impl Place {
  /// 每种位置，以及它在 `js/estree.mjs` 中的名称。
  #[cfg(test)]
  pub(super) const ALL: [(Self, &'static str); 7] = [
    (Self::JsxName, "JSX_NAME"),
    (Self::QueryName, "QUERY_NAME"),
    (Self::Implements, "IMPLEMENTS"),
    (Self::InterfaceExtends, "INTERFACE_EXTENDS"),
    (Self::HeritageName, "HERITAGE_NAME"),
    (Self::ImportTypeAttribute, "IMPORT_TYPE_ATTRIBUTE"),
    (Self::ModuleAttribute, "MODULE_ATTRIBUTE"),
  ];

  /// 在该位置形状不同的节点；其他种类用 [`Self::other`]。
  pub(super) const fn shapes(self) -> &'static [(T, Value)] {
    match self {
      Self::JsxName => JSX_NAMES,
      Self::QueryName => typescript::QUERY_NAMES,
      Self::Implements => typescript::IMPLEMENTS,
      Self::InterfaceExtends => typescript::INTERFACE_EXTENDS,
      Self::HeritageName => typescript::HERITAGE_NAMES,
      Self::ImportTypeAttribute => typescript::IMPORT_TYPE_ATTRIBUTES,
      Self::ModuleAttribute => typescript::MODULE_ATTRIBUTES,
    }
  }

  /// 未列出的种类的形状；为 `None` 时沿用节点平常的形状。
  pub(super) const fn other(self) -> Option<&'static Value> {
    match self {
      Self::Implements => Some(typescript::OTHER_IMPLEMENTS),
      Self::InterfaceExtends => Some(typescript::OTHER_INTERFACE_EXTENDS),
      _ => None,
    }
  }
}

/// 标签名中的节点。unos 沿用表达式的节点，ESTree 用 JSX 自己的。
const JSX_NAMES: &[(T, Value)] = &[
  (
    T::Identifier,
    node! { JSXIdentifier { name: Field("text") } },
  ),
  (
    T::StaticMemberExpression,
    node! {
      JSXMemberExpression {
        object: As(Place::JsxName, "object"), property: As(Place::JsxName, "property"),
      }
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
    If(
      NO_BODY,
      &function!(TSDeclareFunction, Null),
      &function!(FunctionDeclaration, FUNCTION_BODY),
    ),
  ),
  (
    T::Identifier,
    node! {
      Identifier {
        name: Field("text"); decorators: Empty, optional: Bool(false), typeAnnotation: Null,
      }
    },
  ),
  (
    T::StringLiteral,
    node! { Literal { value: Field("text"), raw: Raw } },
  ),
  (
    T::VariableDeclaration,
    node! { VariableDeclaration { kind, declarations; declare } },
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
      VariableDeclarator {
        id: Binding("binding"), init: Field("initializer");
        definite: Test(Of("binding", T::AnnotatedBinding, &Flag("flags", "definite"))),
      }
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
    node! {
      CallExpression {
        callee: If(
          CALLEE_OWNS_TYPE_ARGUMENTS, &Field("callee"), &without_type_arguments!("callee")
        ),
        arguments, optional;
        typeArguments: If(CALLEE_OWNS_TYPE_ARGUMENTS, &Null, &type_arguments_of!("callee")),
      }
    },
  ),
  (
    T::ExpressionStatement,
    // 指令的 `directive` 是字符串，由所在的语句列表写出。
    node! { ExpressionStatement { expression; directive: Null } },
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
  (
    T::CatchClause,
    node! { CatchClause { param: Binding("param"), body } },
  ),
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
    If(
      NO_BODY,
      &function!(TSEmptyBodyFunctionExpression, Null),
      &function!(FunctionExpression, FUNCTION_BODY),
    ),
  ),
  (
    T::ArrowFunctionExpression,
    node! {
      ArrowFunctionExpression {
        id: Null, generator: Bool(false), async: ASYNC, params: Binding("parameters"),
        // 函数体才有指令，普通语句块没有。
        body: If(
          Kind("body", T::BlockStatement),
          &In(
            "body", T::BlockStatement, &node! { BlockStatement { body: Statements("body") } }
          ),
          &Field("body"),
        ),
        expression: If(Kind("body", T::BlockStatement), &Bool(false), &Bool(true));
        typeParameters: Field("type_parameters"),
        returnType: annotation!("return_type" after ["parameters", "type_parameters"]),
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
    node! {
      ArrayPattern {
        elements: Target("elements");
        decorators: Empty, optional: Bool(false), typeAnnotation: Null,
      }
    },
  ),
  (
    T::ObjectPattern,
    node! {
      ObjectPattern {
        properties: Target("properties");
        decorators: Empty, optional: Bool(false), typeAnnotation: Null,
      }
    },
  ),
  (
    T::AssignmentPattern,
    node! {
      AssignmentPattern {
        // 参数的默认值与解构赋值共用这种节点。
        left: If(Ts, &Binding("left"), &Target("left")), right;
        decorators: Empty, optional: Bool(false), typeAnnotation: Null,
      }
    },
  ),
  (
    T::RestElement,
    // `...a: T` 的类型注解属于 RestElement。
    node! {
      RestElement {
        argument: If(
          Kind("argument", T::AnnotatedBinding),
          &In("argument", T::AnnotatedBinding, &Field("binding")),
          &Target("argument"),
        );
        decorators: Empty, optional: Bool(false),
        typeAnnotation: If(
          Kind("argument", T::AnnotatedBinding),
          &In("argument", T::AnnotatedBinding, &BINDING_ANNOTATION),
          &Null,
        ),
        value: Null,
      }
    },
  ),
  (T::ThisExpression, node! { ThisExpression {} }),
  (
    T::NewExpression,
    node! {
      NewExpression {
        callee: without_type_arguments!("callee"), arguments;
        typeArguments: type_arguments_of!("callee"),
      }
    },
  ),
  (
    T::NewTarget,
    node! {
      MetaProperty {
        meta: identifier!("new" [Pos::Start, Pos::Plus(&Pos::Start, 3)]),
        property: identifier!("target" [Pos::Plus(&Pos::End, -6), Pos::End]),
      }
    },
  ),
  (T::AwaitExpression, node! { AwaitExpression { argument } }),
  (
    T::YieldExpression,
    node! { YieldExpression { delegate, argument } },
  ),
  (T::ClassDeclaration, class!(ClassDeclaration[CLASS_START])),
  (T::ClassExpression, class!(ClassExpression[Pos::Start])),
  (
    T::MethodDefinition,
    If(
      ABSTRACT,
      &method!(TSAbstractMethodDefinition),
      &method!(MethodDefinition),
    ),
  ),
  (
    T::PropertyDefinition,
    If(
      Flag("flags", "accessor"),
      &If(
        ABSTRACT,
        &class_field!(TSAbstractAccessorProperty),
        &class_field!(AccessorProperty),
      ),
      &If(
        ABSTRACT,
        &class_field!(TSAbstractPropertyDefinition),
        &class_field!(PropertyDefinition),
      ),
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
      // TypeScript-ESTree 的范围包括两端的 `` ` ``、`${` 与 `}`，ESTree 的不包括。
      TemplateElement [
        Pos::If(Ts, &Pos::Plus(&Pos::Start, -1), &Pos::Start),
        Pos::If(
          Ts,
          &Pos::If(At(&Pos::End, "`"), &Pos::Plus(&Pos::End, 1), &Pos::Plus(&Pos::End, 2)),
          &Pos::End
        )
      ] {
        value: Object(fields! { raw, cooked }), tail: Test(At(&Pos::End, "`")),
      }
    },
  ),
  (
    T::TaggedTemplateExpression,
    node! {
      TaggedTemplateExpression {
        tag: without_type_arguments!("tag"), quasi; typeArguments: type_arguments_of!("tag"),
      }
    },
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
  (
    T::ChainExpression,
    // `a?.b<c>`：tsc 在类型实参处结束可选链，类型实参在 ChainExpression 之外。
    If(
      Kind("expression", T::ExpressionWithTypeArguments),
      &In(
        "expression",
        T::ExpressionWithTypeArguments,
        &node! {
          TSInstantiationExpression {
            expression: node! {
              ChainExpression [Pos::Start, Pos::EndOf("expression")] { expression }
            },
            typeArguments: EXPRESSION_TYPE_ARGUMENTS,
          }
        },
      ),
      &node! { ChainExpression { expression } },
    ),
  ),
  (
    T::ImportExpression,
    node! { ImportExpression { source, options, phase: PHASE } },
  ),
  (
    T::ImportMeta,
    node! {
      MetaProperty {
        meta: identifier!("import" [Pos::Start, Pos::Plus(&Pos::Start, 6)]),
        property: identifier!("meta" [Pos::Plus(&Pos::End, -4), Pos::End]),
      }
    },
  ),
  (
    T::ImportDeclaration,
    node! {
      ImportDeclaration {
        specifiers, source, attributes: ATTRIBUTES, phase: PHASE;
        importKind: If(Is("phase", &["type"]), &Str("type"), &Str("value")),
      }
    },
  ),
  (
    T::ImportSpecifier,
    node! {
      ImportSpecifier {
        imported: If(Same("imported", "local"), &Copy("imported"), &Field("imported")),
        local;
        importKind: KIND,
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
        declaration, specifiers, source, attributes: ATTRIBUTES;
        exportKind: If(EXPORTS_TYPE, &Str("type"), &Str("value")),
      }
    },
  ),
  (
    T::ExportDefaultDeclaration,
    node! {
      ExportDefaultDeclaration [EXPORT_START, Pos::End] {
        declaration; exportKind: Str("value"),
      }
    },
  ),
  (
    T::ExportAllDeclaration,
    node! {
      ExportAllDeclaration { exported, source, attributes: ATTRIBUTES; exportKind: KIND }
    },
  ),
  (
    T::ExportSpecifier,
    node! {
      ExportSpecifier {
        local,
        exported: If(Same("local", "exported"), &Copy("exported"), &Field("exported"));
        exportKind: KIND,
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
  (
    T::JsxOpeningElement,
    node! {
      JSXOpeningElement {
        name: As(Place::JsxName, "name"), attributes, selfClosing: Field("self_closing");
        typeArguments: type_arguments!(
          after ["name"], Pos::Plus(&Pos::Find(&["type_arguments"], '>'), 1)
        ),
      }
    },
  ),
  (
    T::JsxClosingElement,
    node! { JSXClosingElement { name: As(Place::JsxName, "name") } },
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

/// 尚未映射的节点。新增节点暂时不输出时列在这里。
#[cfg(test)]
pub(super) const PENDING: &[T] = &[];

/// 每种节点恰好在两张映射表或 [`PENDING`] 中出现一次：新增节点时必须选择其一。
#[cfg(test)]
#[test]
fn every_node_is_mapped_or_pending() {
  let mapped = SHAPES.iter().chain(TYPESCRIPT).map(|&(tag, _)| tag);
  let mut listed: Vec<u32> = mapped
    .chain(PENDING.iter().copied())
    .map(|tag| tag as u32)
    .collect();
  listed.sort_unstable();
  let all: Vec<u32> = T::ALL.iter().map(|&tag| tag as u32).collect();
  assert_eq!(listed, all);
}
