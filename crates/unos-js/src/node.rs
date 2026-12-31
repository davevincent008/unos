//! Node.js 原生插件。

use napi::Env;
use napi::bindgen_prelude::Uint8ArraySlice;
use napi_derive::napi;

/// 解析源码，返回 wire 数据。
///
/// 结果复制到由 V8 分配的内存。直接交出 `Vec` 可以少一次复制，但那样的外部内存要等回到事件循环才释放，在同步循环
/// 中解析许多文件时，占用会涨到全部结果之和。
///
/// # Errors
///
/// 选项无效，或语法树过大、无法编码时返回错误。源码中的错误写在 wire 数据里。
#[napi(catch_unwind)]
pub fn parse(env: &Env, source: String, options: u32) -> napi::Result<Uint8ArraySlice<'_>> {
  let wire = crate::parse(&source, options).map_err(napi::Error::from_reason)?;
  Uint8ArraySlice::copy_from(env, wire)
}
