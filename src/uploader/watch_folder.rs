use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

/// Persistent configuration rule for auto-processing files dropped into a folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WatchFolderRule {
    pub id: String,
    pub enabled: bool,
    pub folder_path: PathBuf,
    pub apply_effects: bool,
    pub auto_upload: bool,
    pub copy_url: bool,
}

impl Default for WatchFolderRule {
    fn default() -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            enabled: true,
            folder_path: PathBuf::new(),
            apply_effects: false,
            auto_upload: true,
            copy_url: true,
        }
    }
}

/// Newly stabilized file detected in a watched folder.
#[derive(Debug, Clone)]
pub struct WatchFolderHit {
    pub rule_id: String,
    pub file_path: PathBuf,
    pub apply_effects: bool,
    pub auto_upload: bool,
    pub copy_url: bool,
}

/// Non-blocking directory watcher that emits dropped media files once their byte size stabilizes.
pub struct WatchFolderTracker {
    initialized_dirs: HashSet<PathBuf>,
    seen_files: HashSet<PathBuf>,
    pending_sizes: HashMap<PathBuf, u64>,
}

impl Default for WatchFolderTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl WatchFolderTracker {
    /// Creates an empty tracker; pre-existing files inside enabled folders are ignored on first scan.
    pub fn new() -> Self {
        Self {
            initialized_dirs: HashSet::new(),
            seen_files: HashSet::new(),
            pending_sizes: HashMap::new(),
        }
    }

    /// Scans enabled watch folders and returns files newly created and stabilized since the previous poll.
    pub fn poll_new_files(&mut self, rules: &[WatchFolderRule]) -> Vec<WatchFolderHit> {
        let mut hits = Vec::new();
        for rule in rules {
            if !rule.enabled || rule.folder_path.as_os_str().is_empty() || !rule.folder_path.is_dir() {
                continue;
            }
            let first_scan = self.initialized_dirs.insert(rule.folder_path.clone());
            let Ok(entries) = fs::read_dir(&rule.folder_path) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_file() || !is_supported_watch_extension(&path) {
                    continue;
                }
                if first_scan {
                    self.seen_files.insert(path);
                    continue;
                }
                if self.seen_files.contains(&path) {
                    continue;
                }
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                let size = meta.len();
                if size == 0 {
                    continue;
                }
                match self.pending_sizes.get(&path).copied() {
                    Some(prev) if prev == size => {
                        self.pending_sizes.remove(&path);
                        self.seen_files.insert(path.clone());
                        hits.push(WatchFolderHit {
                            rule_id: rule.id.clone(),
                            file_path: path,
                            apply_effects: rule.apply_effects,
                            auto_upload: rule.auto_upload,
                            copy_url: rule.copy_url,
                        });
                    }
                    _ => {
                        self.pending_sizes.insert(path, size);
                    }
                }
            }
        }
        hits
    }
}

fn is_supported_watch_extension(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "mp4" | "webm" | "wav" | "m4a"
    )
}