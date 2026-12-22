//! Virtual media library editing (`wepics library`).
//!
//! The launcher edits the same SQLite database the server uses. Folders are
//! never moved on disk: moving an album changes `parent_id` and the virtual
//! `albums.path` only; the real folder stays in `media_sources` / `album_sources`.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use sqlx::SqlitePool;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};

use crate::config::{LauncherConfig, Layout, MediaLocation};
use crate::storage;
use crate::ui;

/// Read-only view used by Docker compose generation.
pub struct ComposeSource {
    pub id: String,
    pub real_path: String,
}

/// Lists enabled media sources directly from the library database. Returns an
/// empty list when the database or its library table does not exist yet.
pub fn enabled_sources_blocking(layout: &Layout) -> Vec<ComposeSource> {
    if !layout.database_path.is_file() {
        return Vec::new();
    }
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(_) => return Vec::new(),
    };
    runtime.block_on(async {
        let options = SqliteConnectOptions::new()
            .filename(&layout.database_path)
            .read_only(true)
            .busy_timeout(Duration::from_secs(2));
        let Ok(pool) = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await
        else {
            return Vec::new();
        };
        let rows = sqlx::query_as::<_, (String, String)>(
            "SELECT id, real_path FROM media_sources WHERE enabled = 1 ORDER BY id",
        )
        .fetch_all(&pool)
        .await
        .unwrap_or_default();
        rows.into_iter()
            .map(|(id, real_path)| ComposeSource { id, real_path })
            .collect()
    })
}

struct AlbumNode {
    id: i64,
    parent_id: Option<i64>,
    path_name: String,
    path: String,
    order_level: i64,
    sort_name: String,
    source_id: Option<String>,
    rel_path: Option<String>,
    mode: Option<String>,
    include_children: bool,
    effective: bool,
}

struct Store {
    runtime: tokio::runtime::Runtime,
    pool: SqlitePool,
    layout: Layout,
    root_id: i64,
}

impl Store {
    fn open(cfg: &LauncherConfig) -> Result<Self> {
        let layout = Layout::new(cfg);
        let root_name = storage::ensure_library_config(cfg, &layout)?;
        if let Some(parent) = layout.database_path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("cannot create {}", parent.display()))?;
        }
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .context("cannot create the database runtime")?;
        let pool = runtime.block_on(async {
            let options = SqliteConnectOptions::new()
                .filename(&layout.database_path)
                .create_if_missing(true)
                .foreign_keys(true)
                .journal_mode(SqliteJournalMode::Wal)
                .pragma("temp_store", "MEMORY")
                .busy_timeout(Duration::from_secs(30));
            let pool = SqlitePoolOptions::new()
                .max_connections(2)
                .connect_with(options)
                .await
                .with_context(|| format!("cannot open {}", layout.database_path.display()))?;
            sqlx::migrate!("../migrations")
                .run(&pool)
                .await
                .context("cannot migrate the library database")?;
            Ok::<_, anyhow::Error>(pool)
        })?;
        let mut store = Self {
            runtime,
            pool,
            layout,
            root_id: 0,
        };
        store.root_id = store.block(ensure_root(&store.pool, &root_name))?;
        store.block(ensure_internal_source(
            &store.pool,
            store.root_id,
            &store.layout.media_dir,
        ))?;
        store.block(reconcile(&store.pool))?;
        Ok(store)
    }

    fn block<F: std::future::Future>(&self, future: F) -> F::Output {
        self.runtime.block_on(future)
    }

    fn albums(&self) -> Result<Vec<AlbumNode>> {
        let rows = self.block(load_albums(&self.pool))?;
        Ok(rows)
    }

    fn root_id(&self) -> i64 {
        self.root_id
    }

    fn external_source_count(&self) -> Result<i64> {
        self.block(async {
            let count: i64 =
                sqlx::query_scalar("SELECT COUNT(*) FROM media_sources WHERE id <> 'internal'")
                    .fetch_one(&self.pool)
                    .await?;
            Ok::<_, sqlx::Error>(count)
        })
        .map_err(Into::into)
    }

    fn has_source_path(&self, path: &Path) -> Result<bool> {
        let text = path.to_string_lossy().to_string();
        self.block(async {
            let count: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM media_sources WHERE lower(real_path) = lower(?1)",
            )
            .bind(&text)
            .fetch_one(&self.pool)
            .await?;
            Ok::<_, sqlx::Error>(count)
        })
        .map(|count| count > 0)
        .map_err(Into::into)
    }

    fn toggle(&mut self, album_id: i64) -> Result<()> {
        self.block(async {
            let albums = load_albums(&self.pool).await?;
            let by_id: HashMap<i64, &AlbumNode> = albums.iter().map(|a| (a.id, a)).collect();
            let subtree = subtree_ids(album_id, &albums);
            let has_row: i64 =
                sqlx::query_scalar("SELECT COUNT(*) FROM album_sources WHERE album_id = ?1")
                    .bind(album_id)
                    .fetch_one(&self.pool)
                    .await?;
            let mut tx = self.pool.begin().await?;
            if has_row > 0 {
                let effective = by_id
                    .get(&album_id)
                    .map(|album| album.effective)
                    .unwrap_or(false);
                let mode = if effective { "off" } else { "on" };
                sqlx::query("UPDATE album_sources SET mode = ?1 WHERE album_id = ?2")
                    .bind(mode)
                    .bind(album_id)
                    .execute(&mut *tx)
                    .await?;
            } else {
                let any_active = subtree.iter().any(|id| {
                    by_id
                        .get(id)
                        .map(|album| album.source_id.is_some() && album.effective)
                        .unwrap_or(false)
                });
                let mode = if any_active { "off" } else { "on" };
                for id in &subtree {
                    sqlx::query("UPDATE album_sources SET mode = ?1 WHERE album_id = ?2")
                        .bind(mode)
                        .bind(id)
                        .execute(&mut *tx)
                        .await?;
                }
            }
            reset_indexed(&mut tx, &subtree).await?;
            tx.commit().await?;
            reconcile(&self.pool).await?;
            Ok::<_, sqlx::Error>(())
        })
        .map_err(Into::into)
    }

    fn include_children(&mut self, album_id: i64) -> Result<()> {
        self.block(async {
            let albums = load_albums(&self.pool).await?;
            let subtree = subtree_ids(album_id, &albums);
            let mut tx = self.pool.begin().await?;
            for id in &subtree {
                sqlx::query(
                    "UPDATE album_sources SET mode = 'on', include_children = 1 \
                     WHERE album_id = ?1",
                )
                .bind(id)
                .execute(&mut *tx)
                .await?;
            }
            reset_indexed(&mut tx, &subtree).await?;
            tx.commit().await?;
            reconcile(&self.pool).await?;
            Ok::<_, sqlx::Error>(())
        })
        .map_err(Into::into)
    }

    fn reorder(&mut self, album_id: i64, delta: i64) -> Result<()> {
        self.block(async {
            let parent: Option<i64> =
                sqlx::query_scalar("SELECT parent_id FROM albums WHERE id = ?1")
                    .bind(album_id)
                    .fetch_one(&self.pool)
                    .await?;
            let mut siblings: Vec<i64> = match parent {
                Some(parent) => {
                    sqlx::query_scalar(
                        "SELECT id FROM albums WHERE parent_id = ?1 \
                         ORDER BY order_level, sort_name, id",
                    )
                    .bind(parent)
                    .fetch_all(&self.pool)
                    .await?
                }
                None => {
                    sqlx::query_scalar(
                        "SELECT id FROM albums WHERE parent_id IS NULL \
                         ORDER BY order_level, sort_name, id",
                    )
                    .fetch_all(&self.pool)
                    .await?
                }
            };
            let Some(index) = siblings.iter().position(|id| *id == album_id) else {
                return Ok(());
            };
            let target = index as i64 + delta;
            if target < 0 || target >= siblings.len() as i64 {
                return Ok(());
            }
            siblings.swap(index, target as usize);
            let mut tx = self.pool.begin().await?;
            for (position, id) in siblings.iter().enumerate() {
                let order = (position as i64 + 1) * 10;
                sqlx::query("UPDATE albums SET order_level = ?1 WHERE id = ?2")
                    .bind(order)
                    .bind(id)
                    .execute(&mut *tx)
                    .await?;
                sqlx::query("UPDATE album_sources SET position = ?1 WHERE album_id = ?2")
                    .bind(position as i64)
                    .bind(id)
                    .execute(&mut *tx)
                    .await?;
            }
            tx.commit().await?;
            Ok::<_, sqlx::Error>(())
        })
        .map_err(Into::into)
    }

    fn create_album(&mut self, parent_id: i64, name: &str) -> Result<i64> {
        let name = name.trim();
        if name.is_empty() {
            bail!("the album name is empty");
        }
        if name.contains('/') || name.contains('\\') {
            bail!("the album name must not contain path separators");
        }
        let name = name.to_string();
        self.block(async {
            let parent_path: String = sqlx::query_scalar("SELECT path FROM albums WHERE id = ?1")
                .bind(parent_id)
                .fetch_one(&self.pool)
                .await?;
            let mut candidate = name.clone();
            let mut suffix = 2;
            let mut path = join_path(&parent_path, &candidate);
            while sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM albums WHERE path = ?1")
                .bind(&path)
                .fetch_one(&self.pool)
                .await?
                > 0
            {
                candidate = format!("{name} ({suffix})");
                path = join_path(&parent_path, &candidate);
                suffix += 1;
            }
            let max_order: Option<i64> =
                sqlx::query_scalar("SELECT MAX(order_level) FROM albums WHERE parent_id = ?1")
                    .bind(parent_id)
                    .fetch_one(&self.pool)
                    .await?;
            let id: i64 = sqlx::query_scalar(
                "INSERT INTO albums \
                    (path_name, hash, sort_name, parent_id, path, order_level, indexed_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) \
                 RETURNING id",
            )
            .bind(&candidate)
            .bind(album_hash())
            .bind(natural_sort_key(&candidate))
            .bind(parent_id)
            .bind(&path)
            .bind(max_order.unwrap_or(0) + 10)
            .fetch_one(&self.pool)
            .await?;
            Ok::<_, sqlx::Error>(id)
        })
        .map_err(Into::into)
    }

    fn add_source(&mut self, parent_id: i64, path: &Path) -> Result<i64> {
        let expanded = storage::expand_user_path(&path.to_string_lossy());
        let mut path = if expanded.is_absolute() {
            expanded
        } else {
            self.layout.install_dir.join(expanded)
        };
        fs::create_dir_all(&path).with_context(|| format!("cannot create {}", path.display()))?;
        path = normalize_path(&path)?;
        if self.has_source_path(&path)? {
            bail!("{} is already added as a media source", path.display());
        }
        let display_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or("source")
            .to_string();
        let slug = slugify(&display_name);
        let pool = self.pool.clone();
        self.block(async move {
            let mut source_id = slug.clone();
            let mut suffix = 2;
            while sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM media_sources WHERE id = ?1")
                .bind(&source_id)
                .fetch_one(&pool)
                .await?
                > 0
            {
                source_id = format!("{slug}-{suffix}");
                suffix += 1;
            }

            let parent_path: String = sqlx::query_scalar("SELECT path FROM albums WHERE id = ?1")
                .bind(parent_id)
                .fetch_one(&pool)
                .await?;
            let mut name = display_name.clone();
            let mut suffix = 2;
            let mut album_path = join_path(&parent_path, &name);
            while sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM albums WHERE path = ?1")
                .bind(&album_path)
                .fetch_one(&pool)
                .await?
                > 0
            {
                name = format!("{display_name} ({suffix})");
                album_path = join_path(&parent_path, &name);
                suffix += 1;
            }

            let mut tx = pool.begin().await?;
            sqlx::query(
                "INSERT INTO media_sources (id, real_path, \"type\", enabled) \
                 VALUES (?1, ?2, 'folder', 1)",
            )
            .bind(&source_id)
            .bind(path.to_string_lossy().to_string())
            .execute(&mut *tx)
            .await?;

            let max_order: Option<i64> =
                sqlx::query_scalar("SELECT MAX(order_level) FROM albums WHERE parent_id = ?1")
                    .bind(parent_id)
                    .fetch_one(&mut *tx)
                    .await?;
            let album_id: i64 = sqlx::query_scalar(
                "INSERT INTO albums \
                    (path_name, hash, sort_name, parent_id, path, order_level) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6) RETURNING id",
            )
            .bind(&name)
            .bind(album_hash())
            .bind(natural_sort_key(&name))
            .bind(parent_id)
            .bind(&album_path)
            .bind(max_order.unwrap_or(0) + 10)
            .fetch_one(&mut *tx)
            .await?;
            sqlx::query(
                "INSERT INTO album_sources \
                    (album_id, source_id, rel_path, mode, include_children, position) \
                 VALUES (?1, ?2, '', 'on', 1, 0)",
            )
            .bind(album_id)
            .bind(&source_id)
            .execute(&mut *tx)
            .await?;

            let mut visited = HashSet::new();
            if let Ok(canonical) = fs::canonicalize(&path) {
                visited.insert(canonical);
            }
            import_directory_tree(
                &mut tx,
                album_id,
                &album_path,
                &source_id,
                "",
                &path,
                &mut visited,
            )
            .await?;
            tx.commit().await?;
            reconcile(&pool).await?;
            Ok::<_, sqlx::Error>(album_id)
        })
        .map_err(Into::into)
    }

    fn move_album(&mut self, album_id: i64, new_parent_id: i64) -> Result<()> {
        if album_id == self.root_id || album_id == new_parent_id {
            bail!("cannot move this album there");
        }
        self.block(async {
            let albums = load_albums(&self.pool).await?;
            let by_id: HashMap<i64, &AlbumNode> = albums.iter().map(|a| (a.id, a)).collect();
            let Some(album) = by_id.get(&album_id) else {
                bail!("album not found");
            };
            let subtree = subtree_ids(album_id, &albums);
            if subtree.contains(&new_parent_id) {
                bail!("cannot move an album into its own subtree");
            }
            let new_parent_path = by_id
                .get(&new_parent_id)
                .map(|parent| parent.path.clone())
                .unwrap_or_default();

            let mut name = album.path_name.clone();
            let mut suffix = 2;
            let mut new_path = join_path(&new_parent_path, &name);
            let excluded: HashSet<i64> = subtree.iter().copied().collect();
            loop {
                let conflict = albums
                    .iter()
                    .any(|other| !excluded.contains(&other.id) && other.path == new_path);
                if !conflict {
                    break;
                }
                name = format!("{} ({suffix})", album.path_name);
                new_path = join_path(&new_parent_path, &name);
                suffix += 1;
            }
            let old_path = album.path.clone();
            let max_order: Option<i64> =
                sqlx::query_scalar("SELECT MAX(order_level) FROM albums WHERE parent_id = ?1")
                    .bind(new_parent_id)
                    .fetch_one(&self.pool)
                    .await?;
            let mut tx = self.pool.begin().await?;
            for id in &subtree {
                let Some(node) = by_id.get(id) else {
                    continue;
                };
                let suffix_path = if node.path == old_path {
                    String::new()
                } else {
                    node.path
                        .strip_prefix(&format!("{old_path}/"))
                        .unwrap_or("")
                        .to_string()
                };
                let target = if suffix_path.is_empty() {
                    new_path.clone()
                } else {
                    join_path(&new_path, &suffix_path)
                };
                if *id == album_id {
                    sqlx::query(
                        "UPDATE albums SET parent_id = ?1, path = ?2, path_name = ?3, \
                         sort_name = ?4, order_level = ?5 WHERE id = ?6",
                    )
                    .bind(new_parent_id)
                    .bind(&target)
                    .bind(&name)
                    .bind(natural_sort_key(&name))
                    .bind(max_order.unwrap_or(0) + 10)
                    .bind(*id)
                    .execute(&mut *tx)
                    .await?;
                } else {
                    sqlx::query("UPDATE albums SET path = ?1 WHERE id = ?2")
                        .bind(&target)
                        .bind(*id)
                        .execute(&mut *tx)
                        .await?;
                }
            }
            reset_indexed(&mut tx, &subtree).await?;
            tx.commit().await?;
            reconcile(&self.pool).await?;
            Ok(())
        })
    }
}

fn normalize_path(path: &Path) -> Result<PathBuf> {
    #[allow(unused_mut)]
    let mut canonical =
        fs::canonicalize(path).with_context(|| format!("cannot resolve {}", path.display()))?;
    #[cfg(windows)]
    {
        if let Some(text) = canonical
            .to_str()
            .and_then(|value| value.strip_prefix(r"\\?\"))
        {
            canonical = PathBuf::from(text);
        }
    }
    Ok(canonical)
}

fn slugify(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if ch == '-' || ch == '_' {
            out.push(ch);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "source".to_string()
    } else {
        trimmed
    }
}

fn album_hash() -> String {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes).expect("system RNG is unavailable");
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    const ALPHABET: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
    let mut value = u128::from_be_bytes(bytes);
    let mut out = [b'0'; 22];
    let mut index = 22;
    while value > 0 {
        index -= 1;
        out[index] = ALPHABET[(value % 62) as usize];
        value /= 62;
    }
    String::from_utf8(out.to_vec()).expect("base62 alphabet is ASCII")
}

fn natural_sort_key(name: &str) -> String {
    let mut key = String::with_capacity(name.len() + 8);
    let mut digits = String::new();
    fn flush(digits: &mut String, key: &mut String) {
        if digits.is_empty() {
            return;
        }
        let significant = digits.trim_start_matches('0');
        let significant = if significant.is_empty() {
            "0"
        } else {
            significant
        };
        let pad = 10usize.saturating_sub(significant.len());
        key.push_str(&"0".repeat(pad));
        key.push_str(significant);
        digits.clear();
    }
    for ch in name.chars() {
        if ch.is_ascii_digit() {
            digits.push(ch);
        } else {
            flush(&mut digits, &mut key);
            key.extend(ch.to_lowercase());
        }
    }
    flush(&mut digits, &mut key);
    key
}

fn join_path(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_string()
    } else {
        format!("{parent}/{name}")
    }
}

async fn ensure_root(pool: &SqlitePool, root_name: &str) -> Result<i64> {
    let existing: Option<i64> = sqlx::query_scalar("SELECT id FROM albums WHERE hash = 'root'")
        .fetch_optional(pool)
        .await?;
    let id = match existing {
        Some(id) => id,
        None => {
            sqlx::query_scalar(
                "INSERT INTO albums (path_name, hash, sort_name, indexed_at) \
             VALUES (?1, 'root', ?2, strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) RETURNING id",
            )
            .bind(root_name)
            .bind(natural_sort_key(root_name))
            .fetch_one(pool)
            .await?
        }
    };
    sqlx::query(
        "UPDATE albums SET path_name = ?1, sort_name = ?2, hidden = 0, path = '' WHERE id = ?3",
    )
    .bind(root_name)
    .bind(natural_sort_key(root_name))
    .bind(id)
    .execute(pool)
    .await?;
    Ok(id)
}

async fn ensure_internal_source(pool: &SqlitePool, root_id: i64, media: &Path) -> Result<()> {
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM media_sources")
        .fetch_one(pool)
        .await?;
    if count > 0 {
        return Ok(());
    }
    let name = media
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or("Internal")
        .to_string();
    let path = name.clone();
    let mut tx = pool.begin().await?;
    sqlx::query(
        "INSERT INTO media_sources (id, real_path, \"type\", enabled) \
         VALUES ('internal', ?1, 'folder', 1)",
    )
    .bind(media.to_string_lossy().to_string())
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT OR IGNORE INTO albums (path_name, hash, sort_name, parent_id, path, order_level) \
         VALUES (?1, ?2, ?3, ?4, ?5, 10)",
    )
    .bind(&name)
    .bind(album_hash())
    .bind(natural_sort_key(&name))
    .bind(root_id)
    .bind(&path)
    .execute(&mut *tx)
    .await?;
    let album_id: i64 = sqlx::query_scalar("SELECT id FROM albums WHERE path = ?1")
        .bind(&path)
        .fetch_one(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT OR IGNORE INTO album_sources \
            (album_id, source_id, rel_path, mode, include_children, position) \
         VALUES (?1, 'internal', '', 'on', 1, 0)",
    )
    .bind(album_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

async fn load_albums(pool: &SqlitePool) -> Result<Vec<AlbumNode>, sqlx::Error> {
    let rows: Vec<(i64, Option<i64>, String, String, i64, String)> = sqlx::query_as(
        "SELECT id, parent_id, path_name, path, order_level, sort_name \
         FROM albums ORDER BY order_level, sort_name, id",
    )
    .fetch_all(pool)
    .await?;
    let bindings: Vec<(i64, String, String, String, bool)> = sqlx::query_as(
        "SELECT album_id, source_id, rel_path, mode, include_children \
         FROM album_sources ORDER BY position, id",
    )
    .fetch_all(pool)
    .await?;
    let sources: Vec<(String, bool)> = sqlx::query_as("SELECT id, enabled FROM media_sources")
        .fetch_all(pool)
        .await?;
    let source_map: HashMap<String, bool> = sources.into_iter().collect();
    let mut binding_map: HashMap<i64, (String, String, String, bool)> = HashMap::new();
    for (album_id, source_id, rel_path, mode, include_children) in bindings {
        binding_map
            .entry(album_id)
            .or_insert((source_id, rel_path, mode, include_children));
    }
    let parent_map: HashMap<i64, Option<i64>> = rows.iter().map(|row| (row.0, row.1)).collect();

    fn resolve(
        id: i64,
        parent_map: &HashMap<i64, Option<i64>>,
        binding_map: &HashMap<i64, (String, String, String, bool)>,
        source_map: &HashMap<String, bool>,
        memo: &mut HashMap<i64, bool>,
        guard: usize,
    ) -> bool {
        if let Some(value) = memo.get(&id) {
            return *value;
        }
        if guard > 512 {
            return true;
        }
        let value = if let Some((source_id, _rel, mode, _include)) = binding_map.get(&id) {
            let enabled = source_map.get(source_id).copied().unwrap_or(false);
            if !enabled {
                false
            } else {
                match mode.as_str() {
                    "on" => true,
                    "off" => false,
                    _ => {
                        let mut current = parent_map.get(&id).copied().flatten();
                        let mut found = None;
                        while let Some(parent) = current {
                            if let Some((p_source, _, _, _)) = binding_map.get(&parent)
                                && p_source == source_id
                            {
                                found = Some(parent);
                                break;
                            }
                            current = parent_map.get(&parent).copied().flatten();
                        }
                        match found {
                            Some(parent) => {
                                let parent_active = resolve(
                                    parent,
                                    parent_map,
                                    binding_map,
                                    source_map,
                                    memo,
                                    guard + 1,
                                );
                                let include = binding_map
                                    .get(&parent)
                                    .map(|(_, _, _, include)| *include)
                                    .unwrap_or(true);
                                parent_active && include
                            }
                            None => enabled,
                        }
                    }
                }
            }
        } else {
            match parent_map.get(&id).copied().flatten() {
                Some(parent) => {
                    resolve(parent, parent_map, binding_map, source_map, memo, guard + 1)
                }
                None => true,
            }
        };
        memo.insert(id, value);
        value
    }

    let mut memo = HashMap::new();
    let mut nodes = Vec::with_capacity(rows.len());
    for (id, parent_id, path_name, path, order_level, sort_name) in rows {
        let binding = binding_map.get(&id);
        let effective = resolve(id, &parent_map, &binding_map, &source_map, &mut memo, 0);
        nodes.push(AlbumNode {
            id,
            parent_id,
            path_name,
            path,
            order_level,
            sort_name,
            source_id: binding.map(|value| value.0.clone()),
            rel_path: binding.map(|value| value.1.clone()),
            mode: binding.map(|value| value.2.clone()),
            include_children: binding.map(|value| value.3).unwrap_or(true),
            effective,
        });
    }
    Ok(nodes)
}

fn subtree_ids(album_id: i64, albums: &[AlbumNode]) -> Vec<i64> {
    let mut children: HashMap<Option<i64>, Vec<i64>> = HashMap::new();
    for album in albums {
        children.entry(album.parent_id).or_default().push(album.id);
    }
    let mut out = Vec::new();
    let mut stack = vec![album_id];
    let mut seen = HashSet::new();
    while let Some(id) = stack.pop() {
        if !seen.insert(id) {
            continue;
        }
        out.push(id);
        if let Some(next) = children.get(&Some(id)) {
            stack.extend(next.iter().copied());
        }
    }
    out
}

async fn reset_indexed(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    ids: &[i64],
) -> Result<(), sqlx::Error> {
    for id in ids {
        sqlx::query("UPDATE albums SET indexed_at = NULL WHERE id = ?1")
            .bind(id)
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}

async fn import_directory_tree(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    parent_album_id: i64,
    parent_path: &str,
    source_id: &str,
    rel_prefix: &str,
    real_dir: &Path,
    visited: &mut HashSet<PathBuf>,
) -> Result<(), sqlx::Error> {
    let mut entries: Vec<(String, PathBuf)> = Vec::new();
    let Ok(read_dir) = fs::read_dir(real_dir) else {
        return Ok(());
    };
    for entry in read_dir.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || name.is_empty() {
            continue;
        }
        let path = entry.path();
        let is_dir = entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false);
        if !is_dir {
            continue;
        }
        let Ok(canonical) = fs::canonicalize(&path) else {
            continue;
        };
        if !visited.insert(canonical) {
            continue;
        }
        entries.push((name, path));
    }
    entries.sort_by_key(|entry| natural_sort_key(&entry.0));
    let mut order: i64 =
        sqlx::query_scalar("SELECT COALESCE(MAX(order_level), 0) FROM albums WHERE parent_id = ?1")
            .bind(parent_album_id)
            .fetch_one(&mut **tx)
            .await?;
    for (position, (name, path)) in entries.iter().enumerate() {
        let album_path = join_path(parent_path, name);
        order += 10;
        let album_id: i64 = sqlx::query_scalar(
            "INSERT INTO albums \
                (path_name, hash, sort_name, parent_id, path, order_level) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6) RETURNING id",
        )
        .bind(name)
        .bind(album_hash())
        .bind(natural_sort_key(name))
        .bind(parent_album_id)
        .bind(&album_path)
        .bind(order)
        .fetch_one(&mut **tx)
        .await?;
        let rel = if rel_prefix.is_empty() {
            name.clone()
        } else {
            format!("{rel_prefix}/{name}")
        };
        sqlx::query(
            "INSERT INTO album_sources \
                (album_id, source_id, rel_path, mode, include_children, position) \
             VALUES (?1, ?2, ?3, 'inherit', 1, ?4)",
        )
        .bind(album_id)
        .bind(source_id)
        .bind(&rel)
        .bind(position as i64)
        .execute(&mut **tx)
        .await?;
        Box::pin(import_directory_tree(
            tx,
            album_id,
            &album_path,
            source_id,
            &rel,
            path,
            visited,
        ))
        .await?;
    }
    Ok(())
}

/// Recomputes effective states: hides disabled albums and removes their media.
async fn reconcile(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    let albums = load_albums(pool).await?;
    let root_id: Option<i64> = sqlx::query_scalar("SELECT id FROM albums WHERE hash = 'root'")
        .fetch_optional(pool)
        .await?;
    let mut tx = pool.begin().await?;
    for album in albums {
        if album.source_id.is_none() {
            if Some(album.id) == root_id {
                sqlx::query("UPDATE albums SET hidden = 0 WHERE id = ?1")
                    .bind(album.id)
                    .execute(&mut *tx)
                    .await?;
            }
            continue;
        }
        let hidden = !album.effective;
        sqlx::query("UPDATE albums SET hidden = ?1 WHERE id = ?2")
            .bind(hidden)
            .bind(album.id)
            .execute(&mut *tx)
            .await?;
        if !album.effective {
            sqlx::query("DELETE FROM media WHERE album_id = ?1")
                .bind(album.id)
                .execute(&mut *tx)
                .await?;
            sqlx::query("DELETE FROM duplica WHERE album_id = ?1")
                .bind(album.id)
                .execute(&mut *tx)
                .await?;
            sqlx::query(
                "UPDATE albums SET indexed_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
                 WHERE id = ?1 AND indexed_at IS NULL",
            )
            .bind(album.id)
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;
    Ok(())
}

/// Existing default user media folders for the current platform.
pub fn default_media_dirs() -> Vec<PathBuf> {
    let home = storage::user_home();
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let config_home = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".config"));
        let text = fs::read_to_string(config_home.join("user-dirs.dirs")).unwrap_or_default();
        let mut dirs = Vec::new();
        for key in ["XDG_PICTURES_DIR", "XDG_VIDEOS_DIR", "XDG_MUSIC_DIR"] {
            if let Some(value) = text.lines().find_map(|line| {
                line.trim()
                    .strip_prefix(&format!("{key}="))
                    .map(|value| value.trim().trim_matches('"').to_string())
            }) {
                let expanded = value.replace("$HOME", &home.to_string_lossy());
                let path = PathBuf::from(expanded);
                if path.is_dir() {
                    dirs.push(path);
                }
            }
        }
        if !dirs.is_empty() {
            return dirs;
        }
        return ["Pictures", "Videos", "Music"]
            .iter()
            .map(|name| home.join(name))
            .filter(|path| path.is_dir())
            .collect();
    }
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    {
        let names: &[&str] = if cfg!(target_os = "macos") {
            &["Pictures", "Movies", "Music"]
        } else {
            &["Pictures", "Videos", "Music"]
        };
        names
            .iter()
            .map(|name| home.join(name))
            .filter(|path| path.is_dir())
            .collect()
    }
}

// ---------------------------------------------------------------------------
// Terminal UI
// ---------------------------------------------------------------------------

struct RawTerminal {
    #[cfg(unix)]
    saved: libc::termios,
    #[cfg(windows)]
    input: windows_sys::Win32::Foundation::HANDLE,
    #[cfg(windows)]
    output: windows_sys::Win32::Foundation::HANDLE,
    #[cfg(windows)]
    input_mode: u32,
    #[cfg(windows)]
    output_mode: u32,
}

impl RawTerminal {
    fn enter() -> Result<Self> {
        #[cfg(unix)]
        {
            let mut termios = unsafe { std::mem::zeroed::<libc::termios>() };
            if unsafe { libc::tcgetattr(0, &mut termios) } != 0 {
                bail!("cannot read terminal settings");
            }
            let saved = termios;
            unsafe { libc::cfmakeraw(&mut termios) };
            if unsafe { libc::tcsetattr(0, libc::TCSANOW, &termios) } != 0 {
                bail!("cannot switch the terminal to raw mode");
            }
            Ok(Self { saved })
        }
        #[cfg(windows)]
        {
            use windows_sys::Win32::System::Console::{
                ENABLE_VIRTUAL_TERMINAL_PROCESSING, GetConsoleMode, GetStdHandle, STD_INPUT_HANDLE,
                STD_OUTPUT_HANDLE, SetConsoleMode,
            };
            let input = unsafe { GetStdHandle(STD_INPUT_HANDLE) };
            let output = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) };
            let mut input_mode = 0u32;
            let mut output_mode = 0u32;
            if unsafe { GetConsoleMode(input, &mut input_mode) } == 0
                || unsafe { GetConsoleMode(output, &mut output_mode) } == 0
            {
                bail!("cannot read console settings");
            }
            let raw = raw_mode(input_mode);
            unsafe { SetConsoleMode(input, raw) };
            unsafe { SetConsoleMode(output, output_mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING) };
            Ok(Self {
                input,
                output,
                input_mode,
                output_mode,
            })
        }
        #[cfg(not(any(unix, windows)))]
        {
            bail!("interactive terminal is not supported on this platform")
        }
    }

    fn suspend(&self) {
        #[cfg(unix)]
        unsafe {
            libc::tcsetattr(0, libc::TCSANOW, &self.saved);
        }
        #[cfg(windows)]
        unsafe {
            windows_sys::Win32::System::Console::SetConsoleMode(self.input, self.input_mode);
            windows_sys::Win32::System::Console::SetConsoleMode(self.output, self.output_mode);
        }
    }

    fn resume(&self) {
        #[cfg(unix)]
        {
            let mut termios = self.saved;
            unsafe { libc::cfmakeraw(&mut termios) };
            unsafe { libc::tcsetattr(0, libc::TCSANOW, &termios) };
        }
        #[cfg(windows)]
        {
            use windows_sys::Win32::System::Console::{
                ENABLE_VIRTUAL_TERMINAL_PROCESSING, SetConsoleMode,
            };
            unsafe { SetConsoleMode(self.input, raw_mode(self.input_mode)) };
            unsafe {
                SetConsoleMode(
                    self.output,
                    self.output_mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING,
                )
            };
        }
    }
}

#[cfg(windows)]
fn raw_mode(input_mode: u32) -> u32 {
    use windows_sys::Win32::System::Console::{
        ENABLE_ECHO_INPUT, ENABLE_EXTENDED_FLAGS, ENABLE_LINE_INPUT, ENABLE_PROCESSED_INPUT,
        ENABLE_QUICK_EDIT_MODE, ENABLE_VIRTUAL_TERMINAL_INPUT,
    };
    (input_mode
        & !(ENABLE_ECHO_INPUT
            | ENABLE_LINE_INPUT
            | ENABLE_PROCESSED_INPUT
            | ENABLE_QUICK_EDIT_MODE))
        | ENABLE_VIRTUAL_TERMINAL_INPUT
        | ENABLE_EXTENDED_FLAGS
}

impl Drop for RawTerminal {
    fn drop(&mut self) {
        self.suspend();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Key {
    Up,
    Down,
    Left,
    Right,
    CtrlUp,
    CtrlDown,
    Enter,
    Space,
    Escape,
    Char(char),
    CtrlC,
}

fn read_byte() -> Option<u8> {
    let mut byte = [0u8; 1];
    match io::stdin().read(&mut byte) {
        Ok(1) => Some(byte[0]),
        _ => None,
    }
}

fn read_key() -> Option<Key> {
    let byte = read_byte()?;
    Some(match byte {
        3 => Key::CtrlC,
        b'\r' | b'\n' => Key::Enter,
        b' ' => Key::Space,
        27 => {
            let second = read_byte()?;
            if second == b'[' || second == b'O' {
                let third = read_byte()?;
                if third == b'1' {
                    // ESC [ 1 ; 5 A/B - Ctrl+Up/Down in common terminals.
                    let _ = read_byte();
                    let _ = read_byte();
                    match read_byte() {
                        Some(b'A') => Key::CtrlUp,
                        Some(b'B') => Key::CtrlDown,
                        _ => Key::Escape,
                    }
                } else {
                    match third {
                        b'A' => Key::Up,
                        b'B' => Key::Down,
                        b'C' => Key::Right,
                        b'D' => Key::Left,
                        _ => Key::Escape,
                    }
                }
            } else {
                Key::Escape
            }
        }
        other => Key::Char(other as char),
    })
}

struct TuiState {
    selected: usize,
    expanded: HashSet<i64>,
    message: String,
}

fn flatten_tree<'a>(
    albums: &'a [AlbumNode],
    root_id: i64,
    expanded: &HashSet<i64>,
) -> Vec<(usize, &'a AlbumNode)> {
    let mut children: HashMap<Option<i64>, Vec<&AlbumNode>> = HashMap::new();
    for album in albums {
        children.entry(album.parent_id).or_default().push(album);
    }
    for list in children.values_mut() {
        list.sort_by(|left, right| {
            left.order_level
                .cmp(&right.order_level)
                .then_with(|| left.sort_name.cmp(&right.sort_name))
                .then_with(|| left.id.cmp(&right.id))
        });
    }
    let mut out = Vec::new();
    fn walk<'a>(
        id: i64,
        depth: usize,
        children: &HashMap<Option<i64>, Vec<&'a AlbumNode>>,
        expanded: &HashSet<i64>,
        out: &mut Vec<(usize, &'a AlbumNode)>,
    ) {
        let Some(list) = children.get(&Some(id)) else {
            return;
        };
        for album in list {
            out.push((depth, album));
            if expanded.contains(&album.id) {
                walk(album.id, depth + 1, children, expanded, out);
            }
        }
    }
    walk(root_id, 0, &children, expanded, &mut out);
    out
}

fn render_tui(
    store: &Store,
    state: &TuiState,
    move_targets: Option<&[AlbumNode]>,
    target_index: usize,
) -> Result<()> {
    let albums = store.albums()?;
    let root_name = albums
        .iter()
        .find(|album| album.id == store.root_id)
        .map(|album| album.path_name.as_str())
        .unwrap_or("Library");
    let mut out = String::new();
    out.push_str("\x1b[2J\x1b[H");
    out.push_str(&format!("Wepics Library: {root_name}\r\n"));
    if move_targets.is_some() {
        out.push_str("Select the new virtual parent (Up/Down, Enter confirm, q cancel):\r\n\r\n");
        for (index, album) in move_targets.unwrap_or(&[]).iter().enumerate() {
            let label = if album.id == store.root_id {
                format!("{} (root)", album.path_name)
            } else if album.path.is_empty() {
                album.path_name.clone()
            } else {
                album.path.clone()
            };
            let marker = if index == target_index { ">" } else { " " };
            if index == target_index {
                out.push_str(&format!("\x1b[7m{marker} {label}\x1b[0m\r\n"));
            } else {
                out.push_str(&format!("{marker} {label}\r\n"));
            }
        }
    } else {
        out.push_str("Up/Down select  Left/Right collapse/expand  Space toggle  c include all children  j/k reorder  m move  a add folder  n new album  q quit\r\n\r\n");
        let rows = flatten_tree(&albums, store.root_id, &state.expanded);
        for (index, (depth, album)) in rows.iter().enumerate() {
            let has_children = albums.iter().any(|child| child.parent_id == Some(album.id));
            let arrow = if has_children {
                if state.expanded.contains(&album.id) {
                    "v"
                } else {
                    ">"
                }
            } else {
                " "
            };
            let (mark, suffix) = if album.source_id.is_some() {
                let mode = album.mode.as_deref().unwrap_or("inherit");
                let mark = match mode {
                    "on" => "x",
                    "off" => " ",
                    _ => {
                        if album.effective {
                            "x"
                        } else {
                            " "
                        }
                    }
                };
                let suffix = format!(
                    " [{}:{}; {}]{}",
                    album.source_id.as_deref().unwrap_or(""),
                    album.rel_path.as_deref().unwrap_or(""),
                    mode,
                    if album.include_children {
                        ""
                    } else {
                        "; no children"
                    }
                );
                (mark, suffix)
            } else {
                ("d", " [virtual]".to_string())
            };
            let indent = "  ".repeat(*depth);
            let line = format!(" {arrow} [{mark}] {indent}{}{suffix}", album.path_name);
            if index == state.selected {
                out.push_str(&format!("\x1b[7m{line}\x1b[0m\r\n"));
            } else if !album.effective && album.source_id.is_some() {
                out.push_str(&format!("\x1b[2m{line}\x1b[0m\r\n"));
            } else {
                out.push_str(&format!("{line}\r\n"));
            }
        }
    }
    out.push_str("\r\n");
    if !state.message.is_empty() {
        out.push_str(&format!("{}\r\n", state.message));
    }
    print!("{out}");
    io::stdout().flush()?;
    Ok(())
}

/// Creates or opens the library database, switches the server config to
/// library mode and adds the supplied source folders (if not present yet).
pub fn initialize_library(cfg: &LauncherConfig, sources: &[PathBuf]) -> Result<()> {
    let mut store = Store::open(cfg)?;
    for source in sources {
        if !store.has_source_path(source)? {
            store.add_source(store.root_id(), source)?;
        }
    }
    Ok(())
}

/// Entry point for `wepics library`.
pub fn run(cfg: &mut LauncherConfig) -> Result<()> {
    if !ui::interactive() {
        bail!("`wepics library` is interactive; run it from a terminal");
    }
    if cfg.storage.media != MediaLocation::Library {
        cfg.storage.media = MediaLocation::Library;
        let layout = Layout::new(cfg);
        let _ = cfg.save_to(&layout.config_path);
    }
    let mut store = Store::open(cfg)?;
    if store.external_source_count()? == 0 {
        let defaults: Vec<PathBuf> = default_media_dirs()
            .into_iter()
            .filter(|path| !store.has_source_path(path).unwrap_or(false))
            .collect();
        if !defaults.is_empty() {
            let names: Vec<String> = defaults.iter().map(|p| p.display().to_string()).collect();
            if ui::confirm(
                &format!("Add your default media folders ({})?", names.join(", ")),
                true,
            ) {
                for dir in defaults {
                    if let Err(err) = store.add_source(store.root_id(), &dir) {
                        ui::warn(format!("could not add {}: {err:#}", dir.display()));
                    }
                }
            }
        }
    }

    let result = tui_loop(&mut store);
    let layout = Layout::new(cfg);
    if layout.compose_file.is_file()
        && let Err(err) = crate::engine::write_compose(cfg, &layout)
    {
        ui::warn(format!("could not refresh compose.yaml: {err:#}"));
    }
    if result.is_ok() {
        println!("Restart the server to apply library changes.");
    }
    result
}

fn prompt_line(raw: &RawTerminal, label: &str, default: &str) -> Result<String> {
    print!("\x1b[?1049l\x1b[?25h");
    io::stdout().flush()?;
    raw.suspend();
    let answer = ui::ask(label, default);
    raw.resume();
    print!("\x1b[?1049h\x1b[?25l");
    io::stdout().flush()?;
    Ok(answer)
}

fn tui_loop(store: &mut Store) -> Result<()> {
    let mut state = TuiState {
        selected: 0,
        expanded: HashSet::new(),
        message: String::new(),
    };
    state.expanded.insert(store.root_id());
    let raw = RawTerminal::enter()?;
    print!("\x1b[?1049h\x1b[?25l");
    io::stdout().flush()?;
    let result = (|| -> Result<()> {
        loop {
            let albums = store.albums()?;
            let rows = flatten_tree(&albums, store.root_id(), &state.expanded);
            if rows.is_empty() {
                state.selected = 0;
            } else if state.selected >= rows.len() {
                state.selected = rows.len() - 1;
            }
            render_tui(store, &state, None, 0)?;
            let Some(key) = read_key() else {
                break;
            };
            match key {
                Key::CtrlC | Key::Char('q') => break,
                Key::Up => {
                    state.selected = state.selected.saturating_sub(1);
                    state.message.clear();
                }
                Key::Down => {
                    if state.selected + 1 < rows.len() {
                        state.selected += 1;
                    }
                    state.message.clear();
                }
                Key::CtrlUp => {
                    if let Some((_, album)) = rows.get(state.selected).cloned() {
                        match store.reorder(album.id, -1) {
                            Ok(()) => state.message = format!("Moved {} up", album.path_name),
                            Err(err) => state.message = format!("error: {err:#}"),
                        }
                    }
                }
                Key::CtrlDown => {
                    if let Some((_, album)) = rows.get(state.selected).cloned() {
                        match store.reorder(album.id, 1) {
                            Ok(()) => state.message = format!("Moved {} down", album.path_name),
                            Err(err) => state.message = format!("error: {err:#}"),
                        }
                    }
                }
                Key::Right => {
                    if let Some((_, album)) = rows.get(state.selected) {
                        state.expanded.insert(album.id);
                    }
                    state.message.clear();
                }
                Key::Left => {
                    if let Some((_, album)) = rows.get(state.selected).cloned() {
                        if state.expanded.contains(&album.id) {
                            state.expanded.remove(&album.id);
                        } else if let Some(parent_id) = album.parent_id {
                            let albums_now = store.albums()?;
                            let rows_now =
                                flatten_tree(&albums_now, store.root_id(), &state.expanded);
                            if let Some(index) =
                                rows_now.iter().position(|(_, row)| row.id == parent_id)
                            {
                                state.selected = index;
                            }
                        }
                    }
                    state.message.clear();
                }
                Key::Space => {
                    if let Some((_, album)) = rows.get(state.selected).cloned() {
                        match store.toggle(album.id) {
                            Ok(()) => state.message = format!("Toggled {}", album.path_name),
                            Err(err) => state.message = format!("error: {err:#}"),
                        }
                    }
                }
                Key::Char('c') => {
                    if let Some((_, album)) = rows.get(state.selected).cloned() {
                        match store.include_children(album.id) {
                            Ok(()) => {
                                state.message =
                                    format!("Enabled all nested folders of {}", album.path_name)
                            }
                            Err(err) => state.message = format!("error: {err:#}"),
                        }
                    }
                }
                Key::Char('j') | Key::Char('J') => {
                    if let Some((_, album)) = rows.get(state.selected).cloned() {
                        match store.reorder(album.id, 1) {
                            Ok(()) => state.message = format!("Moved {} down", album.path_name),
                            Err(err) => state.message = format!("error: {err:#}"),
                        }
                    }
                }
                Key::Char('k') | Key::Char('K') => {
                    if let Some((_, album)) = rows.get(state.selected).cloned() {
                        match store.reorder(album.id, -1) {
                            Ok(()) => state.message = format!("Moved {} up", album.path_name),
                            Err(err) => state.message = format!("error: {err:#}"),
                        }
                    }
                }
                Key::Char('n') => {
                    let Some((_, album)) = rows.get(state.selected).cloned() else {
                        continue;
                    };
                    let target = album.id;
                    let name = prompt_line(&raw, "New virtual album name", "")?;
                    if !name.trim().is_empty() {
                        match store.create_album(target, &name) {
                            Ok(_) => {
                                state.expanded.insert(target);
                                state.message = format!("Created album {}", name.trim());
                            }
                            Err(err) => state.message = format!("error: {err:#}"),
                        }
                    }
                }
                Key::Char('a') => {
                    let Some((_, album)) = rows.get(state.selected).cloned() else {
                        continue;
                    };
                    let target = album.id;
                    let default = default_media_dirs()
                        .into_iter()
                        .next()
                        .map(|path| path.display().to_string())
                        .unwrap_or_else(|| {
                            storage::default_external_media_dir().display().to_string()
                        });
                    let path = prompt_line(&raw, "Folder to add as a media source", &default)?;
                    if !path.trim().is_empty() {
                        match store.add_source(target, Path::new(&path)) {
                            Ok(_) => {
                                state.expanded.insert(target);
                                state.message = format!("Added media source {}", path.trim());
                            }
                            Err(err) => state.message = format!("error: {err:#}"),
                        }
                    }
                }
                Key::Char('m') => {
                    let Some((_, album)) = rows.get(state.selected).cloned() else {
                        continue;
                    };
                    let moving_id = album.id;
                    if moving_id == store.root_id() {
                        state.message = "The root album cannot be moved".to_string();
                        continue;
                    }
                    let all = store.albums()?;
                    let subtree: HashSet<i64> = subtree_ids(moving_id, &all).into_iter().collect();
                    let targets: Vec<AlbumNode> = all
                        .into_iter()
                        .filter(|candidate| !subtree.contains(&candidate.id))
                        .collect();
                    if targets.is_empty() {
                        continue;
                    }
                    let mut target_index = 0usize;
                    loop {
                        render_tui(store, &state, Some(&targets), target_index)?;
                        let Some(key) = read_key() else {
                            break;
                        };
                        match key {
                            Key::CtrlC | Key::Char('q') | Key::Escape => break,
                            Key::Up => target_index = target_index.saturating_sub(1),
                            Key::Down => {
                                if target_index + 1 < targets.len() {
                                    target_index += 1;
                                }
                            }
                            Key::Enter => {
                                let parent_id = targets[target_index].id;
                                match store.move_album(moving_id, parent_id) {
                                    Ok(()) => {
                                        state.expanded.insert(parent_id);
                                        state.message = format!(
                                            "Moved {} under {}",
                                            album.path_name, targets[target_index].path_name
                                        );
                                    }
                                    Err(err) => state.message = format!("error: {err:#}"),
                                }
                                break;
                            }
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
    })();
    print!("\x1b[?25h\x1b[?1049l");
    let _ = io::stdout().flush();
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_toggle_move_and_order_only_touch_the_database() {
        let dir = tempfile::tempdir().unwrap();
        let media = dir.path().join("Pictures");
        let sub = media.join("Trips");
        fs::create_dir_all(sub.join("Day1")).unwrap();
        fs::write(sub.join("photo.jpg"), b"image").unwrap();
        let mut cfg = LauncherConfig::default();
        cfg.native.install_dir = dir.path().to_path_buf();
        cfg.storage.database = crate::config::DatabaseLocation::Internal;
        cfg.native.media = dir.path().join("media");
        let mut store = Store::open(&cfg).unwrap();
        let root = store.root_id();
        let source_album = store.add_source(root, &media).unwrap();
        let album = store.create_album(root, "Virtual").unwrap();
        store.toggle(source_album).unwrap();
        let albums = store.albums().unwrap();
        let source_root = albums.iter().find(|a| a.id == source_album).unwrap();
        assert!(!source_root.effective);
        let trips = albums.iter().find(|a| a.path_name == "Trips").unwrap();
        assert!(!trips.effective);
        store.toggle(source_album).unwrap();
        let albums = store.albums().unwrap();
        let trips_id = albums.iter().find(|a| a.path_name == "Trips").unwrap().id;
        store.move_album(trips_id, album).unwrap();
        let albums = store.albums().unwrap();
        let moved = albums.iter().find(|a| a.id == trips_id).unwrap();
        assert_eq!(moved.parent_id, Some(album));
        assert!(moved.path.contains("Virtual"));
        assert!(sub.join("photo.jpg").is_file());
        store.reorder(album, -1).unwrap();
    }

    #[test]
    fn compose_mounts_enabled_library_sources() {
        let dir = tempfile::tempdir().unwrap();
        let pictures = dir.path().join("Pictures");
        fs::create_dir_all(&pictures).unwrap();
        let mut cfg = LauncherConfig::default();
        cfg.native.install_dir = dir.path().to_path_buf();
        cfg.native.media = dir.path().join("media");
        {
            let mut store = Store::open(&cfg).unwrap();
            let root = store.root_id();
            store.add_source(root, &pictures).unwrap();
        }
        let layout = Layout::new(&cfg);
        crate::engine::write_compose(&cfg, &layout).unwrap();
        let text = fs::read_to_string(&layout.compose_file).unwrap();
        assert!(text.contains("MEDIA_MODE: \"library\""), "{text}");
        assert!(text.contains("MEDIA_SOURCES_ROOT: \"/sources\""), "{text}");
        assert!(text.contains(":/sources/pictures"), "{text}");
        assert!(text.contains(":/sources/internal"), "{text}");
        assert!(text.contains(":/data/database"), "{text}");
    }

    #[test]
    fn media_key_update_preserves_other_settings() {
        let text = "[serve]\nhttp_port = 33680\n";
        let updated =
            storage::set_toml_section_keys(text, "media", &[("mode", "\"library\"".to_string())]);
        assert!(updated.contains("[serve]"));
        assert!(updated.contains("[media]"));
        assert!(updated.contains("mode = \"library\""));
    }
}
