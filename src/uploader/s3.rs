//! Authenticated requests for path-style Amazon S3 and Cloudflare R2 buckets.

use super::{
    crypto::{sign_s3_v4, url_encode, S3CanonicalRequest},
    http_client::send_http_request,
    providers::{ensure_http_ok, UploaderSettings},
};
use serde::Deserialize;
use url::{Position, Url};

/// The storage browser and ordinary upload path share endpoint and signing rules.
pub(crate) struct Bucket<'a> {
    settings: &'a UploaderSettings,
    endpoint: Url,
}

/// The entries returned by a single ListObjectsV2 request.
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct ObjectPage {
    #[serde(default, rename = "Contents")]
    pub files: Vec<Object>,
    #[serde(default, rename = "CommonPrefixes")]
    pub folders: Vec<ObjectPrefix>,
    pub next_continuation_token: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Object {
    pub key: String,
    pub size: u64,
    #[serde(default)]
    pub last_modified: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct ObjectPrefix {
    pub prefix: String,
}

impl<'a> Bucket<'a> {
    /// Validates the connection settings without contacting the storage provider.
    pub fn new(settings: &'a UploaderSettings) -> Result<Self, String> {
        let endpoint = Url::parse(settings.s3_endpoint_url.trim())
            .map_err(|_| "Set the S3 endpoint URL in Settings")?;
        if !matches!(endpoint.scheme(), "https" | "http")
            || endpoint.host().is_none()
            || !endpoint.username().is_empty()
            || endpoint.password().is_some()
            || endpoint.query().is_some()
            || endpoint.fragment().is_some()
        {
            return Err(
                "Use an HTTP or HTTPS S3 endpoint without embedded credentials or query parameters"
                    .into(),
            );
        }
        if settings.s3_bucket.trim().trim_matches('/').is_empty()
            || settings.s3_access_key.trim().is_empty()
            || settings.s3_secret_key.trim().is_empty()
        {
            return Err("Set the S3 bucket name, access key, and secret key in Settings".into());
        }
        Ok(Self { settings, endpoint })
    }

    /// Lists direct children of a prefix, using the server's continuation token when supplied.
    pub fn list(&self, prefix: &str, next: Option<&str>) -> Result<ObjectPage, String> {
        let mut fields = vec![("delimiter", "/"), ("list-type", "2"), ("prefix", prefix)];
        fields.extend(next.map(|token| ("continuation-token", token)));
        fields.sort_unstable();
        let query = fields
            .into_iter()
            .map(|(name, value)| format!("{name}={}", url_encode(value)))
            .collect::<Vec<_>>()
            .join("&");
        let response = self.request("GET", None, &query, None, &[])?;
        quick_xml::de::from_str(&response.body_text())
            .map_err(|err| format!("Invalid S3 listing: {err}"))
    }

    /// Reads the contents of a single object protected by the configured S3 credentials.
    pub fn download(&self, key: &str) -> Result<Vec<u8>, String> {
        Ok(self.request("GET", Some(key), "", None, &[])?.body)
    }

    /// Deletes the object identified by the complete bucket key.
    pub fn delete(&self, key: &str) -> Result<(), String> {
        self.request("DELETE", Some(key), "", None, &[])?;
        Ok(())
    }

    pub fn rename(&self, source: &str, target: &str) -> Result<(), String> {
        if source == target {
            return Ok(());
        }
        self.copy_object(source, target)?;
        self.delete(source)
            .map_err(|err| format!("New object was copied, but the original remains: {err}"))
    }

    pub fn rename_folder(&self, source: &str, target: &str) -> Result<(), String> {
        if source == target {
            return Ok(());
        }
        let destination = self.list(target, None)?;
        if !destination.files.is_empty() || !destination.folders.is_empty() {
            return Err("A folder with that name already exists".into());
        }
        let mut keys = Vec::new();
        let mut next: Option<String> = None;
        let mut seen = std::collections::HashSet::new();
        loop {
            let prefix = url_encode(source);
            let mut query = format!("list-type=2&prefix={prefix}");
            if let Some(token) = &next {
                query = format!("continuation-token={}&{query}", url_encode(token));
            }
            let response = self.request("GET", None, &query, None, &[])?;
            let page: ObjectPage =
                quick_xml::de::from_str(&response.body_text()).map_err(|err| err.to_string())?;
            keys.extend(page.files.into_iter().map(|file| file.key));
            let Some(token) = page.next_continuation_token else {
                break;
            };
            if !seen.insert(token.clone()) {
                return Err("The server repeated its continuation token".into());
            }
            next = Some(token);
        }
        if keys.is_empty() {
            return Err("The original folder is empty or unavailable".into());
        }
        for (index, key) in keys.iter().enumerate() {
            let relative = key
                .strip_prefix(source)
                .ok_or("Server returned an object outside the selected folder")?;
            self.copy_object(key, &format!("{target}{relative}")).map_err(|err| {
                format!("Originals retained. {index} object(s) were copied before rename stopped: {err}")
            })?;
        }
        for (index, key) in keys.iter().enumerate() {
            self.delete(key).map_err(|err| {
                format!("All objects were copied. Cleanup stopped after {index} removals: {err}")
            })?;
        }
        Ok(())
    }

    fn copy_object(&self, source: &str, target: &str) -> Result<(), String> {
        let existing = self.send("HEAD", Some(target), "", None, &[], None)?;
        match existing.status {
            404 => {}
            200..=299 => return Err("An object with that name already exists".into()),
            _ => {
                return Err(format!(
                    "Could not check the new object name (HTTP {})",
                    existing.status
                ))
            }
        }
        let bucket = url_encode(self.settings.s3_bucket.trim().trim_matches('/'));
        let source = format!("/{bucket}/{}", encode_key(source));
        let response = self.send("PUT", Some(target), "", None, &[], Some(&source))?;
        ensure_http_ok(&response, "S3 copy")?;
        #[derive(Deserialize)]
        struct CopyResult {
            #[serde(rename = "ETag")]
            etag: String,
        }
        let result: CopyResult = quick_xml::de::from_str(&response.body_text())
            .map_err(|_| format!("S3 copy failed: {}", response.body_text()))?;
        if result.etag.is_empty() {
            return Err("S3 did not confirm the copied object".into());
        }
        Ok(())
    }

    /// Writes a single object and returns the configured public URL, if any.
    pub fn put(&self, key: &str, mime: &str, data: &[u8]) -> Result<String, String> {
        self.request("PUT", Some(key), "", Some(mime), data)?;
        let public_base = self
            .settings
            .s3_public_base_url
            .trim()
            .trim_end_matches('/');
        Ok(if public_base.is_empty() {
            format!(
                "{}{}",
                self.endpoint.origin().ascii_serialization(),
                self.path(Some(key))
            )
        } else {
            format!("{public_base}/{}", encode_key(key))
        })
    }

    fn path(&self, key: Option<&str>) -> String {
        let endpoint_path = self.endpoint.path().trim_end_matches('/');
        let bucket = url_encode(self.settings.s3_bucket.trim().trim_matches('/'));
        match key {
            Some(key) => format!("{endpoint_path}/{bucket}/{}", encode_key(key)),
            None => format!("{endpoint_path}/{bucket}"),
        }
    }

    fn request(
        &self,
        method: &str,
        key: Option<&str>,
        query: &str,
        mime: Option<&str>,
        payload: &[u8],
    ) -> Result<super::http_client::HttpResponse, String> {
        let response = self.send(method, key, query, mime, payload, None)?;
        ensure_http_ok(&response, "S3 / R2")?;
        Ok(response)
    }

    fn send(
        &self,
        method: &str,
        key: Option<&str>,
        query: &str,
        mime: Option<&str>,
        payload: &[u8],
        copy_source: Option<&str>,
    ) -> Result<super::http_client::HttpResponse, String> {
        let path = self.path(key);
        let mut url = format!("{}{}", self.endpoint.origin().ascii_serialization(), path);
        if !query.is_empty() {
            url.push('?');
            url.push_str(query);
        }
        let host = &self.endpoint[Position::BeforeHost..Position::AfterPort];
        let region = self.settings.s3_region.trim();
        let region = if region.is_empty() {
            "us-east-1"
        } else {
            region
        };
        let date = chrono::Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
        let canonical = S3CanonicalRequest {
            method,
            uri: &path,
            query,
            host,
            payload,
            copy_source,
        };
        let (auth, date, hash) = sign_s3_v4(
            canonical,
            region,
            self.settings.s3_access_key.trim(),
            self.settings.s3_secret_key.trim(),
            &date,
        );
        let mut headers = vec![
            ("Authorization".into(), auth),
            ("x-amz-date".into(), date),
            ("x-amz-content-sha256".into(), hash),
        ];
        headers.extend(mime.map(|mime| ("Content-Type".into(), mime.into())));
        headers.extend(copy_source.map(|source| ("x-amz-copy-source".into(), source.into())));
        send_http_request(method, &url, &headers, payload, 60_000)
    }
}

fn encode_key(key: &str) -> String {
    key.split('/').map(url_encode).collect::<Vec<_>>().join("/")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::time::Duration;

    #[test]
    fn browser_uses_signed_queries_and_encoded_object_keys() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}/s3", server.local_addr().unwrap());
        let listing = br#"<ListBucketResult xmlns="http://s3.amazonaws.com/doc/2006-03-01/"><Contents><Key>folder &amp; one/file a.png</Key><Size>5</Size></Contents><CommonPrefixes><Prefix>folder &amp; one/sub/</Prefix></CommonPrefixes><NextContinuationToken>abc+de/</NextContinuationToken></ListBucketResult>"#;
        let thread = std::thread::spawn(move || {
            for (request, status, response) in [
                ("GET /s3/bucket?continuation-token=before%2B%2F&delimiter=%2F&list-type=2&prefix=folder%20%26%20one%2F HTTP/1.1", "200 OK", &listing[..]),
                ("GET /s3/bucket/folder%20%26%20one/file%20a.png HTTP/1.1", "200 OK", &b"image"[..]),
                ("PUT /s3/bucket/new%20file.png HTTP/1.1", "200 OK", &[][..]),
                ("HEAD /s3/bucket/renamed%20file.png HTTP/1.1", "404 Not Found", &[][..]),
                ("PUT /s3/bucket/renamed%20file.png HTTP/1.1", "200 OK", &b"<CopyObjectResult><ETag>test-etag</ETag></CopyObjectResult>"[..]),
                ("DELETE /s3/bucket/folder%20%26%20one/file%20a.png HTTP/1.1", "200 OK", &[][..]),
            ] {
                let (mut stream, _) = server.accept().unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(8))).unwrap();
                let mut reader = BufReader::new(&mut stream);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                assert_eq!(line.trim(), request);
                let mut headers = String::new();
                loop {
                    line.clear();
                    if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" { break; }
                    headers.push_str(&line);
                }
                assert!(headers.contains("AWS4-HMAC-SHA256 Credential=test/"));
                if request.starts_with("PUT /s3/bucket/new") {
                    let mut body = [0; 5];
                    reader.read_exact(&mut body).unwrap();
                    assert_eq!(&body, b"image");
                }
                if request.starts_with("PUT /s3/bucket/renamed") {
                    assert!(headers.to_ascii_lowercase().contains("x-amz-copy-source: /bucket/folder%20%26%20one/file%20a.png"));
                    assert!(headers.contains("SignedHeaders=host;x-amz-content-sha256;x-amz-copy-source;x-amz-date"));
                }
                write!(stream, "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n", response.len()).unwrap();
                stream.write_all(response).unwrap();
            }
        });
        let settings = UploaderSettings {
            s3_endpoint_url: endpoint,
            s3_bucket: "bucket".into(),
            s3_access_key: "test".into(),
            s3_secret_key: "demo".into(),
            ..Default::default()
        };
        let bucket = Bucket::new(&settings).unwrap();
        let page = bucket.list("folder & one/", Some("before+/")).unwrap();
        assert_eq!(page.files[0].key, "folder & one/file a.png");
        assert_eq!(page.folders[0].prefix, "folder & one/sub/");
        assert_eq!(page.next_continuation_token.as_deref(), Some("abc+de/"));
        assert_eq!(bucket.download(&page.files[0].key).unwrap(), b"image");
        assert!(bucket
            .put("new file.png", "image/png", b"image")
            .unwrap()
            .ends_with("/new%20file.png"));
        bucket
            .rename(&page.files[0].key, "renamed file.png")
            .unwrap();
        thread.join().unwrap();
    }
}
