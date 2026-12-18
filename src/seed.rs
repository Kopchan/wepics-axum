//! Startup seeds for reference data.
//!
//! The legacy MySQL database shipped a fixed set of age ratings. Keeping the
//! seed here makes fresh installs usable without a manual SQL step while
//! `INSERT OR IGNORE` keeps existing rows untouched.

use sqlx::SqlitePool;

use crate::models::RatingPreset;

pub struct AgeRatingSeed {
    pub code: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub color: &'static str,
    pub level: i64,
    pub preset: RatingPreset,
}

/// The five ratings from the legacy `wepics.age_ratings` table.
pub const AGE_RATINGS: &[AgeRatingSeed] = &[
    AgeRatingSeed {
        code: "G",
        name: "General",
        description: "Anybody can view",
        color: "#00a74f",
        level: 10,
        preset: RatingPreset::Show,
    },
    AgeRatingSeed {
        code: "PG12",
        name: "Parental Guidance 12",
        description: "Mild violence or hints of romance",
        color: "#00afef",
        level: 20,
        preset: RatingPreset::Show,
    },
    AgeRatingSeed {
        code: "R15",
        name: "Restricted 15+",
        description: "More explicit scenes, blood, moderate violence",
        color: "#ed008d",
        level: 30,
        preset: RatingPreset::Blur,
    },
    AgeRatingSeed {
        code: "R18",
        name: "Restricted 18+",
        description: "Explicit sex, cruelty",
        color: "#ee151f",
        level: 40,
        preset: RatingPreset::Blur,
    },
    AgeRatingSeed {
        code: "R18G",
        name: "Restricted 18+ Graphic",
        description: "Extremely shocking or explicitly violent content",
        color: "#9e16ff",
        level: 50,
        preset: RatingPreset::Hide,
    },
];

/// Inserts the built-in age ratings when their codes are not present yet.
pub async fn seed_age_ratings(db: &SqlitePool) -> Result<(), sqlx::Error> {
    let mut tx = db.begin().await?;

    for rating in AGE_RATINGS {
        sqlx::query(
            "INSERT OR IGNORE INTO age_ratings \
                (code, name, description, color, level, preset) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )
        .bind(rating.code)
        .bind(rating.name)
        .bind(rating.description)
        .bind(rating.color)
        .bind(rating.level)
        .bind(rating.preset)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await
}

/// Links existing level-only rows to the seeded rating entities and fills a
/// missing cached level when only the relation is present.
pub async fn sync_age_rating_references(db: &SqlitePool) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE albums \
            SET age_rating_id = (SELECT id FROM age_ratings \
                                 WHERE level = albums.rating_level) \
          WHERE age_rating_id IS NULL AND rating_level IS NOT NULL \
            AND (parent_id IS NULL OR EXISTS ( \
                    SELECT 1 FROM albums parent WHERE parent.id = albums.parent_id \
                ))",
    )
    .execute(db)
    .await?;
    sqlx::query(
        "UPDATE albums \
            SET rating_level = (SELECT level FROM age_ratings \
                                WHERE id = albums.age_rating_id) \
          WHERE age_rating_id IS NOT NULL AND rating_level IS NULL \
            AND (parent_id IS NULL OR EXISTS ( \
                    SELECT 1 FROM albums parent WHERE parent.id = albums.parent_id \
                ))",
    )
    .execute(db)
    .await?;

    sqlx::query(
        "UPDATE media \
            SET age_rating_id = (SELECT id FROM age_ratings \
                                 WHERE level = media.rating_level) \
          WHERE age_rating_id IS NULL AND rating_level IS NOT NULL \
            AND EXISTS (SELECT 1 FROM albums album WHERE album.id = media.album_id)",
    )
    .execute(db)
    .await?;
    sqlx::query(
        "UPDATE media \
            SET rating_level = (SELECT level FROM age_ratings \
                                WHERE id = media.age_rating_id) \
          WHERE age_rating_id IS NOT NULL AND rating_level IS NULL \
            AND EXISTS (SELECT 1 FROM albums album WHERE album.id = media.album_id)",
    )
    .execute(db)
    .await?;

    Ok(())
}
