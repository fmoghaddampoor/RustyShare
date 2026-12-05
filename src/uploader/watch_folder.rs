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
    #[serde(default)]
    pub filter_glob: String,
    #[serde(default)]
    pub move_to_folder: Option<PathBuf>,
    #[serde(default)]
    pub delete_after_upload: bool,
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
            filter_glob: String::new(),
            move_to_folder: None,
            delete_after_upload: false,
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
    pub move_to_folder: Option<PathBuf>,
    pub delete_after_upload: bool,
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
                if !rule.filter_glob.trim().is_empty() {
                    let fname = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
                    if !matches_glob_patterns(fname, &rule.filter_glob) {
                        continue;
                    }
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
                            move_to_folder: rule.move_to_folder.clone(),
                            delete_after_upload: rule.delete_after_upload,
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

/// Returns true when `file_name` matches any `;`/`,` separated wildcard pattern (`*`, `?`).
/// Empty `patterns` always matches.
pub fn matches_glob_patterns(file_name: &str, patterns: &str) -> bool {
    let trimmed = patterns.trim();
    if trimmed.is_empty() {
        return true;
    }
    let name_lower = file_name.to_ascii_lowercase();
    for raw in trimmed.split(|c| c == ';' || c == ',') {
        let pat = raw.trim().to_ascii_lowercase();
        if pat.is_empty() {
            continue;
        }
        if wildcard_match(&pat, &name_lower) {
            return true;
        }
    }
    false
}

fn wildcard_match(pat: &str, text: &str) -> bool {
    let p: Vec<char> = pat.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_p, mut match_t) = (None, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_p = Some(pi);
            match_t = ti;
            pi += 1;
        } else if let Some(sp) = star_p {
            pi = sp + 1;
            match_t += 1;
            ti = match_t;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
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