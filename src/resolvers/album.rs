use crate::error::AppError;
use crate::models::Album;
use crate::state::AppState;

const ALBUM_SELECT: &str = "SELECT id, path_name, hash, parent_id, path, alias, old_aliases, \
     rating_level, order_level, access, hidden, title, description, indexed_at, sort_name, \
     created_at, updated_at FROM albums \
     WHERE deleted_at IS NULL AND (hash = ?1 OR alias = ?1 \
        OR id IN (SELECT album_id FROM album_old_aliases WHERE alias = ?1)) \
     ORDER BY CASE WHEN hash = ?1 THEN 0 WHEN alias = ?1 THEN 1 ELSE 2 END, id \
     LIMIT 1";

/// Looks an album up by hash, canonical alias or legacy alias (former alias or
/// former hash). The root album is created at startup by
/// [`AppState::initialize`], so this is a pure read.
pub(crate) async fn resolve_album(state: &AppState, hash: &str) -> Result<Album, AppError> {
    sqlx::query_as(ALBUM_SELECT)
        .bind(hash)
        .fetch_optional(&state.db)
        .await?
        .ok_or(AppError::NotFound)
}


/// Looks an album up by hash, canonical alias or legacy alias only.
/// Used by `exclude` / `mexclude`, which intentionally do not search folder
/// names or display titles.
pub(crate) async fn resolve_album_by_hash_or_alias(
    pool: &sqlx::SqlitePool,
    raw: &str,
) -> Result<Option<Album>, sqlx::Error> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(None);
    }
    sqlx::query_as(ALBUM_SELECT)
        .bind(raw)
        .fetch_optional(pool)
        .await
}

const ALBUM_REFERENCE_SELECT: &str = "SELECT id, path_name, hash, parent_id, path, alias, old_aliases, \
     rating_level, order_level, access, hidden, title, description, indexed_at, sort_name, \
     created_at, updated_at FROM albums \
     WHERE deleted_at IS NULL AND (hash = ?1 OR alias = ?1 \
        OR id IN (SELECT album_id FROM album_old_aliases WHERE alias = ?1) \
        OR path_name = ?1 OR lower(path_name) = lower(?1) \
        OR title = ?1 OR lower(COALESCE(title, '')) = lower(?1)) \
     ORDER BY CASE WHEN hash = ?1 THEN 0 WHEN alias = ?1 THEN 1 \
        WHEN path_name = ?1 THEN 2 WHEN title = ?1 THEN 3 ELSE 4 END, id \
     LIMIT 1";

/// Looks an album up by hash, alias, old alias, folder name (`path_name`) or
/// display title. Used by the lookup endpoint.
pub(crate) async fn resolve_album_reference(
    pool: &sqlx::SqlitePool,
    raw: &str,
) -> Result<Option<Album>, sqlx::Error> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(None);
    }
    sqlx::query_as(ALBUM_REFERENCE_SELECT)
        .bind(raw)
        .fetch_optional(pool)
        .await
}
