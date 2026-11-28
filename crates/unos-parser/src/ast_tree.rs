//! 把扁平 AST 还原成嵌套结构的调试视图。
//!
//! 节点之间靠 `NodeId` 和 `NodeRange` 互相引用。格式化时沿这些编号递归，
//! 缩进交给标准库的 `debug_struct` / `debug_list` 处理。
//!
//! 解析器的嵌套上限只约束 `expression_bp` 的递归层数。左结合运算符由 Pratt 循环在
//! 同一层里逐个接上，长链会形成同样深的左子树，所以这里另行限制展开深度。

use std::fmt;

use crate::DEFAULT_TREE_DEPTH;
use crate::ast::{Ast, NodeData, NodeId, NodeRange, Span};

impl<'src, 'arena> Ast<'src, 'arena> {
  /// 从根节点开始的树形调试视图：`{:?}` 输出单行，`{:#?}` 输出带缩进的多行。
  ///
  /// 每个节点附带源码字节范围 `span`，文本显示解码后的内容。
  /// 默认展开 [`DEFAULT_TREE_DEPTH`] 层，更深的子树显示为 `…`，很长的运算链也不会耗尽调用栈；
  /// 用 [`NodeTree::max_depth`] 调整层数。
  /// 只用于调试和测试信息，不承诺稳定的输出格式。
  pub fn tree(&self) -> NodeTree<'_, 'src, 'arena> {
    NodeTree {
      ast: self,
      id: self.root(),
      remaining_depth: DEFAULT_TREE_DEPTH,
    }
  }
}

/// 一个节点及其全部后代的调试视图，由 [`Ast::tree`] 创建。
pub struct NodeTree<'a, 'src, 'arena> {
  ast: &'a Ast<'src, 'arena>,
  id: NodeId,
  /// 从该节点算起还能展开的层数；为 0 时整棵子树打印为 `…`
  remaining_depth: u32,
}

impl NodeTree<'_, '_, '_> {
  /// 设置最多展开的节点层数，默认 [`DEFAULT_TREE_DEPTH`]。
  ///
  /// 根节点在第 0 层，从第 `max_depth` 层起的每棵子树都打印为一个 `…`，设为 0 时只输出 `…`。
  /// 格式化每深入一层都会多占一段栈；默认值使 debug 构建在 2 MiB 线程栈上也有余量，
  /// 调高时须由调用方保证线程栈足够大。
  ///
  /// ```
  /// use bumpalo::Bump;
  /// use unos_parser::parse;
  ///
  /// let arena = Bump::new();
  /// let ast = parse("var x = 1 + 2;", &arena)?;
  /// assert_eq!(
  ///   format!("{:?}", ast.tree().max_depth(1)),
  ///   "Program { span: 0..14, statements: […] }"
  /// );
  /// # Ok::<(), Box<dyn std::error::Error>>(())
  /// ```
  #[must_use]
  pub fn max_depth(mut self, max_depth: u32) -> Self {
    self.remaining_depth = max_depth;
    self
  }
}

/// `extras` 中一段连续子节点的调试视图。
struct NodeListTree<'a, 'src, 'arena> {
  ast: &'a Ast<'src, 'arena>,
  range: NodeRange,
  /// 列表中各子节点还能展开的层数
  remaining_depth: u32,
}

impl fmt::Debug for NodeTree<'_, '_, '_> {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    // 递归只在这里停止：一个 `…` 代替整棵子树，更深的节点不再读取
    let Some(remaining_depth) = self.remaining_depth.checked_sub(1) else {
      return f.write_str("…");
    };
    let ast = self.ast;
    // 子节点只存编号；包成视图交给 field，标准库打印时会递归调用它们的 fmt
    let node = |id| NodeTree {
      ast,
      id,
      remaining_depth,
    };
    let list = |range| NodeListTree {
      ast,
      range,
      remaining_depth,
    };
    let Span { start, end } = ast.span(self.id);
    // Range 的 Debug 输出 `4..11`，比 `Span { start: 4, end: 11 }` 紧凑
    let span = start..end;

    // 不写 `_ =>`：新增 NodeData 变体时，编译器会要求在这里补上
    match ast.data(self.id) {
      NodeData::Program { statements } => f
        .debug_struct("Program")
        .field("span", &span)
        .field("statements", &list(statements))
        .finish(),
      NodeData::FunctionDeclaration {
        name,
        parameters,
        body,
      } => f
        .debug_struct("FunctionDeclaration")
        .field("span", &span)
        .field("name", &node(name))
        .field("parameters", &list(parameters))
        .field("body", &list(body))
        .finish(),
      NodeData::Identifier { text } => f
        .debug_struct("Identifier")
        .field("span", &span)
        .field("text", &ast.text(text))
        .finish(),
      NodeData::InterfaceDeclaration { name, members } => f
        .debug_struct("InterfaceDeclaration")
        .field("span", &span)
        .field("name", &node(name))
        .field("members", &list(members))
        .finish(),
      NodeData::PropertySignature { name, ty } => f
        .debug_struct("PropertySignature")
        .field("span", &span)
        .field("name", &node(name))
        .field("ty", &node(ty))
        .finish(),
      NodeData::KeywordType { kind } => f
        .debug_struct("KeywordType")
        .field("span", &span)
        .field("kind", &kind)
        .finish(),
      NodeData::StringLiteral { text } => f
        .debug_struct("StringLiteral")
        .field("span", &span)
        .field("text", &ast.text(text))
        .finish(),
      NodeData::NumberLiteral { value } => f
        .debug_struct("NumberLiteral")
        .field("span", &span)
        .field("value", &value)
        .finish(),
      NodeData::BooleanLiteral { value } => f
        .debug_struct("BooleanLiteral")
        .field("span", &span)
        .field("value", &value)
        .finish(),
      NodeData::NullLiteral => f.debug_struct("NullLiteral").field("span", &span).finish(),
      NodeData::VariableDeclaration { kind, declarations } => f
        .debug_struct("VariableDeclaration")
        .field("span", &span)
        .field("kind", &kind)
        .field("declarations", &list(declarations))
        .finish(),
      NodeData::VariableDeclarator {
        binding,
        initializer,
      } => f
        .debug_struct("VariableDeclarator")
        .field("span", &span)
        .field("binding", &node(binding))
        .field("initializer", &initializer.map(node))
        .finish(),
      NodeData::BinaryExpression {
        operator,
        left,
        right,
      } => f
        .debug_struct("BinaryExpression")
        .field("span", &span)
        .field("operator", &operator)
        .field("left", &node(left))
        .field("right", &node(right))
        .finish(),
      NodeData::ParenthesizedExpression { expression } => f
        .debug_struct("ParenthesizedExpression")
        .field("span", &span)
        .field("expression", &node(expression))
        .finish(),
      NodeData::UnaryExpression { operator, argument } => f
        .debug_struct("UnaryExpression")
        .field("span", &span)
        .field("operator", &operator)
        .field("argument", &node(argument))
        .finish(),
      NodeData::UpdateExpression { operator, argument } => f
        .debug_struct("UpdateExpression")
        .field("span", &span)
        .field("operator", &operator)
        .field("argument", &node(argument))
        .finish(),
      NodeData::ReturnStatement { argument } => f
        .debug_struct("ReturnStatement")
        .field("span", &span)
        .field("argument", &argument.map(node))
        .finish(),
      NodeData::StaticMemberExpression { object, property } => f
        .debug_struct("StaticMemberExpression")
        .field("span", &span)
        .field("object", &node(object))
        .field("property", &node(property))
        .finish(),
      NodeData::ComputedMemberExpression { object, property } => f
        .debug_struct("ComputedMemberExpression")
        .field("span", &span)
        .field("object", &node(object))
        .field("property", &node(property))
        .finish(),
      NodeData::CallExpression { callee, arguments } => f
        .debug_struct("CallExpression")
        .field("span", &span)
        .field("callee", &node(callee))
        .field("arguments", &list(arguments))
        .finish(),
      NodeData::ExpressionStatement { expression } => f
        .debug_struct("ExpressionStatement")
        .field("span", &span)
        .field("expression", &node(expression))
        .finish(),
      NodeData::EmptyStatement => f
        .debug_struct("EmptyStatement")
        .field("span", &span)
        .finish(),
      NodeData::BlockStatement { body } => f
        .debug_struct("BlockStatement")
        .field("span", &span)
        .field("body", &list(body))
        .finish(),
      NodeData::AssignmentExpression {
        operator,
        left,
        right,
      } => f
        .debug_struct("AssignmentExpression")
        .field("span", &span)
        .field("operator", &operator)
        .field("left", &node(left))
        .field("right", &node(right))
        .finish(),
      NodeData::ConditionalExpression {
        test,
        consequent,
        alternate,
      } => f
        .debug_struct("ConditionalExpression")
        .field("span", &span)
        .field("test", &node(test))
        .field("consequent", &node(consequent))
        .field("alternate", &node(alternate))
        .finish(),
      NodeData::SequenceExpression { expressions } => f
        .debug_struct("SequenceExpression")
        .field("span", &span)
        .field("expressions", &list(expressions))
        .finish(),
      NodeData::IfStatement {
        test,
        consequent,
        alternate,
      } => f
        .debug_struct("IfStatement")
        .field("span", &span)
        .field("test", &node(test))
        .field("consequent", &node(consequent))
        .field("alternate", &alternate.map(node))
        .finish(),
      NodeData::WhileStatement { test, body } => f
        .debug_struct("WhileStatement")
        .field("span", &span)
        .field("test", &node(test))
        .field("body", &node(body))
        .finish(),
      NodeData::DoWhileStatement { body, test } => f
        .debug_struct("DoWhileStatement")
        .field("span", &span)
        .field("body", &node(body))
        .field("test", &node(test))
        .finish(),
      NodeData::WithStatement { object, body } => f
        .debug_struct("WithStatement")
        .field("span", &span)
        .field("object", &node(object))
        .field("body", &node(body))
        .finish(),
      NodeData::ThrowStatement { argument } => f
        .debug_struct("ThrowStatement")
        .field("span", &span)
        .field("argument", &node(argument))
        .finish(),
      NodeData::DebuggerStatement => f
        .debug_struct("DebuggerStatement")
        .field("span", &span)
        .finish(),
      NodeData::BreakStatement { label } => f
        .debug_struct("BreakStatement")
        .field("span", &span)
        .field("label", &label.map(node))
        .finish(),
      NodeData::ContinueStatement { label } => f
        .debug_struct("ContinueStatement")
        .field("span", &span)
        .field("label", &label.map(node))
        .finish(),
      NodeData::LabeledStatement { label, body } => f
        .debug_struct("LabeledStatement")
        .field("span", &span)
        .field("label", &node(label))
        .field("body", &node(body))
        .finish(),
      NodeData::SwitchStatement {
        discriminant,
        cases,
      } => f
        .debug_struct("SwitchStatement")
        .field("span", &span)
        .field("discriminant", &node(discriminant))
        .field("cases", &list(cases))
        .finish(),
      NodeData::SwitchCase { test, consequent } => f
        .debug_struct("SwitchCase")
        .field("span", &span)
        .field("test", &test.map(node))
        .field("consequent", &list(consequent))
        .finish(),
      NodeData::TryStatement {
        block,
        handler,
        finalizer,
      } => f
        .debug_struct("TryStatement")
        .field("span", &span)
        .field("block", &node(block))
        .field("handler", &handler.map(node))
        .field("finalizer", &finalizer.map(node))
        .finish(),
      NodeData::CatchClause { param, body } => f
        .debug_struct("CatchClause")
        .field("span", &span)
        .field("param", &param.map(node))
        .field("body", &node(body))
        .finish(),
      NodeData::ForStatement {
        init,
        test,
        update,
        body,
      } => f
        .debug_struct("ForStatement")
        .field("span", &span)
        .field("init", &init.map(node))
        .field("test", &test.map(node))
        .field("update", &update.map(node))
        .field("body", &node(body))
        .finish(),
      NodeData::ForInStatement { left, right, body } => f
        .debug_struct("ForInStatement")
        .field("span", &span)
        .field("left", &node(left))
        .field("right", &node(right))
        .field("body", &node(body))
        .finish(),
      NodeData::ForOfStatement { left, right, body } => f
        .debug_struct("ForOfStatement")
        .field("span", &span)
        .field("left", &node(left))
        .field("right", &node(right))
        .field("body", &node(body))
        .finish(),
    }
  }
}

impl fmt::Debug for NodeListTree<'_, '_, '_> {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    let (ast, remaining_depth) = (self.ast, self.remaining_depth);
    let children = ast.children(self.range).iter().map(|&id| NodeTree {
      ast,
      id,
      remaining_depth,
    });
    f.debug_list().entries(children).finish()
  }
}
