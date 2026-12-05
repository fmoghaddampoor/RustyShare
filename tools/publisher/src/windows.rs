use std::ffi::{OsStr, OsString};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0};
use windows_sys::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW, VS_FIXEDFILEINFO,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};

pub(crate) fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

pub(crate) fn os_string(buffer: &[u16]) -> OsString {
    let length = buffer
        .iter()
        .position(|&ch| ch == 0)
        .unwrap_or(buffer.len());
    OsString::from_wide(&buffer[..length])
}

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

pub fn registry_path(key: &str, name: &str) -> Option<PathBuf> {
    let mut buffer = vec![0u16; 32768];
    let mut size = std::mem::size_of_val(buffer.as_slice()) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut size,
        )
    };
    (status == 0).then(|| PathBuf::from(os_string(&buffer)))
}

pub fn product_version(path: &Path) -> io::Result<(u16, u16, u16)> {
    let path = wide(path);
    unsafe {
        let len = GetFileVersionInfoSizeW(path.as_ptr(), null_mut());
        if len == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut bytes = vec![0u8; len as usize];
        if GetFileVersionInfoW(path.as_ptr(), 0, len, bytes.as_mut_ptr().cast()) == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut pointer = null_mut();
        let mut size = 0;
        if VerQueryValueW(
            bytes.as_ptr().cast(),
            wide("\\").as_ptr(),
            &mut pointer,
            &mut size,
        ) == 0
            || pointer.is_null()
            || size < std::mem::size_of::<VS_FIXEDFILEINFO>() as u32
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Executable has no fixed version info",
            ));
        }
        let info = std::ptr::read_unaligned(pointer.cast::<VS_FIXEDFILEINFO>());
        Ok((
            (info.dwProductVersionMS >> 16) as u16,
            info.dwProductVersionMS as u16,
            (info.dwProductVersionLS >> 16) as u16,
        ))
    }
}

fn image_path(process: HANDLE) -> Option<PathBuf> {
    let mut name = vec![0u16; 32768];
    let mut length = name.len() as u32;
    let found = unsafe { QueryFullProcessImageNameW(process, 0, name.as_mut_ptr(), &mut length) };
    (found != 0).then(|| PathBuf::from(OsString::from_wide(&name[..length as usize])))
}

pub fn installed_processes(paths: &[PathBuf]) -> io::Result<Vec<u32>> {
    process_ids(paths, false)
}

pub(crate) fn close_installed_processes(paths: &[PathBuf]) -> io::Result<()> {
    process_ids(paths, true).map(|_| ())
}

fn process_ids(paths: &[PathBuf], close: bool) -> io::Result<Vec<u32>> {
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    let snapshot = Handle(snapshot);
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
    let mut ids = Vec::new();
    let mut found = unsafe { Process32FirstW(snapshot.0, &mut entry) };
    while found != 0 {
        let leaf = os_string(&entry.szExeFile);
        if paths.iter().any(|path| {
            path.file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case(&leaf))
        }) {
            let rights = PROCESS_QUERY_LIMITED_INFORMATION
                | if close {
                    PROCESS_TERMINATE | PROCESS_SYNCHRONIZE
                } else {
                    0
                };
            let process = unsafe { OpenProcess(rights, 0, entry.th32ProcessID) };
            if !process.is_null() {
                let process = Handle(process);
                if matches_path(&process, paths) {
                    if close {
                        if unsafe { TerminateProcess(process.0, 0) } == 0 {
                            let error = io::Error::last_os_error();
                            if unsafe { WaitForSingleObject(process.0, 0) } != WAIT_OBJECT_0 {
                                return Err(error);
                            }
                        }
                        if unsafe { WaitForSingleObject(process.0, 5000) } != WAIT_OBJECT_0 {
                            return Err(io::Error::new(
                                io::ErrorKind::TimedOut,
                                "RustyShare process did not exit",
                            ));
                        }
                    }
                    ids.push(entry.th32ProcessID);
                }
            } else if close {
                let query = unsafe {
                    OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, entry.th32ProcessID)
                };
                if !query.is_null() && matches_path(&Handle(query), paths) {
                    return Err(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        "Could not stop the running RustyShare process",
                    ));
                }
            }
        }
        found = unsafe { Process32NextW(snapshot.0, &mut entry) };
    }
    Ok(ids)
}

fn matches_path(process: &Handle, paths: &[PathBuf]) -> bool {
    image_path(process.0).is_some_and(|path| {
        paths
            .iter()
            .any(|known| known.as_os_str().eq_ignore_ascii_case(path.as_os_str()))
    })
}

pub fn notify_shortcuts(exe: &Path) {
    #[link(name = "shell32")]
    extern "system" {
        fn SHChangeNotify(event: i32, flags: u32, item1: *const u16, item2: *const u16);
    }
    unsafe { SHChangeNotify(0x2000, 0x0005, wide(exe).as_ptr(), null()) };
}
