fn main() {
    static_vcruntime::metabuild();
    println!("cargo:rerun-if-changed=cli.rc");
    println!("cargo:rerun-if-changed=cli.manifest");
    println!("cargo:rerun-if-changed=../icons/icon.ico");
    embed_resource::compile("cli.rc", embed_resource::NONE).manifest_required().unwrap();
}
