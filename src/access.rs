//! Effective album access and the list of albums a viewer may see.

use std::collections::{HashMap, HashSet};

use sqlx::{QueryBuilder, Sqlite, SqlitePool};

use crate::auth::Viewer;
use crate::error::AppError;
use crate::models::AlbumAccess;

#[derive(Debug, Clone, sqlx::FromRow)]
struct AlbumRow {
    id: i64,
    parent_id: Option<i64>,
    access: AlbumAccess,
    hidden: bool,
}

/// Resolves the access level that applies to one album for this viewer.
pub async fn effective_access(
    pool: &SqlitePool,
    viewer: &Viewer,
    album_id: i64,
) -> Result<AlbumAccess, AppError> {
    if viewer.is_admin() {
        return Ok(AlbumAccess::Public);
    }

    let chain = sqlx::query_as::<_, (i64, AlbumAccess, i64)>(
        "WITH RECURSIVE chain(id, parent_id, access, depth) AS ( \
             SELECT id, parent_id, access, 0 FROM albums WHERE id = ?1 AND deleted_at IS NULL \
             UNION ALL \
             SELECT albums.id, albums.parent_id, albums.access, chain.depth + 1 \
             FROM albums JOIN chain ON albums.id = chain.parent_id \
         ) SELECT id, access, depth FROM chain ORDER BY depth",
    )
    .bind(album_id)
    .fetch_all(pool)
    .await?;

    let acl = acl_for_user(pool, viewer.user_id()).await?;
    for (id, access, depth) in chain {
        if let Some(&(allow, recursive)) = acl.get(&id)
            && (recursive || depth == 0)
        {
            return Ok(if allow {
                AlbumAccess::Public
            } else {
                AlbumAccess::Private
            });
        }
        if access != AlbumAccess::Inherit {
            return Ok(access);
        }
    }

    Ok(AlbumAccess::Public)
}

/// Whether this viewer may open the album directly (hidden does not matter).
pub async fn can_view_album(
    pool: &SqlitePool,
    viewer: &Viewer,
    album_id: i64,
) -> Result<bool, AppError> {
    let access = effective_access(pool, viewer, album_id).await?;
    Ok(access.allows(viewer.is_authenticated(), viewer.is_admin()))
}

/// Album ids that may appear in lists and nested media for this viewer.
///
/// Hidden albums and their descendants are excluded, except for admins.
pub async fn visible_album_ids(pool: &SqlitePool, viewer: &Viewer) -> Result<Vec<i64>, AppError> {
    let albums = sqlx::query_as::<_, AlbumRow>(
        "SELECT id, parent_id, access, hidden FROM albums WHERE deleted_at IS NULL",
    )
    .fetch_all(pool)
    .await?;

    let mut by_id: HashMap<i64, AlbumRow> = albums.into_iter().map(|row| (row.id, row)).collect();
    let mut children: HashMap<i64, Vec<i64>> = HashMap::new();
    let mut roots = Vec::new();
    for row in by_id.values() {
        match row.parent_id {
            Some(parent) => children.entry(parent).or_default().push(row.id),
            None => roots.push(row.id),
        }
    }

    let acl = acl_for_user(pool, viewer.user_id()).await?;
    let mut visible = HashSet::new();

    for root in roots {
        resolve_subtree(
            root,
            AlbumAccess::Public,
            false,
            viewer,
            &mut by_id,
            &children,
            &acl,
            &mut visible,
        );
    }

    let mut ids: Vec<i64> = visible.into_iter().collect();
    ids.sort_unstable();
    Ok(ids)
}

#[allow(clippy::too_many_arguments)]
fn resolve_subtree(
    id: i64,
    inherited: AlbumAccess,
    hidden_parent: bool,
    viewer: &Viewer,
    albums: &mut HashMap<i64, AlbumRow>,
    children: &HashMap<i64, Vec<i64>>,
    acl: &HashMap<i64, (bool, bool)>,
    visible: &mut HashSet<i64>,
) {
    let Some(row) = albums.remove(&id) else {
        return;
    };

    let own_access = match acl.get(&id) {
        Some((true, _)) => AlbumAccess::Public,
        Some((false, _)) => AlbumAccess::Private,
        None if row.access != AlbumAccess::Inherit => row.access,
        None => inherited,
    };

    // Children inherit the base access or a recursive ACL, never a
    // non-recursive rule that applied only to this album.
    let child_access = match acl.get(&id) {
        Some((_, true)) => own_access,
        Some((_, false)) => inherited,
        None if row.access != AlbumAccess::Inherit => row.access,
        None => inherited,
    };

    let hidden_in_tree = row.hidden || hidden_parent;
    if own_access.allows(viewer.is_authenticated(), viewer.is_admin())
        && (!hidden_in_tree || viewer.is_admin())
    {
        visible.insert(id);
    }

    if let Some(child_ids) = children.get(&id) {
        for child in child_ids {
            resolve_subtree(
                *child,
                child_access,
                hidden_in_tree,
                viewer,
                albums,
                children,
                acl,
                visible,
            );
        }
    }
}

async fn acl_for_user(
    pool: &SqlitePool,
    user_id: Option<i64>,
) -> Result<HashMap<i64, (bool, bool)>, AppError> {
    let Some(user_id) = user_id else {
        return Ok(HashMap::new());
    };
    let rows: Vec<(i64, bool, bool)> =
        sqlx::query_as("SELECT album_id, allow, recursive FROM album_acl WHERE user_id = ?1")
            .bind(user_id)
            .fetch_all(pool)
            .await?;

    Ok(rows
        .into_iter()
        .map(|(album_id, allow, recursive)| (album_id, (allow, recursive)))
        .collect())
}

/// Appends `AND media.album_id IN (...)`.
pub fn push_media_visible(builder: &mut QueryBuilder<Sqlite>, ids: &[i64]) {
    if ids.is_empty() {
        builder.push(" AND 0");
        return;
    }
    builder.push(" AND media.album_id IN (");
    for (index, id) in ids.iter().enumerate() {
        if index > 0 {
            builder.push(", ");
        }
        builder.push_bind(*id);
    }
    builder.push(")");
}

/// Appends `AND albums.id IN (...)`.
pub fn push_album_visible(builder: &mut QueryBuilder<Sqlite>, ids: &[i64]) {
    if ids.is_empty() {
        builder.push(" AND 0");
        return;
    }
    builder.push(" AND albums.id IN (");
    for (index, id) in ids.iter().enumerate() {
        if index > 0 {
            builder.push(", ");
        }
        builder.push_bind(*id);
    }
    builder.push(")");
}
