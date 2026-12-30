//! Partial `v1` API: album info, media pages, previews and originals.

mod access;
pub(crate) mod album;
mod auth;
mod file;
mod filter;
mod index;
pub(crate) mod media;
mod secure;
pub(crate) mod tags;
mod thumb;
mod transc;
pub mod types;
mod users;

pub use crate::auth::{AuthResponse, LoginRequest, SignupRequest, UserItem};
pub use access::{
    __path_delete_album_access, __path_list_album_access, __path_set_album_access, AccessItem,
    AccessRuleRequest, delete_album_access, list_album_access, set_album_access,
};
pub use album::AlbumPatch;
pub use album::{
    __path_get_album, __path_list_children, __path_resolve_album_route, __path_update_album,
    AlbumResolveItem, get_album, list_children, resolve_album_route, update_album,
};
pub use auth::{__path_login, __path_logout, __path_signup, login, logout, signup};
pub use file::{__path_get_file, get_file};
pub use index::{
    __path_all_index_events, __path_index_events, __path_index_status, __path_start_index,
    IndexResponse, all_index_events, index_events, index_status, start_index,
};
pub use media::MediaPatch;
pub use media::{
    __path_get_media, __path_list_media, __path_update_media, get_media, list_media, update_media,
};
pub use tags::{
    __path_add_tag_parent, __path_approve_tag, __path_attach_album_tag, __path_attach_media_tag,
    __path_create_tag, __path_delete_tag, __path_detach_album_tag, __path_detach_media_tag,
    __path_get_tag, __path_list_album_tags, __path_list_media_tags, __path_list_pending_tags,
    __path_list_recent_tags, __path_list_tags, __path_reject_tag, __path_remove_tag_parent,
    __path_request_tag_approval, __path_update_tag, NewTag, RecentTagQuery, TagItem, UpdateTag,
    add_tag_parent, approve_tag, attach_album_tag, attach_media_tag, create_tag, delete_tag,
    detach_album_tag, detach_media_tag, get_tag, list_album_tags, list_media_tags,
    list_pending_tags, list_recent_tags, list_tags, reject_tag, remove_tag_parent,
    request_tag_approval, update_tag,
};
pub use thumb::{__path_get_thumb, get_thumb};
pub use transc::{
    __path_get_transcode, __path_get_transcode_info, TranscodeInfoResponse, get_transcode,
    get_transcode_info,
};
pub use users::{
    __path_list_audit, __path_list_users, __path_update_me, __path_update_user, SelfPatch,
    UserPatch, list_audit, list_users, update_me, update_user,
};
