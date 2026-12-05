//! MediaFire session signing and file upload polling.

use super::extra_destinations::ExtraDestinations;
use super::http_client::{build_multipart_form, send_http_request, upload_cancelled};
use super::providers::ensure_http_ok;
use crate::tools::utilities::{md5_hex, sha1_hex};
use serde_json::Value;
use std::time::{Duration, Instant};
use url::form_urlencoded;

const API: &str = "https://www.mediafire.com/api/";

/// Uploads a file using the account and application credentials supplied in Settings.
pub(crate) fn upload(
    name: &str,
    mime: &str,
    bytes: &[u8],
    settings: &ExtraDestinations,
) -> Result<String, String> {
    let email = settings.mediafire_email.trim();
    let password = &settings.mediafire_password;
    let app = settings.mediafire_app_id.trim();
    let api_key = settings.mediafire_api_key.trim();
    if [email, password, app, api_key]
        .iter()
        .any(|value| value.is_empty())
    {
        return Err(
            "MediaFire requires an account email, password, application ID and API key".into(),
        );
    }
    let signature = sha1_hex(&ascii_bytes(&format!("{email}{password}{app}{api_key}")));
    let reply = post_form(
        "user/get_session_token.php",
        &[
            ("email", email),
            ("password", password),
            ("application_id", app),
            ("token_version", "2"),
            ("response_format", "json"),
            ("signature", &signature),
        ],
    )?;
    let mut session = Session {
        token: response_string(&reply, "session_token")?.to_owned(),
        time: response_string(&reply, "time")?.to_owned(),
        key: response_number(&reply["secret_key"])
            .filter(|key| *key < 2_147_483_647)
            .ok_or("MediaFire did not return a valid session key")?,
    };

    let fields = [
        ("session_token", session.token.as_str()),
        ("path", settings.mediafire_path.trim()),
        ("response_format", "json"),
    ];
    let route = "upload/simple.php";
    let signature = session.sign(route, &fields);
    let query = encode_form(
        fields
            .into_iter()
            .chain([("signature", signature.as_str())]),
    );
    let (content_type, body) = build_multipart_form("Filedata", name, mime, bytes, &[]);
    let response = send_http_request(
        "POST",
        &format!("{API}{route}?{query}"),
        &[("Content-Type".into(), content_type)],
        &body,
        90_000,
    )?;
    let reply = parse_response(response)?;
    session.rotate(&reply);
    let progress = upload_status(&reply)?;
    let upload_key = response_string(progress, "key")?;

    let deadline = Instant::now() + Duration::from_secs(90);
    while Instant::now() < deadline {
        if upload_cancelled() {
            return Err("Upload cancelled by user".into());
        }
        let fields = [
            ("session_token", session.token.as_str()),
            ("key", upload_key),
            ("filename", name),
            ("response_format", "json"),
        ];
        let route = "upload/poll_upload.php";
        let signature = session.sign(route, &fields);
        let reply = post_form(
            route,
            &[&fields[..], &[("signature", signature.as_str())]].concat(),
        )?;
        session.rotate(&reply);
        let progress = upload_status(&reply)?;
        let status = response_number(&progress["status"])
            .ok_or("MediaFire did not return an upload status")?;
        if status == 99 {
            let key = response_string(progress, "quickkey")?;
            if !key.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
                return Err("MediaFire returned an invalid file key".into());
            }
            return Ok(format!("https://www.mediafire.com/view/{key}"));
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    Err("MediaFire did not finish processing the upload within 90 seconds".into())
}

struct Session {
    token: String,
    time: String,
    key: u64,
}

impl Session {
    fn sign(&self, route: &str, fields: &[(&str, &str)]) -> String {
        let query = fields
            .iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect::<Vec<_>>()
            .join("&");
        md5_hex(&ascii_bytes(&format!(
            "{}{}/api/{route}?{query}",
            self.key % 256,
            self.time
        )))
    }

    fn rotate(&mut self, response: &Value) {
        if response["new_key"] == "yes" {
            self.key = (self.key * 16_807) % 2_147_483_647;
        }
    }
}

fn ascii_bytes(text: &str) -> Vec<u8> {
    text.chars()
        .map(|ch| if ch.is_ascii() { ch as u8 } else { b'?' })
        .collect()
}

fn encode_form<'a>(fields: impl IntoIterator<Item = (&'a str, &'a str)>) -> String {
    form_urlencoded::Serializer::new(String::new())
        .extend_pairs(fields)
        .finish()
}

fn post_form(route: &str, fields: &[(&str, &str)]) -> Result<Value, String> {
    let body = encode_form(fields.iter().copied());
    parse_response(send_http_request(
        "POST",
        &format!("{API}{route}"),
        &[(
            "Content-Type".into(),
            "application/x-www-form-urlencoded".into(),
        )],
        body.as_bytes(),
        20_000,
    )?)
}

fn parse_response(response: super::http_client::HttpResponse) -> Result<Value, String> {
    ensure_http_ok(&response, "MediaFire")?;
    let mut data: Value =
        serde_json::from_slice(&response.body).map_err(|_| "Invalid MediaFire response")?;
    let data = data["response"].take();
    if data["result"] == "Success" {
        Ok(data)
    } else {
        Err(data["message"]
            .as_str()
            .unwrap_or("MediaFire rejected the request")
            .into())
    }
}

fn response_string<'a>(value: &'a Value, field: &str) -> Result<&'a str, String> {
    value[field]
        .as_str()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("MediaFire response is missing {field}"))
}

fn response_number(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
}

fn upload_status(reply: &Value) -> Result<&Value, String> {
    let status = &reply["doupload"];
    if response_number(&status["result"]) == Some(0) && status["fileerror"].is_null() {
        Ok(status)
    } else {
        Err(status["description"]
            .as_str()
            .unwrap_or("MediaFire did not accept the upload")
            .into())
    }
}
