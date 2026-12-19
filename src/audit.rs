//! Small audit trail for administrative mutations.

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::SqlitePool;
use utoipa::ToSchema;

use crate::error::AppError;

#[derive(Debug, Clone, Serialize, sqlx::FromRow, ToSchema)]
#[serde(rename_all = "camelCase")]
#[schema(rename_all = "camelCase")]
pub struct AuditItem {
    pub id: i64,
    pub user_id: Option<i64>,
    pub action: String,
    pub target: String,
    /// Raw JSON payload captured with the action.
    pub details: String,
    pub created_at: DateTime<Utc>,
}

/// Records an action. Audit failures never fail the operation itself.
pub async fn record(
    pool: &SqlitePool,
    user_id: Option<i64>,
    action: &str,
    target: &str,
    details: serde_json::Value,
) {
    let details = details.to_string();
    let _ = sqlx::query(
        "INSERT INTO audit_log (user_id, action, target, details) VALUES (?1, ?2, ?3, ?4)",
    )
    .bind(user_id)
    .bind(action)
    .bind(target)
    .bind(details)
    .execute(pool)
    .await;
}

pub async fn list(pool: &SqlitePool, limit: u32) -> Result<Vec<AuditItem>, AppError> {
    Ok(sqlx::query_as::<_, AuditItem>(
        "SELECT id, user_id, action, target, details, created_at FROM audit_log \
         ORDER BY id DESC LIMIT ?1",
    )
    .bind(i64::from(limit.clamp(1, 1000)))
    .fetch_all(pool)
    .await?)
}
