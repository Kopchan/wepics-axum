use crate::*;

#[derive(Clone, Debug)]
pub(crate) struct TabState {
    pub(crate) id: u64,
    pub(crate) album: String,
    pub(crate) album_display: String,
    pub(crate) mode: LayoutMode,
    pub(crate) orientation: Orientation,
    pub(crate) fit_mode: FitMode,
    pub(crate) target_size: f32,
    pub(crate) sort_idx: usize,
    pub(crate) sort_descending: bool,
    pub(crate) sort_seed: Option<i64>,
    pub(crate) nested: bool,
    pub(crate) filters: FilterState,
    pub(crate) history: NavigationHistory,
    pub(crate) scroll_x: f32,
    pub(crate) scroll_y: f32,
    pub(crate) breadcrumbs: Vec<Breadcrumb>,
    pub(crate) album_path: Option<String>,
    pub(crate) album_info_loaded: bool,
    pub(crate) album_indexed: bool,
    pub(crate) album_syncing: bool,
    pub(crate) album_direct_media: i64,
    pub(crate) album_nested_media: i64,
    pub(crate) album_rating_level: Option<i64>,
    pub(crate) media_loaded: bool,
    pub(crate) media_error: Option<String>,
    pub(crate) items: Vec<MediaItem>,
    pub(crate) total: i64,
    pub(crate) next_page: u32,
    pub(crate) started: bool,
    pub(crate) media_offset: Option<String>,
    pub(crate) pending_new_count: i64,
    pub(crate) pending_deleted_count: i64,
}


impl TabState {
    pub(crate) fn from_session(session: TabSession, id: u64) -> Self {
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

    pub(crate) fn to_session(&self) -> TabSession {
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
pub(crate) struct TabDragPayload {
    pub(crate) source_window: String,
    pub(crate) source_tab_id: u64,
    pub(crate) tab: TabSession,
}

impl AppState {
    pub(crate) fn open_new_tab_with_album(&mut self, raw_album: &str, tx: &mut Tx) {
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

    pub(crate) fn new_default_tab(&mut self, tx: &mut Tx) {
        let initial = self.http.initial_album.trim().trim_matches('/').to_string();
        self.open_new_tab_with_album(&initial, tx);
    }

    pub(crate) fn new_root_tab(&mut self, tx: &mut Tx) {
        self.open_new_tab_with_album("root", tx);
    }

    pub(crate) fn duplicate_current_tab(&mut self, tx: &mut Tx) {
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

    pub(crate) fn close_current_window(&mut self, tx: &mut Tx) {
        self.save_active_tab();
        self.sync_window_session();
        tx.close_window();
    }

    pub(crate) fn restore_closed_item(&mut self, tx: &mut Tx) {
        let Some(item) = self.shared.pop_closed() else {
            return;
        };
        match item {
            ClosedEntry::Tab(session) => {
                let session = *session;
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
            ClosedEntry::Window(window) => {
                let mut window = *window;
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

    pub(crate) fn open_album_new_tab(&mut self, album_key: &str, tx: &mut Tx) {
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

    pub(crate) fn open_album_new_window(&mut self, album_key: &str, tx: &mut Tx) {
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

    pub(crate) fn save_active_tab_meta(&mut self) {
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

    pub(crate) fn save_active_tab(&mut self) {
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

    pub(crate) fn active_tab_session(&self) -> TabSession {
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

    pub(crate) fn build_window_session(&self) -> WindowSession {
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

    pub(crate) fn sync_window_session(&self) {
        self.shared.sync_window(self.build_window_session());
    }

    pub(crate) fn clear_runtime_media(&mut self) {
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

    pub(crate) fn load_tab_runtime(&mut self, index: usize, tx: Option<&mut Tx>) {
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

    pub(crate) fn activate_tab(&mut self, index: usize, tx: &mut Tx) {
        if index >= self.tabs.len() || index == self.active_tab {
            return;
        }
        self.save_active_tab();
        self.load_tab_runtime(index, Some(tx));
        self.save_active_tab_meta();
        self.sync_window_session();
    }

    pub(crate) fn activate_tab_by_id(&mut self, tab_id: u64, tx: &mut Tx) {
        if let Some(index) = self.tabs.iter().position(|tab| tab.id == tab_id) {
            self.activate_tab(index, tx);
        }
    }

    pub(crate) fn close_tab_by_id(&mut self, tab_id: u64, tx: &mut Tx) {
        if let Some(index) = self.tabs.iter().position(|tab| tab.id == tab_id) {
            self.close_tab(index, tx);
        }
    }

    pub(crate) fn tab_session_by_id(&self, tab_id: u64) -> Option<TabSession> {
        let index = self.tabs.iter().position(|tab| tab.id == tab_id)?;
        if index == self.active_tab {
            Some(self.active_tab_session())
        } else {
            Some(self.tabs[index].to_session())
        }
    }

    pub(crate) fn close_tab(&mut self, index: usize, tx: &mut Tx) {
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

    pub(crate) fn remove_tab_by_id(&mut self, tab_id: u64, tx: &mut Tx) {
        if let Some(index) = self.tabs.iter().position(|tab| tab.id == tab_id) {
            self.close_tab(index, tx);
        }
    }

    pub(crate) fn reorder_tab(&mut self, tab_id: u64, target: Option<usize>, tx: &mut Tx) {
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

    pub(crate) fn accept_tab_drop(&mut self, payload: &TabDragPayload, target: Option<usize>, tx: &mut Tx) {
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

    pub(crate) fn detach_tab_to_new_window(&mut self, tab_id: u64, screen: Option<(i32, i32)>, tx: &mut Tx) {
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

    pub(crate) fn handle_tab_drag_end(&mut self, outcome: rune::PayloadDragOutcome, tx: &mut Tx) {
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

    pub(crate) fn process_tab_removals(&mut self, tx: &mut Tx) {
        let removed = self.shared.take_tab_removals(&self.window_key);
        for tab_id in removed {
            self.remove_tab_by_id(tab_id, tx);
        }
        // A tab dropped onto another window leaves its source via the shared
        // registry; dragging is only enabled with at least two tabs, so the
        // source window always keeps a remaining tab.
    }
}
