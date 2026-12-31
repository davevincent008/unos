//! 只读的 JSON 解析，只覆盖快照与本仓库输出用到的部分。
//!
//! 字符串存成 WTF-8：快照中有孤立代理项的转义（`\ud800`），不能存成 `str`。

use std::borrow::Cow;

#[derive(Clone, Debug, PartialEq)]
pub enum Json<'a> {
  Null,
  Bool(bool),
  Number(f64),
  String(Cow<'a, [u8]>),
  Array(Vec<Json<'a>>),
  Object(Vec<(&'a str, Json<'a>)>),
}

impl<'a> Json<'a> {
  /// 解析一份完整的 JSON，错误是出错处的字节偏移与原因。
  pub fn parse(text: &'a str) -> Result<Self, String> {
    let mut parser = Parser { text, at: 0 };
    let value = parser.value()?;
    parser.space();
    if parser.at == text.len() {
      Ok(value)
    } else {
      Err(parser.error("多余的内容"))
    }
  }

  /// 对象的字段。
  pub fn get(&self, key: &str) -> Option<&Json<'a>> {
    match self {
      Self::Object(fields) => fields.iter().find(|(k, _)| *k == key).map(|(_, v)| v),
      _ => None,
    }
  }

  /// 不含孤立代理项的字符串。
  pub fn as_str(&self) -> Option<&str> {
    match self {
      Self::String(bytes) => str::from_utf8(bytes).ok(),
      _ => None,
    }
  }
}

struct Parser<'a> {
  text: &'a str,
  at: usize,
}

impl<'a> Parser<'a> {
  fn error(&self, reason: &str) -> String {
    format!("JSON 第 {} 字节：{reason}", self.at)
  }

  fn peek(&self) -> Option<u8> {
    self.text.as_bytes().get(self.at).copied()
  }

  fn space(&mut self) {
    while let Some(b' ' | b'\n' | b'\r' | b'\t') = self.peek() {
      self.at += 1;
    }
  }

  fn take(&mut self, byte: u8) -> bool {
    self.space();
    let found = self.peek() == Some(byte);
    self.at += usize::from(found);
    found
  }

  fn expect(&mut self, byte: u8) -> Result<(), String> {
    if self.take(byte) {
      Ok(())
    } else {
      Err(self.error(&format!("缺少 {:?}", char::from(byte))))
    }
  }

  fn word(&mut self, word: &str, value: Json<'a>) -> Result<Json<'a>, String> {
    if self.text[self.at..].starts_with(word) {
      self.at += word.len();
      Ok(value)
    } else {
      Err(self.error("无法识别的值"))
    }
  }

  fn value(&mut self) -> Result<Json<'a>, String> {
    self.space();
    match self.peek() {
      Some(b'{') => self.object(),
      Some(b'[') => self.array(),
      Some(b'"') => Ok(Json::String(self.string()?)),
      Some(b'n') => self.word("null", Json::Null),
      Some(b't') => self.word("true", Json::Bool(true)),
      Some(b'f') => self.word("false", Json::Bool(false)),
      _ => self.number(),
    }
  }

  fn object(&mut self) -> Result<Json<'a>, String> {
    self.at += 1;
    let mut fields = Vec::new();
    if self.take(b'}') {
      return Ok(Json::Object(fields));
    }
    loop {
      self.space();
      let Cow::Borrowed(key) = self.string()? else {
        return Err(self.error("键中有转义"));
      };
      let key = str::from_utf8(key).map_err(|_| self.error("键不是 UTF-8"))?;
      self.expect(b':')?;
      fields.push((key, self.value()?));
      if !self.take(b',') {
        self.expect(b'}')?;
        return Ok(Json::Object(fields));
      }
    }
  }

  fn array(&mut self) -> Result<Json<'a>, String> {
    self.at += 1;
    let mut items = Vec::new();
    if self.take(b']') {
      return Ok(Json::Array(items));
    }
    loop {
      items.push(self.value()?);
      if !self.take(b',') {
        self.expect(b']')?;
        return Ok(Json::Array(items));
      }
    }
  }

  fn number(&mut self) -> Result<Json<'a>, String> {
    let rest = &self.text[self.at..];
    let len = rest
      .bytes()
      .position(|byte| !matches!(byte, b'0'..=b'9' | b'+' | b'-' | b'.' | b'e' | b'E'))
      .unwrap_or(rest.len());
    let value = rest[..len].parse();
    let value = value.map_err(|_| self.error("无法识别的值"))?;
    self.at += len;
    Ok(Json::Number(value))
  }

  fn string(&mut self) -> Result<Cow<'a, [u8]>, String> {
    if self.peek() != Some(b'"') {
      return Err(self.error("缺少字符串"));
    }
    self.at += 1;
    let bytes = self.text.as_bytes();
    let mut out: Cow<'a, [u8]> = Cow::Borrowed(&[]);
    loop {
      let start = self.at;
      let run = bytes[start..]
        .iter()
        .position(|byte| matches!(byte, b'"' | b'\\'));
      self.at += run.ok_or_else(|| self.error("字符串没有结束"))?;
      let run = &bytes[start..self.at];
      if out.is_empty() {
        out = Cow::Borrowed(run);
      } else {
        out.to_mut().extend_from_slice(run);
      }
      self.at += 1;
      if bytes[self.at - 1] == b'"' {
        return Ok(out);
      }
      self.escape(out.to_mut())?;
    }
  }

  /// 反斜杠之后的部分。
  fn escape(&mut self, out: &mut Vec<u8>) -> Result<(), String> {
    let byte = self.peek().ok_or_else(|| self.error("转义没有结束"))?;
    self.at += 1;
    let simple = match byte {
      b'"' | b'\\' | b'/' => byte,
      b'b' => 0x08,
      b'f' => 0x0C,
      b'n' => b'\n',
      b'r' => b'\r',
      b't' => b'\t',
      b'u' => return self.unicode_escape(out),
      _ => return Err(self.error("无法识别的转义")),
    };
    out.push(simple);
    Ok(())
  }

  fn hex4(&mut self) -> Result<u32, String> {
    let digits = self.text.get(self.at..self.at + 4);
    let value = digits.and_then(|digits| u32::from_str_radix(digits, 16).ok());
    let value = value.ok_or_else(|| self.error("\\u 之后不是四位十六进制"))?;
    self.at += 4;
    Ok(value)
  }

  /// 成对的代理项合成一个字符，孤立的写成 WTF-8 的三个字节。
  fn unicode_escape(&mut self, out: &mut Vec<u8>) -> Result<(), String> {
    let unit = self.hex4()?;
    let mut code = unit;
    if (0xD800..0xDC00).contains(&unit) && self.text[self.at..].starts_with("\\u") {
      let resume = self.at;
      self.at += 2;
      let low = self.hex4()?;
      if (0xDC00..0xE000).contains(&low) {
        code = 0x1_0000 + ((unit - 0xD800) << 10) + (low - 0xDC00);
      } else {
        self.at = resume;
      }
    }
    match char::from_u32(code) {
      Some(ch) => out.extend_from_slice(ch.encode_utf8(&mut [0; 4]).as_bytes()),
      None => {
        let byte = |shift: u32| u8::try_from(code >> shift & 0x3F | 0x80).unwrap_or_default();
        out.extend_from_slice(&[0xED, byte(6), byte(0)]);
      }
    }
    Ok(())
  }
}
