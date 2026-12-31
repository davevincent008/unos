//! Node.js 原生插件。

use napi::bindgen_prelude::Uint8Array;
use napi_derive::napi;

/// 解析源码，返回 wire 数据。结果由 JavaScript 直接使用，不复制。
///
/// # Errors
///
/// 选项无效，或语法树过大、无法编码时返回错误。源码中的错误写在 wire 数据里。
#[napi(catch_unwind)]
pub fn parse(source: String, options: u32) -> napi::Result<Uint8Array> {
  crate::parse(&source, options)
    .map(Uint8Array::from)
    .map_err(napi::Error::from_reason)
}
