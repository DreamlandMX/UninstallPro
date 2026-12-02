//! UninstallPro-cli.exe：控制台程序，逻辑都在主库的 `cli` 模块里。

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(uninstallpro_lib::cli_main(args));
}
