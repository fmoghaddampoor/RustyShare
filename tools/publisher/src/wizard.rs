//! Connects RustyShare's MSI to the shared RustyMsi wizard.
use std::{io, path::Path};
use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::{
    IDOK, MB_DEFBUTTON2, MB_ICONWARNING, MB_OK, MB_OKCANCEL, MessageBoxW,
}};
use crate::{installation_images, windows};

/// Opens the embedded interactive wizard before the MSI transaction starts.
///
/// # Safety
/// Windows Installer owns the live callback session and both pointers.
#[no_mangle]
pub unsafe extern "system" fn InitializeEmbeddedUI(session: u32, resources: *const u16, level: *mut u32) -> u32 {
    unsafe { rusty_msi::setup::embedded::initialize(session, resources, level, Some(close_before_install)) }
}

/// Passes native progress and outcome records to the wizard.
#[no_mangle]
pub extern "system" fn EmbeddedUIHandler(message: u32, record: u32) -> i32 {
    rusty_msi::setup::embedded::message(message, record)
}

/// Waits for the user to finish before Windows Installer unloads the wizard.
#[no_mangle]
pub extern "system" fn ShutdownEmbeddedUI() -> u32 {
    rusty_msi::setup::embedded::shutdown();
    0
}

/// Prompts before closing running copies, leaving the options page open if declined.
fn close_before_install(owner: HWND, product: &str, destination: &Path) -> bool {
    let key = format!("Software\\{product}\\Installer");
    let previous = windows::registry_path(&key, "Path").unwrap_or_default();
    let paths = installation_images(destination.to_path_buf(), previous);
    let result = (|| -> io::Result<bool> {
        if windows::installed_processes(&paths)?.is_empty() { return Ok(true); }
        let answer = message(owner,
            "RustyShare is running. Save your work and stop any active recording. Select OK to close RustyShare and continue, or Cancel to return to Setup.",
            MB_ICONWARNING | MB_OKCANCEL | MB_DEFBUTTON2);
        if answer != IDOK { return Ok(false); }
        windows::close_installed_processes(&paths)?;
        Ok(true)
    })();
    match result {
        Ok(ready) => ready,
        Err(error) => {
            message(owner, &format!("Could not close RustyShare. Exit it and try again. {error}"),
                MB_OK | MB_ICONWARNING);
            false
        }
    }
}

/// Shows an installer prompt owned by the current wizard.
fn message(owner: HWND, text: &str, flags: u32) -> i32 {
    // SAFETY: The owner is live and the UTF-16 strings remain valid for the call.
    unsafe { MessageBoxW(owner, windows::wide(text).as_ptr(), windows::wide("RustyShare Setup").as_ptr(), flags) }
}
