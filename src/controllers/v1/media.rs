//! `GET /api/v1/album/{hash}/media` — paginated media of one album — and
//! `GET /api/v1/album/{hash}/media/{media}` for a single item.

use axum::Json;
use axum::extract::{Path, Query, State};
use serde::{Deserialize, Deserializer};
use utoipa::ToSchema;

use crate::access::{can_view_album, visible_album_ids};
use crate::auth::Viewer;
use crate::error::AppError;
use crate::helpers::MAX_LIMIT;
use crate::helpers::flags::flag;
use crate::helpers::pagination::DEFAULT_LIMIT;
use crate::resolvers::{resolve_album, resolve_media};
use crate::state::AppState;
use crate::tag_filter;

use super::filter::{EXCLUDE_DESCRIPTION, FILTER_DESCRIPTION, parse_filters, resolve_exclude};
use super::secure::link_expiry;
use chrono::{SecondsFormat, Utc};

use super::types::{
    CreatedCursor, Limit, MediaItem, MediaListQuery, MediaSelection, PaginateRes, count_media,
    count_media_changes, latest_media_cursor, load_media_items, parse_limit, parse_media_sort,
    parse_media_types, parse_offset,
};

/// `GET /api/v1/album/{hash}/media`.
#[utoipa::path(
    get,
    path = "/api/v1/album/{hash}/media",
    tag = "Media",
    params(
        ("hash" = String, Path, description = "Album hash"),
        ("page" = Option<u32>, Query, description = "Page number, starting at 1"),
        ("limit" = Option<String>, Query, description = "Page size, * for unlimited"),
        ("sort" = Option<String>, Query, description = "Sort array, e.g. date,size,-name"),
        ("type" = Option<String>, Query, description = "Media types, e.g. img,vid,aud,ani,vec"),
        ("tag" = Option<String>, Query, description = "Comma-separated tag names; all must match"),
        ("nest" = Option<String>, Query, description = "Include media from descendant albums"),
        ("filter" = Option<String>, Query, description = FILTER_DESCRIPTION),
        ("exclude" = Option<String>, Query, description = EXCLUDE_DESCRIPTION),
        ("created_after" = Option<String>, Query, description = "Creation-order cursor `<RFC3339>|<id>`: only media indexed after it"),
        ("created_before" = Option<String>, Query, description = "Creation-order cursor `<RFC3339>|<id>`: only media indexed before it"),
        ("offset" = Option<String>, Query, description = "Sync watermark timestamp; reports media created/deleted after it as `newCount`/`deletedCount`"),
        ("show_hidden" = Option<String>, Query, description = "Administrators only: include hidden media"),
    ),
    responses(
        (status = 200, description = "Page of media", body = PaginateRes<MediaItem>),
        (status = 400, description = "Invalid query", body = String, content_type = "text/plain"),
        (status = 404, description = "Album not found", body = String, content_type = "text/plain"),
    )
)]
pub async fn list_media(
    State(state): State<AppState>,
    Path(album_hash): Path<String>,
    Query(query): Query<MediaListQuery>,
    viewer: Viewer,
) -> Result<Json<PaginateRes<MediaItem>>, AppError> {
    Ok(Json(
        list_media_page(&state, &album_hash, query, &viewer).await?,
    ))
}

pub(crate) async fn list_media_page(
    state: &AppState,
    album_hash: &str,
    query: MediaListQuery,
    viewer: &Viewer,
) -> Result<PaginateRes<MediaItem>, AppError> {
    let album = resolve_album(&state, &album_hash).await?;
    if !can_view_album(&state.db, &viewer, album.id).await? {
        return Err(AppError::Forbidden("no access to this album".into()));
    }
    let mut visible = visible_album_ids(&state.db, &viewer).await?;
    if !visible.contains(&album.id) {
        visible.push(album.id);
    }
    let limit = parse_limit(query.limit.as_deref(), Limit::Fixed(DEFAULT_LIMIT))?;
    let page = query.page.unwrap_or(1);
    if page == 0 {
        return Err(AppError::BadRequest("page must be >= 1".into()));
    }

    let nested = flag(query.nest.as_deref());
    let include_hidden = viewer.is_admin() && flag(query.show_hidden.as_deref());
    let sorts = parse_media_sort(query.sort.as_deref())?;
    let types = parse_media_types(query.media_type.as_deref())?;
    let filters = parse_filters(query.filter.as_deref())?;
    let tag_filters = tag_filter::load(&state.db, &viewer, query.tag.as_deref()).await?;
    let exclude = resolve_exclude(&state.db, query.exclude.as_deref()).await?;
    if !exclude.is_empty() && !nested {
        return Err(AppError::BadRequest("exclude requires nest".to_string()));
    }
    let created_after = query
        .created_after
        .as_deref()
        .map(|raw| CreatedCursor::parse(raw, "created_after"))
        .transpose()?;
    let created_before = query
        .created_before
        .as_deref()
        .map(|raw| CreatedCursor::parse(raw, "created_before"))
        .transpose()?;
    let change_offset = query.offset.as_deref().map(parse_offset).transpose()?;
    let checked_at = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    let (new_count, deleted_count) = match change_offset.as_deref() {
        Some(offset) => {
            count_media_changes(
                &state.db,
                album.id,
                nested,
                &types,
                &filters,
                &tag_filters,
                &exclude,
                &visible,
                include_hidden,
                offset,
            )
            .await?
        }
        None => (0, 0),
    };

    let total = count_media(
        &state.db,
        album.id,
        nested,
        &types,
        &filters,
        &tag_filters,
        &exclude,
        &visible,
        include_hidden,
        created_after,
        created_before,
    )
    .await?;
    let latest_cursor = latest_media_cursor(
        &state.db,
        album.id,
        nested,
        &types,
        &filters,
        &tag_filters,
        &exclude,
        &visible,
        include_hidden,
    )
    .await?
    .map(CreatedCursor::encode);

    let (limit, offset) = match limit {
        Limit::All => (None, 0),
        Limit::Fixed(0) => {
            return Err(AppError::BadRequest("limit must be >= 1".into()));
        }
        Limit::Fixed(limit) if limit > MAX_LIMIT => {
            return Err(AppError::BadRequest(format!(
                "limit must be between 1 and {MAX_LIMIT}"
            )));
        }
        Limit::Fixed(limit) => (Some(limit), i64::from(page - 1) * i64::from(limit)),
    };

    let items = load_media_items(
        &state,
        &MediaSelection {
            album_id: album.id,
            context_album_hash: &album_hash,
            nested,
            types: &types,
            filters: &filters,
            tag_filters: &tag_filters,
            exclude: &exclude,
            visible: &visible,
            include_hidden,
            viewer: &viewer,
            sorts: &sorts,
            limit,
            offset,
            created_after,
            created_before,
            exp: link_expiry(),
        },
    )
    .await?;

    Ok(PaginateRes {
        total,
        items,
        latest_cursor,
        new_count: Some(new_count),
        deleted_count: Some(deleted_count),
        checked_at: Some(checked_at),
    })
}

/// `GET /api/v1/album/{hash}/media/{media}`.
#[utoipa::path(
    get,
    path = "/api/v1/album/{hash}/media/{media}",
    tag = "Media",
    params(
        ("hash" = String, Path, description = "Album hash"),
        ("media" = String, Path, description = "Media hash"),
    ),
    responses(
        (status = 200, description = "Media item", body = MediaItem),
        (status = 404, description = "Album or media not found", body = String, content_type = "text/plain"),
    )
)]
pub async fn get_media(
    State(state): State<AppState>,
    Path((album_hash, media_hash)): Path<(String, String)>,
    viewer: Viewer,
) -> Result<Json<MediaItem>, AppError> {
    Ok(Json(
        get_media_item(&state, &album_hash, &media_hash, &viewer).await?,
    ))
}

pub(crate) async fn get_media_item(
    state: &AppState,
    album_hash: &str,
    media_hash: &str,
    viewer: &Viewer,
) -> Result<MediaItem, AppError> {
    let album = resolve_album(&state, &album_hash).await?;
    if !can_view_album(&state.db, &viewer, album.id).await? {
        return Err(AppError::Forbidden("no access to this album".into()));
    }
    let media = resolve_media(&state, &album, &media_hash).await?;
    if media.hidden && !viewer.is_admin() {
        return Err(AppError::NotFound);
    }

    let mut item = MediaItem::new(&state, &album, &media, &album_hash, link_expiry());
    item.tags = crate::controllers::v1::tags::load_media_tags_map(&state.db, viewer, &[media.id])
        .await?
        .remove(&media.id)
        .unwrap_or_default();
    Ok(item)
}

/// Editable media fields. Absent fields stay unchanged; `null` clears a
/// nullable field.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct MediaPatch {
    #[serde(default)]
    pub hidden: Option<bool>,
    #[serde(default, deserialize_with = "double_option")]
    pub rating_level: Option<Option<i64>>,
}

fn double_option<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Some(Option::<T>::deserialize(deserializer)?))
}

/// `PATCH /api/v1/album/{hash}/media/{media}` - hide/unhide or set the age
/// rating. Administrator only.
#[utoipa::path(
    patch,
    path = "/api/v1/album/{hash}/media/{media}",
    tag = "Media",
    params(
        ("hash" = String, Path, description = "Album hash"),
        ("media" = String, Path, description = "Media hash"),
    ),
    request_body = MediaPatch,
    responses(
        (status = 200, description = "Updated media", body = MediaItem),
        (status = 403, description = "Administrator rights required", body = String, content_type = "text/plain"),
        (status = 404, description = "Album or media not found", body = String, content_type = "text/plain"),
        (status = 422, description = "Unknown rating level", body = String, content_type = "text/plain"),
    )
)]
pub async fn update_media(
    State(state): State<AppState>,
    Path((album_hash, media_hash)): Path<(String, String)>,
    viewer: Viewer,
    Json(patch): Json<MediaPatch>,
) -> Result<Json<MediaItem>, AppError> {
    Ok(Json(
        update_media_item(&state, &album_hash, &media_hash, &viewer, patch).await?,
    ))
}

pub(crate) async fn update_media_item(
    state: &AppState,
    album_hash: &str,
    media_hash: &str,
    viewer: &Viewer,
    patch: MediaPatch,
) -> Result<MediaItem, AppError> {
    viewer.require_admin()?;
    let album = resolve_album(state, album_hash).await?;
    let media = resolve_media(state, &album, media_hash).await?;

    let hidden = patch.hidden.unwrap_or(media.hidden);
    let rating_level = match patch.rating_level {
        Some(rating) => rating,
        None => media.rating_level,
    };
    if let Some(level) = rating_level {
        let exists: Option<i64> =
            sqlx::query_scalar("SELECT id FROM age_ratings WHERE level = ?1 LIMIT 1")
                .bind(level)
                .fetch_optional(&state.db)
                .await?;
        if exists.is_none() {
            return Err(AppError::field("ratingLevel", "unknown rating level"));
        }
    }

    sqlx::query(
        "UPDATE media SET hidden = ?1, rating_level = ?2, \
         age_rating_id = (SELECT id FROM age_ratings WHERE level = ?2 LIMIT 1) \
         WHERE id = ?3",
    )
    .bind(hidden)
    .bind(rating_level)
    .bind(media.id)
    .execute(&state.db)
    .await?;

    crate::audit::record(
        &state.db,
        viewer.user_id(),
        "media.update",
        media_hash,
        serde_json::json!({
            "album": album_hash,
            "hidden": hidden,
            "ratingLevel": rating_level,
        }),
    )
    .await;

    let media = resolve_media(state, &album, media_hash).await?;
    let mut item = MediaItem::new(state, &album, &media, album_hash, link_expiry());
    item.tags = crate::controllers::v1::tags::load_media_tags_map(&state.db, viewer, &[media.id])
        .await?
        .remove(&media.id)
        .unwrap_or_default();
    Ok(item)
}
