//! OpenAPI document and the interactive Swagger UI.

use utoipa::OpenApi;
use utoipa_swagger_ui::SwaggerUi;

use crate::controllers::setups;
use crate::controllers::v1 as v1c;
use crate::controllers::v1::types::{
    AlbumItem, AlbumStats, AlbumStatsPair, MediaAlbum, MediaItem, PaginateRes,
};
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
        v1c::resolve_album_route,
        v1c::list_media,
        v1c::get_media,
        v1c::update_media,
        v1c::start_index,
        v1c::index_events,
        v1c::all_index_events,
        v1c::index_status,
        v1c::get_file,
        v1c::get_thumb,
        v1c::get_transcode,
        v1c::get_transcode_info,
        v1c::signup,
        v1c::login,
        v1c::logout,
        v1c::list_users,
        v1c::list_audit,
        v1c::update_user,
        v1c::update_me,
        v1c::list_album_access,
        v1c::set_album_access,
        v1c::delete_album_access,
        v1c::list_tags,
        v1c::list_recent_tags,
        v1c::create_tag,
        v1c::get_tag,
        v1c::update_tag,
        v1c::delete_tag,
        v1c::request_tag_approval,
        v1c::approve_tag,
        v1c::reject_tag,
        v1c::list_pending_tags,
        v1c::add_tag_parent,
        v1c::remove_tag_parent,
        v1c::attach_media_tag,
        v1c::detach_media_tag,
        v1c::list_album_tags,
        v1c::list_media_tags,
        v1c::attach_album_tag,
        v1c::detach_album_tag,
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
        crate::hubs::indexer::IndexEvent,
        crate::hubs::indexer::IndexPhase,
        crate::hubs::indexer::IndexStatus,
        v1c::AlbumPatch,
        v1c::AlbumResolveItem,
        v1c::MediaPatch,
        v1c::TranscodeInfoResponse,
        v1c::UserItem,
        v1c::AuthResponse,
        v1c::SignupRequest,
        v1c::LoginRequest,
        v1c::AccessItem,
        v1c::AccessRuleRequest,
        v1c::TagItem,
        v1c::NewTag,
        v1c::UpdateTag,
        v1c::UserPatch,
        v1c::SelfPatch,
        crate::audit::AuditItem,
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
