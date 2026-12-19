//! OpenAPI document and the interactive Swagger UI.

use utoipa::OpenApi;
use utoipa_swagger_ui::SwaggerUi;

use crate::controllers::setups;
use crate::controllers::v1 as v1c;
use crate::controllers::v1::types::{
    AlbumItem, AlbumStats, AlbumStatsPair, MediaAlbum, MediaItem, PaginateRes,
};
use crate::controllers::v2 as v2c;
use crate::models::MediaType;

/// The complete `/api/v1`, `/file/v1`, `/thumb/v1` and `/transc/v1` schema.
#[derive(OpenApi)]
#[openapi(
    info(
        title = "Wepics Server API",
        version = env!("CARGO_PKG_VERSION"),
        description = "Library API: albums, media pages, metadata filters, accounts, \
                       album access rules, tags, signed file links, thumbnails \
                       and video transcodes. OpenAPI is generated from the \
                       handlers at build time; see the `filter` parameter for \
                       the Danbooru-style meta-filter syntax."
    ),
    tags(
        (name = "Albums", description = "Album info, children and media previews"),
        (name = "Media", description = "Paginated media and single items"),
        (name = "Auth", description = "Registration, login and logout"),
        (name = "Users", description = "Account administration"),
        (name = "Access", description = "Per-user album access rules"),
        (name = "Tags", description = "Tag CRUD, moderation and attachments"),
        (name = "Indexing", description = "Background index jobs and SSE progress"),
        (name = "Setups", description = "Public setup values such as age ratings"),
        (name = "Files", description = "Original files served through signed links"),
        (name = "Previews", description = "Generated thumbnails and video transcodes")
    ),
    paths(
        v1c::get_album,
        v1c::update_album,
        v1c::list_children,
        v1c::list_media,
        v1c::get_media,
        v1c::start_index,
        v1c::index_events,
        v1c::all_index_events,
        v1c::get_file,
        v1c::get_thumb,
        v1c::get_transcode,
        v2c::signup,
        v2c::login,
        v2c::logout,
        v2c::list_users,
        v2c::list_album_access,
        v2c::set_album_access,
        v2c::delete_album_access,
        v2c::list_tags,
        v2c::create_tag,
        v2c::get_tag,
        v2c::update_tag,
        v2c::delete_tag,
        v2c::request_tag_approval,
        v2c::approve_tag,
        v2c::reject_tag,
        v2c::list_pending_tags,
        v2c::add_tag_parent,
        v2c::remove_tag_parent,
        v2c::attach_media_tag,
        v2c::detach_media_tag,
        v2c::list_album_tags,
        v2c::list_media_tags,
        v2c::attach_album_tag,
        v2c::detach_album_tag,
        setups::get_setups,
        setups::get_ratings
    ),
    components(schemas(
        MediaType,
        MediaItem,
        MediaAlbum,
        AlbumItem,
        AlbumStats,
        AlbumStatsPair,
        PaginateRes<MediaItem>,
        PaginateRes<AlbumItem>,
        v1c::IndexResponse,
        v1c::AlbumPatch,
        v2c::UserItem,
        v2c::AuthResponse,
        v2c::SignupRequest,
        v2c::LoginRequest,
        v2c::AccessItem,
        v2c::AccessRuleRequest,
        v2c::TagItem,
        v2c::NewTag,
        v2c::UpdateTag,
        crate::models::AlbumAccess,
        setups::RatingItem,
        setups::Setups,
        setups::SetupsResponse
    ))
)]
pub struct ApiDoc;

/// The OpenAPI document, without the empty license object `utoipa` adds when
/// no license is configured.
pub fn document() -> utoipa::openapi::OpenApi {
    let mut document = ApiDoc::openapi();
    document.info.license = None;
    document
}

/// Swagger UI at `/api/docs` with the spec served at `/api/openapi.json`.
pub fn swagger_ui() -> SwaggerUi {
    SwaggerUi::new("/api/docs").url("/api/openapi.json", document())
}
