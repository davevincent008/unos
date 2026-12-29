//! 只在 TypeScript 中出现的节点，以及随所在位置变化的形状。
//!
//! 形状与位置依据 TypeScript-ESTree 的 `convert.ts`，写法见上级模块。它有而这里没有的字段都已弃用，
//! 只是新字段的别名：`TSEnumDeclaration.members`、`TSImportType.argument`、
//! `TSMappedType.typeParameter`，以及 import、export 声明的 `assertions`。

use super::super::shape::{
  Cond::{Any, Flag, Has, Is, Kind, Text, True},
  Field, Node, Patch, Place, Pos,
  Value::{self, *},
};
use super::{BINDING_ANNOTATION, DECORATORS, EXPRESSION_TYPE_ARGUMENTS, KIND};
use crate::wire::WireTag as T;

const DECLARE: Value = Field("declare");
const COMPUTED: Value = Test(Flag("modifiers", "computed"));
const OPTIONAL: Value = Test(Flag("modifiers", "optional"));
const READONLY: Value = Test(Flag("modifiers", "readonly"));
const STATIC: Value = Test(Flag("modifiers", "static"));

/// 函数类型与各种签名。`$after` 是名称，`$mark` 是返回类型之前的符号。
macro_rules! signature {
  ($ty:ident, [$($after:literal)?], $mark:literal { $($fields:tt)* }) => {
    node! {
      $ty {
        typeParameters: Field("type_parameters"),
        params: Binding("parameters"),
        returnType: annotation!(
          "return_type" after ["parameters", "type_parameters" $(, $after)?], $mark
        ),
        $($fields)*
      }
    }
  };
}

/// 变量、参数等绑定中的节点，见 [`Value::Binding`]。
pub(in crate::estree) const BINDINGS: &[(T, Value)] = &[
  // 参数 `this`。
  (
    T::ThisExpression,
    identifier!("this" [Pos::Start, Pos::End]),
  ),
  (
    T::AnnotatedBinding,
    Merge(
      "binding",
      Patch {
        start: Pos::Start,
        end: Pos::End,
        fields: fields! {
          optional: Test(Flag("flags", "optional")), typeAnnotation: BINDING_ANNOTATION,
        },
      },
    ),
  ),
  (
    T::ModifiedParameter,
    If(
      Any(&[
        Flag("modifiers", "public"),
        Flag("modifiers", "protected"),
        Flag("modifiers", "private"),
        Flag("modifiers", "readonly"),
        Flag("modifiers", "override"),
      ]),
      &node! {
        TSParameterProperty {
          accessibility: accessibility!("modifiers"), decorators: DECORATORS,
          override: Test(Flag("modifiers", "override")), parameter: Binding("parameter"),
          readonly: READONLY, static: Bool(false),
        }
      },
      // 只有装饰器：除剩余参数外，范围不含装饰器。
      &Merge(
        "parameter",
        Patch {
          start: Pos::If(
            Kind("parameter", T::RestElement),
            &Pos::Start,
            &Pos::StartOf("parameter"),
          ),
          end: Pos::End,
          fields: fields! { decorators: DECORATORS },
        },
      ),
    ),
  ),
];

/// `typeof` 的名称：最左的 `this` 是 `ThisExpression`。
pub(super) const QUERY_NAMES: &[(T, Value)] = &[
  (
    T::QualifiedName,
    node! { TSQualifiedName { left: As(Place::QueryName, "left"), right } },
  ),
  (
    T::Identifier,
    If(
      Text("text", "this"),
      &node! { ThisExpression {} },
      &node! {
        Identifier {
          name: Field("text"), decorators: Empty, optional: Bool(false), typeAnnotation: Null,
        }
      },
    ),
  ),
];

/// `implements` 与接口 `extends` 的一项是表达式：名称是 `Identifier` 或 `MemberExpression`，而不是类型引用
/// 中的 `TSQualifiedName`。
pub(super) const HERITAGE_NAMES: &[(T, Value)] = &[(
  T::QualifiedName,
  node! {
    MemberExpression {
      object: As(Place::HeritageName, "left"), property: Field("right"),
      computed: Bool(false), optional: Bool(false),
    }
  },
)];

macro_rules! heritage {
  ($ty:ident) => {
    &[
      (
        T::TypeReference,
        node! {
          $ty {
            expression: As(Place::HeritageName, "name"),
            typeArguments: type_arguments!(after ["name"]),
          }
        },
      ),
      (
        T::ExpressionWithTypeArguments,
        node! { $ty { expression, typeArguments: EXPRESSION_TYPE_ARGUMENTS } },
      ),
    ]
  };
}

/// 名称之外的表达式，例如 `implements f()`：语法允许，checker 报普通诊断 TS2500。
macro_rules! other_heritage {
  ($ty:ident) => {
    &node! { $ty { expression: Itself, typeArguments: Null } }
  };
}

pub(super) const IMPLEMENTS: &[(T, Value)] = heritage!(TSClassImplements);
pub(super) const INTERFACE_EXTENDS: &[(T, Value)] = heritage!(TSInterfaceHeritage);
pub(super) const OTHER_IMPLEMENTS: &Value = other_heritage!(TSClassImplements);
pub(super) const OTHER_INTERFACE_EXTENDS: &Value = other_heritage!(TSInterfaceHeritage);

pub(super) const IMPORT_TYPE_ATTRIBUTES: &[(T, Value)] = &[(
  T::ImportAttribute,
  node! {
    Property {
      kind: Str("init"), key, value, method: Bool(false), shorthand: Bool(false),
      computed: Bool(false), optional: Bool(false),
    }
  },
)];

/// unos 把 `with` 之后的部分存成对象类型，成员是类型为字符串字面量的 PropertySignature。
pub(super) const MODULE_ATTRIBUTES: &[(T, Value)] = &[(
  T::PropertySignature,
  node! {
    ImportAttribute [Pos::Start, Pos::EndOf("ty")] {
      key, value: In("ty", T::LiteralType, &Field("literal")),
    }
  },
)];

/// 关键字类型的 `symbol()` 与 ESTree 类型。
pub(in crate::estree) const KEYWORD_TYPES: &[(&str, &str)] = &[
  ("string", "TSStringKeyword"),
  ("number", "TSNumberKeyword"),
  ("boolean", "TSBooleanKeyword"),
  ("any", "TSAnyKeyword"),
  ("unknown", "TSUnknownKeyword"),
  ("bigint", "TSBigIntKeyword"),
  ("symbol", "TSSymbolKeyword"),
  ("undefined", "TSUndefinedKeyword"),
  ("never", "TSNeverKeyword"),
  ("object", "TSObjectKeyword"),
  ("void", "TSVoidKeyword"),
  ("intrinsic", "TSIntrinsicKeyword"),
];

/// 名称是字符串的模块声明，没有体时 ESTree 也没有 `body`。`attributes` 是 TypeScript-ESTree 的字段，
/// Oxc 的快照没有。
macro_rules! string_module {
  ($($body:tt)*) => {
    node! {
      TSModuleDeclaration {
        id: Field("name"), $($body)* kind: Field("keyword"), declare: DECLARE,
        global: Bool(false),
        attributes: If(
          Has("attributes"),
          &In("attributes", T::TypeLiteral, &As(Place::ModuleAttribute, "members")),
          &Empty,
        ),
      }
    }
  };
}

macro_rules! tuple_member {
  ($start:expr) => {
    node! {
      TSNamedTupleMember [$start, Pos::End] {
        label: Field("name"), elementType: Field("ty"), optional,
      }
    }
  };
}

macro_rules! import_type {
  ($start:expr) => {
    node! {
      TSImportType [$start, Pos::End] {
        source: If(
          Kind("argument", T::LiteralType),
          &In("argument", T::LiteralType, &Field("literal")),
          &Field("argument"),
        ),
        options: If(Has("attributes"), &IMPORT_TYPE_OPTIONS, &Null),
        qualifier,
        typeArguments: type_arguments!(after ["qualifier", "attributes", "argument"]),
      }
    }
  };
}

/// `{ with: { … } }`：unos 只存从 `with` 到内层 `}` 的 WithClause。
const IMPORT_TYPE_OPTIONS: Value = node! {
  ObjectExpression [
    Pos::Find(&["argument"], '{'),
    Pos::Plus(&Pos::Find(&["attributes"], '}'), 1)
  ] {
    properties: Single(&In("attributes", T::WithClause, &node! {
      Property {
        kind: Str("init"),
        key: identifier!("with" [Pos::Start, Pos::Plus(&Pos::Start, 4)]),
        value: node! {
          ObjectExpression [Pos::Find(&[], '{'), Pos::End] {
            properties: As(Place::ImportTypeAttribute, "attributes"),
          }
        },
        method: Bool(false), shorthand: Bool(false), computed: Bool(false),
        optional: Bool(false),
      }
    })),
  }
};

/// 映射类型的 `?` 或 `readonly`：没有时为 `$none`，`?` 是 `true`，`+?`、`-?` 是符号。
macro_rules! mapped_modifier {
  ($name:literal, $none:expr) => {
    If(
      Is($name, &["none"]),
      &$none,
      &If(Is($name, &["present"]), &Bool(true), &Field($name)),
    )
  };
}

pub(in crate::estree) static TYPESCRIPT: &[(T, Value)] = &[
  (
    T::InterfaceDeclaration,
    node! {
      TSInterfaceDeclaration {
        id: Field("name"),
        typeParameters: Field("type_parameters"),
        extends: If(
          Has("extends"),
          &In("extends", T::HeritageClause, &As(Place::InterfaceExtends, "types")),
          &Empty,
        ),
        body: node! {
          TSInterfaceBody [
            Pos::Find(&["extends", "type_parameters", "name"], '{'), Pos::End
          ] { body: Field("members") }
        },
        declare,
      }
    },
  ),
  (
    T::PropertySignature,
    node! {
      TSPropertySignature {
        computed: COMPUTED, optional: OPTIONAL, readonly: READONLY, key,
        typeAnnotation: annotation!("ty" after ["key"]), accessibility: Null, static: Bool(false),
      }
    },
  ),
  (T::KeywordType, Keyword("kind")),
  (
    T::NonNullExpression,
    node! { TSNonNullExpression { expression } },
  ),
  (
    T::TypeReference,
    node! {
      TSTypeReference {
        typeName: Field("name"), typeArguments: type_arguments!(after ["name"]),
      }
    },
  ),
  (T::QualifiedName, node! { TSQualifiedName { left, right } }),
  (T::ThisType, node! { TSThisType {} }),
  (
    T::LiteralType,
    If(
      Kind("literal", T::NullLiteral),
      &node! { TSNullKeyword {} },
      &node! { TSLiteralType { literal } },
    ),
  ),
  (
    T::ArrayType,
    node! { TSArrayType { elementType: Field("element") } },
  ),
  (
    T::TupleType,
    node! { TSTupleType { elementTypes: Field("elements") } },
  ),
  (
    T::NamedTupleMember,
    If(
      True("rest"),
      &node! { TSRestType { typeAnnotation: tuple_member!(Pos::StartOf("name")) } },
      &tuple_member!(Pos::Start),
    ),
  ),
  (
    T::OptionalType,
    node! { TSOptionalType { typeAnnotation: Field("ty") } },
  ),
  (
    T::RestType,
    node! { TSRestType { typeAnnotation: Field("ty") } },
  ),
  (T::UnionType, node! { TSUnionType { types } }),
  (T::IntersectionType, node! { TSIntersectionType { types } }),
  (
    T::ParenthesizedType,
    node! { TSParenthesizedType { typeAnnotation: Field("ty") } },
  ),
  (T::AnnotatedBinding, Unused),
  (
    T::TypeAliasDeclaration,
    node! {
      TSTypeAliasDeclaration {
        id: Field("name"), typeParameters: Field("type_parameters"), typeAnnotation: Field("ty"),
        declare,
      }
    },
  ),
  (
    T::EnumDeclaration,
    node! {
      TSEnumDeclaration {
        id: Field("name"),
        body: node! { TSEnumBody [Pos::Find(&["name"], '{'), Pos::End] { members } },
        const: Field("is_const"),
        declare,
      }
    },
  ),
  (
    T::EnumMember,
    node! { TSEnumMember { id: Field("name"), initializer, computed } },
  ),
  (
    T::ModuleDeclaration,
    If(
      Kind("name", T::StringLiteral),
      &If(Has("body"), &string_module!(body,), &string_module!()),
      &node! {
        TSModuleDeclaration {
          id: ModuleName, body: ModuleBody, kind: Field("keyword"), declare,
          global: Test(Is("keyword", &["global"])),
        }
      },
    ),
  ),
  (
    T::ModuleBlock,
    node! { TSModuleBlock { body: Statements("body") } },
  ),
  (
    T::TypeParameterList,
    node! { TSTypeParameterDeclaration { params: Field("parameters") } },
  ),
  (
    T::TypeParameter,
    node! {
      TSTypeParameter {
        name, constraint, default, in: Test(Flag("flags", "in")), out: Test(Flag("flags", "out")),
        const: Test(Flag("flags", "const")),
      }
    },
  ),
  (
    T::ImportEqualsDeclaration,
    node! {
      TSImportEqualsDeclaration {
        id: Field("name"), moduleReference: Field("reference"), importKind: KIND,
      }
    },
  ),
  (
    T::ExternalModuleReference,
    node! { TSExternalModuleReference { expression: Field("source") } },
  ),
  (
    T::ExportAssignment,
    node! { TSExportAssignment { expression } },
  ),
  (
    T::MethodSignature,
    signature!(TSMethodSignature, ["key"], ':' {
      key, computed: COMPUTED, optional: OPTIONAL, kind, readonly: Bool(false),
      accessibility: Null, static: Bool(false),
    }),
  ),
  (
    T::CallSignature,
    signature!(TSCallSignatureDeclaration, [], ':' {}),
  ),
  (
    T::ConstructSignature,
    signature!(TSConstructSignatureDeclaration, [], ':' {}),
  ),
  (
    T::IndexSignature,
    node! {
      TSIndexSignature {
        parameters: Single(&Binding("parameter")),
        typeAnnotation: annotation!("ty" after ["parameter"]), readonly: READONLY, static: STATIC,
        accessibility: accessibility!("modifiers"),
      }
    },
  ),
  (T::TypeLiteral, node! { TSTypeLiteral { members } }),
  (T::HeritageClause, Unused),
  (T::FunctionType, signature!(TSFunctionType, [], '=' {})),
  (
    T::ConstructorType,
    signature!(TSConstructorType, [], '=' { abstract: Field("is_abstract") }),
  ),
  (
    T::TypeOperator,
    node! { TSTypeOperator { operator, typeAnnotation: Field("ty") } },
  ),
  (
    T::InferType,
    node! { TSInferType { typeParameter: Field("type_parameter") } },
  ),
  (
    T::IndexedAccessType,
    node! { TSIndexedAccessType { objectType: Field("object"), indexType: Field("index") } },
  ),
  (
    T::ConditionalType,
    node! {
      TSConditionalType {
        checkType: Field("check"), extendsType: Field("extends"), trueType: Field("true_type"),
        falseType: Field("false_type"),
      }
    },
  ),
  (
    T::MappedType,
    node! {
      TSMappedType {
        key: In("type_parameter", T::TypeParameter, &Field("name")),
        constraint: In("type_parameter", T::TypeParameter, &Field("constraint")),
        nameType: Field("name_type"), typeAnnotation: Field("ty"),
        optional: mapped_modifier!("optional", Bool(false)),
        readonly: mapped_modifier!("readonly", Null),
      }
    },
  ),
  (
    T::TypeQuery,
    node! {
      TSTypeQuery {
        exprName: As(Place::QueryName, "name"), typeArguments: type_arguments!(after ["name"]),
      }
    },
  ),
  (
    T::ImportType,
    If(
      True("is_typeof"),
      // `typeof import("m")<T>` 的类型实参属于 `TSImportType`。
      &node! {
        TSTypeQuery {
          exprName: import_type!(Pos::Skip(&Pos::Plus(&Pos::Start, 6))), typeArguments: Null,
        }
      },
      &import_type!(Pos::Start),
    ),
  ),
  (
    T::TemplateLiteralType,
    node! { TSTemplateLiteralType { quasis, types } },
  ),
  (
    T::TypePredicate,
    node! {
      TSTypePredicate {
        parameterName: Field("name"), asserts,
        // 范围同类型，不含 `is`。
        typeAnnotation: If(
          Has("ty"),
          &node! {
            TSTypeAnnotation [Pos::StartOf("ty"), Pos::EndOf("ty")] {
              typeAnnotation: Field("ty")
            }
          },
          &Null,
        ),
      }
    },
  ),
  (
    T::ExpressionWithTypeArguments,
    node! {
      TSInstantiationExpression { expression, typeArguments: EXPRESSION_TYPE_ARGUMENTS }
    },
  ),
  (T::ModifiedParameter, Unused),
  (
    T::AsExpression,
    node! { TSAsExpression { expression, typeAnnotation: Field("ty") } },
  ),
  (
    T::SatisfiesExpression,
    node! { TSSatisfiesExpression { expression, typeAnnotation: Field("ty") } },
  ),
  (
    T::TypeAssertion,
    node! { TSTypeAssertion { expression, typeAnnotation: Field("ty") } },
  ),
  (
    T::NamespaceExportDeclaration,
    node! { TSNamespaceExportDeclaration { id: Field("name") } },
  ),
];
