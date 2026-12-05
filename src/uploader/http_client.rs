use std::ffi::c_void;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

#[derive(Clone)]
pub(crate) struct UploadTransfer {
    pub bytes_sent: Arc<AtomicU64>,
    pub cancel: Arc<AtomicBool>,
}

thread_local! {
    static UPLOAD_TRANSFER: RefCell<Option<UploadTransfer>> = const { RefCell::new(None) };
}

pub(crate) fn track_upload<T>(transfer: UploadTransfer, upload: impl FnOnce() -> T) -> T {
    struct Restore(Option<UploadTransfer>);
    impl Drop for Restore {
        fn drop(&mut self) {
            UPLOAD_TRANSFER.replace(self.0.take());
        }
    }
    let _restore = Restore(UPLOAD_TRANSFER.replace(Some(transfer)));
    upload()
}

pub(crate) fn upload_cancelled() -> bool {
    UPLOAD_TRANSFER.with_borrow(|transfer| {
        transfer.as_ref().is_some_and(|t| t.cancel.load(Ordering::Relaxed))
    })
}

pub(crate) fn current_upload_transfer() -> Option<UploadTransfer> {
    UPLOAD_TRANSFER.with_borrow(Clone::clone)
}

const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
const WINHTTP_ACCESS_TYPE_NO_PROXY: u32 = 1;
const WINHTTP_FLAG_SECURE: u32 = 0x00800000;
const WINHTTP_ADDREQ_FLAG_ADD: u32 = 0x20000000;
const WINHTTP_ADDREQ_FLAG_REPLACE: u32 = 0x80000000;
const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
const WINHTTP_QUERY_RAW_HEADERS_CRLF: u32 = 22;
const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x20000000;

#[link(name = "winhttp")]
extern "system" {
    fn WinHttpOpen(
        pszAgentW: *const u16,
        dwAccessType: u32,
        pszProxyW: *const u16,
        pszProxyBypassW: *const u16,
        dwFlags: u32,
    ) -> *mut c_void;
    fn WinHttpSetTimeouts(
        hInternet: *mut c_void,
        nResolveTimeout: i32,
        nConnectTimeout: i32,
        nSendTimeout: i32,
        nReceiveTimeout: i32,
    ) -> i32;
    fn WinHttpConnect(
        hSession: *mut c_void,
        pswzServerName: *const u16,
        nServerPort: u16,
        dwReserved: u32,
    ) -> *mut c_void;
    fn WinHttpOpenRequest(
        hConnect: *mut c_void,
        pwszVerb: *const u16,
        pwszObjectName: *const u16,
        pwszVersion: *const u16,
        pwszReferrer: *const u16,
        ppwszAcceptTypes: *const *const u16,
        dwFlags: u32,
    ) -> *mut c_void;
    fn WinHttpAddRequestHeaders(
        hRequest: *mut c_void,
        lpszHeaders: *const u16,
        dwHeadersLength: u32,
        dwModifiers: u32,
    ) -> i32;
    fn WinHttpSendRequest(
        hRequest: *mut c_void,
        lpszHeaders: *const u16,
        dwHeadersLength: u32,
        lpOptional: *const c_void,
        dwOptionalLength: u32,
        dwTotalLength: u32,
        dwContext: usize,
    ) -> i32;
    fn WinHttpWriteData(
        hRequest: *mut c_void,
        lpBuffer: *const c_void,
        dwNumberOfBytesToWrite: u32,
        lpdwNumberOfBytesWritten: *mut u32,
    ) -> i32;
    fn WinHttpReceiveResponse(hRequest: *mut c_void, lpReserved: *mut c_void) -> i32;
    fn WinHttpQueryHeaders(
        hRequest: *mut c_void,
        dwInfoLevel: u32,
        pwszName: *const u16,
        lpBuffer: *mut c_void,
        lpdwBufferLength: *mut u32,
        lpdwIndex: *mut u32,
    ) -> i32;
    fn WinHttpQueryDataAvailable(
        hRequest: *mut c_void,
        lpdwNumberOfBytesAvailable: *mut u32,
    ) -> i32;
    fn WinHttpReadData(
        hRequest: *mut c_void,
        lpBuffer: *mut c_void,
        dwNumberOfBytesToRead: u32,
        lpdwNumberOfBytesRead: *mut u32,
    ) -> i32;
    fn WinHttpCloseHandle(hInternet: *mut c_void) -> i32;
}

/// Response returned from an HTTP/HTTPS request.
#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl HttpResponse {
    /// Decodes body lossily as UTF-8.
    pub fn body_text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    /// Case-insensitive lookup for a response HTTP header value.
    pub fn header(&self, name: &str) -> Option<&str> {
        let target = name.trim();
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(target))
            .map(|(_, v)| v.as_str())
    }
}

struct ParsedUrl {
    is_https: bool,
    host: String,
    port: u16,
    path_and_query: String,
}

fn parse_http_url(url: &str) -> Result<ParsedUrl, String> {
    let trimmed = url.trim();
    let (is_https, rest) = if let Some(r) = trimmed.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = trimmed.strip_prefix("http://") {
        (false, r)
    } else {
        return Err(format!("Unsupported URL scheme: {trimmed}"));
    };
    let (authority, path_and_query) = match rest.find('/') {
        Some(idx) => (&rest[..idx], rest[idx..].to_string()),
        None => (rest, "/".to_string()),
    };
    if authority.is_empty() {
        return Err(format!("Missing host in URL: {trimmed}"));
    }
    let default_port = if is_https { 443 } else { 80 };
    let (host, port) = if let Some(colon) = authority.rfind(':') {
        let port_str = &authority[colon + 1..];
        if let Ok(parsed_port) = port_str.parse::<u16>() {
            (authority[..colon].to_string(), parsed_port)
        } else {
            (authority.to_string(), default_port)
        }
    } else {
        (authority.to_string(), default_port)
    };
    Ok(ParsedUrl {
        is_https,
        host,
        port,
        path_and_query,
    })
}

fn to_wide_null(s: &str) -> Vec<u16> {
    let mut w: Vec<u16> = s.encode_utf16().collect();
    w.push(0);
    w
}

struct HandleGuard(*mut c_void);

impl Drop for HandleGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                WinHttpCloseHandle(self.0);
            }
        }
    }
}

/// Sends an HTTP or HTTPS request using Windows `winhttp.dll`.
pub fn send_http_request(
    method: &str,
    url: &str,
    headers: &[(String, String)],
    body: &[u8],
    timeout_ms: u32,
) -> Result<HttpResponse, String> {
    UPLOAD_TRANSFER.with_borrow(|transfer| {
        send_http_request_with_progress(
            method, url, headers, body, timeout_ms,
            transfer.as_ref().map(|t| t.bytes_sent.as_ref()),
            transfer.as_ref().map(|t| t.cancel.as_ref()),
        )
    })
}

/// Sends an HTTP/HTTPS request in 64 KB chunks while updating `bytes_sent` and honoring `cancel_flag`.
pub fn send_http_request_with_progress(
    method: &str,
    url: &str,
    headers: &[(String, String)],
    body: &[u8],
    timeout_ms: u32,
    bytes_sent: Option<&AtomicU64>,
    cancel_flag: Option<&AtomicBool>,
) -> Result<HttpResponse, String> {
    if cancel_flag.is_some_and(|c| c.load(Ordering::Relaxed)) {
        return Err("Upload cancelled by user".to_string());
    }
    let parsed = parse_http_url(url)?;
    let body_len = u32::try_from(body.len()).map_err(|_| "HTTP request body exceeds 4 GB".to_string())?;
    let is_loopback = parsed.host.eq_ignore_ascii_case("localhost")
        || parsed.host == "127.0.0.1"
        || parsed.host == "::1";
    let access_type = if is_loopback {
        WINHTTP_ACCESS_TYPE_NO_PROXY
    } else {
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY
    };

    let agent_w = to_wide_null("RustyShare/0.1");
    let host_w = to_wide_null(&parsed.host);
    let verb_w = to_wide_null(method);
    let path_w = to_wide_null(&parsed.path_and_query);

    unsafe {
        let session = WinHttpOpen(
            agent_w.as_ptr(),
            access_type,
            std::ptr::null(),
            std::ptr::null(),
            0,
        );
        if session.is_null() {
            return Err("WinHttpOpen failed".to_string());
        }
        let _session_guard = HandleGuard(session);

        let t = timeout_ms.clamp(1_000, 120_000) as i32;
        WinHttpSetTimeouts(session, t, t, t, t);

        let connect = WinHttpConnect(session, host_w.as_ptr(), parsed.port, 0);
        if connect.is_null() {
            return Err(format!("WinHttpConnect failed for {}:{}", parsed.host, parsed.port));
        }
        let _connect_guard = HandleGuard(connect);

        let flags = if parsed.is_https { WINHTTP_FLAG_SECURE } else { 0 };
        let request = WinHttpOpenRequest(
            connect,
            verb_w.as_ptr(),
            path_w.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            flags,
        );
        if request.is_null() {
            return Err("WinHttpOpenRequest failed".to_string());
        }
        let _request_guard = HandleGuard(request);

        for (k, v) in headers {
            let line = format!("{k}: {v}\r\n");
            let line_w = to_wide_null(&line);
            WinHttpAddRequestHeaders(
                request,
                line_w.as_ptr(),
                u32::MAX,
                WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
            );
        }

        let stream_chunks = (bytes_sent.is_some() || cancel_flag.is_some()) && !body.is_empty();
        if stream_chunks {
            let sent = WinHttpSendRequest(
                request,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                body_len,
                0,
            );
            if sent == 0 {
                let err = std::io::Error::last_os_error();
                return Err(format!("WinHttpSendRequest failed: {err}"));
            }
            const CHUNK: usize = 65_536;
            for chunk in body.chunks(CHUNK) {
                if cancel_flag.is_some_and(|c| c.load(Ordering::Relaxed)) {
                    return Err("Upload cancelled by user".to_string());
                }
                let mut written: u32 = 0;
                if WinHttpWriteData(
                    request,
                    chunk.as_ptr() as *const c_void,
                    chunk.len() as u32,
                    &mut written,
                ) == 0
                {
                    let err = std::io::Error::last_os_error();
                    return Err(format!("WinHttpWriteData failed: {err}"));
                }
                if written as usize != chunk.len() {
                    return Err("WinHTTP wrote an incomplete upload chunk".to_string());
                }
                if let Some(counter) = bytes_sent {
                    counter.fetch_add(written as u64, Ordering::Relaxed);
                }
            }
        } else {
            let body_ptr = if body.is_empty() {
                std::ptr::null()
            } else {
                body.as_ptr() as *const c_void
            };
            let sent = WinHttpSendRequest(
                request,
                std::ptr::null(),
                0,
                body_ptr,
                body_len,
                body_len,
                0,
            );
            if sent == 0 {
                let err = std::io::Error::last_os_error();
                return Err(format!("WinHttpSendRequest failed: {err}"));
            }
        }

        if WinHttpReceiveResponse(request, std::ptr::null_mut()) == 0 {
            let err = std::io::Error::last_os_error();
            return Err(format!("WinHttpReceiveResponse failed: {err}"));
        }

        let mut status_code: u32 = 0;
        let mut status_len: u32 = std::mem::size_of::<u32>() as u32;
        WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            std::ptr::null(),
            (&mut status_code as *mut u32) as *mut c_void,
            &mut status_len,
            std::ptr::null_mut(),
        );

        let mut hdr_bytes_len: u32 = 0;
        let _ = WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_RAW_HEADERS_CRLF,
            std::ptr::null(),
            std::ptr::null_mut(),
            &mut hdr_bytes_len,
            std::ptr::null_mut(),
        );
        let mut parsed_headers = Vec::new();
        if hdr_bytes_len > 2 {
            let mut hdr_buf = vec![0u16; (hdr_bytes_len as usize / 2) + 2];
            if WinHttpQueryHeaders(
                request,
                WINHTTP_QUERY_RAW_HEADERS_CRLF,
                std::ptr::null(),
                hdr_buf.as_mut_ptr() as *mut c_void,
                &mut hdr_bytes_len,
                std::ptr::null_mut(),
            ) != 0
            {
                let wchar_count = (hdr_bytes_len as usize) / 2;
                let raw_text = String::from_utf16_lossy(&hdr_buf[..wchar_count]);
                for line in raw_text.lines() {
                    if let Some((k, v)) = line.split_once(':') {
                        let key = k.trim();
                        if !key.is_empty() {
                            parsed_headers.push((key.to_string(), v.trim().to_string()));
                        }
                    }
                }
            }
        }

        let mut resp_body = Vec::new();
        loop {
            let mut avail: u32 = 0;
            if WinHttpQueryDataAvailable(request, &mut avail) == 0 {
                return Err(format!("WinHttpQueryDataAvailable failed: {}", std::io::Error::last_os_error()));
            }
            if avail == 0 {
                break;
            }
            let mut chunk = vec![0u8; avail as usize];
            let mut read_bytes: u32 = 0;
            if WinHttpReadData(
                request,
                chunk.as_mut_ptr() as *mut c_void,
                avail,
                &mut read_bytes,
            ) == 0 {
                return Err(format!("WinHttpReadData failed: {}", std::io::Error::last_os_error()));
            }
            if read_bytes == 0 {
                break;
            }
            resp_body.extend_from_slice(&chunk[..read_bytes as usize]);
        }

        Ok(HttpResponse {
            status: status_code as u16,
            headers: parsed_headers,
            body: resp_body,
        })
    }
}

/// Builds a `multipart/form-data` request body returning `(Content-Type, body_bytes)`.
pub fn build_multipart_form(
    field_name: &str,
    file_name: &str,
    mime_type: &str,
    file_bytes: &[u8],
    extra_fields: &[(&str, &str)],
) -> (String, Vec<u8>) {
    let boundary = "----RustyShareBoundary7f9c4e1a2b";
    let mut body = Vec::with_capacity(file_bytes.len() + 512);
    for (k, v) in extra_fields {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n").as_bytes(),
        );
    }
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        format!(
            "Content-Disposition: form-data; name=\"{field_name}\"; filename=\"{file_name}\"\r\nContent-Type: {mime_type}\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(file_bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

    (format!("multipart/form-data; boundary={boundary}"), body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::time::Duration;

    #[test]
    fn tracked_http_upload_reports_bytes_before_response() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let size = 150_000;
        let transfer = UploadTransfer {
            bytes_sent: Arc::new(AtomicU64::new(0)),
            cancel: Arc::new(AtomicBool::new(false)),
        };
        let progress = transfer.bytes_sent.clone();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
            let mut reader = BufReader::new(stream);
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap() > 0 && line != "\r\n" {
                line.clear();
            }
            let mut body = vec![0; size];
            reader.read_exact(&mut body).unwrap();
            assert!(body.iter().all(|byte| *byte == 42));
            for _ in 0..100 {
                if progress.load(Ordering::Relaxed) == size as u64 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            assert_eq!(progress.load(Ordering::Relaxed), size as u64);
            reader.get_mut().write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nOK").unwrap();
        });
        let response = track_upload(transfer, || {
            send_http_request("POST", &format!("http://{address}/upload"), &[], &vec![42; size], 5_000)
        }).unwrap();
        assert_eq!(response.body, b"OK");
        server.join().unwrap();
    }
}
