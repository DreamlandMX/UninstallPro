fn main() {
    let mut attrs = tauri_build::Attributes::new();

    // 发布版启动即要求管理员权限。开发版不加：否则 `tauri dev` 在普通终端里启动会失败（错误 740）。
    if std::env::var("PROFILE").as_deref() == Ok("release") {
        attrs = attrs.windows_attributes(
            tauri_build::WindowsAttributes::new().app_manifest(include_str!("app.manifest")),
        );
    }
    println!("cargo:rerun-if-changed=app.manifest");
    // 上面那行会让 cargo 只盯着列出的文件；图标也要列上，否则换了图标 exe 里还是旧的。
    println!("cargo:rerun-if-changed=icons/icon.ico");

    tauri_build::try_build(attrs).expect("failed to run tauri-build");
}
