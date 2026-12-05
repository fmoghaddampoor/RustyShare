use crate::uploader::crypto::sha256_hex;
use crate::uploader::http_client::send_http_request;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const RELEASE_API: &str = "https://api.github.com/repos/GyanD/codexffmpeg/releases/latest";
const RELEASE_DOWNLOAD: &str = "https://github.com/GyanD/codexffmpeg/releases/download/";
const TOOLS: [&str; 2] = ["ffmpeg.exe", "ffprobe.exe"];

pub(crate) fn install_ffmpeg(root: &Path) -> Result<PathBuf, String> {
    let headers = [("User-Agent".to_string(), "RustyShare".to_string())];
    let metadata = send_http_request("GET", RELEASE_API, &headers, &[], 15_000)?;
    if metadata.status != 200 {
        return Err(format!(
            "Could not retrieve FFmpeg release metadata (HTTP {})",
            metadata.status
        ));
    }
    let release: serde_json::Value =
        serde_json::from_slice(&metadata.body).map_err(|e| e.to_string())?;
    let package = release["assets"]
        .as_array()
        .and_then(|assets| {
            assets.iter().find(|asset| {
                asset["name"]
                    .as_str()
                    .is_some_and(|name| name.ends_with("-essentials_build.zip"))
            })
        })
        .ok_or("The FFmpeg release has no Windows essentials ZIP")?;
    let uri = package["browser_download_url"]
        .as_str()
        .filter(|url| url.starts_with(RELEASE_DOWNLOAD))
        .ok_or("The FFmpeg release has no expected download URL")?;
    let digest = package["digest"]
        .as_str()
        .and_then(|value| value.strip_prefix("sha256:"))
        .filter(|hash| hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or("The FFmpeg release has no SHA-256 checksum")?;

    let destination = root.join(digest);
    if TOOLS.iter().all(|name| destination.join(name).is_file()) {
        return Ok(destination.join(TOOLS[0]));
    }
    fs::create_dir_all(root).map_err(|e| format!("Could not create FFmpeg folder: {e}"))?;
    let staging = root.join(uuid::Uuid::new_v4().to_string());
    fs::create_dir(&staging).map_err(|e| format!("Could not stage FFmpeg: {e}"))?;
    let result = (|| {
        let package = send_http_request("GET", uri, &headers, &[], 120_000)?;
        if package.status != 200 || !sha256_hex(&package.body).eq_ignore_ascii_case(digest) {
            return Err("FFmpeg download failed or did not match its release checksum".to_string());
        }
        let archive = staging.join("download.zip");
        fs::write(&archive, package.body).map_err(|e| e.to_string())?;
        let listing = tar()
            .arg("-tf")
            .arg(&archive)
            .output()
            .map_err(|e| e.to_string())?;
        if !listing.status.success() {
            return Err("Could not read the FFmpeg ZIP".into());
        }
        let listing = String::from_utf8_lossy(&listing.stdout);
        for name in TOOLS {
            let suffix = format!("/bin/{name}");
            let member = listing
                .lines()
                .find(|path| path.ends_with(&suffix))
                .ok_or_else(|| format!("The archive does not contain {name}"))?;
            let extracted = tar()
                .arg("-xOf")
                .arg(&archive)
                .arg("--")
                .arg(member)
                .output()
                .map_err(|e| e.to_string())?;
            if !extracted.status.success() || !extracted.stdout.starts_with(b"MZ") {
                return Err(format!("Could not extract {name}"));
            }
            fs::write(staging.join(name), extracted.stdout).map_err(|e| e.to_string())?;
        }
        fs::remove_file(archive).map_err(|e| e.to_string())?;
        match fs::rename(&staging, &destination) {
            Ok(()) => Ok(destination.join(TOOLS[0])),
            Err(_) if TOOLS.iter().all(|name| destination.join(name).is_file()) => {
                Ok(destination.join(TOOLS[0]))
            }
            Err(err) => Err(format!("Could not install FFmpeg: {err}")),
        }
    })();
    for name in TOOLS.into_iter().chain(["download.zip"]) {
        let _ = fs::remove_file(staging.join(name));
    }
    let _ = fs::remove_dir(staging);
    result
}

fn tar() -> Command {
    let mut tar = Command::new("tar.exe");
    tar.creation_flags(0x08000000);
    tar
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "downloads and verifies the current Gyan Windows FFmpeg release"]
    fn verified_ffmpeg_install_runs() {
        let root =
            std::env::temp_dir().join(format!("rustyshare-ffmpeg-test-{}", uuid::Uuid::new_v4()));
        let exe = install_ffmpeg(&root).expect("download and unpack FFmpeg");
        let parent = exe.parent().unwrap();
        for name in TOOLS {
            let status = Command::new(parent.join(name))
                .arg("-version")
                .output()
                .expect("run installed binary");
            assert!(status.status.success());
            fs::remove_file(parent.join(name)).unwrap();
        }
        fs::remove_dir(parent).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
