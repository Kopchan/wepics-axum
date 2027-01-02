//! Tag CRUD, moderation, nesting and attachments.

use std::collections::HashMap;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use utoipa::ToSchema;

use crate::access::can_view_album;
use crate::auth::Viewer;
use crate::error::AppError;
use crate::resolvers::{resolve_album, resolve_media};
use crate::state::AppState;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Tag {
    pub id: i64,
    pub name: String,
    pub category: String,
    pub state: String,
    pub owner_id: Option<i64>,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
#[schema(rename_all = "camelCase")]
pub struct TagItem {
    pub id: i64,
    pub name: String,
    pub category: String,
    pub state: String,
    pub owner_id: Option<i64>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub parents: Vec<i64>,
    pub children: Vec<i64>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct NewTag {
    pub name: String,
    pub category: Option<String>,
    /// `true` creates a private tag; `false` submits a global tag for approval.
    #[serde(default = "default_personal")]
    pub personal: bool,
}

fn default_personal() -> bool {
    true
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateTag {
    pub name: Option<String>,
    pub category: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct TagQuery {
    pub q: Option<String>,
    pub category: Option<String>,
    pub state: Option<String>,
    pub limit: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct TagTargetQuery {
    pub tag: String,
    pub scope: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct RecentTagQuery {
    pub limit: Option<u32>,
}

fn normalize_name(name: &str) -> Result<String, AppError> {
    let name = name.trim().to_ascii_lowercase();
    if name.is_empty() || name.len() > 128 {
        return Err(AppError::field(
            "name",
            "must be between 1 and 128 characters",
        ));
    }
    if name
        .chars()
        .any(|character| character.is_whitespace() || character == ',')
    {
        return Err(AppError::field("name", "must not contain spaces or commas"));
    }
    Ok(name)
}

fn normalize_category(category: Option<&str>) -> Result<String, AppError> {
    match category.unwrap_or("general") {
        "general" => Ok("general".into()),
        "character" => Ok("character".into()),
        "copyright" => Ok("copyright".into()),
        "meta" => Ok("meta".into()),
        "personal" => Ok("personal".into()),
        other => Err(AppError::field(
            "category",
            format!("unknown category `{other}`"),
        )),
    }
}

async fn visible_tag(pool: &SqlitePool, viewer: &Viewer, id: i64) -> Result<Tag, AppError> {
    let tag = sqlx::query_as::<_, Tag>(
        "SELECT id, name, category, state, owner_id, created_at FROM tags WHERE id = ?1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?
    .ok_or(AppError::NotFound)?;

    if viewer.is_admin() || tag.state == "approved" || tag.owner_id == viewer.user_id() {
        Ok(tag)
    } else {
        Err(AppError::NotFound)
    }
}

fn can_edit(tag: &Tag, viewer: &Viewer) -> bool {
    viewer.is_admin() || tag.owner_id == viewer.user_id()
}

async fn relations(pool: &SqlitePool, id: i64) -> Result<(Vec<i64>, Vec<i64>), AppError> {
    let parents: Vec<i64> = sqlx::query_scalar(
        "SELECT parent_id FROM tag_relations WHERE child_id = ?1 ORDER BY parent_id",
    )
    .bind(id)
    .fetch_all(pool)
    .await?;
    let children: Vec<i64> = sqlx::query_scalar(
        "SELECT child_id FROM tag_relations WHERE parent_id = ?1 ORDER BY child_id",
    )
    .bind(id)
    .fetch_all(pool)
    .await?;
    Ok((parents, children))
}

async fn tag_item(pool: &SqlitePool, tag: Tag) -> Result<TagItem, AppError> {
    let (parents, children) = relations(pool, tag.id).await?;
    Ok(TagItem {
        id: tag.id,
        name: tag.name,
        category: tag.category,
        state: tag.state,
        owner_id: tag.owner_id,
        created_at: tag.created_at,
        parents,
        children,
    })
}

/// `GET /api/v2/tags`.
#[utoipa::path(get, path = "/api/v1/tags", tag = "Tags",
    params(
        ("q" = Option<String>, Query, description = "Name substring"),
        ("category" = Option<String>, Query, description = "general, character, copyright, meta or personal"),
        ("state" = Option<String>, Query, description = "approved, pending, rejected or personal"),
        ("limit" = Option<u32>, Query, description = "Maximum number of tags"),
    ),
    responses((status = 200, description = "Visible tags", body = Vec<TagItem>)))]
pub async fn list_tags(
    State(state): State<AppState>,
    viewer: Viewer,
    Query(query): Query<TagQuery>,
) -> Result<Json<Vec<TagItem>>, AppError> {
    let limit = query.limit.unwrap_or(200).clamp(1, 1000) as i64;
    let mut builder = sqlx::QueryBuilder::<sqlx::Sqlite>::new(
        "SELECT id, name, category, state, owner_id, created_at FROM tags WHERE ",
    );
    if viewer.is_admin() {
        builder.push("1 = 1");
    } else if let Some(user_id) = viewer.user_id() {
        builder.push("(state = 'approved' OR owner_id = ");
        builder.push_bind(user_id);
        builder.push(")");
    } else {
        builder.push("state = 'approved'");
    }

    if let Some(q) = query.q.as_deref().map(str::trim).filter(|q| !q.is_empty()) {
        builder.push(" AND name LIKE ");
        builder.push_bind(format!("%{}%", q.to_ascii_lowercase()));
    }
    if let Some(category) = query.category.as_deref() {
        builder.push(" AND category = ");
        builder.push_bind(category.to_string());
    }
    if let Some(tag_state) = query.state.as_deref() {
        builder.push(" AND state = ");
        builder.push_bind(tag_state.to_string());
    }
    builder.push(" ORDER BY name LIMIT ");
    builder.push_bind(limit);

    let tags: Vec<Tag> = builder.build_query_as().fetch_all(&state.db).await?;
    let mut items = Vec::with_capacity(tags.len());
    for tag in tags {
        items.push(tag_item(&state.db, tag).await?);
    }
    Ok(Json(items))
}

/// `POST /api/v2/tags`.
#[utoipa::path(post, path = "/api/v1/tags", tag = "Tags",
    request_body = NewTag,
    responses(
        (status = 200, description = "Tag created", body = TagItem),
        (status = 400, description = "Invalid tag", body = String, content_type = "text/plain"),
        (status = 403, description = "Authentication required", body = String, content_type = "text/plain"),
    ))]
pub async fn create_tag(
    State(state): State<AppState>,
    viewer: Viewer,
    Json(request): Json<NewTag>,
) -> Result<Json<TagItem>, AppError> {
    let user = viewer.require_user()?;
    let name = normalize_name(&request.name)?;
    let category = if request.personal {
        "personal".to_string()
    } else {
        normalize_category(request.category.as_deref())?
    };

    let (state_name, owner_id) = if viewer.is_admin() && !request.personal {
        ("approved", None)
    } else if request.personal {
        ("personal", Some(user.id))
    } else {
        ("pending", Some(user.id))
    };

    let tag = sqlx::query_as::<_, Tag>(
        "INSERT INTO tags (name, category, state, owner_id) VALUES (?1, ?2, ?3, ?4) \
         RETURNING id, name, category, state, owner_id, created_at",
    )
    .bind(&name)
    .bind(&category)
    .bind(state_name)
    .bind(owner_id)
    .fetch_one(&state.db)
    .await
    .map_err(|err| match err {
        sqlx::Error::Database(database) if database.is_unique_violation() => {
            AppError::BadRequest(format!("tag `{name}` already exists"))
        }
        other => AppError::Database(other),
    })?;

    Ok(Json(tag_item(&state.db, tag).await?))
}

/// Loads attached media tag names for a batch of media ids, preserving the
/// viewer's tag visibility rules.
pub(crate) async fn load_media_tags_map(
    pool: &SqlitePool,
    viewer: &Viewer,
    media_ids: &[i64],
) -> Result<HashMap<i64, Vec<String>>, AppError> {
    if media_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let ids_json = serde_json::to_string(media_ids).unwrap_or_else(|_| "[]".into());
    let mut builder = sqlx::QueryBuilder::<sqlx::Sqlite>::new(
        "SELECT tag_targets.media_id, tags.name FROM tag_targets \
         JOIN tags ON tags.id = tag_targets.tag_id \
         WHERE tag_targets.scope = 'media' AND tag_targets.media_id IN ( \
         SELECT value FROM json_each(",
    );
    builder.push_bind(ids_json);
    builder.push("))");
    if !viewer.is_admin() {
        if let Some(user_id) = viewer.user_id() {
            builder.push(" AND (tags.state = 'approved' OR tags.owner_id = ");
            builder.push_bind(user_id);
            builder.push(")");
        } else {
            builder.push(" AND tags.state = 'approved'");
        }
    }
    builder.push(" ORDER BY tag_targets.media_id, tags.name");
    let rows: Vec<(i64, String)> = builder.build_query_as().fetch_all(pool).await?;
    let mut map: HashMap<i64, Vec<String>> = HashMap::new();
    for (media_id, name) in rows {
        map.entry(media_id).or_default().push(name);
    }
    Ok(map)
}

/// Visible tags for pickers: optionally filtered by a name substring.
pub(crate) async fn list_tag_items(
    state: &AppState,
    viewer: &Viewer,
    q: Option<&str>,
    limit: u32,
) -> Result<Vec<TagItem>, AppError> {
    let limit = i64::from(limit.clamp(1, 1000));
    let mut builder = sqlx::QueryBuilder::<sqlx::Sqlite>::new(
        "SELECT id, name, category, state, owner_id, created_at FROM tags WHERE ",
    );
    if viewer.is_admin() {
        builder.push("1 = 1");
    } else if let Some(user_id) = viewer.user_id() {
        builder.push("(state = 'approved' OR owner_id = ");
        builder.push_bind(user_id);
        builder.push(")");
    } else {
        builder.push("state = 'approved'");
    }
    if let Some(q) = q.map(str::trim).filter(|q| !q.is_empty()) {
        builder.push(" AND name LIKE ");
        builder.push_bind(format!("%{}%", q.to_ascii_lowercase()));
    }
    builder.push(" ORDER BY name LIMIT ");
    builder.push_bind(limit);

    let tags: Vec<Tag> = builder.build_query_as().fetch_all(&state.db).await?;
    let mut items = Vec::with_capacity(tags.len());
    for tag in tags {
        items.push(tag_item(&state.db, tag).await?);
    }
    Ok(items)
}

/// Most recently attached media tags, newest first.
pub(crate) async fn recent_tag_items(
    state: &AppState,
    viewer: &Viewer,
    limit: u32,
) -> Result<Vec<TagItem>, AppError> {
    let limit = i64::from(limit.clamp(1, 100));
    let mut builder = sqlx::QueryBuilder::<sqlx::Sqlite>::new(
        "SELECT id, name, category, state, owner_id, created_at FROM tags WHERE ",
    );
    if viewer.is_admin() {
        builder.push("1 = 1");
    } else if let Some(user_id) = viewer.user_id() {
        builder.push("(state = 'approved' OR owner_id = ");
        builder.push_bind(user_id);
        builder.push(")");
    } else {
        builder.push("state = 'approved'");
    }
    let hidden_guard = if viewer.is_admin() {
        ""
    } else {
        " AND m.hidden = 0"
    };
    builder.push(
        " AND EXISTS (SELECT 1 FROM tag_targets tt JOIN media m ON m.id = tt.media_id \
          AND m.deleted_at IS NULL",
    );
    builder.push(hidden_guard);
    builder.push(
        " WHERE tt.tag_id = tags.id AND tt.scope = 'media') \
          ORDER BY (SELECT MAX(tt.created_at) FROM tag_targets tt \
          JOIN media m ON m.id = tt.media_id AND m.deleted_at IS NULL",
    );
    builder.push(hidden_guard);
    builder.push(" WHERE tt.tag_id = tags.id AND tt.scope = 'media') DESC, name LIMIT ");
    builder.push_bind(limit);

    let tags: Vec<Tag> = builder.build_query_as().fetch_all(&state.db).await?;
    let mut items = Vec::with_capacity(tags.len());
    for tag in tags {
        items.push(tag_item(&state.db, tag).await?);
    }
    Ok(items)
}

/// `GET /api/v1/tags/recent` - five recently used media tags.
#[utoipa::path(get, path = "/api/v1/tags/recent", tag = "Tags",
    params(("limit" = Option<u32>, Query, description = "Maximum number of tags (default 5)")),
    responses((status = 200, description = "Recently used tags", body = Vec<TagItem>)))]
pub async fn list_recent_tags(
    State(state): State<AppState>,
    viewer: Viewer,
    Query(query): Query<RecentTagQuery>,
) -> Result<Json<Vec<TagItem>>, AppError> {
    let limit = query.limit.unwrap_or(5);
    Ok(Json(recent_tag_items(&state, &viewer, limit).await?))
}

/// `GET /api/v2/tags/{id}`.
#[utoipa::path(get, path = "/api/v1/tags/{id}", tag = "Tags",
    params(("id" = i64, Path, description = "Tag id")),
    responses(
        (status = 200, description = "Tag", body = TagItem),
        (status = 404, description = "Tag not found", body = String, content_type = "text/plain"),
    ))]
pub async fn get_tag(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    viewer: Viewer,
) -> Result<Json<TagItem>, AppError> {
    let tag = visible_tag(&state.db, &viewer, id).await?;
    Ok(Json(tag_item(&state.db, tag).await?))
}

/// `PATCH /api/v2/tags/{id}`.
#[utoipa::path(patch, path = "/api/v1/tags/{id}", tag = "Tags",
    params(("id" = i64, Path, description = "Tag id")),
    request_body = UpdateTag,
    responses(
        (status = 200, description = "Tag updated", body = TagItem),
        (status = 400, description = "Invalid tag", body = String, content_type = "text/plain"),
        (status = 403, description = "Cannot edit this tag", body = String, content_type = "text/plain"),
        (status = 404, description = "Tag not found", body = String, content_type = "text/plain"),
    ))]
pub async fn update_tag(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    viewer: Viewer,
    Json(request): Json<UpdateTag>,
) -> Result<Json<TagItem>, AppError> {
    let tag = visible_tag(&state.db, &viewer, id).await?;
    if !can_edit(&tag, &viewer) {
        return Err(AppError::Forbidden("cannot edit this tag".into()));
    }
    if tag.state == "approved" && !viewer.is_admin() {
        return Err(AppError::Forbidden(
            "only administrators can edit approved tags".into(),
        ));
    }

    let name = match request.name {
        Some(name) => Some(normalize_name(&name)?),
        None => None,
    };
    let category = match request.category {
        Some(category) => Some(normalize_category(Some(&category))?),
        None => None,
    };

    sqlx::query(
        "UPDATE tags SET \
             name = COALESCE(?1, name), \
             category = COALESCE(?2, category) \
         WHERE id = ?3",
    )
    .bind(name)
    .bind(category)
    .bind(id)
    .execute(&state.db)
    .await
    .map_err(|err| match err {
        sqlx::Error::Database(database) if database.is_unique_violation() => {
            AppError::BadRequest("tag name already exists".into())
        }
        other => AppError::Database(other),
    })?;

    let tag = visible_tag(&state.db, &viewer, id).await?;
    Ok(Json(tag_item(&state.db, tag).await?))
}

/// `DELETE /api/v2/tags/{id}`.
#[utoipa::path(delete, path = "/api/v1/tags/{id}", tag = "Tags",
    params(("id" = i64, Path, description = "Tag id")),
    responses(
        (status = 204, description = "Tag deleted"),
        (status = 403, description = "Cannot delete this tag", body = String, content_type = "text/plain"),
        (status = 404, description = "Tag not found", body = String, content_type = "text/plain"),
    ))]
pub async fn delete_tag(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    viewer: Viewer,
) -> Result<StatusCode, AppError> {
    let tag = visible_tag(&state.db, &viewer, id).await?;
    if !can_edit(&tag, &viewer) {
        return Err(AppError::Forbidden("cannot delete this tag".into()));
    }
    if tag.state == "approved" && !viewer.is_admin() {
        return Err(AppError::Forbidden(
            "only administrators can delete approved tags".into(),
        ));
    }
    sqlx::query("DELETE FROM tags WHERE id = ?1")
        .bind(id)
        .execute(&state.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/v2/tags/{id}/request`.
#[utoipa::path(post, path = "/api/v1/tags/{id}/request", tag = "Tags",
    params(("id" = i64, Path, description = "Tag id")),
    responses(
        (status = 200, description = "Tag submitted", body = TagItem),
        (status = 400, description = "Tag cannot be submitted", body = String, content_type = "text/plain"),
        (status = 403, description = "Cannot request this tag", body = String, content_type = "text/plain"),
    ))]
pub async fn request_tag_approval(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    viewer: Viewer,
) -> Result<Json<TagItem>, AppError> {
    let tag = visible_tag(&state.db, &viewer, id).await?;
    if tag.owner_id != viewer.user_id() {
        return Err(AppError::Forbidden("cannot request this tag".into()));
    }
    if tag.state != "personal" {
        return Err(AppError::BadRequest(
            "only personal tags can be submitted for approval".into(),
        ));
    }
    let exists: Option<i64> =
        sqlx::query_scalar("SELECT id FROM tags WHERE owner_id IS NULL AND name = ?1")
            .bind(&tag.name)
            .fetch_optional(&state.db)
            .await?;
    if exists.is_some() {
        return Err(AppError::BadRequest(format!(
            "global tag `{}` already exists",
            tag.name
        )));
    }

    sqlx::query("UPDATE tags SET state = 'pending' WHERE id = ?1")
        .bind(id)
        .execute(&state.db)
        .await?;
    let tag = visible_tag(&state.db, &viewer, id).await?;
    Ok(Json(tag_item(&state.db, tag).await?))
}

/// `POST /api/v2/tags/{id}/approve`.
#[utoipa::path(post, path = "/api/v1/tags/{id}/approve", tag = "Tags",
    params(("id" = i64, Path, description = "Tag id")),
    responses(
        (status = 200, description = "Tag approved", body = TagItem),
        (status = 400, description = "Tag is not pending", body = String, content_type = "text/plain"),
        (status = 403, description = "Administrator rights required", body = String, content_type = "text/plain"),
    ))]
pub async fn approve_tag(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    viewer: Viewer,
) -> Result<Json<TagItem>, AppError> {
    viewer.require_admin()?;
    let tag = visible_tag(&state.db, &viewer, id).await?;
    if tag.state != "pending" {
        return Err(AppError::BadRequest("tag is not pending".into()));
    }

    sqlx::query("UPDATE tags SET state = 'approved', owner_id = NULL WHERE id = ?1")
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(|err| match err {
            sqlx::Error::Database(database) if database.is_unique_violation() => {
                AppError::BadRequest(format!("global tag `{}` already exists", tag.name))
            }
            other => AppError::Database(other),
        })?;

    let tag = visible_tag(&state.db, &viewer, id).await?;
    Ok(Json(tag_item(&state.db, tag).await?))
}

/// `POST /api/v2/tags/{id}/reject`.
#[utoipa::path(post, path = "/api/v1/tags/{id}/reject", tag = "Tags",
    params(("id" = i64, Path, description = "Tag id")),
    responses(
        (status = 200, description = "Tag rejected", body = TagItem),
        (status = 400, description = "Tag is not pending", body = String, content_type = "text/plain"),
        (status = 403, description = "Administrator rights required", body = String, content_type = "text/plain"),
    ))]
pub async fn reject_tag(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    viewer: Viewer,
) -> Result<Json<TagItem>, AppError> {
    viewer.require_admin()?;
    let tag = visible_tag(&state.db, &viewer, id).await?;
    if tag.state != "pending" {
        return Err(AppError::BadRequest("tag is not pending".into()));
    }
    sqlx::query("UPDATE tags SET state = 'rejected' WHERE id = ?1")
        .bind(id)
        .execute(&state.db)
        .await?;
    crate::audit::record(
        &state.db,
        viewer.user_id(),
        "tag.reject",
        &tag.name,
        serde_json::json!({"id": tag.id}),
    )
    .await;
    let tag = visible_tag(&state.db, &viewer, id).await?;
    Ok(Json(tag_item(&state.db, tag).await?))
}

/// `GET /api/v2/tags/pending`.
#[utoipa::path(get, path = "/api/v1/tags/pending", tag = "Tags",
    responses(
        (status = 200, description = "Pending tags", body = Vec<TagItem>),
        (status = 403, description = "Administrator rights required", body = String, content_type = "text/plain"),
    ))]
pub async fn list_pending_tags(
    State(state): State<AppState>,
    viewer: Viewer,
) -> Result<Json<Vec<TagItem>>, AppError> {
    viewer.require_admin()?;
    let tags = sqlx::query_as::<_, Tag>("SELECT id, name, category, state, owner_id, created_at FROM tags WHERE state = 'pending' ORDER BY name")
    .fetch_all(&state.db)
    .await?;
    let mut items = Vec::with_capacity(tags.len());
    for tag in tags {
        items.push(tag_item(&state.db, tag).await?);
    }
    Ok(Json(items))
}

/// `POST /api/v2/tags/{id}/parents/{parent}`.
#[utoipa::path(post, path = "/api/v1/tags/{id}/parents/{parent}", tag = "Tags",
    params(
        ("id" = i64, Path, description = "Child tag id"),
        ("parent" = i64, Path, description = "Parent tag id"),
    ),
    responses(
        (status = 204, description = "Relation added"),
        (status = 400, description = "Cycle or self-parent", body = String, content_type = "text/plain"),
        (status = 403, description = "Cannot edit this tag", body = String, content_type = "text/plain"),
    ))]
pub async fn add_tag_parent(
    State(state): State<AppState>,
    Path((id, parent_id)): Path<(i64, i64)>,
    viewer: Viewer,
) -> Result<StatusCode, AppError> {
    let tag = visible_tag(&state.db, &viewer, id).await?;
    let parent = visible_tag(&state.db, &viewer, parent_id).await?;
    if !can_edit(&tag, &viewer) && !viewer.is_admin() {
        return Err(AppError::Forbidden("cannot edit this tag".into()));
    }
    if id == parent_id {
        return Err(AppError::BadRequest(
            "a tag cannot be its own parent".into(),
        ));
    }

    let cycle: Option<i64> = sqlx::query_scalar(
        "WITH RECURSIVE descendants(id) AS ( \
             SELECT child_id FROM tag_relations WHERE parent_id = ?1 \
             UNION \
             SELECT tag_relations.child_id FROM tag_relations \
             JOIN descendants ON tag_relations.parent_id = descendants.id \
         ) SELECT id FROM descendants WHERE id = ?2 LIMIT 1",
    )
    .bind(id)
    .bind(parent.id)
    .fetch_optional(&state.db)
    .await?;
    if cycle.is_some() {
        return Err(AppError::BadRequest(
            "this relation would create a cycle".into(),
        ));
    }

    sqlx::query("INSERT OR IGNORE INTO tag_relations (parent_id, child_id) VALUES (?1, ?2)")
        .bind(parent.id)
        .bind(id)
        .execute(&state.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /api/v2/tags/{id}/parents/{parent}`.
#[utoipa::path(delete, path = "/api/v1/tags/{id}/parents/{parent}", tag = "Tags",
    params(
        ("id" = i64, Path, description = "Child tag id"),
        ("parent" = i64, Path, description = "Parent tag id"),
    ),
    responses(
        (status = 204, description = "Relation removed"),
        (status = 403, description = "Cannot edit this tag", body = String, content_type = "text/plain"),
    ))]
pub async fn remove_tag_parent(
    State(state): State<AppState>,
    Path((id, parent_id)): Path<(i64, i64)>,
    viewer: Viewer,
) -> Result<StatusCode, AppError> {
    let tag = visible_tag(&state.db, &viewer, id).await?;
    if !can_edit(&tag, &viewer) && !viewer.is_admin() {
        return Err(AppError::Forbidden("cannot edit this tag".into()));
    }
    sqlx::query("DELETE FROM tag_relations WHERE parent_id = ?1 AND child_id = ?2")
        .bind(parent_id)
        .bind(id)
        .execute(&state.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Resolves a tag by name, preferring the approved global tag, then the
/// viewer's personal tag. Unknown names are created as personal tags (or as
/// approved tags for administrators).
/// Looks up an existing tag by name for this viewer.
async fn find_tag(pool: &SqlitePool, viewer: &Viewer, name: &str) -> Result<Option<Tag>, AppError> {
    let name = normalize_name(name)?;
    if let Some(tag) = sqlx::query_as::<_, Tag>(
        "SELECT id, name, category, state, owner_id, created_at FROM tags \
         WHERE owner_id IS NULL AND state = 'approved' AND name = ?1",
    )
    .bind(&name)
    .fetch_optional(pool)
    .await?
    {
        return Ok(Some(tag));
    }

    let Some(user_id) = viewer.user_id() else {
        return Ok(None);
    };
    Ok(sqlx::query_as::<_, Tag>(
        "SELECT id, name, category, state, owner_id, created_at FROM tags \
         WHERE owner_id = ?1 AND name = ?2",
    )
    .bind(user_id)
    .bind(&name)
    .fetch_optional(pool)
    .await?)
}

async fn resolve_tag(pool: &SqlitePool, viewer: &Viewer, name: &str) -> Result<Tag, AppError> {
    let name = normalize_name(name)?;
    if let Some(tag) = sqlx::query_as::<_, Tag>("SELECT id, name, category, state, owner_id, created_at FROM tags WHERE owner_id IS NULL AND state = 'approved' AND name = ?1")
    .bind(&name)
    .fetch_optional(pool)
    .await?
    {
        return Ok(tag);
    }

    if let Some(user_id) = viewer.user_id()
        && let Some(tag) = sqlx::query_as::<_, Tag>("SELECT id, name, category, state, owner_id, created_at FROM tags WHERE owner_id = ?1 AND name = ?2")
        .bind(user_id)
        .bind(&name)
        .fetch_optional(pool)
        .await?
    {
        return Ok(tag);
    }

    let user = viewer.require_user()?;
    let (state_name, owner_id, category) = if viewer.is_admin() {
        ("approved", None, "general")
    } else {
        ("personal", Some(user.id), "personal")
    };
    sqlx::query_as::<_, Tag>(
        "INSERT INTO tags (name, category, state, owner_id) VALUES (?1, ?2, ?3, ?4) \
         RETURNING id, name, category, state, owner_id, created_at",
    )
    .bind(&name)
    .bind(category)
    .bind(state_name)
    .bind(owner_id)
    .fetch_one(pool)
    .await
    .map_err(AppError::from)
}

pub(crate) async fn attach_media_tag_name(
    state: &AppState,
    album_hash: &str,
    media_hash: &str,
    tag_name: &str,
    viewer: &Viewer,
) -> Result<(), AppError> {
    viewer.require_user()?;
    let album = resolve_album(state, album_hash).await?;
    if !can_view_album(&state.db, viewer, album.id).await? {
        return Err(AppError::Forbidden("no access to this album".into()));
    }
    let media = resolve_media(state, &album, media_hash).await?;
    if media.hidden && !viewer.is_admin() {
        return Err(AppError::NotFound);
    }
    let tag = resolve_tag(&state.db, viewer, tag_name).await?;

    sqlx::query(
        "INSERT OR IGNORE INTO tag_targets (tag_id, media_id, scope) VALUES (?1, ?2, 'media')",
    )
    .bind(tag.id)
    .bind(media.id)
    .execute(&state.db)
    .await?;
    Ok(())
}

/// `POST|DELETE /api/v2/album/{album}/media/{media}/tag`.
#[utoipa::path(post, path = "/api/v1/album/{album}/media/{media}/tag", tag = "Tags",
    params(
        ("album" = String, Path, description = "Album hash"),
        ("media" = String, Path, description = "Media hash"),
        ("tag" = String, Query, description = "Tag name"),
        ("scope" = Option<String>, Query, description = "Must be media"),
    ),
    responses(
        (status = 204, description = "Tag attached"),
        (status = 403, description = "Authentication or album access required", body = String, content_type = "text/plain"),
    ))]
pub async fn attach_media_tag(
    State(state): State<AppState>,
    Path((album_hash, media_hash)): Path<(String, String)>,
    Query(query): Query<TagTargetQuery>,
    viewer: Viewer,
) -> Result<StatusCode, AppError> {
    if query.scope.as_deref().unwrap_or("media") != "media" {
        return Err(AppError::BadRequest(
            "media tags only support scope=media".into(),
        ));
    }
    attach_media_tag_name(&state, &album_hash, &media_hash, &query.tag, &viewer).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST|DELETE /api/v2/album/{album}/tag`.
#[utoipa::path(post, path = "/api/v1/album/{album}/tag", tag = "Tags",
    params(
        ("album" = String, Path, description = "Album hash"),
        ("tag" = String, Query, description = "Tag name"),
        ("scope" = Option<String>, Query, description = "album or subtree"),
    ),
    responses(
        (status = 204, description = "Tag attached"),
        (status = 403, description = "Authentication or album access required", body = String, content_type = "text/plain"),
    ))]
pub async fn attach_album_tag(
    State(state): State<AppState>,
    Path(album_hash): Path<String>,
    Query(query): Query<TagTargetQuery>,
    viewer: Viewer,
) -> Result<StatusCode, AppError> {
    viewer.require_user()?;
    let album = resolve_album(&state, &album_hash).await?;
    if !can_view_album(&state.db, &viewer, album.id).await? {
        return Err(AppError::Forbidden("no access to this album".into()));
    }
    let scope = query.scope.as_deref().unwrap_or("album");
    if !matches!(scope, "album" | "subtree") {
        return Err(AppError::BadRequest(
            "album tags support scope=album or scope=subtree".into(),
        ));
    }
    let tag = resolve_tag(&state.db, &viewer, &query.tag).await?;

    sqlx::query("INSERT OR IGNORE INTO tag_targets (tag_id, album_id, scope) VALUES (?1, ?2, ?3)")
        .bind(tag.id)
        .bind(album.id)
        .bind(scope)
        .execute(&state.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn detach_media_tag_name(
    state: &AppState,
    album_hash: &str,
    media_hash: &str,
    tag_name: &str,
    viewer: &Viewer,
) -> Result<(), AppError> {
    let album = resolve_album(state, album_hash).await?;
    if !can_view_album(&state.db, viewer, album.id).await? {
        return Err(AppError::Forbidden("no access to this album".into()));
    }
    let media = resolve_media(state, &album, media_hash).await?;
    if media.hidden && !viewer.is_admin() {
        return Err(AppError::NotFound);
    }
    let Some(tag) = find_tag(&state.db, viewer, tag_name).await? else {
        return Ok(());
    };
    sqlx::query("DELETE FROM tag_targets WHERE tag_id = ?1 AND media_id = ?2 AND scope = 'media'")
        .bind(tag.id)
        .bind(media.id)
        .execute(&state.db)
        .await?;
    Ok(())
}

/// Removes a tag from a media row.
#[utoipa::path(delete, path = "/api/v1/album/{album}/media/{media}/tag", tag = "Tags",
    params(
        ("album" = String, Path, description = "Album hash"),
        ("media" = String, Path, description = "Media hash"),
        ("tag" = String, Query, description = "Tag name"),
    ),
    responses((status = 204, description = "Tag detached")))]
pub async fn detach_media_tag(
    State(state): State<AppState>,
    Path((album_hash, media_hash)): Path<(String, String)>,
    Query(query): Query<TagTargetQuery>,
    viewer: Viewer,
) -> Result<StatusCode, AppError> {
    detach_media_tag_name(&state, &album_hash, &media_hash, &query.tag, &viewer).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Removes a tag from an album.
#[utoipa::path(delete, path = "/api/v1/album/{album}/tag", tag = "Tags",
    params(
        ("album" = String, Path, description = "Album hash"),
        ("tag" = String, Query, description = "Tag name"),
        ("scope" = Option<String>, Query, description = "album or subtree"),
    ),
    responses((status = 204, description = "Tag detached")))]
pub async fn detach_album_tag(
    State(state): State<AppState>,
    Path(album_hash): Path<String>,
    Query(query): Query<TagTargetQuery>,
    viewer: Viewer,
) -> Result<StatusCode, AppError> {
    let album = resolve_album(&state, &album_hash).await?;
    if !can_view_album(&state.db, &viewer, album.id).await? {
        return Err(AppError::Forbidden("no access to this album".into()));
    }
    let scope = query.scope.as_deref().unwrap_or("album");
    let Some(tag) = find_tag(&state.db, &viewer, &query.tag).await? else {
        return Ok(StatusCode::NO_CONTENT);
    };
    sqlx::query("DELETE FROM tag_targets WHERE tag_id = ?1 AND album_id = ?2 AND scope = ?3")
        .bind(tag.id)
        .bind(album.id)
        .bind(scope)
        .execute(&state.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn media_tag_items(
    state: &AppState,
    album_hash: &str,
    media_hash: &str,
    viewer: &Viewer,
) -> Result<Vec<TagItem>, AppError> {
    let album = resolve_album(state, album_hash).await?;
    if !can_view_album(&state.db, viewer, album.id).await? {
        return Err(AppError::Forbidden("no access to this album".into()));
    }
    let media = resolve_media(state, &album, media_hash).await?;
    if media.hidden && !viewer.is_admin() {
        return Err(AppError::NotFound);
    }

    let tags = sqlx::query_as::<_, Tag>(
        "SELECT DISTINCT tags.id, tags.name, tags.category, tags.state, tags.owner_id, tags.created_at \
         FROM tags JOIN tag_targets ON tag_targets.tag_id = tags.id \
         WHERE tag_targets.media_id = ?1 AND tag_targets.scope = 'media' \
         ORDER BY tags.name",
    )
    .bind(media.id)
    .fetch_all(&state.db)
    .await?;

    let mut items = Vec::new();
    for tag in tags {
        if viewer.is_admin() || tag.state == "approved" || tag.owner_id == viewer.user_id() {
            items.push(tag_item(&state.db, tag).await?);
        }
    }
    Ok(items)
}

/// `GET /api/v1/album/{album}/media/{media}/tags`.
#[utoipa::path(get, path = "/api/v1/album/{album}/media/{media}/tags", tag = "Tags",
    params(
        ("album" = String, Path, description = "Album hash"),
        ("media" = String, Path, description = "Media hash"),
    ),
    responses(
        (status = 200, description = "Tags attached to the media", body = Vec<TagItem>),
        (status = 403, description = "No access to this album", body = String, content_type = "text/plain"),
    ))]
pub async fn list_media_tags(
    State(state): State<AppState>,
    Path((album_hash, media_hash)): Path<(String, String)>,
    viewer: Viewer,
) -> Result<Json<Vec<TagItem>>, AppError> {
    Ok(Json(
        media_tag_items(&state, &album_hash, &media_hash, &viewer).await?,
    ))
}

/// `GET /api/v1/album/{album}/tags`.
#[utoipa::path(get, path = "/api/v1/album/{album}/tags", tag = "Tags",
    params(("album" = String, Path, description = "Album hash")),
    responses(
        (status = 200, description = "Tags attached to the album", body = Vec<TagItem>),
        (status = 403, description = "No access to this album", body = String, content_type = "text/plain"),
    ))]
pub async fn list_album_tags(
    State(state): State<AppState>,
    Path(album_hash): Path<String>,
    viewer: Viewer,
) -> Result<Json<Vec<TagItem>>, AppError> {
    let album = resolve_album(&state, &album_hash).await?;
    if !can_view_album(&state.db, &viewer, album.id).await? {
        return Err(AppError::Forbidden("no access to this album".into()));
    }

    let tags = sqlx::query_as::<_, Tag>(
        "SELECT DISTINCT tags.id, tags.name, tags.category, tags.state, tags.owner_id, tags.created_at          FROM tags JOIN tag_targets ON tag_targets.tag_id = tags.id          WHERE tag_targets.album_id = ?1          ORDER BY tags.name",
    )
    .bind(album.id)
    .fetch_all(&state.db)
    .await?;

    let mut items = Vec::new();
    for tag in tags {
        if viewer.is_admin() || tag.state == "approved" || tag.owner_id == viewer.user_id() {
            items.push(tag_item(&state.db, tag).await?);
        }
    }
    Ok(Json(items))
}
