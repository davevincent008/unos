//! class 声明与 class 表达式（ES2026 §15.7 Class Definitions）。
//!
//! 对应 TypeScript main（核对时为 `a2287367`）`tsc/internal/parser/parser.go` 的
//! `parseClassDeclarationOrExpression`、`parseClassElement`、`tryParseConstructorDeclaration` 与
//! `parsePropertyOrMethodDeclaration`。
//!
//! class 的所有部分都是严格模式代码（ES2026 §11.2.2），包括类名与 `extends` 子句，因此整个
//! class 在 [`Context::STRICT`] 中解析。class 之前的装饰器由调用方先行解析，见
//! `expression/decorator.rs`。
//!
//! JavaScript 按 §15.7.1 报告全部早期错误。TypeScript 只报告 tsc 的语法类诊断：重复的
//! constructor（TS2392）、getter/setter/generator 形式的 constructor（TS1341、TS1360）与名为
//! `prototype` 的 static 成员（TS2699）都来自 checker 的普通诊断，TypeScript 模式接受。

use super::function::MethodShape;
use super::identifier::Contextual;
use super::private_names::PrivateKind;
use super::{
  BodyKind, Context, Failed, NameRole, ParseError, ParseErrorKind, Parser, TokenKind,
  UnsupportedSyntax, is_name_token,
};
use crate::Proposals;
use crate::ast::{
  ClassElementFlags, FunctionFlags, MethodKind, NodeData, NodeId, NodeRange, UnaryOp,
};

/// [`Parser::class`] 解析的形式：类名是否可以省略、是否声明到所在作用域、生成哪种节点。
#[derive(Clone, Copy, PartialEq, Eq)]
enum ClassForm {
  /// 语句列表中的 ClassDeclaration：必须有类名，类名是所在作用域的词法名。
  Declaration,
  /// `export default` 之后的 `ClassDeclaration[+Default]`：类名可以省略，有类名时同样是词法名。
  DefaultExport,
  /// ClassExpression：类名可以省略，只在 class 内绑定。
  Expression,
}

/// 解析一个类体时跨元素保留的状态。
struct ClassBody {
  /// class 有 `extends` 子句：constructor 可以调用 `super(…)`（ES2026 §15.7.1）。
  derived: bool,
  /// 已经遇到 constructor（JavaScript 中至多一个）。
  constructor_seen: bool,
}

/// 一个类元素中方法与字段共有的开头部分。
struct ElementHead {
  /// 元素的起点：首个装饰器、修饰符或名称。
  start: u32,
  /// DecoratorList 节点。
  decorators: Option<NodeId>,
  /// 名称的起点，计算属性名从 `[` 算起。
  key_start: u32,
  key: NodeId,
  flags: ClassElementFlags,
}

impl<const CHECK: bool> Parser<'_, '_, CHECK> {
  /// ClassDeclaration（ES2026 §15.7），当前 token 是 `class`。类名是所在作用域的词法声明
  /// （§8.2.4 LexicallyScopedDeclarations 包含 ClassDeclaration）。`decorators` 是 class 之前的
  /// DecoratorList。
  pub(super) fn class_declaration(&mut self, decorators: Option<NodeId>) -> Result<NodeId, Failed> {
    self.class(ClassForm::Declaration, decorators)
  }

  /// `export default` 之后的 ClassDeclaration（ES2026 §16.2.3 `ClassDeclaration[+Default]`），
  /// 类名可以省略。
  pub(super) fn default_export_class(
    &mut self,
    decorators: Option<NodeId>,
  ) -> Result<NodeId, Failed> {
    self.class(ClassForm::DefaultExport, decorators)
  }

  /// ClassExpression（ES2026 §15.7），当前 token 是 `class`。类名可以省略，只在 class 内绑定。
  pub(super) fn class_expression(&mut self, decorators: Option<NodeId>) -> Result<NodeId, Failed> {
    self.class(ClassForm::Expression, decorators)
  }

  /// `class name? (extends LeftHandSideExpression)? { ClassBody }`。
  ///
  /// 类名是 `BindingIdentifier[?Yield, ?Await]`，按外层的 `[Yield]`、`[Await]` 和严格规则校验：
  /// async 函数中的 `class await {}`、任何位置的 `class let {}` 都是语法错误。整个 class 计一层
  /// 嵌套深度；类体在 `[+In]` 中解析。有装饰器时节点从首个装饰器开始。
  fn class(&mut self, form: ClassForm, decorators: Option<NodeId>) -> Result<NodeId, Failed> {
    self.with_nesting_depth(|parser| {
      let class = parser.expect(TokenKind::Class)?.start;
      let start = match decorators {
        Some(decorators) => parser.ast.span(decorators).start,
        None => class,
      };
      let context = parser
        .state
        .context
        .with(Context::STRICT)
        .without(Context::DISALLOW_IN);
      parser.with_context(context, |parser| {
        let name = parser.class_name(form)?;
        // parser.go 的 `parseClassDeclarationOrExpression` 调用 `parseTypeParameters`。
        if parser.state.current_token.kind == TokenKind::Less && parser.is_ts() {
          return Err(parser.unsupported(UnsupportedSyntax::TypeParameters));
        }
        // ClassHeritage：`extends LeftHandSideExpression`。
        let super_class = if parser.state.current_token.kind == TokenKind::Extends {
          parser.advance()?;
          let super_class = parser.with_nesting_depth(Self::left_hand_side)?;
          // parser.go 的 `parseExpressionWithTypeArguments`：heritage 之后的 `<` 总是开始类型实参。
          if parser.state.current_token.kind == TokenKind::Less && parser.is_ts() {
            return Err(parser.unsupported(UnsupportedSyntax::TypeArguments));
          }
          Some(super_class)
        } else {
          None
        };
        if parser.is_ts() && parser.at_contextual(Contextual::Implements) {
          return Err(parser.unsupported(UnsupportedSyntax::Implements));
        }
        let body = parser.class_body(super_class.is_some())?;
        Ok(parser.finish(
          start,
          match form {
            ClassForm::Declaration | ClassForm::DefaultExport => NodeData::ClassDeclaration {
              decorators,
              name,
              super_class,
              body,
            },
            ClassForm::Expression => NodeData::ClassExpression {
              decorators,
              name,
              super_class,
              body,
            },
          },
        ))
      })
    })
  }

  /// 类名，作为声明时声明为所在作用域的词法名。普通声明必须有类名；表达式与 `export default` 之后
  /// 的声明在 `extends`、`{` 之前省略类名。
  ///
  /// TypeScript：`class implements I {}` 中的 `implements` 开始 implements 子句而不是类名
  /// （parser.go 的 `isImplementsClause`）。
  fn class_name(&mut self, form: ClassForm) -> Result<Option<NodeId>, Failed> {
    let kind = self.state.current_token.kind;
    if self.is_ts()
      && self.at_contextual(Contextual::Implements)
      && is_name_token(self.peek_token()?.kind)
    {
      return Err(self.unsupported(UnsupportedSyntax::Implements));
    }
    if form != ClassForm::Declaration && (!is_name_token(kind) || kind == TokenKind::Extends) {
      return Ok(None);
    }
    let name = self.identifier(NameRole::Binding)?;
    if form != ClassForm::Expression {
      self.state.scope_rules = true;
      self.declare(name, true);
    }
    Ok(Some(name))
  }

  /// `{ ClassElement* }`，返回元素列表。`;` 元素（ES2026 §15.7 `ClassElement : ;`）不进入 AST。
  fn class_body(&mut self, derived: bool) -> Result<NodeRange, Failed> {
    self.expect(TokenKind::LBrace)?;
    let top = self.scratch.list.len();
    let mut body = ClassBody {
      derived,
      constructor_seen: false,
    };
    let private_scope = self.enter_private_scope();
    loop {
      match self.state.current_token.kind {
        TokenKind::RBrace => break,
        TokenKind::Semi => self.advance()?,
        TokenKind::Eof => {
          return Err(self.error(ParseErrorKind::UnexpectedToken {
            expected: TokenKind::RBrace,
            found: TokenKind::Eof,
          }));
        }
        _ => {
          let element = self.class_element(&mut body)?;
          self.scratch.list.push(element);
        }
      }
    }
    self.expect(TokenKind::RBrace)?;
    self.exit_private_scope(private_scope)?;
    Ok(self.flush_list(top))
  }

  /// ClassElement（ES2026 §15.7）：可选的装饰器与 `static`，再是方法（含 `get`、`set`、`async`、`*` 前缀）
  /// 或字段。
  ///
  /// `static`、`get`、`set`、`async` 之后能开始成员名时才是修饰符，否则就是成员名：
  /// `static() {}`、`get = 1`、`async;` 分别是方法和字段。`async` 与成员名之间不能换行
  /// （§15.8 AsyncMethod 的 [no LineTerminator here]），其余没有这个限制。含转义的拼写不是修饰符。
  ///
  /// 提案 decorators 的 `accessor` 见 [`Self::accessor_modifier`]：它之后只能是字段名，`static`、
  /// `get`、`async` 等在那里都是名称。
  fn class_element(&mut self, body: &mut ClassBody) -> Result<NodeId, Failed> {
    let start = self.state.current_token.span.start;
    let decorators = if self.state.current_token.kind == TokenKind::At {
      Some(self.decorators()?)
    } else {
      None
    };
    let mut element_flags = ClassElementFlags::NONE;
    let mut accessor = self.allows(Proposals::DECORATORS) && self.accessor_modifier()?;
    if !accessor && self.at_contextual(Contextual::Static) {
      let next = self.peek_token()?;
      if next.kind == TokenKind::LBrace {
        if let Some(decorators) = decorators {
          return Err(self.decorator_not_allowed(decorators));
        }
        return self.class_static_block(start);
      }
      if Self::starts_property_name(next.kind) || next.kind == TokenKind::Star {
        self.advance()?;
        element_flags = element_flags.with(ClassElementFlags::STATIC);
        accessor = self.allows(Proposals::DECORATORS) && self.accessor_modifier()?;
      }
    }
    if accessor {
      element_flags = element_flags.with(ClassElementFlags::ACCESSOR);
      self.check_ts_accessor_order(start)?;
    }
    let mut function_flags = FunctionFlags::NONE;
    let mut shape = None;
    match self.state.current_token.kind {
      TokenKind::Star => {
        self.advance()?;
        function_flags = FunctionFlags::GENERATOR;
        shape = Some(MethodShape::Method);
      }
      TokenKind::Ident if !accessor => {
        let word = self.state.current_token.contextual;
        if matches!(word, Contextual::Get | Contextual::Set | Contextual::Async) {
          let next = self.peek_token()?;
          let modifier = match word {
            Contextual::Async => {
              !next.line_break_before
                && (Self::starts_property_name(next.kind) || next.kind == TokenKind::Star)
            }
            _ => Self::starts_property_name(next.kind),
          };
          if modifier {
            self.advance()?;
            shape = Some(match word {
              Contextual::Get => MethodShape::Getter,
              Contextual::Set => MethodShape::Setter,
              _ => {
                function_flags = FunctionFlags::ASYNC;
                if self.state.current_token.kind == TokenKind::Star {
                  self.advance()?;
                  function_flags = function_flags.with(FunctionFlags::GENERATOR);
                }
                MethodShape::Method
              }
            });
          }
        }
      }
      // TypeScript 的索引签名 `[key: T]: U`（parser.go 的 `isIndexSignature`，先于计算属性名判断）。
      TokenKind::LBracket if self.is_ts() && self.at_ts_index_signature()? => {
        // tsc 的 TS1206 与 TS1071：索引签名不能有装饰器，也不能有 `accessor`。
        return Err(if let Some(decorators) = decorators {
          self.decorator_not_allowed(decorators)
        } else if accessor {
          self.invalid_accessor(start)
        } else {
          self.unsupported(UnsupportedSyntax::ClassMember(TokenKind::LBracket))
        });
      }
      _ => {}
    }
    // ClassElementName：PropertyName 或 PrivateIdentifier（ES2026 §15.7）。
    let key_start = self.state.current_token.span.start;
    let private = self.state.current_token.kind == TokenKind::PrivateName;
    let (key, computed) = if private {
      (self.private_identifier()?, false)
    } else {
      self.property_key()?
    };
    if computed {
      element_flags = element_flags.with(ClassElementFlags::COMPUTED);
    }
    // `accessor` 只能用于字段（提案的 FieldDefinition；tsc 的 TS1275）。tsc 还拒绝
    // `accessor x?`（grammarchecks.go `checkGrammarProperty` 的 TS1276）。
    if accessor
      && match self.state.current_token.kind {
        TokenKind::LParen => true,
        TokenKind::Less | TokenKind::Question => self.is_ts(),
        _ => false,
      }
    {
      return Err(self.invalid_accessor(start));
    }
    // TypeScript 的可选方法 `m?()`（parser.go 的 `parsePropertyOrMethodDeclaration`）。可选字段 `x?`
    // 与确定赋值断言 `x!` 由 `class_field` 处理。
    if self.state.current_token.kind == TokenKind::Question
      && self.is_ts()
      && matches!(shape, None | Some(MethodShape::Method))
      && matches!(self.peek_token()?.kind, TokenKind::LParen | TokenKind::Less)
    {
      return Err(self.unsupported(UnsupportedSyntax::ClassMember(TokenKind::Question)));
    }
    let shape = match shape {
      None
        if self.state.current_token.kind == TokenKind::LParen
          || (self.state.current_token.kind == TokenKind::Less && self.is_ts()) =>
      {
        Some(MethodShape::Method)
      }
      shape => shape,
    };
    if private {
      let kind = match shape {
        None => PrivateKind::Field,
        Some(MethodShape::Method) => PrivateKind::Method,
        Some(MethodShape::Getter) => PrivateKind::Getter,
        Some(MethodShape::Setter) => PrivateKind::Setter,
      };
      self.declare_private(key, kind, element_flags.is_static())?;
    }
    match shape {
      Some(shape) => self.class_method(
        ElementHead {
          start,
          decorators,
          key_start,
          key,
          flags: element_flags,
        },
        function_flags,
        shape,
        body,
      ),
      None => self.class_field(ElementHead {
        start,
        decorators,
        key_start,
        key,
        flags: element_flags,
      }),
    }
  }

  /// ClassStaticBlock `static { ClassStaticBlockStatementList }`（ES2026 §15.7），当前 token 是
  /// `static`，其后是 `{`。
  ///
  /// 块体是 `StatementList[~Yield, +Await, ~Return]`，按函数求值（§15.7.11）：有自己的 var 与
  /// 词法作用域，标签与不带标签的 `break`、`continue` 不跨越它，`return` 不合法；`this`、
  /// `new.target` 与 `super.x` 可以出现。§15.7.1 的早期错误：ContainsAwait（见
  /// [`Context::STATIC_BLOCK`]）、ContainsArguments（JavaScript，见 [`Context::NO_ARGUMENTS`]）、
  /// Contains SuperCall（[`Context::SUPER_CALL`] 清除），以及作用域查重。
  ///
  /// TypeScript：parser.go 的 `parseClassStaticBlockBody` 同样在 `[~Yield, +Await]` 中解析；
  /// `await`、`for await`、`return` 由 grammarchecks.go 与 checker.go 的语法类诊断拒绝（TS18037、
  /// TS18038、TS18041），`arguments` 与 `super()` 是 checker 的普通诊断，接受。
  fn class_static_block(&mut self, start: u32) -> Result<NodeId, Failed> {
    self.advance()?;
    self.expect(TokenKind::LBrace)?;
    let mut context = self
      .state
      .context
      .only(Context::STRICT.with(Context::MODULE))
      .with(Context::AWAIT)
      .with(Context::STATIC_BLOCK)
      .with(Context::NEW_TARGET)
      .with(Context::SUPER_PROPERTY);
    if !self.is_ts() {
      context = context.with(Context::NO_ARGUMENTS);
    }
    // 与函数边界相同：外层的标签不可见，外层箭头参数的 `await`、`yield` 记录与块体无关。
    let label_base = std::mem::replace(&mut self.state.label_base, self.scratch.labels.len());
    let marks = self.take_parameter_marks();
    let body = self.with_context(context, |parser| {
      let top = parser.scratch.list.len();
      let scope = parser.enter_scope();
      parser.statement_list(BodyKind::StaticBlock)?;
      parser.exit_function_scope(scope)?;
      parser.expect(TokenKind::RBrace)?;
      Ok(parser.flush_list(top))
    });
    self.state.label_base = label_base;
    self.restore_parameter_marks(marks);
    let body = body?;
    Ok(self.finish(start, NodeData::StaticBlock { body }))
  }

  /// MethodDefinition，当前 token 是 `(`（TypeScript 中也可能是类型参数的 `<`）。
  ///
  /// 名为 `constructor`（非计算属性名，Identifier 或 StringLiteral 的 StringValue）的非 static
  /// 普通方法是 constructor（ES2026 §15.7.1 ConstructorMethod）：
  ///
  /// - JavaScript：getter、setter、generator 或 async 形式（SpecialMethod）是语法错误，constructor
  ///   至多一个。static 方法名为 `prototype` 是语法错误。
  /// - TypeScript：`constructor` 前没有 `get`、`set`、`*` 时是 ConstructorDeclaration
  ///   （`tryParseConstructorDeclaration`），带 `static`、`async` 修饰符由 grammarchecks.go 的
  ///   `checkGrammarModifiers` 报 TS1089；其余检查都来自 checker 的普通诊断，接受。
  fn class_method(
    &mut self,
    head: ElementHead,
    function_flags: FunctionFlags,
    shape: MethodShape,
    body: &mut ClassBody,
  ) -> Result<NodeId, Failed> {
    let ElementHead {
      start,
      decorators,
      key,
      flags: element_flags,
      ..
    } = head;
    let is_static = element_flags.is_static();
    let literal_name = !element_flags.is_computed();
    let mut kind = match shape {
      MethodShape::Method => MethodKind::Method,
      MethodShape::Getter => MethodKind::Get,
      MethodShape::Setter => MethodKind::Set,
    };
    if literal_name && self.property_name_is(key, "constructor") {
      if self.is_ts() {
        if shape == MethodShape::Method && !function_flags.is_generator() {
          if is_static || function_flags.is_async() {
            return Err(self.error_at(key, ParseErrorKind::InvalidConstructor));
          }
          kind = MethodKind::Constructor;
        }
      } else if !is_static {
        if shape != MethodShape::Method || !function_flags.is_plain() {
          return Err(self.error_at(key, ParseErrorKind::InvalidConstructor));
        }
        if body.constructor_seen {
          return Err(self.error_at(key, ParseErrorKind::DuplicateConstructor));
        }
        body.constructor_seen = true;
        kind = MethodKind::Constructor;
      }
    }
    if is_static && literal_name && !self.is_ts() && self.property_name_is(key, "prototype") {
      return Err(self.error_at(key, ParseErrorKind::StaticPrototype));
    }
    // 提案 decorators 的 Method Decorators 早期错误；tsc 的 TS1206。
    if kind == MethodKind::Constructor
      && let Some(decorators) = decorators
    {
      return Err(self.decorator_not_allowed(decorators));
    }
    let super_call = kind == MethodKind::Constructor && body.derived;
    let value = self.method_function(function_flags, shape, true, super_call)?;
    if kind == MethodKind::Constructor
      && let NodeData::FunctionExpression {
        parameters, flags, ..
      } = self.ast.data(value)
    {
      self.check_no_type_parameters(parameters, flags)?;
    }
    if kind == MethodKind::Constructor
      && let Some(ty) = self
        .ast
        .function_signature(value)
        .and_then(|signature| signature.return_type)
    {
      return Err(self.error_at(ty, ParseErrorKind::ReturnTypeNotAllowed));
    }
    Ok(self.finish(
      start,
      NodeData::MethodDefinition {
        decorators,
        key,
        value,
        kind,
        flags: element_flags,
      },
    ))
  }

  /// FieldDefinition `key Initializer? ;`（ES2026 §15.7）。字段以 `;`、`}` 或换行结束，同一行的
  /// 其他 token 是语法错误（Test262 `fields-asi-same-line-*`）。
  ///
  /// 字段名不能是 `constructor`，static 字段名也不能是 `prototype`（§15.7.1）。TypeScript 中
  /// 字符串 `"constructor"` 字段由 grammarchecks.go 的 `checkGrammarProperty` 报 TS18006，标识符
  /// `constructor` 总是开始 ConstructorDeclaration、缺少 `(` 是解析错误；static `prototype` 字段的
  /// TS2699 来自 checker，接受。
  fn class_field(&mut self, head: ElementHead) -> Result<NodeId, Failed> {
    let ElementHead {
      start,
      decorators,
      key_start,
      key,
      flags: element_flags,
    } = head;
    if !element_flags.is_computed() {
      if self.property_name_is(key, "constructor") {
        return Err(self.error_at(key, ParseErrorKind::ClassFieldNamedConstructor));
      }
      if element_flags.is_static() && !self.is_ts() && self.property_name_is(key, "prototype") {
        return Err(self.error_at(key, ParseErrorKind::StaticPrototype));
      }
    }
    let key = if self.is_ts() {
      if element_flags.is_computed() && !self.is_static_field_name(key) {
        return Err(self.fail(ParseError {
          offset: key_start,
          kind: ParseErrorKind::DynamicClassFieldName,
        }));
      }
      self.annotated_field_name(key_start, key, element_flags.is_static())?
    } else {
      key
    };
    let value = if self.state.current_token.kind == TokenKind::Equal {
      self.advance()?;
      Some(self.class_field_initializer()?)
    } else {
      None
    };
    self.statement_semicolon()?;
    Ok(self.finish(
      start,
      NodeData::PropertyDefinition {
        decorators,
        key,
        value,
        flags: element_flags,
      },
    ))
  }

  /// TypeScript 类字段的计算属性名 `[key]` 是否为允许的形式：字符串或数字字面量（数字可以带
  /// `+`、`-`，见 ast/utilities.go `IsDynamicName`），或名称与 `a.b.c`（`IsEntityNameExpression`）。后者的
  /// 类型不合适时 tsc 也不报语法类错误（grammarchecks.go `checkGrammarForInvalidDynamicName`）。
  #[inline]
  pub(super) fn is_static_field_name(&self, mut key: NodeId) -> bool {
    loop {
      match self.ast.data(key) {
        NodeData::StringLiteral { .. }
        | NodeData::NumberLiteral { .. }
        | NodeData::Identifier { .. } => return true,
        NodeData::UnaryExpression {
          operator: UnaryOp::Plus | UnaryOp::Minus,
          argument,
        } => return matches!(self.ast.data(argument), NodeData::NumberLiteral { .. }),
        NodeData::TemplateLiteral { expressions, .. } => return expressions.len == 0,
        NodeData::ChainExpression { expression } => key = expression,
        NodeData::StaticMemberExpression {
          object, property, ..
        } if matches!(self.ast.data(property), NodeData::Identifier { .. }) => key = object,
        _ => return false,
      }
    }
  }

  /// 字段的初始值 `AssignmentExpression[+In, ?Yield, ?Await]`。
  ///
  /// 初始值按方法求值（ES2026 §15.7.10 ClassFieldDefinitionEvaluation），`new.target` 与 `super.x`
  /// 可以出现，`super(…)` 不能（§15.7.1 Contains SuperCall）；JavaScript 中不能引用 `arguments`
  /// （§15.7.1 ContainsArguments，见 [`Context::NO_ARGUMENTS`]）；
  /// 其中的 AwaitExpression 与 YieldExpression 尚未支持（见 [`Context::CLASS_FIELD`]）。Contains
  /// 不进入类体，初始值与外层箭头函数的参数无关，参数记录在此清空、结束后恢复。
  fn class_field_initializer(&mut self) -> Result<NodeId, Failed> {
    let mut context = self
      .state
      .context
      .without(Context::SUPER_CALL.with(Context::STATIC_BLOCK))
      .with(Context::CLASS_FIELD)
      .with(Context::NEW_TARGET)
      .with(Context::SUPER_PROPERTY);
    if !self.is_ts() {
      context = context.with(Context::NO_ARGUMENTS);
    }
    let marks = self.take_parameter_marks();
    let result = self.with_context(context, Self::assignment_expression);
    self.restore_parameter_marks(marks);
    result
  }

  /// 当前 token 是否为不含转义、拼写为 `word` 的标识符。`declare`、`accessor` 等少见位置
  /// 才识别的词不放进 lexer 的上下文关键字表：词表每多一项，`Lexer::next_into` 的分类
  /// `match` 就要多做比较（Callgrind 实测 4 个词使解析 Ir +7.3M），而这里只在这些位置比较原文。
  pub(super) fn at_unescaped_word(&self, word: &str) -> bool {
    let token = self.state.current_token;
    token.kind == TokenKind::Ident
      && !token.contains_escape
      && self.ast.source_text(token.span) == word
  }

  /// `key` 是否为 StringValue 等于 `word` 的 Identifier 或 StringLiteral（ES2026 §15.7.1 的 PropName；
  /// PrivateIdentifier 的 PropName 为空）。
  fn property_name_is(&self, key: NodeId, word: &str) -> bool {
    match self.ast.data(key) {
      NodeData::Identifier { .. } | NodeData::StringLiteral { .. } => {
        // 含孤立代理项的 WTF-8 字节不会等于任何 UTF-8 文本。
        self.ast.name_or_string_bytes(key) == word.as_bytes()
      }
      _ => false,
    }
  }

  /// 当前 token 是修饰符 `accessor` 时消费它并返回 `true`（提案 decorators 的 FieldDefinition :
  /// `accessor [no LineTerminator here] ClassElementName Initializer?`）。同一行没有成员名时
  /// `accessor` 是成员名。调用方已确认是 TypeScript，或开启 [`Proposals::DECORATORS`] 的
  /// JavaScript。
  ///
  /// TypeScript 的其他成员修饰符（`public`、`private`、`protected`、`readonly`、`abstract`、
  /// `override`、`declare`）尚未支持：同一行紧跟成员名或 `*` 时报错（parser.go 的 `parseModifiers`
  /// 与 `nextTokenIsOnSameLineAndCanFollowModifier`）。
  fn accessor_modifier(&mut self) -> Result<bool, Failed> {
    if self.at_unescaped_word("accessor") {
      let next = self.peek_token()?;
      let modifier = !next.line_break_before && Self::starts_property_name(next.kind);
      if modifier {
        self.advance()?;
      }
      return Ok(modifier);
    }
    let modifier = self.is_ts()
      && (matches!(
        self.state.current_token.contextual,
        Contextual::Public
          | Contextual::Private
          | Contextual::Protected
          | Contextual::Readonly
          | Contextual::Abstract
          | Contextual::Override
      ) || self.at_unescaped_word("declare"));
    if modifier {
      let next = self.peek_token()?;
      if !next.line_break_before
        && (Self::starts_property_name(next.kind) || next.kind == TokenKind::Star)
      {
        return Err(self.unsupported(UnsupportedSyntax::ClassMember(TokenKind::Ident)));
      }
    }
    Ok(false)
  }

  /// TypeScript：`accessor` 之后不能再有 `static`、`get`、`set`（grammarchecks.go
  /// `checkGrammarModifiers` 的 TS1029、TS1275）。它们与其后的名称之间可以换行；提案中
  /// `accessor static`、换行、`x` 是两个字段。其他修饰符要求后面的名称在同一行，按字段名解析后
  /// 缺少分号，同样报语法错误。
  fn check_ts_accessor_order(&self, start: u32) -> Result<(), Failed> {
    if self.is_ts()
      && matches!(
        self.state.current_token.contextual,
        Contextual::Static | Contextual::Get | Contextual::Set
      )
      && Self::starts_property_name(self.peek_token()?.kind)
    {
      return Err(self.invalid_accessor(start));
    }
    Ok(())
  }

  #[cold]
  fn invalid_accessor(&self, start: u32) -> Failed {
    self.fail(ParseError {
      offset: start,
      kind: ParseErrorKind::InvalidAccessorModifier,
    })
  }

  /// TypeScript：当前的 `[` 是否开始索引签名：其后是名称再接 `:`、`,` 或 `?`（parser.go 的
  /// `isUnambiguouslyIndexSignature`）。
  fn at_ts_index_signature(&self) -> Result<bool, Failed> {
    let mut lexer = self.lexer.clone();
    let name = lexer.next().map_err(|error| self.fail(error))?;
    if !is_name_token(name.kind) {
      return Ok(name.kind == TokenKind::DotDotDot);
    }
    Ok(matches!(
      lexer.next().map_err(|error| self.fail(error))?.kind,
      TokenKind::Colon | TokenKind::Comma | TokenKind::Question
    ))
  }
}
