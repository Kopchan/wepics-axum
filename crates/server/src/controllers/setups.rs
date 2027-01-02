//! Public setup values used by the client.
//!
//! `/api/v1/setups` mirrors the legacy server's top-level setups response.
//! The age ratings are also available as a plain collection for callers that
//! only need the entities.

use axum::Json;
use axum::extract::State;
use serde::Serialize;
use utoipa::ToSchema;

use crate::error::AppError;
use crate::models::{AgeRating, RatingPreset};
use crate::state::AppState;

/// An age rating as the client expects it.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RatingItem {
    pub id: i64,
    pub code: String,
    pub name: String,
    pub description: Option<String>,
    pub color: Option<String>,
    pub level: i64,
    pub preset: RatingPreset,
}

impl From<AgeRating> for RatingItem {
    fn from(rating: AgeRating) -> Self {
        Self {
            id: rating.id,
            code: rating.code,
            name: rating.name,
            description: rating.description,
            color: rating.color,
            level: rating.level,
            preset: rating.preset,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Setups {
    pub age_ratings: Vec<RatingItem>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SetupsResponse {
    pub setups: Setups,
}

async fn load_ratings(state: &AppState) -> Result<Vec<RatingItem>, AppError> {
    let ratings = sqlx::query_as::<_, AgeRating>(
        "SELECT id, code, name, description, color, level, preset, created_at, updated_at \
           FROM age_ratings ORDER BY level, id",
    )
    .fetch_all(&state.db)
    .await?;

    Ok(ratings.into_iter().map(RatingItem::from).collect())
}

/// `GET /api/v1/setups` - public setup values, including age ratings.
#[utoipa::path(
    get,
    path = "/api/v1/setups",
    tag = "Setups",
    description = "Public setup values, including the age-rating entities.",
    responses(
        (status = 200, description = "Setup values", body = SetupsResponse),
        (status = 500, description = "Database error", body = String, content_type = "text/plain"),
    )
)]
pub async fn get_setups(State(state): State<AppState>) -> Result<Json<SetupsResponse>, AppError> {
    Ok(Json(SetupsResponse {
        setups: Setups {
            age_ratings: load_ratings(&state).await?,
        },
    }))
}

/// `GET /api/v1/setups/ratings` - just the age-rating entities.
#[utoipa::path(
    get,
    path = "/api/v1/setups/ratings",
    tag = "Setups",
    description = "Age-rating entities in level order.",
    responses(
        (status = 200, description = "Age ratings", body = Vec<RatingItem>),
        (status = 500, description = "Database error", body = String, content_type = "text/plain"),
    )
)]
pub async fn get_ratings(State(state): State<AppState>) -> Result<Json<Vec<RatingItem>>, AppError> {
    Ok(Json(load_ratings(&state).await?))
}
