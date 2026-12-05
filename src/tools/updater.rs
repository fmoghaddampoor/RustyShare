use crate::uploader::crypto::{sha256_hex, url_encode};
use crate::uploader::http_client::send_http_request;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::fs;
use std::path::{Path, PathBuf};

/// Supported web reverse-image search engines (ShareX Image Search Parity).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReverseSearchEngine {
    GoogleLens,
    TinEye,
    BingVisual,
}

impl ReverseSearchEngine {
    /// Returns all supported reverse-image search engines.
    pub fn all() -> &'static [ReverseSearchEngine] {
        &[
            ReverseSearchEngine::GoogleLens,
            ReverseSearchEngine::TinEye,
            ReverseSearchEngine::BingVisual,
        ]
    }

    /// Display name.
    pub fn label(self) -> &'static str {
        match self {
            ReverseSearchEngine::GoogleLens => "Google Lens",
            ReverseSearchEngine::TinEye => "TinEye",
            ReverseSearchEngine::BingVisual => "Bing Visual Search",
        }
    }
}

/// Builds a reverse-image search lookup URL for a publicly uploaded `image_url`.
pub fn reverse_image_search_url(image_url: &str, engine: ReverseSearchEngine) -> String {
    let encoded = url_encode(image_url.trim());
    match engine {
        ReverseSearchEngine::GoogleLens => format!("https://lens.google.com/uploadbyurl?url={encoded}"),
        ReverseSearchEngine::TinEye => format!("https://tineye.com/search?url={encoded}"),
        ReverseSearchEngine::BingVisual => {
            format!("https://www.bing.com/images/search?view=detailv2&iss=sbi&q=imgurl:{encoded}")
        }
    }
}

/// Summary returned after checking GitHub Releases for a newer RustyShare build.
#[derive(Debug, Clone)]
pub struct UpdateCheckInfo {
    pub current_version: String,
    pub latest_version: String,
    pub is_newer: bool,
    pub release_url: String,
    pub asset_download_url: Option<String>,
    pub asset_name: Option<String>,
    pub installer_sha256: Option<String>,
    pub notes_summary: String,
}

/// Parses and compares two semver strings (`0.2.1` vs `v0.3.0`).
pub fn compare_semver(current: &str, latest: &str) -> Ordering {
    let parse = |s: &str| -> (u64, u64, u64) {
        let clean = s.trim().trim_start_matches(['v', 'V']);
        let clean = clean.split('-').next().unwrap_or(clean);
        let mut parts = clean.split('.').map(|p| p.parse::<u64>().unwrap_or(0));
        (
            parts.next().unwrap_or(0),
            parts.next().unwrap_or(0),
            parts.next().unwrap_or(0),
        )
    };
    parse(current).cmp(&parse(latest))
}

/// Queries the GitHub Releases API (`owner/repo`) for the latest release metadata.
pub fn check_github_latest_release(repo: &str) -> Result<UpdateCheckInfo, String> {
    let clean_repo = repo.trim().trim_matches('/');
    if clean_repo.is_empty() {
        return Err("GitHub repository slug cannot be empty".to_string());
    }
    let url = format!("https://api.github.com/repos/{clean_repo}/releases/latest");
    let headers = vec![
        ("Accept".to_string(), "application/vnd.github+json".to_string()),
        ("User-Agent".to_string(), "RustyShare-Updater".to_string()),
    ];
    let resp = send_http_request("GET", &url, &headers, &[], 15_000)?;
    if !(200..300).contains(&resp.status) {
        return Err(format!("GitHub API HTTP {}: {}", resp.status, resp.body_text()));
    }
    let json: serde_json::Value = serde_json::from_slice(&resp.body)
        .map_err(|err| format!("Invalid GitHub release JSON: {err}"))?;
    let tag = json
        .get("tag_name")
        .and_then(|v| v.as_str())
        .unwrap_or("0.0.0")
        .to_string();
    let release_url = json
        .get("html_url")
        .and_then(|v| v.as_str())
        .unwrap_or("https://github.com")
        .to_string();
    let notes_summary = json
        .get("body")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .lines()
        .take(5)
        .collect::<Vec<_>>()
        .join("\n");

    let mut asset_download_url = None;
    let mut asset_name = None;
    let mut installer_sha256 = None;
    let version = tag.trim_start_matches(['v', 'V']);
    let installer_names = [
        format!("RustyShare-{version}-x64.msi"),
        format!("RustyShare-Setup-{version}.exe"),
    ];
    let asset_prefix = format!("https://github.com/{clean_repo}/releases/download/");
    if let Some(assets) = json.get("assets").and_then(|v| v.as_array()) {
        'installers: for setup_name in &installer_names {
            for a in assets {
                if let (Some(name), Some(dl)) = (
                    a.get("name").and_then(|v| v.as_str()),
                    a.get("browser_download_url").and_then(|v| v.as_str()),
                ) {
                    if name != setup_name || !dl.starts_with(&asset_prefix) || !dl.ends_with(&format!("/{setup_name}")) {
                        continue;
                    }
                    asset_name = Some(name.to_string());
                    asset_download_url = Some(dl.to_string());
                    installer_sha256 = a["digest"].as_str().and_then(|digest| digest.strip_prefix("sha256:"))
                        .filter(|hash| hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
                        .map(str::to_string);
                    break 'installers;
                }
            }
        }
    }

    let current_version = env!("CARGO_PKG_VERSION").to_string();
    let is_newer = compare_semver(&current_version, &tag) == Ordering::Less;
    Ok(UpdateCheckInfo {
        current_version,
        latest_version: tag.trim_start_matches(['v', 'V']).to_string(),
        is_newer,
        release_url,
        asset_download_url,
        asset_name,
        installer_sha256,
        notes_summary,
    })
}

pub(crate) fn launch_installer(path: &Path) -> std::io::Result<()> {
    use std::process::Command;
    let is_msi = path.extension().and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("msi"));
    if is_msi {
        let system_root = std::env::var_os("SystemRoot").map(PathBuf::from)
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "Windows system directory is unavailable"))?;
        Command::new(system_root.join("System32").join("msiexec.exe")).arg("/i").arg(path).spawn()?;
    } else {
        Command::new(path).spawn()?;
    }
    Ok(())
}

pub(crate) fn download_verified_installer(info: &UpdateCheckInfo) -> Result<PathBuf, String> {
    let url = info.asset_download_url.as_deref().ok_or("The release has no Windows installer")?;
    let hash = info.installer_sha256.as_deref().ok_or("GitHub did not provide an installer checksum")?;
    let headers = vec![("User-Agent".to_string(), "RustyShare-Updater".to_string())];
    let response = send_http_request("GET", url, &headers, &[], 90_000)?;
    if response.status != 200 {
        return Err(format!("Installer download returned HTTP {}", response.status));
    }
    if !sha256_hex(&response.body).eq_ignore_ascii_case(hash) {
        return Err("Downloaded installer did not match the GitHub checksum".to_string());
    }
    let name = info.asset_name.as_deref().ok_or("Release installer name is missing")?;
    let directory = std::env::temp_dir().join(format!("RustyShare-update-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&directory).map_err(|err| format!("Failed to create update directory: {err}"))?;
    let output = directory.join(name);
    fs::write(&output, &response.body).map_err(|err| format!("Failed to save the verified installer: {err}"))?;
    Ok(output)
}

/// Downloads a GitHub release asset URL into `dest_file` (following standard HTTP download).
pub fn download_release_asset(url: &str, dest_file: &Path) -> Result<PathBuf, String> {
    let headers = vec![("User-Agent".to_string(), "RustyShare-Updater".to_string())];
    let resp = send_http_request("GET", url, &headers, &[], 90_000)?;
    if !(200..300).contains(&resp.status) {
        return Err(format!("Download HTTP {}", resp.status));
    }
    if let Some(parent) = dest_file.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("Failed to create download dir {}: {err}", parent.display()))?;
    }
    fs::write(dest_file, &resp.body)
        .map_err(|err| format!("Failed to save update file {}: {err}", dest_file.display()))?;
    Ok(dest_file.to_path_buf())
}
