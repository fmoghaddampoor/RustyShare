use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;

#[derive(Debug, Clone, Default)]
pub(crate) struct UploadPreferences {
    pub provider: Option<super::UploaderProvider>,
    pub after_upload: crate::config::AfterUploadTasks,
    pub move_to_folder: Option<PathBuf>,
    pub delete_after_upload: bool,
}

/// Lifecycle state of an upload task in `UploadQueueManager`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UploadTaskStatus {
    Queued,
    Uploading,
    Cancelling,
    Completed {
        final_url: String,
        deletion_url: Option<String>,
    },
    Failed(String),
    Cancelled,
}

impl UploadTaskStatus {
    /// Short display label.
    pub fn label(&self) -> &'static str {
        match self {
            UploadTaskStatus::Queued => "Queued",
            UploadTaskStatus::Uploading => "Uploading",
            UploadTaskStatus::Cancelling => "Cancelling",
            UploadTaskStatus::Completed { .. } => "Completed",
            UploadTaskStatus::Failed(_) => "Failed",
            UploadTaskStatus::Cancelled => "Cancelled",
        }
    }
}

/// Tracked upload job displayed in the ShareX-style Upload Queue view.
#[derive(Debug, Clone)]
pub struct UploadTaskEntry {
    pub(crate) preferences: UploadPreferences,
    pub id: String,
    pub history_entry_id: String,
    pub file_path: PathBuf,
    pub file_name: String,
    pub provider_label: String,
    pub copy_url: bool,
    pub total_bytes: u64,
    pub bytes_sent: Arc<AtomicU64>,
    pub cancel_flag: Arc<AtomicBool>,
    pub started_at: Instant,
    pub status: UploadTaskStatus,
}

impl UploadTaskEntry {
    /// Upload progress fraction `0.0..=1.0`.
    pub fn progress_fraction(&self) -> f32 {
        match self.status {
            UploadTaskStatus::Completed { .. } => 1.0,
            UploadTaskStatus::Queued => 0.0,
            UploadTaskStatus::Uploading | UploadTaskStatus::Cancelling => {
                if self.total_bytes == 0 {
                    0.5
                } else {
                    (self.bytes_sent.load(Ordering::Relaxed) as f32 / self.total_bytes as f32)
                        .clamp(0.0, 1.0)
                }
            }
            UploadTaskStatus::Failed(_) | UploadTaskStatus::Cancelled => 0.0,
        }
    }

    /// Instantaneous throughput estimate in KB/s while uploading.
    pub fn speed_kbps(&self) -> f32 {
        let secs = self.started_at.elapsed().as_secs_f32().max(0.1);
        (self.bytes_sent.load(Ordering::Relaxed) as f32 / 1024.0) / secs
    }
}

/// Manages active and completed upload jobs with cancel, retry, and cleanup controls.
#[derive(Debug, Default)]
pub struct UploadQueueManager {
    entries: Vec<UploadTaskEntry>,
}

impl UploadQueueManager {
    /// Creates an empty `UploadQueueManager`.
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    /// Registers a new active upload job and returns its queue ID plus shared progress/cancel atomics.
    pub fn enqueue(
        &mut self,
        history_entry_id: String,
        file_path: PathBuf,
        provider_label: impl Into<String>,
        copy_url: bool,
    ) -> (String, Arc<AtomicU64>, Arc<AtomicBool>) {
        let id = uuid::Uuid::new_v4().to_string();
        let file_name = file_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("capture")
            .to_string();
        let total_bytes = std::fs::metadata(&file_path).map(|m| m.len()).unwrap_or(0);
        let bytes_sent = Arc::new(AtomicU64::new(0));
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let entry = UploadTaskEntry {
            preferences: UploadPreferences::default(),
            id: id.clone(),
            history_entry_id,
            file_path,
            file_name,
            provider_label: provider_label.into(),
            copy_url,
            total_bytes,
            bytes_sent: Arc::clone(&bytes_sent),
            cancel_flag: Arc::clone(&cancel_flag),
            started_at: Instant::now(),
            status: UploadTaskStatus::Uploading,
        };
        self.entries.insert(0, entry);
        (id, bytes_sent, cancel_flag)
    }

    pub(crate) fn set_preferences(&mut self, queue_id: &str, preferences: UploadPreferences) {
        if let Some(entry) = self.entries.iter_mut().find(|entry| entry.id == queue_id) {
            entry.preferences = preferences;
        }
    }

    pub(crate) fn preferences(&self, queue_id: &str) -> Option<UploadPreferences> {
        self.entries.iter().find(|entry| entry.id == queue_id).map(|entry| entry.preferences.clone())
    }

    /// Marks queue entry `queue_id` completed.
    pub fn mark_completed(
        &mut self,
        queue_id: &str,
        final_url: String,
        deletion_url: Option<String>,
    ) {
        if let Some(e) = self.entries.iter_mut().find(|e| e.id == queue_id) {
            e.bytes_sent.store(e.total_bytes, Ordering::Relaxed);
            e.status = UploadTaskStatus::Completed {
                final_url,
                deletion_url,
            };
        }
    }

    /// Marks queue entry `queue_id` failed (or cancelled when `cancel_flag` was tripped).
    pub fn mark_failed(&mut self, queue_id: &str, error: String) {
        if let Some(e) = self.entries.iter_mut().find(|e| e.id == queue_id) {
            if e.cancel_flag.load(Ordering::Relaxed) {
                e.status = UploadTaskStatus::Cancelled;
            } else {
                e.status = UploadTaskStatus::Failed(error);
            }
        }
    }

    /// Signals cancellation for queue entry `queue_id`.
    pub fn cancel(&mut self, queue_id: &str) -> bool {
        if let Some(e) = self.entries.iter_mut().find(|e| {
            e.id == queue_id && matches!(e.status, UploadTaskStatus::Uploading | UploadTaskStatus::Queued)
        }) {
            e.cancel_flag.store(true, Ordering::Relaxed);
            e.status = UploadTaskStatus::Cancelling;
            return true;
        }
        false
    }

    /// Signals cancellation for every queued or uploading item and returns the number signalled.
    pub fn cancel_all(&mut self) -> usize {
        let mut count = 0;
        for entry in &mut self.entries {
            if matches!(entry.status, UploadTaskStatus::Uploading | UploadTaskStatus::Queued) {
                entry.cancel_flag.store(true, Ordering::Relaxed);
                entry.status = UploadTaskStatus::Cancelling;
                count += 1;
            }
        }
        count
    }

    /// Returns `(history_entry_id, file_path, copy_url)` so a Failed/Cancelled item can be retried.
    pub fn retry_payload(&self, queue_id: &str) -> Option<(String, PathBuf, bool)> {
        self.entries
            .iter()
            .find(|e| {
                e.id == queue_id
                    && matches!(
                        e.status,
                        UploadTaskStatus::Failed(_) | UploadTaskStatus::Cancelled
                    )
            })
            .map(|e| {
                (
                    e.history_entry_id.clone(),
                    e.file_path.clone(),
                    e.copy_url,
                )
            })
    }

    /// Removes all Completed, Failed, and Cancelled entries from the queue view.
    pub fn clear_finished(&mut self) {
        self.entries.retain(|e| {
            matches!(
                e.status,
                UploadTaskStatus::Queued | UploadTaskStatus::Uploading | UploadTaskStatus::Cancelling
            )
        });
    }

    /// Number of currently queued or uploading items.
    pub fn active_count(&self) -> usize {
        self.entries
            .iter()
            .filter(|e| {
                matches!(
                    e.status,
                    UploadTaskStatus::Queued | UploadTaskStatus::Uploading | UploadTaskStatus::Cancelling
                )
            })
            .count()
    }

    /// Returns a slice of all tracked upload tasks (newest first).
    pub fn entries(&self) -> &[UploadTaskEntry] {
        &self.entries
    }
}
