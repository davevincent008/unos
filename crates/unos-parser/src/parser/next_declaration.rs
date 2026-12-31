//! class、接口与枚举缺少 `}` 时，判断一个成员其实是不是下一个声明。
//!
//! 只在已知有错误时使用：照常解析中成员解析失败之后（[`Parser::member_failed`]），以及带恢复的一遍中
//! 每个成员之前。因此判断为真的写法都必须不是合法的成员：照常解析只会换掉诊断，不会改变接受与拒绝；带
//! 恢复时也不会在合法的成员处结束列表。解析成功的成员都用 `debug_assert` 核对这一点。
//!
//! 同一行中声明的关键字之后紧跟名称就满足这一点：成员名之后只能是 `(`、`:`、`=`、`,` 等，或者换行。tsc 用
//! 同样的办法判断（parser.go `scanClassMemberStart`、`scanTypeMemberStart` 与
//! `abortParsingListOrMoveToNextToken`），差异如下，都是为了留下更多内容：
//!
//! - 装饰器、`export const a`、`export *` 在 tsc 中仍算 class 的成员，枚举中则任何名称都算，这里算下一个
//!   声明。
//! - `function`、`var` 等可能是误写在成员之前的（`class A { function a() {} b() {} }`），见
//!   [`Certainty::AtLineStart`]。
//! - `type`、`interface` 等可以作成员名的词还要看名称之后的 token，`type string;` 只是漏写了 `:`。

use super::identifier::{Contextual, is_name_token};
use super::recovery::LINE_TERMINATORS;
use super::{Failed, Lexer, ParseError, ParseErrorKind, Parser, Token, TokenKind};

/// 从成员开始处看到的声明有多大把握是下一个声明。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Certainty {
  /// 不会误写在成员的位置上。
  Always,
  /// 误写在成员之前的关键字也是这样。那时前面并不缺少 `}`，结束列表会使其余的成员落到外面；只报告一处、
  /// 留下全部成员更好。误写的通常有缩进，所以只有顶格时才算下一个声明。
  AtLineStart,
}

/// 至多越过一个装饰器参数中的这么多个 token。参数的括号没有闭合时要扫描到源码末尾，不设上限则总量与源码
/// 长度的平方成正比。
const MAX_DECORATOR_TOKENS: usize = 1024;

impl<const CHECK: bool, const TOKENS: bool> Parser<'_, '_, CHECK, TOKENS> {
  /// 从 `start`（token 边界）开始的成员其实是不是下一个声明，即所在的列表缺少 `}`。
  #[cold]
  #[inline(never)]
  pub(super) fn starts_next_declaration(&self, start: u32) -> bool {
    match self.next_declaration(self.lexer.at_offset(start as usize)) {
      Some(Certainty::Always) => true,
      Some(Certainty::AtLineStart) => self.ast.source()[..start as usize]
        .chars()
        .next_back()
        .is_none_or(|previous| LINE_TERMINATORS.contains(&previous)),
      None => false,
    }
  }

  /// 从 `start` 开始的成员解析失败：它其实是下一个声明时，换成在那里缺少 `}` 的诊断，与带恢复时相同。
  #[cold]
  #[inline(never)]
  pub(super) fn member_failed(&self, start: u32, failed: Failed) -> Failed {
    if !self.starts_next_declaration(start) {
      return failed;
    }
    match self.lexer.at_offset(start as usize).next() {
      Ok(token) => self.fail(ParseError {
        offset: start,
        kind: ParseErrorKind::UnexpectedToken {
          expected: TokenKind::RBrace,
          found: token.kind,
        },
      }),
      Err(_) => failed,
    }
  }

  /// `lexer` 处的声明：装饰器、修饰符、关键字与其后的名称。不是声明、换行或有词法错误时为 `None`。
  fn next_declaration(&self, mut lexer: Lexer<'_, '_>) -> Option<Certainty> {
    let is_ts = self.is_ts();
    let mut token = lexer.next().ok()?;
    while token.kind == TokenKind::At {
      token = skip_decorator(&mut lexer)?;
    }
    let mut exported = false;
    loop {
      let next = lexer.next().ok()?;
      if next.line_break_before {
        return None;
      }
      let named = is_name_token(next.kind);
      // 可能误写在成员之前的声明；`export` 不会误写
      let ambiguous = if exported {
        Certainty::Always
      } else {
        Certainty::AtLineStart
      };
      let (starts, certainty) = match token.kind {
        TokenKind::Export => match next.kind {
          TokenKind::LBrace | TokenKind::Star | TokenKind::At => (true, Certainty::Always),
          // `export default: T`、`export default class: T` 有类型注解，是写错的成员
          TokenKind::Default => {
            let value = lexer.next().ok()?;
            let after = lexer.next().ok()?;
            (
              value.kind != TokenKind::Colon && after.kind != TokenKind::Colon,
              Certainty::Always,
            )
          }
          _ => {
            exported = true;
            token = next;
            continue;
          }
        },
        TokenKind::Const if is_ts && next.kind == TokenKind::Enum => {
          token = next;
          continue;
        }
        TokenKind::Class => (named, Certainty::Always),
        TokenKind::Enum => (is_ts && named, Certainty::Always),
        TokenKind::Import => (
          named
            || matches!(
              next.kind,
              TokenKind::String | TokenKind::LBrace | TokenKind::Star
            ),
          Certainty::Always,
        ),
        TokenKind::Function => (named || next.kind == TokenKind::Star, ambiguous),
        TokenKind::Var | TokenKind::Const => (named || starts_pattern(next), ambiguous),
        TokenKind::Ident => match token.contextual {
          Contextual::Async if next.kind == TokenKind::Function => {
            token = next;
            continue;
          }
          Contextual::Abstract if is_ts => {
            token = next;
            continue;
          }
          Contextual::Let => (named || starts_pattern(next), ambiguous),
          Contextual::Interface if is_ts && named => {
            let after = lexer.next().ok()?;
            (
              matches!(
                after.kind,
                TokenKind::LBrace | TokenKind::Less | TokenKind::Extends
              ),
              Certainty::Always,
            )
          }
          Contextual::None if is_ts => match self.ast.source_text(token.span) {
            "declare" => {
              token = next;
              continue;
            }
            "namespace" | "module" if named => {
              let after = lexer.next().ok()?;
              (
                matches!(after.kind, TokenKind::LBrace | TokenKind::Dot),
                Certainty::Always,
              )
            }
            "module" => (next.kind == TokenKind::String, Certainty::Always),
            "type" if named => {
              let after = lexer.next().ok()?;
              (
                matches!(after.kind, TokenKind::Equal | TokenKind::Less),
                ambiguous,
              )
            }
            // `export type { … }`、`export type * from`
            "type" => (
              exported && matches!(next.kind, TokenKind::LBrace | TokenKind::Star),
              Certainty::Always,
            ),
            _ => return None,
          },
          _ => return None,
        },
        _ => return None,
      };
      return starts.then_some(certainty);
    }
  }
}

/// `token` 是否开始绑定模式。
fn starts_pattern(token: Token) -> bool {
  matches!(token.kind, TokenKind::LBrace | TokenKind::LBracket)
}

/// 越过 `@` 之后的 `a.b.c` 与可选的 `(…)`，返回其后的 token。
///
/// 其他形式的装饰器很少见，返回 `None`。`/` 是不是正则、`}` 是否继续模板要由 parser 判断，这里不处理：参数
/// 中有 `/` 或带替换的模板时同样返回 `None`。
fn skip_decorator(lexer: &mut Lexer<'_, '_>) -> Option<Token> {
  let mut token = lexer.next().ok()?;
  loop {
    if !is_name_token(token.kind) {
      return None;
    }
    token = lexer.next().ok()?;
    if token.kind != TokenKind::Dot {
      break;
    }
    token = lexer.next().ok()?;
  }
  if token.kind != TokenKind::LParen {
    return Some(token);
  }
  let mut depth = 1_usize;
  for _ in 0..MAX_DECORATOR_TOKENS {
    match lexer.next().ok()?.kind {
      TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => depth += 1,
      TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => {
        depth -= 1;
        if depth == 0 {
          return lexer.next().ok();
        }
      }
      TokenKind::Slash | TokenKind::SlashEqual | TokenKind::TemplateHead | TokenKind::Eof => {
        return None;
      }
      _ => {}
    }
  }
  None
}
