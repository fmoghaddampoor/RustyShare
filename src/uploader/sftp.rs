//! Password-authenticated SFTP over libssh2, independent of Windows curl.

use super::{http_client, UploaderSettings};
use ssh2::{CheckResult, KnownHostFileKind, Session, Sftp};
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::Duration;

pub(crate) fn connect(settings: &UploaderSettings) -> Result<Sftp, String> {
    let host = settings
        .ftp_host
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']');
    let username = settings.ftp_username.trim();
    if host.is_empty() || username.is_empty() || host.contains('\0') || username.contains('\0') {
        return Err("Set a valid SFTP host and username in Uploaders & Watch".into());
    }
    let port = if settings.ftp_port == 0 {
        22
    } else {
        settings.ftp_port
    };
    let addresses = (host, port)
        .to_socket_addrs()
        .map_err(|err| err.to_string())?;
    let tcp = addresses
        .filter_map(|address| TcpStream::connect_timeout(&address, Duration::from_secs(10)).ok())
        .next()
        .ok_or_else(|| format!("Could not connect to SFTP at {host}:{port}"))?;
    let mut session = Session::new().map_err(|err| err.to_string())?;
    session.set_tcp_stream(tcp);
    session.set_timeout(30_000);
    session
        .handshake()
        .map_err(|err| format!("SFTP handshake failed: {err}"))?;
    let (key, _) = session
        .host_key()
        .ok_or("The SFTP server provided no host key")?;
    let path = dirs::home_dir()
        .ok_or("Could not locate the Windows user profile")?
        .join(".ssh")
        .join("known_hosts");
    let mut known = session.known_hosts().map_err(|err| err.to_string())?;
    if path.is_file() {
        known
            .read_file(&path, KnownHostFileKind::OpenSSH)
            .map_err(|err| format!("Could not read {}: {err}", path.display()))?;
    }
    match known.check_port(host, port, key) {
        CheckResult::Match => {}
        CheckResult::Mismatch => {
            return Err(format!("The SFTP host key for {host}:{port} changed"))
        }
        _ => {
            return Err(format!(
                "Verify the SFTP host key for {host}:{port} and add it to {}",
                path.display()
            ))
        }
    }
    session
        .userauth_password(username, &settings.ftp_password)
        .map_err(|err| format!("SFTP authentication failed: {err}"))?;
    session
        .sftp()
        .map_err(|err| format!("Could not start SFTP: {err}"))
}

pub(crate) fn remote_path(directory: &str, name: &str) -> String {
    let directory = directory.trim().trim_matches('/');
    if directory.is_empty() {
        format!("/{name}")
    } else if name.is_empty() {
        format!("/{directory}")
    } else {
        format!("/{directory}/{name}")
    }
}

pub(super) fn upload(
    settings: &UploaderSettings,
    directory: &str,
    filename: &str,
    source: &Path,
) -> Result<(), String> {
    let mut file = std::fs::File::open(source).map_err(|err| err.to_string())?;
    let sftp = connect(settings)?;
    let destination = remote_path(directory, filename);
    let temporary = remote_path(
        directory,
        &format!(".rustyshare-{}.tmp", uuid::Uuid::new_v4()),
    );
    let temporary = Path::new(&temporary);
    let mut target = sftp.create(temporary).map_err(|err| err.to_string())?;
    let progress = http_client::current_upload_transfer();
    let result = (|| {
        let mut buffer = [0; 64 * 1024];
        loop {
            if http_client::upload_cancelled() {
                return Err("Upload cancelled by user".into());
            }
            let read = file.read(&mut buffer).map_err(|err| err.to_string())?;
            if read == 0 {
                break;
            }
            target
                .write_all(&buffer[..read])
                .map_err(|err| err.to_string())?;
            if let Some(progress) = &progress {
                progress
                    .bytes_sent
                    .fetch_add(read as u64, Ordering::Relaxed);
            }
        }
        target.close().map_err(|err| err.to_string())?;
        sftp.rename(
            temporary,
            Path::new(&destination),
            Some(ssh2::RenameFlags::OVERWRITE),
        )
        .map_err(|err| err.to_string())
    })();
    drop(target);
    if result.is_err() {
        let _ = sftp.unlink(temporary);
    }
    result
}
