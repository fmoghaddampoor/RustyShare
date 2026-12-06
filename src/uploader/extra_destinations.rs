use super::crypto::{base64_encode, url_encode};
use super::http_client::{build_multipart_form, send_http_request};
use super::providers::ensure_http_ok;
use serde::{Deserialize, Serialize};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;

/// Service settings for optional upload destinations. Missing values default on load.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExtraDestinations {
    pub flickr_key: String,
    pub flickr_secret: String,
    pub flickr_token: String,
    pub flickr_token_secret: String,
    pub flickr_public: bool,
    pub imageshack_key: String,
    pub imageshack_token: String,
    pub imageshack_public: bool,
    pub mega_client_path: String,
    pub mega_folder: String,
    /// Google Cloud Storage bucket name, without a URL or scheme.
    pub gcs_bucket: String,
    /// OAuth access token with permission to create objects in the bucket.
    pub gcs_access_token: String,
    /// Optional path prefix for objects written to the bucket.
    pub gcs_prefix: String,
    /// Base URL of the Immich web app.
    pub immich_url: String,
    /// Immich API key with asset upload permission.
    pub immich_api_key: String,
    /// Request a public link for the uploaded asset.
    pub immich_public_link: bool,
    /// Account email used for MediaFire session authentication.
    pub mediafire_email: String,
    /// MediaFire account password.
    pub mediafire_password: String,
    /// MediaFire application identifier.
    pub mediafire_app_id: String,
    /// API key paired with the MediaFire application identifier.
    pub mediafire_api_key: String,
    /// Destination path inside the MediaFire account.
    pub mediafire_path: String,
    pub seafile_server: String,
    pub seafile_token: String,
    pub seafile_library: String,
    pub seafile_folder: String,
    pub streamable_email: String,
    pub streamable_password: String,
    pub plik_server: String,
    pub plik_token: String,
    pub plik_ttl_seconds: u32,
    pub plik_one_shot: bool,
    /// HTTPS address of a PrivateBin installation.
    pub privatebin_url: String,
    /// Username for optional HTTP Basic authentication on the PrivateBin server.
    pub privatebin_username: String,
    /// Password for HTTP Basic authentication.
    pub privatebin_http_password: String,
    /// Optional additional password needed to decrypt the paste.
    pub privatebin_paste_password: String,
    /// Expiration setting supported by the PrivateBin server.
    pub privatebin_expire: String,
    /// Ask the server to delete the paste when it is read.
    pub privatebin_burn: bool,
}

impl std::fmt::Debug for ExtraDestinations {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExtraDestinations").finish_non_exhaustive()
    }
}

/// Creates a Cloud Storage object without overwriting an existing generation.
pub(crate) fn upload_google_cloud_storage(
    name: &str,
    mime: &str,
    bytes: &[u8],
    settings: &ExtraDestinations,
) -> Result<String, String> {
    let bucket = settings.gcs_bucket.trim();
    let token = settings.gcs_access_token.trim();
    if bucket.is_empty() || token.is_empty() || !bucket.bytes().all(|b| b.is_ascii_lowercase()
        || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b'.'))
    {
        return Err("Google Cloud Storage requires a bucket name and a Storage access token".into());
    }
    let prefix = settings.gcs_prefix.trim().trim_matches('/');
    let object = if prefix.is_empty() { name.to_owned() } else { format!("{prefix}/{name}") };
    let encoded = url_encode(&object);
    let endpoint = format!("https://storage.googleapis.com/upload/storage/v1/b/{bucket}/o?uploadType=media&ifGenerationMatch=0&name={encoded}");
    let headers = [
        ("Authorization".into(), format!("Bearer {token}")),
        ("Content-Type".into(), mime.into()),
    ];
    let response = send_http_request("POST", &endpoint, &headers, bytes, 90_000)?;
    ensure_http_ok(&response, "Google Cloud Storage upload")?;
    Ok(format!("https://storage.googleapis.com/{bucket}/{encoded}"))
}

/// Sends an asset to Immich and optionally creates a public share for it.
pub(crate) fn upload_immich(
    name: &str,
    mime: &str,
    bytes: &[u8],
    settings: &ExtraDestinations,
) -> Result<String, String> {
    let configured_url = settings.immich_url.trim().trim_end_matches('/');
    let base = configured_url.strip_suffix("/api/assets")
        .or_else(|| configured_url.strip_suffix("/api")).unwrap_or(configured_url);
    let key = settings.immich_api_key.trim();
    if !(base.starts_with("https://") || base.starts_with("http://"))
        || key.is_empty() || base.contains(['?', '#'])
    {
        return Err("Immich requires a web app URL and an API key".into());
    }
    let timestamp = chrono::Utc::now().to_rfc3339();
    let asset = uuid::Uuid::new_v4().to_string();
    let (content_type, body) = build_multipart_form("assetData", name, mime, bytes, &[
        ("deviceAssetId", &asset),
        ("deviceId", "RustyShare"),
        ("fileCreatedAt", &timestamp),
        ("fileModifiedAt", &timestamp),
        ("filename", name),
    ]);
    let headers = [
        ("x-api-key".into(), key.into()),
        ("Content-Type".into(), content_type),
    ];
    let uploaded = send_http_request("POST", &format!("{base}/api/assets"), &headers, &body, 90_000)?;
    ensure_http_ok(&uploaded, "Immich upload")?;
    let response: serde_json::Value = serde_json::from_slice(&uploaded.body).map_err(|err| err.to_string())?;
    let id = response["id"].as_str().filter(|value| !value.is_empty()).ok_or("Immich did not return an asset ID")?;
    if !settings.immich_public_link {
        return Ok(format!("{base}/photos/{}", url_encode(id)));
    }
    let request = serde_json::json!({"type": "INDIVIDUAL", "assetIds": [id], "allowUpload": false,
        "allowDownload": true, "showMetadata": false}).to_string();
    let headers = [
        ("x-api-key".into(), key.into()),
        ("Content-Type".into(), "application/json".into()),
    ];
    let shared = send_http_request("POST", &format!("{base}/api/shared-links"), &headers, request.as_bytes(), 25_000)?;
    ensure_http_ok(&shared, "Immich share link")?;
    let response: serde_json::Value = serde_json::from_slice(&shared.body).map_err(|err| err.to_string())?;
    let share = response["key"].as_str().filter(|value| !value.is_empty()).ok_or("Immich did not return a share key")?;
    Ok(format!("{base}/share/{}", url_encode(share)))
}

pub(crate) fn upload_imageshack(
    name: &str,
    mime: &str,
    bytes: &[u8],
    settings: &ExtraDestinations,
) -> Result<String, String> {
    let key = settings.imageshack_key.trim();
    let token = settings.imageshack_token.trim();
    if key.is_empty() || token.is_empty() {
        return Err("ImageShack requires an API key and auth token".into());
    }
    let (content_type, body) = build_multipart_form(
        "file",
        name,
        mime,
        bytes,
        &[
            ("api_key", key),
            ("auth_token", token),
            ("public", if settings.imageshack_public { "y" } else { "n" }),
        ],
    );
    let response = send_http_request(
        "POST",
        "https://api.imageshack.com/v2/images",
        &[("Content-Type".into(), content_type)],
        &body,
        85_000,
    )?;
    ensure_http_ok(&response, "ImageShack upload")?;
    let json: serde_json::Value =
        serde_json::from_slice(&response.body).map_err(|err| err.to_string())?;
    let image = &json["result"]["images"][0];
    if let Some(url) = image["direct_link"]
        .as_str()
        .filter(|url| url.starts_with("https://"))
    {
        return Ok(url.to_string());
    }
    let item = |key: &str| {
        image[key]
            .as_str()
            .map(str::to_string)
            .or_else(|| image[key].as_u64().map(|value| value.to_string()))
    };
    match (item("server"), item("bucket"), item("filename")) {
        (Some(server), Some(bucket), Some(name)) => Ok(format!(
            "https://imagizer.imageshack.com/a/img{}/{}/{}",
            url_encode(&server),
            url_encode(&bucket),
            url_encode(&name)
        )),
        _ => Err("ImageShack did not return an uploaded image".into()),
    }
}

pub(crate) fn upload_flickr(
    name: &str,
    mime: &str,
    bytes: &[u8],
    settings: &ExtraDestinations,
) -> Result<String, String> {
    const URL: &str = "https://up.flickr.com/services/upload/";
    let key = settings.flickr_key.trim();
    let secret = settings.flickr_secret.trim();
    let token = settings.flickr_token.trim();
    let token_secret = settings.flickr_token_secret.trim();
    if [key, secret, token, token_secret]
        .iter()
        .any(|value| value.is_empty())
    {
        return Err("Flickr requires an OAuth consumer key and secret and an authorized access token and token secret".into());
    }
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    let time = chrono::Utc::now().timestamp().to_string();
    let public = if settings.flickr_public { "1" } else { "0" };
    let oauth = [
        ("oauth_consumer_key", key),
        ("oauth_nonce", &nonce),
        ("oauth_signature_method", "HMAC-SHA1"),
        ("oauth_timestamp", &time),
        ("oauth_token", token),
        ("oauth_version", "1.0"),
    ];
    let mut parameters = vec![("is_public", public)];
    parameters.extend(oauth);
    let normalized = parameters
        .iter()
        .map(|(key, value)| format!("{}={}", url_encode(key), url_encode(value)))
        .collect::<Vec<_>>()
        .join("&");
    let signed = format!("POST&{}&{}", url_encode(URL), url_encode(&normalized));
    let signing_key = format!("{}&{}", url_encode(secret), url_encode(token_secret));
    let signature = base64_encode(&hmac_sha1(signing_key.as_bytes(), signed.as_bytes()));
    let authorization = oauth
        .into_iter()
        .chain([("oauth_signature", signature.as_str())])
        .map(|(key, value)| format!("{key}=\"{}\"", url_encode(value)))
        .collect::<Vec<_>>()
        .join(", ");
    let (content_type, body) =
        build_multipart_form("photo", name, mime, bytes, &[("is_public", public)]);
    let response = send_http_request(
        "POST",
        URL,
        &[
            ("Content-Type".into(), content_type),
            ("Authorization".into(), format!("OAuth {authorization}")),
        ],
        &body,
        85_000,
    )?;
    ensure_http_ok(&response, "Flickr upload")?;
    let xml = response.body_text();
    let id = xml
        .split_once("<photoid>")
        .and_then(|(_, rest)| rest.split_once("</photoid>"))
        .map(|(id, _)| id.trim())
        .filter(|id| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()))
        .ok_or("Flickr did not return a photo ID. Check that the token can upload images.")?;
    Ok(format!("https://www.flickr.com/photo.gne?id={id}"))
}

fn sha1_bytes(data: &[u8]) -> [u8; 20] {
    let hash = crate::tools::utilities::sha1_hex(data);
    let mut output = [0; 20];
    for (index, byte) in output.iter_mut().enumerate() {
        *byte =
            u8::from_str_radix(&hash[index * 2..index * 2 + 2], 16).expect("SHA-1 is hexadecimal");
    }
    output
}

fn hmac_sha1(key: &[u8], message: &[u8]) -> [u8; 20] {
    let hashed_key;
    let key = if key.len() > 64 {
        hashed_key = sha1_bytes(key);
        &hashed_key[..]
    } else {
        key
    };
    let mut inner = vec![0x36; 64];
    let mut outer = vec![0x5c; 64];
    for (index, &byte) in key.iter().enumerate() {
        inner[index] ^= byte;
        outer[index] ^= byte;
    }
    inner.extend_from_slice(message);
    outer.extend_from_slice(&sha1_bytes(&inner));
    sha1_bytes(&outer)
}

pub(crate) fn upload_mega(
    file: &Path,
    name: &str,
    settings: &ExtraDestinations,
) -> Result<String, String> {
    let client = settings.mega_client_path.trim();
    if client.is_empty() || !Path::new(client).is_file() {
        return Err(
            "Set the path to MEGAclient.exe and sign in to MEGAcmd before uploading".into(),
        );
    }
    let folder = settings.mega_folder.trim().trim_matches('/');
    let remote_folder = format!("/{folder}");
    let target = format!("{}/{name}", remote_folder.trim_end_matches('/'));
    let run = |arguments: &[&std::ffi::OsStr]| -> Result<String, String> {
        let output = Command::new(client)
            .args(arguments)
            .creation_flags(0x08000000)
            .output()
            .map_err(|err| format!("Could not run MEGAcmd: {err}"))?;
        if !output.status.success() {
            return Err(format!(
                "MEGAcmd failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    };
    run(&["put".as_ref(), file.as_os_str(), remote_folder.as_ref()])?;
    let output = run(&["export".as_ref(), "-a".as_ref(), target.as_ref()])?;
    output
        .split_whitespace()
        .map(|value| value.trim_matches(['"', '\'', '(', ')']))
        .find(|value| {
            value.starts_with("https://mega.nz/file/") || value.starts_with("https://mega.nz/#!")
        })
        .map(str::to_string)
        .ok_or_else(|| "MEGAcmd did not return a public file link".into())
}

#[cfg(test)]
mod tests {
    #[test]
    fn oauth_hmac_matches_rfc_2202() {
        let signed = super::hmac_sha1(&[0x0b; 20], b"Hi There");
        assert_eq!(
            crate::uploader::crypto::hex_lower(&signed),
            "b617318655057264e28bc0b6fb378c8ef146be00"
        );
    }
}
