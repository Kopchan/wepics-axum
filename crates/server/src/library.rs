//! Virtual media library: media sources and the virtual album tree.
//!
//! `media_sources` stores real folders; `album_sources` attaches a real folder
//! (relative to its source) to a virtual album and stores the inclusion state
//! (`inherit`, `on`, `off`). `albums` and `media` keep their original shape;
//! `albums.path` is a virtual path and `albums.parent_id` defines the visible
//! tree.

use std::collections::{HashMap, HashSet};
use std::error::Error;
use std::path::{Path, PathBuf};

use sqlx::SqlitePool;

use crate::config::{AppConfig, LibraryMode};
use crate::helpers::hashes;
use crate::models::{ROOT_ALBUM_HASH, natural_sort_key};
use crate::state::AppState;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct MediaSource {
    pub id: String,
    pub real_path: String,
    #[sqlx(rename = "type")]
    pub kind: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct AlbumSource {
    pub id: i64,
    pub album_id: i64,
    pub source_id: String,
    pub rel_path: String,
    pub mode: String,
    pub include_children: bool,
    pub position: i64,
    pub flat: bool,
}

/// Resolves the folder of a virtual album. `None` in legacy mode or for a
/// purely virtual album (a container with no source folder of its own).
pub async fn album_dir(pool: &SqlitePool, config: &AppConfig, album_id: i64) -> Option<PathBuf> {
    if config.media.mode != LibraryMode::Library {
        return None;
    }
    let row: Option<(String, String)> = sqlx::query_as(
        "SELECT source_id, rel_path FROM album_sources \
         WHERE album_id = ?1 AND deleted_at IS NULL ORDER BY position, id LIMIT 1",
    )
    .bind(album_id)
    .fetch_optional(pool)
    .await
    .ok()?;
    let (source_id, rel_path) = row?;

    let base = match &config.media.sources_root {
        Some(root) => root.join(&source_id),
        None => {
            let real = sqlx::query_scalar::<_, String>(
                "SELECT real_path FROM media_sources WHERE id = ?1 AND deleted_at IS NULL",
            )
            .bind(&source_id)
            .fetch_optional(pool)
            .await
            .ok()
            .flatten()?;
            PathBuf::from(real)
        }
    };
    Some(base.join(safe_rel_path(&rel_path)?))
}

/// Names reserved under the media root. They hold Wepics metadata/export
/// folders and must not become albums or sources.
pub fn is_reserved_media_name(name: &str) -> bool {
    let name = name.trim();
    name.eq_ignore_ascii_case(".wepics") || name.eq_ignore_ascii_case("users")
}

pub fn safe_rel_path(rel_path: &str) -> Option<PathBuf> {
    if rel_path.is_empty() {
        return Some(PathBuf::new());
    }
    if rel_path.starts_with('/') || rel_path.starts_with('\\') {
        return None;
    }
    let mut out = PathBuf::new();
    for segment in rel_path.split('/') {
        if segment.is_empty()
            || segment == "."
            || segment == ".."
            || segment.contains('\\')
            || is_reserved_media_name(segment)
        {
            return None;
        }
        out.push(segment);
    }
    Some(out)
}

pub fn join_rel_path(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_string()
    } else {
        format!("{parent}/{name}")
    }
}

pub async fn album_source(pool: &SqlitePool, album_id: i64) -> Option<AlbumSource> {
    sqlx::query_as(
        "SELECT id, album_id, source_id, rel_path, mode, include_children, position, flat \
         FROM album_sources WHERE album_id = ?1 AND deleted_at IS NULL \
         ORDER BY position, id LIMIT 1",
    )
    .bind(album_id)
    .fetch_optional(pool)
    .await
    .ok()
    .flatten()
}

/// All folders attached to an album. An album may combine several sources.
pub async fn album_sources_for_album(pool: &SqlitePool, album_id: i64) -> Vec<AlbumSource> {
    sqlx::query_as(
        "SELECT id, album_id, source_id, rel_path, mode, include_children, position, flat \
         FROM album_sources WHERE album_id = ?1 AND deleted_at IS NULL \
         ORDER BY position, id",
    )
    .bind(album_id)
    .fetch_all(pool)
    .await
    .unwrap_or_default()
}

/// Resolves one source binding to its absolute folder.
pub async fn source_dir(
    pool: &SqlitePool,
    config: &AppConfig,
    source_id: &str,
    rel_path: &str,
) -> Option<PathBuf> {
    let base = match &config.media.sources_root {
        Some(root) => root.join(source_id),
        None => {
            let real = sqlx::query_scalar::<_, String>(
                "SELECT real_path FROM media_sources WHERE id = ?1 AND deleted_at IS NULL",
            )
            .bind(source_id)
            .fetch_optional(pool)
            .await
            .ok()
            .flatten()?;
            PathBuf::from(real)
        }
    };
    Some(base.join(safe_rel_path(rel_path)?))
}

/// Resolves every folder attached to an album.
pub async fn album_dirs(pool: &SqlitePool, config: &AppConfig, album_id: i64) -> Vec<PathBuf> {
    if config.media.mode != LibraryMode::Library {
        return Vec::new();
    }
    let mut dirs = Vec::new();
    for binding in album_sources_for_album(pool, album_id).await {
        if let Some(dir) = source_dir(pool, config, &binding.source_id, &binding.rel_path).await {
            dirs.push(dir);
        }
    }
    dirs
}

pub async fn album_source_for_source(pool: &SqlitePool, source_id: &str) -> Option<AlbumSource> {
    sqlx::query_as(
        "SELECT id, album_id, source_id, rel_path, mode, include_children, position, flat \
         FROM album_sources WHERE source_id = ?1 AND deleted_at IS NULL \
         ORDER BY position, id LIMIT 1",
    )
    .bind(source_id)
    .fetch_optional(pool)
    .await
    .ok()
    .flatten()
}

/// Computes whether each album is effectively included in the virtual library.
///
/// `mode = inherit` follows the nearest ancestor bound to the same source (or
/// the source's own `enabled` flag when there is no such ancestor). Virtual
/// containers follow their parent's state.
pub async fn album_active_map(pool: &SqlitePool) -> Result<HashMap<i64, bool>, sqlx::Error> {
    let albums: Vec<(i64, Option<i64>)> =
        sqlx::query_as("SELECT id, parent_id FROM albums WHERE deleted_at IS NULL")
            .fetch_all(pool)
            .await?;
    let sources: Vec<(String, bool)> =
        sqlx::query_as("SELECT id, enabled FROM media_sources WHERE deleted_at IS NULL")
            .fetch_all(pool)
            .await?;
    let source_enabled: HashMap<String, bool> = sources.into_iter().collect();
    let rows: Vec<AlbumSource> = sqlx::query_as(
        "SELECT id, album_id, source_id, rel_path, mode, include_children, position, flat \
         FROM album_sources WHERE deleted_at IS NULL ORDER BY position, id",
    )
    .fetch_all(pool)
    .await?;
    let mut by_album: HashMap<i64, Vec<AlbumSource>> = HashMap::new();
    for row in rows {
        by_album.entry(row.album_id).or_default().push(row);
    }
    let mut parent_of: HashMap<i64, Option<i64>> = HashMap::new();
    let mut children: HashMap<i64, Vec<i64>> = HashMap::new();
    let mut roots = Vec::new();
    for (id, parent) in albums {
        parent_of.insert(id, parent);
        match parent {
            Some(parent) => children.entry(parent).or_default().push(id),
            None => roots.push(id),
        }
    }

    let mut active = HashMap::new();
    let mut stack: Vec<i64> = roots;
    while let Some(id) = stack.pop() {
        let value = match by_album.get(&id) {
            Some(bindings) if !bindings.is_empty() => bindings.iter().any(|row| {
                let enabled = source_enabled.get(&row.source_id).copied().unwrap_or(false);
                if !enabled {
                    false
                } else {
                    match row.mode.as_str() {
                        "on" => true,
                        "off" => false,
                        _ => inherit_value(
                            id,
                            &row.source_id,
                            &parent_of,
                            &by_album,
                            &mut active,
                            enabled,
                        ),
                    }
                }
            }),
            _ => match parent_of.get(&id).copied().flatten() {
                Some(parent) => active.get(&parent).copied().unwrap_or(true),
                None => true,
            },
        };
        active.insert(id, value);
        if let Some(next) = children.get(&id) {
            stack.extend(next.iter().copied());
        }
    }
    Ok(active)
}

fn inherit_value(
    album_id: i64,
    source_id: &str,
    parent_of: &HashMap<i64, Option<i64>>,
    by_album: &HashMap<i64, Vec<AlbumSource>>,
    active: &mut HashMap<i64, bool>,
    fallback: bool,
) -> bool {
    let mut current = parent_of.get(&album_id).copied().flatten();
    let mut guard = 0;
    while let Some(parent) = current {
        guard += 1;
        if guard > 512 {
            break;
        }
        if let Some(bindings) = by_album.get(&parent)
            && let Some(row) = bindings.iter().find(|row| row.source_id == source_id)
        {
            let parent_active = active.get(&parent).copied().unwrap_or(fallback);
            return parent_active && row.include_children;
        }
        current = parent_of.get(&parent).copied().flatten();
    }
    fallback
}

pub async fn album_active(pool: &SqlitePool, album_id: i64) -> bool {
    album_active_map(pool)
        .await
        .ok()
        .and_then(|map| map.get(&album_id).copied())
        .unwrap_or(true)
}

fn display_name_for_source(path: &Path, id: &str) -> String {
    path.file_name()
        .and_then(|name| name.to_str())
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or(id)
        .to_string()
}

async fn find_root_album(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    let id: Option<i64> = sqlx::query_scalar("SELECT id FROM albums WHERE hash = ?1")
        .bind(ROOT_ALBUM_HASH)
        .fetch_optional(pool)
        .await?;
    if let Some(id) = id {
        return Ok(id);
    }
    let inserted: i64 = sqlx::query_scalar(
        "INSERT INTO albums (path_name, hash, sort_name) VALUES (?1, ?1, ?2) RETURNING id",
    )
    .bind(ROOT_ALBUM_HASH)
    .bind(natural_sort_key(ROOT_ALBUM_HASH))
    .fetch_one(pool)
    .await?;
    Ok(inserted)
}

async fn ensure_virtual_parent(
    pool: &SqlitePool,
    root_id: i64,
    virtual_parent: &str,
) -> Result<i64, sqlx::Error> {
    let mut parent_id = root_id;
    let mut parent_path = String::new();
    for segment in virtual_parent
        .split('/')
        .map(str::trim)
        .filter(|segment| !segment.is_empty())
    {
        let path = join_rel_path(&parent_path, segment);
        let existing: Option<i64> = sqlx::query_scalar("SELECT id FROM albums WHERE path = ?1")
            .bind(&path)
            .fetch_optional(pool)
            .await?;
        let id = match existing {
            Some(id) => id,
            None => {
                let max_order: Option<i64> =
                    sqlx::query_scalar("SELECT MAX(order_level) FROM albums WHERE parent_id = ?1")
                        .bind(parent_id)
                        .fetch_one(pool)
                        .await?;
                let order = max_order.unwrap_or(0) + 10;
                sqlx::query_scalar(
                    "INSERT INTO albums (path_name, hash, sort_name, parent_id, path, order_level) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6) RETURNING id",
                )
                .bind(segment)
                .bind(hashes::album_hash())
                .bind(natural_sort_key(segment))
                .bind(parent_id)
                .bind(&path)
                .bind(order)
                .fetch_one(pool)
                .await?
            }
        };
        parent_id = id;
        parent_path = path;
    }
    Ok(parent_id)
}

/// Attaches a freshly seeded source to a virtual parent album.
async fn attach_source(
    pool: &SqlitePool,
    root_id: i64,
    source_id: &str,
    name: &str,
    virtual_parent: &str,
) -> Result<(), sqlx::Error> {
    if album_source_for_source(pool, source_id).await.is_some() {
        return Ok(());
    }
    let parent_id = ensure_virtual_parent(pool, root_id, virtual_parent).await?;
    let parent_path: String = sqlx::query_scalar("SELECT path FROM albums WHERE id = ?1")
        .bind(parent_id)
        .fetch_one(pool)
        .await?;

    // Make the album path/name unique among siblings when two sources share a
    // basename.
    let mut name = name.to_string();
    let mut suffix = 2;
    let album_id = loop {
        let path = join_rel_path(&parent_path, &name);
        let existing: Option<i64> = sqlx::query_scalar("SELECT id FROM albums WHERE path = ?1")
            .bind(&path)
            .fetch_optional(pool)
            .await?;
        if existing.is_none() {
            let max_order: Option<i64> =
                sqlx::query_scalar("SELECT MAX(order_level) FROM albums WHERE parent_id = ?1")
                    .bind(parent_id)
                    .fetch_one(pool)
                    .await?;
            let order = max_order.unwrap_or(0) + 10;
            let id: i64 = sqlx::query_scalar(
                "INSERT INTO albums (path_name, hash, sort_name, parent_id, path, order_level) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6) RETURNING id",
            )
            .bind(&name)
            .bind(hashes::album_hash())
            .bind(natural_sort_key(&name))
            .bind(parent_id)
            .bind(&path)
            .bind(order)
            .fetch_one(pool)
            .await?;
            break id;
        }
        name = format!("{name} ({suffix})");
        suffix += 1;
    };

    sqlx::query(
        "INSERT OR IGNORE INTO album_sources \
            (album_id, source_id, rel_path, mode, include_children, position) \
         VALUES (?1, ?2, '', 'on', 1, 0)",
    )
    .bind(album_id)
    .bind(source_id)
    .execute(pool)
    .await?;
    Ok(())
}

/// Startup initialization for the virtual library: seeds config sources, keeps
/// the root album name in sync and applies disabled states.
pub async fn initialize(state: &AppState) -> Result<(), Box<dyn Error>> {
    if state.config.media.mode != LibraryMode::Library {
        return Ok(());
    }

    let root_id = find_root_album(&state.db).await?;
    let root_name = state.config.media.root_name.clone();
    sqlx::query(
        "UPDATE albums SET path_name = ?1, sort_name = ?2, hidden = 0, deleted_at = NULL \
         WHERE id = ?3",
    )
    .bind(&root_name)
    .bind(natural_sort_key(&root_name))
    .bind(root_id)
    .execute(&state.db)
    .await?;

    let mut seeded_any = false;
    for source in &state.config.media.sources {
        sqlx::query(
            "INSERT INTO media_sources (id, real_path, \"type\", enabled) \
             VALUES (?1, ?2, ?3, ?4) \
             ON CONFLICT(id) DO UPDATE SET real_path = excluded.real_path, \"type\" = excluded.\"type\"",
        )
        .bind(&source.id)
        .bind(source.path.to_string_lossy().to_string())
        .bind(&source.kind)
        .bind(source.enabled)
        .execute(&state.db)
        .await?;
        seeded_any = true;
        let name = display_name_for_source(&source.path, &source.id);
        attach_source(
            &state.db,
            root_id,
            &source.id,
            &name,
            &source.virtual_parent,
        )
        .await?;
    }

    let source_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM media_sources")
        .fetch_one(&state.db)
        .await?;
    let binding_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM album_sources")
        .fetch_one(&state.db)
        .await?;
    if !seeded_any && source_count == 0 && binding_count == 0 {
        // Library mode without any configured source: use the configured
        // `path.media` folder so the library is not empty by default.
        sqlx::query(
            "INSERT INTO media_sources (id, real_path, \"type\", enabled) \
             VALUES ('internal', ?1, 'folder', 1)",
        )
        .bind(state.config.path.media.to_string_lossy().to_string())
        .execute(&state.db)
        .await?;
        sqlx::query(
            "INSERT OR IGNORE INTO album_sources \
                (album_id, source_id, rel_path, mode, include_children, position, flat) \
             VALUES (?1, 'internal', '', 'on', 1, -1, 0)",
        )
        .bind(root_id)
        .execute(&state.db)
        .await?;
    }

    bind_unbound_internal_albums(state, root_id).await?;
    reconcile_disabled(state).await?;
    Ok(())
}

/// Attach legacy albums that predate library mode to the internal source when
/// their real folder still exists. Explicitly unlinked albums already have a
/// binding row (even if soft-deleted) and stay untouched.
async fn bind_unbound_internal_albums(
    state: &AppState,
    root_id: i64,
) -> Result<(), Box<dyn Error>> {
    let internal_path: Option<String> = sqlx::query_scalar(
        "SELECT real_path FROM media_sources \
         WHERE id = 'internal' AND deleted_at IS NULL LIMIT 1",
    )
    .fetch_optional(&state.db)
    .await?;
    let Some(internal_path) = internal_path else {
        return Ok(());
    };
    let root = PathBuf::from(internal_path);
    let candidates: Vec<(i64, String)> = sqlx::query_as(
        "SELECT a.id, a.path FROM albums a \
         WHERE a.deleted_at IS NULL AND a.id <> ?1 AND a.path <> '' \
           AND NOT EXISTS (SELECT 1 FROM album_sources s WHERE s.album_id = a.id)",
    )
    .bind(root_id)
    .fetch_all(&state.db)
    .await?;
    let mut additions = Vec::new();
    for (album_id, rel_path) in candidates {
        let candidate = root.join(rel_path.replace('/', std::path::MAIN_SEPARATOR_STR));
        if tokio::fs::metadata(&candidate)
            .await
            .map(|metadata| metadata.is_dir())
            .unwrap_or(false)
        {
            additions.push((album_id, rel_path));
        }
    }
    if additions.is_empty() {
        return Ok(());
    }
    let mut tx = state.db.begin().await?;
    for (album_id, rel_path) in additions {
        sqlx::query(
            "INSERT INTO album_sources \
                (album_id, source_id, rel_path, mode, include_children, position, flat) \
             VALUES (?1, 'internal', ?2, 'inherit', 1, 0, 0)",
        )
        .bind(album_id)
        .bind(rel_path)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Marks inactive albums as hidden, removes their media rows and keeps active
/// albums visible. Called at startup and after the launcher toggles a folder.
pub async fn reconcile_disabled(state: &AppState) -> Result<(), sqlx::Error> {
    if state.config.media.mode != LibraryMode::Library {
        return Ok(());
    }
    reconcile_pool(&state.db).await
}

pub async fn reconcile_pool(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    let active = album_active_map(pool).await?;
    let root_id: Option<i64> = sqlx::query_scalar("SELECT id FROM albums WHERE hash = ?1")
        .bind(ROOT_ALBUM_HASH)
        .fetch_optional(pool)
        .await?;
    let albums: Vec<(i64, Option<String>, i64)> = sqlx::query_as(
        "SELECT a.id, a.indexed_at, \
            (SELECT COUNT(*) FROM album_sources s \
              WHERE s.album_id = a.id AND s.deleted_at IS NULL) \
         FROM albums a WHERE a.deleted_at IS NULL",
    )
    .fetch_all(pool)
    .await?;
    let mut tx = pool.begin().await?;
    let now = chrono::Utc::now();
    for (id, indexed_at, bindings) in albums {
        if Some(id) == root_id {
            sqlx::query("UPDATE albums SET hidden = 0 WHERE id = ?1")
                .bind(id)
                .execute(&mut *tx)
                .await?;
            continue;
        }
        if bindings == 0 {
            continue;
        }
        let is_active = active.get(&id).copied().unwrap_or(true);
        let hidden = !is_active;
        sqlx::query("UPDATE albums SET hidden = ?1 WHERE id = ?2")
            .bind(hidden)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        if !is_active {
            sqlx::query(
                "UPDATE media SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
                 WHERE album_id = ?1 AND deleted_at IS NULL",
            )
            .bind(id)
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "UPDATE duplica SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
                 WHERE album_id = ?1 AND deleted_at IS NULL",
            )
            .bind(id)
            .execute(&mut *tx)
            .await?;
            if indexed_at.is_none() {
                sqlx::query("UPDATE albums SET indexed_at = ?1 WHERE id = ?2")
                    .bind(now)
                    .bind(id)
                    .execute(&mut *tx)
                    .await?;
            }
        }
    }
    tx.commit().await?;
    Ok(())
}

/// Lists enabled media sources (used by tests and tooling).
pub async fn enabled_sources(pool: &SqlitePool) -> Result<Vec<MediaSource>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, real_path, \"type\", enabled FROM media_sources \
         WHERE enabled = 1 AND deleted_at IS NULL ORDER BY id",
    )
    .fetch_all(pool)
    .await
}

/// Walks the active album tree from the root and returns album ids in parent
/// order. Used for diagnostics and tests.
pub async fn active_album_ids(pool: &SqlitePool) -> Result<HashSet<i64>, sqlx::Error> {
    Ok(album_active_map(pool)
        .await?
        .into_iter()
        .filter_map(|(id, active)| active.then_some(id))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reserved_media_names_and_paths_are_rejected() {
        for name in [".wepics", "Users", "users", "USERS"] {
            assert!(is_reserved_media_name(name), "should reject {name}");
        }
        assert!(!is_reserved_media_name("Photos"));
        assert!(safe_rel_path("Users/album").is_none());
        assert!(safe_rel_path(".wepics/index.db").is_none());
        assert!(safe_rel_path("Photos/Sub").is_some());
    }
}
