use super::model::{Access, Builder, ScopeKind, Semantic};
use crate::ast::{
  AssignmentOp, Ast, FunctionFlags, ModuleKeyword, NodeData, NodeId, NodeRange, VariableKind,
};
use crate::ast_children::ChildSink;
use crate::parser::scope::{Declarations, ScopeMark};
use crate::{ParseError, ParseOptions, SourceType, syntax::Parsed};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Role {
  /// 引用及其读写方式。解构赋值模式把它传给其中的目标。
  Use(Access),
  /// `write` 表示声明带初始值，或位于 for-in/of 头部。
  Var {
    write: bool,
  },
  /// Script 顶层、函数体与 `static {}` 块中的函数声明：与 `Var` 一样是 var 名，但名为
  /// `arguments` 时函数不再有隐式的 arguments 对象。
  Function,
  /// `write` 同 `Var`。函数、class 与 import 等声明自身就确定了值，不算写入。
  Lexical {
    write: bool,
  },
  /// 块、`case` 子句或 catch 块中的函数声明，见 `Walk::function_role`。`annex_b` 表示它是
  /// 非严格代码中的普通函数，适用 Annex B.3.2。
  BlockFunction {
    annex_b: bool,
  },
  Parameter,
  CatchName,
  LocalName,
  Type,
}

impl Role {
  /// 普通引用。
  const READ: Self = Self::Use(Access::Read);
  /// 没有初始值的词法声明，以及自身确定值的声明。
  const LEXICAL: Self = Self::Lexical { write: false };

  /// 这处出现对 [`super::Name::resolution`] 所指绑定的读写。
  #[inline]
  pub(super) fn access(self) -> Access {
    match self {
      Self::Use(access) => access,
      Self::Var { write: true } | Self::Lexical { write: true } => Access::Write,
      _ => Access::None,
    }
  }
}

#[derive(Clone, Copy)]
enum Body {
  Statements(NodeRange),
  Arrow(NodeId),
}

impl Body {
  fn of(ast: &Ast<'_, '_>, function: NodeId) -> Self {
    match ast.data(function) {
      NodeData::FunctionDeclaration { body, .. } | NodeData::FunctionExpression { body, .. } => {
        Self::Statements(body)
      }
      NodeData::ArrowFunctionExpression { body, .. } => Self::Arrow(body),
      other => unreachable!("expected a function, got {other:?}"),
    }
  }
}

enum Event {
  Node(NodeId, Role),
  /// 非空的列表。存范围而不是切片，事件因此从 24 字节缩到 12 字节。
  List(NodeRange, Role),
  Enter(NodeId, ScopeKind),
  /// 函数节点的函数体，出栈时用 [`Body::of`] 从节点取得。
  Body(NodeId),
  /// 带装饰器的 class，装饰器已在外层作用域中访问。
  Class(NodeId),
  Exit,
}

const _: () = assert!(size_of::<Event>() == 12);

struct Frame {
  kind: ScopeKind,
  mark: ScopeMark,
  catch_name: Option<NodeId>,
  /// 作用域中的代码是否为严格模式代码，用于 Annex B.3.2 的块级函数：重名放宽与 var 绑定。
  strict: bool,
}

/// 把子节点以同一名称角色压入工作栈，见 `Walk::children`。
struct Push<'a> {
  todo: &'a mut Vec<Event>,
  role: Role,
}

impl ChildSink for Push<'_> {
  #[inline(always)]
  fn node(&mut self, id: NodeId) {
    self.todo.push(Event::Node(id, self.role));
  }
  #[inline(always)]
  fn list(&mut self, range: NodeRange) {
    if range.len != 0 {
      self.todo.push(Event::List(range, self.role));
    }
  }
}

struct Walk<'tree, 'src, 'arena, const CHECK: bool, const MODEL: bool> {
  ast: &'tree Ast<'src, 'arena>,
  options: ParseOptions,
  /// 整个文件都是严格模式代码：Module 与 TypeScript。
  always_strict: bool,
  /// 见 `SemanticFacts::heritage_expressions`。
  heritage_expressions: bool,
  todo: Vec<Event>,
  scopes: Vec<Frame>,
  declarations: Declarations,
  model: Builder<'tree>,
}

pub(super) fn run<const CHECK: bool, const MODEL: bool>(
  parsed: &Parsed<'_, '_>,
) -> Result<Semantic, ParseError> {
  let ast = parsed.ast();
  let mut walk = Walk::<CHECK, MODEL> {
    ast,
    options: parsed.options,
    always_strict: parsed.options.source_type == SourceType::Module
      || parsed.options.language.is_typescript(),
    heritage_expressions: super::has_heritage_expressions(parsed),
    todo: vec![Event::Node(ast.root(), Role::READ)],
    scopes: Vec::new(),
    declarations: Declarations::default(),
    model: if MODEL {
      Builder::new(ast.node_count())
    } else {
      Builder::default()
    },
  };
  while let Some(event) = walk.todo.pop() {
    match event {
      Event::Node(id, role) => walk.visit(id, role),
      Event::List(NodeRange { start, len }, role) => {
        if len > 1 {
          let rest = NodeRange {
            start: start + 1,
            len: len - 1,
          };
          walk.todo.push(Event::List(rest, role));
        }
        walk.visit(ast.child(start), role);
      }
      Event::Enter(id, kind) => walk.enter(id, kind, None, walk.strict()),
      Event::Body(id) => {
        walk.enter(id, ScopeKind::FunctionBody, None, walk.strict());
        walk.todo.push(Event::Exit);
        match Body::of(ast, id) {
          Body::Statements(range) => walk.list(range, Role::READ),
          Body::Arrow(body) => match ast.data(body) {
            NodeData::BlockStatement { body } => walk.list(body, Role::READ),
            _ => walk.node(body),
          },
        }
      }
      Event::Class(id) => walk.class(id),
      Event::Exit => walk.exit()?,
    }
  }
  Ok(if MODEL {
    walk.model.finish(ast)
  } else {
    Semantic::default()
  })
}

impl<'tree, const CHECK: bool, const MODEL: bool> Walk<'tree, '_, '_, CHECK, MODEL> {
  fn node(&mut self, id: NodeId) {
    self.todo.push(Event::Node(id, Role::READ));
  }
  fn optional(&mut self, id: Option<NodeId>) {
    if let Some(id) = id {
      self.node(id);
    }
  }
  fn list(&mut self, r: NodeRange, role: Role) {
    if r.len != 0 {
      self.todo.push(Event::List(r, role));
    }
  }
  /// 按源码顺序访问 `data` 的全部直接子节点，名称角色都是 `role`。子节点由节点清单生成的
  /// `NodeData::children_rev` 逆序给出，压栈后按源码顺序出栈；只用于子节点中没有非引用名称
  /// （属性名、标签、导出名等）、也不建立作用域的节点。
  fn children(&mut self, data: NodeData, role: Role) {
    #[cfg(debug_assertions)]
    let start = self.todo.len();
    data.children_rev(&mut Push {
      todo: &mut self.todo,
      role,
    });
    // 字段声明顺序须是源码顺序：入栈的子节点起点应不增。
    #[cfg(debug_assertions)]
    {
      let first = |event: &Event| match *event {
        Event::Node(id, _) => self.ast.span(id).start,
        Event::List(range, _) => self.ast.span(self.ast.child(range.start)).start,
        _ => unreachable!("only children are pushed here"),
      };
      assert!(
        self.todo[start..]
          .windows(2)
          .all(|pair| first(&pair[0]) >= first(&pair[1])),
        "{data:?} 的字段声明顺序不是源码顺序，不能用生成的子节点遍历"
      );
    }
  }
  /// 当前作用域是否为严格模式代码。
  fn strict(&self) -> bool {
    self.scopes.last().is_some_and(|frame| frame.strict)
  }
  /// `statements` 的序言指令中是否有严格模式指令（ES2026 §11.2.1）：开头连续的、只含一个
  /// 字符串字面量的表达式语句中，有一条的原文恰好是 `"use strict"` 或 `'use strict'`。
  /// parser 已拒绝非简单参数函数体中的这种指令，这里不再区分。
  fn has_use_strict(&self, statements: NodeRange) -> bool {
    self
      .ast
      .children(statements)
      .iter()
      .map_while(|&statement| match self.ast.data(statement) {
        NodeData::ExpressionStatement { expression }
          if matches!(self.ast.data(expression), NodeData::StringLiteral { .. }) =>
        {
          Some(expression)
        }
        _ => None,
      })
      .any(|literal| {
        let raw = self.ast.source_text(self.ast.span(literal));
        &raw[1..raw.len() - 1] == "use strict"
      })
  }
  fn enter(&mut self, id: NodeId, kind: ScopeKind, catch_name: Option<NodeId>, strict: bool) {
    // 名称角色取决于所在作用域的种类（见 `function_role`），不论是否检查都记录作用域。
    self.scopes.push(Frame {
      kind,
      mark: self.declarations.enter_scope(),
      catch_name,
      strict,
    });
    if MODEL {
      self.model.enter(id, kind);
    }
  }
  fn exit(&mut self) -> Result<(), ParseError> {
    if MODEL {
      self.model.exit();
    }
    let frame = self.scopes.pop().expect("each scope has an enter event");
    if CHECK {
      match frame.kind {
        // 顶层的导出检查与 parser 共用同一函数，见 `Declarations::exit_module_scope`。
        ScopeKind::Program => {
          let NodeData::Program { statements } = self.ast.data(self.ast.root()) else {
            unreachable!("the root is a Program")
          };
          self.declarations.exit_module_scope(
            self.ast,
            frame.mark,
            self.ast.children(statements),
            self.options.has_module_wrapper(),
          )?
        }
        ScopeKind::Function | ScopeKind::Arrow | ScopeKind::StaticBlock => self
          .declarations
          .exit_function_scope(self.ast, frame.mark)?,
        ScopeKind::Block | ScopeKind::For | ScopeKind::Switch | ScopeKind::Catch => {
          if let Some(param) = frame.catch_name {
            self
              .declarations
              .exit_catch_scope(self.ast, frame.mark, param)?;
          } else {
            self.declarations.exit_block_scope(self.ast, frame.mark)?;
          }
        }
        ScopeKind::FunctionName
        | ScopeKind::Class
        | ScopeKind::FunctionBody
        | ScopeKind::CatchBody
        | ScopeKind::With
        | ScopeKind::Namespace => {}
      }
    }
    Ok(())
  }
  fn name(&mut self, id: NodeId, role: Role) {
    if CHECK {
      match role {
        Role::Lexical { .. } => self.declarations.declare(self.ast, id, true, false),
        Role::BlockFunction { annex_b } => self.declarations.declare(self.ast, id, true, annex_b),
        Role::Var { .. } | Role::Function | Role::Parameter => {
          self.declarations.declare(self.ast, id, false, false)
        }
        _ => {}
      }
    }
    if MODEL {
      self.model.name(id, role, self.ast.identifier_name(id));
    }
  }
  /// 函数声明的名称角色，取决于声明所在的语句列表（与 parser 的 `function_declaration` 一致）：
  /// Script 顶层、函数体与 `static {}` 块中是 var 名，Module 顶层是词法名，块、`case` 子句与
  /// catch 块中是词法名（非严格代码中的普通函数声明适用 Annex B.3.2.4 的重名放宽）。
  fn function_role(&self, flags: FunctionFlags) -> Role {
    match self.scopes.last().map(|frame| frame.kind) {
      Some(ScopeKind::Program) if self.options.source_type == SourceType::Module => Role::LEXICAL,
      Some(
        ScopeKind::Program
        | ScopeKind::FunctionBody
        | ScopeKind::StaticBlock
        | ScopeKind::Namespace,
      ) => Role::Function,
      _ => Role::BlockFunction {
        annex_b: flags.is_plain() && !self.strict(),
      },
    }
  }
  /// 函数的 TypeScript 签名部分（`Ast::function_signature`）只含类型，与其他类型一样不访问。
  fn function(&mut self, id: NodeId, kind: ScopeKind, parameters: NodeRange) {
    let strict = self.strict()
      || match Body::of(self.ast, id) {
        Body::Statements(statements) => self.has_use_strict(statements),
        Body::Arrow(body) => match self.ast.data(body) {
          NodeData::BlockStatement { body } => self.has_use_strict(body),
          _ => false,
        },
      };
    self.enter(id, kind, None, strict);
    self.todo.push(Event::Exit);
    self.todo.push(Event::Body(id));
    self.list(parameters, Role::Parameter);
  }
  /// class 的作用域（ES2026 §15.7.14 ClassDefinitionEvaluation 的 classScope）：类表达式的名称
  /// 在其中绑定，`extends` 子句与类体在其中求值。类声明的名称只记作外层的词法声明。
  fn class(&mut self, id: NodeId) {
    let (local_name, super_class, body) = match self.ast.data(id) {
      NodeData::ClassDeclaration {
        super_class, body, ..
      } => (None, super_class, body),
      NodeData::ClassExpression {
        name,
        super_class,
        body,
        ..
      } => (name, super_class, body),
      other => unreachable!("expected a class, got {other:?}"),
    };
    // class 的所有部分都是严格模式代码（ES2026 §11.2.2）。
    self.enter(id, ScopeKind::Class, None, true);
    if let Some(name) = local_name {
      self.name(name, Role::LocalName);
    }
    self.todo.push(Event::Exit);
    self.list(body, Role::READ);
    if self.heritage_expressions
      && let Some(signature) = self.ast.class_signature(id)
    {
      self.heritage(signature.implements);
    }
    self.optional(super_class);
  }
  /// TypeScript 接口的 `extends` 与 class 的 `implements` 子句：类型引用不含值引用，其余各项是表达式，
  /// 其中的名称按读取访问，函数与 class 照常建立作用域。只在 [`Self::heritage_expressions`] 为真时调用。
  #[cold]
  fn heritage(&mut self, clause: Option<NodeId>) {
    let Some(clause) = clause else { return };
    let NodeData::HeritageClause { types } = self.ast.data(clause) else {
      unreachable!("expected a heritage clause")
    };
    for &element in self.ast.children(types).iter().rev() {
      if !matches!(self.ast.data(element), NodeData::TypeReference { .. }) {
        self.node(element);
      }
    }
  }
  /// class 及其装饰器。class 的装饰器在外层作用域中求值（提案 decorators 的
  /// ClassDefinitionEvaluation 之前先求值 DecoratorListEvaluation），访问完才进入类作用域。
  #[inline]
  fn decorated_class(&mut self, id: NodeId, decorators: Option<NodeId>) {
    match decorators {
      None => self.class(id),
      Some(decorators) => {
        self.todo.push(Event::Class(id));
        self.node(decorators);
      }
    }
  }
  /// `if` 的子句。Annex B.3.3 的函数声明如同独占一个块语句（与 parser 的
  /// `if_clause_function` 一致），为它建立以函数节点为 owner 的块作用域。它只适用于非严格代码；
  /// TypeScript 的函数名属于外层作用域（binder.go `bindBlockScopedDeclaration` 用
  /// `blockScopeContainer`，`if` 不是容器），与循环体中的函数相同。
  fn if_clause(&mut self, clause: NodeId) {
    if !self.always_strict && matches!(self.ast.data(clause), NodeData::FunctionDeclaration { .. })
    {
      self.todo.push(Event::Exit);
      self.node(clause);
      self.todo.push(Event::Enter(clause, ScopeKind::Block));
    } else {
      self.node(clause);
    }
  }
  fn for_scope(&mut self, id: NodeId, init: Option<NodeId>) {
    if init.is_some_and(|n| {
      matches!(
        self.ast.data(n),
        NodeData::VariableDeclaration { kind, .. } if kind != VariableKind::Var
      )
    }) {
      self.enter(id, ScopeKind::For, None, self.strict());
      self.todo.push(Event::Exit);
    }
  }
  // 按语法位置区分名称角色。工作栈逆序入栈，访问顺序与源码一致。
  //
  // 最先访问的子节点不入栈再立即出栈，而是写入 `id` 与 `role` 后直接进入下一轮循环。
  fn visit(&mut self, mut id: NodeId, mut role: Role) {
    use NodeData::*;
    loop {
      let data = self.ast.data(id);
      match data {
        Program { statements } => {
          let strict = self.always_strict || self.has_use_strict(statements);
          self.enter(id, ScopeKind::Program, None, strict);
          if MODEL && self.options.has_module_wrapper() {
            self.model.wrap_program();
          }
          self.todo.push(Event::Exit);
          self.list(statements, Role::READ);
        }
        Identifier { .. } => self.name(id, role),
        FunctionDeclaration {
          name,
          parameters,
          flags,
          ..
        } => {
          if let Some(name) = name {
            self.name(name, self.function_role(flags));
          }
          self.function(id, ScopeKind::Function, parameters);
        }
        FunctionExpression {
          name, parameters, ..
        } => {
          if let Some(name) = name {
            self.enter(id, ScopeKind::FunctionName, None, self.strict());
            self.name(name, Role::LocalName);
            self.todo.push(Event::Exit);
          }
          self.function(id, ScopeKind::Function, parameters);
        }
        ArrowFunctionExpression { parameters, .. } => {
          self.function(id, ScopeKind::Arrow, parameters);
        }
        VariableDeclaration {
          kind, declarations, ..
        } => {
          // for-in/of 以写入角色访问头部，其中的声明没有初始值也会被写入。
          let write = role.access().is_write();
          self.list(
            declarations,
            if kind == VariableKind::Var {
              Role::Var { write }
            } else {
              Role::Lexical { write }
            },
          );
        }
        VariableDeclarator {
          binding,
          initializer,
        } => {
          self.optional(initializer);
          role = match role {
            Role::Var { write } => Role::Var {
              write: write || initializer.is_some(),
            },
            Role::Lexical { write } => Role::Lexical {
              write: write || initializer.is_some(),
            },
            _ => unreachable!("a declarator is visited from its declaration"),
          };
          id = binding;
          continue;
        }
        BlockStatement { body } => {
          self.enter(id, ScopeKind::Block, None, self.strict());
          self.todo.push(Event::Exit);
          self.list(body, Role::READ);
        }
        ForStatement {
          init,
          test,
          update,
          body,
        } => {
          self.for_scope(id, init);
          self.node(body);
          self.optional(update);
          self.optional(test);
          self.optional(init);
        }
        ForInStatement { left, right, body }
        | ForOfStatement {
          left, right, body, ..
        } => {
          self.for_scope(id, Some(left));
          self.node(body);
          self.node(right);
          (id, role) = (left, Role::Use(Access::Write));
          continue;
        }
        SwitchStatement {
          discriminant,
          cases,
        } => {
          self.todo.push(Event::Exit);
          self.list(cases, Role::READ);
          self.todo.push(Event::Enter(id, ScopeKind::Switch));
          (id, role) = (discriminant, Role::READ);
          continue;
        }
        SwitchCase { test, consequent } => {
          self.list(consequent, Role::READ);
          self.optional(test);
        }
        CatchClause {
          param: Some(param),
          body,
        } => {
          let param = self.ast.unannotated(param);
          let simple = matches!(self.ast.data(param), Identifier { .. });
          self.enter(id, ScopeKind::Catch, simple.then_some(param), self.strict());
          self.todo.push(Event::Exit);
          let BlockStatement { body: statements } = self.ast.data(body) else {
            unreachable!("catch body is a block")
          };
          self.todo.push(Event::Exit);
          self.list(statements, Role::READ);
          self.todo.push(Event::Enter(body, ScopeKind::CatchBody));
          self.todo.push(Event::Node(
            param,
            if simple {
              Role::CatchName
            } else {
              Role::LEXICAL
            },
          ));
        }
        WithStatement { object, body } => {
          self.todo.push(Event::Exit);
          self.node(body);
          self.todo.push(Event::Enter(id, ScopeKind::With));
          (id, role) = (object, Role::READ);
          continue;
        }
        ClassDeclaration {
          decorators, name, ..
        } => {
          if let Some(name) = name {
            self.name(name, Role::LEXICAL);
          }
          self.decorated_class(id, decorators);
        }
        ClassExpression { decorators, .. } => self.decorated_class(id, decorators),
        // 计算属性名在类作用域中求值；方法是函数，字段初始值只含表达式。
        // 成员的装饰器在计算属性名之前求值，同样位于类作用域中。
        MethodDefinition {
          decorators,
          key,
          value,
          flags,
          ..
        } => {
          self.node(value);
          if flags.is_computed() {
            self.node(key);
          }
          self.optional(decorators);
        }
        StaticBlock { body } => {
          self.enter(id, ScopeKind::StaticBlock, None, self.strict());
          self.todo.push(Event::Exit);
          self.list(body, Role::READ);
        }
        PropertyDefinition {
          decorators,
          key,
          value,
          flags,
        } => {
          self.optional(value);
          if flags.is_computed() {
            self.node(key);
          }
          self.optional(decorators);
        }
        InterfaceDeclaration { name, extends, .. } => {
          self.name(name, Role::Type);
          if self.heritage_expressions {
            self.heritage(extends);
          }
        }
        TypeAliasDeclaration { name, .. } => self.name(name, Role::Type),
        // 枚举名是值；成员名不是引用，计算名称与初始值中的名称按读取访问。成员之间按名称互相
        // 引用（`B = A`）属于枚举自身的名称空间，这里的单文件模型不解析它们。
        EnumDeclaration { name, members, .. } => {
          self.list(members, Role::READ);
          self.name(name, Role::LEXICAL);
        }
        EnumMember {
          name,
          initializer,
          computed,
        } => {
          self.optional(initializer);
          if computed {
            self.node(name);
          }
        }
        // 命名空间名是值（tsc 中实例化的命名空间才是值，这里不区分）；字符串名称与 `global` 不是
        // 绑定。体在自己的作用域中，点分名称的内层声明也在外层的作用域中。
        ModuleDeclaration {
          name,
          body,
          keyword,
          ..
        } => {
          if keyword != ModuleKeyword::Global && matches!(self.ast.data(name), Identifier { .. }) {
            self.name(name, Role::LEXICAL);
          }
          if let Some(body) = body {
            self.enter(id, ScopeKind::Namespace, None, true);
            self.todo.push(Event::Exit);
            self.node(body);
          }
        }
        ModuleBlock { body } => self.list(body, Role::READ),
        // 导入的绑定是 Module 顶层的词法名；导入名与 import attributes 都不是引用。模块说明符通常是
        // 字符串，TypeScript 中还可以是表达式，其中的名称按读取访问。
        ImportDeclaration {
          specifiers, source, ..
        } => {
          self.node(source);
          self.list(specifiers, Role::READ);
        }
        ImportSpecifier { local, .. }
        | ImportDefaultSpecifier { local }
        | ImportNamespaceSpecifier { local } => self.name(local, Role::LEXICAL),
        // `import a = N.b` 的名称同样是导入的绑定；实体名的首个名称按读取访问（tsc 按值与命名空间
        // 解析它），`.` 之后的名称不是引用；`require(source)` 的 `source` 同模块说明符。
        ImportEqualsDeclaration {
          name, reference, ..
        } => {
          let mut first = reference;
          while let QualifiedName { left, .. } = self.ast.data(first) {
            first = left;
          }
          match self.ast.data(first) {
            Identifier { .. } => self.name(first, Role::READ),
            ExternalModuleReference { source } => self.node(source),
            _ => {}
          }
          self.name(name, Role::LEXICAL);
        }
        ExportAssignment { expression } => self.node(expression),
        // `export as namespace N` 的名称属于全局作用域，不是文件中的绑定或引用。
        NamespaceExportDeclaration { .. } => {}
        // 导出名不是引用；没有 `from` 时 ExportSpecifier 的本地名引用模块中的绑定。
        ExportNamedDeclaration {
          declaration,
          specifiers,
          source,
          ..
        } => {
          if CHECK {
            self.declarations.note_export();
          }
          self.optional(declaration);
          self.optional(source);
          if source.is_none() {
            for &specifier in self.ast.children(specifiers).iter().rev() {
              if let ExportSpecifier { local, .. } = self.ast.data(specifier) {
                self.node(local);
              }
            }
          }
        }
        ExportDefaultDeclaration { declaration } => {
          if CHECK {
            self.declarations.note_export();
          }
          self.node(declaration);
        }
        ExportAllDeclaration { source, .. } => {
          if CHECK {
            self.declarations.note_export();
          }
          self.node(source);
        }
        AssignmentExpression {
          left,
          right,
          operator,
        } => {
          self.node(right);
          let access = if operator == AssignmentOp::Assign {
            Access::Write
          } else {
            Access::ReadWrite
          };
          (id, role) = (left, Role::Use(access));
          continue;
        }
        UpdateExpression { argument, .. } => {
          (id, role) = (argument, Role::Use(Access::ReadWrite));
          continue;
        }
        // 参数属性与参数装饰器：装饰器中的名称按读取访问，参数沿用原来的角色。
        ModifiedParameter {
          decorators,
          parameter,
          ..
        } => {
          if let Some(decorators) = decorators {
            self.todo.push(Event::Node(parameter, role));
            (id, role) = (decorators, Role::READ);
          } else {
            id = parameter;
          }
          continue;
        }
        // 类型实参不含值引用。
        ExpressionWithTypeArguments { expression, .. } => {
          (id, role) = (expression, Role::READ);
          continue;
        }
        // 类型注解不含值引用，绑定沿用所在位置的名称角色。
        AnnotatedBinding { binding, .. } => {
          id = binding;
          continue;
        }
        // 括号、非空断言与类型断言中的名称仍是外层的赋值目标：`(x) = 1`、`x! = 1`、
        // `(x as T) = 1`、`(<T>x) = 1`；类型不含值引用。
        ParenthesizedExpression { expression }
        | NonNullExpression { expression }
        | AsExpression { expression, .. }
        | SatisfiesExpression { expression, .. }
        | TypeAssertion { expression, .. } => {
          id = expression;
          continue;
        }
        // 子节点都按读取访问、也不建立作用域的节点，由节点清单生成字段遍历。
        ExpressionStatement { .. }
        | ChainExpression { .. }
        | ReturnStatement { .. }
        | YieldExpression { .. }
        | UnaryExpression { .. }
        | AwaitExpression { .. }
        | ThrowStatement { .. }
        | SpreadElement { .. }
        | BinaryExpression { .. }
        | ComputedMemberExpression { .. }
        | ImportExpression { .. }
        | CallExpression { .. }
        | NewExpression { .. }
        | ConditionalExpression { .. }
        | WhileStatement { .. }
        | DoWhileStatement { .. }
        | SequenceExpression { .. }
        | TaggedTemplateExpression { .. }
        | TryStatement { .. }
        | CatchClause { param: None, .. }
        | DecoratorList { .. }
        | Decorator { .. } => self.children(data, Role::READ),
        // JSX：开始标签名是 Identifier、ThisExpression 或成员表达式时按读取访问，JsxIdentifier 与命名空间名
        // 不是引用；结束标签名重复开始标签名，不再访问。类型实参不含值引用，属性名也不是引用。
        JsxElement {
          opening, children, ..
        } => {
          self.list(children, Role::READ);
          (id, role) = (opening, Role::READ);
          continue;
        }
        JsxOpeningElement {
          name, attributes, ..
        } => {
          self.list(attributes, Role::READ);
          (id, role) = (name, Role::READ);
          continue;
        }
        JsxAttribute { value, .. } => self.optional(value),
        JsxFragment { .. }
        | JsxSpreadAttribute { .. }
        | JsxExpressionContainer { .. }
        | JsxSpreadChild { .. } => self.children(data, Role::READ),
        // 属性名不是引用。
        StaticMemberExpression { object, .. } => {
          (id, role) = (object, Role::READ);
          continue;
        }
        // 只有替换表达式含引用；quasis 与 expressions 分列，字段顺序也不是源码顺序。
        TemplateLiteral { expressions, .. } => self.list(expressions, Role::READ),
        IfStatement {
          test,
          consequent,
          alternate,
        } => {
          if let Some(alternate) = alternate {
            self.if_clause(alternate);
          }
          self.if_clause(consequent);
          (id, role) = (test, Role::READ);
          continue;
        }
        // 标签不是引用。
        LabeledStatement { body, .. } => {
          (id, role) = (body, Role::READ);
          continue;
        }
        // 数组与对象（含解构模式）把所在位置的名称角色传给元素。
        ArrayExpression { .. }
        | ArrayPattern { .. }
        | ObjectExpression { .. }
        | ObjectPattern { .. }
        | RestElement { .. } => self.children(data, role),
        AssignmentPattern { left, right } => {
          if MODEL && role == Role::Parameter {
            self.model.parameter_expression();
          }
          self.node(right);
          id = left;
          continue;
        }
        // 非计算键不是引用；值沿用所在位置的名称角色。
        Property {
          key,
          value,
          computed,
          ..
        } => {
          if !computed {
            id = value;
            continue;
          }
          if MODEL && role == Role::Parameter {
            self.model.parameter_expression();
          }
          self.todo.push(Event::Node(value, role));
          (id, role) = (key, Role::READ);
          continue;
        }
        // 类型只含类型名称，不是值引用；目前的模型只记录声明的类型名（`Role::Type`），不访问类型内部。
        StringLiteral { .. }
        | TemplateElement { .. }
        | RegExpLiteral { .. }
        | NumberLiteral { .. }
        | BigIntLiteral { .. }
        | BooleanLiteral { .. }
        | NullLiteral
        | ThisExpression
        | Super
        | PrivateIdentifier { .. }
        | NewTarget
        | ImportMeta
        | WithClause { .. }
        | ImportAttribute { .. }
        | ExportSpecifier { .. }
        | ExternalModuleReference { .. }
        | KeywordType { .. }
        | TypeReference { .. }
        | QualifiedName { .. }
        | ThisType
        | LiteralType { .. }
        | ArrayType { .. }
        | TupleType { .. }
        | NamedTupleMember { .. }
        | OptionalType { .. }
        | RestType { .. }
        | UnionType { .. }
        | IntersectionType { .. }
        | ParenthesizedType { .. }
        | TypeParameterList { .. }
        | TypeParameter { .. }
        | PropertySignature { .. }
        | MethodSignature { .. }
        | CallSignature { .. }
        | ConstructSignature { .. }
        | IndexSignature { .. }
        | TypeLiteral { .. }
        | HeritageClause { .. }
        | FunctionType { .. }
        | ConstructorType { .. }
        | TypeOperator { .. }
        | InferType { .. }
        | IndexedAccessType { .. }
        | ConditionalType { .. }
        | MappedType { .. }
        | TypeQuery { .. }
        | ImportType { .. }
        | TemplateLiteralType { .. }
        | TypePredicate { .. }
        | JsxClosingElement { .. }
        | JsxText { .. }
        | JsxIdentifier { .. }
        | JsxNamespacedName { .. }
        | Elision
        | EmptyStatement
        | DebuggerStatement
        | BreakStatement { .. }
        | ContinueStatement { .. } => {}
      }
      return;
    }
  }
}
