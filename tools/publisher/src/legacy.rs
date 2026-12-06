//! Migrates the older per-user Inno Setup installation before the MSI transaction.
use std::{io, path::{Path, PathBuf}, process::Command};
use super::windows;

/// Per-user uninstall registration for the original RustyShare installer.
const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{3CC56F62-8A49-4963-80B3-CF95F68F5B05}_is1";

/// Returns the recorded legacy installation directory, if any.
pub(super) fn directory() -> Option<PathBuf> {
    windows::registry_path(KEY, "InstallLocation")
}

/// Runs the previous installer's registered uninstall executable after the app exits.
///
/// # Errors
/// Returns an error when the registration is incomplete or uninstallation fails.
pub(super) fn uninstall() -> io::Result<()> {
    let Some(command) = windows::registry_path(KEY, "UninstallString") else { return Ok(()); };
    let command = command.to_string_lossy();
    let executable = Path::new(command.trim_matches('"'));
    let invalid = || io::Error::other("Invalid legacy RustyShare uninstaller registration");
    let folder = directory().ok_or_else(invalid)?.canonicalize()?;
    let executable = executable.canonicalize()?;
    if !executable.parent().is_some_and(|parent| parent.as_os_str().eq_ignore_ascii_case(folder.as_os_str()))
        || !executable.file_name().is_some_and(|name| {
            let name = name.to_string_lossy().to_ascii_lowercase();
            name.starts_with("unins") && name.ends_with(".exe")
        })
    {
        return Err(invalid());
    }
    let status = Command::new(executable).args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]).status()?;
    if status.success() { Ok(()) } else { Err(io::Error::other(format!("Legacy uninstall exited with {status}"))) }
}
