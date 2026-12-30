//! Wepics desktop app on Rune.
//!
//! Local mode talks to the local Wepics server exclusively over IPC and reads
//! previews/files directly from disk; remote mode uses the REST/HTTPS API.
//! The media wall is laid out as a justified wall or shortest-column masonry.

mod config;
mod filters;
mod logging;
mod session;

use std::cell::Cell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use session::{
    BreadcrumbChildSession, BreadcrumbSession, SavedPlacement, SessionFile, SessionStore,
    TabSession, WindowSession,
};

use rune::{
    Align, App, AppHandle, AppSpec, ClipboardContent, Curve, Cx, Easing, El, GrowthSpec, Icon,
    Image, ImageCache, Key, KeyEvent, LineCap, Player, PointerButton, ScrollSpec, Shape, Side, SurfaceFit,
    TextEdit, TextStyle, Titlebar, Transition, Tx, VirtualFill, Waker, WindowBackdrop,
    WindowOptions, WindowSpec, col, el, oklch, oklcha, row, text, text_input,
};
use serde::{Deserialize, Serialize};
use wepics_protocol::{RatingInfo, TranscodeEstimateInfo};

use filters::{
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
pub const FILTER_EDIT_COUNT: usize = 18;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FilterNumberField {
    SizeMin = 0,
    SizeMax = 1,
    MpMin = 2,
    MpMax = 3,
    WidthMin = 4,
    WidthMax = 5,
    HeightMin = 6,
    HeightMax = 7,
    LongSideMin = 8,
    LongSideMax = 9,
    ShortSideMin = 10,
    ShortSideMax = 11,
    RatioMin = 12,
    RatioMax = 13,
    ProportionWidthMin = 14,
    ProportionWidthMax = 15,
    ProportionHeightMin = 16,
    ProportionHeightMax = 17,
}

impl FilterNumberField {
    const ALL: [Self; FILTER_EDIT_COUNT] = [
        Self::SizeMin,
        Self::SizeMax,
        Self::MpMin,
        Self::MpMax,
        Self::WidthMin,
        Self::WidthMax,
        Self::HeightMin,
        Self::HeightMax,
        Self::LongSideMin,
        Self::LongSideMax,
        Self::ShortSideMin,
        Self::ShortSideMax,
        Self::RatioMin,
        Self::RatioMax,
        Self::ProportionWidthMin,
        Self::ProportionWidthMax,
        Self::ProportionHeightMin,
        Self::ProportionHeightMax,
    ];

    fn is_high(self) -> bool {
        matches!(
            self,
            Self::SizeMax
                | Self::MpMax
                | Self::WidthMax
                | Self::HeightMax
                | Self::LongSideMax
                | Self::ShortSideMax
                | Self::RatioMax
                | Self::ProportionWidthMax
                | Self::ProportionHeightMax
        )
    }

    fn has_infinity(self) -> bool {
        matches!(
            self,
            Self::SizeMax
                | Self::MpMax
                | Self::WidthMax
                | Self::HeightMax
                | Self::LongSideMax
                | Self::ShortSideMax
                | Self::RatioMax
        )
    }

    fn bounds(self) -> (f32, f32) {
        match self {
            Self::SizeMin | Self::SizeMax => (0.0, SIZE_MAX_MB),
            Self::MpMin | Self::MpMax => (0.0, MEGAPIXELS_MAX),
            Self::WidthMin
            | Self::WidthMax
            | Self::HeightMin
            | Self::HeightMax
            | Self::LongSideMin
            | Self::LongSideMax
            | Self::ShortSideMin
            | Self::ShortSideMax => (0.0, PIXELS_MAX),
            Self::RatioMin | Self::RatioMax => (0.0, RATIO_MAX),
            Self::ProportionWidthMin
            | Self::ProportionWidthMax
            | Self::ProportionHeightMin
            | Self::ProportionHeightMax => (PROPORTION_MIN, PROPORTION_MAX),
        }
    }

    fn step(self) -> f32 {
        match self {
            Self::RatioMin | Self::RatioMax => 0.01,
            Self::ProportionWidthMin
            | Self::ProportionWidthMax
            | Self::ProportionHeightMin
            | Self::ProportionHeightMax => PROPORTION_STEP,
            _ => 1.0,
        }
    }

    fn value(self, filters: &FilterState) -> f32 {
        match self {
            Self::SizeMin => filters.size_min_mb,
            Self::SizeMax => filters.size_max_mb,
            Self::MpMin => filters.megapixels_min,
            Self::MpMax => filters.megapixels_max,
            Self::WidthMin => filters.width_min,
            Self::WidthMax => filters.width_max,
            Self::HeightMin => filters.height_min,
            Self::HeightMax => filters.height_max,
            Self::LongSideMin => filters.resolution_min,
            Self::LongSideMax => filters.resolution_max,
            Self::ShortSideMin => filters.short_side_min,
            Self::ShortSideMax => filters.short_side_max,
            Self::RatioMin => filters.ratio_min,
            Self::RatioMax => filters.ratio_max,
            Self::ProportionWidthMin => filters.proportion_width_range().0,
            Self::ProportionWidthMax => filters.proportion_width_range().1,
            Self::ProportionHeightMin => filters.proportion_height_range().0,
            Self::ProportionHeightMax => filters.proportion_height_range().1,
        }
    }

    fn display(self, filters: &FilterState) -> String {
        let value = self.value(filters);
        let (_, max) = self.bounds();
        if self.has_infinity() && value >= max - 0.0001 {
            return "∞".to_string();
        }
        match self {
            Self::SizeMin | Self::SizeMax | Self::WidthMin | Self::WidthMax
            | Self::HeightMin | Self::HeightMax | Self::LongSideMin | Self::LongSideMax
            | Self::ShortSideMin | Self::ShortSideMax => format!("{}", value.round() as i64),
            Self::MpMin | Self::MpMax => format_number(f64::from(value), 1),
            Self::RatioMin | Self::RatioMax => format_number(f64::from(value), 2),
            Self::ProportionWidthMin
            | Self::ProportionWidthMax
            | Self::ProportionHeightMin
            | Self::ProportionHeightMax => format_proportion(value),
        }
    }

    fn set(self, filters: &mut FilterState, value: f32) {
        let (min, max) = self.bounds();
        let value = if value.is_finite() {
            value.clamp(min, max)
        } else {
            min
        };
        match self {
            Self::SizeMin => {
                filters.size_min_mb = value.round().min(filters.size_max_mb);
            }
            Self::SizeMax => {
                filters.size_max_mb = value.round().max(filters.size_min_mb);
            }
            Self::MpMin => {
                let value = (value * 10.0).round() / 10.0;
                filters.megapixels_min = value.min(filters.megapixels_max);
            }
            Self::MpMax => {
                let value = (value * 10.0).round() / 10.0;
                filters.megapixels_max = value.max(filters.megapixels_min);
            }
            Self::WidthMin => filters.width_min = value.round().min(filters.width_max),
            Self::WidthMax => filters.width_max = value.round().max(filters.width_min),
            Self::HeightMin => filters.height_min = value.round().min(filters.height_max),
            Self::HeightMax => filters.height_max = value.round().max(filters.height_min),
            Self::LongSideMin => filters.resolution_min = value.round().min(filters.resolution_max),
            Self::LongSideMax => filters.resolution_max = value.round().max(filters.resolution_min),
            Self::ShortSideMin => {
                filters.short_side_min = value.round().min(filters.short_side_max)
            }
            Self::ShortSideMax => {
                filters.short_side_max = value.round().max(filters.short_side_min)
            }
            Self::RatioMin => {
                let value = (value * 100.0).round() / 100.0;
                filters.ratio_min = value.min(filters.ratio_max);
            }
            Self::RatioMax => {
                let value = (value * 100.0).round() / 100.0;
                filters.ratio_max = value.max(filters.ratio_min);
            }
            Self::ProportionWidthMin => {
                let value = snap_proportion(value);
                let high = filters.proportion_width_range().1;
                filters.proportion_width = value.min(high);
                filters.proportion_width_high = Some(high);
                collapse_proportion(&mut filters.proportion_height, &mut filters.proportion_height_high);
            }
            Self::ProportionWidthMax => {
                let value = snap_proportion(value);
                let low = filters.proportion_width_range().0;
                filters.proportion_width = low;
                filters.proportion_width_high = Some(value.max(low));
                collapse_proportion(&mut filters.proportion_height, &mut filters.proportion_height_high);
            }
            Self::ProportionHeightMin => {
                let value = snap_proportion(value);
                let high = filters.proportion_height_range().1;
                filters.proportion_height = value.min(high);
                filters.proportion_height_high = Some(high);
                collapse_proportion(&mut filters.proportion_width, &mut filters.proportion_width_high);
            }
            Self::ProportionHeightMax => {
                let value = snap_proportion(value);
                let low = filters.proportion_height_range().0;
                filters.proportion_height = low;
                filters.proportion_height_high = Some(value.max(low));
                collapse_proportion(&mut filters.proportion_width, &mut filters.proportion_width_high);
            }
        }
    }
}

fn snap_proportion(value: f32) -> f32 {
    ((value.clamp(PROPORTION_MIN, PROPORTION_MAX)) * 2.0).round() / 2.0
}

fn collapse_proportion(low: &mut f32, high: &mut Option<f32>) {
    let current_high = high.unwrap_or(*low).max(*low);
    let single = if (current_high - *low).abs() < f32::EPSILON {
        *low
    } else {
        snap_proportion((*low + current_high) * 0.5)
    };
    *low = single;
    *high = Some(single);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FilterAxis {
    Width,
    Height,
    LongSide,
    ShortSide,
}

static REFRESH_ICON: Icon = Icon {
    name: "wepics-refresh",
    view: 16.0,
    body: r#"<path d="M13.25 8A5.25 5.25 0 1 1 11.71 4.18" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/><path d="M12.1 2.4V5.6H8.9" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

static BACK_ICON: Icon = Icon {
    name: "wepics-back",
    view: 16.0,
    body: r#"<path d="M13 8H3M7 4L3 8L7 12" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

static FORWARD_ICON: Icon = Icon {
    name: "wepics-forward",
    view: 16.0,
    body: r#"<path d="M3 8H13M9 4L13 8L9 12" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

static UP_ICON: Icon = Icon {
    name: "wepics-up",
    view: 16.0,
    body: r#"<path d="M8 13V3M4 7L8 3L12 7" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

static HOME_ICON: Icon = Icon {
    name: "wepics-home",
    view: 16.0,
    body: r#"<path d="M2.5 7.5L8 2.7L13.5 7.5M4 6.8V13.2H12V6.8M6.6 13.2V9.6H9.4V13.2" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AlbumRef {
    hash: String,
    #[serde(default)]
    alias: Option<String>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    rating_level: Option<i64>,
}

#[derive(Clone, Debug, Deserialize)]
struct MediaItem {
    hash: String,
    sign: String,
    exp: i64,
    #[serde(default)]
    name: String,
    #[serde(default)]
    ext: String,
    #[serde(rename = "type")]
    media_type: String,
    width: i64,
    height: i64,
    #[serde(default)]
    ratio: Option<f64>,
    #[serde(default)]
    size: i64,
    #[serde(default)]
    date: Option<String>,
    #[serde(default)]
    rating_level: Option<i64>,
    #[serde(default)]
    duration: Option<f64>,
    #[serde(default)]
    bitrate: Option<f64>,
    #[serde(default)]
    framerate: Option<f64>,
    #[serde(default)]
    codec: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    hidden: bool,
    #[serde(default)]
    album: Option<AlbumRef>,
}

#[derive(Clone, Copy, Debug, Default)]
struct ThumbCorners {
    top_left: bool,
    top_right: bool,
    bottom_left: bool,
    bottom_right: bool,
}

impl MediaItem {
    fn key(&self, context_album: &str) -> String {
        let album = self
            .album
            .as_ref()
            .map_or(context_album, |a| a.hash.as_str());
        format!("{album}:{}", self.hash)
    }

    fn file_name(&self) -> Option<String> {
        let name = self.name.trim();
        if name.is_empty() {
            return None;
        }
        let ext = self.ext.trim().trim_start_matches('.');
        if ext.is_empty() {
            Some(name.to_string())
        } else {
            Some(format!("{name}.{ext}"))
        }
    }

    fn aspect(&self) -> f32 {
        let a = if self.height > 0 {
            self.width as f64 / self.height as f64
        } else {
            self.ratio.unwrap_or(1.0)
        };
        if a.is_finite() && a > 0.0 {
            a.clamp(0.05, 20.0) as f32
        } else {
            1.0
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TagInfo {
    name: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MediaMenuInfo {
    #[serde(default)]
    attached: Vec<String>,
    #[serde(default)]
    tags: Vec<TagInfo>,
    #[serde(default)]
    ratings: Vec<RatingInfo>,
}

#[derive(Clone, Debug)]
enum MenuAnchor {
    Point(f32, f32),
    Card(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MediaMenuNav {
    Input,
    Dropdown(usize),
    Tag(usize),
    Action(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MediaMenuAction {
    OpenWith,
    ToggleHidden,
    ExcludeAlbum,
    RatingToggle,
    RatingNone,
    Rating { id: i64, level: i64 },
    CopyFile,
    CopyPath,
}

struct MediaContextMenu {
    tab_id: u64,
    epoch: u64,
    id: u64,
    seq: u64,
    item_key: String,
    sign_album: String,
    item: MediaItem,
    anchor: MenuAnchor,
    loading: bool,
    error: Option<String>,
    attached: Vec<String>,
    tags: Vec<TagInfo>,
    ratings: Vec<RatingInfo>,
    rating_open: bool,
    nav: MediaMenuNav,
}

#[derive(Debug, Deserialize)]
struct MediaPage {
    total: i64,
    items: Vec<MediaItem>,
    #[serde(default, rename = "newCount")]
    new_count: i64,
    #[serde(default, rename = "deletedCount")]
    deleted_count: i64,
    #[serde(default, rename = "checkedAt")]
    checked_at: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AlbumLookupInfo {
    hash: String,
    #[serde(default)]
    alias: Option<String>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    title: Option<String>,
}

impl AlbumLookupInfo {
    fn display_label(&self) -> String {
        album_display_label(
            self.title.as_deref(),
            &self.name,
            self.alias.as_deref(),
            &self.hash,
        )
    }
}

fn album_display_label(
    title: Option<&str>,
    name: &str,
    alias: Option<&str>,
    hash: &str,
) -> String {
    title
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .or_else(|| {
            let name = name.trim();
            (!name.is_empty()).then_some(name)
        })
        .or_else(|| {
            alias
                .map(str::trim)
                .filter(|value| !value.is_empty())
        })
        .unwrap_or(hash)
        .to_string()
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
struct IndexEvent {
    job_id: u64,
    root_hash: String,
    album_hash: String,
    album_name: String,
    phase: String,
    files_done: u64,
    files_total: u64,
    dirs_done: u64,
    dirs_total: u64,
    album_files_done: u64,
    album_files_total: u64,
    album_dirs_done: u64,
    album_dirs_total: u64,
    nested: bool,
    existing_albums: u64,
    existing_media: u64,
    new_albums: u64,
    new_media: u64,
    deleted_albums: u64,
    deleted_media: u64,
    albums_done: u64,
    albums_total: u64,
    walk_done: u64,
    walk_total: u64,
    changed: bool,
    current: Option<String>,
    duration_secs: f64,
    done: bool,
    error: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct IndexStatus {
    active: Vec<IndexEvent>,
    recent: Vec<IndexEvent>,
}

#[derive(Debug)]
enum ThumbFetchError {
    LinkExpired(String),
    Other(String),
}

impl ThumbFetchError {
    fn message(&self) -> &str {
        match self {
            Self::LinkExpired(message) | Self::Other(message) => message,
        }
    }

    fn link_expired(&self) -> bool {
        matches!(self, Self::LinkExpired(_))
    }
}

#[derive(Debug)]
struct RefreshedMedia {
    items: Vec<MediaItem>,
    total: i64,
    checked_at: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct MediaQuerySpec {
    sort: String,
    media_type: Option<String>,
    filter: Option<String>,
    exclude: Option<String>,
    nested: bool,
    show_hidden: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RefreshReason {
    LinkExpired,
    IndexChanged,
}

#[derive(Clone, Debug)]
enum Backend {
    /// Local server over named pipe / Unix socket only; no HTTP requests.
    Local { endpoint: String },
    /// Remote server over REST/HTTPS.
    Remote {
        base: String,
        video_base: String,
        insecure: bool,
    },
}

impl Backend {
    fn is_local(&self) -> bool {
        matches!(self, Self::Local { .. })
    }
}

#[derive(Clone)]
struct AppConnection {
    backend: Backend,
    initial_album: String,
}

impl AppConnection {
    fn from_config(cfg: &config::AppConfig) -> Self {
        let backend = match cfg.app.mode {
            config::AppMode::Local => {
                let endpoint = cfg.server.endpoint.clone().unwrap_or_else(|| {
                    wepics_protocol::endpoint_for_port(
                        cfg.server.http_port,
                        Some(&cfg.path.runtime),
                    )
                });
                Backend::Local { endpoint }
            }
            config::AppMode::Remote => Backend::Remote {
                base: cfg.server.url.clone(),
                video_base: cfg.server.video_url.clone(),
                insecure: cfg.server.insecure,
            },
        };
        Self {
            backend,
            initial_album: cfg.app.album.clone(),
        }
    }
}

fn ipc_call<T>(endpoint: &str, method: wepics_protocol::Method) -> Result<T, String>
where
    T: for<'de> Deserialize<'de>,
{
    let request = wepics_protocol::Request::new(0, method);
    let response = wepics_protocol::call(endpoint, &request)?;
    response
        .into_result::<T>()
        .map_err(|err| format!("{} ({}): {}", err.code, err.status, err.message))
}

fn ipc_call_cancellable<T>(
    endpoint: &str,
    method: wepics_protocol::Method,
    cancel: &wepics_protocol::CancelHandle,
) -> Result<T, String>
where
    T: for<'de> Deserialize<'de>,
{
    let request = wepics_protocol::Request::new(0, method);
    let response = wepics_protocol::call_cancellable(endpoint, &request, cancel)?;
    response
        .into_result::<T>()
        .map_err(|err| format!("{} ({}): {}", err.code, err.status, err.message))
}

#[derive(Clone, Debug)]
struct BreadcrumbChild {
    hash: String,
    alias: Option<String>,
    label: String,
}

#[derive(Clone, Debug)]
struct Breadcrumb {
    hash: String,
    alias: Option<String>,
    label: String,
    children: Vec<BreadcrumbChild>,
    has_children: bool,
}

impl Breadcrumb {
    fn key(&self) -> &str {
        self.alias.as_deref().unwrap_or(&self.hash)
    }

    fn to_session(&self) -> BreadcrumbSession {
        BreadcrumbSession {
            hash: self.hash.clone(),
            alias: self.alias.clone(),
            label: self.label.clone(),
            children: self
                .children
                .iter()
                .map(|child| BreadcrumbChildSession {
                    hash: child.hash.clone(),
                    alias: child.alias.clone(),
                    label: child.label.clone(),
                })
                .collect(),
            has_children: self.has_children,
        }
    }

    fn from_session(session: BreadcrumbSession) -> Self {
        Self {
            hash: session.hash,
            alias: session.alias,
            label: session.label,
            children: session
                .children
                .into_iter()
                .map(|child| BreadcrumbChild {
                    hash: child.hash,
                    alias: child.alias,
                    label: child.label,
                })
                .collect(),
            has_children: session.has_children,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct NavigationHistory {
    #[serde(default)]
    pub back: Vec<String>,
    #[serde(default)]
    pub forward: Vec<String>,
}

impl NavigationHistory {
    fn can_back(&self) -> bool {
        !self.back.is_empty()
    }

    fn can_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    fn push(&mut self, current: &str, next: &str) {
        let current = current.trim();
        let next = next.trim();
        if current.is_empty() || next.is_empty() || current == next {
            return;
        }
        if self.back.len() >= HISTORY_LIMIT {
            self.back.remove(0);
        }
        self.back.push(current.to_string());
        self.forward.clear();
    }

    fn back(&mut self, current: &str) -> Option<String> {
        let target = self.back.pop()?;
        if self.forward.len() >= HISTORY_LIMIT {
            self.forward.remove(0);
        }
        self.forward.push(current.to_string());
        Some(target)
    }

    fn forward(&mut self, current: &str) -> Option<String> {
        let target = self.forward.pop()?;
        if self.back.len() >= HISTORY_LIMIT {
            self.back.remove(0);
        }
        self.back.push(current.to_string());
        Some(target)
    }
}

#[derive(Clone, Debug)]
struct TabState {
    id: u64,
    album: String,
    album_display: String,
    mode: LayoutMode,
    orientation: Orientation,
    fit_mode: FitMode,
    target_size: f32,
    sort_idx: usize,
    sort_descending: bool,
    sort_seed: Option<i64>,
    nested: bool,
    filters: FilterState,
    history: NavigationHistory,
    scroll_x: f32,
    scroll_y: f32,
    breadcrumbs: Vec<Breadcrumb>,
    album_path: Option<String>,
    album_info_loaded: bool,
    album_indexed: bool,
    album_syncing: bool,
    album_direct_media: i64,
    album_nested_media: i64,
    album_rating_level: Option<i64>,
    media_loaded: bool,
    media_error: Option<String>,
    items: Vec<MediaItem>,
    total: i64,
    next_page: u32,
    started: bool,
    media_offset: Option<String>,
    pending_new_count: i64,
    pending_deleted_count: i64,
}

impl TabState {
    fn from_session(session: TabSession, id: u64) -> Self {
        let mode = if session.mode.eq_ignore_ascii_case("masonry") {
            LayoutMode::Masonry
        } else {
            LayoutMode::Justified
        };
        let orientation = if session.orientation.eq_ignore_ascii_case("horizontal") {
            Orientation::Horizontal
        } else {
            Orientation::Vertical
        };
        let fit_mode = if session.fit_mode.eq_ignore_ascii_case("strict") {
            FitMode::StrictSize
        } else {
            FitMode::FillWindow
        };
        let (sort_idx, sort_descending, mut sort_seed) = parse_sort_session(&session.sort);
        if SORT_OPTIONS[sort_idx].key == "random" && sort_seed.is_none() {
            sort_seed = Some(new_random_seed());
        }
        Self {
            id,
            album: session.album,
            album_display: if session.album_display.trim().is_empty() {
                String::new()
            } else {
                session.album_display
            },
            mode,
            orientation,
            fit_mode,
            target_size: session.target_size.clamp(CARD_MIN_SIZE, CARD_MAX_SIZE),
            sort_idx,
            sort_descending,
            sort_seed,
            nested: session.nested,
            filters: session.filters.normalized(),
            history: session.history,
            scroll_x: session.scroll_x.max(0.0),
            scroll_y: session.scroll_y.max(0.0),
            breadcrumbs: session
                .breadcrumbs
                .into_iter()
                .map(Breadcrumb::from_session)
                .collect(),
            album_path: None,
            album_info_loaded: false,
            album_indexed: false,
            album_syncing: false,
            album_direct_media: 0,
            album_nested_media: 0,
            album_rating_level: None,
            media_loaded: false,
            media_error: None,
            items: Vec::new(),
            total: 0,
            next_page: 1,
            started: false,
            media_offset: None,
            pending_new_count: 0,
            pending_deleted_count: 0,
        }
    }

    fn to_session(&self) -> TabSession {
        TabSession {
            album: self.album.clone(),
            album_display: self.album_display.clone(),
            mode: match self.mode {
                LayoutMode::Justified => "justified",
                LayoutMode::Masonry => "masonry",
            }
            .to_string(),
            orientation: match self.orientation {
                Orientation::Vertical => "vertical",
                Orientation::Horizontal => "horizontal",
            }
            .to_string(),
            fit_mode: match self.fit_mode {
                FitMode::FillWindow => "fill",
                FitMode::StrictSize => "strict",
            }
            .to_string(),
            target_size: self.target_size,
            sort: sort_query_string(self.sort_idx, self.sort_descending, self.sort_seed),
            nested: self.nested,
            filters: self.filters.clone(),
            history: self.history.clone(),
            scroll_x: self.scroll_x,
            scroll_y: self.scroll_y,
            breadcrumbs: self
                .breadcrumbs
                .iter()
                .map(Breadcrumb::to_session)
                .collect(),
        }
    }
}

#[derive(Clone)]
struct TabDragPayload {
    source_window: String,
    source_tab_id: u64,
    tab: TabSession,
}

#[derive(Clone)]
enum ClosedEntry {
    Tab(TabSession),
    Window(WindowSession),
}

struct WindowRegistry {
    windows: HashMap<String, WindowSession>,
    order: Vec<String>,
    active_window: Option<String>,
    pending_tab_removals: Vec<(String, u64)>,
    closed: Vec<ClosedEntry>,
    dirty: bool,
    last_save: Option<Instant>,
}

struct AppShared {
    connection: AppConnection,
    session: SessionStore,
    show_debug: AtomicBool,
    show_hidden: AtomicBool,
    recent_tags: Mutex<Vec<String>>,
    next_tab_id: AtomicU64,
    next_window_id: AtomicU64,
    registry: Mutex<WindowRegistry>,
}

impl AppShared {
    fn new(
        connection: AppConnection,
        session: SessionStore,
        show_debug: bool,
        show_hidden: bool,
        recent_tags: Vec<String>,
        windows: &[WindowSession],
        active_window: Option<String>,
    ) -> Arc<Self> {
        let mut registry = WindowRegistry {
            windows: HashMap::new(),
            order: Vec::new(),
            active_window,
            pending_tab_removals: Vec::new(),
            closed: Vec::new(),
            dirty: false,
            last_save: None,
        };
        for window in windows {
            registry.order.push(window.key.clone());
            registry.windows.insert(window.key.clone(), window.clone());
        }
        Arc::new(Self {
            connection,
            session,
            show_debug: AtomicBool::new(show_debug),
            show_hidden: AtomicBool::new(show_hidden),
            recent_tags: Mutex::new(recent_tags),
            next_tab_id: AtomicU64::new(1),
            next_window_id: AtomicU64::new(1),
            registry: Mutex::new(registry),
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, WindowRegistry> {
        self.registry
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn new_tab_id(&self) -> u64 {
        self.next_tab_id.fetch_add(1, Ordering::Relaxed)
    }

    fn allocate_window_key(&self) -> String {
        loop {
            let id = self.next_window_id.fetch_add(1, Ordering::Relaxed);
            let key = format!("win-{id}");
            if !self.lock().windows.contains_key(&key) {
                return key;
            }
        }
    }

    fn show_debug(&self) -> bool {
        self.show_debug.load(Ordering::Relaxed)
    }

    fn set_show_debug(&self, value: bool) {
        self.show_debug.store(value, Ordering::Relaxed);
        self.lock().dirty = true;
    }

    fn show_hidden(&self) -> bool {
        self.show_hidden.load(Ordering::Relaxed)
    }

    fn set_show_hidden(&self, value: bool) {
        self.show_hidden.store(value, Ordering::Relaxed);
        self.lock().dirty = true;
    }

    fn recent_tags(&self) -> Vec<String> {
        self.recent_tags
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    fn push_recent_tag(&self, name: &str) {
        let name = name.trim().trim_start_matches('#').to_ascii_lowercase();
        if name.is_empty() {
            return;
        }
        {
            let mut recent = self
                .recent_tags
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            recent.retain(|tag| !tag.eq_ignore_ascii_case(&name));
            recent.insert(0, name);
            recent.truncate(RECENT_TAG_LIMIT);
        }
        self.lock().dirty = true;
    }

    fn sync_window(&self, snapshot: WindowSession) {
        let mut registry = self.lock();
        if !registry.order.contains(&snapshot.key) {
            registry.order.push(snapshot.key.clone());
        }
        registry.windows.insert(snapshot.key.clone(), snapshot);
        registry.dirty = true;
    }

    fn restore_extra_windows(shared: Arc<AppShared>, windows: &[WindowSession]) {
        for window in windows {
            let focus = shared
                .lock()
                .active_window
                .as_deref()
                .is_some_and(|active| active == window.key);
            open_window_session(shared.clone(), window.clone(), None, focus);
        }
    }

    /// Remove a closed window from the live registry. When it was the last
    /// open window, keep its snapshot so closing the final window still
    /// persists the session for the next launch.
    fn close_window(&self, key: &str, snapshot: WindowSession, record_closed: bool) {
        let mut registry = self.lock();
        let is_last =
            registry.order.len() <= 1 && registry.order.first().map(String::as_str) == Some(key);
        if is_last {
            registry.windows.insert(key.to_string(), snapshot);
            if registry.order.is_empty() {
                registry.order.push(key.to_string());
            }
            registry.dirty = true;
            return;
        }
        if record_closed {
            if registry.closed.len() >= CLOSED_STACK_LIMIT {
                registry.closed.remove(0);
            }
            registry.closed.push(ClosedEntry::Window(snapshot));
        }
        registry.windows.remove(key);
        registry.order.retain(|item| item != key);
        if registry.active_window.as_deref() == Some(key) {
            registry.active_window = registry.order.last().cloned();
        }
        registry
            .pending_tab_removals
            .retain(|(window, _)| window != key);
        registry.dirty = true;
    }

    fn push_closed_tab(&self, tab: TabSession) {
        let mut registry = self.lock();
        if registry.closed.len() >= CLOSED_STACK_LIMIT {
            registry.closed.remove(0);
        }
        registry.closed.push(ClosedEntry::Tab(tab));
    }

    fn pop_closed(&self) -> Option<ClosedEntry> {
        self.lock().closed.pop()
    }

    fn request_tab_removal(&self, source_window: String, tab_id: u64) {
        let mut registry = self.lock();
        registry.pending_tab_removals.push((source_window, tab_id));
        registry.dirty = true;
    }

    fn take_tab_removals(&self, window: &str) -> Vec<u64> {
        let mut registry = self.lock();
        let mut removed = Vec::new();
        registry.pending_tab_removals.retain(|(source, tab_id)| {
            if source == window {
                removed.push(*tab_id);
                false
            } else {
                true
            }
        });
        removed
    }

    fn set_active_window(&self, key: &str) {
        let mut registry = self.lock();
        if registry.active_window.as_deref() != Some(key) {
            registry.active_window = Some(key.to_string());
            registry.dirty = true;
        }
    }

    fn flush_session(&self, force: bool) {
        let now = Instant::now();
        let recent_tags = self.recent_tags();
        let mut registry = self.lock();
        if !registry.dirty {
            return;
        }
        if !force
            && registry
                .last_save
                .is_some_and(|last| now.duration_since(last) < Duration::from_millis(450))
        {
            return;
        }
        let windows = registry
            .order
            .iter()
            .filter_map(|key| registry.windows.get(key).cloned())
            .collect::<Vec<_>>();
        let session = SessionFile {
            version: session::SESSION_VERSION,
            active_window: registry.active_window.clone(),
            windows,
            show_debug: Some(self.show_debug()),
            show_hidden: Some(self.show_hidden()),
            recent_tags,
        };
        match self.session.save(&session) {
            Ok(()) => {
                registry.dirty = false;
                registry.last_save = Some(now);
            }
            Err(err) => {
                tracing::warn!(target: "core", error = %err, "cannot save app session");
            }
        }
    }
}

#[derive(Clone, Copy)]
struct SortOption {
    label: &'static str,
    key: &'static str,
    /// Direction used when the field is first chosen, matching Vue's `reverse` metadata.
    default_descending: bool,
}

const SORT_OPTIONS: &[SortOption] = &[
    SortOption { label: "Name", key: "name", default_descending: false },
    SortOption { label: "Date", key: "date", default_descending: true },
    SortOption { label: "Random", key: "random", default_descending: false },
    SortOption { label: "Size", key: "size", default_descending: true },
    SortOption { label: "Height", key: "height", default_descending: true },
    SortOption { label: "Width", key: "width", default_descending: true },
    SortOption { label: "Ratio", key: "ratio", default_descending: true },
    SortOption { label: "Squareness", key: "square", default_descending: false },
    SortOption { label: "Reacts", key: "reacts", default_descending: true },
    SortOption { label: "Duration", key: "duration", default_descending: true },
    SortOption { label: "Bitrate", key: "bitrate", default_descending: true },
    SortOption { label: "Framerate", key: "framerate", default_descending: true },
];

fn parse_sort_session(raw: &str) -> (usize, bool, Option<i64>) {
    let raw = raw.trim();
    let (descending, rest) = match raw.strip_prefix('-') {
        Some(rest) if !rest.is_empty() => (true, rest),
        _ => (false, raw),
    };
    let (name, special) = match rest.split_once(':') {
        Some((name, special)) => (name, Some(special)),
        None => (rest, None),
    };
    let index = SORT_OPTIONS
        .iter()
        .position(|option| option.key.eq_ignore_ascii_case(name.trim()))
        .unwrap_or(1);
    let option = &SORT_OPTIONS[index];
    if option.key == "random" {
        let seed = special.and_then(|value| value.trim().parse::<i64>().ok());
        (index, false, seed)
    } else {
        (index, descending, None)
    }
}

fn sort_query_string(index: usize, descending: bool, seed: Option<i64>) -> String {
    let option = &SORT_OPTIONS[index.min(SORT_OPTIONS.len() - 1)];
    if option.key == "random" {
        format!("random:{}", seed.unwrap_or(1))
    } else if descending {
        format!("-{}", option.key)
    } else {
        option.key.to_string()
    }
}

fn new_random_seed() -> i64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos() as u64)
        .unwrap_or(0);
    100_000 + (nanos % 900_000) as i64
}

fn smooth_interactive(el: El) -> El {
    let curve = || Curve::tween(UI_MOTION_SECS, Easing::EASE_OUT);
    el.hover_motion(curve(), curve())
        .press_motion(curve(), curve())
}

fn menu_surface_bg(dark: bool) -> rune::Color {
    if dark {
        oklcha(0.10, 0.004, 265.0, 0.78)
    } else {
        oklcha(0.98, 0.002, 265.0, 0.84)
    }
}

fn menu_surface_border() -> rune::Color {
    oklcha(0.5, 0.0, 0.0, 0.16)
}

fn menu_transition(el: El) -> El {
    el.transition(Transition::offset(0.0, -6.0).combined(Transition::opacity()))
        .transition_motion(
            Curve::tween(0.16, Easing::EASE_OUT),
            Curve::tween(0.12, Easing::EASE_OUT),
        )
}

fn subtle_hover_fill(dark: bool) -> rune::Color {
    if dark {
        oklcha(0.8, 0.0, 0.0, 0.10)
    } else {
        oklcha(0.1, 0.0, 0.0, 0.08)
    }
}

fn subtle_press_fill(dark: bool) -> rune::Color {
    if dark {
        oklcha(0.8, 0.0, 0.0, 0.18)
    } else {
        oklcha(0.1, 0.0, 0.0, 0.15)
    }
}

fn control_hover_fill(dark: bool) -> rune::Color {
    if dark {
        oklcha(0.82, 0.0, 0.0, 0.18)
    } else {
        oklcha(0.12, 0.0, 0.0, 0.14)
    }
}

fn control_press_fill(dark: bool) -> rune::Color {
    if dark {
        oklcha(0.78, 0.0, 0.0, 0.26)
    } else {
        oklcha(0.12, 0.0, 0.0, 0.22)
    }
}

fn control_hover_border(dark: bool) -> rune::Color {
    if dark {
        oklcha(0.8, 0.0, 0.0, 0.30)
    } else {
        oklcha(0.2, 0.0, 0.0, 0.26)
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct AlbumNode {
    hash: String,
    alias: Option<String>,
    name: String,
    path_name: String,
    title: Option<String>,
    path: Option<String>,
    rating_level: Option<i64>,
    ancestors: Option<Vec<AlbumNode>>,
    children: Option<Vec<AlbumNode>>,
    stats: AlbumStatsNode,
    indexed_at: Option<String>,
    sync: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct AlbumStatsNode {
    direct: AlbumCountsNode,
    nested: AlbumCountsNode,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct AlbumCountsNode {
    medias_count: i64,
    albums_count: i64,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct AlbumChildrenPage {
    #[serde(default)]
    items: Vec<AlbumNode>,
}

#[derive(Clone, Debug)]
struct FetchedAlbum {
    display: String,
    breadcrumbs: Vec<Breadcrumb>,
    album_path: Option<String>,
    indexed: bool,
    syncing: bool,
    direct_media: i64,
    nested_media: i64,
    rating_level: Option<i64>,
}

#[derive(Debug)]
enum Job {
    AlbumInfo {
        tab_id: u64,
        album: String,
    },
    AlbumResolve {
        tab_id: u64,
        seq: u64,
        query: String,
    },
    Page {
        tab_id: u64,
        epoch: u64,
        album: String,
        page: u32,
        query: MediaQuerySpec,
    },
    Thumb {
        tab_id: u64,
        album: String,
        key: String,
        url: String,
        sent_at: Instant,
        sign_album: String,
        media_hash: String,
        spec: String,
    },
    VideoEstimate {
        tab_id: u64,
        epoch: u64,
        album: String,
        play_key: String,
        sign_album: String,
        media_hash: String,
        spec: String,
    },
    VideoOriginalPath {
        tab_id: u64,
        epoch: u64,
        album: String,
        play_key: String,
        sign_album: String,
        media_hash: String,
        path_hint: Option<PathBuf>,
    },
    OpenMedia {
        sign_album: String,
        media_hash: String,
        sign: String,
        exp: i64,
        path_hint: Option<PathBuf>,
    },
    OpenMediaWith {
        sign_album: String,
        media_hash: String,
        path_hint: Option<PathBuf>,
    },
    CopyMediaFile {
        sign_album: String,
        media_hash: String,
        path_hint: Option<PathBuf>,
    },
    CopyMediaPath {
        sign_album: String,
        media_hash: String,
        path_hint: Option<PathBuf>,
    },
    MediaMenu {
        tab_id: u64,
        epoch: u64,
        menu_id: u64,
        seq: u64,
        sign_album: String,
        media_hash: String,
    },
    MediaTagSet {
        tab_id: u64,
        epoch: u64,
        menu_id: u64,
        seq: u64,
        sign_album: String,
        media_hash: String,
        tag: String,
        attached: bool,
    },
    MediaUpdate {
        tab_id: u64,
        epoch: u64,
        sign_album: String,
        media_hash: String,
        item_key: String,
        hidden: Option<bool>,
        rating_level: Option<Option<i64>>,
    },
    IndexStatus,
    TriggerIndex {
        album: String,
        nested: bool,
    },
    CheckMediaChanges {
        tab_id: u64,
        epoch: u64,
        album: String,
        offset: String,
        query: MediaQuerySpec,
    },
    RefreshAll {
        tab_id: u64,
        epoch: u64,
        album: String,
        pages: u32,
        query: MediaQuerySpec,
        reason: RefreshReason,
    },
    Ratings,
}

#[derive(Clone, Debug)]
struct VideoJob {
    tab_id: u64,
    context_album: String,
    key: String,
    item_key: String,
    sign_album: String,
    media_hash: String,
    spec: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VideoSourceKind {
    Original,
    Preview,
}

#[derive(Clone, Debug)]
struct VideoPlayback {
    spec: String,
    source: VideoSourceKind,
}

#[derive(Clone, Debug)]
enum VideoEstimateState {
    Pending,
    Ready(TranscodeEstimateInfo),
    Failed,
}

#[derive(Clone, Debug)]
enum VideoOriginalState {
    Pending,
    Ready(PathBuf),
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VideoPreviewReason {
    Format,
    Size,
    EstimateFailed,
    Bitrate,
    OriginalFailed,
}

impl VideoPreviewReason {
    fn label(self) -> &'static str {
        match self {
            Self::Format => "incompatible format",
            Self::Size => "size threshold",
            Self::EstimateFailed => "server estimate unavailable",
            Self::Bitrate => "bitrate threshold",
            Self::OriginalFailed => "original playback failed",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VideoSourceDecision {
    Original,
    Preview(VideoPreviewReason),
    NeedsEstimate,
}

fn video_original_format_compatible(item: &MediaItem) -> bool {
    let ext = item.ext.trim().trim_start_matches('.').to_ascii_lowercase();
    let codec = item
        .codec
        .as_deref()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    match ext.as_str() {
        "mp4" | "m4v" | "mov" => matches!(codec.as_str(), "h264" | "h265" | "av1" | "vp9"),
        "webm" => matches!(codec.as_str(), "vp8" | "vp9" | "av1"),
        "mkv" => matches!(codec.as_str(), "h264" | "h265" | "vp8" | "vp9" | "av1"),
        _ => false,
    }
}

fn parse_video_preview_spec(spec: &str) -> Option<(char, u32)> {
    let spec = spec.trim();
    let mut chars = spec.chars();
    let direction = chars.next()?;
    if !matches!(direction, 'w' | 'h') {
        return None;
    }
    let size = chars.as_str().parse::<u32>().ok()?;
    (size > 0).then_some((direction, size))
}

fn video_next_size_tier(size: u32) -> u32 {
    SERVER_SIZES
        .iter()
        .copied()
        .find(|tier| *tier > size)
        .unwrap_or_else(|| size.saturating_mul(3) / 2)
}

fn video_original_size_eligible(item: &MediaItem, direction: char, size: u32) -> bool {
    let axis = match direction {
        'w' => item.width,
        'h' => item.height,
        _ => return false,
    };
    if axis <= 0 {
        return false;
    }
    let next = video_next_size_tier(size);
    next > 0 && axis < i64::from(next)
}

fn video_original_bitrate(item: &MediaItem) -> Option<f64> {
    item.bitrate
        .filter(|value| value.is_finite() && *value > 0.0)
        .or_else(|| {
            item.duration
                .filter(|value| value.is_finite() && *value > 0.0)
                .and_then(|duration| (item.size > 0).then(|| item.size as f64 * 8.0 / duration))
        })
}

fn video_original_bitrate_eligible(item: &MediaItem, estimate: &TranscodeEstimateInfo) -> bool {
    let Some(original) = video_original_bitrate(item) else {
        return false;
    };
    let preview = f64::from(estimate.bitrate_kbps) * 1000.0;
    preview > 0.0 && original <= preview * 1.5
}

fn choose_video_source(
    item: &MediaItem,
    spec: &str,
    estimate: Option<&VideoEstimateState>,
    original_failed: bool,
) -> VideoSourceDecision {
    if original_failed {
        return VideoSourceDecision::Preview(VideoPreviewReason::OriginalFailed);
    }
    if !video_original_format_compatible(item) {
        return VideoSourceDecision::Preview(VideoPreviewReason::Format);
    }
    let Some((direction, size)) = parse_video_preview_spec(spec) else {
        return VideoSourceDecision::Preview(VideoPreviewReason::Format);
    };
    if !video_original_size_eligible(item, direction, size) {
        return VideoSourceDecision::Preview(VideoPreviewReason::Size);
    }
    match estimate {
        None | Some(VideoEstimateState::Pending) => VideoSourceDecision::NeedsEstimate,
        Some(VideoEstimateState::Failed) => {
            VideoSourceDecision::Preview(VideoPreviewReason::EstimateFailed)
        }
        Some(VideoEstimateState::Ready(info)) => {
            if video_original_bitrate_eligible(item, info) {
                VideoSourceDecision::Original
            } else {
                VideoSourceDecision::Preview(VideoPreviewReason::Bitrate)
            }
        }
    }
}

fn open_media_with_system(path: &std::path::Path) -> Result<(), String> {
    open_media_with_system_verb(path, "open")
}

fn open_media_with_system_verb(path: &std::path::Path, verb: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::UI::Shell::{
            SEE_MASK_NOZONECHECKS, SHELLEXECUTEINFOW, ShellExecuteExW,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let path_wide: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let verb_wide: Vec<u16> = verb.encode_utf16().chain(std::iter::once(0)).collect();
        let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
        info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOZONECHECKS;
        info.lpVerb = verb_wide.as_ptr();
        info.lpFile = path_wide.as_ptr();
        info.nShow = SW_SHOWNORMAL;
        let ok = unsafe { ShellExecuteExW(&mut info) };
        if ok == 0 {
            Err(std::io::Error::last_os_error().to_string())
        } else {
            Ok(())
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (path, verb);
        Err("system open is not available here".to_string())
    }
}

fn open_media_with_system_dialog(path: &std::path::Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::UI::Shell::{
            OAIF_ALLOW_REGISTRATION, OAIF_EXEC, OPENASINFO, SHOpenWithDialog,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

        let path_wide: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let info = OPENASINFO {
            pcszFile: path_wide.as_ptr(),
            pcszClass: std::ptr::null(),
            oaifInFlags: OAIF_ALLOW_REGISTRATION | OAIF_EXEC,
        };
        let parent = unsafe { GetForegroundWindow() };
        let hr = unsafe { SHOpenWithDialog(parent, &info) };
        if hr < 0 {
            Err(format!("SHOpenWithDialog failed: 0x{:08X}", hr as u32))
        } else {
            Ok(())
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
        Err("system open is not available here".to_string())
    }
}

fn album_label(node: &AlbumNode, fallback: &str) -> String {
    node.title
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .or_else(|| {
            let path_name = node.path_name.trim();
            (!path_name.is_empty()).then_some(path_name)
        })
        .or_else(|| {
            let name = node.name.trim();
            (!name.is_empty()).then_some(name)
        })
        .unwrap_or(fallback)
        .to_string()
}

fn node_key(node: &AlbumNode) -> String {
    node.alias
        .as_deref()
        .map(str::trim)
        .filter(|alias| !alias.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| node.hash.clone())
}

fn clean_alias(alias: &Option<String>) -> Option<String> {
    alias
        .as_deref()
        .map(str::trim)
        .filter(|alias| !alias.is_empty())
        .map(str::to_string)
}

fn build_fetched_album(
    root: AlbumNode,
    fetched_children: &HashMap<String, Vec<AlbumNode>>,
) -> FetchedAlbum {
    let mut path: Vec<&AlbumNode> = root.ancestors.iter().flatten().collect();
    path.push(&root);
    let mut breadcrumbs = Vec::with_capacity(path.len());
    for (index, node) in path.iter().enumerate() {
        let mut child_nodes = fetched_children
            .get(&node.hash)
            .cloned()
            .or_else(|| node.children.clone())
            .unwrap_or_default();
        if let Some(next) = path.get(index + 1)
            && !child_nodes.iter().any(|child| child.hash == next.hash)
        {
            child_nodes.push((*next).clone());
        }
        let children = child_nodes
            .iter()
            .map(|child| BreadcrumbChild {
                hash: child.hash.clone(),
                alias: clean_alias(&child.alias),
                label: album_label(child, &node_key(child)),
            })
            .collect::<Vec<_>>();
        let has_children = !children.is_empty();
        breadcrumbs.push(Breadcrumb {
            hash: node.hash.clone(),
            alias: clean_alias(&node.alias),
            label: album_label(node, &node_key(node)),
            children,
            has_children,
        });
    }
    let display = breadcrumbs
        .last()
        .map(|crumb| crumb.label.clone())
        .filter(|label| !label.trim().is_empty())
        .unwrap_or_else(|| album_label(&root, &node_key(&root)));
    let album_path = root
        .path
        .as_deref()
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .map(str::to_string);
    FetchedAlbum {
        display,
        breadcrumbs,
        album_path,
        indexed: root
            .indexed_at
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty()),
        syncing: root.sync.as_deref().is_some_and(|value| {
            let value = value.trim();
            !value.is_empty() && !value.eq_ignore_ascii_case("fresh")
        }),
        direct_media: root.stats.direct.medias_count,
        nested_media: root.stats.nested.medias_count,
        rating_level: root.rating_level,
    }
}

/// Shared, cancelable queue for Local-mode video transcodes.
///
/// Only currently visible cards stay in `desired_keys`; scrolling removes
/// queued jobs immediately and cancels in-flight IPC requests so the server
/// can drop queued transcodes that have no viewer left.
#[derive(Clone)]
struct VideoQueue {
    inner: Arc<VideoQueueInner>,
}

struct VideoQueueInner {
    state: Mutex<VideoQueueState>,
    cv: Condvar,
}

struct VideoQueueState {
    desired_album: String,
    desired_keys: HashSet<String>,
    queued: VecDeque<VideoJob>,
    inflight: HashMap<String, InflightVideo>,
}

struct InflightVideo {
    context_album: String,
    cancel: Option<wepics_protocol::CancelHandle>,
}

impl VideoQueue {
    fn new() -> Self {
        Self {
            inner: Arc::new(VideoQueueInner {
                state: Mutex::new(VideoQueueState {
                    desired_album: String::new(),
                    desired_keys: HashSet::new(),
                    queued: VecDeque::new(),
                    inflight: HashMap::new(),
                }),
                cv: Condvar::new(),
            }),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, VideoQueueState> {
        self.inner
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Updates the set of cards that currently need video previews. Queued
    /// jobs for cards outside the viewport are dropped and in-flight calls are
    /// cancelled.
    fn sync_visible(&self, album: &str, desired: HashSet<String>) {
        let mut cancels = Vec::new();
        {
            let mut state = self.lock();
            if state.desired_album != album {
                state.queued.clear();
                for entry in state.inflight.values_mut() {
                    if let Some(cancel) = entry.cancel.take() {
                        cancels.push(cancel);
                    }
                }
                state.desired_album = album.to_string();
            }
            state.desired_keys = desired;
            let album = state.desired_album.clone();
            let desired = state.desired_keys.clone();
            state
                .queued
                .retain(|job| job.context_album == album && desired.contains(&job.key));
            for (key, entry) in state.inflight.iter_mut() {
                if entry.context_album != album || !desired.contains(key) {
                    if let Some(cancel) = entry.cancel.take() {
                        cancels.push(cancel);
                    }
                }
            }
        }
        for cancel in cancels {
            cancel.cancel();
        }
        self.inner.cv.notify_all();
    }

    fn clear(&self) {
        let mut cancels = Vec::new();
        {
            let mut state = self.lock();
            state.desired_keys.clear();
            state.queued.clear();
            for entry in state.inflight.values_mut() {
                if let Some(cancel) = entry.cancel.take() {
                    cancels.push(cancel);
                }
            }
        }
        for cancel in cancels {
            cancel.cancel();
        }
        self.inner.cv.notify_all();
    }

    fn enqueue(&self, job: VideoJob) {
        let mut state = self.lock();
        if state.desired_album != job.context_album
            || !state.desired_keys.contains(&job.key)
            || state.inflight.contains_key(&job.key)
            || state.queued.iter().any(|queued| queued.key == job.key)
        {
            return;
        }
        state.queued.push_back(job);
        drop(state);
        self.inner.cv.notify_one();
    }

    fn is_pending(&self, key: &str) -> bool {
        let state = self.lock();
        state.inflight.contains_key(key) || state.queued.iter().any(|job| job.key == key)
    }

    fn is_desired(&self, album: &str, key: &str) -> bool {
        let state = self.lock();
        state.desired_album == album && state.desired_keys.contains(key)
    }

    fn next_job(&self) -> VideoJob {
        let mut state = self.lock();
        loop {
            while let Some(job) = state.queued.pop_front() {
                if job.context_album != state.desired_album
                    || !state.desired_keys.contains(&job.key)
                {
                    continue;
                }
                state.inflight.insert(
                    job.key.clone(),
                    InflightVideo {
                        context_album: job.context_album.clone(),
                        cancel: None,
                    },
                );
                return job;
            }
            state = self
                .inner
                .cv
                .wait(state)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
    }

    /// Registers the active IPC cancellation handle. Returns false when the
    /// card scrolled away before the request was sent.
    fn register_cancel(&self, job: &VideoJob, cancel: wepics_protocol::CancelHandle) -> bool {
        let mut state = self.lock();
        if state.desired_album != job.context_album || !state.desired_keys.contains(&job.key) {
            return false;
        }
        let Some(entry) = state.inflight.get_mut(&job.key) else {
            return false;
        };
        entry.cancel = Some(cancel);
        true
    }

    fn finish_job(&self, key: &str) {
        let mut state = self.lock();
        state.inflight.remove(key);
    }
}

#[derive(Clone, Debug)]
struct ThumbStat {
    server_ms: Option<u64>,
    decode_ms: Option<u64>,
    bytes: Option<u64>,
    load_started: Option<Instant>,
    error: Option<String>,
    via: Option<&'static str>,
}

struct VideoMonitor {
    state: String,
    buffering_since: Option<Instant>,
    last_time: f64,
    last_progress: Instant,
    stalled_logged: bool,
}

impl VideoMonitor {
    fn new(state: String, time: f64, now: Instant) -> Self {
        Self {
            state,
            buffering_since: None,
            last_time: time,
            last_progress: now,
            stalled_logged: false,
        }
    }
}

struct FpsMeter {
    started: Instant,
    last_frame: Option<Instant>,
    frames: u32,
    fps: f32,
}

impl FpsMeter {
    fn new() -> Self {
        Self {
            started: Instant::now(),
            last_frame: None,
            frames: 0,
            fps: 0.0,
        }
    }

    fn tick(&mut self) {
        let now = Instant::now();
        if let Some(last) = self.last_frame
            && now.duration_since(last) > Duration::from_millis(250)
        {
            self.started = now;
            self.frames = 0;
            self.fps = 0.0;
        }
        self.last_frame = Some(now);
        self.frames += 1;
        let elapsed = self.started.elapsed();
        if elapsed >= Duration::from_millis(500) {
            self.fps = self.frames as f32 / elapsed.as_secs_f32();
            self.frames = 0;
            self.started = now;
        }
    }

    fn active_fps(&self) -> Option<f32> {
        let recent = self
            .last_frame
            .is_some_and(|last| last.elapsed() < Duration::from_secs(1));
        (recent && self.fps >= 5.0).then_some(self.fps)
    }
}

fn build_agent(insecure: bool) -> ureq::Agent {
    if !insecure {
        return ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(5))
            .timeout_read(Duration::from_secs(20))
            .build();
    }
    let provider = rustls::crypto::ring::default_provider();
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .expect("tls versions")
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(NoVerifier))
        .with_no_client_auth();
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(5))
        .timeout_read(Duration::from_secs(20))
        .tls_config(Arc::new(config))
        .build()
}

#[derive(Debug)]
struct NoVerifier;

impl rustls::client::danger::ServerCertVerifier for NoVerifier {
    fn verify_server_cert(
        &self,
        _end_entity: &rustls::pki_types::CertificateDer<'_>,
        _intermediates: &[rustls::pki_types::CertificateDer<'_>],
        _server_name: &rustls::pki_types::ServerName<'_>,
        _ocsp_response: &[u8],
        _now: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &rustls::pki_types::CertificateDer<'_>,
        _dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &rustls::pki_types::CertificateDer<'_>,
        _dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        rustls::crypto::ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LayoutMode {
    Justified,
    Masonry,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ResizeAnchor {
    Start,
    End,
    Center(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Orientation {
    Vertical,
    Horizontal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FitMode {
    FillWindow,
    StrictSize,
}

#[derive(Clone, Copy, Debug)]
struct PlacedItem {
    idx: usize,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

#[derive(Clone, Debug)]
struct JustRow {
    y: f32,
    h: f32,
    total_h: f32,
    items: Vec<PlacedItem>,
}

#[derive(Clone, Copy, Debug)]
struct MasonryCard {
    idx: usize,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

#[derive(Clone, Copy, Debug)]
struct MasonryStrip {
    y: f32,
    h: f32,
    start: usize,
    end: usize,
}

#[derive(Clone, Debug)]
struct Layout {
    width_bucket: u32,
    version: u64,
    rows: Vec<JustRow>,
    total_h: f32,
    cards: Vec<MasonryCard>,
    strips: Vec<MasonryStrip>,
    masonry_h: f32,
    masonry_w: f32,
    just_w: f32,
}

impl Layout {
    fn empty() -> Self {
        Self {
            width_bucket: 0,
            version: 0,
            rows: Vec::new(),
            total_h: 0.0,
            cards: Vec::new(),
            strips: Vec::new(),
            masonry_h: 0.0,
            masonry_w: 0.0,
            just_w: 0.0,
        }
    }
}

fn compute_justified(
    items: &[MediaItem],
    avail_w: f32,
    avail_h: f32,
    target_size: f32,
    orientation: Orientation,
    fit: FitMode,
) -> (Vec<JustRow>, f32, f32) {
    let mut rows = Vec::new();
    if items.is_empty() {
        return (rows, 0.0, 0.0);
    }
    let mut i = 0usize;
    let mut pos = 0.0f32;
    match (orientation, fit) {
        (Orientation::Vertical, FitMode::FillWindow) => {
            while i < items.len() {
                let start = i;
                let mut sum_aspect = 0.0f32;
                let mut n = 0usize;
                while i < items.len() {
                    let a = items[i].aspect();
                    let candidate_n = n + 1;
                    let natural_w = (sum_aspect + a) * target_size + GAP * (candidate_n - 1) as f32;
                    sum_aspect += a;
                    n = candidate_n;
                    i += 1;
                    if natural_w >= avail_w {
                        break;
                    }
                }
                let h = if (sum_aspect * target_size + GAP * (n - 1) as f32) >= avail_w {
                    ((avail_w - GAP * (n - 1) as f32) / sum_aspect).max(1.0)
                } else {
                    target_size
                };
                let mut placed = Vec::with_capacity(n);
                let mut x = 0.0f32;
                for idx in start..start + n {
                    let w = items[idx].aspect() * h;
                    placed.push(PlacedItem {
                        idx,
                        x,
                        y: 0.0,
                        w,
                        h,
                    });
                    x += w + GAP;
                }
                let total_h = h + GAP;
                rows.push(JustRow {
                    y: pos,
                    h,
                    total_h,
                    items: placed,
                });
                pos += total_h;
            }
            (rows, pos, avail_w)
        }
        (Orientation::Vertical, FitMode::StrictSize) => {
            while i < items.len() {
                let a0 = items[i].aspect();
                let mut row_h = target_size;
                if a0 * row_h > avail_w {
                    row_h = (avail_w / a0).max(1.0);
                }
                let mut placed = Vec::new();
                let mut x = 0.0f32;
                while i < items.len() {
                    let a = items[i].aspect();
                    let w = a * row_h;
                    let gap = if placed.is_empty() { 0.0 } else { GAP };
                    if !placed.is_empty() && x + gap + w > avail_w + 0.01 {
                        break;
                    }
                    if placed.is_empty() && w > avail_w + 0.01 {
                        break;
                    }
                    x += gap;
                    placed.push(PlacedItem {
                        idx: i,
                        x,
                        y: 0.0,
                        w,
                        h: row_h,
                    });
                    x += w;
                    i += 1;
                }
                let side = ((avail_w - x) * 0.5).max(0.0);
                for p in &mut placed {
                    p.x += side;
                }
                let total_h = row_h + GAP;
                rows.push(JustRow {
                    y: pos,
                    h: row_h,
                    total_h,
                    items: placed,
                });
                pos += total_h;
            }
            (rows, pos, avail_w)
        }
        (Orientation::Horizontal, FitMode::FillWindow) => {
            while i < items.len() {
                let start = i;
                let mut sum_inv = 0.0f32;
                let mut n = 0usize;
                while i < items.len() {
                    let inv = 1.0 / items[i].aspect();
                    let candidate_n = n + 1;
                    let natural_h = (sum_inv + inv) * target_size + GAP * (candidate_n - 1) as f32;
                    sum_inv += inv;
                    n = candidate_n;
                    i += 1;
                    if natural_h >= avail_h {
                        break;
                    }
                }
                let col_w = if (sum_inv * target_size + GAP * (n - 1) as f32) >= avail_h {
                    ((avail_h - GAP * (n - 1) as f32) / sum_inv).max(1.0)
                } else {
                    target_size
                };
                let mut placed = Vec::with_capacity(n);
                let mut y = 0.0f32;
                for idx in start..start + n {
                    let h = col_w / items[idx].aspect();
                    placed.push(PlacedItem {
                        idx,
                        x: 0.0,
                        y,
                        w: col_w,
                        h,
                    });
                    y += h + GAP;
                }
                let total_w = col_w + GAP;
                rows.push(JustRow {
                    y: pos,
                    h: col_w,
                    total_h: total_w,
                    items: placed,
                });
                pos += total_w;
            }
            (rows, avail_h, pos)
        }
        (Orientation::Horizontal, FitMode::StrictSize) => {
            while i < items.len() {
                let a0 = items[i].aspect();
                let mut col_w = target_size;
                if col_w / a0 > avail_h {
                    col_w = (avail_h * a0).max(1.0);
                }
                let mut placed = Vec::new();
                let mut y = 0.0f32;
                while i < items.len() {
                    let a = items[i].aspect();
                    let h = col_w / a;
                    let gap = if placed.is_empty() { 0.0 } else { GAP };
                    if !placed.is_empty() && y + gap + h > avail_h + 0.01 {
                        break;
                    }
                    if placed.is_empty() && h > avail_h + 0.01 {
                        break;
                    }
                    y += gap;
                    placed.push(PlacedItem {
                        idx: i,
                        x: 0.0,
                        y,
                        w: col_w,
                        h,
                    });
                    y += h;
                    i += 1;
                }
                let top = ((avail_h - y) * 0.5).max(0.0);
                for p in &mut placed {
                    p.y += top;
                }
                let total_w = col_w + GAP;
                rows.push(JustRow {
                    y: pos,
                    h: col_w,
                    total_h: total_w,
                    items: placed,
                });
                pos += total_w;
            }
            (rows, avail_h, pos)
        }
    }
}

fn compute_masonry(
    items: &[MediaItem],
    avail_w: f32,
    avail_h: f32,
    target_size: f32,
    orientation: Orientation,
    fit: FitMode,
) -> (Vec<MasonryCard>, Vec<MasonryStrip>, f32, f32) {
    if items.is_empty() {
        return (Vec::new(), Vec::new(), 0.0, 0.0);
    }
    let mut raw = Vec::with_capacity(items.len());
    let total_h;
    let total_w;
    let band_axis_x;
    let band_size;
    if orientation == Orientation::Vertical {
        let (cols, col_w, offset_x) = match fit {
            FitMode::FillWindow => {
                let cols = (((avail_w + GAP) / (target_size.max(80.0) + GAP)).floor() as usize)
                    .clamp(1, 12);
                let col_w =
                    ((avail_w - GAP * (cols.saturating_sub(1)) as f32) / cols as f32).max(40.0);
                (cols, col_w, 0.0)
            }
            FitMode::StrictSize => {
                let col_w = target_size.max(40.0);
                let cols = (((avail_w + GAP) / (col_w + GAP)).floor() as usize).clamp(1, 12);
                let used = cols as f32 * col_w + GAP * (cols.saturating_sub(1)) as f32;
                (cols, col_w, ((avail_w - used) * 0.5).max(0.0))
            }
        };
        let mut col_y = vec![0.0f32; cols];
        for (idx, item) in items.iter().enumerate() {
            let mut best = 0usize;
            let mut best_y = col_y[0];
            for (c, &cy) in col_y.iter().enumerate().skip(1) {
                if cy < best_y {
                    best_y = cy;
                    best = c;
                }
            }
            let h = (col_w / item.aspect()).max(1.0);
            let x = offset_x + best as f32 * (col_w + GAP);
            let y = best_y;
            col_y[best] = y + h + GAP;
            raw.push(MasonryCard {
                idx,
                x,
                y,
                w: col_w,
                h,
            });
        }
        total_h = col_y.into_iter().fold(0.0f32, f32::max).max(1.0);
        total_w = avail_w;
        band_axis_x = false;
        band_size = MASONRY_STRIP_H;
    } else {
        // Horizontal masonry: fixed-height rows, items flow along X into the
        // shortest row; the content grows horizontally and scrolls along X.
        let (rows, row_h, offset_y) = match fit {
            FitMode::FillWindow => {
                let rows = (((avail_h + GAP) / (target_size.max(80.0) + GAP)).floor() as usize)
                    .clamp(1, 12);
                let row_h =
                    ((avail_h - GAP * (rows.saturating_sub(1)) as f32) / rows as f32).max(60.0);
                (rows, row_h, 0.0)
            }
            FitMode::StrictSize => {
                let row_h = target_size.max(60.0);
                let rows = (((avail_h + GAP) / (row_h + GAP)).floor() as usize).clamp(1, 12);
                let used = rows as f32 * row_h + GAP * (rows.saturating_sub(1)) as f32;
                (rows, row_h, ((avail_h - used) * 0.5).max(0.0))
            }
        };
        let mut row_x = vec![0.0f32; rows];
        for (idx, item) in items.iter().enumerate() {
            let mut best = 0usize;
            let mut best_x = row_x[0];
            for (r, &rx) in row_x.iter().enumerate().skip(1) {
                if rx < best_x {
                    best_x = rx;
                    best = r;
                }
            }
            let w = (item.aspect() * row_h).max(1.0);
            let x = best_x;
            let y = offset_y + best as f32 * (row_h + GAP);
            row_x[best] = x + w + GAP;
            raw.push(MasonryCard {
                idx,
                x,
                y,
                w,
                h: row_h,
            });
        }
        total_w = row_x.into_iter().fold(0.0f32, f32::max).max(1.0);
        total_h = avail_h;
        band_axis_x = true;
        band_size = MASONRY_BAND_W;
    }
    let strip_count = (band_size_span(band_axis_x, total_w, total_h) / band_size)
        .ceil()
        .max(1.0) as usize;
    let mut counts = vec![0usize; strip_count];
    for card in &raw {
        let axis = if band_axis_x { card.x } else { card.y };
        let s = ((axis / band_size).floor() as usize).min(strip_count - 1);
        counts[s] += 1;
    }
    let mut strips = Vec::with_capacity(strip_count);
    let mut cursor = vec![0usize; strip_count];
    let mut offset = 0usize;
    for s in 0..strip_count {
        let start_pos = s as f32 * band_size;
        let span = if band_axis_x { total_w } else { total_h };
        let width = if s + 1 == strip_count {
            (span - start_pos).max(1.0)
        } else {
            band_size
        };
        let start = offset;
        let end = start + counts[s];
        cursor[s] = start;
        offset = end;
        strips.push(MasonryStrip {
            y: start_pos,
            h: width,
            start,
            end,
        });
    }
    let mut cards = vec![
        MasonryCard {
            idx: 0,
            x: 0.0,
            y: 0.0,
            w: 1.0,
            h: 1.0
        };
        raw.len()
    ];
    for card in raw {
        let axis = if band_axis_x { card.x } else { card.y };
        let s = ((axis / band_size).floor() as usize).min(strip_count - 1);
        let slot = cursor[s];
        cards[slot] = card;
        cursor[s] = slot + 1;
    }
    (cards, strips, total_h, total_w)
}

fn band_size_span(horizontal: bool, total_w: f32, total_h: f32) -> f32 {
    if horizontal { total_w } else { total_h }
}

fn choose_media_spec(need_w: f32, need_h: f32) -> String {
    let need_w = if need_w.is_finite() && need_w > 0.0 {
        need_w
    } else {
        1.0
    };
    let need_h = if need_h.is_finite() && need_h > 0.0 {
        need_h
    } else {
        1.0
    };
    let mut best_cover: Option<(f32, String)> = None;
    let mut best_any: Option<(f32, String)> = None;
    for &size in SERVER_SIZES {
        let size_f = size as f32;
        for (direction, need) in [('w', need_w), ('h', need_h)] {
            let ratio = size_f / need;
            if best_any.as_ref().is_none_or(|(best, _)| ratio > *best) {
                best_any = Some((ratio, format!("{direction}{size}")));
            }
            if ratio >= 1.0 && best_cover.as_ref().is_none_or(|(best, _)| ratio < *best) {
                best_cover = Some((ratio, format!("{direction}{size}")));
            }
        }
    }
    best_cover
        .or(best_any)
        .map(|(_, spec)| spec)
        .unwrap_or_else(|| "w240".to_string())
}

fn parse_backdrop(value: &str) -> WindowBackdrop {
    match value.to_ascii_lowercase().as_str() {
        "none" => WindowBackdrop::None,
        "acrylic" => WindowBackdrop::Acrylic,
        "mica-alt" | "micaalt" => WindowBackdrop::MicaAlt,
        "blur" => WindowBackdrop::Blur,
        _ => WindowBackdrop::Mica,
    }
}

fn initial_backdrop() -> WindowBackdrop {
    parse_backdrop(&std::env::var("WEPICS_BACKDROP").unwrap_or_else(|_| "mica".to_string()))
}

fn backdrop_name(backdrop: WindowBackdrop) -> &'static str {
    match backdrop {
        WindowBackdrop::None => "none",
        WindowBackdrop::Acrylic => "acrylic",
        WindowBackdrop::MicaAlt => "mica-alt",
        WindowBackdrop::Blur => "blur",
        WindowBackdrop::Mica => "mica",
        _ => "mica",
    }
}

struct AppState {
    shared: Arc<AppShared>,
    window_key: String,
    titlebar_leading_inset: Cell<f32>,
    titlebar_trailing_inset: Cell<f32>,
    http: AppConnection,
    job_tx: Option<crossbeam_channel::Sender<Job>>,
    video_queue: VideoQueue,
    video_ready: HashMap<String, String>,
    video_playback: HashMap<String, VideoPlayback>,
    video_estimates: HashMap<String, VideoEstimateState>,
    video_original_paths: HashMap<String, VideoOriginalState>,
    video_original_failed: HashSet<String>,
    tabs: Vec<TabState>,
    active_tab: usize,
    active_tab_id: u64,
    placement: Option<SavedPlacement>,
    breadcrumbs: Vec<Breadcrumb>,
    album_path: Option<String>,
    breadcrumb_menu: Option<usize>,
    breadcrumb_zone_hover: bool,
    breadcrumb_bar_hover: bool,
    breadcrumb_reveal_until: Option<Instant>,
    breadcrumb_scrolled_hidden: bool,
    pending_scroll_restore: Option<(f32, f32)>,
    dragging_tab: Option<TabDragPayload>,
    tab_drop_hover: Option<usize>,
    mode: LayoutMode,
    orientation: Orientation,
    fit_mode: FitMode,
    window_backdrop: WindowBackdrop,
    album: String,
    album_display: String,
    items: Vec<MediaItem>,
    total: i64,
    next_page: u32,
    page_in_flight: bool,
    started: bool,
    album_info_loaded: bool,
    album_indexed: bool,
    album_syncing: bool,
    album_direct_media: i64,
    album_nested_media: i64,
    album_rating_level: Option<i64>,
    media_loaded: bool,
    media_error: Option<String>,
    last_sync_poll: f64,
    media_offset: Option<String>,
    pending_new_count: i64,
    pending_deleted_count: i64,
    changes_check_in_flight: bool,
    changes_check_again: bool,
    index_check_pending: bool,
    last_changes_check: Option<Instant>,
    auto_refresh_pending: bool,
    last_auto_refresh: Option<Instant>,
    media_epoch: u64,
    refresh_in_flight: bool,
    refresh_pending: Option<RefreshReason>,
    index_trigger_in_flight: bool,
    last_exp_check: f64,
    index_active: Vec<IndexEvent>,
    index_last_done: Option<IndexEvent>,
    index_recent_seen: HashSet<u64>,
    last_index_job_id: u64,
    index_hover: bool,
    index_poll_in_flight: bool,
    last_index_poll: f64,
    status: String,
    target_size: f32,
    card_size_edit: TextEdit,
    card_size_hover: bool,
    layout_target: f32,
    sort_idx: usize,
    sort_descending: bool,
    sort_seed: Option<i64>,
    nested: bool,
    filters: FilterState,
    history: NavigationHistory,
    skip_closed_window_record: bool,
    ratings: Vec<RatingInfo>,
    ratings_loaded: bool,
    ratings_in_flight: bool,
    sort_open: bool,
    filter_open: bool,
    filter_resolution_open: bool,
    filter_ratio_open: bool,
    filter_edits: [TextEdit; FILTER_EDIT_COUNT],
    filter_hover_number: Option<FilterNumberField>,
    filter_album_input: TextEdit,
    filter_album_error: Option<String>,
    filter_album_lookup_seq: u64,
    blur_revealed: Option<String>,
    settings_open: bool,
    show_debug: bool,
    show_hidden: bool,
    media_menu: Option<MediaContextMenu>,
    media_tag_edit: TextEdit,
    media_tag_focused: bool,
    media_menu_counter: u64,
    hovered_media_date: Option<String>,
    titlebar_scrolled: bool,
    titlebar_hidden: bool,
    session_dirty: bool,

    layout: Layout,
    layout_width: f32,
    layout_height: f32,
    layout_items: usize,
    layout_mode: LayoutMode,
    layout_orientation: Orientation,
    layout_fit: FitMode,
    layout_scale: f32,
    scroll_y: Cell<f32>,
    scroll_x: Cell<f32>,
    viewport_w: Cell<f32>,
    viewport_h: Cell<f32>,
    scale: Cell<f32>,

    cache: Option<ImageCache>,
    images: HashMap<String, Image>,
    requested: HashSet<String>,
    failed_images: HashSet<String>,
    videos: HashMap<String, Player>,
    video_failed: HashSet<String>,
    video_monitor: HashMap<String, VideoMonitor>,
    thumb_stats: HashMap<String, ThumbStat>,
    thumb_tone: HashMap<String, ThumbCorners>,
    ready_count: usize,
    last_report: f64,
    last_video_tick: f64,
    last_video_health_report: f64,
    last_fps_tick: f64,
    fps: Arc<Mutex<FpsMeter>>,
}

impl AppState {
    fn new(
        shared: Arc<AppShared>,
        mut window_session: WindowSession,
        handle: AppHandle<AppState>,
        fps: Arc<Mutex<FpsMeter>>,
    ) -> Self {
        let http = shared.connection.clone();
        let tx = spawn_workers(http.clone(), handle.clone());
        let video_queue = VideoQueue::new();
        spawn_video_worker(http.clone(), handle, video_queue.clone());
        if window_session.tabs.is_empty() {
            window_session.tabs.push(TabSession {
                album: http.initial_album.clone(),
                ..TabSession::default()
            });
        }
        let mut tabs = Vec::with_capacity(window_session.tabs.len());
        for session in window_session.tabs {
            let mut tab = TabState::from_session(session, shared.new_tab_id());
            if tab.album.trim().is_empty() {
                tab.album = http.initial_album.clone();
            }
            if tab.album_display.trim().is_empty() {
                tab.album_display = tab.album.clone();
            }
            tabs.push(tab);
        }
        let active_tab = window_session.active_tab.min(tabs.len().saturating_sub(1));
        let active = tabs[active_tab].clone();
        let window_backdrop = window_session
            .backdrop
            .as_deref()
            .map(parse_backdrop)
            .unwrap_or_else(initial_backdrop);
        let show_debug = shared.show_debug();
        let show_hidden = shared.show_hidden();
        let pending_scroll_restore = (active.scroll_x > 0.5 || active.scroll_y > 0.5)
            .then_some((active.scroll_x, active.scroll_y));
        let mut card_size_edit = TextEdit::new(format!("{:.0}", active.target_size));
        card_size_edit.set_caret(card_size_edit.text.len());
        Self {
            shared,
            window_key: window_session.key,
            titlebar_leading_inset: Cell::new(0.0),
            titlebar_trailing_inset: Cell::new(0.0),
            http,
            job_tx: Some(tx),
            video_queue,
            video_ready: HashMap::new(),
            video_playback: HashMap::new(),
            video_estimates: HashMap::new(),
            video_original_paths: HashMap::new(),
            video_original_failed: HashSet::new(),
            tabs,
            active_tab,
            active_tab_id: active.id,
            placement: window_session.placement,
            breadcrumbs: active.breadcrumbs.clone(),
            album_path: active.album_path.clone(),
            breadcrumb_menu: None,
            breadcrumb_zone_hover: false,
            breadcrumb_bar_hover: false,
            breadcrumb_reveal_until: None,
            breadcrumb_scrolled_hidden: false,
            pending_scroll_restore,
            dragging_tab: None,
            tab_drop_hover: None,
            mode: active.mode,
            orientation: active.orientation,
            fit_mode: active.fit_mode,
            window_backdrop,
            album: active.album.clone(),
            album_display: active.album_display.clone(),
            items: Vec::new(),
            total: 0,
            next_page: 1,
            page_in_flight: false,
            started: false,
            album_info_loaded: active.album_info_loaded,
            album_indexed: active.album_indexed,
            album_syncing: active.album_syncing,
            album_direct_media: active.album_direct_media,
            album_nested_media: active.album_nested_media,
            album_rating_level: active.album_rating_level,
            media_loaded: active.media_loaded,
            media_error: active.media_error.clone(),
            last_sync_poll: -100.0,
            media_offset: active.media_offset.clone(),
            pending_new_count: active.pending_new_count,
            pending_deleted_count: active.pending_deleted_count,
            changes_check_in_flight: false,
            changes_check_again: false,
            index_check_pending: false,
            last_changes_check: None,
            auto_refresh_pending: false,
            last_auto_refresh: None,
            media_epoch: 0,
            refresh_in_flight: false,
            refresh_pending: None,
            index_trigger_in_flight: false,
            last_exp_check: -100.0,
            index_active: Vec::new(),
            index_last_done: None,
            index_recent_seen: HashSet::new(),
            last_index_job_id: 0,
            index_hover: false,
            index_poll_in_flight: false,
            last_index_poll: -100.0,
            status: "Starting…".to_string(),
            target_size: active.target_size,
            card_size_edit,
            card_size_hover: false,
            layout_target: 0.0,
            sort_idx: active.sort_idx,
            sort_descending: active.sort_descending,
            sort_seed: active.sort_seed,
            nested: active.nested,
            filters: active.filters.clone(),
            history: active.history.clone(),
            skip_closed_window_record: false,
            ratings: Vec::new(),
            ratings_loaded: false,
            ratings_in_flight: false,
            sort_open: false,
            filter_open: false,
            filter_resolution_open: false,
            filter_ratio_open: false,
            filter_edits: std::array::from_fn(|_| TextEdit::new("")),
            filter_hover_number: None,
            filter_album_input: TextEdit::new(""),
            filter_album_error: None,
            filter_album_lookup_seq: 0,
            blur_revealed: None,
            settings_open: false,
            show_debug,
            show_hidden,
            media_menu: None,
            media_tag_edit: TextEdit::new(""),
            media_tag_focused: false,
            media_menu_counter: 0,
            hovered_media_date: None,
            titlebar_scrolled: false,
            titlebar_hidden: false,
            session_dirty: false,
            layout: Layout::empty(),
            layout_width: 0.0,
            layout_height: 0.0,
            layout_items: usize::MAX,
            layout_mode: active.mode,
            layout_orientation: active.orientation,
            layout_fit: active.fit_mode,
            layout_scale: 1.0,
            scroll_y: Cell::new(active.scroll_y),
            scroll_x: Cell::new(active.scroll_x),
            viewport_w: Cell::new(1200.0),
            viewport_h: Cell::new(800.0),
            scale: Cell::new(1.0),
            cache: None,
            images: HashMap::new(),
            requested: HashSet::new(),
            failed_images: HashSet::new(),
            videos: HashMap::new(),
            video_failed: HashSet::new(),
            video_monitor: HashMap::new(),
            thumb_stats: HashMap::new(),
            thumb_tone: HashMap::new(),
            ready_count: 0,
            last_report: -100.0,
            last_video_tick: -100.0,
            last_video_health_report: -100.0,
            last_fps_tick: -100.0,
            fps,
        }
    }

    fn media_query_spec(&self) -> MediaQuerySpec {
        MediaQuerySpec {
            sort: sort_query_string(self.sort_idx, self.sort_descending, self.sort_seed),
            media_type: self.filters.media_type_param(),
            filter: self.filters.filter_param(&self.ratings),
            exclude: self
                .nested
                .then(|| self.filters.exclude_param())
                .flatten(),
            nested: self.nested,
            show_hidden: self.show_hidden,
        }
    }

    fn effective_rating_level(&self, item: &MediaItem) -> Option<i64> {
        item.rating_level
            .or_else(|| item.album.as_ref().and_then(|album| album.rating_level))
            .or(self.album_rating_level)
    }

    fn effective_rating_policy(&self, item: &MediaItem) -> RatingPolicy {
        self.filters
            .policy_for_level(&self.ratings, self.effective_rating_level(item))
    }

    fn apply_filter_change(&mut self, tx: &mut Tx) {
        self.filters = self.filters.clone().normalized();
        self.sync_filter_edits();
        self.save_active_tab_meta();
        self.sync_window_session();
        self.reset_media(tx);
    }

    fn request_page(&mut self, page: u32) {
        if self.page_in_flight {
            return;
        }
        self.page_in_flight = true;
        self.status = format!("Loading page {page}:");
        let query = self.media_query_spec();
        if let Some(tx) = &self.job_tx {
            let _ = tx.send(Job::Page {
                tab_id: self.active_tab_id,
                epoch: self.media_epoch,
                album: self.album.clone(),
                page,
                query,
            });
        }
    }

    fn apply_page(
        &mut self,
        album: &str,
        query: &MediaQuerySpec,
        requested_page: u32,
        page: MediaPage,
    ) {
        if self.album != album || self.media_query_spec() != *query {
            return;
        }
        self.page_in_flight = false;
        self.media_loaded = true;
        self.media_error = None;
        self.total = page.total;
        let initial_load = self.items.is_empty() && requested_page == 1;
        // Page 1 can arrive after an earlier empty response already advanced
        // `next_page`; accept it whenever the list is still empty.
        let accept =
            (requested_page == 1 && self.items.is_empty()) || requested_page == self.next_page;
        let checked_at = page.checked_at.clone();
        if accept {
            let mut seen: HashSet<String> = self
                .items
                .iter()
                .map(|item| item.key(&self.album))
                .collect();
            for item in page.items {
                if seen.insert(item.key(&self.album)) {
                    self.items.push(item);
                }
            }
            self.next_page = requested_page + 1;
            self.status = format!(
                "{} loaded / {} total (page {})",
                self.items.len(),
                self.total,
                requested_page
            );
        }
        if initial_load {
            if let Some(checked_at) = checked_at {
                self.media_offset = Some(checked_at);
            }
            self.pending_new_count = 0;
            self.pending_deleted_count = 0;
            self.auto_refresh_pending = false;
            self.index_check_pending = true;
        }
        if self.index_check_pending || self.changes_check_again {
            self.changes_check_again = false;
        }
    }

    fn is_scrolled(&self) -> bool {
        if self.is_horizontal() {
            self.scroll_x.get() > 0.5
        } else {
            self.scroll_y.get() > 0.5
        }
    }

    fn request_refresh_all(&mut self, tx: &mut Tx, reason: RefreshReason) {
        if self.refresh_in_flight {
            self.refresh_pending = Some(reason);
            return;
        }
        if !self.started || self.items.is_empty() && !self.media_loaded {
            return;
        }
        let pages = self.next_page.saturating_sub(1).max(1);
        if let Some(tx_jobs) = &self.job_tx {
            self.refresh_in_flight = true;
            let _ = tx_jobs.send(Job::RefreshAll {
                tab_id: self.active_tab_id,
                epoch: self.media_epoch,
                album: self.album.clone(),
                pages,
                query: self.media_query_spec(),
                reason,
            });
            tx.instant();
        }
    }

    fn apply_refreshed_media(
        &mut self,
        album: &str,
        query: &MediaQuerySpec,
        pages: u32,
        _reason: RefreshReason,
        refreshed: RefreshedMedia,
        tx: &mut Tx,
    ) {
        if self.album != album || self.media_query_spec() != *query {
            return;
        }
        self.refresh_in_flight = false;
        self.media_loaded = true;
        self.media_error = None;
        self.items = refreshed.items;
        self.total = refreshed.total;
        self.next_page = pages.saturating_add(1);
        if let Some(checked_at) = refreshed.checked_at {
            self.media_offset = Some(checked_at);
        }
        self.pending_new_count = 0;
        self.pending_deleted_count = 0;
        self.auto_refresh_pending = false;
        self.requested.clear();
        self.failed_images.clear();
        for stat in self.thumb_stats.values_mut() {
            stat.error = None;
        }
        self.layout_items = usize::MAX;
        self.save_active_tab();
        self.sync_window_session();
        if let Some(next) = self.refresh_pending.take() {
            self.request_refresh_all(tx, next);
        } else if self.changes_check_again {
            self.changes_check_again = false;
            self.maybe_request_changes_check(tx);
        }
        tx.instant();
    }

    fn fail_refresh(&mut self, album: &str, query: &MediaQuerySpec, _reason: RefreshReason) {
        if self.album != album || self.media_query_spec() != *query {
            return;
        }
        self.refresh_in_flight = false;
        self.refresh_pending = None;
    }

    fn maybe_request_changes_check(&mut self, _tx: &mut Tx) {
        if !self.started || !self.media_loaded {
            return;
        }
        if self.changes_check_in_flight || self.refresh_in_flight {
            self.changes_check_again = true;
            return;
        }
        let Some(offset) = self.media_offset.clone() else {
            return;
        };
        if let Some(tx_jobs) = &self.job_tx {
            self.changes_check_in_flight = true;
            self.changes_check_again = false;
            self.index_check_pending = false;
            let _ = tx_jobs.send(Job::CheckMediaChanges {
                tab_id: self.active_tab_id,
                epoch: self.media_epoch,
                album: self.album.clone(),
                offset,
                query: self.media_query_spec(),
            });
        }
    }

    fn apply_media_changes(
        &mut self,
        album: &str,
        query: &MediaQuerySpec,
        offset: &str,
        new_count: i64,
        deleted_count: i64,
        tx: &mut Tx,
    ) {
        if self.album != album || self.media_query_spec() != *query {
            return;
        }
        self.changes_check_in_flight = false;
        let current = self.media_offset.as_deref() == Some(offset);
        if current {
            let new_count = new_count.max(0);
            let deleted_count = deleted_count.max(0);
            let changed =
                self.pending_new_count != new_count || self.pending_deleted_count != deleted_count;
            self.pending_new_count = new_count;
            self.pending_deleted_count = deleted_count;
            self.auto_refresh_pending = new_count > 0 || deleted_count > 0;
            if changed {
                tx.instant();
            }
        }
        if self.changes_check_again {
            self.changes_check_again = false;
            self.maybe_request_changes_check(tx);
        }
        if current {
            self.maybe_auto_refresh(tx);
        }
    }

    fn fail_changes_check(&mut self, album: &str, query: &MediaQuerySpec, tx: &mut Tx) {
        if self.album != album || self.media_query_spec() != *query {
            return;
        }
        self.changes_check_in_flight = false;
        if self.changes_check_again {
            self.changes_check_again = false;
            self.maybe_request_changes_check(tx);
        }
    }

    fn maybe_auto_refresh(&mut self, tx: &mut Tx) {
        if !self.auto_refresh_pending {
            return;
        }
        if self.pending_new_count <= 0 && self.pending_deleted_count <= 0 {
            self.auto_refresh_pending = false;
            return;
        }
        if self.is_scrolled() || self.refresh_in_flight || !self.started || !self.media_loaded {
            return;
        }
        if self
            .last_auto_refresh
            .is_some_and(|at| at.elapsed() < Duration::from_millis(500))
        {
            return;
        }
        self.last_auto_refresh = Some(Instant::now());
        self.request_refresh_all(tx, RefreshReason::IndexChanged);
    }

    fn show_new_media(&mut self, tx: &mut Tx) {
        if self.pending_new_count <= 0 && self.pending_deleted_count <= 0 {
            return;
        }
        // Start again from a fresh first page and forget later loaded pages.
        self.reset_media(tx);
    }

    fn trigger_index_refresh(&mut self, tx: &mut Tx) {
        if self.index_trigger_in_flight {
            return;
        }
        let Some(tx_jobs) = &self.job_tx else {
            return;
        };
        self.index_trigger_in_flight = true;
        self.status = "Refreshing album…".to_string();
        let _ = tx_jobs.send(Job::TriggerIndex {
            album: self.album.clone(),
            nested: self.nested,
        });
        tx.instant();
    }

    fn event_affects_current(&self, event: &IndexEvent) -> bool {
        let current_hash = self
            .breadcrumbs
            .last()
            .map(|crumb| crumb.hash.as_str())
            .unwrap_or(self.album.as_str());
        if event.root_hash == current_hash || event.album_hash == current_hash {
            return true;
        }
        if event.root_hash == self.album || event.album_hash == self.album {
            return true;
        }
        self.breadcrumbs.iter().any(|crumb| {
            crumb.hash == event.root_hash
                || crumb.hash == event.album_hash
                || crumb.key() == event.root_hash
                || crumb.key() == event.album_hash
        })
    }

    fn apply_index_status(&mut self, status: IndexStatus, tx: &mut Tx) {
        self.index_poll_in_flight = false;
        let max_job_id = status
            .active
            .iter()
            .chain(status.recent.iter())
            .map(|event| event.job_id)
            .max()
            .unwrap_or(0);
        if max_job_id > 0 && max_job_id < self.last_index_job_id {
            self.index_recent_seen.clear();
        }
        if max_job_id > self.last_index_job_id {
            self.last_index_job_id = max_job_id;
        }
        let mut changed = self.index_active != status.active;
        self.index_active = status.active;
        for event in status.recent {
            if event.done
                && self
                    .index_last_done
                    .as_ref()
                    .is_none_or(|last| event.job_id >= last.job_id)
            {
                self.index_last_done = Some(event.clone());
                changed = true;
            }
            if !self.index_recent_seen.insert(event.job_id) {
                continue;
            }
            if event.done && event.changed && self.event_affects_current(&event) {
                self.index_check_pending = true;
                self.last_changes_check = Some(Instant::now());
                if let Some(tx_jobs) = &self.job_tx {
                    let _ = tx_jobs.send(Job::AlbumInfo {
                        tab_id: self.active_tab_id,
                        album: self.album.clone(),
                    });
                }
                changed = true;
            }
        }
        if !self.index_active.is_empty() {
            let recent_check = self
                .last_changes_check
                .map(|at| at.elapsed().as_secs_f32() >= NEW_MEDIA_CHECK_SECS)
                .unwrap_or(true);
            if recent_check {
                let needs_check = self.index_active.iter().any(|event| {
                    event.changed
                        && self.event_affects_current(event)
                        && (event.new_media > 0
                            || event.deleted_media > 0
                            || event.deleted_albums > 0)
                });
                if needs_check {
                    self.index_check_pending = true;
                    self.last_changes_check = Some(Instant::now());
                }
            }
        }
        if self.index_check_pending {
            self.maybe_request_changes_check(tx);
        }
        if changed {
            tx.instant();
        }
    }

    fn apply_index_trigger_result(&mut self, album: &str, result: Result<(), String>, tx: &mut Tx) {
        if self.album != album {
            return;
        }
        self.index_trigger_in_flight = false;
        match result {
            Ok(()) => {
                if let Some(tx_jobs) = &self.job_tx {
                    let _ = tx_jobs.send(Job::AlbumInfo {
                        tab_id: self.active_tab_id,
                        album: self.album.clone(),
                    });
                }
                tx.instant();
            }
            Err(err) => {
                self.status = format!("Refresh failed: {err}");
                tracing::warn!(target: "core", album = %album, error = %err, "index refresh failed");
                tx.instant();
            }
        }
    }

    fn check_token_expiry(&mut self, now: f64, tx: &mut Tx) {
        if self.http.backend.is_local()
            || !self.started
            || self.refresh_in_flight
            || self.items.is_empty()
        {
            return;
        }
        if now - self.last_exp_check < TOKEN_EXP_CHECK_SECS {
            return;
        }
        self.last_exp_check = now;
        let now_unix = chrono::Utc::now().timestamp();
        let expired = self
            .items
            .iter()
            .any(|item| item.exp > 0 && item.exp <= now_unix + TOKEN_REFRESH_MARGIN_SECS);
        if expired {
            tracing::warn!(target: "http", "media links are about to expire; refreshing pages");
            self.request_refresh_all(tx, RefreshReason::LinkExpired);
        }
    }

    fn active_index_job(&self) -> Option<&IndexEvent> {
        if self.index_active.is_empty() {
            return None;
        }
        self.index_active
            .iter()
            .find(|event| self.event_affects_current(event))
            .or_else(|| self.index_active.first())
    }

    fn set_failed_page(
        &mut self,
        album: &str,
        query: &MediaQuerySpec,
        requested_page: u32,
        err: &str,
    ) {
        if self.album != album || self.media_query_spec() != *query {
            return;
        }
        self.page_in_flight = false;
        self.media_error = Some(err.to_string());
        self.status = format!("Page {requested_page} failed: {err}");
    }

    fn reset_media(&mut self, tx: &mut Tx) {
        self.items.clear();
        self.total = 0;
        self.next_page = 1;
        self.page_in_flight = false;
        self.media_loaded = false;
        self.media_error = None;
        self.media_offset = None;
        self.pending_new_count = 0;
        self.pending_deleted_count = 0;
        self.changes_check_in_flight = false;
        self.changes_check_again = false;
        self.index_check_pending = false;
        self.last_changes_check = None;
        self.auto_refresh_pending = false;
        self.last_auto_refresh = None;
        self.media_epoch = self.media_epoch.wrapping_add(1);
        self.refresh_in_flight = false;
        self.refresh_pending = None;
        self.index_trigger_in_flight = false;
        if let Some(cache) = &self.cache {
            for img in self.images.values() {
                cache.evict(img.id());
            }
        }
        self.images.clear();
        self.requested.clear();
        self.failed_images.clear();
        self.videos.clear();
        self.video_failed.clear();
        self.video_monitor.clear();
        self.video_queue.clear();
        self.video_ready.clear();
        self.video_playback.clear();
        self.video_estimates.clear();
        self.video_original_paths.clear();
        self.video_original_failed.clear();
        self.thumb_stats.clear();
        self.thumb_tone.clear();
        self.ready_count = 0;
        self.layout = Layout::empty();
        self.layout_width = 0.0;
        self.layout_height = 0.0;
        self.layout_items = usize::MAX;
        self.layout_target = 0.0;
        self.layout_mode = self.mode;
        self.layout_orientation = self.orientation;
        self.layout_fit = self.fit_mode;
        self.scroll_y.set(0.0);
        self.scroll_x.set(0.0);
        self.titlebar_scrolled = false;
        self.titlebar_hidden = false;
        self.sort_open = false;
        self.blur_revealed = None;
        self.media_menu = None;
        self.hovered_media_date = None;
        self.pending_scroll_restore = None;
        tx.set_title(self.window_title());
        tx.scroll_to("scroll", 0.0, 0.0);
        tx.instant();
        if let Some(tx_jobs) = &self.job_tx {
            let _ = tx_jobs.send(Job::AlbumInfo {
                tab_id: self.active_tab_id,
                album: self.album.clone(),
            });
        }
        self.request_page(1);
    }

    fn window_title(&self) -> String {
        let display = if self.album_display.trim().is_empty() {
            self.album.trim()
        } else {
            self.album_display.trim()
        };
        format!("{display} • Wepics")
    }

    fn window_count(&self) -> usize {
        self.shared.lock().order.len()
    }

    fn screen_point_for_window(&self, x: f32, y: f32) -> Option<(i32, i32)> {
        let placement = self.placement.as_ref()?;
        let scale = if placement.scale.is_finite() && placement.scale > 0.0 {
            placement.scale as f32
        } else {
            1.0
        };
        Some((
            placement.content_position.0 + (x * scale).round() as i32,
            placement.content_position.1 + (y * scale).round() as i32,
        ))
    }

    fn apply_ratings(&mut self, ratings: Vec<RatingInfo>, tx: &mut Tx) {
        let old_query = self.media_query_spec();
        self.ratings = ratings;
        self.ratings_loaded = true;
        self.ratings_in_flight = false;
        let new_query = self.media_query_spec();
        if self.started
            && old_query != new_query
            && (self.media_loaded || self.page_in_flight || !self.items.is_empty())
        {
            self.reset_media(tx);
        } else {
            self.sync_filter_edits();
            tx.instant();
        }
    }

    fn fail_ratings(&mut self, tx: &mut Tx) {
        self.ratings_loaded = true;
        self.ratings_in_flight = false;
        tx.instant();
    }

    fn apply_album_info(&mut self, album: &str, meta: FetchedAlbum) -> bool {
        if self.album != album {
            return false;
        }
        let FetchedAlbum {
            display,
            breadcrumbs,
            album_path,
            indexed,
            syncing,
            direct_media,
            nested_media,
            rating_level,
        } = meta;
        let old_direct = self.album_direct_media;
        let old_nested = self.album_nested_media;
        let was_syncing = self.album_syncing;
        if display != self.album_display {
            self.album_display = display;
        }
        self.breadcrumbs = breadcrumbs;
        self.album_path = album_path;
        self.album_info_loaded = true;
        self.album_indexed = indexed;
        self.album_syncing = syncing;
        self.album_direct_media = direct_media;
        self.album_nested_media = nested_media;
        self.album_rating_level = rating_level;
        self.breadcrumb_menu = None;
        self.breadcrumb_zone_hover = false;
        self.breadcrumb_bar_hover = false;
        self.breadcrumb_reveal_until = None;
        self.breadcrumb_scrolled_hidden = false;
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            tab.album_display = self.album_display.clone();
            tab.breadcrumbs = self.breadcrumbs.clone();
            tab.album_path = self.album_path.clone();
            tab.album_info_loaded = self.album_info_loaded;
            tab.album_indexed = self.album_indexed;
            tab.album_syncing = self.album_syncing;
            tab.album_direct_media = self.album_direct_media;
            tab.album_nested_media = self.album_nested_media;
            tab.album_rating_level = self.album_rating_level;
        }
        let stats_changed = old_direct != direct_media || old_nested != nested_media;
        let sync_finished = was_syncing && !syncing;
        if self.started
            && self.media_loaded
            && self.items.is_empty()
            && !self.page_in_flight
            && (stats_changed || sync_finished)
        {
            self.request_page(1);
        } else if self.started && self.media_loaded && !self.items.is_empty() && sync_finished {
            self.index_check_pending = true;
        }
        true
    }

    fn switch_album(&mut self, raw: &str, tx: &mut Tx) {
        self.switch_album_internal(raw, true, tx);
    }

    fn switch_album_internal(&mut self, raw: &str, record_history: bool, tx: &mut Tx) {
        let album = raw.trim().trim_matches('/').to_string();
        if album.is_empty() {
            return;
        }
        if album == self.album {
            self.breadcrumb_menu = None;
            tx.instant();
            return;
        }
        if record_history {
            self.history.push(&self.album, &album);
        }
        self.album = album;
        self.album_display = self.album.clone();
        self.breadcrumbs.clear();
        self.album_path = None;
        self.album_info_loaded = false;
        self.album_indexed = false;
        self.album_syncing = false;
        self.album_direct_media = 0;
        self.album_nested_media = 0;
        self.album_rating_level = None;
        self.last_sync_poll = -100.0;
        self.breadcrumb_menu = None;
        self.breadcrumb_zone_hover = false;
        self.breadcrumb_bar_hover = false;
        self.breadcrumb_reveal_until = None;
        self.breadcrumb_scrolled_hidden = false;
        self.filter_open = false;
        self.filter_resolution_open = false;
        self.filter_ratio_open = false;
        self.filter_hover_number = None;
        self.filter_album_error = None;
        self.status = format!("Loading album `{}`…", self.album);
        tracing::info!(target: "core", album = %self.album, "album selected");
        self.reset_media(tx);
        self.save_active_tab();
        self.sync_window_session();
    }

    fn can_go_back(&self) -> bool {
        self.history.can_back()
    }

    fn can_go_forward(&self) -> bool {
        self.history.can_forward()
    }

    fn parent_album_key(&self) -> Option<String> {
        if self.breadcrumbs.len() < 2 {
            return None;
        }
        Some(self.breadcrumbs[self.breadcrumbs.len() - 2].key().to_string())
    }

    fn navigate_history_back(&mut self, tx: &mut Tx) -> bool {
        let current = self.album.clone();
        let Some(target) = self.history.back(&current) else {
            return false;
        };
        self.breadcrumb_menu = None;
        self.switch_album_internal(&target, false, tx);
        true
    }

    fn navigate_history_forward(&mut self, tx: &mut Tx) -> bool {
        let current = self.album.clone();
        let Some(target) = self.history.forward(&current) else {
            return false;
        };
        self.breadcrumb_menu = None;
        self.switch_album_internal(&target, false, tx);
        true
    }

    fn reload_album(&mut self, tx: &mut Tx) {
        self.breadcrumb_menu = None;
        self.settings_open = false;
        self.sort_open = false;
        self.filter_open = false;
        self.filter_resolution_open = false;
        self.filter_ratio_open = false;
        self.filter_hover_number = None;
        self.media_menu = None;
        self.last_sync_poll = -100.0;
        self.save_active_tab_meta();
        self.sync_window_session();
        self.reset_media(tx);
    }

    fn open_new_tab_with_album(&mut self, raw_album: &str, tx: &mut Tx) {
        self.save_active_tab();
        let album = raw_album.trim().trim_matches('/');
        let album = if album.is_empty() {
            "root".to_string()
        } else {
            album.to_string()
        };
        let session = fresh_tab_session(&album);
        let tab = TabState::from_session(session, self.shared.new_tab_id());
        self.tabs.push(tab);
        let index = self.tabs.len() - 1;
        self.breadcrumb_menu = None;
        self.load_tab_runtime(index, Some(tx));
        self.save_active_tab_meta();
        self.sync_window_session();
        tracing::info!(
            target: "core",
            window = %self.window_key,
            album = %self.album,
            tabs = self.tabs.len(),
            "new tab opened"
        );
        tx.instant();
    }

    fn new_default_tab(&mut self, tx: &mut Tx) {
        let initial = self.http.initial_album.trim().trim_matches('/').to_string();
        self.open_new_tab_with_album(&initial, tx);
    }

    fn new_root_tab(&mut self, tx: &mut Tx) {
        self.open_new_tab_with_album("root", tx);
    }

    fn duplicate_current_tab(&mut self, tx: &mut Tx) {
        self.save_active_tab();
        let session = self.active_tab_session();
        let tab = TabState::from_session(session, self.shared.new_tab_id());
        let index = (self.active_tab + 1).min(self.tabs.len());
        self.tabs.insert(index, tab);
        self.breadcrumb_menu = None;
        self.load_tab_runtime(index, Some(tx));
        self.save_active_tab_meta();
        self.sync_window_session();
        tracing::info!(
            target: "core",
            window = %self.window_key,
            album = %self.album,
            tabs = self.tabs.len(),
            "tab duplicated"
        );
        tx.instant();
    }

    fn close_current_window(&mut self, tx: &mut Tx) {
        self.save_active_tab();
        self.sync_window_session();
        tx.close_window();
    }

    fn restore_closed_item(&mut self, tx: &mut Tx) {
        let Some(item) = self.shared.pop_closed() else {
            return;
        };
        match item {
            ClosedEntry::Tab(session) => {
                self.save_active_tab();
                let album = session.album.trim().trim_matches('/').to_string();
                if album.is_empty() {
                    tx.instant();
                    return;
                }
                let mut tab = TabState::from_session(session, self.shared.new_tab_id());
                tab.album = album.clone();
                if tab.album_display.trim().is_empty() {
                    tab.album_display = album;
                }
                self.tabs.push(tab);
                let index = self.tabs.len() - 1;
                self.breadcrumb_menu = None;
                self.load_tab_runtime(index, Some(tx));
                self.save_active_tab_meta();
                self.sync_window_session();
                tracing::info!(
                    target: "core",
                    window = %self.window_key,
                    album = %self.album,
                    tabs = self.tabs.len(),
                    "closed tab restored"
                );
                tx.instant();
            }
            ClosedEntry::Window(mut window) => {
                let key_in_use = self.shared.lock().windows.contains_key(&window.key);
                if key_in_use {
                    window.key = self.shared.allocate_window_key();
                }
                tracing::info!(
                    target: "core",
                    from = %self.window_key,
                    restored = %window.key,
                    "closed window restored"
                );
                open_window_session(self.shared.clone(), window, None, true);
                tx.instant();
            }
        }
    }

    fn sync_card_size_edit(&mut self) {
        let value = format!("{:.0}", self.target_size);
        if self.card_size_edit.text != value {
            self.card_size_edit.text = value;
            self.card_size_edit
                .set_caret(self.card_size_edit.text.len());
        }
    }

    fn parse_card_size_draft(&self) -> Option<f32> {
        let raw = self.card_size_edit.text.trim();
        if raw.is_empty() {
            return None;
        }
        raw.parse::<u32>()
            .ok()
            .map(|value| (value as f32).clamp(CARD_MIN_SIZE, CARD_MAX_SIZE))
    }

    fn set_card_size(&mut self, value: f32) {
        let value = if value.is_finite() {
            value.clamp(CARD_MIN_SIZE, CARD_MAX_SIZE)
        } else {
            self.target_size
        };
        if (value - self.target_size).abs() > 0.01 {
            self.target_size = value;
            self.session_dirty = true;
        }
        self.sync_card_size_edit();
    }

    fn commit_card_size_input(&mut self, _tx: &mut Tx) {
        let next = self
            .parse_card_size_draft()
            .unwrap_or(self.target_size)
            .clamp(CARD_MIN_SIZE, CARD_MAX_SIZE);
        if (next - self.target_size).abs() > 0.01 {
            self.target_size = next;
            self.session_dirty = true;
        }
        self.sync_card_size_edit();
    }

    fn step_card_size(&mut self, delta: f32, _tx: &mut Tx) {
        if self.card_size_edit.focused
            && let Some(value) = self.parse_card_size_draft()
        {
            if (value - self.target_size).abs() > 0.01 {
                self.target_size = value;
                self.session_dirty = true;
            }
        }
        let next = (self.target_size + delta).clamp(CARD_MIN_SIZE, CARD_MAX_SIZE);
        if (next - self.target_size).abs() > 0.01 {
            self.target_size = next;
            self.session_dirty = true;
        }
        let text = format!("{:.0}", self.target_size);
        self.card_size_edit.text = text;
        self.card_size_edit
            .set_caret(self.card_size_edit.text.len());
    }

    fn switch_sort(&mut self, idx: usize, tx: &mut Tx) {
        if idx >= SORT_OPTIONS.len() {
            return;
        }
        self.sort_idx = idx;
        self.sort_descending = SORT_OPTIONS[idx].default_descending;
        if SORT_OPTIONS[idx].key == "random" && self.sort_seed.is_none() {
            self.sort_seed = Some(new_random_seed());
        } else if SORT_OPTIONS[idx].key != "random" {
            self.sort_seed = None;
        }
        self.sort_open = false;
        let query = sort_query_string(self.sort_idx, self.sort_descending, self.sort_seed);
        self.status = format!("Sort: {}", SORT_OPTIONS[idx].label);
        tracing::info!(target: "core", sort = %query, "sort changed");
        self.reset_media(tx);
        self.save_active_tab();
        self.sync_window_session();
    }

    fn toggle_sort_reverse(&mut self, tx: &mut Tx) {
        if SORT_OPTIONS[self.sort_idx].key == "random" {
            return;
        }
        self.sort_descending = !self.sort_descending;
        let query = sort_query_string(self.sort_idx, self.sort_descending, self.sort_seed);
        self.status = format!("Sort: {} ({})", SORT_OPTIONS[self.sort_idx].label, if self.sort_descending { "descending" } else { "ascending" });
        tracing::info!(target: "core", sort = %query, "sort direction changed");
        self.reset_media(tx);
        self.save_active_tab();
        self.sync_window_session();
    }

    fn filter_number_display(&self, field: FilterNumberField) -> String {
        field.display(&self.filters)
    }

    fn write_filter_edit(&mut self, field: FilterNumberField, force: bool) {
        let index = field as usize;
        if index >= self.filter_edits.len() {
            return;
        }
        if !force && self.filter_edits[index].focused {
            return;
        }
        let text = self.filter_number_display(field);
        if self.filter_edits[index].text != text {
            self.filter_edits[index].text = text;
            let len = self.filter_edits[index].text.len();
            self.filter_edits[index].set_caret(len);
        }
    }

    fn sync_filter_edits(&mut self) {
        for field in FilterNumberField::ALL {
            self.write_filter_edit(field, false);
        }
    }

    fn filter_edit_mut(&mut self, field: FilterNumberField) -> &mut TextEdit {
        &mut self.filter_edits[field as usize]
    }

    fn set_filter_number(&mut self, field: FilterNumberField, value: f32) {
        field.set(&mut self.filters, value);
    }

    fn step_filter_number(&mut self, field: FilterNumberField, delta: f32, tx: &mut Tx) {
        let (min, max) = field.bounds();
        let current = field.value(&self.filters);
        let next = if field.is_high() && current >= max && delta > 0.0 {
            max
        } else {
            (current + delta * field.step()).clamp(min, max)
        };
        let before = field.value(&self.filters);
        self.set_filter_number(field, next);
        self.write_filter_edit(field, true);
        if (before - field.value(&self.filters)).abs() > 0.0001 {
            self.apply_filter_change(tx);
        } else {
            self.sync_filter_edits();
            tx.instant();
        }
    }

    fn commit_filter_edit(&mut self, field: FilterNumberField, tx: &mut Tx) {
        let text = self.filter_edits[field as usize].text.trim().to_string();
        let (_, max) = field.bounds();
        let parsed = if text.is_empty()
            || text.eq_ignore_ascii_case("inf")
            || text == "∞"
            || text == "/"
        {
            Some(max)
        } else {
            text.parse::<f32>().ok().filter(|value| value.is_finite())
        };
        let before = field.value(&self.filters);
        if let Some(value) = parsed {
            self.set_filter_number(field, value);
        }
        let after = field.value(&self.filters);
        if (before - after).abs() > 0.0001 {
            self.apply_filter_change(tx);
        } else {
            self.sync_filter_edits();
            tx.instant();
        }
    }

    fn reset_filters(&mut self, tx: &mut Tx) {
        let mut exclusions = std::mem::take(&mut self.filters.album_exclusions);
        for exclusion in &mut exclusions {
            exclusion.enabled = false;
        }
        self.filters = FilterState::default();
        self.filters.album_exclusions = exclusions;
        self.filter_resolution_open = false;
        self.filter_ratio_open = false;
        self.filter_hover_number = None;
        self.filter_album_error = None;
        if self.show_hidden {
            self.show_hidden = false;
            self.shared.set_show_hidden(false);
            self.status = "Hidden media: hidden".to_string();
        }
        self.apply_filter_change(tx);
    }

    fn submit_filter_album_input(&mut self, tx: &mut Tx) {
        let query = self.filter_album_input.text.trim().to_string();
        if query.is_empty() {
            return;
        }
        self.filter_album_error = None;
        self.filter_album_lookup_seq = self.filter_album_lookup_seq.wrapping_add(1).max(1);
        let seq = self.filter_album_lookup_seq;
        let tab_id = self.active_tab_id;
        if let Some(tx_jobs) = &self.job_tx {
            let _ = tx_jobs.send(Job::AlbumResolve { tab_id, seq, query });
        }
        tx.instant();
    }

    fn apply_filter_album_lookup(
        &mut self,
        tab_id: u64,
        seq: u64,
        result: Result<AlbumLookupInfo, String>,
        tx: &mut Tx,
    ) {
        if self.active_tab_id != tab_id || self.filter_album_lookup_seq != seq {
            return;
        }
        match result {
            Ok(info) => {
                let label = info.display_label();
                self.filters.add_album_exclusion(&info.hash, &label);
                self.filter_album_input.text.clear();
                self.filter_album_input.set_caret(0);
                self.filter_album_error = None;
                self.status = format!("Excluded album: {label}");
                self.apply_filter_change(tx);
            }
            Err(err) => {
                let err = err.trim();
                self.filter_album_error = Some(if err.to_ascii_lowercase().contains("not found")
                    || err.contains("404")
                {
                    "Album not found".to_string()
                } else {
                    format!("Album lookup failed: {err}")
                });
                tx.instant();
            }
        }
    }

    fn toggle_filter_album_exclusion(&mut self, key: &str, tx: &mut Tx) {
        self.filters.toggle_album_exclusion(key);
        self.apply_filter_change(tx);
    }

    fn remove_filter_album_exclusion(&mut self, key: &str, tx: &mut Tx) {
        let was_enabled = self
            .filters
            .album_exclusions
            .iter()
            .any(|exclusion| exclusion.key == key && exclusion.enabled);
        self.filters.remove_album_exclusion(key);
        if was_enabled {
            self.apply_filter_change(tx);
        } else {
            self.save_active_tab_meta();
            self.sync_window_session();
            tx.instant();
        }
    }

    fn toggle_filter_type(&mut self, code: &str, tx: &mut Tx) {
        self.filters.toggle_type(code);
        self.apply_filter_change(tx);
    }

    fn context_filter_type(&mut self, code: &str, tx: &mut Tx) {
        self.filters.context_toggle_type(code);
        self.apply_filter_change(tx);
    }

    fn set_rating_policy(&mut self, code: &str, policy: RatingPolicy, tx: &mut Tx) {
        self.filters.set_rating_policy(code, policy);
        self.apply_filter_change(tx);
    }

    fn set_unrated_policy(&mut self, policy: RatingPolicy, tx: &mut Tx) {
        self.filters.unrated_rating = policy;
        self.apply_filter_change(tx);
    }

    fn set_resolution_preset(&mut self, value: &str, tx: &mut Tx) {
        if resolution_preset(value).is_none() {
            return;
        }
        if let Some(preset) = resolution_preset(value) {
            self.filters.resolution_preset = preset.value.to_string();
        }
        self.filter_resolution_open = false;
        self.apply_filter_change(tx);
    }

    fn set_resolution_strict(&mut self, strict: bool, tx: &mut Tx) {
        self.filters.resolution_strict = strict;
        self.apply_filter_change(tx);
    }

    fn set_resolution_orientation(&mut self, orientation: &str, tx: &mut Tx) {
        self.filters.resolution_orientation = orientation.to_string();
        self.apply_filter_change(tx);
    }

    fn set_ratio_preset(&mut self, value: &str, tx: &mut Tx) {
        if ratio_preset(value).is_none() {
            return;
        }
        self.filters.ratio_preset = value.to_string();
        self.filter_ratio_open = false;
        self.apply_filter_change(tx);
    }

    fn set_filter_axis(&mut self, axis: FilterAxis, is_low: bool, value: f32) {
        let value = if value.is_finite() {
            value.clamp(0.0, PIXELS_MAX).round()
        } else {
            0.0
        };
        match axis {
            FilterAxis::Width => {
                if is_low {
                    self.filters.width_min = value.min(self.filters.width_max);
                } else {
                    self.filters.width_max = value.max(self.filters.width_min);
                }
            }
            FilterAxis::Height => {
                if is_low {
                    self.filters.height_min = value.min(self.filters.height_max);
                } else {
                    self.filters.height_max = value.max(self.filters.height_min);
                }
            }
            FilterAxis::LongSide => {
                if is_low {
                    self.filters.resolution_min = value.min(self.filters.resolution_max);
                } else {
                    self.filters.resolution_max = value.max(self.filters.resolution_min);
                }
            }
            FilterAxis::ShortSide => {
                if is_low {
                    self.filters.short_side_min = value.min(self.filters.short_side_max);
                } else {
                    self.filters.short_side_max = value.max(self.filters.short_side_min);
                }
            }
        }
    }

    fn set_filter_size(&mut self, is_low: bool, value: f32) {
        let value = if value.is_finite() { value.clamp(0.0, SIZE_MAX_MB).round() } else { 0.0 };
        if is_low {
            self.filters.size_min_mb = value.min(self.filters.size_max_mb);
        } else {
            self.filters.size_max_mb = value.max(self.filters.size_min_mb);
        }
    }

    fn set_filter_megapixels(&mut self, is_low: bool, value: f32) {
        let value = if value.is_finite() {
            ((value.clamp(0.0, MEGAPIXELS_MAX)) * 10.0).round() / 10.0
        } else {
            0.0
        };
        if is_low {
            self.filters.megapixels_min = value.min(self.filters.megapixels_max);
        } else {
            self.filters.megapixels_max = value.max(self.filters.megapixels_min);
        }
    }

    fn set_filter_ratio(&mut self, is_low: bool, value: f32) {
        let value = if value.is_finite() {
            ((value.clamp(0.0, RATIO_MAX)) * 100.0).round() / 100.0
        } else {
            0.0
        };
        if is_low {
            self.filters.ratio_min = value.min(self.filters.ratio_max);
        } else {
            self.filters.ratio_max = value.max(self.filters.ratio_min);
        }
    }

    fn toggle_nested(&mut self, tx: &mut Tx) {
        self.nested = !self.nested;
        self.status = if self.nested {
            "Nested media: on".to_string()
        } else {
            "Nested media: off".to_string()
        };
        tracing::info!(target: "core", nested = self.nested, "nested media toggled");
        self.reset_media(tx);
        self.save_active_tab();
        self.sync_window_session();
    }

    fn open_album_new_tab(&mut self, album_key: &str, tx: &mut Tx) {
        let album_key = album_key.trim().trim_matches('/').to_string();
        if album_key.is_empty() {
            return;
        }
        self.save_active_tab();
        let current_album = self.album.clone();
        let Some(active) = self.tabs.get(self.active_tab) else {
            return;
        };
        let mut tab = active.clone();
        tab.id = self.shared.new_tab_id();
        tab.album = album_key.clone();
        tab.album_display = album_key.clone();
        tab.breadcrumbs.clear();
        tab.album_path = None;
        tab.album_info_loaded = false;
        tab.album_indexed = false;
        tab.album_syncing = false;
        tab.album_direct_media = 0;
        tab.album_nested_media = 0;
        tab.album_rating_level = None;
        tab.media_loaded = false;
        tab.media_error = None;
        tab.history.push(&current_album, &album_key);
        tab.items.clear();
        tab.total = 0;
        tab.next_page = 1;
        tab.started = false;
        tab.media_offset = None;
        tab.pending_new_count = 0;
        tab.pending_deleted_count = 0;
        tab.scroll_x = 0.0;
        tab.scroll_y = 0.0;
        self.tabs.push(tab);
        let index = self.tabs.len() - 1;
        self.breadcrumb_menu = None;
        self.load_tab_runtime(index, Some(tx));
        self.save_active_tab_meta();
        self.sync_window_session();
        tracing::info!(
            target: "core",
            window = %self.window_key,
            album = %self.album,
            tabs = self.tabs.len(),
            "album opened in new tab"
        );
        tx.instant();
    }

    fn open_album_new_window(&mut self, album_key: &str, tx: &mut Tx) {
        let album_key = album_key.trim().trim_matches('/').to_string();
        if album_key.is_empty() {
            return;
        }
        self.save_active_tab();
        let mut tab = self.active_tab_session();
        tab.album = album_key.clone();
        tab.album_display = album_key.clone();
        tab.breadcrumbs.clear();
        tab.history = NavigationHistory::default();
        tab.scroll_x = 0.0;
        tab.scroll_y = 0.0;
        self.breadcrumb_menu = None;
        let screen = self
            .placement
            .as_ref()
            .map(|placement| (placement.position.0 + 32, placement.position.1 + 32));
        open_tab_window(
            self.shared.clone(),
            tab,
            screen,
            Some(backdrop_name(self.window_backdrop).to_string()),
        );
        tracing::info!(
            target: "core",
            from = %self.window_key,
            album = %album_key,
            "album opened in new window"
        );
        tx.instant();
    }

    fn save_active_tab_meta(&mut self) {
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            tab.album = self.album.clone();
            tab.album_display = if self.album_display.trim().is_empty() {
                self.album.clone()
            } else {
                self.album_display.clone()
            };
            tab.mode = self.mode;
            tab.orientation = self.orientation;
            tab.fit_mode = self.fit_mode;
            tab.target_size = self.target_size;
            tab.sort_idx = self.sort_idx;
            tab.sort_descending = self.sort_descending;
            tab.sort_seed = self.sort_seed;
            tab.nested = self.nested;
            tab.filters = self.filters.clone();
            tab.history = self.history.clone();
            tab.scroll_x = self.scroll_x.get().max(0.0);
            tab.scroll_y = self.scroll_y.get().max(0.0);
            tab.breadcrumbs = self.breadcrumbs.clone();
            tab.album_path = self.album_path.clone();
            tab.album_rating_level = self.album_rating_level;
            tab.media_offset = self.media_offset.clone();
            tab.pending_new_count = self.pending_new_count;
            tab.pending_deleted_count = self.pending_deleted_count;
        }
    }

    fn save_active_tab(&mut self) {
        self.save_active_tab_meta();
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            tab.items = self.items.clone();
            tab.total = self.total;
            tab.next_page = self.next_page;
            tab.started = self.started;
            tab.album_info_loaded = self.album_info_loaded;
            tab.album_indexed = self.album_indexed;
            tab.album_syncing = self.album_syncing;
            tab.album_direct_media = self.album_direct_media;
            tab.album_nested_media = self.album_nested_media;
            tab.album_rating_level = self.album_rating_level;
            tab.media_loaded = self.media_loaded;
            tab.media_error = self.media_error.clone();
        }
    }

    fn active_tab_session(&self) -> TabSession {
        TabSession {
            album: self.album.clone(),
            album_display: if self.album_display.trim().is_empty() {
                self.album.clone()
            } else {
                self.album_display.clone()
            },
            mode: match self.mode {
                LayoutMode::Justified => "justified",
                LayoutMode::Masonry => "masonry",
            }
            .to_string(),
            orientation: match self.orientation {
                Orientation::Vertical => "vertical",
                Orientation::Horizontal => "horizontal",
            }
            .to_string(),
            fit_mode: match self.fit_mode {
                FitMode::FillWindow => "fill",
                FitMode::StrictSize => "strict",
            }
            .to_string(),
            target_size: self.target_size,
            sort: sort_query_string(self.sort_idx, self.sort_descending, self.sort_seed),
            nested: self.nested,
            filters: self.filters.clone(),
            history: self.history.clone(),
            scroll_x: self.scroll_x.get().max(0.0),
            scroll_y: self.scroll_y.get().max(0.0),
            breadcrumbs: self
                .breadcrumbs
                .iter()
                .map(Breadcrumb::to_session)
                .collect(),
        }
    }

    fn build_window_session(&self) -> WindowSession {
        let tabs = self
            .tabs
            .iter()
            .enumerate()
            .map(|(index, tab)| {
                if index == self.active_tab {
                    self.active_tab_session()
                } else {
                    tab.to_session()
                }
            })
            .collect();
        WindowSession {
            key: self.window_key.clone(),
            placement: self.placement.clone(),
            active_tab: self.active_tab,
            tabs,
            backdrop: Some(backdrop_name(self.window_backdrop).to_string()),
        }
    }

    fn sync_window_session(&self) {
        self.shared.sync_window(self.build_window_session());
    }

    fn clear_runtime_media(&mut self) {
        if let Some(cache) = &self.cache {
            for img in self.images.values() {
                cache.evict(img.id());
            }
        }
        self.images.clear();
        self.requested.clear();
        self.failed_images.clear();
        self.videos.clear();
        self.video_failed.clear();
        self.video_monitor.clear();
        self.video_queue.clear();
        self.video_ready.clear();
        self.video_playback.clear();
        self.video_estimates.clear();
        self.video_original_paths.clear();
        self.video_original_failed.clear();
        self.thumb_stats.clear();
        self.thumb_tone.clear();
        self.ready_count = 0;
        self.layout = Layout::empty();
        self.layout_width = 0.0;
        self.layout_height = 0.0;
        self.layout_items = usize::MAX;
        self.layout_target = 0.0;
        self.layout_scale = 1.0;
        self.layout_mode = self.mode;
        self.layout_orientation = self.orientation;
        self.layout_fit = self.fit_mode;
        self.ready_count = 0;
    }

    fn load_tab_runtime(&mut self, index: usize, tx: Option<&mut Tx>) {
        let Some(tab) = self.tabs.get(index).cloned() else {
            return;
        };
        self.clear_runtime_media();
        self.active_tab = index;
        self.active_tab_id = tab.id;
        self.album = tab.album;
        self.album_display = if tab.album_display.trim().is_empty() {
            self.album.clone()
        } else {
            tab.album_display
        };
        self.mode = tab.mode;
        self.orientation = tab.orientation;
        self.fit_mode = tab.fit_mode;
        self.target_size = tab.target_size;
        self.sync_card_size_edit();
        self.sort_idx = tab.sort_idx;
        self.sort_descending = tab.sort_descending;
        self.sort_seed = tab.sort_seed;
        self.nested = tab.nested;
        self.filters = tab.filters.clone();
        self.history = tab.history;
        self.breadcrumbs = tab.breadcrumbs;
        self.album_path = tab.album_path;
        self.breadcrumb_menu = None;
        self.breadcrumb_zone_hover = false;
        self.breadcrumb_bar_hover = false;
        self.breadcrumb_reveal_until = None;
        self.breadcrumb_scrolled_hidden = false;
        self.titlebar_hidden = false;
        self.album_info_loaded = tab.album_info_loaded;
        self.album_indexed = tab.album_indexed;
        self.album_syncing = tab.album_syncing;
        self.album_direct_media = tab.album_direct_media;
        self.album_nested_media = tab.album_nested_media;
        self.album_rating_level = tab.album_rating_level;
        self.media_loaded = tab.media_loaded;
        self.media_error = tab.media_error;
        self.last_sync_poll = -100.0;
        self.media_offset = tab.media_offset;
        self.pending_new_count = tab.pending_new_count;
        self.pending_deleted_count = tab.pending_deleted_count;
        self.index_hover = false;
        self.changes_check_in_flight = false;
        self.changes_check_again = false;
        self.index_check_pending = false;
        self.last_changes_check = None;
        self.auto_refresh_pending = false;
        self.last_auto_refresh = None;
        self.media_epoch = self.media_epoch.wrapping_add(1);
        self.refresh_in_flight = false;
        self.refresh_pending = None;
        self.index_trigger_in_flight = false;
        self.last_exp_check = -100.0;
        self.items = tab.items;
        self.total = tab.total;
        self.next_page = tab.next_page;
        self.started = tab.started;
        self.page_in_flight = false;
        self.status = if self.started {
            format!("{} loaded / {} total", self.items.len(), self.total)
        } else {
            format!("Loading album `{}`…", self.album)
        };
        self.scroll_x.set(tab.scroll_x.max(0.0));
        self.scroll_y.set(tab.scroll_y.max(0.0));
        self.titlebar_scrolled = tab.scroll_y > 0.5;
        self.pending_scroll_restore = (tab.scroll_x > 0.5 || tab.scroll_y > 0.5)
            .then_some((tab.scroll_x.max(0.0), tab.scroll_y.max(0.0)));
        self.sort_open = false;
        self.filter_open = false;
        self.filter_resolution_open = false;
        self.filter_ratio_open = false;
        self.filter_hover_number = None;
        self.filter_album_input = TextEdit::new("");
        self.filter_album_error = None;
        self.blur_revealed = None;
        self.card_size_hover = false;
        self.settings_open = false;
        self.show_debug = self.shared.show_debug();
        self.sync_filter_edits();
        self.show_hidden = self.shared.show_hidden();
        self.media_menu = None;
        self.hovered_media_date = None;
        if let Some(tx) = tx {
            tx.set_title(self.window_title());
            if self.pending_scroll_restore.is_none() {
                tx.scroll_to("scroll", 0.0, 0.0);
            }
            tx.instant();
        }
    }

    fn activate_tab(&mut self, index: usize, tx: &mut Tx) {
        if index >= self.tabs.len() || index == self.active_tab {
            return;
        }
        self.save_active_tab();
        self.load_tab_runtime(index, Some(tx));
        self.save_active_tab_meta();
        self.sync_window_session();
    }

    fn activate_tab_by_id(&mut self, tab_id: u64, tx: &mut Tx) {
        if let Some(index) = self.tabs.iter().position(|tab| tab.id == tab_id) {
            self.activate_tab(index, tx);
        }
    }

    fn close_tab_by_id(&mut self, tab_id: u64, tx: &mut Tx) {
        if let Some(index) = self.tabs.iter().position(|tab| tab.id == tab_id) {
            self.close_tab(index, tx);
        }
    }

    fn tab_session_by_id(&self, tab_id: u64) -> Option<TabSession> {
        let index = self.tabs.iter().position(|tab| tab.id == tab_id)?;
        if index == self.active_tab {
            Some(self.active_tab_session())
        } else {
            Some(self.tabs[index].to_session())
        }
    }

    fn close_tab(&mut self, index: usize, tx: &mut Tx) {
        if index >= self.tabs.len() {
            return;
        }
        if self.tabs.len() <= 1 {
            tx.close_window();
            return;
        }
        self.save_active_tab();
        let closed = self.tabs[index].to_session();
        self.shared.push_closed_tab(closed);
        if index == self.active_tab {
            self.tabs.remove(index);
            let next = index.min(self.tabs.len() - 1);
            self.active_tab = next;
            self.load_tab_runtime(next, Some(tx));
        } else {
            self.tabs.remove(index);
            if index < self.active_tab {
                self.active_tab -= 1;
            }
            self.active_tab_id = self.tabs[self.active_tab].id;
        }
        self.save_active_tab_meta();
        self.sync_window_session();
        tracing::info!(target: "core", window = %self.window_key, tabs = self.tabs.len(), "tab closed");
        tx.instant();
    }

    fn remove_tab_by_id(&mut self, tab_id: u64, tx: &mut Tx) {
        if let Some(index) = self.tabs.iter().position(|tab| tab.id == tab_id) {
            self.close_tab(index, tx);
        }
    }

    fn reorder_tab(&mut self, tab_id: u64, target: Option<usize>, tx: &mut Tx) {
        let Some(from) = self.tabs.iter().position(|tab| tab.id == tab_id) else {
            return;
        };
        self.save_active_tab();
        let active_id = self.active_tab_id;
        let tab = self.tabs.remove(from);
        let len = self.tabs.len();
        let dest = match target {
            Some(index) if from < index => index.saturating_sub(1),
            Some(index) => index,
            None => len,
        }
        .min(len);
        self.tabs.insert(dest, tab);
        if let Some(active) = self.tabs.iter().position(|tab| tab.id == active_id) {
            self.active_tab = active;
        }
        self.save_active_tab_meta();
        self.sync_window_session();
        tx.instant();
    }

    fn accept_tab_drop(&mut self, payload: &TabDragPayload, target: Option<usize>, tx: &mut Tx) {
        if payload.source_window == self.window_key {
            self.reorder_tab(payload.source_tab_id, target, tx);
            return;
        }
        self.save_active_tab();
        let mut tab = TabState::from_session(payload.tab.clone(), self.shared.new_tab_id());
        if tab.album.trim().is_empty() {
            return;
        }
        if tab.album_display.trim().is_empty() {
            tab.album_display = tab.album.clone();
        }
        let len = self.tabs.len();
        let index = target.unwrap_or(len).min(len);
        self.tabs.insert(index, tab);
        self.load_tab_runtime(index, Some(tx));
        self.shared
            .request_tab_removal(payload.source_window.clone(), payload.source_tab_id);
        self.save_active_tab_meta();
        self.sync_window_session();
        tracing::info!(
            target: "core",
            from = %payload.source_window,
            to = %self.window_key,
            "tab moved to window"
        );
        tx.focus_window(self.window_key.clone());
        tx.instant();
    }

    fn detach_tab_to_new_window(&mut self, tab_id: u64, screen: Option<(i32, i32)>, tx: &mut Tx) {
        let Some(index) = self.tabs.iter().position(|tab| tab.id == tab_id) else {
            return;
        };
        let backdrop = Some(backdrop_name(self.window_backdrop).to_string());
        if self.tabs.len() <= 1 {
            self.save_active_tab();
            let session = self.tabs[index].to_session();
            open_tab_window(self.shared.clone(), session, screen, backdrop);
            self.skip_closed_window_record = true;
            tx.close_window();
            tx.instant();
            return;
        }
        self.save_active_tab();
        let session = self.tabs[index].to_session();
        let removed_active = index == self.active_tab;
        self.tabs.remove(index);
        if removed_active {
            let next = index.min(self.tabs.len() - 1);
            self.active_tab = next;
            self.load_tab_runtime(next, Some(tx));
        } else if index < self.active_tab {
            self.active_tab -= 1;
            self.active_tab_id = self.tabs[self.active_tab].id;
        }
        self.save_active_tab_meta();
        self.sync_window_session();
        open_tab_window(self.shared.clone(), session, screen, backdrop);
        tx.instant();
    }

    fn handle_tab_drag_end(&mut self, outcome: rune::PayloadDragOutcome, tx: &mut Tx) {
        let Some(payload) = self.dragging_tab.take() else {
            self.tab_drop_hover = None;
            return;
        };
        self.tab_drop_hover = None;
        match outcome {
            rune::PayloadDragOutcome::ReleasedOutside { screen } => {
                self.detach_tab_to_new_window(payload.source_tab_id, screen, tx);
            }
            rune::PayloadDragOutcome::Dropped => {
                self.process_tab_removals(tx);
            }
            _ => {}
        }
        tx.instant();
    }

    fn process_tab_removals(&mut self, tx: &mut Tx) {
        let removed = self.shared.take_tab_removals(&self.window_key);
        for tab_id in removed {
            self.remove_tab_by_id(tab_id, tx);
        }
        // A tab dropped onto another window leaves its source via the shared
        // registry; dragging is only enabled with at least two tabs, so the
        // source window always keeps a remaining tab.
    }

    fn toggle_debug(&mut self) {
        self.show_debug = !self.show_debug;
        self.shared.set_show_debug(self.show_debug);
    }

    fn toggle_show_hidden(&mut self, tx: &mut Tx) {
        self.show_hidden = !self.show_hidden;
        self.shared.set_show_hidden(self.show_hidden);
        self.status = if self.show_hidden {
            "Hidden media: shown".to_string()
        } else {
            "Hidden media: hidden".to_string()
        };
        tracing::info!(
            target: "core",
            show_hidden = self.show_hidden,
            "hidden media visibility toggled"
        );
        self.reset_media(tx);
    }

    fn close_media_menu(&mut self, tx: &mut Tx) {
        if self.media_menu.take().is_some() {
            tx.animated();
        }
    }

    fn media_menu_activate_action(&mut self, action: MediaMenuAction, tx: &mut Tx) {
        match action {
            MediaMenuAction::OpenWith => self.open_media_with(tx),
            MediaMenuAction::ToggleHidden => {
                let hidden = !self
                    .media_menu
                    .as_ref()
                    .is_some_and(|menu| menu.item.hidden);
                self.set_media_hidden(hidden, tx);
            }
            MediaMenuAction::ExcludeAlbum => {
                let Some(album) = self
                    .media_menu
                    .as_ref()
                    .and_then(|menu| menu.item.album.clone())
                else {
                    return;
                };
                let label = album_display_label(None, &album.name, album.alias.as_deref(), &album.hash);
                self.media_menu = None;
                self.filters.add_album_exclusion(&album.hash, &label);
                self.status = format!("Excluded album: {label}");
                self.apply_filter_change(tx);
            }
            MediaMenuAction::RatingToggle => {
                if let Some(menu) = self.media_menu.as_mut() {
                    menu.rating_open = !menu.rating_open;
                }
                tx.instant();
            }
            MediaMenuAction::RatingNone => self.set_media_rating(None, tx),
            MediaMenuAction::Rating { level, .. } => self.set_media_rating(Some(level), tx),
            MediaMenuAction::CopyFile => self.copy_media_file(tx),
            MediaMenuAction::CopyPath => self.copy_media_path(tx),
        }
    }

    fn media_menu_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if ev.mods.cmd || ev.mods.ctrl || ev.mods.alt {
            return false;
        }
        if matches!(ev.key, Key::Text(_) | Key::Backspace | Key::Delete) {
            if let Some(menu) = self.media_menu.as_mut()
                && menu.nav != MediaMenuNav::Input
            {
                menu.nav = MediaMenuNav::Input;
                tx.instant();
            }
            return false;
        }
        let Some(menu) = self.media_menu.as_ref() else {
            return false;
        };
        let query_text = self.media_tag_edit.text.clone();
        if !query_text.trim().is_empty() {
            let (suggestions, create_new) = media_menu_dropdown(menu, &query_text);
            let mut items = suggestions;
            if let Some(create) = create_new {
                items.push(create);
            }
            if items.is_empty() {
                return false;
            }
            let nav = match menu.nav {
                MediaMenuNav::Dropdown(index) if index < items.len() => {
                    MediaMenuNav::Dropdown(index)
                }
                _ => MediaMenuNav::Input,
            };
            let mut next_nav: Option<MediaMenuNav> = None;
            let mut choose: Option<String> = None;
            let mut consume = false;
            match &ev.key {
                Key::Down => {
                    consume = true;
                    next_nav = Some(match nav {
                        MediaMenuNav::Dropdown(index) => {
                            MediaMenuNav::Dropdown((index + 1).min(items.len() - 1))
                        }
                        _ => MediaMenuNav::Dropdown(0),
                    });
                }
                Key::Up => {
                    if let MediaMenuNav::Dropdown(index) = nav {
                        next_nav = Some(if index > 0 {
                            MediaMenuNav::Dropdown(index - 1)
                        } else {
                            MediaMenuNav::Input
                        });
                        consume = true;
                    }
                }
                Key::Enter => {
                    if let MediaMenuNav::Dropdown(index) = nav
                        && let Some(name) = items.get(index)
                    {
                        choose = Some(name.clone());
                        consume = true;
                    }
                }
                Key::Escape => {
                    if matches!(nav, MediaMenuNav::Dropdown(_)) {
                        next_nav = Some(MediaMenuNav::Input);
                        consume = true;
                    }
                }
                _ => {}
            }
            if let Some(menu) = self.media_menu.as_mut()
                && let Some(next) = next_nav
                && menu.nav != next
            {
                menu.nav = next;
                tx.instant();
            }
            if let Some(name) = choose {
                self.choose_media_tag(&name, tx);
                return true;
            }
            return consume;
        }
        let recent = self.shared.recent_tags();
        let capsules = media_menu_capsules(menu, &recent);
        let actions = media_menu_actions(menu);
        let rows = media_tag_rows(&capsules, 316.0);
        let nav = match menu.nav {
            MediaMenuNav::Tag(index) if index < capsules.len() => MediaMenuNav::Tag(index),
            MediaMenuNav::Action(index) if index < actions.len() => MediaMenuNav::Action(index),
            MediaMenuNav::Input => MediaMenuNav::Input,
            _ => MediaMenuNav::Input,
        };
        let mut next_nav: Option<MediaMenuNav> = None;
        let mut set_rating_open: Option<bool> = None;
        let mut activate_tag: Option<String> = None;
        let mut activate_action: Option<MediaMenuAction> = None;
        let mut consume = false;

        match &ev.key {
            Key::Down => {
                consume = true;
                let target = match nav {
                    MediaMenuNav::Input => {
                        if !capsules.is_empty() {
                            MediaMenuNav::Tag(0)
                        } else if !actions.is_empty() {
                            MediaMenuNav::Action(0)
                        } else {
                            MediaMenuNav::Input
                        }
                    }
                    MediaMenuNav::Tag(index) => match media_tag_row_target(&rows, index, 1) {
                        Some(next) => MediaMenuNav::Tag(next),
                        None if !actions.is_empty() => MediaMenuNav::Action(0),
                        None => MediaMenuNav::Input,
                    },
                    MediaMenuNav::Action(index) => {
                        if index + 1 < actions.len() {
                            MediaMenuNav::Action(index + 1)
                        } else {
                            MediaMenuNav::Input
                        }
                    }
                    MediaMenuNav::Dropdown(_) => MediaMenuNav::Input,
                };
                next_nav = Some(target);
            }
            Key::Up => {
                consume = true;
                let target = match nav {
                    MediaMenuNav::Input => {
                        if !actions.is_empty() {
                            MediaMenuNav::Action(actions.len() - 1)
                        } else if !capsules.is_empty() {
                            MediaMenuNav::Tag(capsules.len() - 1)
                        } else {
                            MediaMenuNav::Input
                        }
                    }
                    MediaMenuNav::Tag(index) => match media_tag_row_target(&rows, index, -1) {
                        Some(previous) => MediaMenuNav::Tag(previous),
                        None => MediaMenuNav::Input,
                    },
                    MediaMenuNav::Action(index) => {
                        if index > 0 {
                            MediaMenuNav::Action(index - 1)
                        } else if !capsules.is_empty() {
                            MediaMenuNav::Tag(capsules.len() - 1)
                        } else {
                            MediaMenuNav::Input
                        }
                    }
                    MediaMenuNav::Dropdown(_) => MediaMenuNav::Input,
                };
                next_nav = Some(target);
            }
            Key::Left => match nav {
                MediaMenuNav::Tag(index) => {
                    if !capsules.is_empty() {
                        let previous = (index + capsules.len() - 1) % capsules.len();
                        next_nav = Some(MediaMenuNav::Tag(previous));
                    } else {
                        next_nav = Some(MediaMenuNav::Input);
                    }
                    consume = true;
                }
                MediaMenuNav::Action(index) => {
                    if let Some(action) = actions.get(index).copied() {
                        match action {
                            MediaMenuAction::RatingToggle if menu.rating_open => {
                                set_rating_open = Some(false);
                                consume = true;
                            }
                            MediaMenuAction::RatingNone | MediaMenuAction::Rating { .. } => {
                                set_rating_open = Some(false);
                                if let Some(parent) = actions
                                    .iter()
                                    .position(|item| *item == MediaMenuAction::RatingToggle)
                                {
                                    next_nav = Some(MediaMenuNav::Action(parent));
                                }
                                consume = true;
                            }
                            _ => {}
                        }
                    }
                }
                MediaMenuNav::Input | MediaMenuNav::Dropdown(_) => {}
            },
            Key::Right => match nav {
                MediaMenuNav::Tag(index) => {
                    if !capsules.is_empty() {
                        let next = (index + 1) % capsules.len();
                        next_nav = Some(MediaMenuNav::Tag(next));
                    } else {
                        next_nav = Some(MediaMenuNav::Input);
                    }
                    consume = true;
                }
                MediaMenuNav::Action(index) => {
                    if matches!(actions.get(index), Some(MediaMenuAction::RatingToggle))
                        && !menu.rating_open
                    {
                        set_rating_open = Some(true);
                        consume = true;
                    }
                }
                MediaMenuNav::Input | MediaMenuNav::Dropdown(_) => {}
            },
            Key::Enter => match nav {
                MediaMenuNav::Input | MediaMenuNav::Dropdown(_) => {}
                MediaMenuNav::Tag(index) => {
                    if let Some((name, _)) = capsules.get(index) {
                        activate_tag = Some(name.clone());
                        consume = true;
                    }
                }
                MediaMenuNav::Action(index) => {
                    if let Some(action) = actions.get(index).copied() {
                        activate_action = Some(action);
                        consume = true;
                    }
                }
            },
            Key::Escape => {
                if nav != MediaMenuNav::Input {
                    next_nav = Some(MediaMenuNav::Input);
                    consume = true;
                }
            }
            _ => {}
        }

        let mut changed = false;
        if let Some(menu) = self.media_menu.as_mut() {
            if let Some(open) = set_rating_open
                && menu.rating_open != open
            {
                menu.rating_open = open;
                changed = true;
            }
            if let Some(next) = next_nav
                && menu.nav != next
            {
                menu.nav = next;
                changed = true;
            }
        }
        if changed {
            tx.instant();
        }
        if let Some(name) = activate_tag {
            self.toggle_media_tag(&name, tx);
            return true;
        }
        if let Some(action) = activate_action {
            self.media_menu_activate_action(action, tx);
            return true;
        }
        consume
    }

    fn open_media_menu(&mut self, idx: usize, anchor: MenuAnchor, tx: &mut Tx) {
        let Some(item) = self.items.get(idx).cloned() else {
            return;
        };
        let sign_album = self.sign_album(&item);
        let item_key = item.key(&self.album);
        self.media_menu_counter = self.media_menu_counter.wrapping_add(1).max(1);
        let id = self.media_menu_counter;
        let tab_id = self.active_tab_id;
        let epoch = self.media_epoch;
        let media_hash = item.hash.clone();
        self.media_tag_edit = TextEdit::new("");
        self.media_tag_focused = false;
        self.media_menu = Some(MediaContextMenu {
            tab_id,
            epoch,
            id,
            seq: 0,
            item_key,
            sign_album: sign_album.clone(),
            item,
            anchor,
            loading: true,
            error: None,
            attached: Vec::new(),
            tags: Vec::new(),
            ratings: Vec::new(),
            rating_open: false,
            nav: MediaMenuNav::Input,
        });
        self.sort_open = false;
        self.filter_open = false;
        self.filter_resolution_open = false;
        self.filter_ratio_open = false;
        self.settings_open = false;
        self.breadcrumb_menu = None;
        if let Some(tx_jobs) = &self.job_tx {
            let _ = tx_jobs.send(Job::MediaMenu {
                tab_id,
                epoch,
                menu_id: id,
                seq: 0,
                sign_album,
                media_hash,
            });
        }
        tx.focus_when_shown("media-tag-input", false);
        tx.animated();
    }

    fn apply_media_menu_result(
        &mut self,
        menu_id: u64,
        seq: u64,
        result: Result<MediaMenuInfo, String>,
        attached_tag: Option<String>,
        tx: &mut Tx,
    ) {
        let Some(menu) = self.media_menu.as_mut() else {
            return;
        };
        if menu.id != menu_id || menu.seq != seq {
            return;
        }
        menu.loading = false;
        match result {
            Ok(info) => {
                menu.attached = info.attached;
                menu.item.tags = menu.attached.clone();
                let attached_names = menu.attached.clone();
                let item_key = menu.item_key.clone();
                for item in &mut self.items {
                    if item.key(&self.album) == item_key {
                        item.tags = menu.attached.clone();
                        break;
                    }
                }
                menu.tags = info.tags;
                menu.ratings = info.ratings;
                menu.error = None;
                if let Some(tag) = attached_tag
                    && attached_names
                        .iter()
                        .any(|name| name.eq_ignore_ascii_case(&tag))
                {
                    self.shared.push_recent_tag(&tag);
                }
                self.layout_items = usize::MAX;
            }
            Err(err) => {
                menu.error = Some(err);
            }
        }
        tx.instant();
    }

    fn toggle_media_tag(&mut self, name: &str, tx: &mut Tx) {
        let name = name.trim().to_ascii_lowercase();
        if name.is_empty() {
            return;
        }
        let Some(menu) = self.media_menu.as_mut() else {
            return;
        };
        let attached = menu
            .attached
            .iter()
            .any(|tag| tag.eq_ignore_ascii_case(&name));
        let desired = !attached;
        menu.seq = menu.seq.wrapping_add(1);
        let seq = menu.seq;
        menu.error = None;
        let job = Job::MediaTagSet {
            tab_id: menu.tab_id,
            epoch: menu.epoch,
            menu_id: menu.id,
            seq,
            sign_album: menu.sign_album.clone(),
            media_hash: menu.item.hash.clone(),
            tag: name,
            attached: desired,
        };
        if let Some(tx_jobs) = &self.job_tx {
            let _ = tx_jobs.send(job);
        }
        tx.instant();
    }

    fn choose_media_tag(&mut self, name: &str, tx: &mut Tx) {
        self.media_tag_edit.text.clear();
        self.media_tag_edit.set_caret(0);
        self.media_tag_focused = false;
        tx.blur();
        self.toggle_media_tag(name, tx);
    }

    fn submit_media_tag_input(&mut self, tx: &mut Tx) {
        let name = self.media_tag_edit.text.trim().to_ascii_lowercase();
        if name.is_empty() {
            return;
        }
        self.choose_media_tag(&name, tx);
    }

    fn send_media_update(
        &mut self,
        hidden: Option<bool>,
        rating_level: Option<Option<i64>>,
        tx: &mut Tx,
    ) {
        let Some(menu) = self.media_menu.as_mut() else {
            return;
        };
        menu.error = None;
        let job = Job::MediaUpdate {
            tab_id: menu.tab_id,
            epoch: menu.epoch,
            sign_album: menu.sign_album.clone(),
            media_hash: menu.item.hash.clone(),
            item_key: menu.item_key.clone(),
            hidden,
            rating_level,
        };
        if let Some(tx_jobs) = &self.job_tx {
            let _ = tx_jobs.send(job);
        }
        tx.instant();
    }

    fn apply_media_update(
        &mut self,
        tab_id: u64,
        epoch: u64,
        item_key: String,
        result: Result<MediaItem, String>,
        tx: &mut Tx,
    ) {
        if self.active_tab_id != tab_id || self.media_epoch != epoch {
            return;
        }
        match result {
            Ok(updated) => {
                let mut found = false;
                let mut rating_hidden = false;
                for item in &mut self.items {
                    if item.key(&self.album) == item_key {
                        item.hidden = updated.hidden;
                        item.rating_level = updated.rating_level;
                        item.sign = updated.sign.clone();
                        item.exp = updated.exp;
                        let effective = item
                            .rating_level
                            .or_else(|| item.album.as_ref().and_then(|album| album.rating_level))
                            .or(self.album_rating_level);
                        rating_hidden = self.filters.policy_for_level(&self.ratings, effective)
                            == RatingPolicy::Hide;
                        found = true;
                        break;
                    }
                }
                if let Some(menu) = self.media_menu.as_mut()
                    && menu.item_key == item_key
                {
                    menu.item.hidden = updated.hidden;
                    menu.item.rating_level = updated.rating_level;
                    menu.item.sign = updated.sign.clone();
                    menu.item.exp = updated.exp;
                }
                let should_remove = (updated.hidden && !self.show_hidden) || rating_hidden;
                if found && should_remove {
                    if let Some(pos) = self
                        .items
                        .iter()
                        .position(|item| item.key(&self.album) == item_key)
                    {
                        self.items.remove(pos);
                        self.total = (self.total - 1).max(0);
                    }
                }
                self.layout_items = usize::MAX;
                self.media_menu = None;
                if should_remove {
                    self.request_refresh_all(tx, RefreshReason::IndexChanged);
                }
                tx.instant();
            }
            Err(err) => {
                let current_menu = self
                    .media_menu
                    .as_mut()
                    .filter(|menu| menu.item_key == item_key);
                if let Some(menu) = current_menu {
                    menu.error = Some(err);
                } else {
                    tracing::warn!(
                        target: "core",
                        item = %item_key,
                        error = %err,
                        "media update failed"
                    );
                    self.status = format!("Media update failed: {err}");
                }
                tx.instant();
            }
        }
    }

    fn open_media_with(&mut self, tx: &mut Tx) {
        let Some(menu) = self.media_menu.take() else {
            return;
        };
        let path_hint = if self.http.backend.is_local() {
            self.media_local_path_hint(&menu.item)
        } else {
            None
        };
        if let Some(tx_jobs) = &self.job_tx {
            let _ = tx_jobs.send(Job::OpenMediaWith {
                sign_album: menu.sign_album,
                media_hash: menu.item.hash,
                path_hint,
            });
        }
        tx.instant();
    }

    fn copy_media_file(&mut self, tx: &mut Tx) {
        let Some(menu) = self.media_menu.take() else {
            return;
        };
        let path_hint = self.media_local_path_hint(&menu.item);
        if menu.item.size > MAX_CLIPBOARD_FILE_BYTES {
            self.status = "File is larger than 50 MiB".to_string();
            tx.instant();
            return;
        }
        if !self.http.backend.is_local() && path_hint.is_none() {
            self.status = "File path is unavailable".to_string();
            tx.instant();
            return;
        }
        if let Some(tx_jobs) = &self.job_tx {
            let _ = tx_jobs.send(Job::CopyMediaFile {
                sign_album: menu.sign_album,
                media_hash: menu.item.hash,
                path_hint,
            });
        }
        tx.instant();
    }

    fn copy_media_path(&mut self, tx: &mut Tx) {
        let Some(menu) = self.media_menu.take() else {
            return;
        };
        let path_hint = self.media_local_path_hint(&menu.item);
        if !self.http.backend.is_local() && path_hint.is_none() {
            self.status = "File path is unavailable".to_string();
            tx.instant();
            return;
        }
        if let Some(tx_jobs) = &self.job_tx {
            let _ = tx_jobs.send(Job::CopyMediaPath {
                sign_album: menu.sign_album,
                media_hash: menu.item.hash,
                path_hint,
            });
        }
        tx.instant();
    }

    fn set_media_hidden(&mut self, hidden: bool, tx: &mut Tx) {
        self.send_media_update(Some(hidden), None, tx);
    }

    fn set_media_rating(&mut self, rating_level: Option<i64>, tx: &mut Tx) {
        self.send_media_update(None, Some(rating_level), tx);
    }

    fn media_local_path_hint(&self, item: &MediaItem) -> Option<PathBuf> {
        let album_dir = item
            .album
            .as_ref()
            .and_then(|album| album.path.as_deref())
            .or(self.album_path.as_deref())?
            .trim();
        if album_dir.is_empty() {
            return None;
        }
        let file_name = item.file_name()?;
        Some(PathBuf::from(album_dir).join(file_name))
    }

    fn open_media(&mut self, idx: usize, _tx: &mut Tx) {
        let Some(item) = self.items.get(idx).cloned() else {
            return;
        };
        let sign_album = self.sign_album(&item);
        let path_hint = if self.http.backend.is_local() {
            self.media_local_path_hint(&item)
        } else {
            None
        };
        if let Some(tx_jobs) = &self.job_tx {
            let _ = tx_jobs.send(Job::OpenMedia {
                sign_album,
                media_hash: item.hash.clone(),
                sign: item.sign.clone(),
                exp: item.exp,
                path_hint,
            });
        }
    }

    fn horizontal_breadcrumbs_visible(&self) -> bool {
        if self.breadcrumb_menu.is_some() || self.breadcrumb_bar_hover {
            return true;
        }
        if self.breadcrumb_scrolled_hidden {
            return false;
        }
        self.breadcrumb_reveal_until
            .is_some_and(|until| Instant::now() < until)
    }

    fn reveal_horizontal_breadcrumbs(&mut self) {
        self.breadcrumb_scrolled_hidden = false;
        self.breadcrumb_reveal_until = Some(Instant::now() + Duration::from_secs(3));
    }

    fn navigate_breadcrumb(&mut self, key: &str, tx: &mut Tx) {
        self.breadcrumb_menu = None;
        if self.album == key {
            tx.instant();
            return;
        }
        self.switch_album(key, tx);
    }

    fn recompute_layout(&mut self) {
        self.layout_target = self.target_size;
        self.layout_scale = self.scale.get().max(1.0);
        self.layout_height = self.viewport_h.get();
        let avail_w = (self.layout_width - PAD_X * 2.0).max(120.0);
        let avail_h = (self.layout_height - PAD_X).max(160.0);
        let (rows, total_h, just_w) = compute_justified(
            &self.items,
            avail_w,
            avail_h,
            self.target_size,
            self.orientation,
            self.fit_mode,
        );
        let (cards, strips, masonry_h, masonry_w) = compute_masonry(
            &self.items,
            avail_w,
            avail_h,
            self.target_size,
            self.orientation,
            self.fit_mode,
        );
        self.layout.version = self.layout.version.wrapping_add(1);
        self.layout.width_bucket = self.layout_width.round() as u32;
        self.layout.rows = rows;
        self.layout.total_h = total_h;
        self.layout.just_w = just_w;
        self.layout.cards = cards;
        self.layout.strips = strips;
        self.layout.masonry_h = masonry_h;
        self.layout.masonry_w = masonry_w;
        self.layout_items = self.items.len();
        self.layout_mode = self.mode;
        self.layout_orientation = self.orientation;
        self.layout_fit = self.fit_mode;
    }

    fn breadcrumbs_in_titlebar_for_width(&self, width: f32) -> bool {
        #[cfg(target_os = "windows")]
        let default_trailing_inset = Titlebar::CAPTION_BUTTON_WIDTH * 3.0;
        #[cfg(not(target_os = "windows"))]
        let default_trailing_inset = 0.0;
        let trailing_inset = self
            .titlebar_trailing_inset
            .get()
            .max(default_trailing_inset);
        show_titlebar_breadcrumbs(
            self,
            width,
            self.titlebar_leading_inset.get(),
            trailing_inset,
        )
    }

    fn vertical_content_top(&self, width: f32) -> f32 {
        let in_content =
            !self.breadcrumbs.is_empty() && !self.breadcrumbs_in_titlebar_for_width(width);
        if in_content {
            TITLEBAR_H + 2.0 + 22.0
        } else {
            TITLEBAR_H
        }
    }

    fn content_extent(&self, horizontal: bool, width: f32) -> f32 {
        if horizontal {
            let inner = match self.mode {
                LayoutMode::Justified => self.layout.just_w,
                LayoutMode::Masonry => self.layout.masonry_w,
            };
            inner + PAD_X * 2.0
        } else {
            let inner = match self.mode {
                LayoutMode::Justified => self.layout.total_h,
                LayoutMode::Masonry => self.layout.masonry_h,
            };
            self.vertical_content_top(width) + inner + PAD_X
        }
    }

    fn layout_card_rect(&self, idx: usize, width: f32) -> Option<(f32, f32, f32, f32)> {
        let vertical_top = self.vertical_content_top(width);
        match (self.mode, self.orientation) {
            (LayoutMode::Justified, Orientation::Vertical) => {
                for row in &self.layout.rows {
                    for p in &row.items {
                        if p.idx == idx {
                            return Some((PAD_X + p.x, vertical_top + row.y + p.y, p.w, p.h));
                        }
                    }
                }
                None
            }
            (LayoutMode::Justified, Orientation::Horizontal) => {
                for col in &self.layout.rows {
                    for p in &col.items {
                        if p.idx == idx {
                            return Some((PAD_X + col.y + p.x, TITLEBAR_H + p.y, p.w, p.h));
                        }
                    }
                }
                None
            }
            (LayoutMode::Masonry, Orientation::Vertical) => self
                .layout
                .cards
                .iter()
                .find(|card| card.idx == idx)
                .map(|card| (PAD_X + card.x, vertical_top + card.y, card.w, card.h)),
            (LayoutMode::Masonry, Orientation::Horizontal) => self
                .layout
                .cards
                .iter()
                .find(|card| card.idx == idx)
                .map(|card| (PAD_X + card.x, TITLEBAR_H + card.y, card.w, card.h)),
        }
    }

    fn nearest_layout_card(&self, width: f32, point_x: f32, point_y: f32) -> Option<usize> {
        let vertical_top = self.vertical_content_top(width);
        let mut best: Option<(f32, f32, usize)> = None;
        let mut consider = |idx: usize, x: f32, y: f32, w: f32, h: f32| {
            let nearest_x = point_x.clamp(x, x + w);
            let nearest_y = point_y.clamp(y, y + h);
            let dx = point_x - nearest_x;
            let dy = point_y - nearest_y;
            let distance2 = dx * dx + dy * dy;
            let center_dx = point_x - (x + w * 0.5);
            let center_dy = point_y - (y + h * 0.5);
            let center2 = center_dx * center_dx + center_dy * center_dy;
            let is_better = match best {
                None => true,
                Some((best_distance, best_center, best_idx)) => {
                    distance2 < best_distance
                        || (distance2 == best_distance && center2 < best_center)
                        || (distance2 == best_distance && center2 == best_center && idx < best_idx)
                }
            };
            if is_better {
                best = Some((distance2, center2, idx));
            }
        };
        match (self.mode, self.orientation) {
            (LayoutMode::Justified, Orientation::Vertical) => {
                for row in &self.layout.rows {
                    for p in &row.items {
                        consider(p.idx, PAD_X + p.x, vertical_top + row.y + p.y, p.w, p.h);
                    }
                }
            }
            (LayoutMode::Justified, Orientation::Horizontal) => {
                for col in &self.layout.rows {
                    for p in &col.items {
                        consider(p.idx, PAD_X + col.y + p.x, TITLEBAR_H + p.y, p.w, p.h);
                    }
                }
            }
            (LayoutMode::Masonry, Orientation::Vertical) => {
                for card in &self.layout.cards {
                    consider(
                        card.idx,
                        PAD_X + card.x,
                        vertical_top + card.y,
                        card.w,
                        card.h,
                    );
                }
            }
            (LayoutMode::Masonry, Orientation::Horizontal) => {
                for card in &self.layout.cards {
                    consider(
                        card.idx,
                        PAD_X + card.x,
                        TITLEBAR_H + card.y,
                        card.w,
                        card.h,
                    );
                }
            }
        }
        best.map(|(_, _, idx)| idx)
    }

    fn capture_resize_anchor(&self) -> Option<ResizeAnchor> {
        let horizontal = self.is_horizontal();
        let old_width = self.layout_width;
        let old_height = self.layout_height;
        if old_width <= 0.0 || old_height <= 0.0 {
            return None;
        }
        let viewport_extent = if horizontal {
            old_width
        } else {
            old_height + TITLEBAR_H
        };
        let content_extent = self.content_extent(horizontal, old_width);
        let max_scroll = (content_extent - viewport_extent).max(0.0);
        let position = if horizontal {
            self.scroll_x.get().max(0.0)
        } else {
            self.scroll_y.get().max(0.0)
        };
        if position <= 0.5 {
            return Some(ResizeAnchor::Start);
        }
        if max_scroll > 0.5 && position >= max_scroll - 0.5 {
            return Some(ResizeAnchor::End);
        }
        if max_scroll <= 0.5 {
            return Some(ResizeAnchor::Start);
        }
        let center_x = self.scroll_x.get().max(0.0) + old_width * 0.5;
        let center_y = self.scroll_y.get().max(0.0) + (old_height + TITLEBAR_H) * 0.5;
        self.nearest_layout_card(old_width, center_x, center_y)
            .map(ResizeAnchor::Center)
    }

    fn apply_resize_anchor(&mut self, anchor: ResizeAnchor, tx: &mut Tx) {
        let horizontal = self.is_horizontal();
        let width = self.layout_width;
        let height = self.layout_height;
        let viewport_extent = if horizontal {
            width
        } else {
            height + TITLEBAR_H
        };
        let content_extent = self.content_extent(horizontal, width);
        let max_scroll = (content_extent - viewport_extent).max(0.0);
        let position = match anchor {
            ResizeAnchor::Start => 0.0,
            ResizeAnchor::End => max_scroll,
            ResizeAnchor::Center(idx) => {
                if let Some((x, y, w, h)) = self.layout_card_rect(idx, width) {
                    if horizontal {
                        x + w * 0.5 - width * 0.5
                    } else {
                        y + h * 0.5 - (height + TITLEBAR_H) * 0.5
                    }
                } else if horizontal {
                    self.scroll_x.get().max(0.0)
                } else {
                    self.scroll_y.get().max(0.0)
                }
            }
        }
        .clamp(0.0, max_scroll);
        let (new_x, new_y) = if horizontal {
            (position, self.scroll_y.get().max(0.0))
        } else {
            (self.scroll_x.get().max(0.0), position)
        };
        self.scroll_x.set(new_x);
        self.scroll_y.set(new_y);
        self.session_dirty = true;
        tx.scroll_to_instant("scroll", new_x, new_y);
    }

    fn is_horizontal(&self) -> bool {
        self.orientation == Orientation::Horizontal
    }

    fn thumb_spec_for(&self, w: f32, h: f32) -> String {
        let scale = self.scale.get().max(1.0);
        choose_media_spec(w * scale, h * scale)
    }

    fn visible_indices(&self) -> Vec<(usize, f32, f32)> {
        if self.items.is_empty() || self.layout.width_bucket == 0 {
            return Vec::new();
        }
        let scroll_y = self.scroll_y.get().max(0.0);
        let scroll_x = self.scroll_x.get().max(0.0);
        let vh = self.viewport_h.get().max(100.0);
        let vw = self.viewport_w.get().max(100.0);
        let top = (scroll_y - vh * 0.5 - PAD_Y).max(0.0);
        let bottom = scroll_y + vh * 1.5 + PAD_Y;
        let left = (scroll_x - vw * 0.5 - PAD_X).max(0.0);
        let right = scroll_x + vw * 1.5 + PAD_X;
        self.indices_in_rect(top, bottom, left, right)
    }

    /// Indices intersecting the actual viewport (no prefetch margin).
    ///
    /// Video transcodes are expensive, so only cards the user can currently
    /// see may start one; thumbnails keep their small prefetch margin.
    fn video_indices(&self) -> Vec<(usize, f32, f32)> {
        if self.items.is_empty() || self.layout.width_bucket == 0 {
            return Vec::new();
        }
        let scroll_y = self.scroll_y.get().max(0.0);
        let scroll_x = self.scroll_x.get().max(0.0);
        let vh = self.viewport_h.get().max(100.0);
        let vw = self.viewport_w.get().max(100.0);
        self.indices_in_rect(scroll_y, scroll_y + vh, scroll_x, scroll_x + vw)
    }

    fn indices_in_rect(
        &self,
        top: f32,
        bottom: f32,
        left: f32,
        right: f32,
    ) -> Vec<(usize, f32, f32)> {
        let mut wanted = Vec::new();
        match (self.mode, self.orientation) {
            (LayoutMode::Justified, Orientation::Vertical) => {
                for r in &self.layout.rows {
                    if r.y + r.total_h < top {
                        continue;
                    }
                    if r.y > bottom {
                        break;
                    }
                    for p in &r.items {
                        wanted.push((p.idx, p.w, r.h));
                    }
                }
            }
            (LayoutMode::Justified, Orientation::Horizontal) => {
                for col in &self.layout.rows {
                    if col.y + col.total_h < left {
                        continue;
                    }
                    if col.y > right {
                        break;
                    }
                    for p in &col.items {
                        wanted.push((p.idx, p.w, p.h));
                    }
                }
            }
            (LayoutMode::Masonry, Orientation::Vertical) => {
                for strip in &self.layout.strips {
                    if strip.y + strip.h < top {
                        continue;
                    }
                    if strip.y > bottom {
                        break;
                    }
                    for card in &self.layout.cards[strip.start..strip.end] {
                        wanted.push((card.idx, card.w, card.h));
                    }
                }
            }
            (LayoutMode::Masonry, Orientation::Horizontal) => {
                for strip in &self.layout.strips {
                    if strip.y + strip.h < left {
                        continue;
                    }
                    if strip.y > right {
                        break;
                    }
                    for card in &self.layout.cards[strip.start..strip.end] {
                        wanted.push((card.idx, card.w, card.h));
                    }
                }
            }
        }
        wanted
    }

    fn content_width(&self) -> f32 {
        self.content_extent(true, self.viewport_w.get())
    }

    fn sign_album(&self, item: &MediaItem) -> String {
        match item.album.as_ref() {
            Some(album) => album.alias.clone().unwrap_or_else(|| album.hash.clone()),
            None => self.album.clone(),
        }
    }

    fn thumb_url(&self, item: &MediaItem, spec: &str) -> String {
        match &self.http.backend {
            Backend::Remote { base, .. } => {
                let album = self.sign_album(item);
                format!(
                    "{}/thumb/v1/{}/{}/{}?sign={}&exp={}",
                    base, album, item.hash, spec, item.sign, item.exp
                )
            }
            Backend::Local { .. } => String::new(),
        }
    }

    fn video_url(&self, item: &MediaItem, spec: &str) -> String {
        match &self.http.backend {
            Backend::Remote { video_base, .. } => {
                let album = self.sign_album(item);
                format!(
                    "{}/transc/v1/{}/{}/{}?sign={}&exp={}",
                    video_base, album, item.hash, spec, item.sign, item.exp
                )
            }
            Backend::Local { .. } => String::new(),
        }
    }

    fn file_url(&self, item: &MediaItem) -> String {
        match &self.http.backend {
            Backend::Remote { base, .. } => {
                let album = self.sign_album(item);
                format!(
                    "{}/file/v1/{}/{}?sign={}&exp={}",
                    base, album, item.hash, item.sign, item.exp
                )
            }
            Backend::Local { .. } => String::new(),
        }
    }

    fn request_thumb(&mut self, idx: usize, spec: &str) {
        let Some(item) = self.items.get(idx).cloned() else {
            return;
        };
        let key = format!("{}@{}", item.key(&self.album), spec);
        if self.images.contains_key(&key)
            || self.requested.contains(&key)
            || self.failed_images.contains(&key)
        {
            return;
        }
        self.requested.insert(key.clone());
        self.thumb_stats.insert(
            key.clone(),
            ThumbStat {
                server_ms: None,
                decode_ms: None,
                bytes: None,
                load_started: None,
                error: None,
                via: None,
            },
        );
        let url = self.thumb_url(&item, spec);
        if let Some(tx) = &self.job_tx {
            let _ = tx.send(Job::Thumb {
                tab_id: self.active_tab_id,
                album: self.album.clone(),
                key,
                url,
                sent_at: Instant::now(),
                sign_album: self.sign_album(&item),
                media_hash: item.hash.clone(),
                spec: spec.to_string(),
            });
        }
    }

    fn content_height(&self) -> f32 {
        self.content_extent(false, self.viewport_w.get())
    }

    fn request_visible_thumbs(&mut self) {
        let wanted = self.visible_indices();
        // Image thumbnails keep the small prefetch margin; video thumbnails
        // need an FFmpeg frame from the original (often on a slow NAS), so
        // only cards actually in the viewport may request them.
        let visible_now: HashSet<usize> = self
            .video_indices()
            .into_iter()
            .map(|(idx, _, _)| idx)
            .collect();
        for (idx, w, h) in wanted {
            if let Some(item) = self.items.get(idx)
                && item.media_type == "video"
                && !visible_now.contains(&idx)
            {
                continue;
            }
            let spec = self.thumb_spec_for(w, h);
            self.request_thumb(idx, &spec);
        }
    }

    fn evict_offscreen_images(&mut self) {
        if self.cache.is_none() || self.layout.width_bucket == 0 {
            return;
        }
        let mut wanted = HashSet::new();
        for (idx, w, h) in self.visible_indices() {
            if let Some(item) = self.items.get(idx) {
                let spec = self.thumb_spec_for(w, h);
                wanted.insert(format!("{}@{}", item.key(&self.album), spec));
            }
        }
        let stale: Vec<String> = self
            .images
            .keys()
            .filter(|key| !wanted.contains(*key))
            .cloned()
            .collect();
        if stale.is_empty() {
            return;
        }
        for key in stale {
            if let Some(img) = self.images.remove(&key) {
                let id = img.id();
                if let Some(cache) = &self.cache {
                    cache.evict(id);
                }
            }
            self.requested.remove(&key);
            self.failed_images.remove(&key);
            self.thumb_stats.remove(&key);
            self.thumb_tone.remove(&key);
        }
        let ready = self.images.values().filter(|img| img.is_ready()).count();
        self.ready_count = ready;
    }

    fn insert_video_player(
        &mut self,
        item_key: String,
        spec: &str,
        source: VideoSourceKind,
        player: Player,
    ) {
        player.set_looping(true);
        player.play();
        self.video_monitor.remove(&item_key);
        self.videos.insert(item_key.clone(), player);
        self.video_playback.insert(
            item_key,
            VideoPlayback {
                spec: spec.to_string(),
                source,
            },
        );
    }

    fn manage_videos(&mut self) -> bool {
        let mut changed = false;
        let visible_items: Vec<(String, String, MediaItem)> = self
            .video_indices()
            .into_iter()
            .filter_map(|(idx, w, h)| {
                let item = self.items.get(idx)?.clone();
                if item.media_type != "video" {
                    return None;
                }
                let spec = self.thumb_spec_for(w, h);
                Some((item.key(&self.album), spec, item))
            })
            .collect();
        let active_item_keys: HashSet<String> = visible_items
            .iter()
            .map(|(key, _, _)| key.clone())
            .collect();
        let active_play_keys: HashSet<String> = visible_items
            .iter()
            .map(|(key, spec, _)| format!("{key}@{spec}"))
            .collect();
        if self.http.backend.is_local() {
            self.video_queue
                .sync_visible(&self.album, active_play_keys.clone());
        }

        for (item_key, spec, _) in &visible_items {
            let spec_changed = self
                .video_playback
                .get(item_key)
                .is_some_and(|playback| playback.spec != *spec);
            if spec_changed {
                if let Some(player) = self.videos.remove(item_key) {
                    player.pause();
                }
                self.video_monitor.remove(item_key);
                self.video_playback.remove(item_key);
                changed = true;
            }
        }

        for (item_key, spec, item) in visible_items {
            if self.video_failed.contains(&item_key) || self.videos.contains_key(&item_key) {
                continue;
            }
            let play_key = format!("{item_key}@{spec}");
            let mut decision = choose_video_source(
                &item,
                &spec,
                self.video_estimates.get(&play_key),
                self.video_original_failed.contains(&play_key),
            );
            if matches!(decision, VideoSourceDecision::NeedsEstimate) {
                if self.video_estimates.contains_key(&play_key) {
                    continue;
                }
                self.video_estimates
                    .insert(play_key.clone(), VideoEstimateState::Pending);
                let sign_album = self.sign_album(&item);
                tracing::info!(
                    target: "transcode",
                    key = %play_key,
                    album = %sign_album,
                    media = %item.hash,
                    spec = %spec,
                    "video preview estimate requested"
                );
                if let Some(tx_jobs) = &self.job_tx {
                    let _ = tx_jobs.send(Job::VideoEstimate {
                        tab_id: self.active_tab_id,
                        epoch: self.media_epoch,
                        album: self.album.clone(),
                        play_key,
                        sign_album,
                        media_hash: item.hash.clone(),
                        spec,
                    });
                }
                changed = true;
                continue;
            }

            if matches!(decision, VideoSourceDecision::Original) {
                if self.http.backend.is_local() {
                    match self.video_original_paths.get(&play_key) {
                        Some(VideoOriginalState::Ready(path)) => {
                            let path = path.clone();
                            tracing::info!(
                                target: "transcode",
                                key = %play_key,
                                path = %path.display(),
                                spec = %spec,
                                source = "original",
                                "video source selected"
                            );
                            let player = Player::video_only(rune::MediaSource::File(path));
                            self.insert_video_player(
                                item_key,
                                &spec,
                                VideoSourceKind::Original,
                                player,
                            );
                            changed = true;
                            continue;
                        }
                        Some(VideoOriginalState::Failed(err)) => {
                            tracing::warn!(
                                target: "transcode",
                                key = %play_key,
                                spec = %spec,
                                error = %err,
                                "original video unavailable; falling back to preview"
                            );
                            self.video_original_failed.insert(play_key.clone());
                            decision =
                                VideoSourceDecision::Preview(VideoPreviewReason::OriginalFailed);
                        }
                        Some(VideoOriginalState::Pending) => continue,
                        None => {
                            self.video_original_paths
                                .insert(play_key.clone(), VideoOriginalState::Pending);
                            let sign_album = self.sign_album(&item);
                            let path_hint = self.media_local_path_hint(&item);
                            if let Some(tx_jobs) = &self.job_tx {
                                let _ = tx_jobs.send(Job::VideoOriginalPath {
                                    tab_id: self.active_tab_id,
                                    epoch: self.media_epoch,
                                    album: self.album.clone(),
                                    play_key,
                                    sign_album,
                                    media_hash: item.hash.clone(),
                                    path_hint,
                                });
                            }
                            changed = true;
                            continue;
                        }
                    }
                } else {
                    let url = self.file_url(&item);
                    tracing::info!(
                        target: "transcode",
                        key = %play_key,
                        %url,
                        spec = %spec,
                        source = "original",
                        "video source selected"
                    );
                    let player = Player::request(url).video_only();
                    self.insert_video_player(item_key, &spec, VideoSourceKind::Original, player);
                    changed = true;
                    continue;
                }
            }

            let reason = match decision {
                VideoSourceDecision::Preview(reason) => reason,
                _ => VideoPreviewReason::EstimateFailed,
            };
            tracing::info!(
                target: "transcode",
                key = %play_key,
                spec = %spec,
                source = "preview",
                reason = reason.label(),
                "video source selected"
            );
            if self.http.backend.is_local() {
                if let Some(path) = self.video_ready.remove(&play_key) {
                    tracing::info!(target: "transcode", key = %play_key, %path, "video start (file)");
                    let player = Player::video_only(rune::MediaSource::File(PathBuf::from(&path)));
                    self.insert_video_player(item_key, &spec, VideoSourceKind::Preview, player);
                    changed = true;
                } else if !self.video_queue.is_pending(&play_key) {
                    let sign_album = self.sign_album(&item);
                    tracing::info!(
                        target: "transcode",
                        key = %play_key,
                        album = %sign_album,
                        media = %item.hash,
                        spec = %spec,
                        "video transcode requested"
                    );
                    self.video_queue.enqueue(VideoJob {
                        tab_id: self.active_tab_id,
                        context_album: self.album.clone(),
                        key: play_key,
                        item_key,
                        sign_album,
                        media_hash: item.hash.clone(),
                        spec,
                    });
                    changed = true;
                }
            } else {
                let url = self.video_url(&item, &spec);
                tracing::info!(target: "transcode", key = %play_key, %url, "video start (http)");
                let player = Player::request(url).video_only();
                self.insert_video_player(item_key, &spec, VideoSourceKind::Preview, player);
                changed = true;
            }
        }

        let stale: Vec<String> = self
            .videos
            .keys()
            .filter(|key| !active_item_keys.contains(*key))
            .cloned()
            .collect();
        for key in stale {
            if let Some(player) = self.videos.remove(&key) {
                tracing::debug!(target: "transcode", %key, "video stopped");
                player.pause();
                changed = true;
            }
            self.video_playback.remove(&key);
            self.video_monitor.remove(&key);
        }
        self.video_ready
            .retain(|key, _| active_play_keys.contains(key));
        self.video_estimates
            .retain(|key, _| active_play_keys.contains(key));
        self.video_original_paths
            .retain(|key, _| active_play_keys.contains(key));

        let failed: Vec<(String, Option<VideoPlayback>)> = self
            .videos
            .iter()
            .filter(|(_, player)| matches!(player.state(), rune::PlayerState::Failed(_)))
            .map(|(key, _)| (key.clone(), self.video_playback.get(key).cloned()))
            .collect();
        for (key, playback) in failed {
            if let Some(player) = self.videos.remove(&key) {
                let state = player.state();
                let time = player.time();
                let duration = player.duration();
                let buffering = player.is_buffering();
                tracing::error!(
                    target: "transcode",
                    %key,
                    ?state,
                    time,
                    ?duration,
                    buffering,
                    source = ?playback.as_ref().map(|item| item.source),
                    "video playback failed"
                );
                player.pause();
                self.video_monitor.remove(&key);
                changed = true;
            }
            self.video_playback.remove(&key);
            if let Some(playback) = playback
                && playback.source == VideoSourceKind::Original
            {
                let play_key = format!("{key}@{}", playback.spec);
                self.video_original_failed.insert(play_key);
                tracing::warn!(
                    target: "transcode",
                    key = %key,
                    spec = %playback.spec,
                    "original video playback failed; falling back to preview"
                );
            } else {
                self.video_failed.insert(key);
            }
        }
        changed
    }

    fn monitor_video_playback(&mut self) {
        let now = Instant::now();
        let active: HashSet<String> = self.videos.keys().cloned().collect();
        self.video_monitor.retain(|key, _| active.contains(key));

        for key in active {
            let Some(player) = self.videos.get(&key) else {
                continue;
            };
            let state = format!("{:?}", player.state());
            let playing = matches!(player.state(), rune::PlayerState::Playing);
            let buffering = player.is_buffering();
            let time = player.time();
            let duration = player.duration();
            let Some(monitor) = self.video_monitor.get_mut(&key) else {
                self.video_monitor
                    .insert(key.clone(), VideoMonitor::new(state, time, now));
                continue;
            };

            if monitor.state != state {
                tracing::info!(
                    target: "transcode",
                    key = %key,
                    state = %state,
                    time,
                    ?duration,
                    buffering,
                    "video state changed"
                );
                monitor.state = state;
            }

            if buffering {
                if monitor.buffering_since.is_none() {
                    monitor.buffering_since = Some(now);
                    tracing::warn!(
                        target: "transcode",
                        key = %key,
                        time,
                        ?duration,
                        state = %monitor.state,
                        "video buffering started"
                    );
                }
            } else if let Some(since) = monitor.buffering_since.take() {
                tracing::info!(
                    target: "transcode",
                    key = %key,
                    ms = since.elapsed().as_millis() as u64,
                    "video buffering ended"
                );
            }

            let advanced =
                (time - monitor.last_time).abs() > 0.05 || time + 0.5 < monitor.last_time;
            if advanced {
                monitor.last_time = time;
                monitor.last_progress = now;
                monitor.stalled_logged = false;
            }
            if !playing || buffering {
                monitor.last_progress = now;
                monitor.stalled_logged = false;
                monitor.last_time = time;
            } else if now.duration_since(monitor.last_progress) >= Duration::from_secs(2)
                && !monitor.stalled_logged
            {
                monitor.stalled_logged = true;
                tracing::warn!(
                    target: "transcode",
                    key = %key,
                    state = %monitor.state,
                    time,
                    ?duration,
                    "video playback stalled (no time progress)"
                );
            }
        }
    }
}

fn spawn_workers(
    connection: AppConnection,
    handle: AppHandle<AppState>,
) -> crossbeam_channel::Sender<Job> {
    let (tx, rx) = crossbeam_channel::unbounded::<Job>();
    for _ in 0..WORKERS {
        let rx = rx.clone();
        let backend = connection.backend.clone();
        let handle = handle.clone();
        std::thread::spawn(move || {
            let agent = match &backend {
                Backend::Remote { insecure, .. } => Some(build_agent(*insecure)),
                Backend::Local { .. } => None,
            };
            while let Ok(job) = rx.recv() {
                match job {
                    Job::AlbumInfo { tab_id, album } => {
                        let fetched = fetch_fetched_album(&backend, agent.as_ref(), &album);
                        match fetched {
                            Ok(meta) => {
                                if backend.is_local() {
                                    tracing::debug!(
                                        target: "ipc",
                                        album = %album,
                                        display = %meta.display,
                                        breadcrumbs = meta.breadcrumbs.len(),
                                        "album info loaded"
                                    );
                                } else {
                                    tracing::debug!(
                                        target: "http",
                                        album = %album,
                                        display = %meta.display,
                                        breadcrumbs = meta.breadcrumbs.len(),
                                        "album info loaded"
                                    );
                                }
                                handle.update(move |s: &mut AppState, tx: &mut Tx| {
                                    if s.active_tab_id != tab_id || s.album != album {
                                        return;
                                    }
                                    if s.apply_album_info(&album, meta) {
                                        s.save_active_tab_meta();
                                        s.sync_window_session();
                                        tx.set_title(s.window_title());
                                        tx.instant();
                                    }
                                });
                            }
                            Err(err) => {
                                if backend.is_local() {
                                    tracing::error!(
                                        target: "ipc",
                                        album = %album,
                                        error = %err,
                                        "album info failed"
                                    );
                                } else {
                                    tracing::error!(
                                        target: "http",
                                        album = %album,
                                        error = %err,
                                        "album info failed"
                                    );
                                }
                            }
                        }
                    }
                    Job::Page {
                        tab_id,
                        epoch,
                        album,
                        page,
                        query,
                    } => {
                        let fetched = load_media_page(
                            &backend,
                            agent.as_ref(),
                            &album,
                            page,
                            PAGE_LIMIT.to_string().as_str(),
                            &query,
                            None,
                            None,
                        );
                        match fetched {
                            Ok(resp) => {
                                if backend.is_local() {
                                    tracing::info!(
                                        target: "ipc",
                                        album = %album,
                                        page,
                                        total = resp.total,
                                        items = resp.items.len(),
                                        "media page loaded"
                                    );
                                } else {
                                    tracing::info!(
                                        target: "http",
                                        album = %album,
                                        page,
                                        total = resp.total,
                                        items = resp.items.len(),
                                        "media page loaded"
                                    );
                                }
                                let album = album.clone();
                                handle.update(move |s: &mut AppState, tx: &mut Tx| {
                                    if s.active_tab_id != tab_id || s.media_epoch != epoch {
                                        return;
                                    }
                                    s.apply_page(&album, &query, page, resp);
                                    tx.instant();
                                });
                            }
                            Err(err) => {
                                if backend.is_local() {
                                    tracing::error!(
                                        target: "ipc",
                                        album = %album,
                                        page,
                                        error = %err,
                                        "media page failed"
                                    );
                                } else {
                                    tracing::error!(
                                        target: "http",
                                        album = %album,
                                        page,
                                        error = %err,
                                        "media page failed"
                                    );
                                }
                                let msg = err.clone();
                                handle.update(move |s: &mut AppState, tx: &mut Tx| {
                                    if s.active_tab_id != tab_id || s.media_epoch != epoch {
                                        return;
                                    }
                                    s.set_failed_page(&album, &query, page, &msg);
                                    tx.instant();
                                });
                            }
                        }
                    }
                    Job::OpenMediaWith {
                        sign_album,
                        media_hash,
                        path_hint,
                    } => {
                        if let Some(path) =
                            resolve_local_media_path(&backend, path_hint, &sign_album, &media_hash)
                        {
                            #[cfg(target_os = "windows")]
                            {
                                if let Err(err) = open_media_with_system_dialog(&path) {
                                    tracing::warn!(
                                        target: "core",
                                        path = %path.display(),
                                        error = %err,
                                        "open media with failed"
                                    );
                                    handle.update(move |s: &mut AppState, tx: &mut Tx| {
                                        s.status = format!("Open with failed: {err}");
                                        tx.instant();
                                    });
                                }
                            }
                            #[cfg(not(target_os = "windows"))]
                            {
                                let _ = &path;
                            }
                        } else {
                            tracing::warn!(
                                target: "core",
                                album = %sign_album,
                                media = %media_hash,
                                "cannot resolve media path for open with"
                            );
                        }
                    }
                    Job::CopyMediaFile {
                        sign_album,
                        media_hash,
                        path_hint,
                    } => {
                        let Some(path) =
                            resolve_local_media_path(&backend, path_hint, &sign_album, &media_hash)
                        else {
                            tracing::warn!(
                                target: "core",
                                album = %sign_album,
                                media = %media_hash,
                                "cannot resolve media path for clipboard"
                            );
                            continue;
                        };
                        let size = std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
                        if size > MAX_CLIPBOARD_FILE_BYTES as u64 {
                            tracing::warn!(
                                target: "core",
                                path = %path.display(),
                                size,
                                "media file is larger than 50 MiB"
                            );
                            handle.update(|s: &mut AppState, tx: &mut Tx| {
                                s.status = "File is larger than 50 MiB".to_string();
                                tx.instant();
                            });
                            continue;
                        }
                        handle.update(move |_s: &mut AppState, tx: &mut Tx| {
                            tx.copy_rich(ClipboardContent::default().with_files([path]));
                            tx.instant();
                        });
                    }
                    Job::CopyMediaPath {
                        sign_album,
                        media_hash,
                        path_hint,
                    } => {
                        let Some(path) =
                            resolve_local_media_path(&backend, path_hint, &sign_album, &media_hash)
                        else {
                            tracing::warn!(
                                target: "core",
                                album = %sign_album,
                                media = %media_hash,
                                "cannot resolve media path to copy"
                            );
                            continue;
                        };
                        handle.update(move |_s: &mut AppState, tx: &mut Tx| {
                            tx.copy(path.to_string_lossy().into_owned());
                            tx.instant();
                        });
                    }
                    Job::MediaMenu {
                        tab_id,
                        epoch,
                        menu_id,
                        seq,
                        sign_album,
                        media_hash,
                    } => {
                        let result =
                            fetch_media_menu(&backend, agent.as_ref(), &sign_album, &media_hash);
                        if let Err(err) = &result {
                            tracing::warn!(
                                target: "core",
                                album = %sign_album,
                                media = %media_hash,
                                error = %err,
                                "media menu load failed"
                            );
                        }
                        handle.update(move |s: &mut AppState, tx: &mut Tx| {
                            if s.active_tab_id == tab_id && s.media_epoch == epoch {
                                s.apply_media_menu_result(menu_id, seq, result, None, tx);
                            }
                        });
                    }
                    Job::MediaTagSet {
                        tab_id,
                        epoch,
                        menu_id,
                        seq,
                        sign_album,
                        media_hash,
                        tag,
                        attached,
                    } => {
                        let recent_tag = attached.then(|| tag.clone());
                        let result = fetch_media_tag_set(
                            &backend,
                            agent.as_ref(),
                            &sign_album,
                            &media_hash,
                            &tag,
                            attached,
                        );
                        if let Err(err) = &result {
                            tracing::warn!(
                                target: "core",
                                album = %sign_album,
                                media = %media_hash,
                                tag = %tag,
                                error = %err,
                                "media tag update failed"
                            );
                        }
                        handle.update(move |s: &mut AppState, tx: &mut Tx| {
                            if s.active_tab_id == tab_id && s.media_epoch == epoch {
                                s.apply_media_menu_result(menu_id, seq, result, recent_tag, tx);
                            }
                        });
                    }
                    Job::MediaUpdate {
                        tab_id,
                        epoch,
                        sign_album,
                        media_hash,
                        item_key,
                        hidden,
                        rating_level,
                    } => {
                        let result = fetch_media_update(
                            &backend,
                            agent.as_ref(),
                            &sign_album,
                            &media_hash,
                            hidden,
                            rating_level,
                        );
                        if let Err(err) = &result {
                            tracing::warn!(
                                target: "core",
                                album = %sign_album,
                                media = %media_hash,
                                error = %err,
                                "media update failed"
                            );
                        }
                        handle.update(move |s: &mut AppState, tx: &mut Tx| {
                            s.apply_media_update(tab_id, epoch, item_key, result, tx);
                        });
                    }
                    Job::OpenMedia {
                        sign_album,
                        media_hash,
                        sign,
                        exp,
                        path_hint,
                    } => match &backend {
                        Backend::Local { endpoint } => {
                            let path = path_hint.filter(|path| path.is_file()).or_else(|| {
                                ipc_call::<wepics_protocol::FilePathInfo>(
                                    endpoint,
                                    wepics_protocol::Method::FilePath {
                                        album: sign_album.clone(),
                                        media: media_hash.clone(),
                                    },
                                )
                                .ok()
                                .map(|info| PathBuf::from(info.path))
                            });
                            match path {
                                Some(path) => {
                                    #[cfg(target_os = "windows")]
                                    {
                                        if let Err(err) = open_media_with_system(&path) {
                                            tracing::warn!(
                                                target: "core",
                                                path = %path.display(),
                                                error = %err,
                                                "open media failed"
                                            );
                                        }
                                    }
                                    #[cfg(not(target_os = "windows"))]
                                    {
                                        handle.update(move |_s: &mut AppState, tx: &mut Tx| {
                                            if let Err(err) = tx.open_path(&path) {
                                                tracing::warn!(
                                                    target: "core",
                                                    path = %path.display(),
                                                    error = %err,
                                                    "open media failed"
                                                );
                                            }
                                        });
                                    }
                                }
                                None => {
                                    tracing::warn!(
                                        target: "ipc",
                                        album = %sign_album,
                                        media = %media_hash,
                                        "cannot resolve media file path"
                                    );
                                }
                            }
                        }
                        Backend::Remote { base, .. } => {
                            let url = format!(
                                "{base}/file/v1/{sign_album}/{media_hash}?sign={sign}&exp={exp}"
                            );
                            handle.update(move |_s: &mut AppState, tx: &mut Tx| {
                                if let Err(err) = tx.open_url(&url) {
                                    tracing::warn!(
                                        target: "http",
                                        url = %url,
                                        error = %err,
                                        "open media url failed"
                                    );
                                }
                            });
                        }
                    },
                    Job::VideoEstimate {
                        tab_id,
                        epoch,
                        album,
                        play_key,
                        sign_album,
                        media_hash,
                        spec,
                    } => {
                        let result = fetch_transcode_info(
                            &backend,
                            agent.as_ref(),
                            &sign_album,
                            &media_hash,
                            &spec,
                        );
                        if let Err(err) = &result {
                            tracing::warn!(
                                target: "transcode",
                                %play_key,
                                album = %sign_album,
                                media = %media_hash,
                                spec = %spec,
                                error = %err,
                                "video preview estimate failed"
                            );
                        }
                        handle.update(move |s: &mut AppState, tx: &mut Tx| {
                            if s.active_tab_id != tab_id
                                || s.media_epoch != epoch
                                || s.album != album
                            {
                                return;
                            }
                            if !matches!(
                                s.video_estimates.get(&play_key),
                                Some(VideoEstimateState::Pending)
                            ) {
                                return;
                            }
                            let state = match result {
                                Ok(info) => VideoEstimateState::Ready(info),
                                Err(_) => VideoEstimateState::Failed,
                            };
                            s.video_estimates.insert(play_key, state);
                            tx.instant();
                        });
                    }
                    Job::VideoOriginalPath {
                        tab_id,
                        epoch,
                        album,
                        play_key,
                        sign_album,
                        media_hash,
                        path_hint,
                    } => {
                        let result =
                            resolve_local_media_path(&backend, path_hint, &sign_album, &media_hash)
                                .ok_or_else(|| "original media path is unavailable".to_string());
                        if let Err(err) = &result {
                            tracing::warn!(
                                target: "transcode",
                                %play_key,
                                album = %sign_album,
                                media = %media_hash,
                                error = %err,
                                "original video path failed"
                            );
                        }
                        handle.update(move |s: &mut AppState, tx: &mut Tx| {
                            if s.active_tab_id != tab_id
                                || s.media_epoch != epoch
                                || s.album != album
                            {
                                return;
                            }
                            if !matches!(
                                s.video_original_paths.get(&play_key),
                                Some(VideoOriginalState::Pending)
                            ) {
                                return;
                            }
                            let state = match result {
                                Ok(path) => VideoOriginalState::Ready(path),
                                Err(err) => VideoOriginalState::Failed(err),
                            };
                            s.video_original_paths.insert(play_key, state);
                            tx.instant();
                        });
                    }
                    Job::Thumb {
                        tab_id,
                        album,
                        key,
                        url,
                        sent_at,
                        sign_album,
                        media_hash,
                        spec,
                    } => {
                        let via = if backend.is_local() { "fs" } else { "http" };
                        let fetched: Result<Vec<u8>, ThumbFetchError> = match &backend {
                            Backend::Local { endpoint } => {
                                ipc_call::<wepics_protocol::ThumbPathInfo>(
                                    endpoint,
                                    wepics_protocol::Method::ThumbPath {
                                        album: sign_album,
                                        media: media_hash,
                                        spec,
                                    },
                                )
                                .and_then(|info| {
                                    std::fs::read(&info.path).map_err(|err| {
                                        format!("read thumbnail `{}`: {err}", info.path)
                                    })
                                })
                                .map_err(ThumbFetchError::Other)
                            }
                            Backend::Remote { .. } => {
                                fetch_bytes(agent.as_ref().expect("remote HTTP agent"), &url)
                            }
                        };
                        match fetched {
                            Ok(bytes) => {
                                let fetch_ms =
                                    sent_at.elapsed().as_millis().min(u64::MAX as u128) as u64;
                                let bytes_len = bytes.len() as u64;
                                tracing::debug!(
                                    target: "thumbnail",
                                    key = %key,
                                    via,
                                    bytes = bytes_len,
                                    ms = fetch_ms,
                                    "thumbnail ready"
                                );
                                handle.update(move |s: &mut AppState, tx: &mut Tx| {
                                    if s.active_tab_id != tab_id || s.album != album {
                                        return;
                                    }
                                    if let Some(stat) = s.thumb_stats.get_mut(&key) {
                                        stat.server_ms = Some(fetch_ms);
                                        stat.bytes = Some(bytes_len);
                                        stat.load_started = Some(Instant::now());
                                        stat.via = Some(via);
                                    }
                                    if let Some(cache) = &s.cache {
                                        let data: Arc<[u8]> = bytes.into();
                                        let image = cache.load(data);
                                        s.thumb_tone.remove(&key);
                                        s.images.insert(key, image);
                                        tx.instant();
                                    }
                                });
                            }
                            Err(err) => {
                                let link_expired = err.link_expired();
                                let msg = err.message().to_string();
                                if link_expired {
                                    tracing::warn!(
                                        target: "thumbnail",
                                        key = %key,
                                        via,
                                        error = %msg,
                                        "thumbnail link expired; refreshing media pages"
                                    );
                                } else {
                                    tracing::error!(
                                        target: "thumbnail",
                                        key = %key,
                                        via,
                                        error = %msg,
                                        "thumbnail failed"
                                    );
                                }
                                handle.update(move |s: &mut AppState, tx: &mut Tx| {
                                    if s.active_tab_id == tab_id && s.album == album {
                                        if let Some(stat) = s.thumb_stats.get_mut(&key) {
                                            stat.error = Some(msg);
                                            stat.via = Some(via);
                                        }
                                        s.failed_images.insert(key);
                                        if link_expired {
                                            s.request_refresh_all(tx, RefreshReason::LinkExpired);
                                        }
                                        tx.instant();
                                    }
                                });
                            }
                        }
                    }
                    Job::AlbumResolve { tab_id, seq, query } => {
                        let result = fetch_album_lookup(&backend, agent.as_ref(), &query);
                        if let Err(err) = &result {
                            tracing::debug!(
                                target: "core",
                                query = %query,
                                error = %err,
                                "album lookup failed"
                            );
                        }
                        handle.update(move |s: &mut AppState, tx: &mut Tx| {
                            s.apply_filter_album_lookup(tab_id, seq, result, tx);
                        });
                    }
                    Job::Ratings => {
                        let fetched = fetch_ratings(&backend, agent.as_ref());
                        match fetched {
                            Ok(ratings) => {
                                handle.update(move |s: &mut AppState, tx: &mut Tx| {
                                    s.apply_ratings(ratings, tx);
                                });
                            }
                            Err(err) => {
                                tracing::warn!(
                                    target: "core",
                                    error = %err,
                                    "age ratings load failed"
                                );
                                handle.update(move |s: &mut AppState, tx: &mut Tx| {
                                    s.fail_ratings(tx);
                                });
                            }
                        }
                    }
                    Job::IndexStatus => {
                        let fetched = fetch_index_status(&backend, agent.as_ref());
                        match fetched {
                            Ok(status) => {
                                handle.update(move |s: &mut AppState, tx: &mut Tx| {
                                    s.apply_index_status(status, tx);
                                });
                            }
                            Err(err) => {
                                tracing::debug!(
                                    target: "core",
                                    error = %err,
                                    "index status poll failed"
                                );
                                handle.update(move |s: &mut AppState, _tx: &mut Tx| {
                                    s.index_poll_in_flight = false;
                                });
                            }
                        }
                    }
                    Job::TriggerIndex { album, nested } => {
                        let result = trigger_index(&backend, agent.as_ref(), &album, nested);
                        match &result {
                            Ok(()) => {
                                tracing::info!(
                                    target: "core",
                                    album = %album,
                                    nested,
                                    "index refresh requested"
                                );
                            }
                            Err(err) => {
                                tracing::warn!(
                                    target: "core",
                                    album = %album,
                                    nested,
                                    error = %err,
                                    "index refresh request failed"
                                );
                            }
                        }
                        let album = album.clone();
                        handle.update(move |s: &mut AppState, tx: &mut Tx| {
                            s.apply_index_trigger_result(&album, result, tx);
                        });
                    }
                    Job::CheckMediaChanges {
                        tab_id,
                        epoch,
                        album,
                        offset,
                        query,
                    } => {
                        let limit = "1".to_string();
                        let fetched = load_media_page(
                            &backend,
                            agent.as_ref(),
                            &album,
                            1,
                            &limit,
                            &query,
                            None,
                            Some(offset.as_str()),
                        );
                        match fetched {
                            Ok(page) => {
                                let new_count = page.new_count;
                                let deleted_count = page.deleted_count;
                                handle.update(move |s: &mut AppState, tx: &mut Tx| {
                                    if s.active_tab_id != tab_id || s.media_epoch != epoch {
                                        return;
                                    }
                                    s.apply_media_changes(
                                        &album,
                                        &query,
                                        &offset,
                                        new_count,
                                        deleted_count,
                                        tx,
                                    );
                                });
                            }
                            Err(err) => {
                                tracing::debug!(
                                    target: "core",
                                    album = %album,
                                    error = %err,
                                    "media changes check failed"
                                );
                                handle.update(move |s: &mut AppState, tx: &mut Tx| {
                                    if s.active_tab_id != tab_id || s.media_epoch != epoch {
                                        return;
                                    }
                                    s.fail_changes_check(&album, &query, tx);
                                });
                            }
                        }
                    }
                    Job::RefreshAll {
                        tab_id,
                        epoch,
                        album,
                        pages,
                        query,
                        reason,
                    } => {
                        let mut items = Vec::new();
                        let mut total = 0_i64;
                        let mut checked_at = None;
                        let mut failure = None;
                        let limit = PAGE_LIMIT.to_string();
                        for page in 1..=pages.max(1) {
                            match load_media_page(
                                &backend,
                                agent.as_ref(),
                                &album,
                                page,
                                &limit,
                                &query,
                                None,
                                None,
                            ) {
                                Ok(resp) => {
                                    total = resp.total;
                                    if checked_at.is_none() {
                                        checked_at = resp.checked_at.clone();
                                    }
                                    items.extend(resp.items);
                                }
                                Err(err) => {
                                    failure = Some(err);
                                    break;
                                }
                            }
                        }
                        match failure {
                            Some(err) => {
                                tracing::warn!(
                                    target: "core",
                                    album = %album,
                                    pages,
                                    error = %err,
                                    "media refresh failed"
                                );
                                handle.update(move |s: &mut AppState, _tx: &mut Tx| {
                                    if s.active_tab_id != tab_id
                                        || s.media_epoch != epoch
                                    {
                                        return;
                                    }
                                    s.fail_refresh(&album, &query, reason);
                                });
                            }
                            None => {
                                let refreshed = RefreshedMedia {
                                    items,
                                    total,
                                    checked_at,
                                };
                                handle.update(move |s: &mut AppState, tx: &mut Tx| {
                                    if s.active_tab_id != tab_id
                                        || s.media_epoch != epoch
                                    {
                                        return;
                                    }
                                    s.apply_refreshed_media(
                                        &album, &query, pages, reason, refreshed, tx,
                                    );
                                });
                            }
                        }
                    }
                }
            }
        });
    }
    tx
}

fn spawn_video_worker(connection: AppConnection, handle: AppHandle<AppState>, queue: VideoQueue) {
    let Backend::Local { endpoint } = connection.backend else {
        return;
    };
    // The server's TranscodeHub runs at most two FFmpeg jobs at once; two
    // workers keep both slots busy without piling unbounded requests on it.
    const VIDEO_WORKERS: usize = 2;
    for _ in 0..VIDEO_WORKERS {
        let endpoint = endpoint.clone();
        let handle = handle.clone();
        let queue = queue.clone();
        std::thread::spawn(move || {
            loop {
                let job = queue.next_job();
                let cancel = wepics_protocol::CancelHandle::new();
                if !queue.register_cancel(&job, cancel.clone()) {
                    queue.finish_job(&job.key);
                    continue;
                }

                let result = ipc_call_cancellable::<wepics_protocol::TranscodePathInfo>(
                    &endpoint,
                    wepics_protocol::Method::TranscodePath {
                        album: job.sign_album.clone(),
                        media: job.media_hash.clone(),
                        spec: job.spec.clone(),
                    },
                    &cancel,
                )
                .and_then(|info| {
                    let path = PathBuf::from(&info.path);
                    let meta = std::fs::metadata(&path).map_err(|err| {
                        format!(
                            "transcoded preview `{}` is unavailable: {err}",
                            path.display()
                        )
                    })?;
                    if meta.len() == 0 {
                        return Err(format!("transcoded preview `{}` is empty", path.display()));
                    }
                    Ok(info.path)
                });
                queue.finish_job(&job.key);

                let cancelled = result
                    .as_ref()
                    .err()
                    .is_some_and(|err| err.contains("cancelled"));
                match &result {
                    Ok(path) => {
                        tracing::info!(
                            target: "transcode",
                            key = %job.key,
                            %path,
                            "video transcode ready"
                        );
                    }
                    Err(err) if cancelled => {
                        tracing::debug!(
                            target: "transcode",
                            key = %job.key,
                            "video transcode cancelled"
                        );
                    }
                    Err(err) => {
                        tracing::error!(
                            target: "transcode",
                            key = %job.key,
                            error = %err,
                            "video transcode failed"
                        );
                    }
                }

                let key = job.key.clone();
                let item_key = job.item_key.clone();
                let context_album = job.context_album.clone();
                let tab_id = job.tab_id;
                handle.update(move |s: &mut AppState, tx: &mut Tx| {
                    if s.active_tab_id != tab_id
                        || s.album != context_album
                        || !s.video_queue.is_desired(&context_album, &key)
                    {
                        return;
                    }
                    match result {
                        Ok(path) => {
                            s.video_ready.insert(key, path);
                        }
                        Err(err) if !err.contains("cancelled") => {
                            s.video_failed.insert(item_key);
                        }
                        Err(_) => return,
                    }
                    tx.instant();
                });
            }
        });
    }
}

fn fetch_fetched_album(
    backend: &Backend,
    agent: Option<&ureq::Agent>,
    album: &str,
) -> Result<FetchedAlbum, String> {
    let root = match backend {
        Backend::Local { endpoint } => ipc_call::<AlbumNode>(
            endpoint,
            wepics_protocol::Method::AlbumGet {
                hash: album.to_string(),
                params: wepics_protocol::AlbumParams {
                    ancests: Some("1".to_string()),
                    alimit: Some("1".to_string()),
                    mlimit: Some("0".to_string()),
                    ..wepics_protocol::AlbumParams::default()
                },
            },
        )?,
        Backend::Remote { base, .. } => {
            let url = format!("{base}/api/v1/album/{album}?ancests=1&alimit=1&mlimit=0");
            fetch_album_node(agent.expect("remote HTTP agent"), &url)?
        }
    };
    let mut hashes: Vec<String> = root
        .ancestors
        .iter()
        .flatten()
        .map(|node| node.hash.clone())
        .collect();
    hashes.push(root.hash.clone());
    let mut children_by_hash: HashMap<String, Vec<AlbumNode>> = HashMap::new();
    for hash in hashes {
        if hash.trim().is_empty() {
            continue;
        }
        let fetched = match backend {
            Backend::Local { endpoint } => ipc_call::<AlbumChildrenPage>(
                endpoint,
                wepics_protocol::Method::AlbumChildren {
                    hash: hash.clone(),
                    params: wepics_protocol::AlbumParams {
                        alimit: Some("0".to_string()),
                        limit: Some("*".to_string()),
                        ..wepics_protocol::AlbumParams::default()
                    },
                },
            )
            .map(|page| page.items),
            Backend::Remote { base, .. } => {
                let url = format!("{base}/api/v1/album/{hash}/childs?limit=*&alimit=0");
                fetch_album_children(agent.expect("remote HTTP agent"), &url).map(|page| page.items)
            }
        };
        match fetched {
            Ok(items) => {
                children_by_hash.insert(hash, items);
            }
            Err(err) => {
                if backend.is_local() {
                    tracing::warn!(
                        target: "ipc",
                        album = %hash,
                        error = %err,
                        "album children failed"
                    );
                } else {
                    tracing::warn!(
                        target: "http",
                        album = %hash,
                        error = %err,
                        "album children failed"
                    );
                }
            }
        }
    }
    Ok(build_fetched_album(root, &children_by_hash))
}

fn fetch_album_node(agent: &ureq::Agent, url: &str) -> Result<AlbumNode, String> {
    let resp = agent.get(url).call().map_err(|e| e.to_string())?;
    let mut body = resp.into_reader();
    let mut text = String::new();
    std::io::Read::read_to_string(&mut body, &mut text).map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

fn fetch_album_children(agent: &ureq::Agent, url: &str) -> Result<AlbumChildrenPage, String> {
    let resp = agent.get(url).call().map_err(|e| e.to_string())?;
    let mut body = resp.into_reader();
    let mut text = String::new();
    std::io::Read::read_to_string(&mut body, &mut text).map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

fn percent_encode(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for byte in raw.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn resolve_local_media_path(
    backend: &Backend,
    path_hint: Option<PathBuf>,
    sign_album: &str,
    media_hash: &str,
) -> Option<PathBuf> {
    if let Some(path) = path_hint.filter(|path| path.is_file()) {
        return Some(path);
    }
    match backend {
        Backend::Local { endpoint } => ipc_call::<wepics_protocol::FilePathInfo>(
            endpoint,
            wepics_protocol::Method::FilePath {
                album: sign_album.to_string(),
                media: media_hash.to_string(),
            },
        )
        .ok()
        .map(|info| PathBuf::from(info.path))
        .filter(|path| path.is_file()),
        Backend::Remote { .. } => None,
    }
}

fn fetch_json_url<T>(agent: &ureq::Agent, url: &str) -> Result<T, String>
where
    T: for<'de> Deserialize<'de>,
{
    let resp = agent.get(url).call().map_err(|err| err.to_string())?;
    let mut body = resp.into_reader();
    let mut text = String::new();
    std::io::Read::read_to_string(&mut body, &mut text).map_err(|err| err.to_string())?;
    serde_json::from_str(&text).map_err(|err| err.to_string())
}

fn fetch_transcode_info(
    backend: &Backend,
    agent: Option<&ureq::Agent>,
    album: &str,
    media: &str,
    spec: &str,
) -> Result<TranscodeEstimateInfo, String> {
    match backend {
        Backend::Local { endpoint } => ipc_call::<TranscodeEstimateInfo>(
            endpoint,
            wepics_protocol::Method::TranscodeInfo {
                album: album.to_string(),
                media: media.to_string(),
                spec: spec.to_string(),
            },
        ),
        Backend::Remote { base, .. } => {
            let agent = agent.expect("remote HTTP agent");
            fetch_json_url(
                agent,
                &format!(
                    "{base}/api/v1/album/{album}/media/{media}/transcode?spec={}",
                    percent_encode(spec)
                ),
            )
        }
    }
}

fn fetch_media_menu(
    backend: &Backend,
    agent: Option<&ureq::Agent>,
    album: &str,
    media: &str,
) -> Result<MediaMenuInfo, String> {
    match backend {
        Backend::Local { endpoint } => ipc_call::<MediaMenuInfo>(
            endpoint,
            wepics_protocol::Method::MediaMenu {
                album: album.to_string(),
                media: media.to_string(),
            },
        ),
        Backend::Remote { base, .. } => {
            let agent = agent.expect("remote HTTP agent");
            let attached_tags: Vec<TagInfo> = fetch_json_url(
                agent,
                &format!("{base}/api/v1/album/{album}/media/{media}/tags"),
            )?;
            let tags: Vec<TagInfo> = fetch_json_url(
                agent,
                &format!("{base}/api/v1/tags?limit={MEDIA_TAG_LIMIT}"),
            )?;
            let ratings: Vec<RatingInfo> =
                fetch_json_url(agent, &format!("{base}/api/v1/setups/ratings"))?;
            Ok(MediaMenuInfo {
                attached: attached_tags.into_iter().map(|tag| tag.name).collect(),
                tags,
                ratings,
            })
        }
    }
}

fn fetch_media_tag_set(
    backend: &Backend,
    agent: Option<&ureq::Agent>,
    album: &str,
    media: &str,
    tag: &str,
    attached: bool,
) -> Result<MediaMenuInfo, String> {
    match backend {
        Backend::Local { endpoint } => ipc_call::<MediaMenuInfo>(
            endpoint,
            wepics_protocol::Method::MediaTagSet {
                album: album.to_string(),
                media: media.to_string(),
                tag: tag.to_string(),
                attached,
            },
        ),
        Backend::Remote { base, .. } => {
            let agent = agent.expect("remote HTTP agent");
            let method = if attached { "POST" } else { "DELETE" };
            let url = format!(
                "{base}/api/v1/album/{album}/media/{media}/tag?tag={}",
                percent_encode(tag)
            );
            let resp = agent
                .request(method, &url)
                .call()
                .map_err(|err| err.to_string())?;
            let mut body = String::new();
            let _ = std::io::Read::read_to_string(&mut resp.into_reader(), &mut body);
            fetch_media_menu(backend, Some(agent), album, media)
        }
    }
}

fn fetch_media_update(
    backend: &Backend,
    agent: Option<&ureq::Agent>,
    album: &str,
    media: &str,
    hidden: Option<bool>,
    rating_level: Option<Option<i64>>,
) -> Result<MediaItem, String> {
    match backend {
        Backend::Local { endpoint } => {
            let (level, clear_rating) = match rating_level {
                Some(Some(level)) => (Some(level), false),
                Some(None) => (None, true),
                None => (None, false),
            };
            ipc_call::<MediaItem>(
                endpoint,
                wepics_protocol::Method::MediaUpdate {
                    album: album.to_string(),
                    media: media.to_string(),
                    hidden,
                    rating_level: level,
                    clear_rating,
                },
            )
        }
        Backend::Remote { base, .. } => {
            let agent = agent.expect("remote HTTP agent");
            let mut body = serde_json::Map::new();
            if let Some(hidden) = hidden {
                body.insert("hidden".to_string(), serde_json::json!(hidden));
            }
            match rating_level {
                Some(level) => {
                    body.insert("ratingLevel".to_string(), serde_json::json!(level));
                }
                None => {}
            }
            let url = format!("{base}/api/v1/album/{album}/media/{media}");
            let resp = agent
                .request("PATCH", &url)
                .set("Content-Type", "application/json")
                .send_string(&serde_json::Value::Object(body).to_string())
                .map_err(|err| err.to_string())?;
            let mut text = String::new();
            std::io::Read::read_to_string(&mut resp.into_reader(), &mut text)
                .map_err(|err| err.to_string())?;
            serde_json::from_str(&text).map_err(|err| err.to_string())
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn load_media_page(
    backend: &Backend,
    agent: Option<&ureq::Agent>,
    album: &str,
    page: u32,
    limit: &str,
    query: &MediaQuerySpec,
    created_after: Option<&str>,
    offset: Option<&str>,
) -> Result<MediaPage, String> {
    match backend {
        Backend::Local { endpoint } => ipc_call::<MediaPage>(
            endpoint,
            wepics_protocol::Method::AlbumMedia {
                hash: album.to_string(),
                params: wepics_protocol::MediaParams {
                    page: Some(page),
                    limit: Some(limit.to_string()),
                    sort: (!query.sort.is_empty()).then(|| query.sort.clone()),
                    media_type: query.media_type.clone(),
                    filter: query.filter.clone(),
                    exclude: query.exclude.clone(),
                    nest: Some(if query.nested { "1" } else { "0" }.to_string()),
                    created_after: created_after.map(str::to_string),
                    offset: offset.map(str::to_string),
                    show_hidden: query.show_hidden.then(|| "1".to_string()),
                    ..wepics_protocol::MediaParams::default()
                },
            },
        ),
        Backend::Remote { base, .. } => {
            let mut url = format!(
                "{base}/api/v1/album/{album}/media?nest={}&page={page}&limit={limit}",
                if query.nested { 1 } else { 0 }
            );
            if query.show_hidden {
                url.push_str("&show_hidden=1");
            }
            if !query.sort.is_empty() {
                url.push_str("&sort=");
                url.push_str(&percent_encode(&query.sort));
            }
            if let Some(media_type) = query.media_type.as_deref() {
                url.push_str("&type=");
                url.push_str(&percent_encode(media_type));
            }
            if let Some(filter) = query.filter.as_deref() {
                url.push_str("&filter=");
                url.push_str(&percent_encode(filter));
            }
            if let Some(exclude) = query.exclude.as_deref() {
                url.push_str("&exclude=");
                url.push_str(&percent_encode(exclude));
            }
            if let Some(cursor) = created_after {
                url.push_str("&created_after=");
                url.push_str(&percent_encode(cursor));
            }
            if let Some(offset) = offset {
                url.push_str("&offset=");
                url.push_str(&percent_encode(offset));
            }
            let resp = agent
                .expect("remote HTTP agent")
                .get(&url)
                .call()
                .map_err(|err| err.to_string())?;
            let mut body = resp.into_reader();
            let mut text = String::new();
            std::io::Read::read_to_string(&mut body, &mut text).map_err(|err| err.to_string())?;
            serde_json::from_str(&text).map_err(|err| err.to_string())
        }
    }
}

fn fetch_album_lookup(
    backend: &Backend,
    agent: Option<&ureq::Agent>,
    query: &str,
) -> Result<AlbumLookupInfo, String> {
    match backend {
        Backend::Local { endpoint } => ipc_call::<AlbumLookupInfo>(
            endpoint,
            wepics_protocol::Method::AlbumResolve {
                query: query.to_string(),
            },
        ),
        Backend::Remote { base, .. } => {
            let agent = agent.expect("remote HTTP agent");
            fetch_json_url(
                agent,
                &format!(
                    "{base}/api/v1/albums/resolve?query={}",
                    percent_encode(query)
                ),
            )
        }
    }
}

fn fetch_ratings(
    backend: &Backend,
    agent: Option<&ureq::Agent>,
) -> Result<Vec<RatingInfo>, String> {
    match backend {
        Backend::Local { endpoint } => {
            ipc_call::<Vec<RatingInfo>>(endpoint, wepics_protocol::Method::Ratings)
        }
        Backend::Remote { base, .. } => {
            let agent = agent.expect("remote HTTP agent");
            fetch_json_url(agent, &format!("{base}/api/v1/setups/ratings"))
        }
    }
}

fn fetch_index_status(
    backend: &Backend,
    agent: Option<&ureq::Agent>,
) -> Result<IndexStatus, String> {
    match backend {
        Backend::Local { endpoint } => {
            ipc_call::<IndexStatus>(endpoint, wepics_protocol::Method::IndexStatus)
        }
        Backend::Remote { base, .. } => {
            let url = format!("{base}/api/v1/index/status");
            let resp = agent
                .expect("remote HTTP agent")
                .get(&url)
                .call()
                .map_err(|err| err.to_string())?;
            let mut body = resp.into_reader();
            let mut text = String::new();
            std::io::Read::read_to_string(&mut body, &mut text).map_err(|err| err.to_string())?;
            serde_json::from_str(&text).map_err(|err| err.to_string())
        }
    }
}

fn trigger_index(
    backend: &Backend,
    agent: Option<&ureq::Agent>,
    album: &str,
    nested: bool,
) -> Result<(), String> {
    match backend {
        Backend::Local { endpoint } => ipc_call::<serde_json::Value>(
            endpoint,
            wepics_protocol::Method::IndexStart {
                hash: album.to_string(),
                nested,
                force: true,
            },
        )
        .map(|_| ()),
        Backend::Remote { base, .. } => {
            let url = format!(
                "{base}/api/v1/album/{album}/index?force=1&nested={}",
                if nested { 1 } else { 0 }
            );
            let resp = agent
                .expect("remote HTTP agent")
                .get(&url)
                .call()
                .map_err(|err| err.to_string())?;
            let mut body = resp.into_reader();
            let mut text = String::new();
            std::io::Read::read_to_string(&mut body, &mut text).map_err(|err| err.to_string())?;
            Ok(())
        }
    }
}

fn fetch_bytes(agent: &ureq::Agent, url: &str) -> Result<Vec<u8>, ThumbFetchError> {
    let resp = match agent.get(url).call() {
        Ok(resp) => resp,
        Err(ureq::Error::Status(code, resp)) => {
            let mut text = String::new();
            let _ = std::io::Read::read_to_string(&mut resp.into_reader(), &mut text);
            let trimmed = text.trim();
            let message = if trimmed.is_empty() {
                format!("HTTP {code}")
            } else {
                format!("HTTP {code}: {trimmed}")
            };
            let expired = code == 403
                && (trimmed.contains("link_expired") || trimmed.contains("\"reason\":\"expired\""));
            return Err(if expired {
                ThumbFetchError::LinkExpired(message)
            } else {
                ThumbFetchError::Other(message)
            });
        }
        Err(err) => return Err(ThumbFetchError::Other(err.to_string())),
    };
    let mut body = resp.into_reader();
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut body, &mut bytes)
        .map_err(|err| ThumbFetchError::Other(err.to_string()))?;
    Ok(bytes)
}

fn poll(s: &mut AppState, now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    s.process_tab_removals(tx);
    let debug = s.shared.show_debug();
    if s.show_debug != debug {
        s.show_debug = debug;
        changed = true;
    }
    let shared_hidden = s.shared.show_hidden();
    if s.show_hidden != shared_hidden {
        s.show_hidden = shared_hidden;
        s.reset_media(tx);
        changed = true;
    }
    if !s.started && s.cache.is_some() {
        s.started = true;
        if let Some(tx_jobs) = &s.job_tx {
            let _ = tx_jobs.send(Job::AlbumInfo {
                tab_id: s.active_tab_id,
                album: s.album.clone(),
            });
        }
        tx.set_title(s.window_title());
        changed = true;
    }
    if s.started && !s.ratings_loaded {
        if !s.ratings_in_flight {
            s.ratings_in_flight = true;
            if let Some(tx_jobs) = &s.job_tx
                && tx_jobs.send(Job::Ratings).is_err()
            {
                s.ratings_in_flight = false;
            }
        }
    } else if s.started
        && s.ratings_loaded
        && !s.media_loaded
        && !s.page_in_flight
        && s.media_error.is_none()
        && s.items.is_empty()
        && s.next_page == 1
        && s.media_offset.is_none()
    {
        s.request_page(1);
        changed = true;
    }
    if s.started && s.album_syncing && s.items.is_empty() {
        if s.last_sync_poll < 0.0 {
            s.last_sync_poll = now;
        } else if now - s.last_sync_poll >= 2.0 && !s.page_in_flight {
            s.last_sync_poll = now;
            if let Some(tx_jobs) = &s.job_tx {
                let _ = tx_jobs.send(Job::AlbumInfo {
                    tab_id: s.active_tab_id,
                    album: s.album.clone(),
                });
            }
        }
    }
    if s.started
        && !s.index_poll_in_flight
        && (s.last_index_poll < 0.0 || now - s.last_index_poll >= INDEX_POLL_SECS)
    {
        s.last_index_poll = now;
        s.index_poll_in_flight = true;
        if let Some(tx_jobs) = &s.job_tx
            && tx_jobs.send(Job::IndexStatus).is_err()
        {
            s.index_poll_in_flight = false;
        }
    }
    if s.index_check_pending || s.changes_check_again {
        s.maybe_request_changes_check(tx);
    }
    s.maybe_auto_refresh(tx);
    s.check_token_expiry(now, tx);
    let w = s.viewport_w.get();
    let width_changed = (s.layout_width - w).abs() > 0.5;
    let height_changed = (s.layout_height - s.viewport_h.get()).abs() > 0.5;
    let scale_changed = (s.layout_scale - s.scale.get()).abs() > 0.01;
    let items_changed = s.layout_items != s.items.len();
    let mode_changed = s.layout_mode != s.mode;
    let orientation_changed = s.layout_orientation != s.orientation;
    let fit_changed = s.layout_fit != s.fit_mode;
    let target_changed = (s.layout_target - s.target_size).abs() > 0.5;
    if s.cache.is_some()
        && (width_changed
            || height_changed
            || items_changed
            || mode_changed
            || orientation_changed
            || fit_changed
            || scale_changed
            || target_changed)
    {
        let resize_only = (width_changed || height_changed || scale_changed)
            && !items_changed
            && !mode_changed
            && !orientation_changed
            && !fit_changed
            && !target_changed
            && s.started
            && !s.items.is_empty()
            && s.layout_width > 0.0
            && s.layout_height > 0.0
            && s.pending_scroll_restore.is_none();
        let anchor = resize_only.then(|| s.capture_resize_anchor()).flatten();
        s.layout_width = w;
        s.recompute_layout();
        if let Some(anchor) = anchor {
            s.apply_resize_anchor(anchor, tx);
        }
        changed = true;
    }
    if let Some((sx, sy)) = s.pending_scroll_restore
        && s.started
        && !s.items.is_empty()
        && s.layout_items == s.items.len()
        && s.layout_width > 0.0
    {
        tx.scroll_to_instant("scroll", sx, sy);
        s.pending_scroll_restore = None;
        changed = true;
    }
    let vh = s.viewport_h.get();
    let vw = s.viewport_w.get();
    let scroll_y = s.scroll_y.get().max(0.0);
    let scroll_x = s.scroll_x.get().max(0.0);
    let near_end = if s.is_horizontal() {
        scroll_x + vw * 2.5 >= s.content_width()
    } else {
        scroll_y + vh * 2.5 >= s.content_height()
    };
    let max_page = if s.total > 0 {
        ((s.total as u64 + u64::from(PAGE_LIMIT) - 1) / u64::from(PAGE_LIMIT)) as u32
    } else {
        0
    };
    if s.started
        && !s.page_in_flight
        && s.items.len() < s.total as usize
        && s.next_page <= max_page
        && (s.items.is_empty() || near_end)
    {
        let next = s.next_page;
        s.request_page(next);
    }
    s.request_visible_thumbs();
    s.evict_offscreen_images();
    if s.manage_videos() {
        changed = true;
    }
    s.monitor_video_playback();
    if !s.videos.is_empty() && now - s.last_video_health_report > 2.0 {
        s.last_video_health_report = now;
        let fps = s.fps.lock().ok().and_then(|meter| meter.active_fps());
        tracing::debug!(
            target: "transcode",
            videos = s.videos.len(),
            ?fps,
            "video playback health"
        );
        if let Some(fps) = fps
            && fps < 24.0
        {
            tracing::warn!(
                target: "transcode",
                fps,
                videos = s.videos.len(),
                "low render frame rate with active videos"
            );
        }
    }
    let resolved: Vec<(String, Option<u64>, Option<String>)> = s
        .thumb_stats
        .iter()
        .filter(|(_, stat)| stat.decode_ms.is_none() && stat.error.is_none())
        .filter_map(|(key, stat)| {
            let img = s.images.get(key)?;
            if img.is_ready() {
                Some((
                    key.clone(),
                    Some(
                        stat.load_started
                            .map(|start| start.elapsed().as_millis() as u64)
                            .unwrap_or(0),
                    ),
                    None,
                ))
            } else {
                img.error()
                    .map(|err| (key.clone(), None, Some(format!("{err:?}"))))
            }
        })
        .collect();
    for (key, decode_ms, error) in resolved {
        if let Some(stat) = s.thumb_stats.get_mut(&key) {
            if decode_ms.is_some() {
                stat.decode_ms = decode_ms;
            }
            if error.is_some() {
                stat.error = error;
            }
        }
        changed = true;
    }
    let tone_updates: Vec<(String, ThumbCorners)> = s
        .images
        .iter()
        .filter(|(key, img)| img.is_ready() && !s.thumb_tone.contains_key(*key))
        .filter_map(|(key, img)| thumbnail_corners_light(img).map(|tone| (key.clone(), tone)))
        .collect();
    for (key, tone) in tone_updates {
        s.thumb_tone.insert(key, tone);
        changed = true;
    }
    if let Some(key) = s.hovered_media_date.clone()
        && (s.media_menu.is_some() || !s.items.iter().any(|item| item.key(&s.album) == key))
    {
        s.hovered_media_date = None;
        changed = true;
    }
    let ready = s.images.values().filter(|img| img.is_ready()).count();
    let errors = s
        .images
        .values()
        .filter(|img| img.error().is_some())
        .count();
    let pending = s
        .images
        .values()
        .filter(|img| !img.is_ready() && img.error().is_none())
        .count();
    if ready != s.ready_count {
        s.ready_count = ready;
        changed = true;
    }
    if pending > 0 {
        if now - s.last_report > 2.0 {
            s.last_report = now;
            tracing::debug!(
                target: "thumbnail",
                total = s.images.len(),
                ready,
                pending,
                errors,
                "image cache"
            );
        }
        tx.wake_after(Duration::from_millis(50));
    }
    if s.show_debug && !s.videos.is_empty() {
        if now - s.last_video_tick > 0.4 {
            s.last_video_tick = now;
            changed = true;
        }
        tx.wake_after(Duration::from_millis(400));
    }
    if now - s.last_fps_tick > 0.5 {
        s.last_fps_tick = now;
        changed = true;
    }
    if let Some(until) = s.breadcrumb_reveal_until
        && Instant::now() >= until
    {
        s.breadcrumb_reveal_until = None;
        changed = true;
    }
    if s.session_dirty {
        s.save_active_tab_meta();
        s.sync_window_session();
        s.session_dirty = false;
    }
    if s.started && !s.index_active.is_empty() {
        tx.wake_after(Duration::from_millis(250));
    }
    if !s.card_size_edit.focused {
        let expected = format!("{:.0}", s.target_size);
        if s.card_size_edit.text != expected {
            s.card_size_edit.text = expected;
            s.card_size_edit.set_caret(s.card_size_edit.text.len());
            changed = true;
        }
    }
    s.shared.flush_session(false);
    tx.wake_after(Duration::from_millis(500));
    if changed && !s.items.is_empty() {
        tx.instant();
    }
    changed
}

fn thumbnail_corners_light(img: &Image) -> Option<ThumbCorners> {
    let mips = img.mip_count();
    if mips == 0 {
        return None;
    }
    let mut level = mips.saturating_sub(1);
    for candidate in (0..mips).rev() {
        if let Some((width, height)) = img.with_mip(candidate, |w, h, _| (w, h))
            && width >= 8
            && height >= 8
        {
            level = candidate;
            break;
        }
    }
    img.with_mip(level, |width, height, bytes| {
        let mut sums = [0.0_f32; 4];
        let mut counts = [0.0_f32; 4];
        let half_w = width / 2;
        let half_h = height / 2;
        for y in 0..height {
            for x in 0..width {
                let index = ((y * width + x) * 4) as usize;
                let Some(pixel) = bytes.get(index..index + 4) else {
                    continue;
                };
                let red = pixel[0] as f32;
                let green = pixel[1] as f32;
                let blue = pixel[2] as f32;
                let luma = 0.2126 * red + 0.7152 * green + 0.0722 * blue;
                let quadrant = (usize::from(y >= half_h) << 1) | usize::from(x >= half_w);
                sums[quadrant] += luma;
                counts[quadrant] += 1.0;
            }
        }
        let light = |index: usize| {
            if counts[index] <= 0.0 {
                false
            } else {
                sums[index] / counts[index] / 255.0 > 0.56
            }
        };
        ThumbCorners {
            top_left: light(0),
            top_right: light(1),
            bottom_left: light(2),
            bottom_right: light(3),
        }
    })
}

fn format_media_bytes(bytes: i64) -> String {
    let bytes = bytes.max(0) as f64;
    if bytes < 1024.0 {
        return format!("{:.0} B", bytes);
    }
    let kib = bytes / 1024.0;
    if kib < 1024.0 {
        return format!("{kib:.0} KiB");
    }
    let mib = kib / 1024.0;
    if mib < 1024.0 {
        return format!("{mib:.1} MiB");
    }
    format!("{:.2} GiB", mib / 1024.0)
}

fn format_media_duration(seconds: f64) -> String {
    if !seconds.is_finite() || seconds < 0.1 {
        return "< .1s".to_string();
    }
    if seconds < 1.0 {
        let tenths = (seconds * 10.0).round() as u64;
        if tenths >= 10 {
            return "1s".to_string();
        }
        return format!(".{tenths}s");
    }
    let total = seconds.round() as u64;
    if total < 60 {
        format!("{total}s")
    } else if total < 3600 {
        format!("{}m{:02}s", total / 60, total % 60)
    } else {
        format!("{}h{:02}m", total / 3600, (total % 3600) / 60)
    }
}

fn format_overlay_bitrate(bits_per_second: f64) -> String {
    let bps = bits_per_second.max(0.0);
    if bps < 1_000.0 {
        return format!("{bps:.0} bps");
    }
    if bps < 1_000_000.0 {
        let kbps = bps / 1_000.0;
        return if kbps < 10.0 {
            format!("{kbps:.1} Kbps")
        } else {
            format!("{kbps:.0} Kbps")
        };
    }
    if bps < 1_000_000_000.0 {
        let mbps = bps / 1_000_000.0;
        return if mbps < 10.0 {
            format!("{mbps:.2} Mbps")
        } else {
            format!("{mbps:.1} Mbps")
        };
    }
    format!("{:.2} Gbps", bps / 1_000_000_000.0)
}

fn format_codec(codec: &str) -> String {
    let lower = codec.trim().to_ascii_lowercase();
    match lower.as_str() {
        "h264" | "avc" | "avc1" => "H.264".to_string(),
        "h265" | "hevc" | "hev1" | "hvc1" => "H.265".to_string(),
        "av1" | "av01" => "AV1".to_string(),
        "vp9" | "vp09" => "VP9".to_string(),
        "vp8" => "VP8".to_string(),
        "mpeg4" | "mp4v" => "MPEG-4".to_string(),
        "mpeg2" | "mp2v" => "MPEG-2".to_string(),
        "prores" => "ProRes".to_string(),
        _ => codec.trim().to_ascii_uppercase(),
    }
}

fn format_overlay_fps(fps: f64) -> String {
    if (fps - fps.round()).abs() < 0.01 {
        format!("{:.0}", fps)
    } else {
        let mut text = format!("{fps:.2}");
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
        text
    }
}

fn format_exact_datetime(raw: &str) -> String {
    if let Ok(parsed) = chrono::DateTime::parse_from_rfc3339(raw.trim()) {
        return parsed
            .with_timezone(&chrono::Local)
            .format("%Y-%m-%d %H:%M:%S")
            .to_string();
    }
    raw.to_string()
}

fn overlay_meta_width(parts: &[String], size: f32, gap: f32) -> f32 {
    if parts.is_empty() {
        return 0.0;
    }
    let text_width: f32 = parts.iter().map(|part| approx_text_width(part, size)).sum();
    text_width + gap * (parts.len().saturating_sub(1)) as f32
}

fn overlay_measured_width(value: &str, size: f32, weight: f32) -> f32 {
    rune::text::measure(value, &[], TextStyle::new(size, weight), None).0
}

fn overlay_meta_measured_width(parts: &[String], size: f32, weight: f32, gap: f32) -> f32 {
    if parts.is_empty() {
        return 0.0;
    }
    let text_width: f32 = parts
        .iter()
        .map(|part| overlay_measured_width(part, size, weight))
        .sum();
    text_width + gap * (parts.len().saturating_sub(1)) as f32
}

fn overlay_meta_lines(parts: &[String], size: f32, weight: f32, gap: f32, max_w: f32) -> usize {
    if parts.is_empty() {
        return 0;
    }
    let max_w = max_w.max(1.0);
    let mut lines = 1usize;
    let mut line_w = 0.0_f32;
    for part in parts {
        let part_w = overlay_measured_width(part, size, weight);
        if line_w > 0.0 && line_w + gap + part_w > max_w {
            lines += 1;
            line_w = part_w;
        } else {
            line_w += if line_w > 0.0 { gap + part_w } else { part_w };
        }
    }
    lines
}

fn overlay_meta_min_width(
    parts: &[String],
    size: f32,
    weight: f32,
    gap: f32,
    max_lines: usize,
) -> f32 {
    if parts.is_empty() {
        return 0.0;
    }
    let mut lo = parts
        .iter()
        .map(|part| overlay_measured_width(part, size, weight))
        .fold(0.0_f32, f32::max)
        .max(1.0);
    let mut hi = overlay_meta_measured_width(parts, size, weight, gap).max(lo);
    for _ in 0..18 {
        let mid = (lo + hi) * 0.5;
        if overlay_meta_lines(parts, size, weight, gap, mid) <= max_lines {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    hi
}

fn build_tags_line(tags: &[String], max_w: f32, font_size: f32) -> Option<String> {
    let parts: Vec<String> = tags
        .iter()
        .filter_map(|tag| {
            let name = tag.trim().trim_start_matches('#');
            (!name.is_empty()).then(|| format!("#{name}"))
        })
        .collect();
    if parts.is_empty() {
        return None;
    }
    let space_w = approx_text_width(" ", font_size);
    let gap = space_w.max(4.0);
    let full_width = overlay_meta_width(&parts, font_size, gap);
    if full_width <= max_w {
        return Some(parts.join(" "));
    }
    let ellipsis = "...";
    let reserve =
        approx_text_width(" ...", font_size).max(approx_text_width(ellipsis, font_size) + gap);
    let budget = (max_w - reserve).max(0.0);
    let mut visible = Vec::new();
    let mut width = 0.0_f32;
    for part in &parts {
        let part_w = approx_text_width(part, font_size);
        let add = if visible.is_empty() {
            part_w
        } else {
            gap + part_w
        };
        if width + add <= budget {
            width += add;
            visible.push(part.clone());
        } else {
            break;
        }
    }
    if visible.is_empty() {
        Some(ellipsis.to_string())
    } else {
        Some(format!("{} ...", visible.join(" ")))
    }
}

fn overlay_negative(light: bool) -> (rune::Color, rune::Color) {
    if light {
        (oklch(0.0, 0.0, 0.0), oklcha(1.0, 0.0, 0.0, 0.62))
    } else {
        (oklch(1.0, 0.0, 0.0), oklcha(0.0, 0.0, 0.0, 0.60))
    }
}

fn rating_code(level: i64) -> &'static str {
    match level {
        10 => "G",
        20 => "PG12",
        30 => "R15",
        40 => "R18",
        50 => "R18G",
        _ => "RATED",
    }
}

fn hard_overlay_text(
    value: impl Into<String>,
    size: f32,
    weight: f32,
    fill: rune::Color,
    shadow: rune::Color,
) -> El {
    let value = value.into();
    text(value)
        .font(TextStyle::new(size, weight))
        .color(fill)
        .text_shadow(0.0, 1.0, 3.0, shadow)
        .text_shadow(0.0, 0.0, 9.0, shadow)
}

fn hard_negative_overlay(
    s: &AppState,
    item: &MediaItem,
    idx: usize,
    item_key: &str,
    thumb_key: &str,
    w: f32,
    h: f32,
) -> El {
    let tone = s.thumb_tone.get(thumb_key).copied().unwrap_or_default();
    let (title_fill, title_shadow) = overlay_negative(tone.top_left);
    let (meta_right_fill, meta_right_shadow) = overlay_negative(tone.top_right);
    let (meta_left_fill, meta_left_shadow) = overlay_negative(tone.top_left);
    let (tags_fill, tags_shadow) = overlay_negative(tone.bottom_left);
    let (button_fill, button_shadow) = overlay_negative(tone.bottom_right);

    let ext = item.ext.trim().trim_start_matches('.').to_ascii_uppercase();
    let codec = item
        .codec
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(format_codec);
    let container = match (ext.is_empty(), codec) {
        (true, Some(codec)) => codec,
        (false, Some(codec)) => format!("{ext}/{codec}"),
        (false, None) => ext,
        (true, None) => String::new(),
    };
    let mut meta_parts = Vec::new();
    if !container.is_empty() {
        meta_parts.push(container);
    }
    let mut date_index = None;
    let mut exact_date = None;
    if let Some(date) = item.date.as_deref() {
        let date = date.trim();
        if let Some(day) = date.get(..10) {
            date_index = Some(meta_parts.len());
            meta_parts.push(day.to_string());
            exact_date = Some(format_exact_datetime(date));
        }
    }
    if item.width > 0 && item.height > 0 {
        let fps = item.framerate.filter(|fps| fps.is_finite() && *fps > 0.0);
        let resolution = if fps.is_some() {
            format!("{}x{}", item.width, item.height)
        } else {
            format!("{}×{}", item.width, item.height)
        };
        let resolution = match fps {
            Some(fps) => format!("{resolution}/{}fps", format_overlay_fps(fps)),
            None => resolution,
        };
        meta_parts.push(resolution);
    }
    if item.size > 0 {
        meta_parts.push(format_media_bytes(item.size));
    }
    if let Some(bitrate) = item
        .bitrate
        .filter(|value| value.is_finite() && *value > 0.0)
    {
        meta_parts.push(format_overlay_bitrate(bitrate));
    }
    if let Some(duration) = item
        .duration
        .filter(|value| value.is_finite() && *value > 0.0)
    {
        meta_parts.push(format_media_duration(duration));
    }

    let title_size = if w >= 220.0 {
        14.5
    } else if w >= 160.0 {
        13.0
    } else {
        11.5
    };
    let meta_size = if w >= 180.0 { 9.8 } else { 9.0 };
    let meta_gap = 6.0_f32;
    let title = item
        .name
        .trim()
        .is_empty()
        .then(|| item.file_name().unwrap_or_else(|| item.hash.clone()))
        .unwrap_or_else(|| item.name.trim().to_string());
    let mut badge_parts = Vec::new();
    if item.hidden {
        badge_parts.push("HIDDEN".to_string());
    }
    if let Some(level) = s.effective_rating_level(item) {
        let code = s
            .ratings
            .iter()
            .find(|rating| rating.level == level)
            .map(|rating| rating.code.clone())
            .unwrap_or_else(|| rating_code(level).to_string());
        badge_parts.push(code);
    }

    let avail = (w - 20.0).max(24.0);
    let meta_weight = 430.0;
    let title_natural = overlay_measured_width(&title, title_size, 600.0);
    let mut title_width = title_natural.min(avail);
    let mut meta_width = avail;
    let mut meta_top_right = true;
    if !meta_parts.is_empty() {
        let meta_single =
            overlay_meta_measured_width(&meta_parts, meta_size, meta_weight, meta_gap);
        let half_title = (avail * 0.5).min(title_natural);
        let half_available = (avail - half_title - meta_gap).max(40.0);
        let half_lines = overlay_meta_lines(
            &meta_parts,
            meta_size,
            meta_weight,
            meta_gap,
            half_available,
        );
        if half_lines > 2 && h >= 86.0 && title_natural > avail * 0.5 {
            meta_top_right = false;
            title_width = title_natural.min(avail);
            meta_width = avail;
        } else if title_natural + meta_gap + meta_single <= avail {
            title_width = title_natural;
            meta_width = meta_single.max(1.0);
        } else {
            let min_meta_width = overlay_meta_min_width(
                &meta_parts,
                meta_size,
                meta_weight,
                meta_gap,
                2,
            );
            let max_title_width = (avail - meta_gap - min_meta_width).max(0.0);
            title_width = title_natural.min(max_title_width);
            meta_width = (avail - title_width - meta_gap).max(40.0).min(avail);
        }
    }

    let date_hovered = s.hovered_media_date.as_deref() == Some(item_key);
    let make_meta_row =
        |align_end: bool, fill: rune::Color, shadow: rune::Color, row_width: f32| -> El {
            let mut meta_row = row().w(row_width).flex_wrap().gap(meta_gap);
            meta_row = if align_end {
                meta_row.justify_end()
            } else {
                meta_row.justify_start()
            };
            for (index, part) in meta_parts.iter().enumerate() {
                if Some(index) == date_index {
                    let hover_key = item_key.to_string();
                    let date_el = hard_overlay_text(part.clone(), meta_size, 430.0, fill, shadow)
                        .hit()
                        .on_hover_change(move |s: &mut AppState, inside: bool, tx: &mut Tx| {
                            if inside {
                                if s.hovered_media_date.as_deref() != Some(hover_key.as_str()) {
                                    s.hovered_media_date = Some(hover_key.clone());
                                    tx.instant();
                                }
                            } else if s.hovered_media_date.as_deref() == Some(hover_key.as_str()) {
                                s.hovered_media_date = None;
                                tx.instant();
                            }
                        });
                    meta_row = meta_row.child(date_el);
                } else {
                    meta_row = meta_row.child(hard_overlay_text(
                        part.clone(),
                        meta_size,
                        430.0,
                        fill,
                        shadow,
                    ));
                }
            }
            meta_row
        };

    let meta_fill = if meta_top_right {
        meta_right_fill
    } else {
        meta_left_fill
    };
    let meta_shadow = if meta_top_right {
        meta_right_shadow
    } else {
        meta_left_shadow
    };
    let meta_block = if meta_parts.is_empty() {
        None
    } else {
        let mut block = col()
            .w(meta_width)
            .items_end()
            .gap(1.0)
            .child(make_meta_row(
                meta_top_right,
                meta_fill,
                meta_shadow,
                meta_width,
            ));
        if date_hovered && let Some(exact) = exact_date.as_deref() {
            block = block.child(
                hard_overlay_text(exact, meta_size, 430.0, meta_fill, meta_shadow)
                    .max_w(meta_width)
                    .wrap(),
            );
        }
        if meta_top_right {
            Some(block.pin(None, Some(9.0), Some(10.0), None))
        } else {
            Some(block)
        }
    };

    let title_el = text(title)
        .max_w(title_width)
        .truncate()
        .font(TextStyle::new(title_size, 600.0))
        .color(title_fill)
        .text_shadow(0.0, 1.0, 4.0, title_shadow)
        .text_shadow(0.0, 0.0, 10.0, title_shadow);
    let header_width = if meta_top_right && !meta_parts.is_empty() {
        (avail - meta_width - meta_gap).max(title_width)
    } else {
        avail
    };
    let album_link = item.album.as_ref().map(|album| {
        let album_key = album
            .alias
            .as_deref()
            .map(str::trim)
            .filter(|alias| !alias.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| album.hash.clone());
        let album_name = album.name.trim();
        let album_name = if album_name.is_empty() {
            album_key.clone()
        } else {
            album_name.to_string()
        };
        let nav_key = album_key.clone();
        let tab_key = album_key.clone();
        let window_key = album_key.clone();
        let link = smooth_interactive(
            row()
                .key(format!("media-album-link-{item_key}"))
                .hit()
                .role("button")
                .label(format!("Open album {album_name}"))
                .focusable(true)
                .h(14.0)
                .w_fit()
                .self_start()
                .max_w((header_width - 4.0).max(8.0))
                .px(2.0)
                .items_center()
                .radius(4.0)
                .fill(oklcha(0.5, 0.0, 0.0, 0.0))
                .hover_fill(oklcha(0.5, 0.0, 0.0, 0.20))
                .press_fill(oklcha(0.5, 0.0, 0.0, 0.30))
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    s.switch_album(&nav_key, tx);
                })
                .on_middle_press(move |s: &mut AppState, tx: &mut Tx| {
                    s.open_album_new_tab(&tab_key, tx);
                })
                .on_press_with(rune::Mods::SHIFT, move |s: &mut AppState, tx: &mut Tx| {
                    s.open_album_new_window(&window_key, tx);
                }),
        );
        link.child(
            text(album_name)
                .max_w((header_width - 8.0).max(8.0))
                .truncate()
                .font(TextStyle::new(9.0, 500.0))
                .color(title_fill)
                .text_shadow(0.0, 1.0, 3.0, title_shadow)
                .text_shadow(0.0, 0.0, 8.0, title_shadow),
        )
    });
    let header = if meta_top_right {
        let mut header = col()
            .absolute(10.0, 9.0)
            .w(header_width)
            .gap(1.0)
            .child(title_el);
        if let Some(album_link) = album_link {
            header = header.child(album_link);
        }
        header
    } else {
        let mut header = col().absolute(10.0, 9.0).w(avail).gap(2.0).child(title_el);
        if let Some(album_link) = album_link {
            header = header.child(album_link);
        }
        if let Some(meta_block) = meta_block.clone() {
            header = header.child(meta_block);
        }
        header
    };

    let card_key = item_key.to_string();
    let more_button = row()
        .key(format!("media-more-{item_key}"))
        .absolute((w - 30.0).max(4.0), (h - 30.0).max(4.0))
        .size(24.0, 24.0)
        .center()
        .radius(12.0)
        .fill(oklcha(0.0, 0.0, 0.0, 0.0))
        .hit()
        .role("button")
        .label("Media actions")
        .focusable(true)
        .hover_motion(
            Curve::tween(0.12, Easing::EASE_OUT),
            Curve::tween(0.12, Easing::EASE_OUT),
        )
        .hover_scale(1.12)
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            s.open_media_menu(idx, MenuAnchor::Card(card_key.clone()), tx);
        })
        .child(hard_overlay_text(
            "···",
            16.0,
            700.0,
            button_fill,
            button_shadow,
        ));

    let mut overlay = el()
        .key(format!("media-overlay-{item_key}"))
        .absolute(0.0, 0.0)
        .size(w, h)
        .group_opacity(0.0, 1.0)
        .group_motion(
            Curve::tween(0.16, Easing::EASE_OUT),
            Curve::tween(0.16, Easing::EASE_OUT),
        )
        .child(header);
    if meta_top_right && let Some(meta_block) = meta_block {
        overlay = overlay.child(meta_block);
    }
    overlay = overlay.child(more_button);

    let tags_width = (w - 20.0 - 34.0).max(24.0);
    let tags_line = build_tags_line(&item.tags, tags_width, 9.8);
    let has_tags = tags_line.is_some();
    if let Some(tags_line) = tags_line {
        overlay = overlay.child(
            hard_overlay_text(tags_line, 9.8, 420.0, tags_fill, tags_shadow)
                .absolute(10.0, (h - 24.0).max(8.0))
                .max_w(tags_width)
                .truncate(),
        );
    }
    if !badge_parts.is_empty() && h >= 76.0 {
        let badge_y = if has_tags {
            (h - 24.0 - 14.0).max(8.0)
        } else {
            (h - 24.0).max(8.0)
        };
        overlay = overlay.child(
            hard_overlay_text(badge_parts.join(" · "), 9.2, 480.0, tags_fill, tags_shadow)
                .absolute(10.0, badge_y)
                .max_w((w - 48.0).max(20.0)),
        );
    }
    overlay
}

fn build_card(s: &AppState, idx: usize, x: f32, y: f32, w: f32, h: f32, key: &str) -> El {
    let item = match s.items.get(idx) {
        Some(item) => item,
        None => return el().absolute(x, y).size(w, h),
    };
    let item_key = item.key(&s.album);
    let card_key = item_key.clone();
    let blur_policy = s.effective_rating_policy(item) == RatingPolicy::Blur;
    let revealed = s.blur_revealed.as_deref() == Some(item_key.as_str());
    let mut card = el()
        .key(key)
        .absolute(x, y)
        .size(w, h)
        .radius(10.0)
        .clip_rounded(10.0)
        .fill(oklch(0.24, 0.01, (idx as f32 * 37.0) % 360.0))
        .click_slop(24.0)
        .hover_group_pointer()
        .on_press(move |s: &mut AppState, tx: &mut Tx| s.open_media(idx, tx))
        .on_secondary_press(move |s: &mut AppState, press, tx: &mut Tx| {
            s.open_media_menu(idx, MenuAnchor::Point(press.x, press.y), tx);
        });
    if blur_policy {
        let press_key = item_key.clone();
        card = card.on_pressing_change(move |s: &mut AppState, pressing, tx: &mut Tx| {
            let next = if pressing {
                Some(press_key.clone())
            } else if s.blur_revealed.as_deref() == Some(press_key.as_str()) {
                None
            } else {
                s.blur_revealed.clone()
            };
            if s.blur_revealed != next {
                s.blur_revealed = next;
                tx.instant();
            }
        });
    }
    let spec = s.thumb_spec_for(w, h);
    let thumb_key = format!("{item_key}@{spec}");
    let mut media = el()
        .absolute(0.0, 0.0)
        .size(w, h)
        .radius(10.0)
        .clip_rounded(10.0);
    if let Some(img) = s.images.get(&thumb_key)
        && img.is_ready()
    {
        media = media.pixels_fit(img.pixels(), SurfaceFit::Fit);
    }
    if let Some(player) = s.videos.get(&item_key) {
        media = media.child(
            el().absolute(0.0, 0.0)
                .size(w, h)
                .radius(10.0)
                .clip_rounded(10.0)
                .video(player, SurfaceFit::Fit),
        );
    }
    if blur_policy {
        let sigma = if revealed { 0.0 } else { 20.0 };
        media = media
            .blur(sigma)
            .blur_motion(Curve::tween(0.16, Easing::EASE_OUT));
    }
    card = card.child(media);
    card = card.child(hard_negative_overlay(
        s, item, idx, &card_key, &thumb_key, w, h,
    ));
    if let Some(overlay) = debug_overlay(s, item, &item_key, &thumb_key, &spec, w, h) {
        card = card.child(overlay);
    }
    card
}

fn debug_overlay(
    s: &AppState,
    item: &MediaItem,
    video_key: &str,
    thumb_key: &str,
    spec: &str,
    w: f32,
    h: f32,
) -> Option<El> {
    if !s.show_debug {
        return None;
    }
    let stat = s.thumb_stats.get(thumb_key);
    let srv = stat
        .and_then(|st| st.server_ms)
        .map(|ms| format!("{ms}ms"))
        .unwrap_or_else(|| "…".to_string());
    let dec = match stat {
        Some(st) => {
            if let Some(ms) = st.decode_ms {
                format!("{ms}ms")
            } else if let Some(err) = &st.error {
                format!("err: {err}")
            } else {
                "…".to_string()
            }
        }
        None => "…".to_string(),
    };
    let mut lines = Vec::new();
    if item.media_type == "video" {
        let status = if let Some(player) = s.videos.get(video_key) {
            let dur = player
                .duration()
                .map(|d| format!("{d:.1}s"))
                .unwrap_or_else(|| "?".to_string());
            format!(
                "video {:?} · buf={} · t={:.1}/{dur}",
                player.state(),
                player.is_buffering(),
                player.time()
            )
        } else if s.video_failed.contains(video_key) {
            "video failed → poster".to_string()
        } else if s.video_queue.is_pending(&format!("{video_key}@{spec}")) {
            "video transcoding".to_string()
        } else {
            "video queued".to_string()
        };
        lines.push(status);
    }
    let mut line2 = format!("srv {srv} · dec {dec}");
    if let Some(bytes) = stat.and_then(|st| st.bytes) {
        line2.push_str(&format!(" · {} KiB", bytes / 1024));
    }
    if let Some(via) = stat.and_then(|st| st.via) {
        line2.push_str(&format!(" · {via}"));
    }
    lines.push(line2);
    lines.push(format!(
        "{:.0}×{:.0} · req {spec} · src {}×{}",
        w, h, item.width, item.height
    ));
    let mut overlay = col()
        .absolute(6.0, 6.0)
        .max_w((w - 12.0).max(40.0))
        .px(5.0)
        .py(3.0)
        .radius(5.0)
        .gap(1.0)
        .fill(oklcha(0.04, 0.0, 0.0, 0.68));
    for line in lines {
        overlay = overlay.child(
            text(line)
                .font(TextStyle::new(10.0, 500.0))
                .color(oklch(0.97, 0.0, 0.0)),
        );
    }
    Some(overlay.group_opacity(0.0, 1.0).group_motion(
        Curve::tween(0.15, Easing::EASE_OUT),
        Curve::tween(0.15, Easing::EASE_OUT),
    ))
}

fn build_justified_row(s: &AppState, row_idx: usize) -> El {
    let Some(row) = s.layout.rows.get(row_idx) else {
        return el().w_full().h(TARGET_ROW_H);
    };
    let cards: Vec<El> = row
        .items
        .iter()
        .map(|p| {
            let key = s
                .items
                .get(p.idx)
                .map(|item| item.key(&s.album))
                .unwrap_or_else(|| format!("missing-{}", p.idx));
            build_card(s, p.idx, p.x, p.y, p.w, p.h, &key)
        })
        .collect();
    el().w_full().h(row.total_h).children(cards)
}

fn build_justified_col(s: &AppState, col_idx: usize) -> El {
    let Some(col) = s.layout.rows.get(col_idx) else {
        return el().w(s.target_size + GAP).h(s.layout.total_h.max(1.0));
    };
    let cards: Vec<El> = col
        .items
        .iter()
        .map(|p| {
            let key = s
                .items
                .get(p.idx)
                .map(|item| item.key(&s.album))
                .unwrap_or_else(|| format!("missing-{}", p.idx));
            build_card(s, p.idx, p.x, p.y, p.w, p.h, &key)
        })
        .collect();
    el().w(col.total_h)
        .h(s.layout.total_h.max(1.0))
        .children(cards)
}

fn build_masonry_strip(s: &AppState, strip_idx: usize) -> El {
    let Some(strip) = s.layout.strips.get(strip_idx) else {
        return el().w_full().h(MASONRY_STRIP_H);
    };
    let cards: Vec<El> = s.layout.cards[strip.start..strip.end]
        .iter()
        .map(|c| {
            let key = s
                .items
                .get(c.idx)
                .map(|item| item.key(&s.album))
                .unwrap_or_else(|| format!("missing-{}", c.idx));
            build_card(s, c.idx, c.x, c.y - strip.y, c.w, c.h, &key)
        })
        .collect();
    el().w_full().h(strip.h).children(cards)
}

fn build_horizontal_band(s: &AppState, band_idx: usize) -> El {
    let Some(strip) = s.layout.strips.get(band_idx) else {
        return el().w(MASONRY_BAND_W).h(1.0);
    };
    let base_x = strip.y;
    let cards: Vec<El> = s.layout.cards[strip.start..strip.end]
        .iter()
        .map(|c| {
            let key = s
                .items
                .get(c.idx)
                .map(|item| item.key(&s.album))
                .unwrap_or_else(|| format!("missing-{}", c.idx));
            build_card(s, c.idx, c.x - base_x, c.y, c.w, c.h, &key)
        })
        .collect();
    el().w(strip.h)
        .h(s.layout.masonry_h.max(1.0))
        .children(cards)
}

fn approx_text_width(text: &str, size: f32) -> f32 {
    let units: f32 = text
        .chars()
        .map(|ch| match ch {
            ' ' => 0.30,
            'i' | 'l' | 'I' | '.' | ',' | ':' | ';' | '!' | '\'' => 0.30,
            'm' | 'w' | 'M' | 'W' => 0.86,
            _ => 0.56,
        })
        .sum();
    units * size
}

fn titlebar_center_width(s: &AppState) -> f32 {
    if s.tabs.len() <= 1 {
        let title = if s.album_display.trim().is_empty() {
            s.album.trim()
        } else {
            s.album_display.trim()
        };
        approx_text_width(title, 14.0).min(320.0)
    } else {
        let count = s.tabs.len() as f32;
        count * TAB_WIDTH + count * 4.0 + TITLEBAR_ICON_BUTTON
    }
}

fn titlebar_show_home(s: &AppState, show_breadcrumbs: bool) -> bool {
    !show_breadcrumbs && s.album != "root"
}

fn titlebar_nav_width(s: &AppState, show_home: bool) -> f32 {
    let mut count = 1usize; // Back
    if s.can_go_forward() {
        count += 1;
    }
    count += 1; // Reload
    if show_home {
        count += 1;
        if s.parent_album_key().is_some() {
            count += 1;
        }
    }
    if s.tabs.len() <= 1 {
        count += 1; // New tab
    }
    let count = count as f32;
    count * TITLEBAR_ICON_BUTTON + (count - 1.0).max(0.0) * TITLEBAR_ICON_GAP
}

fn titlebar_controls_width(s: &AppState) -> f32 {
    let mut width = 0.0_f32;
    let mut count = 0usize;
    if album_has_subalbums(s) {
        width += approx_text_width("Nested", 11.5) + 8.0 * 2.0 + 6.0 + 28.0;
        count += 1;
    }
    let sort_label = SORT_OPTIONS[s.sort_idx].label;
    width += approx_text_width(&format!("Sort: {sort_label} ▾"), 12.0) + 11.0 * 2.0 + 4.0;
    count += 1;
    let filter_count = s.filters.active_count() + usize::from(s.show_hidden);
    width += approx_text_width("Filter", 12.0) + 11.0 * 2.0 + 4.0;
    if filter_count > 0 {
        width += 5.0 + 18.0;
    }
    count += 1;
    width += approx_text_width("View", 12.0) + 11.0 * 2.0 + 4.0;
    count += 1;
    width + 8.0 * count.saturating_sub(1) as f32
}

fn titlebar_left_aligned_width(
    center_width: f32,
    controls_width: f32,
    width: f32,
    leading: f32,
    trailing: f32,
) -> Option<f32> {
    if width <= 0.0 {
        return None;
    }
    let left_start = leading + 10.0;
    let right_limit = width - trailing - 10.0 - controls_width - 8.0;
    let center_left = width * 0.5 - center_width * 0.5;
    let center_right = center_left + center_width;
    if center_left >= left_start && center_right <= right_limit {
        None
    } else {
        Some((right_limit - left_start).max(0.0))
    }
}

fn titlebar_tabs_left_aligned_width(
    s: &AppState,
    width: f32,
    leading: f32,
    trailing: f32,
    show_home: bool,
) -> Option<f32> {
    titlebar_left_aligned_width(
        titlebar_center_width(s),
        titlebar_controls_width(s),
        width,
        leading + titlebar_nav_width(s, show_home) + 6.0,
        trailing,
    )
}

fn show_titlebar_breadcrumbs(s: &AppState, width: f32, leading: f32, trailing: f32) -> bool {
    if s.breadcrumbs.is_empty() || width <= 0.0 {
        return false;
    }
    if titlebar_tabs_left_aligned_width(s, width, leading, trailing, false).is_some() {
        return false;
    }
    let center_width = titlebar_center_width(s);
    let left_start = leading + 10.0 + titlebar_nav_width(s, false) + 6.0;
    let center_left = width * 0.5 - center_width * 0.5;
    let available = center_left - left_start - 12.0;
    if available <= 0.0 {
        return false;
    }
    let mut needed = 0.0;
    for (index, crumb) in s.breadcrumbs.iter().enumerate() {
        let label = if crumb.label.trim().is_empty() {
            &crumb.hash
        } else {
            &crumb.label
        };
        needed += approx_text_width(label, 11.0) + 8.0;
        if crumb.has_children {
            needed += 18.0;
        }
        if index + 1 < s.breadcrumbs.len() {
            needed += 2.0;
        }
    }
    // Keep breathing room before the centered title/tabs; the adaptive
    // condition falls back to in-content/floating breadcrumbs when tight.
    available >= needed + 8.0
}

fn album_has_subalbums(s: &AppState) -> bool {
    s.breadcrumbs
        .last()
        .is_some_and(|crumb| crumb.has_children || !crumb.children.is_empty())
}

fn titlebar_icon_button(
    key: &'static str,
    label: &'static str,
    icon: &'static Icon,
    enabled: bool,
    dark: bool,
    fg: rune::Color,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let transparent = oklcha(0.5, 0.0, 0.0, 0.0);
    smooth_interactive(
        row()
            .key(key)
            .no_window_drag()
            .role("button")
            .label(label)
            .focusable(enabled)
            .disabled(!enabled)
            .hit()
            .size(TITLEBAR_ICON_BUTTON, TITLEBAR_ICON_BUTTON)
            .center()
            .radius(7.0)
            .fill(transparent)
            .hover_fill(if enabled {
                subtle_hover_fill(dark)
            } else {
                transparent
            })
            .press_fill(if enabled {
                subtle_press_fill(dark)
            } else {
                transparent
            })
            .opacity(if enabled { 1.0 } else { 0.38 })
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                if enabled {
                    on_press(s, tx);
                }
            })
            .child(rune::icon(icon, 15.0).color(fg).a11y_hidden()),
    )
}

fn titlebar_new_tab_button(dark: bool, fg: rune::Color) -> El {
    let transparent = oklcha(0.5, 0.0, 0.0, 0.0);
    smooth_interactive(
        row()
            .key("new-tab-button")
            .no_window_drag()
            .role("button")
            .label("New tab")
            .focusable(true)
            .hit()
            .size(TITLEBAR_ICON_BUTTON, TITLEBAR_ICON_BUTTON)
            .center()
            .radius(7.0)
            .fill(transparent)
            .hover_fill(subtle_hover_fill(dark))
            .press_fill(subtle_press_fill(dark))
            .on_press(|s: &mut AppState, tx: &mut Tx| s.new_root_tab(tx))
            .on_secondary_press(|s: &mut AppState, _press, tx: &mut Tx| s.new_default_tab(tx))
            .on_middle_press(|s: &mut AppState, tx: &mut Tx| s.duplicate_current_tab(tx))
            .child(
                rune::icon(&rune_kit::glyphs::PLUS, 15.0)
                    .color(fg)
                    .a11y_hidden(),
            ),
    )
}

fn titlebar(
    s: &AppState,
    dark: bool,
    leading: f32,
    trailing: f32,
    accent: rune::Color,
    _backdrop_active: bool,
    elevated: bool,
    show_breadcrumbs: bool,
) -> El {
    let fg = if dark {
        oklch(0.96, 0.003, 265.0)
    } else {
        oklch(0.16, 0.005, 265.0)
    };
    let control_fill = if dark {
        oklcha(0.8, 0.0, 0.0, 0.10)
    } else {
        oklcha(0.1, 0.0, 0.0, 0.08)
    };
    let control_border = oklcha(0.5, 0.0, 0.0, 0.16);
    let active_fill = accent;

    let nested_switch = album_has_subalbums(s)
        .then(|| nested_switch_el(s, dark, accent, "nested-toggle", "Nested"));

    let sort_label = SORT_OPTIONS[s.sort_idx].label;
    let sort_btn = smooth_interactive(
        row()
            .key("sort-button")
            .no_window_drag()
            .role("button")
            .label("Sort media")
            .focusable(true)
            .hit()
            .h(30.0)
            .px(11.0)
            .center()
            .radius(8.0)
            .fill(if s.sort_open {
                active_fill
            } else {
                control_fill
            })
            .hover_fill(if s.sort_open {
                active_fill.brightness(1.08)
            } else {
                control_hover_fill(dark)
            })
            .press_fill(if s.sort_open {
                active_fill.brightness(0.92)
            } else {
                control_press_fill(dark)
            })
            .border(1.0, control_border)
            .hover_border(control_hover_border(dark))
            .on_press(|s: &mut AppState, tx: &mut Tx| {
                if s.settings_open {
                    s.commit_card_size_input(tx);
                }
                s.sort_open = !s.sort_open;
                s.settings_open = false;
                s.filter_open = false;
                s.filter_resolution_open = false;
                s.filter_ratio_open = false;
                s.breadcrumb_menu = None;
                tx.animated();
            })
            .child(
                text(format!("Sort: {sort_label} ▾"))
                    .font(TextStyle::new(12.0, 550.0))
                    .color(if s.sort_open {
                        oklch(0.98, 0.0, 0.0)
                    } else {
                        fg
                    }),
            ),
    );
    let filter_count = s.filters.active_count() + usize::from(s.show_hidden);
    let filter_badge = (filter_count > 0).then(|| {
        let label = if filter_count > 99 {
            "99+".to_string()
        } else {
            filter_count.to_string()
        };
        row()
            .key("filter-count-badge")
            .h(18.0)
            .min_w(18.0)
            .px(4.0)
            .center()
            .radius(9.0)
            .fill(active_fill)
            .border(
                1.0,
                if s.filter_open {
                    oklcha(0.98, 0.0, 0.0, 0.70)
                } else {
                    oklcha(0.5, 0.0, 0.0, 0.0)
                },
            )
            .child(
                text(label)
                    .font(TextStyle::new(10.0, 700.0))
                    .color(oklch(0.98, 0.0, 0.0)),
            )
    });
    let mut filter_btn_row = row()
        .key("filter-button")
        .no_window_drag()
        .role("button")
        .label("Filter media")
        .focusable(true)
        .hit()
        .h(30.0)
        .px(11.0)
        .gap(5.0)
        .center()
        .radius(8.0)
        .fill(if s.filter_open {
            active_fill
        } else {
            control_fill
        })
        .hover_fill(if s.filter_open {
            active_fill.brightness(1.08)
        } else {
            control_hover_fill(dark)
        })
        .press_fill(if s.filter_open {
            active_fill.brightness(0.92)
        } else {
            control_press_fill(dark)
        })
        .border(1.0, if filter_count > 0 && !s.filter_open {
            accent
        } else {
            control_border
        })
        .hover_border(control_hover_border(dark))
        .on_press(|s: &mut AppState, tx: &mut Tx| {
            if s.settings_open {
                s.commit_card_size_input(tx);
            }
            s.filter_open = !s.filter_open;
            if !s.filter_open {
                s.filter_resolution_open = false;
                s.filter_ratio_open = false;
                s.filter_hover_number = None;
                s.filter_album_error = None;
            }
            s.settings_open = false;
            s.sort_open = false;
            s.breadcrumb_menu = None;
            tx.animated();
        })
        .child(
            text("Filter")
                .font(TextStyle::new(12.0, 550.0))
                .color(if s.filter_open {
                    oklch(0.98, 0.0, 0.0)
                } else {
                    fg
                }),
        );
    if let Some(badge) = filter_badge {
        filter_btn_row = filter_btn_row.child(badge);
    }
    let filter_btn = smooth_interactive(filter_btn_row);
    let view_btn = smooth_interactive(
        row()
            .key("view-button")
            .no_window_drag()
            .role("button")
            .label("View settings")
            .focusable(true)
            .hit()
            .h(30.0)
            .px(11.0)
            .center()
            .radius(8.0)
            .fill(if s.settings_open {
                active_fill
            } else {
                control_fill
            })
            .hover_fill(if s.settings_open {
                active_fill.brightness(1.08)
            } else {
                control_hover_fill(dark)
            })
            .press_fill(if s.settings_open {
                active_fill.brightness(0.92)
            } else {
                control_press_fill(dark)
            })
            .border(1.0, control_border)
            .hover_border(control_hover_border(dark))
            .on_press(|s: &mut AppState, tx: &mut Tx| {
                if s.settings_open {
                    s.commit_card_size_input(tx);
                }
                s.settings_open = !s.settings_open;
                if s.settings_open {
                    s.sync_card_size_edit();
                } else {
                    s.card_size_hover = false;
                }
                s.sort_open = false;
                s.filter_open = false;
                s.filter_resolution_open = false;
                s.filter_ratio_open = false;
                s.breadcrumb_menu = None;
                tx.animated();
            })
            .child(
                text("View")
                    .font(TextStyle::new(12.0, 550.0))
                    .color(if s.settings_open {
                        oklch(0.98, 0.0, 0.0)
                    } else {
                        fg
                    }),
            ),
    );

    let titlebar_width = s.viewport_w.get();
    let show_home = titlebar_show_home(s, show_breadcrumbs);
    let nav_width = titlebar_nav_width(s, show_home);
    let left_aligned_width =
        titlebar_tabs_left_aligned_width(s, titlebar_width, leading, trailing, show_home);
    let left_aligned = left_aligned_width.is_some();
    let available_center_width = left_aligned_width.unwrap_or(titlebar_width);
    let single_title_max_w = if left_aligned {
        available_center_width.max(24.0)
    } else {
        320.0
    };

    let mut center = row()
        .key("titlebar-center")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .h(TITLEBAR_H)
        .items_center();
    if left_aligned {
        center = center
            .justify_start()
            .pl(leading + 10.0 + nav_width + 6.0);
    } else {
        center = center.justify_center();
    }

    if s.tabs.len() <= 1 {
        let title = if s.album_display.trim().is_empty() {
            s.album.clone()
        } else {
            s.album_display.clone()
        };
        let single_tab_id = s.tabs.first().map(|tab| tab.id);
        if s.window_count() >= 2
            && let Some(tab_id) = single_tab_id
        {
            let preview_label = title.clone();
            let drag_title = smooth_interactive(
                row()
                    .key("single-tab-title")
                    .no_window_drag()
                    .role("tab")
                    .label(title.clone())
                    .hit()
                    .h(30.0)
                    .px(6.0)
                    .items_center()
                    .radius(6.0)
                    .fill(oklcha(0.5, 0.0, 0.0, 0.0))
                    .hover_fill(subtle_hover_fill(dark))
                    .press_fill(subtle_press_fill(dark))
                    .on_drag_payload(move |s: &AppState| {
                        let tab = s.tab_session_by_id(tab_id)?;
                        Some(rune::DragPayload::new(TabDragPayload {
                            source_window: s.window_key.clone(),
                            source_tab_id: tab_id,
                            tab,
                        }))
                    })
                    .on_payload_drag_start(|s: &mut AppState, payload, tx: &mut Tx| {
                        if let Some(payload) = payload.downcast_ref::<TabDragPayload>() {
                            s.dragging_tab = Some(payload.clone());
                        }
                        s.tab_drop_hover = None;
                        tx.instant();
                    })
                    .on_payload_drag_end(|s: &mut AppState, outcome, tx: &mut Tx| {
                        s.handle_tab_drag_end(outcome, tx)
                    })
                    .drag_preview_label(preview_label)
                    .child(
                        text(title)
                            .max_w(single_title_max_w)
                            .truncate()
                            .font(TextStyle::new(14.0, 700.0))
                            .color(fg),
                    ),
            );
            center = center.child(drag_title);
        } else {
            center = center.child(
                text(title)
                    .max_w(single_title_max_w)
                    .truncate()
                    .font(TextStyle::new(14.0, 700.0))
                    .color(fg),
            );
        }
    } else {
        let tab_count = s.tabs.len() as f32;
        let tab_width = if left_aligned {
            let gaps = 4.0 * tab_count;
            ((available_center_width - gaps - TITLEBAR_ICON_BUTTON) / tab_count.max(1.0))
                .clamp(64.0, TAB_WIDTH)
        } else {
            TAB_WIDTH
        };
        let mut group = row().key("tab-group").h(TITLEBAR_H).items_center().gap(4.0);
        if left_aligned {
            group = group.max_w(available_center_width.max(1.0)).clip_x();
        }
        for (index, tab) in s.tabs.iter().enumerate() {
            let active = index == s.active_tab;
            let tab_id = tab.id;
            let tab_label = if tab.album_display.trim().is_empty() {
                tab.album.clone()
            } else {
                tab.album_display.clone()
            };
            let drop_target =
                s.tab_drop_hover == Some(index) || s.tab_drop_hover == Some(index + 1);
            let text_color = if active { oklch(0.98, 0.0, 0.0) } else { fg };
            let close_btn = smooth_interactive(
                row()
                    .key(format!("tab-close-{tab_id}"))
                    .no_window_drag()
                    .role("button")
                    .label("Close tab")
                    .focusable(true)
                    .hit()
                    .size(18.0, 18.0)
                    .center()
                    .radius(5.0)
                    .fill(oklcha(0.5, 0.0, 0.0, 0.0))
                    .hover_fill(if active {
                        oklcha(0.0, 0.0, 0.0, 0.18)
                    } else {
                        control_hover_fill(dark)
                    })
                    .press_fill(if active {
                        oklcha(0.0, 0.0, 0.0, 0.28)
                    } else {
                        control_press_fill(dark)
                    })
                    .group_opacity(0.0, 1.0)
                    .group_motion(
                        Curve::tween(UI_MOTION_SECS, Easing::EASE_OUT),
                        Curve::tween(UI_MOTION_SECS, Easing::EASE_OUT),
                    )
                    .on_press(move |s: &mut AppState, tx: &mut Tx| s.close_tab_by_id(tab_id, tx))
                    .child(
                        rune::icon(&rune_kit::glyphs::CLOSE, 10.0)
                            .color(text_color)
                            .a11y_hidden(),
                    ),
            );
            let tab_el = smooth_interactive(
                row()
                    .key(format!("tab-{tab_id}"))
                    .no_window_drag()
                    .role("tab")
                    .label(tab_label.clone())
                    .focusable(true)
                    .hit()
                    .w(tab_width)
                    .h(30.0)
                    .px(6.0)
                    .gap(4.0)
                    .items_center()
                    .radius(8.0)
                    .fill(if active { active_fill } else { control_fill })
                    .hover_fill(if active {
                        active_fill.brightness(1.08)
                    } else {
                        control_hover_fill(dark)
                    })
                    .press_fill(if active {
                        active_fill.brightness(0.92)
                    } else {
                        control_press_fill(dark)
                    })
                    .border(1.0, if drop_target { accent } else { control_border })
                    .hover_border(if drop_target {
                        accent
                    } else {
                        control_hover_border(dark)
                    })
                    .hover_group_pointer()
                    .on_press(move |s: &mut AppState, tx: &mut Tx| s.activate_tab_by_id(tab_id, tx))
                    .on_middle_press(move |s: &mut AppState, tx: &mut Tx| {
                        s.close_tab_by_id(tab_id, tx)
                    })
                    .on_drag_payload(move |s: &AppState| {
                        if s.tabs.len() < 2 {
                            return None;
                        }
                        let tab = s.tab_session_by_id(tab_id)?;
                        Some(rune::DragPayload::new(TabDragPayload {
                            source_window: s.window_key.clone(),
                            source_tab_id: tab_id,
                            tab,
                        }))
                    })
                    .on_payload_drag_start(|s: &mut AppState, payload, tx: &mut Tx| {
                        if let Some(payload) = payload.downcast_ref::<TabDragPayload>() {
                            s.dragging_tab = Some(payload.clone());
                        }
                        s.tab_drop_hover = None;
                        tx.instant();
                    })
                    .on_payload_drag_end(|s: &mut AppState, outcome, tx: &mut Tx| {
                        s.handle_tab_drag_end(outcome, tx)
                    })
                    .drag_preview_label(tab_label.clone())
                    .accepts_payload(|_s: &AppState, payload| payload.is::<TabDragPayload>())
                    .on_payload_hover(move |s: &mut AppState, hover, tx: &mut Tx| {
                        if hover.over() {
                            let insert = hover
                                .point()
                                .map(|point| {
                                    if point.x > point.w * 0.5 {
                                        index + 1
                                    } else {
                                        index
                                    }
                                })
                                .unwrap_or(index);
                            if s.tab_drop_hover != Some(insert) {
                                s.tab_drop_hover = Some(insert);
                                tx.instant();
                            }
                        } else if hover.left() && s.tab_drop_hover.is_some() {
                            s.tab_drop_hover = None;
                            tx.instant();
                        }
                    })
                    .on_payload_drop(move |s: &mut AppState, payload, point, tx: &mut Tx| {
                        let Some(payload) = payload.downcast_ref::<TabDragPayload>() else {
                            return;
                        };
                        let insert = if point.x > point.w * 0.5 {
                            index + 1
                        } else {
                            index
                        };
                        s.tab_drop_hover = None;
                        s.accept_tab_drop(payload, Some(insert), tx);
                    })
                    .child(el().w(18.0))
                    .child(
                        text(tab_label)
                            .grow(1.0)
                            .min_w(0.0)
                            .truncate()
                            .align(Align::Center)
                            .font(TextStyle::new(12.0, 550.0))
                            .color(text_color),
                    )
                    .child(close_btn),
            );
            group = group.child(tab_el);
        }
        group = group.child(titlebar_new_tab_button(dark, fg));
        center = center.child(group);
    }

    let backdrop_fill = if dark {
        oklcha(0.10, 0.004, 265.0, 0.55)
    } else {
        oklcha(0.98, 0.002, 265.0, 0.62)
    };
    let backdrop_border = oklcha(0.5, 0.0, 0.0, 0.12);
    let backdrop = el()
        .key("titlebar-backdrop")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .backdrop_blur(18.0)
        .fill(backdrop_fill)
        .border(1.0, backdrop_border)
        .opacity(if elevated { 1.0 } else { 0.0 })
        .opacity_motion(Curve::tween(0.2, Easing::EASE_OUT));
    let mut tb = el()
        .key("titlebar")
        .pin(Some(0.0), Some(0.0), None, None)
        .w_full()
        .h(TITLEBAR_H)
        .window_drag()
        .offset(0.0, if s.titlebar_hidden { -TITLEBAR_H } else { 0.0 })
        .offset_motion(Curve::tween(0.18, Easing::EASE_OUT))
        .child(backdrop)
        .child(center);
    let mut nav = row()
        .key("titlebar-nav")
        .no_window_drag()
        .pin(Some(leading + 10.0), Some(0.0), None, None)
        .h(TITLEBAR_H)
        .items_center()
        .gap(TITLEBAR_ICON_GAP);
    nav = nav.child(titlebar_icon_button(
        "nav-back",
        "Back",
        &BACK_ICON,
        s.can_go_back(),
        dark,
        fg,
        |s: &mut AppState, tx: &mut Tx| {
            s.navigate_history_back(tx);
        },
    ));
    if s.can_go_forward() {
        nav = nav.child(titlebar_icon_button(
            "nav-forward",
            "Forward",
            &FORWARD_ICON,
            true,
            dark,
            fg,
            |s: &mut AppState, tx: &mut Tx| {
                s.navigate_history_forward(tx);
            },
        ));
    }
    nav = nav.child(titlebar_icon_button(
        "nav-reload",
        "Reload album",
        &REFRESH_ICON,
        true,
        dark,
        fg,
        |s: &mut AppState, tx: &mut Tx| s.reload_album(tx),
    ));
    if show_home && let Some(parent) = s.parent_album_key() {
        nav = nav.child(titlebar_icon_button(
            "nav-up",
            "Up one album",
            &UP_ICON,
            true,
            dark,
            fg,
            move |s: &mut AppState, tx: &mut Tx| {
                s.navigate_breadcrumb(&parent, tx);
            },
        ));
    }
    if show_home {
        nav = nav.child(titlebar_icon_button(
            "nav-home",
            "Home",
            &HOME_ICON,
            true,
            dark,
            fg,
            |s: &mut AppState, tx: &mut Tx| s.navigate_breadcrumb("root", tx),
        ));
    }
    if s.tabs.len() <= 1 {
        nav = nav.child(titlebar_new_tab_button(dark, fg));
    }
    tb = tb.child(nav);
    if show_breadcrumbs {
        tb = tb.child(
            row()
                .key("titlebar-breadcrumbs")
                .pin(
                    Some(leading + 10.0 + nav_width + 6.0),
                    Some(0.0),
                    None,
                    None,
                )
                .h(TITLEBAR_H)
                .items_center()
                .child(breadcrumb_bar(s, dark, false)),
        );
    }
    let mut controls = row()
        .key("titlebar-controls")
        .pin(None, Some(0.0), Some(trailing + 10.0), None)
        .h(TITLEBAR_H)
        .items_center()
        .gap(8.0)
        .no_window_drag();
    if let Some(nested_switch) = nested_switch {
        controls = controls.child(nested_switch);
    }
    controls = controls.child(sort_btn).child(filter_btn).child(view_btn);
    tb = tb.child(controls);

    tb = tb.fill(oklcha(0.0, 0.0, 0.0, 0.0));
    tb.accepts_payload(|_s: &AppState, payload| payload.is::<TabDragPayload>())
        .on_payload_hover(|s: &mut AppState, hover, tx: &mut Tx| {
            if hover.over() {
                let target = s.tabs.len();
                if s.tab_drop_hover != Some(target) {
                    s.tab_drop_hover = Some(target);
                    tx.instant();
                }
            } else if hover.left() && s.tab_drop_hover.is_some() {
                s.tab_drop_hover = None;
                tx.instant();
            }
        })
        .on_payload_drop(|s: &mut AppState, payload, _point, tx: &mut Tx| {
            let Some(payload) = payload.downcast_ref::<TabDragPayload>() else {
                return;
            };
            s.tab_drop_hover = None;
            s.accept_tab_drop(payload, None, tx);
        })
}
fn capsule_toggle(s: &AppState, dark: bool, accent: rune::Color) -> El {
    let track = if dark {
        oklcha(0.04, 0.0, 0.0, 0.55)
    } else {
        oklcha(0.1, 0.0, 0.0, 0.08)
    };
    let fg = if dark {
        oklch(0.96, 0.003, 265.0)
    } else {
        oklch(0.16, 0.005, 265.0)
    };
    let make = |mode: LayoutMode, label: &'static str| {
        let active = s.mode == mode;
        smooth_interactive(
            row()
                .key(format!("mode-{label}"))
                .role("button")
                .label(format!("Layout: {label}"))
                .focusable(true)
                .hit()
                .h(28.0)
                .px(13.0)
                .center()
                .radius(14.0)
                .fill(if active {
                    accent
                } else {
                    oklcha(0.5, 0.0, 0.0, 0.0)
                })
                .hover_fill(if active {
                    accent.brightness(1.08)
                } else {
                    subtle_hover_fill(dark)
                })
                .press_fill(if active {
                    accent.brightness(0.92)
                } else {
                    subtle_press_fill(dark)
                })
                .hover_group()
                .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                    s.mode = mode;
                    s.session_dirty = true;
                })
                .child(
                    text(label)
                        .font(TextStyle::new(12.0, 600.0))
                        .color(fg)
                        .group_color(fg),
                ),
        )
    };
    row()
        .key("mode-capsule")
        .h(34.0)
        .padding(3.0)
        .gap(2.0)
        .radius(17.0)
        .fill(track)
        .child(make(LayoutMode::Justified, "Justified"))
        .child(make(LayoutMode::Masonry, "Masonry"))
}

fn orientation_toggle(s: &AppState, dark: bool, accent: rune::Color) -> El {
    let track = if dark {
        oklcha(0.04, 0.0, 0.0, 0.55)
    } else {
        oklcha(0.1, 0.0, 0.0, 0.08)
    };
    let fg = if dark {
        oklch(0.96, 0.003, 265.0)
    } else {
        oklch(0.16, 0.005, 265.0)
    };
    let make = |orientation: Orientation, label: &'static str| {
        let active = s.orientation == orientation;
        smooth_interactive(
            row()
                .key(format!("orientation-{label}"))
                .role("button")
                .label(format!("Orientation: {label}"))
                .focusable(true)
                .hit()
                .h(28.0)
                .px(13.0)
                .center()
                .radius(14.0)
                .fill(if active {
                    accent
                } else {
                    oklcha(0.5, 0.0, 0.0, 0.0)
                })
                .hover_fill(if active {
                    accent.brightness(1.08)
                } else {
                    subtle_hover_fill(dark)
                })
                .press_fill(if active {
                    accent.brightness(0.92)
                } else {
                    subtle_press_fill(dark)
                })
                .hover_group()
                .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                    s.orientation = orientation;
                    s.session_dirty = true;
                })
                .child(
                    text(label)
                        .font(TextStyle::new(12.0, 600.0))
                        .color(fg)
                        .group_color(fg),
                ),
        )
    };
    row()
        .key("orientation-capsule")
        .h(34.0)
        .padding(3.0)
        .gap(2.0)
        .radius(17.0)
        .fill(track)
        .child(make(Orientation::Vertical, "Vertical"))
        .child(make(Orientation::Horizontal, "Horizontal"))
}

fn fit_mode_toggle(s: &AppState, dark: bool, accent: rune::Color) -> El {
    let track = if dark {
        oklcha(0.04, 0.0, 0.0, 0.55)
    } else {
        oklcha(0.1, 0.0, 0.0, 0.08)
    };
    let fg = if dark {
        oklch(0.96, 0.003, 265.0)
    } else {
        oklch(0.16, 0.005, 265.0)
    };
    let make = |fit: FitMode, label: &'static str| {
        let active = s.fit_mode == fit;
        smooth_interactive(
            row()
                .key(format!("fit-{label}"))
                .role("button")
                .label(format!("Size mode: {label}"))
                .focusable(true)
                .hit()
                .h(28.0)
                .px(13.0)
                .center()
                .radius(14.0)
                .fill(if active {
                    accent
                } else {
                    oklcha(0.5, 0.0, 0.0, 0.0)
                })
                .hover_fill(if active {
                    accent.brightness(1.08)
                } else {
                    subtle_hover_fill(dark)
                })
                .press_fill(if active {
                    accent.brightness(0.92)
                } else {
                    subtle_press_fill(dark)
                })
                .hover_group()
                .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                    s.fit_mode = fit;
                    s.session_dirty = true;
                })
                .child(
                    text(label)
                        .font(TextStyle::new(12.0, 600.0))
                        .color(fg)
                        .group_color(fg),
                ),
        )
    };
    row()
        .key("fit-capsule")
        .h(34.0)
        .padding(3.0)
        .gap(2.0)
        .radius(17.0)
        .fill(track)
        .child(make(FitMode::FillWindow, "Fill window"))
        .child(make(FitMode::StrictSize, "Strict size"))
}

fn backdrop_toggle(s: &AppState, dark: bool, accent: rune::Color) -> El {
    let track = if dark {
        oklcha(0.04, 0.0, 0.0, 0.55)
    } else {
        oklcha(0.1, 0.0, 0.0, 0.08)
    };
    let fg = if dark {
        oklch(0.96, 0.003, 265.0)
    } else {
        oklch(0.16, 0.005, 265.0)
    };
    let options = [
        (WindowBackdrop::Mica, "Mica"),
        (WindowBackdrop::MicaAlt, "Mica Alt"),
        (WindowBackdrop::Acrylic, "Acrylic"),
        (WindowBackdrop::None, "Off"),
    ];
    let mut row_el = row()
        .key("backdrop-capsule")
        .h(34.0)
        .padding(3.0)
        .gap(2.0)
        .radius(17.0)
        .fill(track);
    for (wb, label) in options {
        let active = s.window_backdrop == wb;
        row_el = row_el.child(smooth_interactive(
            row()
                .key(format!("backdrop-{label}"))
                .role("button")
                .label(format!("Window backdrop: {label}"))
                .focusable(true)
                .hit()
                .h(28.0)
                .px(8.0)
                .center()
                .radius(14.0)
                .fill(if active {
                    accent
                } else {
                    oklcha(0.5, 0.0, 0.0, 0.0)
                })
                .hover_fill(if active {
                    accent.brightness(1.08)
                } else {
                    subtle_hover_fill(dark)
                })
                .press_fill(if active {
                    accent.brightness(0.92)
                } else {
                    subtle_press_fill(dark)
                })
                .hover_group()
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    s.window_backdrop = wb;
                    s.session_dirty = true;
                    tx.set_window_backdrop(wb);
                })
                .child(
                    text(label)
                        .font(TextStyle::new(11.5, 600.0))
                        .color(fg)
                        .group_color(fg),
                ),
        ));
    }
    row_el
}

fn card_size_step_button(
    dark: bool,
    key: &str,
    symbol: &'static str,
    label: &'static str,
    delta: f32,
) -> El {
    let fg = if dark {
        oklch(0.96, 0.003, 265.0)
    } else {
        oklch(0.16, 0.005, 265.0)
    };
    smooth_interactive(
        row()
            .key(key.to_string())
            .no_window_drag()
            .role("button")
            .label(label)
            .focusable(true)
            .hit()
            .size(24.0, 24.0)
            .center()
            .fill(oklcha(0.5, 0.0, 0.0, 0.0))
            .hover_fill(subtle_hover_fill(dark))
            .press_fill(subtle_press_fill(dark))
            .on_press(move |s: &mut AppState, tx: &mut Tx| s.step_card_size(delta, tx))
            .child(text(symbol).font(TextStyle::new(13.0, 650.0)).color(fg)),
    )
}

fn card_size_value_control(s: &AppState, dark: bool) -> El {
    let fg = if dark {
        oklch(0.96, 0.003, 265.0)
    } else {
        oklch(0.16, 0.005, 265.0)
    };
    let transparent = oklcha(0.5, 0.0, 0.0, 0.0);
    let focus_fill = if dark {
        oklcha(0.8, 0.0, 0.0, 0.16)
    } else {
        oklcha(0.1, 0.0, 0.0, 0.10)
    };
    let input_bg = if s.card_size_edit.focused {
        focus_fill
    } else {
        transparent
    };
    let input_hover_bg = if s.card_size_edit.focused {
        focus_fill
    } else {
        subtle_hover_fill(dark)
    };
    let input = text_input(&s.card_size_edit, TextStyle::new(11.5, 600.0))
        .key("card-size-input")
        .label("Card size value")
        .single_line()
        .max_len(4)
        .w(44.0)
        .h(24.0)
        .px(4.0)
        .align(Align::Center)
        .align_y(Align::Center)
        .color(fg)
        .fill(input_bg)
        .hover_fill(input_hover_bg)
        .on_edit(|s: &mut AppState| &mut s.card_size_edit)
        .on_input_key(
            |_s: &mut AppState, ev: &KeyEvent, _tx: &mut Tx| match &ev.key {
                Key::Text(text) if !(ev.mods.cmd || ev.mods.ctrl || ev.mods.alt) => {
                    !text.chars().all(|ch| ch.is_ascii_digit())
                }
                _ => false,
            },
        )
        .on_input_paste(
            |s: &mut AppState, content: &rune::ClipboardContent, _tx: &mut Tx| {
                let digits: String = content
                    .text()
                    .chars()
                    .filter(|ch| ch.is_ascii_digit())
                    .collect();
                if !digits.is_empty() {
                    let current = s.card_size_edit.text.clone();
                    let (start, end) = s.card_size_edit.range();
                    let mut next = String::with_capacity(current.len() + digits.len());
                    next.push_str(&current[..start]);
                    next.push_str(&digits);
                    next.push_str(&current[end..]);
                    let next: String = next.chars().take(4).collect();
                    let caret = (start + digits.chars().count()).min(next.len());
                    s.card_size_edit.text = next;
                    s.card_size_edit.set_caret(caret);
                }
                true
            },
        )
        .on_submit(|s: &mut AppState, tx: &mut Tx| {
            s.commit_card_size_input(tx);
            tx.instant();
        })
        .on_focus_change(|s: &mut AppState, focused: bool, tx: &mut Tx| {
            if !focused {
                s.commit_card_size_input(tx);
                tx.instant();
            }
        });
    row()
        .key("card-size-value")
        .h(24.0)
        .items_center()
        .radius(6.0)
        .border(1.0, oklcha(0.5, 0.0, 0.0, 0.18))
        .clip_rounded(6.0)
        .child(card_size_step_button(
            dark,
            "card-size-minus",
            "-",
            "Decrease card size",
            -CARD_BUTTON_STEP,
        ))
        .child(input)
        .child(card_size_step_button(
            dark,
            "card-size-plus",
            "+",
            "Increase card size",
            CARD_BUTTON_STEP,
        ))
}

fn settings_panel(s: &AppState, dark: bool, accent: rune::Color) -> El {
    let fg = if dark {
        oklch(0.96, 0.003, 265.0)
    } else {
        oklch(0.16, 0.005, 265.0)
    };
    let panel_bg = menu_surface_bg(dark);
    let panel_border = menu_surface_border();
    let mut kit = rune_kit::Kit::neutral(dark);
    kit.c.bg_accent = accent;
    kit.c.text_accent = accent;
    kit.c.icon_accent = accent;
    kit.c.border_focus = accent;
    let slider = rune_kit::Slider::new("card-size", s.target_size)
        .range(CARD_MIN_SIZE..=CARD_MAX_SIZE)
        .step(CARD_SLIDER_STEP)
        .label("Card size")
        .hide_label()
        .value_text(format!("{:.0} px", s.target_size))
        .fill()
        .on_change(|s: &mut AppState, value: f32, _done: bool| {
            s.set_card_size(value);
        })
        .build(&kit)
        .w_full();
    let card_size_show_control = s.card_size_hover || s.card_size_edit.focused;
    let mut card_size_value_slot = row()
        .key("card-size-value-slot")
        .w(100.0)
        .h(24.0)
        .items_center()
        .justify_end();
    if card_size_show_control {
        card_size_value_slot = card_size_value_slot.child(card_size_value_control(s, dark));
    } else {
        card_size_value_slot = card_size_value_slot.child(
            text(format!("{:.0} px", s.target_size))
                .font(TextStyle::new(11.5, 600.0))
                .color(fg),
        );
    }
    card_size_value_slot =
        card_size_value_slot.on_hover_change(|s: &mut AppState, inside: bool, tx: &mut Tx| {
            if s.card_size_hover != inside {
                s.card_size_hover = inside;
                tx.instant();
            }
        });
    let card_size_header = row()
        .w_full()
        .items_center()
        .justify_between()
        .child(
            text("Card size")
                .font(TextStyle::new(11.5, 550.0))
                .color(fg),
        )
        .child(card_size_value_slot);
    let debug_switch = smooth_interactive(
        row()
            .key("debug-toggle")
            .role("switch")
            .label("Debug")
            .checked(s.show_debug)
            .focusable(true)
            .hit()
            .size(38.0, 22.0)
            .radius(11.0)
            .fill(if s.show_debug {
                accent
            } else if dark {
                oklcha(0.5, 0.0, 0.0, 0.28)
            } else {
                oklcha(0.3, 0.0, 0.0, 0.20)
            })
            .hover_fill(if s.show_debug {
                accent.brightness(1.08)
            } else if dark {
                oklcha(0.5, 0.0, 0.0, 0.40)
            } else {
                oklcha(0.3, 0.0, 0.0, 0.30)
            })
            .press_fill(if s.show_debug {
                accent.brightness(0.92)
            } else if dark {
                oklcha(0.5, 0.0, 0.0, 0.50)
            } else {
                oklcha(0.3, 0.0, 0.0, 0.38)
            })
            .on_press(|s: &mut AppState, _tx: &mut Tx| {
                s.toggle_debug();
            })
            .child(
                el().absolute(if s.show_debug { 18.0 } else { 2.0 }, 2.0)
                    .size(18.0, 18.0)
                    .radius(9.0)
                    .fill(oklch(1.0, 0.0, 0.0)),
            ),
    );
    let debug_row = row()
        .w_full()
        .center_y()
        .justify_between()
        .child(text("Debug").font(TextStyle::new(11.5, 550.0)).color(fg))
        .child(debug_switch);
    col()
        .key("settings-panel")
        .transition(Transition::offset(0.0, -6.0).combined(Transition::opacity()))
        .transition_motion(
            Curve::tween(0.16, Easing::EASE_OUT),
            Curve::tween(0.12, Easing::EASE_OUT),
        )
        .anchored_fit("view-button", Side::Bottom, Align::End, 8.0)
        .on_background_press(|_s: &mut AppState, _tx: &mut Tx| {})
        .w(292.0)
        .padding(14.0)
        .gap(10.0)
        .radius(14.0)
        .backdrop_blur(18.0)
        .fill(panel_bg)
        .border(1.0, panel_border)
        .shadow(12.0, 30.0, oklcha(0.0, 0.0, 0.0, 0.35))
        .child(
            text("View settings")
                .font(TextStyle::new(13.0, 650.0))
                .color(fg),
        )
        .child(
            col()
                .w_full()
                .gap(4.0)
                .child(card_size_header)
                .child(slider),
        )
        .child(text("Layout").font(TextStyle::new(11.5, 550.0)).color(fg))
        .child(capsule_toggle(s, dark, accent))
        .child(
            text("Orientation")
                .font(TextStyle::new(11.5, 550.0))
                .color(fg),
        )
        .child(orientation_toggle(s, dark, accent))
        .child(
            text("Size mode")
                .font(TextStyle::new(11.5, 550.0))
                .color(fg),
        )
        .child(fit_mode_toggle(s, dark, accent))
        .child(
            text("Window background")
                .font(TextStyle::new(11.5, 550.0))
                .color(fg),
        )
        .child(backdrop_toggle(s, dark, accent))
        .child(debug_row)
}

fn filter_kit(dark: bool, accent: rune::Color) -> rune_kit::Kit {
    let mut kit = rune_kit::Kit::neutral(dark);
    kit.c.bg_accent = accent;
    kit.c.text_accent = accent;
    kit.c.icon_accent = accent;
    kit.c.border_focus = accent;
    kit
}

fn filter_section_label(title: &str, fg: rune::Color) -> El {
    row()
        .w_full()
        .justify_center()
        .h(18.0)
        .child(
            text(title)
                .font(TextStyle::new(11.5, 650.0))
                .color(fg),
        )
}

fn filter_divider() -> El {
    el().w_full().h(1.0).fill(oklcha(0.5, 0.0, 0.0, 0.12))
}

fn filter_switch(
    key: String,
    label: String,
    checked: bool,
    dark: bool,
    accent: rune::Color,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    smooth_interactive(
        row()
            .key(key)
            .role("switch")
            .label(label)
            .checked(checked)
            .focusable(true)
            .hit()
            .w(36.0)
            .h(20.0)
            .radius(10.0)
            .fill(if checked {
                accent
            } else if dark {
                oklcha(0.5, 0.0, 0.0, 0.28)
            } else {
                oklcha(0.3, 0.0, 0.0, 0.20)
            })
            .hover_fill(if checked {
                accent.brightness(1.08)
            } else if dark {
                oklcha(0.5, 0.0, 0.0, 0.40)
            } else {
                oklcha(0.3, 0.0, 0.0, 0.30)
            })
            .press_fill(if checked {
                accent.brightness(0.92)
            } else if dark {
                oklcha(0.5, 0.0, 0.0, 0.50)
            } else {
                oklcha(0.3, 0.0, 0.0, 0.38)
            })
            .on_press(on_press)
            .child(
                el().absolute(if checked { 18.0 } else { 2.0 }, 2.0)
                    .size(16.0, 16.0)
                    .radius(8.0)
                    .fill(oklch(1.0, 0.0, 0.0)),
            ),
    )
}

fn filter_step_button(
    dark: bool,
    fg: rune::Color,
    field: FilterNumberField,
    symbol: &'static str,
    label: &'static str,
    delta: f32,
) -> El {
    smooth_interactive(
        row()
            .key(format!("filter-step-{:?}-{symbol}", field))
            .no_window_drag()
            .role("button")
            .label(label)
            .focusable(true)
            .hit()
            .size(22.0, 22.0)
            .center()
            .fill(oklcha(0.5, 0.0, 0.0, 0.0))
            .hover_fill(subtle_hover_fill(dark))
            .press_fill(subtle_press_fill(dark))
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                s.step_filter_number(field, delta, tx);
            })
            .child(text(symbol).font(TextStyle::new(13.0, 650.0)).color(fg)),
    )
}

fn filter_number_control(
    s: &AppState,
    dark: bool,
    fg: rune::Color,
    field: FilterNumberField,
    value_label: &'static str,
) -> El {
    let edit = &s.filter_edits[field as usize];
    let input = text_input(edit, TextStyle::new(11.0, 600.0))
        .key(format!("filter-number-{:?}", field))
        .label(value_label)
        .single_line()
        .max_len(6)
        .w(38.0)
        .h(22.0)
        .px(2.0)
        .align(Align::Center)
        .align_y(Align::Center)
        .color(fg)
        .fill(oklcha(0.5, 0.0, 0.0, 0.0))
        .on_edit(move |s: &mut AppState| s.filter_edit_mut(field))
        .on_input_key(|_s: &mut AppState, ev: &KeyEvent, _tx: &mut Tx| match &ev.key {
            Key::Text(text) if !(ev.mods.cmd || ev.mods.ctrl || ev.mods.alt) => !text
                .chars()
                .all(|ch| ch.is_ascii_digit() || ch == '.' || ch == '∞'),
            _ => false,
        })
        .on_submit(move |s: &mut AppState, tx: &mut Tx| s.commit_filter_edit(field, tx))
        .on_focus_change(move |s: &mut AppState, focused: bool, tx: &mut Tx| {
            if !focused {
                s.commit_filter_edit(field, tx);
            }
        });
    row()
        .h(24.0)
        .items_center()
        .gap(4.0)
        .child(
            row()
                .key(format!("filter-number-box-{:?}", field))
                .h(24.0)
                .items_center()
                .radius(6.0)
                .border(1.0, oklcha(0.5, 0.0, 0.0, 0.18))
                .clip_rounded(6.0)
                .child(filter_step_button(
                    dark,
                    fg,
                    field,
                    "-",
                    "Decrease value",
                    -1.0,
                ))
                .child(input)
                .child(filter_step_button(
                    dark,
                    fg,
                    field,
                    "+",
                    "Increase value",
                    1.0,
                )),
        )
}

fn filter_range_value_slot(
    s: &AppState,
    dark: bool,
    fg: rune::Color,
    muted: rune::Color,
    field: FilterNumberField,
    value_text: String,
    is_low: bool,
) -> El {
    let focused = s.filter_edits[field as usize].focused;
    let show_input = s.filter_hover_number == Some(field) || focused;
    let mut slot = row()
        .key(format!("filter-value-slot-{:?}", field))
        .w(128.0)
        .h(26.0)
        .items_center();
    slot = if is_low {
        slot.justify_start()
    } else {
        slot.justify_end()
    };
    if show_input {
        slot = slot.child(filter_number_control(
            s,
            dark,
            fg,
            field,
            if is_low {
                "Minimum value"
            } else {
                "Maximum value"
            },
        ));
    } else {
        slot = slot.child(
            text(value_text)
                .font(TextStyle::new(if is_low { 10.5 } else { 11.0 }, if is_low { 500.0 } else { 600.0 }))
                .color(if is_low { muted } else { fg }),
        );
    }
    slot.on_hover_change(move |s: &mut AppState, inside: bool, tx: &mut Tx| {
        let changed = if inside {
            if s.filter_hover_number != Some(field) {
                s.filter_hover_number = Some(field);
                true
            } else {
                false
            }
        } else if s.filter_hover_number == Some(field) {
            s.filter_hover_number = None;
            true
        } else {
            false
        };
        if changed {
            tx.instant();
        }
    })
}

fn filter_range_slider(
    s: &AppState,
    dark: bool,
    accent: rune::Color,
    fg: rune::Color,
    muted: rune::Color,
    key: &'static str,
    low_label_text: &'static str,
    high_label_text: &'static str,
    low: f32,
    high: f32,
    max: f32,
    log_min: f32,
    curve: f32,
    number_fields: Option<(FilterNumberField, FilterNumberField)>,
) -> El {
    let low_pos = log_position(low, max, log_min, curve);
    let high_pos = log_position(high, max, log_min, curve);
    let kit = filter_kit(dark, accent);
    let low_text = if key.contains("ratio") {
        format_ratio_label(low)
    } else if key.contains("size") {
        format_size_label(low)
    } else if key.contains("megapixels") {
        format_megapixels_label(low)
    } else {
        format_pixels_label(low)
    };
    let high_text = if high >= max - 0.0001 {
        "∞".to_string()
    } else if key.contains("ratio") {
        format_ratio_label(high)
    } else if key.contains("size") {
        format_size_label(high)
    } else if key.contains("megapixels") {
        format_megapixels_label(high)
    } else {
        format_pixels_label(high)
    };
    let slider = rune_kit::RangeSlider::new(key, low_pos, high_pos)
        .range(0.0..=1000.0)
        .step(1.0)
        .min_gap(0.0)
        .hide_label()
        .label(key)
        .low_label(low_label_text)
        .high_label(high_label_text)
        .low_value_text(low_text.clone())
        .high_value_text(high_text.clone())
        .fill()
        .control_size(rune_kit::ControlSize::Small)
        .on_change_tx(move |s: &mut AppState, handle, position, done, tx| {
            let is_low = matches!(handle, rune_kit::RangeHandle::Low);
            match key {
                "filter-size-slider" => s.set_filter_size(
                    is_low,
                    log_value(position, is_low, SIZE_MAX_MB, 1.0, 1.0),
                ),
                "filter-megapixels-slider" => s.set_filter_megapixels(
                    is_low,
                    log_value(position, is_low, MEGAPIXELS_MAX, 0.01, 1.2),
                ),
                "filter-width-slider" => s.set_filter_axis(
                    FilterAxis::Width,
                    is_low,
                    log_value(position, is_low, PIXELS_MAX, 1.0, 1.0),
                ),
                "filter-height-slider" => s.set_filter_axis(
                    FilterAxis::Height,
                    is_low,
                    log_value(position, is_low, PIXELS_MAX, 1.0, 1.0),
                ),
                "filter-longside-slider" => s.set_filter_axis(
                    FilterAxis::LongSide,
                    is_low,
                    log_value(position, is_low, PIXELS_MAX, 1.0, 1.0),
                ),
                "filter-shortside-slider" => s.set_filter_axis(
                    FilterAxis::ShortSide,
                    is_low,
                    log_value(position, is_low, PIXELS_MAX, 1.0, 1.0),
                ),
                "filter-ratio-slider" => s.set_filter_ratio(
                    is_low,
                    log_value(position, is_low, RATIO_MAX, 0.01, 1.0),
                ),
                _ => {}
            }
            if done {
                s.apply_filter_change(tx);
            } else {
                s.sync_filter_edits();
                tx.instant();
            }
        })
        .build(&kit);
    let low_slot = if let Some((low_field, _)) = number_fields {
        filter_range_value_slot(s, dark, fg, muted, low_field, low_text, true)
    } else {
        row()
            .h(26.0)
            .items_center()
            .justify_start()
            .child(
                text(low_text)
                    .font(TextStyle::new(10.0, 500.0))
                    .color(muted),
            )
    };
    let high_slot = if let Some((_, high_field)) = number_fields {
        filter_range_value_slot(s, dark, fg, muted, high_field, high_text, false)
    } else {
        row()
            .h(26.0)
            .items_center()
            .justify_end()
            .child(
                text(high_text)
                    .font(TextStyle::new(10.5, 550.0))
                    .color(fg),
            )
    };
    col()
        .w_full()
        .gap(1.0)
        .child(slider)
        .child(
            row()
                .w_full()
                .justify_between()
                .child(low_slot)
                .child(high_slot),
        )
}

fn filter_proportion_slider(
    s: &AppState,
    dark: bool,
    accent: rune::Color,
    fg: rune::Color,
    muted: rune::Color,
    numerator: bool,
) -> El {
    let (low, high) = if numerator {
        s.filters.proportion_width_range()
    } else {
        s.filters.proportion_height_range()
    };
    let slider_key = if numerator {
        "filter-proportion-numerator"
    } else {
        "filter-proportion-denominator"
    };
    let kit = filter_kit(dark, accent);
    let slider = rune_kit::RangeSlider::new(slider_key, low, high)
        .range(PROPORTION_MIN..=PROPORTION_MAX)
        .step(PROPORTION_STEP)
        .min_gap(0.0)
        .hide_label()
        .label(if numerator {
            "Proportion numerator"
        } else {
            "Proportion denominator"
        })
        .low_label(if numerator {
            "Minimum numerator"
        } else {
            "Minimum denominator"
        })
        .high_label(if numerator {
            "Maximum numerator"
        } else {
            "Maximum denominator"
        })
        .low_value_text(format_proportion(low))
        .high_value_text(format_proportion(high))
        .fill()
        .control_size(rune_kit::ControlSize::Small)
        .on_change_tx(move |s: &mut AppState, handle, value, done, tx| {
            let value = snap_proportion(value);
            let is_low = matches!(handle, rune_kit::RangeHandle::Low);
            if numerator {
                if is_low {
                    let high = s.filters.proportion_width_range().1;
                    s.filters.proportion_width = value.min(high);
                    s.filters.proportion_width_high = Some(high);
                } else {
                    let low = s.filters.proportion_width_range().0;
                    s.filters.proportion_width = low;
                    s.filters.proportion_width_high = Some(value.max(low));
                }
                collapse_proportion(
                    &mut s.filters.proportion_height,
                    &mut s.filters.proportion_height_high,
                );
            } else {
                if is_low {
                    let high = s.filters.proportion_height_range().1;
                    s.filters.proportion_height = value.min(high);
                    s.filters.proportion_height_high = Some(high);
                } else {
                    let low = s.filters.proportion_height_range().0;
                    s.filters.proportion_height = low;
                    s.filters.proportion_height_high = Some(value.max(low));
                }
                collapse_proportion(
                    &mut s.filters.proportion_width,
                    &mut s.filters.proportion_width_high,
                );
            }
            if done {
                s.apply_filter_change(tx);
            } else {
                s.sync_filter_edits();
                tx.instant();
            }
        })
        .build(&kit);
    let low_field = if numerator {
        FilterNumberField::ProportionWidthMin
    } else {
        FilterNumberField::ProportionHeightMin
    };
    let high_field = if numerator {
        FilterNumberField::ProportionWidthMax
    } else {
        FilterNumberField::ProportionHeightMax
    };
    col()
        .w_full()
        .gap(1.0)
        .child(
            row().w_full().px(2.0).child(
                text(if numerator { "Numerator" } else { "Denominator" })
                    .font(TextStyle::new(10.0, 500.0))
                    .color(muted),
            ),
        )
        .child(slider)
        .child(
            row()
                .w_full()
                .justify_between()
                .child(filter_range_value_slot(
                    s,
                    dark,
                    fg,
                    muted,
                    low_field,
                    format_proportion(low),
                    true,
                ))
                .child(filter_range_value_slot(
                    s,
                    dark,
                    fg,
                    muted,
                    high_field,
                    format_proportion(high),
                    false,
                )),
        )
}

fn filter_rating_policy_button(
    dark: bool,
    accent: rune::Color,
    fg: rune::Color,
    muted: rune::Color,
    key: String,
    label: &'static str,
    aria_label: &'static str,
    selected: bool,
    accent_selected: bool,
) -> El {
    let gray_fill = if dark {
        oklcha(0.8, 0.0, 0.0, 0.22)
    } else {
        oklcha(0.3, 0.0, 0.0, 0.16)
    };
    let gray_hover = if dark {
        oklcha(0.8, 0.0, 0.0, 0.30)
    } else {
        oklcha(0.3, 0.0, 0.0, 0.24)
    };
    let gray_press = if dark {
        oklcha(0.8, 0.0, 0.0, 0.36)
    } else {
        oklcha(0.3, 0.0, 0.0, 0.30)
    };
    let fill = if selected {
        if accent_selected {
            accent
        } else {
            gray_fill
        }
    } else {
        oklcha(0.5, 0.0, 0.0, 0.0)
    };
    let hover_fill = if selected {
        if accent_selected {
            accent.brightness(1.08)
        } else {
            gray_hover
        }
    } else {
        subtle_hover_fill(dark)
    };
    let press_fill = if selected {
        if accent_selected {
            accent.brightness(0.92)
        } else {
            gray_press
        }
    } else {
        subtle_press_fill(dark)
    };
    smooth_interactive(
        row()
            .key(key)
            .role("radio")
            .label(aria_label)
            .checked(selected)
            .focusable(true)
            .hit()
            .h(22.0)
            .px(6.0)
            .center()
            .radius(6.0)
            .fill(fill)
            .hover_fill(hover_fill)
            .press_fill(press_fill)
            .child(
                text(label)
                    .font(TextStyle::new(10.0, 600.0))
                    .color(if selected {
                        if accent_selected {
                            oklch(0.98, 0.0, 0.0)
                        } else {
                            fg
                        }
                    } else {
                        muted
                    }),
            ),
    )
}

fn filter_rating_row(
    _s: &AppState,
    dark: bool,
    accent: rune::Color,
    fg: rune::Color,
    muted: rune::Color,
    code: &str,
    display: &str,
    current: RatingPolicy,
    effective: RatingPolicy,
) -> El {
    let track = if dark {
        oklcha(0.04, 0.0, 0.0, 0.45)
    } else {
        oklcha(0.1, 0.0, 0.0, 0.08)
    };
    let code_owned = code.to_string();
    let mut segment = row()
        .key(format!("filter-rating-{code}"))
        .h(24.0)
        .padding(2.0)
        .gap(1.0)
        .radius(7.0)
        .fill(track);
    let mut options = Vec::with_capacity(4);
    if current != RatingPolicy::Default {
        options.push((RatingPolicy::Default, "Default", "Default age-rating policy"));
    }
    options.extend([
        (RatingPolicy::Show, "Show", "Show media"),
        (RatingPolicy::Blur, "Blur", "Blur media until held"),
        (RatingPolicy::Hide, "Hide", "Hide media from server requests"),
    ]);
    for (policy, label, aria) in options {
        let selected = if current == RatingPolicy::Default {
            policy != RatingPolicy::Default && policy == effective
        } else {
            policy == current
        };
        let accent_selected = selected && current != RatingPolicy::Default;
        let mut button = filter_rating_policy_button(
            dark,
            accent,
            fg,
            muted,
            format!("filter-rating-{code}-{:?}", policy),
            label,
            aria,
            selected,
            accent_selected,
        );
        if code_owned.is_empty() {
            button = button.on_press(move |s: &mut AppState, tx: &mut Tx| {
                s.set_unrated_policy(policy, tx);
            });
        } else {
            let code_click = code_owned.clone();
            button = button.on_press(move |s: &mut AppState, tx: &mut Tx| {
                s.set_rating_policy(&code_click, policy, tx);
            });
        }
        segment = segment.child(button);
    }
    row()
        .w_full()
        .h(28.0)
        .items_center()
        .justify_between()
        .child(text(display).font(TextStyle::new(11.0, 600.0)).color(fg))
        .child(segment)
}

fn filter_choice_trigger(
    _s: &AppState,
    dark: bool,
    _fg: rune::Color,
    muted: rune::Color,
    key: &'static str,
    label: &'static str,
    open: bool,
    child: El,
) -> El {
    smooth_interactive(
        row()
            .key(key)
            .no_window_drag()
            .role("button")
            .label(label)
            .focusable(true)
            .hit()
            .w_full()
            .h(32.0)
            .px(9.0)
            .items_center()
            .justify_between()
            .radius(8.0)
            .fill(if open {
                subtle_hover_fill(dark)
            } else if dark {
                oklcha(0.5, 0.0, 0.0, 0.14)
            } else {
                oklcha(0.3, 0.0, 0.0, 0.08)
            })
            .hover_fill(subtle_hover_fill(dark))
            .press_fill(subtle_press_fill(dark))
            .border(1.0, oklcha(0.5, 0.0, 0.0, 0.16))
            .child(child)
            .child(
                text(if open { "▴" } else { "▾" })
                    .font(TextStyle::new(11.0, 600.0))
                    .color(muted),
            ),
    )
}

fn filter_resolution_option_content(
    preset: &'static filters::ResolutionPreset,
    fg: rune::Color,
    muted: rune::Color,
) -> El {
    let mut main = row().items_center().gap(5.0).min_w(0.0);
    let name_max_w = if preset.width > 0 && preset.height > 0 {
        130.0
    } else {
        230.0
    };
    main = main.child(
        text(preset.name)
            .max_w(name_max_w)
            .truncate()
            .font(TextStyle::new(11.0, 550.0))
            .color(fg),
    );
    if let Some(badge) = preset.badge {
        main = main.child(
            row()
                .px(5.0)
                .h(16.0)
                .items_center()
                .radius(5.0)
                .fill(oklcha(0.5, 0.0, 0.0, 0.16))
                .child(
                    text(badge)
                        .font(TextStyle::new(9.5, 600.0))
                        .color(muted),
                ),
        );
    }
    let mut content = row()
        .w_full()
        .items_center()
        .justify_between()
        .gap(6.0)
        .child(main);
    if preset.width > 0 && preset.height > 0 {
        content = content.child(
            text(format!("{} x {}", preset.width, preset.height))
                .font(TextStyle::new(10.0, 500.0))
                .color(muted),
        );
    }
    content
}

fn filter_ratio_badge(badge: &filters::RatioBadge, fg: rune::Color, muted: rune::Color) -> El {
    let mut mark = row().items_center().gap(2.0);
    if let Some(prefix) = badge.prefix {
        mark = mark.child(
            text(prefix)
                .font(TextStyle::new(10.5, 600.0))
                .color(muted),
        );
    }
    mark = mark.child(
        row()
            .gap(1.0)
            .px(4.0)
            .h(18.0)
            .items_center()
            .radius(6.0)
            .fill(oklcha(0.5, 0.0, 0.0, 0.12))
            .child(
                text(badge.numerator)
                    .font(TextStyle::new(10.5, 600.0))
                    .color(fg),
            )
            .child(
                text(":")
                    .font(TextStyle::new(10.5, 500.0))
                    .color(muted),
            )
            .child(
                text(badge.denominator)
                    .font(TextStyle::new(10.5, 600.0))
                    .color(fg),
            ),
    );
    if let Some(suffix) = badge.suffix {
        mark = mark.child(
            text(suffix)
                .font(TextStyle::new(10.5, 600.0))
                .color(muted),
        );
    }
    mark
}

fn filter_exclusion_capsule(
    exclusion: &filters::AlbumExclusion,
    dark: bool,
    accent: rune::Color,
    fg: rune::Color,
) -> El {
    let enabled = exclusion.enabled;
    let key = exclusion.key.clone();
    let label = if exclusion.label.trim().is_empty() {
        exclusion.key.clone()
    } else {
        exclusion.label.clone()
    };
    let label_clone = label.clone();
    let mut capsule = smooth_interactive(
        row()
            .key(format!("filter-exclusion-{}", exclusion.key))
            .role("button")
            .label(if enabled {
                format!("Exclude album {label}: currently excluded, click to skip")
            } else {
                format!("Skip album {label}: currently skipped, click to exclude")
            })
            .focusable(true)
            .hit()
            .h(24.0)
            .px(8.0)
            .center()
            .radius(6.0)
            .fill(if enabled {
                accent
            } else {
                oklcha(0.5, 0.0, 0.0, 0.0)
            })
            .hover_fill(if enabled {
                accent.brightness(1.08)
            } else {
                subtle_hover_fill(dark)
            })
            .press_fill(if enabled {
                accent.brightness(0.92)
            } else {
                subtle_press_fill(dark)
            })
            .border(
                1.0,
                if enabled {
                    accent
                } else {
                    oklcha(0.5, 0.0, 0.0, 0.22)
                },
            )
            .hover_group_pointer()
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                s.toggle_filter_album_exclusion(&key, tx);
            })
            .child(
                text(label_clone)
                    .font(TextStyle::new(10.5, if enabled { 650.0 } else { 550.0 }))
                    .color(if enabled {
                        oklch(0.98, 0.0, 0.0)
                    } else {
                        fg
                    }),
            ),
    );
    if !enabled {
        let remove_key = exclusion.key.clone();
        capsule = capsule.child(
            smooth_interactive(
                row()
                    .key(format!("filter-exclusion-remove-{}", exclusion.key))
                    .role("button")
                    .label(format!("Remove {label} from exclusion history"))
                    .focusable(true)
                    .hit()
                    .pin(None, Some(3.0), Some(1.0), None)
                    .size(18.0, 18.0)
                    .center()
                    .radius(6.0)
                    .backdrop_blur(10.0)
                    .fill(if dark {
                        oklcha(0.8, 0.0, 0.0, 0.20)
                    } else {
                        oklcha(0.1, 0.0, 0.0, 0.14)
                    })
                    .hover_fill(if dark {
                        oklcha(0.8, 0.0, 0.0, 0.32)
                    } else {
                        oklcha(0.1, 0.0, 0.0, 0.24)
                    })
                    .press_fill(if dark {
                        oklcha(0.8, 0.0, 0.0, 0.42)
                    } else {
                        oklcha(0.1, 0.0, 0.0, 0.34)
                    })
                    .border(
                        1.0,
                        if dark {
                            oklcha(0.8, 0.0, 0.0, 0.18)
                        } else {
                            oklcha(0.1, 0.0, 0.0, 0.12)
                        },
                    )
                    .group_opacity(0.0, 1.0)
                    .group_motion(
                        Curve::tween(UI_MOTION_SECS, Easing::EASE_OUT),
                        Curve::tween(UI_MOTION_SECS, Easing::EASE_OUT),
                    )
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        s.remove_filter_album_exclusion(&remove_key, tx)
                    })
                    .child(
                        rune::icon(&rune_kit::glyphs::CLOSE, 11.0)
                            .color(fg)
                            .a11y_hidden(),
                    ),
            ),
        );
    }
    capsule
}

fn filter_panel(s: &AppState, dark: bool, accent: rune::Color) -> El {

    let fg = if dark {
        oklch(0.96, 0.003, 265.0)
    } else {
        oklch(0.16, 0.005, 265.0)
    };
    let muted = if dark {
        oklch(0.72, 0.008, 265.0)
    } else {
        oklch(0.44, 0.008, 265.0)
    };
    let red = if dark {
        oklch(0.70, 0.19, 25.0)
    } else {
        oklch(0.52, 0.19, 25.0)
    };
    let panel_bg = menu_surface_bg(dark);
    let panel_border = menu_surface_border();
    let transparent = oklcha(0.5, 0.0, 0.0, 0.0);
    let control_width = 280.0;
    let mut content = col().w(control_width).gap(10.0);
    let reset_enabled = s.filters.active_count() > 0 || s.show_hidden;
    let reset_button = smooth_interactive(
        row()
            .key("filter-reset")
            .role("button")
            .label("Reset filters")
            .focusable(reset_enabled)
            .disabled(!reset_enabled)
            .hit()
            .h(24.0)
            .px(9.0)
            .center()
            .radius(6.0)
            .fill(if dark {
                oklcha(0.5, 0.0, 0.0, 0.15)
            } else {
                oklcha(0.3, 0.0, 0.0, 0.09)
            })
            .hover_fill(if reset_enabled {
                subtle_hover_fill(dark)
            } else {
                oklcha(0.5, 0.0, 0.0, 0.0)
            })
            .press_fill(if reset_enabled {
                subtle_press_fill(dark)
            } else {
                oklcha(0.5, 0.0, 0.0, 0.0)
            })
            .on_press(|s: &mut AppState, tx: &mut Tx| {
                if s.filters.active_count() > 0 || s.show_hidden {
                    s.reset_filters(tx);
                }
            })
            .child(
                text("Reset")
                    .font(TextStyle::new(11.0, 600.0))
                    .color(if reset_enabled { fg } else { muted }),
            ),
    );
    content = content.child(
        row()
            .w_full()
            .items_center()
            .justify_between()
            .gap(8.0)
            .child(
                text("Filters")
                    .font(TextStyle::new(13.0, 650.0))
                    .color(fg),
            )
            .child(reset_button),
    );

    // 1. Media type
    content = content.child(filter_section_label("Type", fg));
    let mut type_row = row().w_full().gap(2.0);
    for (code, label) in filters::MEDIA_TYPES {
        let selected = s.filters.type_selected(code);
        let code_owned = code.to_string();
        type_row = type_row.child(smooth_interactive(
            row()
                .key(format!("filter-type-{code}"))
                .role("checkbox")
                .label(*label)
                .checked(selected)
                .focusable(true)
                .hit()
                .grow(1.0)
                .min_w(0.0)
                .h(28.0)
                .px(1.0)
                .center()
                .radius(8.0)
                .fill(if selected {
                    accent
                } else if dark {
                    oklcha(0.5, 0.0, 0.0, 0.15)
                } else {
                    oklcha(0.3, 0.0, 0.0, 0.09)
                })
                .hover_fill(if selected {
                    accent.brightness(1.08)
                } else {
                    subtle_hover_fill(dark)
                })
                .press_fill(if selected {
                    accent.brightness(0.92)
                } else {
                    subtle_press_fill(dark)
                })
                .border(
                    1.0,
                    if selected {
                        accent
                    } else {
                        oklcha(0.5, 0.0, 0.0, 0.16)
                    },
                )
                .on_press({
                    let code_owned = code_owned.clone();
                    move |s: &mut AppState, tx: &mut Tx| s.toggle_filter_type(&code_owned, tx)
                })
                .on_secondary_press(move |s: &mut AppState, _press, tx: &mut Tx| {
                    s.context_filter_type(&code_owned, tx)
                })
                .child(
                    text(*label)
                        .font(TextStyle::new(9.5, 600.0))
                        .color(if selected {
                            oklch(0.98, 0.0, 0.0)
                        } else {
                            fg
                        }),
                ),
        ));
    }
    content = content.child(type_row);
    content = content.child(
        row()
            .w_full()
            .h(24.0)
            .items_center()
            .justify_between()
            .child(
                text("Show hidden")
                    .font(TextStyle::new(11.0, 550.0))
                    .color(fg),
            )
            .child(filter_switch(
                "hidden-toggle".to_string(),
                "Show hidden media".to_string(),
                s.show_hidden,
                dark,
                accent,
                |s: &mut AppState, tx: &mut Tx| s.toggle_show_hidden(tx),
            )),
    );

    // Excluded albums
    content = content.child(filter_section_label("Exclude albums", fg));
    let album_input = text_input(&s.filter_album_input, TextStyle::new(11.0, 500.0))
        .key("filter-album-input")
        .label("Exclude album by alias, hash, name or title")
        .single_line()
        .max_len(128)
        .w_full()
        .h(30.0)
        .px(8.0)
        .align_y(Align::Center)
        .radius(8.0)
        .color(fg)
        .caret(accent, accent.brightness(1.4))
        .placeholder("Alias, hash, name or title", muted)
        .fill(transparent)
        .hover_fill(subtle_hover_fill(dark))
        .border(1.0, oklcha(0.5, 0.0, 0.0, 0.20))
        .hover_border(accent)
        .on_edit(|s: &mut AppState| &mut s.filter_album_input)
        .on_input_change(|s: &mut AppState, tx: &mut Tx| {
            if s.filter_album_error.take().is_some() {
                tx.instant();
            }
        })
        .on_submit(|s: &mut AppState, tx: &mut Tx| s.submit_filter_album_input(tx));
    content = content.child(album_input);
    if let Some(err) = &s.filter_album_error {
        content = content.child(
            text(err.clone())
                .max_w(control_width)
                .wrap()
                .font(TextStyle::new(10.5, 500.0))
                .color(red),
        );
    }
    if !s.nested && s.filters.exclude_param().is_some() {
        content = content.child(
            text("Excluded albums apply when Nested media is enabled.")
                .font(TextStyle::new(9.5, 500.0))
                .color(muted),
        );
    }
    if !s.filters.album_exclusions.is_empty() {
        let mut capsules = row().w_full().gap(4.0).flex_wrap();
        for exclusion in &s.filters.album_exclusions {
            capsules = capsules.child(filter_exclusion_capsule(
                exclusion, dark, accent, fg,
            ));
        }
        content = content.child(capsules);
    }

    // 2. Age ratings
    content = content.child(filter_section_label("Age ratings", fg));
    let mut ratings_col = col().w_full().gap(2.0);
    if s.ratings.is_empty() {
        ratings_col = ratings_col.child(
            row().w_full().justify_center().h(24.0).child(
                text(if s.ratings_loaded {
                    "No age ratings configured"
                } else {
                    "Loading age ratings..."
                })
                .font(TextStyle::new(10.5, 500.0))
                .color(muted),
            ),
        );
    } else {
        for rating in &s.ratings {
            let policy = s
                .filters
                .ratings
                .get(&rating.code)
                .copied()
                .unwrap_or_default();
            let effective = policy.resolve(Some(&rating.preset));
            ratings_col = ratings_col.child(filter_rating_row(
                s,
                dark,
                accent,
                fg,
                muted,
                &rating.code,
                &rating.code,
                policy,
                effective,
            ));
        }
    }
    let unrated_policy = s.filters.unrated_rating;
    ratings_col = ratings_col.child(filter_rating_row(
        s,
        dark,
        accent,
        fg,
        muted,
        "",
        "Unrated",
        unrated_policy,
        unrated_policy.resolve(None),
    ));
    content = content.child(ratings_col);

    // 3. File size
    content = content.child(filter_section_label("File size", fg));
    content = content.child(filter_range_slider(
        s,
        dark,
        accent,
        fg,
        muted,
        "filter-size-slider",
        "Minimum file size",
        "Maximum file size",
        s.filters.size_min_mb,
        s.filters.size_max_mb,
        SIZE_MAX_MB,
        1.0,
        1.0,
        Some((FilterNumberField::SizeMin, FilterNumberField::SizeMax)),
    ));

    // 4. Megapixels
    content = content.child(filter_section_label("Megapixels", fg));
    content = content.child(filter_range_slider(
        s,
        dark,
        accent,
        fg,
        muted,
        "filter-megapixels-slider",
        "Minimum megapixels",
        "Maximum megapixels",
        s.filters.megapixels_min,
        s.filters.megapixels_max,
        MEGAPIXELS_MAX,
        0.01,
        1.2,
        Some((FilterNumberField::MpMin, FilterNumberField::MpMax)),
    ));

    // 5. Resolution
    content = content.child(filter_section_label("Resolution", fg));
    let selected_resolution =
        resolution_preset(&s.filters.resolution_preset).unwrap_or(&RESOLUTION_PRESETS[0]);
    let resolution_trigger_child =
        filter_resolution_option_content(selected_resolution, fg, muted);
    content = content.child(
        filter_choice_trigger(
            s,
            dark,
            fg,
            muted,
            "filter-resolution-select",
            "Resolution preset",
            s.filter_resolution_open,
            resolution_trigger_child,
        )
        .on_press(|s: &mut AppState, tx: &mut Tx| {
            s.filter_resolution_open = !s.filter_resolution_open;
            if s.filter_resolution_open {
                s.filter_ratio_open = false;
            }
            tx.animated();
        }),
    );
    let fixed_resolution = selected_resolution.width > 0 && selected_resolution.height > 0;
    if fixed_resolution {
        let mut orientation_row = row().w_full().gap(4.0);
        for (value, label) in [("sides", "Any"), ("wide", "Wide"), ("tall", "Tall")] {
            let selected = s.filters.resolution_orientation == value;
            orientation_row = orientation_row.child(smooth_interactive(
                row()
                    .key(format!("filter-resolution-orientation-{value}"))
                    .role("radio")
                    .label(format!("Resolution orientation: {label}"))
                    .checked(selected)
                    .focusable(true)
                    .hit()
                    .grow(1.0)
                    .h(26.0)
                    .center()
                    .radius(7.0)
                    .fill(if selected {
                        accent
                    } else if dark {
                        oklcha(0.5, 0.0, 0.0, 0.14)
                    } else {
                        oklcha(0.3, 0.0, 0.0, 0.08)
                    })
                    .hover_fill(if selected {
                        accent.brightness(1.08)
                    } else {
                        subtle_hover_fill(dark)
                    })
                    .press_fill(if selected {
                        accent.brightness(0.92)
                    } else {
                        subtle_press_fill(dark)
                    })
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        s.set_resolution_orientation(value, tx);
                    })
                    .child(
                        text(label)
                            .font(TextStyle::new(10.5, 600.0))
                            .color(if selected {
                                oklch(0.98, 0.0, 0.0)
                            } else {
                                fg
                            }),
                    ),
            ));
        }
        content = content.child(orientation_row);
    }
    if s.filters.resolution_preset == "custom-sides" {
        content = content.child(
            text("Width")
                .font(TextStyle::new(10.0, 500.0))
                .color(muted),
        );
        content = content.child(filter_range_slider(
            s,
            dark,
            accent,
            fg,
            muted,
            "filter-width-slider",
            "Minimum width",
            "Maximum width",
            s.filters.width_min,
            s.filters.width_max,
            PIXELS_MAX,
            1.0,
            1.0,
        Some((FilterNumberField::WidthMin, FilterNumberField::WidthMax)),
        ));
        content = content.child(
            text("Height")
                .font(TextStyle::new(10.0, 500.0))
                .color(muted),
        );
        content = content.child(filter_range_slider(
            s,
            dark,
            accent,
            fg,
            muted,
            "filter-height-slider",
            "Minimum height",
            "Maximum height",
            s.filters.height_min,
            s.filters.height_max,
            PIXELS_MAX,
            1.0,
            1.0,
        Some((FilterNumberField::HeightMin, FilterNumberField::HeightMax)),
        ));
    } else if s.filters.resolution_preset == "custom-axes" {
        content = content.child(
            text("Long side")
                .font(TextStyle::new(10.0, 500.0))
                .color(muted),
        );
        content = content.child(filter_range_slider(
            s,
            dark,
            accent,
            fg,
            muted,
            "filter-longside-slider",
            "Minimum long side",
            "Maximum long side",
            s.filters.resolution_min,
            s.filters.resolution_max,
            PIXELS_MAX,
            1.0,
            1.0,
        Some((FilterNumberField::LongSideMin, FilterNumberField::LongSideMax)),
        ));
        content = content.child(
            text("Short side")
                .font(TextStyle::new(10.0, 500.0))
                .color(muted),
        );
        content = content.child(filter_range_slider(
            s,
            dark,
            accent,
            fg,
            muted,
            "filter-shortside-slider",
            "Minimum short side",
            "Maximum short side",
            s.filters.short_side_min,
            s.filters.short_side_max,
            PIXELS_MAX,
            1.0,
            1.0,
        Some((FilterNumberField::ShortSideMin, FilterNumberField::ShortSideMax)),
        ));
    }

    // 6. Ratio
    content = content.child(filter_section_label("Ratio", fg));
    let selected_ratio = ratio_preset(&s.filters.ratio_preset).unwrap_or(&RATIO_PRESETS[0]);
    let mut ratio_trigger_content = row().items_center().gap(6.0).child(
        text(selected_ratio.name)
            .max_w(160.0)
            .truncate()
            .font(TextStyle::new(11.0, 550.0))
            .color(fg),
    );
    if let Some(badge) = selected_ratio.badge.as_ref() {
        ratio_trigger_content = ratio_trigger_content.child(filter_ratio_badge(badge, fg, muted));
    }
    content = content.child(
        filter_choice_trigger(
            s,
            dark,
            fg,
            muted,
            "filter-ratio-select",
            "Ratio preset",
            s.filter_ratio_open,
            ratio_trigger_content,
        )
        .on_press(|s: &mut AppState, tx: &mut Tx| {
            s.filter_ratio_open = !s.filter_ratio_open;
            if s.filter_ratio_open {
                s.filter_resolution_open = false;
            }
            tx.animated();
        }),
    );
    if s.filters.ratio_preset == "custom" {
        content = content.child(filter_range_slider(
            s,
            dark,
            accent,
            fg,
            muted,
            "filter-ratio-slider",
            "Minimum ratio",
            "Maximum ratio",
            s.filters.ratio_min,
            s.filters.ratio_max,
            RATIO_MAX,
            0.01,
            1.0,
        Some((FilterNumberField::RatioMin, FilterNumberField::RatioMax)),
        ));
    } else if s.filters.ratio_preset == "proportions" {
        content = content.child(filter_proportion_slider(
            s, dark, accent, fg, muted, true,
        ));
        content = content.child(filter_proportion_slider(
            s, dark, accent, fg, muted, false,
        ));
    }

    let max_height = (s.viewport_h.get() - 20.0).max(220.0);
    let mut panel = col()
        .key("filter-panel")
        .transition(Transition::offset(0.0, -6.0).combined(Transition::opacity()))
        .transition_motion(
            Curve::tween(0.16, Easing::EASE_OUT),
            Curve::tween(0.12, Easing::EASE_OUT),
        )
        .anchored_fit("filter-button", Side::Bottom, Align::End, 8.0)
        .on_background_press(|_s: &mut AppState, _tx: &mut Tx| {})
        .w(300.0)
        .shrink()
        .min_h(0.0)
        .radius(14.0)
        .backdrop_blur(18.0)
        .fill(panel_bg)
        .border(1.0, panel_border)
        .shadow(12.0, 30.0, oklcha(0.0, 0.0, 0.0, 0.35))
        .child(
            col()
                .key("filter-panel-scroll")
                .w_full()
                .max_h(max_height)
                .shrink()
                .min_h(0.0)
                .padding(10.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(content),
        );

    if s.filter_resolution_open {
        let mut options = col()
            .key("filter-resolution-dropdown")
            .transition(Transition::offset(0.0, -6.0).combined(Transition::opacity()))
            .transition_motion(
                Curve::tween(0.16, Easing::EASE_OUT),
                Curve::tween(0.12, Easing::EASE_OUT),
            )
            .on_background_press(|_s: &mut AppState, _tx: &mut Tx| {})
            .w(280.0)
            .gap(1.0)
            .padding(4.0)
            .radius(10.0)
            .backdrop_blur(18.0)
            .fill(menu_surface_bg(dark))
            .border(1.0, panel_border)
            .shadow(10.0, 24.0, oklcha(0.0, 0.0, 0.0, 0.30));
        let mut list = col().w_full().gap(1.0);
        for preset in RESOLUTION_PRESETS {
            let selected = s
                .filters
                .resolution_preset
                .eq_ignore_ascii_case(preset.value);
            let value = preset.value.to_string();
            list = list.child(smooth_interactive(
                row()
                    .key(format!("filter-resolution-option-{}", preset.value))
                    .role("option")
                    .label(format!("Resolution: {}", preset.name))
                    .checked(selected)
                    .focusable(true)
                    .hit()
                    .h(30.0)
                    .w_full()
                    .px(7.0)
                    .items_center()
                    .radius(6.0)
                    .fill(if selected { accent } else { transparent })
                    .hover_fill(if selected {
                        accent.brightness(1.08)
                    } else {
                        subtle_hover_fill(dark)
                    })
                    .press_fill(if selected {
                        accent.brightness(0.92)
                    } else {
                        subtle_press_fill(dark)
                    })
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        s.set_resolution_preset(&value, tx);
                    })
                    .child(filter_resolution_option_content(
                        preset,
                        if selected { oklch(0.98, 0.0, 0.0) } else { fg },
                        if selected {
                            oklcha(1.0, 0.0, 0.0, 0.80)
                        } else {
                            muted
                        },
                    )),
            ));
        }
        options = options.child(
            col()
                .key("filter-resolution-options-scroll")
                .w_full()
                .max_h(320.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(list),
        );
        if fixed_resolution {
            options = options.child(filter_divider());
            options = options.child(
                row()
                    .w_full()
                    .h(30.0)
                    .px(6.0)
                    .items_center()
                    .justify_between()
                    .child(
                        text("Strict match")
                            .font(TextStyle::new(11.0, 550.0))
                            .color(fg),
                    )
                    .child(filter_switch(
                        "filter-resolution-strict".to_string(),
                        "Strict match".to_string(),
                        s.filters.resolution_strict,
                        dark,
                        accent,
                        |s: &mut AppState, tx: &mut Tx| {
                            let strict = !s.filters.resolution_strict;
                            s.set_resolution_strict(strict, tx);
                        },
                    )),
            );
        }
        panel = panel.child(options.anchored_fit(
            "filter-resolution-select",
            Side::Bottom,
            Align::Start,
            4.0,
        ));
    }

    if s.filter_ratio_open {
        let mut list = col()
            .key("filter-ratio-dropdown")
            .transition(Transition::offset(0.0, -6.0).combined(Transition::opacity()))
            .transition_motion(
                Curve::tween(0.16, Easing::EASE_OUT),
                Curve::tween(0.12, Easing::EASE_OUT),
            )
            .on_background_press(|_s: &mut AppState, _tx: &mut Tx| {})
            .w(280.0)
            .gap(1.0)
            .padding(4.0)
            .radius(10.0)
            .backdrop_blur(18.0)
            .fill(menu_surface_bg(dark))
            .border(1.0, panel_border)
            .shadow(10.0, 24.0, oklcha(0.0, 0.0, 0.0, 0.30));
        let mut rows = col().w_full().gap(1.0);
        for preset in RATIO_PRESETS {
            let selected = s.filters.ratio_preset == preset.value;
            let value = preset.value.to_string();
            let mut label_row = row()
                .w_full()
                .items_center()
                .justify_between()
                .gap(8.0)
                .child(
                    text(preset.name)
                        .max_w(160.0)
                        .truncate()
                        .font(TextStyle::new(11.0, 550.0))
                        .color(if selected {
                            oklch(0.98, 0.0, 0.0)
                        } else {
                            fg
                        }),
                );
            if let Some(badge) = preset.badge.as_ref() {
                label_row = label_row.child(filter_ratio_badge(
                    badge,
                    if selected { oklch(0.98, 0.0, 0.0) } else { fg },
                    if selected {
                        oklcha(1.0, 0.0, 0.0, 0.80)
                    } else {
                        muted
                    },
                ));
            }
            rows = rows.child(smooth_interactive(
                row()
                    .key(format!("filter-ratio-option-{}", preset.value))
                    .role("option")
                    .label(format!("Ratio: {}", preset.name))
                    .checked(selected)
                    .focusable(true)
                    .hit()
                    .h(30.0)
                    .w_full()
                    .px(7.0)
                    .items_center()
                    .radius(6.0)
                    .fill(if selected { accent } else { transparent })
                    .hover_fill(if selected {
                        accent.brightness(1.08)
                    } else {
                        subtle_hover_fill(dark)
                    })
                    .press_fill(if selected {
                        accent.brightness(0.92)
                    } else {
                        subtle_press_fill(dark)
                    })
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        s.set_ratio_preset(&value, tx);
                    })
                    .child(label_row),
            ));
        }
        list = list.child(
            col()
                .key("filter-ratio-options-scroll")
                .w_full()
                .max_h(360.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(rows),
        );
        panel = panel.child(list.anchored_fit(
            "filter-ratio-select",
            Side::Bottom,
            Align::Start,
            4.0,
        ));
    }
    panel
}

fn sort_panel(s: &AppState, dark: bool, accent: rune::Color) -> El {
    let fg = if dark {
        oklch(0.96, 0.003, 265.0)
    } else {
        oklch(0.16, 0.005, 265.0)
    };
    let muted = if dark {
        oklch(0.72, 0.008, 265.0)
    } else {
        oklch(0.44, 0.008, 265.0)
    };
    let panel_bg = menu_surface_bg(dark);
    let panel_border = menu_surface_border();
    let transparent = oklcha(0.5, 0.0, 0.0, 0.0);
    let mut panel = col()
        .key("sort-panel")
        .transition(Transition::offset(0.0, -6.0).combined(Transition::opacity()))
        .transition_motion(
            Curve::tween(0.16, Easing::EASE_OUT),
            Curve::tween(0.12, Easing::EASE_OUT),
        )
        .anchored_fit("sort-button", Side::Bottom, Align::End, 8.0)
        .on_background_press(|_s: &mut AppState, _tx: &mut Tx| {})
        .w(236.0)
        .padding(6.0)
        .gap(4.0)
        .radius(12.0)
        .backdrop_blur(18.0)
        .fill(panel_bg)
        .border(1.0, panel_border)
        .shadow(12.0, 30.0, oklcha(0.0, 0.0, 0.0, 0.35));
    let mut grid = col().w_full().gap(2.0);
    for row_start in (0..SORT_OPTIONS.len()).step_by(2) {
        let mut grid_row = row().w_full().gap(2.0);
        let last = (row_start + 2).min(SORT_OPTIONS.len());
        for idx in row_start..last {
            let option = SORT_OPTIONS[idx];
            let label = option.label;
            let selected = idx == s.sort_idx;
            grid_row = grid_row.child(smooth_interactive(
                row()
                    .key(format!("sort-{idx}"))
                    .role("button")
                    .label(format!("Sort by {label}"))
                    .focusable(true)
                    .hit()
                    .h(30.0)
                    .grow(1.0)
                    .min_w(0.0)
                    .px(7.0)
                    .center_y()
                    .gap(5.0)
                    .radius(7.0)
                    .fill(if selected { accent } else { transparent })
                    .hover_fill(if selected {
                        accent.brightness(1.08)
                    } else {
                        subtle_hover_fill(dark)
                    })
                    .press_fill(if selected {
                        accent.brightness(0.92)
                    } else {
                        subtle_press_fill(dark)
                    })
                    .hover_group()
                    .on_press(move |s: &mut AppState, tx: &mut Tx| s.switch_sort(idx, tx))
                    .child(
                        rune::icon(
                            if selected {
                                &rune_kit::glyphs::CHECK_SMALL
                            } else {
                                &rune_kit::glyphs::DASH
                            },
                            10.0,
                        )
                        .color(if selected {
                            oklch(0.98, 0.0, 0.0)
                        } else {
                            transparent
                        })
                        .a11y_hidden(),
                    )
                    .child(
                        text(label)
                            .max_w(78.0)
                            .truncate()
                            .font(TextStyle::new(11.5, 550.0))
                            .color(if selected { oklch(0.98, 0.0, 0.0) } else { fg }),
                    ),
            ));
        }
        if last - row_start == 1 {
            grid_row = grid_row.child(el().grow(1.0).min_w(0.0));
        }
        grid = grid.child(grid_row);
    }
    panel = panel.child(grid);
    panel = panel.child(el().w_full().h(1.0).fill(oklcha(0.5, 0.0, 0.0, 0.14)));
    let random = SORT_OPTIONS[s.sort_idx].key == "random";
    let reversed = !random && s.sort_descending != SORT_OPTIONS[s.sort_idx].default_descending;
    let reverse_hover = if random {
        transparent
    } else if reversed {
        accent.brightness(1.08)
    } else {
        subtle_hover_fill(dark)
    };
    let reverse_press = if random {
        transparent
    } else if reversed {
        accent.brightness(0.92)
    } else {
        subtle_press_fill(dark)
    };
    panel = panel.child(smooth_interactive(
        row()
            .key("sort-reverse")
            .role("button")
            .label("Reverse sort direction")
            .focusable(!random)
            .hit()
            .h(28.0)
            .w_full()
            .px(9.0)
            .items_center()
            .justify_between()
            .radius(7.0)
            .fill(if reversed { accent } else { transparent })
            .hover_fill(reverse_hover)
            .press_fill(reverse_press)
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                if random {
                    return;
                }
                s.toggle_sort_reverse(tx);
            })
            .child(
                text("Reverse")
                    .font(TextStyle::new(11.5, 550.0))
                    .color(if reversed {
                        oklch(0.98, 0.0, 0.0)
                    } else if random {
                        muted
                    } else {
                        fg
                    }),
            )
            .child(
                text(if random {
                    "N/A"
                } else if reversed {
                    "active"
                } else {
                    "off"
                })
                .font(TextStyle::new(10.5, 500.0))
                .color(if reversed {
                    oklch(0.98, 0.0, 0.0)
                } else {
                    muted
                }),
            ),
    ));
    panel
}
fn tag_is_attached(attached: &[String], name: &str) -> bool {
    attached.iter().any(|tag| tag.eq_ignore_ascii_case(name))
}

fn media_menu_capsules(menu: &MediaContextMenu, recent: &[String]) -> Vec<(String, bool)> {
    let mut capsules = Vec::new();
    for name in &menu.attached {
        capsules.push((name.clone(), true));
    }
    for name in recent.iter().take(RECENT_TAG_LIMIT) {
        if !tag_is_attached(&menu.attached, name)
            && !capsules
                .iter()
                .any(|(existing, _)| existing.eq_ignore_ascii_case(name))
        {
            capsules.push((name.clone(), false));
        }
    }
    capsules
}

fn media_menu_dropdown(menu: &MediaContextMenu, raw_query: &str) -> (Vec<String>, Option<String>) {
    let query = raw_query.trim().to_ascii_lowercase();
    if query.is_empty() {
        return (Vec::new(), None);
    }
    let mut matches: Vec<String> = menu
        .tags
        .iter()
        .filter(|tag| tag.name.to_ascii_lowercase().contains(&query))
        .map(|tag| tag.name.clone())
        .collect();
    matches.sort_by(|left, right| {
        let left_name = left.to_ascii_lowercase();
        let right_name = right.to_ascii_lowercase();
        let rank = |name: &str| {
            if name == query {
                0
            } else if name.starts_with(&query) {
                1
            } else {
                2
            }
        };
        rank(&left_name)
            .cmp(&rank(&right_name))
            .then_with(|| left_name.cmp(&right_name))
    });
    if matches.is_empty() {
        (Vec::new(), Some(query))
    } else {
        matches.retain(|name| !tag_is_attached(&menu.attached, name));
        matches.truncate(RECENT_TAG_LIMIT);
        (matches, None)
    }
}

fn media_menu_actions(menu: &MediaContextMenu) -> Vec<MediaMenuAction> {
    let mut actions = vec![
        MediaMenuAction::OpenWith,
        MediaMenuAction::ToggleHidden,
    ];
    if menu.item.album.is_some() {
        actions.push(MediaMenuAction::ExcludeAlbum);
    }
    actions.push(MediaMenuAction::RatingToggle);
    if menu.rating_open {
        actions.push(MediaMenuAction::RatingNone);
        for rating in &menu.ratings {
            actions.push(MediaMenuAction::Rating {
                id: rating.id,
                level: rating.level,
            });
        }
    }
    actions.push(MediaMenuAction::CopyFile);
    actions.push(MediaMenuAction::CopyPath);
    actions
}

fn media_tag_rows(capsules: &[(String, bool)], max_w: f32) -> Vec<Vec<(usize, f32)>> {
    let gap = 4.0_f32;
    let mut rows: Vec<Vec<(usize, f32)>> = Vec::new();
    let mut current: Vec<(usize, f32)> = Vec::new();
    let mut x = 0.0_f32;
    for (index, (name, _)) in capsules.iter().enumerate() {
        let width = approx_text_width(name, 10.5) + 16.0;
        if !current.is_empty() && x + gap + width > max_w {
            rows.push(std::mem::take(&mut current));
            x = 0.0;
        }
        if !current.is_empty() {
            x += gap;
        }
        current.push((index, x + width * 0.5));
        x += width;
    }
    if !current.is_empty() {
        rows.push(current);
    }
    rows
}

fn media_tag_row_target(rows: &[Vec<(usize, f32)>], index: usize, delta: isize) -> Option<usize> {
    let mut found = None;
    for (row_index, row) in rows.iter().enumerate() {
        if let Some((_, center)) = row.iter().find(|(item, _)| *item == index) {
            found = Some((row_index as isize + delta, *center));
            break;
        }
    }
    let (target_row, center) = found?;
    if target_row < 0 || target_row as usize >= rows.len() {
        return None;
    }
    rows[target_row as usize]
        .iter()
        .min_by(|(_, left), (_, right)| (left - center).abs().total_cmp(&(right - center).abs()))
        .map(|(item, _)| *item)
}

fn media_tag_capsule(
    name: String,
    attached: bool,
    selected: bool,
    key: String,
    dark: bool,
    accent: rune::Color,
    fg: rune::Color,
    _muted: rune::Color,
) -> El {
    let press_name = name.clone();
    smooth_interactive(
        row()
            .key(key)
            .role("button")
            .label(format!(
                "{} tag {name}",
                if attached { "Remove" } else { "Add" }
            ))
            .focusable(true)
            .hit()
            .h(24.0)
            .px(8.0)
            .center()
            .radius(6.0)
            .fill(if attached {
                if selected {
                    accent.brightness(1.12)
                } else {
                    accent
                }
            } else if selected {
                subtle_hover_fill(dark)
            } else {
                oklcha(0.5, 0.0, 0.0, 0.0)
            })
            .hover_fill(if attached {
                accent.brightness(1.08)
            } else {
                subtle_hover_fill(dark)
            })
            .press_fill(if attached {
                accent.brightness(0.92)
            } else {
                subtle_press_fill(dark)
            })
            .border(
                if selected { 2.0 } else { 1.0 },
                if attached || selected {
                    accent
                } else {
                    oklcha(0.5, 0.0, 0.0, 0.22)
                },
            )
            .shadow(
                if selected { 4.0 } else { 0.0 },
                if selected { 10.0 } else { 0.0 },
                if selected {
                    oklcha(0.0, 0.0, 0.0, 0.35)
                } else {
                    oklcha(0.0, 0.0, 0.0, 0.0)
                },
            )
            .on_press(move |s: &mut AppState, tx: &mut Tx| s.toggle_media_tag(&press_name, tx))
            .child(
                text(name)
                    .font(TextStyle::new(10.5, if attached { 650.0 } else { 550.0 }))
                    .color(if attached { oklch(0.98, 0.0, 0.0) } else { fg }),
            ),
    )
}

fn context_action_button(
    key: impl Into<String>,
    label: impl Into<String>,
    hint: Option<String>,
    enabled: bool,
    selected: bool,
    accent: rune::Color,
    dark: bool,
    fg: rune::Color,
    muted: rune::Color,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let key = key.into();
    let label = label.into();
    let mut content = row().w_full().items_center().gap(8.0).child(
        text(label.clone())
            .font(TextStyle::new(11.5, 550.0))
            .color(if enabled { fg } else { muted }),
    );
    if let Some(hint) = hint {
        content = content
            .child(el().grow(1.0))
            .child(
                text(hint)
                    .max_w(170.0)
                    .truncate()
                    .font(TextStyle::new(10.0, 500.0))
                    .color(muted),
            );
    }
    smooth_interactive(
        row()
            .key(key)
            .role("button")
            .label(label)
            .focusable(true)
            .disabled(!enabled)
            .hit()
            .h(30.0)
            .w_full()
            .px(8.0)
            .radius(7.0)
            .fill(if selected {
                if dark {
                    oklcha(0.8, 0.0, 0.0, 0.16)
                } else {
                    oklcha(0.1, 0.0, 0.0, 0.10)
                }
            } else {
                oklcha(0.5, 0.0, 0.0, 0.0)
            })
            .hover_fill(if enabled {
                subtle_hover_fill(dark)
            } else {
                oklcha(0.5, 0.0, 0.0, 0.0)
            })
            .press_fill(if enabled {
                subtle_press_fill(dark)
            } else {
                oklcha(0.5, 0.0, 0.0, 0.0)
            })
            .border(
                if selected { 1.5 } else { 1.0 },
                if selected {
                    accent
                } else {
                    oklcha(0.5, 0.0, 0.0, 0.0)
                },
            )
            .opacity(if enabled { 1.0 } else { 0.55 })
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                if enabled {
                    on_press(s, tx);
                }
            })
            .child(content),
    )
}

fn media_context_menu(s: &AppState, dark: bool, accent: rune::Color) -> Option<El> {
    let menu = s.media_menu.as_ref()?;
    let fg = if dark {
        oklch(0.96, 0.003, 265.0)
    } else {
        oklch(0.16, 0.005, 265.0)
    };
    let muted = if dark {
        oklch(0.72, 0.008, 265.0)
    } else {
        oklch(0.44, 0.008, 265.0)
    };
    let green = if dark {
        oklch(0.76, 0.16, 145.0)
    } else {
        oklch(0.52, 0.16, 145.0)
    };
    let red = if dark {
        oklch(0.70, 0.19, 25.0)
    } else {
        oklch(0.52, 0.19, 25.0)
    };
    let panel_bg = menu_surface_bg(dark);
    let panel_border = menu_surface_border();
    let transparent = oklcha(0.5, 0.0, 0.0, 0.0);
    let divider = || el().w_full().h(1.0).fill(oklcha(0.5, 0.0, 0.0, 0.14));
    let actions = media_menu_actions(menu);
    let action_pos = |action: MediaMenuAction| actions.iter().position(|item| *item == action);
    let is_selected = |index: Option<usize>| {
        matches!(
            (menu.nav, index),
            (MediaMenuNav::Action(selected), Some(index)) if selected == index
        )
    };

    let mut content = col().w_full().gap(8.0);
    let mut dropdown_el: Option<El> = None;
    let tag_input = text_input(&s.media_tag_edit, TextStyle::new(11.5, 500.0))
        .key("media-tag-input")
        .label("Add or find tag")
        .single_line()
        .max_len(128)
        .w_full()
        .h(30.0)
        .px(8.0)
        .align_y(Align::Center)
        .radius(8.0)
        .color(fg)
        .caret(accent, accent.brightness(1.4))
        .placeholder("Add or find tag:", muted)
        .fill(transparent)
        .hover_fill(subtle_hover_fill(dark))
        .border(1.0, oklcha(0.5, 0.0, 0.0, 0.20))
        .hover_border(accent)
        .on_edit(|s: &mut AppState| &mut s.media_tag_edit)
        .on_input_key(|s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| s.media_menu_key(ev, tx))
        .on_input_change(|s: &mut AppState, tx: &mut Tx| {
            if let Some(menu) = s.media_menu.as_mut()
                && menu.nav != MediaMenuNav::Input
            {
                menu.nav = MediaMenuNav::Input;
            }
            tx.animated();
        })
        .on_focus_change(|s: &mut AppState, focused: bool, tx: &mut Tx| {
            if s.media_tag_focused != focused {
                s.media_tag_focused = focused;
                if !focused
                    && let Some(menu) = s.media_menu.as_mut()
                    && menu.nav != MediaMenuNav::Input
                {
                    menu.nav = MediaMenuNav::Input;
                }
                tx.animated();
            }
        })
        .on_submit(|s: &mut AppState, tx: &mut Tx| s.submit_media_tag_input(tx));
    content = content.child(tag_input);

    if menu.loading {
        content = content.child(
            text("Loading…")
                .font(TextStyle::new(10.5, 450.0))
                .color(muted),
        );
    } else {
        let query = s.media_tag_edit.text.clone();
        let query_empty = query.trim().is_empty();
        let (suggestions, create_new) = media_menu_dropdown(menu, &query);

        let recent_names = s.shared.recent_tags();
        let capsule_names = media_menu_capsules(menu, &recent_names);
        if !capsule_names.is_empty() {
            let mut tags_row = row().w_full().gap(4.0).flex_wrap();
            for (index, (name, attached)) in capsule_names.iter().enumerate() {
                let selected = matches!(menu.nav, MediaMenuNav::Tag(selected) if selected == index);
                tags_row = tags_row.child(media_tag_capsule(
                    name.clone(),
                    *attached,
                    selected,
                    format!(
                        "media-tag-capsule-{}-{}-{index}",
                        if *attached { "on" } else { "recent" },
                        name
                    ),
                    dark,
                    accent,
                    fg,
                    muted,
                ));
            }
            content = content.child(tags_row);
        }

        if s.media_tag_focused && !query_empty && (!suggestions.is_empty() || create_new.is_some())
        {
            let mut dropdown = col()
                .w(316.0)
                .gap(1.0)
                .padding(3.0)
                .radius(8.0)
                .backdrop_blur(18.0)
                .fill(menu_surface_bg(dark))
                .border(1.0, oklcha(0.5, 0.0, 0.0, 0.16))
                .shadow(10.0, 24.0, oklcha(0.0, 0.0, 0.0, 0.30));
            for (index, name) in suggestions.iter().enumerate() {
                let name = name.clone();
                let press_name = name.clone();
                let selected =
                    matches!(menu.nav, MediaMenuNav::Dropdown(selected) if selected == index);
                dropdown = dropdown.child(smooth_interactive(
                    row()
                        .key(format!("media-tag-suggestion-{index}-{name}"))
                        .role("button")
                        .label(format!("Add tag {name}"))
                        .focusable(true)
                        .hit()
                        .preserve_focus_on_press(true)
                        .w_full()
                        .h(26.0)
                        .px(7.0)
                        .items_center()
                        .gap(6.0)
                        .radius(5.0)
                        .fill(if selected {
                            subtle_hover_fill(dark)
                        } else {
                            transparent
                        })
                        .hover_fill(subtle_hover_fill(dark))
                        .press_fill(subtle_press_fill(dark))
                        .border(
                            if selected { 1.5 } else { 1.0 },
                            if selected { accent } else { transparent },
                        )
                        .on_press(move |s: &mut AppState, tx: &mut Tx| {
                            s.choose_media_tag(&press_name, tx)
                        })
                        .child(text("+").font(TextStyle::new(11.0, 700.0)).color(muted))
                        .child(text(name).font(TextStyle::new(11.0, 550.0)).color(fg)),
                ));
            }
            if let Some(create) = &create_new {
                let name = create.clone();
                let press_name = name.clone();
                let selected = matches!(
                    menu.nav,
                    MediaMenuNav::Dropdown(selected) if selected == suggestions.len()
                );
                dropdown = dropdown.child(smooth_interactive(
                    row()
                        .key("media-tag-create")
                        .role("button")
                        .label(format!("Create tag {name}"))
                        .focusable(true)
                        .hit()
                        .preserve_focus_on_press(true)
                        .w_full()
                        .h(26.0)
                        .px(7.0)
                        .items_center()
                        .gap(6.0)
                        .radius(5.0)
                        .fill(if selected {
                            subtle_hover_fill(dark)
                        } else {
                            transparent
                        })
                        .hover_fill(subtle_hover_fill(dark))
                        .press_fill(subtle_press_fill(dark))
                        .border(
                            if selected { 1.5 } else { 1.0 },
                            if selected { accent } else { transparent },
                        )
                        .on_press(move |s: &mut AppState, tx: &mut Tx| {
                            s.choose_media_tag(&press_name, tx)
                        })
                        .child(text("+").font(TextStyle::new(11.0, 700.0)).color(green))
                        .child(
                            text(format!("Create “{name}”"))
                                .font(TextStyle::new(11.0, 600.0))
                                .color(fg),
                        ),
                ));
            }
            dropdown_el = Some(dropdown);
        }
    }

    if let Some(err) = &menu.error {
        content = content.child(
            text(err.clone())
                .max_w(300.0)
                .wrap()
                .font(TextStyle::new(10.5, 500.0))
                .color(red),
        );
    }

    content = content.child(divider());
    content = content.child(context_action_button(
        "media-action-open-with",
        "Open with…",
        None,
        true,
        is_selected(action_pos(MediaMenuAction::OpenWith)),
        accent,
        dark,
        fg,
        muted,
        |s: &mut AppState, tx: &mut Tx| s.media_menu_activate_action(MediaMenuAction::OpenWith, tx),
    ));
    content = content.child(context_action_button(
        "media-action-hide",
        if menu.item.hidden { "Unhide" } else { "Hide" },
        None,
        true,
        is_selected(action_pos(MediaMenuAction::ToggleHidden)),
        accent,
        dark,
        fg,
        muted,
        move |s: &mut AppState, tx: &mut Tx| {
            s.media_menu_activate_action(MediaMenuAction::ToggleHidden, tx)
        },
    ));

    if let Some(album) = menu.item.album.as_ref() {
        let album_label = album_display_label(None, &album.name, album.alias.as_deref(), &album.hash);
        content = content.child(context_action_button(
            "media-action-exclude-album",
            "Exclude album",
            Some(album_label),
            true,
            is_selected(action_pos(MediaMenuAction::ExcludeAlbum)),
            accent,
            dark,
            fg,
            muted,
            |s: &mut AppState, tx: &mut Tx| {
                s.media_menu_activate_action(MediaMenuAction::ExcludeAlbum, tx)
            },
        ));
    }

    let current_rating = menu.item.rating_level.and_then(|level| {
        menu.ratings
            .iter()
            .find(|rating| rating.level == level)
            .map(|rating| rating.code.clone())
    });
    let rating_label = match current_rating.as_deref() {
        Some(code) => format!("Age rating: {code}"),
        None => "Age rating".to_string(),
    };
    content = content.child(context_action_button(
        "media-action-rating",
        rating_label,
        Some(if menu.rating_open { "▾" } else { "▸" }.to_string()),
        true,
        is_selected(action_pos(MediaMenuAction::RatingToggle)),
        accent,
        dark,
        fg,
        muted,
        move |s: &mut AppState, tx: &mut Tx| {
            s.media_menu_activate_action(MediaMenuAction::RatingToggle, tx)
        },
    ));
    if menu.rating_open {
        let mut options = col().w_full().gap(1.0).pl(10.0);
        let current_level = menu.item.rating_level;
        options = options.child(context_action_button(
            "media-rating-none",
            format!("{} None", if current_level.is_none() { "✓" } else { " " }),
            None,
            true,
            is_selected(action_pos(MediaMenuAction::RatingNone)),
            accent,
            dark,
            fg,
            muted,
            |s: &mut AppState, tx: &mut Tx| {
                s.media_menu_activate_action(MediaMenuAction::RatingNone, tx)
            },
        ));
        for rating in &menu.ratings {
            let level = rating.level;
            let code = rating.code.clone();
            let name = rating.name.clone();
            let is_current = current_level == Some(level);
            let action = MediaMenuAction::Rating {
                id: rating.id,
                level,
            };
            options = options.child(context_action_button(
                format!("media-rating-{}", rating.id),
                format!("{} {} · {}", if is_current { "✓" } else { " " }, code, name),
                None,
                true,
                is_selected(action_pos(action)),
                accent,
                dark,
                if is_current { accent } else { fg },
                muted,
                move |s: &mut AppState, tx: &mut Tx| s.media_menu_activate_action(action, tx),
            ));
        }
        content = content.child(options);
    }

    let path_hint = s.media_local_path_hint(&menu.item);
    let can_use_path = s.http.backend.is_local() || path_hint.is_some();
    let copy_file_enabled = can_use_path && menu.item.size <= MAX_CLIPBOARD_FILE_BYTES;
    let too_large = menu.item.size > MAX_CLIPBOARD_FILE_BYTES;
    content = content.child(context_action_button(
        "media-action-copy-file",
        "Copy file to clipboard",
        Some(if too_large {
            "> 50 MiB".to_string()
        } else {
            format_media_bytes(menu.item.size)
        }),
        copy_file_enabled,
        is_selected(action_pos(MediaMenuAction::CopyFile)),
        accent,
        dark,
        fg,
        muted,
        |s: &mut AppState, tx: &mut Tx| s.media_menu_activate_action(MediaMenuAction::CopyFile, tx),
    ));
    content = content.child(context_action_button(
        "media-action-copy-path",
        "Copy path",
        None,
        can_use_path,
        is_selected(action_pos(MediaMenuAction::CopyPath)),
        accent,
        dark,
        fg,
        muted,
        |s: &mut AppState, tx: &mut Tx| s.media_menu_activate_action(MediaMenuAction::CopyPath, tx),
    ));

    let max_height = (s.viewport_h.get() - 96.0).clamp(220.0, 540.0);
    let mut panel = col()
        .key("media-context-menu")
        .transition(Transition::offset(0.0, -6.0).combined(Transition::opacity()))
        .transition_motion(
            Curve::tween(0.16, Easing::EASE_OUT),
            Curve::tween(0.12, Easing::EASE_OUT),
        )
        .w(336.0)
        .shrink()
        .min_h(0.0)
        .radius(14.0)
        .backdrop_blur(18.0)
        .fill(panel_bg)
        .border(1.0, panel_border)
        .shadow(12.0, 30.0, oklcha(0.0, 0.0, 0.0, 0.35))
        .child(
            col()
                .key("media-context-menu-scroll")
                .w_full()
                .max_h(max_height)
                .shrink()
                .min_h(0.0)
                .padding(10.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(content),
        );
    if let Some(dropdown) = dropdown_el {
        panel = panel.child(
            menu_transition(dropdown.key("media-tag-dropdown").anchored(
                "media-tag-input",
                Side::Bottom,
                Align::Start,
                4.0,
            )),
        );
    }
    panel = match &menu.anchor {
        MenuAnchor::Point(x, y) => {
            panel.anchored_rect_fit([*x, *y, 0.0, 0.0], Side::Bottom, Align::Start, 4.0)
        }
        MenuAnchor::Card(key) => panel.anchored_fit(key.clone(), Side::Bottom, Align::End, 6.0),
    };
    Some(
        panel
            .anchored_margin(8.0)
            .modal_tx(true, |s: &mut AppState, tx: &mut Tx| s.close_media_menu(tx)),
    )
}

fn breadcrumb_bar(s: &AppState, dark: bool, floating: bool) -> El {
    let fg = if dark {
        oklch(0.96, 0.003, 265.0)
    } else {
        oklch(0.16, 0.005, 265.0)
    };
    let muted = if dark {
        oklch(0.72, 0.008, 265.0)
    } else {
        oklch(0.44, 0.008, 265.0)
    };
    let transparent = oklcha(0.5, 0.0, 0.0, 0.0);
    let mut bar = row()
        .key("breadcrumbs")
        .h(if floating { 24.0 } else { 22.0 })
        .px(if floating { 8.0 } else { 0.0 })
        .gap(2.0)
        .items_center()
        .radius(if floating { 10.0 } else { 0.0 });
    if floating {
        bar = bar
            .backdrop_blur(16.0)
            .fill(if dark {
                oklcha(0.10, 0.004, 265.0, 0.55)
            } else {
                oklcha(0.98, 0.002, 265.0, 0.62)
            })
            .border(1.0, oklcha(0.5, 0.0, 0.0, 0.12));
    }
    for (index, crumb) in s.breadcrumbs.iter().enumerate() {
        let is_current = index + 1 == s.breadcrumbs.len();
        let key = crumb.key().to_string();
        let label_text = if crumb.label.trim().is_empty() {
            crumb.hash.clone()
        } else {
            crumb.label.clone()
        };
        if is_current {
            let nav_key = key.clone();
            let tab_key = key.clone();
            let window_key = key.clone();
            bar = bar.child(smooth_interactive(
                row()
                    .key(format!("breadcrumb-current-{index}"))
                    .no_window_drag()
                    .role("button")
                    .label(format!("Current album {label_text}"))
                    .focusable(true)
                    .hit()
                    .h(20.0)
                    .px(4.0)
                    .items_center()
                    .radius(5.0)
                    .fill(transparent)
                    .hover_fill(subtle_hover_fill(dark))
                    .press_fill(subtle_press_fill(dark))
                    .hover_group()
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        s.navigate_breadcrumb(&nav_key, tx)
                    })
                    .on_middle_press(move |s: &mut AppState, tx: &mut Tx| {
                        s.open_album_new_tab(&tab_key, tx)
                    })
                    .on_press_with(rune::Mods::SHIFT, move |s: &mut AppState, tx: &mut Tx| {
                        s.open_album_new_window(&window_key, tx)
                    })
                    .child(
                        text(label_text.clone())
                            .font(TextStyle::new(11.0, 650.0))
                            .color(fg)
                            .group_color(fg),
                    ),
            ));
        } else {
            let nav_key = key.clone();
            let tab_key = key.clone();
            let window_key = key.clone();
            let label = smooth_interactive(
                row()
                    .key(format!("breadcrumb-{index}"))
                    .no_window_drag()
                    .role("button")
                    .label(format!("Go to {label_text}"))
                    .focusable(true)
                    .hit()
                    .h(20.0)
                    .px(4.0)
                    .items_center()
                    .radius(5.0)
                    .fill(transparent)
                    .hover_fill(subtle_hover_fill(dark))
                    .press_fill(subtle_press_fill(dark))
                    .hover_group()
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        s.navigate_breadcrumb(&nav_key, tx)
                    })
                    .on_middle_press(move |s: &mut AppState, tx: &mut Tx| {
                        s.open_album_new_tab(&tab_key, tx)
                    })
                    .on_press_with(rune::Mods::SHIFT, move |s: &mut AppState, tx: &mut Tx| {
                        s.open_album_new_window(&window_key, tx)
                    })
                    .child(
                        text(label_text.clone())
                            .font(TextStyle::new(11.0, 500.0))
                            .color(muted)
                            .group_color(fg),
                    ),
            );
            bar = bar.child(label);
        }
        if crumb.has_children {
            let chevron_key = format!("breadcrumb-chevron-{index}");
            let open = s.breadcrumb_menu == Some(index);
            let chevron = smooth_interactive(
                row()
                    .key(chevron_key)
                    .no_window_drag()
                    .role("button")
                    .label(format!("Subalbums of {label_text}"))
                    .focusable(true)
                    .hit()
                    .size(16.0, 18.0)
                    .center()
                    .radius(4.0)
                    .fill(if open {
                        subtle_hover_fill(dark)
                    } else {
                        transparent
                    })
                    .hover_fill(subtle_hover_fill(dark))
                    .press_fill(subtle_press_fill(dark))
                    .hover_group()
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        s.breadcrumb_menu = if s.breadcrumb_menu == Some(index) {
                            None
                        } else {
                            Some(index)
                        };
                        s.sort_open = false;
                        s.filter_open = false;
                        s.filter_resolution_open = false;
                        s.filter_ratio_open = false;
                        s.settings_open = false;
                        if let Some(until) = s.breadcrumb_reveal_until.as_mut() {
                            *until = Instant::now() + Duration::from_secs(3);
                        }
                        tx.animated();
                    })
                    .child(
                        rune::icon(&rune_kit::glyphs::CHEVRON_RIGHT, 10.0)
                            .color(if open { fg } else { muted })
                            .group_color(fg)
                            .a11y_hidden(),
                    ),
            );
            bar = bar.child(chevron);
        }
    }
    bar
}
fn breadcrumb_menu(s: &AppState, dark: bool) -> Option<El> {
    let index = s.breadcrumb_menu?;
    let crumb = s.breadcrumbs.get(index)?;
    if crumb.children.is_empty() {
        return None;
    }
    let fg = if dark {
        oklch(0.96, 0.003, 265.0)
    } else {
        oklch(0.16, 0.005, 265.0)
    };
    let panel_bg = menu_surface_bg(dark);
    let mut list = col().w_full().gap(1.0);
    for (child_index, child) in crumb.children.iter().enumerate() {
        let key = child
            .alias
            .as_deref()
            .filter(|alias| !alias.trim().is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| child.hash.clone());
        let nav_key = key.clone();
        let tab_key = key.clone();
        let window_key = key.clone();
        let label = if child.label.trim().is_empty() {
            child.hash.clone()
        } else {
            child.label.clone()
        };
        list = list.child(smooth_interactive(
            row()
                .key(format!("breadcrumb-child-{index}-{child_index}"))
                .no_window_drag()
                .role("button")
                .label(format!("Open {label}"))
                .focusable(true)
                .hit()
                .h(28.0)
                .w_full()
                .px(9.0)
                .items_center()
                .radius(6.0)
                .fill(oklcha(0.5, 0.0, 0.0, 0.0))
                .hover_fill(subtle_hover_fill(dark))
                .press_fill(subtle_press_fill(dark))
                .hover_group()
                .on_press(move |s: &mut AppState, tx: &mut Tx| s.navigate_breadcrumb(&nav_key, tx))
                .on_middle_press(move |s: &mut AppState, tx: &mut Tx| {
                    s.open_album_new_tab(&tab_key, tx)
                })
                .on_press_with(rune::Mods::SHIFT, move |s: &mut AppState, tx: &mut Tx| {
                    s.open_album_new_window(&window_key, tx)
                })
                .child(
                    text(label)
                        .max_w(190.0)
                        .truncate()
                        .font(TextStyle::new(11.5, 500.0))
                        .color(fg)
                        .group_color(fg),
                ),
        ));
    }
    Some(
        col()
            .key("breadcrumb-menu")
            .transition(Transition::offset(0.0, -6.0).combined(Transition::opacity()))
            .transition_motion(
                Curve::tween(0.16, Easing::EASE_OUT),
                Curve::tween(0.12, Easing::EASE_OUT),
            )
            .anchored_fit(
                format!("breadcrumb-chevron-{index}"),
                Side::Bottom,
                Align::Start,
                4.0,
            )
            .w(220.0)
            .radius(10.0)
            .backdrop_blur(18.0)
            .fill(panel_bg)
            .border(1.0, oklcha(0.5, 0.0, 0.0, 0.16))
            .shadow(12.0, 30.0, oklcha(0.0, 0.0, 0.0, 0.35))
            .child(
                col()
                    .key("breadcrumb-menu-scroll")
                    .w_full()
                    .max_h(300.0)
                    .padding(5.0)
                    .scroll(ScrollSpec {
                        stick_bottom: false,
                    })
                    .child(list),
            ),
    )
}

fn scroll_to_start_fab(
    s: &AppState,
    dark: bool,
    accent: rune::Color,
    horizontal: bool,
) -> Option<El> {
    let scrolled = if horizontal {
        s.scroll_x.get() > 0.5
    } else {
        s.scroll_y.get() > 0.5
    };
    if !scrolled {
        return None;
    }
    let symbol = if horizontal { "←" } else { "↑" };
    let fg = if dark {
        oklch(0.96, 0.003, 265.0)
    } else {
        oklch(0.16, 0.005, 265.0)
    };
    let _ = accent;
    Some(
        smooth_interactive(
            row()
                .key("scroll-start-fab")
                .no_window_drag()
                .role("button")
                .label("Scroll to start")
                .focusable(true)
                .hit()
                .size(44.0, 44.0)
                .center()
                .radius(22.0)
                .backdrop_blur(18.0)
                .fill(if dark {
                    oklcha(0.16, 0.004, 265.0, 0.72)
                } else {
                    oklcha(0.98, 0.002, 265.0, 0.78)
                })
                .hover_fill(if dark {
                    oklcha(0.22, 0.004, 265.0, 0.82)
                } else {
                    oklcha(0.93, 0.002, 265.0, 0.86)
                })
                .press_fill(if dark {
                    oklcha(0.12, 0.004, 265.0, 0.86)
                } else {
                    oklcha(0.88, 0.002, 265.0, 0.90)
                })
                .border(1.0, oklcha(0.5, 0.0, 0.0, 0.16))
                .hover_border(oklcha(0.5, 0.0, 0.0, 0.30))
                .shadow(8.0, 18.0, oklcha(0.0, 0.0, 0.0, 0.28))
                .pin(None, None, Some(18.0), Some(80.0))
                .on_press(|s: &mut AppState, tx: &mut Tx| {
                    s.scroll_x.set(0.0);
                    s.scroll_y.set(0.0);
                    s.titlebar_scrolled = false;
                    s.titlebar_hidden = false;
                    s.session_dirty = true;
                    tx.scroll_to("scroll", 0.0, 0.0);
                    tx.animated();
                })
                .child(text(symbol).font(TextStyle::new(19.0, 650.0)).color(fg)),
        )
        .transition(Transition::offset(0.0, 10.0).combined(Transition::opacity()))
        .transition_motion(
            Curve::tween(0.18, Easing::EASE_OUT),
            Curve::tween(0.14, Easing::EASE_OUT),
        ),
    )
}

fn ring_points(center: [f32; 2], radius: f32, fraction: f32, closed: bool) -> Vec<[f32; 2]> {
    let fraction = fraction.clamp(0.0, 1.0);
    let full_segments = 72usize;
    let steps = if closed {
        full_segments
    } else {
        (fraction * full_segments as f32)
            .ceil()
            .clamp(1.0, full_segments as f32) as usize
    };
    let sweep = if closed {
        std::f32::consts::TAU
    } else {
        fraction * std::f32::consts::TAU
    };
    let count = if closed { steps } else { steps + 1 };
    let mut points = Vec::with_capacity(count);
    for index in 0..count {
        let angle = -std::f32::consts::FRAC_PI_2 + sweep * (index as f32 / steps as f32);
        let (sin, cos) = angle.sin_cos();
        points.push([center[0] + radius * cos, center[1] + radius * sin]);
    }
    points
}

fn index_progress_fractions(job: &IndexEvent) -> (f32, f32) {
    let ratio = |done: u64, total: u64| -> f32 {
        if total == 0 {
            0.0
        } else {
            (done as f32 / total as f32).clamp(0.0, 1.0)
        }
    };
    match job.phase.as_str() {
        "scanning" => {
            let walk = if job.walk_total > 0 {
                ratio(job.walk_done, job.walk_total)
            } else if job.dirs_total > 0 {
                ratio(job.dirs_done, job.dirs_total)
            } else {
                0.0
            };
            (walk, 0.0)
        }
        "indexing" => {
            let indexed = if job.files_total > 0 {
                ratio(job.files_done, job.files_total)
            } else if job.albums_total > 0 {
                ratio(job.albums_done, job.albums_total)
            } else {
                0.0
            };
            (1.0, indexed)
        }
        "done" => (1.0, 1.0),
        _ => (0.0, 0.0),
    }
}

fn progress_ring_shape(
    size: [f32; 2],
    white_fraction: f32,
    accent_fraction: f32,
    active: bool,
    track: rune::Color,
    white: rune::Color,
    accent: rune::Color,
) -> Shape {
    let diameter = size[0].min(size[1]);
    if diameter <= 0.0 || !active {
        return Shape::new();
    }
    let center = [size[0] * 0.5, size[1] * 0.5];
    let radius = (diameter * 0.5 - 2.6).max(1.0);
    let mut shape = Shape::with_capacity(4);
    let track_points = ring_points(center, radius, 1.0, true);
    shape = shape.stroke_with(track_points, true, 2.2, LineCap::Round, track);
    if active {
        if white_fraction > 0.001 {
            let closed = white_fraction >= 0.999;
            let points = ring_points(center, radius, white_fraction, closed);
            shape = shape.stroke_with(points, closed, 2.8, LineCap::Round, white);
        }
        if accent_fraction > 0.001 {
            let closed = accent_fraction >= 0.999;
            let points = ring_points(center, radius, accent_fraction, closed);
            shape = shape.stroke_with(points, closed, 2.8, LineCap::Round, accent);
        }
    }
    shape
}

fn index_phase_label(job: &IndexEvent) -> &'static str {
    match job.phase.as_str() {
        "scanning" => "Walk",
        "indexing" => "Indexing",
        "done" => "Done",
        "error" => "Error",
        _ => "Indexing",
    }
}

fn format_duration(secs: f64) -> String {
    let total = if secs.is_finite() {
        secs.max(0.0).round() as u64
    } else {
        0
    };
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let seconds = total % 60;
    if hours > 0 {
        format!("{hours}h{minutes:02}m{seconds:02}s")
    } else if minutes > 0 {
        format!("{minutes}m{seconds:02}s")
    } else {
        format!("{seconds}s")
    }
}

fn index_refresh_fab(s: &AppState, dark: bool, accent: rune::Color) -> El {
    let fg = if dark {
        oklch(0.96, 0.003, 265.0)
    } else {
        oklch(0.16, 0.005, 265.0)
    };
    let job = s.active_index_job();
    let active = job.is_some();
    let (white_fraction, accent_fraction) = job.map(index_progress_fractions).unwrap_or((0.0, 0.0));
    let track = oklcha(0.55, 0.0, 0.0, 0.22);
    let white = oklch(1.0, 0.0, 0.0);
    let label = match job {
        Some(job) => format!(
            "{} · {} — {}",
            index_phase_label(job),
            job.album_name,
            if job.nested { "nested" } else { "album" }
        ),
        None => "Refresh album".to_string(),
    };
    let circle_fill = if dark {
        oklcha(0.16, 0.004, 265.0, 0.72)
    } else {
        oklcha(0.98, 0.002, 265.0, 0.78)
    };
    let circle_hover = if dark {
        oklcha(0.22, 0.004, 265.0, 0.82)
    } else {
        oklcha(0.93, 0.002, 265.0, 0.86)
    };
    row()
        .key("index-refresh-fab")
        .no_window_drag()
        .role("button")
        .label(label)
        .focusable(true)
        .hit()
        .size(54.0, 54.0)
        .center()
        .radius(27.0)
        .fill(oklcha(0.5, 0.0, 0.0, 0.0))
        .hover_fill(oklcha(0.0, 0.0, 0.0, 0.0))
        .hover_group()
        .hover_motion(
            Curve::tween(0.12, Easing::EASE_OUT),
            Curve::tween(0.12, Easing::EASE_OUT),
        )
        .press_motion(
            Curve::tween(0.08, Easing::EASE_OUT),
            Curve::tween(0.12, Easing::EASE_OUT),
        )
        .scale(1.0)
        .hover_scale(1.05)
        .press_scale(0.96)
        .shape_with(move |size, _scale| {
            progress_ring_shape(
                size,
                white_fraction,
                accent_fraction,
                active,
                track,
                white,
                accent,
            )
        })
        .pin(None, None, Some(13.0), Some(18.0))
        .on_hover_change(|s: &mut AppState, inside, tx: &mut Tx| {
            if s.index_hover != inside {
                s.index_hover = inside;
                tx.instant();
            }
        })
        .on_press(|s: &mut AppState, tx: &mut Tx| s.trigger_index_refresh(tx))
        .child(
            row()
                .key("index-refresh-circle")
                .size(42.0, 42.0)
                .center()
                .radius(21.0)
                .backdrop_blur(18.0)
                .fill(circle_fill)
                .hover_fill(circle_hover)
                .hover_group_pointer()
                .border(1.0, oklcha(0.5, 0.0, 0.0, 0.16))
                .shadow(8.0, 18.0, oklcha(0.0, 0.0, 0.0, 0.28))
                .child(
                    rune::icon(&REFRESH_ICON, 18.0)
                        .color(fg)
                        .group_color(fg)
                        .a11y_hidden(),
                ),
        )
        .transition(Transition::offset(0.0, 10.0).combined(Transition::opacity()))
        .transition_motion(
            Curve::tween(0.18, Easing::EASE_OUT),
            Curve::tween(0.14, Easing::EASE_OUT),
        )
}

fn index_delta_cell(
    known: u64,
    added: u64,
    deleted: u64,
    fg: rune::Color,
    green: rune::Color,
    red: rune::Color,
) -> El {
    let mut row = row().items_center().gap(4.0).child(
        text(known.to_string())
            .font(TextStyle::new(11.5, 600.0))
            .color(fg),
    );
    if added > 0 {
        row = row.child(
            text(format!("+{added}"))
                .font(TextStyle::new(11.5, 650.0))
                .color(green),
        );
    }
    if deleted > 0 {
        row = row.child(
            text(format!("-{deleted}"))
                .font(TextStyle::new(11.5, 650.0))
                .color(red),
        );
    }
    row
}

fn index_details_panel(s: &AppState, dark: bool, accent: rune::Color) -> Option<El> {
    if !s.index_hover {
        return None;
    }
    let active_job = s.active_index_job();
    let job = active_job.or(s.index_last_done.as_ref())?;
    let active = active_job.is_some();
    let fg = if dark {
        oklch(0.96, 0.003, 265.0)
    } else {
        oklch(0.16, 0.005, 265.0)
    };
    let muted = if dark {
        oklch(0.72, 0.008, 265.0)
    } else {
        oklch(0.44, 0.008, 265.0)
    };
    let green = if dark {
        oklch(0.76, 0.16, 145.0)
    } else {
        oklch(0.52, 0.16, 145.0)
    };
    let red = if dark {
        oklch(0.70, 0.19, 25.0)
    } else {
        oklch(0.52, 0.19, 25.0)
    };
    let panel_bg = menu_surface_bg(dark);
    let mut content = col().w_full().gap(7.0);
    let phase_label = if !active && job.phase == "done" {
        "Indexed"
    } else {
        index_phase_label(job)
    };
    let header = row()
        .w_full()
        .items_center()
        .justify_between()
        .child(
            row()
                .items_center()
                .gap(6.0)
                .child(
                    el().size(7.0, 7.0)
                        .radius(3.5)
                        .fill(if active { accent } else { muted }),
                )
                .child(
                    text(phase_label)
                        .font(TextStyle::new(12.5, 650.0))
                        .color(fg),
                ),
        )
        .child(
            text(format_duration(job.duration_secs))
                .font(TextStyle::new(11.5, 600.0))
                .color(fg),
        );
    content = content.child(header);
    let album_text = if job.album_name.trim().is_empty() {
        job.album_hash.clone()
    } else {
        job.album_name.clone()
    };
    content = content.child(
        text(album_text)
            .max_w(240.0)
            .truncate()
            .font(TextStyle::new(11.0, 500.0))
            .color(muted),
    );
    if let Some(current) = &job.current {
        content = content.child(
            text(current.clone())
                .max_w(240.0)
                .truncate()
                .font(TextStyle::new(10.5, 450.0))
                .color(muted),
        );
    }
    if job.nested {
        content = content.child(
            row()
                .w_full()
                .items_center()
                .justify_between()
                .child(
                    text("Albums passed")
                        .font(TextStyle::new(11.5, 500.0))
                        .color(fg),
                )
                .child(
                    text(format!("{} / {}", job.albums_done, job.albums_total))
                        .font(TextStyle::new(11.5, 600.0))
                        .color(fg),
                ),
        );
    }
    content = content.child(
        row()
            .w_full()
            .items_center()
            .justify_between()
            .child(
                text("Media passed")
                    .font(TextStyle::new(11.5, 500.0))
                    .color(fg),
            )
            .child(
                text(format!("{} / {}", job.files_done, job.files_total))
                    .font(TextStyle::new(11.5, 600.0))
                    .color(fg),
            ),
    );
    let divider = el().w_full().h(1.0).fill(oklcha(0.5, 0.0, 0.0, 0.14));
    content = content.child(divider);
    content = content.child(
        row()
            .w_full()
            .items_center()
            .justify_between()
            .child(text("Media").font(TextStyle::new(11.5, 550.0)).color(fg))
            .child(index_delta_cell(
                job.existing_media,
                job.new_media,
                job.deleted_media,
                fg,
                green,
                red,
            )),
    );
    content = content.child(
        row()
            .w_full()
            .items_center()
            .justify_between()
            .child(text("Albums").font(TextStyle::new(11.5, 550.0)).color(fg))
            .child(index_delta_cell(
                job.existing_albums,
                job.new_albums,
                job.deleted_albums,
                fg,
                green,
                red,
            )),
    );
    if active && s.index_active.len() > 1 {
        content = content.child(
            text(format!("{} index jobs running", s.index_active.len()))
                .font(TextStyle::new(10.5, 500.0))
                .color(muted),
        );
    }
    Some(
        col()
            .key("index-details-panel")
            .transition(Transition::offset(0.0, -6.0).combined(Transition::opacity()))
            .transition_motion(
                Curve::tween(0.16, Easing::EASE_OUT),
                Curve::tween(0.12, Easing::EASE_OUT),
            )
            .anchored("index-refresh-fab", Side::Left, Align::End, 8.0)
            .w(272.0)
            .padding(12.0)
            .radius(14.0)
            .backdrop_blur(18.0)
            .fill(panel_bg)
            .border(1.0, oklcha(0.5, 0.0, 0.0, 0.16))
            .shadow(12.0, 30.0, oklcha(0.0, 0.0, 0.0, 0.35))
            .child(content),
    )
}

fn new_media_overlay(s: &AppState, dark: bool, accent: rune::Color) -> Option<El> {
    let added = s.pending_new_count;
    let removed = s.pending_deleted_count;
    if (added <= 0 && removed <= 0) || !s.is_scrolled() {
        return None;
    }
    let mut parts = Vec::new();
    if added > 0 {
        parts.push(if added == 1 {
            "1 new media".to_string()
        } else {
            format!("{added} new media")
        });
    }
    if removed > 0 {
        parts.push(format!("{removed} removed"));
    }
    let label = parts.join(" · ");
    let fg = if dark {
        oklch(0.97, 0.003, 265.0)
    } else {
        oklch(0.16, 0.005, 265.0)
    };
    let red = if dark {
        oklch(0.70, 0.19, 25.0)
    } else {
        oklch(0.52, 0.19, 25.0)
    };
    let fill = if dark {
        oklcha(0.18, 0.004, 265.0, 0.78)
    } else {
        oklcha(0.98, 0.002, 265.0, 0.86)
    };
    let hover_fill = if dark {
        oklcha(0.24, 0.004, 265.0, 0.88)
    } else {
        oklcha(0.94, 0.002, 265.0, 0.92)
    };
    let mut button = row()
        .key("new-media-button")
        .no_window_drag()
        .role("button")
        .label(format!("Show {label}"))
        .focusable(true)
        .hit()
        .h(34.0)
        .px(14.0)
        .gap(8.0)
        .items_center()
        .radius(17.0)
        .backdrop_blur(18.0)
        .fill(fill)
        .hover_fill(hover_fill)
        .press_fill(subtle_press_fill(dark))
        .border(1.0, accent)
        .hover_border(accent.brightness(1.12))
        .shadow(8.0, 20.0, oklcha(0.0, 0.0, 0.0, 0.30))
        .on_press(|s: &mut AppState, tx: &mut Tx| s.show_new_media(tx))
        .child(rune::icon(&REFRESH_ICON, 14.0).color(accent).a11y_hidden());
    if added > 0 {
        let new_label = if added == 1 {
            "1 new media".to_string()
        } else {
            format!("{added} new media")
        };
        button = button.child(text(new_label).font(TextStyle::new(12.0, 650.0)).color(fg));
    }
    if removed > 0 {
        button = button.child(
            text(format!("-{removed} removed"))
                .font(TextStyle::new(12.0, 650.0))
                .color(red),
        );
    }
    let button = smooth_interactive(button);
    Some(
        row()
            .key("new-media-overlay")
            .no_window_drag()
            .pin(Some(0.0), Some(TITLEBAR_H + 10.0), Some(0.0), None)
            .justify_center()
            .items_center()
            .child(button)
            .transition(Transition::offset(0.0, -8.0).combined(Transition::opacity()))
            .transition_motion(
                Curve::tween(0.18, Easing::EASE_OUT),
                Curve::tween(0.14, Easing::EASE_OUT),
            ),
    )
}

fn nested_switch_el(s: &AppState, dark: bool, accent: rune::Color, key: &str, label: &str) -> El {
    let fg = if dark {
        oklch(0.96, 0.003, 265.0)
    } else {
        oklch(0.16, 0.005, 265.0)
    };
    let muted = if dark {
        oklch(0.70, 0.008, 265.0)
    } else {
        oklch(0.44, 0.008, 265.0)
    };
    let control_fill = if dark {
        oklcha(0.8, 0.0, 0.0, 0.10)
    } else {
        oklcha(0.1, 0.0, 0.0, 0.08)
    };
    let control_border = oklcha(0.5, 0.0, 0.0, 0.16);
    smooth_interactive(
        row()
            .key(key.to_string())
            .no_window_drag()
            .role("switch")
            .label("Show nested media")
            .checked(s.nested)
            .focusable(true)
            .hit()
            .h(30.0)
            .px(8.0)
            .gap(6.0)
            .items_center()
            .radius(8.0)
            .fill(control_fill)
            .hover_fill(control_hover_fill(dark))
            .press_fill(control_press_fill(dark))
            .border(1.0, control_border)
            .hover_border(control_hover_border(dark))
            .hover_group()
            .on_press(|s: &mut AppState, tx: &mut Tx| s.toggle_nested(tx))
            .child(
                text(label)
                    .font(TextStyle::new(11.5, 550.0))
                    .color(if s.nested { fg } else { muted })
                    .group_color(fg),
            )
            .child(
                row()
                    .size(28.0, 16.0)
                    .radius(8.0)
                    .fill(if s.nested {
                        accent
                    } else if dark {
                        oklcha(0.5, 0.0, 0.0, 0.30)
                    } else {
                        oklcha(0.3, 0.0, 0.0, 0.22)
                    })
                    .child(
                        el().absolute(if s.nested { 14.0 } else { 2.0 }, 2.0)
                            .size(12.0, 12.0)
                            .radius(6.0)
                            .fill(oklch(1.0, 0.0, 0.0)),
                    ),
            ),
    )
}

fn empty_album_link(child: &BreadcrumbChild, index: usize, dark: bool, accent: rune::Color) -> El {
    let key = child
        .alias
        .as_deref()
        .filter(|alias| !alias.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| child.hash.clone());
    let label = if child.label.trim().is_empty() {
        child.hash.clone()
    } else {
        child.label.clone()
    };
    let nav_key = key.clone();
    let tab_key = key.clone();
    let window_key = key;
    let transparent = oklcha(0.5, 0.0, 0.0, 0.0);
    smooth_interactive(
        row()
            .key(format!("empty-subalbum-{index}-{window_key}"))
            .no_window_drag()
            .role("button")
            .label(format!("Open {label}"))
            .focusable(true)
            .hit()
            .h(30.0)
            .px(10.0)
            .gap(5.0)
            .items_center()
            .radius(8.0)
            .fill(transparent)
            .hover_fill(subtle_hover_fill(dark))
            .press_fill(subtle_press_fill(dark))
            .hover_group()
            .on_press(move |s: &mut AppState, tx: &mut Tx| s.navigate_breadcrumb(&nav_key, tx))
            .on_middle_press(move |s: &mut AppState, tx: &mut Tx| {
                s.open_album_new_tab(&tab_key, tx)
            })
            .on_press_with(rune::Mods::SHIFT, move |s: &mut AppState, tx: &mut Tx| {
                s.open_album_new_window(&window_key, tx)
            })
            .child(
                text(label)
                    .max_w(220.0)
                    .truncate()
                    .font(TextStyle::new(12.0, 550.0))
                    .color(accent)
                    .group_color(accent),
            )
            .child(
                rune::icon(&rune_kit::glyphs::CHEVRON_RIGHT, 9.0)
                    .color(accent)
                    .group_color(accent)
                    .a11y_hidden(),
            ),
    )
}

fn empty_state(s: &AppState, dark: bool, accent: rune::Color) -> El {
    let fg = if dark {
        oklch(0.96, 0.003, 265.0)
    } else {
        oklch(0.16, 0.005, 265.0)
    };
    let muted = if dark {
        oklch(0.70, 0.008, 265.0)
    } else {
        oklch(0.44, 0.008, 265.0)
    };
    let children = s
        .breadcrumbs
        .last()
        .map(|crumb| crumb.children.as_slice())
        .unwrap_or(&[]);
    let nested_offers_media = !s.nested && (album_has_subalbums(s) || s.album_nested_media > 0);
    let indexing = s.album_info_loaded && !s.album_indexed;
    let mut content = col()
        .key("empty-content")
        .items_center()
        .gap(10.0)
        .max_w(560.0);
    if let Some(err) = &s.media_error {
        content = content
            .child(
                text("Could not load media")
                    .font(TextStyle::new(15.0, 650.0))
                    .color(fg),
            )
            .child(
                text(err.clone())
                    .max_w(520.0)
                    .font(TextStyle::new(12.0, 450.0))
                    .color(muted),
            );
    } else if !s.media_loaded {
        content = content.child(
            text(if s.started {
                "Loading media…"
            } else {
                "Connecting…"
            })
            .font(TextStyle::new(14.0, 450.0))
            .color(muted),
        );
    } else if indexing {
        content = content
            .child(
                text("Indexing media…")
                    .font(TextStyle::new(15.0, 650.0))
                    .color(fg),
            )
            .child(
                text("The album is being indexed. Media will appear automatically.")
                    .font(TextStyle::new(12.0, 450.0))
                    .color(muted),
            );
    } else if s.filters.active_count() > 0 || s.show_hidden {
        content = content
            .child(
                text("No media matches filters")
                    .font(TextStyle::new(15.0, 650.0))
                    .color(fg),
            )
            .child(
                text("Adjust the filters in the Filter panel to show more media.")
                    .font(TextStyle::new(12.0, 450.0))
                    .color(muted),
            );
    } else if nested_offers_media {
        content = content
            .child(
                text("No direct media")
                    .font(TextStyle::new(15.0, 650.0))
                    .color(fg),
            )
            .child(
                text("Turn on Nested to include media from subalbums.")
                    .font(TextStyle::new(12.0, 450.0))
                    .color(muted),
            )
            .child(row().pt(2.0).child(nested_switch_el(
                s,
                dark,
                accent,
                "empty-nested-toggle",
                "Show nested media",
            )));
    } else {
        content = content
            .child(
                text("No media in this album")
                    .font(TextStyle::new(15.0, 650.0))
                    .color(fg),
            )
            .child(
                text(if s.album_info_loaded && s.album_indexed {
                    "The album is indexed and contains no media."
                } else {
                    "Nothing to show here yet."
                })
                .font(TextStyle::new(12.0, 450.0))
                .color(muted),
            );
    }
    if s.media_loaded && s.media_error.is_none() && !indexing && !children.is_empty() {
        let mut links = row().flex_wrap().justify_center().gap(6.0);
        for (index, child) in children.iter().enumerate() {
            links = links.child(empty_album_link(child, index, dark, accent));
        }
        content = content.child(
            col()
                .items_center()
                .gap(4.0)
                .pt(6.0)
                .child(
                    text("Subalbums")
                        .font(TextStyle::new(11.0, 650.0))
                        .color(muted),
                )
                .child(links)
                .child(
                    text(
                        "Click to open · middle-click for a new tab · Shift+click for a new window",
                    )
                    .font(TextStyle::new(11.0, 450.0))
                    .color(muted),
                ),
        );
    }
    col()
        .key("empty")
        .w_full()
        .grow(1.0)
        .pt(TITLEBAR_H)
        .center()
        .child(content)
}

fn debug_hud(s: &AppState, dark: bool) -> El {
    let fg = if dark {
        oklch(0.95, 0.003, 265.0)
    } else {
        oklch(0.18, 0.005, 265.0)
    };
    let capsule_bg = if dark {
        oklcha(0.10, 0.004, 265.0, 0.55)
    } else {
        oklcha(0.98, 0.002, 265.0, 0.62)
    };
    let capsule_border = oklcha(0.5, 0.0, 0.0, 0.14);
    let fps = s.fps.lock().ok().and_then(|meter| meter.active_fps());
    let fps_text = match fps {
        Some(fps) => format!("{fps:.0} fps · {:.1} ms", 1000.0 / fps),
        None => "idle".to_string(),
    };
    let items_text = if s.total > 0 {
        format!("{} / {} items", s.items.len(), s.total)
    } else {
        format!("{} items", s.items.len())
    };
    let status_text = if s.media_error.is_some() && !s.status.trim().is_empty() {
        format!("{} · {}", items_text, s.status.trim())
    } else if s.page_in_flight {
        format!("{} · loading page {}", items_text, s.next_page.max(1))
    } else if s.next_page > 1 {
        format!("{} · page {}", items_text, s.next_page - 1)
    } else {
        items_text
    };
    let status_capsule = row()
        .key("debug-status-capsule")
        .h(28.0)
        .px(12.0)
        .center()
        .radius(14.0)
        .backdrop_blur(18.0)
        .fill(capsule_bg)
        .border(1.0, capsule_border)
        .child(
            text(status_text)
                .max_w(520.0)
                .truncate()
                .font(TextStyle::new(11.0, 500.0))
                .color(fg),
        );
    let fps_capsule = row()
        .key("debug-fps-capsule")
        .h(28.0)
        .px(12.0)
        .center()
        .radius(14.0)
        .backdrop_blur(18.0)
        .fill(capsule_bg)
        .border(1.0, capsule_border)
        .child(text(fps_text).font(TextStyle::new(11.0, 600.0)).color(fg));
    row()
        .key("debug-hud")
        .pin(Some(0.0), None, Some(0.0), Some(14.0))
        .h(28.0)
        .justify_center()
        .items_center()
        .gap(8.0)
        .no_window_drag()
        .child(status_capsule)
        .child(fps_capsule)
}

fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let win = cx.window_size();
    let insets = cx.chrome_insets();
    if insets.leading > s.titlebar_leading_inset.get() {
        s.titlebar_leading_inset.set(insets.leading);
    }
    if insets.trailing > s.titlebar_trailing_inset.get() {
        s.titlebar_trailing_inset.set(insets.trailing);
    }
    let leading_inset = s.titlebar_leading_inset.get();
    #[cfg(target_os = "windows")]
    let default_trailing_inset = Titlebar::CAPTION_BUTTON_WIDTH * 3.0;
    #[cfg(not(target_os = "windows"))]
    let default_trailing_inset = 0.0;
    let trailing_inset = s.titlebar_trailing_inset.get().max(default_trailing_inset);
    s.viewport_w.set(win.0);
    s.viewport_h.set(win.1 - TITLEBAR_H);
    s.scale.set(cx.env().scale.max(1.0));
    let dark = cx.system_dark();
    let fg = if dark {
        oklch(0.96, 0.003, 265.0)
    } else {
        oklch(0.16, 0.005, 265.0)
    };
    cx.caption_color(fg);
    let hide_titlebar = s.titlebar_hidden;
    cx.set_titlebar(Titlebar::new(TITLEBAR_H).controls(!hide_titlebar));
    let accent = cx.accent();
    let horizontal = s.is_horizontal();
    let has_breadcrumbs = !s.breadcrumbs.is_empty();
    let breadcrumbs_in_titlebar =
        show_titlebar_breadcrumbs(s, win.0, leading_inset, trailing_inset);
    let in_content_breadcrumbs = has_breadcrumbs && !breadcrumbs_in_titlebar;
    let top_pad = if horizontal {
        TITLEBAR_H
    } else if in_content_breadcrumbs {
        0.0
    } else {
        TITLEBAR_H
    };
    let bg = if dark {
        oklch(0.145, 0.005, 265.0)
    } else {
        oklch(0.985, 0.002, 265.0)
    };
    let body = if s.items.is_empty() {
        empty_state(s, dark, accent)
    } else {
        let version = s.layout.version;
        match s.mode {
            LayoutMode::Justified => {
                if s.orientation == Orientation::Horizontal {
                    row()
                        .key("justified-h")
                        .h_full()
                        .pt(top_pad)
                        .pb(PAD_X)
                        .pl(PAD_X)
                        .pr(PAD_X)
                        .virtual_cols(
                            s.layout.rows.len(),
                            s.target_size + GAP,
                            |_: &AppState, i| format!("jc-{i}").into(),
                            move |s: &AppState, i| build_justified_col(s, i),
                        )
                        .virtual_row_heights(|s: &AppState, i| {
                            s.layout
                                .rows
                                .get(i)
                                .map_or(s.target_size + GAP, |r| r.total_h)
                        })
                        .virtual_row_heights_version(version)
                        .virtual_rows_version(version)
                        .virtual_overscan(2.0, 0.5)
                        .virtual_fill(VirtualFill::Lazy)
                } else {
                    col()
                        .key("justified")
                        .w_full()
                        .px(PAD_X)
                        .pt(top_pad)
                        .pb(PAD_X)
                        .growth(GrowthSpec::default())
                        .virtual_rows_key_with(
                            s.layout.rows.len(),
                            s.target_size + GAP,
                            |_: &AppState, i, emit| emit(&format!("row-{i}")),
                            move |s: &AppState, i| build_justified_row(s, i),
                        )
                        .virtual_row_heights(|s: &AppState, i| {
                            s.layout
                                .rows
                                .get(i)
                                .map_or(s.target_size + GAP, |r| r.total_h)
                        })
                        .virtual_row_heights_version(version)
                        .virtual_rows_version(version)
                        .virtual_overscan(2.0, 0.5)
                        .virtual_fill(VirtualFill::Lazy)
                }
            }
            LayoutMode::Masonry => {
                if s.orientation == Orientation::Horizontal {
                    row()
                        .key("masonry-h")
                        .h_full()
                        .pt(top_pad)
                        .pb(PAD_X)
                        .pl(PAD_X)
                        .pr(PAD_X)
                        .virtual_cols(
                            s.layout.strips.len(),
                            MASONRY_BAND_W,
                            |_: &AppState, i| format!("hb-{i}").into(),
                            move |s: &AppState, i| build_horizontal_band(s, i),
                        )
                        .virtual_row_heights(|s: &AppState, i| {
                            s.layout.strips.get(i).map_or(MASONRY_BAND_W, |st| st.h)
                        })
                        .virtual_row_heights_version(version)
                        .virtual_rows_version(version)
                        .virtual_overscan(2.0, 0.5)
                        .virtual_fill(VirtualFill::Lazy)
                } else {
                    col()
                        .key("masonry")
                        .w_full()
                        .px(PAD_X)
                        .pt(top_pad)
                        .pb(PAD_X)
                        .growth(GrowthSpec::default())
                        .virtual_rows_key_with(
                            s.layout.strips.len(),
                            MASONRY_STRIP_H,
                            |_: &AppState, i, emit| emit(&format!("m-{i}")),
                            move |s: &AppState, i| build_masonry_strip(s, i),
                        )
                        .virtual_row_heights(|s: &AppState, i| {
                            s.layout.strips.get(i).map_or(MASONRY_STRIP_H, |st| st.h)
                        })
                        .virtual_row_heights_version(version)
                        .virtual_rows_version(version)
                        .virtual_overscan(2.0, 0.5)
                        .virtual_fill(VirtualFill::Lazy)
                }
            }
        }
    };
    let active_backdrop = cx.window_backdrop();
    let root_bg = if active_backdrop.is_active() {
        oklcha(0.0, 0.0, 0.0, 0.0)
    } else if dark {
        oklch(0.0, 0.0, 0.0)
    } else {
        oklch(1.0, 0.0, 0.0)
    };
    let _ = bg;
    let scroll_content = if !horizontal && in_content_breadcrumbs {
        col()
            .key("scroll-content")
            .w_full()
            .child(
                row()
                    .w_full()
                    .pt(TITLEBAR_H + 2.0)
                    .pl(PAD_X - 4.0)
                    .child(breadcrumb_bar(s, dark, false)),
            )
            .child(body)
    } else {
        body
    };
    let scroll = if horizontal {
        row()
            .key("scroll")
            .w_full()
            .grow(1.0)
            .min_w(0.0)
            .min_h(0.0)
            .scroll_x()
            .scroll_x_wheel(true)
            .on_scroll_offset_state(|s: &mut AppState, pos, tx| {
                let old_x = s.scroll_x.get();
                let old_y = s.scroll_y.get();
                s.scroll_x.set(pos.offset[0]);
                s.scroll_y.set(pos.offset[1]);
                if (old_x - pos.offset[0]).abs() > 0.01 || (old_y - pos.offset[1]).abs() > 0.01 {
                    s.session_dirty = true;
                    s.breadcrumb_scrolled_hidden = true;
                    s.breadcrumb_reveal_until = None;
                    s.breadcrumb_bar_hover = false;
                    s.breadcrumb_menu = None;
                }
                let delta_x = pos.offset[0] - old_x;
                if delta_x > 0.01 {
                    if !s.titlebar_hidden {
                        s.titlebar_hidden = true;
                        s.settings_open = false;
                        s.sort_open = false;
                        s.filter_open = false;
                        s.filter_resolution_open = false;
                        s.filter_ratio_open = false;
                        s.breadcrumb_menu = None;
                        tx.animated();
                    }
                } else if delta_x < -0.01 && s.titlebar_hidden {
                    s.titlebar_hidden = false;
                    tx.animated();
                }
                if s.titlebar_scrolled {
                    s.titlebar_scrolled = false;
                }
            })
            .child(scroll_content)
    } else {
        col()
            .key("scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .on_scroll_offset_state(|s: &mut AppState, pos, tx| {
                let old_x = s.scroll_x.get();
                let old_y = s.scroll_y.get();
                s.scroll_x.set(pos.offset[0]);
                s.scroll_y.set(pos.offset[1]);
                if (old_x - pos.offset[0]).abs() > 0.01 || (old_y - pos.offset[1]).abs() > 0.01 {
                    s.session_dirty = true;
                }
                let delta_y = pos.offset[1] - old_y;
                if delta_y > 0.01 {
                    if !s.titlebar_hidden {
                        s.titlebar_hidden = true;
                        s.settings_open = false;
                        s.sort_open = false;
                        s.filter_open = false;
                        s.filter_resolution_open = false;
                        s.filter_ratio_open = false;
                        s.breadcrumb_menu = None;
                        tx.animated();
                    }
                } else if delta_y < -0.01 && s.titlebar_hidden {
                    s.titlebar_hidden = false;
                    tx.animated();
                }
                let scrolled = pos.offset[1] > 0.5;
                if s.titlebar_scrolled != scrolled {
                    s.titlebar_scrolled = scrolled;
                    tx.animated();
                }
            })
            .child(scroll_content)
    };
    let scroll = scroll
        .accepts_payload(|s: &AppState, payload| {
            payload
                .downcast_ref::<TabDragPayload>()
                .is_some_and(|payload| payload.source_window == s.window_key)
        })
        .on_payload_drop(|s: &mut AppState, payload, point, tx: &mut Tx| {
            let Some(payload) = payload.downcast_ref::<TabDragPayload>() else {
                return;
            };
            if payload.source_window != s.window_key {
                return;
            }
            let screen = s.screen_point_for_window(point.window_x, point.window_y);
            s.tab_drop_hover = None;
            s.detach_tab_to_new_window(payload.source_tab_id, screen, tx);
        });
    let mut root = col().w_full().h_full().fill(root_bg).child(scroll);
    if horizontal && in_content_breadcrumbs {
        root = root.child(
            el().key("breadcrumb-zone")
                .pin(Some(0.0), Some(TITLEBAR_H), Some(0.0), None)
                .h(72.0)
                .on_hover_change(|s: &mut AppState, inside, tx: &mut Tx| {
                    if inside {
                        s.breadcrumb_zone_hover = true;
                        s.reveal_horizontal_breadcrumbs();
                    } else {
                        s.breadcrumb_zone_hover = false;
                        if !s.breadcrumb_bar_hover && s.breadcrumb_menu.is_none() {
                            s.breadcrumb_reveal_until = None;
                        }
                    }
                    tx.instant();
                }),
        );
        let visible = s.horizontal_breadcrumbs_visible();
        root = root.child(
            breadcrumb_bar(s, dark, true)
                .opacity(if visible { 1.0 } else { 0.0 })
                .opacity_motion(Curve::tween(UI_MOTION_SECS, Easing::EASE_OUT))
                .on_hover_change(|s: &mut AppState, inside, tx: &mut Tx| {
                    if inside {
                        s.breadcrumb_bar_hover = true;
                        s.reveal_horizontal_breadcrumbs();
                    } else {
                        s.breadcrumb_bar_hover = false;
                        if !s.breadcrumb_zone_hover && s.breadcrumb_menu.is_none() {
                            s.breadcrumb_reveal_until = None;
                        }
                    }
                    tx.instant();
                })
                .pin(Some(PAD_X), Some(TITLEBAR_H + 6.0), None, None),
        );
    }
    root = root.child(titlebar(
        s,
        dark,
        leading_inset,
        trailing_inset,
        accent,
        active_backdrop.is_active(),
        !horizontal && s.titlebar_scrolled && !s.titlebar_hidden,
        breadcrumbs_in_titlebar,
    ));
    if !hide_titlebar && let Some(fab) = scroll_to_start_fab(s, dark, accent, horizontal) {
        root = root.child(fab);
    }
    if !hide_titlebar {
        root = root.child(index_refresh_fab(s, dark, accent));
        if let Some(panel) = index_details_panel(s, dark, accent) {
            root = root.child(panel);
        }
    }
    if let Some(overlay) = new_media_overlay(s, dark, accent) {
        root = root.child(overlay);
    }
    if s.show_debug {
        root = root.child(debug_hud(s, dark));
    }
    if s.settings_open {
        root = root.child(settings_panel(s, dark, accent));
    }
    if s.sort_open {
        root = root.child(sort_panel(s, dark, accent));
    }
    if s.filter_open {
        root = root.child(filter_panel(s, dark, accent));
    }
    if let Some(menu) = breadcrumb_menu(s, dark) {
        root = root.child(menu);
    }
    if let Some(menu) = media_context_menu(s, dark, accent) {
        root = root.child(menu);
    }
    let root = root.on_button(|s: &mut AppState, button: PointerButton, tx: &mut Tx| match button {
        PointerButton::Back => {
            s.navigate_history_back(tx);
            true
        }
        PointerButton::Forward => {
            s.navigate_history_forward(tx);
            true
        }
        _ => false,
    });
    root.hover_motion_within(
        Curve::tween(UI_MOTION_SECS, Easing::EASE_OUT),
        Curve::tween(UI_MOTION_SECS, Easing::EASE_OUT),
    )
}

fn on_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    match &ev.key {
        Key::Command(ch) if !ev.mods.alt => {
            let ch = ch.to_ascii_lowercase();
            match (ch, ev.mods.shift) {
                ('r', false) => {
                    s.reload_album(tx);
                    return true;
                }
                ('w', false) => {
                    s.close_tab(s.active_tab, tx);
                    return true;
                }
                ('w', true) => {
                    s.close_current_window(tx);
                    return true;
                }
                ('t', false) => {
                    s.new_default_tab(tx);
                    return true;
                }
                ('t', true) => {
                    s.restore_closed_item(tx);
                    return true;
                }
                ('d', false) => {
                    s.duplicate_current_tab(tx);
                    return true;
                }
                _ => {}
            }
        }
        Key::Left
            if ev.mods.alt && !ev.mods.ctrl && !ev.mods.cmd && !ev.mods.shift && !ev.mods.logo =>
        {
            s.navigate_history_back(tx);
            return true;
        }
        Key::Right
            if ev.mods.alt && !ev.mods.ctrl && !ev.mods.cmd && !ev.mods.shift && !ev.mods.logo =>
        {
            s.navigate_history_forward(tx);
            return true;
        }
        Key::BrowserBack => {
            s.navigate_history_back(tx);
            return true;
        }
        Key::BrowserForward => {
            s.navigate_history_forward(tx);
            return true;
        }
        _ => {}
    }
    if tx.text_focused() {
        return false;
    }
    match &ev.key {
        Key::Escape
            if s.settings_open
                || s.sort_open
                || s.filter_open
                || s.breadcrumb_menu.is_some() =>
        {
            if s.filter_resolution_open || s.filter_ratio_open {
                s.filter_resolution_open = false;
                s.filter_ratio_open = false;
            } else {
                s.settings_open = false;
                s.card_size_hover = false;
                s.sort_open = false;
                s.filter_open = false;
            }
            s.breadcrumb_menu = None;
            tx.instant();
            true
        }
        Key::Text(ch) if ch == "1" => {
            s.mode = LayoutMode::Justified;
            s.session_dirty = true;
            true
        }
        Key::Text(ch) if ch == "2" => {
            s.mode = LayoutMode::Masonry;
            s.session_dirty = true;
            true
        }
        Key::Text(ch) if ch == "d" => {
            s.toggle_debug();
            true
        }
        Key::Text(ch) if ch == "b" => {
            s.window_backdrop = match s.window_backdrop {
                WindowBackdrop::Mica => WindowBackdrop::Acrylic,
                WindowBackdrop::Acrylic => WindowBackdrop::None,
                WindowBackdrop::None => WindowBackdrop::Mica,
                other => {
                    let _ = other;
                    WindowBackdrop::Mica
                }
            };
            s.session_dirty = true;
            tx.set_window_backdrop(s.window_backdrop);
            true
        }
        _ => false,
    }
}

fn fresh_tab_session(album: &str) -> TabSession {
    let mode = match std::env::var("WEPICS_MODE").as_deref() {
        Ok("masonry") => "masonry",
        _ => "justified",
    };
    let orientation = match std::env::var("WEPICS_ORIENTATION").as_deref() {
        Ok("horizontal") => "horizontal",
        _ => "vertical",
    };
    let fit_mode = match std::env::var("WEPICS_FIT").as_deref() {
        Ok("strict") => "strict",
        _ => "fill",
    };
    let target_size = std::env::var("WEPICS_SIZE")
        .ok()
        .and_then(|value| value.parse::<f32>().ok())
        .unwrap_or(DEFAULT_TARGET)
        .clamp(CARD_MIN_SIZE, CARD_MAX_SIZE);
    TabSession {
        album: album.to_string(),
        album_display: album.to_string(),
        mode: mode.to_string(),
        orientation: orientation.to_string(),
        fit_mode: fit_mode.to_string(),
        target_size,
        sort: "-date".to_string(),
        nested: false,
        filters: FilterState::default(),
        history: NavigationHistory::default(),
        scroll_x: 0.0,
        scroll_y: 0.0,
        breadcrumbs: Vec::new(),
    }
}

fn fresh_window_session(key: String, album: &str) -> WindowSession {
    WindowSession {
        key,
        placement: None,
        active_tab: 0,
        tabs: vec![fresh_tab_session(album)],
        backdrop: Some(backdrop_name(initial_backdrop()).to_string()),
    }
}

fn normalize_loaded_windows(
    windows: &mut Vec<WindowSession>,
    active_window: &mut Option<String>,
    default_album: &str,
) {
    if windows.is_empty() {
        windows.push(fresh_window_session("main".to_string(), default_album));
        *active_window = Some("main".to_string());
        return;
    }
    let mut used = HashSet::new();
    for (index, window) in windows.iter_mut().enumerate() {
        let mut key = window.key.trim().to_string();
        if key.is_empty() {
            key = format!("win-{}", index + 1);
        }
        while used.contains(&key) {
            key = format!("win-{}-{}", index + 1, used.len() + 1);
        }
        used.insert(key.clone());
        window.key = key;

        window.tabs.retain(|tab| !tab.album.trim().is_empty());
        if window.tabs.is_empty() {
            window.tabs.push(fresh_tab_session(default_album));
        }
        for tab in &mut window.tabs {
            tab.album = tab.album.trim().to_string();
            if tab.album_display.trim().is_empty() {
                tab.album_display = tab.album.clone();
            }
            if tab.mode.trim().is_empty() {
                tab.mode = "justified".to_string();
            }
            if tab.orientation.trim().is_empty() {
                tab.orientation = "vertical".to_string();
            }
            if tab.fit_mode.trim().is_empty() {
                tab.fit_mode = "fill".to_string();
            }
            if tab.sort.trim().is_empty() {
                tab.sort = "-date".to_string();
            }
            tab.filters = tab.filters.clone().normalized();
            if !tab.target_size.is_finite() || tab.target_size <= 0.0 {
                tab.target_size = DEFAULT_TARGET;
            } else {
                tab.target_size = tab.target_size.clamp(CARD_MIN_SIZE, CARD_MAX_SIZE);
            }
            tab.scroll_x = if tab.scroll_x.is_finite() {
                tab.scroll_x.max(0.0)
            } else {
                0.0
            };
            tab.scroll_y = if tab.scroll_y.is_finite() {
                tab.scroll_y.max(0.0)
            } else {
                0.0
            };
        }
        if window.active_tab >= window.tabs.len() {
            window.active_tab = 0;
        }
        if window
            .backdrop
            .as_deref()
            .map(str::trim)
            .is_none_or(str::is_empty)
        {
            window.backdrop = Some(backdrop_name(initial_backdrop()).to_string());
        }
    }
    let valid_active = active_window
        .as_deref()
        .is_some_and(|key| used.contains(key));
    if !valid_active {
        *active_window = Some(windows[0].key.clone());
    }
}

fn build_window_app(
    shared: Arc<AppShared>,
    window_session: WindowSession,
    key: &str,
    position: Option<(i32, i32)>,
) -> App<AppState> {
    let backdrop = window_session
        .backdrop
        .as_deref()
        .map(parse_backdrop)
        .unwrap_or_else(initial_backdrop);
    let placement = window_session.placement.clone();
    let initial_tab = window_session
        .tabs
        .get(window_session.active_tab)
        .or_else(|| window_session.tabs.first());
    let initial_album = initial_tab
        .map(|tab| {
            if tab.album_display.trim().is_empty() {
                tab.album.trim()
            } else {
                tab.album_display.trim()
            }
        })
        .filter(|display| !display.is_empty())
        .unwrap_or_else(|| shared.connection.initial_album.trim());
    let initial_title = format!("{initial_album} • Wepics");
    let spec = AppSpec {
        min_size: Some((720.0, 480.0)),
        poll: Some(poll),
        on_key: Some(on_key),
        setup: Some(|s: &mut AppState, waker: Waker| {
            s.cache = Some(ImageCache::new(waker));
        }),
        ..AppSpec::new(initial_title, (1280.0, 840.0), || unreachable!(), view)
    };
    let fps = Arc::new(Mutex::new(FpsMeter::new()));
    let fps_hook = fps.clone();
    let mut app = App::new(spec)
        .titlebar(Titlebar::new(TITLEBAR_H))
        .transparent(true)
        .window_backdrop(backdrop)
        .on_frame_presented(move |_| {
            if let Ok(mut meter) = fps_hook.lock() {
                meter.tick();
            }
        })
        .on_placement(on_placement)
        .on_focus(on_focus)
        .on_close(on_close)
        .on_quit(on_quit)
        .window_key(key.to_string());
    if let Some(placement) = placement {
        let placement: rune::WindowPlacement = placement.into();
        app = app.window_placement(placement);
    } else if let Some(position) = position {
        app = app.window_options(
            WindowOptions::default()
                .position(position)
                .transparent(true),
        );
    }
    let state_handle = app.handle();
    app.init(move || AppState::new(shared, window_session, state_handle, fps))
}

fn open_window_session(
    shared: Arc<AppShared>,
    window_session: WindowSession,
    position: Option<(i32, i32)>,
    focus: bool,
) {
    let key = window_session.key.clone();
    shared.sync_window(window_session.clone());
    let app = build_window_app(shared, window_session, &key, position);
    let handle = rune::open_window(WindowSpec::from_app(key, app));
    if focus {
        handle.focus();
    }
}

fn open_tab_window(
    shared: Arc<AppShared>,
    tab: TabSession,
    screen: Option<(i32, i32)>,
    backdrop: Option<String>,
) {
    let key = shared.allocate_window_key();
    let session = WindowSession {
        key,
        placement: None,
        active_tab: 0,
        tabs: vec![tab],
        backdrop,
    };
    let position = screen.map(|(x, y)| (x.saturating_sub(120), y.saturating_sub(16)));
    open_window_session(shared, session, position, true);
}

fn on_placement(s: &mut AppState, placement: rune::WindowPlacement, tx: &mut Tx) -> bool {
    s.placement = Some(SavedPlacement::from(placement));
    s.sync_window_session();
    s.shared.flush_session(false);
    tx.wake_after(Duration::from_millis(500));
    false
}

fn on_focus(s: &mut AppState, focused: bool, tx: &mut Tx) {
    if !focused {
        return;
    }
    s.shared.set_active_window(&s.window_key);
    s.save_active_tab_meta();
    s.sync_window_session();
    s.shared.flush_session(false);
    tx.wake_after(Duration::from_millis(500));
}

fn on_close(s: &mut AppState, _tx: &mut Tx) {
    s.save_active_tab();
    s.sync_window_session();
    if !rune::quitting() {
        let snapshot = s.build_window_session();
        let record_closed = !s.skip_closed_window_record;
        s.shared
            .close_window(&s.window_key, snapshot, record_closed);
    }
    s.shared.flush_session(true);
}

fn on_quit(s: &mut AppState, _tx: &mut Tx) {
    s.save_active_tab();
    s.sync_window_session();
    s.shared.flush_session(true);
}

fn main() {
    let _ = rune::set_app_icon(include_bytes!("../../site/assets/icon/app256.png").to_vec());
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
mod tests {
    use super::*;

    fn job(album: &str, key: &str) -> VideoJob {
        VideoJob {
            tab_id: 1,
            context_album: album.to_string(),
            key: key.to_string(),
            item_key: key.to_string(),
            sign_album: album.to_string(),
            media_hash: key.to_string(),
            spec: "w480".to_string(),
        }
    }

    fn video_item(
        ext: &str,
        codec: &str,
        width: i64,
        height: i64,
        size: i64,
        duration: Option<f64>,
        bitrate: Option<f64>,
    ) -> MediaItem {
        MediaItem {
            hash: "hash".into(),
            sign: "sign".into(),
            exp: 0,
            name: "clip".into(),
            ext: ext.into(),
            media_type: "video".into(),
            width,
            height,
            ratio: None,
            size,
            date: None,
            rating_level: None,
            duration,
            bitrate,
            framerate: None,
            codec: Some(codec.into()),
            tags: Vec::new(),
            hidden: false,
            album: None,
        }
    }

    fn estimate(bitrate_kbps: u32) -> TranscodeEstimateInfo {
        TranscodeEstimateInfo {
            direction: "h".into(),
            size: 240,
            width: 670,
            height: 240,
            bitrate_kbps,
        }
    }

    #[test]
    fn video_original_format_allowlist_covers_open_codecs() {
        for (ext, codec) in [
            ("mp4", "h264"),
            ("m4v", "h265"),
            ("mov", "av1"),
            ("mp4", "vp9"),
            ("webm", "vp8"),
            ("webm", "vp9"),
            ("webm", "av1"),
            ("mkv", "h264"),
            ("mkv", "h265"),
            ("mkv", "vp8"),
            ("mkv", "vp9"),
            ("mkv", "av1"),
            ("MP4", "H264"),
        ] {
            let item = video_item(ext, codec, 1000, 358, 1_000, Some(5.0), None);
            assert!(
                video_original_format_compatible(&item),
                "{ext}/{codec} should be allowed"
            );
        }
        for (ext, codec) in [
            ("webm", "h264"),
            ("avi", "h264"),
            ("mp4", "mpeg4"),
            ("mp4", ""),
            ("", "h264"),
        ] {
            let item = video_item(ext, codec, 1000, 358, 1_000, Some(5.0), None);
            assert!(
                !video_original_format_compatible(&item),
                "{ext}/{codec} should fall back to preview"
            );
        }
    }

    #[test]
    fn video_original_size_uses_next_tier_strictly() {
        let height_358 = video_item("mp4", "h264", 1000, 358, 1_000, Some(5.0), None);
        let height_360 = video_item("mp4", "h264", 1000, 360, 1_000, Some(5.0), None);
        assert!(video_original_size_eligible(&height_358, 'h', 240));
        assert!(!video_original_size_eligible(&height_360, 'h', 240));

        let width_358 = video_item("mp4", "h264", 358, 1000, 1_000, Some(5.0), None);
        let width_360 = video_item("mp4", "h264", 360, 1000, 1_000, Some(5.0), None);
        assert!(video_original_size_eligible(&width_358, 'w', 240));
        assert!(!video_original_size_eligible(&width_360, 'w', 240));

        let width_1619 = video_item("mp4", "h264", 1619, 1000, 1_000, Some(5.0), None);
        let width_1620 = video_item("mp4", "h264", 1620, 1000, 1_000, Some(5.0), None);
        assert!(video_original_size_eligible(&width_1619, 'w', 1080));
        assert!(!video_original_size_eligible(&width_1620, 'w', 1080));

        let missing = video_item("mp4", "h264", 0, 358, 1_000, Some(5.0), None);
        assert!(!video_original_size_eligible(&missing, 'w', 240));
        assert_eq!(parse_video_preview_spec("h240"), Some(('h', 240)));
        assert_eq!(parse_video_preview_spec("w480"), Some(('w', 480)));
        assert_eq!(parse_video_preview_spec("x240"), None);
        assert_eq!(parse_video_preview_spec("h0"), None);
    }

    #[test]
    fn video_original_bitrate_allows_exactly_150_percent() {
        let mut item = video_item(
            "mp4",
            "h264",
            1000,
            358,
            187_500,
            Some(1.0),
            Some(1_500_000.0),
        );
        assert!(video_original_bitrate_eligible(&item, &estimate(1_000)));
        item.bitrate = Some(1_500_001.0);
        assert!(!video_original_bitrate_eligible(&item, &estimate(1_000)));

        item.bitrate = None;
        item.size = 187_500;
        item.duration = Some(1.0);
        assert!(video_original_bitrate_eligible(&item, &estimate(1_000)));
        item.duration = None;
        assert!(!video_original_bitrate_eligible(&item, &estimate(1_000)));
        assert!(!video_original_bitrate_eligible(
            &video_item("mp4", "h264", 1000, 358, 1_000, Some(5.0), Some(1.0)),
            &estimate(0)
        ));
    }

    #[test]
    fn navigation_history_tracks_back_forward_and_drops_forward_on_push() {
        let mut history = NavigationHistory::default();
        assert!(!history.can_back());
        assert!(!history.can_forward());
        history.push("good", "port");
        history.push("port", "moe");
        assert!(history.can_back());
        assert!(!history.can_forward());
        assert_eq!(history.back("moe").as_deref(), Some("port"));
        assert_eq!(history.back("port").as_deref(), Some("good"));
        assert!(history.can_forward());
        assert_eq!(history.forward("good").as_deref(), Some("port"));
        assert_eq!(history.forward("port").as_deref(), Some("moe"));
        assert_eq!(history.back("moe").as_deref(), Some("port"));
        history.push("port", "blue");
        assert!(!history.can_forward());
        assert_eq!(
            history.back.as_slice(),
            &["good".to_string(), "port".to_string()]
        );
        assert_eq!(history.forward.len(), 0);
        history.push("blue", "blue");
        assert_eq!(
            history.back.as_slice(),
            &["good".to_string(), "port".to_string()]
        );
    }

    #[test]
    fn legacy_sort_strings_map_to_extended_sort_keys() {
        let (idx, desc, seed) = parse_sort_session("-date");
        assert_eq!(SORT_OPTIONS[idx].key, "date");
        assert!(desc);
        assert_eq!(seed, None);
        assert_eq!(sort_query_string(idx, desc, seed), "-date");

        let (idx, desc, seed) = parse_sort_session("date");
        assert_eq!(SORT_OPTIONS[idx].key, "date");
        assert!(!desc);
        assert_eq!(sort_query_string(idx, desc, seed), "date");

        let (idx, desc, seed) = parse_sort_session("name");
        assert_eq!(SORT_OPTIONS[idx].key, "name");
        assert!(!desc);
        assert_eq!(sort_query_string(idx, desc, seed), "name");

        let (idx, desc, seed) = parse_sort_session("-square");
        assert_eq!(SORT_OPTIONS[idx].key, "square");
        assert!(desc);
        assert_eq!(sort_query_string(idx, desc, seed), "-square");

        let (idx, desc, seed) = parse_sort_session("random:4242");
        assert_eq!(SORT_OPTIONS[idx].key, "random");
        assert!(!desc);
        assert_eq!(seed, Some(4242));
        assert_eq!(sort_query_string(idx, desc, seed), "random:4242");

        let (idx, desc, _seed) = parse_sort_session("random");
        assert_eq!(SORT_OPTIONS[idx].key, "random");
        assert_eq!(sort_query_string(idx, desc, Some(7)), "random:7");
    }

    #[test]
    fn titlebar_tabs_shift_left_before_right_controls() {
        // 356px centered tabs overlap right controls on a 700px titlebar.
        assert_eq!(
            titlebar_left_aligned_width(356.0, 220.0, 700.0, 0.0, 0.0),
            Some(452.0)
        );
        // Wide titlebar: centered tabs fit between left margin and controls.
        assert_eq!(
            titlebar_left_aligned_width(356.0, 220.0, 1200.0, 0.0, 0.0),
            None
        );
        // Leading inset moves the left alignment boundary.
        assert_eq!(
            titlebar_left_aligned_width(500.0, 220.0, 700.0, 40.0, 0.0),
            Some(412.0)
        );
        // Right caption/trailing inset is reserved too.
        assert_eq!(
            titlebar_left_aligned_width(356.0, 220.0, 700.0, 0.0, 100.0),
            Some(352.0)
        );
    }

    #[test]
    fn media_spec_picks_best_axis_for_card_dimensions() {
        // Regression: a very wide 2012x203 card in Justified Vertical was
        // requesting w1080; h240 covers both axes and is the right preview.
        assert_eq!(choose_media_spec(2012.0, 203.0), "h240");
        // The same aspect at a smaller size uses the width cap.
        assert_eq!(choose_media_spec(1000.0, 100.0), "w1080");
        assert_eq!(choose_media_spec(240.0, 240.0), "w240");
        // Both axes need more than the largest tier: pick the highest
        // effective resolution rather than an arbitrary axis.
        assert_eq!(choose_media_spec(3840.0, 2160.0), "h1080");
        assert_eq!(choose_media_spec(2160.0, 3840.0), "w1080");
        // Display scaling is applied before selection.
        assert_eq!(choose_media_spec(2012.0 * 1.25, 203.0 * 1.25), "h360");
        assert_eq!(choose_media_spec(0.0, 0.0), "w144");
    }

    #[test]
    fn video_source_decision_requires_all_conditions() {
        let compatible = video_item(
            "mp4",
            "h264",
            1000,
            358,
            100_000,
            Some(1.0),
            Some(1_000_000.0),
        );
        assert_eq!(
            choose_video_source(&compatible, "h240", None, false),
            VideoSourceDecision::NeedsEstimate
        );
        assert_eq!(
            choose_video_source(
                &compatible,
                "h240",
                Some(&VideoEstimateState::Pending),
                false
            ),
            VideoSourceDecision::NeedsEstimate
        );
        assert_eq!(
            choose_video_source(
                &compatible,
                "h240",
                Some(&VideoEstimateState::Ready(estimate(1_000))),
                false
            ),
            VideoSourceDecision::Original
        );
        assert_eq!(
            choose_video_source(
                &compatible,
                "h240",
                Some(&VideoEstimateState::Ready(estimate(500))),
                false
            ),
            VideoSourceDecision::Preview(VideoPreviewReason::Bitrate)
        );
        assert_eq!(
            choose_video_source(
                &compatible,
                "h240",
                Some(&VideoEstimateState::Failed),
                false
            ),
            VideoSourceDecision::Preview(VideoPreviewReason::EstimateFailed)
        );
        assert_eq!(
            choose_video_source(
                &compatible,
                "h240",
                Some(&VideoEstimateState::Ready(estimate(1_000))),
                true
            ),
            VideoSourceDecision::Preview(VideoPreviewReason::OriginalFailed)
        );

        let incompatible = video_item(
            "mkv",
            "theora",
            1000,
            358,
            100_000,
            Some(1.0),
            Some(1_000_000.0),
        );
        assert_eq!(
            choose_video_source(&incompatible, "h240", None, false),
            VideoSourceDecision::Preview(VideoPreviewReason::Format)
        );

        let too_large = video_item(
            "mp4",
            "h264",
            1000,
            360,
            100_000,
            Some(1.0),
            Some(1_000_000.0),
        );
        assert_eq!(
            choose_video_source(&too_large, "h240", None, false),
            VideoSourceDecision::Preview(VideoPreviewReason::Size)
        );
    }

    #[test]
    fn video_queue_drops_scrolled_jobs_and_cancels_inflight() {
        let queue = VideoQueue::new();
        queue.sync_visible("a", HashSet::from(["k1".to_string(), "k2".to_string()]));
        queue.enqueue(job("a", "k1"));
        queue.enqueue(job("a", "k2"));

        let first = queue.next_job();
        assert_eq!(first.key, "k1");
        let cancel = wepics_protocol::CancelHandle::new();
        assert!(queue.register_cancel(&first, cancel.clone()));

        // k1 scrolled out: its in-flight call is cancelled; k2 stays queued.
        queue.sync_visible("a", HashSet::from(["k2".to_string()]));
        assert!(cancel.is_cancelled());
        assert!(queue.is_pending("k2"));

        let second = queue.next_job();
        assert_eq!(second.key, "k2");
        let cancel2 = wepics_protocol::CancelHandle::new();
        // By the time the worker registers the handle, k2 scrolled out too.
        queue.sync_visible("a", HashSet::new());
        assert!(!queue.register_cancel(&second, cancel2.clone()));

        queue.finish_job(&first.key);
        queue.finish_job(&second.key);
        assert!(!queue.is_pending("k1"));
        assert!(!queue.is_pending("k2"));
    }

    #[test]
    fn video_queue_never_enqueues_stale_or_duplicate_jobs() {
        let queue = VideoQueue::new();
        queue.sync_visible("a", HashSet::from(["k1".to_string()]));
        queue.enqueue(job("a", "k1"));
        queue.enqueue(job("a", "k1"));
        queue.enqueue(job("a", "other"));
        assert_eq!(queue.lock().queued.len(), 1);
        let picked = queue.next_job();
        assert_eq!(picked.key, "k1");
        queue.sync_visible("a", HashSet::from(["k1".to_string()]));
        assert_eq!(queue.lock().queued.len(), 0);
    }

    #[test]
    fn breadcrumbs_include_ancestor_children_and_direct_child_dropdown() {
        let ancestor = AlbumNode {
            hash: "root".into(),
            path_name: "Root".into(),
            ..AlbumNode::default()
        };
        let current = AlbumNode {
            hash: "child".into(),
            alias: Some("child-alias".into()),
            title: Some("Child".into()),
            path_name: "Child".into(),
            ancestors: Some(vec![ancestor]),
            ..AlbumNode::default()
        };
        let mut children = HashMap::new();
        children.insert(
            "child".to_string(),
            vec![AlbumNode {
                hash: "grand".into(),
                title: Some("Grand".into()),
                ..AlbumNode::default()
            }],
        );
        let fetched = build_fetched_album(current, &children);
        assert_eq!(fetched.display, "Child");
        assert_eq!(fetched.breadcrumbs.len(), 2);
        assert_eq!(fetched.breadcrumbs[0].label, "Root");
        assert!(fetched.breadcrumbs[0].has_children);
        assert_eq!(fetched.breadcrumbs[0].children[0].hash, "child");
        assert_eq!(fetched.breadcrumbs[1].key(), "child-alias");
        assert!(fetched.breadcrumbs[1].has_children);
        assert_eq!(fetched.breadcrumbs[1].children[0].label, "Grand");
    }

    #[test]
    fn breadcrumbs_hide_chevron_without_subalbums() {
        let current = AlbumNode {
            hash: "leaf".into(),
            path_name: "Leaf".into(),
            ..AlbumNode::default()
        };
        let fetched = build_fetched_album(current, &HashMap::new());
        assert_eq!(fetched.breadcrumbs.len(), 1);
        assert!(!fetched.breadcrumbs[0].has_children);
        assert!(fetched.breadcrumbs[0].children.is_empty());
    }

    #[test]
    fn album_info_deserializes_index_state_and_media_counts() {
        let node: AlbumNode = serde_json::from_str(
            r#"{
                "hash": "album",
                "alias": "good",
                "name": "Good",
                "pathName": "Good",
                "stats": {
                    "direct": {"albumsCount": 4},
                    "nested": {"mediasCount": 4223, "albumsCount": 14}
                },
                "indexedAt": "2026-12-29T10:26:41Z",
                "sync": "running"
            }"#,
        )
        .unwrap();
        let fetched = build_fetched_album(node, &HashMap::new());
        assert!(fetched.indexed);
        assert!(fetched.syncing);
        assert_eq!(fetched.direct_media, 0);
        assert_eq!(fetched.nested_media, 4223);

        let fresh: AlbumNode = serde_json::from_str(
            r#"{"hash":"new","name":"New","pathName":"New","stats":{"nested":{"mediasCount":12}}}"#,
        )
        .unwrap();
        let fetched = build_fetched_album(fresh, &HashMap::new());
        assert!(!fetched.indexed);
        assert!(!fetched.syncing);
        assert_eq!(fetched.direct_media, 0);
        assert_eq!(fetched.nested_media, 12);
    }

    #[test]
    fn index_progress_fractions_cover_walk_and_indexing_phases() {
        let mut event = IndexEvent {
            phase: "scanning".into(),
            walk_done: 1,
            walk_total: 4,
            ..IndexEvent::default()
        };
        assert_eq!(index_progress_fractions(&event), (0.25, 0.0));
        event.phase = "indexing".into();
        event.files_done = 3;
        event.files_total = 6;
        assert_eq!(index_progress_fractions(&event), (1.0, 0.5));
        event.phase = "done".into();
        assert_eq!(index_progress_fractions(&event), (1.0, 1.0));
    }

    #[test]
    fn duration_is_formatted_compactly() {
        assert_eq!(format_duration(0.0), "0s");
        assert_eq!(format_duration(5.0), "5s");
        assert_eq!(format_duration(185.0), "3m05s");
        assert_eq!(format_duration(3785.0), "1h03m05s");
        assert_eq!(format_duration(f64::NAN), "0s");
    }

    #[test]
    fn media_page_parses_change_metadata() {
        let page: MediaPage = serde_json::from_str(
            r#"{
                "total": 1,
                "newCount": 3,
                "deletedCount": 2,
                "checkedAt": "2026-01-01T00:00:00.100Z",
                "items": [{
                    "hash": "h",
                    "sign": "s",
                    "exp": 1,
                    "name": "photo",
                    "ext": "jpg",
                    "type": "image",
                    "width": 10,
                    "height": 10
                }]
            }"#,
        )
        .unwrap();
        assert_eq!(page.new_count, 3);
        assert_eq!(page.deleted_count, 2);
        assert_eq!(page.checked_at.as_deref(), Some("2026-01-01T00:00:00.100Z"));
    }

    #[test]
    fn query_encoding_escapes_cursor_punctuation() {
        assert_eq!(
            percent_encode("2026-01-01T00:00:00.100Z|7"),
            "2026-01-01T00%3A00%3A00.100Z%7C7"
        );
    }

    #[test]
    fn target_size_clamps_to_slider_limits() {
        let high = TabState::from_session(
            TabSession {
                album: "a".into(),
                target_size: 5000.0,
                ..TabSession::default()
            },
            1,
        );
        assert_eq!(high.target_size, CARD_MAX_SIZE);
        let low = TabState::from_session(
            TabSession {
                album: "a".into(),
                target_size: 10.0,
                ..TabSession::default()
            },
            2,
        );
        assert_eq!(low.target_size, CARD_MIN_SIZE);
    }

    #[test]
    fn loaded_session_windows_are_normalized() {
        let mut windows = vec![
            WindowSession {
                key: "  ".into(),
                active_tab: 9,
                tabs: vec![TabSession {
                    album: "  ".into(),
                    target_size: -5.0,
                    scroll_x: -1.0,
                    ..TabSession::default()
                }],
                ..WindowSession::default()
            },
            WindowSession {
                key: "win-1".into(),
                active_tab: 0,
                tabs: vec![TabSession {
                    album: "second".into(),
                    ..TabSession::default()
                }],
                ..WindowSession::default()
            },
        ];
        let mut active = Some("missing".into());
        normalize_loaded_windows(&mut windows, &mut active, "good");
        assert_eq!(windows[0].key, "win-1");
        assert_ne!(windows[1].key, "win-1");
        assert_eq!(windows[0].tabs[0].album, "good");
        assert_eq!(windows[0].tabs[0].target_size, DEFAULT_TARGET);
        assert_eq!(windows[0].tabs[0].scroll_x, 0.0);
        assert_eq!(windows[0].active_tab, 0);
        assert_eq!(windows[1].tabs[0].album, "second");
        assert_eq!(active.as_deref(), Some(windows[0].key.as_str()));
    }
}
