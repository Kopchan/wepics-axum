//! Per-user album ACL: `/api/v2/album/{hash}/access`.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::auth::Viewer;
use crate::error::AppError;
use crate::resolvers::resolve_album;
use crate::state::AppState;

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
#[schema(rename_all = "camelCase")]
pub struct AccessItem {
    pub user_id: i64,
    pub login: String,
    pub nickname: String,
    pub allow: bool,
    pub recursive: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AccessRuleRequest {
    pub user_id: i64,
    pub allow: bool,
    #[serde(default)]
    pub recursive: bool,
}

#[utoipa::path(get, path = "/api/v1/album/{hash}/access", tag = "Access",
    params(("hash" = String, Path, description = "Album hash")),
    responses(
        (status = 200, description = "Access rules", body = Vec<AccessItem>),
        (status = 403, description = "Administrator rights required", body = String, content_type = "text/plain"),
        (status = 404, description = "Album not found", body = String, content_type = "text/plain"),
    ))]
pub async fn list_album_access(
    State(state): State<AppState>,
    Path(hash): Path<String>,
    viewer: Viewer,
) -> Result<Json<Vec<AccessItem>>, AppError> {
    viewer.require_admin()?;
    let album = resolve_album(&state, &hash).await?;

    let rows = sqlx::query_as::<_, (i64, String, String, bool, bool)>(
        "SELECT album_acl.user_id, users.login, users.nickname, album_acl.allow, album_acl.recursive \
         FROM album_acl JOIN users ON users.id = album_acl.user_id \
         WHERE album_acl.album_id = ?1 ORDER BY users.login",
    )
    .bind(album.id)
    .fetch_all(&state.db)
    .await?;

    Ok(Json(
        rows.into_iter()
            .map(|(user_id, login, nickname, allow, recursive)| AccessItem {
                user_id,
                login,
                nickname,
                allow,
                recursive,
            })
            .collect(),
    ))
}

#[utoipa::path(post, path = "/api/v1/album/{hash}/access", tag = "Access",
    params(("hash" = String, Path, description = "Album hash")),
    request_body = AccessRuleRequest,
    responses(
        (status = 200, description = "Access rule saved", body = AccessItem),
        (status = 400, description = "Unknown user", body = String, content_type = "text/plain"),
        (status = 403, description = "Administrator rights required", body = String, content_type = "text/plain"),
        (status = 404, description = "Album not found", body = String, content_type = "text/plain"),
    ))]
pub async fn set_album_access(
    State(state): State<AppState>,
    Path(hash): Path<String>,
    viewer: Viewer,
    Json(request): Json<AccessRuleRequest>,
) -> Result<Json<AccessItem>, AppError> {
    viewer.require_admin()?;
    let album = resolve_album(&state, &hash).await?;

    let user: Option<(String, String)> =
        sqlx::query_as("SELECT login, nickname FROM users WHERE id = ?1")
            .bind(request.user_id)
            .fetch_optional(&state.db)
            .await?;
    let Some((login, nickname)) = user else {
        return Err(AppError::BadRequest(format!(
            "unknown user id {}",
            request.user_id
        )));
    };

    sqlx::query(
        "INSERT INTO album_acl (album_id, user_id, allow, recursive) VALUES (?1, ?2, ?3, ?4) \
         ON CONFLICT(album_id, user_id) DO UPDATE SET allow = excluded.allow, recursive = excluded.recursive",
    )
    .bind(album.id)
    .bind(request.user_id)
    .bind(request.allow)
    .bind(request.recursive)
    .execute(&state.db)
    .await?;

    crate::audit::record(
        &state.db,
        viewer.user_id(),
        "album.access.set",
        &hash,
        serde_json::json!({
            "userId": request.user_id,
            "allow": request.allow,
            "recursive": request.recursive,
        }),
    )
    .await;

    Ok(Json(AccessItem {
        user_id: request.user_id,
        login,
        nickname,
        allow: request.allow,
        recursive: request.recursive,
    }))
}

#[utoipa::path(delete, path = "/api/v1/album/{hash}/access/{user_id}", tag = "Access",
    params(
        ("hash" = String, Path, description = "Album hash"),
        ("user_id" = i64, Path, description = "User id"),
    ),
    responses(
        (status = 204, description = "Access rule removed"),
        (status = 403, description = "Administrator rights required", body = String, content_type = "text/plain"),
        (status = 404, description = "Album not found", body = String, content_type = "text/plain"),
    ))]
pub async fn delete_album_access(
    State(state): State<AppState>,
    Path((hash, user_id)): Path<(String, i64)>,
    viewer: Viewer,
) -> Result<StatusCode, AppError> {
    viewer.require_admin()?;
    let album = resolve_album(&state, &hash).await?;

    sqlx::query("DELETE FROM album_acl WHERE album_id = ?1 AND user_id = ?2")
        .bind(album.id)
        .bind(user_id)
        .execute(&state.db)
        .await?;

    crate::audit::record(
        &state.db,
        viewer.user_id(),
        "album.access.delete",
        &hash,
        serde_json::json!({"userId": user_id}),
    )
    .await;

    Ok(StatusCode::NO_CONTENT)
}
