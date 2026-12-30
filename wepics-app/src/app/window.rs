use crate::*;

pub(crate) fn parse_backdrop(value: &str) -> WindowBackdrop {
    match value.to_ascii_lowercase().as_str() {
        "none" => WindowBackdrop::None,
        "acrylic" => WindowBackdrop::Acrylic,
        "mica-alt" | "micaalt" => WindowBackdrop::MicaAlt,
        "blur" => WindowBackdrop::Blur,
        _ => WindowBackdrop::Mica,
    }
}


pub(crate) fn initial_backdrop() -> WindowBackdrop {
    parse_backdrop(&std::env::var("WEPICS_BACKDROP").unwrap_or_else(|_| "mica".to_string()))
}


pub(crate) fn backdrop_name(backdrop: WindowBackdrop) -> &'static str {
    match backdrop {
        WindowBackdrop::None => "none",
        WindowBackdrop::Acrylic => "acrylic",
        WindowBackdrop::MicaAlt => "mica-alt",
        WindowBackdrop::Blur => "blur",
        WindowBackdrop::Mica => "mica",
        _ => "mica",
    }
}

pub(crate) fn fresh_tab_session(album: &str) -> TabSession {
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


pub(crate) fn fresh_window_session(key: String, album: &str) -> WindowSession {
    WindowSession {
        key,
        placement: None,
        active_tab: 0,
        tabs: vec![fresh_tab_session(album)],
        backdrop: Some(backdrop_name(initial_backdrop()).to_string()),
    }
}


pub(crate) fn normalize_loaded_windows(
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


pub(crate) fn build_window_app(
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


pub(crate) fn open_window_session(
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


pub(crate) fn open_tab_window(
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


pub(crate) fn on_placement(s: &mut AppState, placement: rune::WindowPlacement, tx: &mut Tx) -> bool {
    s.placement = Some(SavedPlacement::from(placement));
    s.sync_window_session();
    s.shared.flush_session(false);
    tx.wake_after(Duration::from_millis(500));
    false
}


pub(crate) fn on_focus(s: &mut AppState, focused: bool, tx: &mut Tx) {
    if !focused {
        return;
    }
    s.shared.set_active_window(&s.window_key);
    s.save_active_tab_meta();
    s.sync_window_session();
    s.shared.flush_session(false);
    tx.wake_after(Duration::from_millis(500));
}


pub(crate) fn on_close(s: &mut AppState, _tx: &mut Tx) {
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


pub(crate) fn on_quit(s: &mut AppState, _tx: &mut Tx) {
    s.save_active_tab();
    s.sync_window_session();
    s.shared.flush_session(true);
}
