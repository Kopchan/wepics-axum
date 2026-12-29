//! Wepics desktop app on Rune.
//!
//! Local mode talks to the local Wepics server exclusively over IPC and reads
//! previews/files directly from disk; remote mode uses the REST/HTTPS API.
//! The media wall is laid out as a justified wall or shortest-column masonry.

mod config;
mod logging;

use std::cell::Cell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use rune::{
    Align, App, AppHandle, AppSpec, Cx, El, GrowthSpec, Image, ImageCache, Key, KeyEvent, Player,
    ScrollSpec, Side, SurfaceFit, TextEdit, TextStyle, Titlebar, Tx, VirtualFill, Waker,
    WindowBackdrop, col, el, oklch, oklcha, row, text, text_input,
};
use serde::Deserialize;

const PAD_X: f32 = 24.0;
const PAD_Y: f32 = 16.0;
const GAP: f32 = 14.0;
const TITLEBAR_H: f32 = 44.0;
const DEFAULT_TARGET: f32 = 240.0;
const TARGET_ROW_H: f32 = 240.0;
const MASONRY_STRIP_H: f32 = 480.0;
const MASONRY_BAND_W: f32 = 360.0;
const PAGE_LIMIT: u32 = 100;
const SERVER_SIZES: &[u32] = &[144, 240, 360, 480, 720, 1080];
const WORKERS: usize = 6;

#[derive(Clone, Debug, Deserialize)]
struct AlbumRef {
    hash: String,
    #[serde(default)]
    alias: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
struct MediaItem {
    hash: String,
    sign: String,
    exp: i64,
    #[serde(rename = "type")]
    media_type: String,
    width: i64,
    height: i64,
    #[serde(default)]
    ratio: Option<f64>,
    #[serde(default)]
    album: Option<AlbumRef>,
}

impl MediaItem {
    fn key(&self, context_album: &str) -> String {
        let album = self
            .album
            .as_ref()
            .map_or(context_album, |a| a.hash.as_str());
        format!("{album}:{}", self.hash)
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

#[derive(Debug, Deserialize)]
struct MediaPage {
    total: i64,
    items: Vec<MediaItem>,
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

    fn label(&self) -> &'static str {
        match self {
            Self::Local { .. } => "Wepics Local",
            Self::Remote { .. } => "Wepics Remote",
        }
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

    fn mode_label(&self) -> &'static str {
        self.backend.label()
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

const SORT_OPTIONS: &[(&str, &str)] = &[
    ("Newest", "-date"),
    ("Oldest", "date"),
    ("Largest", "-size"),
    ("Smallest", "size"),
    ("Name A-Z", "name"),
    ("Name Z-A", "-name"),
];

#[derive(Debug, Deserialize)]
struct AlbumMeta {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    name: Option<String>,
}

#[derive(Debug)]
enum Job {
    AlbumInfo {
        album: String,
    },
    Page {
        album: String,
        page: u32,
        sort: &'static str,
    },
    Thumb {
        album: String,
        key: String,
        url: String,
        sent_at: Instant,
        sign_album: String,
        media_hash: String,
        spec: String,
    },
}

#[derive(Clone, Debug)]
struct VideoJob {
    context_album: String,
    key: String,
    sign_album: String,
    media_hash: String,
    spec: String,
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

fn initial_backdrop() -> WindowBackdrop {
    match std::env::var("WEPICS_BACKDROP")
        .unwrap_or_else(|_| "mica".to_string())
        .to_ascii_lowercase()
        .as_str()
    {
        "none" => WindowBackdrop::None,
        "acrylic" => WindowBackdrop::Acrylic,
        "mica-alt" | "micaalt" => WindowBackdrop::MicaAlt,
        "blur" => WindowBackdrop::Blur,
        _ => WindowBackdrop::Mica,
    }
}

struct AppState {
    http: AppConnection,
    job_tx: Option<crossbeam_channel::Sender<Job>>,
    video_queue: VideoQueue,
    video_ready: HashMap<String, String>,
    mode: LayoutMode,
    orientation: Orientation,
    fit_mode: FitMode,
    window_backdrop: WindowBackdrop,
    album: String,
    album_display: String,
    album_input: TextEdit,
    items: Vec<MediaItem>,
    total: i64,
    next_page: u32,
    page_in_flight: bool,
    started: bool,
    status: String,
    target_size: f32,
    layout_target: f32,
    sort_idx: usize,
    sort_open: bool,
    settings_open: bool,
    show_debug: bool,
    titlebar_scrolled: bool,
    app_icon: Option<Image>,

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
    ready_count: usize,
    last_report: f64,
    last_video_tick: f64,
    last_video_health_report: f64,
    last_fps_tick: f64,
    fps: Arc<Mutex<FpsMeter>>,
}

impl AppState {
    fn new(http: AppConnection, handle: AppHandle<AppState>, fps: Arc<Mutex<FpsMeter>>) -> Self {
        let tx = spawn_workers(http.clone(), handle.clone());
        let video_queue = VideoQueue::new();
        spawn_video_worker(http.clone(), handle, video_queue.clone());
        let mode = match std::env::var("WEPICS_MODE").as_deref() {
            Ok("masonry") => LayoutMode::Masonry,
            _ => LayoutMode::Justified,
        };
        let orientation = match std::env::var("WEPICS_ORIENTATION").as_deref() {
            Ok("horizontal") => Orientation::Horizontal,
            _ => Orientation::Vertical,
        };
        let fit_mode = match std::env::var("WEPICS_FIT").as_deref() {
            Ok("strict") => FitMode::StrictSize,
            _ => FitMode::FillWindow,
        };
        let album = http.initial_album.clone();
        Self {
            http,
            job_tx: Some(tx),
            video_queue,
            video_ready: HashMap::new(),
            mode,
            orientation,
            fit_mode,
            window_backdrop: initial_backdrop(),
            album_display: album.clone(),
            album_input: TextEdit::new(&album),
            album,
            items: Vec::new(),
            total: 0,
            next_page: 1,
            page_in_flight: false,
            started: false,
            status: "Starting…".to_string(),
            target_size: std::env::var("WEPICS_SIZE")
                .ok()
                .and_then(|v| v.parse::<f32>().ok())
                .unwrap_or(DEFAULT_TARGET)
                .clamp(120.0, 420.0),
            layout_target: 0.0,
            sort_idx: 0,
            sort_open: false,
            settings_open: false,
            show_debug: std::env::var("WEPICS_DEBUG_OVERLAY").as_deref() != Ok("0"),
            titlebar_scrolled: false,
            app_icon: None,
            layout: Layout::empty(),
            layout_width: 0.0,
            layout_height: 0.0,
            layout_items: usize::MAX,
            layout_mode: LayoutMode::Justified,
            layout_orientation: Orientation::Vertical,
            layout_fit: FitMode::FillWindow,
            layout_scale: 1.0,
            scroll_y: Cell::new(0.0),
            scroll_x: Cell::new(0.0),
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
            ready_count: 0,
            last_report: -100.0,
            last_video_tick: -100.0,
            last_video_health_report: -100.0,
            last_fps_tick: -100.0,
            fps,
        }
    }

    fn request_page(&mut self, page: u32) {
        if self.page_in_flight {
            return;
        }
        self.page_in_flight = true;
        self.status = format!("Loading page {page}…");
        if let Some(tx) = &self.job_tx {
            let _ = tx.send(Job::Page {
                album: self.album.clone(),
                page,
                sort: SORT_OPTIONS[self.sort_idx].1,
            });
        }
    }

    fn apply_page(&mut self, album: &str, sort: &str, requested_page: u32, page: MediaPage) {
        if self.album != album || SORT_OPTIONS[self.sort_idx].1 != sort {
            return;
        }
        self.page_in_flight = false;
        self.total = page.total;
        if requested_page == self.next_page {
            self.items.extend(page.items);
            self.next_page = requested_page + 1;
            self.status = format!(
                "{} loaded / {} total (page {})",
                self.items.len(),
                self.total,
                requested_page
            );
        }
    }

    fn set_failed_page(&mut self, album: &str, sort: &str, requested_page: u32, err: &str) {
        if self.album != album || SORT_OPTIONS[self.sort_idx].1 != sort {
            return;
        }
        self.page_in_flight = false;
        self.status = format!("Page {requested_page} failed: {err}");
    }

    fn reset_media(&mut self, tx: &mut Tx) {
        self.items.clear();
        self.total = 0;
        self.next_page = 1;
        self.page_in_flight = false;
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
        self.thumb_stats.clear();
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
        self.sort_open = false;
        self.album_display = self.album.clone();
        tx.set_title(format!(
            "{} • {}",
            self.album_display,
            self.http.mode_label()
        ));
        tx.scroll_to("scroll", 0.0, 0.0);
        tx.instant();
        if let Some(tx_jobs) = &self.job_tx {
            let _ = tx_jobs.send(Job::AlbumInfo {
                album: self.album.clone(),
            });
        }
        self.request_page(1);
    }

    fn apply_album_info(&mut self, album: &str, meta: AlbumMeta) -> bool {
        if self.album != album {
            return false;
        }
        let title = meta
            .title
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty());
        let name = meta
            .name
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty());
        let display = title.or(name).unwrap_or_else(|| album.to_string());
        if display != self.album_display {
            self.album_display = display;
            true
        } else {
            false
        }
    }

    fn switch_album(&mut self, raw: &str, tx: &mut Tx) {
        let album = raw.trim().trim_matches('/').to_string();
        if album.is_empty() {
            return;
        }
        self.album = album;
        self.status = format!("Loading album `{}`…", self.album);
        tracing::info!(target: "core", album = %self.album, "album selected");
        self.reset_media(tx);
    }

    fn submit_album_input(&mut self, tx: &mut Tx) {
        let album = self.album_input.text.clone();
        self.switch_album(&album, tx);
    }

    fn switch_sort(&mut self, idx: usize, tx: &mut Tx) {
        if idx >= SORT_OPTIONS.len() {
            return;
        }
        self.sort_idx = idx;
        self.sort_open = false;
        self.status = format!("Sort: {}", SORT_OPTIONS[idx].0);
        tracing::info!(target: "core", sort = SORT_OPTIONS[idx].1, "sort changed");
        self.reset_media(tx);
    }

    fn recompute_layout(&mut self) {
        self.layout_target = self.target_size;
        self.layout_scale = self.scale.get().max(1.0);
        self.layout_height = self.viewport_h.get();
        let avail_w = (self.layout_width - PAD_X * 2.0).max(120.0);
        let avail_h = (self.layout_height - PAD_Y * 2.0).max(160.0);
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

    fn is_horizontal(&self) -> bool {
        self.orientation == Orientation::Horizontal
    }

    fn thumb_spec_for(&self, w: f32, h: f32) -> String {
        let scale = self.scale.get().max(1.0);
        let need_w = w * scale;
        let need_h = h * scale;
        let upper = |need: f32| -> u32 {
            SERVER_SIZES
                .iter()
                .copied()
                .find(|size| *size as f32 >= need)
                .unwrap_or(*SERVER_SIZES.last().unwrap_or(&1080))
        };
        match (self.mode, self.orientation) {
            (LayoutMode::Masonry, Orientation::Vertical) => {
                format!("w{}", upper(need_w))
            }
            (LayoutMode::Masonry, Orientation::Horizontal) => {
                format!("h{}", upper(need_h))
            }
            (LayoutMode::Justified, _) => {
                let wb = upper(need_w);
                let hb = upper(need_h);
                let w_diff = wb as f32 - need_w;
                let h_diff = hb as f32 - need_h;
                if w_diff <= h_diff {
                    format!("w{wb}")
                } else {
                    format!("h{hb}")
                }
            }
        }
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
        let inner = match self.mode {
            LayoutMode::Justified => self.layout.just_w,
            LayoutMode::Masonry => self.layout.masonry_w,
        };
        inner + PAD_X * 2.0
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

    fn video_url(&self, item: &MediaItem) -> String {
        match &self.http.backend {
            Backend::Remote { video_base, .. } => {
                let album = self.sign_album(item);
                format!(
                    "{}/transc/v1/{}/{}/w480?sign={}&exp={}",
                    video_base, album, item.hash, item.sign, item.exp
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
        match self.mode {
            LayoutMode::Justified => self.layout.total_h + PAD_Y * 2.0 + TITLEBAR_H,
            LayoutMode::Masonry => self.layout.masonry_h + PAD_Y * 2.0 + TITLEBAR_H,
        }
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
        }
        let ready = self.images.values().filter(|img| img.is_ready()).count();
        self.ready_count = ready;
    }

    fn manage_videos(&mut self) -> bool {
        let mut changed = false;
        let visible_items: Vec<(String, MediaItem)> = self
            .video_indices()
            .into_iter()
            .filter_map(|(idx, _, _)| {
                let item = self.items.get(idx)?.clone();
                (item.media_type == "video").then(|| (item.key(&self.album), item))
            })
            .collect();
        let active: HashSet<String> = visible_items.iter().map(|(key, _)| key.clone()).collect();
        if self.http.backend.is_local() {
            self.video_queue.sync_visible(&self.album, active.clone());
        }

        for (key, item) in visible_items {
            if self.videos.contains_key(&key) || self.video_failed.contains(&key) {
                continue;
            }
            if self.http.backend.is_local() {
                if let Some(path) = self.video_ready.remove(&key) {
                    tracing::info!(target: "transcode", %key, %path, "video start (file)");
                    let player = Player::video_only(rune::MediaSource::File(PathBuf::from(&path)));
                    player.set_looping(true);
                    player.play();
                    self.videos.insert(key, player);
                    changed = true;
                } else if !self.video_queue.is_pending(&key) {
                    let sign_album = self.sign_album(&item);
                    tracing::info!(
                        target: "transcode",
                        %key,
                        album = %sign_album,
                        media = %item.hash,
                        "video transcode requested"
                    );
                    self.video_queue.enqueue(VideoJob {
                        context_album: self.album.clone(),
                        key,
                        sign_album,
                        media_hash: item.hash.clone(),
                        spec: "w480".to_string(),
                    });
                    changed = true;
                }
            } else {
                let url = self.video_url(&item);
                tracing::info!(target: "transcode", %key, %url, "video start (http)");
                let player = Player::request(url).video_only();
                player.set_looping(true);
                player.play();
                self.videos.insert(key, player);
                changed = true;
            }
        }
        let stale: Vec<String> = self
            .videos
            .keys()
            .filter(|key| !active.contains(*key))
            .cloned()
            .collect();
        for key in stale {
            if let Some(player) = self.videos.remove(&key) {
                tracing::debug!(target: "transcode", %key, "video stopped");
                player.pause();
                changed = true;
            }
        }
        // Drop completed file paths for cards that scrolled out of view.
        self.video_ready.retain(|key, _| active.contains(key));
        let failed: Vec<String> = self
            .videos
            .iter()
            .filter(|(_, player)| matches!(player.state(), rune::PlayerState::Failed(_)))
            .map(|(key, _)| key.clone())
            .collect();
        for key in failed {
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
                    "video playback failed"
                );
                player.pause();
                self.video_monitor.remove(&key);
                changed = true;
            }
            self.video_failed.insert(key);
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
                    Job::AlbumInfo { album } => {
                        let fetched = match &backend {
                            Backend::Local { endpoint } => ipc_call::<AlbumMeta>(
                                endpoint,
                                wepics_protocol::Method::AlbumGet {
                                    hash: album.clone(),
                                    params: wepics_protocol::AlbumParams::default(),
                                },
                            ),
                            Backend::Remote { base, .. } => {
                                let url = format!("{base}/api/v1/album/{album}");
                                fetch_album_meta(agent.as_ref().expect("remote HTTP agent"), &url)
                            }
                        };
                        match fetched {
                            Ok(meta) => {
                                if backend.is_local() {
                                    tracing::debug!(
                                        target: "ipc",
                                        album = %album,
                                        title = ?meta.title,
                                        name = ?meta.name,
                                        "album info loaded"
                                    );
                                } else {
                                    tracing::debug!(
                                        target: "http",
                                        album = %album,
                                        title = ?meta.title,
                                        name = ?meta.name,
                                        "album info loaded"
                                    );
                                }
                                handle.update(move |s: &mut AppState, tx: &mut Tx| {
                                    if s.apply_album_info(&album, meta) {
                                        tx.set_title(format!(
                                            "{} • {}",
                                            s.album_display,
                                            s.http.mode_label()
                                        ));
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
                    Job::Page { album, page, sort } => {
                        let fetched = match &backend {
                            Backend::Local { endpoint } => ipc_call::<MediaPage>(
                                endpoint,
                                wepics_protocol::Method::AlbumMedia {
                                    hash: album.clone(),
                                    params: wepics_protocol::MediaParams {
                                        page: Some(page),
                                        limit: Some(PAGE_LIMIT.to_string()),
                                        sort: (!sort.is_empty()).then(|| sort.to_string()),
                                        nest: Some("1".to_string()),
                                        ..wepics_protocol::MediaParams::default()
                                    },
                                },
                            ),
                            Backend::Remote { base, .. } => {
                                let mut url = format!(
                                    "{base}/api/v1/album/{album}/media?nest=1&page={page}&limit={PAGE_LIMIT}"
                                );
                                if !sort.is_empty() {
                                    url.push_str("&sort=");
                                    url.push_str(sort);
                                }
                                fetch_page(agent.as_ref().expect("remote HTTP agent"), &url)
                            }
                        };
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
                                    s.apply_page(&album, sort, page, resp);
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
                                    s.set_failed_page(&album, sort, page, &msg);
                                    tx.instant();
                                });
                            }
                        }
                    }
                    Job::Thumb {
                        album,
                        key,
                        url,
                        sent_at,
                        sign_album,
                        media_hash,
                        spec,
                    } => {
                        let via = if backend.is_local() { "fs" } else { "http" };
                        let fetched = match &backend {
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
                                    if s.album != album {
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
                                        s.images.insert(key, image);
                                        tx.instant();
                                    }
                                });
                            }
                            Err(err) => {
                                tracing::error!(
                                    target: "thumbnail",
                                    key = %key,
                                    via,
                                    error = %err,
                                    "thumbnail failed"
                                );
                                let msg = err.clone();
                                handle.update(move |s: &mut AppState, tx: &mut Tx| {
                                    if s.album == album {
                                        if let Some(stat) = s.thumb_stats.get_mut(&key) {
                                            stat.error = Some(msg);
                                            stat.via = Some(via);
                                        }
                                        s.failed_images.insert(key);
                                        tx.instant();
                                    }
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
                let context_album = job.context_album.clone();
                handle.update(move |s: &mut AppState, tx: &mut Tx| {
                    if s.album != context_album || !s.video_queue.is_desired(&context_album, &key) {
                        return;
                    }
                    match result {
                        Ok(path) => {
                            s.video_ready.insert(key, path);
                        }
                        Err(err) if !err.contains("cancelled") => {
                            s.video_failed.insert(key);
                        }
                        Err(_) => return,
                    }
                    tx.instant();
                });
            }
        });
    }
}

fn fetch_album_meta(agent: &ureq::Agent, url: &str) -> Result<AlbumMeta, String> {
    let resp = agent.get(url).call().map_err(|e| e.to_string())?;
    let mut body = resp.into_reader();
    let mut text = String::new();
    std::io::Read::read_to_string(&mut body, &mut text).map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

fn fetch_page(agent: &ureq::Agent, url: &str) -> Result<MediaPage, String> {
    let resp = agent.get(url).call().map_err(|e| e.to_string())?;
    let mut body = resp.into_reader();
    let mut text = String::new();
    std::io::Read::read_to_string(&mut body, &mut text).map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

fn fetch_bytes(agent: &ureq::Agent, url: &str) -> Result<Vec<u8>, String> {
    let resp = agent.get(url).call().map_err(|e| e.to_string())?;
    let mut body = resp.into_reader();
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut body, &mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes)
}

fn poll(s: &mut AppState, now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    if !s.started && s.cache.is_some() {
        s.started = true;
        if let Some(tx_jobs) = &s.job_tx {
            let _ = tx_jobs.send(Job::AlbumInfo {
                album: s.album.clone(),
            });
        }
        tx.set_title(format!("{} • {}", s.album_display, s.http.mode_label()));
        s.request_page(1);
        changed = true;
    }
    let w = s.viewport_w.get();
    if s.cache.is_some()
        && ((s.layout_width - w).abs() > 0.5
            || (s.layout_height - s.viewport_h.get()).abs() > 0.5
            || s.layout_items != s.items.len()
            || s.layout_mode != s.mode
            || s.layout_orientation != s.orientation
            || s.layout_fit != s.fit_mode
            || (s.layout_scale - s.scale.get()).abs() > 0.01
            || (s.layout_target - s.target_size).abs() > 0.5)
    {
        s.layout_width = w;
        s.recompute_layout();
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
    if s.started
        && !s.page_in_flight
        && s.items.len() < s.total as usize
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
    tx.wake_after(Duration::from_millis(500));
    if changed && !s.items.is_empty() {
        tx.instant();
    }
    changed
}

fn build_card(s: &AppState, idx: usize, x: f32, y: f32, w: f32, h: f32, key: &str) -> El {
    let item = match s.items.get(idx) {
        Some(item) => item,
        None => return el().absolute(x, y).size(w, h),
    };
    let mut card = el()
        .key(key)
        .absolute(x, y)
        .size(w, h)
        .radius(10.0)
        .clip_rounded(10.0)
        .fill(oklch(0.24, 0.01, (idx as f32 * 37.0) % 360.0));
    let item_key = item.key(&s.album);
    let spec = s.thumb_spec_for(w, h);
    let thumb_key = format!("{item_key}@{spec}");
    if let Some(img) = s.images.get(&thumb_key)
        && img.is_ready()
    {
        card = card.pixels_fit(img.pixels(), SurfaceFit::Fit);
    }
    if let Some(player) = s.videos.get(&item_key) {
        card = card.child(
            el().absolute(0.0, 0.0)
                .size(w, h)
                .radius(10.0)
                .clip_rounded(10.0)
                .video(player, SurfaceFit::Fit),
        );
    }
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
        } else if s.video_queue.is_pending(video_key) {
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
    Some(overlay)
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

fn titlebar(
    s: &AppState,
    dark: bool,
    leading: f32,
    trailing: f32,
    accent: rune::Color,
    _backdrop_active: bool,
    elevated: bool,
) -> El {
    let fg = if dark {
        oklch(0.96, 0.003, 265.0)
    } else {
        oklch(0.16, 0.005, 265.0)
    };
    let muted = if dark {
        oklch(0.72, 0.008, 265.0)
    } else {
        oklch(0.42, 0.008, 265.0)
    };
    let control_fill = if dark {
        oklcha(0.8, 0.0, 0.0, 0.10)
    } else {
        oklcha(0.1, 0.0, 0.0, 0.08)
    };
    let control_border = oklcha(0.5, 0.0, 0.0, 0.16);
    let active_fill = accent;

    let input = text_input(&s.album_input, TextStyle::new(12.0, 450.0))
        .key("album-input")
        .label("Album alias or hash")
        .single_line()
        .grow(1.0)
        .h(30.0)
        .px(9.0)
        .align_y(Align::Center)
        .color(fg)
        .placeholder("album alias / hash", muted)
        .on_edit(|s: &mut AppState| &mut s.album_input)
        .on_submit(|s: &mut AppState, tx: &mut Tx| s.submit_album_input(tx));
    let load = row()
        .key("load-album")
        .no_window_drag()
        .role("button")
        .label("Load album")
        .focusable(true)
        .hit()
        .h(30.0)
        .px(11.0)
        .center()
        .radius(8.0)
        .fill(control_fill)
        .border(1.0, control_border)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.submit_album_input(tx))
        .child(text("Load").font(TextStyle::new(12.0, 600.0)).color(fg));

    let fps = s.fps.lock().ok().and_then(|m| m.active_fps());
    let fps_text = match fps {
        Some(fps) => format!("{fps:.0} fps · {:.1} ms", 1000.0 / fps),
        None => "idle".to_string(),
    };
    let sort_label = SORT_OPTIONS[s.sort_idx].0;
    let sort_btn = row()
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
        .border(1.0, control_border)
        .on_press(|s: &mut AppState, _tx: &mut Tx| {
            s.sort_open = !s.sort_open;
            s.settings_open = false;
        })
        .child(
            text(format!("Sort: {sort_label} ▾"))
                .font(TextStyle::new(12.0, 550.0))
                .color(if s.sort_open {
                    oklch(0.98, 0.0, 0.0)
                } else {
                    fg
                }),
        );
    let view_btn = row()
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
        .border(1.0, control_border)
        .on_press(|s: &mut AppState, _tx: &mut Tx| {
            s.settings_open = !s.settings_open;
            s.sort_open = false;
        })
        .child(
            text("View")
                .font(TextStyle::new(12.0, 550.0))
                .color(if s.settings_open {
                    oklch(0.98, 0.0, 0.0)
                } else {
                    fg
                }),
        );

    let icon = match &s.app_icon {
        Some(icon) if icon.is_ready() => el()
            .key("app-icon")
            .size(22.0, 22.0)
            .radius(5.0)
            .clip_rounded(5.0)
            .pixels(icon.pixels()),
        _ => el().key("app-icon").size(22.0, 22.0),
    };
    let mut tb = row()
        .key("titlebar")
        .pin(Some(0.0), Some(0.0), None, Some(0.0))
        .w_full()
        .h(TITLEBAR_H)
        .pl(leading + 12.0)
        .pr(trailing + 10.0)
        .gap(9.0)
        .items_center()
        .window_drag()
        .child(icon)
        .child(
            text(format!("{} • {}", s.album_display, s.http.mode_label()))
                .max_w(240.0)
                .truncate()
                .font(TextStyle::new(14.0, 700.0))
                .color(fg),
        )
        .child(
            row()
                .no_window_drag()
                .w(220.0)
                .h(30.0)
                .radius(8.0)
                .items_center()
                .fill(if dark {
                    oklch(0.11, 0.004, 265.0)
                } else {
                    oklch(0.99, 0.002, 265.0)
                })
                .border(1.0, control_border)
                .child(input),
        )
        .child(load)
        .child(el().grow(1.0))
        .child(
            text(s.status.clone())
                .w(210.0)
                .truncate()
                .font(TextStyle::new(11.5, 450.0))
                .color(muted),
        )
        .child(
            text(fps_text)
                .font(TextStyle::new(11.5, 600.0))
                .color(muted),
        )
        .child(sort_btn)
        .child(view_btn);
    if elevated {
        tb = tb
            .backdrop_blur(18.0)
            .fill(if dark {
                oklcha(0.10, 0.004, 265.0, 0.55)
            } else {
                oklcha(0.98, 0.002, 265.0, 0.62)
            })
            .border(1.0, oklcha(0.5, 0.0, 0.0, 0.12));
    } else {
        tb = tb.fill(oklcha(0.0, 0.0, 0.0, 0.0));
    }
    tb
}

fn capsule_toggle(s: &AppState, dark: bool, accent: rune::Color) -> El {
    let track = if dark {
        oklcha(0.04, 0.0, 0.0, 0.55)
    } else {
        oklcha(0.1, 0.0, 0.0, 0.08)
    };
    let muted = if dark {
        oklch(0.76, 0.008, 265.0)
    } else {
        oklch(0.40, 0.008, 265.0)
    };
    let make = |mode: LayoutMode, label: &'static str| {
        let active = s.mode == mode;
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
                oklch(0.0, 0.0, 0.0).alpha(0.0)
            })
            .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                s.mode = mode;
            })
            .child(
                text(label)
                    .font(TextStyle::new(12.0, 600.0))
                    .color(if active { oklch(0.98, 0.0, 0.0) } else { muted }),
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
    let muted = if dark {
        oklch(0.76, 0.008, 265.0)
    } else {
        oklch(0.40, 0.008, 265.0)
    };
    let make = |orientation: Orientation, label: &'static str| {
        let active = s.orientation == orientation;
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
                oklch(0.0, 0.0, 0.0).alpha(0.0)
            })
            .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                s.orientation = orientation;
            })
            .child(
                text(label)
                    .font(TextStyle::new(12.0, 600.0))
                    .color(if active { oklch(0.98, 0.0, 0.0) } else { muted }),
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
    let muted = if dark {
        oklch(0.76, 0.008, 265.0)
    } else {
        oklch(0.40, 0.008, 265.0)
    };
    let make = |fit: FitMode, label: &'static str| {
        let active = s.fit_mode == fit;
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
                oklch(0.0, 0.0, 0.0).alpha(0.0)
            })
            .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                s.fit_mode = fit;
            })
            .child(
                text(label)
                    .font(TextStyle::new(12.0, 600.0))
                    .color(if active { oklch(0.98, 0.0, 0.0) } else { muted }),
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
    let muted = if dark {
        oklch(0.76, 0.008, 265.0)
    } else {
        oklch(0.40, 0.008, 265.0)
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
        row_el = row_el.child(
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
                    oklch(0.0, 0.0, 0.0).alpha(0.0)
                })
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    s.window_backdrop = wb;
                    tx.set_window_backdrop(wb);
                })
                .child(
                    text(label)
                        .font(TextStyle::new(11.5, 600.0))
                        .color(if active { oklch(0.98, 0.0, 0.0) } else { muted }),
                ),
        );
    }
    row_el
}

fn settings_panel(s: &AppState, dark: bool, accent: rune::Color) -> El {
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
    let panel_bg = if dark {
        oklcha(0.10, 0.004, 265.0, 0.58)
    } else {
        oklcha(0.98, 0.002, 265.0, 0.66)
    };
    let panel_border = oklcha(0.5, 0.0, 0.0, 0.16);
    let mut kit = rune_kit::Kit::neutral(dark);
    kit.c.bg_accent = accent;
    kit.c.text_accent = accent;
    kit.c.icon_accent = accent;
    kit.c.border_focus = accent;
    let slider = rune_kit::Slider::new("card-size", s.target_size)
        .range(120.0..=420.0)
        .step(2.0)
        .label(format!("Card size · {:.0} px", s.target_size))
        .width(240.0)
        .on_change(|s: &mut AppState, value: f32, _done: bool| {
            s.target_size = value.clamp(120.0, 420.0);
        })
        .build(&kit);
    let debug_switch = row()
        .key("debug-toggle")
        .role("switch")
        .label("Card info overlay")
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
        .on_press(|s: &mut AppState, _tx: &mut Tx| {
            s.show_debug = !s.show_debug;
        })
        .child(
            el().absolute(if s.show_debug { 18.0 } else { 2.0 }, 2.0)
                .size(18.0, 18.0)
                .radius(9.0)
                .fill(oklch(1.0, 0.0, 0.0)),
        );
    let debug_row = row()
        .w_full()
        .center_y()
        .justify_between()
        .child(
            text("Card info overlay")
                .font(TextStyle::new(12.0, 500.0))
                .color(fg),
        )
        .child(debug_switch);
    col()
        .key("settings-panel")
        .anchored_fit("view-button", Side::Bottom, Align::End, 8.0)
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
        .child(slider)
        .child(
            text("Layout")
                .font(TextStyle::new(11.5, 550.0))
                .color(muted),
        )
        .child(capsule_toggle(s, dark, accent))
        .child(
            text("Orientation")
                .font(TextStyle::new(11.5, 550.0))
                .color(muted),
        )
        .child(orientation_toggle(s, dark, accent))
        .child(
            text("Size mode")
                .font(TextStyle::new(11.5, 550.0))
                .color(muted),
        )
        .child(fit_mode_toggle(s, dark, accent))
        .child(
            text("Window background (b)")
                .font(TextStyle::new(11.5, 550.0))
                .color(muted),
        )
        .child(backdrop_toggle(s, dark, accent))
        .child(debug_row)
}

fn sort_panel(s: &AppState, dark: bool, accent: rune::Color) -> El {
    let fg = if dark {
        oklch(0.96, 0.003, 265.0)
    } else {
        oklch(0.16, 0.005, 265.0)
    };
    let panel_bg = if dark {
        oklcha(0.10, 0.004, 265.0, 0.58)
    } else {
        oklcha(0.98, 0.002, 265.0, 0.66)
    };
    let panel_border = oklcha(0.5, 0.0, 0.0, 0.16);
    let mut panel = col()
        .key("sort-panel")
        .anchored_fit("sort-button", Side::Bottom, Align::End, 8.0)
        .w(180.0)
        .padding(6.0)
        .gap(2.0)
        .radius(12.0)
        .backdrop_blur(18.0)
        .fill(panel_bg)
        .border(1.0, panel_border)
        .shadow(12.0, 30.0, oklcha(0.0, 0.0, 0.0, 0.35));
    for (idx, (label, _query)) in SORT_OPTIONS.iter().enumerate() {
        let selected = idx == s.sort_idx;
        panel = panel.child(
            row()
                .key(format!("sort-{idx}"))
                .role("button")
                .label(format!("Sort by {label}"))
                .focusable(true)
                .hit()
                .h(30.0)
                .w_full()
                .px(10.0)
                .center_y()
                .gap(8.0)
                .radius(7.0)
                .fill(if selected {
                    accent
                } else {
                    oklcha(0.5, 0.0, 0.0, 0.0)
                })
                .on_press(move |s: &mut AppState, tx: &mut Tx| s.switch_sort(idx, tx))
                .child(
                    text(if selected { "✓" } else { " " })
                        .font(TextStyle::new(12.0, 600.0))
                        .color(fg),
                )
                .child(text(*label).font(TextStyle::new(12.0, 550.0)).color(fg)),
        );
    }
    panel
}

fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let win = cx.window_size();
    let insets = cx.chrome_insets();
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
    cx.titlebar_height(TITLEBAR_H);
    let bg = if dark {
        oklch(0.145, 0.005, 265.0)
    } else {
        oklch(0.985, 0.002, 265.0)
    };
    let body = if s.items.is_empty() {
        col().key("empty").w_full().grow(1.0).center().child(
            text(if s.started {
                "Loading media…"
            } else {
                "Connecting…"
            })
            .font(TextStyle::new(14.0, 450.0))
            .color(oklch(0.7, 0.01, 265.0)),
        )
    } else {
        let version = s.layout.version;
        match s.mode {
            LayoutMode::Justified => {
                if s.orientation == Orientation::Horizontal {
                    row()
                        .key("justified-h")
                        .h_full()
                        .pt(TITLEBAR_H + PAD_Y)
                        .pb(PAD_Y)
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
                        .pt(TITLEBAR_H + PAD_Y)
                        .pb(PAD_Y)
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
                        .pt(TITLEBAR_H + PAD_Y)
                        .pb(PAD_Y)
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
                        .pt(TITLEBAR_H + PAD_Y)
                        .pb(PAD_Y)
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
    let accent = cx.accent();
    let active_backdrop = cx.window_backdrop();
    let root_bg = if active_backdrop.is_active() {
        oklcha(0.0, 0.0, 0.0, 0.0)
    } else if dark {
        oklch(0.0, 0.0, 0.0)
    } else {
        oklch(1.0, 0.0, 0.0)
    };
    let _ = bg;
    let scroll = if s.is_horizontal() {
        row()
            .key("scroll")
            .w_full()
            .grow(1.0)
            .min_w(0.0)
            .min_h(0.0)
            .scroll_x()
            .scroll_x_wheel(true)
            .on_scroll_offset_state(|s: &mut AppState, pos, tx| {
                s.scroll_x.set(pos.offset[0]);
                s.scroll_y.set(pos.offset[1]);
                if s.titlebar_scrolled {
                    s.titlebar_scrolled = false;
                    tx.instant();
                }
            })
            .child(body)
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
                s.scroll_x.set(pos.offset[0]);
                s.scroll_y.set(pos.offset[1]);
                let scrolled = pos.offset[1] > 0.5;
                if s.titlebar_scrolled != scrolled {
                    s.titlebar_scrolled = scrolled;
                    tx.instant();
                }
            })
            .child(body)
    };
    let mut root = col()
        .w_full()
        .h_full()
        .fill(root_bg)
        .child(scroll)
        .child(titlebar(
            s,
            dark,
            insets.leading,
            insets.trailing,
            accent,
            active_backdrop.is_active(),
            !s.is_horizontal() && s.titlebar_scrolled,
        ));
    if s.settings_open {
        root = root.child(settings_panel(s, dark, accent));
    }
    if s.sort_open {
        root = root.child(sort_panel(s, dark, accent));
    }
    root
}

fn on_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if tx.text_focused() {
        return false;
    }
    match &ev.key {
        Key::Escape if s.settings_open || s.sort_open => {
            s.settings_open = false;
            s.sort_open = false;
            true
        }
        Key::Text(ch) if ch == "1" => {
            s.mode = LayoutMode::Justified;
            true
        }
        Key::Text(ch) if ch == "2" => {
            s.mode = LayoutMode::Masonry;
            true
        }
        Key::Text(ch) if ch == "d" => {
            s.show_debug = !s.show_debug;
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
            tx.set_window_backdrop(s.window_backdrop);
            true
        }
        _ => false,
    }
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
    let spec = AppSpec {
        min_size: Some((720.0, 480.0)),
        poll: Some(poll),
        on_key: Some(on_key),
        setup: Some(|s: &mut AppState, waker: Waker| {
            let cache = ImageCache::new(waker);
            let icon_bytes: Arc<[u8]> =
                Arc::from(&include_bytes!("../../site/assets/icon/app64.png")[..]);
            s.app_icon = Some(cache.load(icon_bytes));
            s.cache = Some(cache);
        }),
        ..AppSpec::new("Wepics App", (1280.0, 840.0), || unreachable!(), view)
    };
    let fps = Arc::new(Mutex::new(FpsMeter::new()));
    let fps_hook = fps.clone();
    let app = App::new(spec)
        .titlebar(Titlebar::new(TITLEBAR_H))
        .transparent(true)
        .window_backdrop(initial_backdrop())
        .on_frame_presented(move |_| {
            if let Ok(mut meter) = fps_hook.lock() {
                meter.tick();
            }
        });
    let handle = app.handle();
    let state_handle = handle.clone();
    let fps_state = fps.clone();
    app.init(move || AppState::new(connection, state_handle, fps_state.clone()))
        .run();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(album: &str, key: &str) -> VideoJob {
        VideoJob {
            context_album: album.to_string(),
            key: key.to_string(),
            sign_album: album.to_string(),
            media_hash: key.to_string(),
            spec: "w480".to_string(),
        }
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
}
