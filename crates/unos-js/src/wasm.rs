//! WebAssembly 的导出函数，由 `js/wasm.mjs` 调用：
//!
//! 1. `input(len)` 返回输入缓冲的地址，把 UTF-8 源码写到那里。需要更大的缓冲时再次调用，已写入的内容保留；
//! 2. `parse(len, options)` 解析其中的前 `len` 字节，返回输出的地址，失败时是空指针；
//! 3. `output_len()` 是输出的字节数。输出在下一次 `parse` 之前有效。
//!
//! 任何一次调用都可能使内存增长，之前在 `memory.buffer` 上建立的视图随之失效。
#![expect(unsafe_code, reason = "导出函数需要 no_mangle；这里没有 unsafe 块")]

use std::cell::RefCell;
use std::ptr;

thread_local! {
  static INPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
  static OUTPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

#[unsafe(no_mangle)]
extern "C" fn input(len: usize) -> *mut u8 {
  INPUT.with_borrow_mut(|input| {
    input.resize(len, 0);
    input.as_mut_ptr()
  })
}

#[unsafe(no_mangle)]
extern "C" fn parse(len: usize, options: u32) -> *const u8 {
  // 先释放上一次的输出；输入在返回时释放，下一次解析可以重复使用这些内存。
  drop(OUTPUT.take());
  let input = INPUT.take();
  let source = input
    .get(..len)
    .and_then(|source| str::from_utf8(source).ok());
  let Some(Ok(wire)) = source.map(|source| crate::parse(source, options)) else {
    return ptr::null();
  };
  OUTPUT.with_borrow_mut(|output| {
    *output = wire;
    output.as_ptr()
  })
}

#[unsafe(no_mangle)]
extern "C" fn output_len() -> usize {
  OUTPUT.with_borrow(Vec::len)
}
