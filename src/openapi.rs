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
        description = "Read-only library API: albums, media pages, metadata filters, \
                       signed file links, thumbnails and video transcodes. \
                       OpenAPI is generated from the handlers at build time; \
                       see the `filter` parameter for the Danbooru-style \
                       meta-filter syntax and accepted values."
    ),
    tags(
        (name = "Albums", description = "Album info, children and media previews"),
        (name = "Media", description = "Paginated media and single items"),
        (name = "Indexing", description = "Background index jobs and SSE progress"),
        (name = "Setups", description = "Public setup values such as age ratings"),
        (name = "Files", description = "Original files served through signed links"),
        (name = "Previews", description = "Generated thumbnails and video transcodes")
    ),
    paths(
        v1c::get_album,
        v1c::list_children,
        v1c::list_media,
        v1c::get_media,
        v1c::start_index,
        v1c::index_events,
        v1c::all_index_events,
        v1c::get_file,
        v1c::get_thumb,
        v1c::get_transcode,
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
