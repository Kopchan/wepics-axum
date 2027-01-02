//! Wepics desktop app on Rune.
//!
//! Local mode talks to the local Wepics server exclusively over IPC and reads
//! previews/files directly from disk; remote mode uses the REST/HTTPS API.
//! The media wall is laid out as a justified wall or shortest-column masonry.

mod api;
mod app;
mod config;
mod filters;
mod layout;
mod logging;
mod media;
mod models;
#[cfg(target_os = "windows")]
mod platform;
mod session;
mod sort;
mod ui;

pub(crate) use api::*;
pub(crate) use app::*;
pub(crate) use layout::*;
pub(crate) use media::*;
pub(crate) use models::*;
#[cfg(target_os = "windows")]
pub(crate) use platform::*;
pub(crate) use sort::*;
pub(crate) use ui::*;

pub(crate) use std::cell::Cell;
pub(crate) use std::collections::{HashMap, HashSet, VecDeque};
pub(crate) use std::path::PathBuf;
pub(crate) use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
pub(crate) use std::sync::{Arc, Condvar, Mutex};
pub(crate) use std::time::{Duration, Instant};

pub(crate) use session::{
    BreadcrumbChildSession, BreadcrumbSession, SavedPlacement, SessionFile, SessionStore,
    TabSession, WindowSession,
};

pub(crate) use rune::{
    Align, App, AppHandle, AppSpec, ClipboardContent, Curve, Cx, Easing, El, GrowthSpec, Icon,
    Image, ImageCache, Key, KeyEvent, LineCap, Player, PointerButton, ScrollSpec, Shape, Side, SurfaceFit,
    TextEdit, TextStyle, Titlebar, Transition, Tx, VirtualFill, Waker, WindowBackdrop,
    WindowOptions, WindowSpec, col, el, oklch, oklcha, row, text, text_input,
};
pub(crate) use serde::{Deserialize, Serialize};
pub(crate) use wepics_protocol::{RatingInfo, TranscodeEstimateInfo};

pub(crate) use filters::{
    FilterState, MEGAPIXELS_MAX, PIXELS_MAX, PROPORTION_MAX, PROPORTION_MIN, PROPORTION_STEP,
    RATIO_MAX, RATIO_PRESETS, RESOLUTION_PRESETS, RatingPolicy, SIZE_MAX_MB, format_megapixels_label,
    format_number, format_pixels_label, format_proportion, format_ratio_label, format_size_label,
    log_position, log_value, ratio_preset, resolution_preset,
};

const PAD_X: f32 = 24.0;
const PAD_Y: f32 = 16.0;
const CARD_MIN_SIZE: f32 = 120.0;
const CARD_MAX_SIZE: f32 = 1080.0;
const CARD_SLIDER_STEP: f32 = 2.0;
const CARD_BUTTON_STEP: f32 = 10.0;
const GAP: f32 = 14.0;
const TITLEBAR_H: f32 = 44.0;
const DEFAULT_TARGET: f32 = 240.0;
const TARGET_ROW_H: f32 = 240.0;
const MASONRY_STRIP_H: f32 = 480.0;
const MASONRY_BAND_W: f32 = 360.0;
const PAGE_LIMIT: u32 = 100;
const SERVER_SIZES: &[u32] = &[144, 240, 360, 480, 720, 1080];
const WORKERS: usize = 6;
const TAB_WIDTH: f32 = 176.0;
const UI_MOTION_SECS: f32 = 0.10;
const INDEX_POLL_SECS: f64 = 0.5;
const NEW_MEDIA_CHECK_SECS: f32 = 1.0;
const TOKEN_REFRESH_MARGIN_SECS: i64 = 30;
const TOKEN_EXP_CHECK_SECS: f64 = 5.0;
const MAX_CLIPBOARD_FILE_BYTES: i64 = 50 * 1024 * 1024;
const MEDIA_TAG_LIMIT: u32 = 200;
const RECENT_TAG_LIMIT: usize = 5;
const HISTORY_LIMIT: usize = 64;
const CLOSED_STACK_LIMIT: usize = 24;
const TITLEBAR_ICON_BUTTON: f32 = 28.0;
const TITLEBAR_ICON_GAP: f32 = 2.0;
fn main() {
    let _ = rune::set_app_icon(include_bytes!("../../../assets/icons/color/app256.png").to_vec());
    let cfg = match config::load() {
        Ok(cfg) => cfg,
        Err(err) => {
            eprintln!("Wepics App configuration error: {err}");
            std::process::exit(1);
        }
    };
    let _log_guards = match logging::init(&cfg.log) {
        Ok(guards) => guards,
        Err(err) => {
            eprintln!("Wepics App logging error: {err}");
            std::process::exit(1);
        }
    };
    tracing::info!(
        target: "core",
        version = env!("CARGO_PKG_VERSION"),
        mode = ?cfg.app.mode,
        album = %cfg.app.album,
        config = %cfg.path.config.display(),
        logs = %cfg.path.logs.display(),
        session = %cfg.path.session.display(),
        "app starting"
    );
    let connection = AppConnection::from_config(&cfg);
    match &connection.backend {
        Backend::Local { endpoint } => {
            tracing::info!(target: "ipc", endpoint = %endpoint, "local IPC backend");
        }
        Backend::Remote {
            base,
            video_base,
            insecure,
        } => {
            tracing::info!(
                target: "http",
                url = %base,
                video_url = %video_base,
                insecure,
                "remote REST backend"
            );
        }
    }
    let store = SessionStore::from_path(cfg.path.session.clone());
    let mut loaded = store.load();
    let show_debug = loaded
        .show_debug
        .unwrap_or_else(|| std::env::var("WEPICS_DEBUG_OVERLAY").as_deref() != Ok("0"));
    let show_hidden = loaded.show_hidden.unwrap_or(false);
    let recent_tags = std::mem::take(&mut loaded.recent_tags);
    let mut active_window = loaded.active_window.take();
    let override_album = config::album_overridden();
    let mut windows = if override_album {
        let previous = loaded.windows.first().cloned();
        let mut primary = fresh_window_session("main".to_string(), &connection.initial_album);
        if let Some(previous) = previous {
            primary.placement = previous.placement;
            if previous.backdrop.is_some() {
                primary.backdrop = previous.backdrop;
            }
        }
        active_window = Some("main".to_string());
        vec![primary]
    } else {
        std::mem::take(&mut loaded.windows)
    };
    if !override_album {
        normalize_loaded_windows(&mut windows, &mut active_window, &connection.initial_album);
    }
    let registry_windows = windows.clone();
    let shared = AppShared::new(
        connection,
        store,
        show_debug,
        show_hidden,
        recent_tags,
        &registry_windows,
        active_window,
    );
    let primary = windows.remove(0);
    let extras = windows;
    let primary_key = primary.key.clone();
    let mut app = build_window_app(shared.clone(), primary, &primary_key, None);
    if !extras.is_empty() {
        let shared_ready = shared.clone();
        let once = Arc::new(AtomicBool::new(false));
        app = app.on_ready(move |_| {
            if once.swap(true, Ordering::SeqCst) {
                return;
            }
            AppShared::restore_extra_windows(shared_ready.clone(), &extras);
        });
    }
    app.run();
}

#[cfg(test)]
mod tests;
