//! Progress events for background album indexing.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;
use utoipa::ToSchema;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
#[schema(rename_all = "lowercase")]
pub enum IndexPhase {
    Scanning,
    Indexing,
    Done,
    Error,
}

/// One progress notification for a running index job.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
#[schema(rename_all = "camelCase")]
pub struct IndexEvent {
    pub job_id: u64,
    /// Album that started the job; SSE clients filter by this.
    pub root_hash: String,
    /// Album currently being processed (differs for nested jobs).
    pub album_hash: String,
    pub album_name: String,
    pub phase: IndexPhase,
    pub files_done: u64,
    pub files_total: u64,
    pub dirs_done: u64,
    pub dirs_total: u64,
    /// Counters of the album named by `album_hash` only, so a client viewing a
    /// descendant sees that album's own progress instead of job-wide numbers.
    pub album_files_done: u64,
    pub album_files_total: u64,
    pub album_dirs_done: u64,
    pub album_dirs_total: u64,
    /// Whether this job walks the whole subtree or only the root album.
    #[serde(default)]
    pub nested: bool,
    /// Active albums/media that were already known before this job started.
    pub existing_albums: u64,
    pub existing_media: u64,
    pub new_albums: u64,
    pub new_media: u64,
    pub deleted_albums: u64,
    pub deleted_media: u64,
    /// Albums already processed by a nested job.
    #[serde(default)]
    pub albums_done: u64,
    #[serde(default)]
    pub albums_total: u64,
    /// Directory walk progress used for the white phase of the progress ring.
    #[serde(default)]
    pub walk_done: u64,
    #[serde(default)]
    pub walk_total: u64,
    /// Whether this album actually gained, lost or changed rows since the
    /// previous event of the job. Clients do not refetch unchanged albums, so a
    /// repeated scan of an untouched folder costs no API requests.
    #[serde(default)]
    pub changed: bool,
    /// File or directory the job is working on right now; `None` between steps.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub current: Option<String>,
    /// How long the job has been running, in seconds.
    #[serde(default)]
    pub duration_secs: f64,
    pub done: bool,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub error: Option<String>,
}

/// Snapshot for clients that poll index progress instead of SSE.
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
#[schema(rename_all = "camelCase")]
pub struct IndexStatus {
    /// Jobs that are still running, one latest event per root album.
    pub active: Vec<IndexEvent>,
    /// Most recently finished jobs, newest last.
    pub recent: Vec<IndexEvent>,
}

/// Broadcast hub plus the latest in-flight event per root album.
#[derive(Clone)]
pub struct IndexHub {
    sender: broadcast::Sender<IndexEvent>,
    latest: Arc<Mutex<HashMap<String, IndexEvent>>>,
    recent: Arc<Mutex<VecDeque<IndexEvent>>>,
    next_job: Arc<AtomicU64>,
}

impl Default for IndexHub {
    fn default() -> Self {
        let (sender, _) = broadcast::channel(256);
        Self {
            sender,
            latest: Arc::new(Mutex::new(HashMap::new())),
            recent: Arc::new(Mutex::new(VecDeque::new())),
            next_job: Arc::new(AtomicU64::new(1)),
        }
    }
}

impl IndexHub {
    pub fn subscribe(&self) -> broadcast::Receiver<IndexEvent> {
        self.sender.subscribe()
    }

    pub fn next_job_id(&self) -> u64 {
        self.next_job.fetch_add(1, Ordering::Relaxed)
    }

    /// Progress of a job that is still running, for clients that connect late.
    pub fn latest(&self, root_hash: &str) -> Option<IndexEvent> {
        self.latest
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(root_hash)
            .cloned()
    }

    /// Progress of every job that is still running, for a global subscriber.
    pub fn latest_all(&self) -> Vec<IndexEvent> {
        let mut events: Vec<IndexEvent> = self
            .latest
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .values()
            .cloned()
            .collect();
        events.sort_by_key(|event| event.job_id);
        events
    }

    /// Recently finished jobs so pollers that miss the final broadcast still
    /// learn that an album changed.
    pub fn recent(&self) -> Vec<IndexEvent> {
        self.recent
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .iter()
            .cloned()
            .collect()
    }

    pub fn status(&self) -> IndexStatus {
        IndexStatus {
            active: self.latest_all(),
            recent: self.recent(),
        }
    }

    pub fn publish(&self, event: IndexEvent) {
        {
            let mut latest = self
                .latest
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if event.done {
                latest.remove(&event.root_hash);
            } else {
                latest.insert(event.root_hash.clone(), event.clone());
            }
        }
        if event.done {
            let mut recent = self
                .recent
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            recent.retain(|previous| previous.job_id != event.job_id);
            recent.push_back(event.clone());
            while recent.len() > 32 {
                recent.pop_front();
            }
        }

        // No subscribers is a normal case, not an error.
        let _ = self.sender.send(event);
    }
}
