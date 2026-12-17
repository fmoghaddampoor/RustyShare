use crate::config::AppSettings;
use chrono::Local;
use log::{LevelFilter, Log, Metadata, Record};
use std::backtrace::Backtrace;
use std::ffi::c_void;
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, Once, OnceLock};

static SESSION_LOG_PATH: OnceLock<PathBuf> = OnceLock::new();
static PANIC_HOOK_ONCE: Once = Once::new();
static LAST_BREADCRUMB: OnceLock<Mutex<String>> = OnceLock::new();

#[repr(C)]
struct ExceptionRecord {
    exception_code: u32,
    exception_flags: u32,
    exception_record: *const c_void,
    exception_address: *const c_void,
}

#[repr(C)]
struct ExceptionPointers {
    exception_record: *const ExceptionRecord,
    context_record: *const c_void,
}

type UnhandledExceptionFilterFn =
    unsafe extern "system" fn(exception_info: *const ExceptionPointers) -> i32;

#[link(name = "kernel32")]
extern "system" {
    fn SetUnhandledExceptionFilter(
        lpTopLevelExceptionFilter: Option<UnhandledExceptionFilterFn>,
    ) -> *const c_void;
}

unsafe extern "system" fn seh_unhandled_exception_filter(
    info: *const ExceptionPointers,
) -> i32 {
    let (code, addr) = if !info.is_null() {
        let rec = (*info).exception_record;
        if !rec.is_null() {
            ((*rec).exception_code, (*rec).exception_address as usize)
        } else {
            (0u32, 0usize)
        }
    } else {
        (0u32, 0usize)
    };
    let breadcrumb = current_crash_breadcrumb();
    let msg = format!(
        "UNHANDLED NATIVE EXCEPTION (SEH) code=0x{code:08X} addr=0x{addr:X} breadcrumb=\"{breadcrumb}\""
    );
    log_fatal_note(&msg);
    0 // EXCEPTION_CONTINUE_SEARCH
}

/// Updates the active high-level operation breadcrumb recorded in panic and SEH crash logs.
pub fn set_crash_breadcrumb(stage: impl Into<String>) {
    let lock = LAST_BREADCRUMB.get_or_init(|| Mutex::new("startup".to_string()));
    if let Ok(mut guard) = lock.lock() {
        *guard = stage.into();
    }
}

/// Returns the most recently recorded operation breadcrumb.
pub fn current_crash_breadcrumb() -> String {
    let lock = LAST_BREADCRUMB.get_or_init(|| Mutex::new("startup".to_string()));
    lock.lock()
        .map(|g| g.clone())
        .unwrap_or_else(|_| "unknown (lock poisoned)".to_string())
}

/// Synchronously appends and flushes a fatal error line directly to the session log file.
pub fn log_fatal_note(msg: &str) {
    let log_path = current_session_log_path();
    let timestamp = Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
    let line = format!("[{timestamp}] [ERROR] [rustyshare::crash] {msg}\n");
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&log_path) {
        let _ = file.write_all(line.as_bytes());
        let _ = file.flush();
    }
    log::error!("{msg}");
}

/// Computes a timestamped session log file path under `<base_config_dir>\logs\`.
pub fn build_session_log_path(base_config_dir: &Path) -> PathBuf {
    let stamp = Local::now().format("%Y-%m-%d_%H-%M-%S").to_string();
    base_config_dir
        .join("logs")
        .join(format!("rustyshare_{stamp}.log"))
}

/// Returns the active session log path (initializing a fallback path if not yet started).
pub fn current_session_log_path() -> PathBuf {
    SESSION_LOG_PATH
        .get_or_init(|| build_session_log_path(&AppSettings::config_directory()))
        .clone()
}

/// Initializes per-session file logging, panic hook with backtrace, and Win32 SEH crash filter.
pub fn init_session_logger(to_stderr: bool) -> PathBuf {
    let log_path = SESSION_LOG_PATH
        .get_or_init(|| build_session_log_path(&AppSettings::config_directory()))
        .clone();

    if let Some(parent) = log_path.parent() {
        let _ = fs::create_dir_all(parent);
    }

    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .ok()
        .map(BufWriter::new);

    let logger = SessionFileLogger {
        file: Mutex::new(file),
        to_stderr,
    };

    if log::set_boxed_logger(Box::new(logger)).is_ok() {
        log::set_max_level(LevelFilter::Info);
    }

    PANIC_HOOK_ONCE.call_once(|| {
        unsafe {
            let _ = SetUnhandledExceptionFilter(Some(seh_unhandled_exception_filter));
        }
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let thread_name = std::thread::current()
                .name()
                .unwrap_or("unnamed")
                .to_string();
            let location = info
                .location()
                .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
                .unwrap_or_else(|| "unknown".to_string());
            let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
                (*s).to_string()
            } else if let Some(s) = info.payload().downcast_ref::<String>() {
                s.clone()
            } else {
                "non-string panic payload".to_string()
            };
            let breadcrumb = current_crash_breadcrumb();
            let bt = Backtrace::force_capture();
            log_fatal_note(&format!(
                "PANIC on thread \"{thread_name}\" at {location}: {payload} (breadcrumb=\"{breadcrumb}\")\nBacktrace:\n{bt}"
            ));
            prev(info);
        }));
    });

    log::info!(
        "RustyShare v{} session started (log: {})",
        env!("CARGO_PKG_VERSION"),
        log_path.display()
    );
    log_path
}

struct SessionFileLogger {
    file: Mutex<Option<BufWriter<File>>>,
    to_stderr: bool,
}

impl Log for SessionFileLogger {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        if metadata.target().starts_with("rustyshare") {
            metadata.level() <= log::Level::Info
        } else {
            metadata.level() <= log::Level::Warn
        }
    }

    fn log(&self, record: &Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let timestamp = Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
        let line = format!(
            "[{timestamp}] [{}] [{}] {}\n",
            record.level(),
            record.target(),
            record.args()
        );
        if let Ok(mut guard) = self.file.lock() {
            if let Some(ref mut writer) = *guard {
                let _ = writer.write_all(line.as_bytes());
                let _ = writer.flush();
            }
        }
        if self.to_stderr {
            let _ = std::io::stderr().write_all(line.as_bytes());
        }
    }

    fn flush(&self) {
        if let Ok(mut guard) = self.file.lock() {
            if let Some(ref mut writer) = *guard {
                let _ = writer.flush();
            }
        }
    }
}