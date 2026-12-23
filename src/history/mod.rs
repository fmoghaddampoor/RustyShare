use crate::config::AppSettings;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use uuid::Uuid;

/// Aggregate ShareX-style history statistics summary.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HistoryStats {
    pub total_items: usize,
    pub images: usize,
    pub gifs: usize,
    pub videos: usize,
    pub audio: usize,
    pub uploaded: usize,
    pub favorites: usize,
    pub total_bytes: u64,
}

/// Kind of captured media stored in history.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaKind {
    Image,
    Gif,
    Video,
    Audio,
}

impl MediaKind {
    /// Human-readable label for UI badges.
    pub fn label(self) -> &'static str {
        match self {
            MediaKind::Image => "Image",
            MediaKind::Gif => "GIF",
            MediaKind::Video => "Video",
            MediaKind::Audio => "Audio",
        }
    }
}

/// Filter options for listing or searching history items.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaFilter {
    All,
    Images,
    Gifs,
    Videos,
    Audio,
}

impl MediaFilter {
    /// Returns true when the given `MediaKind` matches this filter.
    pub fn matches(self, kind: MediaKind) -> bool {
        match self {
            MediaFilter::All => true,
            MediaFilter::Images => kind == MediaKind::Image,
            MediaFilter::Gifs => kind == MediaKind::Gif,
            MediaFilter::Videos => kind == MediaKind::Video,
            MediaFilter::Audio => kind == MediaKind::Audio,
        }
    }
}

/// Stand-in file name of a capture that was copied without saving it to a file.
pub const CLIPBOARD_ONLY_FILE_NAME: &str = "clipboard.png";

/// Single capture record stored in the persistent history catalog.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub id: String,
    pub file_path: PathBuf,
    pub thumbnail_path: Option<PathBuf>,
    pub file_name: String,
    pub media_kind: MediaKind,
    pub width: u32,
    pub height: u32,
    pub duration_secs: Option<f64>,
    pub size_bytes: u64,
    pub created_at: DateTime<Utc>,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub uploaded_url: Option<String>,
    #[serde(default)]
    pub deletion_url: Option<String>,
}

impl HistoryEntry {
    /// Tells whether the capture has a file, or only went to the clipboard.
    pub fn is_saved_to_file(&self) -> bool {
        self.file_path != Path::new(CLIPBOARD_ONLY_FILE_NAME)
    }

    /// Builds a new `HistoryEntry` with a fresh UUID and current file size if present.
    pub fn new(
        file_path: PathBuf,
        thumbnail_path: Option<PathBuf>,
        media_kind: MediaKind,
        width: u32,
        height: u32,
        duration_secs: Option<f64>,
    ) -> Self {
        let file_name = file_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("capture")
            .to_string();
        let size_bytes = fs::metadata(&file_path).map(|m| m.len()).unwrap_or(0);
        Self {
            id: Uuid::new_v4().to_string(),
            file_path,
            thumbnail_path,
            file_name,
            media_kind,
            width,
            height,
            duration_secs,
            size_bytes,
            created_at: Utc::now(),
            favorite: false,
            tags: Vec::new(),
            uploaded_url: None,
            deletion_url: None,
        }
    }

    /// Formats duration as `MM:SS` when available.
    pub fn formatted_duration(&self) -> Option<String> {
        let secs = self.duration_secs?;
        let total = secs.max(0.0).round() as u64;
        let minutes = total / 60;
        let rem = total % 60;
        Some(format!("{minutes:02}:{rem:02}"))
    }

    /// Formats byte count cleanly for UI cards.
    pub fn formatted_size(&self) -> String {
        if self.size_bytes < 1024 {
            format!("{} B", self.size_bytes)
        } else if self.size_bytes < 1024 * 1024 {
            format!("{:.1} KB", self.size_bytes as f64 / 1024.0)
        } else {
            format!("{:.1} MB", self.size_bytes as f64 / (1024.0 * 1024.0))
        }
    }
}

/// Persistent JSON-backed store of captured images, GIFs, and videos.
#[derive(Debug, Clone)]
pub struct HistoryStore {
    store_path: PathBuf,
    entries: Vec<HistoryEntry>,
    last_modified: Option<SystemTime>,
    revision: u64,
}

impl HistoryStore {
    /// Returns the default path to `history.json`.
    pub fn default_store_path() -> PathBuf {
        AppSettings::config_directory().join("history.json")
    }

    /// Loads the history store from `%APPDATA%\RustyShare\history.json`.
    pub fn load_default() -> Self {
        Self::load_from_path(Self::default_store_path()).unwrap_or_else(|_| Self {
            store_path: Self::default_store_path(),
            entries: Vec::new(),
            last_modified: None,
            revision: 0,
        })
    }

    /// Returns a monotonic revision counter incremented whenever entries change.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Loads a history store from an explicit JSON file path.
    pub fn load_from_path(store_path: PathBuf) -> Result<Self, String> {
        if !store_path.exists() {
            return Ok(Self {
                store_path,
                entries: Vec::new(),
                last_modified: None,
                revision: 0,
            });
        }
        let content = fs::read_to_string(&store_path).map_err(|err| {
            format!(
                "Failed to read history file {}: {err}",
                store_path.display()
            )
        })?;
        let entries: Vec<HistoryEntry> = serde_json::from_str(&content).map_err(|err| {
            format!(
                "Failed to parse history file {}: {err}",
                store_path.display()
            )
        })?;
        let last_modified = fs::metadata(&store_path).and_then(|m| m.modified()).ok();
        Ok(Self {
            store_path,
            entries,
            last_modified,
            revision: 0,
        })
    }

    /// Reloads entries from disk if another process (such as `rustyshare-mcp`) updated the file.
    pub fn reload_if_modified(&mut self) -> bool {
        let current_mod = fs::metadata(&self.store_path)
            .and_then(|m| m.modified())
            .ok();
        if current_mod.is_none() || current_mod == self.last_modified {
            return false;
        }
        if let Ok(reloaded) = Self::load_from_path(self.store_path.clone()) {
            self.entries = reloaded.entries;
            self.last_modified = reloaded.last_modified;
            self.revision = self.revision.wrapping_add(1);
            return true;
        }
        false
    }

    /// Saves the current history entries atomically to disk.
    pub fn save(&mut self) -> Result<(), String> {
        if let Some(parent) = self.store_path.parent() {
            fs::create_dir_all(parent).map_err(|err| {
                format!("Failed to create history dir {}: {err}", parent.display())
            })?;
        }
        let json = serde_json::to_string_pretty(&self.entries)
            .map_err(|err| format!("Failed to serialize history: {err}"))?;
        let tmp_path = self.store_path.with_extension("json.tmp");
        fs::write(&tmp_path, json.as_bytes()).map_err(|err| {
            format!(
                "Failed to write temp history {}: {err}",
                tmp_path.display()
            )
        })?;
        fs::rename(&tmp_path, &self.store_path).map_err(|err| {
            format!(
                "Failed to commit history {}: {err}",
                self.store_path.display()
            )
        })?;
        self.last_modified = fs::metadata(&self.store_path)
            .and_then(|m| m.modified())
            .ok();
        Ok(())
    }

    /// Returns all entries ordered newest first.
    pub fn entries(&self) -> &[HistoryEntry] {
        &self.entries
    }

    /// Finds an entry by its UUID string.
    pub fn find_by_id(&self, id: &str) -> Option<&HistoryEntry> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    /// Finds an entry matching a file path.
    pub fn find_by_path(&self, path: &Path) -> Option<&HistoryEntry> {
        self.entries.iter().find(|entry| entry.file_path == path)
    }

    /// Returns the most recent image entry.
    pub fn latest_image(&self) -> Option<&HistoryEntry> {
        self.entries
            .iter()
            .find(|entry| entry.media_kind == MediaKind::Image && entry.file_path.exists())
    }

    /// Prepends a new entry (newest first) and persists to disk.
    pub fn add_entry(&mut self, entry: HistoryEntry) -> Result<HistoryEntry, String> {
        self.entries.insert(0, entry.clone());
        self.revision = self.revision.wrapping_add(1);
        self.save()?;
        Ok(entry)
    }

    /// Updates dimensions/size/thumbnail for an existing entry by ID or path.
    pub fn refresh_entry_file(
        &mut self,
        file_path: &Path,
        width: u32,
        height: u32,
        thumbnail_path: Option<PathBuf>,
    ) -> Result<Option<HistoryEntry>, String> {
        let size_bytes = fs::metadata(file_path).map(|m| m.len()).unwrap_or(0);
        let mut updated = None;
        for entry in &mut self.entries {
            if entry.file_path == file_path {
                entry.width = width;
                entry.height = height;
                entry.size_bytes = size_bytes;
                if let Some(thumb) = thumbnail_path.clone() {
                    entry.thumbnail_path = Some(thumb);
                }
                updated = Some(entry.clone());
                break;
            }
        }
        if updated.is_some() {
            self.revision = self.revision.wrapping_add(1);
            self.save()?;
        }
        Ok(updated)
    }

    /// Removes an entry by ID and optionally deletes its media and thumbnail files from disk.
    pub fn remove_entry(&mut self, id: &str, delete_file: bool) -> Result<bool, String> {
        let removed_count = self.remove_entries(&[id.to_string()], delete_file)?;
        Ok(removed_count > 0)
    }

    /// Removes multiple entries by ID and optionally deletes their media and thumbnail files.
    pub fn remove_entries(&mut self, ids: &[String], delete_files: bool) -> Result<usize, String> {
        if ids.is_empty() {
            return Ok(0);
        }
        let mut removed = Vec::new();
        self.entries.retain(|entry| {
            if ids.iter().any(|id| id == &entry.id) {
                removed.push(entry.clone());
                false
            } else {
                true
            }
        });
        if removed.is_empty() {
            return Ok(0);
        }
        self.revision = self.revision.wrapping_add(1);
        if delete_files {
            for entry in &removed {
                if entry.file_path.exists() {
                    let _ = fs::remove_file(&entry.file_path);
                }
                if let Some(ref thumb) = entry.thumbnail_path {
                    if thumb.exists() {
                        let _ = fs::remove_file(thumb);
                    }
                }
            }
        }
        self.save()?;
        Ok(removed.len())
    }

    /// Toggles the `favorite` star flag on entry `id` and persists.
    pub fn toggle_favorite(&mut self, id: &str) -> Result<bool, String> {
        let Some(entry) = self.entries.iter_mut().find(|e| e.id == id) else {
            return Ok(false);
        };
        entry.favorite = !entry.favorite;
        let new_val = entry.favorite;
        self.revision = self.revision.wrapping_add(1);
        self.save()?;
        Ok(new_val)
    }

    /// Replaces user tags on entry `id` and persists.
    pub fn set_tags(&mut self, id: &str, tags: Vec<String>) -> Result<bool, String> {
        let Some(entry) = self.entries.iter_mut().find(|e| e.id == id) else {
            return Ok(false);
        };
        entry.tags = tags;
        self.revision = self.revision.wrapping_add(1);
        self.save()?;
        Ok(true)
    }

    /// Stores the uploaded cloud URL for entry `id` and persists.
    pub fn set_uploaded_url(&mut self, id: &str, url: String) -> Result<bool, String> {
        self.set_uploaded_result(id, url, None)
    }

    /// Stores the uploaded cloud URL and optional remote deletion URL for entry `id` and persists.
    pub fn set_uploaded_result(
        &mut self,
        id: &str,
        url: String,
        deletion_url: Option<String>,
    ) -> Result<bool, String> {
        let Some(entry) = self.entries.iter_mut().find(|e| e.id == id) else {
            return Ok(false);
        };
        entry.uploaded_url = Some(url);
        if deletion_url.is_some() {
            entry.deletion_url = deletion_url;
        }
        self.revision = self.revision.wrapping_add(1);
        self.save()?;
        Ok(true)
    }

    /// Returns references to entries matching the filter and case-insensitive search query (filename, path, or tags).
    pub fn filter(&self, filter: MediaFilter, search_query: &str) -> Vec<&HistoryEntry> {
        let query = search_query.trim().to_ascii_lowercase();
        self.entries
            .iter()
            .filter(|entry| {
                if !filter.matches(entry.media_kind) {
                    return false;
                }
                if query.is_empty() {
                    return true;
                }
                entry.file_name.to_ascii_lowercase().contains(&query)
                    || entry
                        .file_path
                        .to_string_lossy()
                        .to_ascii_lowercase()
                        .contains(&query)
                    || entry
                        .tags
                        .iter()
                        .any(|t| t.to_ascii_lowercase().contains(&query))
            })
            .collect()
    }

    /// Computes item counts, total byte footprint, favorites, and uploaded URL count.
    pub fn compute_stats(&self) -> HistoryStats {
        let mut s = HistoryStats {
            total_items: self.entries.len(),
            ..HistoryStats::default()
        };
        for e in &self.entries {
            match e.media_kind {
                MediaKind::Image => s.images += 1,
                MediaKind::Gif => s.gifs += 1,
                MediaKind::Video => s.videos += 1,
                MediaKind::Audio => s.audio += 1,
            }
            if e.uploaded_url.is_some() {
                s.uploaded += 1;
            }
            if e.favorite {
                s.favorites += 1;
            }
            s.total_bytes = s.total_bytes.saturating_add(e.size_bytes);
        }
        s
    }

    /// Exports all history entries to a RFC 4180 CSV file.
    pub fn export_csv(&self, path: &Path) -> Result<(), String> {
        let mut out = String::from("id,file_name,kind,width,height,bytes,created_at,favorite,tags,uploaded_url,file_path\n");
        let esc = |v: &str| format!("\"{}\"", v.replace('"', "\"\""));
        for e in &self.entries {
            let _ = writeln!(
                out,
                "{},{},{},{},{},{},{},{},{},{},{}",
                esc(&e.id),
                esc(&e.file_name),
                e.media_kind.label(),
                e.width,
                e.height,
                e.size_bytes,
                esc(&e.created_at.to_rfc3339()),
                e.favorite,
                esc(&e.tags.join(";")),
                esc(e.uploaded_url.as_deref().unwrap_or("")),
                esc(&e.file_path.to_string_lossy()),
            );
        }
        fs::write(path, out.as_bytes())
            .map_err(|err| format!("Failed to export history CSV: {err}"))
    }

    /// Exports all history entries as a standalone dark-themed HTML gallery/table report.
    pub fn export_html(&self, path: &Path) -> Result<(), String> {
        let stats = self.compute_stats();
        let mut out = format!(
            "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>RustyShare History Export</title>\
            <style>body{{font-family:system-ui,sans-serif;background:#18191d;color:#ebedf3;padding:24px}}\
            table{{border-collapse:collapse;width:100%}}th,td{{border:1px solid #383c48;padding:6px 10px;text-align:left}}\
            th{{background:#23252c}}a{{color:#38bdf8}}</style></head><body>\
            <h2>RustyShare History ({} items · {} uploaded)</h2><table>\
            <tr><th>File</th><th>Type</th><th>Dimensions</th><th>Created</th><th>URL</th></tr>\n",
            stats.total_items, stats.uploaded
        );
        for e in &self.entries {
            let url_cell = match e.uploaded_url {
                Some(ref u) => format!("<a href=\"{u}\">{u}</a>"),
                None => "-".to_string(),
            };
            let _ = writeln!(
                out,
                "<tr><td>{}</td><td>{}</td><td>{}x{}</td><td>{}</td><td>{}</td></tr>",
                e.file_name,
                e.media_kind.label(),
                e.width,
                e.height,
                e.created_at.format("%Y-%m-%d %H:%M"),
                url_cell
            );
        }
        out.push_str("</table></body></html>");
        fs::write(path, out.as_bytes())
            .map_err(|err| format!("Failed to export history HTML: {err}"))
    }

    /// Exports raw `history.json` entries to `path`.
    pub fn export_json(&self, path: &Path) -> Result<(), String> {
        let json = serde_json::to_string_pretty(&self.entries)
            .map_err(|err| format!("Failed to serialize history JSON: {err}"))?;
        fs::write(path, json.as_bytes())
            .map_err(|err| format!("Failed to export history JSON: {err}"))
    }

    /// Imports entries from a JSON backup file, deduplicating by `id`. Returns number of added items.
    pub fn import_json(&mut self, path: &Path) -> Result<usize, String> {
        let content = fs::read_to_string(path)
            .map_err(|err| format!("Failed to read history import {}: {err}", path.display()))?;
        let incoming: Vec<HistoryEntry> = serde_json::from_str(&content)
            .map_err(|err| format!("Failed to parse history JSON: {err}"))?;
        let existing_ids: HashSet<String> = self.entries.iter().map(|e| e.id.clone()).collect();
        let mut added = 0usize;
        for entry in incoming {
            if !existing_ids.contains(&entry.id) {
                self.entries.push(entry);
                added += 1;
            }
        }
        if added > 0 {
            self.entries.sort_by(|a, b| b.created_at.cmp(&a.created_at));
            self.revision = self.revision.wrapping_add(1);
            self.save()?;
        }
        Ok(added)
    }
}

#[cfg(test)]
mod clipboard_only_tests {
    use super::*;

    #[test]
    fn a_copied_capture_is_not_treated_as_a_saved_file() {
        let entry_at = |path: &str| HistoryEntry::new(PathBuf::from(path), None, MediaKind::Image, 8, 8, None);
        assert!(!entry_at(CLIPBOARD_ONLY_FILE_NAME).is_saved_to_file());
        assert!(entry_at("C:/Shots/clipboard.png").is_saved_to_file());
    }
}
