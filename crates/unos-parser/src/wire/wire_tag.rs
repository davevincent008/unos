/// 由同一份列表生成 [`WireTag`]，测试构建下另外生成 `ALL` 和 `name()`，供 wire 一致性测试
/// 逐项核对 JavaScript 读取器和 README 的 tag 表。
macro_rules! wire_tags {
  ($($name:ident = $code:literal),* $(,)?) => {
    /// 对外的契约，编号不能修改
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    #[repr(u32)]
    pub(crate) enum WireTag {
      $($name = $code),*
    }

    #[cfg(test)]
    impl WireTag {
      /// 全部 tag，按编号排列。
      pub(crate) const ALL: &[WireTag] = &[$(WireTag::$name),*];

      /// 与 AST 节点同名的 tag 名称。
      pub(crate) const fn name(self) -> &'static str {
        match self {
          $(WireTag::$name => stringify!($name)),*
        }
      }
    }
  };
}

wire_tags! {
  Program = 1,
  FunctionDeclaration = 2,
  Identifier = 3,
  StringLiteral = 4,
  VariableDeclaration = 5,
  BinaryExpression = 6,
  ReturnStatement = 7,
  NumberLiteral = 8,
  NullLiteral = 9,
  BooleanLiteral = 10,
  ParenthesizedExpression = 11,
  UnaryExpression = 12,
  InterfaceDeclaration = 13,
  PropertySignature = 14,
  KeywordType = 15,
  UpdateExpression = 16,
  VariableDeclarator = 17,
  StaticMemberExpression = 18,
  ComputedMemberExpression = 19,
  CallExpression = 20,
  ExpressionStatement = 21,
  EmptyStatement = 22,
  BlockStatement = 23,
  AssignmentExpression = 24,
  ConditionalExpression = 25,
  SequenceExpression = 26,
  IfStatement = 27,
  WhileStatement = 28,
  DoWhileStatement = 29,
  ThrowStatement = 30,
  DebuggerStatement = 31,
  BreakStatement = 32,
  ContinueStatement = 33,
  LabeledStatement = 34,
  SwitchStatement = 35,
  SwitchCase = 36,
  TryStatement = 37,
  CatchClause = 38,
  WithStatement = 39,
  ForStatement = 40,
  ForInStatement = 41,
  ForOfStatement = 42,
}
