mod angle_brackets;
mod annotations;
mod arena;
mod asi;
mod assignments;
mod attached_comments;
mod await_expression;
mod booleans;
mod class_members_ts;
mod classes;
mod collected_comments;
mod comments;
mod commonjs;
mod composite_types;
mod control_flow;
mod debug_tree;
mod declaration_files;
mod decorators;
mod destructuring;
mod diagnostics;
mod early_error_recovery;
mod early_errors;
mod edit;
mod estree;
mod expressions;
mod for_statement;
mod function_signature;
mod functions;
mod generators;
mod identifiers;
mod import_expression;
mod js_wire;
mod jsx;
mod labels;
mod legacy_octal;
mod lexical_declarations;
mod literals;
mod member_recovery;
mod members_and_calls;
mod mode_isolation;
mod module_declarations;
mod nested_functions;
mod new_and_this;
mod non_null_assertion;
mod nulls;
mod numbers;
mod optional_chaining;
mod phase_imports;
mod positions;
mod private_names;
mod programs;
mod proposals;
mod recovery;
mod regexp;
mod regexp_pattern;
mod relational_and_shift;
mod semantic;
mod statements;
mod static_blocks;
mod strict_directive;
mod strings;
mod super_expression;
mod switch;
mod templates;
mod tokens;
mod traverse;
mod try_statement;
mod ts_declarations;
mod ts_diagnostics;
mod ts_nodes;
mod type_assertions;
mod type_members;
mod type_parameters;
mod types;
mod typescript;
mod unary;
mod using_declarations;
mod wire;
mod with_statement;

use crate::ast::{Ast, NodeData, NodeId, VariableKind};
use crate::semantic::{BindingResolution, Name, Semantic, SymbolKind};
use crate::{Language, ParseError, ParseErrorKind, ParseOptions, parse_with_options};
use bumpalo::Bump;

fn parse_js<'src, 'arena>(
  source: &'src str,
  arena: &'arena Bump,
) -> Result<Ast<'src, 'arena>, ParseError> {
  let options = ParseOptions {
    language: Language::JavaScript,
    ..ParseOptions::default()
  };
  parse_with_options(source, arena, options)
}

/// 名称解析到的绑定，以来源与代表节点表示，便于断言。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Binding {
  Declaration(NodeId),
  ImplicitArguments(NodeId),
  HoistedFunction(NodeId),
  Unresolved,
  DynamicWith,
}

fn binding(model: &Semantic, name: &Name) -> Binding {
  match name.resolution {
    BindingResolution::Symbol(id) => {
      let symbol = model.symbol(id).expect("symbol belongs to this model");
      match symbol.kind {
        SymbolKind::Declaration => Binding::Declaration(symbol.node),
        SymbolKind::ImplicitArguments => Binding::ImplicitArguments(symbol.node),
        SymbolKind::HoistedFunction => Binding::HoistedFunction(symbol.node),
      }
    }
    BindingResolution::Unresolved => Binding::Unresolved,
    BindingResolution::DynamicWith => Binding::DynamicWith,
  }
}

/// 解析 `source` 必须失败，且诊断涉及的名称（[`ParseError::name`]）是 `name`。
#[track_caller]
fn assert_error_name(source: &str, options: ParseOptions, name: &str) {
  let arena = Bump::new();
  let Err(error) = parse_with_options(source, &arena, options) else {
    panic!("expected an error for {source:?}");
  };
  assert_eq!(
    error.name(source).as_deref(),
    Some(name),
    "{source:?}: {error:?}"
  );
}

/// 早期错误表：每行是源码、诊断所在处的子串（取第一次出现）与诊断种类，按 JavaScript 非严格
/// Script 解析，诊断必须是语法错误。`accepted` 中的源码是去掉触发条件后的对照，必须被接受。
#[track_caller]
fn assert_javascript_early_errors(cases: &[(&str, &str, ParseErrorKind)], accepted: &[&str]) {
  let options = ParseOptions {
    language: Language::JavaScript,
    ..ParseOptions::default()
  };
  assert_early_errors_with(options, cases, accepted);
}

/// 同 [`assert_javascript_early_errors`]，按给定的选项解析。
#[track_caller]
fn assert_early_errors_with(
  options: ParseOptions,
  cases: &[(&str, &str, ParseErrorKind)],
  accepted: &[&str],
) {
  for &(source, needle, kind) in cases {
    let arena = Bump::new();
    let Err(error) = parse_with_options(source, &arena, options) else {
      panic!("accepted {source:?}");
    };
    let offset = source
      .find(needle)
      .unwrap_or_else(|| panic!("{needle:?} not in {source:?}"));
    assert_eq!(
      (error.offset as usize, error.kind),
      (offset, kind),
      "{source:?}"
    );
    assert!(error.kind.is_syntax_error(), "{source:?}: {error}");
  }
  for source in accepted {
    let arena = Bump::new();
    parse_with_options(source, &arena, options)
      .unwrap_or_else(|error| panic!("{source:?}: {error}"));
  }
}

fn only_var_declarator(ast: &Ast<'_, '_>, statement: NodeId) -> (NodeId, Option<NodeId>) {
  let NodeData::VariableDeclaration {
    kind: VariableKind::Var,
    declarations,
    ..
  } = ast.data(statement)
  else {
    panic!("expected a var declaration");
  };
  let [declarator] = ast.children(declarations) else {
    panic!("expected exactly one variable declarator");
  };
  let NodeData::VariableDeclarator {
    binding,
    initializer,
  } = ast.data(*declarator)
  else {
    panic!("expected a variable declarator");
  };
  (binding, initializer)
}
