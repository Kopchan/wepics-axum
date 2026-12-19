use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use utoipa::ToSchema;

/// Hash used in URLs to address the root album: `/api/albums/root`.
pub const ROOT_ALBUM_HASH: &str = "root";

/// Effective access level of an album.
///
/// `Inherit` means "use the closest ancestor that is not `Inherit`". The
/// default is `Inherit`, so the root album is `Public` unless changed.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, sqlx::Type, ToSchema,
)]
#[serde(rename_all = "lowercase")]
#[schema(rename_all = "lowercase")]
#[sqlx(rename_all = "lowercase")]
pub enum AlbumAccess {
    #[default]
    Inherit,
    Private,
    Members,
    Public,
}

impl AlbumAccess {
    /// Whether this access level is enough for a viewer.
    pub fn allows(self, authenticated: bool, is_admin: bool) -> bool {
        match self {
            Self::Public => true,
            Self::Members => authenticated,
            Self::Private => is_admin,
            Self::Inherit => true,
        }
    }
}

/// A folder that groups media. Albums can be nested via `parent_id`.
#[derive(Debug, Clone, PartialEq, Eq, FromRow, Serialize, Deserialize)]
pub struct Album {
    pub id: i64,
    /// Displayed segment in breadcrumbs and lists. Defaults to the folder name
    /// on first indexing but can be changed independently of the folder.
    pub path_name: String,
    pub hash: String,
    /// `None` for root albums.
    pub parent_id: Option<i64>,
    /// Directory relative to the media root, `/`-separated; empty for root.
    ///
    /// This is the folder an album was discovered in, so it stays stable when
    /// the album is renamed or its URL hash changes. Internal.
    #[serde(skip_serializing, default)]
    pub path: String,
    /// Canonical URL name; `None` until an admin sets one.
    pub alias: Option<String>,
    /// JSON array of former aliases. Internal; the client sees `old_aliases`.
    #[serde(skip_serializing, default)]
    pub old_aliases: String,
    /// Age-rating level, matching the client's rating presets.
    pub rating_level: Option<i64>,
    /// Manual position used by `asort=order`; `0` means "not set".
    pub order_level: i64,
    /// Access rule for this album; `Inherit` walks up to the parent.
    pub access: AlbumAccess,
    /// Hidden albums stay out of lists and nested previews but can still be
    /// opened by hash or alias.
    pub hidden: bool,
    /// Optional display title; falls back to `path_name` when absent.
    pub title: Option<String>,
    /// Optional Markdown description.
    pub description: Option<String>,
    /// Natural-sort key derived from `path_name`; internal, never sent to
    /// clients.
    ///
    /// Writers must call [`crate::models::natural_sort_key`] and store the
    /// result here: `ORDER BY sort_name` is what makes `album2` sort before
    /// `album10`.
    #[serde(skip_serializing, default)]
    pub sort_name: String,
    /// When the album's contents were last scanned; `None` until indexed.
    pub indexed_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl Album {
    /// Display title: the explicit `title`, or the breadcrumb segment.
    pub fn display_title(&self) -> &str {
        self.title.as_deref().unwrap_or(&self.path_name)
    }
}
