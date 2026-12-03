fn main() {
    const ICON: &str = "icons/arcade-go.ico";
    println!("cargo:rerun-if-changed={ICON}");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set("ProductName", "Arcade-Go")
            .set("FileDescription", "Arcade-Go 谱面编辑器")
            .set("OriginalFilename", "Arcade-Go.exe")
            .set_icon(ICON)
            .compile()
            .expect("embed Arcade-Go executable icon");
    }
}
