//! `GET /api/v1/album/{hash}` and `/childs` — album info, children and media
//! previews.
//!
//! Requests are assembled in a constant number of batched queries: children for
//! a whole layer, media previews for a whole layer, and stats for every album
//! in the response. No query is issued per album.

use std::collections::HashMap;

use axum::Json;
use axum::extract::{Path, Query, State};
use serde::{Deserialize, Deserializer, Serialize};
use sqlx::{QueryBuilder, Sqlite};
use utoipa::ToSchema;

use crate::access::{can_view_album, push_album_visible, visible_album_ids};
use crate::auth::Viewer;
use crate::error::AppError;
use crate::helpers::flags::flag;
use crate::indexer::{self, SyncStart};
use crate::models::{Album, AlbumAccess, MediaType, natural_sort_key};
use crate::resolvers::{resolve_album, resolve_album_reference};
use crate::state::AppState;
use crate::tag_filter;

use super::filter::{
    EXCLUDE_DESCRIPTION, FILTER_DESCRIPTION, MediaFilter, parse_filters, resolve_exclude,
};
use super::secure::link_expiry;
use super::types::{
    ALBUM_FIELDS_QUALIFIED, AlbumItem, AlbumQuery, AlbumSort, AlbumStatsPair, Limit, MediaItem,
    MediaPreview, MediaSort, PaginateRes, load_album_stats_map, load_children_batch,
    load_content_sort_map, load_media_previews, parse_album_sort, parse_layer_bools,
    parse_layer_limits, parse_limit, parse_media_sort, parse_media_types, push_album_order,
};

/// Album info defaults: no children and no media unless the client asks.
const DEFAULT_ALIMITS: &[Limit] = &[Limit::Fixed(0)];
const DEFAULT_MLIMITS: &[Limit] = &[Limit::Fixed(0)];
/// `/childs` defaults mirror the client: a page of children without media.
const DEFAULT_CHILD_ALIMITS: &[Limit] = &[Limit::Fixed(10)];
const DEFAULT_CHILD_MLIMITS: &[Limit] = &[Limit::Fixed(0)];

/// Per-layer options shared by every album in one response tree.
struct AlbumBuildConfig<'a> {
    alimits: &'a [Limit],
    mlimits: &'a [Limit],
    mnests: &'a [bool],
    media_sort: &'a [MediaSort],
    album_sort: &'a [AlbumSort],
    media_types: &'a [MediaType],
    media_filters: &'a [MediaFilter],
    media_tag_filters: &'a [crate::tag_filter::TagFilter],
    media_exclude: &'a [i64],
    visible: &'a [i64],
    exp: i64,
}

/// A fully loaded album response tree: rows, relations and counters.
struct AlbumTree {
    albums: HashMap<i64, Album>,
    /// Child ids per album, already ordered and limited by `alimit`.
    children: HashMap<i64, Vec<i64>>,
    /// Previews per album, already ordered and limited by `mlimit`.
    media: HashMap<i64, Vec<MediaItem>>,
    stats: HashMap<i64, AlbumStatsPair>,
    /// `contentSort` value per album for a `content:<field>` sort.
    content: HashMap<i64, String>,
}

impl AlbumTree {
    /// Loads all albums, previews and stats needed for one response.
    ///
    /// `context_album_id` and `context_album_hash` describe the album from the
    /// request path; media owned by it are serialized without their `album` and
    /// signed with the requested identifier.
    async fn load(
        state: &AppState,
        roots: &[Album],
        context_album_id: i64,
        context_album_hash: &str,
        config: &AlbumBuildConfig<'_>,
        extra_stats: &[i64],
    ) -> Result<Self, AppError> {
        let mut albums = HashMap::new();
        let mut layers: Vec<Vec<i64>> = vec![Vec::new()];
        for root in roots {
            albums.insert(root.id, root.clone());
            layers[0].push(root.id);
        }

        let mut children: HashMap<i64, Vec<i64>> = HashMap::new();
        let mut media: HashMap<i64, Vec<MediaItem>> = HashMap::new();

        // `alimit[0]` describes children of layer 0, so the number of album
        // layers is one more than the number of consecutive enabled limits.
        let depth = config
            .alimits
            .iter()
            .take_while(|limit| !is_disabled(**limit))
            .count();

        for level in 0..depth {
            let parent_ids = layers[level].clone();
            for id in &parent_ids {
                children.entry(*id).or_default();
            }

            let rows = load_children_batch(
                &state.db,
                &parent_ids,
                config.album_sort,
                limit_option(config.alimits[level]),
                config.visible,
            )
            .await?;

            let mut next = Vec::with_capacity(rows.len());
            for row in rows {
                if let Some(parent_id) = row.parent_id {
                    children.entry(parent_id).or_default().push(row.id);
                }
                next.push(row.id);
                albums.insert(row.id, row);
            }
            layers.push(next);
        }

        for (level, ids) in layers.iter().enumerate() {
            let Some(limit) = config.mlimits.get(level).copied() else {
                continue;
            };
            if is_disabled(limit) {
                continue;
            }

            let nested = config.mnests.get(level).copied().unwrap_or(false);
            media.extend(
                load_media_previews(
                    state,
                    ids,
                    &MediaPreview {
                        context_album_id,
                        context_album_hash,
                        nested,
                        types: config.media_types,
                        filters: config.media_filters,
                        tag_filters: config.media_tag_filters,
                        exclude: config.media_exclude,
                        visible: config.visible,
                        sorts: config.media_sort,
                        limit: limit_option(limit),
                        exp: config.exp,
                    },
                )
                .await?,
            );
        }

        let mut stats_ids: Vec<i64> = albums.keys().copied().collect();
        stats_ids.extend_from_slice(extra_stats);
        stats_ids.sort_unstable();
        stats_ids.dedup();
        let stats = load_album_stats_map(&state.db, &stats_ids).await?;
        let content = load_content_sort_map(&state.db, &stats_ids, config.album_sort).await?;

        Ok(Self {
            albums,
            children,
            media,
            stats,
            content,
        })
    }

    fn build_item(&self, id: i64) -> AlbumItem {
        let album = self.albums.get(&id).expect("album tree is complete");
        let mut item = AlbumItem::new(album, self.stats_for(id));
        item.content_sort = self.content_for(id);

        if let Some(previews) = self.media.get(&id) {
            item.media = Some(previews.clone());
        }

        if let Some(child_ids) = self.children.get(&id) {
            item.children = Some(
                child_ids
                    .iter()
                    .map(|child_id| self.build_item(*child_id))
                    .collect(),
            );
        }

        item
    }

    fn stats_for(&self, id: i64) -> AlbumStatsPair {
        self.stats.get(&id).copied().unwrap_or_default()
    }

    fn content_for(&self, id: i64) -> Option<String> {
        self.content.get(&id).cloned()
    }
}

/// Minimal album reference returned by `/api/v1/albums/resolve`.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AlbumResolveItem {
    pub hash: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alias: Option<String>,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

impl AlbumResolveItem {
    pub(crate) fn from_album(album: &Album) -> Self {
        Self {
            hash: album.hash.clone(),
            alias: album.alias.clone(),
            name: album.path_name.clone(),
            title: album.title.clone(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct AlbumResolveQuery {
    pub query: String,
}

pub(crate) async fn resolve_album_lookup(
    state: &AppState,
    query: &str,
    viewer: &Viewer,
) -> Result<AlbumResolveItem, AppError> {
    let query = query.trim();
    if query.is_empty() {
        return Err(AppError::BadRequest("query must not be empty".into()));
    }
    let album = resolve_album_reference(&state.db, query)
        .await?
        .ok_or(AppError::NotFound)?;
    if !can_view_album(&state.db, viewer, album.id).await? {
        return Err(AppError::NotFound);
    }
    Ok(AlbumResolveItem::from_album(&album))
}

/// `GET /api/v1/albums/resolve` - resolve an album by hash, alias, folder name or title.
#[utoipa::path(
    get,
    path = "/api/v1/albums/resolve",
    tag = "Albums",
    params(
        ("query" = String, Query, description = "Album hash, alias, folder name or title"),
    ),
    responses(
        (status = 200, description = "Resolved album reference", body = AlbumResolveItem),
        (status = 400, description = "Empty query", body = String, content_type = "text/plain"),
        (status = 404, description = "Album not found", body = String, content_type = "text/plain"),
    )
)]
pub async fn resolve_album_route(
    State(state): State<AppState>,
    Query(query): Query<AlbumResolveQuery>,
    viewer: Viewer,
) -> Result<Json<AlbumResolveItem>, AppError> {
    Ok(Json(resolve_album_lookup(&state, &query.query, &viewer).await?))
}

/// Editable album fields. Absent fields stay unchanged; `null` clears a
/// nullable field.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AlbumPatch {
    #[serde(default)]
    pub path_name: Option<String>,
    #[serde(default, deserialize_with = "double_option")]
    pub title: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub description: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub alias: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub old_aliases: Option<Option<Vec<String>>>,
    #[serde(default)]
    pub access: Option<AlbumAccess>,
    #[serde(default)]
    pub hidden: Option<bool>,
}

fn double_option<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Some(Option::<T>::deserialize(deserializer)?))
}

fn clean_text(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn validate_alias(value: Option<String>) -> Result<Option<String>, AppError> {
    let value = clean_text(value);
    if let Some(alias) = &value
        && (alias.contains('/')
            || alias.contains('?')
            || alias.contains('#')
            || alias.chars().any(char::is_whitespace))
    {
        return Err(AppError::field("alias", "must be a single URL segment"));
    }
    Ok(value)
}

/// `POST|PATCH /api/v1/album/{hash}` - edit the display fields and access.
#[utoipa::path(
    patch,
    path = "/api/v1/album/{hash}",
    tag = "Albums",
    params(
        ("hash" = String, Path, description = "Album hash"),
    ),
    request_body = AlbumPatch,
    responses(
        (status = 200, description = "Updated album", body = AlbumItem),
        (status = 400, description = "Invalid value", body = String, content_type = "text/plain"),
        (status = 403, description = "Administrator rights required", body = String, content_type = "text/plain"),
        (status = 404, description = "Album not found", body = String, content_type = "text/plain"),
        (status = 409, description = "Alias already taken", body = String, content_type = "text/plain"),
    )
)]
pub async fn update_album(
    State(state): State<AppState>,
    Path(hash): Path<String>,
    viewer: Viewer,
    Json(patch): Json<AlbumPatch>,
) -> Result<Json<AlbumItem>, AppError> {
    Ok(Json(
        update_album_item(&state, &hash, &viewer, patch).await?,
    ))
}

pub(crate) async fn update_album_item(
    state: &AppState,
    hash: &str,
    viewer: &Viewer,
    patch: AlbumPatch,
) -> Result<AlbumItem, AppError> {
    viewer.require_admin()?;
    let album = resolve_album(&state, &hash).await?;

    let path_name = match patch.path_name {
        Some(value) => {
            let value = value.trim().to_string();
            if value.is_empty() {
                return Err(AppError::field("pathName", "must not be empty"));
            }
            if value.contains('/') || value.contains('\\') {
                return Err(AppError::field(
                    "pathName",
                    "must not contain path separators",
                ));
            }
            if crate::library::is_reserved_media_name(&value) {
                return Err(AppError::field(
                    "pathName",
                    "is reserved by Wepics (.wepics and Users are not allowed)",
                ));
            }
            value
        }
        None => album.path_name.clone(),
    };

    let mut old_aliases: Vec<String> = serde_json::from_str(&album.old_aliases).unwrap_or_default();
    let alias = match patch.alias {
        Some(alias) => {
            let alias = validate_alias(alias)?;
            if alias != album.alias
                && let Some(previous) = &album.alias
                && !old_aliases.contains(previous)
            {
                old_aliases.push(previous.clone());
            }
            alias
        }
        None => album.alias.clone(),
    };
    if let Some(value) = patch.old_aliases {
        old_aliases = value.unwrap_or_default();
        old_aliases.retain(|value| !value.trim().is_empty());
    }

    let title = match patch.title {
        Some(title) => {
            let title = clean_text(title);
            if title
                .as_ref()
                .is_some_and(|title| title.chars().count() > 200)
            {
                return Err(AppError::field("title", "must be at most 200 characters"));
            }
            title
        }
        None => album.title.clone(),
    };
    let description = match patch.description {
        Some(description) => description.filter(|value| !value.trim().is_empty()),
        None => album.description.clone(),
    };
    let access = patch.access.unwrap_or(album.access);
    let hidden = patch.hidden.unwrap_or(album.hidden);
    let sort_name = natural_sort_key(&path_name);
    let old_aliases = serde_json::to_string(&old_aliases).unwrap_or_else(|_| "[]".into());

    sqlx::query(
        "UPDATE albums SET path_name = ?1, title = ?2, description = ?3, alias = ?4, \
         old_aliases = ?5, access = ?6, hidden = ?7, sort_name = ?8 WHERE id = ?9",
    )
    .bind(&path_name)
    .bind(&title)
    .bind(&description)
    .bind(&alias)
    .bind(&old_aliases)
    .bind(access)
    .bind(hidden)
    .bind(&sort_name)
    .bind(album.id)
    .execute(&state.db)
    .await
    .map_err(|err| match err {
        sqlx::Error::Database(database) if database.is_unique_violation() => {
            AppError::Conflict("alias is already taken".into())
        }
        other => AppError::Database(other),
    })?;

    crate::audit::record(
        &state.db,
        viewer.user_id(),
        "album.update",
        &hash,
        serde_json::json!({
            "pathName": path_name,
            "title": title,
            "description": description,
            "alias": alias,
            "access": access,
            "hidden": hidden,
        }),
    )
    .await;

    let album = resolve_album(&state, &hash).await?;
    let stats = load_album_stats_map(&state.db, &[album.id]).await?;
    let stats = stats.get(&album.id).copied().unwrap_or_default();
    Ok(AlbumItem::new(&album, stats))
}

/// GET /api/v1/album/{hash}.
#[utoipa::path(
    get,
    path = "/api/v1/album/{hash}",
    tag = "Albums",
    params(
        ("hash" = String, Path, description = "Album hash"),
        ("msort" = Option<String>, Query, description = "Media sort, e.g. date,size,-name"),
        ("asort" = Option<String>, Query, description = "Child album sort, e.g. order,-date,name"),
        ("mlimit" = Option<String>, Query, description = "Media previews per layer, e.g. 0/30/4 or *"),
        ("alimit" = Option<String>, Query, description = "Child albums per layer, e.g. 10/10 or *"),
        ("mnest" = Option<String>, Query, description = "Nested-media flags per layer, e.g. -/+"),
        ("mtype" = Option<String>, Query, description = "Media types, e.g. img,vid,aud,ani,vec"),
        ("mtag" = Option<String>, Query, description = "Comma-separated tag names; all must match"),
        ("mfilter" = Option<String>, Query, description = FILTER_DESCRIPTION),
        ("mexclude" = Option<String>, Query, description = EXCLUDE_DESCRIPTION),
        ("ancests" = Option<String>, Query, description = "Include the ancestor chain"),
        ("page" = Option<u32>, Query, description = "Page of children for /childs"),
        ("limit" = Option<String>, Query, description = "Page size for /childs, * for unlimited"),
    ),
    responses(
        (status = 200, description = "Album with optional children, previews and stats", body = AlbumItem),
        (status = 400, description = "Invalid query", body = String, content_type = "text/plain"),
        (status = 404, description = "Album not found", body = String, content_type = "text/plain"),
    )
)]
pub async fn get_album(
    State(state): State<AppState>,
    Path(hash): Path<String>,
    Query(query): Query<AlbumQuery>,
    viewer: Viewer,
) -> Result<Json<AlbumItem>, AppError> {
    Ok(Json(get_album_item(&state, &hash, query, &viewer).await?))
}

pub(crate) async fn get_album_item(
    state: &AppState,
    hash: &str,
    query: AlbumQuery,
    viewer: &Viewer,
) -> Result<AlbumItem, AppError> {
    let album = resolve_album(&state, &hash).await?;
    if !can_view_album(&state.db, &viewer, album.id).await? {
        return Err(AppError::Forbidden("no access to this album".into()));
    }
    let mut visible = visible_album_ids(&state.db, &viewer).await?;
    if !visible.contains(&album.id) {
        // A hidden album still opens by hash, and its own media must be shown.
        visible.push(album.id);
    }

    // A stale or never-indexed album starts a background scan and the current
    // (possibly empty) index is returned immediately.
    let sync = match indexer::start_if_stale(&state, &album) {
        SyncStart::Fresh => None,
        SyncStart::Started => Some("started".to_string()),
        SyncStart::Running => Some("running".to_string()),
    };

    let album_sort = parse_album_sort(query.asort.as_deref())?;
    let media_sort = parse_media_sort(query.msort.as_deref())?;
    let media_types = parse_media_types(query.mtype.as_deref())?;
    let alimits = parse_layer_limits(query.alimit.as_deref(), DEFAULT_ALIMITS)?;
    let mlimits = parse_layer_limits(query.mlimit.as_deref(), DEFAULT_MLIMITS)?;
    let mnests = parse_layer_bools(query.mnest.as_deref());
    let media_filters = parse_filters(query.mfilter.as_deref())?;
    let media_tag_filters = tag_filter::load(&state.db, &viewer, query.mtag.as_deref()).await?;
    let media_exclude = resolve_exclude(&state.db, query.mexclude.as_deref()).await?;
    if !media_exclude.is_empty() && !mnests.iter().any(|nested| *nested) {
        return Err(AppError::BadRequest("mexclude requires mnest".to_string()));
    }
    let exp = link_expiry();

    let ancestors = if flag(query.ancests.as_deref()) {
        load_ancestors(&state, &album).await?
    } else {
        Vec::new()
    };
    let ancestor_ids: Vec<i64> = ancestors.iter().map(|ancestor| ancestor.id).collect();

    let config = AlbumBuildConfig {
        alimits: &alimits,
        mlimits: &mlimits,
        mnests: &mnests,
        media_sort: &media_sort,
        album_sort: &album_sort,
        media_types: &media_types,
        media_filters: &media_filters,
        media_tag_filters: &media_tag_filters,
        media_exclude: &media_exclude,
        visible: &visible,
        exp,
    };
    let tree = AlbumTree::load(
        &state,
        std::slice::from_ref(&album),
        album.id,
        &hash,
        &config,
        &ancestor_ids,
    )
    .await?;

    let mut item = tree.build_item(album.id);
    item.sync = sync;

    if !ancestors.is_empty() {
        item.ancestors = Some(
            ancestors
                .iter()
                .map(|ancestor| {
                    let mut item = AlbumItem::new(ancestor, tree.stats_for(ancestor.id));
                    item.content_sort = tree.content_for(ancestor.id);
                    item
                })
                .collect(),
        );
    }

    Ok(item)
}

/// `GET /api/v1/album/{hash}/childs` - a page of direct children, each with
/// media previews and optionally grandchildren of its own.
#[utoipa::path(
    get,
    path = "/api/v1/album/{hash}/childs",
    tag = "Albums",
    params(
        ("hash" = String, Path, description = "Album hash"),
        ("asort" = Option<String>, Query, description = "Child album sort, e.g. order,-date,name"),
        ("msort" = Option<String>, Query, description = "Media sort, e.g. date,size,-name"),
        ("alimit" = Option<String>, Query, description = "Child albums per layer, e.g. 10/10 or *"),
        ("mlimit" = Option<String>, Query, description = "Media previews per layer, e.g. 0/30/4 or *"),
        ("mnest" = Option<String>, Query, description = "Nested-media flags per layer, e.g. -/+"),
        ("mtype" = Option<String>, Query, description = "Media types, e.g. img,vid,aud,ani,vec"),
        ("mtag" = Option<String>, Query, description = "Comma-separated tag names; all must match"),
        ("mfilter" = Option<String>, Query, description = FILTER_DESCRIPTION),
        ("mexclude" = Option<String>, Query, description = EXCLUDE_DESCRIPTION),
        ("page" = Option<u32>, Query, description = "Page of direct children"),
        ("limit" = Option<String>, Query, description = "Page size, * for unlimited"),
    ),
    responses(
        (status = 200, description = "Page of direct children", body = PaginateRes<AlbumItem>),
        (status = 400, description = "Invalid query", body = String, content_type = "text/plain"),
        (status = 404, description = "Album not found", body = String, content_type = "text/plain"),
    )
)]
pub async fn list_children(
    State(state): State<AppState>,
    Path(hash): Path<String>,
    Query(query): Query<AlbumQuery>,
    viewer: Viewer,
) -> Result<Json<PaginateRes<AlbumItem>>, AppError> {
    Ok(Json(
        list_children_page(&state, &hash, query, &viewer).await?,
    ))
}

pub(crate) async fn list_children_page(
    state: &AppState,
    hash: &str,
    query: AlbumQuery,
    viewer: &Viewer,
) -> Result<PaginateRes<AlbumItem>, AppError> {
    let album = resolve_album(&state, &hash).await?;
    if !can_view_album(&state.db, &viewer, album.id).await? {
        return Err(AppError::Forbidden("no access to this album".into()));
    }
    let visible = visible_album_ids(&state.db, &viewer).await?;

    let album_sort = parse_album_sort(query.asort.as_deref())?;
    let media_sort = parse_media_sort(query.msort.as_deref())?;
    let media_types = parse_media_types(query.mtype.as_deref())?;
    let alimits = parse_layer_limits(query.alimit.as_deref(), DEFAULT_CHILD_ALIMITS)?;
    let mlimits = parse_layer_limits(query.mlimit.as_deref(), DEFAULT_CHILD_MLIMITS)?;
    let mnests = parse_layer_bools(query.mnest.as_deref());
    let media_filters = parse_filters(query.mfilter.as_deref())?;
    let media_tag_filters = tag_filter::load(&state.db, &viewer, query.mtag.as_deref()).await?;
    let media_exclude = resolve_exclude(&state.db, query.mexclude.as_deref()).await?;
    if !media_exclude.is_empty() && !mnests.iter().any(|nested| *nested) {
        return Err(AppError::BadRequest("mexclude requires mnest".to_string()));
    }
    let limit = parse_limit(query.limit.as_deref(), Limit::All)?;
    let page = query.page.unwrap_or(1);

    if page == 0 {
        return Err(AppError::BadRequest("page must be >= 1".into()));
    }

    let (limit, offset) = match limit {
        Limit::All => (None, 0),
        Limit::Fixed(0) => {
            return Err(AppError::BadRequest("limit must be >= 1".into()));
        }
        Limit::Fixed(limit) => (Some(limit), i64::from(page - 1) * i64::from(limit)),
    };

    let mut count = QueryBuilder::<Sqlite>::new(
        "SELECT COUNT(*) FROM albums WHERE deleted_at IS NULL AND parent_id = ",
    );
    count.push_bind(album.id);
    push_album_visible(&mut count, &visible);
    let total: i64 = count.build_query_scalar().fetch_one(&state.db).await?;

    let children = load_children(&state, &album, &album_sort, limit, offset, &visible).await?;

    let config = AlbumBuildConfig {
        alimits: &alimits,
        mlimits: &mlimits,
        mnests: &mnests,
        media_sort: &media_sort,
        album_sort: &album_sort,
        media_types: &media_types,
        media_filters: &media_filters,
        media_tag_filters: &media_tag_filters,
        media_exclude: &media_exclude,
        visible: &visible,
        exp: link_expiry(),
    };
    let tree = AlbumTree::load(&state, &children, album.id, &hash, &config, &[]).await?;
    let items = children
        .iter()
        .map(|child| tree.build_item(child.id))
        .collect();

    Ok(PaginateRes {
        total,
        items,
        latest_cursor: None,
        new_count: None,
        deleted_count: None,
        checked_at: None,
    })
}

fn is_disabled(limit: Limit) -> bool {
    matches!(limit, Limit::Fixed(0))
}

/// SQL limit value: `None` inside means unlimited.
fn limit_option(limit: Limit) -> Option<u32> {
    match limit {
        Limit::All => None,
        Limit::Fixed(limit) => Some(limit),
    }
}

async fn load_children(
    state: &AppState,
    album: &Album,
    sorts: &[AlbumSort],
    limit: Option<u32>,
    offset: i64,
    visible: &[i64],
) -> Result<Vec<Album>, AppError> {
    let mut builder = QueryBuilder::<Sqlite>::new("SELECT ");
    builder.push(ALBUM_FIELDS_QUALIFIED);
    builder.push(
        " FROM albums LEFT JOIN album_stats ON album_stats.album_id = albums.id \
         WHERE albums.deleted_at IS NULL AND albums.parent_id = ",
    );
    builder.push_bind(album.id);
    crate::access::push_album_visible(&mut builder, visible);
    push_album_order(&mut builder, sorts);

    match limit {
        Some(limit) => {
            builder.push(" LIMIT ").push_bind(i64::from(limit));
            if offset > 0 {
                builder.push(" OFFSET ").push_bind(offset);
            }
        }
        None if offset > 0 => {
            builder.push(" LIMIT -1 OFFSET ").push_bind(offset);
        }
        None => {}
    }

    Ok(builder.build_query_as().fetch_all(&state.db).await?)
}

/// Ancestors in root-first order, i.e. `[root, …, parent]`.
async fn load_ancestors(state: &AppState, album: &Album) -> Result<Vec<Album>, AppError> {
    let mut builder = QueryBuilder::<Sqlite>::new(
        "WITH RECURSIVE chain(id, depth) AS ( \
             SELECT parent_id, 0 FROM albums WHERE id = ",
    );
    builder.push_bind(album.id);
    builder.push(
        " AND parent_id IS NOT NULL AND deleted_at IS NULL \
         UNION ALL \
         SELECT albums.parent_id, chain.depth + 1 \
         FROM albums JOIN chain ON albums.id = chain.id \
         WHERE albums.parent_id IS NOT NULL AND albums.deleted_at IS NULL \
           AND chain.depth < 128\
         ) SELECT ",
    );
    builder.push(ALBUM_FIELDS_QUALIFIED);
    builder.push(
        " FROM chain JOIN albums ON albums.id = chain.id \
         WHERE albums.deleted_at IS NULL ORDER BY chain.depth DESC",
    );

    Ok(builder.build_query_as().fetch_all(&state.db).await?)
}
