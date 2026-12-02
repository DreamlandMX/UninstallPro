fn main() {
    // tauri 的模拟运行时用到 TaskDialogIndirect，只有 6.0 版通用控件里有；
    // 测试程序没有 tauri 的清单，要自己声明这条依赖，否则一启动就报 STATUS_ENTRYPOINT_NOT_FOUND。
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rustc-link-arg-tests=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-tests=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
        );
    }
}
