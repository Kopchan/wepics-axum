//! `tag`/`mtag` filters: resolve names, expand nesting and build SQL.

use std::collections::HashSet;

use sqlx::{QueryBuilder, Sqlite, SqlitePool};

use crate::auth::Viewer;
use crate::error::AppError;

/// One requested tag name resolved to its tag graph and subtree targets.
pub struct TagFilter {
    pub tag_ids: Vec<i64>,
    pub subtree_albums: Vec<i64>,
}

/// Resolves a comma-separated list of tag names for the viewer.
pub async fn load(
    pool: &SqlitePool,
    viewer: &Viewer,
    raw: Option<&str>,
) -> Result<Vec<TagFilter>, AppError> {
    let Some(raw) = raw.map(str::trim).filter(|raw| !raw.is_empty()) else {
        return Ok(Vec::new());
    };

    let mut filters = Vec::new();
    let mut seen = HashSet::new();
    for name in raw
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
    {
        let name = name.to_ascii_lowercase();
        if !seen.insert(name.clone()) {
            continue;
        }

        let mut tag_ids = Vec::new();
        let approved: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM tags WHERE owner_id IS NULL AND state = 'approved' AND name = ?1",
        )
        .bind(&name)
        .fetch_optional(pool)
        .await?;
        if let Some(id) = approved {
            tag_ids.push(id);
        } else if let Some(user_id) = viewer.user_id() {
            let personal: Option<i64> =
                sqlx::query_scalar("SELECT id FROM tags WHERE owner_id = ?1 AND name = ?2")
                    .bind(user_id)
                    .bind(&name)
                    .fetch_optional(pool)
                    .await?;
            if let Some(id) = personal {
                tag_ids.push(id);
            }
        }

        if tag_ids.is_empty() {
            filters.push(TagFilter {
                tag_ids,
                subtree_albums: Vec::new(),
            });
            continue;
        }

        let tag_ids = expand_descendants(pool, &tag_ids).await?;
        let roots: Vec<i64> = sqlx::query_scalar(
            "SELECT album_id FROM tag_targets WHERE scope = 'subtree' AND tag_id IN (\
                 SELECT value FROM json_each(?1)\
             ) AND album_id IN (SELECT id FROM albums WHERE deleted_at IS NULL)",
        )
        .bind(serde_json::to_string(&tag_ids).unwrap_or_else(|_| "[]".into()))
        .fetch_all(pool)
        .await?;

        let mut subtree_albums = Vec::new();
        for root in roots {
            let descendants = album_descendants(pool, root).await?;
            for id in descendants {
                if !subtree_albums.contains(&id) {
                    subtree_albums.push(id);
                }
            }
        }

        filters.push(TagFilter {
            tag_ids,
            subtree_albums,
        });
    }

    Ok(filters)
}

async fn expand_descendants(pool: &SqlitePool, roots: &[i64]) -> Result<Vec<i64>, AppError> {
    let json = serde_json::to_string(roots).unwrap_or_else(|_| "[]".into());
    let ids: Vec<i64> = sqlx::query_scalar(
        "WITH RECURSIVE tree(id) AS ( \
             SELECT value FROM json_each(?1) \
             UNION \
             SELECT tag_relations.child_id FROM tag_relations \
             JOIN tree ON tag_relations.parent_id = tree.id \
         ) SELECT id FROM tree",
    )
    .bind(json)
    .fetch_all(pool)
    .await?;
    Ok(ids)
}

async fn album_descendants(pool: &SqlitePool, root: i64) -> Result<Vec<i64>, AppError> {
    let ids: Vec<i64> = sqlx::query_scalar(
        "WITH RECURSIVE tree(id) AS ( \
             SELECT ?1 \
             UNION \
             SELECT albums.id FROM albums JOIN tree \
               ON albums.parent_id = tree.id AND albums.deleted_at IS NULL \
         ) SELECT id FROM tree",
    )
    .bind(root)
    .fetch_all(pool)
    .await?;
    Ok(ids)
}

/// Appends one `AND EXISTS (...)` per requested tag. Multiple tags are ANDed.
pub fn push(builder: &mut QueryBuilder<Sqlite>, filters: &[TagFilter]) {
    for filter in filters {
        if filter.tag_ids.is_empty() {
            builder.push(" AND 0");
            continue;
        }

        builder.push(" AND EXISTS (SELECT 1 FROM tag_targets tt WHERE tt.tag_id IN (");
        for (index, id) in filter.tag_ids.iter().enumerate() {
            if index > 0 {
                builder.push(", ");
            }
            builder.push_bind(*id);
        }
        builder.push(
            ") AND ((tt.scope = 'media' AND tt.media_id = media.id) \
                 OR (tt.scope = 'album' AND tt.album_id = media.album_id)",
        );
        if !filter.subtree_albums.is_empty() {
            builder.push(" OR (tt.scope = 'subtree' AND tt.album_id IN (");
            for (index, id) in filter.subtree_albums.iter().enumerate() {
                if index > 0 {
                    builder.push(", ");
                }
                builder.push_bind(*id);
            }
            builder.push("))");
        }
        builder.push("))");
    }
}
