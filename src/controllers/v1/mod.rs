//! Partial `v1` API: album info, media pages, previews and originals.

mod album;
mod file;
mod filter;
mod index;
mod media;
mod secure;
mod thumb;
mod transc;
pub mod types;

pub use album::AlbumPatch;
pub use album::{
    __path_get_album, __path_list_children, __path_update_album, get_album, list_children,
    update_album,
};
pub use file::{__path_get_file, get_file};
pub use index::{
    __path_all_index_events, __path_index_events, __path_start_index, IndexResponse,
    all_index_events, index_events, start_index,
};
pub use media::{__path_get_media, __path_list_media, get_media, list_media};
pub use thumb::{__path_get_thumb, get_thumb};
pub use transc::{__path_get_transcode, get_transcode};
