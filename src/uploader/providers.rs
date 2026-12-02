use crate::uploader::crypto::{base64_encode, sign_s3_v4_put, url_encode};
use crate::uploader::http_client::{build_multipart_form, send_http_request};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;

const CREATE_NO_WINDOW: u32 = 0x08000000;

/// Cloud, code-paste, FTP, or custom HTTP destination provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum UploaderProvider {
    #[default]
    None,
    Imgur,
    S3Compatible,
    FtpSftp,
    Dropbox,
    OneDrive,
    GoogleDrive,
    GitHubGist,
    Pastebin,
    CustomHttp,
}

impl UploaderProvider {
    /// Returns all supported uploader providers in UI order.
    pub fn all() -> &'static [UploaderProvider] {
        &[
            UploaderProvider::None,
            UploaderProvider::Imgur,
            UploaderProvider::S3Compatible,
            UploaderProvider::FtpSftp,
            UploaderProvider::Dropbox,
            UploaderProvider::OneDrive,
            UploaderProvider::GoogleDrive,
            UploaderProvider::GitHubGist,
            UploaderProvider::Pastebin,
            UploaderProvider::CustomHttp,
        ]
    }

    /// Display label for dropdowns.
    pub fn label(self) -> &'static str {
        match self {
            UploaderProvider::None => "Disabled (Local only)",
            UploaderProvider::Imgur => "Imgur",
            UploaderProvider::S3Compatible => "Amazon S3 / Cloudflare R2",
            UploaderProvider::FtpSftp => "FTP / FTPS / SFTP",
            UploaderProvider::Dropbox => "Dropbox",
            UploaderProvider::OneDrive => "Microsoft OneDrive",
            UploaderProvider::GoogleDrive => "Google Drive",
            UploaderProvider::GitHubGist => "GitHub Gist",
            UploaderProvider::Pastebin => "Pastebin",
            UploaderProvider::CustomHttp => "Custom HTTP / REST",
        }
    }
}

/// Transport protocol for FTP/FTPS/SFTP uploads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FtpProtocol {
    #[default]
    Ftp,
    Ftps,
    Sftp,
}

impl FtpProtocol {
    /// URL scheme prefix used when invoking `curl.exe`.
    pub fn scheme(self) -> &'static str {
        match self {
            FtpProtocol::Ftp => "ftp",
            FtpProtocol::Ftps => "ftps",
            FtpProtocol::Sftp => "sftp",
        }
    }
}

/// Payload encoding for custom HTTP/REST uploaders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CustomHttpBodyMode {
    #[default]
    MultipartForm,
    RawBinary,
}

/// Persisted uploader configuration covering all ShareX destinations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UploaderSettings {
    pub provider: UploaderProvider,
    // Imgur
    pub imgur_client_id: String,
    pub imgur_bearer_token: String,
    // S3 / R2
    pub s3_endpoint_url: String,
    pub s3_bucket: String,
    pub s3_region: String,
    pub s3_access_key: String,
    pub s3_secret_key: String,
    pub s3_key_prefix: String,
    pub s3_public_base_url: String,
    // FTP / SFTP
    pub ftp_protocol: FtpProtocol,
    pub ftp_host: String,
    pub ftp_port: u16,
    pub ftp_username: String,
    pub ftp_password: String,
    pub ftp_remote_dir: String,
    pub ftp_public_base_url: String,
    // OAuth Bearer Token Providers (Dropbox / OneDrive / Google Drive / GitHub Gist)
    pub dropbox_access_token: String,
    pub dropbox_folder: String,
    pub onedrive_access_token: String,
    pub onedrive_folder: String,
    pub gdrive_access_token: String,
    pub gdrive_folder_id: String,
    pub github_gist_token: String,
    pub github_gist_public: bool,
    // Pastebin
    pub pastebin_api_dev_key: String,
    pub pastebin_expire: String,
    // Custom HTTP / REST
    pub custom_url: String,
    pub custom_method: String,
    pub custom_headers: String,
    pub custom_body_mode: CustomHttpBodyMode,
    pub custom_form_field: String,
    pub custom_json_path: String,
    pub custom_url_prefix: String,
}

impl Default for UploaderSettings {
    fn default() -> Self {
        Self {
            provider: UploaderProvider::None,
            imgur_client_id: String::new(),
            imgur_bearer_token: String::new(),
            s3_endpoint_url: "https://s3.amazonaws.com".to_string(),
            s3_bucket: String::new(),
            s3_region: "us-east-1".to_string(),
            s3_access_key: String::new(),
            s3_secret_key: String::new(),
            s3_key_prefix: "rustyshare".to_string(),
            s3_public_base_url: String::new(),
            ftp_protocol: FtpProtocol::Sftp,
            ftp_host: String::new(),
            ftp_port: 22,
            ftp_username: String::new(),
            ftp_password: String::new(),
            ftp_remote_dir: "/uploads".to_string(),
            ftp_public_base_url: String::new(),
            dropbox_access_token: String::new(),
            dropbox_folder: "/RustyShare".to_string(),
            onedrive_access_token: String::new(),
            onedrive_folder: "RustyShare".to_string(),
            gdrive_access_token: String::new(),
            gdrive_folder_id: String::new(),
            github_gist_token: String::new(),
            github_gist_public: false,
            pastebin_api_dev_key: String::new(),
            pastebin_expire: "1M".to_string(),
            custom_url: String::new(),
            custom_method: "POST".to_string(),
            custom_headers: String::new(),
            custom_body_mode: CustomHttpBodyMode::MultipartForm,
            custom_form_field: "file".to_string(),
            custom_json_path: "url".to_string(),
            custom_url_prefix: String::new(),
        }
    }
}

/// Optional URL shortener applied automatically to uploaded URLs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum UrlShortenerProvider {
    #[default]
    None,
    TinyUrl,
    IsGd,
    CleanUri,
    Custom,
}

impl UrlShortenerProvider {
    /// Returns all supported URL shorteners.
    pub fn all() -> &'static [UrlShortenerProvider] {
        &[
            UrlShortenerProvider::None,
            UrlShortenerProvider::TinyUrl,
            UrlShortenerProvider::IsGd,
            UrlShortenerProvider::CleanUri,
            UrlShortenerProvider::Custom,
        ]
    }

    /// Display label.
    pub fn label(self) -> &'static str {
        match self {
            UrlShortenerProvider::None => "Disabled",
            UrlShortenerProvider::TinyUrl => "TinyURL",
            UrlShortenerProvider::IsGd => "is.gd",
            UrlShortenerProvider::CleanUri => "CleanURI",
            UrlShortenerProvider::Custom => "Custom GET Endpoint",
        }
    }
}

/// URL shortener settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UrlShortenerSettings {
    pub provider: UrlShortenerProvider,
    pub custom_url_template: String,
    pub custom_json_path: String,
}

impl Default for UrlShortenerSettings {
    fn default() -> Self {
        Self {
            provider: UrlShortenerProvider::None,
            custom_url_template: "https://tinyurl.com/api-create.php?url={url}".to_string(),
            custom_json_path: String::new(),
        }
    }
}

/// Result returned when an upload (and optional URL shortening) completes.
#[derive(Debug, Clone)]
pub struct UploadOutcome {
    pub provider_name: String,
    pub direct_url: String,
    pub shortened_url: Option<String>,
    pub final_url: String,
}

/// Extracts a string value from a parsed JSON object using a dot-separated path (e.g. `data.link`).
pub fn extract_json_path(value: &serde_json::Value, dot_path: &str) -> Option<String> {
    let trimmed = dot_path.trim();
    if trimmed.is_empty() {
        return value.as_str().map(|s| s.to_string());
    }
    let mut current = value;
    for segment in trimmed.split('.') {
        if let Ok(idx) = segment.parse::<usize>() {
            current = current.get(idx)?;
        } else {
            current = current.get(segment)?;
        }
    }
    match current {
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// Uploads `file_path` to the configured destination and optionally shortens the resulting URL.
pub fn upload_file_with_settings(
    file_path: &Path,
    settings: &UploaderSettings,
    shortener: &UrlShortenerSettings,
) -> Result<UploadOutcome, String> {
    if settings.provider == UploaderProvider::None {
        return Err("No uploader destination configured in Settings -> Uploaders & Watch".to_string());
    }
    let file_bytes = fs::read(file_path)
        .map_err(|err| format!("Failed to read file for upload ({}): {err}", file_path.display()))?;
    let file_name = file_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("capture.bin")
        .to_string();
    let mime = guess_mime_type(file_path);

    let direct_url = match settings.provider {
        UploaderProvider::None => unreachable!(),
        UploaderProvider::Imgur => upload_imgur(&file_name, mime, &file_bytes, settings)?,
        UploaderProvider::S3Compatible => upload_s3(&file_name, mime, &file_bytes, settings)?,
        UploaderProvider::FtpSftp => upload_ftp_curl(file_path, &file_name, settings)?,
        UploaderProvider::Dropbox => upload_dropbox(&file_name, &file_bytes, settings)?,
        UploaderProvider::OneDrive => upload_onedrive(&file_name, mime, &file_bytes, settings)?,
        UploaderProvider::GoogleDrive => upload_google_drive(&file_name, mime, &file_bytes, settings)?,
        UploaderProvider::GitHubGist => upload_github_gist(&file_name, &file_bytes, settings)?,
        UploaderProvider::Pastebin => upload_pastebin(&file_name, &file_bytes, settings)?,
        UploaderProvider::CustomHttp => upload_custom_http(&file_name, mime, &file_bytes, settings)?,
    };

    let shortened_url = if shortener.provider != UrlShortenerProvider::None {
        Some(shorten_url(&direct_url, shortener)?)
    } else {
        None
    };
    let final_url = shortened_url.clone().unwrap_or_else(|| direct_url.clone());

    Ok(UploadOutcome {
        provider_name: settings.provider.label().to_string(),
        direct_url,
        shortened_url,
        final_url,
    })
}

/// Shortens `long_url` using the configured URL shortener service.
pub fn shorten_url(long_url: &str, settings: &UrlShortenerSettings) -> Result<String, String> {
    let encoded = url_encode(long_url);
    match settings.provider {
        UrlShortenerProvider::None => Ok(long_url.to_string()),
        UrlShortenerProvider::TinyUrl => {
            let url = format!("https://tinyurl.com/api-create.php?url={encoded}");
            let resp = send_http_request("GET", &url, &[], &[], 15_000)?;
            ensure_http_ok(&resp, "TinyURL")?;
            Ok(resp.body_text().trim().to_string())
        }
        UrlShortenerProvider::IsGd => {
            let url = format!("https://is.gd/create.php?format=simple&url={encoded}");
            let resp = send_http_request("GET", &url, &[], &[], 15_000)?;
            ensure_http_ok(&resp, "is.gd")?;
            Ok(resp.body_text().trim().to_string())
        }
        UrlShortenerProvider::CleanUri => {
            let body = format!("url={encoded}");
            let headers = vec![(
                "Content-Type".to_string(),
                "application/x-www-form-urlencoded".to_string(),
            )];
            let resp = send_http_request(
                "POST",
                "https://cleanuri.com/api/v1/shorten",
                &headers,
                body.as_bytes(),
                15_000,
            )?;
            ensure_http_ok(&resp, "CleanURI")?;
            let json: serde_json::Value = serde_json::from_slice(&resp.body)
                .map_err(|err| format!("CleanURI invalid JSON: {err}"))?;
            extract_json_path(&json, "result_url")
                .ok_or_else(|| "CleanURI response missing result_url".to_string())
        }
        UrlShortenerProvider::Custom => {
            let tmpl = settings.custom_url_template.trim();
            if tmpl.is_empty() {
                return Err("Custom URL shortener template is empty".to_string());
            }
            let url = if tmpl.contains("{url}") {
                tmpl.replace("{url}", &encoded)
            } else {
                format!("{tmpl}{encoded}")
            };
            let resp = send_http_request("GET", &url, &[], &[], 15_000)?;
            ensure_http_ok(&resp, "Custom Shortener")?;
            let path = settings.custom_json_path.trim();
            if path.is_empty() {
                Ok(resp.body_text().trim().to_string())
            } else {
                let json: serde_json::Value = serde_json::from_slice(&resp.body)
                    .map_err(|err| format!("Custom shortener invalid JSON: {err}"))?;
                extract_json_path(&json, path)
                    .ok_or_else(|| format!("Custom shortener JSON missing '{path}'"))
            }
        }
    }
}

/// Runs a configured external CLI command template asynchronously after capture (`%file%`, `%dir%`, `%name%`).
pub fn run_external_cli_action(cmd_template: &str, file_path: &Path) -> Result<(), String> {
    let trimmed = cmd_template.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    let file_str = file_path.to_string_lossy();
    let dir_str = file_path
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let name_str = file_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("");
    let expanded = trimmed
        .replace("%file%", &file_str)
        .replace("%dir%", &dir_str)
        .replace("%name%", name_str);

    Command::new("cmd.exe")
        .args(["/C", &expanded])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|err| format!("Failed to spawn post-capture command: {err}"))?;
    Ok(())
}

fn upload_imgur(
    file_name: &str,
    mime: &str,
    file_bytes: &[u8],
    settings: &UploaderSettings,
) -> Result<String, String> {
    let auth = if !settings.imgur_bearer_token.trim().is_empty() {
        format!("Bearer {}", settings.imgur_bearer_token.trim())
    } else if !settings.imgur_client_id.trim().is_empty() {
        format!("Client-ID {}", settings.imgur_client_id.trim())
    } else {
        return Err("Imgur requires either Client ID or Access Token".to_string());
    };
    let (content_type, body) = build_multipart_form("image", file_name, mime, file_bytes, &[]);
    let headers = vec![
        ("Authorization".to_string(), auth),
        ("Content-Type".to_string(), content_type),
    ];
    let resp = send_http_request(
        "POST",
        "https://api.imgur.com/3/image",
        &headers,
        &body,
        45_000,
    )?;
    ensure_http_ok(&resp, "Imgur")?;
    let json: serde_json::Value =
        serde_json::from_slice(&resp.body).map_err(|err| format!("Imgur JSON parse error: {err}"))?;
    extract_json_path(&json, "data.link")
        .ok_or_else(|| format!("Imgur response missing data.link: {}", resp.body_text()))
}

fn upload_s3(
    file_name: &str,
    mime: &str,
    file_bytes: &[u8],
    settings: &UploaderSettings,
) -> Result<String, String> {
    let endpoint = settings.s3_endpoint_url.trim().trim_end_matches('/');
    let bucket = settings.s3_bucket.trim().trim_matches('/');
    let access_key = settings.s3_access_key.trim();
    let secret_key = settings.s3_secret_key.trim();
    if endpoint.is_empty() || bucket.is_empty() || access_key.is_empty() || secret_key.is_empty() {
        return Err("S3 / R2 requires endpoint URL, bucket, access key, and secret key".to_string());
    }
    let prefix = settings.s3_key_prefix.trim().trim_matches('/');
    let object_key = if prefix.is_empty() {
        file_name.to_string()
    } else {
        format!("{prefix}/{file_name}")
    };
    let canonical_uri = format!("/{bucket}/{object_key}");
    let full_url = format!("{endpoint}{canonical_uri}");
    let host = endpoint
        .strip_prefix("https://")
        .or_else(|| endpoint.strip_prefix("http://"))
        .and_then(|rest| rest.split('/').next())
        .unwrap_or("s3.amazonaws.com");
    let region = if settings.s3_region.trim().is_empty() {
        "us-east-1"
    } else {
        settings.s3_region.trim()
    };
    let amz_date = Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
    let (auth, x_date, x_sha) = sign_s3_v4_put(
        host,
        &canonical_uri,
        region,
        access_key,
        secret_key,
        file_bytes,
        &amz_date,
    );
    let headers = vec![
        ("Authorization".to_string(), auth),
        ("x-amz-date".to_string(), x_date),
        ("x-amz-content-sha256".to_string(), x_sha),
        ("Content-Type".to_string(), mime.to_string()),
    ];
    let resp = send_http_request("PUT", &full_url, &headers, file_bytes, 60_000)?;
    ensure_http_ok(&resp, "S3 / R2")?;

    let public_base = settings.s3_public_base_url.trim().trim_end_matches('/');
    if public_base.is_empty() {
        Ok(full_url)
    } else {
        Ok(format!("{public_base}/{object_key}"))
    }
}

fn upload_ftp_curl(
    file_path: &Path,
    file_name: &str,
    settings: &UploaderSettings,
) -> Result<String, String> {
    let host = settings.ftp_host.trim();
    if host.is_empty() {
        return Err("FTP/SFTP host is required".to_string());
    }
    let remote_dir = settings.ftp_remote_dir.trim().trim_matches('/');
    let remote_path = if remote_dir.is_empty() {
        file_name.to_string()
    } else {
        format!("{remote_dir}/{file_name}")
    };
    let port = if settings.ftp_port == 0 {
        match settings.ftp_protocol {
            FtpProtocol::Ftp | FtpProtocol::Ftps => 21,
            FtpProtocol::Sftp => 22,
        }
    } else {
        settings.ftp_port
    };
    let target_url = format!(
        "{}://{}:{}/{}",
        settings.ftp_protocol.scheme(),
        host,
        port,
        remote_path
    );
    let mut cmd = Command::new("curl.exe");
    cmd.args(["-sS", "--fail", "-T"])
        .arg(file_path)
        .arg(&target_url)
        .creation_flags(CREATE_NO_WINDOW);
    if !settings.ftp_username.trim().is_empty() {
        cmd.args([
            "-u",
            &format!("{}:{}", settings.ftp_username.trim(), settings.ftp_password),
        ]);
    }
    let output = cmd
        .output()
        .map_err(|err| format!("Failed to invoke curl.exe for FTP/SFTP: {err}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("FTP/SFTP upload failed: {}", stderr.trim()));
    }
    let base = settings.ftp_public_base_url.trim().trim_end_matches('/');
    if base.is_empty() {
        Ok(target_url)
    } else {
        Ok(format!("{base}/{file_name}"))
    }
}

fn upload_dropbox(
    file_name: &str,
    file_bytes: &[u8],
    settings: &UploaderSettings,
) -> Result<String, String> {
    let token = settings.dropbox_access_token.trim();
    if token.is_empty() {
        return Err("Dropbox OAuth access token is required".to_string());
    }
    let folder = settings.dropbox_folder.trim().trim_matches('/');
    let remote_path = if folder.is_empty() {
        format!("/{file_name}")
    } else {
        format!("/{folder}/{file_name}")
    };
    let api_arg = serde_json::json!({
        "path": remote_path,
        "mode": "add",
        "autorename": true,
        "mute": false,
    })
    .to_string();
    let up_headers = vec![
        ("Authorization".to_string(), format!("Bearer {token}")),
        ("Dropbox-API-Arg".to_string(), api_arg),
        ("Content-Type".to_string(), "application/octet-stream".to_string()),
    ];
    let up_resp = send_http_request(
        "POST",
        "https://content.dropboxapi.com/2/files/upload",
        &up_headers,
        file_bytes,
        60_000,
    )?;
    ensure_http_ok(&up_resp, "Dropbox upload")?;

    let share_body = serde_json::json!({ "path": remote_path }).to_string();
    let share_headers = vec![
        ("Authorization".to_string(), format!("Bearer {token}")),
        ("Content-Type".to_string(), "application/json".to_string()),
    ];
    let share_resp = send_http_request(
        "POST",
        "https://api.dropboxapi.com/2/sharing/create_shared_link_with_settings",
        &share_headers,
        share_body.as_bytes(),
        20_000,
    )?;
    ensure_http_ok(&share_resp, "Dropbox share link")?;
    let json: serde_json::Value = serde_json::from_slice(&share_resp.body)
        .map_err(|err| format!("Dropbox share JSON error: {err}"))?;
    extract_json_path(&json, "url")
        .ok_or_else(|| "Dropbox response missing url".to_string())
}

fn upload_onedrive(
    file_name: &str,
    mime: &str,
    file_bytes: &[u8],
    settings: &UploaderSettings,
) -> Result<String, String> {
    let token = settings.onedrive_access_token.trim();
    if token.is_empty() {
        return Err("OneDrive OAuth access token is required".to_string());
    }
    let folder = settings.onedrive_folder.trim().trim_matches('/');
    let item_path = if folder.is_empty() {
        file_name.to_string()
    } else {
        format!("{folder}/{file_name}")
    };
    let up_url = format!(
        "https://graph.microsoft.com/v1.0/me/drive/root:/{}:/content",
        item_path
    );
    let headers = vec![
        ("Authorization".to_string(), format!("Bearer {token}")),
        ("Content-Type".to_string(), mime.to_string()),
    ];
    let up_resp = send_http_request("PUT", &up_url, &headers, file_bytes, 60_000)?;
    ensure_http_ok(&up_resp, "OneDrive upload")?;
    let item_json: serde_json::Value = serde_json::from_slice(&up_resp.body)
        .map_err(|err| format!("OneDrive item JSON error: {err}"))?;
    let item_id = extract_json_path(&item_json, "id")
        .ok_or_else(|| "OneDrive upload response missing id".to_string())?;

    let link_url = format!(
        "https://graph.microsoft.com/v1.0/me/drive/items/{item_id}/createLink"
    );
    let link_headers = vec![
        ("Authorization".to_string(), format!("Bearer {token}")),
        ("Content-Type".to_string(), "application/json".to_string()),
    ];
    let link_body = br#"{"type":"view","scope":"anonymous"}"#;
    let link_resp = send_http_request("POST", &link_url, &link_headers, link_body, 20_000)?;
    ensure_http_ok(&link_resp, "OneDrive createLink")?;
    let link_json: serde_json::Value = serde_json::from_slice(&link_resp.body)
        .map_err(|err| format!("OneDrive createLink JSON error: {err}"))?;
    extract_json_path(&link_json, "link.webUrl")
        .or_else(|| extract_json_path(&item_json, "webUrl"))
        .ok_or_else(|| "OneDrive response missing link.webUrl".to_string())
}

fn upload_google_drive(
    file_name: &str,
    mime: &str,
    file_bytes: &[u8],
    settings: &UploaderSettings,
) -> Result<String, String> {
    let token = settings.gdrive_access_token.trim();
    if token.is_empty() {
        return Err("Google Drive OAuth access token is required".to_string());
    }
    let metadata = if settings.gdrive_folder_id.trim().is_empty() {
        serde_json::json!({ "name": file_name }).to_string()
    } else {
        serde_json::json!({
            "name": file_name,
            "parents": [settings.gdrive_folder_id.trim()],
        })
        .to_string()
    };
    let boundary = "----RustyShareGDrive9a8b7c";
    let mut body = Vec::with_capacity(file_bytes.len() + 512);
    body.extend_from_slice(
        format!("--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{metadata}\r\n")
            .as_bytes(),
    );
    body.extend_from_slice(format!("--{boundary}\r\nContent-Type: {mime}\r\n\r\n").as_bytes());
    body.extend_from_slice(file_bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

    let headers = vec![
        ("Authorization".to_string(), format!("Bearer {token}")),
        (
            "Content-Type".to_string(),
            format!("multipart/related; boundary={boundary}"),
        ),
    ];
    let resp = send_http_request(
        "POST",
        "https://www.googleapis.com/upload/drive/v3/files?uploadType=multipart",
        &headers,
        &body,
        60_000,
    )?;
    ensure_http_ok(&resp, "Google Drive")?;
    let json: serde_json::Value = serde_json::from_slice(&resp.body)
        .map_err(|err| format!("Google Drive JSON error: {err}"))?;
    let id = extract_json_path(&json, "id")
        .ok_or_else(|| "Google Drive response missing file id".to_string())?;
    Ok(format!("https://drive.google.com/file/d/{id}/view"))
}

fn upload_github_gist(
    file_name: &str,
    file_bytes: &[u8],
    settings: &UploaderSettings,
) -> Result<String, String> {
    let token = settings.github_gist_token.trim();
    if token.is_empty() {
        return Err("GitHub Personal Access Token is required for Gist".to_string());
    }
    let content_str = match std::str::from_utf8(file_bytes) {
        Ok(text) => text.to_string(),
        Err(_) => format!("data:application/octet-stream;base64,{}", base64_encode(file_bytes)),
    };
    let payload = serde_json::json!({
        "description": format!("Uploaded via RustyShare: {file_name}"),
        "public": settings.github_gist_public,
        "files": {
            file_name: {
                "content": content_str
            }
        }
    })
    .to_string();
    let headers = vec![
        ("Authorization".to_string(), format!("Bearer {token}")),
        ("Accept".to_string(), "application/vnd.github+json".to_string()),
        ("Content-Type".to_string(), "application/json".to_string()),
    ];
    let resp = send_http_request(
        "POST",
        "https://api.github.com/gists",
        &headers,
        payload.as_bytes(),
        30_000,
    )?;
    ensure_http_ok(&resp, "GitHub Gist")?;
    let json: serde_json::Value = serde_json::from_slice(&resp.body)
        .map_err(|err| format!("GitHub Gist JSON error: {err}"))?;
    extract_json_path(&json, "html_url")
        .ok_or_else(|| "GitHub Gist response missing html_url".to_string())
}

fn upload_pastebin(
    file_name: &str,
    file_bytes: &[u8],
    settings: &UploaderSettings,
) -> Result<String, String> {
    let key = settings.pastebin_api_dev_key.trim();
    if key.is_empty() {
        return Err("Pastebin API Developer Key is required".to_string());
    }
    let code = String::from_utf8_lossy(file_bytes);
    let expire = if settings.pastebin_expire.trim().is_empty() {
        "1M"
    } else {
        settings.pastebin_expire.trim()
    };
    let form = format!(
        "api_dev_key={}&api_option=paste&api_paste_name={}&api_paste_expire_date={}&api_paste_code={}",
        url_encode(key),
        url_encode(file_name),
        url_encode(expire),
        url_encode(&code)
    );
    let headers = vec![(
        "Content-Type".to_string(),
        "application/x-www-form-urlencoded".to_string(),
    )];
    let resp = send_http_request(
        "POST",
        "https://pastebin.com/api/api_post.php",
        &headers,
        form.as_bytes(),
        30_000,
    )?;
    ensure_http_ok(&resp, "Pastebin")?;
    let text = resp.body_text().trim().to_string();
    if text.starts_with("http://") || text.starts_with("https://") {
        Ok(text)
    } else {
        Err(format!("Pastebin error: {text}"))
    }
}

fn upload_custom_http(
    file_name: &str,
    mime: &str,
    file_bytes: &[u8],
    settings: &UploaderSettings,
) -> Result<String, String> {
    let url = settings.custom_url.trim();
    if url.is_empty() {
        return Err("Custom HTTP endpoint URL is required".to_string());
    }
    let method = if settings.custom_method.trim().is_empty() {
        "POST"
    } else {
        settings.custom_method.trim()
    };
    let mut headers: Vec<(String, String)> = settings
        .custom_headers
        .lines()
        .filter_map(|line| {
            let (k, v) = line.split_once(':')?;
            let k = k.trim();
            if k.is_empty() {
                None
            } else {
                Some((k.to_string(), v.trim().to_string()))
            }
        })
        .collect();

    let body = match settings.custom_body_mode {
        CustomHttpBodyMode::MultipartForm => {
            let field = if settings.custom_form_field.trim().is_empty() {
                "file"
            } else {
                settings.custom_form_field.trim()
            };
            let (ctype, mp_body) = build_multipart_form(field, file_name, mime, file_bytes, &[]);
            headers.push(("Content-Type".to_string(), ctype));
            mp_body
        }
        CustomHttpBodyMode::RawBinary => {
            if !headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("Content-Type")) {
                headers.push(("Content-Type".to_string(), mime.to_string()));
            }
            file_bytes.to_vec()
        }
    };

    let resp = send_http_request(method, url, &headers, &body, 60_000)?;
    ensure_http_ok(&resp, "Custom HTTP")?;

    let path = settings.custom_json_path.trim();
    let extracted = if path.is_empty() {
        resp.body_text().trim().to_string()
    } else {
        let json: serde_json::Value = serde_json::from_slice(&resp.body)
            .map_err(|err| format!("Custom HTTP JSON parse error: {err}"))?;
        extract_json_path(&json, path)
            .ok_or_else(|| format!("Custom HTTP JSON missing path '{path}'"))?
    };

    let prefix = settings.custom_url_prefix.trim();
    if prefix.is_empty() || extracted.starts_with("http://") || extracted.starts_with("https://") {
        Ok(extracted)
    } else {
        Ok(format!("{}{}", prefix, extracted))
    }
}

fn ensure_http_ok(resp: &crate::uploader::http_client::HttpResponse, label: &str) -> Result<(), String> {
    if (200..300).contains(&resp.status) {
        Ok(())
    } else {
        Err(format!(
            "{label} HTTP {}: {}",
            resp.status,
            resp.body_text().trim()
        ))
    }
}

fn guess_mime_type(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("mp4") => "video/mp4",
        Some("webm") => "video/webm",
        Some("wav") => "audio/wav",
        Some("m4a") => "audio/mp4",
        Some("txt") | Some("md") | Some("log") => "text/plain",
        _ => "application/octet-stream",
    }
}