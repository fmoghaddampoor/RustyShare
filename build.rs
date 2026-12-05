#[path = "installer/icon.rs"]
mod icon;

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=installer/icon.rs");
    println!("cargo:rerun-if-changed=src/tray/app_icon.rs");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return Ok(());
    }

    let path = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("RustyShare.ico");
    icon::write_app_icon(&path)?;
    winresource::WindowsResource::new()
        .set_icon(path.to_str().ok_or(std::io::ErrorKind::InvalidData)?)
        .set("ProductName", "RustyShare")
        .set("FileDescription", "RustyShare")
        .compile_for("rustyshare")
}
