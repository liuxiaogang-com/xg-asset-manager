fn main() {
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=assets/icon.ico");
        println!("cargo:rerun-if-env-changed=RC_PATH");
        winresource::WindowsResource::new()
            .set_icon("assets/icon.ico")
            .set("ProductName", "XG素材管理")
            .set("FileDescription", "XG素材管理")
            .set("InternalName", "com.liuxiaogang.xgassets")
            .set("OriginalFilename", "xg-asset-manager.exe")
            .set("CompanyName", "Liu Xiaogang")
            .set("Comments", "https://www.liuxiaogang.com")
            .compile()
            .expect("Cannot embed Windows application icon and version information");
    }
}
