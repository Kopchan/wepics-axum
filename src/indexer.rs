//! Filesystem indexing for albums.
//!
//! A normal sync scans one album folder, non-recursively: media files become
//! rows in `media`, subdirectories become child albums that are themselves
//! indexed when their own info is requested. The `nested` option walks the
//! whole subtree in one job. `albums.indexed_at` is advanced only after a
//! successful scan, so a failed sync is retried on the next request.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration as StdDuration, Instant};

use chrono::{DateTime, Duration, Utc};
use lofty::file::{AudioFile, TaggedFileExt};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::config::support::MediaSupport;
use crate::config::{AppConfig, LibraryMode};
use crate::helpers::hashes;
use crate::hubs::indexer::{IndexEvent, IndexHub, IndexPhase};
use crate::library;
use crate::models::{Album, MediaType, ROOT_ALBUM_HASH, natural_sort_key};
use crate::state::{AppState, is_safe_segment};

/// How many media rows are written per transaction.
const INSERT_BATCH: usize = 100;

/// Version of the hash input. Bump this whenever [`hashes::media_hash`] changes
/// what it hashes: rows written with an older version are re-hashed once instead
/// of being trusted forever. Migration `0006` defaults existing rows to `0`.
const MEDIA_HASH_VERSION: i64 = 1;

/// Minimum spacing between progress events while walking files. Large folders
/// would otherwise flood the broadcast channel with one event per file.
const PROGRESS_INTERVAL: StdDuration = StdDuration::from_millis(200);

/// An album is re-indexed when its index is older than this.
const STALE_AFTER_HOURS: i64 = 1;

const INSERT_MEDIA: &str = r#"
INSERT INTO media (name, hash, "type", album_id, width, height, duration_sec, framerate,
                   frame_count, codec, size, date, sort_name, hash_version)
VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
RETURNING id
"#;

const INSERT_DUPLICA: &str = r#"
INSERT INTO duplica (name, media_id, album_id, data)
VALUES (?1, ?2, ?3, ?4)
"#;

const RESTORE_MEDIA: &str = r#"
UPDATE media SET
    hash = ?1,
    "type" = ?2,
    width = ?3,
    height = ?4,
    duration_sec = ?5,
    framerate = ?6,
    frame_count = ?7,
    codec = ?8,
    size = ?9,
    date = ?10,
    sort_name = ?11,
    hash_version = ?12,
    deleted_at = NULL
WHERE id = ?13
"#;

const ALBUM_SELECT: &str = "SELECT id, path_name, hash, parent_id, path, alias, old_aliases, \
     rating_level, order_level, access, hidden, title, description, indexed_at, sort_name, \
     created_at, updated_at FROM albums WHERE id = ?1";

/// Options for a manual index request.
#[derive(Debug, Clone, Copy, Default)]
pub struct IndexOptions {
    /// Re-index even when `indexed_at` is younger than an hour.
    pub force: bool,
    /// Walk and index the whole subtree, not just this album.
    pub nested: bool,
}

/// An album needs a scan when it was never indexed or its index is older than
/// one hour.
pub fn needs_sync(album: &Album) -> bool {
    match album.indexed_at {
        None => true,
        Some(indexed_at) => indexed_at < Utc::now() - Duration::hours(STALE_AFTER_HOURS),
    }
}

/// Why [`start`] did or did not start a task.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncStart {
    /// The index is fresh enough; nothing was started.
    Fresh,
    /// This request spawned a new background task.
    Started,
    /// Another task for this album is already running.
    Running,
}

impl SyncStart {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fresh => "fresh",
            Self::Started => "started",
            Self::Running => "running",
        }
    }
}

/// Automatic lazy sync used by `GET /api/albums/{hash}`.
pub fn start_if_stale(state: &AppState, album: &Album) -> SyncStart {
    start(
        state,
        album,
        IndexOptions {
            force: false,
            nested: false,
        },
    )
}

/// Starts a background index job.
///
/// Uniqueness is per album: a second request while a sync is in flight reports
/// [`SyncStart::Running`] instead of starting another task. Nested child albums
/// are claimed individually while the job walks the tree.
pub fn start(state: &AppState, album: &Album, options: IndexOptions) -> SyncStart {
    if !options.force && !needs_sync(album) {
        return SyncStart::Fresh;
    }
    let Some(guard) = state.try_claim_sync(album.id) else {
        return SyncStart::Running;
    };

    let hub = state.index_hub().clone();
    let job_id = hub.next_job_id();
    let state = state.clone();
    let album = album.clone();

    tokio::spawn(async move {
        let _guard = guard;
        let (existing_media, existing_albums) =
            match baseline_counts(&state, album.id, options.nested).await {
                Ok(counts) => counts,
                Err(err) => {
                    tracing::warn!("cannot count existing rows for `{}`: {err}", album.hash);
                    (0, 0)
                }
            };
        let mut progress = Progress::new(
            hub,
            job_id,
            &album,
            options.nested,
            existing_media,
            existing_albums,
        );
        progress.publish(&album, IndexPhase::Scanning, false, None);

        let result = if options.nested {
            sync_tree(&state, &album, &mut progress).await
        } else {
            sync_one(&state, &album, &mut progress, true)
                .await
                .map(|_| ())
        };

        match result {
            Ok(()) => progress.finish(&album, IndexPhase::Done, None),
            Err(err) => {
                tracing::error!("sync of album `{}` failed: {err}", album.hash);
                progress.finish(&album, IndexPhase::Error, Some(err.to_string()));
            }
        }
    });

    SyncStart::Started
}

/// Existing active media and descendant albums before a job starts.
async fn baseline_counts(
    state: &AppState,
    album_id: i64,
    nested: bool,
) -> Result<(u64, u64), sqlx::Error> {
    if nested {
        let media: i64 = sqlx::query_scalar(
            "WITH RECURSIVE tree(id) AS (SELECT ?1 \
             UNION SELECT albums.id FROM albums JOIN tree \
               ON albums.parent_id = tree.id AND albums.deleted_at IS NULL) \
             SELECT COUNT(*) FROM media JOIN albums ON albums.id = media.album_id \
             WHERE media.deleted_at IS NULL AND albums.deleted_at IS NULL \
               AND media.album_id IN (SELECT id FROM tree)",
        )
        .bind(album_id)
        .fetch_one(&state.db)
        .await?;
        let albums: i64 = sqlx::query_scalar(
            "WITH RECURSIVE tree(id) AS (SELECT ?1 \
             UNION SELECT albums.id FROM albums JOIN tree \
               ON albums.parent_id = tree.id AND albums.deleted_at IS NULL) \
             SELECT COUNT(*) FROM tree JOIN albums ON albums.id = tree.id \
             WHERE albums.deleted_at IS NULL AND tree.id <> ?1",
        )
        .bind(album_id)
        .fetch_one(&state.db)
        .await?;
        Ok((media.max(0) as u64, albums.max(0) as u64))
    } else {
        let media: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM media WHERE album_id = ?1 AND deleted_at IS NULL",
        )
        .bind(album_id)
        .fetch_one(&state.db)
        .await?;
        let albums: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM albums WHERE parent_id = ?1 AND deleted_at IS NULL",
        )
        .bind(album_id)
        .fetch_one(&state.db)
        .await?;
        Ok((media.max(0) as u64, albums.max(0) as u64))
    }
}

struct Progress {
    hub: IndexHub,
    job_id: u64,
    root_hash: String,
    nested: bool,
    files_done: u64,
    files_total: u64,
    dirs_done: u64,
    dirs_total: u64,
    /// Counters of the album currently being scanned, reset by each `sync_one`.
    album_files_done: u64,
    album_files_total: u64,
    album_dirs_done: u64,
    album_dirs_total: u64,
    existing_albums: u64,
    existing_media: u64,
    new_albums: u64,
    new_media: u64,
    deleted_albums: u64,
    deleted_media: u64,
    albums_done: u64,
    albums_total: u64,
    walk_done: u64,
    walk_total: u64,
    /// Rows of the album currently being scanned actually changed; reset by each
    /// `sync_one`, so every event describes only its own album.
    album_changed: bool,
    /// Any album of this job changed; reported by the final event.
    job_changed: bool,
    /// File or directory being processed right now.
    current: Option<String>,
    /// When the last event was published, used to throttle per-file updates.
    published_at: Instant,
    /// When the job started, used to report its running time.
    started_at: Instant,
}

impl Progress {
    fn new(
        hub: IndexHub,
        job_id: u64,
        album: &Album,
        nested: bool,
        existing_media: u64,
        existing_albums: u64,
    ) -> Self {
        Self {
            hub,
            job_id,
            root_hash: album.hash.clone(),
            nested,
            files_done: 0,
            files_total: 0,
            dirs_done: 0,
            dirs_total: 0,
            album_files_done: 0,
            album_files_total: 0,
            album_dirs_done: 0,
            album_dirs_total: 0,
            existing_albums,
            existing_media,
            new_albums: 0,
            new_media: 0,
            deleted_albums: 0,
            deleted_media: 0,
            albums_done: 0,
            albums_total: if nested { 0 } else { 1 },
            walk_done: 0,
            walk_total: 0,
            album_changed: false,
            job_changed: false,
            current: None,
            // Allow the first throttled update to go out immediately.
            published_at: Instant::now() - PROGRESS_INTERVAL,
            started_at: Instant::now(),
        }
    }

    fn publish(&mut self, album: &Album, phase: IndexPhase, done: bool, error: Option<String>) {
        self.published_at = Instant::now();
        self.hub.publish(IndexEvent {
            job_id: self.job_id,
            root_hash: self.root_hash.clone(),
            album_hash: album.hash.clone(),
            album_name: album.path_name.clone(),
            phase,
            files_done: self.files_done,
            files_total: self.files_total,
            dirs_done: self.dirs_done,
            dirs_total: self.dirs_total,
            album_files_done: self.album_files_done,
            album_files_total: self.album_files_total,
            album_dirs_done: self.album_dirs_done,
            album_dirs_total: self.album_dirs_total,
            nested: self.nested,
            existing_albums: self.existing_albums,
            existing_media: self.existing_media,
            new_albums: self.new_albums,
            new_media: self.new_media,
            deleted_albums: self.deleted_albums,
            deleted_media: self.deleted_media,
            albums_done: self.albums_done,
            albums_total: self.albums_total,
            walk_done: self.walk_done,
            walk_total: self.walk_total,
            // A finished job reports its whole subtree, a running one only the
            // album it is working on.
            changed: if done {
                self.job_changed
            } else {
                self.album_changed
            },
            current: self.current.clone(),
            duration_secs: self.started_at.elapsed().as_secs_f64(),
            done,
            error,
        });
    }

    /// Publishes at most one event per [`PROGRESS_INTERVAL`], so a folder with
    /// thousands of files still reports the current name without flooding SSE.
    fn publish_throttled(&mut self, album: &Album, phase: IndexPhase) {
        if !self.should_publish() {
            return;
        }
        self.publish(album, phase, false, None);
    }

    /// Remembers that the current album's rows really changed, so clients know
    /// they have something new to fetch.
    fn mark_changed(&mut self) {
        self.album_changed = true;
        self.job_changed = true;
    }

    /// Whether the throttle window has passed since the last publish.
    fn should_publish(&self) -> bool {
        self.published_at.elapsed() >= PROGRESS_INTERVAL
    }

    /// Marks one media file as processed for the job and for its album.
    fn file_done(&mut self) {
        self.files_done += 1;
        self.album_files_done += 1;
    }

    /// Final event; the job counters become the album counters, so a client
    /// filtering by `album_hash` still sees a consistent summary.
    fn finish(&mut self, album: &Album, phase: IndexPhase, error: Option<String>) {
        self.album_files_done = self.files_done;
        self.album_files_total = self.files_total;
        self.album_dirs_done = self.dirs_done;
        self.album_dirs_total = self.dirs_total;
        if !self.nested {
            self.albums_total = 1;
            self.albums_done = 1;
        }
        if matches!(phase, IndexPhase::Done | IndexPhase::Error) {
            if self.albums_total == 0 {
                self.albums_total = self.albums_done;
            }
            self.albums_done = self.albums_total.max(self.albums_done);
            self.walk_done = self.walk_total.max(self.walk_done);
        }
        self.current = None;
        self.publish(album, phase, true, error);
    }
}

struct AlbumSyncStats {
    children: Vec<i64>,
}

async fn sync_one(
    state: &AppState,
    album: &Album,
    progress: &mut Progress,
    count_totals: bool,
) -> IndexResult<AlbumSyncStats> {
    let library_mode = state.config.media.mode == LibraryMode::Library;
    let source_infos: Vec<library::AlbumSource> = if library_mode {
        library::album_sources_for_album(&state.db, album.id).await
    } else {
        Vec::new()
    };

    if library_mode {
        if source_infos.is_empty() {
            // A pure virtual album has no folder of its own. Clear any stale
            // direct media and walk its child albums instead.
            clear_album_media(state, album.id, progress).await?;
            let children: Vec<i64> = sqlx::query_scalar(
                "SELECT id FROM albums WHERE parent_id = ?1 ORDER BY order_level, sort_name, id",
            )
            .bind(album.id)
            .fetch_all(&state.db)
            .await
            .map_err(|err| step("select child albums", err))?;
            return Ok(AlbumSyncStats { children });
        }
        if !library::album_active(&state.db, album.id).await {
            clear_album_media(state, album.id, progress).await?;
            return Ok(AlbumSyncStats {
                children: Vec::new(),
            });
        }
    }

    let mut source_dirs: Vec<(Option<library::AlbumSource>, PathBuf)> = Vec::new();
    if library_mode {
        for source in &source_infos {
            let Some(dir) = state.source_dir(source).await else {
                return Err(format!("album `{}` has an unsafe path", album.hash).into());
            };
            source_dirs.push((Some(source.clone()), dir));
        }
    } else {
        let Some(dir) = state.album_dir(album).await else {
            return Err(format!("album `{}` has an unsafe path", album.hash).into());
        };
        source_dirs.push((None, dir));
    }

    let mut existing_source_dirs = Vec::with_capacity(source_dirs.len());
    for (source, dir) in source_dirs {
        if tokio::fs::try_exists(&dir).await.unwrap_or(false) {
            existing_source_dirs.push((source, dir));
        }
    }
    source_dirs = existing_source_dirs;
    if source_dirs.is_empty() {
        if album.hash != ROOT_ALBUM_HASH {
            let (removed_albums, removed_media) = soft_delete_album_tree(state, album.id).await?;
            if removed_albums > 0 || removed_media > 0 {
                progress.deleted_albums += removed_albums;
                progress.deleted_media += removed_media;
                progress.mark_changed();
            }
            return Ok(AlbumSyncStats {
                children: Vec::new(),
            });
        }
        return Err(format!("album `{}` has an unsafe path", album.hash).into());
    }

    // Per-album counters start over with every folder, so a client viewing a
    // descendant of a nested job sees that album's own bar, not the job total.
    progress.album_files_done = 0;
    progress.album_files_total = 0;
    progress.album_dirs_done = 0;
    progress.album_dirs_total = 0;
    progress.album_changed = false;

    // Listing names is cheap (no per-file `metadata`), so the total is known
    // before the slow part starts and the progress bar can advance smoothly.
    let mut dirs: Vec<(ScannedDir, Option<library::AlbumSource>)> = Vec::new();
    let mut media: Vec<MediaEntry> = Vec::new();
    let mut seen_media_names: HashSet<String> = HashSet::new();
    for (source, dir) in &source_dirs {
        if source.as_ref().is_some_and(|binding| binding.flat) {
            let media_entries = collect_flat_entries(dir, &state.config.indexer.support)
                .await
                .map_err(|err| step("read flattened album directory", err))?;
            for entry in media_entries {
                if seen_media_names.insert(entry.name.clone()) {
                    media.push(entry);
                }
            }
            continue;
        }
        let entries = read_sorted_entries(dir)
            .await
            .map_err(|err| step("read album directory", err))?;
        let (child_dirs, media_entries) =
            classify_entries(entries, &album.path, &state.config.indexer.support).await;
        for child in child_dirs {
            dirs.push((child, source.clone()));
        }
        for entry in media_entries {
            if seen_media_names.insert(entry.name.clone()) {
                media.push(entry);
            }
        }
    }

    // Directories are fully discovered by the listing pass, so count them as
    // done right away; only the (potentially long) metadata/insert phase is
    // left to report.
    progress.dirs_done += dirs.len() as u64;
    progress.album_dirs_done += dirs.len() as u64;
    progress.album_dirs_total = progress.album_dirs_done;
    progress.album_files_total = media.len() as u64;

    if count_totals {
        progress.files_total += media.len() as u64;
        progress.dirs_total += dirs.len() as u64;
        if !progress.nested {
            progress.walk_total = 1;
            progress.walk_done = 1;
        }
    }
    progress.publish(album, IndexPhase::Scanning, false, None);

    // Totals are known; from here on the bar is determinate and each event
    // carries the file being hashed, which is what makes slow videos visible.
    progress.current = media.first().map(|entry| entry.name.clone());
    progress.publish(album, IndexPhase::Indexing, false, None);

    // Snapshot of the current rows: used to skip hashing unchanged files, to
    // resolve duplicates and to delete rows whose files disappeared. The album
    // is claimed exclusively, so a plain read is enough here.
    let existing: Vec<ExistingMedia> = sqlx::query_as(
        "SELECT id, name, hash, width, height, duration_sec, framerate, frame_count, codec, size, \
         date, hash_version, deleted_at FROM media WHERE album_id = ?1",
    )
    .bind(album.id)
    .fetch_all(&state.db)
    .await
    .map_err(|err| step("select existing media", err))?;

    let existing_dups: Vec<ExistingDuplica> = sqlx::query_as(
        "SELECT id, name, media_id, data, deleted_at FROM duplica WHERE album_id = ?1",
    )
    .bind(album.id)
    .fetch_all(&state.db)
    .await
    .map_err(|err| step("select existing duplicates", err))?;

    let existing_by_name: HashMap<&str, &ExistingMedia> = existing
        .iter()
        .filter(|media| media.deleted_at.is_none())
        .map(|media| (media.name.as_str(), media))
        .collect();
    let existing_dups_by_name: HashMap<&str, (i64, DuplicaData)> = existing_dups
        .iter()
        .filter(|dup| dup.deleted_at.is_none())
        .filter_map(|dup| {
            let data = serde_json::from_str::<DuplicaData>(&dup.data).ok()?;
            Some((dup.name.as_str(), (dup.media_id, data)))
        })
        .collect();
    let mut deleted_media_by_name_hash: HashMap<(String, String), i64> = HashMap::new();
    for row in existing.iter().filter(|row| row.deleted_at.is_some()) {
        let key = (row.name.clone(), row.hash.clone());
        deleted_media_by_name_hash
            .entry(key)
            .and_modify(|id| {
                if *id < row.id {
                    *id = row.id;
                }
            })
            .or_insert(row.id);
    }
    let mut deleted_dups_by_name_hash: HashMap<(String, String), i64> = HashMap::new();
    for row in existing_dups.iter().filter(|row| row.deleted_at.is_some()) {
        let Some(data) = serde_json::from_str::<DuplicaData>(&row.data).ok() else {
            continue;
        };
        let key = (row.name.clone(), data.hash);
        deleted_dups_by_name_hash
            .entry(key)
            .and_modify(|id| {
                if *id < row.id {
                    *id = row.id;
                }
            })
            .or_insert(row.id);
    }

    let mut deleted_history_names: HashSet<String> = HashSet::new();
    for row in existing.iter().filter(|row| row.deleted_at.is_some()) {
        deleted_history_names.insert(row.name.clone());
    }
    for row in existing_dups.iter().filter(|row| row.deleted_at.is_some()) {
        deleted_history_names.insert(row.name.clone());
    }
    let observed: HashSet<&str> = media.iter().map(|entry| entry.name.as_str()).collect();

    // Scanning and writing are interleaved: every 100 files are committed in
    // their own transaction while the rest of the folder is still being read.
    // This keeps the write lock free between batches, makes progress visible
    // throughout the scan instead of in one burst at the end, and is safe on
    // failure because the next scan repairs any half-written state
    // (`indexed_at` is only bumped once everything, including deletions, has
    // landed).
    let mut batch: Vec<ScannedFile> = Vec::with_capacity(INSERT_BATCH);
    let mut batch_index = 0_usize;
    // Content hash -> media row id for every owner written so far. Further
    // files with the same hash become `duplica` rows pointing at it.
    let mut hash_owner: HashMap<String, i64> = HashMap::new();
    let mut seen_hashes: HashSet<String> = HashSet::new();

    for entry in &media {
        progress.current = Some(entry.name.clone());

        // Flush finished rows before announcing the next file, so the wall
        // picks up new media within one throttle window instead of waiting for
        // the whole folder (which matters for albums of a few large videos).
        if progress.should_publish() {
            if !batch.is_empty() {
                if write_scanned_batch(state, album, &batch, &mut hash_owner, batch_index).await? {
                    progress.mark_changed();
                }
                batch_index += 1;
                batch.clear();
            }
            progress.publish(album, IndexPhase::Indexing, false, None);
        }

        let metadata = match tokio::fs::metadata(&entry.path).await {
            Ok(metadata) => metadata,
            Err(err) => {
                tracing::warn!("skipping `{}`: {err}", entry.path.display());
                progress.file_done();
                continue;
            }
        };
        let size = i64::try_from(metadata.len()).unwrap_or(i64::MAX);
        let date = metadata.modified().ok().map(DateTime::<Utc>::from);

        // Reuse the known hash when the file looks untouched. The mtime must be
        // present: without it, two different files with the same size are
        // indistinguishable.
        // Names with soft-deleted history always get a fresh hash so a
        // replaced/returning file is matched by content, not just name/mtime.
        let known = if deleted_history_names.contains(&entry.name) {
            None
        } else {
            date.and_then(|date| {
                known_file(
                    entry,
                    &existing_by_name,
                    &existing_dups_by_name,
                    size,
                    date,
                    state.capabilities.ffprobe,
                )
            })
        };

        let file = match known {
            Some(known) => ScannedFile {
                name: entry.name.clone(),
                hash: known.hash,
                media_type: entry.media_type,
                width: known.width,
                height: known.height,
                duration_sec: known.duration_sec,
                framerate: known.framerate,
                frame_count: known.frame_count,
                codec: known.codec,
                size,
                date,
                sort_name: natural_sort_key(&entry.name),
                known_row: Some(known.row),
                metadata_changed: false,
                restore_media: None,
                restore_duplica: None,
            },
            None => {
                let probed =
                    match probe_file(entry, Arc::clone(&state.config), state.capabilities.ffprobe)
                        .await
                    {
                        Ok(Some(probed)) => probed,
                        Ok(None) => {
                            tracing::warn!(
                                "skipping `{}`: no readable video/animation stream",
                                entry.path.display()
                            );
                            progress.file_done();
                            continue;
                        }
                        Err(err) => {
                            tracing::warn!("skipping `{}`: {err}", entry.path.display());
                            progress.file_done();
                            continue;
                        }
                    };
                let restore_media = deleted_media_by_name_hash
                    .get(&(entry.name.clone(), probed.hash.clone()))
                    .copied();
                let restore_duplica = if restore_media.is_none() {
                    deleted_dups_by_name_hash
                        .get(&(entry.name.clone(), probed.hash.clone()))
                        .copied()
                } else {
                    None
                };
                let existing_same = existing_by_name.get(entry.name.as_str()).and_then(|row| {
                    (row.hash == probed.hash
                        && row.size == size
                        && date.is_some_and(|date| same_mtime(row.date, date)))
                    .then_some(row.id)
                });
                ScannedFile {
                    name: entry.name.clone(),
                    hash: probed.hash,
                    media_type: entry.media_type,
                    width: probed.metadata.width,
                    height: probed.metadata.height,
                    duration_sec: probed.metadata.duration_sec,
                    framerate: probed.metadata.framerate,
                    frame_count: probed.metadata.frame_count,
                    codec: probed.metadata.codec,
                    size,
                    date,
                    sort_name: natural_sort_key(&entry.name),
                    known_row: existing_same.map(KnownRow::Media),
                    metadata_changed: existing_same.is_some(),
                    restore_media,
                    restore_duplica,
                }
            }
        };

        // The first file with a given content becomes a `media` row; everything
        // else is a duplicate. Only count genuinely new active rows as new media
        // (a restored soft-deleted row becomes active again and counts as new).
        if seen_hashes.insert(file.hash.clone())
            && !existing_by_name.contains_key(entry.name.as_str())
            && !existing_dups_by_name.contains_key(entry.name.as_str())
        {
            progress.new_media += 1;
        }

        batch.push(file);
        progress.file_done();

        if batch.len() >= INSERT_BATCH {
            if write_scanned_batch(state, album, &batch, &mut hash_owner, batch_index).await? {
                progress.mark_changed();
            }
            batch_index += 1;
            batch.clear();
            progress.publish(album, IndexPhase::Indexing, false, None);
        }
    }

    if !batch.is_empty() {
        if write_scanned_batch(state, album, &batch, &mut hash_owner, batch_index).await? {
            progress.mark_changed();
        }
        progress.publish(album, IndexPhase::Indexing, false, None);
    }

    let (children, new_albums, deleted, deleted_albums, deleted_media) = {
        let _write_guard = state.lock_writes().await;
        let mut tx = state
            .db
            .begin()
            .await
            .map_err(|err| step("begin metadata transaction", err))?;
        let mut deleted = false;
        let mut deleted_albums = 0_u64;
        let mut deleted_media = 0_u64;

        for row in &existing {
            if !observed.contains(row.name.as_str()) {
                let removed = sqlx::query(
                    "UPDATE media \
                     SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
                     WHERE id = ?1 AND deleted_at IS NULL",
                )
                .bind(row.id)
                .execute(&mut *tx)
                .await
                .map_err(|err| step(&format!("soft-delete `{}`", row.name), err))?;
                if removed.rows_affected() > 0 {
                    deleted = true;
                    deleted_media += removed.rows_affected();
                }
            }
        }

        // Copies whose files disappeared. Their rows stay for relations too.
        for row in &existing_dups {
            if !observed.contains(row.name.as_str()) {
                let removed = sqlx::query(
                    "UPDATE duplica \
                     SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
                     WHERE album_id = ?1 AND name = ?2 AND deleted_at IS NULL",
                )
                .bind(album.id)
                .bind(&row.name)
                .execute(&mut *tx)
                .await
                .map_err(|err| step(&format!("soft-delete duplicate `{}`", row.name), err))?;
                deleted |= removed.rows_affected() > 0;
            }
        }

        // Subdirectories are child albums. They are created here and indexed
        // lazily when their own info is requested, or as part of a nested job.
        let mut new_albums = 0_u64;
        for (index, (child, child_source)) in dirs.iter().enumerate() {
            let rel_path = child_source
                .as_ref()
                .map(|src| library::join_rel_path(&src.rel_path, &child.name));
            if let (Some(src), Some(rel_path)) = (child_source, &rel_path) {
                let binding: Option<(i64, Option<String>)> = sqlx::query_as(
                    "SELECT album_id, deleted_at FROM album_sources \
                     WHERE source_id = ?1 AND rel_path = ?2 LIMIT 1",
                )
                .bind(&src.source_id)
                .bind(rel_path)
                .fetch_optional(&mut *tx)
                .await
                .map_err(|err| step("check child source binding", err))?;
                if let Some((bound_album_id, binding_deleted)) = binding {
                    if binding_deleted.is_some() {
                        // Explicitly unlinked folders stay unlinked.
                        continue;
                    }
                    let bound_deleted: Option<String> =
                        sqlx::query_scalar("SELECT deleted_at FROM albums WHERE id = ?1")
                            .bind(bound_album_id)
                            .fetch_optional(&mut *tx)
                            .await
                            .map_err(|err| step("check child album state", err))?
                            .flatten();
                    if bound_deleted.is_none() {
                        // An active album already owns this physical folder
                        // (for example it was moved elsewhere in the tree).
                        continue;
                    }
                    // The folder returned: revive the soft-deleted album in
                    // place instead of creating a duplicate.
                    let max_order: Option<i64> = sqlx::query_scalar(
                        "SELECT MAX(order_level) FROM albums WHERE parent_id = ?1",
                    )
                    .bind(album.id)
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(|err| step("read child order", err))?;
                    sqlx::query(
                        "UPDATE albums \
                         SET parent_id = ?1, path = ?2, path_name = ?3, sort_name = ?4, \
                             order_level = ?5 WHERE id = ?6",
                    )
                    .bind(album.id)
                    .bind(&child.path)
                    .bind(&child.name)
                    .bind(natural_sort_key(&child.name))
                    .bind(max_order.unwrap_or(0) + 10)
                    .bind(bound_album_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(|err| step(&format!("revive child album `{}`", child.name), err))?;
                    sqlx::query(
                        "UPDATE albums SET deleted_at = NULL, indexed_at = NULL WHERE id = ?1",
                    )
                    .bind(bound_album_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(|err| step(&format!("unhide child album `{}`", child.name), err))?;
                    deleted = true;
                    new_albums += 1;
                    continue;
                }
            }
            let max_order: Option<i64> =
                sqlx::query_scalar("SELECT MAX(order_level) FROM albums WHERE parent_id = ?1")
                    .bind(album.id)
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(|err| step("read child order", err))?;
            let inserted = sqlx::query(
                "INSERT INTO albums (path_name, hash, sort_name, parent_id, path, order_level)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(path) DO NOTHING",
            )
            .bind(&child.name)
            .bind(hashes::album_hash())
            .bind(natural_sort_key(&child.name))
            .bind(album.id)
            .bind(&child.path)
            .bind(max_order.unwrap_or(0) + 10)
            .execute(&mut *tx)
            .await
            .map_err(|err| step(&format!("insert child album `{}`", child.name), err))?;
            new_albums += inserted.rows_affected();

            if let (Some(src), Some(rel_path)) = (child_source, &rel_path) {
                let child_id: Option<i64> =
                    sqlx::query_scalar("SELECT id FROM albums WHERE path = ?1")
                        .bind(&child.path)
                        .fetch_optional(&mut *tx)
                        .await
                        .map_err(|err| step("select child album", err))?;
                if let Some(child_id) = child_id {
                    sqlx::query(
                        "INSERT OR IGNORE INTO album_sources \
                            (album_id, source_id, rel_path, mode, include_children, position) \
                         VALUES (?1, ?2, ?3, 'inherit', 1, ?4)",
                    )
                    .bind(child_id)
                    .bind(&src.source_id)
                    .bind(rel_path)
                    .bind(index as i64)
                    .execute(&mut *tx)
                    .await
                    .map_err(|err| step("bind child album source", err))?;
                }
            }
        }

        // Folders that disappeared become soft-deleted together with their
        // subtree and media. Virtual albums are left alone.
        let observed_paths: HashSet<String> =
            dirs.iter().map(|(child, _)| child.path.clone()).collect();
        let existing_children: Vec<(i64, String)> = sqlx::query_as(
            "SELECT id, path FROM albums WHERE parent_id = ?1 AND deleted_at IS NULL",
        )
        .bind(album.id)
        .fetch_all(&mut *tx)
        .await
        .map_err(|err| step("select existing child albums", err))?;
        for (child_id, child_path) in existing_children {
            if observed_paths.contains(&child_path) {
                continue;
            }
            if library_mode {
                let child_bindings: Vec<(String, String)> = sqlx::query_as(
                    "SELECT source_id, rel_path FROM album_sources \
                     WHERE album_id = ?1 AND deleted_at IS NULL",
                )
                .bind(child_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(|err| step("select child bindings", err))?;
                let managed = child_bindings.iter().any(|(source_id, rel_path)| {
                    source_infos.iter().any(|parent_binding| {
                        let parent_prefix = if parent_binding.rel_path.is_empty() {
                            String::new()
                        } else {
                            format!("{}/", parent_binding.rel_path)
                        };
                        parent_binding.source_id == *source_id
                            && (parent_binding.rel_path.is_empty()
                                || *rel_path == parent_binding.rel_path
                                || rel_path.starts_with(&parent_prefix))
                    })
                });
                if !managed {
                    continue;
                }
            }
            let ids: Vec<i64> = sqlx::query_scalar(
                "WITH RECURSIVE tree(id) AS ( \
                     SELECT ?1 \
                     UNION ALL \
                     SELECT albums.id FROM albums JOIN tree ON albums.parent_id = tree.id \
                 ) SELECT id FROM tree",
            )
            .bind(child_id)
            .fetch_all(&mut *tx)
            .await
            .map_err(|err| step("select missing child subtree", err))?;
            for id in ids {
                let removed_album = sqlx::query(
                    "UPDATE albums \
                     SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
                     WHERE id = ?1 AND deleted_at IS NULL",
                )
                .bind(id)
                .execute(&mut *tx)
                .await
                .map_err(|err| step("soft-delete child album", err))?;
                deleted_albums += removed_album.rows_affected();
                if removed_album.rows_affected() > 0 {
                    deleted = true;
                }
                let removed_media = sqlx::query(
                    "UPDATE media \
                     SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
                     WHERE album_id = ?1 AND deleted_at IS NULL",
                )
                .bind(id)
                .execute(&mut *tx)
                .await
                .map_err(|err| step("soft-delete child media", err))?;
                deleted_media += removed_media.rows_affected();
                sqlx::query(
                    "UPDATE duplica \
                     SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
                     WHERE album_id = ?1 AND deleted_at IS NULL",
                )
                .bind(id)
                .execute(&mut *tx)
                .await
                .map_err(|err| step("soft-delete child duplicates", err))?;
            }
        }

        let children: Vec<i64> = sqlx::query_scalar(
            "SELECT id FROM albums \
             WHERE parent_id = ?1 AND deleted_at IS NULL ORDER BY sort_name, id",
        )
        .bind(album.id)
        .fetch_all(&mut *tx)
        .await
        .map_err(|err| step("select child albums", err))?;

        sqlx::query("UPDATE albums SET indexed_at = ?1 WHERE id = ?2")
            .bind(Utc::now())
            .bind(album.id)
            .execute(&mut *tx)
            .await
            .map_err(|err| step("update album indexed_at", err))?;

        tx.commit()
            .await
            .map_err(|err| step("commit metadata transaction", err))?;

        (children, new_albums, deleted, deleted_albums, deleted_media)
    };

    if new_albums > 0 || deleted || deleted_albums > 0 || deleted_media > 0 {
        progress.mark_changed();
    }
    progress.new_albums += new_albums;
    progress.deleted_albums += deleted_albums;
    progress.deleted_media += deleted_media;
    progress.current = None;
    progress.publish(album, IndexPhase::Indexing, false, None);

    Ok(AlbumSyncStats { children })
}

/// Soft-deletes an album, its descendants and all of their media/duplicates.
/// Rows keep their ids and relations; files on disk are untouched.
async fn soft_delete_album_tree(state: &AppState, album_id: i64) -> IndexResult<(u64, u64)> {
    let _write_guard = state.lock_writes().await;
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|err| step("begin album soft delete", err))?;
    let ids: Vec<i64> = sqlx::query_scalar(
        "WITH RECURSIVE tree(id) AS ( \
             SELECT ?1 \
             UNION ALL \
             SELECT albums.id FROM albums JOIN tree ON albums.parent_id = tree.id \
         ) SELECT id FROM tree",
    )
    .bind(album_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|err| step("select album subtree", err))?;
    let mut removed_albums = 0_u64;
    let mut removed_media = 0_u64;
    for id in ids {
        removed_albums += sqlx::query(
            "UPDATE albums \
             SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), indexed_at = NULL \
             WHERE id = ?1 AND deleted_at IS NULL",
        )
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|err| step("soft-delete album", err))?
        .rows_affected();
        removed_media += sqlx::query(
            "UPDATE media \
             SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
             WHERE album_id = ?1 AND deleted_at IS NULL",
        )
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|err| step("soft-delete album media", err))?
        .rows_affected();
        sqlx::query(
            "UPDATE duplica \
             SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
             WHERE album_id = ?1 AND deleted_at IS NULL",
        )
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|err| step("soft-delete album duplicates", err))?;
    }
    tx.commit()
        .await
        .map_err(|err| step("commit album soft delete", err))?;
    Ok((removed_albums, removed_media))
}

async fn clear_album_media(
    state: &AppState,
    album_id: i64,
    progress: &mut Progress,
) -> IndexResult<()> {
    let _write_guard = state.lock_writes().await;
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|err| step("begin clear album", err))?;
    let removed = sqlx::query(
        "UPDATE media \
         SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
         WHERE album_id = ?1 AND deleted_at IS NULL",
    )
    .bind(album_id)
    .execute(&mut *tx)
    .await
    .map_err(|err| step("clear album media", err))?
    .rows_affected();
    sqlx::query(
        "UPDATE duplica \
         SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
         WHERE album_id = ?1 AND deleted_at IS NULL",
    )
    .bind(album_id)
    .execute(&mut *tx)
    .await
    .map_err(|err| step("clear album duplicates", err))?;
    sqlx::query("UPDATE albums SET indexed_at = ?1 WHERE id = ?2")
        .bind(Utc::now())
        .bind(album_id)
        .execute(&mut *tx)
        .await
        .map_err(|err| step("update clear indexed_at", err))?;
    tx.commit()
        .await
        .map_err(|err| step("commit clear album", err))?;
    if removed > 0 {
        progress.deleted_media += removed;
        progress.mark_changed();
    }
    Ok(())
}

/// Writes one scanned batch, deciding which files become `media` rows and
/// which become `duplica` rows.
///
/// The first file with a given content hash becomes the owner; every later file
/// with the same hash points at it. Files that are already stored exactly as
/// they were found are not written at all, so re-indexing an unchanged album
/// does not touch the database rows.
async fn write_scanned_batch(
    state: &AppState,
    album: &Album,
    batch: &[ScannedFile],
    hash_owner: &mut HashMap<String, i64>,
    batch_index: usize,
) -> IndexResult<bool> {
    let write_guard = state.lock_writes().await;
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|err| step("begin media batch", err))?;
    let mut written = false;

    for file in batch {
        // A soft-deleted row with the same name and the same content hash is
        // restored with its id, tags and relations.
        if let Some(media_id) = file.restore_media {
            sqlx::query(
                "UPDATE media \
                 SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
                 WHERE album_id = ?1 AND deleted_at IS NULL AND id <> ?2 \
                   AND (name = ?3 OR hash = ?4)",
            )
            .bind(album.id)
            .bind(media_id)
            .bind(&file.name)
            .bind(&file.hash)
            .execute(&mut *tx)
            .await
            .map_err(|err| {
                step(
                    &format!("soft-delete conflicting media `{}`", file.name),
                    err,
                )
            })?;
            sqlx::query(
                "UPDATE duplica \
                 SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
                 WHERE album_id = ?1 AND name = ?2 AND deleted_at IS NULL",
            )
            .bind(album.id)
            .bind(&file.name)
            .execute(&mut *tx)
            .await
            .map_err(|err| step(&format!("soft-delete duplicate `{}`", file.name), err))?;
            sqlx::query(RESTORE_MEDIA)
                .bind(&file.hash)
                .bind(file.media_type)
                .bind(file.width)
                .bind(file.height)
                .bind(file.duration_sec)
                .bind(file.framerate)
                .bind(file.frame_count)
                .bind(&file.codec)
                .bind(file.size)
                .bind(file.date)
                .bind(&file.sort_name)
                .bind(MEDIA_HASH_VERSION)
                .bind(media_id)
                .execute(&mut *tx)
                .await
                .map_err(|err| {
                    step(
                        &format!("restore `{}` (batch {})", file.name, batch_index + 1),
                        err,
                    )
                })?;
            hash_owner.insert(file.hash.clone(), media_id);
            written = true;
            continue;
        }

        let owner = hash_owner.get(&file.hash).copied();
        match owner {
            // A later copy of content that is already owned in this album.
            Some(owner_id) => {
                let already_stored =
                    matches!(file.known_row, Some(KnownRow::Duplica(id)) if id == owner_id);
                if already_stored {
                    continue;
                }

                // The name may currently belong to a media row (for example the
                // file used to hold different content); it becomes a copy now.
                sqlx::query(
                    "UPDATE media \
                     SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
                     WHERE album_id = ?1 AND name = ?2 AND deleted_at IS NULL",
                )
                .bind(album.id)
                .bind(&file.name)
                .execute(&mut *tx)
                .await
                .map_err(|err| step(&format!("soft-delete stale media `{}`", file.name), err))?;

                let data = serde_json::to_string(&DuplicaData::from(file))
                    .map_err(|err| step(&format!("serialize duplicate `{}`", file.name), err))?;
                if let Some(dup_id) = file.restore_duplica {
                    sqlx::query(
                        "UPDATE duplica \
                         SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
                         WHERE album_id = ?1 AND name = ?2 AND deleted_at IS NULL \
                           AND id <> ?3",
                    )
                    .bind(album.id)
                    .bind(&file.name)
                    .bind(dup_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(|err| step(&format!("soft-delete duplicate `{}`", file.name), err))?;
                    sqlx::query(
                        "UPDATE duplica SET media_id = ?1, data = ?2, deleted_at = NULL \
                         WHERE id = ?3",
                    )
                    .bind(owner_id)
                    .bind(&data)
                    .bind(dup_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(|err| step(&format!("restore duplicate `{}`", file.name), err))?;
                    written = true;
                    continue;
                }
                sqlx::query(
                    "UPDATE duplica \
                     SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
                     WHERE album_id = ?1 AND name = ?2 AND deleted_at IS NULL",
                )
                .bind(album.id)
                .bind(&file.name)
                .execute(&mut *tx)
                .await
                .map_err(|err| step(&format!("soft-delete duplicate `{}`", file.name), err))?;
                sqlx::query(INSERT_DUPLICA)
                    .bind(&file.name)
                    .bind(owner_id)
                    .bind(album.id)
                    .bind(data)
                    .execute(&mut *tx)
                    .await
                    .map_err(|err| {
                        step(
                            &format!(
                                "insert duplicate `{}` (batch {})",
                                file.name,
                                batch_index + 1
                            ),
                            err,
                        )
                    })?;
                written = true;
            }
            // The row already holds exactly this content; just remember its id.
            None => {
                if let Some(KnownRow::Media(id)) = file.known_row {
                    if file.metadata_changed {
                        sqlx::query(
                            "UPDATE media SET width = ?1, height = ?2, duration_sec = ?3, \
                             framerate = ?4, frame_count = ?5, codec = ?6 WHERE id = ?7",
                        )
                        .bind(file.width)
                        .bind(file.height)
                        .bind(file.duration_sec)
                        .bind(file.framerate)
                        .bind(file.frame_count)
                        .bind(&file.codec)
                        .bind(id)
                        .execute(&mut *tx)
                        .await
                        .map_err(|err| {
                            step(&format!("refresh metadata for `{}`", file.name), err)
                        })?;
                        written = true;
                    }
                    hash_owner.insert(file.hash.clone(), id);
                    continue;
                }

                // The active row with this name (if any) has different content;
                // keep it as a soft-deleted history row instead of overwriting
                // its identity and tags.
                sqlx::query(
                    "UPDATE media \
                     SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
                     WHERE album_id = ?1 AND name = ?2 AND deleted_at IS NULL",
                )
                .bind(album.id)
                .bind(&file.name)
                .execute(&mut *tx)
                .await
                .map_err(|err| step(&format!("soft-delete replaced media `{}`", file.name), err))?;
                sqlx::query(
                    "UPDATE duplica \
                     SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
                     WHERE album_id = ?1 AND name = ?2 AND deleted_at IS NULL",
                )
                .bind(album.id)
                .bind(&file.name)
                .execute(&mut *tx)
                .await
                .map_err(|err| step(&format!("soft-delete duplicate `{}`", file.name), err))?;
                // Another active row may already hold this content under a
                // different name; only one active media row per hash is allowed.
                sqlx::query(
                    "UPDATE media \
                     SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
                     WHERE album_id = ?1 AND hash = ?2 AND name <> ?3 \
                       AND deleted_at IS NULL",
                )
                .bind(album.id)
                .bind(&file.hash)
                .bind(&file.name)
                .execute(&mut *tx)
                .await
                .map_err(|err| {
                    step(
                        &format!("soft-delete duplicate owner of `{}`", file.name),
                        err,
                    )
                })?;

                let id: i64 = sqlx::query_scalar(INSERT_MEDIA)
                    .bind(&file.name)
                    .bind(&file.hash)
                    .bind(file.media_type)
                    .bind(album.id)
                    .bind(file.width)
                    .bind(file.height)
                    .bind(file.duration_sec)
                    .bind(file.framerate)
                    .bind(file.frame_count)
                    .bind(&file.codec)
                    .bind(file.size)
                    .bind(file.date)
                    .bind(&file.sort_name)
                    .bind(MEDIA_HASH_VERSION)
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(|err| {
                        step(
                            &format!("insert `{}` (batch {})", file.name, batch_index + 1),
                            err,
                        )
                    })?;
                hash_owner.insert(file.hash.clone(), id);
                written = true;
            }
        }
    }

    tx.commit()
        .await
        .map_err(|err| step(&format!("commit media batch {}", batch_index + 1), err))?;
    drop(write_guard);
    Ok(written)
}

async fn sync_tree(state: &AppState, album: &Album, progress: &mut Progress) -> IndexResult<()> {
    let library_mode = state.config.media.mode == LibraryMode::Library;
    let virtual_container =
        library_mode && library::album_source(&state.db, album.id).await.is_none();

    let mut visited_albums = HashSet::new();
    visited_albums.insert(album.id);
    let mut visited_dirs = HashSet::new();

    if virtual_container {
        progress.files_total = 0;
        progress.dirs_total = 0;
        progress.walk_total = progress.walk_total.max(1);
        progress.walk_done = progress.walk_total;
        progress.albums_total = progress.existing_albums.saturating_add(1);
        progress.publish(album, IndexPhase::Scanning, false, None);
    } else {
        let dirs = state.album_dirs(album).await;
        if dirs.is_empty() {
            return Err(format!("album `{}` has an unsafe path", album.hash).into());
        }
        let mut files_total = 0_u64;
        let mut dirs_total = 0_u64;
        for dir in &dirs {
            let canonical = tokio::fs::canonicalize(dir).await?;
            let (files, dirs_found) =
                count_tree(dir, album, progress, &state.config.indexer.support).await?;
            files_total += files;
            dirs_total += dirs_found;
            visited_dirs.insert(canonical);
        }
        progress.files_total = files_total;
        progress.dirs_total = dirs_total;
        progress.albums_total = dirs_total.saturating_add(1);
        progress.walk_done = progress.walk_total.max(progress.walk_done);
        progress.publish(album, IndexPhase::Scanning, false, None);
    }

    sync_subtree(
        state,
        album,
        progress,
        &mut visited_albums,
        &mut visited_dirs,
    )
    .await
}

async fn sync_subtree(
    state: &AppState,
    album: &Album,
    progress: &mut Progress,
    visited_albums: &mut HashSet<i64>,
    visited_dirs: &mut HashSet<PathBuf>,
) -> IndexResult<()> {
    let stats = sync_one(state, album, progress, false).await?;
    progress.albums_done = progress.albums_done.saturating_add(1);

    for child_id in stats.children {
        if !visited_albums.insert(child_id) {
            continue;
        }
        let child = load_album(&state.db, child_id).await?;
        let Some(child_guard) = state.try_claim_sync(child.id) else {
            // Another request owns this child; skip it rather than duplicate work.
            continue;
        };

        let child_dirs = state.album_dirs(&child).await;
        if !child_dirs.is_empty() {
            let mut any_new = false;
            for child_dir in &child_dirs {
                let canonical = match tokio::fs::canonicalize(child_dir).await {
                    Ok(path) => path,
                    Err(err) => {
                        tracing::warn!("skipping child `{}`: {err}", child_dir.display());
                        continue;
                    }
                };
                // A symlink can point at an ancestor (or itself); do not walk in circles.
                if visited_dirs.insert(canonical) {
                    any_new = true;
                }
            }
            if !any_new {
                continue;
            }
        } else if state.config.media.mode != LibraryMode::Library
            || library::album_source(&state.db, child.id).await.is_some()
        {
            continue;
        }

        let result = Box::pin(sync_subtree(
            state,
            &child,
            progress,
            visited_albums,
            visited_dirs,
        ))
        .await;
        drop(child_guard);
        result?;
    }

    Ok(())
}

async fn load_album(pool: &SqlitePool, id: i64) -> IndexResult<Album> {
    Ok(sqlx::query_as(ALBUM_SELECT)
        .bind(id)
        .fetch_one(pool)
        .await?)
}

/// Counts media files and subdirectories in the whole subtree.
///
/// Symlinks are followed; canonical paths are used to avoid walking in circles.
/// Counts are published while the tree is walked, so the panel shows how many
/// items were discovered already instead of an empty bar.
async fn count_tree(
    dir: &Path,
    album: &Album,
    progress: &mut Progress,
    support: &MediaSupport,
) -> std::io::Result<(u64, u64)> {
    let mut stack = vec![dir.to_path_buf()];
    let mut visited = HashSet::new();
    visited.insert(tokio::fs::canonicalize(dir).await?);
    let mut files = 0_u64;
    let mut dirs = 0_u64;
    let base_walk_done = progress.walk_done;
    let base_walk_total = progress.walk_total;
    let mut local_walk_done = 0_u64;
    let mut local_walk_total = 1_u64;
    progress.walk_total = base_walk_total + local_walk_total;

    while let Some(current_dir) = stack.pop() {
        progress.current = current_dir
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_owned);
        progress.publish_throttled(album, IndexPhase::Scanning);

        let mut read_dir = tokio::fs::read_dir(&current_dir).await?;

        while let Some(entry) = read_dir.next_entry().await? {
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if name.starts_with('.')
                || crate::library::is_reserved_media_name(&name)
                || !is_safe_segment(&name)
            {
                continue;
            }

            let path = entry.path();
            // `metadata` follows symlinks, unlike `DirEntry::file_type`.
            let metadata = match tokio::fs::metadata(&path).await {
                Ok(metadata) => metadata,
                Err(err) => {
                    tracing::warn!("skipping `{}`: {err}", path.display());
                    continue;
                }
            };

            if metadata.is_dir() {
                let canonical = match tokio::fs::canonicalize(&path).await {
                    Ok(path) => path,
                    Err(err) => {
                        tracing::warn!("skipping `{}`: {err}", path.display());
                        continue;
                    }
                };
                if !visited.insert(canonical) {
                    continue;
                }
                dirs += 1;
                local_walk_total += 1;
                progress.walk_total = base_walk_total + local_walk_total;
                stack.push(path);
            } else if metadata.is_file() && classify_path(&path, support).await.is_some() {
                files += 1;
            }

            // Live discovery counters: `files_total`/`dirs_total` are not final
            // yet, but the panel can already show the growing totals.
            progress.files_total = files;
            progress.dirs_total = dirs;
            progress.publish_throttled(album, IndexPhase::Scanning);
        }
        local_walk_done += 1;
        progress.walk_done = base_walk_done + local_walk_done;
        progress.publish_throttled(album, IndexPhase::Scanning);
    }

    progress.files_total = files;
    progress.dirs_total = dirs;
    Ok((files, dirs))
}

/// A `media` row loaded before scanning, used to skip hashing and to keep row
/// ids stable for files whose contents did not change.
#[derive(Debug, sqlx::FromRow)]
struct ExistingMedia {
    id: i64,
    name: String,
    hash: String,
    width: i64,
    height: i64,
    duration_sec: Option<f64>,
    framerate: Option<f64>,
    frame_count: Option<i64>,
    codec: Option<String>,
    size: i64,
    date: Option<DateTime<Utc>>,
    hash_version: i64,
    deleted_at: Option<String>,
}

/// A `duplica` row loaded before scanning. `media_id` is the owner's row id.
#[derive(Debug, sqlx::FromRow)]
struct ExistingDuplica {
    id: i64,
    name: String,
    media_id: i64,
    data: String,
    deleted_at: Option<String>,
}

/// Serialized into `duplica.data`.
///
/// Keeps enough information to skip re-hashing an unchanged copy and to promote
/// it to a `media` row without re-reading the file (width/height included).
#[derive(Debug, Clone, Serialize, Deserialize)]
struct DuplicaData {
    hash: String,
    size: i64,
    date: Option<DateTime<Utc>>,
    #[serde(default)]
    width: i64,
    #[serde(default)]
    height: i64,
    #[serde(default)]
    duration_sec: Option<f64>,
    #[serde(default)]
    framerate: Option<f64>,
    #[serde(default)]
    frame_count: Option<i64>,
    #[serde(default)]
    codec: Option<String>,
    /// Hash input version, see [`MEDIA_HASH_VERSION`].
    #[serde(default)]
    version: i64,
}

impl From<&ScannedFile> for DuplicaData {
    fn from(file: &ScannedFile) -> Self {
        Self {
            hash: file.hash.clone(),
            size: file.size,
            date: file.date,
            width: file.width,
            height: file.height,
            duration_sec: file.duration_sec,
            framerate: file.framerate,
            frame_count: file.frame_count,
            codec: file.codec.clone(),
            version: MEDIA_HASH_VERSION,
        }
    }
}

/// Where a file was found before the scan: a `media` row or a `duplica` row.
#[derive(Debug, Clone, Copy)]
enum KnownRow {
    Media(i64),
    Duplica(i64),
}

/// Result of matching a file against its stored row by name, size and mtime.
struct KnownFile {
    hash: String,
    width: i64,
    height: i64,
    duration_sec: Option<f64>,
    framerate: Option<f64>,
    frame_count: Option<i64>,
    codec: Option<String>,
    row: KnownRow,
}

/// Reuses the stored hash when the file has the same name, size and mtime.
///
/// The check is deliberately conservative: a missing mtime or a different hash
/// algorithm version forces a real read, so changed content is never missed.
fn known_file(
    entry: &MediaEntry,
    existing_by_name: &HashMap<&str, &ExistingMedia>,
    existing_dups_by_name: &HashMap<&str, (i64, DuplicaData)>,
    size: i64,
    date: DateTime<Utc>,
    ffprobe_available: bool,
) -> Option<KnownFile> {
    // Timing columns can be refilled by either FFprobe or the built-in parser.
    let timing_available =
        ffprobe_available || crate::helpers::video::has_native_probe(&entry.path);

    if let Some(media) = existing_by_name.get(entry.name.as_str()) {
        if media.hash_version == MEDIA_HASH_VERSION
            && media.size == size
            && same_mtime(media.date, date)
            && !needs_metadata_backfill(
                entry.media_type,
                timing_available,
                media.width,
                media.height,
                media.duration_sec,
                media.framerate,
                media.codec.as_deref(),
            )
        {
            return Some(KnownFile {
                hash: media.hash.clone(),
                width: media.width,
                height: media.height,
                duration_sec: media.duration_sec,
                framerate: media.framerate,
                frame_count: media.frame_count,
                codec: media.codec.clone(),
                row: KnownRow::Media(media.id),
            });
        }
        return None;
    }

    let (media_id, dup) = existing_dups_by_name.get(entry.name.as_str())?;
    if dup.version == MEDIA_HASH_VERSION
        && dup.size == size
        && same_mtime(dup.date, date)
        && !needs_metadata_backfill(
            entry.media_type,
            timing_available,
            dup.width,
            dup.height,
            dup.duration_sec,
            dup.framerate,
            dup.codec.as_deref(),
        )
    {
        return Some(KnownFile {
            hash: dup.hash.clone(),
            width: dup.width,
            height: dup.height,
            duration_sec: dup.duration_sec,
            framerate: dup.framerate,
            frame_count: dup.frame_count,
            codec: dup.codec.clone(),
            row: KnownRow::Duplica(*media_id),
        });
    }
    None
}

/// Rows written before video probing existed have video/animation dimensions
/// and timing left empty. Such a file is re-read once so the new columns are
/// filled in by the next scan instead of staying NULL forever.
///
/// When neither FFprobe nor a built-in parser can read timing for the
/// container, animations are indexed from their image header, so demanding
/// timing data would force a re-read on every scan.
fn needs_metadata_backfill(
    media_type: MediaType,
    timing_available: bool,
    width: i64,
    height: i64,
    duration_sec: Option<f64>,
    framerate: Option<f64>,
    codec: Option<&str>,
) -> bool {
    if width <= 0 || height <= 0 {
        return matches!(media_type, MediaType::Video | MediaType::Animated);
    }

    if !timing_available {
        return false;
    }
    if media_type == MediaType::Video && codec.is_none() {
        return true;
    }
    matches!(media_type, MediaType::Video | MediaType::Animated)
        && (duration_sec.is_none() || framerate.is_none())
}

/// Compares filesystem timestamps at millisecond precision, the precision
/// SQLite reliably round-trips.
fn same_mtime(stored: Option<DateTime<Utc>>, actual: DateTime<Utc>) -> bool {
    stored.is_some_and(|stored| stored.timestamp_millis() == actual.timestamp_millis())
}

struct ScannedFile {
    name: String,
    hash: String,
    media_type: MediaType,
    width: i64,
    height: i64,
    duration_sec: Option<f64>,
    framerate: Option<f64>,
    frame_count: Option<i64>,
    codec: Option<String>,
    size: i64,
    date: Option<DateTime<Utc>>,
    sort_name: String,
    /// Row this file was recognised as before the scan, if its content did not
    /// have to be read again.
    known_row: Option<KnownRow>,
    /// Re-probed an existing row whose metadata columns needed backfilling.
    metadata_changed: bool,
    /// Soft-deleted row with the same name and hash to restore.
    restore_media: Option<i64>,
    restore_duplica: Option<i64>,
}

struct ScannedDir {
    name: String,
    path: String,
}

struct MediaEntry {
    name: String,
    path: PathBuf,
    media_type: MediaType,
}

async fn read_sorted_entries(dir: &Path) -> std::io::Result<Vec<tokio::fs::DirEntry>> {
    let mut read_dir = tokio::fs::read_dir(dir).await?;

    let mut entries = Vec::new();
    while let Some(entry) = read_dir.next_entry().await? {
        entries.push(entry);
    }
    // Deterministic insertion order keeps row ids stable across scans.
    entries.sort_by_key(|entry| entry.file_name());
    Ok(entries)
}

/// Recursively collects media files for a flat folder. The relative path below
/// the folder becomes the media name (`Sub/photo.jpg`) instead of creating
/// child albums.
async fn collect_flat_entries(
    root: &Path,
    support: &MediaSupport,
) -> std::io::Result<Vec<MediaEntry>> {
    let mut out = Vec::new();
    let mut visited = HashSet::new();
    if let Ok(canonical) = tokio::fs::canonicalize(root).await {
        visited.insert(canonical);
    }
    let mut stack: Vec<(PathBuf, String)> = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, prefix)) = stack.pop() {
        let entries = read_sorted_entries(&dir).await?;
        for entry in entries {
            let path = entry.path();
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                tracing::warn!(
                    "skipping non-UTF-8 file name in `{}`",
                    entry.path().display()
                );
                continue;
            };
            if name.starts_with('.')
                || crate::library::is_reserved_media_name(&name)
                || !is_safe_segment(&name)
            {
                continue;
            }
            let file_type = match entry.file_type().await {
                Ok(file_type) => file_type,
                Err(err) => {
                    tracing::warn!("skipping `{}`: {err}", path.display());
                    continue;
                }
            };
            let followed = if file_type.is_symlink() {
                match tokio::fs::metadata(&path).await {
                    Ok(metadata) => Some(metadata),
                    Err(err) => {
                        tracing::warn!("skipping `{}`: {err}", path.display());
                        continue;
                    }
                }
            } else {
                None
            };
            let is_dir = followed
                .as_ref()
                .map(std::fs::Metadata::is_dir)
                .unwrap_or_else(|| file_type.is_dir());
            let rel_name = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            if is_dir {
                let Ok(canonical) = tokio::fs::canonicalize(&path).await else {
                    continue;
                };
                if visited.insert(canonical) {
                    stack.push((path, rel_name));
                }
                continue;
            }
            let is_file = followed
                .as_ref()
                .map(std::fs::Metadata::is_file)
                .unwrap_or_else(|| file_type.is_file());
            if !is_file {
                continue;
            }
            let Some(media_type) = classify_path(&path, support).await else {
                continue;
            };
            out.push(MediaEntry {
                name: rel_name,
                path,
                media_type,
            });
        }
    }
    out.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(out)
}

/// Splits directory entries into child albums and media files.
///
/// Only the cached `DirEntry::file_type` is used, so this pass is cheap. The
/// expensive per-file `metadata` call happens later, while batches are written,
/// which keeps progress moving on large folders.
async fn classify_entries(
    entries: Vec<tokio::fs::DirEntry>,
    album_path: &str,
    support: &MediaSupport,
) -> (Vec<ScannedDir>, Vec<MediaEntry>) {
    let mut dirs = Vec::new();
    let mut media = Vec::new();

    for entry in entries {
        let path = entry.path();
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            tracing::warn!(
                "skipping non-UTF-8 file name in `{}`",
                entry.path().display()
            );
            continue;
        };
        if name.starts_with('.')
            || crate::library::is_reserved_media_name(&name)
            || !is_safe_segment(&name)
        {
            continue;
        }

        let file_type = match entry.file_type().await {
            Ok(file_type) => file_type,
            Err(err) => {
                tracing::warn!("skipping `{}`: {err}", path.display());
                continue;
            }
        };

        // `file_type` does not follow symlinks, unlike `metadata`; a symlinked
        // album directory or media file is still indexed normally.
        let followed = if file_type.is_symlink() {
            match tokio::fs::metadata(&path).await {
                Ok(metadata) => Some(metadata),
                Err(err) => {
                    tracing::warn!("skipping `{}`: {err}", path.display());
                    continue;
                }
            }
        } else {
            None
        };

        let is_dir = followed
            .as_ref()
            .map(std::fs::Metadata::is_dir)
            .unwrap_or_else(|| file_type.is_dir());
        if is_dir {
            dirs.push(ScannedDir {
                path: join_path(album_path, &name),
                name,
            });
            continue;
        }

        let is_file = followed
            .as_ref()
            .map(std::fs::Metadata::is_file)
            .unwrap_or_else(|| file_type.is_file());
        if !is_file {
            continue;
        }

        let Some(media_type) = classify_path(&path, support).await else {
            continue;
        };
        media.push(MediaEntry {
            name,
            path,
            media_type,
        });
    }

    (dirs, media)
}

/// Extension-based classification, refined by the file header only for the
/// opt-in cases where the bytes matter (animated WebP/AVIF, audio-only MKV).
async fn classify_path(path: &Path, support: &MediaSupport) -> Option<MediaType> {
    let extension = path.extension().and_then(|value| value.to_str())?;
    if !support.needs_content_classification(path) {
        return support.classify_extension(extension);
    }

    let label = path.display().to_string();
    let path = path.to_path_buf();
    let extension = extension.to_ascii_lowercase();
    let support = support.clone();

    tokio::task::spawn_blocking(move || classify_content(&path, &extension, &support))
        .await
        .unwrap_or_else(|err| {
            tracing::warn!("cannot classify `{}`: {err}", label);
            None
        })
}

/// Reads a container header to choose between the two meanings of one
/// extension.
///
/// * `mkv`/`webm` can be a video or an audio-only file with cover art.
/// * `avif`/`webp` can be a still image or an animation.
///
/// Falls back to the configured extension lists when the header cannot be
/// read, so a malformed file is not silently accepted as the wrong kind.
fn classify_content(path: &Path, extension: &str, support: &MediaSupport) -> Option<MediaType> {
    if support.is_audio_container(extension) {
        match crate::helpers::video::native_has_video(path) {
            // A real video track wins when the container is also allowed as
            // video; otherwise it is still accepted as audio.
            Some(true) if support.is_video_container(extension) => {
                return Some(MediaType::Video);
            }
            Some(false) => return Some(MediaType::Audio),
            _ => {}
        }
    }

    if (support.is_image(extension) || support.is_animation(extension))
        && let Some(animated) = crate::helpers::animation::detect(path, extension)
    {
        if animated {
            if support.skips_animated(extension) {
                return None;
            }
            return Some(MediaType::Animated);
        }
        if support.is_image(extension) {
            return Some(MediaType::Image);
        }
    }

    support.classify_extension(extension)
}

fn join_path(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_owned()
    } else {
        format!("{parent}/{name}")
    }
}

/// Metadata read from a file during indexing.
#[derive(Debug, Clone, Default)]
struct ProbedMetadata {
    width: i64,
    height: i64,
    duration_sec: Option<f64>,
    framerate: Option<f64>,
    frame_count: Option<i64>,
    /// Canonical codec name, when a parser can name it.
    codec: Option<String>,
    /// `false` when the only video stream was cover art.
    has_video_stream: bool,
}

/// A file whose metadata was read and whose content was hashed.
struct ProbedFile {
    hash: String,
    metadata: ProbedMetadata,
}

/// Reads media metadata and hashes the file in one blocking pass.
///
/// Still images and vectors use a lightweight header parser. Videos and
/// animations are read in-process for MP4/M4V/MOV/MKV/WebM, with FFprobe as a
/// fallback for other containers and for codecs the built-in parsers cannot
/// name. Videos and animations without readable dimensions, or with a codec
/// excluded by `INDEXER_VIDEO_CODECS`, are refused before the content is
/// hashed: there is no point in reading a large file just to store an
/// unusable row.
async fn probe_file(
    entry: &MediaEntry,
    config: Arc<AppConfig>,
    ffprobe_available: bool,
) -> std::io::Result<Option<ProbedFile>> {
    let path = entry.path.clone();
    let media_type = entry.media_type;
    tokio::task::spawn_blocking(move || {
        let metadata = probe_metadata(&path, media_type, &config.tools.ffprobe, ffprobe_available);
        if needs_video_metadata(media_type) {
            if metadata.width <= 0 || metadata.height <= 0 {
                return Ok(None);
            }
            // A cover picture is not a video track: an audio-only container
            // must not be stored as a video just because FFprobe can read the
            // attached image. Such files only reach this point when their
            // extension was not accepted as an audio container.
            if media_type == MediaType::Video && !metadata.has_video_stream {
                return Ok(None);
            }
        }

        if let Some(codec) = metadata.codec.as_deref()
            && !config.indexer.support.supports_codec(codec)
        {
            return Ok(None);
        }

        let hash = hashes::media_hash(&path)?;
        Ok(Some(ProbedFile { hash, metadata }))
    })
    .await
    .map_err(|err| std::io::Error::other(err.to_string()))?
}

/// Videos and animations must carry real frame dimensions. Images and vectors
/// keep their historical behaviour of being indexed with zero dimensions when
/// a header cannot be parsed.
fn needs_video_metadata(media_type: MediaType) -> bool {
    matches!(media_type, MediaType::Video | MediaType::Animated)
}

/// Reads audio duration and the embedded cover dimensions with `lofty`.
///
/// Cover art is only used for its intrinsic size here; previews for audio are
/// not rendered yet. Tags lie, so a malformed file simply yields no metadata
/// instead of failing the index pass.
fn probe_audio(path: &Path) -> Option<ProbedMetadata> {
    let tagged = lofty::read_from_path(path).ok()?;
    let seconds = tagged.properties().duration().as_secs_f64();
    let duration_sec = (seconds.is_finite() && seconds > 0.0).then_some(seconds);

    let (width, height) = tagged
        .primary_tag()
        .or_else(|| tagged.first_tag())
        .and_then(|tag| tag.pictures().first())
        .and_then(|picture| imagesize::blob_size(picture.data()).ok())
        .map(|size| {
            (
                i64::try_from(size.width).unwrap_or(i64::MAX),
                i64::try_from(size.height).unwrap_or(i64::MAX),
            )
        })
        .unwrap_or((0, 0));

    Some(ProbedMetadata {
        width,
        height,
        duration_sec,
        ..ProbedMetadata::default()
    })
}

fn probe_metadata(
    path: &Path,
    media_type: MediaType,
    ffprobe: &Path,
    ffprobe_available: bool,
) -> ProbedMetadata {
    // Audio tags/properties and embedded cover art are read in-process with
    // `lofty`; no external program is needed for mp3/flac/ogg/wav/m4a/...
    if media_type == MediaType::Audio {
        return probe_audio(path).unwrap_or_default();
    }

    // MP4/M4V/MOV and MKV/WebM are parsed in-process; FFprobe covers other
    // containers, GIF/APNG timing, and codecs the built-in parsers cannot
    // name. Without either parser, videos cannot be indexed, while animations
    // fall through to their image header so they remain visible.
    if matches!(media_type, MediaType::Video | MediaType::Animated)
        && let Some(meta) = crate::helpers::video::probe_hybrid(ffprobe, ffprobe_available, path)
    {
        let mut metadata = ProbedMetadata {
            width: meta.width,
            height: meta.height,
            duration_sec: meta.duration_sec,
            framerate: meta.framerate,
            frame_count: meta.frame_count,
            codec: meta.codec,
            has_video_stream: meta.has_video_stream,
        };

        // Some containers omit the stream dimensions; the image header still
        // knows them for animations (and costs nothing for videos that do not).
        if (metadata.width <= 0 || metadata.height <= 0)
            && let Some((width, height)) = image_dimensions(path)
        {
            metadata.width = width;
            metadata.height = height;
        }

        return metadata;
    }

    if !matches!(
        media_type,
        MediaType::Image | MediaType::Animated | MediaType::Vector
    ) {
        return ProbedMetadata::default();
    }

    let dimensions = if media_type == MediaType::Vector {
        vips_dimensions(path)
    } else {
        image_dimensions(path)
    };

    match dimensions {
        Some((width, height)) => ProbedMetadata {
            width,
            height,
            ..ProbedMetadata::default()
        },
        None => ProbedMetadata::default(),
    }
}

fn image_dimensions(path: &Path) -> Option<(i64, i64)> {
    imagesize::size(path).ok().map(|size| {
        (
            i64::try_from(size.width).unwrap_or(i64::MAX),
            i64::try_from(size.height).unwrap_or(i64::MAX),
        )
    })
}

/// Vector dimensions through libvips. SVG is rendered lazily, so this only
/// parses the document and reports its intrinsic size.
fn vips_dimensions(path: &Path) -> Option<(i64, i64)> {
    crate::config::vips::ensure().ok()?;
    let image = vips::VipsImage::from_file(path).ok()?;
    Some((i64::from(image.width()), i64::from(image.height())))
}

/// Maps a file extension to the media type stored in SQLite using the built-in
/// defaults. The indexer itself uses [`MediaSupport::classify`] so configured
/// lists apply; this wrapper keeps tests and callers on the default policy.
pub fn media_type_for(path: &Path) -> Option<MediaType> {
    MediaSupport::default().classify(path)
}

type IndexResult<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// Adds the failing step to an error, so a bare `(code: 14)` becomes actionable.
fn step<E: std::fmt::Display>(context: &str, error: E) -> Box<dyn std::error::Error + Send + Sync> {
    format!("{context}: {error}").into()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Minimal PCM WAV header followed by silence. `lofty` derives the
    /// duration from the data-chunk size and the format byte rate.
    fn wav_bytes(seconds: u32) -> Vec<u8> {
        let sample_rate = 8_000u32;
        let channels = 1u16;
        let bits = 8u16;
        let data_len = seconds * sample_rate * u32::from(channels) * u32::from(bits) / 8;
        let byte_rate = sample_rate * u32::from(channels) * u32::from(bits) / 8;
        let block_align = channels * bits / 8;

        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data_len).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&channels.to_le_bytes());
        out.extend_from_slice(&sample_rate.to_le_bytes());
        out.extend_from_slice(&byte_rate.to_le_bytes());
        out.extend_from_slice(&block_align.to_le_bytes());
        out.extend_from_slice(&bits.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_len.to_le_bytes());
        out.resize(44 + data_len as usize, 0);
        out
    }

    #[test]
    fn audio_duration_is_read_in_process() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tone.wav");
        std::fs::write(&path, wav_bytes(2)).unwrap();

        let metadata = probe_audio(&path).expect("wav header is readable");
        let duration = metadata.duration_sec.expect("duration");
        assert!((duration - 2.0).abs() < 0.01, "duration={duration}");
        assert_eq!(metadata.width, 0);
        assert_eq!(metadata.height, 0);
    }
}
