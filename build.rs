fn main() {
    // Windows 默认 1MB 栈对 GPUI 的 debug 渲染栈帧偏小，预留更大的栈以免栈溢出。
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rustc-link-arg-bins=/STACK:16777216");
    }
}
