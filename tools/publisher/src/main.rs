mod windows;

use std::error::Error;
use std::ffi::OsString;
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
const BINARIES: [&str; 2] = ["rustyshare.exe", "rustyshare-mcp.exe"];
const INSTALL_KEY: &str = r"Software\RustyShare\Installer";
const LEGACY_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{3CC56F62-8A49-4963-80B3-CF95F68F5B05}_is1";
const WIX_SHA256: &str = "6ac824e1642d6f7277d0ed7ea09411a508f6116ba6fae0aa5f2c7daa2ff43d31";
const WIX_URL: &str =
    "https://github.com/wixtoolset/wix3/releases/download/wix3141rtm/wix314-binaries.zip";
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
    let mut output = root.join("publish");
    let mut wix = std::env::var_os("RUSTYSHARE_WIX_DIR").map(PathBuf::from);
    let mut skip_build = false;
    let mut bump = "patch".to_string();
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--skip-build") => skip_build = true,
            Some("--bump") => {
                bump = args
                    .next()
                    .ok_or("Missing bump value")?
                    .into_string()
                    .map_err(|_| "Invalid bump value")?
            }
            Some("--wix-dir") => {
                wix = Some(PathBuf::from(args.next().ok_or("Missing WiX directory")?))
            }
            Some("--publish-root") => {
                output = PathBuf::from(args.next().ok_or("Missing publish directory")?)
            }
            Some("--help" | "-h") => {
                println!("cargo run --manifest-path tools/publisher/Cargo.toml -- [--bump patch|minor|major|none] [--skip-build] [--publish-root PATH] [--wix-dir PATH]");
                return Ok(());
            }
            _ => return Err(format!("Unknown option {}", arg.to_string_lossy()).into()),
        }
    }
    if skip_build && bump != "none" {
        return Err("--skip-build requires --bump none".into());
    }
    let branch = git_text(&root, &["symbolic-ref", "--short", "HEAD"])?;
    fs::create_dir_all(&output)?;
    let output = canonical(&output)?;
    if output == root {
        return Err(
            "Publish root must be a dedicated subdirectory or external output folder".into(),
        );
    }
    let wix = match wix {
        Some(dir) => canonical(&dir)?,
        None => wix_tools(&root)?,
    };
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
    let mut version = current.bump(&bump)?;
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
        run(
            Command::new("cargo")
                .args(["build", "--release"])
                .current_dir(&root),
            "Cargo release build",
        )?;
    }
    let built = windows::product_version(&release.join(BINARIES[0]))?;
    if built != version {
        return Err(format!("Expected a v{version} executable, found v{built}").into());
    }

    let stage = root.join("target/installer-tools").join(unique("publish"));
    fs::create_dir_all(&stage)?;
    let browser = stage.join("browser");
    fs::create_dir(&browser)?;
    fs::copy(
        root.join("browser/manifest.json"),
        browser.join("manifest.json"),
    )?;
    fs::write(browser.join("background.js"), BACKGROUND_JS)?;
    let package = make_msi(&root, &wix, &stage, &browser, &release, &output, version)?;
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
        make_msi(&root, &wix, &stage, &browser, &legacy, &output, previous)?;
    }
    install(&package, version)?;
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
    ensure_child(
        &canonical(stage.parent().ok_or("Invalid staging parent")?)?,
        &stage,
    )?;
    fs::remove_dir_all(&stage)?;
    println!("Published {}", package.display());
    println!(
        "Retained releases: {}",
        kept.iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    );
    commit_and_push(&root, &output, &branch, version)?;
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

fn wix_tools(root: &Path) -> Result<PathBuf> {
    let cache = root.join("target/installer-tools");
    let tools = cache.join("wix-3.14.1");
    if tools.join("candle.exe").is_file() && tools.join("light.exe").is_file() {
        return Ok(tools);
    }
    fs::create_dir_all(&tools)?;
    let zip = cache.join("wix-3.14.1.zip");
    if !zip.is_file() || sha256(&zip)? != WIX_SHA256 {
        let incoming = cache.join(unique("wix-download"));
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
                    WIX_URL,
                ])
                .arg("--output")
                .arg(&incoming),
            "WiX download",
        )?;
        if sha256(&incoming)? != WIX_SHA256 {
            return Err("WiX download did not match the pinned checksum".into());
        }
        if zip.exists() {
            fs::remove_file(&zip)?;
        }
        fs::rename(incoming, &zip)?;
    }
    run(
        Command::new("tar.exe")
            .arg("-xf")
            .arg(zip)
            .arg("-C")
            .arg(&tools),
        "WiX extraction",
    )?;
    Ok(tools)
}

fn make_msi(
    root: &Path,
    wix: &Path,
    stage: &Path,
    browser: &Path,
    binaries: &Path,
    output: &Path,
    version: Version,
) -> Result<PathBuf> {
    let object = stage.join(format!("{version}.wixobj"));
    let msi = stage.join(version.filename());
    let installer = root.join("installer");
    let supports_browser = if version >= Version(0, 2, 5) {
        "yes"
    } else {
        "no"
    };
    run(
        Command::new(wix.join("candle.exe"))
            .args(["-nologo", "-wx", "-arch", "x64"])
            .arg(format!("-dAppVersion={version}"))
            .arg(definition("AppExecutable", &binaries.join(BINARIES[0])))
            .arg(definition("McpExecutable", &binaries.join(BINARIES[1])))
            .arg(definition("AppIcon", &installer.join("RustyShare.ico")))
            .arg(definition("BrowserDir", browser))
            .arg(format!("-dIncludeBrowser={supports_browser}"))
            .arg("-out")
            .arg(&object)
            .arg(installer.join("RustyShare.wxs")),
        "WiX compiler",
    )?;
    // ICE91 assumes machine scope. ICE61 warns about deliberate same-version reinstalls.
    run(
        Command::new(wix.join("light.exe"))
            .args([
                "-nologo",
                "-wx",
                "-sice:ICE91",
                "-sice:ICE61",
                "-ext",
                "WixUIExtension",
                "-ext",
                "WixUtilExtension",
            ])
            .arg("-out")
            .arg(&msi)
            .arg(object),
        "WiX linker",
    )?;
    let directory = output.join(version.to_string());
    fs::create_dir_all(&directory)?;
    let directory = ensure_child(output, &directory)?;
    let final_msi = directory.join(version.filename());
    fs::copy(msi, &final_msi)?;
    Ok(final_msi)
}

fn install(package: &Path, version: Version) -> Result<()> {
    let local =
        PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is unavailable")?);
    let mut known = vec![local.join("Programs/RustyShare")];
    known.extend(windows::registry_path(INSTALL_KEY, "Path"));
    known.extend(windows::registry_path(LEGACY_KEY, "InstallLocation"));
    let files = known
        .iter()
        .flat_map(|path| BINARIES.map(|name| path.join(name)))
        .collect::<Vec<_>>();
    windows::close_installed_processes(&files)?;
    let log = std::env::temp_dir().join(format!("{}.log", unique("RustyShare-setup")));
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
        thread::sleep(Duration::from_secs(5));
    }
    if code != Some(0) {
        return Err(format!("MSI installation returned {code:?}. Log: {}", log.display()).into());
    }
    let directory = windows::registry_path(INSTALL_KEY, "Path")
        .ok_or("Installer did not register RustyShare")?;
    let exe = directory.join(BINARIES[0]);
    if windows::product_version(&exe)? != version {
        return Err("Installed executable version mismatch".into());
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
        running.push(Command::new(&exe).current_dir(directory).spawn()?.id());
    }
    windows::notify_shortcuts(&exe);
    println!(
        "Installed and opened RustyShare v{version} (process {}).",
        running[0]
    );
    let _ = fs::remove_file(log);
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

fn definition(name: &str, value: &Path) -> OsString {
    let mut argument = OsString::from(format!("-d{name}="));
    argument.push(value.as_os_str());
    argument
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
