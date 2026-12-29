//! `GET /api/v1/album/{hash}/media` — paginated media of one album — and
//! `GET /api/v1/album/{hash}/media/{media}` for a single item.

use axum::Json;
use axum::extract::{Path, Query, State};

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
use super::types::{
    Limit, MediaItem, MediaListQuery, MediaSelection, PaginateRes, count_media, load_media_items,
    parse_limit, parse_media_sort, parse_media_types,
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
    let sorts = parse_media_sort(query.sort.as_deref())?;
    let types = parse_media_types(query.media_type.as_deref())?;
    let filters = parse_filters(query.filter.as_deref())?;
    let tag_filters = tag_filter::load(&state.db, &viewer, query.tag.as_deref()).await?;
    let exclude = resolve_exclude(&state.db, query.exclude.as_deref()).await?;
    if !exclude.is_empty() && !nested {
        return Err(AppError::BadRequest("exclude requires nest".to_string()));
    }

    let total = count_media(
        &state.db,
        album.id,
        nested,
        &types,
        &filters,
        &tag_filters,
        &exclude,
        &visible,
    )
    .await?;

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
            sorts: &sorts,
            limit,
            offset,
            exp: link_expiry(),
        },
    )
    .await?;

    Ok(PaginateRes { total, items })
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

    Ok(MediaItem::new(
        &state,
        &album,
        &media,
        &album_hash,
        link_expiry(),
    ))
}
