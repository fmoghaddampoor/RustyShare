//! Client-side encrypted text uploads using PrivateBin's version 2 format.

use super::crypto::base64_encode;
use super::http_client::send_http_request;
use super::providers::ensure_http_ok;
use aes_gcm::aead::consts::U16;
use aes_gcm::{aes::Aes256, AeadInPlace, AesGcm, KeyInit, Nonce};
use serde::Deserialize;
use serde_json::{json, Value};
use url::Url;

const ITERATIONS: u32 = 100_000;
type Cipher = AesGcm<Aes256, U16>;

#[derive(Deserialize)]
struct PasteResponse {
    status: u32,
    id: Option<String>,
    deletetoken: Option<String>,
    message: Option<String>,
}

/// Uploads an encrypted paste and returns its share URL and optional deletion URL.
pub(crate) fn upload(
    bytes: &[u8],
    settings: &super::extra_destinations::ExtraDestinations,
) -> Result<(String, Option<String>), String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "PrivateBin requires UTF-8 text")?;
    if text.is_empty() {
        return Err("PrivateBin paste is empty".into());
    }
    let mut endpoint = Url::parse(settings.privatebin_url.trim())
        .map_err(|_| "Set a PrivateBin server URL in Settings")?;
    if endpoint.scheme() != "https"
        || endpoint.host().is_none()
        || !endpoint.username().is_empty()
        || endpoint.password().is_some()
        || endpoint.query().is_some()
        || endpoint.fragment().is_some()
    {
        return Err("Use the HTTPS URL of the PrivateBin installation".into());
    }

    let mut randomness = [0; 56];
    getrandom::fill(&mut randomness)
        .map_err(|err| format!("Could not generate paste key material: {err}"))?;
    let (key, parameters) = randomness.split_at(32);
    let (iv, salt) = parameters.split_at(16);
    let expiration = settings.privatebin_expire.trim();
    let expiration = if expiration.is_empty() {
        "1week"
    } else {
        expiration
    };
    let data = encrypt_paste(
        text,
        &settings.privatebin_paste_password,
        key,
        iv,
        salt,
        expiration,
        settings.privatebin_burn,
    )?;
    let headers = request_headers(Some(settings));
    let result = send_http_request(
        "POST",
        endpoint.as_str(),
        &headers,
        data.to_string().as_bytes(),
        45_000,
    )?;
    ensure_http_ok(&result, "PrivateBin upload")?;
    let result: PasteResponse = serde_json::from_slice(&result.body)
        .map_err(|err| format!("Invalid PrivateBin response: {err}"))?;
    if result.status != 0 {
        return Err(result
            .message
            .unwrap_or_else(|| "PrivateBin rejected the paste".into()));
    }
    let id = result
        .id
        .filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or("PrivateBin did not return a paste ID")?;
    let deletion = result
        .deletetoken
        .filter(|token| !token.is_empty())
        .map(|token| {
            let mut url = endpoint.clone();
            url.query_pairs_mut()
                .append_pair("pasteid", &id)
                .append_pair("deletetoken", &token);
            url.into()
        });
    endpoint.set_query(Some(&id));
    let encoded_key = bs58::encode(key).into_string();
    let fragment = if settings.privatebin_burn {
        format!("-{encoded_key}")
    } else {
        encoded_key
    };
    endpoint.set_fragment(Some(&fragment));
    Ok((endpoint.into(), deletion))
}

/// Uses the PrivateBin deletion API for paste-token URLs recorded in history.
pub(crate) fn delete_if_paste_url(
    url: &str,
    settings: &super::extra_destinations::ExtraDestinations,
) -> Option<Result<(), String>> {
    let url = Url::parse(url).ok()?;
    if url.scheme() != "https" {
        return None;
    }
    let mut id = None;
    let mut token = None;
    for (name, value) in url.query_pairs() {
        match name.as_ref() {
            "pasteid" if id.is_none() => id = Some(value),
            "deletetoken" if token.is_none() => token = Some(value),
            _ => return None,
        }
    }
    id?;
    token?;
    let authenticated = Url::parse(settings.privatebin_url.trim())
        .ok()
        .filter(|endpoint| endpoint.origin() == url.origin() && endpoint.path() == url.path());
    let headers = request_headers(authenticated.map(|_| settings));
    Some((|| {
        let reply = send_http_request("GET", url.as_str(), &headers, &[], 20_000)?;
        ensure_http_ok(&reply, "PrivateBin deletion")?;
        let reply: PasteResponse = serde_json::from_slice(&reply.body)
            .map_err(|err| format!("Invalid PrivateBin deletion response: {err}"))?;
        if reply.status == 0 {
            Ok(())
        } else {
            Err(reply
                .message
                .unwrap_or_else(|| "Could not delete the PrivateBin paste".into()))
        }
    })())
}

fn request_headers(
    settings: Option<&super::extra_destinations::ExtraDestinations>,
) -> Vec<(String, String)> {
    let mut headers = vec![
        ("Content-Type".into(), "application/json".into()),
        ("X-Requested-With".into(), "JSONHttpRequest".into()),
    ];
    if let Some(settings) = settings.filter(|settings| !settings.privatebin_username.is_empty()) {
        let credentials = format!(
            "{}:{}",
            settings.privatebin_username, settings.privatebin_http_password
        );
        headers.push((
            "Authorization".into(),
            format!("Basic {}", base64_encode(credentials.as_bytes())),
        ));
    }
    headers
}

fn encrypt_paste(
    text: &str,
    password: &str,
    key: &[u8],
    iv: &[u8],
    salt: &[u8],
    expire: &str,
    burn: bool,
) -> Result<Value, String> {
    let adata = json!([
        [
            base64_encode(iv),
            base64_encode(salt),
            ITERATIONS,
            256,
            128,
            "aes",
            "gcm",
            "none"
        ],
        "plaintext",
        0,
        u8::from(burn)
    ]);
    let mut secret = key.to_vec();
    secret.extend_from_slice(password.as_bytes());
    let mut derived_key = [0; 32];
    pbkdf2::pbkdf2_hmac::<sha2::Sha256>(&secret, salt, ITERATIONS, &mut derived_key);
    let cipher = Cipher::new((&derived_key).into());
    let mut ciphertext = json!({"paste": text}).to_string().into_bytes();
    cipher
        .encrypt_in_place(
            Nonce::<U16>::from_slice(iv),
            adata.to_string().as_bytes(),
            &mut ciphertext,
        )
        .map_err(|_| "Could not encrypt the PrivateBin paste".to_owned())?;
    Ok(
        json!({"v": 2, "adata": adata, "meta": {"expire": expire}, "ct": base64_encode(&ciphertext)}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encrypted_paste_matches_independent_aes_gcm_test_vector() {
        let data = encrypt_paste(
            "RustyShare",
            "word",
            &[3; 32],
            &[4; 16],
            &[5; 8],
            "1day",
            true,
        )
        .unwrap();
        // Computed with Node's crypto module using the PrivateBin JSON as authenticated data.
        assert_eq!(
            data["ct"],
            "uTBFVeQ6Mq9cQJytMnqS835b1VYMaYpJu2SSU3prGFZDw62icTE="
        );
        assert_eq!(data["adata"][3], 1);
        assert_eq!(data["meta"]["expire"], "1day");
        assert!(!data.to_string().contains("RustyShare"));
    }
}
