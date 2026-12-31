//! 设置原生插件在 macOS 与 Windows 上需要的链接参数。

fn main() {
  if std::env::var("CARGO_CFG_TARGET_FAMILY").as_deref() != Ok("wasm") {
    napi_build::setup();
  }
}
