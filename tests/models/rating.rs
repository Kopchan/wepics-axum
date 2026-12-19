//! Age-rating reference data and the legacy MySQL album seed.

use crate::common::test_pool;
use wepics_server::models::{AgeRating, RatingPreset};
use wepics_server::seed::{AGE_RATINGS, seed_age_ratings, sync_age_rating_references};

#[tokio::test]
async fn age_ratings_are_seeded_once_and_linked_to_levels() {
    let pool = test_pool().await;

    seed_age_ratings(&pool).await.unwrap();
    seed_age_ratings(&pool).await.unwrap();

    let ratings: Vec<AgeRating> = sqlx::query_as("SELECT * FROM age_ratings ORDER BY level, id")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(ratings.len(), AGE_RATINGS.len());
    assert_eq!(
        ratings
            .iter()
            .map(|rating| rating.code.as_str())
            .collect::<Vec<_>>(),
        vec!["G", "PG12", "R15", "R18", "R18G"]
    );
    assert_eq!(
        ratings
            .iter()
            .map(|rating| rating.level)
            .collect::<Vec<_>>(),
        vec![10, 20, 30, 40, 50]
    );
    assert_eq!(ratings[2].preset, RatingPreset::Blur);
    assert_eq!(ratings[4].preset, RatingPreset::Hide);
    assert_eq!(ratings[4].color.as_deref(), Some("#9e16ff"));

    // Rows imported with only the cached level get the entity relation.
    sqlx::query(
        "INSERT INTO albums (path_name, hash, sort_name, path, rating_level) \
         VALUES ('Rated', 'rated', 'rated', 'Rated', 40)",
    )
    .execute(&pool)
    .await
    .unwrap();
    sync_age_rating_references(&pool).await.unwrap();

    let linked: Option<i64> =
        sqlx::query_scalar("SELECT age_rating_id FROM albums WHERE hash = 'rated'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(linked, Some(ratings[3].id));
}

#[tokio::test]
async fn sync_skips_rows_with_pre_existing_foreign_key_violations() {
    let pool = test_pool().await;
    seed_age_ratings(&pool).await.unwrap();

    // The imported database contains orphan rows: deletion used to run with
    // foreign keys disabled. Updating such a row would make SQLite re-check its
    // old broken parent/album reference and fail the whole backfill.
    sqlx::query("PRAGMA foreign_keys = OFF")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO albums (path_name, hash, sort_name, path, parent_id, rating_level) \
         VALUES ('Orphan', 'orphan', 'orphan', 'Orphan', 999, 40)",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO media (name, hash, \"type\", album_id, rating_level) \
         VALUES ('orphan.jpg', 'orphan-m', 'image', 999, 40)",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("PRAGMA foreign_keys = ON")
        .execute(&pool)
        .await
        .unwrap();

    sync_age_rating_references(&pool).await.unwrap();

    let album_rating: Option<i64> =
        sqlx::query_scalar("SELECT age_rating_id FROM albums WHERE hash = 'orphan'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let media_rating: Option<i64> =
        sqlx::query_scalar("SELECT age_rating_id FROM media WHERE hash = 'orphan-m'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(album_rating, None);
    assert_eq!(media_rating, None);
}

#[tokio::test]
async fn legacy_mysql_order_levels_are_restored_by_hash_and_path() {
    let pool = test_pool().await;

    // A hash that exists in the legacy database.
    sqlx::query(
        "INSERT INTO albums (path_name, hash, sort_name, path) \
         VALUES ('lovecacao', '7qUfA6NDzAEvVnXDUNriv8uMf', 'lovecacao', 'Moe/Parsed/artstation/lovecacao')",
    )
    .execute(&pool)
    .await
    .unwrap();

    // The case-only duplicate of an Unsplash album uses another hash; the
    // migration falls back to the path for it.
    sqlx::query(
        "INSERT INTO albums (path_name, hash, sort_name, path) \
         VALUES ('1.Winter', 'lowercase-winter', '1.winter', 'unsplash/1.Winter')",
    )
    .execute(&pool)
    .await
    .unwrap();

    sqlx::raw_sql(include_str!("../../migrations/0010_album_order_levels.sql"))
        .execute(&pool)
        .await
        .unwrap();

    let by_hash: i64 = sqlx::query_scalar(
        "SELECT order_level FROM albums WHERE hash = '7qUfA6NDzAEvVnXDUNriv8uMf'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(by_hash, 10);

    let by_path: i64 =
        sqlx::query_scalar("SELECT order_level FROM albums WHERE hash = 'lowercase-winter'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(by_path, 1);
}
