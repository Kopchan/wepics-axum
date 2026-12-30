use std::collections::HashMap;
use std::path::PathBuf;
use std::str::FromStr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sqlx::SqlitePool;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};

use crate::config::tools::Capabilities;
use crate::config::{AppConfig, LibraryMode};
use crate::helpers::secure_link;
use crate::hubs::sync_tracker::{SyncGuard, SyncTracker};
use crate::hubs::{IndexHub, PreviewScheduler, ThumbHub, TranscodeHub};
use crate::models::{Album, Media, ROOT_ALBUM_HASH};

/// Shared application state, cloned into every handler by axum.
#[derive(Clone)]
pub struct AppState {
    pub db: SqlitePool,
    /// All runtime settings. Cheap to clone, shared by every request.
    pub config: Arc<AppConfig>,
    /// Which optional media tools are usable in this environment.
    pub capabilities: Capabilities,
    /// Per-process secret for media link signatures.
    secret: Arc<[u8; 32]>,
    /// Albums with a background indexing task in flight.
    syncing: SyncTracker,
    /// Serializes indexing transactions: SQLite has one writer at a time.
    write_gate: Arc<tokio::sync::Mutex<()>>,
    /// Caps concurrent REST requests so local IPC always keeps headroom.
    rest_gate: Arc<tokio::sync::Semaphore>,
    /// Progress broadcast for running index jobs.
    index_hub: IndexHub,
    /// Shared priority scheduler for every CPU-heavy preview job.
    preview_scheduler: PreviewScheduler,
    /// Deduplicates concurrent thumbnail generation requests.
    thumb_hub: ThumbHub,
    /// Deduplicates concurrent transcode generation requests.
    transcode_hub: TranscodeHub,
    /// Per-login login failure limiter.
    login_limiter: Arc<LoginLimiter>,
}

const LOGIN_MAX_ATTEMPTS: u32 = 10;
const LOGIN_WINDOW: Duration = Duration::from_secs(15 * 60);

#[derive(Debug, Default)]
struct LoginLimiter {
    attempts: Mutex<HashMap<String, (u32, Instant)>>,
}

impl LoginLimiter {
    fn allow(&self, key: &str) -> bool {
        let Ok(mut attempts) = self.attempts.lock() else {
            return true;
        };
        match attempts.get(key) {
            Some((count, reset_at))
                if *count >= LOGIN_MAX_ATTEMPTS && Instant::now() < *reset_at =>
            {
                false
            }
            Some((_, reset_at)) if Instant::now() >= *reset_at => {
                attempts.remove(key);
                true
            }
            _ => true,
        }
    }

    fn fail(&self, key: &str) {
        let Ok(mut attempts) = self.attempts.lock() else {
            return;
        };
        let now = Instant::now();
        let entry = attempts
            .entry(key.to_string())
            .or_insert((0, now + LOGIN_WINDOW));
        if now >= entry.1 {
            *entry = (0, now + LOGIN_WINDOW);
        }
        entry.0 = entry.0.saturating_add(1);
    }

    fn clear(&self, key: &str) {
        if let Ok(mut attempts) = self.attempts.lock() {
            attempts.remove(key);
        }
    }
}

impl AppState {
    pub fn new(db: SqlitePool, config: Arc<AppConfig>) -> Self {
        let preview_scheduler = PreviewScheduler::from_config(&config.preview.scheduler);
        let rest_concurrency = config.serve.rest_concurrency.max(1) as usize;
        Self {
            db,
            config,
            capabilities: Capabilities::assume_available(),
            secret: Arc::new(random_secret()),
            write_gate: Arc::new(tokio::sync::Mutex::new(())),
            rest_gate: Arc::new(tokio::sync::Semaphore::new(rest_concurrency)),
            syncing: SyncTracker::default(),
            index_hub: IndexHub::default(),
            thumb_hub: ThumbHub::new(preview_scheduler.clone()),
            transcode_hub: TranscodeHub::new(preview_scheduler.clone()),
            preview_scheduler,
            login_limiter: Arc::new(LoginLimiter::default()),
        }
    }

    /// Opens the database, creating the file if needed, then applies migrations
    /// and bootstraps the storage (root album + media directory).
    pub async fn connect(config: Arc<AppConfig>) -> Result<Self, Box<dyn std::error::Error>> {
        // A URL can specify modes and pragmas, but it also needs escaping for
        // Windows paths, so the default path is passed as a plain filename.
        let options = match config.path.database_url.as_deref() {
            Some(url) => SqliteConnectOptions::from_str(url)?,
            None => SqliteConnectOptions::new().filename(&config.path.database),
        }
        .create_if_missing(true)
        // SQLite does not enforce FKs unless asked to.
        .foreign_keys(true)
        // Background album syncs used to collide on the rollback journal.
        .journal_mode(SqliteJournalMode::Wal)
        // Every upsert opens a statement journal. On this Windows setup
        // creating those temp files eventually fails with
        // `(code: 14) unable to open database file`, so keep them in RAM.
        .pragma("temp_store", "MEMORY")
        .busy_timeout(Duration::from_secs(30));

        // `create_if_missing` creates the file, not its parent directory.
        if let Some(parent) = options.get_filename().parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }

        let db = SqlitePoolOptions::new()
            .max_connections(config.serve.db_max_connections().max(1))
            .connect_with(options)
            .await?;

        sqlx::migrate!("./migrations").run(&db).await?;

        let capabilities = Capabilities::detect(
            &config.tools.ffmpeg,
            &config.tools.ffprobe,
            &config.tools.disabled,
            config.preview.transcode.encoder.as_deref(),
        );
        let mut state = Self::new(db, config);
        state.capabilities = capabilities;
        state.initialize().await?;
        Ok(state)
    }

    /// Startup-only bootstrap: makes sure the media directory and the root
    /// album row exist. Requests never create them.
    pub async fn initialize(&self) -> Result<(), Box<dyn std::error::Error>> {
        tokio::fs::create_dir_all(&self.config.path.media).await?;
        // Keep the user override directory present even when it is empty so
        // the installation layout is discoverable and ready for customization.
        tokio::fs::create_dir_all(&self.config.path.site_override).await?;
        // Previews live in the cache root, never inside the media tree, so the
        // indexer cannot mistake them for albums or media.
        tokio::fs::create_dir_all(self.thumb_dir()).await?;
        // Original-size frames are shared by every video preview size.
        tokio::fs::create_dir_all(self.config.frames_dir()).await?;
        // Video-previews in cache for video and animations
        tokio::fs::create_dir_all(self.config.transcode_dir()).await?;

        // `OR IGNORE` makes restarts idempotent.
        sqlx::query(
            "INSERT OR IGNORE INTO albums (path_name, hash, sort_name) VALUES (?1, ?1, ?2)",
        )
        .bind(ROOT_ALBUM_HASH)
        .bind(crate::models::natural_sort_key(ROOT_ALBUM_HASH))
        .execute(&self.db)
        .await?;

        crate::library::initialize(self).await?;
        crate::auth::bootstrap_admin(&self.db, &self.config.auth).await?;

        // Reference data and its links to the level-only rows imported from
        // the legacy database.
        crate::seed::seed_age_ratings(&self.db).await?;
        crate::seed::sync_age_rating_references(&self.db).await?;

        Ok(())
    }

    /// Root directory for generated previews.
    pub fn thumb_dir(&self) -> PathBuf {
        self.config.thumb_dir()
    }

    /// Cached original-size frame for a video or animation.
    pub fn frame_path(&self, media_hash: &str) -> PathBuf {
        self.config.frames_dir().join(format!("{media_hash}.png"))
    }

    /// Whether a login may be attempted right now.
    pub fn login_allowed(&self, login: &str) -> bool {
        self.login_limiter.allow(login)
    }

    /// Records a failed login attempt.
    pub fn login_failed(&self, login: &str) {
        self.login_limiter.fail(login);
    }

    /// Clears the failure counter after a successful login.
    pub fn login_succeeded(&self, login: &str) {
        self.login_limiter.clear(login);
    }

    /// Short-lived signature for `/thumb/v1` and `/file/v1`.
    pub fn sign_media(&self, album_hash: &str, media_hash: &str, exp: i64) -> String {
        secure_link::token(self.secret.as_ref(), album_hash, media_hash, exp)
    }

    /// Validates a media link signature and its expiry.
    pub fn verify_media(&self, album_hash: &str, media_hash: &str, token: &str, exp: i64) -> bool {
        secure_link::verify(
            self.secret.as_ref(),
            album_hash,
            media_hash,
            token,
            exp,
            chrono::Utc::now().timestamp(),
        )
    }

    /// Validates only the media link HMAC, without checking whether it expired.
    pub fn verify_media_signature(
        &self,
        album_hash: &str,
        media_hash: &str,
        token: &str,
        exp: i64,
    ) -> bool {
        secure_link::signature_matches(self.secret.as_ref(), album_hash, media_hash, token, exp)
    }

    /// Directory that holds an album's files.
    ///
    /// In library mode this is the real folder bound through `album_sources`;
    /// pure virtual containers have no folder of their own. In legacy mode the
    /// root album is empty and every other album maps to `path.media` +
    /// `albums.path`.
    pub async fn album_dir(&self, album: &Album) -> Option<PathBuf> {
        if self.config.media.mode == LibraryMode::Library {
            return crate::library::album_dir(&self.db, &self.config, album.id).await;
        }

        let mut dir = self.config.path.media.clone();
        for segment in album.path.split('/').filter(|segment| !segment.is_empty()) {
            if !is_safe_segment(segment) {
                return None;
            }
            dir.push(segment);
        }
        Some(dir)
    }

    /// All folders that hold an album's files. Library albums may combine
    /// several real folders; other modes have exactly one.
    pub async fn album_dirs(&self, album: &Album) -> Vec<PathBuf> {
        if self.config.media.mode == LibraryMode::Library {
            return crate::library::album_dirs(&self.db, &self.config, album.id).await;
        }
        self.album_dir(album).await.into_iter().collect()
    }

    /// Resolves a single library binding to its real folder.
    pub async fn source_dir(&self, source: &crate::library::AlbumSource) -> Option<PathBuf> {
        crate::library::source_dir(&self.db, &self.config, &source.source_id, &source.rel_path)
            .await
    }

    /// Path of a stored file inside its album folder.
    pub async fn media_path(&self, album: &Album, media: &Media) -> Option<PathBuf> {
        if self.config.media.mode == LibraryMode::Library {
            let relative = crate::library::safe_rel_path(&media.name)?;
            let dirs = self.album_dirs(album).await;
            for dir in &dirs {
                let candidate = dir.join(&relative);
                if tokio::fs::try_exists(&candidate).await.unwrap_or(false) {
                    return Some(candidate);
                }
            }
            let dir = dirs.into_iter().next()?;
            return Some(dir.join(&relative));
        }
        if !is_safe_segment(&media.name) {
            return None;
        }
        let dir = self.album_dir(album).await?;
        Some(dir.join(&media.name))
    }

    /// Marks `album_id` as syncing. `None` means another task already owns it.
    pub(crate) fn try_claim_sync(&self, album_id: i64) -> Option<SyncGuard> {
        self.syncing.try_claim(album_id)
    }

    /// Serializes database-writing sync transactions across albums.
    pub(crate) async fn lock_writes(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.write_gate.lock().await
    }

    /// Semaphore capping concurrent REST requests; local IPC bypasses it.
    pub(crate) fn rest_gate(&self) -> Arc<tokio::sync::Semaphore> {
        Arc::clone(&self.rest_gate)
    }

    pub(crate) fn index_hub(&self) -> &IndexHub {
        &self.index_hub
    }

    /// Shared preview priority scheduler.
    pub fn preview_scheduler(&self) -> &PreviewScheduler {
        &self.preview_scheduler
    }

    /// Shared thumbnail deduplication hub.
    pub(crate) fn thumb_hub(&self) -> &ThumbHub {
        &self.thumb_hub
    }
    /// Shared transcode deduplication hub.
    pub(crate) fn transcode_hub(&self) -> &TranscodeHub {
        &self.transcode_hub
    }

    /// Highest number of FFmpeg preview jobs that ran at the same time.
    ///
    /// Exposed so tests and diagnostics can assert the concurrency cap.
    pub fn peak_transcodes(&self) -> usize {
        self.transcode_hub.peak_concurrency()
    }
}

pub(crate) fn is_safe_segment(segment: &str) -> bool {
    !segment.is_empty() && segment != "." && segment != ".." && !segment.contains(['/', '\\', '\0'])
}

/// Salt for link signatures. Falls back to a process-unique value if the OS
/// random source is unavailable, which keeps the server usable and still makes
/// links invalid after a restart.
fn random_secret() -> [u8; 32] {
    let mut secret = [0_u8; 32];
    if getrandom::fill(&mut secret).is_ok() {
        return secret;
    }

    use sha2::{Digest, Sha256};

    let mut hasher = Sha256::new();
    if let Ok(now) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        hasher.update(now.as_nanos().to_le_bytes());
    }
    hasher.update(std::process::id().to_le_bytes());
    secret.copy_from_slice(&hasher.finalize());
    secret
}

#[cfg(test)]
mod tests {
    use super::SyncTracker;

    #[test]
    fn sync_claim_is_unique_per_album() {
        let tracker = SyncTracker::default();

        let guard = tracker.try_claim(7).expect("first claim wins");
        assert!(
            tracker.try_claim(7).is_none(),
            "second claim must be refused"
        );
        assert!(
            tracker.try_claim(8).is_some(),
            "other albums are independent"
        );

        drop(guard);
        assert!(
            tracker.try_claim(7).is_some(),
            "slot is released when the task ends"
        );
    }
}
