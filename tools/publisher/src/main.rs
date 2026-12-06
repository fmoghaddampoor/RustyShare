#[path = "../../../installer/icon.rs"]
mod installer_icon;

mod package;
use rustyshare_installer_action::{windows, BINARIES, INSTALL_KEY};
use std::error::Error;
use std::fmt;
use std::fs;
use std::io;
use std::os::windows::fs::MetadataExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};
use std::str::FromStr;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const KEEP: usize = 5;
const SUBJECT_VERSION: Version = Version(0, 2, 11);
const ONNX_PACKAGE_URL: &str = "https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime/1.24.4/microsoft.ml.onnxruntime.1.24.4.nupkg";
const ONNX_PACKAGE_SHA256: &str =
    "4b978d5065b85e7004b6c6f60ca494bd978fbe6836cbf0a0b52d82b61ab99638";
const MODEL_URL: &str = "https://github.com/danielgatis/rembg/releases/download/v0.0.0/u2netp.onnx";
const MODEL_SHA256: &str = "309c8469258dda742793dce0ebea8e6dd393174f89934733ecc8b14c76f4ddd8";
const MODEL_LICENSE_URL: &str = "https://raw.githubusercontent.com/NathanUA/U-2-Net/89d9a2e60d4e114de742feb17ea62445f1c9f4e5/LICENSE";
const MODEL_LICENSE_SHA256: &str =
    "c71d239df91726fc519c6eb72d318ec65820627232b2f796219e87dcf35d0ab4";
const ONNX_PAYLOAD: [(&str, &str); 4] = [
    ("runtimes/win-x64/native/onnxruntime.dll", "onnxruntime.dll"),
    (
        "runtimes/win-x64/native/onnxruntime_providers_shared.dll",
        "onnxruntime_providers_shared.dll",
    ),
    ("LICENSE", "ONNX-Runtime-LICENSE.txt"),
    (
        "ThirdPartyNotices.txt",
        "ONNX-Runtime-ThirdPartyNotices.txt",
    ),
];
const BACKGROUND_JS: &str = r#"const HOST = "com.rustyshare.browser";
chrome.runtime.onInstalled.addListener(() => {
  chrome.contextMenus.create({ id: "upload-image", title: "Upload image with RustyShare", contexts: ["image"] });
  chrome.contextMenus.create({ id: "upload-link", title: "Upload link target with RustyShare", contexts: ["link"] });
});
chrome.contextMenus.onClicked.addListener((item) => {
  const url = item.menuItemId === "upload-image" ? item.srcUrl : item.linkUrl;
  if (!url || !/^https?:\/\//.test(url)) {
    chrome.action.setBadgeText({ text: "!" });
    chrome.action.setTitle({ title: "RustyShare accepts HTTP and HTTPS links." });
    return;
  }
  chrome.runtime.sendNativeMessage(HOST, { action: "upload", url }, (reply) => {
    const failure = chrome.runtime.lastError?.message || (!reply?.ok ? reply?.message || "No response from RustyShare" : "");
    chrome.action.setBadgeText({ text: failure ? "!" : "" });
    chrome.action.setTitle({ title: failure || reply.message });
  });
});
"#;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Version(u16, u16, u16);

impl From<(u16, u16, u16)> for Version {
    fn from((major, minor, patch): (u16, u16, u16)) -> Self {
        Self(major, minor, patch)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

impl FromStr for Version {
    type Err = Box<dyn Error>;
    fn from_str(text: &str) -> Result<Self> {
        let numbers: Vec<u16> = text
            .split('.')
            .map(str::parse)
            .collect::<std::result::Result<_, _>>()?;
        let [major, minor, patch] = numbers.as_slice() else {
            return Err("Expected a three-part version".into());
        };
        let version = Self(*major, *minor, *patch);
        if *major > 255 || *minor > 255 || version.to_string() != text {
            return Err("Version must use the Windows Installer three-part numeric format".into());
        }
        Ok(version)
    }
}

impl Version {
    fn bump(self, part: &str) -> Result<Self> {
        let next = match part {
            "none" => self,
            "patch" => Self(
                self.0,
                self.1,
                self.2.checked_add(1).ok_or("Patch version overflow")?,
            ),
            "minor" => Self(
                self.0,
                self.1.checked_add(1).ok_or("Minor version overflow")?,
                0,
            ),
            "major" => Self(self.0.checked_add(1).ok_or("Major version overflow")?, 0, 0),
            _ => return Err("--bump must be patch, minor, major, or none".into()),
        };
        next.to_string().parse()
    }

    fn filename(self) -> String {
        format!("RustyShare-{self}-x64.msi")
    }
}

fn main() -> Result<()> {
    let root = canonical(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))?;
    let mut output = None;
    let mut skip_build = false;
    let mut local = false;
    let mut bump = None;
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--skip-build") => skip_build = true,
            Some("--local") => local = true,
            Some("--bump") => {
                bump = Some(
                    args.next()
                        .ok_or("Missing bump value")?
                        .into_string()
                        .map_err(|_| "Invalid bump value")?,
                );
            }
            Some("--publish-root") => {
                output = Some(PathBuf::from(
                    args.next().ok_or("Missing publish directory")?,
                ))
            }
            Some("--help" | "-h") => {
                println!("cargo run --manifest-path tools/publisher/Cargo.toml -- [--local] [--bump patch|minor|major|none] [--skip-build] [--publish-root PATH]");
                return Ok(());
            }
            _ => return Err(format!("Unknown option {}", arg.to_string_lossy()).into()),
        }
    }
    let bump = bump
        .as_deref()
        .unwrap_or(if local { "none" } else { "patch" });
    if local && bump != "none" {
        return Err("--local builds the current version and requires --bump none".into());
    }
    if skip_build && bump != "none" {
        return Err("--skip-build requires --bump none".into());
    }
    let branch = if local {
        None
    } else {
        Some(git_text(&root, &["symbolic-ref", "--short", "HEAD"])?)
    };
    let output = output.unwrap_or_else(|| {
        root.join(if local {
            "target/local-installer"
        } else {
            "publish"
        })
    });
    fs::create_dir_all(&output)?;
    let output = canonical(&output)?;
    if output == root {
        return Err(
            "Publish root must be a dedicated subdirectory or external output folder".into(),
        );
    }
    let release = root.join("target/release");
    let manifest_path = root.join("Cargo.toml");
    let manifest = fs::read_to_string(&manifest_path)?;
    let line = manifest
        .lines()
        .find(|line| line.starts_with("version = \""))
        .ok_or("Cargo.toml does not contain a package version")?;
    let current: Version = line
        .trim_start_matches("version = \"")
        .trim_end_matches('"')
        .parse()?;
    let mut version = current.bump(bump)?;
    if bump != "none" {
        while output.join(version.to_string()).exists()
            || output.join(format!("RustyShare_v{version}")).exists()
        {
            version = version.bump("patch")?;
        }
    }
    if current != version {
        fs::write(
            manifest_path,
            manifest.replacen(line, &format!("version = \"{version}\""), 1),
        )?;
        println!("Bumped RustyShare from v{current} to v{version}.");
    }
    if !skip_build {
        let mut cargo = Command::new("cargo");
        cargo
            .args(["build", "--release", "--bins", "-j", "1"])
            .current_dir(&root);
        if current == version {
            cargo.arg("--locked");
        }
        run(&mut cargo, "Cargo release build")?;
    }
    let built = Version::from(windows::product_version(&release.join(BINARIES[0]))?);
    if built != version {
        return Err(format!("Expected a v{version} executable, found v{built}").into());
    }

    let stage = root.join("target/installer-tools").join(unique("publish"));
    fs::create_dir_all(&stage)?;
    installer_icon::write_app_icon(&stage.join("RustyShare.ico"))?;
    stage_asset_notices(&root, &stage)?;
    let browser = stage.join("browser");
    fs::create_dir(&browser)?;
    fs::copy(
        root.join("browser/manifest.json"),
        browser.join("manifest.json"),
    )?;
    fs::write(browser.join("background.js"), BACKGROUND_JS)?;
    if version >= SUBJECT_VERSION {
        stage_subject_assets(&root.join("target/installer-tools"), &stage.join("subject"))?;
    }
    let package = package::make_msi(&stage, &browser, &release, &output, version)?;
    if local {
        install(&package, &stage, &release, version)?;
        remove_stage(&stage)?;
        println!("Local installer {}", package.display());
        return Ok(());
    }
    let folders = release_folders(&output)?;
    let mut kept: Vec<Version> = folders.iter().map(|folder| folder.version).collect();
    kept.sort_unstable();
    kept.dedup();
    kept.reverse();
    kept.truncate(KEEP);
    if !kept.contains(&version) {
        return Err(format!("v{version} is outside the five retained releases").into());
    }
    for &previous in &kept {
        if output
            .join(previous.to_string())
            .join(previous.filename())
            .is_file()
        {
            continue;
        }
        let legacy = output.join(format!("RustyShare_v{previous}"));
        verify_legacy(&legacy, previous)?;
        println!("Converting retained RustyShare v{previous} to MSI.");
        package::make_msi(&stage, &browser, &legacy, &output, previous)?;
    }
    install(&package, &stage, &release, version)?;
    for folder in release_folders(&output)? {
        if folder.legacy || !kept.contains(&folder.version) {
            remove_release(&output, &folder.path)?;
        }
    }
    let legacy_pointer = output.join("installer");
    if legacy_pointer.join("RustyShare-Setup.exe").is_file() {
        ensure_child(&output, &legacy_pointer)?;
        fs::remove_file(legacy_pointer.join("RustyShare-Setup.exe"))?;
        if fs::read_dir(&legacy_pointer)?.next().is_none() {
            fs::remove_dir(legacy_pointer)?;
        }
    }
    remove_stage(&stage)?;
    println!("Published {}", package.display());
    println!(
        "Retained releases: {}",
        kept.iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    );
    if let Some(branch) = branch {
        commit_and_push(&root, &output, &branch, version)?;
    }
    Ok(())
}

fn remove_stage(stage: &Path) -> Result<()> {
    ensure_child(
        &canonical(stage.parent().ok_or("Invalid staging parent")?)?,
        stage,
    )?;
    fs::remove_dir_all(stage)?;
    Ok(())
}

struct ReleaseFolder {
    path: PathBuf,
    version: Version,
    legacy: bool,
}

fn release_folders(output: &Path) -> Result<Vec<ReleaseFolder>> {
    let mut releases = Vec::new();
    for entry in fs::read_dir(output)? {
        let entry = entry?;
        if !entry.metadata()?.is_dir() {
            continue;
        }
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let legacy = name.starts_with("RustyShare_v");
        if let Ok(version) = name.trim_start_matches("RustyShare_v").parse() {
            releases.push(ReleaseFolder {
                path: entry.path(),
                version,
                legacy,
            });
        }
    }
    Ok(releases)
}

fn ensure_child(parent: &Path, path: &Path) -> Result<PathBuf> {
    let resolved = canonical(path)?;
    if resolved.parent() != Some(parent)
        || fs::symlink_metadata(path)?.file_attributes() & 0x400 != 0
    {
        return Err(format!("Refusing to modify unexpected directory {}", path.display()).into());
    }
    Ok(resolved)
}

fn canonical(path: &Path) -> io::Result<PathBuf> {
    let absolute = path.canonicalize()?;
    let text = absolute.to_string_lossy();
    if let Some(network) = text.strip_prefix(r"\\?\UNC\") {
        return Ok(PathBuf::from(format!(r"\\{network}")));
    }
    if let Some(disk) = text.strip_prefix(r"\\?\") {
        return Ok(PathBuf::from(disk));
    }
    Ok(absolute)
}

fn remove_release(output: &Path, directory: &Path) -> Result<()> {
    fs::remove_dir_all(ensure_child(output, directory)?)?;
    println!("Removed {}", directory.display());
    Ok(())
}

fn verify_legacy(folder: &Path, version: Version) -> Result<()> {
    let manifest = fs::read_to_string(folder.join("BUILD_INFO.txt"))?;
    if !manifest
        .lines()
        .any(|line| line == format!("Version: {version}"))
    {
        return Err(format!("Incorrect historical version in {}", folder.display()).into());
    }
    for file in BINARIES {
        let digest = sha256(&folder.join(file))?;
        if !manifest.lines().any(|line| {
            line.starts_with(file)
                && line
                    .to_ascii_lowercase()
                    .ends_with(&format!("(sha256: {digest})"))
        }) {
            return Err(format!(
                "Historical checksum mismatch for {file} in {}",
                folder.display()
            )
            .into());
        }
    }
    Ok(())
}

/// Caches a release input only after its SHA-256 matches the reviewed version.
fn download_verified(
    cache: &Path,
    name: &str,
    url: &str,
    expected_hash: &str,
    label: &str,
) -> Result<PathBuf> {
    let destination = cache.join(name);
    if !destination.is_file() || sha256(&destination)? != expected_hash {
        let incoming = cache.join(unique("asset-download"));
        run(
            Command::new("curl.exe")
                .args([
                    "--fail",
                    "--location",
                    "--silent",
                    "--show-error",
                    "--retry",
                    "2",
                    "--max-time",
                    "120",
                    url,
                ])
                .arg("--output")
                .arg(&incoming),
            label,
        )?;
        if sha256(&incoming)? != expected_hash {
            let _ = fs::remove_file(&incoming);
            return Err(format!("{label} download did not match the pinned checksum").into());
        }
        fs::rename(incoming, &destination)?;
    }
    Ok(destination)
}

fn stage_subject_assets(cache: &Path, target: &Path) -> Result<()> {
    let package = download_verified(
        cache,
        "onnxruntime-1.24.4.nupkg",
        ONNX_PACKAGE_URL,
        ONNX_PACKAGE_SHA256,
        "ONNX Runtime",
    )?;
    let model = download_verified(
        cache,
        "u2netp.onnx",
        MODEL_URL,
        MODEL_SHA256,
        "U2NETP model",
    )?;
    let license = download_verified(
        cache,
        "U2NETP-LICENSE.txt",
        MODEL_LICENSE_URL,
        MODEL_LICENSE_SHA256,
        "U2NETP license",
    )?;
    fs::create_dir(target)?;
    run(
        Command::new("tar.exe")
            .arg("-xf")
            .arg(package)
            .arg("-C")
            .arg(target)
            .args(ONNX_PAYLOAD.map(|(source, _)| source)),
        "ONNX Runtime extraction",
    )?;
    for (source, destination) in ONNX_PAYLOAD {
        fs::rename(target.join(source), target.join(destination))?;
    }
    fs::copy(model, target.join("u2netp.onnx"))?;
    fs::copy(license, target.join("U2NETP-LICENSE.txt"))?;
    Ok(())
}

fn stage_asset_notices(root: &Path, stage: &Path) -> Result<()> {
    let fonts = root.join("assets/fonts");
    let mut notices = fs::read_to_string(fonts.join("README.md"))?;
    for name in [
        "Inter-OFL.txt",
        "RobotoMono-OFL.txt",
        "SourceSerif4-OFL.txt",
        "egui-Hack-Regular.txt",
        "egui-OFL.txt",
        "egui-UFL.txt",
        "egui-emoji-icon-font-mit-license.txt",
    ] {
        notices.push_str(&format!("\n\n{name}\n\n"));
        notices.push_str(&fs::read_to_string(fonts.join(name))?);
    }
    for (name, source, license) in [
        (
            "kamadak-exif 0.6.2",
            "https://crates.io/crates/kamadak-exif/0.6.2",
            "kamadak-exif-LICENSE.txt",
        ),
        (
            "mutate_once 0.1.2",
            "https://crates.io/crates/mutate_once/0.1.2",
            "mutate_once-LICENSE.txt",
        ),
    ] {
        notices.push_str(&format!("\n\n{name}\n{source}\n\n"));
        notices.push_str(&fs::read_to_string(root.join("assets").join(license))?);
    }
    notices.push_str("\n\n");
    notices.push_str(&fs::read_to_string(root.join("assets/SFTP-Notices.txt"))?);
    fs::write(stage.join("ThirdPartyAssetNotices.txt"), notices)?;
    Ok(())
}

fn install(package: &Path, stage: &Path, release: &Path, version: Version) -> Result<()> {
    let mut log = rusty_msi::installer_log::new_path("RustyShare")?;
    let mut code = None;
    for attempt in 0..3 {
        let result = Command::new("msiexec.exe")
            .arg("/i")
            .arg(package)
            .args(["/qn", "/norestart", "/L*v"])
            .arg(&log)
            .creation_flags(0x08000000)
            .status()?;
        code = result.code();
        if code != Some(1618) || attempt == 2 {
            break;
        }
        log = rusty_msi::installer_log::new_path("RustyShare")?;
        thread::sleep(Duration::from_secs(5));
    }
    if code != Some(0) {
        return Err(format!("MSI installation returned {code:?}. Log: {}", log.display()).into());
    }
    println!("Installer log {}", log.display());
    let directory = windows::registry_path(INSTALL_KEY, "Path")
        .ok_or("Installer did not register RustyShare")?;
    let exe = directory.join(BINARIES[0]);
    if Version::from(windows::product_version(&exe)?) != version {
        return Err("Installed executable version mismatch".into());
    }
    for name in BINARIES {
        if sha256(&directory.join(name))? != sha256(&release.join(name))? {
            return Err(format!(
                "Installed {name} differs from the current build. Log: {}",
                log.display()
            )
            .into());
        }
    }
    let notices = "ThirdPartyAssetNotices.txt";
    if sha256(&directory.join(notices))? != sha256(&stage.join(notices))? {
        return Err("Installed asset notices differ from the package".into());
    }
    if version >= Version(0, 2, 5) {
        for name in ["manifest.json", "background.js"] {
            let relative = Path::new("browser").join(name);
            if sha256(&directory.join(&relative))? != sha256(&stage.join(&relative))? {
                return Err(format!("Installed browser asset differs from the package: {name}").into());
            }
        }
    }
    if version >= SUBJECT_VERSION {
        for name in ONNX_PAYLOAD
            .map(|(_, name)| name)
            .into_iter()
            .chain(["u2netp.onnx", "U2NETP-LICENSE.txt"])
        {
            if sha256(&directory.join("subject").join(name))?
                != sha256(&stage.join("subject").join(name))?
            {
                return Err(format!(
                    "Installed subject-removal asset differs from the package: {name}"
                )
                .into());
            }
        }
    }
    let mut running = Vec::new();
    for _ in 0..20 {
        running = windows::installed_processes(std::slice::from_ref(&exe))?;
        if !running.is_empty() {
            break;
        }
        thread::sleep(Duration::from_millis(250));
    }
    if running.is_empty() {
        let mut child = Command::new(&exe).current_dir(directory).spawn()?;
        thread::sleep(Duration::from_secs(1));
        running = windows::installed_processes(std::slice::from_ref(&exe))?;
        if running.is_empty() {
            let status = child.try_wait()?;
            return Err(format!(
                "RustyShare did not stay running after installation ({status:?}). Log: {}",
                log.display()
            )
            .into());
        }
    }
    windows::notify_shortcuts(&exe);
    println!(
        "Installed and opened RustyShare v{version} (process {}).",
        running[0]
    );
    Ok(())
}

fn commit_and_push(root: &Path, output: &Path, branch: &str, version: Version) -> Result<()> {
    let mut add = Command::new("git");
    add.current_dir(root).args(["add", "--all"]);
    if let Ok(relative) = output.strip_prefix(root) {
        let relative = relative.to_string_lossy().replace('\\', "/");
        let ignored = Command::new("git")
            .current_dir(root)
            .args(["check-ignore", "-q", "--", &relative])
            .status()?;
        if ignored.code() == Some(1) {
            add.args(["--", ".", &format!(":(top,exclude,literal){relative}")]);
        } else {
            require_success(ignored, "Git ignore check")?;
        }
    }
    run(&mut add, "Git staging")?;
    let staged = Command::new("git")
        .current_dir(root)
        .args(["diff", "--cached", "--quiet"])
        .status()?;
    if staged.code() == Some(1) {
        run(
            Command::new("git").current_dir(root).args([
                "commit",
                "-m",
                &format!("Publish RustyShare v{version}"),
            ]),
            "Git commit",
        )?;
    } else {
        require_success(staged, "Git staged diff")?;
    }
    let remote = git_text(
        root,
        &["config", "--get", &format!("branch.{branch}.remote")],
    );
    let target = git_text(
        root,
        &["config", "--get", &format!("branch.{branch}.merge")],
    );
    let mut push = Command::new("git");
    push.current_dir(root).arg("push");
    if let (Ok(remote), Ok(target)) = (remote, target) {
        push.arg(remote).arg(format!("HEAD:{target}"));
    } else {
        push.args(["--set-upstream", "origin", branch]);
    }
    run(&mut push, "Git push")
}

fn sha256(path: &Path) -> Result<String> {
    let output = Command::new("certutil.exe")
        .arg("-hashfile")
        .arg(path)
        .arg("SHA256")
        .output()?;
    require_success(output.status, "SHA-256")?;
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
        .find(|line| line.len() == 64 && line.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_ascii_lowercase)
        .ok_or_else(|| format!("No SHA-256 for {}", path.display()).into())
}

fn git_text(root: &Path, args: &[&str]) -> Result<String> {
    let result = Command::new("git").current_dir(root).args(args).output()?;
    require_success(result.status, "Git lookup")?;
    Ok(String::from_utf8(result.stdout)?.trim().to_owned())
}

fn unique(label: &str) -> String {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("{label}-{}-{stamp}", std::process::id())
}



fn run(command: &mut Command, label: &str) -> Result<()> {
    require_success(command.status()?, label)
}

fn require_success(status: ExitStatus, label: &str) -> Result<()> {
    if status.success() {
        Ok(())
    } else {
        Err(format!("{label} failed ({status})").into())
    }
}
