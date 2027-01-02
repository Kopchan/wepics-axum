use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use utoipa::ToSchema;

/// How a rating should be presented while browsing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, ToSchema)]
#[serde(rename_all = "lowercase")]
#[schema(rename_all = "lowercase")]
#[sqlx(rename_all = "lowercase")]
pub enum RatingPreset {
    Show,
    Blur,
    Hide,
}

/// An age rating that albums and media can point at.
///
/// The rows mirror the legacy MySQL `age_ratings` table. `level` is the numeric
/// value stored in `albums.rating_level` and `media.rating_level`, so both the
/// entity relation and the existing cached level stay consistent.
#[derive(Debug, Clone, PartialEq, Eq, FromRow, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
#[schema(rename_all = "camelCase")]
pub struct AgeRating {
    pub id: i64,
    pub code: String,
    pub name: String,
    pub description: Option<String>,
    pub color: Option<String>,
    pub level: i64,
    pub preset: RatingPreset,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}
