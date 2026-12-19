//! Version 2 API: authentication, users, album access and tags.

pub mod access;
pub mod auth;
pub mod tags;
pub mod users;

pub use crate::auth::{AuthResponse, LoginRequest, SignupRequest, UserItem};
pub use access::{
    __path_delete_album_access, __path_list_album_access, __path_set_album_access, AccessItem,
    AccessRuleRequest, delete_album_access, list_album_access, set_album_access,
};
pub use auth::{__path_login, __path_logout, __path_signup, login, logout, signup};
pub use tags::{
    __path_add_tag_parent, __path_approve_tag, __path_attach_album_tag, __path_attach_media_tag,
    __path_create_tag, __path_delete_tag, __path_detach_album_tag, __path_detach_media_tag,
    __path_get_tag, __path_list_album_tags, __path_list_media_tags, __path_list_pending_tags,
    __path_list_tags, __path_reject_tag, __path_remove_tag_parent, __path_request_tag_approval,
    __path_update_tag, add_tag_parent, approve_tag, attach_album_tag, attach_media_tag, create_tag,
    delete_tag, detach_album_tag, detach_media_tag, get_tag, list_album_tags, list_media_tags,
    list_pending_tags, list_tags, reject_tag, remove_tag_parent, request_tag_approval, update_tag,
};
pub use tags::{NewTag, TagItem, UpdateTag};
pub use users::{__path_list_users, list_users};
