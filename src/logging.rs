use crate::config::AppSettings;
use chrono::Local;
use log::{LevelFilter, Log, Metadata, Record};
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

static SESSION_LOG_PATH: OnceLock<PathBuf> = OnceLock::new();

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

/// Initializes per-session file logging in `%APPDATA%\RustyShare\logs\rustyshare_<timestamp>.log`.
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
        metadata.level() <= log::Level::Info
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