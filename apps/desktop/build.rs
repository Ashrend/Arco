fn main() {
    const ICON: &str = "icons/arco.ico";
    println!("cargo:rerun-if-changed={ICON}");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set("ProductName", "Arco")
            .set("FileDescription", "Arco 谱面编辑器")
            .set("OriginalFilename", "Arco.exe")
            .set_icon(ICON)
            .compile()
            .expect("embed Arco executable icon");
    }
}
