use crate::uploader::crypto::{base64_encode, sha256, url_encode};
use crate::uploader::http_client::send_http_request;
use crate::uploader::providers::{extract_json_path, UploaderProvider};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Supported OAuth 2.0 providers for one-click browser sign-in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OAuthProvider {
    Imgur,
    Dropbox,
    OneDrive,
    GoogleDrive,
    /// Google OAuth with the Cloud Storage object write scope.
    GoogleCloudStorage,
}

impl OAuthProvider {
    pub(crate) fn for_uploader(provider: UploaderProvider) -> Option<Self> {
        match provider {
            UploaderProvider::Imgur => Some(Self::Imgur),
            UploaderProvider::Dropbox => Some(Self::Dropbox),
            UploaderProvider::OneDrive => Some(Self::OneDrive),
            UploaderProvider::GoogleDrive => Some(Self::GoogleDrive),
            UploaderProvider::GoogleCloudStorage => Some(Self::GoogleCloudStorage),
            _ => None,
        }
    }

    /// Display name.
    pub fn label(self) -> &'static str {
        match self {
            OAuthProvider::Imgur => "Imgur",
            OAuthProvider::Dropbox => "Dropbox",
            OAuthProvider::OneDrive => "Microsoft OneDrive",
            OAuthProvider::GoogleDrive => "Google Drive",
            OAuthProvider::GoogleCloudStorage => "Google Cloud Storage",
        }
    }
}

/// Token / authorization code returned from a loopback OAuth redirect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OAuthCallbackResult {
    pub access_token: Option<String>,
    pub code: Option<String>,
    pub refresh_token: Option<String>,
    pub expires_in: Option<u64>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OAuthSession {
    client_id: String,
    client_secret: String,
    pub(crate) access_token: String,
    refresh_token: Option<String>,
    expires_at: Option<u64>,
}

impl std::fmt::Debug for OAuthSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OAuthSession").finish_non_exhaustive()
    }
}

fn unix_seconds() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

impl OAuthSession {
    pub(crate) fn from_sign_in(tokens: OAuthCallbackResult, client_id: String, client_secret: String) -> Result<Self, String> {
        Ok(Self {
            access_token: tokens.access_token.ok_or("OAuth provider did not return an access token")?,
            refresh_token: tokens.refresh_token,
            expires_at: tokens.expires_in.map(|seconds| unix_seconds().saturating_add(seconds)),
            client_id,
            client_secret,
        })
    }

    pub(crate) fn refresh_if_needed(&self, provider: OAuthProvider) -> Result<Option<Self>, String> {
        if self.expires_at.is_some_and(|expires| expires > unix_seconds().saturating_add(60)) {
            return Ok(None);
        }
        let Some(refresh_token) = &self.refresh_token else { return Ok(None) };
        type RefreshCache = HashMap<OAuthProvider, (String, OAuthSession)>;
        static CACHE: OnceLock<Mutex<RefreshCache>> = OnceLock::new();
        let mut cache = CACHE.get_or_init(Default::default).lock()
            .map_err(|_| "OAuth refresh cache is unavailable".to_string())?;
        if let Some((prior_token, newer)) = cache.get(&provider) {
            if prior_token == &self.access_token && newer.expires_at.is_none_or(|expires| expires > unix_seconds()) {
                return Ok(Some(newer.clone()));
            }
        }
        let params = format!("grant_type=refresh_token&refresh_token={}", url_encode(refresh_token));
        let tokens = request_token(provider, &self.client_id, &self.client_secret, params)?;
        let mut refreshed = Self::from_sign_in(tokens, self.client_id.clone(), self.client_secret.clone())?;
        if refreshed.refresh_token.is_none() {
            refreshed.refresh_token.clone_from(&self.refresh_token);
        }
        cache.insert(provider, (self.access_token.clone(), refreshed.clone()));
        Ok(Some(refreshed))
    }
}

/// Builds the browser OAuth authorization URL for `provider`.
pub fn build_authorize_url(
    provider: OAuthProvider,
    client_id: &str,
    redirect_uri: &str,
    state: &str,
) -> String {
    let cid = url_encode(client_id.trim());
    let redir = url_encode(redirect_uri.trim());
    let st = url_encode(state);
    match provider {
        OAuthProvider::Imgur => format!(
            "https://api.imgur.com/oauth2/authorize?client_id={cid}&redirect_uri={redir}&response_type=code&state={st}"
        ),
        OAuthProvider::Dropbox => format!(
            "https://www.dropbox.com/oauth2/authorize?client_id={cid}&redirect_uri={redir}&response_type=code&token_access_type=offline&state={st}"
        ),
        OAuthProvider::OneDrive => format!(
            "https://login.microsoftonline.com/common/oauth2/v2.0/authorize?client_id={cid}&response_type=code&redirect_uri={redir}&scope=Files.ReadWrite%20offline_access&state={st}"
        ),
        OAuthProvider::GoogleDrive => format!(
            "https://accounts.google.com/o/oauth2/v2/auth?client_id={cid}&redirect_uri={redir}&response_type=code&scope=https%3A%2F%2Fwww.googleapis.com%2Fauth%2Fdrive.file&access_type=offline&prompt=consent&state={st}"
        ),
        OAuthProvider::GoogleCloudStorage => format!(
            "https://accounts.google.com/o/oauth2/v2/auth?client_id={cid}&redirect_uri={redir}&response_type=code&scope=https%3A%2F%2Fwww.googleapis.com%2Fauth%2Fdevstorage.read_write&access_type=offline&prompt=consent&state={st}"
        ),
    }
}

/// Runs a temporary `127.0.0.1:{port}` HTTP callback server waiting for an OAuth redirect.
/// Handles both `?code=...` query callbacks and `#access_token=...` URL fragments via JS relay.
pub fn run_loopback_oauth_listener(
    port: u16,
    timeout_secs: u64,
) -> Result<OAuthCallbackResult, String> {
    let listener = TcpListener::bind(("127.0.0.1", port))
        .map_err(|err| format!("Failed to bind OAuth loopback port {port}: {err}"))?;
    receive_oauth_callback(listener, timeout_secs, None)
}

pub(crate) fn browser_sign_in(
    provider: OAuthProvider,
    client_id: &str,
    client_secret: &str,
    open_browser: impl FnOnce(&str),
) -> Result<OAuthCallbackResult, String> {
    let listener = TcpListener::bind(("127.0.0.1", 48271))
        .map_err(|err| format!("Failed to bind OAuth callback port 48271: {err}"))?;
    let redirect_uri = "http://127.0.0.1:48271/callback";
    let state = uuid::Uuid::new_v4().to_string();
    let mut auth_url = build_authorize_url(provider, client_id, redirect_uri, &state);
    let verifier = (provider != OAuthProvider::Imgur).then(|| {
        format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple())
    });
    if let Some(verifier) = &verifier {
        let challenge = base64_encode(&sha256(verifier.as_bytes()))
            .trim_end_matches('=').replace('+', "-").replace('/', "_");
        auth_url.push_str(&format!("&code_challenge_method=S256&code_challenge={challenge}"));
    }
    open_browser(&auth_url);
    let callback = receive_oauth_callback(listener, 120, Some(&state))?;
    if provider == OAuthProvider::Imgur && callback.access_token.is_some() {
        return Ok(callback);
    }
    let code = callback.code.ok_or_else(|| "OAuth callback did not include an authorization code".to_string())?;
    exchange_code(provider, client_id, client_secret, &code, redirect_uri, verifier.as_deref())
}

fn receive_oauth_callback(
    listener: TcpListener,
    timeout_secs: u64,
    expected_state: Option<&str>,
) -> Result<OAuthCallbackResult, String> {
    listener.set_nonblocking(true).map_err(|err| format!("OAuth listener setup failed: {err}"))?;
    let deadline = Instant::now() + Duration::from_secs(timeout_secs.max(10));

    while Instant::now() < deadline {
        match listener.accept() {
            Ok((mut stream, _)) => {
                let mut buf = [0u8; 4096];
                let _ = stream.set_read_timeout(Some(Duration::from_millis(800)));
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let path_query = req
                    .lines()
                    .next()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .unwrap_or("/");
                let (path, query) = path_query.split_once('?').unwrap_or((path_query, ""));
                if path != "/callback" {
                    write_html_response(&mut stream, "This is the RustyShare OAuth callback server.");
                    continue;
                }
                let params = parse_query_params(query);
                if !query.is_empty() && expected_state.is_some_and(|state| {
                    params.get("state").map(String::as_str) != Some(state)
                }) {
                    write_html_response(&mut stream, "Invalid sign-in state. Return to the original RustyShare sign-in tab.");
                    continue;
                }

                if let Some(err) = params.get("error") {
                    write_html_response(&mut stream, "Sign-in was cancelled. You may close this tab.");
                    return Err(format!("OAuth provider returned error: {err}"));
                }
                if let Some(tok) = params.get("access_token") {
                    let html = "<html><body><h3>RustyShare signed in!</h3><p>Token received. You may close this browser tab.</p></body></html>";
                    write_html_response(&mut stream, html);
                    return Ok(OAuthCallbackResult {
                        access_token: Some(tok.clone()),
                        code: None,
                        refresh_token: params.get("refresh_token").cloned(),
                        expires_in: params.get("expires_in").and_then(|value| value.parse().ok()),
                    });
                }
                if let Some(code) = params.get("code") {
                    let html = "<html><body><h3>RustyShare authorized!</h3><p>Exchanging code for access token. You may close this browser tab.</p></body></html>";
                    write_html_response(&mut stream, html);
                    return Ok(OAuthCallbackResult {
                        access_token: None,
                        code: Some(code.clone()),
                        refresh_token: None,
                        expires_in: None,
                    });
                }

                // Fragment-based implicit flow (#access_token=...) needs browser JS to forward fragment as query.
                let relay_html = r#"<!DOCTYPE html><html><body><p>Completing sign-in...</p><script>
                if (location.hash && location.hash.length > 1) {
                  location.replace('/callback?' + location.hash.substring(1));
                } else {
                  document.body.innerHTML = '<h3>No authorization token found in callback.</h3>';
                }
                </script></body></html>"#;
                write_html_response(&mut stream, relay_html);
            }
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(80));
            }
            Err(err) => return Err(format!("OAuth listener error: {err}")),
        }
    }
    Err("Timed out waiting for browser OAuth sign-in".to_string())
}

/// Exchanges an OAuth `code` for an `access_token` (+ optional `refresh_token`).
pub fn exchange_oauth_code(
    provider: OAuthProvider,
    client_id: &str,
    client_secret: &str,
    code: &str,
    redirect_uri: &str,
) -> Result<OAuthCallbackResult, String> {
    exchange_code(provider, client_id, client_secret, code, redirect_uri, None)
}

fn exchange_code(
    provider: OAuthProvider,
    client_id: &str,
    client_secret: &str,
    code: &str,
    redirect_uri: &str,
    verifier: Option<&str>,
) -> Result<OAuthCallbackResult, String> {
    let mut form = format!("grant_type=authorization_code&code={}&redirect_uri={}",
        url_encode(code.trim()), url_encode(redirect_uri.trim()));
    if let Some(verifier) = verifier {
        form.push_str(&format!("&code_verifier={}", url_encode(verifier)));
    }
    let mut result = request_token(provider, client_id, client_secret, form)?;
    result.code = Some(code.to_string());
    Ok(result)
}

fn request_token(
    provider: OAuthProvider,
    client_id: &str,
    client_secret: &str,
    mut form: String,
) -> Result<OAuthCallbackResult, String> {
    let token_url = match provider {
        OAuthProvider::Imgur => "https://api.imgur.com/oauth2/token",
        OAuthProvider::Dropbox => "https://api.dropboxapi.com/oauth2/token",
        OAuthProvider::OneDrive => "https://login.microsoftonline.com/common/oauth2/v2.0/token",
        OAuthProvider::GoogleDrive | OAuthProvider::GoogleCloudStorage => "https://oauth2.googleapis.com/token",
    };
    form.push_str(&format!("&client_id={}", url_encode(client_id.trim())));
    if !client_secret.trim().is_empty() {
        form.push_str(&format!("&client_secret={}", url_encode(client_secret.trim())));
    }
    let headers = vec![(
        "Content-Type".to_string(),
        "application/x-www-form-urlencoded".to_string(),
    )];
    let resp = send_http_request("POST", token_url, &headers, form.as_bytes(), 25_000)?;
    if !(200..300).contains(&resp.status) {
        return Err(format!(
            "{} token exchange HTTP {}: {}",
            provider.label(),
            resp.status,
            resp.body_text()
        ));
    }
    let json: serde_json::Value = serde_json::from_slice(&resp.body)
        .map_err(|err| format!("OAuth JSON parse error: {err}"))?;
    let access_token = extract_json_path(&json, "access_token")
        .ok_or_else(|| "OAuth token response missing access_token".to_string())?;
    let refresh_token = extract_json_path(&json, "refresh_token");
    Ok(OAuthCallbackResult {
        access_token: Some(access_token),
        code: None,
        refresh_token,
        expires_in: json["expires_in"].as_u64().or_else(|| json["expires_in"].as_str()?.parse().ok()),
    })
}

fn parse_query_params(query: &str) -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            map.insert(url_decode(k), url_decode(v));
        }
    }
    map
}

fn url_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
        } else if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(b) = u8::from_str_radix(hex_str, 16) {
                    out.push(b);
                    i += 3;
                    continue;
                }
            }
            out.push(bytes[i]);
            i += 1;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

fn write_html_response(stream: &mut std::net::TcpStream, html: &str) {
    let reply = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        html.len(),
        html
    );
    let _ = stream.write_all(reply.as_bytes());
    let _ = stream.flush();
}
