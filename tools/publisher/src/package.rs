//! Authors RustyShare's Windows Installer package with RustyMsi.
use std::{fs, path::{Path, PathBuf}};
use rusty_msi::{AdditionalFile, Compression, Package, PackageOptions, PrepareAction};
use uuid::uuid;
use super::{BINARIES, ONNX_PAYLOAD, Result, SUBJECT_VERSION, Version, ensure_child};

/// Builds the per-user package with the existing WiX upgrade and application component IDs.
///
/// # Errors
/// Returns filesystem or MSI authoring errors without replacing an existing good installer.
pub(super) fn make_msi(stage: &Path, browser: &Path, binaries: &Path, output: &Path,
    version: Version) -> Result<PathBuf> {
    let msi = stage.join(version.filename());
    let directory = output.join(version.to_string());
    fs::create_dir_all(&directory)?;
    let directory = ensure_child(output, &directory)?;
    let executable = binaries.join(BINARIES[0]);
    let icon = stage.join("RustyShare.ico");
    let version_text = version.to_string();
    let library = std::env::current_exe()?.with_file_name("rustyshare_installer_action.dll");
    let mut paths = vec![(binaries.join(BINARIES[1]), None), (stage.join("ThirdPartyAssetNotices.txt"), None)];
    if version >= Version(0, 2, 5) {
        paths.extend(["manifest.json", "background.js"].map(|name| (browser.join(name), Some("browser"))));
    }
    if version >= SUBJECT_VERSION {
        let subject = stage.join("subject");
        paths.extend(ONNX_PAYLOAD.map(|(_, name)| name).into_iter()
            .chain(["u2netp.onnx", "U2NETP-LICENSE.txt"])
            .map(|name| (subject.join(name), Some("subject"))));
    }
    let files: Vec<_> = paths.iter().map(|(source, directory)| AdditionalFile { source, directory: *directory }).collect();
    rusty_msi::build_with_options(&Package {
        name: "RustyShare",
        publisher: "RustyShare",
        version: &version_text,
        upgrade_code: uuid!("F31B037C-296C-400A-A6C8-708278685593"),
        component_code: uuid!("B4DCE66E-90E0-4B8A-9A9A-0D34B486F5CB"),
        executable: &executable,
        icon: &icon,
    }, &msi, Compression::Smallest, &PackageOptions {
        files: &files,
        prepare: Some(PrepareAction { library: &library, entry: "PrepareRustyShareInstall" }),
        logging: Some(&library),
        embedded_ui: Some(&library),
        launch: true,
        replace_same_version: true,
    })?;
    let final_msi = directory.join(version.filename());
    fs::rename(msi, &final_msi)?;
    Ok(final_msi)
}
