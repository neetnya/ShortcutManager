fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("app.ico");
        res.set_manifest_file("app.manifest");
        res.set("ProductName", "快捷方式管理器");
        res.set("FileDescription", "快捷方式管理器 (Rust + Direct2D)");
        res.set("CompanyName", "Portable");
        res.compile().expect("failed to compile Windows resources");
    }
}
