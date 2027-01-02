//! `next_into` 的快路径与完整的 `next_slow` 逐项对照：两者对任何输入都应给出相同的 token、游标与诊断。
//! 具体 token 的预期由其余词法测试给出，它们都经过快路径。

use super::Lexer;
use crate::ast::Span;
use crate::parser::ParseError;
use crate::parser::identifier::Contextual;
use crate::parser::lexer::{IS_ID_PART, Token, ends_ascii_name};
use crate::parser::token_kind::TokenKind;

type Fields = (TokenKind, Span, bool, bool, Contextual);

fn fields(token: Token) -> Fields {
  (
    token.kind,
    token.span,
    token.line_break_before,
    token.contains_escape,
    token.contextual,
  )
}

/// 从 `lexer` 的当前位置扫描一次，返回 token 与扫描后的游标，或诊断。
fn scan(mut lexer: Lexer<'_, '_>, slow: bool) -> Result<(Fields, usize), ParseError> {
  let mut token = Token::EOF_AT_START;
  if slow {
    let start = lexer.cursor();
    lexer.next_slow(&mut token, start, false)?;
  } else {
    lexer.next_into(&mut token)?;
  }
  Ok((fields(token), lexer.cursor()))
}

type Configure = for<'src, 'arena> fn(Lexer<'src, 'arena>) -> Lexer<'src, 'arena>;

/// 逐个 token 对照直到源码末尾或出错，返回 token 数。
///
/// 快路径在源码末尾附近会提前改走慢路径，所以另外补上一段不影响前面 token 的空白再对照一次。
fn assert_paths_agree(source: &str, configure: Configure) -> usize {
  let padded = format!("{source}{}", " ".repeat(64));
  assert_paths_agree_exactly(&padded, configure);
  assert_paths_agree_exactly(source, configure)
}

fn assert_paths_agree_exactly(source: &str, configure: Configure) -> usize {
  let mut lexer = configure(Lexer::new(source));
  let mut count = 0;
  loop {
    assert_eq!(
      scan(lexer.clone(), false),
      scan(lexer.clone(), true),
      "{source:?} at {}",
      lexer.cursor()
    );
    match lexer.next() {
      Ok(token) if token.kind != TokenKind::Eof => count += 1,
      _ => return count,
    }
  }
}

#[test]
fn fast_path_agrees_with_slow_path_on_every_byte_triple() {
  // 单独成为 token 与否只取决于前两个字节；第三个字节检验快路径没有多读或少读。
  let third = " =>.?*/!-<_a0\n\\\"";
  for first in 0..0x80u8 {
    for second in 0..0x80u8 {
      for third in third.bytes() {
        let source: String = [first, second, third].map(char::from).iter().collect();
        assert_paths_agree(&source, |lexer| lexer);
        assert_paths_agree(&source, |lexer| {
          lexer.with_html_comments(true).with_decorators(true)
        });
      }
    }
  }
}

#[test]
fn fast_path_agrees_with_slow_path_after_trivia() {
  let trivia = [
    "",
    " ",
    "  ",
    "\t",
    " \t",
    "\n",
    "\r\n",
    "\n\n",
    "\n  ",
    "\n\t \t",
    "\n         ",
    "\n \n  \n",
    "\u{2028}",
    "\u{A0}",
    "/**/",
    "/*\n*/",
    "//x\n",
  ];
  let tokens = [
    "", "a", "ab", "if", "async", "a1$_", "é", "aé", "a\\u0062", "\\u0061b", "0", "0.5", "1n",
    "42", "+", "++", "=>", "...", ".5", "?.", "?.5", "'s'", "`t`", "#p", "}", "-->", "<!--", "/",
  ];
  for before in trivia {
    for token in tokens {
      for after in ["", " ", "\n", ";", "é", "\\", "b", "0", "="] {
        let source = format!("{before}{token}{after}");
        assert_paths_agree(&source, |lexer| lexer);
        assert_paths_agree(&source, |lexer| lexer.with_html_comments(true));
      }
    }
  }
}

#[test]
fn identifiers_of_every_length_end_at_the_right_byte() {
  // 名称从不同偏移开始、有不同长度，边界会落在 16、64 字节块的每个位置和源码末尾。
  for offset in [0, 1, 15, 16, 17, 62, 63, 64, 65] {
    for len in 1..=130 {
      let name = "a".repeat(len);
      for after in ["", " ", "+b", ".c", "é", "\\u0062", "\u{2028}x"] {
        let source = format!("{}{name}{after}", ";".repeat(offset));
        assert!(assert_paths_agree(&source, |lexer| lexer) > offset);
        if !matches!(after, "é" | "\\u0062") {
          let token = Lexer::new(&source).at_offset(offset).next().unwrap();
          assert_eq!(token.span, Span::new(offset, offset + len), "{source:?}");
        }
      }
    }
  }
}

#[test]
fn rescanning_after_moving_the_cursor_gives_the_same_tokens() {
  // 试探回溯把游标移回之前的 token 边界（`parser::checkpoint`），lexer 中的缓存不能影响结果。
  // 名称逐个变长，使源码中没有与缓存块等长的重复。
  let source: String = (1..=40)
    .map(|len| format!("{} δ{len}=>x.y+", "ab".repeat(len)))
    .collect();
  let mut lexer = Lexer::new(&source);
  let mut expected = vec![];
  loop {
    let start = lexer.cursor();
    let token = lexer.next().unwrap();
    expected.push((start, fields(token)));
    if token.kind == TokenKind::Eof {
      break;
    }
  }
  // 以不同步长前后跳转，使每次扫描之前的缓存都来自别处。
  for step in [1, 3, 7, 11, 50] {
    for i in 0..expected.len() {
      let (start, token) = expected[(i * step) % expected.len()];
      lexer.reset_to(start);
      assert_eq!(fields(lexer.next().unwrap()), token);
    }
  }
}

#[test]
fn block_and_table_name_classes_agree() {
  for byte in 0..=u8::MAX {
    assert_eq!(
      ends_ascii_name(byte),
      !IS_ID_PART[usize::from(byte)],
      "{byte:#04x}"
    );
  }
}

#[test]
fn bodies_of_every_length_end_at_the_right_byte() {
  // 字符串、注释、模板与私有名称的主体成块扫描，结束的字节会落在块中每个位置和源码末尾。
  // `\u{2026}` 与 LS、PS 的首字节相同，但不是行终止符。
  for len in 0..=40 {
    for filler in ["x", "\u{2026}", "\u{AC}"] {
      let body = filler.repeat(len);
      for source in [
        format!("'{body}'"),
        format!("\"{body}\""),
        format!("`{body}`"),
        format!("/*{body}*/"),
        format!("/*{body}\n{body}*/"),
        format!("/*{body}\u{2029}{body}*/"),
        format!("//{body}\n"),
        format!("//{body}\u{2028}"),
      ] {
        for after in ["", "b"] {
          let text = format!("{source}{after}");
          assert_paths_agree(&text, |lexer| lexer);
          let token = Lexer::new(&text).next().unwrap();
          let trivia = source.starts_with('/');
          let (start, end) = match (trivia, after) {
            (true, _) => (source.len(), text.len()),
            (false, _) => (0, source.len()),
          };
          assert_eq!(token.span, Span::new(start, end), "{text:?}");
          let breaks = source.contains(['\n', '\u{2028}', '\u{2029}']);
          assert_eq!(token.line_break_before, breaks, "{text:?}");
        }
      }
      for unterminated in ["'", "\"", "`", "/*"] {
        let text = format!("{unterminated}{body}");
        assert!(Lexer::new(&text).next().is_err(), "{text:?}");
      }
    }
    for escaped in ["'x\\n", "'x\\'", "#p", "#\\u0061", "#a\u{E9}"] {
      assert_paths_agree(&format!("{escaped}{}';", "a".repeat(len)), |lexer| lexer);
    }
  }
}
