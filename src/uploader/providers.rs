use crate::config::UrlCopyFormat;
use crate::uploader::crypto::{base64_encode, url_encode};
use crate::uploader::http_client::{build_multipart_form, send_http_request, upload_cancelled};
use crate::uploader::sxcu::{upload_via_sxcu, SxcuUploader};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::BufRead;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering;

const CREATE_NO_WINDOW: u32 = 0x08000000;

/// Cloud, code-paste, FTP, Discord, `.sxcu`, or custom HTTP destination provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum UploaderProvider {
    #[default]
    None,
    Imgur,
    S3Compatible,
    BackblazeB2,
    AzureBlob,
    Nextcloud,
    Box,
    Flickr,
    ImageShack,
    Mega,
    Chevereto,
    FtpSftp,
    Dropbox,
    OneDrive,
    GoogleDrive,
    /// Upload to a Google Cloud Storage bucket using a Storage access token.
    GoogleCloudStorage,
    /// Upload a photo or video to an Immich server.
    Immich,
    GitHubGist,
    Pastebin,
    /// Client-side encrypted text pastes via a PrivateBin server.
    PrivateBin,
    /// File uploads to MediaFire.
    MediaFire,
    Seafile,
    Streamable,
    Plik,
    DiscordWebhook,
    SmtpEmail,
    SxcuCustom,
    CustomHttp,
}

impl UploaderProvider {
    /// Returns all supported uploader providers in UI order.
    pub fn all() -> &'static [UploaderProvider] {
        &[
            UploaderProvider::None,
            UploaderProvider::Imgur,
            UploaderProvider::S3Compatible,
            UploaderProvider::BackblazeB2,
            UploaderProvider::AzureBlob,
            UploaderProvider::Nextcloud,
            UploaderProvider::Box,
            UploaderProvider::Flickr,
            UploaderProvider::ImageShack,
            UploaderProvider::Mega,
            UploaderProvider::Chevereto,
            UploaderProvider::FtpSftp,
            UploaderProvider::Dropbox,
            UploaderProvider::OneDrive,
            UploaderProvider::GoogleDrive,
            UploaderProvider::GoogleCloudStorage,
            UploaderProvider::Immich,
            UploaderProvider::GitHubGist,
            UploaderProvider::Pastebin,
            UploaderProvider::PrivateBin,
            UploaderProvider::MediaFire,
            UploaderProvider::Seafile,
            UploaderProvider::Streamable,
            UploaderProvider::Plik,
            UploaderProvider::DiscordWebhook,
            UploaderProvider::SmtpEmail,
            UploaderProvider::SxcuCustom,
            UploaderProvider::CustomHttp,
        ]
    }

    /// Display label for dropdowns.
    pub fn label(self) -> &'static str {
        match self {
            UploaderProvider::None => "Disabled (Local only)",
            UploaderProvider::Imgur => "Imgur",
            UploaderProvider::S3Compatible => "Amazon S3 / Cloudflare R2",
            UploaderProvider::BackblazeB2 => "Backblaze B2",
            UploaderProvider::AzureBlob => "Azure Blob Storage (SAS)",
            UploaderProvider::Nextcloud => "Nextcloud / ownCloud (WebDAV)",
            UploaderProvider::Box => "Box",
            UploaderProvider::Flickr => "Flickr",
            UploaderProvider::ImageShack => "ImageShack",
            UploaderProvider::Mega => "MEGA (MEGAcmd)",
            UploaderProvider::Chevereto => "Chevereto",
            UploaderProvider::FtpSftp => "FTP / FTPS / SFTP",
            UploaderProvider::Dropbox => "Dropbox",
            UploaderProvider::OneDrive => "Microsoft OneDrive",
            UploaderProvider::GoogleDrive => "Google Drive",
            UploaderProvider::GoogleCloudStorage => "Google Cloud Storage",
            UploaderProvider::Immich => "Immich",
            UploaderProvider::GitHubGist => "GitHub Gist",
            UploaderProvider::Pastebin => "Pastebin",
            UploaderProvider::PrivateBin => "PrivateBin",
            UploaderProvider::MediaFire => "MediaFire",
            UploaderProvider::Seafile => "Seafile",
            UploaderProvider::Streamable => "Streamable",
            UploaderProvider::Plik => "Plik",
            UploaderProvider::DiscordWebhook => "Discord Webhook",
            UploaderProvider::SmtpEmail => "SMTP Email Attachment",
            UploaderProvider::SxcuCustom => "ShareX Custom Uploader (.sxcu)",
            UploaderProvider::CustomHttp => "Custom HTTP / REST",
        }
    }
}

/// Content category used by ShareX-style independent destination routing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UploadContentKind {
    Image,
    Text,
    File,
}

impl UploadContentKind {
    /// Classifies a file path by extension into Image, Text, or generic File.
    pub fn from_path(path: &Path) -> Self {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        match ext.as_str() {
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "tiff" | "tif" => {
                UploadContentKind::Image
            }
            "txt" | "md" | "log" | "json" | "xml" | "csv" | "rs" | "cs" | "py" | "js" | "ts"
            | "html" | "css" | "yaml" | "yml" | "toml" => UploadContentKind::Text,
            _ => UploadContentKind::File,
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
    #[serde(default)]
    pub text_provider: Option<UploaderProvider>,
    #[serde(default)]
    pub file_provider: Option<UploaderProvider>,
    #[serde(default)]
    pub nextcloud_url: String,
    #[serde(default)]
    pub nextcloud_username: String,
    #[serde(default)]
    pub nextcloud_password: String,
    #[serde(default)]
    pub nextcloud_folder: String,
    #[serde(default)]
    pub nextcloud_public_link: bool,
    #[serde(default)]
    pub box_access_token: String,
    #[serde(default)]
    pub box_folder_id: String,
    #[serde(default)]
    pub box_public_link: bool,
    #[serde(default)]
    pub extra_destinations: super::extra_destinations::ExtraDestinations,
    #[serde(default)]
    pub oauth_sessions: std::collections::HashMap<crate::uploader::oauth::OAuthProvider, crate::uploader::oauth::OAuthSession>,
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
    // Discord Webhook
    #[serde(default)]
    pub discord_webhook_url: String,
    // Backblaze B2
    #[serde(default)]
    pub b2_key_id: String,
    #[serde(default)]
    pub b2_app_key: String,
    #[serde(default)]
    pub b2_bucket_id: String,
    #[serde(default)]
    pub b2_bucket_name: String,
    // Azure Blob (Container SAS URL)
    #[serde(default)]
    pub azure_sas_url: String,
    // Chevereto
    #[serde(default)]
    pub chevereto_url: String,
    #[serde(default)]
    pub chevereto_api_key: String,
    // SMTP Email
    #[serde(default)]
    pub smtp_host: String,
    #[serde(default)]
    pub smtp_port: u16,
    #[serde(default)]
    pub smtp_user: String,
    #[serde(default)]
    pub smtp_pass: String,
    #[serde(default)]
    pub smtp_to: String,
    // ShareX .sxcu Custom Uploaders
    #[serde(default)]
    pub sxcu_profiles: Vec<SxcuUploader>,
    #[serde(default)]
    pub active_sxcu_name: String,
    // Custom HTTP / REST
    pub custom_url: String,
    pub custom_method: String,
    pub custom_headers: String,
    pub custom_body_mode: CustomHttpBodyMode,
    pub custom_form_field: String,
    pub custom_json_path: String,
    pub custom_url_prefix: String,
}

impl UploaderSettings {
    pub(crate) fn oauth_access_token(&mut self, provider: crate::uploader::oauth::OAuthProvider) -> &mut String {
        use crate::uploader::oauth::OAuthProvider::*;
        match provider {
            Imgur => &mut self.imgur_bearer_token,
            Dropbox => &mut self.dropbox_access_token,
            OneDrive => &mut self.onedrive_access_token,
            GoogleDrive => &mut self.gdrive_access_token,
            GoogleCloudStorage => &mut self.extra_destinations.gcs_access_token,
        }
    }
}

impl Default for UploaderSettings {
    fn default() -> Self {
        Self {
            oauth_sessions: Default::default(),
            nextcloud_url: String::new(),
            nextcloud_username: String::new(),
            nextcloud_password: String::new(),
            nextcloud_folder: String::new(),
            nextcloud_public_link: false,
            box_access_token: String::new(),
            box_folder_id: String::new(),
            box_public_link: false,
            extra_destinations: Default::default(),
            provider: UploaderProvider::None,
            text_provider: None,
            file_provider: None,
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
            discord_webhook_url: String::new(),
            b2_key_id: String::new(),
            b2_app_key: String::new(),
            b2_bucket_id: String::new(),
            b2_bucket_name: String::new(),
            azure_sas_url: String::new(),
            chevereto_url: String::new(),
            chevereto_api_key: String::new(),
            smtp_host: String::new(),
            smtp_port: 587,
            smtp_user: String::new(),
            smtp_pass: String::new(),
            smtp_to: String::new(),
            sxcu_profiles: Vec::new(),
            active_sxcu_name: String::new(),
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
    Bitly,
    Kutt,
    Shlink,
    Yourls,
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
            UrlShortenerProvider::Bitly,
            UrlShortenerProvider::Kutt,
            UrlShortenerProvider::Shlink,
            UrlShortenerProvider::Yourls,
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
            UrlShortenerProvider::Bitly => "Bitly (API Token)",
            UrlShortenerProvider::Kutt => "Kutt.it / Self-hosted",
            UrlShortenerProvider::Shlink => "Shlink REST API",
            UrlShortenerProvider::Yourls => "YOURLS Signature API",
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
    pub thumbnail_url: Option<String>,
    pub deletion_url: Option<String>,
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

/// Resolves which `UploaderProvider` handles `kind` (falling back to the primary `provider`).
pub fn resolve_provider_for_kind(
    settings: &UploaderSettings,
    kind: UploadContentKind,
) -> UploaderProvider {
    match kind {
        UploadContentKind::Image => settings.provider,
        UploadContentKind::Text => settings.text_provider.unwrap_or(settings.provider),
        UploadContentKind::File => settings.file_provider.unwrap_or(settings.provider),
    }
}

/// Formats an uploaded URL using Raw, Markdown, HTML, or BBCode template.
pub fn format_uploaded_url(url: &str, alt: &str, format: UrlCopyFormat) -> String {
    match format {
        UrlCopyFormat::RawUrl => url.to_string(),
        UrlCopyFormat::Markdown => format!("![{alt}]({url})"),
        UrlCopyFormat::Html => format!("<img src=\"{url}\" alt=\"{alt}\" />"),
        UrlCopyFormat::BbCode => format!("[img]{url}[/img]"),
    }
}

/// Requests remote deletion of an uploaded asset via its recorded `deletion_url`.
pub fn delete_remote_url(deletion_url: &str) -> Result<(), String> {
    let url = deletion_url.trim();
    if url.is_empty() {
        return Err("No remote deletion URL is recorded for this item".to_string());
    }
    let resp = send_http_request("DELETE", url, &[], &[], 20_000)
        .or_else(|_| send_http_request("GET", url, &[], &[], 20_000))?;
    if (200..300).contains(&resp.status) {
        Ok(())
    } else {
        Err(format!("Remote delete HTTP {}: {}", resp.status, resp.body_text()))
    }
}

/// Uploads `file_path` to the destination resolved from its content type (`Image`, `Text`, or `File`).
pub fn upload_file_with_settings(
    file_path: &Path,
    settings: &UploaderSettings,
    shortener: &UrlShortenerSettings,
) -> Result<UploadOutcome, String> {
    upload_file_for_kind(
        file_path,
        UploadContentKind::from_path(file_path),
        settings,
        shortener,
    )
}

/// Uploads `file_path` explicitly using the destination configured for `kind`.
pub fn upload_file_for_kind(
    file_path: &Path,
    kind: UploadContentKind,
    settings: &UploaderSettings,
    shortener: &UrlShortenerSettings,
) -> Result<UploadOutcome, String> {
    if upload_cancelled() {
        return Err("Upload cancelled by user".to_string());
    }
    let provider = resolve_provider_for_kind(settings, kind);
    if provider == UploaderProvider::None {
        return Err("No uploader destination configured in Settings -> Uploaders & Watch".to_string());
    }
    let file_bytes = if matches!(provider, UploaderProvider::FtpSftp | UploaderProvider::Mega) {
        Vec::new()
    } else {
        fs::read(file_path)
            .map_err(|err| format!("Failed to read file for upload ({}): {err}", file_path.display()))?
    };
    let file_name = file_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("capture.bin")
        .to_string();
    let mime = guess_mime_type(file_path);

    let mut thumb_url: Option<String> = None;
    let mut del_url: Option<String> = None;
    let direct_url = match provider {
        UploaderProvider::None => unreachable!(),
        UploaderProvider::Imgur => {
            let (url, del) = upload_imgur(&file_name, mime, &file_bytes, settings)?;
            del_url = del;
            url
        }
        UploaderProvider::S3Compatible => upload_s3(&file_name, mime, &file_bytes, settings)?,
        UploaderProvider::BackblazeB2 => upload_backblaze_b2(&file_name, mime, &file_bytes, settings)?,
        UploaderProvider::AzureBlob => upload_azure_blob(&file_name, mime, &file_bytes, settings)?,
        UploaderProvider::Nextcloud => upload_nextcloud(&file_name, mime, &file_bytes, settings)?,
        UploaderProvider::Box => upload_box(&file_name, mime, &file_bytes, settings)?,
        UploaderProvider::Flickr => super::extra_destinations::upload_flickr(&file_name, mime, &file_bytes, &settings.extra_destinations)?,
        UploaderProvider::ImageShack => super::extra_destinations::upload_imageshack(&file_name, mime, &file_bytes, &settings.extra_destinations)?,
        UploaderProvider::Mega => super::extra_destinations::upload_mega(file_path, &file_name, &settings.extra_destinations)?,
        UploaderProvider::Chevereto => upload_chevereto(&file_name, mime, &file_bytes, settings)?,
        UploaderProvider::FtpSftp => upload_ftp_curl(file_path, &file_name, settings)?,
        UploaderProvider::Dropbox => upload_dropbox(&file_name, &file_bytes, settings)?,
        UploaderProvider::OneDrive => upload_onedrive(&file_name, mime, &file_bytes, settings)?,
        UploaderProvider::GoogleDrive => upload_google_drive(&file_name, mime, &file_bytes, settings)?,
        UploaderProvider::GoogleCloudStorage => super::extra_destinations::upload_google_cloud_storage(
            &file_name, mime, &file_bytes, &settings.extra_destinations,
        )?,
        UploaderProvider::Immich => super::extra_destinations::upload_immich(
            &file_name, mime, &file_bytes, &settings.extra_destinations,
        )?,
        UploaderProvider::GitHubGist => upload_github_gist(&file_name, &file_bytes, settings)?,
        UploaderProvider::Pastebin => upload_pastebin(&file_name, &file_bytes, settings)?,
        UploaderProvider::PrivateBin => {
            let (url, deletion) = super::privatebin::upload(&file_bytes, &settings.extra_destinations)?;
            del_url = deletion;
            url
        }
        UploaderProvider::MediaFire => super::mediafire::upload(
            &file_name, mime, &file_bytes, &settings.extra_destinations,
        )?,
        UploaderProvider::Seafile => super::additional_providers::upload_seafile(&file_name, mime, &file_bytes, &settings.extra_destinations)?,
        UploaderProvider::Streamable => super::additional_providers::upload_streamable(&file_name, mime, &file_bytes, &settings.extra_destinations)?,
        UploaderProvider::Plik => super::additional_providers::upload_plik(&file_name, mime, &file_bytes, &settings.extra_destinations)?,
        UploaderProvider::DiscordWebhook => {
            upload_discord_webhook(&file_name, mime, &file_bytes, settings)?
        }
        UploaderProvider::SmtpEmail => upload_smtp_email(&file_name, mime, &file_bytes, settings)?,
        UploaderProvider::SxcuCustom => {
            let sxcu = settings
                .sxcu_profiles
                .iter()
                .find(|p| p.name == settings.active_sxcu_name)
                .or_else(|| settings.sxcu_profiles.first())
                .ok_or_else(|| "No .sxcu custom uploader profile imported".to_string())?;
            let (u, t, d) = upload_via_sxcu(sxcu, &file_name, mime, &file_bytes)?;
            thumb_url = t;
            del_url = d;
            u
        }
        UploaderProvider::CustomHttp => upload_custom_http(&file_name, mime, &file_bytes, settings)?,
    };

    let shortened_url = if provider != UploaderProvider::PrivateBin && shortener.provider != UrlShortenerProvider::None {
        Some(shorten_url(&direct_url, shortener)?)
    } else {
        None
    };
    let final_url = shortened_url.clone().unwrap_or_else(|| direct_url.clone());

    Ok(UploadOutcome {
        provider_name: provider.label().to_string(),
        direct_url,
        shortened_url,
        final_url,
        thumbnail_url: thumb_url,
        deletion_url: del_url,
    })
}

/// Shortens `long_url` using the configured URL shortener service.
pub fn shorten_url(long_url: &str, settings: &UrlShortenerSettings) -> Result<String, String> {
    shorten_url_with_credentials(long_url, settings, "", "")
}

/// Shortens `long_url` using `settings` plus API key / endpoint for Bitly, Kutt, Shlink, or YOURLS.
pub fn shorten_url_with_credentials(
    long_url: &str,
    settings: &UrlShortenerSettings,
    api_key: &str,
    endpoint_url: &str,
) -> Result<String, String> {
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
        UrlShortenerProvider::Bitly => {
            let token = api_key.trim();
            if token.is_empty() {
                return Err("Bitly API token is required in Settings".to_string());
            }
            let payload = serde_json::json!({ "long_url": long_url }).to_string();
            let headers = vec![
                ("Authorization".to_string(), format!("Bearer {token}")),
                ("Content-Type".to_string(), "application/json".to_string()),
            ];
            let resp = send_http_request(
                "POST",
                "https://api-ssl.bitly.com/v4/shorten",
                &headers,
                payload.as_bytes(),
                15_000,
            )?;
            ensure_http_ok(&resp, "Bitly")?;
            let json: serde_json::Value = serde_json::from_slice(&resp.body)
                .map_err(|err| format!("Bitly invalid JSON: {err}"))?;
            extract_json_path(&json, "link")
                .ok_or_else(|| "Bitly response missing link".to_string())
        }
        UrlShortenerProvider::Kutt => {
            let key = api_key.trim();
            if key.is_empty() {
                return Err("Kutt API key is required in Settings".to_string());
            }
            let base = if endpoint_url.trim().is_empty() {
                "https://kutt.it"
            } else {
                endpoint_url.trim().trim_end_matches('/')
            };
            let payload = serde_json::json!({ "target": long_url }).to_string();
            let headers = vec![
                ("X-API-Key".to_string(), key.to_string()),
                ("Content-Type".to_string(), "application/json".to_string()),
            ];
            let resp = send_http_request(
                "POST",
                &format!("{base}/api/v2/links"),
                &headers,
                payload.as_bytes(),
                15_000,
            )?;
            ensure_http_ok(&resp, "Kutt")?;
            let json: serde_json::Value = serde_json::from_slice(&resp.body)
                .map_err(|err| format!("Kutt invalid JSON: {err}"))?;
            extract_json_path(&json, "link")
                .ok_or_else(|| "Kutt response missing link".to_string())
        }
        UrlShortenerProvider::Shlink => {
            let key = api_key.trim();
            let base = endpoint_url.trim().trim_end_matches('/');
            if key.is_empty() || base.is_empty() {
                return Err("Shlink requires Endpoint URL and API key".to_string());
            }
            let payload = serde_json::json!({ "longUrl": long_url }).to_string();
            let headers = vec![
                ("X-Api-Key".to_string(), key.to_string()),
                ("Content-Type".to_string(), "application/json".to_string()),
            ];
            let resp = send_http_request(
                "POST",
                &format!("{base}/rest/v3/short-urls"),
                &headers,
                payload.as_bytes(),
                15_000,
            )?;
            ensure_http_ok(&resp, "Shlink")?;
            let json: serde_json::Value = serde_json::from_slice(&resp.body)
                .map_err(|err| format!("Shlink invalid JSON: {err}"))?;
            extract_json_path(&json, "shortUrl")
                .ok_or_else(|| "Shlink response missing shortUrl".to_string())
        }
        UrlShortenerProvider::Yourls => {
            let sig = api_key.trim();
            let base = endpoint_url.trim().trim_end_matches('/');
            if sig.is_empty() || base.is_empty() {
                return Err("YOURLS requires API endpoint URL and signature token".to_string());
            }
            let req_url = format!(
                "{base}?signature={}&action=shorturl&format=simple&url={encoded}",
                url_encode(sig)
            );
            let resp = send_http_request("GET", &req_url, &[], &[], 15_000)?;
            ensure_http_ok(&resp, "YOURLS")?;
            Ok(resp.body_text().trim().to_string())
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

/// Downloads a remote HTTP/HTTPS URL into `dest_dir` so it can be added to History or re-uploaded.
pub fn download_url_to_file(url: &str, dest_dir: &Path) -> Result<std::path::PathBuf, String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err("URL cannot be empty".to_string());
    }
    let resp = send_http_request("GET", trimmed, &[], &[], 60_000)?;
    ensure_http_ok(&resp, "Download URL")?;
    let raw_name = trimmed
        .split('?')
        .next()
        .unwrap_or(trimmed)
        .rsplit('/')
        .next()
        .unwrap_or("downloaded_file")
        .trim();
    let clean_name: String = raw_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let final_name = if clean_name.contains('.') && clean_name.len() > 2 {
        clean_name
    } else if resp
        .header("Content-Type")
        .is_some_and(|ct| ct.contains("png"))
    {
        format!("{}.png", if clean_name.is_empty() { "remote" } else { &clean_name })
    } else if resp
        .header("Content-Type")
        .is_some_and(|ct| ct.contains("jpeg"))
    {
        format!("{}.jpg", if clean_name.is_empty() { "remote" } else { &clean_name })
    } else {
        format!("{}.bin", if clean_name.is_empty() { "remote" } else { &clean_name })
    };
    fs::create_dir_all(dest_dir)
        .map_err(|err| format!("Failed to create download dir {}: {err}", dest_dir.display()))?;
    let out = dest_dir.join(final_name);
    fs::write(&out, &resp.body)
        .map_err(|err| format!("Failed to save downloaded file {}: {err}", out.display()))?;
    Ok(out)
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
) -> Result<(String, Option<String>), String> {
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
    let link = extract_json_path(&json, "data.link")
        .ok_or_else(|| format!("Imgur response missing data.link: {}", resp.body_text()))?;
    let del = extract_json_path(&json, "data.deletehash")
        .map(|dh| format!("https://imgur.com/delete/{dh}"));
    Ok((link, del))
}

fn upload_s3(
    file_name: &str,
    mime: &str,
    file_bytes: &[u8],
    settings: &UploaderSettings,
) -> Result<String, String> {
    let prefix = settings.s3_key_prefix.trim().trim_matches('/');
    let object_key = if prefix.is_empty() {
        file_name.to_string()
    } else {
        format!("{prefix}/{file_name}")
    };
    super::s3::Bucket::new(settings)?.put(&object_key, mime, file_bytes)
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
    if settings.ftp_protocol == FtpProtocol::Sftp {
        super::sftp::upload(settings, remote_dir, file_name, file_path)?;
    } else {
        let mut cmd = Command::new("curl.exe");
        let mut upload_url = target_url.as_str();
        let explicit_url;
        if settings.ftp_protocol == FtpProtocol::Ftps {
            cmd.arg("--ssl-reqd");
            if port == 21 {
                explicit_url = format!("ftp://{host}:{port}/{remote_path}");
                upload_url = &explicit_url;
            }
        }
        cmd.args(["--fail", "-T"])
            .arg(file_path)
            .arg(upload_url)
            .creation_flags(CREATE_NO_WINDOW);
        if !settings.ftp_username.trim().is_empty() {
            cmd.args([
                "-u",
                &format!("{}:{}", settings.ftp_username.trim(), settings.ftp_password),
            ]);
        }
        run_curl_upload(&mut cmd, fs::metadata(file_path).map_err(|err| err.to_string())?.len())?;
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

fn upload_discord_webhook(
    file_name: &str,
    mime: &str,
    file_bytes: &[u8],
    settings: &UploaderSettings,
) -> Result<String, String> {
    let webhook = settings.discord_webhook_url.trim();
    if webhook.is_empty() {
        return Err("Discord Webhook URL is required".to_string());
    }
    let sep = if webhook.contains('?') { '&' } else { '?' };
    let target = if webhook.contains("wait=") {
        webhook.to_string()
    } else {
        format!("{webhook}{sep}wait=true")
    };
    let (ctype, body) = build_multipart_form("file", file_name, mime, file_bytes, &[]);
    let headers = vec![("Content-Type".to_string(), ctype)];
    let resp = send_http_request("POST", &target, &headers, &body, 60_000)?;
    ensure_http_ok(&resp, "Discord Webhook")?;
    let json: serde_json::Value = serde_json::from_slice(&resp.body)
        .map_err(|err| format!("Discord JSON parse error: {err}"))?;
    extract_json_path(&json, "attachments.0.url")
        .ok_or_else(|| "Discord response missing attachments.0.url".to_string())
}

fn upload_backblaze_b2(
    file_name: &str,
    mime: &str,
    file_bytes: &[u8],
    settings: &UploaderSettings,
) -> Result<String, String> {
    let kid = settings.b2_key_id.trim();
    let app_key = settings.b2_app_key.trim();
    let bucket_id = settings.b2_bucket_id.trim();
    if kid.is_empty() || app_key.is_empty() || bucket_id.is_empty() {
        return Err("Backblaze B2 requires Key ID, Application Key, and Bucket ID".to_string());
    }
    let basic = base64_encode(format!("{kid}:{app_key}").as_bytes());
    let auth_resp = send_http_request(
        "GET",
        "https://api.backblazeb2.com/b2api/v2/b2_authorize_account",
        &[("Authorization".to_string(), format!("Basic {basic}"))],
        &[],
        30_000,
    )?;
    ensure_http_ok(&auth_resp, "Backblaze B2 Auth")?;
    let auth_json: serde_json::Value = serde_json::from_slice(&auth_resp.body)
        .map_err(|err| format!("B2 Auth JSON error: {err}"))?;
    let api_url = extract_json_path(&auth_json, "apiUrl")
        .ok_or_else(|| "B2 Auth missing apiUrl".to_string())?;
    let auth_tok = extract_json_path(&auth_json, "authorizationToken")
        .ok_or_else(|| "B2 Auth missing authorizationToken".to_string())?;
    let dl_url = extract_json_path(&auth_json, "downloadUrl").unwrap_or(api_url.clone());

    let get_up_body = serde_json::json!({ "bucketId": bucket_id }).to_string();
    let up_url_resp = send_http_request(
        "POST",
        &format!("{api_url}/b2api/v2/b2_get_upload_url"),
        &[
            ("Authorization".to_string(), auth_tok),
            ("Content-Type".to_string(), "application/json".to_string()),
        ],
        get_up_body.as_bytes(),
        30_000,
    )?;
    ensure_http_ok(&up_url_resp, "Backblaze B2 GetUploadUrl")?;
    let up_json: serde_json::Value = serde_json::from_slice(&up_url_resp.body)
        .map_err(|err| format!("B2 GetUploadUrl JSON error: {err}"))?;
    let upload_url = extract_json_path(&up_json, "uploadUrl")
        .ok_or_else(|| "B2 missing uploadUrl".to_string())?;
    let upload_tok = extract_json_path(&up_json, "authorizationToken")
        .ok_or_else(|| "B2 missing upload authorizationToken".to_string())?;

    let sha1 = crate::tools::sha1_hex(file_bytes);
    let headers = vec![
        ("Authorization".to_string(), upload_tok),
        ("X-Bz-File-Name".to_string(), url_encode(file_name)),
        ("Content-Type".to_string(), mime.to_string()),
        ("X-Bz-Content-Sha1".to_string(), sha1),
    ];
    let resp = send_http_request("POST", &upload_url, &headers, file_bytes, 90_000)?;
    ensure_http_ok(&resp, "Backblaze B2 Upload")?;
    let bucket_name = settings.b2_bucket_name.trim();
    if bucket_name.is_empty() {
        Ok(format!("{dl_url}/b2api/v2/b2_download_file_by_id?fileId={}", extract_json_path(&serde_json::from_slice(&resp.body).unwrap_or_default(), "fileId").unwrap_or_default()))
    } else {
        Ok(format!("{dl_url}/file/{bucket_name}/{}", url_encode(file_name)))
    }
}

fn upload_azure_blob(
    file_name: &str,
    mime: &str,
    file_bytes: &[u8],
    settings: &UploaderSettings,
) -> Result<String, String> {
    let sas = settings.azure_sas_url.trim();
    if sas.is_empty() {
        return Err("Azure Blob Storage Container SAS URL is required".to_string());
    }
    let (base, query) = sas.split_once('?').unwrap_or((sas, ""));
    let blob_url = format!("{}/{}", base.trim_end_matches('/'), url_encode(file_name));
    let target = if query.is_empty() {
        blob_url.clone()
    } else {
        format!("{blob_url}?{query}")
    };
    let headers = vec![
        ("x-ms-blob-type".to_string(), "BlockBlob".to_string()),
        ("Content-Type".to_string(), mime.to_string()),
    ];
    let resp = send_http_request("PUT", &target, &headers, file_bytes, 60_000)?;
    ensure_http_ok(&resp, "Azure Blob")?;
    Ok(blob_url)
}

fn upload_chevereto(
    file_name: &str,
    mime: &str,
    file_bytes: &[u8],
    settings: &UploaderSettings,
) -> Result<String, String> {
    let base = settings.chevereto_url.trim().trim_end_matches('/');
    let key = settings.chevereto_api_key.trim();
    if base.is_empty() || key.is_empty() {
        return Err("Chevereto requires Site URL and API Key".to_string());
    }
    let endpoint = format!("{base}/api/1/upload");
    let (ctype, body) = build_multipart_form("source", file_name, mime, file_bytes, &[]);
    let headers = vec![
        ("X-API-Key".to_string(), key.to_string()),
        ("Content-Type".to_string(), ctype),
    ];
    let resp = send_http_request("POST", &endpoint, &headers, &body, 60_000)?;
    ensure_http_ok(&resp, "Chevereto")?;
    let json: serde_json::Value = serde_json::from_slice(&resp.body)
        .map_err(|err| format!("Chevereto JSON error: {err}"))?;
    extract_json_path(&json, "image.url")
        .or_else(|| extract_json_path(&json, "url"))
        .ok_or_else(|| "Chevereto response missing image.url".to_string())
}

fn upload_smtp_email(
    file_name: &str,
    mime: &str,
    attachment: &[u8],
    settings: &UploaderSettings,
) -> Result<String, String> {
    let host = settings.smtp_host.trim();
    let user = settings.smtp_user.trim();
    let pass = settings.smtp_pass.trim();
    let to = settings.smtp_to.trim();
    if host.is_empty() || user.is_empty() || pass.is_empty() || to.is_empty() {
        return Err("SMTP Email requires Host, Username, Password, and Recipient".to_string());
    }
    let port = if settings.smtp_port == 0 { 587 } else { settings.smtp_port };
    if [user, to].iter().any(|value| value.contains(['\r', '\n']) || !value.contains('@'))
        || host.contains(['\r', '\n', '/', '@'])
    {
        return Err("SMTP requires a server hostname and single sender and recipient email addresses".into());
    }
    let boundary = uuid::Uuid::new_v4().simple().to_string();
    let path = std::env::temp_dir().join(format!("rustyshare-{boundary}.eml"));
    let mut message = format!(
        "From: {user}\r\nTo: {to}\r\nSubject: RustyShare attachment\r\nDate: {}\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"{boundary}\"\r\n\r\n--{boundary}\r\nContent-Type: text/plain; charset=UTF-8\r\n\r\nSent from RustyShare.\r\n--{boundary}\r\nContent-Type: {mime}\r\nContent-Disposition: attachment; filename*=UTF-8''{}\r\nContent-Transfer-Encoding: base64\r\n\r\n",
        chrono::Utc::now().to_rfc2822(), url_encode(file_name),
    );
    for chunk in attachment.chunks(57) {
        message.push_str(&base64_encode(chunk));
        message.push_str("\r\n");
    }
    message.push_str(&format!("--{boundary}--\r\n"));
    let result = (|| {
        fs::write(&path, message).map_err(|err| format!("Could not stage email attachment: {err}"))?;
        let scheme = if port == 465 { "smtps" } else { "smtp" };
        let mut command = Command::new("curl.exe");
        command.args(["--ssl-reqd", "--url", &format!("{scheme}://{host}:{port}"), "--user", &format!("{user}:{pass}"),
            "--mail-from", user, "--mail-rcpt", to, "--upload-file"]).arg(&path);
        run_curl_upload(&mut command, attachment.len() as u64)
    })();
    let _ = fs::remove_file(path);
    result?;
    Ok(format!("mailto:{to}?subject={}", url_encode(file_name)))
}

fn run_curl_upload(command: &mut Command, file_bytes: u64) -> Result<(), String> {
    let progress = super::http_client::current_upload_transfer();
    let mut child = command.args(["--progress-bar", "--show-error", "--output", "NUL", "--connect-timeout", "15"])
        .creation_flags(CREATE_NO_WINDOW).stdout(Stdio::null()).stderr(Stdio::piped())
        .spawn().map_err(|err| format!("Could not start curl.exe: {err}"))?;
    let stderr = child.stderr.take().expect("curl stderr was piped");
    let reader = std::thread::spawn(move || {
        let mut messages = String::new();
        for row in std::io::BufReader::new(stderr).split(b'\r').map_while(Result::ok) {
            for line in String::from_utf8_lossy(&row).lines().map(str::trim) {
                if let Some(percent) = line.split_whitespace().last().and_then(|part| part.strip_suffix('%'))
                    .and_then(|value| value.parse::<f64>().ok())
                {
                    if let Some(transfer) = &progress {
                        let sent = (file_bytes as f64 * percent.clamp(0.0, 100.0) / 100.0) as u64;
                        transfer.bytes_sent.store(sent, Ordering::Relaxed);
                    }
                } else if !line.is_empty() && messages.len() < 2048 {
                    messages.push_str(line);
                    messages.push(' ');
                }
            }
        }
        messages
    });
    let status = loop {
        if upload_cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            let _ = reader.join();
            return Err("Upload cancelled by user".into());
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(50)),
            Err(err) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = reader.join();
                return Err(format!("Could not monitor upload: {err}"));
            }
        }
    };
    let messages = reader.join().unwrap_or_default();
    if status.success() { Ok(()) } else { Err(format!("Upload failed ({status}): {}", messages.trim())) }
}

pub(crate) fn ensure_http_ok(resp: &crate::uploader::http_client::HttpResponse, label: &str) -> Result<(), String> {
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

fn upload_nextcloud(name: &str, mime: &str, bytes: &[u8], settings: &UploaderSettings) -> Result<String, String> {
    let base = settings.nextcloud_url.trim().trim_end_matches('/');
    let username = settings.nextcloud_username.trim();
    let password = settings.nextcloud_password.trim();
    if !base.starts_with("https://") || username.is_empty() || password.is_empty() {
        return Err("Nextcloud requires an HTTPS server URL, username, and app password".into());
    }
    let folder = settings.nextcloud_folder.trim().trim_matches('/');
    let parts = folder.split('/').filter(|part| !part.is_empty()).chain([name]);
    if parts.clone().any(|part| matches!(part, "." | "..")) {
        return Err("Nextcloud folder must be relative to your files".into());
    }
    let target_path = parts.clone().map(url_encode).collect::<Vec<_>>().join("/");
    let raw_path = parts.collect::<Vec<_>>().join("/");
    let target = format!("{base}/remote.php/dav/files/{}/{target_path}", url_encode(username));
    let auth = format!("Basic {}", crate::uploader::crypto::base64_encode(format!("{username}:{password}").as_bytes()));
    let headers = [
        ("Authorization".to_string(), auth.clone()),
        ("Content-Type".to_string(), mime.to_string()),
        ("If-None-Match".to_string(), "*".to_string()),
    ];
    let uploaded = send_http_request("PUT", &target, &headers, bytes, 90_000)?;
    ensure_http_ok(&uploaded, "Nextcloud upload")?;
    if !settings.nextcloud_public_link {
        return Ok(target);
    }
    let headers = [
        ("Authorization".to_string(), auth),
        ("OCS-APIRequest".to_string(), "true".to_string()),
        ("Content-Type".to_string(), "application/x-www-form-urlencoded".to_string()),
    ];
    let form = format!("path={}&shareType=3&permissions=1", url_encode(&format!("/{raw_path}")));
    let share = send_http_request("POST", &format!("{base}/ocs/v2.php/apps/files_sharing/api/v1/shares?format=json"), &headers, form.as_bytes(), 25_000)?;
    ensure_http_ok(&share, "Nextcloud share link")?;
    let json: serde_json::Value = serde_json::from_slice(&share.body).map_err(|err| err.to_string())?;
    json["ocs"]["data"]["url"].as_str().map(str::to_string)
        .ok_or_else(|| "Nextcloud uploaded the file but did not return a public link".into())
}

fn upload_box(name: &str, mime: &str, bytes: &[u8], settings: &UploaderSettings) -> Result<String, String> {
    let token = settings.box_access_token.trim();
    let folder = settings.box_folder_id.trim();
    let folder = if folder.is_empty() { "0" } else { folder };
    if token.is_empty() || !folder.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("Box requires an access token and numeric folder ID".into());
    }
    let attributes = serde_json::json!({"name": name, "parent": {"id": folder}}).to_string();
    let (content_type, body) = build_multipart_form("file", name, mime, bytes, &[("attributes", &attributes)]);
    let auth = format!("Bearer {token}");
    let headers = [("Authorization".to_string(), auth.clone()), ("Content-Type".to_string(), content_type)];
    let uploaded = send_http_request("POST", "https://upload.box.com/api/2.0/files/content", &headers, &body, 90_000)?;
    ensure_http_ok(&uploaded, "Box upload")?;
    let json: serde_json::Value = serde_json::from_slice(&uploaded.body).map_err(|err| err.to_string())?;
    let id = json["entries"][0]["id"].as_str().filter(|id| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()))
        .ok_or("Box did not return the uploaded file ID")?;
    if !settings.box_public_link {
        return Ok(format!("https://app.box.com/file/{id}"));
    }
    let share = send_http_request("PUT", &format!("https://api.box.com/2.0/files/{id}?fields=shared_link"), &[
        ("Authorization".to_string(), auth), ("Content-Type".to_string(), "application/json".to_string()),
    ], br#"{"shared_link":{"access":"open"}}"#, 25_000)?;
    ensure_http_ok(&share, "Box share link")?;
    let json: serde_json::Value = serde_json::from_slice(&share.body).map_err(|err| err.to_string())?;
    json["shared_link"]["url"].as_str().map(str::to_string)
        .ok_or_else(|| "Box uploaded the file but did not return a public link".into())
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
        Some("webp") => "image/webp",
        Some("bmp") => "image/bmp",
        Some("tiff") | Some("tif") => "image/tiff",
        Some("mp4") => "video/mp4",
        Some("webm") => "video/webm",
        Some("mov") => "video/quicktime",
        Some("mkv") => "video/x-matroska",
        Some("wav") => "audio/wav",
        Some("m4a") => "audio/mp4",
        Some("txt") | Some("md") | Some("log") => "text/plain",
        Some("json") => "application/json",
        Some("zip") => "application/zip",
        _ => "application/octet-stream",
    }
}
