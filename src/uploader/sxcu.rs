use crate::uploader::crypto::{base64_encode, url_encode};
use crate::uploader::http_client::{build_multipart_form, send_http_request, HttpResponse};
use crate::uploader::providers::extract_json_path;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// ShareX `.sxcu` custom uploader definition (import/export compatible).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SxcuUploader {
    #[serde(rename = "Version")]
    pub version: String,
    #[serde(rename = "Name")]
    pub name: String,
    #[serde(rename = "DestinationType")]
    pub destination_type: String,
    #[serde(rename = "RequestMethod")]
    pub request_method: String,
    #[serde(rename = "RequestURL")]
    pub request_url: String,
    #[serde(rename = "Parameters")]
    pub parameters: BTreeMap<String, String>,
    #[serde(rename = "Headers")]
    pub headers: BTreeMap<String, String>,
    #[serde(rename = "Body")]
    pub body: String,
    #[serde(rename = "Arguments")]
    pub arguments: BTreeMap<String, String>,
    #[serde(rename = "FileFormName")]
    pub file_form_name: String,
    #[serde(rename = "URL")]
    pub url: String,
    #[serde(rename = "ThumbnailURL")]
    pub thumbnail_url: String,
    #[serde(rename = "DeletionURL")]
    pub deletion_url: String,
    #[serde(rename = "ErrorMessage")]
    pub error_message: String,
}

impl Default for SxcuUploader {
    fn default() -> Self {
        Self {
            version: "16.0.0".to_string(),
            name: "Custom SXCU".to_string(),
            destination_type: "ImageUploader, TextUploader, FileUploader".to_string(),
            request_method: "POST".to_string(),
            request_url: String::new(),
            parameters: BTreeMap::new(),
            headers: BTreeMap::new(),
            body: "MultipartFormData".to_string(),
            arguments: BTreeMap::new(),
            file_form_name: "file".to_string(),
            url: "$json:url$".to_string(),
            thumbnail_url: String::new(),
            deletion_url: String::new(),
            error_message: String::new(),
        }
    }
}

/// Parses a ShareX `.sxcu` JSON string into an `SxcuUploader`.
pub fn parse_sxcu_json(raw: &str) -> Result<SxcuUploader, String> {
    let trimmed = raw.trim().trim_start_matches('\u{feff}');
    let mut parsed: SxcuUploader = serde_json::from_str(trimmed)
        .map_err(|err| format!("Failed to parse .sxcu JSON: {err}"))?;
    if parsed.name.trim().is_empty() {
        parsed.name = parsed
            .request_url
            .split('/')
            .nth(2)
            .unwrap_or("Imported SXCU")
            .to_string();
    }
    Ok(parsed)
}

/// Serializes an `SxcuUploader` into ShareX-compatible `.sxcu` JSON.
pub fn serialize_sxcu_json(sxcu: &SxcuUploader) -> Result<String, String> {
    serde_json::to_string_pretty(sxcu).map_err(|err| format!("Failed to serialize .sxcu: {err}"))
}

/// Evaluates ShareX response syntax (`$json:...$`, `$regex:...$`, `$header:...$`, `$response$`, `$filename$`).
pub fn evaluate_sxcu_expression(expr: &str, resp: &HttpResponse, file_name: &str) -> String {
    let body_text = resp.body_text();
    let parsed_json: Option<serde_json::Value> = serde_json::from_slice(&resp.body).ok();
    let mut out = String::with_capacity(expr.len() + 32);
    let mut rest = expr;

    while let Some(start) = rest.find('$') {
        out.push_str(&rest[..start]);
        let after_start = &rest[start + 1..];
        if let Some(end) = after_start.find('$') {
            let token = &after_start[..end];
            let replacement = resolve_sxcu_token(token, resp, &body_text, parsed_json.as_ref(), file_name);
            out.push_str(&replacement);
            rest = &after_start[end + 1..];
        } else {
            out.push('$');
            rest = after_start;
        }
    }
    out.push_str(rest);
    out
}

fn resolve_sxcu_token(
    token: &str,
    resp: &HttpResponse,
    body_text: &str,
    parsed_json: Option<&serde_json::Value>,
    file_name: &str,
) -> String {
    if token.eq_ignore_ascii_case("response") {
        return body_text.trim().to_string();
    }
    if token.eq_ignore_ascii_case("filename") {
        return file_name.to_string();
    }
    if let Some(path) = token.strip_prefix("json:") {
        if let Some(json) = parsed_json {
            return extract_json_path(json, path.trim()).unwrap_or_default();
        }
        return String::new();
    }
    if let Some(hdr) = token.strip_prefix("header:") {
        return resp.header(hdr.trim()).unwrap_or_default().to_string();
    }
    if let Some(pattern) = token.strip_prefix("regex:") {
        let (pat, group_idx) = if let Some((p, g)) = pattern.rsplit_once('|') {
            if let Ok(idx) = g.trim().parse::<usize>() {
                (p, idx)
            } else {
                (pattern, 1)
            }
        } else {
            (pattern, 1)
        };
        if let Ok(re) = Regex::new(pat) {
            if let Some(caps) = re.captures(body_text) {
                if let Some(m) = caps.get(group_idx).or_else(|| caps.get(0)) {
                    return m.as_str().to_string();
                }
            }
        }
        return String::new();
    }
    format!("${token}$")
}

/// Uploads `file_bytes` using a ShareX `.sxcu` custom uploader configuration.
/// Returns `(direct_url, thumbnail_url, deletion_url)`.
pub fn upload_via_sxcu(
    sxcu: &SxcuUploader,
    file_name: &str,
    mime: &str,
    file_bytes: &[u8],
) -> Result<(String, Option<String>, Option<String>), String> {
    let base_url = sxcu.request_url.trim();
    if base_url.is_empty() {
        return Err(format!("SXCU '{}' has an empty RequestURL", sxcu.name));
    }
    let method = if sxcu.request_method.trim().is_empty() {
        "POST"
    } else {
        sxcu.request_method.trim()
    };

    let mut target_url = substitute_request_vars(base_url, file_name, file_bytes);
    if !sxcu.parameters.is_empty() {
        let sep = if target_url.contains('?') { '&' } else { '?' };
        let query: Vec<String> = sxcu
            .parameters
            .iter()
            .map(|(k, v)| {
                let val = substitute_request_vars(v, file_name, file_bytes);
                format!("{}={}", url_encode(k), url_encode(&val))
            })
            .collect();
        target_url.push(sep);
        target_url.push_str(&query.join("&"));
    }

    let mut headers: Vec<(String, String)> = sxcu
        .headers
        .iter()
        .map(|(k, v)| (k.clone(), substitute_request_vars(v, file_name, file_bytes)))
        .collect();

    let body_mode = sxcu.body.trim().to_ascii_lowercase();
    let req_body = match body_mode.as_str() {
        "binary" => {
            if !headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("Content-Type")) {
                headers.push(("Content-Type".to_string(), mime.to_string()));
            }
            file_bytes.to_vec()
        }
        "formurlencoded" => {
            if !headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("Content-Type")) {
                headers.push((
                    "Content-Type".to_string(),
                    "application/x-www-form-urlencoded".to_string(),
                ));
            }
            let pairs: Vec<String> = sxcu
                .arguments
                .iter()
                .map(|(k, v)| {
                    let val = substitute_request_vars(v, file_name, file_bytes);
                    format!("{}={}", url_encode(k), url_encode(&val))
                })
                .collect();
            pairs.join("&").into_bytes()
        }
        "json" => {
            if !headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("Content-Type")) {
                headers.push(("Content-Type".to_string(), "application/json".to_string()));
            }
            let mut map = serde_json::Map::new();
            for (k, v) in &sxcu.arguments {
                let val = substitute_request_vars(v, file_name, file_bytes);
                map.insert(k.clone(), serde_json::Value::String(val));
            }
            serde_json::Value::Object(map).to_string().into_bytes()
        }
        "none" => Vec::new(),
        _ => {
            let field = if sxcu.file_form_name.trim().is_empty() {
                "file"
            } else {
                sxcu.file_form_name.trim()
            };
            let substituted: Vec<(String, String)> = sxcu
                .arguments
                .iter()
                .map(|(k, v)| (k.clone(), substitute_request_vars(v, file_name, file_bytes)))
                .collect();
            let extra_refs: Vec<(&str, &str)> = substituted
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect();
            let (ctype, mp_body) = build_multipart_form(field, file_name, mime, file_bytes, &extra_refs);
            headers.push(("Content-Type".to_string(), ctype));
            mp_body
        }
    };

    let resp = send_http_request(method, &target_url, &headers, &req_body, 60_000)?;
    if !(200..300).contains(&resp.status) {
        let custom_err = if !sxcu.error_message.trim().is_empty() {
            evaluate_sxcu_expression(&sxcu.error_message, &resp, file_name)
        } else {
            String::new()
        };
        let detail = if custom_err.trim().is_empty() {
            resp.body_text().trim().to_string()
        } else {
            custom_err
        };
        return Err(format!("SXCU '{}' HTTP {}: {}", sxcu.name, resp.status, detail));
    }

    let url_expr = if sxcu.url.trim().is_empty() {
        "$response$"
    } else {
        sxcu.url.trim()
    };
    let direct_url = evaluate_sxcu_expression(url_expr, &resp, file_name)
        .trim()
        .to_string();
    if direct_url.is_empty() {
        return Err(format!(
            "SXCU '{}' did not produce a URL from expression '{}'",
            sxcu.name, url_expr
        ));
    }
    let thumb_url = if sxcu.thumbnail_url.trim().is_empty() {
        None
    } else {
        let val = evaluate_sxcu_expression(&sxcu.thumbnail_url, &resp, file_name)
            .trim()
            .to_string();
        if val.is_empty() { None } else { Some(val) }
    };
    let del_url = if sxcu.deletion_url.trim().is_empty() {
        None
    } else {
        let val = evaluate_sxcu_expression(&sxcu.deletion_url, &resp, file_name)
            .trim()
            .to_string();
        if val.is_empty() { None } else { Some(val) }
    };
    Ok((direct_url, thumb_url, del_url))
}

fn substitute_request_vars(input: &str, file_name: &str, file_bytes: &[u8]) -> String {
    let mut out = input.replace("$filename$", file_name);
    if out.contains("$input$") {
        let text = String::from_utf8_lossy(file_bytes);
        out = out.replace("$input$", &text);
    }
    if out.contains("$base64$") {
        out = out.replace("$base64$", &base64_encode(file_bytes));
    }
    out
}