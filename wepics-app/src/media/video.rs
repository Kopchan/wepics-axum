use crate::*;

#[derive(Clone, Debug)]
pub(crate) struct VideoJob {
    pub(crate) tab_id: u64,
    pub(crate) context_album: String,
    pub(crate) key: String,
    pub(crate) item_key: String,
    pub(crate) sign_album: String,
    pub(crate) media_hash: String,
    pub(crate) spec: String,
}


#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum VideoSourceKind {
    Original,
    Preview,
}


#[derive(Clone, Debug)]
pub(crate) struct VideoPlayback {
    pub(crate) spec: String,
    pub(crate) source: VideoSourceKind,
}


#[derive(Clone, Debug)]
pub(crate) enum VideoEstimateState {
    Pending,
    Ready(TranscodeEstimateInfo),
    Failed,
}


#[derive(Clone, Debug)]
pub(crate) enum VideoOriginalState {
    Pending,
    Ready(PathBuf),
    Failed(String),
}


#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum VideoPreviewReason {
    Format,
    Size,
    EstimateFailed,
    Bitrate,
    OriginalFailed,
}


impl VideoPreviewReason {
    pub(crate) fn label(self) -> &'static str {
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
pub(crate) enum VideoSourceDecision {
    Original,
    Preview(VideoPreviewReason),
    NeedsEstimate,
}


pub(crate) fn video_original_format_compatible(item: &MediaItem) -> bool {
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


pub(crate) fn parse_video_preview_spec(spec: &str) -> Option<(char, u32)> {
    let spec = spec.trim();
    let mut chars = spec.chars();
    let direction = chars.next()?;
    if !matches!(direction, 'w' | 'h') {
        return None;
    }
    let size = chars.as_str().parse::<u32>().ok()?;
    (size > 0).then_some((direction, size))
}


pub(crate) fn video_next_size_tier(size: u32) -> u32 {
    SERVER_SIZES
        .iter()
        .copied()
        .find(|tier| *tier > size)
        .unwrap_or_else(|| size.saturating_mul(3) / 2)
}


pub(crate) fn video_original_size_eligible(item: &MediaItem, direction: char, size: u32) -> bool {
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


pub(crate) fn video_original_bitrate(item: &MediaItem) -> Option<f64> {
    item.bitrate
        .filter(|value| value.is_finite() && *value > 0.0)
        .or_else(|| {
            item.duration
                .filter(|value| value.is_finite() && *value > 0.0)
                .and_then(|duration| (item.size > 0).then(|| item.size as f64 * 8.0 / duration))
        })
}


pub(crate) fn video_original_bitrate_eligible(item: &MediaItem, estimate: &TranscodeEstimateInfo) -> bool {
    let Some(original) = video_original_bitrate(item) else {
        return false;
    };
    let preview = f64::from(estimate.bitrate_kbps) * 1000.0;
    preview > 0.0 && original <= preview * 1.5
}


pub(crate) fn choose_video_source(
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

/// Shared, cancelable queue for Local-mode video transcodes.
///
/// Only currently visible cards stay in `desired_keys`; scrolling removes
/// queued jobs immediately and cancels in-flight IPC requests so the server
/// can drop queued transcodes that have no viewer left.
#[derive(Clone)]
pub(crate) struct VideoQueue {
    pub(crate) inner: Arc<VideoQueueInner>,
}


pub(crate) struct VideoQueueInner {
    pub(crate) state: Mutex<VideoQueueState>,
    pub(crate) cv: Condvar,
}


pub(crate) struct VideoQueueState {
    pub(crate) desired_album: String,
    pub(crate) desired_keys: HashSet<String>,
    pub(crate) queued: VecDeque<VideoJob>,
    pub(crate) inflight: HashMap<String, InflightVideo>,
}


pub(crate) struct InflightVideo {
    pub(crate) context_album: String,
    pub(crate) cancel: Option<wepics_protocol::CancelHandle>,
}


impl VideoQueue {
    pub(crate) fn new() -> Self {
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

    pub(crate) fn lock(&self) -> std::sync::MutexGuard<'_, VideoQueueState> {
        self.inner
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Updates the set of cards that currently need video previews. Queued
    /// jobs for cards outside the viewport are dropped and in-flight calls are
    /// cancelled.
    pub(crate) fn sync_visible(&self, album: &str, desired: HashSet<String>) {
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

    pub(crate) fn clear(&self) {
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

    pub(crate) fn enqueue(&self, job: VideoJob) {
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

    pub(crate) fn is_pending(&self, key: &str) -> bool {
        let state = self.lock();
        state.inflight.contains_key(key) || state.queued.iter().any(|job| job.key == key)
    }

    pub(crate) fn is_desired(&self, album: &str, key: &str) -> bool {
        let state = self.lock();
        state.desired_album == album && state.desired_keys.contains(key)
    }

    pub(crate) fn next_job(&self) -> VideoJob {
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
    pub(crate) fn register_cancel(&self, job: &VideoJob, cancel: wepics_protocol::CancelHandle) -> bool {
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

    pub(crate) fn finish_job(&self, key: &str) {
        let mut state = self.lock();
        state.inflight.remove(key);
    }
}


#[derive(Clone, Debug)]
pub(crate) struct ThumbStat {
    pub(crate) server_ms: Option<u64>,
    pub(crate) decode_ms: Option<u64>,
    pub(crate) bytes: Option<u64>,
    pub(crate) load_started: Option<Instant>,
    pub(crate) error: Option<String>,
    pub(crate) via: Option<&'static str>,
}


pub(crate) struct VideoMonitor {
    pub(crate) state: String,
    pub(crate) buffering_since: Option<Instant>,
    pub(crate) last_time: f64,
    pub(crate) last_progress: Instant,
    pub(crate) stalled_logged: bool,
}


impl VideoMonitor {
    pub(crate) fn new(state: String, time: f64, now: Instant) -> Self {
        Self {
            state,
            buffering_since: None,
            last_time: time,
            last_progress: now,
            stalled_logged: false,
        }
    }
}


pub(crate) struct FpsMeter {
    pub(crate) started: Instant,
    pub(crate) last_frame: Option<Instant>,
    pub(crate) frames: u32,
    pub(crate) fps: f32,
}


impl FpsMeter {
    pub(crate) fn new() -> Self {
        Self {
            started: Instant::now(),
            last_frame: None,
            frames: 0,
            fps: 0.0,
        }
    }

    pub(crate) fn tick(&mut self) {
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

    pub(crate) fn active_fps(&self) -> Option<f32> {
        let recent = self
            .last_frame
            .is_some_and(|last| last.elapsed() < Duration::from_secs(1));
        (recent && self.fps >= 5.0).then_some(self.fps)
    }
}

impl AppState {
    pub(crate) fn insert_video_player(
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

    pub(crate) fn manage_videos(&mut self) -> bool {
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

    pub(crate) fn monitor_video_playback(&mut self) {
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
