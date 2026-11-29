/// 由 [`crate::nodes`] 的清单生成 [`WireTag`]，测试构建下另外生成 `ALL` 和 `name()`，供 wire
/// 一致性测试逐项核对 JavaScript 读取器和 README 的 tag 表。
macro_rules! define_wire_tags {
  (
    $(
      $(#[$meta:meta])*
      $name:ident = $tag:literal $({ $($field:ident : $ty:ty),* $(,)? })?
    ),* $(,)?
  ) => {
    /// 对外的契约，编号不能修改
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    #[repr(u32)]
    pub(crate) enum WireTag {
      $($name = $tag),*
    }

    #[cfg(test)]
    impl WireTag {
      /// 全部 tag，按清单顺序排列。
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

crate::nodes::for_each_node!(define_wire_tags);
