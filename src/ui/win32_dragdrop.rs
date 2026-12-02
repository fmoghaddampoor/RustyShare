use crate::logging::set_crash_breadcrumb;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread;

const S_OK: i32 = 0;
const DRAGDROP_S_DROP: i32 = 0x00040100;
const DRAGDROP_S_CANCEL: i32 = 0x00040101;
const E_NOINTERFACE: i32 = 0x80004002u32 as i32;
const MK_LBUTTON: u32 = 0x0001;
const DROPEFFECT_COPY: u32 = 1;
const DROPEFFECT_LINK: u32 = 4;

static DRAG_IN_PROGRESS: AtomicBool = AtomicBool::new(false);

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

const IID_IUNKNOWN: Guid = Guid {
    data1: 0x00000000,
    data2: 0x0000,
    data3: 0x0000,
    data4: [0xc0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
};

const IID_IDATAOBJECT: Guid = Guid {
    data1: 0x0000010e,
    data2: 0x0000,
    data3: 0x0000,
    data4: [0xc0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
};

const IID_IDROPSOURCE: Guid = Guid {
    data1: 0x00000121,
    data2: 0x0000,
    data3: 0x0000,
    data4: [0xc0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
};

#[link(name = "ole32")]
extern "system" {
    fn OleInitialize(pvReserved: *const c_void) -> i32;
    fn OleUninitialize();
    fn DoDragDrop(
        pDataObj: *mut c_void,
        pDropSource: *mut c_void,
        dwOKEffects: u32,
        pdwEffect: *mut u32,
    ) -> i32;
}

#[link(name = "shell32")]
extern "system" {
    fn ILCreateFromPathW(pszPath: *const u16) -> *mut c_void;
    fn ILFindLastID(pidl: *const c_void) -> *const c_void;
    fn ILFree(pidl: *const c_void);
    fn SHCreateDataObject(
        pidlFolder: *const c_void,
        cidl: u32,
        apidl: *const *const c_void,
        pdtInner: *mut c_void,
        riid: *const Guid,
        ppv: *mut *mut c_void,
    ) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentThreadId() -> u32;
}

#[link(name = "user32")]
extern "system" {
    fn AttachThreadInput(idAttach: u32, idAttachTo: u32, fAttach: i32) -> i32;
    fn GetAsyncKeyState(vKey: i32) -> i16;
}

#[repr(C)]
struct UnknownVtbl {
    query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

#[repr(C)]
struct DropSourceVtbl {
    query_interface: unsafe extern "system" fn(*mut ComDropSource, *const Guid, *mut *mut c_void) -> i32,
    add_ref: unsafe extern "system" fn(*mut ComDropSource) -> u32,
    release: unsafe extern "system" fn(*mut ComDropSource) -> u32,
    query_continue_drag: unsafe extern "system" fn(*mut ComDropSource, i32, u32) -> i32,
    give_feedback: unsafe extern "system" fn(*mut ComDropSource, u32) -> i32,
}

#[repr(C)]
struct ComDropSource {
    vtbl: *const DropSourceVtbl,
    refs: AtomicU32,
}

unsafe extern "system" fn ds_query_interface(
    this: *mut ComDropSource,
    riid: *const Guid,
    ppv: *mut *mut c_void,
) -> i32 {
    if ppv.is_null() {
        return E_NOINTERFACE;
    }
    *ppv = std::ptr::null_mut();
    if riid.is_null() {
        return E_NOINTERFACE;
    }
    let requested = *riid;
    if requested == IID_IUNKNOWN || requested == IID_IDROPSOURCE {
        (*this).refs.fetch_add(1, Ordering::Relaxed);
        *ppv = this as *mut c_void;
        return S_OK;
    }
    E_NOINTERFACE
}

unsafe extern "system" fn ds_add_ref(this: *mut ComDropSource) -> u32 {
    (*this).refs.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "system" fn ds_release(this: *mut ComDropSource) -> u32 {
    let prev = (*this).refs.fetch_sub(1, Ordering::AcqRel);
    if prev == 1 {
        drop(Box::from_raw(this));
    }
    prev.saturating_sub(1)
}

unsafe extern "system" fn ds_query_continue_drag(
    _this: *mut ComDropSource,
    escape_pressed: i32,
    key_state: u32,
) -> i32 {
    const VK_LBUTTON: i32 = 0x01;
    if escape_pressed != 0 {
        return DRAGDROP_S_CANCEL;
    }
    let hw_down = (GetAsyncKeyState(VK_LBUTTON) as u16 & 0x8000) != 0;
    if (key_state & MK_LBUTTON) == 0 && !hw_down {
        return DRAGDROP_S_DROP;
    }
    S_OK
}

unsafe extern "system" fn ds_give_feedback(_this: *mut ComDropSource, _effect: u32) -> i32 {
    const DRAGDROP_S_USEDEFAULTCURSORS: i32 = 0x00040102;
    DRAGDROP_S_USEDEFAULTCURSORS
}

static DROP_SOURCE_VTBL: DropSourceVtbl = DropSourceVtbl {
    query_interface: ds_query_interface,
    add_ref: ds_add_ref,
    release: ds_release,
    query_continue_drag: ds_query_continue_drag,
    give_feedback: ds_give_feedback,
};

struct DragGuard;

impl Drop for DragGuard {
    fn drop(&mut self) {
        DRAG_IN_PROGRESS.store(false, Ordering::SeqCst);
    }
}

/// Starts a native Windows Explorer / Teams / Chrome OLE drag-and-drop operation on a dedicated STA thread
/// so the main `eframe::App::update()` UI loop is never blocked or re-entered.
pub fn start_external_file_drag(paths: &[PathBuf]) -> bool {
    let Some(first) = paths.iter().find(|p| p.exists()).cloned() else {
        log::warn!("Drag-out skipped: no existing file path in {:?}", paths);
        return false;
    };
    if DRAG_IN_PROGRESS
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        log::info!("Drag-out skipped: another OLE drag operation is active");
        return false;
    }

    let caller_tid = unsafe { GetCurrentThreadId() };
    log::info!(
        "Launching async OLE drag-out thread for {} (caller_tid={})",
        first.display(),
        caller_tid
    );
    let spawned = thread::Builder::new()
        .name("rustyshare-ole-dragdrop".to_string())
        .spawn(move || {
            let _guard = DragGuard;
            set_crash_breadcrumb("win32_dragdrop");
            run_ole_file_drag_sta(&first, caller_tid);
            set_crash_breadcrumb("idle");
        });

    if let Err(err) = spawned {
        log::error!("Failed to spawn OLE drag thread: {err}");
        DRAG_IN_PROGRESS.store(false, Ordering::SeqCst);
        return false;
    }
    true
}

fn run_ole_file_drag_sta(file_path: &std::path::Path, caller_tid: u32) {
    let raw = file_path.to_string_lossy().replace('/', "\\");
    let win_path = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    let mut wide: Vec<u16> = win_path.encode_utf16().collect();
    wide.push(0);

    let parent_raw = file_path
        .parent()
        .map(|p| p.to_string_lossy().replace('/', "\\"))
        .unwrap_or_default();
    let parent_win = parent_raw.strip_prefix(r"\\?\").unwrap_or(&parent_raw);
    let mut parent_wide: Vec<u16> = parent_win.encode_utf16().collect();
    parent_wide.push(0);

    unsafe {
        let ole_hr = OleInitialize(std::ptr::null());
        if ole_hr < 0 {
            log::warn!("OleInitialize failed in drag thread: hr=0x{ole_hr:08X}");
            return;
        }
        let pidl_full = ILCreateFromPathW(wide.as_ptr());
        if pidl_full.is_null() {
            log::warn!("ILCreateFromPathW returned null for {win_path}");
            OleUninitialize();
            return;
        }
        let pidl_folder = if parent_win.is_empty() {
            std::ptr::null_mut()
        } else {
            ILCreateFromPathW(parent_wide.as_ptr())
        };
        let pidl_child = ILFindLastID(pidl_full);
        let mut data_obj: *mut c_void = std::ptr::null_mut();

        if !pidl_folder.is_null() && !pidl_child.is_null() {
            let hr = SHCreateDataObject(
                pidl_folder,
                1,
                &pidl_child,
                std::ptr::null_mut(),
                &IID_IDATAOBJECT,
                &mut data_obj,
            );
            if hr >= 0 && !data_obj.is_null() {
                let drop_source = Box::into_raw(Box::new(ComDropSource {
                    vtbl: &DROP_SOURCE_VTBL,
                    refs: AtomicU32::new(1),
                }));
                let bg_tid = GetCurrentThreadId();
                let attached = if caller_tid != 0 && caller_tid != bg_tid {
                    AttachThreadInput(bg_tid, caller_tid, 1) != 0
                } else {
                    false
                };
                let mut effect: u32 = 0;
                let res = DoDragDrop(
                    data_obj,
                    drop_source as *mut c_void,
                    DROPEFFECT_COPY | DROPEFFECT_LINK,
                    &mut effect,
                );
                if attached {
                    AttachThreadInput(bg_tid, caller_tid, 0);
                }
                log::info!(
                    "OLE DoDragDrop finished for {} (hr=0x{res:08X}, effect={effect})",
                    file_path.display()
                );
                ds_release(drop_source);
                let vtbl = *(data_obj as *const *const UnknownVtbl);
                ((*vtbl).release)(data_obj);
            } else {
                log::warn!("SHCreateDataObject failed: hr=0x{hr:08X}");
            }
        }

        if !pidl_folder.is_null() {
            ILFree(pidl_folder);
        }
        ILFree(pidl_full);
        OleUninitialize();
    }
}

/// Verifies `ComDropSource::QueryInterface` properly accepts `IUnknown` & `IDropSource` and rejects unknown IIDs.
pub fn self_test_drop_source_qi() -> Result<(), String> {
    const IID_IDROPSOURCENOTIFY: Guid = Guid {
        data1: 0x0000012b,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xc0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    const IID_IMARSHAL: Guid = Guid {
        data1: 0x00000003,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xc0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };

    unsafe {
        let ds = Box::into_raw(Box::new(ComDropSource {
            vtbl: &DROP_SOURCE_VTBL,
            refs: AtomicU32::new(1),
        }));
        let vtbl = (*ds).vtbl;

        let mut p_unk: *mut c_void = std::ptr::null_mut();
        let hr_unk = ((*vtbl).query_interface)(ds, &IID_IUNKNOWN, &mut p_unk);
        if hr_unk != S_OK || p_unk.is_null() {
            ((*vtbl).release)(ds);
            return Err(format!("Expected S_OK for IUnknown, got 0x{hr_unk:08X}"));
        }

        let mut p_ds: *mut c_void = std::ptr::null_mut();
        let hr_ds = ((*vtbl).query_interface)(ds, &IID_IDROPSOURCE, &mut p_ds);
        if hr_ds != S_OK || p_ds.is_null() {
            ((*vtbl).release)(ds);
            ((*vtbl).release)(ds);
            return Err(format!("Expected S_OK for IDropSource, got 0x{hr_ds:08X}"));
        }

        let mut p_notify: *mut c_void = ds as *mut c_void;
        let hr_notify = ((*vtbl).query_interface)(ds, &IID_IDROPSOURCENOTIFY, &mut p_notify);
        if hr_notify != E_NOINTERFACE || !p_notify.is_null() {
            ((*vtbl).release)(ds);
            ((*vtbl).release)(ds);
            ((*vtbl).release)(ds);
            return Err(format!(
                "Expected E_NOINTERFACE and null ppv for IDropSourceNotify, got 0x{hr_notify:08X}"
            ));
        }

        let mut p_marshal: *mut c_void = ds as *mut c_void;
        let hr_marshal = ((*vtbl).query_interface)(ds, &IID_IMARSHAL, &mut p_marshal);
        if hr_marshal != E_NOINTERFACE || !p_marshal.is_null() {
            ((*vtbl).release)(ds);
            ((*vtbl).release)(ds);
            ((*vtbl).release)(ds);
            return Err(format!(
                "Expected E_NOINTERFACE and null ppv for IMarshal, got 0x{hr_marshal:08X}"
            ));
        }

        // Release 2 AddRefs from QueryInterface + 1 initial ref
        let r1 = ((*vtbl).release)(ds);
        let r2 = ((*vtbl).release)(ds);
        let r3 = ((*vtbl).release)(ds);
        if r1 != 2 || r2 != 1 || r3 != 0 {
            return Err(format!("Unexpected ComDropSource refcounts: {r1}, {r2}, {r3}"));
        }
    }
    Ok(())
}