pub mod windows;
mod legacy;
mod wizard;

use std::{ffi::OsString, io, path::PathBuf};
use windows_sys::Win32::Foundation::{
    ERROR_INSTALL_FAILURE, ERROR_INSTALL_USEREXIT, ERROR_SUCCESS,
};
use windows_sys::Win32::System::ApplicationInstallationAndServicing::{
    MsiCloseHandle, MsiCreateRecord, MsiGetPropertyW, MsiGetTargetPathW, MsiProcessMessage,
    MsiRecordSetStringW, INSTALLMESSAGE_ERROR, INSTALLMESSAGE_WARNING, MSIHANDLE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    IDNO, IDRETRY, IDYES, MB_DEFBUTTON2, MB_ICONWARNING, MB_RETRYCANCEL, MB_YESNOCANCEL,
};

pub const BINARIES: [&str; 2] = ["rustyshare.exe", "rustyshare-mcp.exe"];
pub const INSTALL_KEY: &str = r"Software\RustyShare\Installer";

/// Links the current session's Windows Installer log into the user's AppData.
#[no_mangle]
pub extern "system" fn ArchiveSetupLog(session: MSIHANDLE) -> u32 {
    let _ = rusty_msi::installer_log::archive_session(session);
    ERROR_SUCCESS
}

#[no_mangle]
pub extern "system" fn PrepareRustyShareInstall(session: MSIHANDLE) -> u32 {
    match prepare_install(session).and_then(|ready| {
        if ready { legacy::uninstall()?; }
        Ok(ready)
    }) {
        Ok(true) => ERROR_SUCCESS,
        Ok(false) => ERROR_INSTALL_USEREXIT,
        Err(err) => {
            message(
                session,
                INSTALLMESSAGE_ERROR as u32,
                &format!(
                    "Setup could not prepare the previous RustyShare installation. Exit RustyShare and run Setup again. {err}"
                ),
            );
            ERROR_INSTALL_FAILURE
        }
    }
}

fn prepare_install(session: MSIHANDLE) -> io::Result<bool> {
    let target = session_string(session, "INSTALLFOLDER", MsiGetTargetPathW)?;
    let previous = session_string(session, "PREVIOUSINSTALLFOLDER", MsiGetPropertyW)?;
    let paths = installation_images(PathBuf::from(target), PathBuf::from(previous));
    if windows::installed_processes(&paths)?.is_empty() {
        return Ok(true);
    }

    let ui = session_string(session, "UILevel", MsiGetPropertyW)?;
    if ui == "2" {
        windows::close_installed_processes(&paths)?;
        return Ok(true);
    }

    loop {
        match message(
            session,
            INSTALLMESSAGE_WARNING as u32 | MB_ICONWARNING | MB_YESNOCANCEL | MB_DEFBUTTON2,
            "RustyShare is running. Save your work and stop any active recording. Choose Yes to let Setup close RustyShare and continue, No to close it yourself, or Cancel to exit Setup.",
        ) {
            IDYES => {
                windows::close_installed_processes(&paths)?;
                return Ok(true);
            }
            IDNO => {
                if message(
                    session,
                    INSTALLMESSAGE_WARNING as u32 | MB_ICONWARNING | MB_RETRYCANCEL,
                    "Exit RustyShare from its notification-area icon, then choose Retry to continue Setup.",
                ) != IDRETRY
                {
                    return Ok(false);
                }
                if windows::installed_processes(&paths)?.is_empty() {
                    return Ok(true);
                }
            }
            _ => return Ok(false),
        }
    }
}

/// Returns the RustyShare process paths that can lock a new or previous installation.
fn installation_images(target: PathBuf, previous: PathBuf) -> Vec<PathBuf> {
    [target, previous, legacy::directory().unwrap_or_default()].into_iter()
        .filter(|folder| !folder.as_os_str().is_empty())
        .flat_map(|folder| BINARIES.map(|name| folder.join(name)))
        .collect()
}

fn session_string(
    session: MSIHANDLE,
    name: &str,
    read: unsafe extern "system" fn(MSIHANDLE, *const u16, *mut u16, *mut u32) -> u32,
) -> io::Result<OsString> {
    let mut value = vec![0; 32768];
    let mut length = value.len() as u32;
    let status = unsafe {
        read(
            session,
            windows::wide(name).as_ptr(),
            value.as_mut_ptr(),
            &mut length,
        )
    };
    if status != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    Ok(windows::os_string(&value[..length as usize]))
}

fn message(session: MSIHANDLE, kind: u32, text: &str) -> i32 {
    unsafe {
        let record = MsiCreateRecord(1);
        if record == 0 {
            return 0;
        }
        MsiRecordSetStringW(record, 0, windows::wide("[1]").as_ptr());
        MsiRecordSetStringW(record, 1, windows::wide(text).as_ptr());
        let response = MsiProcessMessage(session, kind as i32, record);
        MsiCloseHandle(record);
        response
    }
}
