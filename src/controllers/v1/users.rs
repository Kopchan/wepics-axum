//! `GET /api/v1/users` and profile endpoints.

use axum::Json;
use axum::extract::{Path, Query, State};
use serde::Deserialize;
use utoipa::ToSchema;

use crate::audit::AuditItem;
use crate::auth::{User, UserItem, UserRole, Viewer, hash_password};
use crate::error::AppError;
use crate::state::AppState;

#[derive(Debug, Deserialize)]
pub struct AuditQuery {
    pub limit: Option<u32>,
}

#[utoipa::path(get, path = "/api/v1/users", tag = "Users",
    responses(
        (status = 200, description = "Accounts", body = Vec<UserItem>),
        (status = 403, description = "Administrator rights required", body = String, content_type = "text/plain"),
    ))]
pub async fn list_users(
    State(state): State<AppState>,
    viewer: Viewer,
) -> Result<Json<Vec<UserItem>>, AppError> {
    viewer.require_admin()?;
    let users = sqlx::query_as::<_, User>(
        "SELECT id, login, nickname, role, created_at FROM users ORDER BY login",
    )
    .fetch_all(&state.db)
    .await?;
    Ok(Json(users.into_iter().map(UserItem::from).collect()))
}

/// `GET /api/v1/users/audit` - latest administrative actions.
#[utoipa::path(get, path = "/api/v1/users/audit", tag = "Users",
    params(("limit" = Option<u32>, Query, description = "Maximum number of entries")),
    responses(
        (status = 200, description = "Audit entries", body = Vec<AuditItem>),
        (status = 403, description = "Administrator rights required", body = String, content_type = "text/plain"),
    ))]
pub async fn list_audit(
    State(state): State<AppState>,
    viewer: Viewer,
    Query(query): Query<AuditQuery>,
) -> Result<Json<Vec<AuditItem>>, AppError> {
    viewer.require_admin()?;
    Ok(Json(
        crate::audit::list(&state.db, query.limit.unwrap_or(200)).await?,
    ))
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UserPatch {
    pub role: Option<UserRole>,
    pub nickname: Option<String>,
    pub password: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SelfPatch {
    pub nickname: Option<String>,
    pub password: Option<String>,
}

fn check_nickname(nickname: String) -> Result<String, AppError> {
    let nickname = nickname.trim().to_string();
    if nickname.is_empty() || nickname.chars().count() > 64 {
        return Err(AppError::field(
            "nickname",
            "nickname must be between 1 and 64 characters",
        ));
    }
    Ok(nickname)
}

fn check_password(password: String) -> Result<String, AppError> {
    if password.chars().count() < 8 {
        return Err(AppError::field(
            "password",
            "password must be at least 8 characters",
        ));
    }
    Ok(password)
}

/// `PATCH /api/v1/users/{id}` - administrator changes a role, nickname or password.
#[utoipa::path(patch, path = "/api/v1/users/{id}", tag = "Users",
    params(("id" = i64, Path, description = "User id")),
    request_body = UserPatch,
    responses(
        (status = 200, description = "Updated user", body = UserItem),
        (status = 403, description = "Administrator rights required", body = String, content_type = "text/plain"),
        (status = 404, description = "User not found", body = String, content_type = "text/plain"),
        (status = 409, description = "Cannot remove administrator rights from yourself", body = String, content_type = "text/plain"),
        (status = 422, description = "Field validation errors"),
    ))]
pub async fn update_user(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    viewer: Viewer,
    Json(patch): Json<UserPatch>,
) -> Result<Json<UserItem>, AppError> {
    viewer.require_admin()?;

    let target = sqlx::query_as::<_, User>(
        "SELECT id, login, nickname, role, created_at FROM users WHERE id = ?1",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::NotFound)?;

    if viewer.user_id() == Some(id) && patch.role == Some(UserRole::User) {
        return Err(AppError::Conflict(
            "cannot remove administrator rights from yourself".into(),
        ));
    }

    let nickname = match patch.nickname {
        Some(nickname) => check_nickname(nickname)?,
        None => target.nickname,
    };
    let role = patch.role.unwrap_or(target.role);
    let password_hash = match patch.password {
        Some(password) => Some(hash_password(&check_password(password)?)?),
        None => None,
    };

    sqlx::query(
        "UPDATE users SET nickname = ?1, role = ?2, \
         password_hash = COALESCE(?3, password_hash) WHERE id = ?4",
    )
    .bind(&nickname)
    .bind(role)
    .bind(&password_hash)
    .bind(id)
    .execute(&state.db)
    .await?;

    crate::audit::record(
        &state.db,
        viewer.user_id(),
        "user.update",
        &target.login,
        serde_json::json!({"role": role, "nickname": nickname.clone(), "passwordChanged": password_hash.is_some()}),
    )
    .await;

    Ok(Json(UserItem {
        id: target.id,
        login: target.login,
        nickname,
        is_admin: role.is_admin(),
    }))
}

/// `PATCH /api/v1/users/me` - the current user edits their own nickname/password.
#[utoipa::path(patch, path = "/api/v1/users/me", tag = "Users",
    request_body = SelfPatch,
    responses(
        (status = 200, description = "Updated profile", body = UserItem),
        (status = 401, description = "Authentication required", body = String, content_type = "text/plain"),
        (status = 422, description = "Field validation errors"),
    ))]
pub async fn update_me(
    State(state): State<AppState>,
    viewer: Viewer,
    Json(patch): Json<SelfPatch>,
) -> Result<Json<UserItem>, AppError> {
    let user = viewer.require_user()?.clone();

    let nickname = match patch.nickname {
        Some(nickname) => check_nickname(nickname)?,
        None => user.nickname.clone(),
    };
    let password_hash = match patch.password {
        Some(password) => Some(hash_password(&check_password(password)?)?),
        None => None,
    };

    sqlx::query(
        "UPDATE users SET nickname = ?1, password_hash = COALESCE(?2, password_hash) \
         WHERE id = ?3",
    )
    .bind(&nickname)
    .bind(&password_hash)
    .bind(user.id)
    .execute(&state.db)
    .await?;

    crate::audit::record(
        &state.db,
        Some(user.id),
        "user.update.self",
        &user.login,
        serde_json::json!({"nickname": nickname.clone(), "passwordChanged": password_hash.is_some()}),
    )
    .await;

    Ok(Json(UserItem {
        id: user.id,
        login: user.login,
        nickname,
        is_admin: user.role.is_admin(),
    }))
}
