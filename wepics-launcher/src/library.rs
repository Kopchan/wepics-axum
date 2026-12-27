//! Virtual media library editing (`wepics library`).
//!
//! The launcher edits the same SQLite database the server uses. Folders are
//! never moved on disk: moving an album changes `parent_id` and the virtual
//! `albums.path` only; the real folder stays in `media_sources` / `album_sources`.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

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
            "SELECT id, real_path FROM media_sources WHERE enabled = 1 AND deleted_at IS NULL ORDER BY id",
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
    id: i64,
    source_id: String,
    real_path: String,
    rel_path: String,
    mode: String,
    include_children: bool,
    flat: bool,
    effective: bool,
}

struct AlbumNode {
    id: i64,
    parent_id: Option<i64>,
    path_name: String,
    path: String,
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
        store.ensure_internal_binding_on_root()?;
        store.bind_unbound_internal_albums()?;
        store.block(reconcile(&store.pool))?;
        Ok(store)
    }

    /// Attach legacy albums that predate library mode to the internal source
    /// when their real folder still exists. This keeps old symlinked/static
    /// albums visible with their real paths instead of as unbound virtual
    /// albums. Explicitly unlinked albums already have a binding row (even if
    /// soft-deleted) and are left untouched.
    fn bind_unbound_internal_albums(&mut self) -> Result<()> {
        let internal_path: Option<String> = self.block(async {
            sqlx::query_scalar(
                "SELECT real_path FROM media_sources \
                 WHERE id = 'internal' AND deleted_at IS NULL LIMIT 1",
            )
            .fetch_optional(&self.pool)
            .await
        })?;
        let Some(internal_path) = internal_path else {
            return Ok(());
        };
        let internal_root = PathBuf::from(internal_path);
        let albums = self.albums()?;
        let mut additions: Vec<(i64, String)> = Vec::new();
        for album in &albums {
            if album.id == self.root_id || album.is_source_backed() || album.path.is_empty() {
                continue;
            }
            let has_any_binding: bool = self.block(async {
                sqlx::query_scalar::<_, i64>(
                    "SELECT COUNT(*) FROM album_sources WHERE album_id = ?1",
                )
                .bind(album.id)
                .fetch_one(&self.pool)
                .await
                .map(|count| count > 0)
            })?;
            if has_any_binding {
                continue;
            }
            let candidate =
                internal_root.join(album.path.replace('/', std::path::MAIN_SEPARATOR_STR));
            if candidate.is_dir() {
                additions.push((album.id, album.path.clone()));
            }
        }
        if additions.is_empty() {
            return Ok(());
        }
        self.block(async {
            let mut tx = self.pool.begin().await?;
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
            Ok::<_, sqlx::Error>(())
        })?;
        Ok(())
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

    fn ensure_internal_binding_on_root(&mut self) -> Result<()> {
        let root_id = self.root_id;
        let child_album: Option<i64> = self.block(async {
            sqlx::query_scalar(
                "SELECT album_id FROM album_sources \
                 WHERE source_id = 'internal' AND deleted_at IS NULL \
                 ORDER BY position, id LIMIT 1",
            )
            .fetch_optional(&self.pool)
            .await
        })?;
        if let Some(child_id) = child_album
            && child_id != root_id
        {
            let root_binding: i64 = self.block(async {
                sqlx::query_scalar(
                    "SELECT COUNT(*) FROM album_sources \
                     WHERE album_id = ?1 AND source_id = 'internal' \
                       AND deleted_at IS NULL",
                )
                .bind(root_id)
                .fetch_one(&self.pool)
                .await
            })?;
            if root_binding == 0 {
                self.attach_additional_source(child_id, root_id)?;
            }
        }
        self.block(async {
            sqlx::query(
                "UPDATE album_sources SET position = -1 \
                 WHERE album_id = ?1 AND source_id = 'internal' AND deleted_at IS NULL",
            )
            .bind(root_id)
            .execute(&self.pool)
            .await
        })?;
        Ok(())
    }

    fn has_source_path(&self, path: &Path) -> Result<bool> {
        let text = path.to_string_lossy().to_string();
        self.block(async {
            let count: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM media_sources \
                 WHERE lower(real_path) = lower(?1) AND deleted_at IS NULL",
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
            let has_row: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM album_sources \
                     WHERE album_id = ?1 AND deleted_at IS NULL",
            )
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
                sqlx::query(
                    "UPDATE album_sources SET mode = ?1 \
                     WHERE album_id = ?2 AND deleted_at IS NULL",
                )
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
                    sqlx::query(
                        "UPDATE album_sources SET mode = ?1 \
                         WHERE album_id = ?2 AND deleted_at IS NULL",
                    )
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

    fn toggle_include_children(&mut self, binding_id: i64) -> Result<bool> {
        self.block(async {
            let albums = load_albums(&self.pool).await?;
            let mut found = None;
            for album in &albums {
                for binding in &album.bindings {
                    if binding.id == binding_id {
                        found = Some((
                            album.id,
                            binding.source_id.clone(),
                            binding.rel_path.clone(),
                            binding.include_children,
                        ));
                    }
                }
            }
            let Some((album_id, source_id, rel_path, current)) = found else {
                bail!("media source not found");
            };
            let new_value = !current;
            let subtree = subtree_ids(album_id, &albums);
            let prefix = if rel_path.is_empty() {
                String::new()
            } else {
                format!("{rel_path}/")
            };
            let mut descendants = Vec::new();
            for album in &albums {
                if album.id == album_id || !subtree.contains(&album.id) {
                    continue;
                }
                let matches = album.bindings.iter().any(|binding| {
                    binding.source_id == source_id
                        && (rel_path.is_empty()
                            || binding.rel_path == rel_path
                            || binding.rel_path.starts_with(&prefix))
                });
                if matches {
                    descendants.push(album.id);
                }
            }
            let mut tx = self.pool.begin().await?;
            sqlx::query("UPDATE album_sources SET include_children = ?1 WHERE id = ?2")
                .bind(new_value)
                .bind(binding_id)
                .execute(&mut *tx)
                .await?;
            for id in &descendants {
                let mode = if new_value { "on" } else { "off" };
                sqlx::query(
                    "UPDATE album_sources SET mode = 'inherit' \
                     WHERE album_id = ?1 AND source_id = ?2 AND mode = ?3",
                )
                .bind(id)
                .bind(&source_id)
                .bind(mode)
                .execute(&mut *tx)
                .await?;
            }
            reset_indexed(&mut tx, &subtree).await?;
            tx.commit().await?;
            reconcile(&self.pool).await?;
            Ok(new_value)
        })
    }

    fn toggle_binding(&mut self, binding_id: i64) -> Result<()> {
        self.block(async {
            let albums = load_albums(&self.pool).await?;
            let mut found = None;
            for album in &albums {
                for binding in &album.bindings {
                    if binding.id == binding_id {
                        found = Some((album.id, binding.effective));
                    }
                }
            }
            let Some((album_id, effective)) = found else {
                bail!("media source not found");
            };
            let subtree = subtree_ids(album_id, &albums);
            let mode = if effective { "off" } else { "on" };
            let mut tx = self.pool.begin().await?;
            sqlx::query("UPDATE album_sources SET mode = ?1 WHERE id = ?2")
                .bind(mode)
                .bind(binding_id)
                .execute(&mut *tx)
                .await?;
            reset_indexed(&mut tx, &subtree).await?;
            tx.commit().await?;
            reconcile(&self.pool).await?;
            Ok(())
        })
    }

    fn toggle_flat(&mut self, binding_id: i64) -> Result<bool> {
        self.block(async {
            let row: Option<(i64, String, String, bool)> = sqlx::query_as(
                "SELECT album_id, source_id, rel_path, flat FROM album_sources WHERE id = ?1",
            )
            .bind(binding_id)
            .fetch_optional(&self.pool)
            .await?;
            let Some((album_id, _source_id, _rel_path, current)) = row else {
                bail!("media source not found");
            };
            let new_flat = !current;
            let mut tx = self.pool.begin().await?;
            sqlx::query("UPDATE album_sources SET flat = ?1 WHERE id = ?2")
                .bind(new_flat)
                .bind(binding_id)
                .execute(&mut *tx)
                .await?;
            if new_flat {
                let albums = load_albums(&self.pool).await?;
                let subtree = subtree_ids(album_id, &albums);
                for album in &albums {
                    if album.id == album_id || !subtree.contains(&album.id) {
                        continue;
                    }
                    sqlx::query(
                        "UPDATE albums \
                         SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), \
                             indexed_at = NULL \
                         WHERE id = ?1 AND deleted_at IS NULL",
                    )
                    .bind(album.id)
                    .execute(&mut *tx)
                    .await?;
                    sqlx::query(
                        "UPDATE media \
                         SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
                         WHERE album_id = ?1 AND deleted_at IS NULL",
                    )
                    .bind(album.id)
                    .execute(&mut *tx)
                    .await?;
                    sqlx::query(
                        "UPDATE duplica \
                         SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
                         WHERE album_id = ?1 AND deleted_at IS NULL",
                    )
                    .bind(album.id)
                    .execute(&mut *tx)
                    .await?;
                }
            }
            sqlx::query("UPDATE albums SET indexed_at = NULL WHERE id = ?1")
                .bind(album_id)
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
            reconcile(&self.pool).await?;
            Ok(new_flat)
        })
    }

    fn create_album(&mut self, parent_id: i64, name: &str) -> Result<i64> {
        let name = name.trim();
        if name.is_empty() {
            bail!("the album name is empty");
        }
        if name.contains('/') || name.contains('\\') {
            bail!("the album name must not contain path separators");
        }
        if is_reserved_media_name(name) {
            bail!("`{name}` is reserved by Wepics (.wepics and Users are not allowed)");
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
            let id: i64 = sqlx::query_scalar(
                "INSERT INTO albums \
                    (path_name, hash, sort_name, parent_id, path, indexed_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) \
                 RETURNING id",
            )
            .bind(&candidate)
            .bind(album_hash())
            .bind(natural_sort_key(&candidate))
            .bind(parent_id)
            .bind(&path)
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
        if let Some(album_id) = self.revive_source(&path)? {
            return Ok(album_id);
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

            let album_id: i64 = sqlx::query_scalar(
                "INSERT INTO albums \
                    (path_name, hash, sort_name, parent_id, path) \
                 VALUES (?1, ?2, ?3, ?4, ?5) RETURNING id",
            )
            .bind(&name)
            .bind(album_hash())
            .bind(natural_sort_key(&name))
            .bind(parent_id)
            .bind(&album_path)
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

    fn rename_album(&mut self, album_id: i64, new_name: &str) -> Result<String> {
        if album_id == self.root_id {
            bail!("the root album cannot be renamed");
        }
        let name = new_name.trim();
        if name.is_empty() {
            bail!("the album name is empty");
        }
        if name.contains('/') || name.contains('\\') {
            bail!("the album name must not contain path separators");
        }
        if is_reserved_media_name(name) {
            bail!("`{name}` is reserved by Wepics (.wepics and Users are not allowed)");
        }
        let name = name.to_string();
        let pool = self.pool.clone();
        self.block(async move {
            let albums = load_albums(&pool).await?;
            let by_id: HashMap<i64, &AlbumNode> = albums.iter().map(|a| (a.id, a)).collect();
            let Some(album) = by_id.get(&album_id) else {
                bail!("album not found");
            };
            let subtree = subtree_ids(album_id, &albums);
            let excluded: HashSet<i64> = subtree.iter().copied().collect();
            let parent_path = album
                .parent_id
                .and_then(|id| by_id.get(&id))
                .map(|parent| parent.path.clone())
                .unwrap_or_default();
            let mut candidate = name.clone();
            let mut suffix = 2;
            let mut new_path = join_path(&parent_path, &candidate);
            while albums
                .iter()
                .any(|other| !excluded.contains(&other.id) && other.path == new_path)
            {
                candidate = format!("{name} ({suffix})");
                new_path = join_path(&parent_path, &candidate);
                suffix += 1;
            }
            let old_path = album.path.clone();
            let mut tx = pool.begin().await?;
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
                        "UPDATE albums SET path_name = ?1, sort_name = ?2, path = ?3 \
                         WHERE id = ?4",
                    )
                    .bind(&candidate)
                    .bind(natural_sort_key(&candidate))
                    .bind(&target)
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
            reconcile(&pool).await?;
            Ok(candidate)
        })
    }

    fn unlink_album(&mut self, album_id: i64, binding_id: Option<i64>) -> Result<()> {
        if album_id == self.root_id && binding_id.is_none() {
            bail!("the root album cannot be unlinked");
        }
        self.block(async {
            let albums = load_albums(&self.pool).await?;
            let by_id: HashMap<i64, &AlbumNode> = albums.iter().map(|a| (a.id, a)).collect();
            let Some(album) = by_id.get(&album_id) else {
                bail!("album not found");
            };
            if album.is_source_backed() {
                let unlinked: Vec<&AlbumBinding> = match binding_id {
                    Some(id) => album.bindings.iter().filter(|b| b.id == id).collect(),
                    None => album.bindings.iter().collect(),
                };
                if unlinked.is_empty() {
                    bail!("source not found");
                }
                let mut tx = self.pool.begin().await?;
                let subtree = subtree_ids(album_id, &albums);
                let mut affected: HashSet<i64> = HashSet::new();
                for binding in &unlinked {
                    sqlx::query(
                        "UPDATE album_sources \
                         SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
                         WHERE id = ?1 AND deleted_at IS NULL",
                    )
                    .bind(binding.id)
                    .execute(&mut *tx)
                    .await?;
                    let prefix = if binding.rel_path.is_empty() {
                        String::new()
                    } else {
                        format!("{}/", binding.rel_path)
                    };
                    for node in &albums {
                        if node.id == album_id || !subtree.contains(&node.id) {
                            continue;
                        }
                        let matches = node.bindings.iter().any(|candidate| {
                            candidate.source_id == binding.source_id
                                && (binding.rel_path.is_empty()
                                    || candidate.rel_path == binding.rel_path
                                    || candidate.rel_path.starts_with(&prefix))
                        });
                        if matches {
                            affected.insert(node.id);
                        }
                    }
                }
                let remaining_on_album: i64 = sqlx::query_scalar(
                    "SELECT COUNT(*) FROM album_sources \
                     WHERE album_id = ?1 AND deleted_at IS NULL",
                )
                .bind(album_id)
                .fetch_one(&mut *tx)
                .await?;
                if remaining_on_album == 0 {
                    for id in &subtree {
                        affected.insert(*id);
                    }
                }
                for id in &affected {
                    sqlx::query(
                        "UPDATE album_sources \
                         SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
                         WHERE album_id = ?1 AND deleted_at IS NULL",
                    )
                    .bind(*id)
                    .execute(&mut *tx)
                    .await?;
                    sqlx::query(
                        "UPDATE albums \
                         SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), \
                             indexed_at = NULL \
                         WHERE id = ?1 AND deleted_at IS NULL",
                    )
                    .bind(*id)
                    .execute(&mut *tx)
                    .await?;
                    sqlx::query(
                        "UPDATE media \
                         SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
                         WHERE album_id = ?1 AND deleted_at IS NULL",
                    )
                    .bind(*id)
                    .execute(&mut *tx)
                    .await?;
                    sqlx::query(
                        "UPDATE duplica \
                         SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
                         WHERE album_id = ?1 AND deleted_at IS NULL",
                    )
                    .bind(*id)
                    .execute(&mut *tx)
                    .await?;
                }
                sqlx::query(
                    "UPDATE media_sources \
                     SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
                     WHERE deleted_at IS NULL AND NOT EXISTS ( \
                         SELECT 1 FROM album_sources s \
                          WHERE s.source_id = media_sources.id \
                            AND s.deleted_at IS NULL \
                     )",
                )
                .execute(&mut *tx)
                .await?;
                tx.commit().await?;
                reconcile(&self.pool).await?;
                return Ok(());
            }

            let target_parent = album.parent_id.unwrap_or(self.root_id);
            let parent_path = by_id
                .get(&target_parent)
                .map(|parent| parent.path.clone())
                .unwrap_or_default();
            let subtree = subtree_ids(album_id, &albums);
            let subtree_set: HashSet<i64> = subtree.iter().copied().collect();
            let mut direct_children: Vec<&AlbumNode> = albums
                .iter()
                .filter(|child| child.parent_id == Some(album_id))
                .collect();
            direct_children.sort_by(|left, right| {
                left.sort_name
                    .cmp(&right.sort_name)
                    .then_with(|| left.id.cmp(&right.id))
            });
            let mut used_paths: HashSet<String> = albums
                .iter()
                .filter(|node| !subtree_set.contains(&node.id) && !node.path.is_empty())
                .map(|node| node.path.clone())
                .collect();
            let mut renames: HashMap<i64, String> = HashMap::new();
            let mut new_paths: HashMap<i64, String> = HashMap::new();
            for child in &direct_children {
                let base_name = child.path_name.clone();
                let mut candidate = base_name.clone();
                let mut path = join_path(&parent_path, &candidate);
                let mut suffix = 2;
                while used_paths.contains(&path) || path == parent_path {
                    candidate = format!("{base_name} ({suffix})");
                    path = join_path(&parent_path, &candidate);
                    suffix += 1;
                }
                used_paths.insert(path.clone());
                renames.insert(child.id, candidate);
                new_paths.insert(child.id, path);
            }
            let mut tx = self.pool.begin().await?;
            for child in &direct_children {
                let Some(new_path) = new_paths.get(&child.id) else {
                    continue;
                };
                let Some(new_name) = renames.get(&child.id) else {
                    continue;
                };
                sqlx::query(
                    "UPDATE albums SET parent_id = ?1, path = ?2, path_name = ?3, \
                     sort_name = ?4 WHERE id = ?5",
                )
                .bind(target_parent)
                .bind(new_path)
                .bind(new_name)
                .bind(natural_sort_key(new_name))
                .bind(child.id)
                .execute(&mut *tx)
                .await?;
                let old_prefix = format!("{}/", child.path);
                for node in &albums {
                    if node.id == child.id
                        || !subtree_set.contains(&node.id)
                        || node.parent_id == Some(album_id)
                    {
                        continue;
                    }
                    let Some(relative) = node.path.strip_prefix(&old_prefix) else {
                        continue;
                    };
                    if relative.is_empty() {
                        continue;
                    }
                    let updated = format!("{new_path}/{relative}");
                    sqlx::query("UPDATE albums SET path = ?1 WHERE id = ?2")
                        .bind(updated)
                        .bind(node.id)
                        .execute(&mut *tx)
                        .await?;
                }
            }
            sqlx::query(
                "UPDATE media \
                 SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
                 WHERE album_id = ?1 AND deleted_at IS NULL",
            )
            .bind(album_id)
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "UPDATE duplica \
                 SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
                 WHERE album_id = ?1 AND deleted_at IS NULL",
            )
            .bind(album_id)
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "UPDATE albums \
                 SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), indexed_at = NULL \
                 WHERE id = ?1 AND deleted_at IS NULL",
            )
            .bind(album_id)
            .execute(&mut *tx)
            .await?;
            for id in &subtree {
                if *id != album_id {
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

    fn revive_source(&self, path: &Path) -> Result<Option<i64>> {
        let text = path.to_string_lossy().to_string();
        let pool = self.pool.clone();
        self.block(async move {
            let source: Option<(String, Option<String>)> = sqlx::query_as(
                "SELECT id, deleted_at FROM media_sources \
                 WHERE lower(real_path) = lower(?1) LIMIT 1",
            )
            .bind(&text)
            .fetch_optional(&pool)
            .await?;
            let Some((source_id, deleted_at)) = source else {
                return Ok(None);
            };
            if deleted_at.is_none() {
                bail!("{} is already added as a media source", path.display());
            }
            let album_id: Option<i64> = sqlx::query_scalar(
                "SELECT album_id FROM album_sources WHERE source_id = ?1 \
                 ORDER BY position, id LIMIT 1",
            )
            .bind(&source_id)
            .fetch_optional(&pool)
            .await?;
            let mut tx = pool.begin().await?;
            sqlx::query("UPDATE media_sources SET deleted_at = NULL, enabled = 1 WHERE id = ?1")
                .bind(&source_id)
                .execute(&mut *tx)
                .await?;
            sqlx::query("UPDATE album_sources SET deleted_at = NULL WHERE source_id = ?1")
                .bind(&source_id)
                .execute(&mut *tx)
                .await?;
            sqlx::query(
                "UPDATE albums SET deleted_at = NULL, indexed_at = NULL \
                 WHERE id IN (SELECT album_id FROM album_sources WHERE source_id = ?1) \
                   AND deleted_at IS NOT NULL",
            )
            .bind(&source_id)
            .execute(&mut *tx)
            .await?;
            tx.commit().await?;
            reconcile(&pool).await?;
            Ok(album_id)
        })
    }

    fn snapshot(&self) -> Result<PathBuf> {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let path =
            std::env::temp_dir().join(format!("wepics-library-{}-{stamp}.db", std::process::id()));
        let _ = fs::remove_file(&path);
        let escaped = path.to_string_lossy().replace('\'', "''");
        let pool = self.pool.clone();
        self.block(async move {
            sqlx::query(sqlx::AssertSqlSafe(format!("VACUUM INTO '{escaped}'")))
                .execute(&pool)
                .await?;
            Ok::<_, sqlx::Error>(())
        })?;
        Ok(path)
    }

    fn restore_snapshot(&mut self, snapshot: &Path) -> Result<()> {
        if !snapshot.is_file() {
            bail!("the library snapshot is missing");
        }
        let escaped = snapshot.to_string_lossy().replace('\'', "''");
        let pool = self.pool.clone();
        self.block(async move {
            let mut conn = pool.acquire().await?;
            sqlx::query("PRAGMA foreign_keys = OFF")
                .execute(&mut *conn)
                .await?;
            let _ = sqlx::query("DETACH DATABASE backup_snapshot")
                .execute(&mut *conn)
                .await;
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "ATTACH DATABASE '{escaped}' AS backup_snapshot"
            )))
            .execute(&mut *conn)
            .await?;
            sqlx::query("BEGIN IMMEDIATE").execute(&mut *conn).await?;
            for table in [
                "duplica",
                "media",
                "album_stats",
                "album_sources",
                "albums",
                "media_sources",
            ] {
                sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM {table}")))
                    .execute(&mut *conn)
                    .await?;
            }
            for table in [
                "media_sources",
                "albums",
                "album_sources",
                "media",
                "duplica",
            ] {
                sqlx::query(sqlx::AssertSqlSafe(format!(
                    "INSERT INTO {table} SELECT * FROM backup_snapshot.{table}"
                )))
                .execute(&mut *conn)
                .await?;
            }
            sqlx::query("DELETE FROM album_stats")
                .execute(&mut *conn)
                .await?;
            sqlx::query("INSERT INTO album_stats SELECT * FROM backup_snapshot.album_stats")
                .execute(&mut *conn)
                .await?;
            sqlx::query("COMMIT").execute(&mut *conn).await?;
            sqlx::query("DETACH DATABASE backup_snapshot")
                .execute(&mut *conn)
                .await?;
            sqlx::query("PRAGMA foreign_keys = ON")
                .execute(&mut *conn)
                .await?;
            Ok::<_, sqlx::Error>(())
        })?;
        Ok(())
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
                         sort_name = ?4 WHERE id = ?5",
                    )
                    .bind(new_parent_id)
                    .bind(&target)
                    .bind(&name)
                    .bind(natural_sort_key(&name))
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
                left.sort_name
                    .cmp(&right.sort_name)
                    .then_with(|| left.id.cmp(&right.id))
            });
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

            for child in &direct_children {
                let Some((new_name, new_path)) = renames.get(&child.id) else {
                    continue;
                };
                sqlx::query(
                    "UPDATE albums SET parent_id = ?1, path = ?2, path_name = ?3, \
                     sort_name = ?4 WHERE id = ?5",
                )
                .bind(target_id)
                .bind(new_path)
                .bind(new_name)
                .bind(natural_sort_key(new_name))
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
            sqlx::query(
                "UPDATE media \
                 SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
                 WHERE album_id = ?1 AND deleted_at IS NULL",
            )
            .bind(moving_id)
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "UPDATE duplica \
                 SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
                 WHERE album_id = ?1 AND deleted_at IS NULL",
            )
            .bind(moving_id)
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "UPDATE albums \
                 SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), indexed_at = NULL \
                 WHERE id = ?1 AND deleted_at IS NULL",
            )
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
        "UPDATE albums SET path_name = ?1, sort_name = ?2, hidden = 0, path = '', \
         deleted_at = NULL WHERE id = ?3",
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
    let mut tx = pool.begin().await?;
    sqlx::query(
        "INSERT INTO media_sources (id, real_path, \"type\", enabled) \
         VALUES ('internal', ?1, 'folder', 1)",
    )
    .bind(media.to_string_lossy().to_string())
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT OR IGNORE INTO album_sources \
            (album_id, source_id, rel_path, mode, include_children, position, flat) \
         VALUES (?1, 'internal', '', 'on', 1, -1, 0)",
    )
    .bind(root_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

async fn load_albums(pool: &SqlitePool) -> Result<Vec<AlbumNode>, sqlx::Error> {
    let rows: Vec<(i64, Option<i64>, String, String, String)> = sqlx::query_as(
        "SELECT id, parent_id, path_name, path, sort_name \
         FROM albums WHERE deleted_at IS NULL ORDER BY sort_name, id",
    )
    .fetch_all(pool)
    .await?;
    let bindings: Vec<(i64, i64, String, String, String, bool, bool)> = sqlx::query_as(
        "SELECT id, album_id, source_id, rel_path, mode, include_children, flat \
         FROM album_sources WHERE deleted_at IS NULL ORDER BY position, id",
    )
    .fetch_all(pool)
    .await?;
    let sources: Vec<(String, String, bool)> =
        sqlx::query_as("SELECT id, real_path, enabled FROM media_sources WHERE deleted_at IS NULL")
            .fetch_all(pool)
            .await?;
    let source_map: HashMap<String, (String, bool)> = sources
        .into_iter()
        .map(|(id, real_path, enabled)| (id, (real_path, enabled)))
        .collect();
    let mut all_bindings: HashMap<i64, Vec<AlbumBinding>> = HashMap::new();
    for (binding_id, album_id, source_id, rel_path, mode, include_children, flat) in bindings {
        let real_path = source_map
            .get(&source_id)
            .map(|(real_path, _)| real_path.clone())
            .unwrap_or_default();
        all_bindings
            .entry(album_id)
            .or_default()
            .push(AlbumBinding {
                id: binding_id,
                source_id,
                real_path,
                rel_path,
                mode,
                include_children,
                flat,
                effective: false,
            });
    }
    let parent_map: HashMap<i64, Option<i64>> = rows.iter().map(|row| (row.0, row.1)).collect();

    fn resolve_album(
        id: i64,
        parent_map: &HashMap<i64, Option<i64>>,
        raw_bindings: &HashMap<i64, Vec<AlbumBinding>>,
        source_map: &HashMap<String, (String, bool)>,
        memo_album: &mut HashMap<i64, bool>,
        memo_bindings: &mut HashMap<i64, Vec<bool>>,
        guard: usize,
    ) -> bool {
        if let Some(value) = memo_album.get(&id) {
            return *value;
        }
        if guard > 512 {
            return true;
        }
        let Some(bindings) = raw_bindings.get(&id).filter(|list| !list.is_empty()) else {
            let value = match parent_map.get(&id).copied().flatten() {
                Some(parent) => resolve_album(
                    parent,
                    parent_map,
                    raw_bindings,
                    source_map,
                    memo_album,
                    memo_bindings,
                    guard + 1,
                ),
                None => true,
            };
            memo_album.insert(id, value);
            return value;
        };
        let mut states = Vec::with_capacity(bindings.len());
        for binding in bindings {
            let enabled = source_map
                .get(&binding.source_id)
                .map(|(_, enabled)| *enabled)
                .unwrap_or(false);
            let effective = if !enabled {
                false
            } else {
                match binding.mode.as_str() {
                    "on" => true,
                    "off" => false,
                    _ => {
                        let mut value = enabled;
                        let mut current = parent_map.get(&id).copied().flatten();
                        let mut depth = 0;
                        while let Some(parent) = current {
                            depth += 1;
                            if depth > 512 {
                                break;
                            }
                            if let Some(parent_bindings) = raw_bindings.get(&parent)
                                && let Some((index, parent_binding)) = parent_bindings
                                    .iter()
                                    .enumerate()
                                    .find(|(_, candidate)| candidate.source_id == binding.source_id)
                            {
                                let _ = resolve_album(
                                    parent,
                                    parent_map,
                                    raw_bindings,
                                    source_map,
                                    memo_album,
                                    memo_bindings,
                                    guard + 1,
                                );
                                let parent_effective = memo_bindings
                                    .get(&parent)
                                    .and_then(|values| values.get(index).copied())
                                    .unwrap_or(false);
                                value = parent_effective && parent_binding.include_children;
                                break;
                            }
                            current = parent_map.get(&parent).copied().flatten();
                        }
                        value
                    }
                }
            };
            states.push(effective);
        }
        memo_bindings.insert(id, states.clone());
        let active = states.iter().any(|value| *value);
        memo_album.insert(id, active);
        active
    }

    let mut memo_album = HashMap::new();
    let mut memo_bindings = HashMap::new();
    let mut nodes = Vec::with_capacity(rows.len());
    for (id, parent_id, path_name, path, sort_name) in rows {
        let effective = resolve_album(
            id,
            &parent_map,
            &all_bindings,
            &source_map,
            &mut memo_album,
            &mut memo_bindings,
            0,
        );
        let mut bindings = all_bindings.remove(&id).unwrap_or_default();
        if let Some(states) = memo_bindings.get(&id) {
            for (binding, state) in bindings.iter_mut().zip(states.iter()) {
                binding.effective = *state;
            }
        }
        nodes.push(AlbumNode {
            id,
            parent_id,
            path_name,
            path,
            sort_name,
            bindings,
            effective,
        });
    }
    Ok(nodes)
}

fn is_reserved_media_name(name: &str) -> bool {
    let name = name.trim();
    name.eq_ignore_ascii_case(".wepics") || name.eq_ignore_ascii_case("users")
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
        if name.starts_with('.') || name.is_empty() || is_reserved_media_name(&name) {
            continue;
        }
        let path = entry.path();
        let is_dir = match entry.file_type() {
            Ok(kind) if kind.is_symlink() => fs::metadata(&path)
                .map(|metadata| metadata.is_dir())
                .unwrap_or(false),
            Ok(kind) => kind.is_dir(),
            Err(_) => false,
        };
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
    for (position, (name, path)) in entries.iter().enumerate() {
        let album_path = join_path(parent_path, name);
        let album_id: i64 = sqlx::query_scalar(
            "INSERT INTO albums \
                (path_name, hash, sort_name, parent_id, path) \
             VALUES (?1, ?2, ?3, ?4, ?5) RETURNING id",
        )
        .bind(name)
        .bind(album_hash())
        .bind(natural_sort_key(name))
        .bind(parent_album_id)
        .bind(&album_path)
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
    let root_id: Option<i64> =
        sqlx::query_scalar("SELECT id FROM albums WHERE hash = 'root' AND deleted_at IS NULL")
            .fetch_optional(pool)
            .await?;
    let mut tx = pool.begin().await?;
    for album in albums {
        if Some(album.id) == root_id {
            sqlx::query("UPDATE albums SET hidden = 0 WHERE id = ?1")
                .bind(album.id)
                .execute(&mut *tx)
                .await?;
            continue;
        }
        if !album.is_source_backed() {
            continue;
        }
        let hidden = !album.effective;
        sqlx::query("UPDATE albums SET hidden = ?1 WHERE id = ?2")
            .bind(hidden)
            .bind(album.id)
            .execute(&mut *tx)
            .await?;
        if !album.effective {
            sqlx::query(
                "UPDATE media SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
                 WHERE album_id = ?1 AND deleted_at IS NULL",
            )
            .bind(album.id)
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "UPDATE duplica SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
                 WHERE album_id = ?1 AND deleted_at IS NULL",
            )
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
enum RowKey {
    Album(i64),
    Source(i64),
}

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
    selected: RowKey,
    expanded: HashSet<i64>,
    collapsed_sources: HashSet<i64>,
    message: String,
    moving: Option<MoveState>,
    dirty: bool,
}

#[derive(Clone, Copy)]
enum RowKind<'a> {
    Album,
    Source {
        binding: &'a AlbumBinding,
        ordinal: usize,
    },
}

#[derive(Clone)]
struct TreeRow<'a> {
    album: &'a AlbumNode,
    kind: RowKind<'a>,
    prefix: String,
    continuation: String,
    arrow: &'static str,
    expandable: bool,
    source_context: Option<&'a AlbumBinding>,
}

impl TreeRow<'_> {
    fn key(&self) -> RowKey {
        match self.kind {
            RowKind::Album => RowKey::Album(self.album.id),
            RowKind::Source { binding, .. } => RowKey::Source(binding.id),
        }
    }

    fn is_album(&self) -> bool {
        matches!(self.kind, RowKind::Album)
    }
}

fn children_map(albums: &[AlbumNode]) -> HashMap<Option<i64>, Vec<&AlbumNode>> {
    let mut children: HashMap<Option<i64>, Vec<&AlbumNode>> = HashMap::new();
    for album in albums {
        children.entry(album.parent_id).or_default().push(album);
    }
    for list in children.values_mut() {
        list.sort_by(|left, right| {
            left.sort_name
                .cmp(&right.sort_name)
                .then_with(|| left.id.cmp(&right.id))
        });
    }
    children
}

fn row_arrow(expandable: bool, expanded: bool) -> &'static str {
    if !expandable {
        "─"
    } else if expanded {
        "▾"
    } else {
        "▸"
    }
}

fn binding_matches_child(binding: &AlbumBinding, child: &AlbumNode) -> bool {
    child.bindings.iter().any(|child_binding| {
        child_binding.source_id == binding.source_id
            && (binding.rel_path.is_empty()
                || child_binding.rel_path == binding.rel_path
                || child_binding
                    .rel_path
                    .starts_with(&format!("{}/", binding.rel_path)))
    })
}

fn build_rows<'a>(
    albums: &'a [AlbumNode],
    root_id: i64,
    expanded: &HashSet<i64>,
    collapsed_sources: &HashSet<i64>,
    expandable_targets: Option<&HashSet<i64>>,
) -> Vec<TreeRow<'a>> {
    let children = children_map(albums);
    let mut rows = Vec::new();
    let Some(root) = albums.iter().find(|album| album.id == root_id) else {
        return rows;
    };
    let root_children: Vec<&AlbumNode> = children.get(&Some(root_id)).cloned().unwrap_or_default();
    let root_expandable = !root_children.is_empty()
        || root.bindings.len() > 1
        || expandable_targets.is_some_and(|targets| targets.contains(&root_id));
    let root_expanded = expanded.contains(&root_id);
    let arrow = row_arrow(root_expandable, root_expanded);
    rows.push(TreeRow {
        album: root,
        kind: RowKind::Album,
        prefix: format!("{arrow} "),
        continuation: String::new(),
        arrow,
        expandable: root_expandable,
        source_context: None,
    });

    #[allow(clippy::too_many_arguments)]
    fn walk<'a>(
        continuation: &str,
        list: &[&'a AlbumNode],
        source_context: Option<&'a AlbumBinding>,
        expanded: &HashSet<i64>,
        collapsed_sources: &HashSet<i64>,
        expandable_targets: Option<&HashSet<i64>>,
        children: &HashMap<Option<i64>, Vec<&'a AlbumNode>>,
        rows: &mut Vec<TreeRow<'a>>,
    ) {
        for (index, album) in list.iter().enumerate() {
            let is_last = index + 1 == list.len();
            let actual_children: Vec<&AlbumNode> =
                children.get(&Some(album.id)).cloned().unwrap_or_default();
            let expandable = !actual_children.is_empty()
                || album.bindings.len() > 1
                || expandable_targets.is_some_and(|targets| targets.contains(&album.id));
            let is_expanded = expanded.contains(&album.id);
            let arrow = row_arrow(expandable, is_expanded);
            let mut prefix = format!(
                "{continuation}{}{} ",
                if is_last { '└' } else { '├' },
                arrow
            );
            if album.primary_binding().is_some_and(|binding| binding.flat) {
                prefix = prefix.replace("├─", "╞═").replace("└─", "╞═");
            }
            let child_continuation = format!("{continuation}{}", if is_last { ' ' } else { '│' });
            rows.push(TreeRow {
                album,
                kind: RowKind::Album,
                prefix,
                continuation: child_continuation.clone(),
                arrow,
                expandable,
                source_context,
            });
            if is_expanded {
                push_contents(
                    album,
                    &actual_children,
                    &child_continuation,
                    source_context,
                    expanded,
                    collapsed_sources,
                    expandable_targets,
                    children,
                    rows,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push_contents<'a>(
        album: &'a AlbumNode,
        actual_children: &[&'a AlbumNode],
        continuation: &str,
        inherited_context: Option<&'a AlbumBinding>,
        expanded: &HashSet<i64>,
        collapsed_sources: &HashSet<i64>,
        expandable_targets: Option<&HashSet<i64>>,
        children: &HashMap<Option<i64>, Vec<&'a AlbumNode>>,
        rows: &mut Vec<TreeRow<'a>>,
    ) {
        if album.bindings.len() > 1 {
            let mut assigned: HashSet<i64> = HashSet::new();
            for (index, binding) in album.bindings.iter().enumerate() {
                let matched: Vec<&AlbumNode> = actual_children
                    .iter()
                    .copied()
                    .filter(|child| {
                        !assigned.contains(&child.id) && binding_matches_child(binding, child)
                    })
                    .collect();
                for child in &matched {
                    assigned.insert(child.id);
                }
                let has_children = !matched.is_empty();
                let source_expanded = has_children && !collapsed_sources.contains(&binding.id);
                let arrow = if !has_children {
                    " "
                } else if source_expanded {
                    "▾"
                } else {
                    "▸"
                };
                let prefix = format!("{continuation}│{arrow} ");
                let source_continuation = format!("{continuation}│");
                rows.push(TreeRow {
                    album,
                    kind: RowKind::Source {
                        binding,
                        ordinal: index + 1,
                    },
                    prefix,
                    continuation: source_continuation.clone(),
                    arrow,
                    expandable: has_children,
                    source_context: Some(binding),
                });
                if source_expanded {
                    walk(
                        &source_continuation,
                        &matched,
                        Some(binding),
                        expanded,
                        collapsed_sources,
                        expandable_targets,
                        children,
                        rows,
                    );
                }
            }
            let remaining: Vec<&AlbumNode> = actual_children
                .iter()
                .copied()
                .filter(|child| !assigned.contains(&child.id))
                .collect();
            if !remaining.is_empty() {
                walk(
                    continuation,
                    &remaining,
                    inherited_context,
                    expanded,
                    collapsed_sources,
                    expandable_targets,
                    children,
                    rows,
                );
            }
        } else if !actual_children.is_empty() {
            walk(
                continuation,
                actual_children,
                inherited_context,
                expanded,
                collapsed_sources,
                expandable_targets,
                children,
                rows,
            );
        }
    }

    if root_expanded {
        push_contents(
            root,
            &root_children,
            "",
            None,
            expanded,
            collapsed_sources,
            expandable_targets,
            &children,
            &mut rows,
        );
    }
    rows
}

fn move_target_albums(albums: &[AlbumNode], moving_id: i64) -> HashSet<i64> {
    let subtree: HashSet<i64> = subtree_ids(moving_id, albums).into_iter().collect();
    albums
        .iter()
        .filter(|album| !subtree.contains(&album.id))
        .map(|album| album.id)
        .collect()
}

fn move_sequence(
    albums: &[AlbumNode],
    root_id: i64,
    expanded: &HashSet<i64>,
    collapsed_sources: &HashSet<i64>,
    moving_id: i64,
    expandable_targets: &HashSet<i64>,
) -> Vec<MoveTarget> {
    let subtree: HashSet<i64> = subtree_ids(moving_id, albums).into_iter().collect();
    let can_add_source = albums
        .iter()
        .find(|album| album.id == moving_id)
        .map(|album| album.is_source_backed())
        .unwrap_or(false);
    let mut out = Vec::new();
    for row in build_rows(
        albums,
        root_id,
        expanded,
        collapsed_sources,
        Some(expandable_targets),
    ) {
        if !row.is_album() {
            continue;
        }
        let id = row.album.id;
        if subtree.contains(&id) {
            continue;
        }
        out.push(MoveTarget::Album(id));
        if can_add_source && expanded.contains(&id) {
            out.push(MoveTarget::AddSource(id));
        }
    }
    out
}

fn selected_index(rows: &[TreeRow<'_>], selected: RowKey) -> usize {
    rows.iter()
        .position(|row| row.key() == selected)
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

fn internal_short_path(path: &Path, layout: &Layout) -> Option<String> {
    let relative = path.strip_prefix(&layout.install_dir).ok()?;
    let separator = std::path::MAIN_SEPARATOR;
    let parts: Vec<String> = relative
        .components()
        .filter_map(|component| component.as_os_str().to_str().map(str::to_string))
        .collect();
    if parts.is_empty() {
        Some(".".to_string())
    } else {
        Some(format!(
            ".{separator}{}",
            parts.join(&separator.to_string())
        ))
    }
}

fn relative_short_path(path: &Path, base: &Path) -> Option<String> {
    let relative = path.strip_prefix(base).ok()?;
    let separator = std::path::MAIN_SEPARATOR;
    let parts: Vec<String> = relative
        .components()
        .filter_map(|component| component.as_os_str().to_str().map(str::to_string))
        .collect();
    if parts.is_empty() {
        Some(format!(".{separator}"))
    } else {
        Some(format!(
            ".{separator}{}",
            parts.join(&separator.to_string())
        ))
    }
}

fn symlink_target(path: &Path) -> Option<PathBuf> {
    let metadata = fs::symlink_metadata(path).ok()?;
    if metadata.file_type().is_symlink() {
        fs::read_link(path).ok()
    } else {
        None
    }
}

fn binding_symlink(binding: &AlbumBinding) -> Option<(PathBuf, PathBuf)> {
    let mut current = PathBuf::from(&binding.real_path);
    if let Some(target) = symlink_target(&current) {
        return Some((current, target));
    }
    for part in binding.rel_path.split('/').filter(|part| !part.is_empty()) {
        current.push(part);
        if let Some(target) = symlink_target(&current) {
            return Some((current, target));
        }
    }
    None
}

fn binding_source_row_path(
    album: &AlbumNode,
    binding: &AlbumBinding,
    root_id: i64,
    layout: &Layout,
) -> String {
    let real = binding_real_path(binding);
    if let Some(target) = symlink_target(&real) {
        return format!("symlink -> {}", tui::display_path(&target));
    }
    let base = if album.id == root_id {
        Some(layout.install_dir.clone())
    } else {
        album.primary_binding().map(binding_real_path)
    };
    let mut text = base
        .as_deref()
        .and_then(|base| relative_short_path(&real, base))
        .unwrap_or_else(|| binding_display_path(binding, layout));
    if binding.source_id == "internal" && !text.ends_with(" (internal)") {
        text.push_str(" (internal)");
    }
    text
}

fn binding_display_path(binding: &AlbumBinding, layout: &Layout) -> String {
    let real = binding_real_path(binding);
    let mut text = if binding.source_id == "internal" {
        internal_short_path(&real, layout).unwrap_or_else(|| tui::display_path(&real))
    } else {
        tui::display_path(&real)
    };
    if binding.source_id == "internal" {
        text.push_str(" (internal)");
    }
    text
}

fn binding_suffix(binding: &AlbumBinding, layout: &Layout) -> String {
    binding_display_path(binding, layout)
}

fn album_real_path(album: &AlbumNode) -> Option<PathBuf> {
    album.primary_binding().map(binding_real_path)
}

fn virtual_names_until(
    albums: &[AlbumNode],
    album: &AlbumNode,
    root_id: i64,
    stop_id: Option<i64>,
) -> Vec<String> {
    let by_id: HashMap<i64, &AlbumNode> = albums.iter().map(|node| (node.id, node)).collect();
    let mut names = Vec::new();
    let mut current = Some(album);
    let mut guard = 0;
    while let Some(node) = current {
        if node.id == root_id || Some(node.id) == stop_id {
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

fn album_path_suffix(
    albums: &[AlbumNode],
    album: &AlbumNode,
    root_id: i64,
    source_context: Option<&AlbumBinding>,
    layout: &Layout,
) -> Option<String> {
    if album.bindings.len() > 1 {
        return None;
    }
    let is_root = album.id == root_id;
    if is_root {
        return None;
    }
    let Some(binding) = album.primary_binding() else {
        return Some("virtual".to_string());
    };
    let real = binding_real_path(binding);
    if let Some(target) = symlink_target(&real) {
        return Some(format!("symlink -> {}", tui::display_path(&target)));
    }
    if let Some(parent) = album
        .parent_id
        .and_then(|id| albums.iter().find(|node| node.id == id))
        && let Some(parent_binding) = parent
            .bindings
            .iter()
            .find(|candidate| candidate.source_id == binding.source_id)
        && let Ok(relative) = real.strip_prefix(binding_real_path(parent_binding))
        && relative.components().count() == 1
    {
        // A normal direct child folder under its parent source already has an
        // obvious path from the tree hierarchy; no need to repeat it.
        return None;
    }
    if let Some(context) = source_context {
        let base = binding_real_path(context);
        if let Ok(relative) = real.strip_prefix(&base) {
            let components: Vec<String> = relative
                .components()
                .filter_map(|component| component.as_os_str().to_str().map(str::to_string))
                .collect();
            let owner_id = albums
                .iter()
                .find(|node| node.bindings.iter().any(|item| item.id == context.id))
                .map(|node| node.id);
            let names = virtual_names_until(albums, album, root_id, owner_id);
            if components.len() == names.len()
                && components
                    .iter()
                    .zip(names.iter())
                    .all(|(left, right)| same_name(left, right))
            {
                return None;
            }
        }
        return Some(binding_suffix(binding, layout));
    }
    if album.parent_id == Some(root_id) {
        return Some(binding_suffix(binding, layout));
    }
    let names = virtual_names_until(albums, album, root_id, None);
    let basename = real
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let parent = album
        .parent_id
        .and_then(|id| albums.iter().find(|node| node.id == id));
    let parent_real = parent.and_then(album_real_path);
    let parent_has_source = parent.map(|node| node.is_source_backed()).unwrap_or(false);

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
    }

    if same_name(basename, &album.path_name)
        && let Some(parent_real) = &parent_real
        && !real.starts_with(parent_real)
        && parent_has_source
        && let Some(parent_of_real) = real.parent()
    {
        return Some(format!("from \"{}\"", tui::display_path(parent_of_real)));
    }
    Some(binding_suffix(binding, layout))
}

fn binding_detail_lines(
    albums: &[AlbumNode],
    album: &AlbumNode,
    binding: &AlbumBinding,
    layout: &Layout,
) -> Vec<String> {
    let mut lines = Vec::new();
    let mut path = format!("path: {}", binding_display_path(binding, layout));
    if binding.flat {
        path.push_str("  flat: on");
    }
    lines.push(path);
    if let Some((link_path, target)) = binding_symlink(binding) {
        lines.push(format!(
            "symlink: {} -> {} (Docker cannot resolve symlinks outside mounted sources)",
            tui::display_path(&link_path),
            tui::display_path(&target)
        ));
    }
    let indexed = binding.effective && binding.include_children;
    lines.push(format!(
        "include children: {}  new child albums: {}",
        if binding.include_children {
            "on"
        } else {
            "off"
        },
        if indexed { "indexed" } else { "skipped" }
    ));
    let subtree: HashSet<i64> = subtree_ids(album.id, albums).into_iter().collect();
    let prefix = if binding.rel_path.is_empty() {
        String::new()
    } else {
        format!("{}/", binding.rel_path)
    };
    let mut explicit_on = Vec::new();
    let mut explicit_off = Vec::new();
    for node in albums {
        if node.id == album.id || !subtree.contains(&node.id) {
            continue;
        }
        let Some(child_binding) = node.bindings.iter().find(|child| {
            child.source_id == binding.source_id
                && (binding.rel_path.is_empty()
                    || child.rel_path == binding.rel_path
                    || child.rel_path.starts_with(&prefix))
        }) else {
            continue;
        };
        match child_binding.mode.as_str() {
            "on" => explicit_on.push(node.path_name.clone()),
            "off" => explicit_off.push(node.path_name.clone()),
            _ => {}
        }
    }
    if binding.include_children {
        let list = if explicit_off.is_empty() {
            "none".to_string()
        } else {
            explicit_off.join(", ")
        };
        lines.push(format!("explicitly off: {list}"));
    } else {
        let list = if explicit_on.is_empty() {
            "none".to_string()
        } else {
            explicit_on.join(", ")
        };
        lines.push(format!("explicitly on: {list}"));
    }
    lines
}

fn key_control(text: &str, key: char) -> (String, String) {
    let plain = text.to_string();
    if let Some((index, ch)) = text
        .char_indices()
        .find(|(_, ch)| ch.eq_ignore_ascii_case(&key))
    {
        let before = &text[..index];
        let after = &text[index + ch.len_utf8()..];
        let styled = format!("{before}{}{after}", tui::cyan_bold(ch.to_string()));
        (plain, styled)
    } else {
        (plain, tui::bold(text))
    }
}

fn key_prefix_control(keys: &str, rest: &str) -> (String, String) {
    (
        format!("{keys}{rest}"),
        format!("{}{rest}", tui::cyan_bold(keys)),
    )
}

fn control_lines(items: &[(String, String)], width: usize) -> Vec<String> {
    let available = width.saturating_sub(2).max(20);
    let mut lines = Vec::new();
    let mut plain_len = 0usize;
    let mut styled = String::new();
    for (plain, item_styled) in items {
        let item_len = plain.chars().count();
        let separator = if plain_len == 0 { 0 } else { 2 };
        if plain_len > 0 && plain_len + separator + item_len > available {
            lines.push(std::mem::take(&mut styled));
            plain_len = 0;
        }
        if plain_len > 0 {
            styled.push_str("  ");
            plain_len += 2;
        }
        styled.push_str(item_styled);
        plain_len += item_len;
    }
    if plain_len > 0 {
        lines.push(styled);
    }
    lines
}

fn library_control_lines(width: usize) -> Vec<String> {
    let items = vec![
        key_prefix_control("↑/↓", " select"),
        key_prefix_control("←/→", " collapse/expand"),
        key_prefix_control("Space", " toggle"),
        key_control("include children", 'c'),
        key_control("flat", 'f'),
        key_control("move", 'm'),
        key_control("add folder", 'a'),
        key_control("new album", 'n'),
        key_control("rename", 'r'),
        key_control("unlink album", 'u'),
        key_control("reset", 's'),
        key_control("quit", 'q'),
    ];
    control_lines(&items, width)
}

fn move_control_lines(width: usize) -> Vec<String> {
    let items = vec![
        key_prefix_control("↑/↓", " target"),
        key_prefix_control("←/→", " collapse/expand"),
        key_prefix_control("Enter", " confirm"),
        key_prefix_control("Esc", " cancel"),
    ];
    control_lines(&items, width)
}

fn render_tui(store: &Store, state: &TuiState) -> Result<()> {
    let albums = store.albums()?;
    let layout = &store.layout;
    let moving_mode = state.moving.as_ref();
    let moving_album =
        moving_mode.and_then(|mode| albums.iter().find(|album| album.id == mode.album_id));
    let moving_can_add_source = moving_album
        .map(|album| album.is_source_backed())
        .unwrap_or(false);
    let expandable_targets = if moving_mode.is_some() && moving_can_add_source {
        moving_album.map(|album| move_target_albums(&albums, album.id))
    } else {
        None
    };
    let rows = build_rows(
        &albums,
        store.root_id,
        &state.expanded,
        &state.collapsed_sources,
        expandable_targets.as_ref(),
    );
    let selected = selected_index(&rows, state.selected);
    let target_album_id = moving_mode.map(|mode| mode.target.album_id());

    struct RowView {
        left: String,
        suffix: Option<String>,
    }
    let mut views: Vec<RowView> = Vec::with_capacity(rows.len());
    for row in &rows {
        let album = row.album;
        let suffix = match row.kind {
            RowKind::Album => {
                album_path_suffix(&albums, album, store.root_id, row.source_context, layout)
            }
            RowKind::Source { binding, .. } => Some(binding_source_row_path(
                album,
                binding,
                store.root_id,
                layout,
            )),
        };
        let left = match row.kind {
            RowKind::Album => {
                let is_moving = moving_mode.is_some_and(|mode| mode.album_id == album.id);
                let mark = if is_moving {
                    "↕"
                } else if album.effective {
                    "■"
                } else {
                    "□"
                };
                if album.id == store.root_id {
                    if album.bindings.len() == 1 {
                        format!(" {} {} {}", mark, row.arrow, album.path_name)
                    } else {
                        format!("   {} {}", row.arrow, album.path_name)
                    }
                } else {
                    format!(" {} {}{}", mark, row.prefix, album.path_name)
                }
            }
            RowKind::Source { binding, ordinal } => {
                let mark = if binding.effective { "■" } else { "□" };
                format!(" {} {}source {ordinal}", mark, row.prefix)
            }
        };
        views.push(RowView { left, suffix });
    }
    let max_left = views
        .iter()
        .map(|view| view.left.chars().count())
        .max()
        .unwrap_or(0);

    let term_width = tui::terminal_width();
    let mut out = String::new();
    out.push_str("\x1b[2J\x1b[H");
    out.push_str(&format!(
        "{}  {}\r\n\r\n",
        tui::bold("Wepics Library Setup"),
        tui::dim(env!("CARGO_PKG_VERSION"))
    ));

    for (index, (row, view)) in rows.iter().zip(views.iter()).enumerate() {
        let album = row.album;
        let is_target_album = target_album_id == Some(album.id);
        let is_moving = moving_mode.is_some_and(|mode| mode.album_id == album.id);
        let pad = " ".repeat(max_left.saturating_sub(view.left.chars().count()) + 2);
        let full_plain = match &view.suffix {
            Some(suffix) => format!("{}{pad}{suffix}", view.left),
            None => view.left.clone(),
        };
        let selected_plain = {
            let target = term_width.saturating_sub(1);
            let count = full_plain.chars().count();
            if count < target {
                format!("{full_plain}{}", " ".repeat(target - count))
            } else {
                full_plain.clone()
            }
        };

        match row.kind {
            RowKind::Album if album.id == store.root_id => {
                if is_target_album && moving_mode.is_some() {
                    out.push_str(&format!("{}\r\n", tui::gold_bold(full_plain)));
                } else if index == selected && moving_mode.is_none() {
                    out.push_str(&format!("{}\r\n", tui::highlight(&selected_plain)));
                } else {
                    out.push_str(&format!("{full_plain}\r\n"));
                }
            }
            RowKind::Album => {
                if moving_mode.is_some() {
                    if is_target_album {
                        out.push_str(&format!("{}\r\n", tui::gold_bold(full_plain)));
                    } else if is_moving {
                        let mark = tui::cyan("↕");
                        let rest = format!(" {}{}", row.prefix, tui::bold(&album.path_name));
                        let suffix_part = view
                            .suffix
                            .as_deref()
                            .map(|suffix| format!("{pad}{}", tui::dim(suffix)))
                            .unwrap_or_default();
                        out.push_str(&format!(" {mark}{rest}{suffix_part}\r\n"));
                    } else {
                        let mark = if album.effective {
                            tui::green("■")
                        } else {
                            tui::dim("□")
                        };
                        out.push_str(&format!(
                            " {} {}{}{}{}\r\n",
                            mark,
                            row.prefix,
                            if album.effective {
                                tui::bold(&album.path_name)
                            } else {
                                tui::dim(&album.path_name)
                            },
                            pad,
                            view.suffix.as_deref().map(tui::dim).unwrap_or_default()
                        ));
                    }
                } else if index == selected {
                    out.push_str(&format!("{}\r\n", tui::highlight(&selected_plain)));
                } else {
                    let mark = if album.effective {
                        tui::green("■")
                    } else {
                        tui::dim("□")
                    };
                    out.push_str(&format!(
                        " {} {}{}{}{}\r\n",
                        mark,
                        row.prefix,
                        if album.effective {
                            tui::bold(&album.path_name)
                        } else {
                            tui::dim(&album.path_name)
                        },
                        pad,
                        view.suffix.as_deref().map(tui::dim).unwrap_or_default()
                    ));
                }
            }
            RowKind::Source { binding, ordinal } => {
                if index == selected && moving_mode.is_none() {
                    out.push_str(&format!("{}\r\n", tui::highlight(&selected_plain)));
                } else {
                    let mark = if binding.effective {
                        tui::green("■")
                    } else {
                        tui::dim("□")
                    };
                    let label = format!("source {ordinal}");
                    out.push_str(&format!(
                        " {} {}{}{}{}\r\n",
                        mark,
                        row.prefix,
                        if binding.effective {
                            tui::bold(label)
                        } else {
                            tui::dim(label)
                        },
                        pad,
                        view.suffix.as_deref().map(tui::dim).unwrap_or_default()
                    ));
                }
            }
        }

        if let Some(mode) = moving_mode
            && moving_can_add_source
            && row.is_album()
            && state.expanded.contains(&album.id)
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
        for line in move_control_lines(term_width) {
            out.push_str(&format!("  {line}\r\n"));
        }
    } else {
        for line in library_control_lines(term_width) {
            out.push_str(&format!("  {line}\r\n"));
        }
        if let Some(row) = rows.get(selected) {
            let album = row.album;
            let detail_lines: Vec<String> = match row.kind {
                RowKind::Source { binding, .. } => {
                    binding_detail_lines(&albums, album, binding, layout)
                }
                RowKind::Album => {
                    if let Some(binding) = album.primary_binding() {
                        if album.bindings.len() > 1 {
                            vec![format!(
                                "{} sources — select a source row for source options",
                                album.bindings.len()
                            )]
                        } else {
                            binding_detail_lines(&albums, album, binding, layout)
                        }
                    } else if album.id == store.root_id {
                        vec!["virtual library root".to_string()]
                    } else {
                        vec!["virtual album".to_string()]
                    }
                }
            };
            for line in detail_lines {
                out.push_str(&format!("  {}\r\n", tui::dim(line)));
            }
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

/// Opens the full-screen library editor. Standard Pictures/Videos/Music folders
/// are never added automatically. Returns whether anything was changed.
pub fn run_editor(cfg: &mut LauncherConfig) -> Result<bool> {
    if !ui::interactive() {
        bail!("`wepics library` is interactive; run it from a terminal");
    }
    let config_changed = cfg.storage.media != MediaLocation::Library;
    if config_changed {
        cfg.storage.media = MediaLocation::Library;
        let layout = Layout::new(cfg);
        let _ = cfg.save_to(&layout.config_path);
    }
    let mut store = Store::open(cfg)?;

    let snapshot = match store.snapshot() {
        Ok(path) => Some(path),
        Err(err) => {
            ui::warn(format!("could not snapshot the library: {err:#}"));
            None
        }
    };
    let result = tui_loop(&mut store, snapshot.as_deref());
    if let Some(path) = snapshot {
        let _ = fs::remove_file(path);
    }
    let layout = Layout::new(cfg);
    if layout.compose_file.is_file()
        && let Err(err) = crate::engine::write_compose(cfg, &layout)
    {
        ui::warn(format!("could not refresh compose.yaml: {err:#}"));
    }
    result.map(|changed| changed || config_changed)
}

/// Entry point for `wepics library`.
pub fn run(cfg: &mut LauncherConfig) -> Result<()> {
    let changed = run_editor(cfg)?;
    if changed {
        println!("Restart the server to apply library changes.");
    }
    Ok(())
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

fn prompt_confirm(raw: &RawTerminal, label: &str, default: bool) -> Result<Option<bool>> {
    print!("\x1b[?1049l\x1b[?25h");
    io::stdout().flush()?;
    raw.suspend();
    let answer = tui::confirm(label, default);
    raw.resume();
    print!("\x1b[?1049h\x1b[?25l");
    io::stdout().flush()?;
    match answer {
        Ok(value) => Ok(Some(value)),
        Err(err) if tui::is_cancelled(&err) => Ok(None),
        Err(err) => Err(err),
    }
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

fn tui_loop(store: &mut Store, snapshot: Option<&Path>) -> Result<bool> {
    let mut state = TuiState {
        selected: RowKey::Album(store.root_id()),
        expanded: HashSet::new(),
        collapsed_sources: HashSet::new(),
        message: String::new(),
        moving: None,
        dirty: false,
    };
    state.expanded.insert(store.root_id());
    let raw = RawTerminal::enter()?;
    print!("\x1b[?1049h\x1b[?25l");
    io::stdout().flush()?;
    let result = (|| -> Result<bool> {
        loop {
            let albums = store.albums()?;
            let moving_mode = state.moving.as_ref();
            let moving_album =
                moving_mode.and_then(|mode| albums.iter().find(|album| album.id == mode.album_id));
            let moving_can_add_source = moving_album
                .map(|album| album.is_source_backed())
                .unwrap_or(false);
            let expandable_targets = if moving_mode.is_some() && moving_can_add_source {
                moving_album.map(|album| move_target_albums(&albums, album.id))
            } else {
                None
            };
            let rows = build_rows(
                &albums,
                store.root_id(),
                &state.expanded,
                &state.collapsed_sources,
                expandable_targets.as_ref(),
            );
            let selected = selected_index(&rows, state.selected);
            if let Some(row) = rows.get(selected) {
                state.selected = row.key();
            } else {
                state.selected = RowKey::Album(store.root_id());
            }
            render_tui(store, &state)?;
            let Some(key) = read_key() else {
                break;
            };

            if let Some(mut mode) = state.moving.take() {
                let moving_can_add = albums
                    .iter()
                    .find(|album| album.id == mode.album_id)
                    .map(|album| album.is_source_backed())
                    .unwrap_or(false);
                let expandable_targets = if moving_can_add {
                    move_target_albums(&albums, mode.album_id)
                } else {
                    HashSet::new()
                };
                let sequence = move_sequence(
                    &albums,
                    store.root_id(),
                    &state.expanded,
                    &state.collapsed_sources,
                    mode.album_id,
                    &expandable_targets,
                );
                if sequence.is_empty() {
                    state.moving = Some(mode);
                    continue;
                }
                let mut index = sequence
                    .iter()
                    .position(|target| *target == mode.target)
                    .unwrap_or_else(|| {
                        if let MoveTarget::AddSource(id) = mode.target
                            && let Some(position) = sequence
                                .iter()
                                .position(|target| *target == MoveTarget::Album(id))
                        {
                            return position;
                        }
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
                mode.target = sequence[index];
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
                        let album_id = mode.target.album_id();
                        state.expanded.remove(&album_id);
                        if let MoveTarget::AddSource(_) = mode.target {
                            mode.target = MoveTarget::Album(album_id);
                        }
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
                            if let MoveTarget::AddSource(_) = mode.target {
                                mode.target = MoveTarget::Album(album_id);
                            }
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
                                        state.selected = RowKey::Album(mode.album_id);
                                        state.dirty = true;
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
                                        state.selected = RowKey::Album(target_id);
                                        state.dirty = true;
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
                Key::CtrlC | Key::Char('q') => {
                    if !state.dirty {
                        break;
                    }
                    match prompt_confirm(&raw, "Save changes to the library?", true) {
                        Ok(Some(true)) => break,
                        Ok(Some(false)) => {
                            if let Some(path) = snapshot {
                                match store.restore_snapshot(path) {
                                    Ok(()) => {
                                        state.dirty = false;
                                        state.message = "Changes discarded".to_string();
                                        break;
                                    }
                                    Err(err) => state.message = format!("error: {err:#}"),
                                }
                            } else {
                                state.message =
                                    "error: no snapshot available to discard changes".to_string();
                            }
                        }
                        Ok(None) => {}
                        Err(err) => state.message = format!("error: {err:#}"),
                    }
                }
                Key::Up => {
                    if selected > 0 {
                        state.selected = rows[selected - 1].key();
                    }
                    state.message.clear();
                }
                Key::Down => {
                    if selected + 1 < rows.len() {
                        state.selected = rows[selected + 1].key();
                    }
                    state.message.clear();
                }
                Key::Right => {
                    if let Some(row) = rows.get(selected).cloned() {
                        match row.kind {
                            RowKind::Source { binding, .. } => {
                                if row.expandable {
                                    state.collapsed_sources.remove(&binding.id);
                                }
                            }
                            RowKind::Album => {
                                if row.expandable {
                                    state.expanded.insert(row.album.id);
                                }
                            }
                        }
                    }
                    state.message.clear();
                }
                Key::Left => {
                    if let Some(row) = rows.get(selected).cloned() {
                        match row.kind {
                            RowKind::Source { binding, .. } => {
                                if row.expandable && !state.collapsed_sources.contains(&binding.id)
                                {
                                    state.collapsed_sources.insert(binding.id);
                                } else {
                                    state.selected = RowKey::Album(row.album.id);
                                }
                            }
                            RowKind::Album => {
                                if state.expanded.contains(&row.album.id) {
                                    state.expanded.remove(&row.album.id);
                                } else if let Some(parent_id) = row.album.parent_id {
                                    state.selected = RowKey::Album(parent_id);
                                }
                            }
                        }
                    }
                    state.message.clear();
                }
                Key::Space => {
                    if let Some(row) = rows.get(selected).cloned() {
                        let selected_key = row.key();
                        match row.kind {
                            RowKind::Source { binding, ordinal } => {
                                match store.toggle_binding(binding.id) {
                                    Ok(()) => {
                                        state.selected = selected_key;
                                        state.dirty = true;
                                        state.message = format!(
                                            "Toggled source {ordinal} of {}",
                                            row.album.path_name
                                        );
                                    }
                                    Err(err) => state.message = format!("error: {err:#}"),
                                }
                            }
                            RowKind::Album => match store.toggle(row.album.id) {
                                Ok(()) => {
                                    state.selected = selected_key;
                                    state.dirty = true;
                                    state.message = format!("Toggled {}", row.album.path_name);
                                }
                                Err(err) => state.message = format!("error: {err:#}"),
                            },
                        }
                    }
                }
                Key::Char('c') => {
                    if let Some(row) = rows.get(selected).cloned() {
                        let binding_id = match row.kind {
                            RowKind::Source { binding, .. } => Some(binding.id),
                            RowKind::Album => row.album.primary_binding().map(|binding| binding.id),
                        };
                        match binding_id {
                            Some(binding_id) => match store.toggle_include_children(binding_id) {
                                Ok(value) => {
                                    state.selected = row.key();
                                    state.dirty = true;
                                    state.message = format!(
                                        "Include children {} for {}",
                                        if value { "enabled" } else { "disabled" },
                                        row.album.path_name
                                    );
                                }
                                Err(err) => state.message = format!("error: {err:#}"),
                            },
                            None => {
                                state.message =
                                    "Virtual albums have no source folder for children".to_string();
                            }
                        }
                    }
                }
                Key::Char('f') => {
                    if let Some(row) = rows.get(selected).cloned() {
                        let binding_id = match row.kind {
                            RowKind::Source { binding, .. } => Some(binding.id),
                            RowKind::Album => row.album.primary_binding().map(|binding| binding.id),
                        };
                        match binding_id {
                            Some(binding_id) => match store.toggle_flat(binding_id) {
                                Ok(flat) => {
                                    state.selected = row.key();
                                    state.dirty = true;
                                    state.message = format!(
                                        "{} flat folder for {}",
                                        if flat { "Enabled" } else { "Disabled" },
                                        row.album.path_name
                                    );
                                }
                                Err(err) => state.message = format!("error: {err:#}"),
                            },
                            None => {
                                state.message =
                                    "Virtual albums have no source folder to flatten".to_string();
                            }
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
                                state.selected = RowKey::Album(new_id);
                                state.dirty = true;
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
                                state.selected = RowKey::Album(new_id);
                                state.dirty = true;
                                state.message = format!("Added media source {}", path.trim());
                            }
                            Err(err) => state.message = format!("error: {err:#}"),
                        }
                    }
                }
                Key::Char('s') => {
                    let Some(path) = snapshot else {
                        state.message = "error: no snapshot available to reset".to_string();
                        continue;
                    };
                    match store.restore_snapshot(path) {
                        Ok(()) => {
                            state.dirty = false;
                            state.selected = RowKey::Album(store.root_id());
                            state.expanded.clear();
                            state.expanded.insert(store.root_id());
                            state.collapsed_sources.clear();
                            state.moving = None;
                            state.message = "Reset to the saved library state".to_string();
                        }
                        Err(err) => state.message = format!("error: {err:#}"),
                    }
                }
                Key::Char('r') => {
                    let Some(row) = rows.get(selected).cloned() else {
                        continue;
                    };
                    if !row.is_album() {
                        state.message = "Select an album to rename".to_string();
                        continue;
                    }
                    let name = prompt_line(&raw, "Rename album", &row.album.path_name)?;
                    if !name.trim().is_empty() && name.trim() != row.album.path_name {
                        match store.rename_album(row.album.id, &name) {
                            Ok(new_name) => {
                                state.selected = row.key();
                                state.dirty = true;
                                state.message = format!("Renamed album to {new_name}");
                            }
                            Err(err) => state.message = format!("error: {err:#}"),
                        }
                    }
                }
                Key::Char('u') => {
                    let Some(row) = rows.get(selected).cloned() else {
                        continue;
                    };
                    let binding_id = match row.kind {
                        RowKind::Source { binding, .. } => Some(binding.id),
                        RowKind::Album => None,
                    };
                    if row.is_album() && row.album.id == store.root_id() {
                        state.message =
                            "Select a source row to unlink it from the root".to_string();
                        continue;
                    }
                    let is_source = binding_id.is_some() || row.album.is_source_backed();
                    let label = if is_source {
                        format!(
                            "Unlink source from \"{}\"? Rows and relations stay soft-deleted; files are untouched.",
                            row.album.path_name
                        )
                    } else {
                        format!(
                            "Unlink virtual folder \"{}\"? Its albums move to the parent; files stay untouched.",
                            row.album.path_name
                        )
                    };
                    if let Some(true) = prompt_confirm(&raw, &label, true)? {
                        let parent_id = row.album.parent_id.unwrap_or(store.root_id());
                        let name = row.album.path_name.clone();
                        match store.unlink_album(row.album.id, binding_id) {
                            Ok(()) => {
                                state.selected = RowKey::Album(parent_id);
                                state.dirty = true;
                                state.message = format!("Unlinked {name}");
                            }
                            Err(err) => state.message = format!("error: {err:#}"),
                        }
                    }
                }
                Key::Char('m') => {
                    let Some(row) = rows.get(selected).cloned() else {
                        continue;
                    };
                    if !row.is_album() {
                        state.message = "Select an album to move".to_string();
                        continue;
                    }
                    let album = row.album;
                    match start_move(store, &albums, album.id) {
                        Some(mode) => {
                            state.selected = RowKey::Album(album.id);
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
        Ok(state.dirty)
    })();
    print!("\x1b[?25h\x1b[?1049l");
    let _ = io::stdout().flush();
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_albums_are_bound_to_internal_source_on_open() {
        let dir = tempfile::tempdir().unwrap();
        let media = dir.path().join("Wepics");
        fs::create_dir_all(media.join("Trips").join("Day1")).unwrap();
        let mut cfg = LauncherConfig::default();
        cfg.native.install_dir = dir.path().to_path_buf();
        cfg.storage.database = crate::config::DatabaseLocation::Internal;
        cfg.native.media = media.clone();
        let root_id = {
            let store = Store::open(&cfg).unwrap();
            let root = store.root_id();
            store
                .block(async {
                    sqlx::query(
                        "INSERT INTO albums (path_name, hash, sort_name, parent_id, path) \
                         VALUES ('Trips', 'legacy-trips', 'trips', ?1, 'Trips')",
                    )
                    .bind(root)
                    .execute(&store.pool)
                    .await?;
                    Ok::<_, sqlx::Error>(())
                })
                .unwrap();
            root
        };
        let store = Store::open(&cfg).unwrap();
        let albums = store.albums().unwrap();
        let trips = albums
            .iter()
            .find(|album| album.path_name == "Trips")
            .unwrap();
        let binding = trips
            .bindings
            .iter()
            .find(|binding| binding.source_id == "internal")
            .expect("legacy album should be bound to the internal source");
        assert_eq!(binding.rel_path, "Trips");
        assert_ne!(
            album_path_suffix(&albums, trips, root_id, None, &store.layout).as_deref(),
            Some("virtual")
        );
    }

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
    fn snapshot_restore_include_children_rename_and_delete() {
        let dir = tempfile::tempdir().unwrap();
        let pictures = dir.path().join("Pictures");
        fs::create_dir_all(pictures.join("Alpha")).unwrap();
        fs::create_dir_all(pictures.join("Beta")).unwrap();
        let mut cfg = LauncherConfig::default();
        cfg.native.install_dir = dir.path().to_path_buf();
        cfg.native.media = dir.path().join("media");
        let mut store = Store::open(&cfg).unwrap();
        let root = store.root_id();
        let pictures_album = store.add_source(root, &pictures).unwrap();
        let albums = store.albums().unwrap();
        let pictures_node = albums.iter().find(|a| a.id == pictures_album).unwrap();
        let binding_id = pictures_node.bindings[0].id;
        let alpha_id = albums.iter().find(|a| a.path_name == "Alpha").unwrap().id;
        let beta_id = albums.iter().find(|a| a.path_name == "Beta").unwrap().id;
        let snapshot = store.snapshot().unwrap();

        store
            .block(async {
                sqlx::query("UPDATE album_sources SET mode = 'off' WHERE album_id = ?1")
                    .bind(alpha_id)
                    .execute(&store.pool)
                    .await?;
                sqlx::query("UPDATE album_sources SET mode = 'on' WHERE album_id = ?1")
                    .bind(beta_id)
                    .execute(&store.pool)
                    .await?;
                Ok::<_, sqlx::Error>(())
            })
            .unwrap();
        assert!(!store.toggle_include_children(binding_id).unwrap());
        let albums = store.albums().unwrap();
        let alpha = albums.iter().find(|a| a.id == alpha_id).unwrap();
        let beta = albums.iter().find(|a| a.id == beta_id).unwrap();
        assert_eq!(alpha.bindings[0].mode, "inherit");
        assert_eq!(beta.bindings[0].mode, "on");
        assert!(store.toggle_include_children(binding_id).unwrap());
        let albums = store.albums().unwrap();
        let beta = albums.iter().find(|a| a.id == beta_id).unwrap();
        assert_eq!(beta.bindings[0].mode, "inherit");

        let renamed = store.rename_album(alpha_id, "Alpha renamed").unwrap();
        assert_eq!(renamed, "Alpha renamed");
        let virtual_album = store.create_album(root, "Virtual").unwrap();
        store.create_album(root, "Temp").unwrap();
        store.unlink_album(virtual_album, None).unwrap();
        let albums = store.albums().unwrap();
        assert!(albums.iter().all(|a| a.id != virtual_album));
        assert!(albums.iter().any(|a| a.path_name == "Temp"));

        store.restore_snapshot(&snapshot).unwrap();
        let _ = fs::remove_file(&snapshot);
        let albums = store.albums().unwrap();
        assert!(!albums.iter().any(|a| a.path_name == "Temp"));
        assert!(albums.iter().any(|a| a.path_name == "Alpha"));
        assert!(!albums.iter().any(|a| a.path_name == "Alpha renamed"));
    }

    #[test]
    fn root_internal_source_and_child_grouping_under_sources() {
        let dir = tempfile::tempdir().unwrap();
        let pictures = dir.path().join("Pictures");
        fs::create_dir_all(pictures.join("Export")).unwrap();
        fs::create_dir_all(pictures.join("Wepics")).unwrap();
        let mut cfg = LauncherConfig::default();
        cfg.native.install_dir = dir.path().to_path_buf();
        cfg.native.media = dir.path().join("media");
        let mut store = Store::open(&cfg).unwrap();
        let root = store.root_id();
        let pictures_album = store.add_source(root, &pictures).unwrap();
        let albums = store.albums().unwrap();
        let root_album = albums.iter().find(|album| album.id == root).unwrap();
        assert_eq!(root_album.bindings.len(), 1);
        assert_eq!(root_album.bindings[0].source_id, "internal");
        let layout = Layout::new(&cfg);
        let expected_internal = format!(".{sep}media (internal)", sep = std::path::MAIN_SEPARATOR);
        assert_eq!(
            album_path_suffix(&albums, root_album, root, None, &layout),
            None
        );
        store
            .attach_additional_source(pictures_album, root)
            .unwrap();
        let albums = store.albums().unwrap();
        let root_album = albums.iter().find(|album| album.id == root).unwrap();
        assert_eq!(root_album.bindings.len(), 2);
        assert_eq!(root_album.bindings[0].source_id, "internal");
        assert_eq!(root_album.bindings[1].source_id, "pictures");

        let mut expanded = HashSet::new();
        expanded.insert(root);
        let collapsed = HashSet::new();
        let rows = build_rows(&albums, root, &expanded, &collapsed, None);
        let sources: Vec<_> = rows
            .iter()
            .filter(|row| matches!(row.kind, RowKind::Source { .. }))
            .collect();
        assert_eq!(sources.len(), 2);
        assert!(sources[0].prefix.starts_with("│  "));
        assert!(sources[1].prefix.starts_with("│▾ "));
        let internal_suffix = match sources[0].kind {
            RowKind::Source { binding, .. } => binding_suffix(binding, &layout),
            RowKind::Album => unreachable!(),
        };
        assert_eq!(internal_suffix, expected_internal);
        let pictures_suffix = match sources[1].kind {
            RowKind::Source { binding, .. } => binding_suffix(binding, &layout),
            RowKind::Album => unreachable!(),
        };
        assert!(pictures_suffix.ends_with("Pictures"), "{pictures_suffix}");
        let export = rows
            .iter()
            .find(|row| row.is_album() && row.album.path_name == "Export")
            .unwrap();
        assert!(export.source_context.is_some());
        assert_eq!(
            album_path_suffix(&albums, export.album, root, export.source_context, &layout),
            None
        );
        assert!(export.prefix.starts_with("│├") || export.prefix.starts_with("│└"));
    }

    #[test]
    fn source_bindings_toggle_individually_and_flat_removes_nested_albums() {
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("Pictures");
        let second = dir.path().join("Videos");
        fs::create_dir_all(first.join("Trips/Day1")).unwrap();
        fs::create_dir_all(second.join("Clips")).unwrap();
        let mut cfg = LauncherConfig::default();
        cfg.native.install_dir = dir.path().to_path_buf();
        cfg.native.media = dir.path().join("media");
        let mut store = Store::open(&cfg).unwrap();
        let root = store.root_id();
        let pictures = store.add_source(root, &first).unwrap();
        let videos = store.add_source(root, &second).unwrap();

        let albums = store.albums().unwrap();
        let pictures_binding = albums
            .iter()
            .find(|album| album.id == pictures)
            .unwrap()
            .bindings[0]
            .id;
        let flat = store.toggle_flat(pictures_binding).unwrap();
        assert!(flat);
        let albums = store.albums().unwrap();
        assert!(!albums.iter().any(|album| album.path_name == "Trips"));
        let pictures_album = albums.iter().find(|album| album.id == pictures).unwrap();
        assert!(pictures_album.bindings[0].flat);
        assert!(first.join("Trips/Day1").is_dir());

        store.attach_additional_source(pictures, root).unwrap();
        store.attach_additional_source(videos, root).unwrap();
        let albums = store.albums().unwrap();
        let root_album = albums.iter().find(|album| album.id == root).unwrap();
        assert_eq!(root_album.bindings.len(), 3);
        assert!(
            root_album
                .bindings
                .iter()
                .any(|binding| binding.source_id == "internal")
        );
        let video_binding = root_album
            .bindings
            .iter()
            .find(|binding| binding.source_id == "videos")
            .unwrap()
            .id;
        store.toggle_binding(video_binding).unwrap();
        let albums = store.albums().unwrap();
        let root_album = albums.iter().find(|album| album.id == root).unwrap();
        let video_binding = root_album
            .bindings
            .iter()
            .find(|binding| binding.id == video_binding)
            .unwrap();
        assert!(!video_binding.effective);
        assert!(
            root_album
                .bindings
                .iter()
                .any(|binding| binding.id != video_binding.id && binding.effective)
        );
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
        let virtual_targets = move_target_albums(&albums, virtual_album);
        let collapsed_sources = HashSet::new();
        let sequence = move_sequence(
            &albums,
            root,
            &expanded,
            &collapsed_sources,
            virtual_album,
            &virtual_targets,
        );
        assert!(sequence.contains(&MoveTarget::Album(root)));
        assert!(!sequence.contains(&MoveTarget::AddSource(root)));
        assert!(!sequence.contains(&MoveTarget::Album(trips)));
        expanded.insert(pictures);
        let sequence = move_sequence(
            &albums,
            root,
            &expanded,
            &collapsed_sources,
            virtual_album,
            &virtual_targets,
        );
        assert!(sequence.contains(&MoveTarget::Album(trips)));
        let picture_targets = move_target_albums(&albums, pictures);
        let sequence = move_sequence(
            &albums,
            root,
            &expanded,
            &collapsed_sources,
            pictures,
            &picture_targets,
        );
        assert!(sequence.contains(&MoveTarget::AddSource(root)));
        assert!(!sequence.contains(&MoveTarget::AddSource(virtual_album)));
        assert!(!sequence.contains(&MoveTarget::Album(trips)));
        expanded.insert(virtual_album);
        let sequence = move_sequence(
            &albums,
            root,
            &expanded,
            &collapsed_sources,
            pictures,
            &picture_targets,
        );
        assert!(sequence.contains(&MoveTarget::AddSource(virtual_album)));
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
        assert_eq!(root_album.bindings.len(), 2);
        assert!(
            root_album
                .bindings
                .iter()
                .any(|binding| binding.rel_path == "Trips")
        );
        let day_album = albums
            .iter()
            .find(|album| album.path_name == "Day1")
            .unwrap();
        assert_eq!(day_album.parent_id, Some(root));
        assert!(day.is_dir());
        assert!(albums.iter().any(|album| album.id == source_album));
    }

    #[test]
    fn unlink_source_is_soft_and_readding_the_folder_revives_it() {
        let dir = tempfile::tempdir().unwrap();
        let pictures = dir.path().join("Pictures");
        fs::create_dir_all(pictures.join("Sub")).unwrap();
        fs::write(pictures.join("photo.jpg"), b"image").unwrap();
        let mut cfg = LauncherConfig::default();
        cfg.native.install_dir = dir.path().to_path_buf();
        cfg.native.media = dir.path().join("media");
        let mut store = Store::open(&cfg).unwrap();
        let root = store.root_id();
        let pictures_album = store.add_source(root, &pictures).unwrap();
        store.unlink_album(pictures_album, None).unwrap();
        let albums = store.albums().unwrap();
        assert!(albums.iter().all(|album| album.id != pictures_album));
        let deleted: Option<String> = store
            .block(async {
                sqlx::query_scalar("SELECT deleted_at FROM albums WHERE id = ?1")
                    .bind(pictures_album)
                    .fetch_one(&store.pool)
                    .await
            })
            .unwrap();
        assert!(deleted.is_some());
        let source_deleted: Option<String> = store
            .block(async {
                sqlx::query_scalar("SELECT deleted_at FROM media_sources WHERE id = 'pictures'")
                    .fetch_one(&store.pool)
                    .await
            })
            .unwrap();
        assert!(source_deleted.is_some());
        let revived = store.add_source(root, &pictures).unwrap();
        assert_eq!(revived, pictures_album);
        let albums = store.albums().unwrap();
        assert!(albums.iter().any(|album| album.id == pictures_album));
        assert!(pictures.join("photo.jpg").is_file());
    }

    #[test]
    fn unlink_virtual_folder_moves_children_to_parent_and_keeps_files() {
        let dir = tempfile::tempdir().unwrap();
        let pictures = dir.path().join("Pictures");
        fs::create_dir_all(&pictures).unwrap();
        fs::write(pictures.join("photo.jpg"), b"image").unwrap();
        let mut cfg = LauncherConfig::default();
        cfg.native.install_dir = dir.path().to_path_buf();
        cfg.native.media = dir.path().join("media");
        let mut store = Store::open(&cfg).unwrap();
        let root = store.root_id();
        let pictures_album = store.add_source(root, &pictures).unwrap();
        let parent = store.create_album(root, "Collection").unwrap();
        store.move_album(pictures_album, parent).unwrap();
        store.unlink_album(parent, None).unwrap();
        let albums = store.albums().unwrap();
        assert!(albums.iter().all(|album| album.id != parent));
        let moved = albums
            .iter()
            .find(|album| album.id == pictures_album)
            .unwrap();
        assert_eq!(moved.parent_id, Some(root));
        assert!(pictures.join("photo.jpg").is_file());
    }

    #[test]
    fn nested_album_source_paths_are_relative_to_the_album_folder() {
        let dir = tempfile::tempdir().unwrap();
        let export_real = dir.path().join("Pictures").join("Export");
        fs::create_dir_all(export_real.join("ico3")).unwrap();
        let mut cfg = LauncherConfig::default();
        cfg.native.install_dir = dir.path().to_path_buf();
        cfg.native.media = dir.path().join("media");
        let layout = Layout::new(&cfg);
        let export = export_real.to_string_lossy().to_string();
        let album = AlbumNode {
            id: 2,
            parent_id: Some(1),
            path_name: "Export".to_string(),
            path: "Pictures/Export".to_string(),
            sort_name: String::new(),
            bindings: vec![
                AlbumBinding {
                    id: 10,
                    source_id: "pictures".to_string(),
                    real_path: export.clone(),
                    rel_path: "Export".to_string(),
                    mode: "on".to_string(),
                    include_children: true,
                    flat: false,
                    effective: true,
                },
                AlbumBinding {
                    id: 11,
                    source_id: "pictures".to_string(),
                    real_path: export,
                    rel_path: "Export/ico3".to_string(),
                    mode: "on".to_string(),
                    include_children: true,
                    flat: false,
                    effective: true,
                },
            ],
            effective: true,
        };
        let separator = std::path::MAIN_SEPARATOR;
        let first = binding_source_row_path(&album, &album.bindings[0], 1, &layout);
        let second = binding_source_row_path(&album, &album.bindings[1], 1, &layout);
        assert_eq!(first, format!(".{separator}"));
        assert_eq!(second, format!(".{separator}ico3"));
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
