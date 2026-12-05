fn main() -> std::io::Result<()> {
    let icon = "installer/RustyShare.ico";
    println!("cargo:rerun-if-changed={icon}");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return Ok(());
    }

    winresource::WindowsResource::new()
        .set_icon(icon)
        .set("ProductName", "RustyShare")
        .set("FileDescription", "RustyShare")
        .compile_for("rustyshare")
}
