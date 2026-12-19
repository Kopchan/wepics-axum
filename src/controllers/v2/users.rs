//! `GET /api/v2/users`.

use axum::Json;
use axum::extract::State;

use crate::auth::{User, UserItem, Viewer};
use crate::error::AppError;
use crate::state::AppState;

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
