use crate::config::AppSettings;
use crate::ipc::{IpcClient, IpcRequest, IpcResponse};
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;

const HOST: &str = "com.rustyshare.browser";
const MAX_MESSAGE: usize = 64 * 1024;

pub(crate) fn register_extension(executable: &Path, id: &str) -> Result<(), String> {
    let id = id.trim();
    if id.len() != 32 || !id.bytes().all(|byte| (b'a'..=b'p').contains(&byte)) {
        return Err(
            "Enter the 32-character extension ID shown on the browser's Extensions page".into(),
        );
    }
    let executable = executable.with_file_name("rustyshare-mcp.exe");
    if !executable.is_file() {
        return Err("Could not find rustyshare-mcp.exe next to RustyShare".into());
    }
    let manifest = serde_json::json!({
        "name": HOST, "description": "RustyShare browser upload", "type": "stdio",
        "path": executable, "allowed_origins": [format!("chrome-extension://{id}/")],
    });
    let folder = AppSettings::config_directory();
    std::fs::create_dir_all(&folder).map_err(|err| err.to_string())?;
    let manifest_path = folder.join("browser-host.json");
    std::fs::write(&manifest_path, manifest.to_string()).map_err(|err| err.to_string())?;
    for browser in [r"Google\Chrome", r"Microsoft\Edge"] {
        let registry = format!(r"HKCU\Software\{browser}\NativeMessagingHosts\{HOST}");
        let status = Command::new("reg.exe")
            .args(["add", &registry, "/ve", "/t", "REG_SZ", "/d"])
            .arg(&manifest_path)
            .arg("/f")
            .creation_flags(0x08000000)
            .output()
            .map_err(|err| err.to_string())?;
        if !status.status.success() {
            return Err(format!("Could not register the native host for {browser}"));
        }
    }
    Ok(())
}

/// Serves Chromium's length-prefixed native-messaging protocol for the registered extension.
pub fn run_native_host(origin: &str) -> std::io::Result<()> {
    let settings = AppSettings::load();
    let authorized = !settings.browser_extension_id.is_empty()
        && origin == format!("chrome-extension://{}/", settings.browser_extension_id);
    let mut input = std::io::stdin().lock();
    let mut output = std::io::stdout().lock();
    let mut header = [0; 4];
    while input.read_exact(&mut header).is_ok() {
        let length = u32::from_le_bytes(header) as usize;
        if length == 0 || length > MAX_MESSAGE {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "Invalid native message length",
            ));
        }
        let mut bytes = vec![0; length];
        input.read_exact(&mut bytes)?;
        let result = if authorized {
            handle_message(&bytes, &settings)
        } else {
            Err("This extension ID is not registered in RustyShare".into())
        };
        let reply = match result {
            Ok(message) => serde_json::json!({"ok": true, "message": message}),
            Err(message) => serde_json::json!({"ok": false, "message": message}),
        }
        .to_string();
        output.write_all(&(reply.len() as u32).to_le_bytes())?;
        output.write_all(reply.as_bytes())?;
        output.flush()?;
    }
    Ok(())
}

fn handle_message(bytes: &[u8], settings: &AppSettings) -> Result<String, String> {
    let request: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|err| err.to_string())?;
    if request["action"].as_str() != Some("upload") || !settings.mcp_ipc_enabled {
        return Err("Enable the local bridge in RustyShare to upload from the browser".into());
    }
    let url = request["url"]
        .as_str()
        .filter(|url| is_web_url(url))
        .ok_or("Use an HTTP or HTTPS URL")?;
    match IpcClient::send(
        settings.mcp_ipc_port,
        &IpcRequest::UploadFromBrowser {
            url: url.to_string(),
        },
    )? {
        IpcResponse::Ok { message, .. } => Ok(message),
        IpcResponse::Error { message } => Err(message),
    }
}

pub(crate) fn is_web_url(url: &str) -> bool {
    let Some(value) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
    else {
        return false;
    };
    !value.is_empty() && !value.starts_with('/') && !url.chars().any(char::is_whitespace)
}
