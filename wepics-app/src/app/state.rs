use crate::*;

pub(crate) struct AppState {
    pub(crate) shared: Arc<AppShared>,
    pub(crate) window_key: String,
    pub(crate) titlebar_leading_inset: Cell<f32>,
    pub(crate) titlebar_trailing_inset: Cell<f32>,
    pub(crate) http: AppConnection,
    pub(crate) job_tx: Option<crossbeam_channel::Sender<Job>>,
    pub(crate) video_queue: VideoQueue,
    pub(crate) video_ready: HashMap<String, String>,
    pub(crate) video_playback: HashMap<String, VideoPlayback>,
    pub(crate) video_estimates: HashMap<String, VideoEstimateState>,
    pub(crate) video_original_paths: HashMap<String, VideoOriginalState>,
    pub(crate) video_original_failed: HashSet<String>,
    pub(crate) tabs: Vec<TabState>,
    pub(crate) active_tab: usize,
    pub(crate) active_tab_id: u64,
    pub(crate) placement: Option<SavedPlacement>,
    pub(crate) breadcrumbs: Vec<Breadcrumb>,
    pub(crate) album_path: Option<String>,
    pub(crate) breadcrumb_menu: Option<usize>,
    pub(crate) breadcrumb_zone_hover: bool,
    pub(crate) breadcrumb_bar_hover: bool,
    pub(crate) breadcrumb_reveal_until: Option<Instant>,
    pub(crate) breadcrumb_scrolled_hidden: bool,
    pub(crate) pending_scroll_restore: Option<(f32, f32)>,
    pub(crate) dragging_tab: Option<TabDragPayload>,
    pub(crate) tab_drop_hover: Option<usize>,
    pub(crate) mode: LayoutMode,
    pub(crate) orientation: Orientation,
    pub(crate) fit_mode: FitMode,
    pub(crate) window_backdrop: WindowBackdrop,
    pub(crate) album: String,
    pub(crate) album_display: String,
    pub(crate) items: Vec<MediaItem>,
    pub(crate) total: i64,
    pub(crate) next_page: u32,
    pub(crate) page_in_flight: bool,
    pub(crate) started: bool,
    pub(crate) album_info_loaded: bool,
    pub(crate) album_indexed: bool,
    pub(crate) album_syncing: bool,
    pub(crate) album_direct_media: i64,
    pub(crate) album_nested_media: i64,
    pub(crate) album_rating_level: Option<i64>,
    pub(crate) media_loaded: bool,
    pub(crate) media_error: Option<String>,
    pub(crate) last_sync_poll: f64,
    pub(crate) media_offset: Option<String>,
    pub(crate) pending_new_count: i64,
    pub(crate) pending_deleted_count: i64,
    pub(crate) changes_check_in_flight: bool,
    pub(crate) changes_check_again: bool,
    pub(crate) index_check_pending: bool,
    pub(crate) last_changes_check: Option<Instant>,
    pub(crate) auto_refresh_pending: bool,
    pub(crate) last_auto_refresh: Option<Instant>,
    pub(crate) media_epoch: u64,
    pub(crate) refresh_in_flight: bool,
    pub(crate) refresh_pending: Option<RefreshReason>,
    pub(crate) index_trigger_in_flight: bool,
    pub(crate) last_exp_check: f64,
    pub(crate) index_active: Vec<IndexEvent>,
    pub(crate) index_last_done: Option<IndexEvent>,
    pub(crate) index_recent_seen: HashSet<u64>,
    pub(crate) last_index_job_id: u64,
    pub(crate) index_hover: bool,
    pub(crate) index_poll_in_flight: bool,
    pub(crate) last_index_poll: f64,
    pub(crate) status: String,
    pub(crate) target_size: f32,
    pub(crate) card_size_edit: TextEdit,
    pub(crate) card_size_hover: bool,
    pub(crate) layout_target: f32,
    pub(crate) sort_idx: usize,
    pub(crate) sort_descending: bool,
    pub(crate) sort_seed: Option<i64>,
    pub(crate) nested: bool,
    pub(crate) filters: FilterState,
    pub(crate) history: NavigationHistory,
    pub(crate) skip_closed_window_record: bool,
    pub(crate) ratings: Vec<RatingInfo>,
    pub(crate) ratings_loaded: bool,
    pub(crate) ratings_in_flight: bool,
    pub(crate) sort_open: bool,
    pub(crate) filter_open: bool,
    pub(crate) filter_resolution_open: bool,
    pub(crate) filter_ratio_open: bool,
    pub(crate) filter_edits: [TextEdit; FILTER_EDIT_COUNT],
    pub(crate) filter_hover_number: Option<FilterNumberField>,
    pub(crate) filter_album_input: TextEdit,
    pub(crate) filter_album_error: Option<String>,
    pub(crate) filter_album_lookup_seq: u64,
    pub(crate) blur_revealed: Option<String>,
    pub(crate) settings_open: bool,
    pub(crate) show_debug: bool,
    pub(crate) show_hidden: bool,
    pub(crate) media_menu: Option<MediaContextMenu>,
    pub(crate) media_tag_edit: TextEdit,
    pub(crate) media_tag_focused: bool,
    pub(crate) media_menu_counter: u64,
    pub(crate) hovered_media_date: Option<String>,
    pub(crate) titlebar_scrolled: bool,
    pub(crate) titlebar_hidden: bool,
    pub(crate) session_dirty: bool,

    pub(crate) layout: Layout,
    pub(crate) layout_width: f32,
    pub(crate) layout_height: f32,
    pub(crate) layout_items: usize,
    pub(crate) layout_mode: LayoutMode,
    pub(crate) layout_orientation: Orientation,
    pub(crate) layout_fit: FitMode,
    pub(crate) layout_scale: f32,
    pub(crate) scroll_y: Cell<f32>,
    pub(crate) scroll_x: Cell<f32>,
    pub(crate) viewport_w: Cell<f32>,
    pub(crate) viewport_h: Cell<f32>,
    pub(crate) scale: Cell<f32>,

    pub(crate) cache: Option<ImageCache>,
    pub(crate) images: HashMap<String, Image>,
    pub(crate) requested: HashSet<String>,
    pub(crate) failed_images: HashSet<String>,
    pub(crate) videos: HashMap<String, Player>,
    pub(crate) video_failed: HashSet<String>,
    pub(crate) video_monitor: HashMap<String, VideoMonitor>,
    pub(crate) thumb_stats: HashMap<String, ThumbStat>,
    pub(crate) thumb_tone: HashMap<String, ThumbCorners>,
    pub(crate) ready_count: usize,
    pub(crate) last_report: f64,
    pub(crate) last_video_tick: f64,
    pub(crate) last_video_health_report: f64,
    pub(crate) last_fps_tick: f64,
    pub(crate) fps: Arc<Mutex<FpsMeter>>,
}


impl AppState {
    pub(crate) fn new(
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

    pub(crate) fn media_query_spec(&self) -> MediaQuerySpec {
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

    pub(crate) fn effective_rating_level(&self, item: &MediaItem) -> Option<i64> {
        item.rating_level
            .or_else(|| item.album.as_ref().and_then(|album| album.rating_level))
            .or(self.album_rating_level)
    }

    pub(crate) fn effective_rating_policy(&self, item: &MediaItem) -> RatingPolicy {
        self.filters
            .policy_for_level(&self.ratings, self.effective_rating_level(item))
    }

    pub(crate) fn apply_filter_change(&mut self, tx: &mut Tx) {
        self.filters = self.filters.clone().normalized();
        self.sync_filter_edits();
        self.save_active_tab_meta();
        self.sync_window_session();
        self.reset_media(tx);
    }

    pub(crate) fn request_page(&mut self, page: u32) {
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

    pub(crate) fn apply_page(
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

    pub(crate) fn is_scrolled(&self) -> bool {
        if self.is_horizontal() {
            self.scroll_x.get() > 0.5
        } else {
            self.scroll_y.get() > 0.5
        }
    }

    pub(crate) fn request_refresh_all(&mut self, tx: &mut Tx, reason: RefreshReason) {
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

    pub(crate) fn apply_refreshed_media(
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

    pub(crate) fn fail_refresh(&mut self, album: &str, query: &MediaQuerySpec, _reason: RefreshReason) {
        if self.album != album || self.media_query_spec() != *query {
            return;
        }
        self.refresh_in_flight = false;
        self.refresh_pending = None;
    }

    pub(crate) fn maybe_request_changes_check(&mut self, _tx: &mut Tx) {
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

    pub(crate) fn apply_media_changes(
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

    pub(crate) fn fail_changes_check(&mut self, album: &str, query: &MediaQuerySpec, tx: &mut Tx) {
        if self.album != album || self.media_query_spec() != *query {
            return;
        }
        self.changes_check_in_flight = false;
        if self.changes_check_again {
            self.changes_check_again = false;
            self.maybe_request_changes_check(tx);
        }
    }

    pub(crate) fn maybe_auto_refresh(&mut self, tx: &mut Tx) {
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

    pub(crate) fn show_new_media(&mut self, tx: &mut Tx) {
        if self.pending_new_count <= 0 && self.pending_deleted_count <= 0 {
            return;
        }
        // Start again from a fresh first page and forget later loaded pages.
        self.reset_media(tx);
    }

    pub(crate) fn trigger_index_refresh(&mut self, tx: &mut Tx) {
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

    pub(crate) fn event_affects_current(&self, event: &IndexEvent) -> bool {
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

    pub(crate) fn apply_index_status(&mut self, status: IndexStatus, tx: &mut Tx) {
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

    pub(crate) fn apply_index_trigger_result(&mut self, album: &str, result: Result<(), String>, tx: &mut Tx) {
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

    pub(crate) fn check_token_expiry(&mut self, now: f64, tx: &mut Tx) {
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

    pub(crate) fn active_index_job(&self) -> Option<&IndexEvent> {
        if self.index_active.is_empty() {
            return None;
        }
        self.index_active
            .iter()
            .find(|event| self.event_affects_current(event))
            .or_else(|| self.index_active.first())
    }

    pub(crate) fn set_failed_page(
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

    pub(crate) fn reset_media(&mut self, tx: &mut Tx) {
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

    pub(crate) fn window_title(&self) -> String {
        let display = if self.album_display.trim().is_empty() {
            self.album.trim()
        } else {
            self.album_display.trim()
        };
        format!("{display} • Wepics")
    }

    pub(crate) fn window_count(&self) -> usize {
        self.shared.lock().order.len()
    }

    pub(crate) fn screen_point_for_window(&self, x: f32, y: f32) -> Option<(i32, i32)> {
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

    pub(crate) fn apply_ratings(&mut self, ratings: Vec<RatingInfo>, tx: &mut Tx) {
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

    pub(crate) fn fail_ratings(&mut self, tx: &mut Tx) {
        self.ratings_loaded = true;
        self.ratings_in_flight = false;
        tx.instant();
    }

    pub(crate) fn apply_album_info(&mut self, album: &str, meta: FetchedAlbum) -> bool {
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

    pub(crate) fn sync_card_size_edit(&mut self) {
        let value = format!("{:.0}", self.target_size);
        if self.card_size_edit.text != value {
            self.card_size_edit.text = value;
            self.card_size_edit
                .set_caret(self.card_size_edit.text.len());
        }
    }

    pub(crate) fn parse_card_size_draft(&self) -> Option<f32> {
        let raw = self.card_size_edit.text.trim();
        if raw.is_empty() {
            return None;
        }
        raw.parse::<u32>()
            .ok()
            .map(|value| (value as f32).clamp(CARD_MIN_SIZE, CARD_MAX_SIZE))
    }

    pub(crate) fn set_card_size(&mut self, value: f32) {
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

    pub(crate) fn commit_card_size_input(&mut self, _tx: &mut Tx) {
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

    pub(crate) fn step_card_size(&mut self, delta: f32, _tx: &mut Tx) {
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

    pub(crate) fn switch_sort(&mut self, idx: usize, tx: &mut Tx) {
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

    pub(crate) fn toggle_sort_reverse(&mut self, tx: &mut Tx) {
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

    pub(crate) fn filter_number_display(&self, field: FilterNumberField) -> String {
        field.display(&self.filters)
    }

    pub(crate) fn write_filter_edit(&mut self, field: FilterNumberField, force: bool) {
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

    pub(crate) fn sync_filter_edits(&mut self) {
        for field in FilterNumberField::ALL {
            self.write_filter_edit(field, false);
        }
    }

    pub(crate) fn filter_edit_mut(&mut self, field: FilterNumberField) -> &mut TextEdit {
        &mut self.filter_edits[field as usize]
    }

    pub(crate) fn set_filter_number(&mut self, field: FilterNumberField, value: f32) {
        field.set(&mut self.filters, value);
    }

    pub(crate) fn step_filter_number(&mut self, field: FilterNumberField, delta: f32, tx: &mut Tx) {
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

    pub(crate) fn commit_filter_edit(&mut self, field: FilterNumberField, tx: &mut Tx) {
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

    pub(crate) fn reset_filters(&mut self, tx: &mut Tx) {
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

    pub(crate) fn submit_filter_album_input(&mut self, tx: &mut Tx) {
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

    pub(crate) fn apply_filter_album_lookup(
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

    pub(crate) fn toggle_filter_album_exclusion(&mut self, key: &str, tx: &mut Tx) {
        self.filters.toggle_album_exclusion(key);
        self.apply_filter_change(tx);
    }

    pub(crate) fn remove_filter_album_exclusion(&mut self, key: &str, tx: &mut Tx) {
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

    pub(crate) fn toggle_filter_type(&mut self, code: &str, tx: &mut Tx) {
        self.filters.toggle_type(code);
        self.apply_filter_change(tx);
    }

    pub(crate) fn context_filter_type(&mut self, code: &str, tx: &mut Tx) {
        self.filters.context_toggle_type(code);
        self.apply_filter_change(tx);
    }

    pub(crate) fn set_rating_policy(&mut self, code: &str, policy: RatingPolicy, tx: &mut Tx) {
        self.filters.set_rating_policy(code, policy);
        self.apply_filter_change(tx);
    }

    pub(crate) fn set_unrated_policy(&mut self, policy: RatingPolicy, tx: &mut Tx) {
        self.filters.unrated_rating = policy;
        self.apply_filter_change(tx);
    }

    pub(crate) fn set_resolution_preset(&mut self, value: &str, tx: &mut Tx) {
        if resolution_preset(value).is_none() {
            return;
        }
        if let Some(preset) = resolution_preset(value) {
            self.filters.resolution_preset = preset.value.to_string();
        }
        self.filter_resolution_open = false;
        self.apply_filter_change(tx);
    }

    pub(crate) fn set_resolution_strict(&mut self, strict: bool, tx: &mut Tx) {
        self.filters.resolution_strict = strict;
        self.apply_filter_change(tx);
    }

    pub(crate) fn set_resolution_orientation(&mut self, orientation: &str, tx: &mut Tx) {
        self.filters.resolution_orientation = orientation.to_string();
        self.apply_filter_change(tx);
    }

    pub(crate) fn set_ratio_preset(&mut self, value: &str, tx: &mut Tx) {
        if ratio_preset(value).is_none() {
            return;
        }
        self.filters.ratio_preset = value.to_string();
        self.filter_ratio_open = false;
        self.apply_filter_change(tx);
    }

    pub(crate) fn set_filter_axis(&mut self, axis: FilterAxis, is_low: bool, value: f32) {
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

    pub(crate) fn set_filter_size(&mut self, is_low: bool, value: f32) {
        let value = if value.is_finite() { value.clamp(0.0, SIZE_MAX_MB).round() } else { 0.0 };
        if is_low {
            self.filters.size_min_mb = value.min(self.filters.size_max_mb);
        } else {
            self.filters.size_max_mb = value.max(self.filters.size_min_mb);
        }
    }

    pub(crate) fn set_filter_megapixels(&mut self, is_low: bool, value: f32) {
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

    pub(crate) fn set_filter_ratio(&mut self, is_low: bool, value: f32) {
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

    pub(crate) fn toggle_nested(&mut self, tx: &mut Tx) {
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

    pub(crate) fn toggle_debug(&mut self) {
        self.show_debug = !self.show_debug;
        self.shared.set_show_debug(self.show_debug);
    }

    pub(crate) fn toggle_show_hidden(&mut self, tx: &mut Tx) {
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

    pub(crate) fn open_media(&mut self, idx: usize, _tx: &mut Tx) {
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

    pub(crate) fn recompute_layout(&mut self) {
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

    pub(crate) fn breadcrumbs_in_titlebar_for_width(&self, width: f32) -> bool {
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

    pub(crate) fn vertical_content_top(&self, width: f32) -> f32 {
        let in_content =
            !self.breadcrumbs.is_empty() && !self.breadcrumbs_in_titlebar_for_width(width);
        if in_content {
            TITLEBAR_H + 2.0 + 22.0
        } else {
            TITLEBAR_H
        }
    }

    pub(crate) fn content_extent(&self, horizontal: bool, width: f32) -> f32 {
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

    pub(crate) fn layout_card_rect(&self, idx: usize, width: f32) -> Option<(f32, f32, f32, f32)> {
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

    pub(crate) fn nearest_layout_card(&self, width: f32, point_x: f32, point_y: f32) -> Option<usize> {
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

    pub(crate) fn capture_resize_anchor(&self) -> Option<ResizeAnchor> {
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

    pub(crate) fn apply_resize_anchor(&mut self, anchor: ResizeAnchor, tx: &mut Tx) {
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

    pub(crate) fn is_horizontal(&self) -> bool {
        self.orientation == Orientation::Horizontal
    }

    pub(crate) fn thumb_spec_for(&self, w: f32, h: f32) -> String {
        let scale = self.scale.get().max(1.0);
        choose_media_spec(w * scale, h * scale)
    }

    pub(crate) fn visible_indices(&self) -> Vec<(usize, f32, f32)> {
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
    pub(crate) fn video_indices(&self) -> Vec<(usize, f32, f32)> {
        if self.items.is_empty() || self.layout.width_bucket == 0 {
            return Vec::new();
        }
        let scroll_y = self.scroll_y.get().max(0.0);
        let scroll_x = self.scroll_x.get().max(0.0);
        let vh = self.viewport_h.get().max(100.0);
        let vw = self.viewport_w.get().max(100.0);
        self.indices_in_rect(scroll_y, scroll_y + vh, scroll_x, scroll_x + vw)
    }

    pub(crate) fn indices_in_rect(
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

    pub(crate) fn content_width(&self) -> f32 {
        self.content_extent(true, self.viewport_w.get())
    }

    pub(crate) fn sign_album(&self, item: &MediaItem) -> String {
        match item.album.as_ref() {
            Some(album) => album.alias.clone().unwrap_or_else(|| album.hash.clone()),
            None => self.album.clone(),
        }
    }

    pub(crate) fn thumb_url(&self, item: &MediaItem, spec: &str) -> String {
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

    pub(crate) fn video_url(&self, item: &MediaItem, spec: &str) -> String {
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

    pub(crate) fn file_url(&self, item: &MediaItem) -> String {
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

    pub(crate) fn request_thumb(&mut self, idx: usize, spec: &str) {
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

    pub(crate) fn content_height(&self) -> f32 {
        self.content_extent(false, self.viewport_w.get())
    }

    pub(crate) fn request_visible_thumbs(&mut self) {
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

    pub(crate) fn evict_offscreen_images(&mut self) {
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

}
