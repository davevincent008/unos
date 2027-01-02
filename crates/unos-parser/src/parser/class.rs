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

use super::class_modifiers::{ModifierTarget, Modifiers};
use super::function::MethodShape;
use super::identifier::Contextual;
use super::private_names::PrivateKind;
use super::recovery::{ItemList, Settled};
use super::type_parameters::TypeParameterOwner;
use super::{
  BodyKind, Context, Failed, NameRole, ParseError, ParseErrorKind, Parser, TokenKind, is_name_token,
};
use crate::Proposals;
use crate::ast::{
  ClassElementFlags, ClassFlags, ClassSignature, FunctionFlags, MethodKind, NodeData, NodeId,
  NodeRange, TypeMemberFlags, UnaryOp,
};

/// [`Parser::class`] 解析的形式：类名是否可以省略、是否声明到所在作用域、生成哪种节点。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ClassForm {
  /// 语句列表中的 ClassDeclaration：必须有类名，类名是所在作用域的词法名。
  Declaration,
  /// `export` 之后的 ClassDeclaration，规则同 [`Self::Declaration`]。
  Exported,
  /// `export default` 之后的 `ClassDeclaration[+Default]`：类名可以省略，有类名时同样是词法名。
  DefaultExport,
  /// ClassExpression：类名可以省略，只在 class 内绑定。
  Expression,
}

impl ClassForm {
  fn requires_name(self) -> bool {
    matches!(self, Self::Declaration | Self::Exported)
  }

  fn is_exported(self) -> bool {
    matches!(self, Self::Exported | Self::DefaultExport)
  }
}

/// 解析一个类体时跨元素保留的状态。
struct ClassBody {
  /// class 有 `extends` 子句：constructor 可以调用 `super(…)`（ES2026 §15.7.1）。
  derived: bool,
  /// 已经遇到 constructor（JavaScript 中至多一个）。
  constructor_seen: bool,
  /// TypeScript 的修饰符：`abstract class` 的成员可以是 `abstract`。
  flags: ClassFlags,
  /// 是声明而不是表达式：成员的参数可以有装饰器（TypeScript）。
  is_declaration: bool,
}

/// class 声明之前的 TypeScript 修饰符。
#[derive(Clone, Copy)]
pub(super) struct ClassModifiers {
  /// 声明的起点：首个装饰器或修饰符。
  pub(super) start: u32,
  /// [`ClassFlags::ABSTRACT`] 与 [`ClassFlags::DECLARE`]。
  pub(super) flags: ClassFlags,
}

/// 一个类元素中方法与字段共有的开头部分。
#[derive(Clone, Copy)]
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

impl<const CHECK: bool, const TOKENS: bool> Parser<'_, '_, CHECK, TOKENS> {
  /// ClassDeclaration（ES2026 §15.7），当前 token 是 `class`。类名是所在作用域的词法声明
  /// （§8.2.4 LexicallyScopedDeclarations 包含 ClassDeclaration）。`decorators` 是 class 之前的
  /// DecoratorList。
  pub(super) fn class_declaration(&mut self, decorators: Option<NodeId>) -> Result<NodeId, Failed> {
    self.class(ClassForm::Declaration, decorators, None)
  }

  /// `export` 之后的 ClassDeclaration（ES2026 §16.2.3），当前 token 是 `class`。
  pub(super) fn exported_class(&mut self, decorators: Option<NodeId>) -> Result<NodeId, Failed> {
    self.class(ClassForm::Exported, decorators, None)
  }

  /// `export default` 之后的 ClassDeclaration（ES2026 §16.2.3 `ClassDeclaration[+Default]`），
  /// 类名可以省略。
  pub(super) fn default_export_class(
    &mut self,
    decorators: Option<NodeId>,
  ) -> Result<NodeId, Failed> {
    self.class(ClassForm::DefaultExport, decorators, None)
  }

  /// ClassExpression（ES2026 §15.7），当前 token 是 `class`。类名可以省略，只在 class 内绑定。
  pub(super) fn class_expression(&mut self, decorators: Option<NodeId>) -> Result<NodeId, Failed> {
    self.class(ClassForm::Expression, decorators, None)
  }

  /// 带 `abstract`、`declare` 修饰符的 TypeScript class 声明，修饰符已消费，当前 token 是 `class`。
  /// `declare class` 由调用方进入 ambient 上下文，`export declare class` 的 await 上下文也由它决定。
  pub(super) fn modified_class(
    &mut self,
    decorators: Option<NodeId>,
    modifiers: ClassModifiers,
    form: ClassForm,
  ) -> Result<NodeId, Failed> {
    self.class(form, decorators, Some(modifiers))
  }

  /// `class name? (extends LeftHandSideExpression)? { ClassBody }`。
  ///
  /// 类名是 `BindingIdentifier[?Yield, ?Await]`，按外层的 `[Yield]`、`[Await]` 和严格规则校验：
  /// async 函数中的 `class await {}`、任何位置的 `class let {}` 都是语法错误。整个 class 计一层
  /// 嵌套深度；类体在 `[+In]` 中解析。有装饰器或 `modifiers` 时节点从首个装饰器或修饰符开始。
  ///
  /// TypeScript 另有类型参数、`extends` 之后的类型实参与 `implements` 子句。
  fn class(
    &mut self,
    form: ClassForm,
    decorators: Option<NodeId>,
    modifiers: Option<ClassModifiers>,
  ) -> Result<NodeId, Failed> {
    self.with_nesting_depth(|parser| {
      let class = parser.expect(TokenKind::Class)?.start;
      let start = match (modifiers, decorators) {
        (Some(modifiers), _) => modifiers.start,
        (None, Some(decorators)) => parser.ast.span(decorators).start,
        (None, None) => class,
      };
      let modifiers = modifiers.map_or(ClassFlags::NONE, |modifiers| modifiers.flags);
      let context = parser
        .state
        .context
        .with(Context::STRICT)
        .without(Context::DISALLOW_IN);
      parser.with_context(context, |parser| {
        if modifiers.contains(ClassFlags::DECLARE) {
          // 名称与类型参数不在 await 上下文中，其余部分见 `Parser::declare_context`。
          parser.state.context = context.without(Context::AWAIT);
        }
        let name = parser.class_name(form)?;
        // parser.go 的 `parseClassDeclarationOrExpression` 调用 `parseTypeParameters`。
        let mut signature = ClassSignature::default();
        if parser.is_ts() {
          signature.type_parameters = parser.optional_type_parameters(TypeParameterOwner::Class)?;
        }
        // tsc 的 `parseClassDeclarationOrExpression` 从这里起总在 await 上下文中解析模块顶层的
        // `export class`，不论是否重新解析所在的语句。JavaScript 的 export 只能出现在 `[+Await]` 中。
        parser.state.context = if form.is_exported() && !context.contains(Context::NAMESPACE) {
          context.with(Context::AWAIT)
        } else {
          context
        };
        // ClassHeritage：`extends LeftHandSideExpression`。
        let super_class = if parser.state.current_token.kind == TokenKind::Extends {
          parser.advance()?;
          let super_class = parser.with_nesting_depth(Self::left_hand_side)?;
          Some(if parser.is_ts() {
            parser.super_class_rest(super_class)?
          } else {
            super_class
          })
        } else {
          None
        };
        if parser.is_ts() && parser.state.current_token.kind != TokenKind::LBrace {
          signature.implements = parser.implements_clause(super_class.is_some())?;
        }
        let (body, flags) = parser.class_body(
          ClassBody {
            derived: super_class.is_some(),
            constructor_seen: false,
            flags: modifiers,
            is_declaration: form != ClassForm::Expression,
          },
          signature,
        )?;
        let flags = flags.with(modifiers);
        Ok(parser.finish(
          start,
          match form {
            ClassForm::Declaration | ClassForm::Exported | ClassForm::DefaultExport => {
              NodeData::ClassDeclaration {
                decorators,
                name,
                super_class,
                body,
                flags,
              }
            }
            ClassForm::Expression => NodeData::ClassExpression {
              decorators,
              name,
              super_class,
              body,
              flags,
            },
          },
        ))
      })
    })
  }

  /// TypeScript：`extends` 的表达式 `super_class` 之后的类型实参（parser.go
  /// `parseExpressionWithTypeArguments`）。class 只能有一个基类，`,` 报 TS1174。
  ///
  /// `extends mixin<T>(B)` 与后接模板的 `extends f<T>` 中表达式试探得到的类型实参属于调用或模板，已在
  /// `super_class` 中；类型实参之后不能接续表达式（如 `extends B<T> {`）时，试探回退到 `<`，
  /// 这里再按类型实参解析。
  fn super_class_rest(&mut self, super_class: NodeId) -> Result<NodeId, Failed> {
    let result = self.heritage_expression_rest(super_class)?;
    // AST 没有位置存放其余的基类，带恢复时丢弃
    while self.state.current_token.kind == TokenKind::Comma {
      self.report_here(ParseErrorKind::InvalidClassHeritage)?;
      self.advance()?;
      self.discard(|parser| {
        let expression = parser.with_nesting_depth(Self::left_hand_side)?;
        parser.heritage_expression_rest(expression)
      })?;
    }
    Ok(result)
  }

  /// TypeScript：`extends` 子句之后、类体之前的 `implements` 子句。parser.go
  /// `parseHeritageClauses` 接受任意多个子句，grammarchecks.go
  /// `checkGrammarClassDeclarationHeritageClauses` 拒绝重复的子句（TS1172、TS1175）与写在
  /// `implements` 之后的 `extends`（TS1173）。
  fn implements_clause(&mut self, derived: bool) -> Result<Option<NodeId>, Failed> {
    let implements = if self.at_contextual(Contextual::Implements) {
      Some(self.heritage_clause()?)
    } else {
      None
    };
    loop {
      let token = self.state.current_token;
      if token.contextual != Contextual::Implements
        && !(token.kind == TokenKind::Extends && (derived || implements.is_some()))
      {
        return Ok(implements);
      }
      self.report_here(ParseErrorKind::InvalidClassHeritage)?;
      self.discard(Self::heritage_clause)?;
    }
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
      // 声明没有类名时是 checker.go `checkClassDeclaration` 的 TS1211。
      return if form.requires_name() {
        Err(self.error(ParseErrorKind::UnexpectedToken {
          expected: TokenKind::Ident,
          found: self.state.current_token.kind,
        }))
      } else {
        Ok(None)
      };
    }
    if !form.requires_name() && (!is_name_token(kind) || kind == TokenKind::Extends) {
      return Ok(None);
    }
    let name = self.identifier(NameRole::Binding)?;
    if form != ClassForm::Expression {
      self.state.facts.scope_rules = true;
      self.declare(name, true);
    }
    Ok(Some(name))
  }

  /// `{ ClassElement* }`，返回元素列表。`;` 元素（ES2026 §15.7 `ClassElement : ;`）不进入 AST。
  /// TypeScript 的签名部分 `signature` 存放在元素列表之前，同时返回它的标志位。
  fn class_body(
    &mut self,
    mut body: ClassBody,
    signature: ClassSignature,
  ) -> Result<(NodeRange, ClassFlags), Failed> {
    self.expect(TokenKind::LBrace)?;
    let top = self.scratch.list.len();
    let private_scope = self.enter_private_scope();
    let recovering = self.recovering();
    loop {
      match self.state.current_token.kind {
        TokenKind::RBrace | TokenKind::Eof => break,
        TokenKind::Semi => self.advance_past_separator()?,
        _ => {
          let start = self.state.current_token.span.start;
          let constructor_seen = body.constructor_seen;
          if recovering {
            if body.is_declaration && self.starts_next_declaration(start) {
              // 由 `close_brace` 报告缺少 `}`
              break;
            }
            self.begin_item();
          }
          let element = self.class_element(&mut body);
          let element = if recovering {
            let Settled::Item(element) = self.settle(element, ItemList::ClassMembers)? else {
              // 丢弃的 constructor 不算
              body.constructor_seen = constructor_seen;
              continue;
            };
            element
          } else {
            element.map_err(|failed| self.class_element_failed(&body, start, failed))?
          };
          debug_assert!(recovering || !body.is_declaration || !self.starts_next_declaration(start));
          self.scratch.list.push(element);
        }
      }
    }
    self.close_brace()?;
    self.exit_private_scope(private_scope)?;
    if signature == ClassSignature::default() {
      return Ok((self.flush_list(top), ClassFlags::NONE));
    }
    let result = self
      .ast
      .add_class_body(signature, &self.scratch.list[top..]);
    self.scratch.list.truncate(top);
    Ok(result)
  }

  /// 从 `start` 开始的元素解析失败，见 [`Self::member_failed`]。class 表达式不提前结束：外层的 `)` 之类
  /// 会随之缺少，带恢复时丢弃整条语句。
  #[cold]
  #[inline(never)]
  fn class_element_failed(&self, body: &ClassBody, start: u32, failed: Failed) -> Failed {
    if body.is_declaration {
      self.member_failed(start, failed)
    } else {
      failed
    }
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
  ///
  /// TypeScript 的修饰符（包括 `static`、`accessor`、`async`）由 [`Self::class_modifiers`] 读取，知道是
  /// 哪种元素之后再由 [`Self::check_modifiers`] 检查。
  fn class_element(&mut self, body: &mut ClassBody) -> Result<NodeId, Failed> {
    let start = self.state.current_token.span.start;
    let decorators = if self.state.current_token.kind == TokenKind::At {
      Some(self.decorators()?)
    } else {
      None
    };
    let mut element_flags = ClassElementFlags::NONE;
    let mut function_flags = FunctionFlags::NONE;
    let mut shape = None;
    let mut accessor = false;
    let mut modifiers = Modifiers::EMPTY;
    if self.is_ts() {
      if self.may_be_class_modifier() {
        modifiers = self.class_modifiers()?;
        element_flags = modifiers.flags();
        accessor = element_flags.contains(ClassElementFlags::ACCESSOR);
        if modifiers.is_async() {
          function_flags = FunctionFlags::ASYNC;
          shape = Some(MethodShape::Method);
        }
        if self.at_contextual(Contextual::Static) && self.peek_token()?.kind == TokenKind::LBrace {
          if let Some(decorators) = decorators {
            return Err(self.decorator_not_allowed(decorators));
          }
          if let Some(offset) = modifiers.first() {
            self.report(ParseError {
              offset,
              kind: ParseErrorKind::ModifierNotAllowedHere,
            })?;
          }
          return self.class_static_block(start);
        }
      }
    } else if self.allows(Proposals::DECORATORS) && self.accessor_modifier()? {
      accessor = true;
    } else if self.at_contextual(Contextual::Static) {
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
    }
    match self.state.current_token.kind {
      TokenKind::Star => {
        self.advance()?;
        function_flags = function_flags.with(FunctionFlags::GENERATOR);
        shape = Some(MethodShape::Method);
      }
      TokenKind::Ident if !accessor || !modifiers.is_empty() => {
        let word = self.state.current_token.contextual;
        if matches!(word, Contextual::Get | Contextual::Set | Contextual::Async) {
          let next = self.peek_token()?;
          let modifier = match word {
            Contextual::Async => {
              !self.is_ts()
                && !next.line_break_before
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
      _ => {}
    }
    // TypeScript 的索引签名 `[key: T]: U`（parser.go 的 `isIndexSignature`，先于计算属性名判断）。
    if self.state.current_token.kind == TokenKind::LBracket
      && shape.is_none()
      && self.is_ts()
      && self.at_index_signature()?
      && !self.at_await_expression_key(self.state.context)?
    {
      // 索引签名不能有装饰器（TS1206）。
      if let Some(decorators) = decorators {
        return Err(self.decorator_not_allowed(decorators));
      }
      if !modifiers.is_empty() {
        self.check_modifiers(
          start,
          modifiers,
          ModifierTarget::IndexSignature,
          body.flags.contains(ClassFlags::ABSTRACT),
        )?;
      }
      return self.class_index_signature(start, element_flags);
    }
    // ClassElementName：PropertyName 或 PrivateIdentifier（ES2026 §15.7）。
    let key_start = self.state.current_token.span.start;
    let private = self.state.current_token.kind == TokenKind::PrivateName;
    let (key, computed) = if private {
      (self.private_identifier()?, false)
    } else if element_flags.contains(ClassElementFlags::DECLARE) {
      self.declare_field_key()?
    } else {
      self.property_key()?
    };
    if computed {
      element_flags = element_flags.with(ClassElementFlags::COMPUTED);
    }
    // TypeScript 的可选方法 `m?()`（parser.go 的 `parsePropertyOrMethodDeclaration`）。可选字段 `x?`
    // 与确定赋值断言 `x!` 由 `class_field` 处理。
    if self.state.current_token.kind == TokenKind::Question
      && self.is_ts()
      && !accessor
      && matches!(shape, None | Some(MethodShape::Method))
      && matches!(self.peek_token()?.kind, TokenKind::LParen | TokenKind::Less)
    {
      // `constructor` 之后必须是参数列表（`tryParseConstructorDeclaration`）。
      if !computed && self.property_name_is(key, "constructor") {
        return Err(self.error(ParseErrorKind::UnexpectedToken {
          expected: TokenKind::LParen,
          found: TokenKind::Question,
        }));
      }
      self.advance()?;
      element_flags = element_flags.with(ClassElementFlags::OPTIONAL);
      shape = Some(MethodShape::Method);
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
      self.report_invalid_accessor(start)?;
      if self.state.current_token.kind != TokenKind::Question {
        element_flags = element_flags.without(ClassElementFlags::ACCESSOR);
      }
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
    if !modifiers.is_empty() {
      let constructor =
        !computed && !function_flags.is_generator() && self.property_name_is(key, "constructor");
      let target = match shape {
        Some(MethodShape::Method) if constructor => ModifierTarget::Constructor,
        // `async` 已经把 `shape` 定为方法，之后没有参数列表的是字段（TS1042）。
        Some(MethodShape::Method)
          if matches!(
            self.state.current_token.kind,
            TokenKind::LParen | TokenKind::Less
          ) || function_flags.is_generator() =>
        {
          ModifierTarget::Method { private }
        }
        Some(MethodShape::Getter | MethodShape::Setter) => ModifierTarget::Accessor { private },
        _ => ModifierTarget::Property { private },
      };
      self.check_modifiers(
        start,
        modifiers,
        target,
        body.flags.contains(ClassFlags::ABSTRACT),
      )?;
    }
    // class 表达式的 `declare` 字段不能有装饰器（utilities.go `NodeCanBeDecorated`，TS1206）。class 声明中的
    // 只在 `experimentalDecorators` 下合法，没有对应的选项，接受。
    if element_flags.contains(ClassElementFlags::DECLARE)
      && !body.is_declaration
      && let Some(decorators) = decorators
    {
      self.tolerate(self.decorator_not_allowed(decorators))?;
    }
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

  /// `declare` 字段的名称，在 ambient 上下文中（parser.go `parseClassElement`）：计算属性名可以是
  /// `[let]`、`[await.a]` 之类。`declare` 用在其他成员上时随后由 [`Self::check_modifiers`] 拒绝，它要看
  /// class 自身是否在 ambient 上下文中，所以不能给整个成员置位。
  #[cold]
  #[inline(never)]
  fn declare_field_key(&mut self) -> Result<(NodeId, bool), Failed> {
    let context = self.state.context.with(Context::AMBIENT);
    self.with_context(context, Self::property_key)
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
      parser.close_brace()?;
      Ok(parser.flush_list(top))
    });
    self.state.label_base = label_base;
    self.restore_parameter_marks(marks);
    let body = body?;
    // ambient class 的 static 块中不能有语句（grammarchecks.go
    // `checkGrammarStatementInAmbientContext`，TS1036）。
    if self.state.context.contains(Context::AMBIENT)
      && let Some(&statement) = self.ast.children(body).first()
    {
      self.report_at(statement, ParseErrorKind::StatementInAmbientContext)?;
    }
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
          if is_static
            || function_flags.is_async()
            || element_flags.contains(ClassElementFlags::OVERRIDE)
          {
            self.report_at(key, ParseErrorKind::InvalidConstructor)?;
          }
          kind = MethodKind::Constructor;
        }
      } else if !is_static {
        if shape != MethodShape::Method || !function_flags.is_plain() {
          self.report_at(key, ParseErrorKind::InvalidConstructor)?;
        } else {
          if body.constructor_seen {
            self.report_at(key, ParseErrorKind::DuplicateConstructor)?;
          }
          body.constructor_seen = true;
          kind = MethodKind::Constructor;
        }
      }
    }
    if is_static && literal_name && !self.is_ts() && self.property_name_is(key, "prototype") {
      self.report_at(key, ParseErrorKind::StaticPrototype)?;
    }
    // 提案 decorators 的 Method Decorators 早期错误；tsc 的 TS1206。
    if kind == MethodKind::Constructor
      && let Some(decorators) = decorators
    {
      self.tolerate(self.decorator_not_allowed(decorators))?;
    }
    let mut extra = Context::default();
    if kind == MethodKind::Constructor && body.derived {
      extra = extra.with(Context::SUPER_CALL);
    }
    if self.is_ts() && body.is_declaration {
      extra = extra.with(Context::PARAMETER_DECORATORS);
    }
    // 没有方法体的写法：重载签名与 `abstract`、ambient 的成员。访问器只有后两种（grammarchecks.go
    // `checkGrammarAccessor` 的 TS1005）。
    let is_abstract = element_flags.contains(ClassElementFlags::ABSTRACT);
    let declaration = self.is_ts()
      && (shape == MethodShape::Method
        || is_abstract
        || self.state.context.contains(Context::AMBIENT));
    let value = self.method_function(function_flags, shape, declaration, extra)?;
    if declaration {
      self.check_typescript_method(&head, value, shape)?;
    }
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
      self.report_at(ty, ParseErrorKind::ReturnTypeNotAllowed)?;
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

  /// TypeScript 的方法与访问器按有无方法体的检查，`value` 是方法的 FunctionExpression：
  /// - `abstract` 访问器不能有函数体（grammarchecks.go `checkGrammarAccessor` 的 TS1318）；`abstract`
  ///   方法的函数体是 checker 的普通诊断（TS1245），接受。
  /// - 没有方法体时不能有装饰器（`checkGrammarModifiers` 的 TS1249、TS1206），也不能是 generator
  ///   （`checkGrammarForGenerator` 的 TS1221、TS1222）。
  /// - 没有方法体的方法，计算属性名必须是字面量或 `a.b` 形式的名称（`checkGrammarMethod` 的
  ///   TS1165、TS1168）。
  fn check_typescript_method(
    &self,
    head: &ElementHead,
    value: NodeId,
    shape: MethodShape,
  ) -> Result<(), Failed> {
    let &ElementHead {
      decorators,
      key_start,
      key,
      flags,
      ..
    } = head;
    let NodeData::FunctionExpression {
      parameters,
      flags: function,
      ..
    } = self.ast.data(value)
    else {
      unreachable!("methods hold function expressions")
    };
    let error = |offset, kind| self.report(ParseError { offset, kind });
    if !function.contains(FunctionFlags::NO_BODY) {
      if shape != MethodShape::Method && flags.contains(ClassElementFlags::ABSTRACT) {
        return error(key_start, ParseErrorKind::AbstractAccessorImplementation);
      }
      return Ok(());
    }
    if let Some(decorators) = decorators {
      return self.tolerate(self.decorator_not_allowed(decorators));
    }
    // 参数装饰器同样要求有方法体（utilities.go `NodeCanBeDecorated`）。
    for &parameter in self.ast.children(parameters) {
      if let NodeData::ModifiedParameter {
        decorators: Some(decorators),
        ..
      } = self.ast.data(parameter)
      {
        return self.tolerate(self.decorator_not_allowed(decorators));
      }
    }
    if function.is_generator() {
      return error(
        key_start,
        if self.state.context.contains(Context::AMBIENT) {
          ParseErrorKind::GeneratorInAmbientContext
        } else {
          ParseErrorKind::GeneratorOverload
        },
      );
    }
    if shape == MethodShape::Method && flags.is_computed() && !self.is_static_field_name(key) {
      return error(key_start, ParseErrorKind::DynamicClassFieldName);
    }
    Ok(())
  }

  /// class 的索引签名，修饰符已检查（parser.go `parseIndexSignatureDeclaration`）。与接口成员一样在
  /// `[~Yield, ~Await]` 中解析。
  fn class_index_signature(
    &mut self,
    start: u32,
    element_flags: ClassElementFlags,
  ) -> Result<NodeId, Failed> {
    let mut flags = TypeMemberFlags::NONE;
    if element_flags.contains(ClassElementFlags::READONLY) {
      flags = flags.with(TypeMemberFlags::READONLY);
    }
    if element_flags.is_static() {
      flags = flags.with(TypeMemberFlags::STATIC);
    }
    let context = self
      .state
      .context
      .without(Context::AWAIT.with(Context::YIELD))
      .with(Context::INNER_CONTAINER);
    self.with_context(context, |parser| parser.index_signature(start, flags))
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
        self.report_at(key, ParseErrorKind::ClassFieldNamedConstructor)?;
      }
      if element_flags.is_static() && !self.is_ts() && self.property_name_is(key, "prototype") {
        self.report_at(key, ParseErrorKind::StaticPrototype)?;
      }
    }
    let key = if self.is_ts() {
      if element_flags.is_computed() && !self.is_static_field_name(key) {
        self.report(ParseError {
          offset: key_start,
          kind: ParseErrorKind::DynamicClassFieldName,
        })?;
      }
      self.annotated_field_name(key_start, key, element_flags)?
    } else {
      key
    };
    let value = if self.state.current_token.kind == TokenKind::Equal {
      self.advance()?;
      let value = self.class_field_initializer(element_flags)?;
      // ambient class 的字段与 `declare` 字段（checker.go `checkAmbientInitializer`）。
      if self.state.context.contains(Context::AMBIENT)
        || element_flags.contains(ClassElementFlags::DECLARE)
      {
        let constant = element_flags.contains(ClassElementFlags::READONLY);
        self.check_ambient_initializer(constant, key, value)?;
      }
      Some(value)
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

  /// 字段的初始值，两种模式都按 `AssignmentExpression[+In, ~Yield, ~Await]` 解析。
  ///
  /// 初始值按方法求值（ES2026 §15.7.10 ClassFieldDefinitionEvaluation），`new.target` 与 `super.x`
  /// 可以出现，`super(…)` 不能（§15.7.1 Contains SuperCall）；JavaScript 中不能引用 `arguments`
  /// （§15.7.1 ContainsArguments，见 [`Context::NO_ARGUMENTS`]）；
  /// Contains 不进入类体，初始值与外层箭头函数的参数无关，参数记录在此清空、结束后恢复。
  ///
  /// ES2026 §15.7 的产生式写作 `Initializer[+In, ?Yield, ?Await]`，这里有意不照字面沿用外层的参数：
  /// §15.7.10 用 OrdinaryFunctionCreate 把初始值包成普通函数，其中的 AwaitExpression 与
  /// YieldExpression 无法求值。TC39 把它记为规范缺陷（<https://github.com/tc39/ecma262/issues/2437>、
  /// <https://github.com/tc39/ecma262/issues/3333>，尚未修正）；这里按 #2437 建议的 `[~Yield, ~Await]`
  /// 解析，与 V8、SpiderMonkey 一致。
  /// `await` 因此与普通函数中一样：Script 中是名称，Module 中是保留字；`yield` 是严格模式保留字。
  ///
  /// TypeScript：parser.go 的 `parsePropertyDeclaration` 用 `doInContext(YieldContext | AwaitContext
  /// | DisallowInContext, false, parseInitializer)` 解析初始值，即 `[~Yield, ~Await, +In]`，与外层
  /// 无关。`yield` 因此只能按名称解析（class 代码严格，binder.go `checkContextualIdentifier` 报
  /// TS1213），或按 `isYieldExpression` 的前瞻解析成 YieldExpression 再由 grammarchecks.go
  /// `checkGrammarYieldExpression` 报 TS1163，两者都是语法错误，这里统一按保留字报告；`await` 走
  /// [`Context::AWAIT`] 之外的前瞻，见 `Parser::ts_await_expression`。外层 static 块的
  /// [`Context::STATIC_BLOCK`] 保留：grammarchecks.go `checkGrammarAwaitOrAwaitUsing` 按
  /// `getContainingFunctionOrClassStaticBlock` 找容器，它不停在 class，报 TS18037。
  ///
  /// `declare` 字段的初始值在 ambient 上下文中（parser.go `parseClassElement`），可以引用名称是保留词的
  /// 枚举，如 `let.a`。
  fn class_field_initializer(&mut self, element: ClassElementFlags) -> Result<NodeId, Failed> {
    let outer = self.state.context.without(
      Context::SUPER_CALL
        .with(Context::YIELD)
        .with(Context::AWAIT),
    );
    let base = if element.contains(ClassElementFlags::DECLARE) {
      outer.with(Context::AMBIENT)
    } else if self.is_ts() {
      outer
    } else {
      outer
        .without(Context::STATIC_BLOCK)
        .with(Context::NO_ARGUMENTS)
    };
    let context = base
      .with(Context::CLASS_FIELD)
      .with(Context::NEW_TARGET)
      .with(Context::SUPER_PROPERTY);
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
  /// `accessor` 是成员名。只用于开启 [`Proposals::DECORATORS`] 的 JavaScript，TypeScript 见
  /// [`Self::class_modifiers`]。
  fn accessor_modifier(&mut self) -> Result<bool, Failed> {
    if !self.at_unescaped_word("accessor") {
      return Ok(false);
    }
    let next = self.peek_token()?;
    let modifier = !next.line_break_before && Self::starts_property_name(next.kind);
    if modifier {
      self.advance()?;
    }
    Ok(modifier)
  }

  #[cold]
  pub(super) fn report_invalid_accessor(&self, start: u32) -> Result<(), Failed> {
    self.report(ParseError {
      offset: start,
      kind: ParseErrorKind::InvalidAccessorModifier,
    })
  }
}
