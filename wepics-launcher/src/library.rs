//! Virtual media library editing (`wepics library`).
//!
//! The launcher edits the same SQLite database the server uses. Folders are
//! never moved on disk: moving an album changes `parent_id` and the virtual
//! `albums.path` only; the real folder stays in `media_sources` / `album_sources`.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use sqlx::SqlitePool;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};

use crate::config::{LauncherConfig, Layout, MediaLocation};
use crate::storage;
use crate::tui::{self, Key, RawTerminal, read_key};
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

#[derive(Clone)]
struct AlbumBinding {
    source_id: String,
    real_path: String,
    rel_path: String,
}

struct AlbumNode {
    id: i64,
    parent_id: Option<i64>,
    path_name: String,
    path: String,
    order_level: i64,
    sort_name: String,
    bindings: Vec<AlbumBinding>,
    effective: bool,
}

impl AlbumNode {
    fn primary_binding(&self) -> Option<&AlbumBinding> {
        self.bindings.first()
    }

    fn is_source_backed(&self) -> bool {
        !self.bindings.is_empty()
    }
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
                        .map(|album| album.is_source_backed() && album.effective)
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

    /// Attaches the real folder(s) of `moving_id` as additional source(s) of
    /// `target_id`. The moving album node is removed and its child albums are
    /// reparented under the target album; only the database changes.
    fn attach_additional_source(&mut self, moving_id: i64, target_id: i64) -> Result<()> {
        if moving_id == self.root_id {
            bail!("the root album cannot be moved");
        }
        if moving_id == target_id {
            bail!("cannot move this album there");
        }
        self.block(async {
            let albums = load_albums(&self.pool).await?;
            let by_id: HashMap<i64, &AlbumNode> = albums.iter().map(|a| (a.id, a)).collect();
            let Some(moving) = by_id.get(&moving_id) else {
                bail!("album not found");
            };
            let Some(target) = by_id.get(&target_id) else {
                bail!("target album not found");
            };
            if moving.bindings.is_empty() {
                bail!(
                    "only a folder backed by a media source can be added as an additional source"
                );
            }
            let subtree = subtree_ids(moving_id, &albums);
            if subtree.contains(&target_id) {
                bail!("cannot move an album into its own subtree");
            }
            let target_bindings: Vec<(String, String)> =
                sqlx::query_as("SELECT source_id, rel_path FROM album_sources WHERE album_id = ?1")
                    .bind(target_id)
                    .fetch_all(&self.pool)
                    .await?;
            for binding in &moving.bindings {
                if target_bindings
                    .iter()
                    .any(|(source, rel)| source == &binding.source_id && rel == &binding.rel_path)
                {
                    bail!("that folder is already a source of {}", target.path_name);
                }
            }

            let target_path = target.path.clone();
            let subtree_set: HashSet<i64> = subtree.iter().copied().collect();
            let mut used_paths: HashSet<String> = albums
                .iter()
                .filter(|album| !subtree_set.contains(&album.id) && !album.path.is_empty())
                .map(|album| album.path.clone())
                .collect();
            let mut direct_children: Vec<&AlbumNode> = albums
                .iter()
                .filter(|album| album.parent_id == Some(moving_id))
                .collect();
            direct_children.sort_by(|left, right| {
                left.order_level
                    .cmp(&right.order_level)
                    .then_with(|| left.sort_name.cmp(&right.sort_name))
                    .then_with(|| left.id.cmp(&right.id))
            });
            let max_order: Option<i64> =
                sqlx::query_scalar("SELECT MAX(order_level) FROM albums WHERE parent_id = ?1")
                    .bind(target_id)
                    .fetch_one(&self.pool)
                    .await?;
            let mut renames: HashMap<i64, (String, String)> = HashMap::new();
            for child in &direct_children {
                let base_name = child.path_name.clone();
                let mut candidate_name = base_name.clone();
                let mut candidate_path = join_path(&target_path, &candidate_name);
                let mut suffix = 2;
                while used_paths.contains(&candidate_path) || candidate_path == target_path {
                    candidate_name = format!("{base_name} ({suffix})");
                    candidate_path = join_path(&target_path, &candidate_name);
                    suffix += 1;
                }
                used_paths.insert(candidate_path.clone());
                renames.insert(child.id, (candidate_name, candidate_path));
            }

            let parent_of: HashMap<i64, Option<i64>> = albums
                .iter()
                .map(|album| (album.id, album.parent_id))
                .collect();
            let direct_ids: HashSet<i64> = direct_children.iter().map(|child| child.id).collect();
            let mut tx = self.pool.begin().await?;
            let max_position: Option<i64> =
                sqlx::query_scalar("SELECT MAX(position) FROM album_sources WHERE album_id = ?1")
                    .bind(target_id)
                    .fetch_one(&mut *tx)
                    .await?;
            let moving_bindings: Vec<(i64, String)> = sqlx::query_as(
                "SELECT id, source_id FROM album_sources WHERE album_id = ?1 ORDER BY position, id",
            )
            .bind(moving_id)
            .fetch_all(&mut *tx)
            .await?;
            let mut position = max_position.unwrap_or(-1);
            for (binding_id, _) in &moving_bindings {
                position += 1;
                sqlx::query("UPDATE album_sources SET album_id = ?1, position = ?2 WHERE id = ?3")
                    .bind(target_id)
                    .bind(position)
                    .bind(*binding_id)
                    .execute(&mut *tx)
                    .await?;
            }

            let mut child_order = max_order.unwrap_or(0);
            for child in &direct_children {
                let Some((new_name, new_path)) = renames.get(&child.id) else {
                    continue;
                };
                child_order += 10;
                sqlx::query(
                    "UPDATE albums SET parent_id = ?1, path = ?2, path_name = ?3, \
                     sort_name = ?4, order_level = ?5 WHERE id = ?6",
                )
                .bind(target_id)
                .bind(new_path)
                .bind(new_name)
                .bind(natural_sort_key(new_name))
                .bind(child_order)
                .bind(child.id)
                .execute(&mut *tx)
                .await?;
            }
            for album in &albums {
                if album.id == moving_id || direct_ids.contains(&album.id) {
                    continue;
                }
                if !subtree_set.contains(&album.id) {
                    continue;
                }
                // Find the direct child of the moving album that owns this node.
                let mut current = album.id;
                let mut guard = 0;
                while let Some(parent) = parent_of.get(&current).copied().flatten() {
                    if parent == moving_id {
                        break;
                    }
                    current = parent;
                    guard += 1;
                    if guard > 512 {
                        break;
                    }
                }
                let Some((_, new_child_path)) = renames.get(&current) else {
                    continue;
                };
                let Some(old_child) = albums.iter().find(|node| node.id == current) else {
                    continue;
                };
                let old_child_prefix = format!("{}/", old_child.path);
                let relative = album
                    .path
                    .strip_prefix(&old_child_prefix)
                    .unwrap_or_default()
                    .to_string();
                let new_path = if relative.is_empty() {
                    new_child_path.clone()
                } else {
                    format!("{new_child_path}/{relative}")
                };
                sqlx::query("UPDATE albums SET path = ?1 WHERE id = ?2")
                    .bind(&new_path)
                    .bind(album.id)
                    .execute(&mut *tx)
                    .await?;
            }
            sqlx::query("DELETE FROM media WHERE album_id = ?1")
                .bind(moving_id)
                .execute(&mut *tx)
                .await?;
            sqlx::query("DELETE FROM duplica WHERE album_id = ?1")
                .bind(moving_id)
                .execute(&mut *tx)
                .await?;
            sqlx::query("DELETE FROM albums WHERE id = ?1")
                .bind(moving_id)
                .execute(&mut *tx)
                .await?;
            sqlx::query("UPDATE albums SET indexed_at = NULL WHERE id = ?1")
                .bind(target_id)
                .execute(&mut *tx)
                .await?;
            for id in &subtree {
                if *id != moving_id {
                    sqlx::query("UPDATE albums SET indexed_at = NULL WHERE id = ?1")
                        .bind(*id)
                        .execute(&mut *tx)
                        .await?;
                }
            }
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
    let sources: Vec<(String, String, bool)> =
        sqlx::query_as("SELECT id, real_path, enabled FROM media_sources")
            .fetch_all(pool)
            .await?;
    let source_map: HashMap<String, (String, bool)> = sources
        .into_iter()
        .map(|(id, real_path, enabled)| (id, (real_path, enabled)))
        .collect();
    let mut binding_map: HashMap<i64, (String, String, String, bool)> = HashMap::new();
    let mut all_bindings: HashMap<i64, Vec<AlbumBinding>> = HashMap::new();
    for (album_id, source_id, rel_path, mode, include_children) in bindings {
        binding_map.entry(album_id).or_insert((
            source_id.clone(),
            rel_path.clone(),
            mode,
            include_children,
        ));
        let real_path = source_map
            .get(&source_id)
            .map(|(real_path, _)| real_path.clone())
            .unwrap_or_default();
        all_bindings
            .entry(album_id)
            .or_default()
            .push(AlbumBinding {
                source_id,
                real_path,
                rel_path,
            });
    }
    let parent_map: HashMap<i64, Option<i64>> = rows.iter().map(|row| (row.0, row.1)).collect();

    fn resolve(
        id: i64,
        parent_map: &HashMap<i64, Option<i64>>,
        binding_map: &HashMap<i64, (String, String, String, bool)>,
        source_map: &HashMap<String, (String, bool)>,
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
            let enabled = source_map
                .get(source_id)
                .map(|(_, enabled)| *enabled)
                .unwrap_or(false);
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
        let effective = resolve(id, &parent_map, &binding_map, &source_map, &mut memo, 0);
        let bindings = all_bindings.remove(&id).unwrap_or_default();
        nodes.push(AlbumNode {
            id,
            parent_id,
            path_name,
            path,
            order_level,
            sort_name,
            bindings,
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
        if !album.is_source_backed() {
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MoveTarget {
    Album(i64),
    AddSource(i64),
}

impl MoveTarget {
    fn album_id(self) -> i64 {
        match self {
            MoveTarget::Album(id) | MoveTarget::AddSource(id) => id,
        }
    }
}

struct MoveState {
    album_id: i64,
    target: MoveTarget,
}

struct TuiState {
    selected_id: Option<i64>,
    expanded: HashSet<i64>,
    message: String,
    moving: Option<MoveState>,
}

#[derive(Clone)]
struct TreeRow<'a> {
    album: &'a AlbumNode,
    prefix: String,
    continuation: String,
    has_children: bool,
}

fn children_map(albums: &[AlbumNode]) -> HashMap<Option<i64>, Vec<&AlbumNode>> {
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
    children
}

fn build_rows<'a>(
    albums: &'a [AlbumNode],
    root_id: i64,
    expanded: &HashSet<i64>,
) -> Vec<TreeRow<'a>> {
    let children = children_map(albums);
    let mut rows = Vec::new();
    let Some(root) = albums.iter().find(|album| album.id == root_id) else {
        return rows;
    };
    let root_children = children.get(&Some(root_id)).map(Vec::len).unwrap_or(0);
    let arrow = if root_children == 0 {
        "─"
    } else if expanded.contains(&root_id) {
        "▾"
    } else {
        "▸"
    };
    rows.push(TreeRow {
        album: root,
        prefix: format!("{arrow} "),
        continuation: String::new(),
        has_children: root_children > 0,
    });

    fn walk<'a>(
        id: i64,
        ancestor_last: &mut Vec<bool>,
        children: &HashMap<Option<i64>, Vec<&'a AlbumNode>>,
        expanded: &HashSet<i64>,
        rows: &mut Vec<TreeRow<'a>>,
    ) {
        let Some(list) = children.get(&Some(id)) else {
            return;
        };
        for (index, album) in list.iter().enumerate() {
            let is_last = index + 1 == list.len();
            let has_children = children
                .get(&Some(album.id))
                .map(|value| !value.is_empty())
                .unwrap_or(false);
            let mut prefix = String::new();
            let mut continuation = String::new();
            for &ancestor_last in ancestor_last.iter() {
                prefix.push(if ancestor_last { ' ' } else { '│' });
                continuation.push(if ancestor_last { ' ' } else { '│' });
            }
            prefix.push(if is_last { '└' } else { '├' });
            let arrow = if !has_children {
                "─"
            } else if expanded.contains(&album.id) {
                "▾"
            } else {
                "▸"
            };
            prefix.push_str(arrow);
            prefix.push(' ');
            continuation.push(if is_last { ' ' } else { '│' });
            rows.push(TreeRow {
                album,
                prefix,
                continuation,
                has_children,
            });
            if has_children && expanded.contains(&album.id) {
                ancestor_last.push(is_last);
                walk(album.id, ancestor_last, children, expanded, rows);
                ancestor_last.pop();
            }
        }
    }
    if expanded.contains(&root_id) {
        let mut ancestor_last = Vec::new();
        walk(root_id, &mut ancestor_last, &children, expanded, &mut rows);
    }
    rows
}

fn move_sequence(
    albums: &[AlbumNode],
    root_id: i64,
    expanded: &HashSet<i64>,
    moving_id: i64,
) -> Vec<MoveTarget> {
    let subtree: HashSet<i64> = subtree_ids(moving_id, albums).into_iter().collect();
    let can_add_source = albums
        .iter()
        .find(|album| album.id == moving_id)
        .map(|album| album.is_source_backed())
        .unwrap_or(false);
    let mut out = Vec::new();
    for row in build_rows(albums, root_id, expanded) {
        let id = row.album.id;
        if subtree.contains(&id) {
            continue;
        }
        out.push(MoveTarget::Album(id));
        if can_add_source {
            out.push(MoveTarget::AddSource(id));
        }
    }
    out
}

fn selected_index(rows: &[TreeRow<'_>], selected_id: Option<i64>) -> usize {
    selected_id
        .and_then(|id| rows.iter().position(|row| row.album.id == id))
        .unwrap_or(0)
}

fn expand_ancestors(albums: &[AlbumNode], mut id: i64, expanded: &mut HashSet<i64>) {
    let parents: HashMap<i64, Option<i64>> = albums
        .iter()
        .map(|album| (album.id, album.parent_id))
        .collect();
    let mut guard = 0;
    while let Some(parent) = parents.get(&id).copied().flatten() {
        expanded.insert(parent);
        id = parent;
        guard += 1;
        if guard > 512 {
            break;
        }
    }
}

fn binding_real_path(binding: &AlbumBinding) -> PathBuf {
    let mut path = PathBuf::from(&binding.real_path);
    for part in binding.rel_path.split('/').filter(|part| !part.is_empty()) {
        path.push(part);
    }
    path
}

fn album_real_path(album: &AlbumNode) -> Option<PathBuf> {
    album.primary_binding().map(binding_real_path)
}

fn virtual_names(albums: &[AlbumNode], album: &AlbumNode, root_id: i64) -> Vec<String> {
    let by_id: HashMap<i64, &AlbumNode> = albums.iter().map(|node| (node.id, node)).collect();
    let mut names = Vec::new();
    let mut current = Some(album);
    let mut guard = 0;
    while let Some(node) = current {
        if node.id == root_id {
            break;
        }
        names.push(node.path_name.clone());
        current = node.parent_id.and_then(|id| by_id.get(&id).copied());
        guard += 1;
        if guard > 512 {
            break;
        }
    }
    names.reverse();
    names
}

fn same_name(left: &str, right: &str) -> bool {
    left.eq_ignore_ascii_case(right)
}

/// Returns the path suffix shown to the right of an album name. It is omitted
/// when the virtual name chain matches the real folder chain.
fn album_path_suffix(albums: &[AlbumNode], album: &AlbumNode, root_id: i64) -> Option<String> {
    if album.bindings.len() > 1 {
        return Some(
            album
                .bindings
                .iter()
                .map(|binding| tui::display_path(&binding_real_path(binding)))
                .collect::<Vec<_>>()
                .join("  "),
        );
    }
    let is_root = album.id == root_id;
    let Some(real) = album_real_path(album) else {
        if is_root {
            return None;
        }
        return Some("virtual".to_string());
    };
    let names = virtual_names(albums, album, root_id);
    let basename = real
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let parent = album
        .parent_id
        .and_then(|id| albums.iter().find(|node| node.id == id));
    let parent_real = parent.and_then(album_real_path);
    let parent_has_source = parent.map(|node| node.is_source_backed()).unwrap_or(false);

    if is_root {
        return Some(tui::display_path(&real));
    }
    if let Some(parent_real) = &parent_real
        && let Ok(relative) = real.strip_prefix(parent_real)
    {
        let components: Vec<String> = relative
            .components()
            .filter_map(|component| component.as_os_str().to_str().map(str::to_string))
            .collect();
        if components.len() == names.len()
            && components
                .iter()
                .zip(names.iter())
                .all(|(left, right)| same_name(left, right))
        {
            return None;
        }
        if components.len() == 1 && same_name(&components[0], &album.path_name) {
            return None;
        }
    } else if album.parent_id == Some(root_id) && same_name(basename, &album.path_name) {
        return None;
    }

    if same_name(basename, &album.path_name) {
        if let Some(parent_real) = &parent_real
            && !real.starts_with(parent_real)
            && parent_has_source
            && let Some(parent_of_real) = real.parent()
        {
            return Some(format!("from \"{}\"", tui::display_path(parent_of_real)));
        }
        if parent.is_some_and(|node| node.id == root_id) {
            return None;
        }
    }
    Some(tui::display_path(&real))
}

fn render_tui(store: &Store, state: &TuiState) -> Result<()> {
    let albums = store.albums()?;
    let rows = build_rows(&albums, store.root_id, &state.expanded);
    let selected = selected_index(&rows, state.selected_id);
    let moving_mode = state.moving.as_ref();
    let moving_album =
        moving_mode.and_then(|mode| albums.iter().find(|album| album.id == mode.album_id));
    let moving_can_add_source = moving_album
        .map(|album| album.is_source_backed())
        .unwrap_or(false);
    let target_album_id = moving_mode.map(|mode| mode.target.album_id());
    let mut out = String::new();
    out.push_str("\x1b[2J\x1b[H");
    out.push_str(&format!(
        "{}  {}\r\n\r\n",
        tui::bold("Wepics Library Setup"),
        tui::dim(env!("CARGO_PKG_VERSION"))
    ));

    for (index, row) in rows.iter().enumerate() {
        let album = row.album;
        let is_root = album.id == store.root_id;
        let is_moving = moving_mode.is_some_and(|mode| mode.album_id == album.id);
        let is_target_album = target_album_id == Some(album.id);
        let suffix = album_path_suffix(&albums, album, store.root_id);
        let suffix_text = suffix
            .as_deref()
            .map(|value| format!("  {value}"))
            .unwrap_or_default();
        if is_root {
            let arrow = if row.has_children { "▾" } else { "─" };
            let base = format!("   {arrow} {}{}", album.path_name, suffix_text);
            if is_target_album && moving_mode.is_some() {
                out.push_str(&format!("{}\r\n", tui::gold_bold(base)));
            } else if index == selected && moving_mode.is_none() {
                out.push_str(&format!("{}\r\n", tui::highlight(base)));
            } else {
                out.push_str(&format!("{base}\r\n"));
            }
        } else {
            let mark_char = if is_moving {
                "↕"
            } else if album.effective {
                "■"
            } else {
                "□"
            };
            let name = album.path_name.as_str();
            if let Some(_mode) = moving_mode {
                if is_target_album {
                    out.push_str(&format!(
                        " {} {}{}\r\n",
                        tui::gold(mark_char),
                        tui::gold_bold(format!("{}{}", row.prefix, name)),
                        tui::gold(&suffix_text)
                    ));
                } else if is_moving {
                    out.push_str(&format!(
                        " {} {}{}\r\n",
                        tui::cyan("↕"),
                        tui::bold(format!("{}{}", row.prefix, name)),
                        tui::dim(&suffix_text)
                    ));
                } else {
                    let mark = if album.effective {
                        tui::green("■")
                    } else {
                        tui::dim("□")
                    };
                    let name_style = if album.effective {
                        tui::bold(name)
                    } else {
                        tui::dim(name)
                    };
                    let suffix_style = suffix
                        .as_deref()
                        .map(|value| format!("  {}", tui::dim(value)))
                        .unwrap_or_default();
                    out.push_str(&format!(
                        " {} {}{}{}\r\n",
                        mark, row.prefix, name_style, suffix_style
                    ));
                }
            } else if index == selected {
                let plain = format!(" {} {}{}{}", mark_char, row.prefix, name, suffix_text);
                out.push_str(&format!("{}\r\n", tui::highlight(plain)));
            } else {
                let mark = if album.effective {
                    tui::green("■")
                } else {
                    tui::dim("□")
                };
                let name_style = if album.effective {
                    tui::bold(name)
                } else {
                    tui::dim(name)
                };
                let suffix_style = suffix
                    .as_deref()
                    .map(|value| format!("  {}", tui::dim(value)))
                    .unwrap_or_default();
                out.push_str(&format!(
                    " {} {}{}{}\r\n",
                    mark, row.prefix, name_style, suffix_style
                ));
            }
        }
        if let Some(mode) = moving_mode
            && moving_can_add_source
            && (album.id == store.root_id || is_target_album)
        {
            let selected_option =
                matches!(mode.target, MoveTarget::AddSource(id) if id == album.id);
            let prefix = format!("   {}│", row.continuation);
            let action = "+ add as additional source?";
            if selected_option {
                out.push_str(&format!("{prefix}{}\r\n", tui::gold_bold(action)));
            } else {
                out.push_str(&format!("{prefix}{action}\r\n"));
            }
        }
    }

    out.push_str("\r\n");
    if let Some(mode) = moving_mode {
        let moving_name = moving_album
            .map(|album| album.path_name.as_str())
            .unwrap_or("album");
        let target_label = match mode.target {
            MoveTarget::Album(id) => albums
                .iter()
                .find(|album| album.id == id)
                .map(|album| {
                    if album.id == store.root_id {
                        format!("{} (root)", album.path_name)
                    } else {
                        album.path.clone()
                    }
                })
                .unwrap_or_default(),
            MoveTarget::AddSource(id) => albums
                .iter()
                .find(|album| album.id == id)
                .map(|album| format!("+ additional source of {}", album.path_name))
                .unwrap_or_default(),
        };
        out.push_str(&format!(
            "  {} {}  →  {}\r\n",
            tui::dim("Move:"),
            tui::bold(moving_name),
            tui::gold_bold(target_label)
        ));
        out.push_str(&format!(
            "  {}\r\n",
            tui::dim("↑/↓ target • ←/→ collapse/expand • Enter confirm • Esc cancel")
        ));
    } else {
        out.push_str(&format!(
            "  {} select • {} collapse/expand • {} toggle • {} include children • {} move • {} add folder • {} new album • {} quit\r\n",
            tui::cyan("↑/↓"),
            tui::cyan("←/→"),
            tui::cyan("Space"),
            tui::cyan("c"),
            tui::cyan("m"),
            tui::cyan("a"),
            tui::cyan("n"),
            tui::cyan("q"),
        ));
        if let Some(row) = rows.get(selected) {
            let album = row.album;
            let detail = if !album.bindings.is_empty() {
                let paths = album
                    .bindings
                    .iter()
                    .map(|binding| tui::display_path(&binding_real_path(binding)))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("real path: {paths}")
            } else if album.id == store.root_id {
                "virtual library root".to_string()
            } else {
                "virtual album".to_string()
            };
            out.push_str(&format!("  {}\r\n", tui::dim(detail)));
        }
    }
    if !state.message.is_empty() {
        let styled = if state.message.starts_with("error:") {
            tui::red(&state.message)
        } else {
            tui::green(&state.message)
        };
        out.push_str(&format!("  {styled}\r\n"));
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

/// Opens the full-screen library editor. Existing default media folders are
/// added automatically, with checkboxes the user can uncheck in the tree.
pub fn run_editor(cfg: &mut LauncherConfig) -> Result<()> {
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
        for dir in default_media_dirs() {
            if !store.has_source_path(&dir).unwrap_or(false)
                && let Err(err) = store.add_source(store.root_id(), &dir)
            {
                ui::warn(format!("could not add {}: {err:#}", dir.display()));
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
    result
}

/// Entry point for `wepics library`.
pub fn run(cfg: &mut LauncherConfig) -> Result<()> {
    let result = run_editor(cfg);
    if result.is_ok() {
        println!("Restart the server to apply library changes.");
    }
    result
}

fn prompt_line(raw: &RawTerminal, label: &str, default: &str) -> Result<String> {
    print!("\x1b[?1049l\x1b[?25h");
    io::stdout().flush()?;
    raw.suspend();
    let answer = tui::input(label, default)?;
    raw.resume();
    print!("\x1b[?1049h\x1b[?25l");
    io::stdout().flush()?;
    Ok(answer)
}

fn start_move(store: &Store, albums: &[AlbumNode], album_id: i64) -> Option<MoveState> {
    let album = albums.iter().find(|album| album.id == album_id)?;
    if album_id == store.root_id() {
        return None;
    }
    let parent_id = album.parent_id.unwrap_or_else(|| store.root_id());
    Some(MoveState {
        album_id,
        target: MoveTarget::Album(parent_id),
    })
}

fn tui_loop(store: &mut Store) -> Result<()> {
    let mut state = TuiState {
        selected_id: Some(store.root_id()),
        expanded: HashSet::new(),
        message: String::new(),
        moving: None,
    };
    state.expanded.insert(store.root_id());
    let raw = RawTerminal::enter()?;
    print!("\x1b[?1049h\x1b[?25l");
    io::stdout().flush()?;
    let result = (|| -> Result<()> {
        loop {
            let albums = store.albums()?;
            let rows = build_rows(&albums, store.root_id(), &state.expanded);
            let selected = selected_index(&rows, state.selected_id);
            if let Some(row) = rows.get(selected) {
                state.selected_id = Some(row.album.id);
            } else {
                state.selected_id = Some(store.root_id());
            }
            render_tui(store, &state)?;
            let Some(key) = read_key() else {
                break;
            };

            if let Some(mut mode) = state.moving.take() {
                let sequence =
                    move_sequence(&albums, store.root_id(), &state.expanded, mode.album_id);
                if sequence.is_empty() {
                    state.moving = Some(mode);
                    continue;
                }
                let mut index = sequence
                    .iter()
                    .position(|target| *target == mode.target)
                    .unwrap_or_else(|| {
                        let parent = albums
                            .iter()
                            .find(|album| album.id == mode.album_id)
                            .and_then(|album| album.parent_id)
                            .unwrap_or(store.root_id());
                        sequence
                            .iter()
                            .position(|target| *target == MoveTarget::Album(parent))
                            .unwrap_or(0)
                    });
                let mut keep_moving = true;
                match key {
                    Key::CtrlC | Key::Char('q') | Key::Escape => {
                        keep_moving = false;
                        state.message = "Move cancelled".to_string();
                    }
                    Key::Up => {
                        index = if index == 0 {
                            sequence.len() - 1
                        } else {
                            index - 1
                        };
                        mode.target = sequence[index];
                    }
                    Key::Down => {
                        index = (index + 1) % sequence.len();
                        mode.target = sequence[index];
                    }
                    Key::Left => {
                        state.expanded.remove(&mode.target.album_id());
                        state.message.clear();
                    }
                    Key::Right => {
                        state.expanded.insert(mode.target.album_id());
                        state.message.clear();
                    }
                    Key::Space => {
                        let album_id = mode.target.album_id();
                        if state.expanded.contains(&album_id) {
                            state.expanded.remove(&album_id);
                        } else {
                            state.expanded.insert(album_id);
                        }
                        state.message.clear();
                    }
                    Key::Enter => {
                        keep_moving = false;
                        match mode.target {
                            MoveTarget::Album(parent_id) => {
                                match store.move_album(mode.album_id, parent_id) {
                                    Ok(()) => {
                                        let albums_now = store.albums()?;
                                        state.expanded.insert(parent_id);
                                        expand_ancestors(
                                            &albums_now,
                                            parent_id,
                                            &mut state.expanded,
                                        );
                                        state.selected_id = Some(mode.album_id);
                                        let moving_name = albums
                                            .iter()
                                            .find(|album| album.id == mode.album_id)
                                            .map(|album| album.path_name.clone())
                                            .unwrap_or_else(|| "album".to_string());
                                        let parent_name = albums
                                            .iter()
                                            .find(|album| album.id == parent_id)
                                            .map(|album| album.path_name.clone())
                                            .unwrap_or_else(|| "album".to_string());
                                        state.message = format!(
                                            "Moved {moving_name} under {parent_name} (real path unchanged)"
                                        );
                                    }
                                    Err(err) => state.message = format!("error: {err:#}"),
                                }
                            }
                            MoveTarget::AddSource(target_id) => {
                                match store.attach_additional_source(mode.album_id, target_id) {
                                    Ok(()) => {
                                        let albums_now = store.albums()?;
                                        state.expanded.insert(target_id);
                                        expand_ancestors(
                                            &albums_now,
                                            target_id,
                                            &mut state.expanded,
                                        );
                                        state.selected_id = Some(target_id);
                                        let target_name = albums
                                            .iter()
                                            .find(|album| album.id == target_id)
                                            .map(|album| album.path_name.clone())
                                            .unwrap_or_else(|| "album".to_string());
                                        state.message = format!(
                                            "Added the folder as an additional source of {target_name}"
                                        );
                                    }
                                    Err(err) => state.message = format!("error: {err:#}"),
                                }
                            }
                        }
                    }
                    _ => {}
                }
                if keep_moving {
                    state.moving = Some(mode);
                }
                continue;
            }

            match key {
                Key::CtrlC | Key::Char('q') => break,
                Key::Up => {
                    if selected > 0 {
                        state.selected_id = Some(rows[selected - 1].album.id);
                    }
                    state.message.clear();
                }
                Key::Down => {
                    if selected + 1 < rows.len() {
                        state.selected_id = Some(rows[selected + 1].album.id);
                    }
                    state.message.clear();
                }
                Key::Right => {
                    if let Some(row) = rows.get(selected) {
                        state.expanded.insert(row.album.id);
                    }
                    state.message.clear();
                }
                Key::Left => {
                    if let Some(row) = rows.get(selected).cloned() {
                        if state.expanded.contains(&row.album.id) {
                            state.expanded.remove(&row.album.id);
                        } else if let Some(parent_id) = row.album.parent_id {
                            state.selected_id = Some(parent_id);
                        }
                    }
                    state.message.clear();
                }
                Key::Space => {
                    if let Some(row) = rows.get(selected).cloned() {
                        match store.toggle(row.album.id) {
                            Ok(()) => {
                                state.selected_id = Some(row.album.id);
                                state.message = format!("Toggled {}", row.album.path_name);
                            }
                            Err(err) => state.message = format!("error: {err:#}"),
                        }
                    }
                }
                Key::Char('c') => {
                    if let Some(row) = rows.get(selected).cloned() {
                        match store.include_children(row.album.id) {
                            Ok(()) => {
                                state.selected_id = Some(row.album.id);
                                state.message = format!(
                                    "Enabled all nested folders of {}",
                                    row.album.path_name
                                );
                            }
                            Err(err) => state.message = format!("error: {err:#}"),
                        }
                    }
                }
                Key::Char('n') => {
                    let Some(row) = rows.get(selected).cloned() else {
                        continue;
                    };
                    let target = row.album.id;
                    let name = prompt_line(&raw, "New virtual album name", "")?;
                    if !name.trim().is_empty() {
                        match store.create_album(target, &name) {
                            Ok(new_id) => {
                                let albums_now = store.albums()?;
                                state.expanded.insert(target);
                                expand_ancestors(&albums_now, target, &mut state.expanded);
                                state.selected_id = Some(new_id);
                                state.message = format!("Created album {}", name.trim());
                            }
                            Err(err) => state.message = format!("error: {err:#}"),
                        }
                    }
                }
                Key::Char('a') => {
                    let Some(row) = rows.get(selected).cloned() else {
                        continue;
                    };
                    let target = row.album.id;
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
                            Ok(new_id) => {
                                let albums_now = store.albums()?;
                                state.expanded.insert(target);
                                expand_ancestors(&albums_now, target, &mut state.expanded);
                                state.selected_id = Some(new_id);
                                state.message = format!("Added media source {}", path.trim());
                            }
                            Err(err) => state.message = format!("error: {err:#}"),
                        }
                    }
                }
                Key::Char('m') => {
                    let Some(row) = rows.get(selected).cloned() else {
                        continue;
                    };
                    let album = row.album;
                    match start_move(store, &albums, album.id) {
                        Some(mode) => {
                            state.selected_id = Some(album.id);
                            state.moving = Some(mode);
                            state.message.clear();
                        }
                        None => {
                            state.message = "The root album cannot be moved".to_string();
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
    fn move_targets_skip_collapsed_children_and_offer_additional_source() {
        let dir = tempfile::tempdir().unwrap();
        let media = dir.path().join("Pictures");
        fs::create_dir_all(media.join("Trips")).unwrap();
        let mut cfg = LauncherConfig::default();
        cfg.native.install_dir = dir.path().to_path_buf();
        cfg.native.media = dir.path().join("media");
        let mut store = Store::open(&cfg).unwrap();
        let root = store.root_id();
        let pictures = store.add_source(root, &media).unwrap();
        let virtual_album = store.create_album(root, "Virtual").unwrap();
        let albums = store.albums().unwrap();
        let trips = albums
            .iter()
            .find(|album| album.path_name == "Trips")
            .unwrap()
            .id;
        let mut expanded = HashSet::new();
        expanded.insert(root);
        let sequence = move_sequence(&albums, root, &expanded, virtual_album);
        assert!(sequence.contains(&MoveTarget::Album(root)));
        assert!(!sequence.contains(&MoveTarget::AddSource(root)));
        assert!(!sequence.contains(&MoveTarget::Album(trips)));
        expanded.insert(pictures);
        let sequence = move_sequence(&albums, root, &expanded, virtual_album);
        assert!(sequence.contains(&MoveTarget::Album(trips)));
        let sequence = move_sequence(&albums, root, &expanded, pictures);
        assert!(sequence.contains(&MoveTarget::AddSource(root)));
        assert!(sequence.contains(&MoveTarget::AddSource(virtual_album)));
        assert!(!sequence.contains(&MoveTarget::Album(trips)));
    }

    #[test]
    fn folder_can_be_added_as_an_additional_source() {
        let dir = tempfile::tempdir().unwrap();
        let media = dir.path().join("Pictures");
        let sub = media.join("Trips");
        let day = sub.join("Day1");
        fs::create_dir_all(&day).unwrap();
        let mut cfg = LauncherConfig::default();
        cfg.native.install_dir = dir.path().to_path_buf();
        cfg.native.media = dir.path().join("media");
        let mut store = Store::open(&cfg).unwrap();
        let root = store.root_id();
        let source_album = store.add_source(root, &media).unwrap();
        let albums = store.albums().unwrap();
        let trips = albums
            .iter()
            .find(|album| album.path_name == "Trips")
            .unwrap()
            .id;
        store.attach_additional_source(trips, root).unwrap();
        let albums = store.albums().unwrap();
        assert!(albums.iter().all(|album| album.id != trips));
        let root_album = albums.iter().find(|album| album.id == root).unwrap();
        assert_eq!(root_album.bindings.len(), 1);
        assert_eq!(root_album.bindings[0].rel_path, "Trips");
        let day_album = albums
            .iter()
            .find(|album| album.path_name == "Day1")
            .unwrap();
        assert_eq!(day_album.parent_id, Some(root));
        assert!(day.is_dir());
        assert!(albums.iter().any(|album| album.id == source_album));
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
