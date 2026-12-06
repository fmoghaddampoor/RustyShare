//! File-sharing API clients for Seafile, Streamable, and Plik.

use super::crypto::{base64_encode, url_encode};
use super::extra_destinations::ExtraDestinations;
use super::http_client::{build_multipart_form, send_http_request, upload_cancelled, HttpResponse};
use super::providers::ensure_http_ok;
use serde_json::{json, Value};
use std::time::{Duration, Instant};
use url::Url;

fn https_url(value: &str) -> Result<Url, String> {
    let parsed = Url::parse(value.trim()).map_err(|err| err.to_string())?;
    if parsed.scheme() != "https"
        || parsed.host().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return Err("Use an HTTPS address without credentials in the URL".into());
    }
    Ok(parsed)
}

fn server(value: &str) -> Result<Url, String> {
    let url = https_url(value)?;
    if url.query().is_some() || url.fragment().is_some() {
        return Err("Enter the base server URL without a query or a fragment".into());
    }
    Ok(url)
}

fn checked_json(response: HttpResponse, service: &str) -> Result<Value, String> {
    ensure_http_ok(&response, service)?;
    serde_json::from_slice(&response.body).map_err(|_| format!("{service} returned invalid JSON"))
}

fn value<'a>(object: &'a Value, key: &str) -> Result<&'a str, String> {
    object[key]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("The server omitted {key}"))
}

fn multipart(
    url: &str,
    name: &str,
    mime: &str,
    data: &[u8],
    fields: &[(&str, &str)],
    mut headers: Vec<(String, String)>,
) -> Result<HttpResponse, String> {
    let (content_type, body) = build_multipart_form("file", name, mime, data, fields);
    headers.push(("Content-Type".into(), content_type));
    send_http_request("POST", url, &headers, &body, 180_000)
}

pub(super) fn upload_seafile(
    name: &str,
    mime: &str,
    bytes: &[u8],
    extra: &ExtraDestinations,
) -> Result<String, String> {
    let host = server(&extra.seafile_server)?;
    let token = extra.seafile_token.trim();
    let library = extra.seafile_library.trim();
    if token.is_empty() || library.is_empty() {
        return Err("Set the Seafile token and library ID in Uploaders & Watch".into());
    }
    let folder = extra.seafile_folder.trim().trim_matches('/');
    let parent = if folder.is_empty() {
        "/".into()
    } else {
        format!("/{folder}")
    };
    let base = host.as_str().trim_end_matches('/');
    let base = base.strip_suffix("/api2").unwrap_or(base);
    let repo = format!("{base}/api2/repos/{}", url_encode(library));
    let auth = vec![("Authorization".into(), format!("Token {token}"))];
    let link = checked_json(
        send_http_request(
            "GET",
            &format!("{repo}/upload-link/?format=json"),
            &auth,
            &[],
            30_000,
        )?,
        "Seafile upload link",
    )?;
    let endpoint = host
        .join(
            link.as_str()
                .ok_or("Seafile did not return an upload URL")?,
        )
        .map_err(|err| err.to_string())?;
    let mut endpoint = https_url(endpoint.as_str())?;
    if endpoint.origin() != host.origin() {
        return Err("Seafile returned an upload URL on another origin".into());
    }
    endpoint.query_pairs_mut().append_pair("ret-json", "1");
    let uploaded = checked_json(
        multipart(
            endpoint.as_str(),
            name,
            mime,
            bytes,
            &[("filename", name), ("parent_dir", &parent)],
            auth.clone(),
        )?,
        "Seafile upload",
    )?;
    let uploaded_name = uploaded
        .pointer("/0/name")
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty() && !name.contains('/'))
        .ok_or("The file was uploaded but Seafile did not report its stored name")?;
    let path = format!("{}/{uploaded_name}", parent.trim_end_matches('/'));
    let body = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("p", &path)
        .append_pair("share_type", "download")
        .finish();
    let mut headers = auth;
    headers.push((
        "Content-Type".into(),
        "application/x-www-form-urlencoded".into(),
    ));
    let shared = send_http_request(
        "PUT",
        &format!("{repo}/file/shared-link/"),
        &headers,
        body.as_bytes(),
        30_000,
    )?;
    if let Some(location) = shared.header("Location") {
        if (200..400).contains(&shared.status) {
            let link = host.join(location).map_err(|err| err.to_string())?;
            return Ok(https_url(link.as_str())?.to_string());
        }
    }
    ensure_http_ok(&shared, "Seafile share link")?;
    let body: Value = serde_json::from_slice(&shared.body).unwrap_or_default();
    let link = body
        .as_str()
        .or_else(|| body["link"].as_str())
        .ok_or("The file was uploaded but Seafile returned no share link")?;
    Ok(https_url(link)?.to_string())
}

pub(super) fn upload_streamable(
    name: &str,
    mime: &str,
    bytes: &[u8],
    extra: &ExtraDestinations,
) -> Result<String, String> {
    if !mime.starts_with("video/") {
        return Err("Streamable accepts video files".into());
    }
    let email = extra.streamable_email.trim();
    let password = &extra.streamable_password;
    let auth = if email.is_empty() && password.is_empty() {
        Vec::new()
    } else {
        if email.is_empty() || password.is_empty() {
            return Err("Set both Streamable account fields".into());
        }
        vec![(
            "Authorization".into(),
            format!(
                "Basic {}",
                base64_encode(format!("{email}:{password}").as_bytes())
            ),
        )]
    };
    let uploaded = checked_json(
        multipart(
            "https://api.streamable.com/upload",
            name,
            mime,
            bytes,
            &[],
            auth.clone(),
        )?,
        "Streamable upload",
    )?;
    let shortcode = value(&uploaded, "shortcode")?;
    if !shortcode.bytes().all(|ch| ch.is_ascii_alphanumeric()) {
        return Err("Streamable returned an invalid video ID".into());
    }
    let result_url = format!("https://streamable.com/{shortcode}");
    let end = Instant::now() + Duration::from_secs(100);
    let endpoint = format!("https://api.streamable.com/videos/{shortcode}");
    while Instant::now() < end {
        if upload_cancelled() {
            return Err("Upload cancelled".into());
        }
        let current = checked_json(
            send_http_request("GET", &endpoint, &auth, &[], 20_000)?,
            "Streamable processing",
        )?;
        match current["status"].as_u64() {
            Some(2) => return Ok(result_url),
            Some(status) if status > 2 => {
                return Err("Streamable could not process the uploaded video".into())
            }
            Some(_) => std::thread::sleep(Duration::from_secs(1)),
            None => return Err("Streamable returned no video status".into()),
        }
    }
    Ok(result_url)
}

pub(super) fn upload_plik(
    name: &str,
    mime: &str,
    bytes: &[u8],
    extra: &ExtraDestinations,
) -> Result<String, String> {
    let base = server(&extra.plik_server)?;
    let base = base.as_str().trim_end_matches('/');
    let mut auth = Vec::new();
    if !extra.plik_token.trim().is_empty() {
        auth.push(("X-PlikToken".into(), extra.plik_token.trim().into()));
    }
    let mut headers = auth.clone();
    headers.push(("Content-Type".into(), "application/json".into()));
    let mut metadata = json!({"oneShot": extra.plik_one_shot, "files": {"0": {
        "fileName": name, "fileSize": bytes.len(), "fileType": mime,
    }}});
    if extra.plik_ttl_seconds > 0 {
        metadata["ttl"] = extra.plik_ttl_seconds.into();
    }
    let session = checked_json(
        send_http_request(
            "POST",
            &format!("{base}/upload"),
            &headers,
            metadata.to_string().as_bytes(),
            30_000,
        )?,
        "Plik upload session",
    )?;
    let file = session["files"]
        .as_object()
        .and_then(|files| files.values().next())
        .ok_or("Plik did not allocate a file ID")?;
    let url = format!(
        "{base}/file/{}/{}/{}",
        url_encode(value(&session, "id")?),
        url_encode(value(file, "id")?),
        url_encode(name)
    );
    auth.push((
        "X-UploadToken".into(),
        value(&session, "uploadToken")?.into(),
    ));
    let response = multipart(&url, name, mime, bytes, &[], auth)?;
    ensure_http_ok(&response, "Plik upload")?;
    Ok(url)
}
